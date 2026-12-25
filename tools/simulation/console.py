"""The console's parser, registry, log file and debug levels (#1399).

One generated map runs a script through every branch of `IConsoleCmdExec` and
`IConsoleAliasExec` that a console line reaches, and the commands that work on the console
itself. The console writes a log file, and `-d console=8` prints each command line and each of
its tokens, so both the parser's output and its reading of a line are compared.

A debug line enters the console only when the game loop next drains the queue, so a second
script, which the first schedules for the next month, ends what the first began. An alias whose
text is malformed cannot be made through the console, which refuses the line; a Rust test in
`console_func.rs` has it.
"""

import re
from pathlib import Path
from typing import Any

from . import core

NAME = "console-parser"
LOGS = ("console-first.txt", "console-second.txt")
DATE = re.compile(r"^\[\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2}\] ")
DATED = "dates from here"

FIRST = rb"""script <run>/console-first.txt
# a comment echo no

echo plain words
echo "two words" three
echo ""
echo "an \"escaped\" quote"
echo \"
echo back\slash
echo \
"" after an empty name
echo "never closed
e_c_ho spelled with underscores
echo
nosuchcommand
newgrf_profile
"""
FIRST += b"echo malformed \xff byte\n\xc3\n" + "   \necho 中文 é\n".encode()
FIRST += rb"""alias two "echo %A; echo %B"
two one two
two one
two "one more" 'two
alias every "echo %+"
every a "b c" d
alias merged "echo %!"
merged a "b c" d
merged
alias quoted "echo 'it is one'"
quoted
alias lines "echo first;;echo ; echo last"
lines
alias open "echo %"
open a
alias odd "echo %a %1"
odd a
alias loop "loop"
loop
alias two "echo replaced; echo %A"
two one
alias t_w_o "echo again; echo %A"
two one
alias self "alias self 'echo renewed'"
self
self
alias
alias one
dir_nosuch
help
help echo
help alias
help help
help dir
help set
help nosuchcommand
info_cmd
info_cmd listcmds
info_cmd resetengines
info_cmd nosuchcommand
list_cmds
list_cmds list_
list_cmds nosuchcommand
list_aliases
list_aliases set
script
script <run>/no-such-folder/console.txt
script <run>/console-second.txt
debug_level
debug_level misc=2,yapf=1
debug_level
debug_level net=1,nosuch=2
debug_level
debug_level "net=1 sl=x"
debug_level
debug_level "net misc=3"
debug_level
debug_level a b
schedule on-next-calendar-month second.scr
setting developer 2
echo queued
"""

# The global level turns the snapshots of `-d desync=3` off, so it comes last.
SECOND = f"""setting developer 1
setting show_date_in_logs 1
echo "{DATED}"
debug_level 5
debug_level
debug_level "1 console=2,net=7"
debug_level
debug_level "0x3"
debug_level
debug_level -1
debug_level
debug_level 0
debug_level
script
"""

# What the original must show, so that the scenario reaches what it names.
MARKERS = (
    "two words",
    'an "escaped" quote',
    "back\\slash",
    "Command 'nosuchcommand' not found.",
    # The hook hides it, as a command that does not exist.
    "Command 'newgrf_profile' not found.",
    # The console drops the malformed bytes themselves.
    "Command 'echo malformed  byte' contains malformed characters.",
    "Command '' contains malformed characters.",
    "Too many or wrong amount of parameters passed to alias.",
    "Too many alias expansions, recursion limit reached.",
    "Alias is of special type, please see its execution-line: 'setting %+'.",
    "Command is hooked.",
    "The given command was not found.",
    "Unknown debug level 'nosuch'",
    "Level for 'sl' must be a valid integer.",
    "dbg: [console] Token 0 is: 'echo'",
    DATED,
    "Current debug-level: 'driver=1, grf=1, map=1, misc=1, net=7,",
    "Console log file closed.",
)
# Whole lines, which `list_aliases` also shows as part of an alias.
LINES = ("replaced", "again", "renewed", "first", "last")


def scenarios(soak: bool) -> list[core.Scenario]:
    del soak
    return [
        {
            "name": NAME,
            "kind": "generate",
            "ticks": 3000,
            "seed": 1399,
            "map_log2": 6,
            "land_generator": 1,
            "console": ["exec first.scr", "unpause"],
            "settings": {
                "gui": {
                    "developer": 1,
                    "newgrf_developer_tools": "false",
                    "show_date_in_logs": "false",
                }
            },
        }
    ]


def install(scenario: dict[str, Any], run_dir: Path) -> None:
    del scenario
    (run_dir / "first.scr").write_bytes(FIRST.replace(b"<run>", bytes(run_dir)))
    (run_dir / "second.scr").write_text(SECOND)


def game_args(scenario: dict[str, Any]) -> list[str]:
    del scenario
    return ["-d", "console=8"]


def console_lines(run_dir: Path) -> list[str]:
    """The lines of both console logs, without the run's own folder. From `show_date_in_logs` on each must have its date,
    and none before."""
    lines: list[str] = []
    dated = False
    for name in LOGS:
        text = (run_dir / name).read_bytes().decode(errors="replace")
        for line in text.split("\n")[:-1]:
            dated = dated or DATED in line
            if bool(DATE.match(line)) != dated:
                raise ValueError(f"{name}: wrong date prefix: {line!r}")
            lines.append(DATE.sub("", line).replace(str(run_dir), "<run>"))
    return lines


def check(
    scenario: core.Scenario,
    run: core.Run,
    mode: core.Mode,
    role: core.Role,
    result: core.Result,
) -> None:
    del scenario
    run_dir = Path(run["dir"])
    run["log"] = [line.replace(str(run_dir), "<run>") for line in run["log"]]
    console = console_lines(run_dir)
    if role == "reference":
        absent = [m for m in MARKERS if not any(m in line for line in console)]
        absent += [line for line in LINES if line not in console]
        if absent:
            raise ValueError(f"reference console evidence incomplete: {absent}")
    findings = core.findings(result)
    findings[f"{mode}_{role}_console"] = console
    if role == "candidate" and console != findings[f"{mode}_reference_console"]:
        difference = core.first_difference(
            findings[f"{mode}_reference_console"], console
        )
        result["problems"].append(f"{mode}: console logs differ: {difference}")
