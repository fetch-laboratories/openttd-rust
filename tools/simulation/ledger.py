"""What happened in a game while it ran, read from its saves and command log.

A world that runs scripts and vehicles can pass a comparison while doing nothing: a
script dies, a company has no money, a reload stops everything. A ledger counts events
between the first and the last state, so nothing that an input save already holds counts.
"""

import datetime
import re
from collections import Counter, defaultdict
from collections.abc import Iterable, Iterator, Mapping, Sequence
from pathlib import Path
from typing import Any

from .savegame import Chunks, read_save, rows, save_moment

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
        self.tile_types = chunks["MAP8"]
        self.scripts = {
            f"{name}{number}": bytes(body)
            for chunk, name in (("AIPL", "ai"), ("GSDT", "game"))
            for number, body in chunks[chunk]["elements"]
            if len(body) > 64
        }

    def railtype(self, tile: int) -> str:
        raw = self.tile_types["raw"]
        return self.railtypes[raw[2 * tile + 1] & 0x3F]


def vehicle(row: Mapping[str, Any]) -> tuple[str, str]:
    """A vehicle's kind and the prefix of its common fields."""
    kind = KINDS[row["type"]]
    return kind, f"{kind}[0]/common[0]/"


def place(row: Mapping[str, Any]) -> tuple[str, int, int]:
    kind, prefix = vehicle(row)
    return kind, row[prefix + "x_pos"], row[prefix + "y_pos"]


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


def step(
    events: Counter[str], seen: dict[str, set[Any]], old: State, new: State
) -> None:
    """Add what changed from one save to the next."""
    travel(seen, old, new)
    trade(events, old, new)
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
    places = {number: place(row) for number, row in old.vehicles}
    for number, row in new.vehicles:
        kind, prefix = vehicle(row)
        if (
            kind in ("train", "roadveh")
            and row[prefix + "subtype"] & ARTICULATED
            and places.get(number, place(row)) != place(row)
        ):
            seen["moved/articulated_" + kind].add(number)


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


def ledger(
    snapshots: Sequence[Path], trace: Iterable[str], log: Iterable[str]
) -> dict[str, int]:
    """Every event between the first and the last save, by name."""
    events: Counter[str] = commands(trace)
    events.update(f"work/{match[1]}" for line in log if (match := WORK.search(line)))
    seen: defaultdict[str, set[Any]] = defaultdict(set)
    # Periodic desync dumps (`dmp_cmds_<hex>_<hex>.sav`) sort alphabetically before
    # monthly saves (`dmp_cmds_month_<NNN>.sav`); order chronologically by game moment.
    ordered = sorted(snapshots, key=save_moment)
    old: State | None = None
    first_day: int | None = None
    for path in ordered:
        new = State(path)
        if first_day is None:
            first_day = new.day
        if old is not None:
            step(events, seen, old, new)
        old = new
    if old is not None and first_day is not None:
        events["days"] = old.day - first_day
    events.update({name: len(members) for name, members in seen.items()})
    return {name: count for name, count in sorted(events.items()) if count}
