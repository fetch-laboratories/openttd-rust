"""Company takeover, competitor and identity witnesses using real reference-built AI companies."""

import datetime
import hashlib
import lzma
import struct
from pathlib import Path
from typing import Any, Literal, NotRequired

from . import core
from .core import (
    EMPTY_AI,
    ROOT,
    Reader,
    ai_config,
    compare_pair,
    patch,
    read_save,
    rows,
    set_ai_slots,
)

AI_FOLDER = "company-scenario-ai"


class Scenario(core.Scenario):
    companies: NotRequired[str]
    company_setup: NotRequired[bool]


def scenarios(soak: bool) -> list[Scenario]:
    save_1996 = str(ROOT / "migration/saves/padhattan-ridge-1996.sav")
    items: list[Scenario] = [
        {
            "name": f"companies-{operation}",
            "kind": "save",
            "companies": operation,
            "short_checkpoint": True,
            "save": save_1996,
            "console": ["unpause"],
            "ticks": ticks,
        }
        for operation, ticks in (
            ("acquire", 180),
            ("competitor-reload", 120),
            ("colours", 20),
        )
    ]
    items += [
        {
            "name": "companies-fallback-name",
            "kind": "save",
            "companies": "fallback-name",
            "short_checkpoint": True,
            "save": save_1996,
            "console": ["setting difficulty.disasters 0", "unpause"],
            "ticks": 20,
        },
        {
            "name": "companies-recession",
            "kind": "save",
            "companies": "recession",
            "save": save_1996,
            "console": [
                "setting difficulty.economy 1",
                "setting difficulty.disasters 0",
                "unpause",
            ],
            "ticks": 14 * 31 * core.TICKS_PER_DAY,
        },
        {
            "name": "companies-bankrupt-rail",
            "kind": "save",
            "companies": "bankrupt-rail",
            "short_checkpoint": True,
            "save": str(ROOT / "migration/saves/world-busy-grown.sav"),
            "console": ["unpause"],
            "ticks": 10,
        },
    ]
    return items


def uses_ai(scenario: Scenario) -> bool:
    return "companies" in scenario and scenario["companies"] not in (
        "recession",
        "bankrupt-rail",
    )


def install(scenario: Scenario, run_dir: Path) -> None:
    if not uses_ai(scenario):
        return
    core.install_ai(
        scenario,
        run_dir,
        "companies",
        f"COMPANY_SETUP <- {str(scenario.get('company_setup', False)).lower()};\n"
        f'COMPANY_ACTION <- "{scenario["companies"]}";\n',
    )
    if "exec colours-capture.scr" in scenario.get("console", ()):
        (run_dir / "colours-capture.scr").write_text(
            f"script {run_dir / 'colours-capture.log'}\n"
            + "start_ai MigrationCompanies\n" * 15
            + "script\n"
            + "unpause\n"
        )


def configure_competitors(path: Path, record: dict[str, Any]) -> None:
    """Declare fixed local scripts for vacant slots; preserve running AI data."""
    elements = dict(read_save(path)["AIPL"]["elements"])
    for index in (3, 4):
        if elements[index] != EMPTY_AI:
            raise RuntimeError("competitor input slot already has an AI configured")
        record["assignments"].append(
            ["AIPL", index, "configuration", "MigrationCompanies"]
        )
    config = ai_config(b"MigrationCompanies")
    prepared = set_ai_slots(path.read_bytes(), {3: config, 4: config})
    path.write_bytes(prepared)
    record["sha256"] = hashlib.sha256(prepared).hexdigest()


def _prepare_competitor_reload(
    scenario: Scenario,
    job: core.Job,
    prepared: Path,
    record: dict[str, Any],
    result: core.Result,
) -> Scenario:
    folder = prepared.parent
    capture_spec: Scenario = {
        **scenario,
        "companies": "competitors",
        "save": str(prepared),
        "ticks": 120,
    }
    runs = job.capture_pair(capture_spec, job.binaries, folder / "reload")
    saves: dict[str, Path] = {}
    traces: dict[str, list[str]] = {}
    for role, run in runs.items():
        if run["exit"] or not run["snapshots"]:
            raise RuntimeError("company competitor capture failed")
        check_competitors(capture_spec, run, prepared, run["snapshots"][-1])
        saves[role] = run["snapshots"][-1]
        traces[role] = [
            line
            for line in run["log"]
            if "COMPANY-START " in line or "COMPANY-NEW " in line
        ]
    differences = compare_pair(saves, limit=20, stats=result["stats"])
    if differences or traces["reference"] != traces["candidate"]:
        result["differences"].extend(differences)
        raise RuntimeError("company competitor capture differs")
    reloaded: dict[str, Path] = {}
    for role, save in saves.items():
        target = folder / f"reload-input-{role}.sav"
        record[f"reload_{role}"] = patch(save, target, {})
        reloaded[role] = target
    core.findings(result)["company_input"] = record
    return {
        **scenario,
        "save": str(reloaded["reference"]),
        "role_inputs": {role: {"save": str(path)} for role, path in reloaded.items()},
    }


def _prepare_random_draw(
    scenario: Scenario, job: core.Job, result: core.Result
) -> Scenario:
    folder = job.out / scenario["name"] / "input"
    normalized, record = core.normalize(Path(scenario["save"]), folder / "normalized")
    operation = scenario["companies"]
    if operation == "recession":
        target = folder / "recession-input.sav"
        patched = patch(normalized, target, {"ECMY": {0: {"fluct": 1}}})
        core.findings(result)["company_input"] = {**patched, "normalized": record}
        return {**scenario, "save": str(target)}
    setup: Scenario = {
        **scenario,
        "save": str(normalized),
        "ticks": 2,
        "console": [
            "setting difficulty.disasters 0",
            "start_ai MigrationCompanies",
            "unpause",
        ],
    }
    built = job.cached_reference("companies-fallback-setup", setup, desync=False)
    if built["exit"] or not built["snapshots"]:
        raise RuntimeError("companies-fallback-name setup failed")
    fixture = built["snapshots"][-1]
    companies = rows(fixture, "PLYR")
    town4 = rows(fixture, "CITY")[4]
    if 1 not in companies or companies[0]["name_2"] != town4["townnameparts"]:
        raise RuntimeError("companies-fallback-name setup lacks colliding company 0/1")
    target = folder / "fallback-name-input.sav"
    patched = patch(
        fixture,
        target,
        {
            "PLYR": {
                1: {
                    "name_1": 0x6001,  # STR_SV_UNNAMED.
                    "name_2": 0,
                    "president_name_1": 0x0F41,  # != SPECSTR_PRESIDENT_NAME (0x70E7).
                    "last_build_coordinate": town4["xy"],
                }
            }
        },
    )
    core.findings(result)["company_input"] = {**patched, "normalized": record}
    return {**scenario, "save": str(target)}


def _prepare_colours(
    scenario: Scenario, job: core.Job, result: core.Result
) -> Scenario:
    """Fill all 14 AI slots (exhausting all 15 colours and testing the 15th start_ai refusal),
    then patch PLYR[1, 2] to collide on CITY[0]'s town name and trigger live offline
    OnTick_Companies CCA_NEW_AI at MAX_COMPANIES."""
    folder = job.out / scenario["name"] / "input"
    normalized, record = core.normalize(Path(scenario["save"]), folder / "normalized")
    capture: Scenario = {
        **scenario,
        "save": str(normalized),
        "ticks": 1,
        "console": ["exec colours-capture.scr"],
    }
    runs = job.capture_pair(capture, job.binaries, folder / "capture")
    saves: dict[str, Path] = {}
    for role, run in runs.items():
        if run["exit"] or not run["snapshots"]:
            raise RuntimeError(f"companies-colours capture failed ({role})")
        final = run["snapshots"][-1]
        after = rows(final, "PLYR")
        if len(after) != 15 or len({c["colour"] for c in after.values()}) != 15:
            raise RuntimeError(
                f"companies-colours capture ({role}) did not exhaust all 15 colours"
            )
        if sum(c["is_ai"] for c in after.values()) != 14:
            raise RuntimeError(
                f"companies-colours capture ({role}) did not create 14 AIs"
            )
        log_path = Path(run["dir"]) / "colours-capture.log"
        log_text = log_path.read_text() if log_path.exists() else ""
        if "no more free slots" not in log_text:
            raise RuntimeError(
                f"companies-colours capture ({role}) lacked 15th start_ai refusal"
            )
        saves[role] = final
    differences = compare_pair(saves, limit=20, stats=result["stats"])
    if differences:
        result["differences"].extend(differences)
        raise RuntimeError("companies-colours capture differs")
    # Patch two saved AIs to share CITY[0]'s non-zero coordinate so a full 15-tick
    # OnTick_Companies cycle resolves the two-company town-name collision branch, and convert
    # PLYR[14] to human (13 AIs < max_no_competitors=14 while 15 companies fill MAX_COMPANIES)
    # so offline OnTick_Companies posts and executes CCA_NEW_AI at capacity.
    town0_xy = rows(saves["reference"], "CITY")[0]["xy"]
    if not town0_xy:
        raise RuntimeError("companies-colours: CITY[0].xy is zero")
    changes: dict[str, dict[int, dict[str, Any]]] = {
        "PLYR": {
            1: {
                "name_1": 0x6001,  # STR_SV_UNNAMED.
                "name_2": 0,
                "last_build_coordinate": town0_xy,
            },
            2: {
                "name_1": 0x6001,  # STR_SV_UNNAMED.
                "name_2": 0,
                "last_build_coordinate": town0_xy,
            },
            14: {"is_ai": 0},
        },
        "DATE": {
            0: {
                "company_tick_counter": 0,
                "competitors_interval": 0,
                "competitors_interval_elapsed": 0,
                "competitors_interval_fired": True,
            }
        },
        "PATS": {
            0: {
                "difficulty.max_no_competitors": 14,
                "difficulty.competitors_interval": 0,
            }
        },
    }
    prepared: dict[str, Path] = {}
    for role, save in saves.items():
        target = folder / f"colours-input-{role}.sav"
        record[f"patched_{role}"] = patch(save, target, changes)
        cleared = set_ai_slots(target.read_bytes(), {14: EMPTY_AI})
        target.write_bytes(cleared)
        record[f"patched_{role}"]["sha256"] = hashlib.sha256(cleared).hexdigest()
        prepared[role] = target
    core.findings(result)["company_input"] = record
    return {
        **scenario,
        "save": str(prepared["reference"]),
        "role_inputs": {role: {"save": str(path)} for role, path in prepared.items()},
    }


def _prepare_bankrupt(
    scenario: Scenario, job: core.Job, result: core.Result
) -> Scenario:
    """Bankrupt Company 2 on world-busy-grown across rail, signals, crossings, bridges and tunnels."""
    folder = job.out / scenario["name"] / "input"
    folder.mkdir(parents=True, exist_ok=True)
    source = Path(scenario["save"])
    date = rows(source, "DATE")[0]
    next_date = date["date"] + 4
    next_econ = date["economy_date"] + 4
    changes: dict[str, dict[int, dict[str, Any]]] = {
        "DATE": {
            0: {
                "date": next_date,
                "economy_date": next_econ,
                "date_fract": 73,
                "economy_date_fract": 73,
                "days_since_last_month": date["days_since_last_month"] + 4,
            }
        },
        "LGRJ": {
            i: {"join_date": v["join_date"] + 365}
            for i, v in rows(source, "LGRJ").items()
        },
        "PATS": {0: {"difficulty.max_no_competitors": 0}},
        "PLYR": {
            0: {"is_ai": 0},
            1: {"is_ai": 0},
            2: {
                "money": -1_000_000,
                "current_loan": 300_000,
                "max_loan": 300_000,
                "months_of_bankruptcy": 9,
                "is_ai": 0,
            },
            3: {"is_ai": 0},
        },
    }
    target = folder / "bankrupt-rail-input.sav"
    record = patch(source, target, changes)
    cleared = set_ai_slots(target.read_bytes(), {i: EMPTY_AI for i in range(4)})
    target.write_bytes(cleared)
    record["sha256"] = hashlib.sha256(cleared).hexdigest()
    core.findings(result)["company_input"] = record
    return {**scenario, "save": str(target)}


DIRECT_PREPARE = {
    "colours": _prepare_colours,
    "fallback-name": _prepare_random_draw,
    "recession": _prepare_random_draw,
    "bankrupt-rail": _prepare_bankrupt,
}


def prepare(scenario: Scenario, job: core.Job, result: core.Result) -> Scenario:
    if "companies" not in scenario:
        return scenario
    if handler := DIRECT_PREPARE.get(scenario["companies"]):
        return handler(scenario, job, result)
    folder = job.out / scenario["name"] / "input"
    folder.mkdir(parents=True, exist_ok=True)
    source = Path(scenario["save"])
    packed = source.read_bytes()
    raw = folder / "player.sav"
    raw.write_bytes(
        packed
        if packed[:4] == b"OTTN"
        else b"OTTN" + packed[4:8] + lzma.decompress(packed[8:])
    )
    jobs = rows(raw, "LGRJ")
    setup_input = folder / "setup-input.sav"
    setup_record = patch(
        raw,
        setup_input,
        {
            "LGRJ": {i: {"join_date": v["join_date"] + 365} for i, v in jobs.items()},
        },
    )
    setup: Scenario = {
        **scenario,
        "companies": "setup",
        "save": str(setup_input),
        "company_setup": True,
        "ticks": 19000,
        "console": [
            "start_ai MigrationCompanies",
            "start_ai MigrationCompanies",
            "unpause",
        ],
    }
    built = job.cached_reference("companies-setup-19000", setup, desync=False)
    assets = [
        line.split("COMPANY-ASSETS ", 1)[1]
        for line in built["log"]
        if "COMPANY-ASSETS " in line
    ]
    if built["exit"] or len(assets) != 1:
        raise RuntimeError("company preparation did not create actual AI assets")
    fixture = built["snapshots"][-1]
    companies = rows(fixture, "PLYR")
    if (
        set(companies) != {0, 1, 2}
        or "old_economy[1]/performance_history" not in companies[2]
    ):
        raise RuntimeError(
            "company preparation lacks three companies and quarterly histories"
        )
    operation = scenario["companies"]
    finances: dict[int, dict[str, Any]] = {
        1: {
            "money": 500_000,
            "current_loan": 300_000,
            "max_loan": 300_000,
            "months_of_bankruptcy": 0,
            "bankrupt_asked": 0,
            "bankrupt_value": 10_000,
            "bankrupt_timeout": 0,
        },
        2: {"money": 2_000_000},
    }
    # Rank reads old_economy[1].
    for i, score in ((0, 100), (2, 900)):
        finances.setdefault(i, {}).update(
            {f"old_economy[{q}]/performance_history": score for q in (0, 1)}
        )
    if operation == "acquire":
        # Pinned-reference source CompanyCheckBankrupt uses money-loan < -maxloan;
        # month 7 opens the sale.
        finances[1].update(money=-1_000_000, months_of_bankruptcy=7, bankrupt_asked=2)
        # Give the buyers a road vehicle default the acquired company's vehicles lack.
        # The takeover's nested CMD_CHANGE_SERVICE_INT then changes each non-custom
        # interval, and a skipped or failed one shows in the compared vehicles (#1048).
        for buyer in (0, 2):
            finances[buyer]["settings[0]/settings.vehicle.servint_roadveh"] = 170
    date = rows(fixture, "DATE")[0]
    calendar = datetime.date.fromordinal(date["date"] - 365)
    day = datetime.date(calendar.year, 2, 28)
    # Start immediately before the monthly boundary; same calendar/economy input
    # and RNG go to both roles. Pending joins stay beyond the short windows.
    changes: dict[str, dict[int, dict[str, Any]]] = {
        "PLYR": finances,
        "DATE": {
            0: {
                "date": day.toordinal() + 365,
                "economy_date": day.toordinal() + 365,
                "date_fract": 73,
                "economy_date_fract": 73,
                "days_since_last_month": day.day - 1,
            }
        },
        "LGRJ": {
            i: {"join_date": v["join_date"] + 365}
            for i, v in rows(fixture, "LGRJ").items()
        },
    }
    if operation == "competitor-reload":
        # There are already two actor AIs. Cap four requires two successive
        # OnTick Posts. Keep the fixture's dates: startup needs no monthly boundary,
        # and moving time backwards makes existing link-graph edge dates invalid.
        changes["DATE"] = {
            0: {
                "competitors_interval": 0,
                "competitors_interval_elapsed": 0,
                "competitors_interval_fired": True,
            }
        }
        scenario = {
            **scenario,
            "console": [
                "setting difficulty.max_no_competitors 4",
                "setting difficulty.competitors_interval 0",
                "unpause",
            ],
        }
    prepared = folder / "company-input.sav"
    record = patch(fixture, prepared, changes)
    if operation == "competitor-reload":
        configure_competitors(prepared, record)
    record.update(
        committed_source=str(source),
        committed_sha256=hashlib.sha256(packed).hexdigest(),
        setup_input=setup_record,
        setup_console=setup["console"],
        assets=[int(x) for x in assets[0].split()],
        console=scenario["console"],
    )
    if operation == "competitor-reload":
        return _prepare_competitor_reload(scenario, job, prepared, record, result)
    core.findings(result)["company_input"] = record
    from .stations import active_monitors

    active_monitors(prepared, cargoes=(63,), amount=17)
    return {**scenario, "save": str(prepared)}


def check_competitors(
    scenario: Scenario, run: core.Run, source: Path, final: Path
) -> dict[str, Any]:
    """Require runtime creation/events, fixed configurations and saved timer state."""
    before, after = rows(source, "PLYR"), rows(final, "PLYR")
    created = {3, 4}
    reload = scenario["companies"] == "competitor-reload"
    if set(before) != ({0, 1, 2, 3, 4} if reload else {0, 1, 2}):
        raise RuntimeError("competitor input has unexpected company IDs")
    if set(after) != {0, 1, 2, 3, 4}:
        raise RuntimeError("competitor Posts did not create the expected companies")
    log = "\n".join(run["log"])
    for index in created:
        if f"COMPANY-START {index}" not in log:
            raise RuntimeError(f"competitor {index} did not start the local AI")
        # Loading a running AI does not broadcast CompanyNew. An existing actor
        # receiving this event proves creation occurred after input loading.
        if not reload and f"COMPANY-NEW 2 {index}" not in log:
            raise RuntimeError(f"competitor {index} lacks its runtime creation event")
        if not after[index]["is_ai"]:
            raise RuntimeError(f"competitor {index} is not an AI company")
    chunks = read_save(final)
    for index, body in chunks["AIPL"]["elements"]:
        if index not in created:
            continue
        # Running AIPL rows append VM data beyond the table header. Read both
        # declared configuration prefixes without interpreting opaque VM state.
        reader = Reader(body)
        for _ in range(2):
            name = reader.take(reader.gamma()).decode()
            settings = reader.take(reader.gamma())
            version = struct.unpack(">I", reader.take(4))[0]
            if name != "MigrationCompanies" or settings or version != 1:
                raise RuntimeError(
                    f"competitor {index} did not retain its fixed configuration"
                )
    date = rows(final, "DATE")[0]
    if date["competitors_interval_fired"] or not date["competitors_interval"]:
        raise RuntimeError("competitor timer did not reset after startup")
    settings = rows(final, "PATS")[0]
    if (
        settings["difficulty.max_no_competitors"] != 4
        or settings["difficulty.competitors_interval"] != 0
    ):
        raise RuntimeError("competitor settings did not take effect")
    return {
        "created": [] if reload else sorted(created),
        "reloaded": sorted(created) if reload else [],
        "timer": {
            key: value for key, value in date.items() if key.startswith("competitors_")
        },
    }


def check_acquisition(
    run: core.Run, source: Path, final: Path, result: core.Result
) -> None:
    """Require the merger, and that the buyer has what the company owned."""

    def require(condition: object, message: str) -> None:
        if not condition:
            raise RuntimeError(f"company acquire: {message}")

    depot, station, vehicle, group = core.findings(result)["company_input"]["assets"]
    for cid in ("CMDL", "CMPU"):
        old = {v["number"]: v["amount"] for v in rows(source, cid).values()}
        new = {v["number"]: v["amount"] for v in rows(final, cid).values()}
        require(
            old and new == {k: v for k, v in old.items() if (k >> 25) & 15 != 1},
            "selective monitor cleanup " + cid,
        )
    log = "\n".join(run["log"])
    require(
        1 not in rows(final, "PLYR")
        and "COMPANY-MERGER-END" in log
        and "COMPANY-CHECK merger-test-unchanged true" in log,
        "native test/execute merger absent",
    )
    vehs = rows(final, "VEHS")
    require(
        vehs[vehicle]["roadveh[0]/common[0]/owner"] == 2
        and rows(final, "GRPS")[group]["owner"] == 2,
        "vehicle/group ownership not transferred",
    )
    require(
        vehs[vehicle]["roadveh[0]/common[0]/service_interval"] == 170,
        "acquired vehicle service interval not reset to buyer default 170",
    )
    require(
        rows(final, "STNN")[station]["normal[0]/base[0]/owner"] == 2
        and read_save(final)["MAPO"]["raw"][depot] == 2,
        "station/map ownership not transferred",
    )
    old_towns, new_towns = rows(source, "CITY"), rows(final, "CITY")
    rated = [i for i, town in old_towns.items() if town["have_ratings"] & 2]
    require(
        rated
        and all(
            new_towns[i]["have_ratings"] & 4 and not new_towns[i]["have_ratings"] & 2
            for i in rated
        ),
        "native station construction town rating not transferred",
    )


def _check_colours(
    scenario: Scenario,
    run: core.Run,
    mode: core.Mode | Literal["capture"],
    role: str,
    result: core.Result,
) -> None:
    del scenario
    final = run["snapshots"][-1]
    after = rows(final, "PLYR")
    if len(after) != 15 or len({c["colour"] for c in after.values()}) != 15:
        raise RuntimeError(
            f"{mode}/{role}: companies-colours did not keep 15 distinct colours"
        )
    if sum(c["is_ai"] for c in after.values()) != 13:
        raise RuntimeError(
            f"{mode}/{role}: companies-colours expected 13 AIs at MAX_COMPANIES"
        )
    if after[1]["name_1"] == 0x6001 or after[2]["name_1"] == 0x6001:
        raise RuntimeError(
            f"{mode}/{role}: companies-colours did not name PLYR[1] and PLYR[2]"
        )
    if (after[1]["name_1"], after[1]["name_2"]) == (
        after[2]["name_1"],
        after[2]["name_2"],
    ):
        raise RuntimeError(
            f"{mode}/{role}: companies-colours did not resolve town-name collision"
        )
    date = rows(final, "DATE")[0]
    if date["competitors_interval_fired"] or not date["competitors_interval"]:
        raise RuntimeError(
            f"{mode}/{role}: companies-colours competitor timer did not fire at capacity"
        )
    if mode == "snapshots":
        if not any(
            line.startswith("cmd: ") and "01FF0001000000 (CmdCompanyCtrl)" in line
            for line in run.get("trace", [])
        ):
            raise RuntimeError(
                f"{mode}/{role}: companies-colours did not execute CMD_COMPANY_CTRL(CCA_NEW_AI) at capacity"
            )
    core.findings(result)[f"{mode}_{role}_colours"] = {
        "companies": len(after),
        "names": [
            (after[1]["name_1"], after[1]["name_2"]),
            (after[2]["name_1"], after[2]["name_2"]),
        ],
    }


def _check_random_draw(
    scenario: Scenario,
    run: core.Run,
    mode: core.Mode | Literal["capture"],
    role: str,
    result: core.Result,
) -> None:
    operation = scenario["companies"]
    source = Path(
        scenario.get("role_inputs", {}).get(role, {}).get("save") or scenario["save"]
    )
    final = run["snapshots"][-1]
    if operation == "fallback-name":
        row = rows(final, "PLYR")[1]
        if (
            row["name_1"] != 0x70E6  # SPECSTR_ANDCO_NAME.
            or row["president_name_1"] != 0x0F41
            or row["name_2"] == row["president_name_2"]
        ):
            raise RuntimeError(
                f"{mode}/{role}: company 1 did not draw random & Co. fallback name: "
                f"name_1={row['name_1']:#x} name_2={row['name_2']} "
                f"pres=({row['president_name_1']:#x}, {row['president_name_2']})"
            )
        core.findings(result)[f"{mode}_{role}_fallback_name"] = {
            "name_1": row["name_1"],
            "name_2": row["name_2"],
        }
        return
    start_fluct = rows(source, "ECMY")[0]["fluct"]
    end_fluct = rows(final, "ECMY")[0]["fluct"]
    if start_fluct != 1:
        raise RuntimeError(
            f"{mode}/{role}: recession input fluct={start_fluct}, expected 1"
        )
    flucts = [rows(snap, "ECMY")[0]["fluct"] for snap in run["snapshots"]]
    if mode == "snapshots" and not any(value <= 0 for value in flucts):
        raise RuntimeError(
            f"{mode}/{role}: recession never entered fluct <= 0: {flucts}"
        )
    if end_fluct < 312:
        raise RuntimeError(f"{mode}/{role}: recession did not end (fluct={end_fluct})")
    core.findings(result)[f"{mode}_{role}_recession"] = {
        "flucts": flucts,
    }


def _check_bankrupt(
    scenario: Scenario,
    run: core.Run,
    mode: core.Mode | Literal["capture"],
    role: str,
    result: core.Result,
) -> None:
    del scenario
    final = run["snapshots"][-1]
    after = rows(final, "PLYR")
    if 2 in after:
        raise RuntimeError(f"{mode}/{role}: company 2 did not go bankrupt")
    chunks = read_save(final)
    mapt = chunks["MAPT"]["raw"]
    mapo = chunks["MAPO"]["raw"]
    # Filter MAPO owner checks to owned tile types (exclude MP_HOUSE=3, MP_VOID=7, MP_INDUSTRY=8).
    leftover = sum(
        1
        for t, o in zip(mapt, mapo, strict=True)
        if (t >> 4) not in (3, 7, 8) and (o & 0x1F) == 2
    )
    if leftover:
        raise RuntimeError(
            f"{mode}/{role}: company 2 retained {leftover} owned tiles after bankruptcy"
        )
    core.findings(result)[f"{mode}_{role}_bankrupt_rail"] = {
        "companies": sorted(after),
        "leftover_tiles": leftover,
    }


DIRECT_CHECK = {
    "colours": _check_colours,
    "fallback-name": _check_random_draw,
    "recession": _check_random_draw,
    "bankrupt-rail": _check_bankrupt,
}


def check(
    scenario: Scenario,
    run: core.Run,
    mode: core.Mode | Literal["capture"],  # identity-reload checks its capture
    role: str,
    result: core.Result,
) -> None:
    if "companies" not in scenario:
        return
    if not run["snapshots"]:
        raise RuntimeError("company witness has no output save")
    operation = scenario["companies"]
    if handler := DIRECT_CHECK.get(operation):
        handler(scenario, run, mode, role, result)
        return
    source, final = (
        Path(
            scenario.get("role_inputs", {}).get(role, {}).get("save")
            or scenario["save"]
        ),
        run["snapshots"][-1],
    )
    after = rows(final, "PLYR")
    if operation == "competitor-reload":
        core.findings(result)[f"{mode}_{role}_competitors"] = check_competitors(
            scenario, run, source, final
        )
    else:
        check_acquisition(run, source, final, result)
    core.findings(result)[f"{mode}_{role}_companies"] = {
        i: {
            key: row[key]
            for key in (
                "money",
                "money_fraction",
                "current_loan",
                "months_of_bankruptcy",
                "bankrupt_asked",
                "bankrupt_timeout",
            )
        }
        for i, row in after.items()
    }
