"""Infrastructure script API observations (#666).

An AI and a GameScript in deity, company and invalid-company modes print
``INFRA`` records through the production API boundary: map and tile query
results over every tile and the boundary tiles, slope, corner, transport and
price values, buildable rectangles, and test- and exec-mode command results with
their last error and cost, including refused preconditions. The town, industry and
subsidy getters run in every role, and the GameScript runs their commands (#635).
World equality alone misses these return, error and order differences; the ordinary
comparator also compares the logs, snapshots and exit saves.
"""

import re
import shutil
from pathlib import Path
from typing import Any, NotRequired

from . import core
from .models import CANDIDATE_BOTH

AI_FOLDER = "script-infrastructure-ai"
CONSOLE = ["start_ai MigrationInfra", "unpause"]
# The per-tile sweeps need many opcodes; a larger budget and the fastest AI
# speed finish them in fewer ticks than the default limits.
SETTINGS = {
    "game_scripts": {"MigrationInfraGS": ""},
    "gui": {"ai_developer_tools": "true"},
    "script": {"script_max_opcode_till_suspend": "250000"},
    "difficulty": {"competitor_speed": "4"},
}
WHO = ("ai", "gs.deity", "gs.company", "gs.invalid")
# Each probe ends with this record; absence means a script stopped early.
DONE = tuple(f"{who} done" for who in WHO)


class Scenario(core.Scenario):
    script_infrastructure: bool
    script_road_fatal: NotRequired[bool]
    script_policy1: NotRequired[bool]


def scenarios(soak: bool) -> list[Scenario]:
    """Temperate, plus arctic snow and tropic desert/rainforest terrain branches."""
    del soak
    return [
        {
            "name": f"script-infrastructure-tile{suffix}",
            "kind": "generate",
            "script_infrastructure": True,
            "ticks": 8000,
            "seed": 666,
            "map_log2": 6,
            "land_generator": 1,
            "console": CONSOLE,
            "settings": {
                **SETTINGS,
                "game_creation": {"landscape": climate},
                "construction": {
                    "build_on_slopes": slopes,
                    "raw_industry_construction": policy,
                },
                "economy": {
                    # ET_ORIGINAL: SetProductionLevel asserts that the industry uses it.
                    "type": 0,
                    "infrastructure_maintenance": maintenance,
                    "found_town": policy,
                    "station_noise_level": noise,
                },
            },
        }
        for suffix, climate, slopes, maintenance, policy, noise in (
            # The monthly infrastructure costs are zero with maintenance off.
            ("", "temperate", "true", "true", 2, "true"),
            # LookupWithoutBuildOnSlopes is reached only with the setting off.
            ("-arctic", "arctic", "false", "false", 0, "false"),
        )
    ]


def uses_ai(scenario: dict[str, Any]) -> bool:
    return "script_infrastructure" in scenario


def install(scenario: dict[str, Any], run_dir: Path) -> None:
    if not uses_ai(scenario):
        return
    source = Path(scenario["scenario_ai"])
    overrides = ("fatal.nut", "policy1_ai.nut", "policy1_gs.nut")
    for kind in ("ai",) if scenario.get("script_road_fatal") else ("ai", "game"):
        for folder in (source / kind).iterdir():
            target = run_dir / kind / folder.name
            shutil.copytree(folder, target)
            # The probe files both scripts get beside their own `main.nut`, which requires them.
            for probe in sorted(source.glob("*.nut")):
                if probe.name not in overrides:
                    shutil.copy(probe, target / probe.name)
            if scenario.get("script_road_fatal"):
                shutil.copy(source / "fatal.nut", target / "main.nut")
            elif scenario.get("script_policy1"):
                name = "policy1_ai.nut" if kind == "ai" else "policy1_gs.nut"
                shutil.copy(source / name, target / "main.nut")


def _check_policy1_probe(
    scenario: Scenario, job: core.Job, result: core.Result
) -> None:
    """Verify raw_industry_construction=1 (direct raw build) in company and deity modes."""
    probe: Scenario = {
        **scenario,
        "script_policy1": True,
        "ticks": 64,
        "settings": {
            **scenario["settings"],
            "game_creation": {"landscape": "tropic"},
            "construction": {
                "build_on_slopes": "true",
                "raw_industry_construction": 1,
            },
            "economy": {
                "type": 0,
                "infrastructure_maintenance": "false",
                "found_town": 1,
                "station_noise_level": "false",
            },
        },
    }
    runs = job.capture_pair(probe, job.binaries, job.out, name="raw-industry-policy-1")
    observed: dict[str, list[str]] = {}
    for role, run in runs.items():
        if run["exit"]:
            raise RuntimeError(
                f"{role} raw-industry policy=1 probe exited {run['exit']}"
            )
        records = observations(run["log"])
        if "ai policy1 done" not in records or "gs policy1 done" not in records:
            raise RuntimeError(f"{role} raw-industry policy=1 probe incomplete")
        for who in ("ai", "gs.company"):
            # industrytype <id> <valid> <raw> <proc> <incr> <cost> <can_build> <can_prospect> ...
            if not any(
                len(parts := r.split()) >= 10
                and parts[0] == who
                and parts[1] == "industrytype"
                and parts[3] == "1"
                and parts[4] == "1"
                and parts[8] == "1"
                and parts[9] == "0"
                for r in records
            ):
                raise RuntimeError(
                    f"{role} {who} raw-industry policy=1 did not allow CanBuildIndustry"
                )
        observed[role] = records
    if observed["candidate"] != observed["reference"]:
        raise RuntimeError("raw-industry policy=1 observations differ")
    core.findings(result)["script_raw_industry_policy_1"] = len(observed["candidate"])


def prepare(scenario: Scenario, job: core.Job, result: core.Result) -> Scenario:
    if scenario["name"] != "script-infrastructure-tile":
        return scenario
    probe: Scenario = {
        **scenario,
        "script_road_fatal": True,
        "ticks": 1000,
        "settings": {
            key: value
            for key, value in scenario["settings"].items()
            if key != "game_scripts"
        },
    }
    runs = job.capture_pair(probe, job.binaries, job.out, name="road-slope-fatal")
    for role, run in runs.items():
        output = run["stdout"] + "\n".join(run["log"]).encode()
        if (
            not isinstance(run["exit"], int)
            or run["exit"] == 0
            or "road-slope fatal" not in observations(run["log"])
            or "road-slope returned" in observations(run["log"])
            or b"Reason: NOT_REACHED triggered at line " not in run["stdout"]
            or b"panicked at" in output
        ):
            raise RuntimeError(f"{role} script road slope native fatal path missing")
        # The reason names the file of the `NOT_REACHED` that ended the game: the
        # original's inline `slope_func.h` helper, and the candidate's Rust site in
        # `script_road.rs` (#997).
        reason = re.search(
            rb"Reason: NOT_REACHED triggered at line \d+ of ([^\r\n]+)", run["stdout"]
        )
        original = job.original_twice() or (
            role == "reference" and job.env.get(CANDIDATE_BOTH) != "1"
        )
        site = b"slope_func.h" if original else b"script_road.rs"
        if reason is None or not reason.group(1).endswith(site):
            raise RuntimeError(f"{role} NOT_REACHED does not name {site.decode()}")
    core.findings(result)["script_road_slope_fatal"] = {
        role: run["exit"] for role, run in runs.items()
    }
    _check_policy1_probe(scenario, job, result)
    return scenario


def game_args(scenario: dict[str, Any]) -> list[str]:
    # Script prints log at level 2.
    return ["-d", "script=2"] if uses_ai(scenario) else []


def observations(lines: list[str]) -> list[str]:
    return [line.split("INFRA ", 1)[1] for line in lines if "INFRA " in line]


# Records every role prints (#1200): the infrastructure counts and costs, the town and
# cargo tile queries, the road maintenance factors, and the dock and lock removals and the
# dock's invalid station, which only these records call.
REQUIRED = (
    "{who} infrastructure 254 ",
    "{who} tile.town ",
    "{who} tile.cargo ",
    "{who} road.maintenance ",
    "{who} rail.maintenance ",
    "{who}.exec cmd.dock-bad-station ",
    "{who}.exec cmd.dock-remove ",
    "{who}.exec cmd.lock-remove ",
    "{who}.exec cmd.bridge-invalid-255 0 ",
    "{who}.exec cmd.bridge-invalid-256 0 ",
    "{who}.exec cmd.bridge-invalid-4294967295 0 ",
    "{who}.exec bridge-road-approach-before ",
    "{who}.exec bridge-road-approach ",
    "{who}.exec cmd.grf-default ",
    "{who}.exec grf-default-site ",
    "{who}.exec bridge-road-site ",
    # The engine API (#1345): the first and last swept IDs and each engine list.
    "{who} engine -1 ",
    "{who} engine 256 ",
    "{who} engine.list 0 ",
    "{who} engine.list 1 ",
    "{who} engine.list 2 ",
    "{who} engine.list 3 ",
    # The vehicle API (#1345): both ends of the swept IDs and the lists, before and after.
    "{who} vehicle -1 ",
    "{who} vehicle 40 ",
    "{who} vehicle.disabled ",
    "{who} vehicle.list default ",
    "{who}.after vehicle.list all ",
    "{who}.after vehicle.list station ",
    "{who}.after vehicle.list depot ",
    "{who}.after vehicle.list shared ",
    "{who}.after vehicle.list group ",
    "{who}.exec cmd.vehicle-name-long ",
    # orders.nut (#1345): both ends of the swept IDs, and the date, random and NewGRF calls.
    "{who}.after order -1 current ",
    "{who}.after order 40 current ",
    "{who}.after order.conditions ",
    "{who}.after order.tile airport ",
    "{who}.after date 0 ",
    "{who}.after date.compose ",
    "{who}.after random.chance ",
    "{who}.after newgrf ",
    "{who}.exec cmd.order-unshare-none ",
    # towns.nut and industries.nut: the getters of each role.
    "{who} town.state ",
    "{who} town.cargo ",
    "{who} town.distance ",
    "{who} list.town-effect 6:",
    "{who} industry.state ",
    "{who} industry.cargo ",
    "{who} industry.distance ",
    "{who} industry.tiles ",
    "{who} industrytype.resolve ",
    "{who} subsidies ",
)
# What a deity's control of company 0's engine shows: the engine is buildable, then lost, then
# buildable again, and each refused call leaves its error.
ENGINE_CONTROL = (
    re.compile(r"gs\.deity\.exec engine-seen\.before \d+ 11 "),
    re.compile(r"gs\.deity\.exec cmd\.engine-disable 1 "),
    re.compile(r"gs\.deity\.exec engine-seen\.disabled 00 "),
    re.compile(r"gs\.deity\.exec cmd\.engine-enable 1 "),
    re.compile(r"gs\.deity\.exec engine-seen\.enabled 11 "),
    re.compile(
        r"gs\.deity\.exec cmd\.engine-disable-invalid 0 err=ERR_PRECONDITION_FAILED "
    ),
    re.compile(
        r"gs\.deity\.exec cmd\.engine-enable-company 14 0 err=ERR_PRECONDITION_FAILED "
    ),
    re.compile(
        r"gs\.company\.exec cmd\.engine-disable 0 err=ERR_PRECONDITION_INVALID_COMPANY "
    ),
)
# The vehicle commands (#1345) that must have succeeded in both company roles.
VEHICLES_SUCCEEDED = (
    "airport",
    "build-estimate",
    "build-bus",
    "build-plane",
    "build-refit",
    "build-train",
    "build-wagon",
    "build-ship",
    "clone",
    "clone-shared",
    "depot",
    "group-move",
    "move-chain",
    "move-negative",
    "move-wagon",
    "name",
    "order-depot",
    "order-hangar",
    "order-rail-depot",
    "order-station",
    "order-stop",
    "order-water-depot",
    "order-waypoint",
    "refit",
    "reverse-bus",
    "reverse-train",
    "sell",
    "sell-wagon",
    "sell-wagon-chain",
    "service",
    "start-bus",
    "start-ship",
    "start-train",
)
# A capacity query whose command refuses gives the original's -1 as an unsigned number: a
# build off a depot and off the map, and a deity's refit of a company's vehicle.
VEHICLE_RECORDS = (
    r"ai\.exec vehicle\.build-capacity no-depot 4294967295$",
    r"ai\.exec vehicle\.build-capacity off-map 4294967295$",
    r"gs\.company\.exec vehicle\.build-capacity no-depot 4294967295$",
    r"gs\.company\.exec vehicle\.build-capacity off-map 4294967295$",
    r"gs\.deity\.end vehicle \d+ 11.* refit=-1,4294967295,",
    # The deity's closing pass over the companies' vehicles ran to its last list, and each
    # company's hangar lists its aircraft from any tile of the airport.
    r"gs\.deity\.end vehicle\.list default ",
    r"ai\.exec vehicle\.list hangar 1: (\d+) \| 1: \1$",
    r"gs\.company\.exec vehicle\.list hangar 1: (\d+) \| 1: \1$",
)
# The group, cargo, company and object type API (#1345): what every role prints before and after
# its commands, and the end of the commands.
COMPANY_REQUIRED = tuple(
    f"{{who}}{after} {name} "
    for after in ("", ".after")
    for name in (
        "group -1",
        "group.wagon-removal",
        "company -1",
        "company 15",
        "company.quarters 254",
        "company.own",
        "cargo -1",
        "cargo 64",
        "cargo.list industry",
        "cargo.list station",
        "object.types",
        "object.list",
        "object.resolve",
    )
)
# The commands that must have succeeded in both company roles.
COMPANIES_SUCCEEDED = (
    "company-bus-default",
    "company-bus-primary",
    "company-gender-back",
    "company-gender-other",
    "company-hq",
    "company-loan-decrease",
    "company-loan-increase",
    "company-loan-minimum",
    "company-loan-same",
    "company-name",
    "company-name-back",
    "company-president",
    "company-president-back",
    "company-primary",
    "company-renew",
    "company-secondary",
    "group-create-below",
    "group-create-child",
    "group-create-top",
    "group-delete-below",
    "group-delete-top",
    "group-move",
    "group-move-default",
    "group-name",
    "group-parent",
    "group-primary",
    "group-protect",
    "group-replace",
    "group-secondary",
    "group-stop",
    "group-wagon-removal-changed",
    "group-wagon-removal-restored",
    "group-wagon-removal-same",
    "object-build",
)
# What the commands left: names too long for a command plan's inline bytes, the deity's maximum
# loan rounded down and reset, and a monitor query for a town.
COMPANY_RECORDS = (
    *(
        pattern
        for who in (r"ai", r"gs\.company")
        for pattern in (
            rf"{who}\.exec after\.group-name \d+ 1. name=Thirty-one characters in a name ",
            rf"{who}\.exec after\.company-name 0 .* name=Thirty-one characters in a name/",
            rf"{who}\.exec after\.company-president 0 .*/Thirty-one characters in a name:",
        )
    ),
    r"gs\.deity\.exec max-loan\.123456 120000$",
    r"gs\.deity\.exec max-loan\.2000000000 2000000000$",
    r"gs\.deity monitors ",
    r"gs\.company monitors ",
    r"gs\.invalid monitors ",
)
# The order commands (#1345) that must have succeeded in both company roles, whatever the
# others gave.
ORDERS_SUCCEEDED = (
    "append-conditional",
    "append-halt",
    "append-nearest",
    "compare-0-5",
    "compare-4-7",
    "condition-0",
    "condition-3",
    "condition-4",
    "condition-5",
    "condition-6",
    "copy",
    "flags-depot-5",
    "flags-estimate",
    "flags-nearest-265",
    "flags-plane-4",
    "flags-station-101",
    "flags-station-137",
    "flags-station-2",
    "flags-train-current",
    "flags-waypoint-3",
    "insert-conditional",
    "insert-conditional-current",
    "insert-current",
    "insert-estimate",
    "insert-front",
    "jump",
    "location-0",
    "location-1",
    "location-2",
    "move-current",
    "move-down",
    "move-up",
    "plane-airport",
    "plane-hangar",
    "plane-refit",
    "refit-depot",
    "refit-none",
    "refit-station",
    "remove-current",
    "sent",
    "sent-flags",
    "sent-refit",
    "share",
    "ship-nearest",
    "ship-service",
    "skip",
    "speed-160",
    "unshare",
    "unshare-again",
    "value-0-33",
    "void",
    "void-append",
    "void-remove",
    "waypoint",
)
# What the order commands leave: every part of a station order changed by one call, a maximum
# speed that comes back from the game's unit, a void order, and a bus whose current order is a
# depot order outside its list. A deity reads the orders of a company's vehicles.
ORDER_RECORDS = (
    r"{who}\.exec orders flags-station-101 0 1100000 .* flags=101 ",
    r"{who}\.exec orders speed-160 \d+ 1000100 .* jump=\S+:2:\d:160 ",
    r"{who}\.exec orders void \d+ 1000010 .* flags=65535 ",
    r"{who}\.exec orders sent [1-9]\d* 0$",
)
DEITY_ORDERS = r"gs\.deity\.end order \d+ 0 1\d{6} "
# The town, industry and subsidy commands of the GameScript that must have succeeded, by mode;
# each is followed by its town's or industry's getters.
SUCCEEDED = {
    "gs.deity": (
        "town-name",
        "town-text",
        "town-goal-1234",
        "town-growth--1",
        "town-growth-0",
        "town-growth-880",
        "town-rating-100",
        "town-expand",
        "town-found",
        "industry-text",
        "industry-flags-5",
        "industry-supplier-0",
        "industry-consumer-0",
        "industry-level-128",
        "industry-build",
        "subsidy-industry",
        "subsidy-town",
    ),
    "gs.company": ("town-action-0", "town-action-4"),
}
# The station API (#1345): both ends of the swept IDs and airport types, and each kind of list,
# in every role.
STATIONS = (
    "{who}.after station -1 ",
    "{who}.after station 24 ",
    "{who}.after station.cargo 0 ",
    "{who}.after station.cargo-lists 0 ",
    "{who}.after station.tile-lists 0 ",
    "{who}.after station.tiles ",
    "{who}.after airport.type -1 ",
    "{who}.after airport.type 256 ",
    "{who}.after station.list type ",
    "{who}.after station.list vehicle ",
    "{who}.after station.list depot ",
    "{who}.after station.industry -1 ",
    "{who}.exec cmd.station-remove-road ",
)
# What the station commands leave in both company roles: the airport closed, then open, and a
# station and a waypoint with each name, the longest of them through the plan's spill vector.
STATIONS_CHANGED = (
    r"{who}\.exec station\.closed 110 .* closed=1 ",
    r"{who}\.exec station\.opened 110 .* closed=0 ",
    r"{who}\.exec station\.named station short station {who}\.exec ",
    r"{who}\.exec station\.named station long {who}\.exec s+ ",
    r"{who}\.exec station\.named station wide \S{{31}} ",
    r"{who}\.exec station\.named waypoint short waypoint {who}\.exec ",
    r"{who}\.exec station\.named waypoint long {who}\.exec w+ ",
    r"{who}\.exec station\.named waypoint wide \S{{31}} ",
)
COMMAND = re.compile(r"(\S+) cmd\.(\S+) (\d+) err=(\S+) cost=\S+ ticks=(\d+)$")


def missing(records: list[str]) -> list[str]:
    problems = [done for done in DONE if not any(r.startswith(done) for r in records)]
    problems += [
        prefix.format(who=who)
        for who in WHO
        for prefix in REQUIRED
        if not any(r.startswith(prefix.format(who=who)) for r in records)
    ]
    problems += [
        pattern.pattern
        for pattern in ENGINE_CONTROL
        if not any(pattern.match(r) for r in records)
    ]
    problems += [
        pattern
        for pattern in VEHICLE_RECORDS
        if not any(re.match(pattern, r) for r in records)
    ]
    problems += missing_companies(records)
    problems += orders(records)
    problems += [
        problem for who in ("ai", "gs.company") for problem in company(records, who)
    ]
    commands = {m.group(1, 2, 3) for r in records if (m := COMMAND.match(r))}
    problems += [
        f"{who} {name} succeeded"
        for who, names in SUCCEEDED.items()
        for name in names
        if (f"{who}.exec", name, "1") not in commands
    ]
    problems += [
        f"{who} {part} commands finished"
        for who in WHO[1:]
        for part in ("town", "industry")
        if not any(r.startswith(f"{who}.exec {part}.commands-done ") for r in records)
    ]
    problems += stations(records)
    return problems


def stations(records: list[str]) -> list[str]:
    """The station API records a role lacks."""
    problems: list[str] = [
        prefix.format(who=who)
        for who in WHO
        for prefix in STATIONS
        if not any(r.startswith(prefix.format(who=who)) for r in records)
    ]
    problems += [
        pattern
        for who in ("ai", "gs.company")
        for pattern in (
            changed.replace("{who}", re.escape(who)).format()
            for changed in STATIONS_CHANGED
        )
        if not any(re.match(pattern, r) for r in records)
    ]
    return problems


def missing_companies(records: list[str]) -> list[str]:
    """The records and commands of `companies.nut` that are absent."""
    problems = [
        prefix.format(who=who)
        for who in WHO
        for prefix in COMPANY_REQUIRED
        if not any(r.startswith(prefix.format(who=who)) for r in records)
    ]
    problems += [
        pattern
        for pattern in COMPANY_RECORDS
        if not any(re.match(pattern, r) for r in records)
    ]
    commands = {m.group(1, 2, 3) for r in records if (m := COMMAND.match(r))}
    return problems + [
        f"{who} {name} succeeded"
        for who in ("ai", "gs.company")
        for name in COMPANIES_SUCCEEDED
        if (f"{who}.exec", name, "1") not in commands
    ]


def orders(records: list[str]) -> list[str]:
    """What the order API must show in the company roles and to the deity."""
    commands = {m.group(1, 2, 3) for r in records if (m := COMMAND.match(r))}
    patterns = [DEITY_ORDERS]
    problems = []
    for who in ("ai", "gs.company"):
        problems += [
            f"{who} order-{name} succeeded"
            for name in ORDERS_SUCCEEDED
            if (f"{who}.exec", f"order-{name}", "1") not in commands
        ]
        patterns += [
            pattern.replace("{who}", re.escape(who)) for pattern in ORDER_RECORDS
        ]
    return problems + [
        pattern
        for pattern in patterns
        if not any(re.match(pattern, r) for r in records)
    ]


def company(records: list[str], who: str) -> list[str]:
    """What a company-mode role must show: an executed command that resumed after its own
    suspension beside its successful estimate, which returns at once; a refused command with its
    error; the road bridge's successful build, whose two continuations build and connect the
    road on the open tile beyond each head; and the default station BuildNewGRFRailStation
    builds with no NewGRF answering; and the vehicle commands on the vehicles it built."""
    commands = [m.groups() for r in records if (m := COMMAND.match(r))]
    estimates = {
        name
        for role, name, result, _, ticks in commands
        if role == f"{who}.test" and result == "1" and ticks == "0"
    }
    problems = []
    if not any(
        role == f"{who}.exec" and result == "1" and int(ticks) > 0 and name in estimates
        for role, name, result, _, ticks in commands
    ):
        problems.append(f"{who} resumed command beside its estimate")
    if not any(
        role == f"{who}.exec" and result == "0" and error != "ERR_NONE"
        for role, _, result, error, _ in commands
    ):
        problems.append(f"{who} refused command with its error")
    problems += [
        f"{who} vehicle-{name} succeeded"
        for name in VEHICLES_SUCCEEDED
        if not any(
            role == f"{who}.exec" and command == f"vehicle-{name}" and result == "1"
            for role, command, result, _, _ in commands
        )
    ]
    open_ = "end-road=0 start-road=0 end-connected=0 start-connected=0"
    built = "end-road=1 start-road=1 end-connected=1 start-connected=1"
    if (
        f"{who}.exec bridge-road-approach-before {open_}" not in records
        or not any(
            role == f"{who}.exec" and name == "bridge-road-open" and result == "1"
            for role, name, result, _, _ in commands
        )
        or f"{who}.exec bridge-road-approach {built}" not in records
    ):
        problems.append(f"{who} road bridge with both approaches open, then built")
    if (
        not any(
            role == f"{who}.exec" and name == "grf-default" and result == "1"
            for role, name, result, _, _ in commands
        )
        or f"{who}.exec grf-default-tile 1" not in records
    ):
        problems.append(f"{who} default NewGRF rail station built")
    return problems


def check(
    scenario: dict[str, Any],
    run: dict[str, Any],
    mode: str,
    role: str,
    result: dict[str, Any],
) -> None:
    if not uses_ai(scenario):
        return
    records = observations(run["log"])
    problems = missing(records)
    if problems:
        raise ValueError(f"{role} infrastructure API evidence incomplete: {problems}")
    result[f"{mode}_{role}_script_infrastructure"] = records
    if (
        role == "candidate"
        and records != result[f"{mode}_reference_script_infrastructure"]
    ):
        result["problems"].append(f"{mode}: infrastructure API observations differ")
