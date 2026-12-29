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
import shutil
import tempfile
from collections.abc import Iterable, Mapping, Sequence
from dataclasses import asdict, dataclass, field
from pathlib import Path
from typing import Any, NotRequired

from . import community_ai, core
from .ledger import ledger
from .savegame import first_difference, read_save, rows

YEAR = 365 * core.TICKS_PER_DAY
# This project's own scripts: their folder under tools/, named for the kind of script.
OWN_SCRIPTS = {"WorldTycoon": "world-tycoon-ai", "WorldDirector": "world-director-game"}


@dataclass(frozen=True)
class World:
    """One world; `ai`, `game` and `newgrf` name packages of the community manifest, whose
    scripts call themselves the same."""

    climate: str
    start: int
    seed: int
    months: int
    # A year runs nearly all the code that two years do, for half the time. The first
    # months are also played with `desync=3`, which checks each cache every tick and
    # finds paths without them, for several times the cost.
    checked_months: int = 2
    ai: Mapping[str, str] = field(default_factory=dict)  # Script -> its parameters.
    game: Mapping[str, str] = field(default_factory=dict)
    newgrf: Mapping[str, str] = field(default_factory=dict)
    map_log2: int = 8
    settings: Mapping[str, Mapping[str, Any]] = field(default_factory=dict)
    # Goes on from the save that `grow` made after this many years of the original.
    grown_years: int = 0
    promises: Mapping[str, int] = field(default_factory=dict)
    # Promises that must hold inside the `desync=3` `checked_months` run (`snapshots` mode).
    checked_promises: Mapping[str, int] = field(default_factory=dict)

    @property
    def content(self) -> list[str]:
        return [*self.ai, *self.game, *self.newgrf]


class Scenario(core.Scenario):
    world: str
    content: NotRequired[list[str]]
    start_scripts: NotRequired[list[str]]


def scripts(*names: str) -> dict[str, str]:
    return dict.fromkeys(names, "")


# Current sets of every kind, on top of each other as players use them.
MODERN = dict.fromkeys(
    (
        "FIRS Industries 5",
        "Iron Horse 4 (Trains)",
        "Road Hog (Buses, Trucks, Trams)",
        "Unsinkable Sam (Ships)",
        "Aircraftpack-2025 by Illusive",
        "OpenGFX+ Airports",
        "CHIPS Station Set 2",
        "Total Town Replacement Set",
        "OpenGFX+ Landscape",
        "Japan Style Objects Buildings",
    ),
    "",
)
# The company number of a game script's commands is that of no company (OWNER_DEITY).
STEERED = {"action_command/18/*": 1}
# Every competitor of a grown world goes on building or ordering once the save is loaded; what
# its vehicles do shows only the orders of old.
AWAKE = {f"action_command/{company}/*": 3 for company in range(4)}
# Cargo that changes vehicles on its way earns each of them a share.
TRANSFERS = {"transferred": 10}
ALIVE = {"moved/*/train": 1, "moved/*/roadveh": 10, "station_built": 15}
CARGODIST = {
    "distribution_pax": 2,
    "distribution_mail": 1,
    "distribution_default": 1,
    "recalc_interval": 4,
    "recalc_time": 16,
}
# What `WorldTycoon` needs: money for every engine and airport there ever was, flat land.
EVERYTHING = {
    # Upkeep makes a wrong count of anything built show in the accounts.
    "economy": {"found_town": 2, "infrastructure_maintenance": "true"},
    "difficulty": {
        "terrain_type": 0,
        "quantity_sea_lakes": 0,
        "max_loan": 2_000_000,
        # Very fast so `WorldTycoon` finishes building and runs cache-sensitive works inside `checked_months`.
        "competitor_speed": 4,
        # Permissive: clearing the site of its trees upsets every town around.
        "town_council_tolerance": 3,
        "disasters": "true",
    },
    "vehicle": {"never_expire_vehicles": "true"},
    "station": {"never_expire_airports": "true"},
}
FAVOURS = {f"work/town-action-{action}": 1 for action in range(8)}
AIRPORTS = {f"called/airport_{kind}": 1 for kind in range(9)}

# The settings differ on purpose: each value a game can have should be played somewhere.
WORLDS: dict[str, World] = {
    # Early engines, original acceleration, breakdowns, running costs that inflate.
    "temperate": World(
        climate="temperate",
        start=1955,
        seed=11,
        months=24,
        checked_months=2,
        ai=scripts("ChooChoo", "SqualoAI", "NoNoCAB", "ShipAI"),
        settings={
            "difficulty": {
                "quantity_sea_lakes": 1,
                "vehicle_breakdowns": 2,
                "disasters": "true",
            },
            "economy": {"inflation": "true", "infrastructure_maintenance": "true"},
            "vehicle": {
                "train_acceleration_model": 0,
                "roadveh_acceleration_model": 0,
                "road_side": 0,
            },
        },
        promises=ALIVE
        | {"moved/*/ship": 8, "broken_down/*": 10}
        | {f"income/{company}": 1 for company in range(4)},
    ),
    # Snow, food and coal on the roads; the original economy; cargo with destinations.
    "arctic": World(
        climate="arctic",
        start=1985,
        seed=12,
        months=12,
        checked_months=2,
        ai=scripts("LuDiAI AfterFix", "RailwAI", "SqualoAI", "ShipAI"),
        settings={
            "difficulty": {"quantity_sea_lakes": 1, "vehicle_breakdowns": 1},
            "economy": {"type": 0, "town_cargogen_mode": 0},
            "linkgraph": CARGODIST,
        },
        promises=ALIVE
        | TRANSFERS
        | {"moved/*/ship": 8, "linkgraph_job": 1}
        | {f"income/{company}": 1 for company in range(4)},
    ),
    # Desert, helicopters, a script that steers the towns, calendar and economy apart.
    "tropic": World(
        climate="tropic",
        start=1990,
        seed=13,
        months=18,
        checked_months=2,
        ai=scripts("ChooChoo", "KrakenAI2", "LuDiAI AfterFix", "HeliFerry"),
        game=scripts("Villages Is Villages"),
        settings={
            "difficulty": {"quantity_sea_lakes": 1, "vehicle_breakdowns": 0},
            "economy": {"timekeeping_units": 1},
            "linkgraph": CARGODIST | {"distribution_pax": 1},
            "vehicle": {"plane_speed": 1},
        },
        promises=ALIVE
        | STEERED
        | TRANSFERS
        | {"moved/helicopter": 5, "moved/*/aircraft": 10}
        | {f"income/{company}": 1 for company in range(4)},
    ),
    "toyland": World(
        climate="toyland",
        start=2000,
        seed=14,
        months=18,
        checked_months=2,
        ai=scripts("ChooChoo", "OpexAI", "WormAI", "CluelessPlus"),
        settings={
            "difficulty": {"quantity_sea_lakes": 0, "town_council_tolerance": 2},
            "economy": {"type": 2, "town_layout": 4, "town_growth_rate": 3},
            "vehicle": {"freight_trains": 3, "wagon_speed_limits": "false"},
        },
        promises=ALIVE
        | {"moved/rail/MONO": 1, "moved/*/aircraft": 5}
        | {f"income/{company}": 1 for company in range(4)},
    ),
    # Current add-ons and a script that rewards industries for good service, years on: full
    # networks, old vehicles, loaded scripts and add-ons.
    "modern-grown": World(
        climate="temperate",
        start=1975,
        seed=21,
        months=6,
        checked_months=1,
        grown_years=12,
        ai=scripts("KrakenAI2", "RailwAI", "OpexAI", "SqualoAI"),
        game=scripts("Production Booster"),
        newgrf=MODERN,
        settings={"difficulty": {"quantity_sea_lakes": 1}},
        promises=AWAKE
        | STEERED
        | {
            "moved/*/train": 5,
            "moved/*/roadveh": 30,
            "moved/*/ship": 3,
            "moved/*/aircraft": 5,
        }
        | TRANSFERS,
    ),
    # Heavy traffic: hundreds of road vehicles and trains, crashes, cargo with destinations.
    "busy-grown": World(
        climate="temperate",
        start=2005,
        seed=16,
        months=6,
        checked_months=1,
        grown_years=8,
        ai=scripts("RailwAI", "KrakenAI2", "OpexAI", "SqualoAI"),
        game=scripts("City Controller"),
        settings={
            "difficulty": {"quantity_sea_lakes": 0, "vehicle_breakdowns": 1},
            "linkgraph": CARGODIST,
        },
        promises=AWAKE
        | STEERED
        | {
            "moved/*/train": 20,
            "moved/*/roadveh": 100,
            "moved/*/aircraft": 10,
        }
        | TRANSFERS,
    ),
    # What no competitor does, done on purpose: `WorldTycoon` and `WorldDirector`.
    "everything": World(
        climate="temperate",
        start=2045,
        seed=1624,
        months=36,
        checked_months=2,
        ai=scripts("WorldTycoon"),
        game=scripts("WorldDirector"),
        newgrf={"Road Hog (Buses, Trucks, Trams)": ""},
        settings=EVERYTHING,
        promises=FAVOURS
        | AIRPORTS
        | {f"moved/rail/{kind}": 1 for kind in ("RAIL", "ELRL", "MONO", "MGLV")}
        | {
            "moved/articulated_roadveh": 1,
            "moved/helicopter": 2,
            "subsidy_won": 1,
            "transferred": 1,
        }
        | {
            "work/tram": 1,
            "work/convert": 1,
            "work/replace": 1,
            "work/crossing": 1,
            "work/depot": 1,
            "work/restart": 1,
            "work/engines": 1,
            "work/goal-reached": 1,
        },
        checked_promises={
            "work/crossing": 1,
            "work/depot": 1,
            "work/replace": 1,
            "work/restart": 1,
            "work/convert": 1,
        },
    ),
    "everything-modern": World(
        climate="arctic",
        start=2005,
        seed=22,
        months=24,
        checked_months=2,
        ai=scripts("WorldTycoon"),
        game=scripts("WorldDirector"),
        newgrf=MODERN,
        settings=EVERYTHING
        | {
            "economy": {
                "found_town": 2,
                "type": 0,
                "infrastructure_maintenance": "true",
            }
        },
        promises=FAVOURS
        | AIRPORTS
        | {
            "moved/rail/MTRO": 1,
            "moved/articulated_train": 3,
            "moved/helicopter": 2,
            "transferred": 1,
            "work/industries": 3,
            "work/crossing": 1,
            "work/object": 1,
            "work/convert": 1,
            "work/replace": 1,
            "work/depot": 1,
            "work/restart": 1,
            "work/engines": 1,
        },
        checked_promises={
            "work/crossing": 1,
            "work/object": 1,
            "work/depot": 1,
            "work/replace": 1,
            "work/restart": 1,
            "work/convert": 1,
        },
    ),
}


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
    return Scenario(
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


def grown_save(name: str) -> Path:
    return core.ROOT / f"migration/saves/world-{name}.sav"


def own_script_hashes(names: Iterable[str]) -> dict[str, list[list[str]]]:
    """Sorted relative path + SHA-256 of every source file of each named own script."""
    found: dict[str, list[list[str]]] = {}
    for script in sorted(set(names) & OWN_SCRIPTS.keys()):
        root = core.ROOT / "tools" / OWN_SCRIPTS[script]
        found[script] = [
            [
                path.relative_to(root).as_posix(),
                hashlib.sha256(path.read_bytes()).hexdigest(),
            ]
            for path in sorted(root.rglob("*"))
            if path.is_file()
        ]
    return found


def ingredients(name: str, world: World) -> str:
    """A digest of all that the original's growing of a save depends on, in this repo."""
    record = asdict(world) | {"name": name}
    for ordered in ("ai", "game", "newgrf"):  # In the order that the game starts them.
        record[ordered] = list(getattr(world, ordered).items())
    for changeable in ("months", "checked_months", "promises", "checked_promises"):
        del record[changeable]
    used = set(world.content)
    record["reference"] = json.loads(
        (core.ROOT / "migration/baseline.json").read_text()
    )["commit"]
    record["packages"] = sorted(
        [package.sha256, package.grf]
        for package in community_ai.named(used - OWN_SCRIPTS.keys())
    )
    if own := own_script_hashes(used):
        record["own_scripts"] = own
    return hashlib.sha256(json.dumps(record, sort_keys=True).encode()).hexdigest()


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


def verify_grown_save(name: str, source_sha256: str | None = None) -> dict[str, Any]:
    """Verify a grown save's record matches the world's ingredients and file hash."""
    path = grown_save(name)
    recorded = json.loads(path.with_suffix(".json").read_text())
    if recorded["ingredients"] != ingredients(name, WORLDS[name]):
        raise RuntimeError(
            f"world {name} changed since its save was grown; grow it again"
        )
    actual = source_sha256 or hashlib.sha256(path.read_bytes()).hexdigest()
    if actual != recorded["sha256"]:
        raise RuntimeError(f"the save of world {name} differs from its record")
    return recorded


def prepare(scenario: Scenario, job: core.Job, result: core.Result) -> Scenario:
    if scenario["kind"] != "save":
        return scenario
    name = scenario["world"]
    path, record = core.normalize(
        Path(scenario["save"]), job.out / scenario["name"] / "input"
    )
    verify_grown_save(name, record["source_sha256"])
    return {**scenario, "save": str(path)}


def install_content(content: Sequence[str], run_dir: Path) -> None:
    """The scripts and add-ons of these names, where a run's game searches them."""
    community_ai.install([name for name in content if name not in OWN_SCRIPTS], run_dir)
    for name in OWN_SCRIPTS.keys() & set(content):
        folder = OWN_SCRIPTS[name]
        shutil.copytree(
            core.ROOT / "tools" / folder, run_dir / folder.rsplit("-", 1)[1] / folder
        )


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
    (scripts_dir / "autoexec.scr").write_text(f'script "{console_path}"\n')
    if start_scripts := scenario.get("start_scripts"):
        (scripts_dir / "game_start.scr").write_text(
            "".join(f"{line}\n" for line in start_scripts)
        )
    # The harness compares every save of this name, so a plain game has checkpoints too.
    for month in range(1, monthly_script_count(scenario["ticks"]) + 1):
        (run_dir / f"month-{month:03}.scr").write_text(
            (f"save autosave/dmp_cmds_month_{month:03}\n" if month > 1 else "")
            + f"schedule on-next-calendar-month month-{month + 1:03}.scr\n"
        )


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
        for _, row in sorted(rows(read_save(run["snapshots"][-1]), "NGRF").items())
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
    end = calendar(core.save_moment(snapshots[-1])[0])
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
        raw = run["snapshots"][-1].read_bytes()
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
