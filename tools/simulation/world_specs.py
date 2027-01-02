"""Pure-data world definitions and grown-save integrity verification."""

import hashlib
import json
from collections.abc import Iterable, Mapping
from dataclasses import asdict, dataclass, field
from typing import Any

from . import community_ai, core
from .community_ai import OWN_SCRIPTS, grown_save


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
    # Loads its own save of the first day of this month, and plays the rest from there.
    load_month: int = 0
    promises: Mapping[str, int] = field(default_factory=dict)
    # Promises that must hold inside the `desync=3` `checked_months` run (`snapshots` mode).
    checked_promises: Mapping[str, int] = field(default_factory=dict)

    @property
    def content(self) -> list[str]:
        return [*self.ai, *self.game, *self.newgrf]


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
# Road vehicles and trams, one of each articulated, and towns that grow by themselves: only
# four or five do when `town_growth_rate` is off and the director alone expands them.
STREETS = {
    "moved/road/ROAD": 2,
    "moved/tram/ELRL": 1,
    "moved/articulated_road": 1,
    "moved/articulated_tram": 1,
    "town_grown": 7,
}
# The first call of the only ship is in the east, beyond both locks and the aqueduct.
WATERWAY = {
    "built/canal": 7,
    "built/lock": 6,
    "built/aqueduct": 2,
    "built/ship_depot": 4,
    "called/ship": 1,
    "removed/canal": 1,
    "removed/lock": 3,
    "removed/ship_depot": 2,
}
# The bus has no other way, and half of it is the tunnel. A train is in its short one so seldom
# that a save may never find it there.
TUNNELS = {"built/rail_tunnel": 2, "built/road_tunnel": 2, "used/road_tunnel": 1}
PRE_SIGNALS = {f"built/signal_{kind}": 1 for kind in ("entry", "exit", "combo")}
# What both scripts do once a save is loaded: each goes on from the number it had saved and does
# the work that the save interrupted (`convert`) or that needs what they knew (the others).
# Turn 5 is `convert`: an earlier load interrupts less, and after a later one it does not come.
GOES_ON = {
    "after_load/interrupted_turn/ai0": 5,
    "after_load/turns/ai0": 1,
    "after_load/turns/game0": 1,
    "after_load/action_command/0/ConvertRail": 1,
    "after_load/action_command/18/*": 1,
    "after_load/work/convert": 1,
    "after_load/work/page": 1,
}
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
            "called/aircraft": 5,
            "called/airport_1": 1,
            "called/airport_5": 1,
            "animated/custom_airport_tile": 1,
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
        # In the middle of `convert`, and between `close-waterway` and `open-waterway`.
        load_month=3,
        ai={"WorldTycoon": "landscape=1"},
        game=scripts("WorldDirector"),
        newgrf={"Road Hog (Buses, Trucks, Trams)": ""},
        # A soak passes the default end year, 2050. Closing its chart at exit opens the
        # high scores, on which the original asserts that no window is left.
        settings=EVERYTHING | {"game_creation": {"ending_year": 0}},
        promises=FAVOURS
        | AIRPORTS
        | STREETS
        | WATERWAY
        | TUNNELS
        | PRE_SIGNALS
        | {f"moved/rail/{kind}": 1 for kind in ("RAIL", "ELRL", "MONO", "MGLV")}
        | {
            "moved/helicopter": 2,
            "subsidy_won": 1,
            "transferred": 1,
        }
        | {
            "moved/0/ship": 1,
            "used/lock": 1,
            "used/aqueduct": 1,
            "rebuilt/canal": 1,
            "rebuilt/lock": 3,
            "rebuilt/ship_depot": 2,
        }
        | GOES_ON
        | {
            "after_load/turns/ai0": 80,
            "after_load/turns/game0": 30,
            "after_load/action_command/0/*": 100,
            "after_load/action_command/18/*": 100,
            "after_load/work/open-waterway": 1,
            "after_load/work/close-waterway": 1,
            "after_load/work/town": 3,
        }
        # A signal changes only for the trains that pass.
        | {f"changed/signal_{kind}": 1 for kind in ("entry", "exit", "combo")}
        | {
            "work/tram": 1,
            "work/tram-dead-end": 1,
            "work/reserve-convert": 1,
            "work/convert": 1,
            "work/replace": 1,
            "work/crossing": 1,
            "work/depot": 1,
            "work/restart": 1,
            "work/engines": 1,
            "work/goal-reached": 1,
        },
        checked_promises=WATERWAY
        | TUNNELS
        | PRE_SIGNALS
        | GOES_ON
        | {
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
        ai={"WorldTycoon": "freight=8"},  # The number of iron ore in this economy.
        game=scripts("WorldDirector"),
        # The one station set known to answer `AIRail.BuildNewGRFRailStation`.
        newgrf=MODERN | {"Industrial Stations Renewal": ""},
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
        | STREETS
        | {
            "moved/rail/MTRO": 1,
            "moved/articulated_train": 3,
            "moved/helicopter": 2,
            "subsidy_won": 1,
            "transferred": 1,
            "work/industries": 3,
            # Both of every line but the first, and seven different ones among them.
            "custom_station/4A430002": 8,
            "custom_station_kind/4A430002": 7,
            # Iron ore, which only the steel mill beside the mine is given, and steel from it.
            "delivered/0/8": 500,
            "fed/8": 1,
            "processed/8": 1,
            "work/crossing": 1,
            "work/object": 1,
            "work/convert": 1,
            "work/replace": 1,
            "work/depot": 1,
            "work/restart": 1,
            "work/engines": 1,
        },
        checked_promises={
            "custom_station/4A430002": 8,
            "custom_station_kind/4A430002": 7,
            "work/crossing": 1,
            "work/object": 1,
            "work/depot": 1,
            "work/replace": 1,
            "work/restart": 1,
            "work/convert": 1,
        },
    ),
}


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
    if not world.load_month:  # Newer than the grown saves, which no load made.
        del record["load_month"]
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
