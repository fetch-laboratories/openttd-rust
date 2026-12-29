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
import shutil
import tempfile
from collections.abc import Mapping, Sequence
from dataclasses import asdict, dataclass, field
from pathlib import Path
from typing import Any, NotRequired

from . import community_ai, core
from .ledger import ledger
from .savegame import first_difference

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

    @property
    def content(self) -> list[str]:
        return [*self.ai, *self.game, *self.newgrf]


class Scenario(core.Scenario):
    world: str
    content: NotRequired[list[str]]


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
STEERED = {"command/18/*": 1}
# Every competitor of a grown world goes on building or ordering once the save is loaded; what
# its vehicles do shows only the orders of old.
AWAKE = {f"command/{company}/*": 3 for company in range(4)}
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
        # Permissive: clearing the site of its trees upsets every town around.
        "town_council_tolerance": 3,
        "disasters": "true",
    },
    "vehicle": {"never_expire_vehicles": "true"},
    "station": {"never_expire_airports": "true"},
}
FAVOURS = {f"work/town-action-{action}": 1 for action in range(8)}
AIRPORTS = {f"called/airport_{kind}": 1 for kind in (0, 1, 3, 4, 5, 7)}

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
        ai=scripts("ChooChoo", "RailwAI", "OpexAI", "ShipAI"),
        game=scripts("Production Booster"),
        newgrf=MODERN,
        settings={"difficulty": {"quantity_sea_lakes": 1}},
        promises=STEERED
        | {
            "moved/*/train": 5,
            "moved/*/roadveh": 30,
            "moved/*/aircraft": 5,
        }
        | AWAKE,
    ),
    # Heavy traffic: hundreds of road vehicles and trains, crashes, cargo with destinations.
    "busy-grown": World(
        climate="temperate",
        start=2005,
        seed=16,
        months=6,
        checked_months=1,
        grown_years=8,
        ai=scripts("ChooChoo", "KrakenAI2", "OpexAI", "SqualoAI"),
        game=scripts("City Controller"),
        settings={
            "difficulty": {"quantity_sea_lakes": 0, "vehicle_breakdowns": 1},
            "linkgraph": CARGODIST,
        },
        promises=STEERED
        | {"moved/*/train": 20, "moved/*/roadveh": 100}
        | TRANSFERS
        | AWAKE,
    ),
    # What no competitor does, done on purpose: `WorldTycoon` and `WorldDirector`.
    "everything": World(
        climate="temperate",
        start=2045,
        seed=1624,
        months=36,
        checked_months=6,
        ai=scripts("WorldTycoon"),
        game=scripts("WorldDirector"),
        newgrf={"Road Hog (Buses, Trucks, Trams)": ""},
        settings=EVERYTHING,
        promises=FAVOURS
        | AIRPORTS
        | {f"moved/rail/{kind}": 1 for kind in ("RAIL", "ELRL", "MONO", "MGLV")}
        | {"moved/articulated_roadveh": 1, "moved/helicopter": 2, "subsidy_won": 1}
        | {
            "work/tram": 1,
            "work/convert": 1,
            "work/replace": 1,
            "work/crossing": 1,
            "work/goal-reached": 1,
        },
    ),
    "everything-modern": World(
        climate="arctic",
        start=2005,
        seed=22,
        months=24,
        checked_months=3,
        ai=scripts("WorldTycoon"),
        game=scripts("WorldDirector"),
        newgrf=MODERN,
        # No upkeep: it would take the money that the works need.
        settings=EVERYTHING | {"economy": {"found_town": 2, "type": 0}},
        promises=FAVOURS
        | AIRPORTS
        | {
            "moved/rail/MTRO": 1,
            "moved/articulated_train": 3,
            "work/industries": 3,
            "work/crossing": 1,
            "work/object": 1,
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
        console=[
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


def ingredients(name: str, world: World) -> str:
    """A digest of all that the original's growing of a save depends on, in this repo."""
    record = asdict(world) | {"name": name}
    for ordered in ("ai", "game", "newgrf"):  # In the order that the game starts them.
        record[ordered] = list(getattr(world, ordered).items())
    for changeable in ("months", "checked_months", "promises"):
        del record[changeable]
    used = set(world.content)
    record["reference"] = json.loads(
        (core.ROOT / "migration/baseline.json").read_text()
    )["commit"]
    record["packages"] = sorted(
        package.sha256 for package in community_ai.named(used - OWN_SCRIPTS.keys())
    )
    return hashlib.sha256(json.dumps(record, sort_keys=True).encode()).hexdigest()


def scenarios(soak: bool) -> list[Scenario]:
    found = []
    for name, world in WORLDS.items():
        played = scenario(name, world, 120 if soak else None)
        if world.grown_years:
            # The save holds the settings, the scripts' names and state, and the add-ons.
            played["kind"] = "save"
            played["save"] = str(grown_save(name))
            played["console"] = played["console"][-1:]
            played["settings"] = {}
        found.append(played)
    return found


def prepare(scenario: Scenario, job: core.Job, result: core.Result) -> Scenario:
    if scenario["kind"] != "save":
        return scenario
    name = scenario["world"]
    recorded = json.loads(grown_save(name).with_suffix(".json").read_text())
    if recorded["ingredients"] != ingredients(name, WORLDS[name]):
        raise RuntimeError(
            f"world {name} changed since its save was grown; grow it again"
        )
    path, record = core.normalize(
        Path(scenario["save"]), job.out / scenario["name"] / "input"
    )
    if record["source_sha256"] != recorded["sha256"]:
        raise RuntimeError(f"the save of world {name} differs from its record")
    return {**scenario, "save": str(path)}


def install_content(content: Sequence[str], run_dir: Path) -> None:
    """The scripts and add-ons of these names, where a run's game searches them."""
    community_ai.install([name for name in content if name not in OWN_SCRIPTS], run_dir)
    for name in OWN_SCRIPTS.keys() & set(content):
        folder = OWN_SCRIPTS[name]
        shutil.copytree(
            core.ROOT / "tools" / folder, run_dir / folder.rsplit("-", 1)[1] / folder
        )


def install(scenario: Mapping[str, Any], run_dir: Path) -> None:
    if "world" not in scenario:
        return
    install_content(scenario["content"], run_dir)
    # The harness compares every save of this name, so a plain game has checkpoints too.
    for month in range(1, scenario["ticks"] // month_ticks(1) + 2):
        (run_dir / f"month-{month:03}.scr").write_text(
            (f"save autosave/dmp_cmds_month_{month:03}\n" if month > 1 else "")
            + f"schedule on-next-calendar-month month-{month + 1:03}.scr\n"
        )


def game_args(scenario: Mapping[str, Any]) -> list[str]:
    # `desync=1` logs each command a script or company sends, at no cost.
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


def check(
    scenario: Mapping[str, Any],
    run: core.Run,
    mode: core.Mode,
    role: core.Role,
    result: core.Result,
) -> None:
    """The original keeps the world's promises; the comparison covers the candidate."""
    if "world" not in scenario or role != "reference":
        return
    result["problems"] += deaths(run)
    if not run["trace"]:
        # Two missing logs would compare equal.
        result["problems"].append(f"{mode}: no command log")
    # What a grown save already holds is no event of this run.
    source = [Path(scenario["save"])] if "save" in scenario else []
    start = (
        calendar(core.save_moment(source[0])[0])
        if source
        else datetime.date(WORLDS[scenario["world"]].start, 1, 1)
    )
    result["problems"] += unsaved(start, run["snapshots"])
    if mode != "plain":
        return
    happened = ledger([*source, *run["snapshots"]], run["trace"], run["log"])
    core.findings(result)["ledger"] = happened
    result["problems"] += broken(WORLDS[scenario["world"]].promises, happened)


def calendar(date: int) -> datetime.date:
    """The day of a date of the game, whose year 0 is a leap year of its own."""
    return datetime.date.fromordinal(date - 365)


def unsaved(start: datetime.date, snapshots: Sequence[Path]) -> list[str]:
    """Each month's first day has its save, up to the save at exit."""
    end = calendar(core.save_moment(snapshots[-1])[0])
    months = 12 * (end.year - start.year) + end.month - start.month
    expected = {f"dmp_cmds_month_{month:03}.sav" for month in range(2, months + 2)}
    missing = expected - {path.name for path in snapshots}
    return [f"no monthly save {name}" for name in sorted(missing)[:3]]


# What the game logs when a script ends, or when it plays another in place of one that a
# save names; it goes on in both cases.
DEATHS = ("died unexpectedly", "Your script made an error", "is no longer available")


def deaths(run: core.Run) -> list[str]:
    return [
        f"script failed: {line}"
        for line in run["log"]
        if any(death in line for death in DEATHS)
    ][:3]


def alone(name: str, world: World, months: int) -> tuple[core.Run, dict[str, int]]:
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
    output = core.ROOT / ".local/worlds"
    output.mkdir(parents=True, exist_ok=True)
    folder = Path(tempfile.mkdtemp(prefix=f"{name}-", dir=output))
    played = scenario(name, world, months)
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
    return run, ledger(run["snapshots"], run["trace"], run["log"])


def twice(name: str, months: int) -> tuple[core.Run, dict[str, int]]:
    """The original plays a world twice at once, and must do the same both times. A script
    that reads the clock does not, nor does one whose tables have objects for keys: the
    script engine files those by their address."""
    with concurrent.futures.ThreadPoolExecutor() as pool:
        plays = [pool.submit(alone, name, WORLDS[name], months) for _ in range(2)]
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
    run, happened = twice(name, 12 * world.grown_years)
    problems = deaths(run) + broken(world.promises, happened)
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
    for name in args.names:
        world = WORLDS[name]
        if args.action == "grow":
            grow(name)
            continue
        run, happened = twice(name, args.months or world.months)
        print(f"{name}: exit {run['exit']} after {run['seconds']} s in {run['dir']}")
        print(json.dumps(happened, indent=1))
        for problem in broken(world.promises, happened) + deaths(run):
            print("  " + problem)


if __name__ == "__main__":
    main()
