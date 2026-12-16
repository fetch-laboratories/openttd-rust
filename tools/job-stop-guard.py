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
substitution or `xargs`. An unquoted redirection (`<`, `>`, `&>`, `<<<`) ends
the word before it unless that word is a file descriptor, so `pkill<<<x` and
`pkill>/dev/null x` are refused (#1221). Only the command word counts: `grep
pkill` or a commit message naming `pkill` passes. Input it cannot read passes,
so the hook never blocks Bash on its own failure.

Known limits: a redirection written before the command word (`>/dev/null pkill
x`) passes. The guard is for commands agents ordinarily write, not for evasion.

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


@dataclass
class HereDocument:
    """A `<<WORD` or `<<-WORD` redirection waiting for its body."""

    delimiter: str
    quoted: bool  # a quoted delimiter: the body is text, with no substitutions
    strip: bool  # `<<-`: leading tabs before the delimiter line are dropped
    command: Command  # the command a substitution in the body belongs to


# Operators after which a newline continues the list.
JOINING = ("|", "&&", "||")


@dataclass
class Level:
    """The commands read so far at one level: the whole text or one substitution."""

    commands: list[Command] = field(default_factory=lambda: [Command()])
    word: list[str] | None = None
    # Here-documents whose bodies start after the line's newline.
    pending: list[HereDocument] = field(default_factory=list)

    def part(self) -> list[str]:
        """The word being read, begun if none is."""
        if self.word is None:
            self.word = []
        return self.word

    def finish_word(self) -> None:
        if self.word is not None:
            self.commands[-1].words.append("".join(self.word))
        self.word = None

    def finish_command(self, operator: str) -> None:
        self.finish_word()
        last = self.commands[-1]
        if operator == "\n" and not last.words and last.after in JOINING:
            return  # `a |` then a newline: the pipeline goes on
        self.commands.append(Command(after=operator))

    def done(self) -> list[Command]:
        self.finish_word()
        return [command for command in self.commands if command.words]


# Two characters that redirect (`&>file`, `2>&1`, `<&3`) and are no operator.
REDIRECTIONS = ("&>", ">&", "<&")


class Scanner:
    def __init__(self, text: str) -> None:
        self.text = text
        self.i = 0

    def peek(self, n: int = 0) -> str:
        j = self.i + n
        return self.text[j] if j < len(self.text) else ""

    def operator(self) -> str | None:
        """The unquoted operator at the cursor, a newline and `)` included."""
        if self.peek() in "\n)":
            return self.peek()
        if self.text.startswith(REDIRECTIONS, self.i):
            return None
        return next((o for o in OPERATORS if self.text.startswith(o, self.i)), None)

    def commands(self, end: str = "") -> list[Command]:
        """Read commands until `end` (`)` or a backtick) or the end of the text."""
        level = Level()
        while self.i < len(self.text):
            if end and self.peek() == end:
                self.i += 1
                return level.done()
            self.step(level)
        if end:
            raise Unreadable(f"unterminated {end}")
        return level.done()

    def step(self, level: Level) -> None:
        """Read a blank, a line continuation, a comment or a token."""
        if self.peek() in " \t":
            level.finish_word()
            self.i += 1
        elif self.text.startswith("\\\n", self.i):
            self.i += 2  # a continuation joins the lines, inside a word too
        elif self.peek() == "#" and level.word is None:
            close = self.text.find("\n", self.i)
            self.i = len(self.text) if close < 0 else close
        else:
            self.token(level)

    def token(self, level: Level) -> None:
        """Read a here-document redirection, an operator or one part of a word."""
        if self.text.startswith("<<<", self.i):
            self.end_before_redirection(level)
            level.part().append("<<<")  # a here-string: its word follows
            self.i += 3
        elif self.text.startswith("<<", self.i):
            level.finish_word()
            self.here_document(level)
        elif (operator := self.operator()) is not None:
            level.finish_command(operator)
            self.i += len(operator)
            if operator == "\n":
                for document in level.pending:
                    self.here_body(document)
                level.pending.clear()
        else:
            if self.peek() in "<>" or self.text.startswith("&>", self.i):
                self.end_before_redirection(level)
            self.word_part(level.part(), level.commands[-1])

    @staticmethod
    def end_before_redirection(level: Level) -> None:
        """An unquoted redirection ends the word before it (`pkill<<<x`,
        `pkill>/dev/null`), unless that word is a file descriptor (`2>&1`)."""
        if level.word is not None and not "".join(level.word).isdigit():
            level.finish_word()

    def here_document(self, level: Level) -> None:
        """Read `<<WORD` or `<<-WORD`; its body follows the line's newline."""
        self.i += 2
        strip = self.peek() == "-"
        self.i += strip
        while self.peek() in (" ", "\t"):
            self.i += 1
        start, word = self.i, []
        while self.i < len(self.text) and self.peek() not in " \t\n;&|<>()":
            self.word_part(word, Command())
        # A continuation inside the delimiter joins it and quotes nothing.
        raw = self.text[start : self.i].replace("\\\n", "")
        if not raw:
            raise Unreadable("a here-document without its delimiter")
        quoted = any(mark in raw for mark in "'\"\\")
        level.pending.append(
            HereDocument("".join(word), quoted, strip, level.commands[-1])
        )

    def here_body(self, document: HereDocument) -> None:
        """Pass over a here-document's body to its delimiter line. An unquoted
        body's substitutions run, so they join its command; quotes are text."""
        line_start = True
        while self.i < len(self.text):
            if line_start and self.delimiter_line(document):
                return
            line_start = self.peek() == "\n"
            if document.quoted or line_start:
                self.i += 1
            elif self.peek() == "\\":
                self.i += 2
            elif self.substituting():
                self.substitution(document.command)
            else:
                self.i += 1

    def delimiter_line(self, document: HereDocument) -> bool:
        """Whether the line at the cursor ends the body; if so, pass it."""
        end = self.text.find("\n", self.i)
        end = len(self.text) if end < 0 else end
        line = self.text[self.i : end]
        if (line.lstrip("\t") if document.strip else line) != document.delimiter:
            return False
        self.i = min(end + 1, len(self.text))
        return True

    def substituting(self) -> bool:
        return self.peek() == "`" or self.text.startswith("$(", self.i)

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
        """Read one quoted string, escape, substitution, redirection or character."""
        c = self.peek()
        if c == "\\":
            word.append("" if self.peek(1) == "\n" else self.peek(1))
            self.i += 2
        elif c == "'":
            close = self.text.find("'", self.i + 1)
            if close < 0:
                raise Unreadable("unterminated '")
            word.append(self.text[self.i + 1 : close])
            self.i = close + 1
        elif c == '"':
            self.i += 1
            self.double_quoted(word, command)
        elif self.substituting():
            word.append(self.substitution(command))
        else:
            size = 2 if self.text.startswith(REDIRECTIONS, self.i) else 1
            word.append(self.text[self.i : self.i + size])
            self.i += size

    def double_quoted(self, word: list[str], command: Command) -> None:
        """Read a double-quoted string's body and its closing quote."""
        while self.peek() != '"':
            if self.i >= len(self.text):
                raise Unreadable('unterminated "')
            if self.peek() == "\\" and self.peek(1) in '$`"\\\n':
                word.append("" if self.peek(1) == "\n" else self.peek(1))
                self.i += 2
            elif self.substituting():
                word.append(self.substitution(command))
            else:
                word.append(self.peek())
                self.i += 1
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
