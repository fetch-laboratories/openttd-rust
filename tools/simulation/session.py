"""Actual session entry comparisons, unsaved aliases and native exception phases."""

from pathlib import Path
from typing import NotRequired, cast

from . import core, landscape
from .console_adapter import console_adapter, link_target
from .game import cache_warnings
from .models import CANDIDATE_BOTH

STATES = (
    "normal",
    "paused",
    "frozen-calendar",
    "settings-live",
    "newgame",
    "restart",
    "reload-random",
    "editor",
    "settings-editor",
    "editor-heightmap",
    "reload-heightmap",
    "new-heightmap",
    "restart-heightmap",
    "load-scenario",
    "reload-scenario",
    "settings-editor-wallclock",
    "settings-editor-calendar",
    "missing-load",
    "partial-load",
    "play-scenario",
    "reload-save",
    "intro",
    "outer-editor",
    "final",
)


# Setting transitions in live, editor and menu modes (#587).
SETTING_CHECKS = (
    "settings-road-side-refused",
    "settings-dynamic-refused",
    "settings-height-live-refused",
    "settings-edges-live",
    "settings-percent",
    "settings-days",
    "settings-unknown",
    "settings-test-only",
    "settings-company-command",
    "settings-height-refused",
    "settings-height-editor",
    "settings-edges-freeform",
    "settings-edges-refused",
    "settings-edges-water",
    "settings-edges-void",
    "settings-wallclock-editor",
    "settings-timetable-refused",
    "settings-frozen",
    "settings-thawed",
    "settings-calendar-editor",
    "settings-timetable-calendar",
    "settings-editor-records",
    "settings-menu-minutes",
    "settings-menu-client",
    "settings-menu-calendar",
)

# settings.* branches the candidate's captured session must reach. Unreached (#156):
# edges_occupied (a ship or buoy on the northern border).
SETTING_WITNESSES = (
    "consists",
    "service_defaults",
    "service_vehicle",
    "service_type",
    "train_acceleration",
    "road_acceleration",
    "slope",
    "noise",
    "road_side_refused",
    "dynamic_refused",
    "height_refused",
    "catchment",
    "edges_void",
    "edges_water",
    "timekeeping_editor",
    "minutes_clamped",
    "command_refused",
    "command",
    "company_command",
)


def witness_environment(scenario: "Scenario", role: str) -> dict[str, str]:
    if scenario.get("witnesses") and role == "candidate":
        return core.WITNESS_ENVIRONMENT
    return {}


class Scenario(core.Scenario):
    session: bool
    partial: NotRequired[str]


class Result(core.Result, total=False):
    session_capture: dict[str, list[str]]


def scenarios(soak: bool) -> list[Scenario]:
    return [
        {
            "name": "session-lifecycle",
            "kind": "save",
            "session": True,
            "save": str(core.ROOT / "migration/saves/padhattan-ridge-2000.sav"),
            "ticks": 74 if soak else 1,
            "short_checkpoint": True,
        }
    ]


def adapter(build: Path, folder: Path, env: dict[str, str]) -> Path:
    return console_adapter(
        build,
        folder,
        env,
        core.ROOT / "tools/simulation/session-console.cpp",
        "session",
        # Game::GameLoop is Rust's in the candidate, whose probe rebinds the instance table.
        wraps=() if link_target(build) == "openttd-rust" else ("_ZN4Game8GameLoopEv",),
        native_test_support=True,
    )


def install(scenario: Scenario, run_dir: Path) -> None:
    if not scenario.get("session"):
        return
    # landscape.install reads only generation_probe.
    landscape.install(cast(landscape.Scenario, {"generation_probe": True}), run_dir)
    if partial := scenario.get("partial"):
        data = Path(partial).read_bytes()
        (run_dir / "partial.sav").write_bytes(data[: len(data) // 2])


def entry_observations(lines: list[str]) -> None:
    """Clock/RNG/credit fields distinguish skipping a phase from executing it."""
    rows = {
        parts[2]: tuple(map(int, parts[3:]))
        for line in lines
        if line.startswith("SESSION state ")
        if (parts := line.split())
    }
    before, normal, paused = (
        rows[key] for key in ("before-normal", "normal", "paused")
    )
    if normal[8] != before[8] + 1 or normal[11] <= before[11]:
        raise RuntimeError("normal entry did not advance ticks and landscaping credit")
    for field in (*range(3, 11), 12):
        if normal[field] != paused[field]:
            raise RuntimeError("paused entry advanced clocks, RNG or world")
    if paused[11] <= normal[11]:
        raise RuntimeError("paused entry did not accrue landscaping credit")
    if rows["modal-paused"][3:] != paused[3:] or rows["modal"][3:] != paused[3:]:
        raise RuntimeError("modal entry changed clocks, RNG, world or credit")
    if rows["before-editor"][3:9] != rows["editor"][3:9]:
        raise RuntimeError("editor entry advanced simulation clocks")


def compare_state(folder: Path, mode: str, state: str, name: str) -> None:
    """Both games' saves of one session state, which must be equal."""
    paths = [
        folder / role / f"states-{mode}" / f"{state}.sav"
        for role in ("reference", "candidate")
    ]
    if not all(path.is_file() for path in paths):
        raise RuntimeError(f"{mode}: missing {state} session save")
    differences = core.compare_saves(*paths, limit=10**6)
    if differences:
        raise RuntimeError(f"{mode}: {state} session state differs: {differences}")


def capture_trace(
    capture: core.Run,
    mode: str,
    role: str,
    states: Path,
    env: dict[str, str],
) -> list[str]:
    """Validate and normalize a desync session capture's command log."""
    if not capture["trace"]:
        raise RuntimeError(f"{mode}: {role} session capture has no command log")
    if env.get(CANDIDATE_BOTH) == "1" and (
        warnings := cache_warnings(capture["trace"])
    ):
        raise RuntimeError(f"{mode}: {role} session capture logged {warnings[0]!r}")
    return [line.replace(str(states), "<states>") for line in capture["trace"]]


def capture_mode(
    scenario: Scenario,
    executables: dict[str, Path],
    job: core.Job,
    folder: Path,
    snapshots: bool,
) -> tuple[dict[str, list[str]], dict[str, Path]]:
    """Run both roles' session captures for one mode and verify equality."""
    mode = "desync" if snapshots else "plain"
    captures: dict[str, list[str]] = {}
    traces: dict[str, list[str]] = {}
    saves: dict[str, Path] = {}
    for role in ("reference", "candidate"):
        states = folder / role / f"states-{mode}"
        states.mkdir(parents=True)
        setup: Scenario = {
            **scenario,
            "console": [f'session_scenario capture "{states}"', "unpause"],
        }
        capture = core.run_game(
            setup,
            executables[role],
            job.builds[role],
            folder / role / mode,
            job.timeout,
            {**job.env, **witness_environment(scenario, role)},
            snapshots,
        )
        # The load error a rejected save reports is part of the observation.
        lines = [
            line
            for line in capture["log"]
            if line.startswith(("SESSION ", "dbg: [sl:0] Game load failed"))
        ]
        captures[f"{mode}-{role}"] = lines
        if snapshots:
            traces[role] = capture_trace(capture, mode, role, states, job.env)
        required = {
            "clock-exception",
            "script-exception",
            "scan-request",
            "scan-busy",
            "scan-reentry",
            "scan-replacement",
            "missing-load",
            "partial-load",
            "landscaping-live-rates",
            "configured-dimensions-differ",
            "configured-dimensions-generated",
            "new-settings",
            "current-settings",
            "editor-owner",
            "heightmap-new-settings",
            *SETTING_CHECKS,
        }
        observed = {
            line.split()[2]
            for line in lines
            if line.startswith("SESSION check ") and line.endswith(" true")
        }
        if capture["exit"] or required - observed:
            raise RuntimeError(
                f"{mode}: {role} incomplete session evidence: exit {capture['exit']}, missing {required - observed}"
            )
        entry_observations(lines)
        if witness_environment(scenario, role):
            core.branch_witnesses(
                scenario, capture, role, "settings", SETTING_WITNESSES
            )
        if not snapshots:
            saves[role] = states / "final.sav"
    if captures[f"{mode}-reference"] != captures[f"{mode}-candidate"]:
        raise RuntimeError(f"{mode}: actual session entry observations differ")
    if snapshots and traces["reference"] != traces["candidate"]:
        raise RuntimeError(f"{mode}: actual session command logs differ")
    for state in STATES:
        compare_state(folder, mode, state, scenario["name"])
    return captures, saves


def prepare(scenario: Scenario, job: core.Job, result: Result) -> Scenario:
    if not scenario.get("session"):
        return scenario
    folder = job.out / scenario["name"] / "input"
    source, _ = core.normalize(Path(scenario["save"]), folder / "source")
    # Captures run before core sets "witnesses"; a distinct candidate counts branches.
    scenario = {
        **scenario,
        "save": str(source),
        "partial": str(source),
        "witnesses": job.binaries["candidate"] != job.binaries["reference"],
    }
    executables = job.prepared_console("session", adapter, folder)
    captures: dict[str, list[str]] = {}
    saves: dict[str, Path] = {}
    for snapshots in (False, True):
        mode_captures, mode_saves = capture_mode(
            scenario, executables, job, folder, snapshots
        )
        captures.update(mode_captures)
        saves.update(mode_saves)
    result["session_capture"] = captures
    return {
        **scenario,
        "executables": executables,
        "role_inputs": {role: {"save": str(save)} for role, save in saves.items()},
        "console": ["session_scenario inspect unused", "unpause"],
    }


def check(
    scenario: Scenario, run: core.Run, mode: core.Mode, role: core.Role, result: Result
) -> None:
    if scenario.get("session") and "SESSION check reload-mode true" not in run["log"]:
        result["problems"].append(f"{mode}: {role} session reload observation missing")
