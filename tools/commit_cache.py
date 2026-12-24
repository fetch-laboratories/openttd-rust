"""Results computed from one commit's tree, kept for every worktree of the clone (#1371).

`result` returns what `compute` read from a commit, from `.local/commit-results`
when an earlier call stored it. An entry's name covers the commit, the calling
scripts with the project modules they import, the parsers' and Python's versions
and the Git settings that a tree or diff is read with. Its digest covers that
name and the whole value, so a damaged, partial or misnamed entry is computed
again. A cache that cannot be read, locked or written costs time, never a result.
"""

import ast
import contextlib
import hashlib
import json
import os
import subprocess
import sys
from collections.abc import Callable, Iterable
from functools import cache
from importlib import metadata
from pathlib import Path
from typing import Any, TypeVar

import vcs

TOOLS = Path(__file__).resolve().parent
Check = Callable[[object], dict[str, Any] | None]
Result = TypeVar("Result")  # Made of lists, dicts with string keys and scalars.
FOLDER: Path | None = None


def enable() -> None:
    """Keep results from this call until exit; without it nothing is stored."""
    global FOLDER
    common = vcs.git("rev-parse", "--path-format=absolute", "--git-common-dir")
    FOLDER = Path(common.strip()).parent / ".local/commit-results"


def imported(path: Path, inside: bool) -> Iterable[Path]:
    """The files under tools/ that a module imports, `inside` functions too."""
    tree = ast.parse(path.read_text())
    for node in ast.walk(tree) if inside else tree.body:
        folder = TOOLS
        if isinstance(node, ast.Import):
            names = [alias.name for alias in node.names]
        elif isinstance(node, ast.ImportFrom):
            if node.level:
                folder = path.parents[node.level - 1]
            prefix = f"{node.module}." if node.module else ""
            names = [prefix + alias.name for alias in node.names]
        else:
            continue
        for name in names:
            module = folder.joinpath(*name.split("."))
            for part in (module, *module.parents):
                if part == TOOLS:
                    break
                files = part.with_suffix(".py"), part / "__init__.py"
                yield from filter(Path.is_file, files)


def sources(scripts: Iterable[str]) -> list[Path]:
    """The scripts under tools/ and every project module that loading them or running
    their own functions imports. A module that they call into and that imports more
    inside the called function must be named as a script too."""
    named = {TOOLS / name for name in scripts}
    found: set[Path] = set()
    waiting = list(named)
    while waiting:
        path = waiting.pop()
        if path not in found:
            found.add(path)
            waiting += imported(path, inside=path in named)
    return sorted(found)


def git_inputs(root: Path) -> list[bytes]:
    """What Git reads a tree or a diff with besides its objects (#1213)."""
    settings = subprocess.run(
        ["git", "config", "--get-regexp", r"^(diff\.|core\.(autocrlf|eol)$)"],
        cwd=root,
        capture_output=True,
        check=False,
    ).stdout
    common = Path(root, vcs.git("rev-parse", "--git-common-dir", cwd=root).strip())
    attributes = common / "info/attributes"
    return [
        vcs.git("--version", cwd=root).encode(),
        settings,
        attributes.read_bytes() if attributes.is_file() else b"",
    ]


@cache
def tool_key(scripts: tuple[str, ...], parsers: tuple[str, ...]) -> str:
    """Read once in a run: a script edited while it runs changes no later key."""
    parts = [sys.version.encode(), *git_inputs(vcs.ROOT)]
    parts += [f"{name}=={metadata.version(name)}".encode() for name in parsers]
    for path in sources(scripts):
        parts += [str(path.relative_to(TOOLS)).encode(), path.read_bytes()]
    return hashlib.sha256(
        b"".join(hashlib.sha256(part).digest() for part in parts)
    ).hexdigest()


def read(path: Path, check: Check) -> dict[str, Any] | None:
    try:
        return check(json.loads(path.read_text()))
    except (OSError, ValueError):
        return None


def stored(
    path: Path, compute: Callable[[], dict[str, Any]], check: Check, label: str
) -> dict[str, Any]:
    """The value at path, or one computed under the path's lock and stored there.
    The system frees the lock of a process that dies."""

    def held() -> dict[str, Any] | None:
        if (value := read(path, check)) is not None:
            print(f"{label}: result from the cache, {path}", file=sys.stderr)
            with contextlib.suppress(OSError):
                os.utime(path)  # housekeeping.py removes the longest unused.
        return value

    if (value := held()) is not None:
        return value
    with contextlib.ExitStack() as stack:
        try:
            import fcntl  # Unix only: elsewhere the cache works unlocked

            path.parent.mkdir(parents=True, exist_ok=True)
            lock = stack.enter_context(path.with_suffix(".lock").open("a+b"))
            fcntl.flock(lock, fcntl.LOCK_EX)
        except (OSError, ImportError):
            pass
        if (value := held()) is not None:
            return value
        value = json.loads(json.dumps(compute()))
        temporary = path.with_name(f"{path.name}.{os.getpid()}")
        try:
            temporary.write_text(json.dumps(value))
            os.replace(temporary, path)
        except OSError:
            with contextlib.suppress(OSError):
                temporary.unlink()
        return value


def resolved(revision: str) -> str:
    """The commit a name such as HEAD means now, for a run that stores results."""
    if FOLDER is None:
        return revision
    return vcs.git("rev-parse", "--verify", f"{revision}^{{commit}}").strip()


def result(
    revision: str,
    scripts: tuple[str, ...],
    parsers: tuple[str, ...],
    compute: Callable[[str], Result],
    *inputs: str,
) -> Result:
    """compute(commit) for the commit that revision names, as JSON gives it back.
    Inputs name the result and whatever else it is computed from."""
    if FOLDER is None:
        return json.loads(json.dumps(compute(revision)))
    commit = resolved(revision)
    parts = json.dumps([commit, tool_key(scripts, parsers), *inputs])
    name = hashlib.sha256(parts.encode()).hexdigest()

    def digest(text: object) -> str:
        return hashlib.sha256(f"{name}\0{text}".encode()).hexdigest()

    def sealed() -> dict[str, Any]:
        text = json.dumps(compute(commit))
        return {"digest": digest(text), "result": text}

    def whole(value: object) -> dict[str, Any] | None:
        intact = isinstance(value, dict) and value.get("digest") == digest(
            value.get("result")
        )
        return value if intact else None

    label = f"{Path(scripts[0]).stem} {commit[:12]}"
    entry = stored(FOLDER / f"{name}.json", sealed, whole, label)
    return json.loads(entry["result"])
