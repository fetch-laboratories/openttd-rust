"""What happened in a game while it ran, read from its saves and command log.

A world that runs scripts and vehicles can pass a comparison while doing nothing: a
script dies, a company has no money, a reload stops everything. A ledger counts events
between the first and the last state, so nothing that an input save already holds counts.
"""

import re
from collections import Counter, defaultdict
from collections.abc import Iterable, Mapping, Sequence
from pathlib import Path
from typing import Any

from .savegame import Chunks, read_save, rows

KINDS = ("train", "roadveh", "ship", "aircraft")
COMMAND = re.compile(r"^cmd: [0-9a-f]+; [0-9a-f]+; ([0-9a-f]{2}); .*\(Cmd(\w+)\)$")
# What the project's own world scripts report about each thing they set out to do.
WORK = re.compile(r"WORLD (\S+) ok$")
FRONT, ARTICULATED = 1, 2  # Bits of a ground vehicle's subtype.
CRASHED = 0x80  # VehState::Crashed
NOBODY = 0xFF  # CompanyID::Invalid()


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
        date = next(iter(rows(chunks, "DATE").values()))
        self.day: int = date["economy_date"]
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
    before: Mapping[str, Any], after: Mapping[str, Any]
) -> tuple[Counter[int], int]:
    """Cargo and income a company gained between two saves at most a quarter apart."""

    def sums(row: Mapping[str, Any], period: str) -> list[int]:
        return [
            *row.get(f"{period}/delivered_cargo", ()),
            row.get(f"{period}/income", 0),
        ]

    old, new = sums(before, "cur_economy[0]"), sums(after, "cur_economy[0]")
    closed = sums(after, "old_economy[0]")
    turned = closed != sums(before, "old_economy[0]") and any(closed)
    gained = [
        (c - a) + b if turned else b - a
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
            found[f"command/{int(match[1], 16)}/{match[2]}"] += 1
    return found


def subsidies(state: State) -> tuple[set[tuple[int, ...]], set[tuple[int, ...]]]:
    """Each subsidy on offer or won, and each won, by what makes it that subsidy."""
    keys = {
        (
            row["cargo_type"],
            row["src_type"],
            row["src"],
            row["dst_type"],
            row["dst"],
        ): row
        for row in state.subsidies.values()
    }
    return set(keys), {key for key, row in keys.items() if row["awarded"] != NOBODY}


def step(
    events: Counter[str], seen: dict[str, set[Any]], old: State, new: State
) -> None:
    """Add what changed from one save to the next."""
    before, after = heads(old), heads(new)
    for number, (kind, row, prefix) in after.items():
        owner = row[prefix + "owner"]
        at = (row[prefix + "x_pos"], row[prefix + "y_pos"])
        known = number in before and before[number][0] == kind
        was = before[number][1] if known else {}
        if (
            row[prefix + "vehstatus"] & CRASHED
            and not was.get(prefix + "vehstatus", 0) & CRASHED
        ):
            seen["crashed/" + kind].add(number)
        if not known:
            continue
        if at == (was[prefix + "x_pos"], was[prefix + "y_pos"]):
            continue
        seen[f"moved/{owner}/{kind}"].add(number)
        if kind == "train":
            seen["moved/rail/" + new.railtype(row[prefix + "tile"])].add(number)
        if kind == "aircraft" and row[prefix + "subtype"] == 0:
            seen["moved/helicopter"].add(number)
        if row[prefix + "breakdowns_since_last_service"]:
            seen["broken_down/" + kind].add(number)
        if row[prefix + "last_station_visited"] != was[prefix + "last_station_visited"]:
            seen["called/" + kind].add(number)
            station = new.stations.get(row[prefix + "last_station_visited"], {})
            if kind == "aircraft" and "normal[0]/airport.type" in station:
                seen[f"called/airport_{station['normal[0]/airport.type']}"].add(number)
    places = {number: place(row) for number, row in old.vehicles}
    for number, row in new.vehicles:
        kind, prefix = vehicle(row)
        if kind in ("train", "roadveh") and row[prefix + "subtype"] & ARTICULATED:
            if places.get(number, place(row)) != place(row):
                seen["moved/articulated_" + kind].add(number)
    for number, company in new.companies.items():
        if number in old.companies:
            cargo, income = delivered(old.companies[number], company)
            for kind, amount in cargo.items():
                events[f"delivered/{number}/{kind}"] += amount
            events[f"income/{number}"] += income
        else:
            events["company_founded"] += 1
    events["company_closed"] += len(old.companies.keys() - new.companies.keys())
    events["industry_opened"] += len(new.industries.keys() - old.industries.keys())
    events["industry_closed"] += len(old.industries.keys() - new.industries.keys())
    events["town_founded"] += len(new.towns.keys() - old.towns.keys())
    offers, wins = subsidies(new)
    old_offers, old_wins = subsidies(old)
    seen["subsidy_offered"] |= offers - old_offers
    seen["subsidy_won"] |= wins - old_wins
    seen["linkgraph_job"] |= new.jobs - old.jobs
    for name, body in new.scripts.items():
        if old.scripts.get(name) != body:
            events["script_state/" + name] += 1
    for number, station in new.stations.items():
        if number not in old.stations and station["facilities"] < 64:
            events["station_built"] += 1


def ledger(
    snapshots: Sequence[Path], trace: Iterable[str], log: Iterable[str]
) -> dict[str, int]:
    """Every event between the first and the last save, by name"""
    events: Counter[str] = commands(trace)
    events.update(f"work/{match[1]}" for line in log if (match := WORK.search(line)))
    seen: defaultdict[str, set[Any]] = defaultdict(set)
    old: State | None = None
    for path in snapshots:
        new = State(path)
        if old is not None:
            step(events, seen, old, new)
        old = new
    if old is not None:
        first = snapshots[0]
        events["days"] = old.day - State(first).day
    events.update({name: len(members) for name, members in seen.items()})
    return {name: count for name, count in sorted(events.items()) if count}
