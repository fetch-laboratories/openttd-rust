"""Script discovery, registration and configuration items (#1194).

Fixture AIs, libraries and a Game Script in ``tools/script-discovery-ai``, one folder
set per run, observe what no other scenario registers: several scripts of one name,
the refusals of a short name, a missing method, an API version, a setting or its
labels, the case-insensitive order, the unique list, the developer-only filter, the
library key, a tar, the console lists with fmt's width, the random pick, and on a
load the highest version that can load the saved one. The configurations show their
settings strings: a start with a value string the parser must clamp, cut or drop, the
``[ai_players]`` and ``[game_scripts]`` sections as the run loads and saves them, with
the number separators of ``[locale]``, and a
rescan with scripts running; on a load, the saved values clamped by the version that
loads them and a Game Script left running by its rescan. The scripts print ``DISC``
markers; the console lists go to a console log file in the run folder. The
ordinary comparator also compares the full logs and exit saves.
"""

import shutil
import tarfile
from collections.abc import Mapping
from dataclasses import dataclass
from pathlib import Path
from typing import Any

from . import core

AI_FOLDER = "script-discovery-ai"
CONSOLE_LOG = "discovery-console.txt"
SCRIPT = "discovery.scr"
LISTS = ["list_ai", "list_ai_libs", "list_game", "list_game_libs"]
STARTS = [
    # Company 0's current-game configuration is the new-game one `[ai_players]` loaded, as
    # `MakeNewgameSettingsLive` copied it: an unnamed start runs it with those values.
    "start_ai",
    "start_ai Twin",
    "start_ai Twin.1",
    "start_ai Settings",
    "start_ai SetReenter",
    "start_ai LabelReenter",
    "start_ai UsesLib",
    "start_ai Tarred",
    # An empty slot gets SelectRandomAI's pick.
    "start_ai",
    # After the unnamed start, so the random pick's slot stays RANDOM_SLOT.
    'start_ai Settings "ranged=9,medium=12x,flag=,a_b_c=99999999999,nosuch=3,ranged=-9,tail"',
]
# With the AIs started: the configurations find their scripts again, and the new-game
# configurations are written to the run's openttd.cfg.
AFTER_STARTS = ["rescan_ai", "saveconfig"]
CONFIG_SECTIONS = ("ai_players", "game_scripts", "locale")
GUI = {"ai_developer_tools": "false", "show_date_in_logs": "false"}
SETTINGS = {
    # The first AI takes slot 0 of the new game, which the first start runs; the second is
    # not found and takes none.
    "ai_players": {"Settings": "ranged=3,medium=50,nosuch=1", "NoSuchAI": "ranged=1"},
    "game_scripts": {"DevGS": ""},
    "gui": GUI,
    # Rust owns these strings, which `saveconfig` writes back in quotes.
    "locale": {
        "digit_group_separator": '"\'"',
        "digit_group_separator_currency": '" "',
        "digit_decimal_separator": '","',
    },
}
RELOAD_SETTINGS = {"game_scripts": {"ReloadGS": "level=7"}, "gui": GUI}
# The reload's input is saved once both AIs have printed their start.
RELOAD_INPUT_TICKS = 200


@dataclass(frozen=True)
class Evidence:
    """Markers the reference run must show, in the log or the console log."""

    log: tuple[str, ...]
    console: tuple[str, ...]
    absent_console: tuple[str, ...]
    console_order: tuple[str, ...]
    config: tuple[str, ...] = ()


DISCOVERY = Evidence(
    log=(
        "DISC twin v1",
        "DISC settings",
        "DISC setting flag=1",
        "DISC setting ranged=-2",
        "DISC setting medium=42",
        "DISC setting a_b_c=7",
        "DISC setting missing=-1",
        "DISC setreenter",
        "DISC setting s=9",
        "DISC labelreenter",
        "DISC useslib",
        "DISC lib 2",
        "DISC tarred",
        "Registering two scripts with the same name and version",
        "The first is taking precedence.",
        "The script 'Short' returned a string from GetShortName() which is not four characters.",
        "doesn't have the method 'GetDate'",
        "Loading info.nut from (BadApi.1): GetAPIVersion returned invalid version",
        "please define all properties of a setting (min/max not allowed for booleans)",
        "unknown setting property 'colour'",
        "Trying to add labels for non-defined setting 'nothing'",
        "The GameScript by the name 'DevGS' was no longer found",
        "The AI by the name 'NoSuchAI' was no longer found, and removed from the list.",
        "[0] [P] DISC setting ranged=3",
        "[0] [P] DISC setting medium=50",
        "[9] [P] DISC setting flag=0",
        "[9] [P] DISC setting ranged=-5",
        "[9] [P] DISC setting medium=12",
        "[9] [P] DISC setting a_b_c=0",
    ),
    console=(
        "List of AIs:",
        "      Twin (v1): Discovery fixture Twin v1.",
        "      Twin (v3): Discovery fixture Twin v3.",
        "    中文AI (v1): Discovery fixture 中文AI v1.",
        "    Tarred (v1): Discovery fixture Tarred v1.",
        "List of AI Libraries:",
        "DiscoveryUtil (v2): Discovery library v2.",
        "List of Game Scripts:",
        "     DevGS (v1): A developer-only Game Script.",
        "List of GS Libraries:",
    ),
    absent_console=(
        "Short (v1)",
        "NoDate (v1)",
        "BadApi (v1)",
        "SetNoMax (v1)",
        "SetUnknown (v1)",
        "LabelUndef (v1)",
        "LabelBadKey (v1)",
        "LabelIter (v1)",
        "DiscoveryUtil (v1)",
    ),
    # Case-insensitive order: "beta" sorts between "alpha" and "NotRandom", which plain bytes
    # put after both, whichever spelling of "alpha" registered.
    console_order=("     alpha (v1)", "      beta (v1)", " NotRandom (v1)"),
    # `saveconfig`'s new-game configurations: the loaded values in name order, and an
    # unconfigured slot.
    config=(
        "[ai_players]",
        "Settings = medium=50,ranged=3",
        "none = ",
        "[game_scripts]",
        "[locale]",
        "digit_group_separator = \"'\"",
        'digit_group_separator_currency = " "',
        'digit_decimal_separator = ","',
    ),
)
RELOAD = Evidence(
    log=(
        "DISC reload v3",
        "A random other AI will be loaded in its place.",
        # Saved as 60 and 70 by version 2; version 3 clamps them as it loads them.
        "DISC reload ingame=50",
        "DISC reload fixed=40",
        # `rescan_game` after the load found the running script in the current game's slot:
        # the stored value, and an in-game setting's default read through the info the
        # rescan linked there. The new game's slot and `Game::info` are held by the
        # `game_config` Rust test.
        "DISC reloadgs level=7",
        "DISC reloadgs bonus=4",
        # The script then fails, and `GameInstance::Died` reads `Game::info`, which
        # `Game::ResetConfig` set to the info the rescan found: its URL is the loaded set's.
        "Please report the error to the following URL:",
        "https://example.invalid/reloadgs-after",
    ),
    console=(),
    absent_console=(),
    console_order=(),
)


class Scenario(core.Scenario):
    script_discovery: str
    discovery_sets: list[str]


def scenarios(soak: bool) -> list[Scenario]:
    del soak
    base: Scenario = {
        "name": "script-discovery",
        "kind": "generate",
        "script_discovery": "run",
        "discovery_sets": ["main"],
        "ticks": 3000,
        "seed": 1194,
        "map_log2": 6,
        "land_generator": 1,
        "console": [f"exec {SCRIPT}"],
        "settings": SETTINGS,
    }
    reload: Scenario = {
        **base,
        "name": "script-discovery-reload",
        "script_discovery": "reload",
        "discovery_sets": ["after"],
        # Two 32-day snapshots follow the load.
        "ticks": 5000,
        "console": ["rescan_game", "unpause"],
        "settings": RELOAD_SETTINGS,
    }
    return [base, reload]


def uses_ai(scenario: Mapping[str, Any]) -> bool:
    return "script_discovery" in scenario


def console_script(run_dir: Path, commands: list[str]) -> str:
    """The console commands, with the lists logged to a file of this run."""
    lines = [f"script {run_dir / CONSOLE_LOG}", *LISTS, "script", *commands]
    return "".join(f"{line}\n" for line in lines)


def install(scenario: dict[str, Any], run_dir: Path) -> None:
    if not uses_ai(scenario):
        return
    frozen = Path(scenario["scenario_ai"])
    for name in scenario["discovery_sets"]:
        for kind in ("ai", "game"):
            source = frozen / name / kind
            if source.is_dir():
                shutil.copytree(source, run_dir / kind, dirs_exist_ok=True)
    tarred = run_dir / "ai" / "Tarred"
    if tarred.is_dir():
        # The main script loads from the tar; the folder goes.
        with tarfile.open(
            run_dir / "ai" / "Tarred.tar", "w", format=tarfile.USTAR_FORMAT
        ) as tar:
            for path in sorted(tarred.iterdir()):
                entry = tar.gettarinfo(path, f"Tarred/{path.name}")
                entry.mtime = 0
                entry.uid = entry.gid = 0
                entry.uname = entry.gname = ""
                with path.open("rb") as data:
                    tar.addfile(entry, data)
        shutil.rmtree(tarred)
    if scenario["script_discovery"] == "run":
        (run_dir / SCRIPT).write_text(
            console_script(run_dir, [*STARTS, *AFTER_STARTS, "unpause"])
        )


def game_args(scenario: dict[str, Any]) -> list[str]:
    # AILog.Info and the scripts' print reach the log at level 4.
    return ["-d", "script=4"] if uses_ai(scenario) else []


def prepare(scenario: Scenario, job: core.Job, result: core.Result) -> Scenario:
    if scenario.get("script_discovery") != "reload":
        return scenario
    folder = job.out / scenario["name"] / "input"
    setup: Scenario = {
        **scenario,
        "kind": "generate",
        "script_discovery": "setup",
        "discovery_sets": ["before"],
        "ticks": RELOAD_INPUT_TICKS,
        "console": ["start_ai Reload ingame=60,fixed=70", "start_ai Gone", "unpause"],
    }
    run = job.reference(setup, folder / "generate", desync=False)
    if run["exit"] or not run["snapshots"]:
        raise RuntimeError("script discovery reload input did not produce a save")
    normalized, record = core.normalize(run["snapshots"][-1], folder)
    core.findings(result)["script_discovery_input"] = record
    return {**scenario, "kind": "save", "save": str(normalized)}


def console_lines(run_dir: Path) -> list[str]:
    """The console log without the lines naming the run's own file."""
    path = run_dir / CONSOLE_LOG
    if not path.is_file():
        return []
    lines = path.read_text(encoding="utf-8", errors="replace").splitlines()
    return [line for line in lines if not line.startswith("Console log ")]


def config_lines(run_dir: Path) -> list[str]:
    """The script and locale sections of the run's openttd.cfg, as `saveconfig` wrote them."""
    path = run_dir / "openttd.cfg"
    lines = path.read_text(encoding="utf-8", errors="replace").splitlines()
    kept: list[str] = []
    keep = False
    for line in lines:
        if line.startswith("["):
            keep = line.strip("[]") in CONFIG_SECTIONS
        if keep and line:
            kept.append(line)
    return kept


def missing(
    evidence: Evidence, log: list[str], console: list[str], config: list[str]
) -> list[str]:
    """The markers the run does not show, and those it shows that it must not."""
    problems = [f"log: {m}" for m in evidence.log if not any(m in line for line in log)]
    problems += [f"openttd.cfg: {m}" for m in evidence.config if m not in config]
    problems += [f"console: {m}" for m in evidence.console if m not in console]
    problems += [
        f"unexpected console: {m}"
        for m in evidence.absent_console
        if any(m in line for line in console)
    ]
    # The pair that differs only in case keeps whichever the scan registered first.
    order = [
        next(
            (
                index
                for index, line in enumerate(console)
                if line.lower().startswith(m.lower())
            ),
            -1,
        )
        for m in evidence.console_order
    ]
    pair = [line for line in console if line.lower().startswith("     alpha (v1)")]
    if evidence.console_order and len(pair) != 1:
        problems.append(f"console: one of alpha and ALPHA, not {pair}")
    if -1 in order or order != sorted(order):
        problems.append(f"console order: {list(evidence.console_order)}")
    return problems


# Scripts the random start may pick: the unique list's entries usable as random AIs.
RANDOM_PICKS = (
    "DISC alpha",
    "DISC ALPHA",
    "DISC beta",
    "DISC twin v3",
    "DISC twin copy v3",
)
# The slot the second unnamed start fills, after the first and the seven named starts.
RANDOM_SLOT = "[8] [P] DISC "


def run_problems(log: list[str], stdout: list[str]) -> list[str]:
    """Markers that depend on the run: which of two equal `Twin` versions registered first,
    the random pick, and that `LabelIter`'s second call was refused after its first call's
    walk failed with a pair published."""
    problems = []
    first = next((line for line in log if "  1: " in line and "/TwinThree" in line), "")
    winner = "DISC twin copy v3" if "/TwinThreeCopy/" in first else "DISC twin v3"
    if not first or not any(line.endswith(winner) for line in log):
        problems.append(f"log: the first registered Twin v3 starts ({winner})")
    picks = [line.split("] [P] ", 1)[1] for line in log if RANDOM_SLOT in line]
    if len(picks) != 1 or picks[0] not in RANDOM_PICKS:
        problems.append(f"log: one random pick of {RANDOM_PICKS}, not {picks}")
    if not any("DISC labeliter first failed" in line for line in stdout):
        problems.append("stdout: DISC labeliter first failed")
    if any("DISC labeliter second accepted" in line for line in stdout):
        problems.append("unexpected stdout: DISC labeliter second accepted")
    return problems


def check(
    scenario: Scenario,
    run: core.Run,
    mode: core.Mode,
    role: core.Role,
    result: core.Result,
) -> None:
    if not uses_ai(scenario):
        return
    # The scanner's own errors name each script by its path in the run folder.
    folder = str(Path(run["dir"]).resolve())
    run["log"] = [line.replace(folder, "<run>") for line in run["log"]]
    console = console_lines(Path(run["dir"]))
    evidence = DISCOVERY if scenario["script_discovery"] == "run" else RELOAD
    config = config_lines(Path(run["dir"])) if evidence is DISCOVERY else []
    if role == "reference":
        problems = missing(evidence, run["log"], console, config)
        if evidence is DISCOVERY:
            stdout = run["stdout"].decode(errors="replace").splitlines()
            problems += run_problems(run["log"], stdout)
        if problems:
            raise ValueError(
                f"reference script discovery evidence incomplete: {problems}"
            )
    if role == "candidate" and evidence is DISCOVERY:
        stdout = run["stdout"].decode(errors="replace").splitlines()
        result["problems"] += [
            f"{mode}: candidate {problem}"
            for problem in run_problems(run["log"], stdout)
        ]
    findings = core.findings(result)
    findings[f"{mode}_{role}_script_discovery"] = console
    findings[f"{mode}_{role}_script_config"] = config
    if role == "candidate":
        if console != findings[f"{mode}_reference_script_discovery"]:
            result["problems"].append(f"{mode}: script discovery console lists differ")
        if config != findings[f"{mode}_reference_script_config"]:
            result["problems"].append(f"{mode}: saved script configurations differ")
