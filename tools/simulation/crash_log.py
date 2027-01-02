"""The crash log of each build, for two paused games that together hold what it surveys.

One is a committed save: a human company with vehicles of every type, without
NewGRFs, AIs or a Game Script. The original makes the other when the scenario runs:
a small generated map with two AI companies, one of which built a station, a NewGRF
with parameters and a Game Script; the servers that load it also find social plugins,
and refuse all for their signature files. A dedicated server of each build loads a
save, pauses, and is aborted while it idles. Both `crash*.json.log` files must then hold
the same bytes, but for the values that name the build or the moment. The parts of
the log about this host are only compared between the two builds. The emergency saves
hold the same game log, and a game that loaded one leaves no log when it crashes.

The save with vehicles also crashes by each other signal that the handler takes, and
once with `participate_survey = yes` against a local `OTTD_SURVEY_URI` server so the
blocking `crash` survey payload is captured and compared. The
first of these crashes twice more inside the handler, in two sections of its log: a
preloaded library (`crash_log-faults.rs`) raises the signals. A pseudo-terminal keeps
what the handler prints, which a pipe loses: the C library buffers it, and the handler
leaves without a flush.
"""

import contextlib
import ctypes
import http.server
import json
import os
import re
import shutil
import signal
import socket
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass
from pathlib import Path
from typing import Any, cast

from . import admin_protocol, companies, content_protocol, core, preload, savegame
from .network_protocol import Peer, StepExpired, clean_up
from .newgrf_loading import grf, info
from .registry import sanitized

NAME = "crash-log-survey"
GRF_NAME, GRF_ID, PARAMETERS = "crash-log.grf", b"CLSV", [7, 0, 4294967295]
# Enough for the AI to start and to build its depot, station and road.
INPUT_TICKS = 10 * core.TICKS_PER_DAY
# The x86-64 number of the call a server sleeps in, as /proc shows it.
CLOCK_NANOSLEEP = "230"
OPENTTD = ("info", "openttd")
PLUGIN_END = "-social.so"
HASH = "0" * 64
# A signature that no key made.
WRONG = "1$" + "0" * 128


def signatures(**changes: object) -> str:
    """A signatures file of the right form, but for its signature and the changes."""
    entry: dict[str, object] = {"filename": "library.so", "checksum": f"1${HASH}"}
    entry |= {key: changes.pop(key) for key in list(changes) if key in entry}
    return json.dumps({"files": [entry], "signature": WRONG} | changes)


# Social plugins, by the name of their file: the text of its signatures file, and why it is
# refused. No file lacks a key: what the original does then depends on its assertions.
PLUGINS: dict[str, tuple[str | None, str]] = {
    "absent": (None, "file not found"),
    "empty": ("", "failed to read file"),
    "malformed": ("[1", "not a valid JSON file"),
    "files": (signatures(files=None), "no files found"),
    "signature": (signatures(signature=None), "no signature found"),
    "null-name": (signatures(filename=None), "invalid entry in files"),
    "empty-name": (signatures(filename=""), "invalid entry in files"),
    "checksum": (signatures(checksum=HASH), "invalid checksum format"),
    "format": (signatures(signature="0" * 128), "invalid signature format"),
    "version": (signatures(signature="2$" + "0" * 128), "unknown signature version"),
    "digits": (signatures(signature="1$" + "0" * 126 + "0g"), "invalid signature"),
    "wrong": (signatures(), "signature validation failed"),
    # The files are an object, and the text is not the one that is signed.
    "object": (
        '{"signature": "%s", "files": {"b": {"filename": "\\u0061", "size": 1e-7, '
        '"checksum": "1$"}}}' % WRONG,
        "signature validation failed",
    ),
}
SIGNATURE_LINE = "Failed to validate signature: "
# The values that name the build or the moment; of a container, all it holds.
MASKED = {
    ("date",),
    ("info", "compiler"),
    ("session", "seconds"),
    ("stacktrace",),
    (*OPENTTD, "build_date"),
    (*OPENTTD, "version", "hash"),
    (*OPENTTD, "version", "modified"),
    # Its bit 19 says whether the build is a release.
    (*OPENTTD, "version", "newgrf"),
    (*OPENTTD, "version", "revision"),
    (*OPENTTD, "version", "tagged"),
}
AGAIN = "As you loaded an emergency savegame no crash information will be generated."
CRASHED = "crashed while gathering information"
# The other signals of the handler, but for SIGQUIT, by which a dedicated server exits
# as by SIGINT. The first crashes with the faults of the library.
SIGNALS = (
    signal.SIGSEGV,
    signal.SIGFPE,
    signal.SIGILL,
    # Windows imports this module, and lacks it.
    *([signal.SIGBUS] if hasattr(signal, "SIGBUS") else []),
)
FAULTS = Path(__file__).with_name("crash_log-faults.rs")
# The sections in which the library's faults crash.
FAULTY = ["info.os", "stacktrace"]
# The lines of the console summary that name the build or the moment.
SUMMARY_START = "Crash encountered, generating crash log..."
SUMMARY_MASKS = [
    (re.compile(r"^(    (?:Version|Hash|NewGRF ver): ).*"), r"\1<masked>"),
    # Every other line of the summary has a word and a colon, or no indentation.
    (re.compile(r"^    (?!\w[\w ]*: ).*"), "    <frame>"),
    (re.compile(r" written to .*/crash\d{14}\."), " written to <folder>/crash<time>."),
    (re.compile(r"^\[\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2}\] "), "[<time>] "),
]
# What each input is for.
SCRIPTS, VEHICLES, SURVEY = "scripts", "vehicles", "survey"
EXPECTED: dict[str, dict[str, Any]] = {
    SCRIPTS: {
        "companies": ["MigrationCompanies.1", "MigrationCompanies.1"],
        "vehicle types": ["roadveh"],
        "infrastructure": ["road", "station"],
        "NewGRFs": {GRF_ID.hex(): PARAMETERS},
        "Game Script": "AdminProtocolEcho.1",
        "plugins": sorted(f"{plugin}{PLUGIN_END}" for plugin in PLUGINS),
    },
    VEHICLES: {
        "companies": ["human"],
        "vehicle types": ["aircraft", "roadveh", "ship", "train"],
        "infrastructure": ["airport", "rail", "road", "signal", "station", "water"],
        "NewGRFs": {},
        "Game Script": None,
        "plugins": None,
    },
}
REVISION_LINE = re.compile(
    r'("\s*Revision text changed to ).*(, savegame version \d+, )'
    r"(?:not |maybe )?modified(, _openttd_newgrf_version = )0x[0-9a-f]+"
)


class Scenario(core.Scenario, total=False):
    crash_log: bool


def scenarios(soak: bool) -> list[Scenario]:
    return [
        Scenario(
            name=NAME,
            kind="save",
            crash_log=True,
            save=str(core.ROOT / "migration/saves/padhattan-ridge-2000.sav"),
            ticks=1,
            short_checkpoint=True,
            prepare_only=True,
        )
    ]


# The original's line about libpng, which it leaves out where it is built without it. The
# candidate reads and writes PNG files itself.
LIBPNG = re.compile(r'            "png": "\d+\.\d+\.\d+",')


def masked(log: str) -> list[str]:
    """The log's lines, with the values of MASKED and the game log's revisions cut."""
    lines: list[str] = []
    path: list[str] = []
    cut = 0
    for line in log.splitlines():
        depth = (len(line) - len(line.lstrip())) // 4
        if cut and depth > cut:
            continue
        cut = 0
        key = re.match(r'\s*"((?:[^"\\]|\\.)*)": ', line)
        path = [*path[: max(depth - 1, 0)], key[1] if key else ""]
        if key and tuple(path) in MASKED:
            lines.append(f"{key[0]}<masked>")
            cut = depth
            continue
        if path[:-1] == ["game", "gamelog"]:
            line = REVISION_LINE.sub(r"\1<revision>\2<modified>\3<newgrf>", line)
        lines.append(line)
    return lines


def without_libpng(lines: list[str]) -> list[str]:
    """The lines of the original's log that the candidate's has too."""
    return [line for line in lines if not LIBPNG.fullmatch(line)]


@dataclass(frozen=True)
class Crash:
    """How a server crashes: by a signal, and with the faults of the library or not."""

    signum: int = signal.SIGABRT
    faults: bool = False


def crashed_sections(value: object, path: str = "") -> list[str]:
    """Where the log says that gathering a section crashed."""
    if isinstance(value, dict):
        return sorted(
            section
            for key, member in value.items()
            for section in crashed_sections(member, f"{path}.{key}" if path else key)
        )
    return [path] if value == CRASHED else []


def problems(name: str, log: dict[str, Any], crash: Crash) -> list[str]:
    """What the log of an input lacks: without it, equal logs would prove little."""
    records = (log["game"]["companies"] or {}).values()
    actual = {
        "reason": log["crash"],
        "stack trace": bool(log["stacktrace"]),
        "crashed sections": crashed_sections(log),
        "companies": sorted(c.get("script", c["type"]) for c in records),
        "vehicle types": sorted(
            {kind for c in records for kind, n in c["vehicles"].items() if n}
        ),
        "infrastructure": sorted(
            {kind for c in records for kind, n in c["infrastructure"].items() if n}
        ),
        "plugins": log["info"]["plugins"]
        and sorted(
            plugin["basepath"]
            for plugin in log["info"]["plugins"]["unknown"]
            if plugin["state"] == "invalid_signature"
        ),
        "NewGRFs": {
            grfid: record["parameters"]
            for grfid, record in (log["game"]["grfs"] or {}).items()
        },
        "Game Script": log["game"]["game_script"],
    }
    expected = {
        "reason": {"id": crash.signum, "reason": signal.strsignal(crash.signum)},
        "stack trace": True,
        "crashed sections": FAULTY if crash.faults else [],
        **EXPECTED[name],
    }
    return [
        f"{what} is {actual[what]!r}, not {wanted!r}"
        for what, wanted in expected.items()
        if actual[what] != wanted
    ]


def compare_host(name: str, logs: dict[str, dict[str, Any]]) -> None:
    """The facts of this machine, whose values a report must not hold."""
    reference, candidate = (logs[role]["info"]["os"] for role in core.ROLES)
    if reference == candidate:
        return
    if not isinstance(reference, dict) or not isinstance(candidate, dict):
        raise RuntimeError(f"the crash logs of {name} differ in all of info.os")
    keys = sorted(
        key
        for key in reference.keys() | candidate.keys()
        if reference.get(key) != candidate.get(key)
    )
    raise RuntimeError(f"the crash logs of {name} differ in info.os: {keys}")


# Not `check`: the scenario runner calls a family's `check` as a hook.
def compare(
    name: str, logs: dict[str, str], crash: Crash, original_twice: bool = False
) -> None:
    parsed = {role: json.loads(log) for role, log in logs.items()}
    for role, log in parsed.items():
        if found := problems(name, log, crash):
            raise RuntimeError(f"{role} crash log of {name}: " + "; ".join(found))
    compare_host(name, parsed)
    reference, candidate = (masked(logs[role]) for role in core.ROLES)
    if not original_twice:
        reference = without_libpng(reference)
    if reference != candidate:
        first = core.first_difference(reference, candidate)
        raise RuntimeError(f"the crash logs of {name} differ: {first}")


def summary(lines: list[str]) -> list[str]:
    """What the handler printed, without the values that name the build or the moment and
    with one line for the stack trace, however deep it is."""
    if SUMMARY_START not in lines:
        raise RuntimeError(f"no crash summary; last lines: {lines[-3:]}")
    kept: list[str] = []
    for line in lines[lines.index(SUMMARY_START) :]:
        for pattern, replacement in SUMMARY_MASKS:
            line = pattern.sub(replacement, line)
        if line != "    <frame>" or kept[-1] != line:
            kept.append(line)
    return kept


def compare_summaries(name: str, summaries: dict[str, list[str]], crash: Crash) -> None:
    for role, lines in summaries.items():
        wrong = sum(line.startswith("Something went wrong") for line in lines)
        reason = f"    Reason: {signal.strsignal(crash.signum)}"
        # The line about the screenshot is the last: a dedicated server has no screen.
        ended = "Writing crash screenshot failed." in lines
        if reason not in lines or not ended or wrong != len(FAULTY) * crash.faults:
            raise RuntimeError(f"{role} crash summary of {name}: {lines}")
    reference, candidate = (summaries[role] for role in core.ROLES)
    if reference != candidate:
        first = core.first_difference(reference, candidate)
        raise RuntimeError(f"the crash summaries of {name} differ: {first}")


Settings = dict[str, dict[str, int | bool | str]]


def game(name: str, console: list[str], settings: Settings) -> core.Scenario:
    """A game of this scenario; `add_inputs` installs its AI, Game Script and NewGRF."""
    return {
        "name": f"{NAME}-{name}",
        "kind": "save",
        "ticks": 1,
        "console": console,
        "settings": {
            "gui": {"threaded_saves": "false"},
            "newgrf": {GRF_NAME: " ".join(map(str, PARAMETERS))},
            "game_scripts": {"AdminProtocolEcho": ""},
            **settings,
        },
    }


# Not `install`, which the scenario runner calls as a hook.
def add_inputs(run_dir: Path) -> None:
    """The company AI, Game Script and NewGRF, which a run folder does not have by itself."""
    companies.install(
        cast(
            companies.Scenario,
            {
                "companies": "crash-log",
                "company_setup": True,
                "scenario_ai": str(core.ROOT / "tools" / companies.AI_FOLDER),
            },
        ),
        run_dir,
    )
    shutil.copytree(admin_protocol.GAME, run_dir / "game/admin-protocol-game")
    (run_dir / "newgrf").mkdir()
    (run_dir / "newgrf" / GRF_NAME).write_bytes(grf([info(GRF_ID)], 2))


def add_plugins(run_dir: Path) -> None:
    plugins = run_dir / "social_integration"
    plugins.mkdir()
    for plugin, (text, _) in PLUGINS.items():
        (plugins / f"{plugin}{PLUGIN_END}").touch()
        if text is not None:
            (plugins / f"{plugin}{PLUGIN_END}.sig").write_text(text)


def make_input(
    binary: Path, build: Path, folder: Path, timeout: int, env: dict[str, str]
) -> Path:
    """The save that the original makes, without its game log."""
    scenario: core.Scenario = {
        # The second company is the one that builds.
        **game("input", ["start_ai MigrationCompanies"] * 2, {}),
        "kind": "generate",
        "seed": 1999,
        "map_log2": 6,
        "land_generator": 1,
        "ticks": INPUT_TICKS,
    }
    plan = core.prepare_game(
        scenario, binary, build, folder / "input", timeout, env, False
    )
    add_inputs(plan["dir"])
    run = core.read_game(core.execute_game(plan))
    if run["exit"] != 0 or not run["snapshots"]:
        raise RuntimeError(f"the original made no input: exit {run['exit']}")
    source, _ = core.normalize(run["snapshots"][-1], folder / "normalized")
    return source


def state(pid: int) -> str:
    """The state of a process's main thread, a letter of proc_pid_stat(5)."""
    return Path(f"/proc/{pid}/stat").read_text().rpartition(")")[2].split()[0]


def crash_at_rest(server: Peer, signum: int, rest: str = CLOCK_NANOSLEEP) -> None:
    """Send a signal that crashes it to the paused server, in its sleep between two frames or
    in the system call that `rest` numbers. Every frame, a paused one
    too, makes the Game Script's owner the current company for a moment, which the log
    then holds; and in a frame the handler could find the allocator's lock held.

    The server is stopped first: one that is only seen asleep can wake before the signal
    arrives. It gets the signal if it stopped in the sleep, and otherwise runs on until the
    next try."""
    # Not at import: Windows imports this module, and has no such library.
    libc = ctypes.CDLL(None, use_errno=True)
    pid = server.process.pid
    deadline = time.monotonic() + server.step
    while time.monotonic() < deadline:
        server.process.send_signal(signal.SIGSTOP)
        while state(pid) != "T" and time.monotonic() < deadline:
            time.sleep(0.0001)
        # The call that the main thread is in, or -1 when it is in none.
        call = Path(f"/proc/{pid}/syscall").read_text().split()[0]
        at_rest = state(pid) == "T" and call == rest
        if at_rest and libc.tgkill(pid, pid, signum) != 0:
            # To the main thread: a signal to the process can go to any of its threads.
            raise OSError(ctypes.get_errno(), "tgkill")
        server.process.send_signal(signal.SIGCONT)
        if at_rest:
            return
        time.sleep(0.005)
    raise StepExpired(f"{server.folder.name}: never at rest in {server.step} s")


@dataclass(frozen=True)
class Host:
    """What the servers of both builds share. The port is a setting, so the logs name it."""

    port: int
    timeout: int
    env: dict[str, str]
    faults: Path

    def environment(self, crash: Crash) -> dict[str, str]:
        if not crash.faults:
            return self.env
        libraries = [str(self.faults)]
        if sanitized():
            libraries.insert(0, preload.address_sanitizer(self.env))
        return self.env | {"LD_PRELOAD": ":".join(libraries)}


@dataclass(frozen=True)
class Server:
    """A server of one build: the save it loads and the folder it runs in."""

    binary: Path
    save: Path
    folder: Path
    host: Host


def launch_on_terminal(server: Server, env: dict[str, str]) -> Peer:
    """Start the server on a pseudo-terminal."""
    reader, writer = os.openpty()
    try:
        arguments = ["-D", "-g", str(server.save)]
        process = admin_protocol.start(
            server.binary, server.folder, arguments, env, writer
        )
    finally:
        os.close(writer)
    process.stdout = os.fdopen(reader)
    return Peer(process, server.folder, server.host.timeout)


def crash_loaded(
    given: Server, how: Crash, plugins: bool, survey_uri: str | None = None
) -> tuple[int, list[str]]:
    """The exit code and the output of a server that crashes while the loaded game is
    paused."""
    host, folder = given.host, given.folder
    settings: Settings = {
        "network": {
            "participate_survey": "yes" if survey_uri is not None else "no",
            "server_game_type": "local",
            "server_port": str(host.port),
        },
        "server_bind_addresses": {admin_protocol.HOST: ""},
    }
    core.prepare_run_dir(
        game("server", ["pause"], settings), given.binary.parent, folder
    )
    add_inputs(folder)
    if plugins:
        add_plugins(folder)
    env = host.environment(how)
    if survey_uri is not None:
        env = env | {"OTTD_SURVEY_URI": survey_uri}
    peers: list[Peer] = []
    try:
        with core.game_slot():
            server = launch_on_terminal(given, env)
            peers.append(server)
            # "Game paused", or for a save that is, "Game is already paused".
            server.wait("paused")
            crash_at_rest(server, how.signum)
            code = server.exited(signal.Signals(how.signum).name)
            if not server.joined():
                raise StepExpired(f"{folder.name}: its terminal stayed open")
    finally:
        left = clean_up(peers)
    if left:
        raise StepExpired("cleanup: " + "; ".join(left))
    return code, server.lines


def refusals(folder: Path) -> list[str]:
    """Why the server refused each plugin's signatures, in its order, without the folder."""
    found = [
        line.partition(SIGNATURE_LINE)[2].replace(f"{folder}/", "")
        for line in (folder / "stderr.log").read_text().splitlines()
        if SIGNATURE_LINE in line
    ]
    expected = {
        f"{reason}: social_integration/{plugin}{PLUGIN_END}.sig"
        for plugin, (_, reason) in PLUGINS.items()
    }
    if len(found) != len(expected) or set(found) != expected:
        raise RuntimeError(f"{folder.name} refused {found}, not {sorted(expected)}")
    return found


def compare_refusals(folder: Path) -> None:
    reference, candidate = (refusals(folder / role) for role in core.ROLES)
    if reference != candidate:
        first = core.first_difference(reference, candidate)
        raise RuntimeError(f"the refused plugins differ: {first}")


@dataclass(frozen=True)
class Crashed:
    """What a crashed server left."""

    log: str
    save: Path
    summary: list[str]


def crash(
    server: Server, how: Crash, plugins: bool, survey_uri: str | None = None
) -> Crashed:
    folder = server.folder
    code, lines = crash_loaded(server, how, plugins, survey_uri)
    logs, saves = list(folder.glob("crash*.json.log")), list(folder.glob("crash*.sav"))
    # HandleCrash leaves with 2 after it wrote everything.
    if code != 2 or len(logs) != 1 or len(saves) != 1:
        raise RuntimeError(
            f"{folder.name}: exit {code} with {len(logs)} crash logs, {len(saves)} saves"
        )
    return Crashed(logs[0].read_text(), saves[0], summary(lines))


def compare_emergencies(name: str, saves: dict[str, Path]) -> None:
    """Both emergency saves end their game log with the emergency, and hold equal logs."""
    for role, save in saves.items():
        rows = core.rows(save, "GLOG")
        last = rows[max(rows)]
        if last["at"] != 6 or last.get("action[0]/ct") != 10:
            raise RuntimeError(f"{role} emergency save of {name} ends its log: {last}")
    glogs = [core.read_save(saves[role])["GLOG"] for role in core.ROLES]
    stats = core.empty_stats()
    if found := list(savegame.compare_chunk("GLOG", glogs[0], glogs[1], stats)):
        raise RuntimeError(f"the emergency saves of {name} differ: {found}")


def crash_again(server: Server) -> None:
    """A game that loaded an emergency save writes nothing when it crashes."""
    folder = server.folder
    code, lines = crash_loaded(server, Crash(), plugins=False)
    # HandleCrash leaves with 3 before it makes a log.
    if written := sorted(path.name for path in folder.glob("crash*")):
        raise RuntimeError(f"{folder.name} crashed again and wrote {written}")
    if code != 3:
        raise RuntimeError(f"{folder.name} crashed again with exit {code}")
    if AGAIN not in lines:
        raise RuntimeError(f"{folder.name} did not say why it wrote nothing")


def free_ports(count: int) -> list[int]:
    """Free ports, all held while choosing, so they differ."""
    with contextlib.ExitStack() as held:
        probes = [held.enter_context(socket.socket()) for _ in range(count)]
        for probe in probes:
            probe.bind((admin_protocol.HOST, 0))
        return [int(probe.getsockname()[1]) for probe in probes]


def crash_both(
    job: core.Job, save: Path, name: str, host: Host, how: Crash
) -> dict[str, Crashed]:
    """Crash a server of each build alike and compare what they leave."""
    folder = job.out / NAME / name
    crashed: dict[str, Crashed] = {
        role: crash(
            Server(job.binaries[role], save, folder / role, host), how, name == SCRIPTS
        )
        for role in core.ROLES
    }
    given = SCRIPTS if name == SCRIPTS else VEHICLES
    compare(
        given,
        {role: left.log for role, left in crashed.items()},
        how,
        job.original_twice(),
    )
    compare_summaries(name, {r: left.summary for r, left in crashed.items()}, how)
    compare_emergencies(name, {role: left.save for role, left in crashed.items()})
    return crashed


class _SurveyServer(http.server.ThreadingHTTPServer):
    daemon_threads = True

    def __init__(self, log: list[str]) -> None:
        self.survey_log = log
        super().__init__(("127.0.0.1", 0), _SurveyHandler)


class _SurveyHandler(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.0"

    def log_message(self, format: str, *args: object) -> None:
        pass

    def do_POST(self) -> None:
        log = cast(_SurveyServer, self.server).survey_log
        headers = " ".join(
            f"{name}={self.headers.get(name, '-')}"
            for name in ("Content-Type", "Accept")
        )
        log.append(
            f"request {self.command} {self.path} {self.request_version} "
            f"{headers} agent={content_protocol.agent(self.headers.get('User-Agent'))}"
        )
        body = self.rfile.read(int(self.headers["Content-Length"]))
        if self.path == "/survey":
            log.extend(content_protocol.survey_summary(body))
        self.send_response(200 if self.path == "/survey" else 404)
        self.send_header("Content-Length", "0")
        self.end_headers()
        self.wfile.flush()


def crash_survey(job: core.Job, save: Path, host: Host) -> list[str]:
    """An opted-in server sends a blocking survey with reason `crash` when it crashes."""
    folder = job.out / NAME / SURVEY
    crashed: dict[str, Crashed] = {}
    surveys: dict[str, list[str]] = {}
    for role in core.ROLES:
        log: list[str] = []
        httpd = _SurveyServer(log)
        uri = f"http://127.0.0.1:{httpd.server_address[1]}/survey"
        threading.Thread(target=httpd.serve_forever, daemon=True).start()
        try:
            crashed[role] = crash(
                Server(job.binaries[role], save, folder / role, host),
                Crash(),
                plugins=False,
                survey_uri=uri,
            )
        finally:
            httpd.shutdown()
            httpd.server_close()
        posts = [line for line in log if line.startswith("request POST /survey ")]
        fields = [line for line in log if line.startswith("survey-fields ")]
        if len(posts) != 1 or not any(
            "reason='crash'" in line and "date_utc=True" in line for line in fields
        ):
            raise RuntimeError(
                f"{role} opted-in crash did not send a crash survey: {log}"
            )
        surveys[role] = log
    compare(
        VEHICLES,
        {role: left.log for role, left in crashed.items()},
        Crash(),
        job.original_twice(),
    )
    compare_summaries(
        SURVEY, {role: left.summary for role, left in crashed.items()}, Crash()
    )
    compare_emergencies(SURVEY, {role: left.save for role, left in crashed.items()})
    if surveys["reference"] != surveys["candidate"]:
        first = core.first_difference(surveys["reference"], surveys["candidate"])
        raise RuntimeError(f"the crash surveys differ: {first}")
    return surveys["reference"]


def prepare(scenario: Scenario, job: core.Job, result: core.Result) -> Scenario:
    if not scenario.get("crash_log"):
        return scenario
    folder = job.out / NAME / "input"
    # The scenario's own game is admin-protocol's: one tick of the committed save,
    # without its game log, which would name the build.
    committed, _ = core.normalize(Path(scenario["save"]), folder / "committed")
    made = make_input(
        job.binaries["reference"], job.builds["reference"], folder, job.timeout, job.env
    )
    faults = preload.library(FAULTS, "crash_log_faults", folder, job.env)
    inputs = ((SCRIPTS, made), (VEHICLES, committed))
    hosts = [
        Host(port, job.timeout, job.env, faults)
        for port in free_ports(len(inputs) + len(SIGNALS) + 1)
    ]

    def both(name: str, save: Path, host: Host) -> None:
        crashed = crash_both(job, save, name, host, Crash())
        for role, left in crashed.items():
            again = job.out / NAME / name / f"{role}-again"
            crash_again(Server(job.binaries[role], left.save, again, host))
        core.findings(result)[f"crash_log_{name}_lines"] = len(
            masked(crashed["reference"].log)
        )

    def by_signal(signum: signal.Signals, host: Host) -> None:
        how = Crash(signum, faults=signum == SIGNALS[0])
        crash_both(job, committed, signum.name.lower(), host, how)

    def with_survey(host: Host) -> None:
        core.findings(result)["crash_log_survey_lines"] = len(
            crash_survey(job, committed, host)
        )

    # No crash needs another's; `game_slot` bounds how many games run at once.
    with ThreadPoolExecutor(len(hosts)) as pool:
        crashes = (
            [
                pool.submit(both, name, save, host)
                for (name, save), host in zip(inputs, hosts, strict=False)
            ]
            + [
                pool.submit(by_signal, signum, host)
                for signum, host in zip(
                    SIGNALS,
                    hosts[len(inputs) : len(inputs) + len(SIGNALS)],
                    strict=True,
                )
            ]
            + [pool.submit(with_survey, hosts[-1])]
        )
    for done in crashes:
        done.result()
    compare_refusals(job.out / NAME / SCRIPTS)
    return {**scenario, "save": str(committed)}
