"""File-loaded community NewGRF sets on a generated arctic map (#507).

The pinned BaNaNaS sets load through the original `[newgrf]` new-game
configuration, so loading, Action2/3 and callbacks run on real programs; the
scenario AI builds a train and buses from them. `newgrf-profile` runs the same sets under the
console's NewGRF profiler, then lists their types and reloads them (#1399)."""

import csv
import gzip
import re
import shutil
from pathlib import Path
from typing import NotRequired

from . import community_ai, core
from .core import (
    SNAPSHOT_TICKS,
    TICKS_PER_DAY,
    branch_witnesses,
    read_save,
)

AI_FOLDER = "newgrf-sets-scenario-ai"
# Each set's Action14 parameter defaults: the original applies them only in the
# GUI, and a `[newgrf]` line without values leaves every parameter at zero.
# TarScanner indexes members under "<archive>.tar/<member>".
GRFS = {
    "4f472b31-OpenGFX_Trains-0.3.0.tar/OpenGFX_Trains-0.3.0/ogfx-trains.grf": "0 14 0 0",
    "4f472b32-OpenGFX_Road_Vehicles-0.4.1.tar/OpenGFX_Road_Vehicles-0.4.1/ogfx-rv.grf": "0 9 9 1 1 1",
    "4f472b33-OpenGFX_Industries-VERSION.tar/OpenGFX_Industries-VERSION/ogfx-industries.grf": "16 0 0 0 0 0 0 0 0 0",
}
# Candidate counters that must be nonzero; the reference has no witnesses.
REQUIRED = {
    "common_action2": ("binary", "error", "linear", "reseed", "storage"),
    "industry_resolver": (
        "location",
        "probability",
        "root",
        "tile_root",
        "tile_variable",
        "variable",
    ),
}


# `newgrf-profile`: every sub-command of `newgrf_profile`, in three scripts a month apart. The
# first profile ends by its tick limit; `stop` ends the second.
PROFILE_LOG = "profile.txt"
INDUSTRY_TILES = "0x9"
PROFILE_SCRIPTS = {
    "profile-1.scr": f"""script <run>/{PROFILE_LOG}
newgrf_profile what
newgrf_profile
newgrf_profile start
newgrf_profile select
newgrf_profile select 1 2 99
newgrf_profile SELECT 2 3
newgrf_profile LIST
newgrf_profile start 1500
newgrf_profile start 20
newgrf_profile list
schedule on-next-calendar-month profile-2.scr
""",
    "profile-2.scr": """newgrf_profile list
newgrf_profile unselect 2 99
newgrf_profile list
newgrf_profile start never
newgrf_profile select 2
newgrf_profile start 0x7FFFFFFF
newgrf_profile list
schedule on-next-calendar-month profile-3.scr
""",
    "profile-3.scr": """newgrf_profile stop
newgrf_profile stop
newgrf_profile list
newgrf_profile start
newgrf_profile abort
newgrf_profile stop
newgrf_profile unselect all
newgrf_profile list
dump_info roadtypes
dump_info railtypes
dump_info cargotypes
reload_newgrfs
newgrf_profile list
dump_info cargotypes
script
""",
}
PROFILE_MARKERS = (
    "is already selected for profiling.",
    " (active)",
    " (selected)",
    "No GRFs selected for profiling, did not start.",
    "all selected GRFs are already profiling.",
    "Profiling will automatically stop after 1500 ticks.",
    "No valid amount of ticks was given",
    "microseconds over 1500 ticks.",
    # The industry set's cargoes, and its line among the files that `dump_info` names.
    ", GRF: 4F472B33, ",
    "  GRF: 4F472B33 = ",
)


class Scenario(core.Scenario):
    newgrf_sets: bool
    newgrf_profile: NotRequired[bool]


Run = core.Run


class Result(core.Result, total=False):
    newgrf_sets_witnesses: dict[str, dict[str, dict[str, int]]]


def scenarios(soak: bool) -> list[Scenario]:
    cases = [("newgrf-sets-arctic", 7, 2)]
    if soak:
        cases.append(("newgrf-sets-arctic-long", 8, 8))
    sets: list[Scenario] = [
        {
            "name": name,
            "kind": "generate",
            "seed": 507,
            "map_log2": size,
            "land_generator": 1,
            "newgrf_sets": True,
            "ticks": years * 365 * TICKS_PER_DAY + SNAPSHOT_TICKS,
            "console": ["start_ai MigrationNewGRFSets"],
            "settings": {
                "game_creation": {"landscape": "arctic"},
                "difficulty": {"max_loan": 1000000},
                "newgrf": GRFS,
            },
        }
        for name, size, years in cases
    ]
    profile: Scenario = {
        **sets[0],
        "name": "newgrf-profile",
        "newgrf_profile": True,
        "ticks": 365 * TICKS_PER_DAY,
        "console": ["start_ai MigrationNewGRFSets", "exec profile-1.scr"],
        "settings": {
            **sets[0]["settings"],
            "gui": {"newgrf_developer_tools": "true", "show_date_in_logs": "false"},
        },
    }
    return [*sets, profile]


def uses_ai(scenario: Scenario) -> bool:
    return bool(scenario.get("newgrf_sets"))


def install(scenario: Scenario, run_dir: Path) -> None:
    if not uses_ai(scenario):
        return
    shutil.copytree(scenario["scenario_ai"], run_dir / "ai/newgrf-sets")
    install_sets(run_dir)
    if scenario.get("newgrf_profile"):
        for name, text in PROFILE_SCRIPTS.items():
            (run_dir / name).write_text(text.replace("<run>", str(run_dir)))


# Where both builds look for the personal files of a run, whose HOME is its folder.
PERSONAL_FOLDERS = (
    ".openttd",
    ".openttd-rust",
    "xdg-data/openttd",
    "xdg-data/openttd-rust",
)


def install_sets(run_dir: Path) -> None:
    """Place the pinned set archives in both builds' personal NewGRF folders."""
    paths = community_ai.fetch()
    # OpenTTD scans complete content archives, retaining their packaged notices.
    for personal in PERSONAL_FOLDERS:
        target = run_dir / personal / "newgrf"
        target.mkdir(parents=True, exist_ok=True)
        for package in community_ai.packages():
            if package.kind == "newgrf":
                (target / package.filename.removesuffix(".gz")).write_bytes(
                    gzip.decompress(paths[package.filename].read_bytes())
                )


def game_args(scenario: Scenario) -> list[str]:
    return ["-d", "script=2", "-d", "grf=1"] if uses_ai(scenario) else []


def profile_lines(run_dir: Path) -> list[str]:
    """The console log of the profiles, without the times they took, the names of their files,
    which hold the minute they were written in, and their event counts, which count the
    redraws (`profile_calls`)."""
    text = (run_dir / PROFILE_LOG).read_text().replace(str(run_dir), "<run>")
    text = re.sub(r"'[^'\n]*grfprofile-\d{8}-\d{4}-", "'grfprofile-", text)
    text = re.sub(r"writing \d+ events", "writing N events", text)
    text = re.sub(r"processing: \d+ microseconds", "processing: N microseconds", text)
    return text.splitlines()


def profile_files(run_dir: Path) -> dict[str, list[dict[str, str]]]:
    """The rows of each file's last profile, by its GRF ID, without their times. A profile
    written in the minute of the one before replaces its file, so the last name has the last."""
    files = {}
    for path in sorted(run_dir.rglob("grfprofile-*.csv")):
        with path.open(newline="") as file:
            rows = list(csv.DictReader(file))
        for row in rows:
            del row["Microseconds"]
        files[path.stem.rsplit("-", 1)[1]] = rows
    return files


def profile_calls(rows: list[dict[str, str]]) -> list[dict[str, str]]:
    """The calls of a profile that a game repeats: its callbacks in order, then each distinct
    sprite request (callback 0) once, without its tick. The wall clock times the redraws, so
    the original itself differs between runs in how often it requests a sprite and in which
    frames of an animated industry tile it draws: the result of such a tile is left out."""
    callbacks = [row for row in rows if int(row["CallbackID"], 16)]
    requests = {
        tuple(
            (key, value)
            for key, value in row.items()
            if key != "Tick" and (key != "Result" or row["Feature"] != INDUSTRY_TILES)
        )
        for row in rows
        if not int(row["CallbackID"], 16)
    }
    return callbacks + [dict(request) for request in sorted(requests)]


def last_event_counts(run_dir: Path) -> dict[str, int]:
    """The events the log says each GRF's last profile wrote, by its GRF ID."""
    log = (run_dir / PROFILE_LOG).read_text()
    return {
        grfid: int(count)
        for grfid, count in re.findall(r"\[(\w+)\], writing (\d+) events", log)
    }


def check_profile_evidence(lines: list[str], rows: list[dict[str, str]]) -> None:
    """The original's profiles show each kind of line and call the scenario is for."""
    problems = [m for m in PROFILE_MARKERS if not any(m in line for line in lines)]
    if not any(int(row["Depth"]) > 0 for row in rows):
        problems.append("a call of a group within a group")
    if not any(int(row["CallbackID"], 16) for row in rows):
        problems.append("a callback")
    if all(int(row["CallbackID"], 16) for row in rows):
        problems.append("a sprite request")
    if problems:
        raise ValueError(f"reference profile evidence incomplete: {problems}")


def check_profile(
    run: Run, mode: core.Mode, role: core.Role, result: core.Result
) -> None:
    """Both games print the same of each sub-command and record the same calls."""
    folder = Path(run["dir"])
    lines, files = profile_lines(folder), profile_files(folder)
    calls = {grfid: profile_calls(rows) for grfid, rows in files.items()}
    rows = [row for file in calls.values() for row in file]
    if role == "reference":
        check_profile_evidence(lines, rows)
    written = {grfid: len(rows) for grfid, rows in files.items()}
    logged = last_event_counts(folder)
    if logged != written:
        result["problems"].append(
            f"{mode}: the {role} log counts {logged} events, its files hold {written}"
        )
    findings = core.findings(result)
    findings[f"{mode}_{role}_profile"] = lines
    findings[f"{mode}_{role}_profile_calls"] = {k: len(v) for k, v in calls.items()}
    if role == "reference":
        _reference_calls[mode] = calls
        return
    reference = findings[f"{mode}_reference_profile"]
    if lines != reference:
        result["problems"].append(
            f"{mode}: profile output differs: {core.first_difference(reference, lines)}"
        )
    expected = _reference_calls.pop(mode)
    if expected.keys() != calls.keys():
        result["problems"].append(f"{mode}: profiles of {[*expected]} and {[*calls]}")
        return
    for grfid, reference_rows in expected.items():
        if reference_rows != calls[grfid]:
            difference = core.first_difference(reference_rows, calls[grfid])
            result["problems"].append(f"{mode}: calls of {grfid} differ: {difference}")


# The original's calls of a mode, kept from its check to the candidate's.
_reference_calls: dict[str, dict[str, list[dict[str, str]]]] = {}


def check(
    scenario: Scenario,
    run: Run,
    mode: core.Mode,
    role: core.Role,
    result: Result,
) -> None:
    if not uses_ai(scenario) or run["exit"]:
        return
    if not any(line.endswith("NEWGRF-SETS ready") for line in run["log"]):
        raise RuntimeError("NewGRF set scenario AI did not finish building")
    # Each set's GRF ID is the first part of its archive's name.
    for path in GRFS:
        if not any(
            f"NEWGRF-SETS grf {int(path.split('-')[0], 16)} true " in line
            for line in run["log"]
        ):
            raise RuntimeError(f"the NewGRF API does not list {path}")
    if scenario.get("newgrf_profile"):
        check_profile(run, mode, role, result)
    if run["snapshots"]:
        loaded = len(read_save(run["snapshots"][-1])["NGRF"]["elements"])
        if loaded != len(GRFS):
            raise RuntimeError(f"expected {len(GRFS)} saved NewGRFs, found {loaded}")
    for prefix, required in REQUIRED.items():
        if counts := branch_witnesses(scenario, run, role, prefix, required):
            result.setdefault("newgrf_sets_witnesses", {}).setdefault(mode, {})[
                prefix
            ] = counts
