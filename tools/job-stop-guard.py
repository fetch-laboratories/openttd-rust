#!/usr/bin/env python3
"""PreToolUse hook for Claude Code and Antigravity: refuse unsafe shell and polling calls (#1183, #1231, #1575, #1441, #1800).

Runs from `.claude/settings.json` (Claude Code `Bash`: exit 2 with stderr reason)
and `.agents/hooks.json` (Antigravity `run_command`, `manage_task`, `schedule`,
`mcp_t3-code_tool_call`: exit 0 with `{"decision": "allow"|"deny"}` on stdout).

The first shell guard stops processes by name. Several agents run the same tools on this host, so a name pattern (`pkill -f`,
`killall`, `kill $(pgrep ...)`) stops other agents' jobs as well as one's own
([background jobs](../docs/team.md#background-jobs)). `.claude/settings.json`
runs this file before each Bash call. It reads `tool_input.command` with a
scanner of its own that tracks quotes, backslash escapes, `$(...)` and
backticks, splits simple commands at unquoted `;`, `&&`, `||`, `|`, `&`, `(`
and newlines, and refuses (exit 2, the reason on stderr) when a command word
is `pkill` or `killall`, or is `kill` fed by `pgrep`, `pidof`, `ps -C` or `ps`
piped to a filter, through a substitution, `xargs` or a variable that an
assignment, a `for` loop or `read` filled from one. Only the command word
counts: `grep pkill` or a commit message naming `pkill` passes.

The second searches from `/`, `/mnt` or `/mnt/storage`: `find`, `du`, `ls -R`,
recursive `grep` and `rg` there walk the old hard disk and every snap, and set
off the user's disk alerts (AGENTS.md). No option lifts it, `-xdev` and
`-maxdepth` included, since the folders to search are known. A folder below
those passes, such as `/mnt/storage/openttd-rust`, which links to the SSD.

An unquoted redirection (`<`, `>`, `&>`, `<<<`, with its file descriptor and
target) is no word of its command, wherever it stands: `pkill<<<x`,
`>/dev/null pkill x` and `grep -r 2>/dev/null x /` are refused (#1221), and a
substitution in its target still belongs to the command. Input it cannot read
passes, so the hook never blocks Bash on its own failure.

The third waits in the foreground: a `sleep` in a loop, or sleeps of more
than five seconds in all, in a call that does not run in the background. A
`read -t SECONDS` counts as a sleep of that length, and `tail --pid` as one
without end: agents waited with both once `sleep` was refused (#1604). Such
a call holds the turn while the agent only waits, so the implementer counts as
active (ADR 0049) and reads the result late; a background job's notification
wakes the agent the moment it exits (#1575). The scan reaches into
substitutions and `bash -c` or `sh -c` scripts. A `sleep` sent to the
background with `&`, and every sleep in a `run_in_background` call, passes;
a `( ... ) &` group is not read as one command, so its sleeps count;
so do `time.sleep` in Python and sleeps in the scripts a command runs.

The fourth closes an issue by hand (`gh issue close N`) when no line of its
comment starts with `Owed:`: in one of its words (a `--comment=` value, a
`$'...'` word with `\\n`) or in the body of a here-document that a
substitution in that same command reads. An issue's closer reads only its own
comments, so work that other PRs, issues, records or code still give it was
lost when it closed (#1441: #1400 and #1624). The refusal names
`residue_holders.py owed N`, which lists that work; the `Owed:` line says where
each item went, or that nothing was left. A PR's `Closes #N` is not seen here:
`ci.py enqueue` prints the same list for it.

The fifth refuses `gh run watch`, `gh pr watch` and `gh pr checks --watch`
(`-w`), foreground or background (#1800): wait on CI with background
`python3 tools/ci.py` instead.

Under Antigravity, the hook also refuses unsolicited `manage_task(status)`
polling (one check is allowed after a `NotificationTimeoutSeconds` "still
running" notice for that task), non-daemon `schedule` polling timers, and
`watch_pull_request` MCP calls (#710, #1800).

Known limits: a start folder from a variable or substitution, `cd / && find .`,
a path piped to `xargs`, a command inside `bash -c '...'` or `eval`, and
process IDs passed through a file or a function's arguments pass. The guard
is for commands agents ordinarily write, not for evasion.

    python3 tools/job-stop-guard.py < hook-input.json
"""

from __future__ import annotations

import itertools
import json
import os
import posixpath
import re
import sys
from collections.abc import Callable, Iterator, Sequence, Set
from dataclasses import dataclass, field
from typing import NamedTuple

REASON = (
    "Refused: this command stops processes by a name pattern, which also stops "
    "other agents' jobs on this host. Stop your own job by the task ID its start "
    "returned (TaskStop) or by the process ID you started (`kill PID`); see "
    "docs/team.md#background-jobs."
)
SEARCH_REASON = (
    "Refused: this command searches from /, /mnt or /mnt/storage, which walks "
    "the old hard disk and every snap and sets off the user's disk alerts. "
    "Search only the folders you need: the checkout, ~/.t3/worktrees or "
    "~/storage; see AGENTS.md."
)
WAIT_REASON = (
    "Refused: this call waits in the foreground (`sleep` or `read -t` in a loop "
    "or for more than 5 s in all, or `tail --pid`), which holds your turn open while you only wait: an implementer "
    "then counts as active (ADR 0049) and reads the result late. To wait on a "
    "background job, pass its task ID to t3_background_wait and end your turn; "
    "its notification wakes you the moment it exits, a failure included, so "
    "looking at early output gains nothing. If you need a result before you "
    "can go on and it takes under 10 minutes, run that command in the "
    "foreground with `timeout: 600000` instead. A sleep inside a "
    "run_in_background call passes; see docs/team.md#background-jobs."
)
CLOSE_REASON = (
    "Refused: closing #{issue} by hand needs a comment line starting `Owed:`. "
    "Run `python3 tools/residue_holders.py owed {issue}`: it lists what other "
    "PRs, issues, records and code still give #{issue}, which its own comments "
    "do not show. Put each item the issue leaves undone in a comment on the open "
    "issue that will do it (or fix the record or row), then close with "
    "`gh issue close {issue} --comment '...\nOwed: <where each went, or "
    "nothing>'`; see docs/planning.md#issue-placement-and-deferral."
)
GH_WATCH_REASON = (
    "Refused: `gh run watch` / `gh pr watch` / `gh pr checks --watch` waits on "
    "GitHub outside this repo's CI waiter. Wait on CI in the background with "
    "`python3 tools/ci.py` (`wait --run RUN`, `ready --wait`, `request --wait`, "
    "`queue-wait`); see docs/team.md#background-jobs."
)
STATUS_POLL_REASON = (
    "Refused: `manage_task(status)` polls a background task instead of waiting "
    "reactively. Register the task ID with `t3_background_wait` and end your "
    "turn; Antigravity notifies you automatically when it finishes. Set "
    "`NotificationTimeoutSeconds` at launch for a hang notice (one status check "
    "is allowed after a timeout notice), inspect the task log path returned at "
    'launch, or stop the task with `manage_task(Action="kill")`; see '
    "docs/team.md#background-jobs."
)
SCHEDULE_REASON = (
    "Refused: `schedule` timers must not be used to poll background tasks or "
    "CI. Background tasks wake you automatically when they finish; pass the "
    "task ID to `t3_background_wait` and end your turn (set "
    "`NotificationTimeoutSeconds` on `run_command` for a hang notice); see "
    "docs/team.md#background-jobs."
)
WATCH_PR_REASON = (
    "Refused: never call `watch_pull_request` (it drops wakes on this host, "
    "#710). Wait on CI and merges in the background with `python3 tools/ci.py` "
    "(`ready --wait`, `request --wait`, `wait`, `queue-wait`); see AGENTS.md "
    "and docs/team.md#background-jobs."
)
AGY_REASON = (
    "Refused: this command stops processes by a name pattern, which also stops "
    "other agents' jobs on this host. Stop your own job by the task ID its "
    'start returned (`manage_task(Action="kill")`) or by the process ID you '
    "started (`kill PID`); see docs/team.md#background-jobs."
)
AGY_WAIT_REASON = (
    "Refused: this call waits in the foreground (`sleep` or `read -t` in a "
    "loop or for more than 5 s in all, or `tail --pid`), which holds your turn "
    "open while you only wait: an implementer then counts as active (ADR 0049) "
    "and reads the result late. Start long commands with `WaitMsBeforeAsync: "
    "500`, pass the returned task ID to `t3_background_wait`, and end your "
    "turn; Antigravity wakes you the moment it exits. See "
    "docs/team.md#background-jobs."
)
STILL_RUNNING_NOTICE = "Background command is still running"
# Antigravity `WaitMsBeforeAsync` at or below this value signals background intent.
AGY_BACKGROUND_WAIT_MS = 500
# A line of the closing comment, as a word or a here-document gives it.
OWED_LINE = re.compile(r"(?m)^[ \t]*Owed:")
# Sleeps of at most this many seconds in all, outside a loop, pass.
WAIT_ALLOWED = 5.0
SLEEP_UNITS = {"": 1, "s": 1, "m": 60, "h": 3600, "d": 86400}
SLEEP_ARGUMENT = re.compile(r"([0-9]*\.?[0-9]+)([smhd]?)")
SHELLS = {"bash", "sh", "dash", "zsh"}
# Long shell options that take the next word as their value.
SHELL_VALUED = {"--rcfile", "--init-file"}
# Start folders a search may not use: the old hard disk is /mnt/storage.
ROOTS = {"/", "/mnt", "/mnt/storage"}
BY_NAME = {"pkill", "killall"}
FINDERS = {"pgrep", "pidof"}
# Commands that pick lines of `ps` by a pattern; `awk` and `sed` do so with one
# in their script, and otherwise only cut out a column.
FILTERS = {"grep", "egrep", "fgrep", "rg"}
SCRIPTED_FILTERS = {"awk", "gawk", "mawk", "sed", "perl"}
SCRIPT_PATTERN = re.compile(r"/.*/|~|==")
# Builtins that store their input in the variables they name.
READERS = {"read", "mapfile", "readarray"}
DECLARERS = {"declare", "export", "local", "readonly", "typeset"}
VARIABLE = re.compile(r"\$\{?([A-Za-z_][A-Za-z0-9_]*)")
OPERATORS = ("&&", "||", ";", "|", "&", "(")
ASSIGNMENT = re.compile(r"^[A-Za-z_][A-Za-z0-9_]*\+?=")
# `-C`, alone or with its value attached, also after letters that take no value.
PS_BY_NAME = re.compile(r"-[AacdefFHjlLmMNPTwyZ]*C")
OPTION = re.compile("-.")
# Words that may precede the command word without being it.
RESERVED = {"!", "{", "if", "then", "else", "elif", "do", "while", "until"}
# Option letters of a wrapper that take the next word as their value.
VALUED = {
    "sudo": {"-u", "-g", "-C", "-h", "-p", "-U"},
    "env": {"-u", "-C", "-S"},
    "timeout": {"-s", "-k"},
    "xargs": {"-n", "-I", "-L", "-P", "-d", "-E", "-s", "-a"},
    "nice": {"-n", "--adjustment"},
    "ionice": {"-c", "-n", "-p", "-P", "-u", "--class", "--classdata", "--pid"},
    "exec": {"-a"},
    "time": {"-f", "-o", "--format", "--output"},
}
WRAPPERS = {
    "sudo",
    "exec",
    "nohup",
    "env",
    "timeout",
    "xargs",
    "nice",
    "ionice",
    "command",
    "setsid",
    "time",
}


class Unreadable(Exception):
    """The command is not shell the scanner can read; the hook lets it pass."""


@dataclass
class Command:
    """One simple command: its words, its substitutions and the operator before it."""

    words: list[str] = field(default_factory=list)
    # Command and process substitutions, and those in redirection targets.
    substitutions: list[list[Command]] = field(default_factory=list)
    after: str = ""
    detached: bool = False  # ends with `&`: the shell does not wait for it
    # The text of its here-documents' bodies, which `cat` turns into a word.
    bodies: list[str] = field(default_factory=list)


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
    start: int = 0  # where the word being read starts in the text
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
        last.detached = last.detached or operator == "&"
        if operator == "\n" and not last.words and last.after in JOINING:
            return  # `a |` then a newline: the pipeline goes on
        self.commands.append(Command(after=operator))

    def done(self) -> list[Command]:
        self.finish_word()
        return [
            command
            for command in self.commands
            if command.words or command.substitutions
        ]


# Two characters that redirect (`&>file`, `2>&1`, `<&3`) and are no operator.
REDIRECTIONS = ("&>", ">&", "<&")
# A file descriptor before a redirection operator.
DESCRIPTOR = re.compile(r"[0-9]+")
# Bash reads a larger number before a redirection as a word (an int overflows).
DESCRIPTOR_MAX = 2**31 - 1
# Every redirection operator but a here-document's, longest first.
REDIRECTION_OPERATORS = ("&>>", "<<<", "&>", ">>", ">|", ">&", "<&", "<>", ">", "<")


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
        if self.text.startswith("<<", self.i) and not self.text.startswith(
            "<<<", self.i
        ):
            self.end_before_redirection(level)
            self.here_document(level)
        elif (operator := self.operator()) is not None:
            level.finish_command(operator)
            self.i += len(operator)
            if operator == "\n":
                for document in level.pending:
                    self.here_body(document)
                level.pending.clear()
        elif self.redirecting():
            self.redirection(level)
        else:
            if level.word is None:
                level.start = self.i
            self.word_part(level.part(), level.commands[-1])

    def redirecting(self) -> bool:
        """Whether a redirection starts at the cursor; `<(` and `>(` are
        process substitutions."""
        return (
            self.peek() in "<>" or self.text.startswith("&>", self.i)
        ) and not self.process_substituting()

    def process_substituting(self) -> bool:
        return self.text.startswith(("<(", ">("), self.i)

    def end_before_redirection(self, level: Level, descriptor: bool = True) -> None:
        """An unquoted redirection ends the word before it (`pkill<<<x`,
        `pkill>/dev/null`). A file descriptor before an operator that takes
        one (`2>&1`, not `&>`) is no word: ASCII digits, unquoted, with any
        line continuation between them, that fit Bash's int. `'123'>x` keeps its word."""
        raw = self.text[level.start : self.i].replace("\\\n", "")
        if (
            level.word is not None
            and descriptor
            and DESCRIPTOR.fullmatch(raw)
            and int(raw) <= DESCRIPTOR_MAX
        ):
            level.word = None
        level.finish_word()

    def redirection(self, level: Level) -> None:
        """Leave a redirection, its operator and its target out of the
        command's words; a substitution in the target still joins the command."""
        operator = next(
            o for o in REDIRECTION_OPERATORS if self.text.startswith(o, self.i)
        )
        self.end_before_redirection(level, not operator.startswith("&"))
        self.i += len(operator)
        while self.peek() in (" ", "\t"):
            self.i += 1
        target: list[str] = []
        while (
            self.i < len(self.text)
            and self.peek() not in " \t"
            and self.operator() is None
            and not self.redirecting()
        ):
            self.word_part(target, level.commands[-1])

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
        line_start, start = True, self.i
        while self.i < len(self.text):
            end = self.i
            if line_start and self.delimiter_line(document):
                document.command.bodies.append(self.text[start:end])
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
        elif self.process_substituting():
            # `<(...)` or `>(...)`: its commands run, so they join this one.
            self.i += 2
            command.substitutions.append(self.commands(")"))
            word.append("<(...)")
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


class Invocation(NamedTuple):
    """A command's name past assignments and wrappers, its arguments, and
    whether `xargs` runs it."""

    name: str
    args: list[str]
    via_xargs: bool


def command_word(words: list[str]) -> Invocation:
    """The command a simple command runs, past assignments and wrappers."""
    i, via_xargs = 0, False
    while i < len(words):
        word = words[i]
        name = os.path.basename(word)
        if ASSIGNMENT.match(word) or word in RESERVED:
            i += 1
        elif name in WRAPPERS:
            via_xargs = via_xargs or name == "xargs"
            i += 1
            options = "".join(itertools.takewhile(OPTION.match, words[i:]))
            if name == "command" and re.search("[vV]", options):
                return Invocation(name, words[i:], via_xargs)  # only looks it up
            while i < len(words) and (
                words[i].startswith("-")
                or (name == "env" and ASSIGNMENT.match(words[i]))
            ):
                i += 2 if words[i] in VALUED.get(name, ()) else 1
            if name == "timeout" and i < len(words):
                i += 1  # the duration
        else:
            return Invocation(name, words[i + 1 :], via_xargs)
    return Invocation("", [], via_xargs)


def pipeline(commands: list[Command], n: int) -> list[Command]:
    """The commands piped into command `n`, first to last."""
    start = n
    while start > 0 and commands[start].after == "|":
        start -= 1
    return commands[start:n]


def filters(invocation: Invocation) -> bool:
    """Whether a command picks its input's lines by a pattern."""
    return invocation.name in FILTERS or (
        invocation.name in SCRIPTED_FILTERS
        and any(SCRIPT_PATTERN.search(word) for word in invocation.args)
    )


def found_by_name(commands: list[Command], held: Set[str] = frozenset()) -> bool:
    """Whether any command finds processes by name: `pgrep`, `pidof`, `ps -C`,
    `ps` piped to a filter, or a variable in `held`, which holds what one found."""
    for n, command in enumerate(commands):
        invocation = command_word(command.words)
        if (
            invocation.name in FINDERS
            or (invocation.name == "ps" and any(map(PS_BY_NAME.match, invocation.args)))
            or held & set(VARIABLE.findall(" ".join(command.words)))
            or any(found_by_name(inner, held) for inner in command.substitutions)
        ):
            return True
        if filters(invocation) and any(
            command_word(earlier.words).name == "ps"
            for earlier in pipeline(commands, n)
        ):
            return True
    return False


def keyword(command: Command) -> str:
    """The command's first word past the keywords that open a list."""
    openers = ("do", "then", "else", "{", "!")
    return next((word for word in command.words if word not in openers), "")


def loop_input(commands: list[Command], n: int) -> list[Command]:
    """The `done` that closes the loop whose condition is command `n`; it holds
    the substitutions of the loop's redirected input."""
    depth = 0
    for command in commands[n:]:
        depth += keyword(command) in ("while", "until", "for")
        depth -= keyword(command) == "done"
        if depth == 0:
            return [command] if command is not commands[n] else []
    return []


def variables_set(
    commands: list[Command], n: int, held: Set[str]
) -> tuple[set[str], bool]:
    """The variables command `n` sets, and whether from processes found by name."""
    command = commands[n]
    words = command.words
    while words and words[0] in RESERVED:
        words = words[1:]
    if words[:1] == ["for"]:
        return set(words[1:2]), found_by_name(
            [Command(words[3:], command.substitutions)], held
        )
    invocation = command_word(words)
    if invocation.name in READERS:
        source = [command, *pipeline(commands, n), *loop_input(commands, n)]
        return set(invocation.args), found_by_name(source, held)
    if invocation.name and invocation.name not in DECLARERS:
        return set(), False
    targets = {word.partition("=")[0] for word in words if "=" in word}
    names = {target.rstrip("+") for target in targets}
    source = [command]
    if words and words[-1].endswith("=") and n + 1 < len(commands):
        # `pids=(...)`: the scanner reads the array's words as the next command.
        source += [commands[n + 1]] if commands[n + 1].after == "(" else []
    by_name = found_by_name(source, held)
    if not by_name:  # `x+=` keeps what x held.
        names = {target for target in targets if not target.endswith("+")}
    return names, by_name


def stops_by_name(
    commands: list[Command], n: int, invocation: Invocation, held: Set[str]
) -> bool:
    """Whether command `n` stops processes by a name pattern."""
    if invocation.name in BY_NAME:
        return True
    if invocation.name != "kill":
        return False
    return found_by_name([commands[n]], held) or (
        invocation.via_xargs and found_by_name(pipeline(commands, n), held)
    )


def is_root(word: str) -> bool:
    """Whether a start folder is `/`, `/mnt` or `/mnt/storage`, or all of one's
    entries (`/mnt/storage/*`), however its slashes and dots are spelled."""
    if not word.startswith("/"):
        return False
    # normpath keeps a leading `//`, so collapse the leading slashes first.
    path = posixpath.normpath("/" + word.lstrip("/"))
    if path.endswith("/*"):
        path = posixpath.normpath(path[:-2] or "/")
    return path in ROOTS


@dataclass(frozen=True)
class Grammar:
    """The options of a command that take the next word as their value."""

    short: str
    long: frozenset[str]


GREP = Grammar(
    "efmABCdD",
    frozenset(
        "--regexp --file --max-count --after-context --before-context --context "
        "--directories --devices --include --exclude --exclude-dir --exclude-from "
        "--label --binary-files --group-separator".split()
    ),
)
RG = Grammar(
    "efgtTmABCjMErd",
    frozenset(
        "--regexp --file --glob --iglob --type --type-not --type-add --type-clear "
        "--max-count --after-context --before-context --context --threads "
        "--max-columns --encoding --replace --max-depth --maxdepth --max-filesize "
        "--sort --sortr --color --colors --context-separator --field-match-separator "
        "--field-context-separator --path-separator --pre --pre-glob --ignore-file "
        "--dfa-size-limit --regex-size-limit --engine --generate --hyperlink-format "
        "--hostname-bin".split()
    ),
)
DU = Grammar(
    "dBtX",
    frozenset(
        "--max-depth --block-size --threshold --exclude --exclude-from "
        "--files0-from --time-style".split()
    ),
)
LS = Grammar(
    "ITw",
    frozenset(
        "--ignore --hide --tabsize --width --block-size --format --quoting-style "
        "--sort --time --time-style --indicator-style".split()
    ),
)


def short_options(
    letters: str, valued: str, words: Iterator[str]
) -> list[tuple[str, str]]:
    """Bundled short options (`-rnA3`, `-rne PAT`); a valued letter takes the
    bundle's rest, or the next word."""
    found = []
    for k, letter in enumerate(letters):
        if letter in valued:
            return [*found, ("-" + letter, letters[k + 1 :] or next(words, ""))]
        found.append(("-" + letter, ""))
    return found


Options = list[tuple[str, str]]


def parse(args: Sequence[str], grammar: Grammar) -> tuple[Options, list[str]]:
    """A command's options in order, with their values, and its operands, in
    getopt's way: options anywhere, and every word after `--` an operand."""
    options: Options = []
    operands: list[str] = []
    words = iter(args)
    for word in words:
        if word == "--":
            operands.extend(words)
        elif word.startswith("--"):
            name, equals, value = word.partition("=")
            if not equals and name in grammar.long:
                value = next(words, "")
            options.append((name, value))
        elif word.startswith("-") and word != "-":
            options.extend(short_options(word[1:], grammar.short, words))
        else:
            operands.append(word)
    return options, operands


def find_starts(args: list[str]) -> list[str]:
    """`find`'s start folders: past `-H`, `-L`, `-P`, `-D x`, `-O…` and `--`,
    up to the first expression word."""
    i = 0
    while i < len(args) and re.fullmatch(r"-[HLP]+|-[DO].*", args[i]):
        i += 2 if args[i] == "-D" else 1
    if args[i : i + 1] == ["--"]:
        i += 1
    starts = []
    for word in args[i:]:
        if word.startswith("-") or word in ("(", "!"):
            break
        starts.append(word)
    return starts


def du_starts(args: list[str]) -> list[str]:
    return parse(args, DU)[1]


def ls_starts(args: list[str]) -> list[str]:
    options, operands = parse(args, LS)
    recursive = any(name in ("-R", "--recursive") for name, _ in options)
    return operands if recursive else []


def without_pattern(options: Options, operands: list[str]) -> list[str]:
    """The operands past the pattern, unless an option gave the pattern."""
    given = {"-e", "-f", "--regexp", "--file", "--files"}
    return operands if any(name in given for name, _ in options) else operands[1:]


def grep_starts(args: list[str]) -> list[str]:
    """Recursive grep's operands. `-r` and `-R` set the directory action to
    recurse, `-d ACTION` sets it, and the last one counts; GNU grep takes an
    unambiguous prefix of `recurse` (`rec`), but not `r` or `re` (`read`)."""
    options, operands = parse(args, GREP)
    recursive = False
    for name, value in options:
        if name in ("-r", "-R", "--recursive", "--dereference-recursive"):
            recursive = True
        elif name in ("-d", "--directories"):
            recursive = len(value) >= 3 and "recurse".startswith(value)
    return without_pattern(options, operands) if recursive else []


def rg_starts(args: list[str]) -> list[str]:
    return without_pattern(*parse(args, RG))


SEARCHES: dict[str, Callable[[list[str]], list[str]]] = {
    "find": find_starts,
    "du": du_starts,
    "ls": ls_starts,
    "grep": grep_starts,
    "egrep": grep_starts,
    "fgrep": grep_starts,
    "rg": rg_starts,
}


def refusal(commands: list[Command], outer: Set[str] = frozenset()) -> str | None:
    """The reason to refuse the first command that stops processes by name
    or searches from a root, or None. `outer` names the variables that hold
    processes found by name where a substitution stands."""
    held = set(outer)
    for n, command in enumerate(commands):
        for inner in command.substitutions:
            if (reason := refusal(inner, held)) is not None:
                return reason
        invocation = command_word(command.words)
        if stops_by_name(commands, n, invocation, held):
            return REASON
        starts = SEARCHES.get(invocation.name, lambda _: [])(invocation.args)
        if any(is_root(start) for start in starts):
            return SEARCH_REASON
        if (closed := closes_unowed(command, invocation)) is not None:
            return CLOSE_REASON.format(issue=closed)
        if watches_gh(invocation):
            return GH_WATCH_REASON
        names, by_name = variables_set(commands, n, held)
        held = held | names if by_name else held - names
    return None


GH_CHECKS = Grammar("iR", frozenset({"--interval", "--repo", "--jq", "--template"}))


def watches_gh(invocation: Invocation) -> bool:
    """Whether a `gh` command polls CI (`gh run watch`, `gh pr watch`, or
    `gh pr checks --watch` / `-w`)."""
    if invocation.name != "gh" or len(invocation.args) < 2:
        return False
    group, action = invocation.args[0], invocation.args[1]
    if (group, action) in (("run", "watch"), ("pr", "watch")):
        return True
    if (group, action) != ("pr", "checks"):
        return False
    options, _ = parse(invocation.args[2:], GH_CHECKS)
    return any(name in ("-w", "--watch") for name, _ in options)


def comment_texts(command: Command, args: list[str]) -> Iterator[str]:
    """The texts a closing comment can take: each word (a `--comment=` value
    without its option, a `$'...'` word with its `\\n` read as newlines) and
    the here-document bodies of the substitutions in the command."""
    for word in args:
        text = word.split("=", 1)[1] if word.startswith("--comment=") else word
        yield text.replace("\\n", "\n") if text.startswith("$") else text
    for inner in command.substitutions:
        for nested in inner:
            yield from nested.bodies


def closes_unowed(command: Command, invocation: Invocation) -> str | None:
    """The issue a `gh issue close` closes with no comment line `Owed:`."""
    if invocation.name != "gh" or invocation.args[:2] != ["issue", "close"]:
        return None
    if any(OWED_LINE.search(t) for t in comment_texts(command, invocation.args)):
        return None
    args, operands = iter(invocation.args[2:]), []
    for arg in args:
        if arg in ("-c", "--comment", "-r", "--reason", "-R", "--repo"):
            next(args, None)
        elif not arg.startswith("-"):
            operands.append(arg)
    return operands[0].rsplit("/", 1)[-1].lstrip("#") if operands else "N"


def sleep_seconds(args: list[str]) -> float:
    """How long `sleep ARGS` waits; infinite if an argument is no literal duration."""
    total = 0.0
    for arg in args:
        if arg == "--":
            continue
        match = SLEEP_ARGUMENT.fullmatch(arg)
        if match is None:
            return float("inf")
        total += float(match.group(1)) * SLEEP_UNITS[match.group(2)]
    return total


# `read`'s options that take a value.
READ = Grammar("adinNptu", frozenset())


def wait_seconds(invocation: Invocation) -> float | None:
    """How long a command only waits: `sleep`, `read -t` and `tail --pid`, which
    ends with a process. None for any other command."""
    name, args, _ = invocation
    if name == "sleep":
        return sleep_seconds(args)
    if name == "read":
        limits = [value for option, value in parse(args, READ)[0] if option == "-t"]
        return sleep_seconds(limits[-1:]) if limits else None
    if name == "tail" and any(arg.split("=")[0] == "--pid" for arg in args):
        return float("inf")
    return None


def shell_script(invocation: Invocation) -> str | None:
    """The script of `bash -c SCRIPT` or `sh -c SCRIPT`, or None. With `-c`
    the script is the first word that is no option: past `-o NAME`,
    `+O NAME`, grouped letters such as `-ec` and the end of options `--`."""
    if invocation.name not in SHELLS:
        return None
    args, n, script_option = invocation.args, 0, False
    while n < len(args):
        arg = args[n]
        if arg == "--":
            n += 1
            break
        if arg in SHELL_VALUED:
            n += 2
        elif arg.startswith("--") or arg in ("-", "+"):
            n += 1
        elif arg[:1] in ("-", "+"):
            script_option = script_option or (arg[0] == "-" and "c" in arg[1:])
            n += 2 if arg[-1] in "oO" else 1
        else:
            break
    return args[n] if script_option and n < len(args) else None


def waits(commands: list[Command], looped: bool = False) -> tuple[float, bool]:
    """Seconds the commands wait outside loops, and whether one waits in a loop.
    Sleeps in different branches of an `if` add up: the limit is cautious."""
    total, in_loop, depth = 0.0, False, 0
    for command in commands:
        word = keyword(command)
        depth += word in ("while", "until", "for")
        depth -= word == "done" and depth > 0
        if command.detached:
            continue  # `... &`: the call does not wait for it
        inside = looped or depth > 0
        nested = [*command.substitutions]
        invocation = command_word(command.words)
        script = shell_script(invocation)
        if script is not None:
            try:
                nested.append(Scanner(script).commands())
            except Unreadable:
                pass
        for inner in nested:
            seconds, loop = waits(inner, inside)
            total, in_loop = total + seconds, in_loop or loop
        if (seconds := wait_seconds(invocation)) is not None:
            if inside:
                in_loop = True
            else:
                total += seconds
    return total, in_loop


def check(command: str, background: bool = False) -> str | None:
    """The refusal reason for a Bash command, or None to let it run.
    `background` says the call runs with `run_in_background`."""
    try:
        commands = Scanner(command).commands()
    except Unreadable:
        return None
    reason = refusal(commands)
    if reason is not None or background:
        return reason
    seconds, in_loop = waits(commands)
    return WAIT_REASON if in_loop or seconds > WAIT_ALLOWED else None


def _timeout_notice_delta(line: str, task_id: str, status_header: str) -> bool | None:
    """`True` when `line` records a timeout notice for `task_id`, `False` when
    it records a completed status check, `None` otherwise."""
    if task_id not in line:
        return None
    try:
        record = json.loads(line)
    except ValueError:
        return None
    if not isinstance(record, dict) or not isinstance(record.get("content"), str):
        return None
    kind, content = record.get("type"), record["content"]
    if kind == "SYSTEM_MESSAGE" and STILL_RUNNING_NOTICE in content:
        return True
    if (
        kind == "GENERIC"
        and record.get("status") == "DONE"
        and status_header in content
    ):
        return False
    return None


def _unconsumed_timeout_notice(transcript_path: object, task_id: str) -> bool:
    """Whether `transcript_path` has a `NotificationTimeoutSeconds` "still
    running" notice for `task_id` not yet followed by a completed status check."""
    if not task_id or not isinstance(transcript_path, str):
        return False
    if not os.path.isfile(transcript_path):
        return False
    status_header = f"Task: {task_id}\nStatus:"
    pending = False
    try:
        with open(transcript_path, encoding="utf-8", errors="replace") as handle:
            for line in handle:
                delta = _timeout_notice_delta(line, task_id, status_header)
                if delta is not None:
                    pending = delta
    except OSError:
        return False
    return pending


def _check_agy_run_command(args: dict[str, object]) -> str | None:
    command = args.get("CommandLine")
    if not isinstance(command, str):
        return None
    wait_ms = args.get("WaitMsBeforeAsync")
    background = args.get("IsDaemon") is True or (
        isinstance(wait_ms, (int, float))
        and not isinstance(wait_ms, bool)
        and wait_ms <= AGY_BACKGROUND_WAIT_MS
    )
    reason = check(command, background)
    return {REASON: AGY_REASON, WAIT_REASON: AGY_WAIT_REASON}.get(reason or "", reason)


def _check_agy_manage_task(
    args: dict[str, object], transcript_path: object
) -> str | None:
    if args.get("Action") != "status":
        return None
    task_id = str(args.get("TaskId") or "")
    if _unconsumed_timeout_notice(transcript_path, task_id):
        return None
    return STATUS_POLL_REASON


def _check_agy_schedule(args: dict[str, object]) -> str | None:
    is_standing_cron = (
        bool(args.get("CronExpression"))
        and args.get("IsDaemon") is True
        and not args.get("DurationSeconds")
    )
    return None if is_standing_cron else SCHEDULE_REASON


def check_antigravity(event: dict[str, object]) -> str | None:
    """The refusal reason for an Antigravity PreToolUse event, or None to allow."""
    tool_call = event.get("toolCall")
    if not isinstance(tool_call, dict):
        return None
    name, args = tool_call.get("name"), tool_call.get("args")
    if not isinstance(name, str) or not isinstance(args, dict):
        return None
    if name == "run_command":
        return _check_agy_run_command(args)
    if name == "manage_task":
        return _check_agy_manage_task(args, event.get("transcriptPath"))
    if name == "schedule":
        return _check_agy_schedule(args)
    is_watch_pr = name.endswith("watch_pull_request") or (
        name == "mcp_t3-code_tool_call" and args.get("name") == "watch_pull_request"
    )
    return WATCH_PR_REASON if is_watch_pr else None


def is_antigravity_event(event: dict[str, object]) -> bool:
    return event.get("hookEventName") == "PreToolUse" or (
        "toolCall" in event and "tool_name" not in event
    )


def _run_claude(event: dict[str, object]) -> int:
    if event.get("tool_name") != "Bash":
        return 0
    tool_input = event.get("tool_input")
    if not isinstance(tool_input, dict):
        return 0
    command = tool_input.get("command")
    background = tool_input.get("run_in_background") is True
    reason = check(command, background) if isinstance(command, str) else None
    if reason is None:
        return 0
    print(reason, file=sys.stderr)
    return 2


def main() -> int:
    try:
        event = json.load(sys.stdin)
    except (ValueError, OSError):
        return 0
    if not isinstance(event, dict):
        return 0
    if is_antigravity_event(event):
        reason = check_antigravity(event)
        reply = (
            {"decision": "allow"}
            if reason is None
            else {"decision": "deny", "reason": reason}
        )
        print(json.dumps(reply))
        return 0
    return _run_claude(event)


if __name__ == "__main__":
    sys.exit(main())
