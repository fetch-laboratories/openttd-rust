"""Vehicle, group and replacement commands on the vehicles of fixed saves, and the C++ resolver."""

from collections.abc import Mapping
from pathlib import Path
from typing import Any, NamedTuple, NotRequired

from . import commands, core
from .commands import (
    ALL_GROUP,
    EXECUTE,
    NEW_GROUP,
    NO_CARGO,
    NO_CLIENT,
    NO_GROUP,
    NO_LIST,
    NO_VEHICLE,
    QUERY,
    Argument,
    Failure,
    Step,
    age,
    cargo,
    chain,
    console,
    do,
    news,
)
from .console_adapter import console_adapter, link_target
from .core import ROOT, branch_witnesses

ADAPTER = ROOT / "tools/simulation/fleet-console.cpp"
# Rust construction and clone branches each transaction scenario must reach.
BRANCHES = {
    "transaction-build-road": ["road", "restore"],
    "transaction-build-aircraft": ["aircraft", "rotor", "restore"],
    "train-transactions": ["clone_join_sell"],
    "transaction-rail": [
        "rail_wagon_join",
        "rail_normalize",
        "rail_front_trashed",
        "rail_head_transfer",
        "rail_new_front",
        "rail_move_restore",
        "rail_sell_restore",
        "rail_multihead",
        "rail_dual_heads",
        "rail_sell_transfer",
    ],
}


class Scenario(commands.Scenario):
    fleet: NotRequired[str]
    engines: NotRequired[str]  # engines.Scenario's key on fleet-engine-loading


class Fixture(NamedTuple):
    """The vehicle a scenario builds in a depot of its save, sharing the orders of another."""

    save: str
    type: int
    owner: int
    tile: int
    engine: int
    cost: int
    source: int
    vehicle: int
    parts: tuple[tuple[int, int], ...]  # Each vehicle with a capacity.
    station: int  # The first in the orders.
    cargo: int


WAGON, WAGON_COST = 27, 6548
WAGONS = (25, 28, 29, 30, 31, 32)  # Each joins behind the engine, so the last is first.
TRAIN_CHAIN = (19, *reversed(WAGONS), 24)
TRAIN, ROAD, SHIP, AIRCRAFT = range(4)
FIXTURES = {
    "train": Fixture(
        "padhattan-ridge-1996",
        TRAIN,
        0,
        8280,
        12,
        74234,
        8,
        19,
        tuple((vehicle, 40) for vehicle in TRAIN_CHAIN),
        7,
        0,
    ),
    "road": Fixture(
        "opus-55-167-002", ROAD, 0, 8672, 117, 5742, 3, 127, ((127, 35),), 13, 0
    ),
    "ship": Fixture(
        "water-ferry", SHIP, 1, 28479, 204, 30770, 22, 23, ((23, 220),), 8, 3
    ),
    "aircraft": Fixture(
        "aircraft-route", AIRCRAFT, 0, 9561, 216, 30761, 1, 6, ((6, 65), (7, 8)), 0, 0
    ),
}


def build(
    tile: int, engine: int, cost: int, company: int = 0, free: bool = False
) -> Step:
    return do(
        "BUILD_VEHICLE",
        tile,
        engine,
        free,
        NO_CARGO,
        NO_CLIENT,
        expect=cost,
        company=company,
    )


def built(f: Fixture) -> list[Step]:
    steps = [
        build(f.tile, f.engine, f.cost, f.owner),
        do("CLONE_ORDER", 0, f.vehicle, f.source, company=f.owner),
    ]
    if f.type == TRAIN:
        for wagon in WAGONS:
            steps += [
                build(f.tile, WAGON, WAGON_COST),
                do("MOVE_RAIL_VEHICLE", wagon, f.vehicle, False),
            ]
    return [*steps, chain(f.vehicle, *chain_of(f))]


def chain_of(f: Fixture) -> tuple[int, ...]:
    return (6, 7) if f.type == AIRCRAFT else tuple(part for part, _ in f.parts)


def mass(f: Fixture, sold: int) -> list[Step]:
    shared = (1, f.type, f.owner, f.vehicle)  # VL_SHARED_ORDERS
    depot = (f.tile, f.type)

    def run(
        command: str, *arguments: Argument, expect: int | Failure = 0
    ) -> list[Step]:
        return [
            do(command, *arguments, flags=flags, expect=expect, company=f.owner)
            for flags in (0, EXECUTE)
        ] + [chain(f.vehicle, *chain_of(f))]

    return [
        *built(f),
        *run("MASS_START_STOP", f.tile, True, True, shared),
        # A mass send with the service flag.
        *run("SEND_VEHICLE_TO_DEPOT", NO_VEHICLE, 3, shared),
        *run("MASS_START_STOP", f.tile, False, False, shared),
        age(f.vehicle),
        do("SET_AUTOREPLACE", ALL_GROUP, f.engine, f.engine, True, company=f.owner),
        do("DEPOT_MASS_AUTOREPLACE", *depot, flags=0, company=f.owner),
        chain(f.vehicle, *chain_of(f)),
        do("DEPOT_MASS_AUTOREPLACE", *depot, company=f.owner),
        chain(f.vehicle),
        do("DEPOT_SELL_ALL_VEHICLES", *depot, flags=0, expect=-sold, company=f.owner),
        do("DEPOT_SELL_ALL_VEHICLES", *depot, expect=-sold, company=f.owner),
        do(
            "DEPOT_SELL_ALL_VEHICLES",
            *depot,
            flags=0,
            expect=Failure(),
            company=f.owner,
        ),
    ]


def refit(f: Fixture, running: int) -> list[Step]:
    """A refit to the loaded cargo drops what the new capacity cannot hold."""

    def to(cargo: int, subtype: int, flags: int, expect: int | Failure = 0) -> Step:
        return do(
            "REFIT_VEHICLE",
            f.vehicle,
            cargo,
            subtype,
            False,
            False,
            0,
            flags=flags,
            expect=expect,
            company=f.owner,
        )

    shown = chain(f.vehicle, *chain_of(f))
    return [
        *built(f),
        *(cargo(part, capacity + 7, f.station) for part, capacity in f.parts),
        shown,
        to(f.cargo, 0xFF, QUERY),
        to(f.cargo, 0xFF, 0),
        shown,
        to(f.cargo, 0xFF, EXECUTE),
        shown,
        to(64, 0, 0, Failure()),
        do("START_STOP_VEHICLE", f.vehicle, False, company=f.owner),
        to(f.cargo, 0, 0, Failure(running)),
    ]


def replace(f: Fixture, cost: int = 0) -> list[Step]:
    """An old vehicle with cargo, and what a test of its renewal says."""
    return [
        age(f.vehicle),
        *(cargo(part, min(capacity, 7), f.station) for part, capacity in f.parts),
        do("SET_AUTOREPLACE", ALL_GROUP, f.engine, f.engine, True, company=f.owner),
        do("AUTOREPLACE_VEHICLE", f.vehicle, flags=QUERY, expect=cost, company=f.owner),
        chain(f.vehicle, *chain_of(f)),
    ]


def replaced(f: Fixture, new: tuple[int, ...], cost: int = 0) -> list[Step]:
    return [
        *replace(f, cost),
        do("AUTOREPLACE_VEHICLE", f.vehicle, expect=cost, company=f.owner),
        chain(f.vehicle),
        chain(new[0], *new),
    ]


def every_engine(
    f: Fixture, engines: Mapping[int, int], clone: tuple[int, ...]
) -> list[Step]:
    """Each buildable engine by query, test and execution, then for two cargoes."""

    def of(engine: int, cargo: int, flags: int, cost: int) -> Step:
        return do(
            "BUILD_VEHICLE",
            f.tile,
            engine,
            False,
            cargo,
            NO_CLIENT,
            flags=flags,
            expect=cost,
        )

    return [
        *built(f),
        *(
            of(engine, cargo, flags, cost)
            for engine, cost in engines.items()
            for cargo, flags in (
                (NO_CARGO, QUERY),
                (NO_CARGO, 0),
                (NO_CARGO, EXECUTE),
                (0, 0),
                (1, 0),
            )
        ),
        do("CLONE_VEHICLE", f.tile, f.vehicle, True, expect=f.cost),
        chain(clone[0], *clone),
    ]


def move(
    source: int,
    destination: int,
    expect: int | Failure = 0,
    flags: int = EXECUTE,
) -> Step:
    return do(
        "MOVE_RAIL_VEHICLE", source, destination, False, flags=flags, expect=expect
    )


def sell(
    vehicle: int,
    cost: int | Failure,
    whole_chain: bool = False,
    flags: int = EXECUTE,
) -> Step:
    return do(
        "SELL_VEHICLE", vehicle, whole_chain, False, NO_CLIENT, flags=flags, expect=cost
    )


ENGINE, ENGINE_COST = 13, 79536  # With a single head; the fixture's 12 has two.
TOO_LONG = Failure(4063)
LENGTH = "setting vehicle.max_train_length"


def rail() -> list[Step]:
    """Free chains, normalisation, moves within and between trains, promotion and
    demotion of fronts, refusals that restore, dual heads, sales and reused IDs."""
    f = FIXTURES["train"]
    wagon, engine = (
        build(f.tile, kind, cost)
        for kind, cost in ((WAGON, WAGON_COST), (ENGINE, ENGINE_COST))
    )
    moved = (19, 31, 30, 29, 28, 25, 32, 24)
    return [
        *built(f),
        # The second free wagon joins the first; an engine that takes free vehicles
        # takes that chain.
        wagon,
        wagon,
        chain(33, 33, 35),
        build(f.tile, ENGINE, ENGINE_COST, free=True),
        chain(33, 36, 33, 35),
        # Within one train, tested and then executed.
        move(32, 24, flags=0),
        chain(19, *TRAIN_CHAIN),
        move(32, 24),
        chain(19, *moved),
        # A train of two engines and a wagon with the fixture's orders. Its front
        # moves behind the wagon, and the second engine becomes the front.
        engine,
        engine,
        wagon,
        do("CLONE_ORDER", 0, 37, 19),
        move(38, 37),
        move(39, 38),
        chain(37, 37, 38, 39),
        move(37, 39),
        chain(38, 38, 39, 37),
        # The engine at its end becomes a train of its own.
        move(37, NO_VEHICLE),
        chain(37, 37),
        chain(38, 38, 39),
        # A refusal for length restores both chains, for a move and a sale.
        console(f"{LENGTH} 1"),
        move(39, 19, TOO_LONG),
        sell(19, TOO_LONG),
        chain(38, 38, 39),
        chain(19, *moved),
        console(f"{LENGTH} 7"),
        # A wagon between the two heads of an engine, which leaves with its rear.
        build(f.tile, f.engine, f.cost),
        wagon,
        move(42, 40),
        chain(40, 40, 42, 41),
        move(40, NO_VEHICLE),
        chain(40, 40, 41),
        chain(42, 42),
        # A free wagon, a chain from a wagon on, and a front that leaves its orders.
        sell(42, -WAGON_COST, flags=0),
        sell(42, -WAGON_COST),
        sell(30, -5 * WAGON_COST, whole_chain=True),
        chain(19, 19, 31, 24),
        engine,
        move(25, 38),
        chain(38, 38, 25, 39),
        sell(38, -ENGINE_COST),
        chain(25, 25, 39),
        wagon,
        chain(28, 28),
    ]


def wagons() -> list[Step]:
    """A train that fills four tiles is replaced by a longer engine, and loses the
    wagon that no longer fits; an engine behind a free wagon is replaced alone."""
    f = FIXTURES["train"]
    wagon, engine = (
        build(f.tile, kind, cost)
        for kind, cost in ((WAGON, WAGON_COST), (ENGINE, ENGINE_COST))
    )
    old = (33, 35, *WAGONS)
    return [
        *built(f),
        engine,
        do("CLONE_ORDER", 0, 33, f.vehicle),
        *(move(vehicle, 33) for vehicle in reversed(WAGONS)),
        wagon,
        move(35, 33),
        chain(33, *old),
        wagon,
        engine,
        move(37, 36),
        chain(36, 36, 37),
        age(33),
        age(37),
        do("CREATE_GROUP", TRAIN, NO_GROUP),
        do("ADD_VEHICLE_GROUP", 1, 33, False, NO_LIST),
        do("SET_GROUP_FLAG", 1, 1, True, False),  # Wagon removal.
        do("SET_AUTOREPLACE", ALL_GROUP, ENGINE, ENGINE, True),
        do("SET_AUTOREPLACE", ALL_GROUP, WAGON, WAGON, False),
        do("SET_AUTOREPLACE", 1, ENGINE, f.engine, False),
        do("AUTOREPLACE_VEHICLE", 37, flags=0),
        chain(36, 36, 37),
        do("AUTOREPLACE_VEHICLE", 37),
        chain(36, 36, 38),
        do("AUTOREPLACE_VEHICLE", 33, flags=0, expect=-11850),
        chain(33, *old),
        do("AUTOREPLACE_VEHICLE", 33, expect=-11850),
        chain(33),
        chain(37, 37, *range(41, 47), 39),
    ]


def groups() -> list[Step]:
    """Groups with a parent, rules, protection and a livery, deleted and made anew."""
    vehicle, engine = 126, 139
    # The original's name with a character of three bytes.
    named = "Fleet snowman \N{SNOWMAN}"

    def group(parent: int, child: int) -> list[Step]:
        return [
            do("CREATE_GROUP", ROAD, NO_GROUP),
            do("CREATE_GROUP", ROAD, parent),
            do("ALTER_GROUP", 0, child, NO_GROUP, named),
            do("ADD_VEHICLE_GROUP", child, vehicle, False, NO_LIST),
            do("SET_AUTOREPLACE", ALL_GROUP, engine, engine, False),
            do("SET_GROUP_FLAG", parent, 0, True, True),  # Replace protection.
            do("SET_AUTOREPLACE", parent, engine, engine, False),
            do("ALTER_GROUP", 1, parent, child, "", expect=Failure(4157)),
            do("SET_GROUP_LIVERY", parent, True, 4),
            chain(vehicle, vehicle),
        ]

    return [
        *group(0, 1),
        do("DELETE_GROUP", 0),
        chain(vehicle, vehicle),
        *group(0, 1),
    ]


def listed() -> list[Step]:
    """ "Create group" of a vehicle list: an invalid vehicle with the window's list."""
    vehicles = (0, ROAD, 0, 0)  # VL_STANDARD

    def add(
        vehicle: int,
        vli: tuple[int, ...],
        flags: int = EXECUTE,
        expect: int | Failure = 0,
    ) -> Step:
        arguments = (NEW_GROUP, vehicle, False, vli)
        return do("ADD_VEHICLE_GROUP", *arguments, flags=flags, expect=expect)

    return [
        add(NO_VEHICLE, vehicles, flags=0),
        # A network vehicle of 0xFFFFFFFF is not VehicleID::Invalid(): no list.
        add(0xFFFFFFFF, vehicles, expect=Failure()),
        add(NO_VEHICLE, (5, ROAD, 0, 0), expect=Failure()),  # VLT_END
        chain(126, 126),
        add(NO_VEHICLE, vehicles),
        chain(126, 126),
    ]


def meta() -> list[Step]:
    """Names and service intervals of one vehicle of each type."""
    steps = []
    for kind, vehicle in ((TRAIN, 8), (ROAD, 3), (SHIP, 2), (AIRCRAFT, 28)):
        name = f"Transaction snowman \N{SNOWMAN} {kind}"

        def rename(
            text: str, flags: int, expect: int | Failure = 0, vehicle: int = vehicle
        ) -> Step:
            return do("RENAME_VEHICLE", vehicle, text, flags=flags, expect=expect)

        def interval(
            value: int, flags: int, expect: int | Failure = 0, vehicle: int = vehicle
        ) -> Step:
            return do(
                "CHANGE_SERVICE_INT",
                vehicle,
                value,
                value != 0 or flags == 0,
                value != 0 or flags == 0,
                flags=flags,
                expect=expect,
            )

        steps += [
            rename(name, 0),
            rename(name, EXECUTE),
            rename(name, 0, Failure(3942)),
            rename(name, commands.AUTOREPLACE),
            rename("x" * 1000, 0, Failure()),
            interval(0, 0, Failure()),
            interval(50, 0),
            interval(50, EXECUTE),
        ]
        if kind in (TRAIN, SHIP):  # The save keeps the others'.
            steps += [rename("", EXECUTE), interval(0, EXECUTE)]
    return steps


ROADS = {117: 5742, 118: 6152, 123: 4429, 124: 5250, 126: 4716, 127: 5537}
ROADS |= {132: 4511, 133: 5742, 135: 4306, 136: 5332, 138: 4388, 139: 5332}
ROADS |= {141: 4675, 142: 5455, 144: 4839, 145: 5619, 147: 4962, 148: 5742}
ROADS |= {150: 4593, 151: 5537, 153: 5947, 154: 6972}
PLANES = {216: 30761, 217: 32812, 218: 153808, 220: 36914, 221: 34863, 222: 36914}
PLANES |= {223: 38964, 225: 32812, 226: 36914, 227: 34863, 228: 61523}
PLANES |= {232: 51269, 233: 41015, 253: 30761}

# The road vehicle of `replace`, `cash`, `groups` and `list`, which its save holds.
PARKED = Fixture(
    "opus-55-167-002", ROAD, 0, 3125, 139, 5332, 0, 126, ((126, 16),), 28, 5
)
NO_MONEY = Failure(3928, 40)


class Case(NamedTuple):
    save: str
    steps: dict[str, list[Step]]
    company: dict[str, int]  # Fields of the owner's record, patched into the save.
    owner: int = 0


def case(f: Fixture, *steps: Step, money: int = 1_000_000_000) -> Case:
    return Case(f.save, {"steps.txt": list(steps)}, {"money": money}, f.owner)


def drain(company: dict[str, int], *outcome: Step) -> Case:
    """Running road vehicle 12, past its renewal age, enters its service depot
    before the outcome is read on 2001-01-01."""
    return Case(
        "padhattan-ridge-2000",
        {"steps.txt": [age(12), chain(12, 12)], "drained.txt": list(outcome)},
        {"settings[0]/settings.engine_renew": 1, **company},
    )


def cases() -> dict[str, Case]:
    train, road, ship, aircraft = FIXTURES.values()
    return {
        # Combine independent command sequences that share a fixture save and clear
        # depot state between phases via DEPOT_SELL_ALL_VEHICLES.
        "groups-replace": case(
            PARKED, *groups(), *listed(), *replaced(PARKED, (127,), 40)
        ),
        "train-transactions": case(
            train,
            *mass(train, 113522),
            *built(train),
            console(f"{LENGTH} 1"),
            do("CLONE_VEHICLE", train.tile, train.vehicle, False, expect=TOO_LONG),
            chain(33),
            do("DEPOT_SELL_ALL_VEHICLES", train.tile, train.type, expect=-113522),
            console(f"{LENGTH} 7"),
            *refit(train, 4058),
        ),
        "road-transactions": case(road, *mass(road, 5742), *refit(road, 4059)),
        "ship-transactions": case(
            ship,
            *built(ship),
            *replaced(ship, (24,)),
            do(
                "SELL_VEHICLE",
                24,
                False,
                False,
                NO_CLIENT,
                expect=-30770,
                company=ship.owner,
            ),
            *refit(ship, 4060),
            do("START_STOP_VEHICLE", ship.vehicle, False, company=ship.owner),
            do(
                "SELL_VEHICLE",
                ship.vehicle,
                False,
                False,
                NO_CLIENT,
                expect=-30770,
                company=ship.owner,
            ),
            *mass(ship, 58625),
        ),
        "aircraft-transactions": case(
            aircraft,
            *mass(aircraft, 30761),
            *built(aircraft),
            *replaced(aircraft, (8, 9)),
            do(
                "DEPOT_SELL_ALL_VEHICLES",
                aircraft.tile,
                aircraft.type,
                expect=-30761,
                company=aircraft.owner,
            ),
            *refit(aircraft, 4061),
        ),
        "transaction-build-road": case(road, *every_engine(road, ROADS, (150,))),
        "transaction-build-aircraft": case(
            aircraft, *every_engine(aircraft, PLANES, (37, 38))
        ),
        "transaction-rail": case(train, *rail()),
        # The renewal is tested by a query, which needs no money.
        "cash": case(
            PARKED,
            *replace(PARKED, 40),
            do("AUTOREPLACE_VEHICLE", PARKED.vehicle, expect=NO_MONEY),
            chain(PARKED.vehicle, PARKED.vehicle),
            money=0,
        ),
        "train-replace": case(
            train,
            *built(train),
            *replace(train),
            console(f"{LENGTH} 1"),
            do(
                "AUTOREPLACE_VEHICLE",
                train.vehicle,
                expect=Failure(TOO_LONG.error, train.cost),
            ),
            chain(train.vehicle, *TRAIN_CHAIN),
            console(f"{LENGTH} 7"),
            do("AUTOREPLACE_VEHICLE", train.vehicle),
            chain(train.vehicle),
            chain(33, 33, *reversed(WAGONS), 35),
        ),
        "train-wagons": case(train, *wagons()),
        # Renewed and left running (with meta rename/service-int checks on other vehicles),
        # or restarted unrenewed with only the reserve.
        "drain": Case(
            "padhattan-ridge-2000",
            {
                "steps.txt": [*meta(), age(12), chain(12, 12)],
                "drained.txt": [chain(12), chain(53, 53)],
            },
            {"settings[0]/settings.engine_renew": 1},
        ),
        "drain-cash": drain(
            {"money": 100000},
            chain(12, 12),
            news(12, "Autorenew failed on Road Vehicle #17 (money limit)"),
        ),
    }


def scenarios(soak: bool) -> list[Scenario]:
    listing: list[Scenario] = [
        {
            "name": "fleet-" + mode,
            "kind": "save",
            "save": str(ROOT / f"migration/saves/{item.save}.sav"),
            "fleet": mode,
            "command_steps": item.steps,
            "short_checkpoint": True,
            # The drain cases run past their outcome on 2001-01-01.
            "ticks": 400 if mode.startswith("drain") else 74 if soak else 1,
            "console": [
                "command_steps steps.txt",
                *(
                    ["schedule on-next-calendar-month fleet-drain.scr"]
                    if mode.startswith("drain")
                    else []
                ),
                "unpause",
            ],
        }
        for mode, item in cases().items()
    ]
    # A save with vehicles of all four types; resolver-reload runs capture_pair on
    # both roles and checks all resolver invariants before reloading.
    listing.append(
        {
            "name": "fleet-resolver-reload",
            "kind": "save",
            "save": str(ROOT / "migration/saves/padhattan-ridge-2000.sav"),
            "fleet": "resolver-reload",
            "short_checkpoint": True,
            "ticks": 74 if soak else 1,
            "console": ["fleet_scenario resolver", "unpause"],
        }
    )
    listing.append(
        {
            "name": "fleet-engine-loading",
            "kind": "save",
            "save": str(ROOT / "migration/saves/padhattan-ridge-2000.sav"),
            "engines": "loading",
            "short_checkpoint": True,
            "ticks": 1,
        }
    )
    return listing


def install(scenario: Scenario, run_dir: Path) -> None:
    commands.install(scenario, run_dir)
    if scenario.get("fleet", "").startswith("drain"):
        (run_dir / "fleet-drain.scr").write_text("command_steps drained.txt\n")


def adapter(build: Path, folder: Path, env: dict[str, str]) -> Path:
    return console_adapter(
        build,
        folder,
        env,
        ADAPTER,
        "fleet",
        native_test_support=True,
        # The candidate marks the screen in Rust, where the fixture asks for the mark.
        wraps=()
        if link_target(build) == "openttd-rust"
        else (
            "_Z20MarkWholeScreenDirtyv",
            "_Z19CmdChangeServiceInt10EnumBitSetI13DoCommandFlagtLS0_16EE6PoolIDIj12VehicleIDTagLj1044480ELj1048575EEtbb",
        ),
    )


def command_input(scenario: Scenario, folder: Path) -> tuple[Path, dict[str, Any]]:
    """The scenario's save with its case's money and renewal setting."""
    source, record = core.normalize(Path(scenario["save"]), folder)
    item = cases()[scenario["fleet"]]
    if not item.company:
        return source, record
    prepared = folder / "fleet-input.sav"
    record["company"] = core.patch(
        source, prepared, {"PLYR": {item.owner: item.company}}
    )
    return prepared, record


def prepare(scenario: Scenario, job: core.Job, result: core.Result) -> Scenario:
    if "fleet" not in scenario:
        return scenario
    folder = job.out / scenario["name"] / "input"
    if "command_steps" in scenario:
        source, record = command_input(scenario, folder / "normalized")
        core.findings(result)["fleet_input"] = record
        executables = job.prepared_console("commands", commands.adapter, folder)
        return {**scenario, "save": str(source), "executables": executables}
    source, record = core.normalize(Path(scenario["save"]), folder / "normalized")
    core.findings(result)["fleet_input"] = record
    executables = job.prepared_console("fleet", adapter, folder)
    scenario = {**scenario, "save": str(source), "executables": executables}
    if scenario["fleet"] != "resolver-reload":
        return scenario
    capture: Scenario = {**scenario, "ticks": 1}
    runs = job.capture_pair(capture, executables, folder)
    saves: dict[str, Path] = {}
    saved: dict[str, list[Any]] = {}
    for role, run in runs.items():
        if run["exit"] or not run["snapshots"]:
            raise RuntimeError("resolver reload capture failed")
        check_resolver(run, "capture", role, result)
        saves[role] = run["snapshots"][-1]
        index = next(
            int(line.split()[2])
            for line in run["log"]
            if line.startswith("FLEET resolver-persist ")
        )
        fields = core.rows(saves[role])[index]
        saved[role] = [
            index,
            fields["train[0]/common[0]/random_bits"],
            fields["train[0]/common[0]/waiting_triggers"],
        ]
        if not all(saved[role][1:]):
            raise RuntimeError("resolver save has empty random/trigger state")
    differences = core.compare_pair(saves, limit=20, stats=result["stats"])
    if differences or resolver_lines(runs["reference"]) != resolver_lines(
        runs["candidate"]
    ):
        result["differences"].extend(differences)
        raise RuntimeError("resolver reload capture differs")
    core.findings(result)["resolver_saved"] = saved
    return {
        **scenario,
        "role_inputs": {role: {"save": str(save)} for role, save in saves.items()},
        "console": ["fleet_scenario resolver-inspect", "unpause"],
    }


def resolver_lines(run: core.Run, name: str = "") -> list[str]:
    return [line for line in run["log"] if line.startswith(f"FLEET resolver-{name}")]


def check_resolver(run: core.Run, mode: str, role: str, result: core.Result) -> None:
    """Every probe ran, over all four vehicle types and all 40 relative scopes."""
    problems = [
        f"missing {line}"
        for line in (
            "FLEET resolver-reinstalled true true",
            "FLEET resolver-checkpoint complete",
        )
        if line not in run["log"]
    ]
    probes = [line.split() for line in resolver_lines(run, "variables ")]
    if [(probe[2], probe[4]) for probe in probes] != [
        (str(kind), "169") for kind in (TRAIN, ROAD, SHIP, AIRCRAFT)
    ]:
        problems.append("incomplete resolver variables")
    for name, least in (("relative-matrix", 40), ("aircraft", 512)):
        rows = [line.split() for line in resolver_lines(run, f"{name} ")]
        if len(rows) != 1 or int(rows[0][2]) < least:
            problems.append(f"incomplete resolver {name}")
    reload = resolver_lines(run, "grf-reload ")
    if len(reload) != 1 or not reload[0].startswith(
        "FLEET resolver-grf-reload true true true "
    ):
        problems.append("a native reload lost random bits or triggers")
    result["problems"].extend(f"{mode}/{role}: {problem}" for problem in problems)


def check(
    scenario: Scenario,
    run: core.Run,
    mode: core.Mode,
    role: core.Role,
    result: core.Result,
) -> None:
    if "fleet" not in scenario or run["exit"] or not run["snapshots"]:
        return
    if "command_steps" in scenario:
        commands.check_steps(scenario, run, mode, role, result)
    elif scenario["fleet"] == "resolver":
        check_resolver(run, mode, role, result)
    else:
        saved = map(str, core.findings(result)["resolver_saved"][role])
        if f"FLEET resolver-saved {' '.join(saved)}" not in run["log"]:
            result["problems"].append(
                f"{mode}/{role}: resolver saved random/trigger state changed"
            )
        if [row.split()[4] for row in resolver_lines(run, "variables ")] != ["169"]:
            result["problems"].append(f"{mode}/{role}: incomplete resolver variables")
    if scenario["fleet"] in BRANCHES:
        core.findings(result)[f"{mode}_{role}_branches"] = branch_witnesses(
            scenario, run, role, "vehicle_transactions", BRANCHES[scenario["fleet"]]
        )
