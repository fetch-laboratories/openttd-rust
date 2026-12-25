"""Record what a tool test reads: tools/tool_test.py puts this folder on PYTHONPATH,
so that every Python the test starts loads it. Each line of the trace is a JSON list:
a kind and its path or command. Names are absolute, as the reading process saw them.
"""

import json
import os
import sys
from collections.abc import Iterable

TRACE = "OPENTTD_TOOL_TEST_TRACE"
Entry = list[object]


def text(value: object) -> str:
    return os.fsdecode(value) if isinstance(value, bytes) else str(value)


def opened(name: object, mode: object, flags: object) -> Entry | None:
    writes = flags & (os.O_WRONLY | os.O_RDWR) if isinstance(flags, int) else 0
    if isinstance(name, int) or writes or "w" in str(mode or ""):
        return None
    return ["file", os.path.abspath(text(name))]


def listed(folder: object) -> Entry | None:
    if isinstance(folder, int):
        return None
    return ["folder", os.path.abspath(text(folder or "."))]


def started(command: object, cwd: object, env: Iterable[str | bytes] | None) -> Entry:
    """A command, its folder, and whether a Python it starts would load this file."""
    parts = command if isinstance(command, (list, tuple)) else [command]
    names = {text(name) for name in (os.environ if env is None else env)}
    return [
        "run",
        [text(p) for p in parts],
        os.path.abspath(text(cwd or ".")),
        TRACE in names,
    ]


def entry(event: str, arguments: tuple) -> Entry | None:
    if event == "open":
        return opened(*arguments)
    if event in ("os.listdir", "os.scandir"):
        return listed(arguments[0])
    if event == "subprocess.Popen":
        return started(*arguments[1:])
    if event == "os.exec":
        # How a tool runs itself again under uv with its parsers.
        return started(arguments[1], None, arguments[2])
    if event in ("os.system", "os.posix_spawn"):
        return ["untraced", event]
    return None


def record(path: str) -> None:
    handle = os.open(path, os.O_WRONLY | os.O_APPEND | os.O_CREAT | os.O_CLOEXEC)
    seen: set[str] = set()

    def audit(event: str, arguments: tuple) -> None:
        if (found := entry(event, arguments)) is None:
            return
        line = json.dumps(found) + "\n"
        if line not in seen:
            seen.add(line)
            os.write(handle, line.encode())

    sys.addaudithook(audit)


if TRACE in os.environ:
    record(os.environ[TRACE])
