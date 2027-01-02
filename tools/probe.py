"""Shared driver for pinned-reference comparisons and gap probes.

A comparison builds one fixture two ways: against the unchanged pinned
sources, and against the candidate with WITH_RUST and the build-rust archive.
It then requires identical output.
"""

import difflib
import functools
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import threading
from collections import Counter
from collections.abc import Callable, Mapping, Sequence
from pathlib import Path
from typing import NamedTuple

import migration

ROOT = migration.ROOT
BUILD = ROOT / "build-rust"
REFERENCE = migration.REFERENCE.resolve()
LABELS = (("reference", REFERENCE), ("candidate", ROOT))
ENV = migration.environment()
# A command argument; compile and execute stringify each one.
Argument = str | Path
Labels = Sequence[tuple[str, Path]]
# Preflight's compile check (#923) sets this: compile each fixture for syntax only,
# against freshly generated ABI headers, and link or run nothing.
GENERATED = os.environ.get("PROBE_COMPILE_ONLY", "")
# Every comparison guards each run, and each check of a run's output, with RUN.
RUN = not GENERATED
COMPILE_FAILED = 3
COMPILER = re.compile(r"(c\+\+|[gc]\+\+|clang\+\+|gcc|cc|clang)(-[0-9.]+)?$")
# The options that name an include folder, and the variables that do.
INCLUDE_FLAGS = ("-I", "-iquote", "-isystem", "-idirafter")
INCLUDE_VARIABLES = ("CPATH", "C_INCLUDE_PATH", "CPLUS_INCLUDE_PATH")
# Where GCC and Clang look without being told, on the Linux hosts that run the check.
SYSTEM_INCLUDES = (
    Path("/usr/include"),
    Path("/usr/local/include"),
    Path("/usr/lib/gcc"),
    *sorted(Path("/usr/lib").glob("llvm-*/lib/clang")),
)
HAS_INCLUDE = re.compile(r"""\b__has_include\s*\(\s*["<]([^">]+)""")
INCLUDE_SOURCE = re.compile(
    r"""^\s*#\s*include\s*["<]([^">]+\.(?:c|cc|cpp|cxx|mm))[">]""", re.M
)
HEADER_EXTENSIONS = (".h", ".hh", ".hpp", ".hxx", ".inc", ".def")
INCLUDED = re.compile(r"\.(c|cc|cpp|cxx|mm|h|hh|hpp|hxx|inc|def)$")


def compile_only(
    command: Sequence[Argument], generated: str = GENERATED
) -> list[str] | None:
    """The compile without its output, link inputs or the build's generated ABI.

    None for a command that compiles no C or C++ source: a link alone, or a
    generator a comparison runs, which compile-only mode does not run.
    """
    argv = list(map(str, command))
    if not argv or not COMPILER.search(Path(argv[0]).name):
        return None
    if not any(a.endswith((".c", ".cc", ".cpp", ".cxx", ".mm")) for a in argv[1:]):
        return None
    built = BUILD / "generated-abi"
    stale = {str(built), str(built.resolve())}
    checked: list[str] = []
    arguments = iter(argv)
    for argument in arguments:
        if argument == "-o":
            next(arguments, None)
        elif not argument.startswith(("-l", "-L", "-Wl,")) and not argument.endswith(
            (".a", ".so", ".o")
        ):
            for path in stale:
                argument = argument.replace(path, generated)
            checked.append(argument)
    return [*checked, "-fsyntax-only"]


def include_folders(
    argv: Sequence[str], env: Mapping[str, str], cwd: Path
) -> tuple[set[Path], set[Path]]:
    """Every folder a compile can include from, inside and outside the worktree.

    Inside: each include option's, each include variable's, its sources' own,
    and the whole src/ and tools/ trees, whose files reach both through `../` in
    a header the compile reads. Outside: the system's, the pinned reference's
    src/ when the command names a folder of it, and every other named folder."""
    named = [
        entry
        for variable in INCLUDE_VARIABLES
        if variable in env
        for entry in env[variable].split(os.pathsep)
    ]
    for index, argument in enumerate(argv):
        if argument in INCLUDE_FLAGS:
            named += argv[index + 1 : index + 2]
        elif flag := next((f for f in INCLUDE_FLAGS if argument.startswith(f)), ""):
            named.append(argument.removeprefix(flag))
        elif argument.endswith(SOURCE_SUFFIXES):
            named.append(str(Path(argument).parent))
    root = ROOT.resolve()
    inside, outside = {root / "src", root / "tools"}, set(SYSTEM_INCLUDES)
    for name in named:
        folder = (cwd / name).resolve()
        if folder.is_relative_to(REFERENCE):
            outside.add(REFERENCE / "src")
        elif not folder.is_relative_to(root):
            outside.add(folder)
        elif folder.relative_to(root).parts[:1] not in (("src",), ("tools",)):
            inside.add(folder)
    return inside, outside


class Listing(NamedTuple):
    """A folder's headers and sources, relative to the worktree, the name in each
    of their `__has_include`s, and the basenames of any `#include`d C/C++ sources."""

    paths: list[str]
    asked: set[str]
    included_sources: set[str] = set()


def listed(folder: Path) -> Listing:
    """What one folder of the worktree holds, read once for many compiles."""
    root = ROOT.resolve()
    listing = Listing([], set(), set())
    for parent, _folders, names in os.walk(folder):
        for name in filter(INCLUDED.search, names):
            path = os.path.join(parent, name)
            listing.paths.append(os.path.relpath(path, root))
            with open(path, "rb") as file:
                text = file.read()
            has_inc = b"__has_include" in text
            has_cpp_inc = b"#include" in text and any(
                ext in text for ext in (b".c", b".mm")
            )
            if has_inc or has_cpp_inc:
                decoded = text.decode(errors="replace")
                if has_inc:
                    listing.asked.update(
                        os.path.basename(asked)
                        for asked in HAS_INCLUDE.findall(decoded)
                    )
                if has_cpp_inc:
                    listing.included_sources.update(
                        os.path.basename(inc) for inc in INCLUDE_SOURCE.findall(decoded)
                    )
    return listing


@functools.cache
def outside_names(folder: Path) -> frozenset[str]:
    """The name of each header and source under a folder no agent edits."""
    return frozenset(
        name
        for _parent, _folders, names in os.walk(folder)
        for name in names
        if INCLUDED.search(name)
    )


def shadowing(
    paths: set[str],
    asked: set[str],
    outside: set[Path],
    included_sources: set[str] | frozenset[str] = frozenset(),
) -> list[str]:
    """The paths whose coming or going can change a compile that never read them.

    An include finds a different file only where two files share its last
    component: two of these paths, or one of them and a header outside the
    worktree. `__has_include` also answers for a file that is not there
    (``asked``). Un-included `.c`/`.cpp` sources (retired by most port PRs) are
    omitted unless some file `#include`s or `__has_include`s their basename (#1798)."""
    counts = Counter(os.path.basename(path) for path in paths)
    foreign = [asked, *(outside_names(folder) for folder in outside)]
    return sorted(
        path
        for path in paths
        if (
            path.endswith(HEADER_EXTENSIONS)
            or os.path.basename(path) in included_sources
            or os.path.basename(path) in asked
        )
        and (
            counts[name := os.path.basename(path)] > 1
            or any(name in names for names in foreign)
        )
    )


# Options whose next argument, or whose own remainder, is a path, and options
# whose next argument is anything else; every other argument without a dash is
# a path too.
PATH_OPTIONS = (*INCLUDE_FLAGS, "-include", "-imacros", "-o", "-MF")
VALUE_OPTIONS = ("-x", "-MT", "-MQ", "-Xpreprocessor", "-Xassembler")


def compile_folder(argv: Sequence[str], cwd: Path) -> Path:
    """Where a compile runs: through ccache, from the worktree when it would run
    outside it and names every path absolutely, so nothing it reads moves;
    otherwise where it was.

    ccache's base_dir writes the worktree's paths relative to the folder a
    compile runs in; from outside the worktree each one names the worktree, so
    no other worktree's entry ever matched (#1572)."""
    # Only ccache's key needs the move: a compile without it stays where it is.
    if Path(argv[0]).name != "ccache" or cwd.resolve().is_relative_to(ROOT.resolve()):
        return cwd
    # The launcher and the compiler: PATH finds a bare name, the folder any other.
    programs = 2
    if any("/" in name and not os.path.isabs(name) for name in argv[:programs]):
        return cwd
    arguments = iter(argv[programs:])
    for argument in arguments:
        if argument in PATH_OPTIONS:
            path = next(arguments, "")
        elif argument in VALUE_OPTIONS:
            next(arguments, None)
            continue
        elif flag := next((f for f in PATH_OPTIONS if argument.startswith(f)), ""):
            path = argument.removeprefix(flag)
        elif argument.startswith("-"):
            continue
        else:
            path = argument
        if not os.path.isabs(path):
            return cwd
    return ROOT


def cached(
    command: Sequence[Argument],
    env: Mapping[str, str],
    cwd: Path | None = None,
    listings: dict[Path, Listing] | None = None,
) -> tuple[list[str], dict[str, str]]:
    """The command and environment that run a compile through ccache (#1350).

    Only preflight's compile check asks for it (PROBE_COMPILE_ONLY or
    ADAPTER_BUILD_CHECK in env). Elsewhere, for a link, and on a host without
    ccache, the command and environment come back as they are.

    ccache's direct mode checks the headers a compile read before, so it would
    miss a new header that shadows one of them. The direct key also covers
    every header and source the compile could include whose name another one
    shares (`shadowing`): adding or removing one preprocesses the compile again,
    which finds a shadowing header and else hits the entry, while a file with a
    name of its own leaves every direct key in place. A caller passes one
    `listings` for many compiles only when nothing writes to their folders in
    between.
    """
    argv, result = list(map(str, command)), dict(env)
    asked = env.get("PROBE_COMPILE_ONLY") or env.get("ADAPTER_BUILD_CHECK")
    launcher = shutil.which("ccache", path=env.get("PATH")) if asked else None
    compiles = {"-c", "-fsyntax-only"} & set(argv)
    if not launcher or not compiles or not COMPILER.search(Path(argv[0]).name):
        return argv, result
    cwd = Path(cwd or Path.cwd())
    listings = {} if listings is None else listings
    paths: set[str] = set()
    asked: set[str] = set()
    included_sources: set[str] = set()
    inside, outside = include_folders(argv, env, cwd)
    for folder in inside:
        if folder not in listings:
            listings[folder] = listed(folder)
        paths.update(listings[folder].paths)
        asked.update(listings[folder].asked)
        included_sources.update(listings[folder].included_sources)
    text = "\n".join(shadowing(paths, asked, outside, included_sources)).encode()
    result = migration.compiler_cache_environment(env, "check")
    # ccache hashes CPATH as it stands in the direct key, and it names a folder
    # of this worktree, so no other worktree's entry hit without preprocessing
    # (#1572). GCC searches CPATH's folders as -I folders after the command's
    # own, so the same folders named last on the command, each from `cwd` as
    # GCC would read it there, find the same files, and base_dir makes the
    # worktree's relative.
    if folders := result.pop("CPATH", None):
        argv += [f"-I{cwd / folder}" for folder in folders.split(os.pathsep)]
    # The other include variables stay, but each folder named from `cwd`, so a
    # compile that compile_folder moves still reads the same files.
    for variable in INCLUDE_VARIABLES[1:]:
        if folders := result.get(variable):
            result[variable] = os.pathsep.join(
                str(cwd / folder) for folder in folders.split(os.pathsep)
            )
    # The listing changes whenever a port adds or deletes a game source that
    # the reference also has, as 44 of 74 merges of 2026-12-24 to 26 did. In
    # CCACHE_EXTRAFILES, part of every key, it compiled each probe again on
    # each such change (#1572). ccache hashes OBJC_INCLUDE_PATH into the direct
    # key alone, and GCC and Clang read it for Objective-C alone: a changed
    # listing preprocesses, and a hit then costs that preprocessing.
    result["OBJC_INCLUDE_PATH"] = f"/probe-listing/{hashlib.sha256(text).hexdigest()}"
    # GCC reads fallthrough comments, which preprocessing would drop.
    result["CCACHE_COMMENTS"] = "1"
    if "CCACHE_STATSLOG" in env:
        result["CCACHE_STATSLOG"] = env["CCACHE_STATSLOG"]
    return [launcher, *argv], result


def output(name: str, directory: Argument | None = None) -> Path:
    """Check the pinned reference and return the comparison's scratch directory."""
    # Shallow CI checkouts lack the immutable oracle commit the reference needs.
    present = subprocess.run(
        ["git", "cat-file", "-e", migration.BASELINE["commit"] + "^{commit}"],
        cwd=ROOT,
        capture_output=True,
    )
    if present.returncode and not REFERENCE.exists():
        subprocess.run(
            ["git", "fetch", "--no-tags", "origin", migration.BASELINE["commit"]],
            cwd=ROOT,
            check=True,
        )
    migration.ensure_reference()
    out = Path(directory or migration.LOCAL / name).resolve()
    out.mkdir(parents=True, exist_ok=True)
    return out


def body(text: str, signature: str) -> str:
    """Signature through its matching brace; pinned bodies balance braces, even in comments."""
    start = text.index(signature)
    end = text.index("{", start) + 1
    depth = 1
    while depth:
        depth += (text[end] == "{") - (text[end] == "}")
        end += 1
    return text[start:end]


def compiler(build: Path = BUILD) -> str:
    return migration.cmake_cache(build)["CMAKE_CXX_COMPILER"]


def target_flags(build: Path = BUILD) -> list[str]:
    """The pointer-width flag CMake gives Rust-consuming C++."""
    configuration = migration.rust_configuration(build)
    return ["-DPOINTER_IS_64BIT"] if configuration["pointer_bytes"] == 8 else []


def rust(
    build: Path = BUILD, *, define: bool = True, test_support: bool = False
) -> list[str]:
    """WITH_RUST (unless define is false), the validated archive, or with test_support
    the one that has the fixtures' exports, and its libraries."""
    if GENERATED:
        return ["-DWITH_RUST"] * define
    configuration = migration.rust_configuration(build)
    find = migration.rust_test_archive if test_support else migration.rust_archive
    archive = str(find(build))
    return ["-DWITH_RUST"] * define + [archive, *configuration["native_libraries"]]


SOURCE_SUFFIXES = (".c", ".cc", ".cpp", ".cxx", ".mm")
_QUEUE_LOCK = threading.Lock()


def split_compile_only(argv: list[str]) -> list[list[str]]:
    """Split a multi-TU `-fsyntax-only` command into one command per source.

    `-x` changes the language for following inputs, so such commands stay whole.
    """
    if "-x" in argv or "-fsyntax-only" not in argv:
        return [argv]
    sources = [a for a in argv[1:] if a.endswith(SOURCE_SUFFIXES)]
    if len(sources) <= 1:
        return [argv]
    flags = [argv[0], *(a for a in argv[1:] if not a.endswith(SOURCE_SUFFIXES))]
    return [[*flags, source] for source in sources]


def _enqueue_compile(
    queue: str, argv: list[str], log: Argument, cwd: Path | None
) -> None:
    parts = split_compile_only(argv)
    lines = []
    for index, part in enumerate(parts):
        entry_log = str(log) if len(parts) == 1 else f"{log}.{index}"
        lines.append(
            json.dumps(
                {
                    "argv": part,
                    "log": entry_log,
                    "cwd": str(cwd) if cwd is not None else None,
                }
            )
            + "\n"
        )
    with _QUEUE_LOCK, Path(queue).open("a") as handle:
        handle.writelines(lines)


def compile(
    command: Sequence[Argument],
    log: Argument,
    env: Mapping[str, str] | None = None,
    *,
    cwd: Path | None = None,
) -> None:
    """Run a compile or link command, retaining its combined output in log.

    In a continued simulation run, a link from the live candidate tree first
    compares the tree's game with the one the run recorded."""
    from simulation import continuation

    argv = compile_only(command) if GENERATED else list(map(str, command))
    if argv is None:
        Path(log).write_text("compile-only: not a compile; not run\n")
        return
    queue = os.environ.get("PROBE_COMPILE_QUEUE") if GENERATED else None
    if queue:
        _enqueue_compile(queue, argv, log, cwd)
        return
    argv, env = cached(argv, env or ENV, cwd)
    with continuation.candidate_link(BUILD), Path(log).open("wb") as handle:
        code = subprocess.run(
            argv, cwd=cwd, env=env, stdout=handle, stderr=subprocess.STDOUT
        ).returncode
    if code and GENERATED:
        print(f"compile-only: failed; see {log}", file=sys.stderr)
        raise SystemExit(COMPILE_FAILED)
    if code:
        raise subprocess.CalledProcessError(code, argv)


def execute(
    argv: Sequence[Argument],
    log: Argument,
    *,
    input: bytes | None = None,
    env: Mapping[str, str] | None = None,
    stderr: str = "empty",
    cwd: Path | None = None,
) -> bytes:
    """Return stdout; stderr is "empty", "merged", "allowed" or "inherited"."""
    if not RUN:
        raise RuntimeError(f"compile-only mode runs nothing, not {argv[0]}")
    result = subprocess.run(
        list(map(str, argv)),
        input=input,
        cwd=cwd,
        env=env or ENV,
        stdout=subprocess.PIPE,
        stderr=(
            None
            if stderr == "inherited"
            else subprocess.STDOUT
            if stderr == "merged"
            else subprocess.PIPE
        ),
    )
    Path(log).with_suffix(".out").write_bytes(result.stdout)
    if result.stderr:
        Path(log).with_suffix(".err").write_bytes(result.stderr)
    if result.returncode or (stderr == "empty" and result.stderr):
        raise RuntimeError(f"{argv[0]} exited {result.returncode}; see {log}.*")
    return result.stdout


def same(expected: bytes, actual: bytes, name: str, out: Path) -> None:
    """Raise with a retained unified diff when two outputs differ."""
    if expected == actual:
        return
    diff = difflib.unified_diff(
        expected.decode(errors="replace").splitlines(True),
        actual.decode(errors="replace").splitlines(True),
        fromfile="reference",
        tofile=name,
    )
    (out / f"{name}.diff").write_text("".join(diff))
    raise RuntimeError(f"{name} differs from the reference; see {out / name}.diff")


def compare(
    out: Path,
    mode: str,
    command: Callable[[str, Path], Sequence[Argument]],
    *,
    labels: Labels = LABELS,
    input: bytes | None = None,
    stderr: str = "empty",
) -> bytes:
    """Build command(label, source) + [-o binary] for each label and compare runs."""
    outputs = {}
    for label, source in labels:
        binary = out / f"{label}-{mode}"
        argv = [*command(label, source), "-o", binary]
        compile(argv + (rust() if label == "candidate" else []), f"{binary}.log")
        if RUN:
            outputs[label] = execute([binary], binary, input=input, stderr=stderr)
            same(outputs[labels[0][0]], outputs[label], binary.name, out)
    return outputs.get(labels[0][0], b"")


def passed(name: str, **counts: int) -> None:
    """Recheck the reference and print the inventory run-comparisons reports."""
    if not RUN:
        print(f"{name}: every fixture compiled; nothing ran")
        return
    if not counts or 0 in counts.values():
        raise RuntimeError(f"{name} compared no cases: {counts}")
    migration.ensure_reference()
    summary = ", ".join(
        f"{value} {key.replace('_', ' ')}" for key, value in counts.items()
    )
    print(f"{name} passed: {summary}")
