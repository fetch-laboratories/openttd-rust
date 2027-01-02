"""Game preparation, execution, decoding and frozen runtimes."""

import base64
import contextlib
import itertools
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
import uuid
from collections.abc import Callable, Generator, Iterable, Mapping
from dataclasses import dataclass
from pathlib import Path
from typing import IO, Any, Literal, NotRequired, TypedDict, Unpack, cast

from validation_execution import file_lock

from . import memcheck
from .configuration import configuration
from .console_adapter import prepared_console
from .console_settings import refuse_unsaved
from .instructions import PROFILED_SCREEN, Profiling, prepare_role
from .models import (
    CANDIDATE_BOTH,
    ROLES,
    ROOT,
    RUNTIME_DIRECTORIES,
    Executed,
    ExitStatus,
    GameArgs,
    GameEnvironment,
    Install,
    Plan,
    Result,
    Run,
    Scenario,
)
from .registry import hook_modules, sanitized
from .savegame import viewport_input

# Each executed game's folder records its exit status and build here.
EXIT_STATUS = "exit-status.json"
# Role marker for sanitized `run_own_game`/`open_own_game` folders whose path names no role.
SANITIZER_ROLE = ".sanitizer-role"
# The game's screen when neither its configuration nor `-r` sets one.
DEFAULT_SCREEN = (640, 480)


def coverage_environment(env: Mapping[str, str]) -> dict[str, str]:
    """Per-process gcov prefix for games launched without `game_launcher.py`. The folder
    exists from the start, so one that stays empty is a game that wrote no counters."""
    prefix = env.get("OPENTTD_COVERAGE_PREFIX")
    if not prefix:
        return {}
    folder = os.path.join(prefix, uuid.uuid4().hex)
    os.makedirs(folder)
    return {
        "GCOV_PREFIX": folder,
        "GCOV_PREFIX_STRIP": "0",
        "GCOV_EXIT_AT_ERROR": "1",
    }


def memcheck_command(
    command: list[str], folder: Path, *, child_reports: bool = False
) -> list[str]:
    """Wrap `command` with Valgrind under `--memcheck`, unless already wrapped."""
    if not configuration().memcheck or "valgrind" in command:
        return command
    return [*memcheck.command(folder, child_reports=child_reports), *command]


def _inferred_role(command: Iterable[str]) -> Literal["reference", "candidate"] | None:
    found = {
        role
        for arg in command
        for role in ROLES
        if f"{role}-runtime" in arg or f"/{role}/" in arg
    }
    return next(iter(found)) if len(found) == 1 else None


def _record_sanitizer_role(
    folder: Path,
    command: Iterable[str],
    role: Literal["reference", "candidate"] | None,
) -> None:
    if not sanitized():
        return
    resolved = role or _inferred_role(command)
    if resolved is not None:
        folder.mkdir(parents=True, exist_ok=True)
        (folder / SANITIZER_ROLE).write_text(resolved)


def _same_executable(first: Path, second: Path) -> bool:
    return first == second or (
        first.exists() and second.exists() and first.samefile(second)
    )


def sanitizer_environment(folder: Path) -> dict[str, str]:
    """A sanitized game's options: leak detection off, reports in `folder`."""
    if not sanitized():
        return {}
    from . import sanitizers

    return sanitizers.environment(folder)


class OwnGameOptions(TypedDict):
    """What `run_own_game` passes on to `subprocess.run`."""

    cwd: Path
    timeout: float
    input: NotRequired[bytes]


class GamesStopped(RuntimeError):
    """A game not started because an earlier one ran into its limit."""


class HangStop:
    """Whether this process starts no game after one that ran into its limit, as a
    local run does (#1604), and that game's folder once there is one."""

    def __init__(self) -> None:
        self.enabled = False
        self.hung: Path | None = None

    def reset(self, enabled: bool) -> None:
        self.enabled, self.hung = enabled, None

    def record(self, folder: Path) -> None:
        if self.enabled and self.hung is None:
            self.hung = folder

    def check(self) -> None:
        if self.hung is not None:
            raise GamesStopped(f"no game starts after {self.hung} ran into its limit")


HANG_STOP = HangStop()


def run_own_game(
    command: list[str],
    run: Path,
    *,
    env: Mapping[str, str],
    role: Literal["reference", "candidate"] | None = None,
    **options: Unpack[OwnGameOptions],
) -> subprocess.CompletedProcess[bytes]:
    """Run a game that a module starts itself in its tree `run`, and capture its output.

    A sanitized game's reports and stderr go to a new folder beside `run`, whose tree the
    modules compare and lay out again; the stderr returned has no reports in it (#1533)."""
    HANG_STOP.check()
    folder = run
    if sanitized() or configuration().memcheck:
        run.parent.mkdir(parents=True, exist_ok=True)
        folder = Path(tempfile.mkdtemp(prefix=f"{run.name}-game-", dir=run.parent))
    _record_sanitizer_role(folder, command, role)
    try:
        completed = subprocess.run(
            memcheck_command(command, folder),
            env={**env, **coverage_environment(env), **sanitizer_environment(folder)},
            capture_output=True,
            check=False,
            **options,
        )
    except subprocess.TimeoutExpired:
        HANG_STOP.record(folder)
        raise
    if sanitized():
        (folder / "stderr.log").write_bytes(completed.stderr)
        completed.stderr = without_reports(completed.stderr)
    return completed


def without_reports(stderr: bytes) -> bytes:
    """What a game itself wrote to stderr, without a sanitizer's reports."""
    if not sanitized():
        return stderr
    from . import sanitizers

    lines = stderr.decode(errors="surrogateescape").split("\n")
    kept = "\n".join(sanitizers.split_log(lines, ())[0])
    return kept.encode(errors="surrogateescape")


class Streams(TypedDict, total=False):
    """The streams and sanitizer role of `open_own_game`'s game."""

    stdin: int
    stderr: int
    role: Literal["reference", "candidate"] | None


def open_own_game(
    command: list[str],
    folder: Path,
    env: Mapping[str, str],
    output: int = subprocess.PIPE,
    cwd: Path | None = None,
    **streams: Unpack[Streams],
) -> subprocess.Popen[str]:
    """Start a game that a module talks to or ends, in its own `folder` or in `cwd`."""
    HANG_STOP.check()
    _record_sanitizer_role(folder, command, streams.get("role"))
    return subprocess.Popen(
        memcheck_command(command, folder),
        cwd=cwd or folder,
        env={**env, **coverage_environment(env), **sanitizer_environment(folder)},
        stdin=streams.get("stdin", subprocess.PIPE),
        stdout=output,
        stderr=streams.get("stderr", subprocess.STDOUT),
        text=True,
        bufsize=1,
    )


def set_option(text: str, section: str, line: str) -> str:
    """Update an existing key in place or append to the end of its cfg section
    (a repeated section would be ignored, and prepending reverses `[newgrf]`)."""
    header = re.search(rf"^\[{re.escape(section)}\][ \t]*\r?$", text, flags=re.M)
    if header is None:
        prefix = f"{text.rstrip()}\n" if text.strip() else ""
        return f"{prefix}[{section}]\n{line}\n"
    body_start = header.end()
    if body_start < len(text) and text[body_start] == "\n":
        body_start += 1
        prefix = text[:body_start]
    else:
        prefix = text[:body_start] + "\n"
    next_header = re.search(r"^\[", text[body_start:], flags=re.M)
    body_end = body_start + next_header.start() if next_header else len(text)
    body = text[body_start:body_end]
    if "=" in line:
        key = line.split("=", 1)[0].strip()
        updated, count = re.subn(
            rf"^[ \t]*{re.escape(key)}[ \t]*=.*$",
            lambda _: line,
            body,
            count=1,
            flags=re.M,
        )
        if count:
            return prefix + updated + text[body_end:]
    stripped = body.rstrip("\r\n")
    trailing = body[len(stripped) :]
    added = f"{stripped}\n{line}\n" if stripped else f"{line}\n"
    if trailing and next_header:
        added += "\n" * max(0, trailing.count("\n") - 1)
    return prefix + added + text[body_end:]


def write_config(scenario: Scenario, build: Path, run_dir: Path) -> None:
    if scenario["kind"] == "regression":
        text = (build / "regression/regression.cfg").read_text()
    else:
        text = (
            "[misc]\nlanguage = english.lng\n"
            "[gui]\nautosave = off\n"
            "[difficulty]\nmax_no_competitors = 0\ndisasters = true\n"
            "[game_creation]\ntown_name = english\n"
        )
        if scenario["kind"] == "generate":
            text += (
                f"map_x = {scenario['map_log2']}\nmap_y = {scenario.get('map_log2_y', scenario['map_log2'])}\n"
                f"land_generator = {scenario['land_generator']}\n"
            )
    for section, settings in scenario.get("settings", {}).items():
        for name, value in settings.items():
            text = set_option(text, section, f"{name} = {value}")
    if "savegame_format" not in scenario.get("settings", {}).get("misc", {}):
        text = set_option(text, "misc", "savegame_format = none")
    # The null video driver writes save/autosave/exit.sav when it stops.
    if "autosave_on_exit" not in scenario.get("settings", {}).get("gui", {}):
        text = set_option(text, "gui", "autosave_on_exit = true")
    (run_dir / "openttd.cfg").write_text(text)


GAME_LOCK: Path | None = None  # Set by main to the clone-wide game coordination file.


@contextlib.contextmanager
def game_slot() -> Generator[None, None, None]:
    """All games share coordination; timed games never reserve a quiet host."""
    path = GAME_LOCK
    if path is None:
        path = configuration().common_local / "simulation-game.lock"
    with file_lock(path, shared=True, label="simulation game"):
        # Windows has no shared lock: a waiter gets the slot when a hung game ends.
        HANG_STOP.check()
        yield


@contextlib.contextmanager
def mask_stops() -> Generator[None, None, None]:
    """Block SIGTERM/SIGHUP/SIGINT while starting a worker thread so the thread
    atomically inherits that mask and process-directed stops always land on the
    main thread (interrupting blocking syscalls instead of stranding it; #1742)."""
    if not hasattr(signal, "pthread_sigmask"):
        yield
        return
    blocked = (signal.SIGTERM, signal.SIGHUP, signal.SIGINT)
    previous = signal.pthread_sigmask(signal.SIG_BLOCK, blocked)
    try:
        yield
    finally:
        signal.pthread_sigmask(signal.SIG_SETMASK, previous)


def benchmark_run(
    command: list[str],
    *,
    timeout: float,
    cwd: Path,
    env: Mapping[str, str],
    stdout: IO[Any] | int,
    stderr: IO[Any] | int,
    started: Callable[[subprocess.Popen[bytes]], None] | None = None,
) -> subprocess.CompletedProcess[bytes]:
    """Wait without polling; the watchdog kills and the caller reaps on timeout.

    `started` receives the child, so an observer can stop it early."""
    with subprocess.Popen(
        command, cwd=cwd, env=env, stdout=stdout, stderr=stderr
    ) as child:
        if started is not None:
            started(child)
        expired = threading.Event()

        def kill() -> None:
            expired.set()
            child.kill()

        watchdog = threading.Timer(timeout, kill)
        try:
            with mask_stops():
                watchdog.start()
            code = child.wait()
        except BaseException:
            child.kill()
            child.wait()
            raise
        finally:
            watchdog.cancel()
            if watchdog.ident is not None:
                watchdog.join()
        if expired.is_set():
            raise subprocess.TimeoutExpired(command, timeout)
        return subprocess.CompletedProcess(command, code)


def install_ai(scenario: Scenario, run_dir: Path, name: str, parameters: str) -> Path:
    """Copy the frozen scenario AI and write its per-run parameters verbatim."""
    folder = run_dir / "ai" / name
    shutil.copytree(scenario["scenario_ai"], folder)
    (folder / "parameters.nut").write_text(parameters)
    return folder


def prepare_run_dir(scenario: Scenario, build: Path, run_dir: Path) -> None:
    """Write a game's configuration, module files and console script.

    Every scenario game's folder is made here, so a console line that sets a
    setting no save holds is refused here, before any game of any mode starts.
    The check reads the original's sources, so a host without them runs only
    scenarios that another host has checked.
    """
    shutil.rmtree(run_dir, ignore_errors=True)
    run_dir.mkdir(parents=True)
    # A game is recorded before its preparation can fail (#1241): a reference
    # stop reads every game a scenario attempted, launched or not.
    (run_dir / EXIT_STATUS).write_text(
        json.dumps(ExitStatus(exit=None, build=str(build)))
    )
    if not scenario.get("console_checked"):
        refuse_unsaved(scenario)
    write_config(scenario, build, run_dir)
    for module in hook_modules(scenario, "install"):
        cast(Install, module.install)(scenario, run_dir)
    if "console" in scenario:
        (run_dir / "scripts").mkdir()
        (run_dir / "scripts/game_start.scr").write_text(
            "".join(f"{line}\n" for line in scenario["console"])
        )


_WARMUP_GUARD = threading.Lock()
_WARMUP_LOCKS: dict[Path, threading.Lock] = {}


def _warmup_lock(folder: Path) -> threading.Lock:
    with _WARMUP_GUARD:
        lock = _WARMUP_LOCKS.get(folder)
        if lock is None:
            lock = _WARMUP_LOCKS[folder] = threading.Lock()
        return lock


@dataclass(frozen=True)
class Job:
    """What every preparation game and adapter of one scenario's run shares."""

    binaries: dict[str, Path]
    builds: dict[str, Path]
    out: Path
    timeout: int
    env: dict[str, str]
    benchmark: bool = False

    def original_twice(self) -> bool:
        """Whether the original plays both roles, as in `--self` and a coverage run."""
        return (
            self.binaries.get("candidate") == self.binaries.get("reference")
            and self.env.get(CANDIDATE_BOTH) != "1"
        )

    def counts_witnesses(self) -> bool:
        """Whether this job records and requires candidate branch witnesses."""
        return not self.benchmark and not self.original_twice()

    def reference(
        self,
        scenario: Mapping[str, Any],
        folder: Path,
        *,
        desync: bool = True,
        executable: Path | None = None,
    ) -> Run:
        """One game of the reference, or of the `executable` linked from it."""
        return run_game(
            cast(Scenario, scenario),
            executable or self.binaries["reference"],
            self.builds["reference"],
            folder,
            self.timeout,
            self.env,
            desync,
        )

    def cached_reference(
        self,
        key: str,
        scenario: Mapping[str, Any],
        *,
        desync: bool = True,
        executable: Path | None = None,
    ) -> Run:
        """One reference run per (job.out, key), shared safely across workers."""
        folder = self.out / "_warmups" / key
        sentinel = folder / ".cached-run.json"
        with _warmup_lock(folder):
            if sentinel.is_file():
                cached = json.loads(sentinel.read_text())
                return {
                    **cached,
                    "dir": Path(cached["dir"]),
                    "snapshots": [Path(p) for p in cached["snapshots"]],
                    "stdout": base64.b64decode(cached["stdout"]),
                }
            run = self.reference(scenario, folder, desync=desync, executable=executable)
            if run["exit"] == 0 and run["snapshots"]:
                serial = {
                    **run,
                    "dir": str(run["dir"]),
                    "snapshots": [str(p) for p in run["snapshots"]],
                    "stdout": base64.b64encode(run["stdout"]).decode("ascii"),
                    "instructions": None,
                    "sanitizer": None,
                }
                tmp = sentinel.with_suffix(".tmp")
                tmp.write_text(json.dumps(serial))
                tmp.replace(sentinel)
            return run

    def capture_pair(
        self,
        scenario: Mapping[str, Any] | Callable[[str], Mapping[str, Any]],
        executables: Mapping[str, Path],
        folder: Path,
        name: str = "capture",
        *,
        desync: bool = False,
    ) -> dict[str, Run]:
        """One preparation game per role in folder/role/name.

        `scenario` is a dictionary or a function of the role. Enables candidate
        branch witnesses under the same policy as the main scenario runner."""
        enable_witnesses = self.counts_witnesses()
        if (
            configuration().memcheck
            and not callable(scenario)
            and not enable_witnesses
            and _same_executable(executables["reference"], executables["candidate"])
            and self.builds["reference"] == self.builds["candidate"]
        ):
            run = run_game(
                cast(Scenario, scenario),
                executables["candidate"],
                self.builds["candidate"],
                folder / "candidate" / name,
                self.timeout,
                self.env,
                desync,
            )
            return {"reference": run, "candidate": run}

        def role_scenario(role: str) -> Scenario:
            base = cast(
                Mapping[str, Any], scenario(role) if callable(scenario) else scenario
            )
            return cast(
                Scenario,
                {**base, "witnesses": enable_witnesses and role == "candidate"},
            )

        return {
            role: run_game(
                role_scenario(role),
                executables[role],
                self.builds[role],
                folder / role / name,
                self.timeout,
                self.env,
                desync,
            )
            for role in ROLES
        }

    def prepared_console(
        self,
        kind: str,
        adapter: Callable[[Path, Path, dict[str, str]], Path],
        folder: Path,
    ) -> dict[str, Path]:
        """Each role's executable with the console adapter linked in."""
        return prepared_console(
            kind, adapter, self.binaries, self.builds, folder, self.env
        )


Prepare = Callable[[Scenario, Job, Result], Scenario]


def prepare_scenario(scenario: Scenario, job: Job, result: Result) -> Scenario:
    """Module preparation hooks in PREPARE_ORDER, not scenario-list order."""
    for module in sorted(
        hook_modules(scenario, "prepare"), key=lambda m: getattr(m, "PREPARE_ORDER", 4)
    ):
        scenario = cast(Prepare, module.prepare)(scenario, job, result)
    return scenario


def run_game(
    scenario: Scenario,
    binary: Path,
    build: Path,
    run_dir: Path,
    timeout: int,
    base_env: Mapping[str, str] | None = None,
    desync: bool = True,
    *,
    isolate: bool = False,
    instructions: bool | Profiling = False,
    native_threads: bool = False,
) -> Run:
    """Run one binary on one scenario in an isolated personal directory.

    desync=3 writes the 32-day snapshots but also checks and rebuilds caches
    every tick and switches YAPF rail to its uncached path, so every scenario
    also has a plain run without it whose exit save is compared."""
    return read_game(
        execute_game(
            prepare_game(
                scenario,
                binary,
                build,
                run_dir,
                timeout,
                base_env,
                desync,
                isolate=isolate,
                instructions=instructions,
                native_threads=native_threads,
            )
        )
    )


# The game's short options by kind (`ParseCommandLine` in src/openttd.cpp).
VALUED_OPTIONS, OPTIONAL_OPTIONS = "GIMSbcmnpqrstv", "Ddg"


def sets_resolution(args: list[str]) -> bool:
    """Whether the game's option parser (`GetOptData::GetOpt`) would read `-r`
    from these arguments, including grouped forms such as `-xr64x64`."""
    index = 0
    while index < len(args):
        arg, index = args[index], index + 1
        if not arg.startswith("-") or arg.startswith("--"):
            continue  # A value, or a long option, which uses the whole argument.
        for position, option in enumerate(arg[1:], 1):
            if option == "r":
                return True
            if option in VALUED_OPTIONS + OPTIONAL_OPTIONS:
                # The rest of the argument is the value, or else the next one.
                takes_next = option in VALUED_OPTIONS or (
                    index < len(args) and not args[index].startswith("-")
                )
                if position == len(arg) - 1 and takes_next:
                    index += 1
                break
    return False


def prepare_game(
    scenario: Scenario,
    binary: Path,
    build: Path,
    run_dir: Path,
    timeout: int,
    base_env: Mapping[str, str] | None = None,
    desync: bool = True,
    *,
    isolate: bool = False,
    instructions: bool | Profiling = False,
    native_threads: bool = False,
) -> Plan:
    """Prepare a launch without executing or decoding a game."""
    prepare_run_dir(scenario, build, run_dir)
    if scenario["kind"] == "save":
        # An input whose main viewport is off its map makes both games' exit
        # saves depend on host timing (#1216): launch a copy moved onto the map.
        source = build / scenario["save"]  # The game's working directory.
        save = viewport_input(
            source,
            run_dir / "input-viewport.sav",
            PROFILED_SCREEN if instructions else DEFAULT_SCREEN,
        )
        # A saved AI or GameScript missing from the runtime is replaced by the
        # idle dummy AI or dropped; the logs show it in both runs.
        game = [
            "-g",
            scenario["save"] if save == source else str(save),
            "-d",
            "script=2",
        ]
    elif scenario["kind"] == "regression":
        game = ["-g", f"ai/{scenario['test']}/test.sav", "-d", "script=2", "-Q"]
    elif scenario["kind"] == "title":
        game = []
    else:
        game = ["-g", "-G", str(scenario["seed"])]
    for module in hook_modules(scenario, "game_args"):
        game += cast(GameArgs, module.game_args)(scenario)
    if scenario["kind"] == "save" and (
        "resolution" in scenario.get("settings", {}).get("misc", {})
        or sets_resolution(game)
    ):
        # The viewport check above assumed the screen this would change.
        raise RuntimeError(f"{scenario.get('name', 'scenario')} sets a resolution")
    command = [
        str(binary),
        # `-x` keeps the game from writing its configuration files.
        *([] if scenario.get("save_config") else ["-x"]),
        "-c",
        str(run_dir / "openttd.cfg"),
        *game,
        scenario.get("sound_driver", "-snull"),
        "-mnull",
        scenario.get("video", f"-vnull:ticks={scenario['ticks']}"),
        *(["-d", "desync=3"] if desync else []),
    ]
    env = dict(
        base_env or os.environ,
        HOME=str(run_dir),
        XDG_DATA_HOME=str(run_dir / "xdg-data"),
        XDG_CONFIG_HOME=str(run_dir / "xdg-config"),
        XDG_CACHE_HOME=str(run_dir / "xdg-cache"),
    )
    if scenario.get("witnesses"):
        env.update(WITNESS_ENVIRONMENT)
    for module in hook_modules(scenario, "game_environment"):
        env.update(cast(GameEnvironment, module.game_environment)(scenario))
    plan = Plan(
        dir=run_dir,
        command=command,
        env=env,
        build=build,
        timeout=timeout,
        isolate=isolate,
        instructions=None,
        native_threads=native_threads,
    )
    if (stdin := scenario.get("stdin")) is not None:
        plan["stdin"] = stdin
    if instructions:
        prepare_role(Profiling(instructions), scenario, plan, binary)
    return plan


def execute_game(plan: Plan) -> Executed:
    """Execute an already prepared game; leave output decoding to read_game.
    A sanitized one gets its options here, and one under `--memcheck` its Valgrind,
    since a module may build its own plan."""
    run_dir = plan["dir"]
    command = memcheck_command(plan["command"], run_dir)
    # How this folder's game ended, and for which role's build: a reference
    # stop is proven from the folders of every game a scenario ran (#1241).
    # The record exists from before the launch, so a launch that raises
    # leaves a game with no exit, never no game.
    status = ExitStatus(exit=None, build=str(plan["build"]))
    (run_dir / EXIT_STATUS).write_text(json.dumps(status))
    with (
        game_slot(),
        open(run_dir / "stdout.log", "wb") as out,
        open(run_dir / "stderr.log", "wb") as err,
    ):
        started = time.monotonic()
        code: int | Literal["timeout"]
        try:
            native = bool(plan.get("native_threads"))
            run_env = {
                **plan["env"],
                **(coverage_environment(plan["env"]) if native else {}),
                **sanitizer_environment(run_dir),
            }
            run_kwargs: dict[str, Any] = {
                "cwd": plan["build"],
                "env": run_env,
                "stdout": out,
                "stderr": err,
                "timeout": plan["timeout"],
            }
            if (stdin := plan.get("stdin")) is not None:
                run_kwargs["input"] = stdin
            code = (benchmark_run if plan["isolate"] else subprocess.run)(
                command
                if native
                else [
                    sys.executable,
                    str(ROOT / "tools/simulation/game_launcher.py"),
                    *command,
                ],
                **run_kwargs,
            ).returncode
        except subprocess.TimeoutExpired:
            code = "timeout"
            HANG_STOP.record(run_dir)
        seconds = round(time.monotonic() - started, 3)
    status["exit"] = code
    (run_dir / EXIT_STATUS).write_text(json.dumps(status))
    return {
        "instructions": plan["instructions"],
        "dir": run_dir,
        "exit": code,
        "seconds": seconds,
        "command": command,
    }


def read_game(run: Mapping[str, Any]) -> Run:
    """Decode a completed game's logs and discover its snapshots.

    `run` is an Executed record or a stored capture with at least its `dir`."""
    run_dir = run["dir"]
    autosave = run_dir / "save/autosave"
    snapshots = sorted(
        path
        for path in autosave.glob("dmp_cmds_*.sav")
        if not path.name.endswith("_00000000_00000000.sav")
    )  # title screen
    if (autosave / "exit.sav").is_file():
        snapshots.append(autosave / "exit.sav")
    log = log_lines(run_dir)
    sanitizer = None
    if sanitized():
        from . import sanitizers

        config = configuration()
        roots = (config.reference.resolve(), ROOT)
        builds = (config.reference_build, config.candidate_build)
        log, sanitizer = sanitizers.split_log(log, roots, builds)
        sanitizers.file_findings(run_dir, roots, sanitizer, builds)
    return cast(
        Run,
        {
            **run,
            "snapshots": snapshots,
            "log": log,
            "trace": trace_lines(run_dir),
            "stdout": (run_dir / "stdout.log").read_bytes(),
            "sanitizer": sanitizer,
        },
    )


WITNESS_ENVIRONMENT = {"OPENTTD_WITNESS": "1"}


def witness_counts(run: Run | Executed, prefix: str) -> dict[str, int] | None:
    """A run's `prefix.*` counters, unprefixed, or None without a witness file."""
    path = run["dir"] / "branch-witnesses.json"
    if not path.is_file():
        return None
    counts = json.loads(path.read_text())
    return {
        name.removeprefix(f"{prefix}."): count
        for name, count in counts.items()
        if name.startswith(f"{prefix}.")
    }


def branch_witnesses(
    scenario: Scenario, run: Run, role: str, prefix: str, required: Iterable[str]
) -> dict[str, int] | None:
    """Return a candidate's `prefix.*` counts; a missing file or zero count fails.

    A game counts when scenario["witnesses"] is set; the reference and --self
    have none."""
    if not (scenario.get("witnesses") and role == "candidate"):
        return None
    counts = witness_counts(run, prefix)
    if counts is None:
        raise RuntimeError("candidate wrote no branch-witnesses.json")
    if missing := [branch for branch in required if not counts[branch]]:
        raise RuntimeError(f"{prefix} lacks required branches {missing}: {counts}")
    return counts


def log_lines(run_dir: Path) -> list[str]:
    """Debug output (script logs, warnings) without its timestamps."""
    return [
        re.sub(r"^\[[^\]]*\] ", "", line)
        for line in (run_dir / "stderr.log")
        .read_text(errors="surrogateescape")
        .splitlines()
    ]


# The original visits the storages in the order of their addresses, which differs by run.
DISCARDED = "warning: discarding persistent storage changes: "


def trace_lines(run_dir: Path) -> list[str]:
    """What the game wrote to its command log (`-d desync=1` or higher), without what
    differs from run to run: each command before it runs (`cmd: `), each one
    refused (`cmdf: `), each load and save, and at `desync=2` or higher a `warning: ` for each
    cache that differs from its recomputation. Such warnings reach no other log, and
    the game repairs the cache, so the saves do not show it either."""
    path = run_dir / "save/autosave/commands-out.log"
    if not path.is_file():
        return []
    text = path.read_text(errors="surrogateescape").replace(str(run_dir), "<run>")
    rows: list[str] = []
    for line in text.splitlines():
        row = line.split("] ", 1)[-1]
        if row.startswith("load: "):
            # Each game may load an input of its own, named after it.
            name = re.sub(r"\b(reference|candidate)\b", "<game>", Path(row).name)
            row = f"load: {name.removeprefix('load: ')}"
        rows.append(row)
    return [
        row
        for discarded, group in itertools.groupby(
            rows, lambda row: row.startswith(DISCARDED)
        )
        for row in (sorted(group) if discarded else group)
    ]


def cache_warnings(trace: list[str]) -> list[str]:
    """The caches a game found to differ from their recomputation."""
    return [
        row
        for row in trace
        if row.startswith("warning: ") and not row.startswith(DISCARDED)
    ]


def command_lines(run_dir: Path) -> list[str]:
    """The commands of a game's command log, as it packs their arguments."""
    return [row for row in trace_lines(run_dir) if row.startswith(("cmd: ", "cmdf: "))]


def link_or_copy(src: str | os.PathLike[str], dst: str | os.PathLike[str]) -> str:
    """Hardlink a read-only file, falling back to ``shutil.copy2`` on ``OSError``."""
    source = Path(os.path.realpath(src))
    target = Path(dst)
    if os.path.lexists(target):
        if (
            not target.is_symlink()
            and target.exists()
            and os.path.samefile(source, target)
        ):
            return str(target)
        target.unlink()
    try:
        os.link(source, target)
        return str(target)
    except OSError:
        return str(shutil.copy2(source, target))


def copy_runtime(
    build: Path,
    binary: Path,
    destination: Path,
    *,
    candidate: bool = False,
    hardlink: bool = False,
) -> Path:
    if candidate:
        with file_lock(
            Path(build).resolve() / ".migration.lock",
            shared=True,
            label="candidate capture",
        ):
            return copy_runtime_unlocked(build, binary, destination, hardlink=hardlink)
    return copy_runtime_unlocked(build, binary, destination, hardlink=hardlink)


def copy_runtime_unlocked(
    build: Path, binary: Path, destination: Path, *, hardlink: bool = False
) -> Path:
    """Freeze the executable and its data, including symlink targets, for one run.

    Callers must already hold any required build lock. When ``hardlink`` is true
    (immutable sources only, such as a frozen runtime bundle), files are
    hardlinked with a ``shutil.copy2`` fallback.
    """

    def missing_links(directory: str, names: list[str]) -> list[str]:
        # Extracted basesets can contain dangling documentation links. They were
        # unavailable in the source runtime too; resolve relative links there.
        return [
            name
            for name in names
            if (path := Path(directory) / name).is_symlink() and not path.exists()
        ]

    copy_fn = link_or_copy if hardlink else shutil.copy2
    destination.mkdir()
    executable = destination / binary.name
    copy_fn(binary, executable)
    if (build / "instruction-build.json").is_file():
        copy_fn(
            build / "instruction-build.json", destination / "instruction-build.json"
        )
    for name in RUNTIME_DIRECTORIES:
        if (build / name).is_dir():
            shutil.copytree(
                build / name,
                destination / name,
                ignore=missing_links,
                copy_function=copy_fn,
            )
    return executable
