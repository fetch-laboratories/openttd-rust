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
"""

import ctypes
import json
import re
import shutil
import signal
import time
from dataclasses import dataclass
from pathlib import Path
from typing import Any, cast

from . import admin_protocol, companies, core, savegame
from .network_protocol import Peer, StepExpired, clean_up
from .newgrf_loading import grf, info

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
# What each input is for.
SCRIPTS, VEHICLES = "scripts", "vehicles"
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


def problems(name: str, log: dict[str, Any]) -> list[str]:
    """What the log of an input lacks: without it, equal logs would prove little."""
    records = (log["game"]["companies"] or {}).values()
    actual = {
        "reason": log["crash"]["reason"],
        "stack trace": bool(log["stacktrace"]),
        "crashed sections": "crashed while gathering" in json.dumps(log),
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
        "reason": signal.strsignal(signal.SIGABRT),
        "stack trace": True,
        "crashed sections": False,
        **EXPECTED[name],
    }
    return [
        f"{what} is {actual[what]!r}, not {wanted!r}"
        for what, wanted in expected.items()
        if actual[what] != wanted
    ]


# Not `check`: the scenario runner calls a family's `check` as a hook.
def compare(name: str, logs: dict[str, str]) -> None:
    for role, log in logs.items():
        if found := problems(name, json.loads(log)):
            raise RuntimeError(f"{role} crash log of {name}: " + "; ".join(found))
    reference, candidate = (masked(logs[role]) for role in core.ROLES)
    reference = without_libpng(reference)
    if reference != candidate:
        first = core.first_difference(reference, candidate)
        raise RuntimeError(f"the crash logs of {name} differ: {first}")


Settings = dict[str, dict[str, int | bool | str]]


def game(name: str, console: list[str], settings: Settings) -> core.Scenario:
    """A game of this scenario. `companies` installs the AI in its run folder."""
    return cast(
        core.Scenario,
        {
            "name": f"{NAME}-{name}",
            "kind": "save",
            "ticks": 1,
            "companies": "crash-log",
            "company_setup": True,
            "scenario_ai": str(core.ROOT / "tools" / companies.AI_FOLDER),
            "console": console,
            "settings": {
                "gui": {"threaded_saves": "false"},
                "newgrf": {GRF_NAME: " ".join(map(str, PARAMETERS))},
                "game_scripts": {"AdminProtocolEcho": ""},
                **settings,
            },
        },
    )


# Not `install`, which the scenario runner calls as a hook.
def add_inputs(run_dir: Path) -> None:
    """The Game Script and the NewGRF, which a run folder does not have by itself."""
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


def abort_at_rest(server: Peer, rest: str = CLOCK_NANOSLEEP) -> None:
    """Abort the paused server in its sleep between two frames, or in the system call that
    `rest` numbers. Every frame, a paused one
    too, makes the Game Script's owner the current company for a moment, which the log
    then holds; and in a frame the handler could find the allocator's lock held.

    The server is stopped first: one that is only seen asleep can wake before the signal
    arrives. It is aborted if it stopped in the sleep, and otherwise runs on until the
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
        if at_rest and libc.tgkill(pid, pid, signal.SIGABRT) != 0:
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


def abort_loaded(
    binary: Path, save: Path, folder: Path, host: Host, plugins: bool = False
) -> int:
    """The exit code of a server that is aborted while the loaded game is paused."""
    settings: Settings = {
        "network": {
            "participate_survey": "no",
            "server_game_type": "local",
            "server_port": str(host.port),
        },
        "server_bind_addresses": {admin_protocol.HOST: ""},
    }
    core.prepare_run_dir(game("server", ["pause"], settings), binary.parent, folder)
    add_inputs(folder)
    if plugins:
        add_plugins(folder)
    peers: list[Peer] = []
    try:
        with core.game_slot():
            server = admin_protocol.launch(
                binary, folder, ["-D", "-g", str(save)], host.timeout, host.env
            )
            peers.append(server)
            # "Game paused", or for a save that is, "Game is already paused".
            server.wait("paused")
            abort_at_rest(server)
            code = server.exited("SIGABRT")
    finally:
        left = clean_up(peers)
    if left:
        raise StepExpired("cleanup: " + "; ".join(left))
    return code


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


def crash(
    binary: Path, save: Path, folder: Path, host: Host, plugins: bool
) -> tuple[str, Path]:
    """The crash log and the emergency save of the server."""
    code = abort_loaded(binary, save, folder, host, plugins)
    logs, saves = list(folder.glob("crash*.json.log")), list(folder.glob("crash*.sav"))
    # HandleCrash leaves with 2 after it wrote everything.
    if code != 2 or len(logs) != 1 or len(saves) != 1:
        raise RuntimeError(
            f"{folder.name}: exit {code} with {len(logs)} crash logs, {len(saves)} saves"
        )
    return logs[0].read_text(), saves[0]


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


def crash_again(binary: Path, save: Path, folder: Path, host: Host) -> None:
    """A game that loaded an emergency save writes nothing when it crashes."""
    code = abort_loaded(binary, save, folder, host)
    # HandleCrash leaves with 3 before it makes a log.
    if written := sorted(path.name for path in folder.glob("crash*")):
        raise RuntimeError(f"{folder.name} crashed again and wrote {written}")
    if code != 3:
        raise RuntimeError(f"{folder.name} crashed again with exit {code}")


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
    host = Host(admin_protocol.free_ports()[0], job.timeout, job.env)
    for name, save in ((SCRIPTS, made), (VEHICLES, committed)):
        crashed = {
            role: crash(
                job.binaries[role], save, folder / name / role, host, name == SCRIPTS
            )
            for role in core.ROLES
        }
        logs: dict[str, str] = {role: log for role, (log, _) in crashed.items()}
        compare(name, logs)
        if name == SCRIPTS:
            compare_refusals(folder / name)
        emergencies: dict[str, Path] = {
            role: emergency for role, (_, emergency) in crashed.items()
        }
        compare_emergencies(name, emergencies)
        for role, emergency in emergencies.items():
            again = folder / name / f"{role}-again"
            crash_again(job.binaries[role], emergency, again, host)
        core.findings(result)[f"crash_log_{name}_lines"] = len(
            masked(logs["reference"])
        )
    return {**scenario, "save": str(committed)}
