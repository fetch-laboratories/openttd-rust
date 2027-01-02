"""What happened in a game while it ran, read from its saves and command log.

A world that runs scripts and vehicles can pass a comparison while doing nothing: a
script dies, a company has no money, a reload stops everything. A ledger counts events
between the first and the last state, so nothing that an input save already holds counts.
"""

import datetime
import itertools
import re
from collections import Counter, defaultdict
from collections.abc import Iterable, Iterator, Mapping, Sequence
from pathlib import Path
from typing import Any

from .savegame import Chunks, iter_chunks, read_save, rows, uncompressed

KINDS = ("train", "roadveh", "ship", "aircraft")
COMMAND = re.compile(r"^cmd: [0-9a-f]+; [0-9a-f]+; ([0-9a-f]{2}); .*\(Cmd(\w+)\)$")
# Positive allowlist of gameplay-mutating commands (construction, fleet/orders,
# town/industry/subsidy/economy steering) that prove a script is actively playing;
# cosmetic/UI/bookkeeping commands (renames, signs, loans, settings, groups, goals,
# league tables, story pages, text labels) remain in `command/*` only.
ACTION_COMMANDS = frozenset(
    {
        # Rail construction and signaling
        "BuildRailroadTrack",
        "RemoveRailroadTrack",
        "BuildSingleRail",
        "RemoveSingleRail",
        "BuildTrainDepot",
        "BuildSingleSignal",
        "RemoveSingleSignal",
        "ConvertRail",
        "BuildSignalTrack",
        "RemoveSignalTrack",
        # Road construction
        "BuildLongRoad",
        "RemoveLongRoad",
        "BuildRoad",
        "BuildRoadDepot",
        "ConvertRoad",
        # Stations, airports, docks, waypoints, buoys
        "BuildAirport",
        "BuildDock",
        "BuildRailStation",
        "RemoveFromRailStation",
        "BuildRoadStop",
        "RemoveRoadStop",
        "OpenCloseAirport",
        "BuildRailWaypoint",
        "RemoveFromRailWaypoint",
        "BuildRoadWaypoint",
        "RemoveFromRoadWaypoint",
        "BuildBuoy",
        # Bridges, tunnels, water infrastructure
        "BuildBridge",
        "BuildTunnel",
        "BuildShipDepot",
        "BuildCanal",
        "BuildLock",
        # Landscaping, trees, objects
        "LandscapeClear",
        "ClearArea",
        "TerraformLand",
        "LevelLand",
        "PlantTree",
        "BuildObject",
        "BuildObjectArea",
        # Vehicle construction, fleet control, orders, timetables
        "BuildVehicle",
        "SellVehicle",
        "RefitVehicle",
        "SendVehicleToDepot",
        "CloneVehicle",
        "StartStopVehicle",
        "MassStartStopVehicle",
        "DepotSellAllVehicles",
        "DepotMassAutoReplace",
        "AutoreplaceVehicle",
        "MoveRailVehicle",
        "ForceTrainProceed",
        "ReverseTrainDirection",
        "TurnRoadVeh",
        "InsertOrder",
        "DeleteOrder",
        "ModifyOrder",
        "SkipToOrder",
        "OrderRefit",
        "CloneOrder",
        "MoveOrder",
        "ChangeTimetable",
        "BulkChangeTimetable",
        "SetVehicleOnTime",
        "AutofillTimetable",
        "SetTimetableStart",
        # Economy, towns, industries, subsidies, engine availability
        "FoundTown",
        "DoTownAction",
        "TownCargoGoal",
        "TownGrowthRate",
        "TownRating",
        "ExpandTown",
        "PlaceHouse",
        "BuildIndustry",
        "IndustrySetFlags",
        "IndustrySetExclusivity",
        "IndustrySetProduction",
        "CreateSubsidy",
        "BuyCompany",
        "GiveMoney",
        "WantEnginePreview",
        "EngineCtrl",
        "ChangeBankBalance",
        "SetCompanyMaxLoan",
    }
)
# What the project's own world scripts report about each thing they set out to do.
WORK = re.compile(r"WORLD (\S+) ok$")
FRONT, ARTICULATED = 1, 2  # Bits of a ground vehicle's subtype.
CRASHED = 0x80  # VehState::Crashed
NOBODY = 0xFF  # CompanyID::Invalid()
NO_ROAD = 63  # INVALID_ROADTYPE, for a tile without road or without tram track.
# TileType (`tile_type.h`), the upper half of a `MAPT` byte.
ROAD, STATION, WATER, INDUSTRY, TUNNELBRIDGE, OBJECT = 2, 5, 6, 8, 9, 10
AIRPORT_STATION = 1  # StationType::Airport.
ROAD_STATIONS = (2, 3, 8)  # StationType: Truck, Bus and RoadWaypoint.
NEW_AIRPORTTILE_OFFSET = 74  # First custom NewGRF airport tile ID (`airport.h`).
STATION_TILES = re.compile(rb"[\x50-\x5f]")
SIGNALS = re.compile(rb"[\x10-\x1f]")
# SignalType (`signal_type.h`).
SIGNAL_TYPES = ("block", "entry", "exit", "combo", "path", "one_way_path")
# A world that loads a save of its own (`World.load_month`), in its command and script logs.
LOADED = re.compile(r"load: (dmp_cmds_month_\d+\.sav)$")
SCRIPT_LOADED = "WORLD loaded ok"
# The number that this project's scripts save of what they have done: `WorldTycoon` of its
# turns, `WorldDirector` of its months. `ScriptInstance::SaveObject` writes the name as a
# string (1, its length) with its end, and the number as an integer (0, eight bytes).
TURNS = re.compile(rb"\x01[\x05\x06](?:turn|month)\0\0(.{8})", re.DOTALL)
# `WorldTycoon` also saves whether it was in the middle of that turn: a boolean (4), true.
IN_TURN = re.compile(rb"\x01\x08playing\0\x04\x01")
MADE_LATELY = re.compile(r"produced\[\d+\]/history\[[01]\]/production")
# What says that a vehicle is between the ends of a tunnel or a bridge, and its value then:
# `TRACK_BIT_WORMHOLE` and `RVSB_WORMHOLE`.
WORMHOLE = {
    "train": ("train[0]/track", 0x40),
    "roadveh": ("roadveh[0]/state", 0xFF),
    "ship": ("ship[0]/state", 0x40),
}
HOUSES = re.compile(rb"[\x30-\x3f]")
WATER_OR_TUNNELBRIDGE = re.compile(rb"[\x60-\x6f\x90-\x9f]")
MAY_BE_ON_CANAL = re.compile(rb"[\x50-\x6f\x80-\x8f\xa0-\xaf]")
WATER_TILES = {2: "lock", 3: "ship_depot"}  # WaterTileType
# Whether it is a bridge, and its TransportType. Other bridges are no event yet.
TUNNELBRIDGES = {
    (False, 0): "rail_tunnel",
    (False, 1): "road_tunnel",
    (True, 2): "aqueduct",
}


def economy_quarter(day: int, wallclock: bool) -> tuple[int, int]:
    """The (year, quarter 0..3) of an economy date (`TimerGameEconomy::ConvertDateToYMD`)."""
    if wallclock:
        return day // 360, (day % 360) // 90
    if day <= 365:
        return 0, min(3, max(0, day) // 91)
    date = datetime.date.fromordinal(day - 365)
    return date.year, (date.month - 1) // 3


def label(value: int) -> str:
    return value.to_bytes(4, "big").decode("latin-1")


def moment(path: Path) -> tuple[int, int, int]:
    """`save_moment` without reading what follows DATE, which is nearly all of a save: a
    world's saves are put in order several times."""
    chunks = iter_chunks(uncompressed(path.read_bytes()), path.name)
    date = next(chunk for name, chunk in chunks if name == "DATE")
    (row,) = rows({"DATE": date}, "DATE").values()
    return row["date"], row["date_fract"], row["tick_counter"]


def structures(chunks: Chunks) -> dict[str, set[int]]:
    """The tiles of each kind of waterway and tunnel (`water_map.h`, `tunnelbridge_map.h`)."""
    m1, m5 = chunks["MAPO"]["raw"], chunks["MAP5"]["raw"]
    found: defaultdict[str, set[int]] = defaultdict(set)
    for match in WATER_OR_TUNNELBRIDGE.finditer(chunks["MAPT"]["raw"]):
        tile = match.start()
        if match[0][0] >> 4 == TUNNELBRIDGE:
            name = TUNNELBRIDGES.get((m5[tile] > 0x7F, m5[tile] >> 2 & 3))
        elif m5[tile] >> 4:
            name = WATER_TILES.get(m5[tile] >> 4)
        else:  # WaterTileType::Clear, whose WaterClass is 1 for a canal.
            name = "canal" if m1[tile] >> 5 & 3 == 1 else None
        if name:
            found[name].add(tile)
    return found


def signals(chunks: Chunks) -> dict[tuple[int, int], tuple[str, int]]:
    """Each track with signals, as a tile and the half of its bits that the track uses: the
    type of its signals and which of them are green (`rail_map.h`)."""
    m2, m3, m4, m5 = (chunks[n]["raw"] for n in ("MAP2", "M3LO", "M3HI", "MAP5"))
    found = {}
    for match in SIGNALS.finditer(chunks["MAPT"]["raw"]):
        tile = match.start()
        if m5[tile] >> 6 != 1:  # RailTileType::Signals
            continue
        # `GetSignalType`: the lower and the right track use the upper half of the types
        # and the lower half of the signals, every other track the reverse.
        for half in (0, 1):
            present = m3[tile] >> (4 if half else 6) & 3
            if present:
                kind = SIGNAL_TYPES[m2[2 * tile + 1] >> 4 * half & 7]
                green = m4[tile] >> (4 if half else 6) & present
                found[tile, half] = (kind, green)
    return found


def houses(chunks: Chunks) -> Counter[int]:
    """How many tiles the houses of each town cover."""
    m2 = chunks["MAP2"]["raw"]
    return Counter(
        m2[2 * tile] << 8 | m2[2 * tile + 1]
        for tile in (match.start() for match in HOUSES.finditer(chunks["MAPT"]["raw"]))
    )


def custom_stations(
    stations: Mapping[int, Mapping[str, Any]],
) -> set[tuple[int, str, int]]:
    """Each station with the ID of each NewGRF that draws some of its tiles, written as
    in the set's documents, and the number of the station in that set. The save has the
    bytes of the ID in reverse; entry 0 is the default."""
    return {
        (
            number,
            row[name].to_bytes(4, "little").hex().upper(),
            row[name.removesuffix("grfid") + "localidx"],
        )
        for number, row in stations.items()
        if 0 < row["facilities"] < 64
        for name in row
        if name.startswith("speclist[") and name.endswith("/grfid") and row[name]
    }


def custom_airport_tile_frames(chunks: Chunks) -> dict[int, int]:
    """Animation frame (`MAP7`) of each custom NewGRF airport tile (`MAP5 >= 74`)."""
    m5, m6, m7 = (chunks[name]["raw"] for name in ("MAP5", "MAPE", "MAP7"))
    return {
        tile: m7[tile]
        for match in STATION_TILES.finditer(chunks["MAPT"]["raw"])
        if (m6[tile := match.start()] >> 3) & 0xF == AIRPORT_STATION
        and m5[tile] >= NEW_AIRPORTTILE_OFFSET
    }


class State:
    """The parts of one save that the ledger reads."""

    def __init__(self, path: Path) -> None:
        chunks: Chunks = read_save(path)
        self.vehicles = [
            (number, row)
            for number, row in rows(chunks, "VEHS").items()
            if row["type"] < 4
        ]
        self.companies = rows(chunks, "PLYR")
        self.towns = rows(chunks, "CITY")
        self.industries = rows(chunks, "INDY")
        self.stations = rows(chunks, "STNN")
        self.subsidies = rows(chunks, "SUBS")
        self.jobs = set(rows(chunks, "LGRJ"))
        # What the vehicles before the present one are owed for a packet of cargo.
        self.shares: dict[int, int] = {
            number: row["feeder_share"] for number, row in rows(chunks, "CAPA").items()
        }
        date = next(iter(rows(chunks, "DATE").values()))
        self.day: int = date["economy_date"]
        pats = next(iter(rows(chunks, "PATS").values()), {})
        wallclock = bool(pats.get("economy.timekeeping_units", 0))
        self.quarter: tuple[int, int] = economy_quarter(self.day, wallclock)
        self.railtypes = [
            label(row["label"]) for _, row in sorted(rows(chunks, "RAIL").items())
        ]
        self.roadtypes = [
            label(row["label"]) for _, row in sorted(rows(chunks, "ROTT").items())
        ]
        self.map = {
            name: chunks[name]["raw"]
            for name in ("MAPT", "MAPO", "M3HI", "MAP5", "MAPE", "MAP7", "MAP8")
        }
        self.custom_airport_tile_frames = custom_airport_tile_frames(chunks)
        self.structures = structures(chunks)
        self.signals = signals(chunks)
        # Every canal, those under a depot, a dock or the end of a lock included.
        self.canals = {
            match.start()
            for match in MAY_BE_ON_CANAL.finditer(chunks["MAPT"]["raw"])
            if self.on_canal(match.start())
        }
        self.houses = houses(chunks)
        self.scripts = {
            f"{name}{number}": bytes(body)
            for chunk, name in (("AIPL", "ai"), ("GSDT", "game"))
            for number, body in chunks[chunk]["elements"]
            if len(body) > 64
        }
        self.turns = {
            script: int.from_bytes(match[1], "big")
            for script, body in self.scripts.items()
            if (match := TURNS.search(body))
        }
        self.interrupted = {
            script: turn
            for script, turn in self.turns.items()
            if IN_TURN.search(self.scripts[script])
        }

    def railtype(self, tile: int) -> str:
        return self.railtypes[self.map["MAP8"][2 * tile + 1] & 0x3F]

    def on_canal(self, tile: int) -> bool:
        """Whether this tile is a canal or stands on one, which it leaves when it goes. The
        middle of a lock has a canal's class even on land, and `RemoveLock` clears it."""
        kind, m5 = self.map["MAPT"][tile] >> 4, self.map["MAP5"][tile]
        if kind == WATER and WATER_TILES.get(m5 >> 4) == "lock" and m5 >> 2 & 3 == 0:
            return False
        return (
            kind in (WATER, STATION, INDUSTRY, OBJECT)
            and self.map["MAPO"][tile] >> 5 & 3 == 1
        )

    def roadtype(self, tile: int) -> tuple[str, str] | None:
        """Whether a road vehicle on this tile is a "tram" or on the "road", and the label
        of the type under it. A save names neither for the vehicle, so a tile that has both
        tells nothing: None."""
        kind = self.map["MAPT"][tile] >> 4
        if not (  # MayHaveRoad: elsewhere these bits mean something else.
            kind == ROAD
            or (kind == STATION and self.map["MAPE"][tile] >> 3 & 15 in ROAD_STATIONS)
            or (kind == TUNNELBRIDGE and self.map["MAP5"][tile] >> 2 & 3 == 1)
        ):
            return None
        m8 = self.map["MAP8"][2 * tile] << 8 | self.map["MAP8"][2 * tile + 1]
        road, tram = self.map["M3HI"][tile] & 0x3F, m8 >> 6 & 0x3F
        if (road == NO_ROAD) == (tram == NO_ROAD):
            return None
        return (
            ("tram", self.roadtypes[tram])
            if road == NO_ROAD
            else ("road", self.roadtypes[road])
        )


def vehicle(row: Mapping[str, Any]) -> tuple[str, str]:
    """A vehicle's kind and the prefix of its common fields."""
    kind = KINDS[row["type"]]
    return kind, f"{kind}[0]/common[0]/"


def place(row: Mapping[str, Any]) -> tuple[str, int, int]:
    kind, prefix = vehicle(row)
    return kind, row[prefix + "x_pos"], row[prefix + "y_pos"]


def inside(kind: str, row: Mapping[str, Any]) -> bool:
    """Whether a vehicle is between the ends of a tunnel or a bridge."""
    field, wormhole = WORMHOLE.get(kind, ("", 0))
    return row.get(field) == wormhole


def heads(state: State) -> dict[int, tuple[str, Mapping[str, Any], str]]:
    """Each vehicle a player sees as one: its kind, fields and their prefix."""
    found = {}
    for number, row in state.vehicles:
        kind, prefix = vehicle(row)
        subtype = row[prefix + "subtype"]
        # A plane is 2 and a helicopter 0; their shadows and rotors are 4 and 6.
        if (
            subtype in (0, 2)
            if kind == "aircraft"
            else kind == "ship" or subtype & FRONT
        ):
            found[number] = (kind, row, prefix)
    return found


def delivered(
    before: Mapping[str, Any],
    after: Mapping[str, Any],
    *,
    turned: bool | None = None,
) -> tuple[Counter[int], int]:
    """Cargo and income a company gained between two saves at most a quarter apart."""

    def sums(row: Mapping[str, Any], period: str) -> list[int]:
        return [
            *row.get(f"{period}/delivered_cargo", ()),
            row.get(f"{period}/income", 0),
        ]

    old, new = sums(before, "cur_economy[0]"), sums(after, "cur_economy[0]")
    closed = sums(after, "old_economy[0]")
    if turned is None:
        turned = closed != sums(before, "old_economy[0]") and any(closed)
    gained = [
        max(0, c - a) + b if turned else b - a
        for a, b, c in zip(
            old, new, closed if len(closed) == len(new) else new, strict=True
        )
    ]
    return Counter({c: n for c, n in enumerate(gained[:-1]) if n > 0}), max(
        0, gained[-1]
    )


def commands(trace: Iterable[str]) -> Counter[str]:
    """Commands that passed their test run and then ran, by company and name."""
    found: Counter[str] = Counter()
    for line in trace:
        if match := COMMAND.match(line):
            company, name = int(match[1], 16), match[2]
            found[f"command/{company}/{name}"] += 1
            if name in ACTION_COMMANDS:
                found[f"action_command/{company}/{name}"] += 1
    return found


def subsidies(state: State) -> tuple[set[tuple[int, ...]], set[tuple[int, ...]]]:
    """Each subsidy on offer or won, and each won, by pool slot and route."""
    offered: set[tuple[int, ...]] = set()
    won: set[tuple[int, ...]] = set()
    for number, row in state.subsidies.items():
        key = (
            number,
            row["cargo_type"],
            row["src_type"],
            row["src"],
            row["dst_type"],
            row["dst"],
        )
        offered.add(key)
        if row["awarded"] != NOBODY:
            won.add(key)
    return offered, won


def animated_airport_tiles(old: State, new: State) -> set[int]:
    """Custom airport tiles whose animation frame (`MAP7`) advanced between two saves."""
    return {
        tile
        for tile, frame in new.custom_airport_tile_frames.items()
        if (old_frame := old.custom_airport_tile_frames.get(tile)) is not None
        and frame != old_frame
    }


def step(
    events: Counter[str], seen: dict[str, set[Any]], old: State, new: State
) -> None:
    """Add what changed from one save to the next."""
    travel(seen, old, new)
    trade(events, old, new)
    process(seen, old, new)
    for name, now, then in (
        ("company_closed", old.companies, new.companies),
        ("industry_opened", new.industries, old.industries),
        ("industry_closed", old.industries, new.industries),
        ("town_founded", new.towns, old.towns),
    ):
        events[name] += len(now.keys() - then.keys())
    offers, wins = subsidies(new)
    old_offers, old_wins = subsidies(old)
    seen["subsidy_offered"] |= offers - old_offers
    seen["subsidy_won"] |= wins - old_wins
    seen["linkgraph_job"] |= new.jobs - old.jobs
    # Canals may all lie under something in both saves, and then no structure names them.
    for name in old.structures.keys() | new.structures.keys() | {"canal"}:
        now, then = (state.structures.get(name, set()) for state in (new, old))
        fresh, gone = now - then, then - now
        if name == "canal":
            fresh -= old.canals
            gone = old.canals - new.canals
        seen["rebuilt/" + name] |= fresh & seen["removed/" + name]
        seen["built/" + name] |= fresh
        seen["removed/" + name] |= gone
    for track, (name, green) in new.signals.items():
        was = old.signals.get(track)
        if was is None or was[0] != name:
            seen["built/signal_" + name].add(track)
        elif was[1] != green:
            seen["changed/signal_" + name].add(track)
    for number, grf, kind in custom_stations(new.stations) - custom_stations(
        old.stations
    ):
        seen["custom_station/" + grf].add(number)
        seen["custom_station_kind/" + grf].add(kind)
    seen["animated/custom_airport_tile"] |= animated_airport_tiles(old, new)
    # A save holds no population. A town that grows covers more tiles with houses.
    seen["town_grown"] |= {
        number
        for number, tiles in new.houses.items()
        if number in old.towns and tiles > old.houses[number]
    }
    events["transferred"] += sum(
        share > 0 and share > old.shares.get(number, 0)
        for number, share in new.shares.items()
    )
    for name, body in new.scripts.items():
        events["script_state/" + name] += old.scripts.get(name) != body
    events["station_built"] += sum(
        0 < station["facilities"] < 64
        for number, station in new.stations.items()
        if number not in old.stations
    )


def travel(seen: dict[str, set[Any]], old: State, new: State) -> None:
    """What the vehicles of both saves did in between."""
    before = heads(old)
    for number, (kind, row, prefix) in heads(new).items():
        known = number in before and before[number][0] == kind
        was = before[number][1] if known else {}
        if row[prefix + "vehstatus"] & ~was.get(prefix + "vehstatus", 0) & CRASHED:
            seen["crashed/" + kind].add(number)
        if known and any(
            row[prefix + axis] != was[prefix + axis] for axis in ("x_pos", "y_pos")
        ):
            for name in moves(kind, row, was, prefix, new):
                seen[name].add(number)
            for name, tiles in new.structures.items():
                # In a tunnel or on a bridge a vehicle keeps the tile where it went in, and
                # one that only stands at the end has not gone in.
                if row[prefix + "tile"] in tiles and (
                    name not in TUNNELBRIDGES.values() or inside(kind, row)
                ):
                    seen["used/" + name].add(number)
    places = {number: place(row) for number, row in old.vehicles}
    for number, row in new.vehicles:
        kind, prefix = vehicle(row)
        if (
            kind in ("train", "roadveh")
            and row[prefix + "subtype"] & ARTICULATED
            and places.get(number, place(row)) != place(row)
        ):
            seen["moved/articulated_" + kind].add(number)
            if kind == "roadveh" and (under := new.roadtype(row[prefix + "tile"])):
                seen["moved/articulated_" + under[0]].add(number)


def moves(
    kind: str,
    row: Mapping[str, Any],
    was: Mapping[str, Any],
    prefix: str,
    new: State,
) -> Iterator[str]:
    """The events of a vehicle that is elsewhere than in the save before."""
    yield f"moved/{row[prefix + 'owner']}/{kind}"
    if kind == "train":
        yield "moved/rail/" + new.railtype(row[prefix + "tile"])
    if kind == "roadveh" and (under := new.roadtype(row[prefix + "tile"])):
        yield "moved/" + "/".join(under)
    if kind == "aircraft" and row[prefix + "subtype"] == 0:
        yield "moved/helicopter"
    bd = prefix + "breakdowns_since_last_service"
    serviced = prefix + "date_of_last_service"
    if row[bd] > was[bd] or (row[bd] > 0 and row[serviced] != was[serviced]):
        yield "broken_down/" + kind
    last = row[prefix + "last_station_visited"]
    if last != was[prefix + "last_station_visited"]:
        yield "called/" + kind
        airport = new.stations.get(last, {}).get("normal[0]/airport.type")
        if kind == "aircraft" and airport is not None:
            yield f"called/airport_{airport}"


def trade(events: Counter[str], old: State, new: State) -> None:
    """What the companies of both saves delivered and earned in between."""
    turned = old.quarter != new.quarter
    for number, company in new.companies.items():
        if number not in old.companies:
            events["company_founded"] += 1
            continue
        cargo, income = delivered(old.companies[number], company, turned=turned)
        for kind, amount in cargo.items():
            events[f"delivered/{number}/{kind}"] += amount
        events[f"income/{number}"] += income


def process(seen: dict[str, set[Any]], old: State, new: State) -> None:
    """Which industries took a cargo in between, by the cargo's number, and which of those
    made something in the same or the last month."""
    for number, row in new.industries.items():
        was = old.industries.get(number, {})
        for slot in itertools.count():
            cargo = row.get(f"accepted[{slot}]/cargo")
            if cargo is None:
                break
            last = f"accepted[{slot}]/last_accepted"
            if row[last] <= was.get(last, 0):
                continue
            seen[f"fed/{cargo}"].add(number)
            if any(
                made and MADE_LATELY.fullmatch(name)
                for name, made in row.items()
                if name.startswith("produced[")
            ):
                seen[f"processed/{cargo}"].add(number)


def after_load(
    trace: Sequence[str],
    log: Sequence[str],
    turns: Sequence[tuple[str, dict[str, int]]],
    interrupted: Mapping[str, Mapping[str, int]],
) -> dict[str, int]:
    """What came from after the load of a save that the game had made itself, by name. A
    script's turns count only if no later save has fewer: one that begins again has.
    `interrupted` has the number of each turn that a save of this name cut short."""
    loads = [
        (i, match[1]) for i, row in enumerate(trace) if (match := LOADED.match(row))
    ]
    if not loads:
        return {}
    at, name = loads[0]
    events = commands(trace[at:])
    begun = next((i for i, row in enumerate(log) if row.endswith(SCRIPT_LOADED)), None)
    if begun is not None:
        events.update(works(log[begun:]))
    first = [save for save, _ in turns].index(name)
    for script, had in turns[first][1].items():
        later = [found.get(script, -1) for _, found in turns[first + 1 :]]
        if later and min(later) >= had:
            events["turns/" + script] = later[-1] - had
    for script, turn in interrupted.get(name, {}).items():
        events["interrupted_turn/" + script] = turn
    return {f"after_load/{event}": count for event, count in events.items()}


def works(log: Iterable[str]) -> Counter[str]:
    return Counter(f"work/{match[1]}" for line in log if (match := WORK.search(line)))


def ledger(
    snapshots: Sequence[Path], trace: Sequence[str], log: Sequence[str]
) -> dict[str, int]:
    """Every event between the first and the last save, by name."""
    events: Counter[str] = commands(trace)
    events.update(works(log))
    seen: defaultdict[str, set[Any]] = defaultdict(set)
    # Periodic desync dumps (`dmp_cmds_<hex>_<hex>.sav`) sort alphabetically before
    # monthly saves (`dmp_cmds_month_<NNN>.sav`); order chronologically by game moment.
    ordered = sorted(snapshots, key=moment)
    old: State | None = None
    first_day: int | None = None
    turns: list[tuple[str, dict[str, int]]] = []
    interrupted: dict[str, dict[str, int]] = {}
    for path in ordered:
        new = State(path)
        turns.append((path.name, new.turns))
        interrupted[path.name] = new.interrupted
        if first_day is None:
            first_day = new.day
        if old is not None:
            step(events, seen, old, new)
        old = new
    if old is not None and first_day is not None:
        events["days"] = old.day - first_day
    events.update({name: len(members) for name, members in seen.items()})
    events.update(after_load(trace, log, turns, interrupted))
    return {name: count for name, count in sorted(events.items()) if count}
