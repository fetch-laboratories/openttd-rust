"""The reference's instruction counts, and what changed an identity (#1213).

A reference count is not exact: the same executable measured twice differs by
up to 0.1%, and once by 0.45%; the count cached at merges 131 to 155 was low
by 0.875% (#275). So each identity keeps its counts in the order measured, in
`instruction-counts/<key>.json`, and a count is served only once two of them
agree. `instruction-cache/<key>.json` keeps one bare integer, since every
checkout of the clone shares it and one at an older commit reads nothing else.

`instruction-counts/components/<scenario>.json` records each profile's
components by role, so a changed identity names the files, libraries and
packages that changed it.
"""

import contextlib
import json
import os
import subprocess
from collections.abc import Generator, Mapping, Sequence
from pathlib import Path
from typing import Any, TypedDict, cast

# Two counts agree within this share of the smaller. Provisional: above ten of
# the eleven repeated pairs the retained profiles hold, a factor of 3.5 below
# #275's outlier.
AGREEMENT = 0.0025
COUNTS = "instruction-counts"
NOT_RECORDED = "previous components not recorded"
ROLES = ("reference", "candidate")


class Components(TypedDict):
    """One role's identity, by part, as a profile measured it."""

    executable: list[str]  # path, digest
    inputs: dict[str, str]
    libraries: dict[str, str]  # by the path `ldd` gave
    settings: str | None
    machine: str | None
    tool: list[Any]
    scenario: Any


class HistoryRecord(TypedDict):
    """A profile whose identity differed from the one before it."""

    # Each role's own full identity, executable included.
    digests: dict[str, str]
    # The candidate's compatible identity, which anchors name.
    anchor: str
    components: dict[str, Components]


def write_json(path: Path, value: object) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_name(f"{path.name}.{os.getpid()}.tmp")
    temporary.write_text(json.dumps(value, indent=1) + "\n")
    temporary.replace(path)


@contextlib.contextmanager
def locked(path: Path) -> Generator[None]:
    import fcntl  # Unix only: Windows imports this module and never profiles

    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("a+b") as handle:
        fcntl.flock(handle, fcntl.LOCK_EX)
        yield


def agreed(counts: Sequence[int]) -> tuple[int, int] | None:
    """The first pair, in the order measured, that agrees."""
    for later in range(1, len(counts)):
        for earlier in range(later):
            a, b = counts[earlier], counts[later]
            if abs(a - b) <= AGREEMENT * min(a, b):
                return a, b
    return None


def read_counts(entry: Path, cache: Path) -> list[int]:
    """The identity's counts; with no entry, the cached integer is the first."""
    if entry.exists():
        counts = json.loads(entry.read_text())
        if not isinstance(counts, list) or not all(
            type(c) is int and c > 0 for c in counts
        ):
            raise ValueError(f"invalid reference counts in {entry}")
        return counts
    if not cache.exists():
        return []
    cached = json.loads(cache.read_text())
    if type(cached) is not int or cached <= 0:
        raise ValueError("invalid cached reference Ir")
    return [cached]


def served(entry: Path, cache: Path) -> int | None:
    """The earlier count of the first pair that agrees, or None: profile."""
    pair = agreed(read_counts(entry, cache))
    return pair[0] if pair else None


def confirm(
    entry: Path, cache: Path, cached: int | None, measured: int
) -> dict[str, Any]:
    """The reference's count for this profile, and its record fields. A new
    count is appended under the entry's lock, read again inside it."""
    if cached is not None:
        with locked(entry.with_name(entry.name + ".lock")):
            counts = read_counts(entry, cache)
            # A publication cut between the entry and the integer is repaired,
            # so a checkout at an older commit reads the agreed count too.
            if not cache.exists() or json.loads(cache.read_text()) != cached:
                write_json(cache, cached)
        return dict(
            Ir=cached,
            reference_measurements=len(counts),
            agreed=list(agreed(counts) or ()),
        )
    with locked(entry.with_name(entry.name + ".lock")):
        counts = [*read_counts(entry, cache), measured]
        write_json(entry, counts)
        pair = agreed(counts)
        if pair is not None:
            write_json(cache, pair[0])
        elif not cache.exists():
            write_json(cache, measured)
    if pair is not None:
        return dict(Ir=pair[0], reference_measurements=len(counts), agreed=list(pair))
    if len(counts) == 1:
        return dict(Ir=measured, reference_measurements=1)
    raise ValueError(
        f"reference counts {counts} differ by more than {AGREEMENT:.2%}: no speed "
        "evidence; the next profile measures the reference again"
    )


def components(details: Mapping[str, Any]) -> Components:
    """One role's components, from the identity's diagnostic details."""
    inputs = details.get("inputs", {})
    raw = Components(
        executable=list(details.get("executable", ("", ""))),
        inputs={k: v for k, v in inputs.items() if k != "libraries"},
        libraries=dict(details.get("library_digests", {})),
        settings=details.get("configuration"),
        machine=details.get("machine"),
        tool=list(details.get("tool", ())),
        scenario=details.get("scenario"),
    )
    return cast(Components, json.loads(json.dumps(raw)))


def package(path: str) -> str:
    """PATH as `ldd` printed it, with the package and version that own its
    real path, or the path alone where none does."""
    real = os.path.realpath(path)
    try:
        owner = subprocess.run(
            ["dpkg-query", "-S", real], capture_output=True, text=True, check=False
        )
        # `dpkg-query -S` prints `libc6:amd64: /path`: the name keeps its arch.
        first = owner.stdout.splitlines()[0] if owner.stdout else ""
        name = first.rsplit(": ", 1)[0] if owner.returncode == 0 else ""
        if not name or ", " in name:
            return path
        version = subprocess.run(
            ["dpkg-query", "-W", "-f", "${Version}", name],
            capture_output=True,
            text=True,
            check=False,
        )
    except OSError:
        return path
    if version.returncode or not version.stdout:
        return path
    return f"{path} ({name} {version.stdout})"


def changes(old: Components, new: Components) -> list[str]:
    """What differs between two components of one role."""
    found = []
    if old["executable"][1] != new["executable"][1]:
        found.append(f"executable {new['executable'][0]}")
    for kind, label in (("inputs", "input"), ("libraries", "library")):
        before, after = old[kind], new[kind]
        for path in sorted(before.keys() | after.keys()):
            if before.get(path) != after.get(path):
                found.append(
                    f"{label} {package(path) if kind == 'libraries' else path}"
                )
    found += [
        key
        for key, before, after in (
            ("settings", old["settings"], new["settings"]),
            ("machine", old["machine"], new["machine"]),
            ("tool", old["tool"], new["tool"]),
            ("scenario", old["scenario"], new["scenario"]),
        )
        if before != after
    ]
    return found


def history_path(common_local: Path, scenario: str) -> Path:
    return common_local / COUNTS / "components" / f"{scenario}.json"


def read_history(path: Path) -> list[HistoryRecord]:
    try:
        history = json.loads(path.read_text())
    except (OSError, ValueError):
        return []
    return history if isinstance(history, list) else []


def record(
    path: Path,
    digests: Mapping[str, str],
    anchor: str,
    current: Mapping[str, Components],
) -> dict[str, Any]:
    """Append this profile's components when a role's own identity differs
    from the newest record's; return each changed role's differences."""
    with locked(path.with_name(path.name + ".lock")):
        history = read_history(path)
        newest = history[-1] if history else None
        changed: dict[str, Any] = {}
        for role in ROLES:
            if newest is None:
                changed[role] = NOT_RECORDED
            elif newest["digests"][role] != digests[role]:
                changed[role] = changes(newest["components"][role], current[role])
        if newest is None or newest["digests"] != dict(digests):
            history.append(
                HistoryRecord(
                    digests=dict(digests), anchor=anchor, components=dict(current)
                )
            )
            write_json(path, history)
    return changed


def anchor_lines(
    path: Path, anchor: str | None, details: Mapping[str, Mapping[str, Any]]
) -> list[str]:
    """`speed prepare`'s lines for an anchor mismatch, by role, from each
    role's current identity details."""
    current = {role: components(fields) for role, fields in details.items()}
    history = read_history(path)
    match = next((r for r in reversed(history) if r.get("anchor") == anchor), None)
    if match is not None:
        label = "Changed since the anchor's profile"
    elif history:
        match = history[-1]
        label = (
            "The anchor's components are not recorded. Changed since the last profile"
        )
    else:
        return ["  No profile's components are recorded; mismatch cause is unknown."]
    lines = [f"  {label}:"]
    for role in ROLES:
        lines += [
            f"    {role}: {line}"
            for line in changes(match["components"][role], current[role])
        ]
    return lines if len(lines) > 1 else [*lines, "    nothing recorded differs"]
