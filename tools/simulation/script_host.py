"""Script host lifecycle, command continuation and events (#575).

Two AIs and a GameScript print ``HOST`` observations that existing AIs and
successful saves do not establish: start order, Sleep and command-delay
suspension, the opcode budget, typed command results, costs and errors, test,
exec, async and company modes, event payloads and FIFO order, a constructor
failure, a fatal mode release, Break's pause, Save/Load data on reload, and a
print cut at its first newline, and the goal, story page, league and sign
wrappers with their commands' packed arguments.

Two more scenarios run a GameScript for its strings (#1397): one from a tar in a German game,
whose language files hold plural lists, reordered and nested parameters and every line the
compiler reports without stopping, and one with a translation that does not compile, which
leaves the script without strings.
The ordinary comparator also compares the full logs, snapshots and exit saves.
"""

import shutil
from pathlib import Path
from typing import Any

from . import core, script_tar

AI_FOLDER = "script-host-ai"
CONSOLE = ["start_ai MigrationHost", "start_ai MigrationHostFail", "unpause"]
SETTINGS = {
    "game_scripts": {"MigrationHostGS": ""},
    # The game script scrolls the main viewport; an instant scroll keeps its saved position
    # independent of wall-clock frame timing.
    "gui": {"ai_developer_tools": "true", "smooth_scroll": "false"},
}
# AIs run every fourth tick at the default competitor speed, so the reload input
# is saved while the AI idles after its command phase and before its fatal release.
RELOAD_INPUT_TICKS = 400
RUN = (
    "ai constructor",
    "ai start loaded=none",
    "ai slept 5",
    "ai slept 0",
    "ai cut before",
    "ai sign",
    "ai groups",
    "ai error",
    "ai nested exec",
    "ai test",
    "ai exec",
    "ai rand",
    "ai busy",
    "ai idle 3",
    "ai death",
    "fail constructor",
    "gs start loaded=none",
    "gs typed",
    "gs async",
    "gs sync",
    "gs test",
    "gs company",
    "gs deity",
    "gs invalid",
    "gs restored",
    "gs text sign 0",
    "gs text sign 1",
    "gs text sign 2",
    "gs text sign 3",
    "gs text news none",
    "gs text news tile",
    "gs text news town",
    "gs text news industry",
    "gs text news bad tile",
    "gs text news bad station",
    "gs text news bad industry",
    "gs text news bad town",
    "gs text news raw",
    "gs text news type",
    "gs text news null",
    "gs text news company",
    "gs text scroll everyone",
    "gs text scroll company",
    "gs text scroll client",
    "gs text button push",
    "gs text button tile",
    "gs text button vehicle",
    "gs text button refused",
    "gs text order flags",
    "gs text order conditions",
    *(
        f"gs wrappers {name}:"
        for name in (
            "goal close",
            "goal completed",
            "goal destination",
            "goal destination refused",
            "goal new bad company",
            "goal new bad company page",
            "goal new bad industry",
            "goal new bad none",
            "goal new bad tile",
            "goal new bad town",
            "goal new bad type",
            "goal new company",
            "goal new company mode",
            "goal new company page",
            "goal new global page",
            "goal new industry",
            "goal new invalid company",
            "goal new none",
            "goal new null",
            "goal new tile",
            "goal new town",
            "goal progress",
            "goal question accepted",
            "goal question client",
            "goal question company",
            "goal question four buttons",
            "goal question information",
            "goal question mask",
            "goal question no button",
            "goal question type",
            "goal question uniqueid",
            "goal remove",
            "goal text",
            "goal valid",
            "league data",
            "league element accepted",
            "league element bad company",
            "league element bad link",
            "league element bad table",
            "league element negative",
            "league element null score",
            "league element null text",
            "league new",
            "league remove",
            "league score",
            "league valid",
            "sign build",
            "sign company",
            "sign deity",
            "sign invalid mode",
            "sign location",
            "sign name",
            "sign name empty",
            "sign name long",
            "sign name null",
            "sign name short",
            "sign other company",
            "sign remove",
            "story company",
            "story company mode",
            "story date",
            "story element bad goal",
            "story element bad page",
            "story element bad tile",
            "story element bad type",
            "story element company goal",
            "story element global company goal",
            "story element goal",
            "story element location",
            "story element null text",
            "story element push",
            "story element text",
            "story element tile",
            "story element vehicle",
            "story lists",
            "story new",
            "story remove",
            "story show",
            "story sort",
            "story title",
            "story update bad element",
            "story update bad tile",
            "story update company goal",
            "story update goal",
            "story update location",
            "story update null text",
            "story update push",
            "story update text",
            "story update stale goal",
            "story update tile",
            "story update vehicle",
        )
    ),
    "gs break",
)
# The game script's commands, as the snapshots run's command log records their packed
# arguments: the news (four referenced texts and a raw text), the two scrolls, and the goal,
# story page, league and sign commands of the wrappers phase (the sign totals include the
# earlier phases' and the AI's signs; texts both in the plan's own bytes and spilled).
COMMANDS = {
    "CmdCustomNewsItem": 5,
    "CmdScrollViewport": 2,
    "CmdCreateGoal": 8,
    "CmdRemoveGoal": 1,
    "CmdSetGoalDestination": 2,
    "CmdSetGoalText": 1,
    "CmdSetGoalProgress": 2,
    "CmdSetGoalCompleted": 1,
    "CmdGoalQuestion": 3,
    "CmdGoalQuestionAnswer": 2,
    "CmdCreateStoryPage": 3,
    "CmdCreateStoryPageElement": 8,
    "CmdUpdateStoryPageElement": 6,
    "CmdSetStoryPageTitle": 2,
    "CmdSetStoryPageDate": 1,
    "CmdShowStoryPage": 1,
    "CmdRemoveStoryPage": 1,
    "CmdRemoveStoryPageElement": 1,
    "CmdCreateLeagueTable": 4,
    "CmdCreateLeagueTableElement": 3,
    "CmdUpdateLeagueTableElementData": 1,
    "CmdUpdateLeagueTableElementScore": 2,
    "CmdRemoveLeagueTableElement": 1,
    "CmdPlaceSign": 14,
    "CmdRenameSign": 3,
}
# The reloaded data holds an array, a string, an empty string, a boolean, a null, a nested table and a list
# instance; each script prints what its Load received.
LOADED_DATA = "load data items=1,two,3,[] flag=true none=true nested=2 list= 3=30 1=10"
RELOAD = (
    "ai load",
    f"ai {LOADED_DATA}",
    "ai start loaded=",
    "ai idle",
    "gs load",
    f"gs {LOADED_DATA}",
    "gs start loaded=",
)
ABSENT = (
    "ai unreachable",
    "ai cut after",
    "fail unreachable",
    "fail start",
    "gs after break",
)


# The strings script's texts in German, or in English where the translation has none. The compiler
# writes the command the English string has, and cuts a string at an undefined one.
STRINGS = (
    "gs strings plain: Einfach",
    "gs strings plural 1: 1 Zug ",
    "gs strings plural 2: 2 Z\u00fcge ",
    "gs strings plural 5: 5 Z\u00fcge viele",
    "gs strings english plural 1: 1 item ",
    "gs strings english plural 2: 2 items",
    "gs strings english plural 5: 5 items",
    "gs strings order: 4.000 mit 3",
    "gs strings nested: 8 aus Drin-7",
    "gs strings raw: Roh words",
    "gs strings untranslated: English only",
    "gs strings differs: Differs 12",
    "gs strings undefined command: Undefined ",
    # No sign takes an empty text.
    "gs strings empty: (null",
    "gs strings long line: Behind a long line",
    "gs strings unknown: (nicht definierter Text)",
    "gs strings idle",
)
# What the compiler logs, by the language file it reads.
STRINGS_LOG = (
    "english:12: error: Undefined command 'NOSUCH'",
    "german:9: warning: STR_DIFFERS: Param idx #0",
    "german:10: warning: String name 'STR_NOT_IN_ENGLISH' does not exist in master file",
    "french:3: warning: STR_DIFFERS: Param idx #0",
    "Cannot parse integer",
)
STRINGS_ERROR = ("gs strings none", "gs strings idle")
STRINGS_ERROR_LOG = ("german:3: error: Line has no ':' delimiter",)
STRINGS_SCRIPT = "MigrationStringsGS"


class Scenario(core.Scenario):
    script_host: str


def scenarios(soak: bool) -> list[Scenario]:
    del soak
    base: Scenario = {
        "name": "script-host-generated",
        "kind": "generate",
        "script_host": "run",
        "ticks": 3000,
        "seed": 575,
        "map_log2": 6,
        "land_generator": 1,
        "console": CONSOLE,
        "settings": SETTINGS,
    }
    reload: Scenario = {
        **base,
        "name": "script-host-reload",
        "script_host": "reload",
        # Two 32-day snapshots follow the load.
        "ticks": 5000,
        "console": ["unpause"],
    }
    strings: Scenario = {
        **base,
        "name": "script-host-strings",
        "script_host": "strings",
        "ticks": 300,
        "console": ["unpause"],
        "settings": {
            "game_scripts": {STRINGS_SCRIPT: ""},
            "gui": {"ai_developer_tools": "true"},
            # The first entry of a name counts, and this one precedes the harness's own.
            "misc": {"language": "german.lng"},
        },
    }
    strings_error: Scenario = {
        **strings,
        "name": "script-host-strings-error",
        "script_host": "strings-error",
    }
    return [base, reload, strings, strings_error]


def uses_ai(scenario: dict[str, Any]) -> bool:
    return "script_host" in scenario


def install(scenario: dict[str, Any], run_dir: Path) -> None:
    if not uses_ai(scenario):
        return
    if scenario["script_host"] in ("strings", "strings-error"):
        install_strings(scenario, run_dir)
        return
    for kind in ("ai", "game"):
        for folder in (Path(scenario["scenario_ai"]) / kind).iterdir():
            shutil.copytree(folder, run_dir / kind / folder.name)


def install_strings(scenario: dict[str, Any], run_dir: Path) -> None:
    """The strings script, in a tar, or in a folder with one broken translation beside the
    English file, so that no result depends on the order of a directory."""
    source = Path(scenario["scenario_ai"]) / "strings"
    script = run_dir / "game" / STRINGS_SCRIPT
    shutil.copytree(source / STRINGS_SCRIPT, script)
    if scenario["script_host"] == "strings":
        script_tar.pack(script)
        return
    for path in (script / "lang").iterdir():
        if path.name != "english.txt":
            path.unlink()
    shutil.copy(source / "broken/german.txt", script / "lang")


def game_args(scenario: dict[str, Any]) -> list[str]:
    # Script prints log at level 2; saves already pass it.
    if scenario.get("script_host") in ("run", "strings", "strings-error"):
        return ["-d", "script=2"]
    return []


def prepare(scenario: Scenario, job: core.Job, result: core.Result) -> Scenario:
    if scenario.get("script_host") != "reload":
        return scenario
    folder = job.out / scenario["name"] / "input"
    setup: Scenario = {
        **scenario,
        "kind": "generate",
        "script_host": "run",
        "ticks": RELOAD_INPUT_TICKS,
        "console": CONSOLE,
    }
    run = job.reference(setup, folder / "generate", desync=False)
    if run["exit"] or not run["snapshots"]:
        raise RuntimeError("script host reload input did not produce a save")
    normalized, record = core.normalize(run["snapshots"][-1], folder)
    core.findings(result)["script_host_input"] = record
    return {**scenario, "kind": "save", "save": str(normalized)}


def observations(lines: list[str]) -> list[str]:
    return [line.split("HOST ", 1)[1] for line in lines if "HOST " in line]


def marker(record: str) -> str:
    """A record without the script tick that follows its script name."""
    script, _, rest = record.partition(" ")
    tick, _, text = rest.partition(" ")
    return f"{script} {text}" if tick.isdigit() else record


def missing(scenario: dict[str, Any], records: list[str]) -> list[str]:
    required = {
        "run": RUN,
        "reload": RELOAD,
        "strings": STRINGS,
        "strings-error": STRINGS_ERROR,
    }[scenario["script_host"]]
    markers = [marker(record) for record in records]
    absent = [name for name in required if not any(m.startswith(name) for m in markers)]
    present = [name for name in ABSENT if any(m.startswith(name) for m in markers)]
    return absent + [f"unexpected {marker}" for marker in present]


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
    problems = missing(scenario, records)
    logged = {"strings": STRINGS_LOG, "strings-error": STRINGS_ERROR_LOG}
    problems += [
        f"log: {text}"
        for text in logged.get(scenario["script_host"], ())
        if not any(text in line for line in run["log"])
    ]
    if problems:
        raise ValueError(f"{role} script host evidence incomplete: {problems}")
    result[f"{mode}_{role}_script_host"] = records
    if role == "candidate" and records != result[f"{mode}_reference_script_host"]:
        result["problems"].append(f"{mode}: script host observations differ")
    if scenario["script_host"] != "run" or mode != "snapshots":
        return
    log = Path(run["dir"]) / "save/autosave/commands-out.log"
    if not log.exists():
        raise ValueError(f"{role} script host command log missing: {log}")
    commands = command_rows(log)
    counts = {
        name: sum(row.endswith(f"({name})") for row in commands) for name in COMMANDS
    }
    if counts != COMMANDS:
        raise ValueError(f"{role} script host commands incomplete: {counts}")
    result[f"{mode}_{role}_script_host_commands"] = commands
    if (
        role == "candidate"
        and commands != result[f"{mode}_reference_script_host_commands"]
    ):
        result["problems"].append(f"{mode}: script host command arguments differ")


def command_rows(log: Path) -> list[str]:
    """The logged script commands with their packed arguments, without timestamps."""
    rows = []
    for line in log.read_text().splitlines():
        row = line.split("] ", 1)[-1]
        if any(row.endswith(f"({name})") for name in COMMANDS):
            rows.append(row)
    return rows
