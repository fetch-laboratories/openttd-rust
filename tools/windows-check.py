#!/usr/bin/env python3
"""Type-check the Rust workspace for Windows, on a host that has no Windows (#1411).

    python3 tools/windows-check.py [--base origin/rust-migration]

Without this only CI compiles Windows code, and first in the merge group. `cargo check`
needs the target's `rust-std` and neither a linker nor C++. The first run adds that
target to the project's Rust toolchain, which every worktree shares.

With --base, as preflight runs it, it checks only when the change since the base
touches a line under a `cfg` of the platform: an item, statement or field whose
attribute names `windows`, `unix` or a `target_os`, `target_family` or `target_env`,
the attribute itself, or a file of a module so marked. `cfg!(windows)` does not count,
because both of its branches compile everywhere. A `cfg` inside a macro's body or call
is not seen.
"""

import argparse
import importlib.util
import re
import subprocess
import sys
import time
import tomllib
from collections.abc import Iterator
from pathlib import Path, PurePosixPath

import stacked_base
import vcs
from validation_execution import file_lock

import migration

spec = importlib.util.spec_from_file_location(
    "inventory", Path(__file__).with_name("code-standards-inventory.py")
)
assert spec and spec.loader
inventory = importlib.util.module_from_spec(spec)
sys.modules["inventory"] = inventory
spec.loader.exec_module(inventory)

ROOT = migration.ROOT
TARGET = "x86_64-pc-windows-msvc"
COMMAND = (
    *("cargo", "check", "--workspace", "--tests", "--locked", "--target", TARGET),
    *("--features", "openttd-kernels/native-test-support"),
)
WORDS = "windows|unix|target_os|target_family|target_env"
PLATFORM = re.compile(rf"\bcfg(?:_attr)?\s*\(.*\b(?:{WORDS})\b", re.S)
HUNK = re.compile(r"^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@", re.M)
Lines = range
HOLDERS = ("match_arm", "field_initializer", "shorthand_field_initializer")


def marked(source: str) -> Iterator[tuple[Lines, str | None]]:
    """The lines of each item a platform `cfg` marks, with its attributes, and the
    name of a module whose body is in another file."""
    data = source.encode()
    root = inventory.PARSERS["rust"].parse(data).root_node
    for node in inventory.walk(root):
        if not node.type.endswith("attribute_item"):
            continue
        if not PLATFORM.search(inventory.text(node, data)):
            continue
        # An inner attribute marks what holds it, an outer one the next item.
        # A match arm and a field initialiser hold their own attributes.
        item = node.parent
        if node.type == "attribute_item" and item.type not in HOLDERS:
            item = node.next_named_sibling
            while item and item.type in (*inventory.COMMENTS, "attribute_item"):
                item = item.next_named_sibling
        if item is None:
            continue
        first = min(node.start_point[0], item.start_point[0])
        elsewhere = item.type == "mod_item" and not item.child_by_field_name("body")
        name = item.child_by_field_name("name") if elsewhere else None
        yield (
            range(first + 1, item.end_point[0] + 2),
            inventory.text(name, data) if name else None,
        )


def module_file(path: str, name: str) -> PurePosixPath:
    """The path, without `.rs`, of module `name` that the file at `path` declares."""
    file = PurePosixPath(path)
    own = file.stem in ("mod", "lib", "main")
    return (file.parent if own else file.with_suffix("")) / name


def changed_lines(diff: str, new: bool) -> list[Lines]:
    """The lines each hunk of a `-U0` diff has on its new or old side."""
    found = []
    for match in HUNK.finditer(diff):
        start, count = match[3 if new else 1], match[4 if new else 2]
        found.append(range(int(start), int(start) + int(count or 1)))
    return found


def touched(base: str, head: str) -> str | None:
    """A file whose platform code differs between the commits, or None. Both sides
    count: a line that leaves a `cfg(unix)` is new on Windows."""
    paths = vcs.git(
        *("diff", "--name-only", "--no-renames", base, head, "--", "rust/*.rs"),
        cwd=ROOT,
    ).splitlines()
    for revision, new in ((head, True), (base, False)):
        listed = subprocess.run(
            ["git", "grep", "-lE", WORDS, revision, "--", "rust/*.rs"],
            cwd=ROOT,
            capture_output=True,
            text=True,
            check=False,
        ).stdout.splitlines()
        for path in (line.split(":", 1)[1] for line in listed):
            source = vcs.git("show", f"{revision}:{path}", cwd=ROOT)
            if not PLATFORM.search(source):
                continue
            changed = []
            if path in paths:
                diff = ("diff", "-U0", "--no-renames", base, head, "--", path)
                changed = changed_lines(vcs.git(*diff, cwd=ROOT), new)
            for lines, module in marked(source):
                if any(line in lines for hunk in changed for line in hunk):
                    return path
                if module is None:
                    continue
                file = module_file(path, module)
                for other in map(PurePosixPath, paths):
                    if other.with_suffix("") == file or file in other.parents:
                        return str(other)
    return None


def add_target(env: dict[str, str]) -> None:
    """Add the target to the pinned toolchain unless it has it."""
    channel = tomllib.loads((ROOT / "rust-toolchain.toml").read_text())
    version = channel["toolchain"]["channel"]
    sysroot = subprocess.check_output(
        ["rustc", "--print", "sysroot"], cwd=ROOT, env=env, text=True
    ).strip()
    library = Path(sysroot) / "lib/rustlib" / TARGET / "lib"
    if library.is_dir():
        return
    with file_lock(migration.COMMON_LOCAL / "rust-target.lock", label="Rust target"):
        if not library.is_dir():
            print(f"Adding {TARGET} to Rust {version} in {sysroot}", flush=True)
            add = ["rustup", "target", "add", TARGET, "--toolchain", version]
            subprocess.run(add, cwd=ROOT, env=env, check=True)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", help="check only if the change since it needs it")
    args = parser.parse_args()
    if args.base:
        base = stacked_base.gate_base(args.base)
        path = touched(base, "HEAD")
        if path is None:
            print("Windows type check: no line under a platform cfg changed")
            return 0
        print(f"Windows type check: platform code changed, first in {path}", flush=True)
    # CI's Windows Clippy refuses warnings.
    env = migration.driver_environment() | {"CARGO_BUILD_WARNINGS": "deny"}
    add_target(env)
    started = time.monotonic()
    code = subprocess.run(COMMAND, cwd=ROOT, env=env, check=False).returncode
    print(f"Windows type check: exit {code} after {time.monotonic() - started:.0f}s")
    return code


if __name__ == "__main__":
    sys.exit(main())
