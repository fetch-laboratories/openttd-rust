"""Actual session entry comparisons, unsaved aliases and native exception phases."""

import shutil
from pathlib import Path
from typing import NotRequired, cast

from . import core, landscape, legacy_saves, old_saves
from .console_adapter import console_adapter, link_target, prepared_console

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
    legacy_rejected: NotRequired[list[str]]
    oldloader: NotRequired[str]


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


def game_args(scenario: Scenario) -> list[str]:
    """The old loader's positions at every assertion point of its loads."""
    return ["-d", "oldloader=4"] if scenario.get("session") else []


def adapter(build: Path, folder: Path, env: dict[str, str]) -> Path:
    return console_adapter(
        build,
        folder,
        env,
        core.ROOT / "tools/simulation/session-console.cpp",
        "session",
        # Game::GameLoop is Rust's in the candidate: its instance frame raises there.
        wraps=(
            ("_ZN14ScriptInstance8GameLoopEv",)
            if link_target(build) == "openttd-rust"
            else ("_ZN4Game8GameLoopEv",)
        ),
    )


def install(scenario: Scenario, run_dir: Path) -> None:
    if not scenario.get("session"):
        return
    # landscape.install reads only generation_probe.
    landscape.install(cast(landscape.Scenario, {"generation_probe": True}), run_dir)
    if partial := scenario.get("partial"):
        data = Path(partial).read_bytes()
        (run_dir / "partial.sav").write_bytes(data[: len(data) // 2])
    legacy_saves.copy_rejected(scenario, run_dir)
    if old := scenario.get("oldloader"):
        shutil.copyfile(old, run_dir / Path(old).name)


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
    differences = core.compare_saves(*paths, name, 10**6, core.empty_stats())
    if state == old_saves.SESSION_LOAD:
        differences = old_saves.without_unset_engine_index(differences)
    if differences:
        raise RuntimeError(f"{mode}: {state} session state differs: {differences}")


def prepare(
    scenario: Scenario,
    binaries: dict[str, Path],
    builds: dict[str, Path],
    out: Path,
    timeout: int,
    env: dict[str, str],
    result: Result,
) -> Scenario:
    if not scenario.get("session"):
        return scenario
    folder = out / scenario["name"] / "input"
    source, _ = core.normalize(Path(scenario["save"]), folder / "source")
    # Old saves the original rejects, each loaded after the partial save.
    rejected = legacy_saves.rejected(folder) + old_saves.rejected(folder)
    # Captures run before core sets "witnesses"; a distinct candidate counts branches.
    scenario = {
        **scenario,
        "save": str(source),
        "partial": str(source),
        "legacy_rejected": [str(path) for path in rejected],
        "oldloader": str(old_saves.session_load(folder)),
        "witnesses": binaries["candidate"] != binaries["reference"],
    }
    executables = prepared_console("session", adapter, binaries, builds, folder, env)
    captures: dict[str, list[str]] = {}
    saves: dict[str, Path] = {}
    for snapshots in (False, True):
        mode = "desync" if snapshots else "plain"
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
                builds[role],
                folder / role / mode,
                timeout,
                {**env, **witness_environment(scenario, role)},
                snapshots,
            )
            # The load error a rejected save reports is part of the observation.
            lines = [
                line
                for line in capture["log"]
                if line.startswith(
                    ("SESSION ", "dbg: [sl:0] Game load failed", "dbg: [oldloader:")
                )
            ]
            captures[f"{mode}-{role}"] = lines
            required = {
                "clock-exception",
                "script-exception",
                "scan-request",
                "scan-busy",
                "scan-reentry",
                "scan-replacement",
                "missing-load",
                "partial-load",
                *(f"legacy-rejected-{path.stem}" for path in rejected),
                "old-missing-load",
                old_saves.SESSION_LOAD,
                f"{old_saves.SESSION_LOAD}-unpaused",
                f"{old_saves.SESSION_LOAD}-runs",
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
            if problems := old_saves.session_problems(lines):
                raise RuntimeError(f"{mode}: {role} old loads: {problems}")
            entry_observations(lines)
            if witness_environment(scenario, role):
                core.branch_witnesses(
                    scenario, capture, role, "settings", SETTING_WITNESSES
                )
            if mode == "plain":
                saves[role] = states / "final.sav"
        if captures[f"{mode}-reference"] != captures[f"{mode}-candidate"]:
            raise RuntimeError(f"{mode}: actual session entry observations differ")
        for state in (
            *STATES,
            *(f"legacy-rejected-{path.stem}" for path in rejected),
            "old-missing-load",
            old_saves.SESSION_LOAD,
        ):
            compare_state(folder, mode, state, scenario["name"])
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
