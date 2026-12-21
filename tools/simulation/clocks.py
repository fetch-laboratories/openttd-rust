"""Clock ownership: semantic DATE state and unchanged-original subscription probes."""

import re
import signal
import subprocess
from collections.abc import Iterator
from pathlib import Path

from . import core
from .console_adapter import console_adapter, prepared_console
from .core import ROOT


class Scenario(core.Scenario):
    clocks: str


class Result(core.Result, total=False):
    clocks_capture: dict[str, list[str]]


def scenarios(soak: bool) -> list[Scenario]:
    return [
        {
            "name": "clocks",
            "kind": "save",
            "save": str(ROOT / "migration/saves/padhattan-ridge-2000.sav"),
            "clocks": "reload",
            "ticks": 74 if soak else 1,
            "short_checkpoint": True,
        }
    ]


def adapter(build: Path, folder: Path, env: dict[str, str]) -> Path:
    return console_adapter(
        build, folder, env, ROOT / "tools/simulation/clocks-console.cpp", "clocks"
    )


# The native policies the probes build under: `NDEBUG` alone compiles assertions out,
# `WITH_ASSERT` alone keeps the C library's `assert`, and both together report through
# `AssertFailedError`'s `FatalError` line, as a release build with assertions does.
POLICIES = (
    ("release", ("-DNDEBUG",)),
    ("debug", ("-DWITH_ASSERT",)),
    ("asserting-release", ("-DNDEBUG", "-DWITH_ASSERT")),
)
# `FatalError`'s line for a failed assertion, which the probe's sink writes to stderr.
FATAL_ASSERTION = re.compile(rb"Assertion failed at line (\d+) of (.+?): ([^\n]*)")
# `SetDate`'s failed assertion as each build reports it: the file that holds the
# assertion and the text of its predicate (#997). The reference probe compiles the
# original's `timer_game_calendar.cpp` body from `clock-bodies.inc`.
SETDATE_CALENDAR = {
    "reference": ("clock-bodies.inc", b"fract < Ticks::DAY_TICKS"),
    "candidate": ("timer_game_calendar.rs", b"i32::from(fract) < DAY_TICKS"),
}


def policy_cases(target: Path, label: str, policy: str, env: dict[str, str]) -> None:
    """The duplicate priority and both SetDate fractions follow the build's policy, and a
    release build with assertions reports the failed assertion's own site and text."""
    for case in ("duplicate", "setdate-calendar", "setdate-economy"):
        run = subprocess.run(
            [target / "probe", case], env=env, capture_output=True, check=False
        )
        (target / f"{case}.log").write_bytes(run.stdout + run.stderr)
        # A native assertion reports its expression and aborts; without assertions
        # each case returns 0, and 2 is a SetDate that did not store its fraction.
        asserted = run.returncode == -signal.SIGABRT and b"Assertion" in run.stderr
        if not (asserted if policy != "release" else run.returncode == 0):
            raise RuntimeError(f"{label}: native {case} assertion policy differs")
        if policy != "asserting-release":
            continue
        reported = FATAL_ASSERTION.search(run.stderr)
        if reported is None:
            raise RuntimeError(f"{label}: native {case} reports no FatalError line")
        if case == "setdate-calendar":
            file, expression = SETDATE_CALENDAR[label]
            if not (
                reported.group(2).decode().endswith(file)
                and reported.group(3) == expression
            ):
                raise RuntimeError(
                    f"{label}: SetDate reports {reported.group(0)!r}, not "
                    f"{expression!r} at a line of {file}"
                )


def build_native_probes(
    folder: Path, env: dict[str, str]
) -> Iterator[tuple[str, str, Path]]:
    """Compile each native clock probe in turn, yielding its label, policy
    and folder before compiling the next, so the scenario runs each as it is
    built. Preflight's compile check builds them all and runs none (#1104)."""
    import probe

    out = probe.output("clock-native", folder)
    for policy, defines in POLICIES:
        for label, source in probe.LABELS:
            target = out / f"{label}-{policy}"
            target.mkdir(exist_ok=True)
            bodies = []
            if label == "candidate":
                for clock in ("Calendar", "Economy"):
                    text = (
                        source / f"src/timer/timer_game_{clock.lower()}.cpp"
                    ).read_text()
                    for prefix, function in (
                        (f"TimerGame{clock}::YearMonthDay ", "ConvertDateToYMD"),
                        (f"TimerGame{clock}::Date ", "ConvertYMDToDate"),
                        ("void ", "SetDate"),
                    ):
                        bodies.append(
                            probe.body(text, f"{prefix}TimerGame{clock}::{function}")
                        )
                    if clock == "Economy":
                        bodies.append(
                            probe.body(
                                text, "bool TimerGameEconomy::UsingWallclockUnits"
                            )
                        )
                    for timer in ("IntervalTimer", "TimeoutTimer"):
                        bodies.append(
                            "template <>\n"
                            + probe.body(
                                text, f"void {timer}<TimerGame{clock}>::Elapsed"
                            )
                        )
            else:
                for clock in ("common", "calendar", "economy"):
                    text = (source / f"src/timer/timer_game_{clock}.cpp").read_text()
                    start = (
                        "#define M("
                        if clock == "common"
                        else f"TimerGame{clock.title()}::Year TimerGame"
                    )
                    bodies.append(text[text.index(start) :])
            (target / "clock-bodies.inc").write_text("\n".join(bodies))
            command = [
                probe.compiler(),
                "-std=c++20",
                "-O2",
                *probe.target_flags(),
                *defines,
                # `src/error.cpp`'s `FatalError` formats with fmt, which the probe
                # compiles header-only, as the comparison tools do.
                "-DFMT_HEADER_ONLY",
                "-I" + str(source / "src"),
                "-I" + str(ROOT / "build-rust/generated-abi"),
                "-I" + str(ROOT / "src/rust"),
                "-I" + str(target),
                str(ROOT / "tools/simulation/clocks-native.cpp"),
                str(source / "src/error.cpp"),
                "-pthread",
                "-o",
                str(target / "probe"),
            ]
            probe.compile(
                command + (probe.rust() if label == "candidate" else []),
                target / "build.log",
                env,
            )
            yield label, policy, target


def probes(build: Path, folder: Path, env: dict[str, str]) -> None:
    """Build every probe this family compiles while a scenario runs; run none."""
    for _built in build_native_probes(folder, env):
        pass


def native_probes(folder: Path, env: dict[str, str]) -> None:
    """Native aliases, registration threads and exceptions do not appear in saves."""
    import probe

    expected: bytes | None = None
    for label, policy, target in build_native_probes(folder, env):
        output = probe.execute([target / "probe"], target / "run", env=env)
        if expected is None:
            expected = output
        probe.same(expected, output, label, target)
        policy_cases(target, label, policy, env)
    if expected is None or b"CLOCK exception-snapshot-cleanup true" not in expected:
        raise RuntimeError("clock native comparison did not run")


def prepare(
    scenario: Scenario,
    binaries: dict[str, Path],
    builds: dict[str, Path],
    out: Path,
    timeout: int,
    env: dict[str, str],
    result: Result,
) -> Scenario:
    if "clocks" not in scenario:
        return scenario
    folder = out / scenario["name"] / "input"
    normalized, _ = core.normalize(Path(scenario["save"]), folder / "source")
    scenario = {**scenario, "save": str(normalized)}
    native_probes(folder / "native", env)
    executables = prepared_console("clocks", adapter, binaries, builds, folder, env)
    saves = {role: folder / role / "fractions.sav" for role in executables}

    def capture(role: str) -> Scenario:
        console = [f'clocks_scenario capture "{saves[role]}"', "unpause"]
        return {**scenario, "console": console, "ticks": 1}

    runs = core.capture_pair(
        capture,
        executables,
        builds,
        folder,
        timeout,
        env,
    )
    traces = {}
    for role, run in runs.items():
        traces[role] = [line for line in run["log"] if line.startswith("CLOCK ")]
        if (
            run["exit"]
            or not saves[role].is_file()
            or "CLOCK saved-fractions true" not in traces[role]
        ):
            raise RuntimeError(f"{role}: clock capture failed")
    differences = core.compare_saves(
        saves["reference"],
        saves["candidate"],
        scenario["name"],
        10,
        core.empty_stats(),
    )
    if differences or traces["reference"] != traces["candidate"]:
        raise RuntimeError("clock capture state or trace differs")
    result["clocks_capture"] = traces
    return {
        **scenario,
        "executables": executables,
        "role_inputs": {role: {"save": str(save)} for role, save in saves.items()},
        "console": ["clocks_scenario inspect", "unpause"],
    }


def check(
    scenario: Scenario, run: core.Run, mode: core.Mode, role: core.Role, result: Result
) -> None:
    if "clocks" in scenario and "CLOCK reloaded-fractions true" not in run["log"]:
        result["problems"].append(f"{mode}: {role} clock reload observation missing")
