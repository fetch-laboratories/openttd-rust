"""Whole games as people play them, compared from their first tick to their last.

Each world is one map with the scripts, add-ons, settings and years that make it worth
playing, and with `promises`: what must happen in it while it runs, counted by `ledger`
on the original. A world that stops keeping a promise fails, whatever the comparison
says: a script that died compares equal in both games.

    python3 -m tools.simulation.worlds audition NAME [--months N]   # the original alone, twice
    python3 -m tools.simulation.worlds grow NAME                    # write its save, played twice too
"""

import argparse
import concurrent.futures
import datetime
import fnmatch
import hashlib
import json
import lzma
import math
import re
import tempfile
from collections.abc import Mapping, Sequence
from pathlib import Path
from typing import Any, NotRequired

from . import community_ai, core
from .community_ai import grown_save, install_content
from .ledger import ledger, moment
from .savegame import first_difference, read_save, rows
from .world_specs import (
    WORLDS as WORLDS,
)
from .world_specs import (
    World as World,
)
from .world_specs import (
    ingredients as ingredients,
)
from .world_specs import (
    own_script_hashes as own_script_hashes,
)
from .world_specs import (
    verify_grown_save as verify_grown_save,
)

YEAR = 365 * core.TICKS_PER_DAY


class Scenario(core.Scenario):
    world: str
    content: NotRequired[list[str]]
    start_scripts: NotRequired[list[str]]
    load_month: NotRequired[int]


def month_ticks(months: int) -> int:
    return months * 31 * core.TICKS_PER_DAY


def scenario(name: str, world: World, months: int | None = None) -> Scenario:
    """The world played from its seed, whatever `grown_years` says."""
    settings: dict[str, dict[str, Any]] = {
        "game_creation": {"landscape": world.climate, "starting_year": world.start},
    }
    for section, values in world.settings.items():
        settings.setdefault(section, {}).update(values)
    if world.newgrf:
        settings["newgrf"] = {
            community_ai.member(grf): parameters
            for grf, parameters in world.newgrf.items()
        }
    if world.game:
        # The game reads an unquoted name up to its first space, and starts no script.
        settings["game_scripts"] = {
            f'"{script}"': parameters for script, parameters in world.game.items()
        }
    played = world.months if months is None else months
    result = Scenario(
        name=f"world-{name}",
        kind="generate",
        world=name,
        seed=world.seed,
        map_log2=world.map_log2,
        land_generator=1,
        ticks=month_ticks(played),
        checked_ticks=month_ticks(min(world.checked_months, played)),
        content=world.content,
        start_scripts=[
            *(
                f'start_ai "{script}" {parameters}'.strip()
                for script, parameters in world.ai.items()
            ),
            "exec month-001.scr",
        ],
        settings=settings,
    )
    if world.load_month:
        result["load_month"] = world.load_month
    return result


def reload_scenario(name: str, world: World, months: int | None = None) -> Scenario:
    """The scenario that actually runs for `name` (loading its grown save if grown)."""
    played = scenario(name, world, months)
    if world.grown_years:
        # The save holds the settings, the scripts' names and state, and the add-ons.
        played["kind"] = "save"
        played["save"] = str(grown_save(name))
        played["start_scripts"] = played["start_scripts"][-1:]
        played["settings"] = {}
    return played


def scenarios(soak: bool) -> list[Scenario]:
    return [
        reload_scenario(name, world, 120 if soak else None)
        for name, world in WORLDS.items()
    ]


def prepare(scenario: Scenario, job: core.Job, result: core.Result) -> Scenario:
    if scenario["kind"] != "save":
        return scenario
    name = scenario["world"]
    path, record = core.normalize(
        Path(scenario["save"]), job.out / scenario["name"] / "input"
    )
    verify_grown_save(name, record["source_sha256"])
    return {**scenario, "save": str(path)}


def monthly_script_count(ticks: int) -> int:
    """Upper bound on calendar month scripts needed to cover `ticks` (28-day months)."""
    return math.ceil(ticks / (28 * core.TICKS_PER_DAY)) + 2


def install(scenario: Mapping[str, Any], run_dir: Path) -> None:
    if "world" not in scenario:
        return
    install_content(scenario["content"], run_dir)
    # Capture in-game console output from startup (before NewGRF activation and start_ai)
    # and write game_start.scr here so both scripts share the same scripts/ folder.
    scripts_dir = run_dir / "scripts"
    scripts_dir.mkdir(exist_ok=True)
    console_path = str(run_dir / "console.log").replace('"', r"\"")
    startup = [f'script "{console_path}"']
    start_scripts = scenario.get("start_scripts", [])
    load_month = scenario.get("load_month")
    if load_month:
        # The game plays game_start.scr after a load too, where it would start the scripts
        # and the months again. So that only calls an alias, which changes with the load.
        write_script(run_dir / "new-game.scr", start_scripts)
        startup.append('alias on-start "exec new-game.scr"')
        start_scripts = ["on-start"]
    write_script(scripts_dir / "autoexec.scr", startup)
    if start_scripts:
        write_script(scripts_dir / "game_start.scr", start_scripts)
    # The harness compares every save of this name, so a plain game has checkpoints too.
    for month in range(1, monthly_script_count(scenario["ticks"]) + 1):
        save = f"dmp_cmds_month_{month:03}"
        lines = [f"save autosave/{save}"] if month > 1 else []
        lines.append(f"schedule on-next-calendar-month month-{month + 1:03}.scr")
        if month == load_month:
            # The schedule is no part of a game and outlives the load.
            lines += ['alias on-start "echo loaded"', "cd autosave", f"load {save}.sav"]
        write_script(run_dir / f"month-{month:03}.scr", lines)


def write_script(path: Path, lines: Sequence[str]) -> None:
    path.write_text("".join(f"{line}\n" for line in lines))


def game_args(scenario: Mapping[str, Any]) -> list[str]:
    # `desync=1` logs each command a script or company sends, at no cost; grf=0 already logs missing/disabled GRFs.
    return ["-d", "script=4,desync=1"] if "world" in scenario else []


def broken(promises: Mapping[str, int], happened: Mapping[str, int]) -> list[str]:
    """Each promise the game did not keep. `*` in a promise adds up every match."""
    problems = []
    for promise, least in promises.items():
        count = sum(
            n for name, n in happened.items() if fnmatch.fnmatchcase(name, promise)
        )
        if count < least:
            problems.append(f"promised {least} {promise}, had {count}")
    return problems


GRF_ERRORS = (
    "NewGRF file is missing",
    "maximum number of non-static GRFs has been reached",
    "has returned a fatal error:",
    "has returned an error:",
    "Missing NewGRF file(s) have been disabled",
    "Compatible NewGRF(s) loaded for missing files",
    "Too many NewGRFs are loaded",
    "contains a corrupt sprite.",
)


def console_lines(run: core.Run) -> list[str]:
    """Lines written to the in-game console log opened by `scripts/autoexec.scr`."""
    run_dir = run.get("dir")
    if not run_dir:
        return []
    path = Path(run_dir) / "console.log"
    return path.read_text(errors="replace").splitlines() if path.is_file() else []


def console_problems(run: core.Run) -> list[str]:
    """Fail if `scripts/autoexec.scr` was installed but no console log was written."""
    run_dir = run.get("dir")
    if not run_dir:
        return []
    root = Path(run_dir)
    if (root / "scripts/autoexec.scr").is_file() and not (
        root / "console.log"
    ).is_file():
        return ["no console log written by autoexec.scr"]
    return []


def last_save(snapshots: Sequence[Path]) -> Path:
    """The latest save by its game time: their names do not sort by it."""
    return max(snapshots, key=moment)


def newgrf_problems(world: World, run: core.Run) -> list[str]:
    """Check NewGRF load/activation errors in stderr + console log and NGRF in exit save."""
    lines = [*run["log"], *console_lines(run)]
    problems = [
        f"newgrf error: {line}"
        for line in lines
        if ("NewGRF" in line and "not found" in line)
        or any(marker in line for marker in GRF_ERRORS)
    ][:3]
    if not run["snapshots"]:
        return problems
    packages = {p.name: p for p in community_ai.packages() if p.grf}
    expected = [
        (community_ai.member(grf).lower(), tuple(bytes.fromhex(packages[grf].md5)))
        for grf in world.newgrf
    ]
    loaded = [
        (row["filename"].lower(), tuple(row["ident.md5sum"]))
        for _, row in sorted(
            rows(read_save(last_save(run["snapshots"])), "NGRF").items()
        )
    ]
    if loaded != expected:
        problems.append(
            f"loaded NewGRFs {[name for name, _ in loaded]} differ from expected "
            f"{[name for name, _ in expected]}"
        )
    return problems


def check(
    scenario: Mapping[str, Any],
    run: core.Run,
    mode: core.Mode,
    role: core.Role,
    result: core.Result,
) -> None:
    """Both roles must pass console/script/NewGRF health checks; the original keeps
    the world's promises while comparison covers the candidate."""
    if "world" not in scenario:
        return
    world = WORLDS[scenario["world"]]
    health = console_problems(run) + deaths(run) + newgrf_problems(world, run)
    result["problems"] += (
        [f"{mode}: {role}: {problem}" for problem in health]
        if role != "reference"
        else health
    )
    if role != "reference":
        return
    if not run["trace"]:
        # Two missing logs would compare equal.
        result["problems"].append(f"{mode}: no command log")
    # What a grown save already holds is no event of this run.
    source = [Path(scenario["save"])] if "save" in scenario else []
    start = (
        calendar(core.save_moment(source[0])[0])
        if source
        else datetime.date(world.start, 1, 1)
    )
    result["problems"] += unsaved(start, run["snapshots"])
    if mode == "snapshots":
        if world.checked_promises:
            happened = ledger([*source, *run["snapshots"]], run["trace"], run["log"])
            core.findings(result)["checked_ledger"] = happened
            result["problems"] += broken(world.checked_promises, happened)
        return
    if mode != "plain":
        return
    happened = ledger([*source, *run["snapshots"]], run["trace"], run["log"])
    core.findings(result)["ledger"] = happened
    result["problems"] += broken(world.promises, happened)


def calendar(date: int) -> datetime.date:
    """The day of a date of the game, whose year 0 is a leap year of its own."""
    return datetime.date.fromordinal(date - 365)


def unsaved(start: datetime.date, snapshots: Sequence[Path]) -> list[str]:
    """Each month's first day has its save, up to the save at exit."""
    if not snapshots:
        return ["no snapshots saved"]
    end = calendar(moment(last_save(snapshots))[0])
    months = 12 * (end.year - start.year) + end.month - start.month
    expected = {f"dmp_cmds_month_{month:03}.sav" for month in range(2, months + 2)}
    missing = expected - {path.name for path in snapshots}
    return [f"no monthly save {name}" for name in sorted(missing)[:3]]


# What the game logs when a script ends, fails to load, or is substituted; it goes on in each case.
DEATHS = (
    "died unexpectedly",
    "Your script made an error",
    "is no longer available",
    "was no longer found",
    "Failed to load the specified AI.",
    "Can't start a new AI",
    "No suitable AI found",
    "Fatal error",
    "Unable to load the script.",
    "Error compiling / running API compatibility script:",
    "had no AIs",
    "had no GameScript",
)
WORK_FAILED = re.compile(r"WORLD \S+ failed:")


def deaths(run: core.Run) -> list[str]:
    return [
        f"script failed: {line}"
        for line in (*run["log"], *console_lines(run))
        if any(death in line for death in DEATHS) or WORK_FAILED.search(line)
    ][:3]


def alone(
    name: str,
    world: World,
    months: int,
    *,
    reload: bool = False,
    folder: Path | None = None,
) -> tuple[core.Run, dict[str, int]]:
    """The original alone plays a world; what happened in it."""
    import migration

    from . import configuration

    configuration.configure(
        configuration.Configuration(
            common_local=migration.COMMON_LOCAL,
            reference=migration.REFERENCE,
            reference_build=migration.REFERENCE_BUILD,
            candidate_build=migration.CANDIDATE_BUILD,
            sanitize=False,
            memcheck=False,
        )
    )
    if folder is None:
        output = core.ROOT / ".local/worlds"
        output.mkdir(parents=True, exist_ok=True)
        folder = Path(tempfile.mkdtemp(prefix=f"{name}-", dir=output))
    played = (
        reload_scenario(name, world, months)
        if reload and world.grown_years
        else scenario(name, world, months)
    )
    binary = migration.REFERENCE_BUILD.resolve() / "openttd"
    plan = core.prepare_game(
        played,
        binary,
        binary.parent,
        folder / "game",
        14400,
        migration.environment(),
        False,
    )
    if name not in WORLDS:  # The hooks run only for registered scenarios.
        install(played, plan["dir"])
        plan["command"] += game_args(played)
    run = core.read_game(core.execute_game(plan))
    source = [Path(played["save"])] if "save" in played else []
    return run, ledger([*source, *run["snapshots"]], run["trace"], run["log"])


def twice(
    name: str,
    months: int,
    *,
    reload: bool = False,
    keep_folder: Path | None = None,
) -> tuple[core.Run, dict[str, int]]:
    """The original plays a world twice at once, and must do the same both times. A script
    that reads the clock does not, nor does one whose tables have objects for keys: the
    script engine files those by their address."""
    output = core.ROOT / ".local/worlds"
    output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix=f"{name}-", dir=output) as temp:
        first_dir = keep_folder if keep_folder is not None else Path(temp) / "first"
        second_dir = Path(temp) / "second"
        first_dir.mkdir(parents=True, exist_ok=True)
        second_dir.mkdir(parents=True, exist_ok=True)
        with concurrent.futures.ThreadPoolExecutor() as pool:
            plays = [
                pool.submit(
                    alone, name, WORLDS[name], months, reload=reload, folder=directory
                )
                for directory in (first_dir, second_dir)
            ]
            (run, happened), (again, _) = (play.result() for play in plays)
        if run["trace"] != again["trace"]:
            at, first, second = first_difference(run["trace"], again["trace"])
            raise SystemExit(
                f"{name}: the original differs from itself at line {at + 1} of its command "
                f"log: {first} -> {second}"
            )
        if len(run["snapshots"]) != len(again["snapshots"]):
            raise SystemExit(f"{name}: the original saves differently often")
        for save, other in zip(run["snapshots"], again["snapshots"], strict=True):
            if differences := core.compare_saves(save, other):
                raise SystemExit(
                    f"{name}: the original differs from itself in {save.name}: "
                    f"{differences[0]}"
                )
        return run, happened


def grow(name: str) -> None:
    """Let the original play a world for its `grown_years` and keep the save."""
    import migration

    world = WORLDS[name]
    output = core.ROOT / ".local/worlds"
    output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix=f"{name}-grow-", dir=output) as temp:
        run, happened = twice(
            name, 12 * world.grown_years, reload=False, keep_folder=Path(temp)
        )
        start = datetime.date(world.start, 1, 1)
        problems = (
            console_problems(run)
            + deaths(run)
            + newgrf_problems(world, run)
            + unsaved(start, run["snapshots"])
            + broken(world.promises, happened)
        )
        if run["exit"] != 0 or problems:
            raise SystemExit(f"exit {run['exit']}: {problems or run['log'][-3:]}")
        path = grown_save(name)
        raw = last_save(run["snapshots"]).read_bytes()
    packed = b"OTTX" + raw[4:8] + lzma.compress(raw[8:], preset=9 | lzma.PRESET_EXTREME)
    path.write_bytes(packed)
    record = {
        "reference_commit": migration.BASELINE["commit"],
        "command": f"python3 -m tools.simulation.worlds grow {name}",
        "ingredients": ingredients(name, world),
        "sha256": hashlib.sha256(packed).hexdigest(),
        "seconds": round(run["seconds"]),
        "ledger": happened,
    }
    path.with_suffix(".json").write_text(json.dumps(record, indent=1) + "\n")
    print(f"{path.name}: {len(packed)} bytes after {run['seconds']} s")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("audition", "grow"))
    parser.add_argument("names", nargs="+", choices=WORLDS)
    parser.add_argument(
        "--months", type=int, help="audition only; default: the world's"
    )
    args = parser.parse_args()
    output = core.ROOT / ".local/worlds"
    output.mkdir(parents=True, exist_ok=True)
    for name in args.names:
        world = WORLDS[name]
        if args.action == "grow":
            grow(name)
            continue
        reloading = world.grown_years > 0
        if reloading:
            verify_grown_save(name)
        with tempfile.TemporaryDirectory(
            prefix=f"{name}-audition-", dir=output
        ) as temp:
            run, happened = twice(
                name,
                args.months or world.months,
                reload=reloading,
                keep_folder=Path(temp),
            )
            start = (
                calendar(core.save_moment(grown_save(name))[0])
                if reloading
                else datetime.date(world.start, 1, 1)
            )
            problems = (
                broken(world.promises, happened)
                + console_problems(run)
                + deaths(run)
                + newgrf_problems(world, run)
                + unsaved(start, run["snapshots"])
            )
        print(f"{name}: exit {run['exit']} after {run['seconds']} s")
        print(json.dumps(happened, indent=1))
        for problem in problems:
            print("  " + problem)


if __name__ == "__main__":
    main()
