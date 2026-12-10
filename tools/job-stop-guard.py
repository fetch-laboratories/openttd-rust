#!/usr/bin/env python3
"""Claude Code PreToolUse hook: refuse a Bash call that stops processes by name (#1183).

Several agents run the same tools on this host, so a name pattern (`pkill -f`,
`killall`, `kill $(pgrep ...)`) stops other agents' jobs as well as one's own
([background jobs](../docs/team.md#background-jobs)). `.claude/settings.json`
runs this file before each Bash call. It reads `tool_input.command` with a
scanner of its own that tracks quotes, backslash escapes, `$(...)` and
backticks, splits simple commands at unquoted `;`, `&&`, `||`, `|`, `&`, `(`
and newlines, and refuses (exit 2, the reason on stderr) when a command word
is `pkill` or `killall`, or is `kill` fed by `pgrep` or `pidof` through a
substitution or `xargs`. Only the command word counts: `grep pkill` or a
commit message naming `pkill` passes. Input it cannot read passes, so the hook
never blocks Bash on its own failure.

    python3 tools/job-stop-guard.py < hook-input.json
"""

from __future__ import annotations

import json
import os
import re
import sys
from dataclasses import dataclass, field

REASON = (
    "Refused: this command stops processes by a name pattern, which also stops "
    "other agents' jobs on this host. Stop your own job by the task ID its start "
    "returned (TaskStop) or by the process ID you started (`kill PID`); see "
    "docs/team.md#background-jobs."
)
BY_NAME = {"pkill", "killall"}
FINDERS = {"pgrep", "pidof"}
OPERATORS = ("&&", "||", ";", "|", "&", "(")
ASSIGNMENT = re.compile(r"^[A-Za-z_][A-Za-z0-9_]*=")
# Words that may precede the command word without being it.
RESERVED = {"!", "{", "if", "then", "else", "elif", "do", "while", "until", "time"}
# Option letters of a wrapper that take the next word as their value.
VALUED = {
    "sudo": {"-u", "-g", "-C", "-h", "-p", "-U"},
    "env": {"-u", "-C", "-S"},
    "timeout": {"-s", "-k"},
    "xargs": {"-n", "-I", "-L", "-P", "-d", "-E", "-s", "-a"},
}


class Unreadable(Exception):
    """The command is not shell the scanner can read; the hook lets it pass."""


@dataclass
class Command:
    """One simple command: its words, its substitutions and the operator before it."""

    words: list[str] = field(default_factory=list)
    substitutions: list[list[Command]] = field(default_factory=list)
    after: str = ""


class Scanner:
    def __init__(self, text: str) -> None:
        self.text = text
        self.i = 0

    def peek(self, n: int = 0) -> str:
        j = self.i + n
        return self.text[j] if j < len(self.text) else ""

    def commands(self, end: str = "") -> list[Command]:
        """Read commands until `end` (`)` or a backtick) or the end of the text."""
        result = [Command()]
        word: list[str] | None = None

        def finish_word() -> None:
            nonlocal word
            if word is not None:
                result[-1].words.append("".join(word))
            word = None

        def finish_command(operator: str) -> None:
            finish_word()
            result.append(Command(after=operator))

        while self.i < len(self.text):
            c = self.peek()
            if end and c == end:
                self.i += 1
                finish_word()
                return [command for command in result if command.words]
            if c in " \t":
                finish_word()
                self.i += 1
            elif c == "\n":
                finish_command("\n")
                self.i += 1
            elif c == "#" and word is None:
                while self.i < len(self.text) and self.peek() != "\n":
                    self.i += 1
            elif c == ")":
                finish_command(")")
                self.i += 1
            elif self.text.startswith(("&>", ">&", "<&"), self.i):
                # A redirection (`&>file`, `2>&1`), not an operator.
                word = ([] if word is None else word) + [self.text[self.i : self.i + 2]]
                self.i += 2
            elif self.text.startswith(OPERATORS, self.i):
                operator = next(o for o in OPERATORS if self.text.startswith(o, self.i))
                finish_command(operator)
                self.i += len(operator)
            else:
                word = [] if word is None else word
                self.word_part(word, result[-1])
        if end:
            raise Unreadable(f"unterminated {end}")
        finish_word()
        return [command for command in result if command.words]

    def substitution(self, command: Command) -> str:
        """Read a `$(...)` or backtick substitution at the cursor into `command`."""
        if self.peek() == "`":
            self.i += 1
            command.substitutions.append(self.commands("`"))
        else:
            self.i += 2
            command.substitutions.append(self.commands(")"))
        return "$(...)"

    def word_part(self, word: list[str], command: Command) -> None:
        """Read one quoted string, escape, substitution or plain character."""
        c = self.peek()
        if c == "\\":
            if self.peek(1) != "\n":
                word.append(self.peek(1))
            self.i += 2
        elif c == "'":
            close = self.text.find("'", self.i + 1)
            if close < 0:
                raise Unreadable("unterminated '")
            word.append(self.text[self.i + 1 : close])
            self.i = close + 1
        elif c == '"':
            self.i += 1
            while True:
                if self.i >= len(self.text):
                    raise Unreadable('unterminated "')
                c = self.peek()
                if c == '"':
                    self.i += 1
                    return
                if c == "\\" and self.peek(1) in '$`"\\\n':
                    word.append(self.peek(1))
                    self.i += 2
                elif c == "`" or (c == "$" and self.peek(1) == "("):
                    word.append(self.substitution(command))
                else:
                    word.append(c)
                    self.i += 1
        elif c == "`" or (c == "$" and self.peek(1) == "("):
            word.append(self.substitution(command))
        else:
            word.append(c)
            self.i += 1


def command_word(words: list[str]) -> tuple[str, bool]:
    """The command's name past assignments and wrappers, and whether `xargs` runs it."""
    i, via_xargs = 0, False
    while i < len(words):
        word = words[i]
        name = os.path.basename(word)
        if ASSIGNMENT.match(word) or word in RESERVED:
            i += 1
        elif name in ("sudo", "exec", "nohup", "env", "timeout", "xargs"):
            via_xargs = via_xargs or name == "xargs"
            i += 1
            while i < len(words) and (
                words[i].startswith("-")
                or (name == "env" and ASSIGNMENT.match(words[i]))
            ):
                i += 2 if words[i] in VALUED.get(name, ()) else 1
            if name == "timeout" and i < len(words):
                i += 1  # the duration
        else:
            return name, via_xargs
    return "", via_xargs


def found_by_name(commands: list[Command]) -> bool:
    """Whether any command finds processes by name (`pgrep`, `pidof`)."""
    return any(command_word(command.words)[0] in FINDERS for command in commands)


def refused(commands: list[Command]) -> bool:
    for n, command in enumerate(commands):
        if any(refused(inner) for inner in command.substitutions):
            return True
        name, via_xargs = command_word(command.words)
        if name in BY_NAME:
            return True
        if name != "kill":
            continue
        if any(found_by_name(inner) for inner in command.substitutions):
            return True
        if via_xargs:
            # The pipeline's earlier commands: back to the first not joined by `|`.
            start = n
            while start > 0 and commands[start].after == "|":
                start -= 1
            if found_by_name(commands[start:n]):
                return True
    return False


def check(command: str) -> str | None:
    """The refusal reason for a Bash command, or None to let it run."""
    try:
        return REASON if refused(Scanner(command).commands()) else None
    except Unreadable:
        return None


def main() -> int:
    try:
        event = json.load(sys.stdin)
    except (ValueError, OSError):
        return 0
    if not isinstance(event, dict) or event.get("tool_name") != "Bash":
        return 0
    tool_input = event.get("tool_input")
    command = tool_input.get("command") if isinstance(tool_input, dict) else None
    reason = check(command) if isinstance(command, str) else None
    if reason is None:
        return 0
    print(reason, file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main())
