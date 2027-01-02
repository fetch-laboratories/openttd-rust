#!/usr/bin/env python3
"""Build the pinned original and migration fork, retaining validation evidence."""

import argparse
import hashlib
import json
import os
import platform
import re
import shlex
import shutil
import statistics
import subprocess
import sys
import time
from collections.abc import Callable, Generator, Mapping, Sequence
from contextlib import contextmanager
from contextvars import ContextVar
from dataclasses import dataclass
from datetime import datetime, timedelta, timezone
from functools import partial
from pathlib import Path, PurePosixPath
from typing import Any, Protocol

import reference_build
import vcs
from simulation.configuration import Configuration, configure
from validation_execution import (
    LANE,
    SLOT_VARIABLE,
    Request,
    Slot,
    file_lock,
    holders,
    run_logged,
    waiters,
    waits_since,
    workers,
)
from validation_execution import build_slot as slot_lock

ROOT = Path(__file__).resolve().parents[1]
LOCAL = ROOT / ".local"


def _common_root() -> Path:
    """The main checkout; linked worktrees share its reference and caches."""
    try:
        common = subprocess.check_output(
            ["git", "rev-parse", "--path-format=absolute", "--git-common-dir"],
            cwd=ROOT,
            text=True,
            stderr=subprocess.DEVNULL,
        ).strip()
    except (OSError, subprocess.CalledProcessError):
        return ROOT
    return Path(common).parent


COMMON_ROOT = _common_root()
COMMON_LOCAL = COMMON_ROOT / ".local"
# One pinned reference checkout and build per clone, shared by every worktree.
REFERENCE = COMMON_LOCAL / "reference/openttd"
# The ASan and UBSan flavours (#505) build in their own trees. --sanitize exports
# SANITIZE_VARIABLE, so simulate, its adapters and its scenario modules see them too.
SANITIZE_VARIABLE = "OPENTTD_SANITIZE"
SANITIZE = os.environ.get(SANITIZE_VARIABLE) == "1"
TSAN_VARIABLE = "OPENTTD_TSAN"
# personality(2) flag that `setarch -R` sets.
ADDR_NO_RANDOMIZE = 0x0040000
TSAN = os.environ.get(TSAN_VARIABLE) == "1"
SANITIZED = "-sanitized" if SANITIZE else "-tsan" if TSAN else ""
REFERENCE_BUILD = COMMON_LOCAL / f"build-reference{SANITIZED}"
CANDIDATE_BUILD = ROOT / f"build-rust{SANITIZED}"
# The same with or without --sanitize, for sanitized-tests.
SANITIZED_CANDIDATE = ROOT / "build-rust-sanitized"
# Cargo output shared by driver runs and `env` shells, whatever the sanitizer.
CARGO_TARGET_DIR = ROOT / "build-rust/cargo"
# The lints whose debt tools/lint-ratchet.py counts (docs/porting.md). The gate's
# Clippy run force-warns them and the ratchet repeats that exact command, so
# Cargo replays the gate's result instead of checking the crate a second time.
# Function length, nesting and cognitive complexity are not collected: a
# faithful port keeps the original's function structure. disallowed_macros and
# unwrap_used count production sites from the non-test build only.
CLIPPY_DEBT_LINTS = (
    "too_many_arguments",
    "missing_safety_doc",
    "disallowed_macros",
    "unwrap_used",
    "missing_debug_implementations",
    "allow_attributes_without_reason",
    "undocumented_unsafe_blocks",
    "allow_attributes",
)
# Rustc lints in CLIPPY_DEBT_LINTS that take no `clippy::` prefix.
RUSTC_DEBT_LINTS = frozenset({"missing_debug_implementations"})
CLIPPY_CONFIGURATION = "migration/lints"
# Stable rustc accepts -Z flags only under RUSTC_BOOTSTRAP; the precompiled std
# stays uninstrumented. -Zub-checks turns on std's unsafe precondition checks in
# the candidate (#891); -Cdebug-assertions would also enable debug_assert! and
# stop the sanitized candidate being the production body.
SANITIZER_FLAGS = "-fsanitize=address,undefined -fno-omit-frame-pointer"
TSAN_FLAGS = "-fsanitize=thread -fno-omit-frame-pointer"
# --cfg openttd_sanitized makes the caching pool free its items (pool.rs, #1533).
RUST_SANITIZER_FLAGS = (
    "-Zsanitizer=address -Zub-checks=yes -Cforce-frame-pointers=yes"
    " --cfg openttd_sanitized"
)
BASELINE = json.loads((ROOT / "migration/baseline.json").read_text())
SCENARIO_COVERAGE_PREFIX: ContextVar[str | None] = ContextVar(
    "scenario_coverage_prefix", default=None
)

configure(
    Configuration(COMMON_LOCAL, REFERENCE, REFERENCE_BUILD, CANDIDATE_BUILD, SANITIZE)
)


def bootstrapped(name: str) -> Path:
    """Bootstrapped toolchains/dependencies live in the main checkout; worktrees
    use them directly instead of needing per-worktree symlinks."""
    return LOCAL / name if (LOCAL / name).exists() else COMMON_LOCAL / name


def deps_libraries() -> Path:
    return bootstrapped("deps") / "usr/lib/x86_64-linux-gnu"


# The features of the sound and music drivers that Rust builds for this host alone: no other target that
# the checks compile has their libraries' drivers. And OpenGL's back-end, whose modules every
# other target compiles for their tests, without the feature.
HOST_FEATURES = (
    ",openttd-kernels/sdl2,openttd-kernels/allegro,openttd-kernels/fluidsynth"
    ",openttd-kernels/opengl"
)


def clippy_command(*options: str, targets: str = "--all-targets") -> list[str]:
    """The one Clippy command of the gate and the debt ratchet. A force-warned
    lint stays a warning under `-D warnings`, so its debt never fails the gate.
    With `targets="--lib"` Cargo replays only the gate's non-test library unit."""
    return [
        "cargo",
        "clippy",
        "--workspace",
        targets,
        "--locked",
        # Native-test callers (#807, #891) and the calls of the system's libraries compile
        # only with these features. Clippy links nothing, so it needs no library.
        "--features",
        "openttd-kernels/native-test-support,openttd-kernels/breakpad,"
        "openttd-kernels/icu-i18n,"
        "openttd-gui/freetype,openttd-kernels/fontconfig,openttd-kernels/harfbuzz,"
        "openttd-kernels/opusfile,openttd-kernels/curl,"
        "openttd-kernels/liblzma,openttd-kernels/lzo,openttd-kernels/zlib"
        + ("" if "--target" in options else HOST_FEATURES),
        *options,
        "--",
        "-D",
        "warnings",
        *(
            part
            for lint in CLIPPY_DEBT_LINTS
            for part in (
                "--force-warn",
                lint if lint in RUSTC_DEBT_LINTS else "clippy::" + lint,
            )
        ),
    ]


# A rendered diagnostic or Cargo status line starts at column 0 with its level;
# the lines that follow belong to it. Cargo puts no blank line between one
# target's warning summary and the next target's first diagnostic.
DIAGNOSTIC = re.compile(r"(warning|error)(\[[\w:]+\])?: ")


def failure_output(name: str, text: str) -> str:
    """The end of a failed command's output. Clippy's force-warned debt never
    fails the gate, so each warning is dropped, up to the next diagnostic."""
    if name == "rust-clippy":
        kept, warning = [], False
        for line in text.splitlines(keepends=True):
            if start := DIAGNOSTIC.match(line):
                warning = start[1] == "warning"
            if not warning:
                kept.append(line)
        text = "".join(kept)
    return text[-16000:]


def environment() -> dict[str, str]:
    env = os.environ.copy()

    def prepend(name: str, value: str | Path) -> None:
        env[name] = str(value) + (os.pathsep + env[name] if env.get(name) else "")

    if (bootstrapped("cargo") / "bin").exists():
        env["CARGO_HOME"] = str(bootstrapped("cargo"))
        env["RUSTUP_HOME"] = str(bootstrapped("rustup"))
        prepend("PATH", bootstrapped("cargo") / "bin")
    deps = bootstrapped("deps")
    if deps.exists():
        prepend("PATH", deps / "usr/bin")
        prepend("LD_LIBRARY_PATH", deps_libraries())
        prepend("CMAKE_PREFIX_PATH", deps / "usr")
        prepend("CMAKE_INCLUDE_PATH", deps / "usr/include")
        prepend("CPATH", deps / "usr/include")
        prepend("PKG_CONFIG_PATH", deps / "usr/lib/x86_64-linux-gnu/pkgconfig")
        env["PKG_CONFIG_SYSROOT_DIR"] = str(deps)
    # Fork headers also reach generated records in probes using reference flags.
    prepend("CPATH", CANDIDATE_BUILD / "generated-abi")
    env["CLIPPY_CONF_DIR"] = str(ROOT / CLIPPY_CONFIGURATION)
    if (prefix := SCENARIO_COVERAGE_PREFIX.get()) is not None:
        env["OPENTTD_COVERAGE_PREFIX"] = prefix
    return env


def driver_environment() -> dict[str, str]:
    """environment() plus the driver's Cargo target directory and compiler cache,
    so hand-run Cargo and Ninja reuse its output. `env` exports it and `exec` runs
    under it."""
    env = environment()
    env["CARGO_TARGET_DIR"] = str(CARGO_TARGET_DIR)
    cache = compiler_cache_environment(env, "candidate")
    env |= {key: cache[key] for key in cache if key.startswith("CCACHE_")}
    return env


def shell_exports() -> str:
    """Shell exports for each variable driver_environment() sets or changes."""
    env = driver_environment()
    return "".join(
        f"export {name}={shlex.quote(value)}\n"
        for name, value in sorted(env.items())
        if os.environ.get(name) != value
    )


def deps_build_options() -> list[str]:
    """Let bare host binaries and CTest load the bootstrapped libraries.

    DT_RPATH rather than DT_RUNPATH, because only DT_RPATH also serves the
    libraries' own dependencies (libicuuc.so needs libicudata.so)."""
    if not bootstrapped("deps").exists():
        return []
    return [
        f"-DCMAKE_BUILD_RPATH={deps_libraries()}",
        "-DCMAKE_EXE_LINKER_FLAGS=-Wl,--disable-new-dtags",
    ]


def rust_configuration(build: Path) -> dict[str, Any]:
    """Read the target validated by CMake, refusing portable or stale archive layouts."""
    build = build.resolve()
    cache = cmake_cache(build)
    target = cache.get("RUST_TARGET")
    supported = {
        "x86_64-unknown-linux-gnu": ("Linux", 8),
        "aarch64-unknown-linux-gnu": ("Linux", 8),
        "x86_64-pc-windows-msvc": ("Windows", 8),
    }
    if target not in supported:
        raise RuntimeError(
            f"{build}: Rust must be enabled with a supported validated target"
        )
    platform, width = supported[target]
    if cache.get("RUST_PLATFORM") != platform or cache.get("RUST_POINTER_WIDTH") != str(
        width
    ):
        raise RuntimeError(f"{build}: Rust/C++ target metadata is inconsistent")
    archive_name = "openttd_gui.lib" if platform == "Windows" else "libopenttd_gui.a"
    if platform == "Windows" and (
        cache.get("RUST_CRT") != "static-release"
        or cache.get("CMAKE_MSVC_RUNTIME_LIBRARY") != "MultiThreaded"
        or cache.get("CMAKE_BUILD_TYPE") != "RelWithDebInfo"
        or cache.get("OPTION_USE_ASSERTS") != "ON"
        or cache.get("RUST_EFFECTIVE_FLAGS") != "-C;target-feature=+crt-static"
    ):
        raise RuntimeError(f"{build}: Windows target/CRT policy is inconsistent")
    directory = build / "cargo"
    archive = directory / target / "release" / archive_name
    if (
        Path(cache.get("RUST_TARGET_DIR", "")).resolve() != directory
        or Path(cache.get("RUST_ARCHIVE", "")).resolve() != archive
    ):
        raise RuntimeError(
            f"{build}: unexpected Rust archive layout; reconfigure this build"
        )
    return {
        "target": target,
        "host": cache.get("RUST_HOST", ""),
        "platform": platform,
        "pointer_bytes": width,
        "target_dir": str(directory),
        "archive": str(archive),
        "archive_name": archive_name,
        "crt": cache.get("RUST_CRT", ""),
        "effective_flags": cache.get("RUST_EFFECTIVE_FLAGS", "").split(";")
        if cache.get("RUST_EFFECTIVE_FLAGS")
        else [],
        "native_libraries": cache.get("RUST_NATIVE_LIBS", "").split(";"),
        "build_type": cache.get("CMAKE_BUILD_TYPE", ""),
        "assertions": cache.get("OPTION_USE_ASSERTS", ""),
    }


def rust_archive(build: Path, *, target_dir: Path | None = None) -> Path:
    """Locate an existing release archive using CMake's validated native target."""
    configuration = rust_configuration(build)
    directory = (
        Path(configuration["target_dir"])
        if target_dir is None
        else target_dir.resolve()
    )
    archive = (
        directory / configuration["target"] / "release" / configuration["archive_name"]
    )
    if not archive.is_file():
        raise RuntimeError(
            f"Rust archive missing: {archive}; build this validated target first"
        )
    return archive


SHARED_TEST_ARCHIVE = "OPTION_RUST_SHARED_TEST_ARCHIVE"


def rust_test_archive(build: Path) -> Path:
    """Locate the archive that holds the native oracles: the game's own where the
    tree shares one archive, even beside an older tree's separate copy (#1348)."""
    if cmake_cache(build).get(SHARED_TEST_ARCHIVE) == "ON":
        return rust_archive(build)
    return rust_archive(build, target_dir=build / "cargo-native-test-support")


def shared_test_archive_option(action: str, instruction_mode: bool) -> str:
    """Whether the candidate compiles its crate once. Speed counts and CI measure
    and publish a game archive without the native oracles, and `tools` has none."""
    separate = instruction_mode or action == "tools" or "GITHUB_ACTIONS" in os.environ
    return f"-D{SHARED_TEST_ARCHIVE}={'OFF' if separate else 'ON'}"


def debug_info_options(action: str, instruction_mode: bool) -> list[str]:
    """The candidate's C and C++ debug level. An ordinary local build keeps line
    tables alone (`-g1`): a crash's stacks and a sanitizer's report need no more,
    GCC emits the same code, and each compile takes about 20% less CPU (#1438).
    A speed count asks for CMake's own `-g` again, since it shares build-rust
    and records the cache and the executable; CI and `tools` keep their default."""
    if action == "tools" or "GITHUB_ACTIONS" in os.environ:
        return []
    flags = f"-O2 {'-g' if instruction_mode else '-g1'} -DNDEBUG"
    return [f"-DCMAKE_{lang}_FLAGS_RELWITHDEBINFO={flags}" for lang in ("C", "CXX")]


CCACHE_POLICY = {
    "compiler_check": "content",
    "direct_mode": "true",
    "depend_mode": "false",
    "sloppiness": "",
    "hash_dir": "false",
    "remote_storage": "",
}


# Each role's cap, set here because migration/ccache.conf is part of the CI
# cache compatibility key. `check` holds preflight's compile check alone (#1350).
COMPILER_CACHE_SIZES = {"reference": "5G", "candidate": "20G", "check": "5G"}


def compiler_cache_base(role: str) -> Path:
    """Root containing the role's source and build trees. ccache rewrites paths
    below it to relative ones, so separate worktrees share cache entries."""
    return COMMON_ROOT.resolve() if role == "reference" else ROOT.resolve()


def compiler_cache_environment(
    env: Mapping[str, str], role: str, *, bypass: bool = False
) -> dict[str, str]:
    """Isolate role caches and ignore ambient cache-policy overrides.

    A game build also loses environment()'s CPATH entry for the generated ABI
    headers, which only probes need: CMake names that folder with -I. ccache hashes
    CPATH as it stands, so the entry, a path of one worktree, kept every compile of
    another from a direct hit, which costs 0.01 CPU-seconds, not 0.3 (#1452)."""
    if role not in COMPILER_CACHE_SIZES:
        raise ValueError(
            f"Compiler cache role must be one of {[*COMPILER_CACHE_SIZES]}"
        )
    result = {key: value for key, value in env.items() if not key.startswith("CCACHE_")}
    result["CCACHE_CONFIGPATH"] = str(ROOT / "migration/ccache.conf")
    result["CCACHE_DIR"] = str(COMMON_LOCAL / "compiler-cache" / role)
    result["CCACHE_BASEDIR"] = str(compiler_cache_base(role))
    result["CCACHE_MAXSIZE"] = COMPILER_CACHE_SIZES[role]
    if role != "check" and "CPATH" in result:
        generated = str(CANDIDATE_BUILD / "generated-abi")
        kept = [p for p in result["CPATH"].split(os.pathsep) if p != generated]
        # An empty CPATH would name the current directory.
        del result["CPATH"]
        if kept:
            result["CPATH"] = os.pathsep.join(kept)
    if bypass:
        result["CCACHE_DISABLE"] = "1"
    return result


def compiler_cache_settings(
    executable: str, env: Mapping[str, str]
) -> tuple[dict[str, str], str]:
    """Retain and verify effective settings rather than trusting a config file."""
    output = subprocess.check_output([executable, "--show-config"], env=env, text=True)
    settings: dict[str, str] = {}
    for line in output.splitlines():
        if ") " in line and " =" in line:
            key, _, value = line.split(") ", 1)[1].partition(" =")
            settings[key] = value.strip()
    expected_policy = dict(CCACHE_POLICY, base_dir=env.get("CCACHE_BASEDIR", ""))
    for key, expected in expected_policy.items():
        if settings.get(key) != expected:
            raise RuntimeError(
                f"Unsafe ccache setting {key}: {settings.get(key)!r}, expected {expected!r}"
            )
    expected_disable = "true" if env.get("CCACHE_DISABLE") else "false"
    if settings.get("disable") != expected_disable:
        raise RuntimeError("Unexpected ccache bypass setting")
    return settings, output


def compiler_cache_statistics(
    executable: str, env: Mapping[str, str]
) -> dict[str, int]:
    output = subprocess.check_output([executable, "--print-stats"], env=env, text=True)
    return {
        key: int(value) for key, value in (line.split() for line in output.splitlines())
    }


def compiler_cache_options(executable: str | None) -> list[str]:
    """Clear stale launchers/PCH overrides when returning to ordinary builds."""
    return [
        f"-DCMAKE_C_COMPILER_LAUNCHER={executable or ''}",
        f"-DCMAKE_CXX_COMPILER_LAUNCHER={executable or ''}",
        f"-DCMAKE_DISABLE_PRECOMPILE_HEADERS={'ON' if executable else 'OFF'}",
    ]


def cmake_cache(build: Path) -> dict[str, str]:
    cache: dict[str, str] = {}
    for line in (build / "CMakeCache.txt").read_text().splitlines():
        if line and not line.startswith(("#", "//")) and "=" in line:
            key, value = line.split("=", 1)
            cache[key.split(":", 1)[0]] = value
    return cache


def configured_as(
    build: Path,
    source: Path | str,
    command: list[str],
    env: Mapping[str, str] | None = None,
) -> bool:
    """Whether an existing build tree already holds every requested -D value."""
    if not (build / "build.ninja").exists() or not (build / "CMakeCache.txt").exists():
        return False
    cache = cmake_cache(build)
    if Path(cache.get("CMAKE_HOME_DIRECTORY", "")).resolve() != Path(source).resolve():
        return False
    if "RUST_TARGET" in cache and env is not None:
        captured = f"CARGO_PROFILE_RELEASE_DEBUG={env.get('CARGO_PROFILE_RELEASE_DEBUG', '<unset>')}\n"
        if captured not in (build / "rust-build-configuration.txt").read_text():
            return False
    requested = dict(
        argument[2:].split("=", 1) for argument in command if argument.startswith("-D")
    )
    return all(
        cache.get(key.split(":", 1)[0]) == value for key, value in requested.items()
    )


def verify_compiler_cache_options(
    build: Path, executable: str | None
) -> dict[str, str | None]:
    cache = cmake_cache(build)
    expected: dict[str, str | None] = {
        "CMAKE_C_COMPILER_LAUNCHER": executable or "",
        "CMAKE_CXX_COMPILER_LAUNCHER": executable or "",
        "CMAKE_DISABLE_PRECOMPILE_HEADERS": "ON" if executable else "OFF",
    }
    if any(cache.get(key) != value for key, value in expected.items()):
        raise RuntimeError(
            f"{build}: compiler-cache/PCH mode does not match the requested mode"
        )
    expected.update(
        {key: cache.get(key) for key in ("CMAKE_C_COMPILER", "CMAKE_CXX_COMPILER")}
    )
    return expected


def compiler_cache_compatibility(
    env: Mapping[str, str] | None = None,
) -> dict[str, Any]:
    """Key for restoring cache directories. ccache itself hashes compiler content,
    arguments and every included file, so this only groups compatible entries;
    it deliberately excludes workflow and driver files that component PRs edit."""
    env = environment() if env is None else env
    tools: dict[str, str] = {}
    for name in (env.get("CC", "cc"), env.get("CXX", "c++"), "ccache"):
        tools[name] = subprocess.check_output([name, "--version"], env=env, text=True)
    files = ("migration/ccache.conf",)
    policy = {
        name: hashlib.sha256((ROOT / name).read_bytes()).hexdigest() for name in files
    }
    identity: dict[str, Any] = {
        "os": platform.system(),
        "architecture": platform.machine(),
        "baseline": BASELINE["commit"],
        "policy": policy,
        "tools": tools,
    }
    digest = hashlib.sha256(json.dumps(identity, sort_keys=True).encode()).hexdigest()
    identity["prefix"] = (
        f"compiler-v1-{identity['os']}-{identity['architecture']}-{BASELINE['commit']}-{digest}"
    )
    return identity


def git(*args: str, cwd: Path = ROOT) -> str:
    return vcs.git(*args, cwd=cwd).strip()


# The clone's build slots, which bound the full preflights and builds that run
# at once in all its worktrees (#1178).
BUILD_SLOTS = "build-slots"


@contextmanager
def build_slot(
    command: str,
    *,
    preflight: bool = False,
    since: float | None = None,
    was_reviewed: bool = False,
    lane: Path | None = None,
) -> Generator[Slot | None, None, None]:
    """Hold one of the clone's build slots, labelled with the command and this
    worktree; taken before any build lock, so the order is the same everywhere.
    PREFLIGHT marks a full one, SINCE is when its wait began, WAS_REVIEWED is
    what an earlier wait knew of its pull request, and LANE is the folder of the
    lane it takes instead when that is free first."""
    with slot_lock(
        COMMON_LOCAL / BUILD_SLOTS,
        label=f"{command} in {ROOT}",
        request=slot_request(preflight, since, was_reviewed)._replace(lane=lane),
    ) as slot:
        yield slot


def slot_request(
    preflight: bool, since: float | None = None, was_reviewed: bool = False
) -> Request:
    reviewed = [sys.executable, str(Path(__file__).resolve()), "slots", "--reviewed"]
    return Request(preflight, since, reviewed, was_reviewed, weigh=True)


def slot_environment(env: Mapping[str, str]) -> dict[str, str]:
    """A child's environment naming this process's build slot while it is
    inside one, so the child takes none of its own, and without it after."""
    held = os.environ.get(SLOT_VARIABLE)
    child = {key: value for key, value in env.items() if key != SLOT_VARIABLE}
    return {**child, SLOT_VARIABLE: held} if held else child


@contextmanager
def reference_lock(shared: bool = False) -> Generator[None, None, None]:
    """Serialize reference checkout/build/test across concurrent worktree runs.

    Shared holders (tools/simulate.py copying the built reference's runtime) may
    overlap each other but never a build."""
    with file_lock(COMMON_LOCAL / "reference.lock", shared=shared, label="reference"):
        yield


@contextmanager
def candidate_lock(
    build: Path | str, shared: bool = False
) -> Generator[None, None, None]:
    """Protect candidate compilation and runtime capture in this build directory."""
    with file_lock(
        Path(build).resolve() / ".migration.lock", shared=shared, label="candidate"
    ):
        yield


def ensure_reference() -> None:
    if not REFERENCE.exists():
        REFERENCE.parent.mkdir(parents=True, exist_ok=True)
        subprocess.run(
            [
                "git",
                "worktree",
                "add",
                "--detach",
                str(REFERENCE),
                BASELINE["commit"],
            ],
            cwd=ROOT,
            check=True,
        )
    if git("rev-parse", "HEAD", cwd=REFERENCE) != BASELINE["commit"]:
        raise RuntimeError("Reference checkout differs from migration/baseline.json")
    # Under the shared lock too, where Git must not refresh the index.
    status = ("status", "--porcelain", "--untracked-files=all")
    if git("--no-optional-locks", *status, cwd=REFERENCE):
        raise RuntimeError(
            "Reference checkout has changes; restore the original before comparison"
        )


GRAPHICS = "baseset/opengfx"


def supply_graphics(build: Path) -> None:
    candidates = [
        LOCAL / "deps/usr/share/games/openttd/baseset/opengfx",
        COMMON_LOCAL / "deps/usr/share/games/openttd/baseset/opengfx",
        Path("/usr/share/games/openttd/baseset/opengfx"),
        Path("/usr/share/openttd/baseset/opengfx"),
    ]
    source = next((path for path in candidates if path.is_dir()), None)
    if source is None:
        raise RuntimeError(
            "OpenGFX is needed for regression games; install it (see docs/rust-migration.md)"
        )
    destination = build / GRAPHICS
    destination.parent.mkdir(parents=True, exist_ok=True)
    if not destination.exists():
        destination.symlink_to(source, target_is_directory=True)


class RunCommand(Protocol):
    def __call__(
        self, name: str, command: Sequence[str | Path], cwd: Path = ROOT
    ) -> Path: ...


@dataclass
class Execution:
    args: argparse.Namespace
    simulate_args: list[str]
    report: dict[str, Any]
    evidence: Path
    builds: dict[str, Path]
    cache_executable: str | None
    instruction_mode: bool
    run: RunCommand
    select_role: Callable[[str], dict[str, str]]
    choose_jobs: Callable[[], None]


def choose_jobs(
    args: argparse.Namespace,
    report: dict[str, Any],
    environments: Sequence[dict[str, str]],
) -> None:
    """Read the default of --jobs again now that the run holds its slot: the load
    has changed while it waited, and a holder has a share of its own (#1408)."""
    if not args.jobs_given:
        args.jobs = report["jobs"] = workers()
        for env in environments:
            env["CARGO_BUILD_JOBS"] = str(args.jobs)
    load = os.getloadavg()[0]
    print(f"migration.py {args.action}: --jobs {args.jobs} at load {load:.1f}")


def sanitized_rust_tests(execution: Execution, name: str, build: Path) -> None:
    """Every Cargo test under the sanitized flags (#891). Its own output
    directory keeps the ordinary build-rust/cargo cache intact; --target keeps
    build scripts and proc macros uninstrumented. Test fixtures leak their
    service tables on purpose, so leak detection is off, as in the games."""
    if not execution.args.sanitize or name != "candidate":
        return
    execution.run(
        "candidate-rust-tests",
        [
            "env",
            *(f"{key}={value}" for key, value in sanitized_test_environment().items()),
            "cargo",
            "test",
            "--workspace",
            "--locked",
            *sanitized_cargo_options(build, execution.report["rust_configuration"]),
        ],
    )


def sanitized_test_environment(
    system: Path = Path("/usr/lib"),
) -> dict[str, str]:
    """What a sanitized Rust test's process reads. Fixtures leak their service
    tables on purpose, as the games do. Rust's ASan runtime names functions only
    through llvm-symbolizer, which Debian and Ubuntu leave off PATH (#1533)."""
    env = {"ASAN_OPTIONS": "detect_leaks=0"}
    installed = sorted(
        system.glob("llvm-*/bin/llvm-symbolizer"),
        key=lambda path: [int(n) for n in re.findall(r"\d+", path.parts[-3])],
    )
    found = shutil.which("llvm-symbolizer") or (installed[-1] if installed else None)
    if found:
        env["ASAN_SYMBOLIZER_PATH"] = str(found)
    return env


SANITIZED_TESTS_USAGE = (
    "python3 tools/migration.py sanitized-tests [--jobs N] [FILTER ...]"
)


def command_sanitized_tests(argv: list[str]) -> int:
    """The Cargo tests under ASan and the standard library's unsafe precondition
    checks, without building a game."""
    parser = argparse.ArgumentParser(
        prog="migration.py sanitized-tests",
        usage=SANITIZED_TESTS_USAGE,
        description=(
            "Run the workspace's Cargo tests under AddressSanitizer and Rust's "
            "unsafe precondition checks, each test in a process of its own, as "
            "`build --sanitize` does after its games, which this does not build. "
            "Doc tests are left out. FILTER selects tests by a part of their name."
        ),
    )
    parser.add_argument("--jobs", type=int, help="compiler jobs and tests at once")
    parser.add_argument("filters", nargs="*", metavar="FILTER")
    args = parser.parse_args(argv)
    if args.jobs is not None and args.jobs < 1:
        parser.error("--jobs must be positive")
    if any(name.startswith("-") for name in args.filters):
        parser.error("a FILTER is a part of a test's name, not an option")
    env = driver_environment() | sanitized_rust_environment()
    host = re.search(
        r"^host: (\S+)$",
        subprocess.check_output(["rustc", "-vV"], env=env, cwd=ROOT, text=True),
        re.M,
    )
    if host is None:
        raise RuntimeError("rustc -vV names no host target")
    with build_slot("migration.py sanitized tests"):
        jobs = str(args.jobs or workers())
        command = [
            "cargo",
            "test",
            "--workspace",
            "--all-targets",
            "--locked",
            "--no-fail-fast",
            *sanitized_cargo_options(SANITIZED_CANDIDATE, {"target": host[1]}),
            "--",
            "--test-threads",
            jobs,
            *args.filters,
        ]
        return subprocess.run(
            command,
            cwd=ROOT,
            env=slot_environment(
                env | sanitized_test_environment() | {"CARGO_BUILD_JOBS": jobs}
            ),
            check=False,
        ).returncode


def sanitized_rust_environment() -> dict[str, str]:
    """What rustc reads to build the sanitized Rust code of games and tests."""
    return {"RUSTFLAGS": RUST_SANITIZER_FLAGS, "RUSTC_BOOTSTRAP": "1"}


def sanitized_cargo_options(
    build: Path = CANDIDATE_BUILD, configuration: dict[str, Any] | None = None
) -> list[str]:
    """The sanitized Cargo tests' target and output directory, which every
    sanitized Cargo test run shares: --target keeps the flags off the host's
    build scripts and proc macros, and the directory keeps them out of the
    ordinary build-rust/cargo cache."""
    target = (configuration or rust_configuration(build))["target"]
    return ["--target", target, "--target-dir", str(build / "cargo-tests")]


def record_instruction_build(
    report: dict[str, Any], build: Path, source: Path, role: str, env: dict[str, str]
) -> None:
    """Record an instruction build under its build lock. The candidate's digest
    goes in the report, so a pass count's child refuses a candidate another
    build replaced after this one."""
    from simulation.instructions import record_build

    record_build(build, source, role, env)
    if role == "candidate":
        report["candidate_executable"] = json.loads(
            (build / "instruction-build.json").read_text()
        )["executable"]


def _build_targets(name: str, args: argparse.Namespace) -> list[str]:
    """Target list for sanitized/coverage builds that omit Catch2 test discovery."""
    if not (args.sanitize or args.tsan or args.action == "coverage"):
        return []
    targets = ["--target", "openttd", "regression_files"]
    if name == "candidate" and (args.sanitize or args.tsan):
        targets.append("openttd_rust_native_test_support_build")
    return targets


def configure_command(
    execution: Execution, name: str, build: Path, common: list[str]
) -> list[str]:
    args = execution.args
    extra = (
        []
        if name == "reference"
        else [
            "-DBINARY_NAME=openttd-rust",
            shared_test_archive_option(args.action, execution.instruction_mode),
            *debug_info_options(args.action, execution.instruction_mode),
            *deps_build_options(),
        ]
    )
    if args.action == "tools":
        extra.append("-DOPTION_TOOLS_ONLY=ON")
    source = str(game_source(name))
    return ["cmake", "-S", source, "-B", str(build), *common, *extra]


def game_source(name: str) -> Path:
    return REFERENCE.resolve() if name == "reference" else ROOT


def build_game(
    execution: Execution, name: str, build: Path, common: list[str], env: dict[str, str]
) -> None:
    """Configure and build one game under its lock."""
    args, run, report = execution.args, execution.run, execution.report
    source = game_source(name)
    configure = configure_command(execution, name, build, common)
    # Ninja reruns CMake itself when any CMake input changes, so an
    # explicit configure is only needed when the cache lacks a requested value.
    if configured_as(build, source, configure, env):
        print(
            f"{name}-configure: CMakeCache already matches; reusing {build}",
            flush=True,
        )
    else:
        run(f"{name}-configure", configure)
    report[f"{name}_compiler_settings"] = verify_compiler_cache_options(
        build, execution.cache_executable
    )
    if name == "candidate":
        report["rust_configuration"] = rust_configuration(build)
    if args.action != "tools":
        supply_graphics(build)
    # Sanitized trees build only the game and its runtime data: the test
    # executables would also run under ASan during test discovery.
    run(
        f"{name}-build",
        [
            "cmake",
            "--build",
            str(build),
            "--parallel",
            str(args.jobs),
            *_build_targets(name, args),
        ],
    )
    sanitized_rust_tests(execution, name, build)
    if execution.instruction_mode:
        record_instruction_build(report, build, source, name, env)


def stale_reference(
    execution: Execution, build: Path, common: list[str], env: dict[str, str]
) -> str | None:
    """What a build of the reference would still do, or None; writes nothing there."""
    ensure_reference()
    return stale_game(execution, "reference", build, common, env)


def stale_game(
    execution: Execution,
    name: str,
    build: Path,
    common: list[str],
    env: dict[str, str],
) -> str | None:
    """What build_game would still do to this game, or None; writes nothing in the
    build. A game found built gets the report entries build_game gives it."""
    from simulation.instructions import RECORD, build_record

    source = game_source(name)
    configure = configure_command(execution, name, build, common)
    if not configured_as(build, source, configure, env):
        return "not configured as asked"
    if not (build / GRAPHICS).exists():
        return "no graphics"
    ninja = cmake_cache(build)["CMAKE_MAKE_PROGRAM"]
    targets = [
        argument
        for argument in _build_targets(name, execution.args)
        if argument != "--target"
    ]
    # A pure-Python/doc/JSON commit changes only Git metadata lines in
    # generated/rev.cpp; simulate does not need a build slot to relink for it (#1727, #1791).
    ignore_revision_metadata = (
        name == "candidate" and execution.args.action == "simulate"
    )
    if reason := reference_build.outdated(
        build,
        source,
        ninja,
        targets,
        ignore_revision_metadata=ignore_revision_metadata,
    ):
        return reason
    record = build / RECORD
    if execution.instruction_mode:
        now = build_record(build, source, name, env)
        if not record.is_file() or record.read_text() != now:
            return "its instruction record is not of this build"
    report = execution.report
    report[f"{name}_compiler_settings"] = verify_compiler_cache_options(
        build, execution.cache_executable
    )
    if name == "candidate":
        report["rust_configuration"] = rust_configuration(build)
        if execution.instruction_mode:
            report["candidate_executable"] = json.loads(record.read_text())[
                "executable"
            ]
    return None


def build_reference(execution: Execution, build: Path, common: list[str]) -> None:
    """Build the reference, or find under the shared lock that it is built: preflights
    hold that lock for minutes, and nearly every run finds it so (#1411).

    A stale one waits for the lock inside its build slot. Taken before the slot, the
    lock could wait for a slot whose holder, a preflight, waits for the lock."""
    env = execution.select_role("reference")
    for shared in (True, False):
        with reference_lock(shared=shared):
            # Asked again under the exclusive lock: another run may have built it.
            reason = stale_reference(execution, build, common, env)
            if reason is None:
                print(f"reference-build: nothing to do; reusing {build}", flush=True)
                return
            print(f"reference-build: stale: {reason}", flush=True)
            if not shared:
                build_game(execution, "reference", build, common, env)


def build_options(execution: Execution) -> tuple[dict[str, Path], list[str]]:
    """The games this action builds, and the CMake options common to them."""
    args, builds = execution.args, execution.builds
    common = [
        "-G",
        "Ninja",
        "-DCMAKE_BUILD_TYPE=RelWithDebInfo",
        "-DOPTION_USE_ASSERTS=ON",
        "-DOPTION_DEDICATED=OFF",
        "-DCMAKE_DISABLE_FIND_PACKAGE_Grfcodec=ON",
        "-DBUILD_TESTING=ON",
    ]
    if args.sanitize or args.tsan:
        common += [
            f"-DCMAKE_{kind}_FLAGS={TSAN_FLAGS if args.tsan else SANITIZER_FLAGS}"
            for kind in ("C", "CXX", "EXE_LINKER")
        ]
    if args.action == "tools":
        builds = {"candidate": LOCAL / "build-tools-rust"}
        common = [
            "-G",
            "Ninja",
            "-DCMAKE_BUILD_TYPE=RelWithDebInfo",
            "-DOPTION_USE_ASSERTS=OFF",
        ]
    if args.action == "coverage":
        common += [
            "-DCMAKE_C_COMPILER=gcc",
            "-DCMAKE_CXX_COMPILER=g++",
            "-DCMAKE_C_FLAGS=--coverage",
            "-DCMAKE_CXX_FLAGS=--coverage",
            "-DCMAKE_C_FLAGS_RELWITHDEBINFO=-O0 -g -DNDEBUG",
            "-DCMAKE_CXX_FLAGS_RELWITHDEBINFO=-O0 -g -DNDEBUG",
            f"-DCMAKE_EXE_LINKER_FLAGS=--coverage -Wl,--wrap=_exit {COVERAGE_EXIT}",
            "-DBUILD_TESTING=OFF",
        ]
    common.extend(compiler_cache_options(execution.cache_executable))
    return builds, common


def games_built(
    execution: Execution, builds: dict[str, Path], common: list[str]
) -> bool:
    """Whether every game is built already, asked under each game's lock shared and
    no build slot (#1727). A simulation after a build, a repeat run and a profile's
    second half waited up to 23 minutes behind other worktrees' builds for a slot
    in which their own build did nothing for a second.

    Sanitized, tools and coverage builds are not asked: they build other targets or
    trees. Holding nothing else while it waits for a lock, this cannot deadlock."""
    args = execution.args
    if args.sanitize or args.tsan or args.action in ("tools", "coverage"):
        return False
    for name, build in builds.items():
        lock = (
            reference_lock(shared=True)
            if name == "reference"
            else candidate_lock(build, shared=True)
        )
        with lock:
            env = execution.select_role(name)
            try:
                if name == "reference":
                    reason = stale_reference(execution, build, common, env)
                else:
                    reason = stale_game(execution, name, build, common, env)
            except (OSError, KeyError, ValueError, RuntimeError) as error:
                reason = f"not readable: {error}"
        if reason is not None:
            print(f"{name}-build: needs a build slot: {reason}", flush=True)
            return False
    for name, build in builds.items():
        print(f"{name}-build: nothing to do; reusing {build}", flush=True)
    return True


# The object that writes a crashed game's counters, linked into the coverage build.
COVERAGE_EXIT = LOCAL / "coverage-exit.o"


def build_coverage_exit(execution: Execution) -> None:
    """Compile `tools/simulation/coverage-exit.rs`, before CMake links its first test with it."""
    command = ["rustc", "--edition", "2024", "--crate-name", "coverage_exit", "-O"]
    command += ["--crate-type", "lib", "-C", "panic=abort", "--emit", "obj"]
    source = ROOT / "tools/simulation/coverage-exit.rs"
    execution.run("coverage-exit", [*command, source, "-o", COVERAGE_EXIT])


def build_games(execution: Execution) -> None:
    """Configure and build each game under a build slot, taken before the
    build locks; a caller's games run after the slot is released. Games that
    are all built already take no slot."""
    builds, common = build_options(execution)
    if games_built(execution, builds, common):
        execution.choose_jobs()
        return
    with build_slot(f"migration.py {execution.args.action}"):
        execution.choose_jobs()
        args = execution.args
        if args.action == "coverage":
            build_coverage_exit(execution)
        for name, build in builds.items():
            if name == "reference" and args.action != "coverage":
                build_reference(execution, build, common)
                continue
            with candidate_lock(build):
                # Other worktrees rebuild the shared pinned reference concurrently;
                # its record stays bound to the executable digest instead.
                if name != "reference":
                    (build / "instruction-build.json").unlink(missing_ok=True)
                env = execution.select_role(name)
                build_game(execution, name, build, common, env)


# Where crash_stacks.py writes a crashed test binary's full stacks.
CRASH_STACKS = "crash-stacks"


def crash_runner(stacks: Path) -> list[str]:
    """Cargo with CRASH_STACKS_DIR set: the runner `.cargo/config.toml` names,
    tools/test_processes.py, then prints every thread's stack when a Linux test
    dies by a signal (#1012). Passing crash_stacks.py as a second runner would
    make Cargo refuse two matching runners."""
    return ["env", f"CRASH_STACKS_DIR={stacks}", "cargo"]


def with_crash_stacks(name: str, text: str, evidence: Path) -> str:
    """A failed step's tail, then each crash trace in full: the tail alone
    would cut the first threads of a long trace."""
    shown = failure_output(name, text)
    for trace in sorted((evidence / CRASH_STACKS).glob("*.txt")):
        shown += f"\n--- full stacks: {trace.name} ---\n" + trace.read_text(
            errors="replace"
        )
    return shown


def command_rust_checks(execution: Execution) -> None:
    run = execution.run
    tests = [*crash_runner(execution.evidence / CRASH_STACKS), "test"]
    with build_slot("migration.py rust checks"):
        execution.choose_jobs()
        for name, command in (
            ("rust-fmt", ["cargo", "fmt", "--all", "--", "--check"]),
            # The crates as the game links them, without native-test-support:
            # Clippy checks every target with it, and the tests build without.
            ("rust-check", ["cargo", "check", "--workspace", "--locked"]),
            ("rust-clippy", clippy_command()),
            ("rust-tests", [*tests, "--workspace", "--locked"]),
        ):
            run(name, command)


def command_build(execution: Execution) -> None:
    build_games(execution)


def command_tools(execution: Execution) -> None:
    build_games(execution)


def command_verify(execution: Execution) -> None:
    if not execution.args.no_rust_checks:
        command_rust_checks(execution)
    build_games(execution)
    args, run = execution.args, execution.run
    builds, report, evidence = execution.builds, execution.report, execution.evidence
    inventories = {}
    for name, build in builds.items():
        with reference_lock() if name == "reference" else candidate_lock(build):
            log = run(
                f"{name}-test-inventory",
                ["ctest", "--show-only=json-v1"],
                cwd=build,
            )
            inventories[name] = {
                test["name"] for test in json.loads(log.read_text())["tests"]
            }
            report[f"{name}_test_count"] = len(inventories[name])
            if not inventories[name]:
                raise RuntimeError(
                    f"{name.capitalize()} CTest inventory is empty; refusing untested verification"
                )
            run(
                f"{name}-tests",
                [
                    "ctest",
                    "--output-on-failure",
                    "--parallel",
                    str(args.jobs),
                    "--output-junit",
                    str(evidence / f"{name}-tests.xml"),
                ],
                cwd=build,
            )


def simulate_command(args: argparse.Namespace, simulate_args: list[str]) -> list[str]:
    """The simulation child's command line; the games get half of --jobs, since
    a worker runs a scenario's reference and candidate games in turn."""
    return [
        sys.executable,
        str(
            ROOT
            / (
                "tools/simulation/threaded.py"
                if args.threaded
                else "tools/simulation/multiplayer.py"
                if args.multiplayer
                else "tools/simulate.py"
            )
        ),
        "--jobs",
        str(max(1, args.jobs // 2)),
        *simulate_args,
    ]


def command_simulate(execution: Execution) -> None:
    build_games(execution)
    child = execution.simulate_args
    if "--pass-count" in profiling_options(execution.args, child):
        child = [*child, "--candidate-sha256", execution.report["candidate_executable"]]
    execution.run("simulate", simulate_command(execution.args, child))


def command_coverage(execution: Execution) -> None:
    build_games(execution)
    args, run, simulate_args = execution.args, execution.run, execution.simulate_args
    builds = execution.builds
    run(
        "coverage",
        [
            sys.executable,
            str(ROOT / "tools/simulation/coverage.py"),
            "--build",
            str(builds["reference"]),
            "--jobs",
            str(args.jobs),
            *simulate_args,
        ],
    )


def command_env() -> None:
    print(shell_exports(), end="")


EXEC_USAGE = "python3 tools/migration.py exec -- CMD [ARG ...]"


def other_checkout(cwd: Path) -> Path | None:
    """The checkout holding cwd when it is not this one; None outside Git too."""
    try:
        top = subprocess.check_output(
            ["git", "rev-parse", "--show-toplevel"],
            cwd=cwd,
            text=True,
            stderr=subprocess.DEVNULL,
        ).strip()
    except (OSError, subprocess.CalledProcessError):
        return None
    return None if Path(top).resolve() == ROOT else Path(top)


def command_exec(argv: list[str]) -> int:
    """Replace this process with one command in the driver environment."""
    parser = argparse.ArgumentParser(
        prog="migration.py exec",
        usage=EXEC_USAGE,
        description=(
            "Run one command, such as cargo, rustc or a built binary, with the "
            "variables `migration.py env` exports, in the current directory. "
            "Arguments pass through unchanged, without a shell; the exit status "
            "is the command's."
        ),
    )
    if argv[:1] in (["-h"], ["--help"]):
        parser.print_help()
        return 0
    command = argv[1:] if argv[:1] == ["--"] else argv
    if not command or command[0].startswith("-"):
        parser.error(f"name the command after --: {EXEC_USAGE}")
    cwd = Path.cwd()
    if (top := other_checkout(cwd)) is not None:
        sys.exit(
            f"migration.py exec: {cwd} is in the checkout {top}, not in {ROOT}, "
            f"whose Cargo target directory this would use. Run "
            f"python3 {top}/tools/migration.py exec -- ..., or cd into {ROOT}."
        )
    try:
        os.execvpe(command[0], command, driver_environment())
    except OSError as error:
        print(
            f"migration.py exec: cannot run {command[0]}: {error.strerror}. The "
            f"driver PATH adds {bootstrapped('cargo') / 'bin'} to yours; check "
            "the command name.",
            file=sys.stderr,
        )
        # The shell's statuses for a command not found or not executable.
        return 127 if isinstance(error, FileNotFoundError) else 126
    return 0  # os.execvpe does not return.


SLOTS_USAGE = "python3 tools/migration.py slots"


def _run_line(label: str, since: float) -> str:
    """A holder's or waiter's command, branch and minutes, from its label."""
    command, _, worktree = label.partition(" in ")
    try:
        branch = vcs.git(
            "rev-parse", "--abbrev-ref", "HEAD", cwd=Path(worktree)
        ).strip()
    except (OSError, subprocess.CalledProcessError):
        branch = "unknown branch"
    minutes = (time.time() - since) / 60
    return f"{minutes:4.0f} min  {command:<24} {branch}  ({worktree})"


def pull_request_reviewed() -> bool:
    """Whether this branch's open pull request is out of draft or has every
    review it needs accepted."""
    import review_start

    branch = git("symbolic-ref", "--quiet", "--short", "HEAD")
    found = json.loads(
        vcs.gh("pr", "list", "--head", branch, "--json", "number,isDraft", cwd=ROOT)
    )
    if not found:
        return False
    if not found[0]["isDraft"]:
        return True
    repository = json.loads(
        vcs.gh("repo", "view", "--json", "nameWithOwner", cwd=ROOT)
    )["nameWithOwner"]
    facts = review_start.read_reviews(repository, found[0]["number"])
    return review_start.all_accepted(facts.earlier, facts.required)


def command_slots(argv: list[str]) -> int:
    """Print who holds and who waits for the clone's build slots."""
    parser = argparse.ArgumentParser(prog="migration.py slots", usage=SLOTS_USAGE)
    # A waiter asks this of its own branch: 0 for yes, 1 for no, 2 for unknown.
    parser.add_argument("--reviewed", action="store_true", help=argparse.SUPPRESS)
    if parser.parse_args(argv).reviewed:
        try:
            return int(not pull_request_reviewed())
        except (OSError, ValueError, KeyError, subprocess.CalledProcessError):
            return 2
    directory = COMMON_LOCAL / BUILD_SLOTS
    for folder, title in (
        (directory, "Build slots"),
        (directory / LANE, "Early Rust checks"),
    ):
        print(f"{title}, held:")
        for path in sorted(folder.glob("build-slot-*.lock")):
            for owner in holders(path):
                print(
                    f"  {path.stem[-1]}. {_run_line(owner['label'], owner['started_at'])}"
                )
    print("Waiting, first served first:")
    for place, waiter in enumerate(waiters(directory), 1):
        notes = "" if waiter.unreviewed else "  reviewed"
        notes += "  in its early Rust checks" * waiter.busy
        print(f"  {place}. {_run_line(waiter.label, waiter.since)}{notes}")
    print("Waiters of a worktree without this queue are not listed.")
    day = datetime.now(timezone.utc) - timedelta(days=1)
    if waits := waits_since(directory, day):
        print(
            f"Waits ended in the last 24 h: {len(waits)}, median "
            f"{statistics.median(waits) / 60:.0f} min, longest {max(waits) / 60:.0f} min"
        )
    return 0


FMT_USAGE = "python3 tools/migration.py fmt [--check | --fix]"


def ruff_command(lines: list[str], subcommand: str) -> list[str]:
    """The argv of Quick's pinned `ruff SUBCOMMAND` line."""
    for line in lines:
        words = shlex.split(line)
        if "ruff" in words and words[words.index("ruff") + 1 :][:1] == [subcommand]:
            return words
    raise RuntimeError(
        f"Quick runs no `ruff {subcommand}` line; see the Ruff lines in "
        ".github/workflows/ci-quick.yml"
    )


def format_steps(check: bool, fix: bool) -> list[tuple[list[str], dict[str, str]]]:
    """cargo fmt, then Quick's pinned Ruff over Quick's scope: its lint line
    with --fix when asked, and its format line, without --check unless asked."""
    # Imported here: preflight imports this module, and quick_workflow needs
    # PyYAML, which migration.py's other commands do not.
    import preflight
    import quick_workflow

    lines = quick_workflow.ruff_lines()
    formatting = ruff_command(lines, "format")
    if not check:
        formatting = [word for word in formatting if word != "--check"]
    lint = [*ruff_command(lines, "check"), "--fix"] if fix else []
    cargo = ["cargo", "fmt", "--all", *(["--", "--check"] if check else [])]
    ruff_environment = preflight.environment()
    steps = [(cargo, driver_environment()), (lint, ruff_environment)]
    return [step for step in steps if step[0]] + [(formatting, ruff_environment)]


def run_format_step(command: list[str], env: dict[str, str]) -> bool:
    print(f"--> {shlex.join(command)}", flush=True)
    try:
        return subprocess.run(command, cwd=ROOT, env=env, check=False).returncode == 0
    except OSError as error:
        print(f"cannot run {command[0]}: {error.strerror}", file=sys.stderr)
        return False


def command_fmt(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(
        prog="migration.py fmt",
        usage=FMT_USAGE,
        description=(
            "Format the whole Rust workspace with cargo fmt in the driver "
            "environment, and the whole Python scope Quick checks with Quick's "
            "pinned Ruff formatter. Only files that were unformatted change, "
            "including unrelated unformatted files in the working tree; nothing "
            "is staged."
        ),
    )
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument(
        "--check",
        action="store_true",
        help="report what would change without writing; exit 1 if anything would",
    )
    mode.add_argument(
        "--fix",
        action="store_true",
        help="also apply Ruff's lint fixes (Quick's `ruff check` line with --fix)",
    )
    args = parser.parse_args(argv)
    failed = [
        shlex.join(command)
        for command, env in format_steps(args.check, args.fix)
        if not run_format_step(command, env)
    ]
    if failed:
        remedy = "; run python3 tools/migration.py fmt" if args.check else ""
        print(f"fmt: failed: {', '.join(failed)}{remedy}", file=sys.stderr)
    return 1 if failed else 0


ORIGINAL_USAGE = "python3 tools/migration.py original {path | show FILE[:A-B] | grep PATTERN [PATH ...]}"


def reference_problem() -> str | None:
    """What keeps the shared reference worktree from being the pinned original."""
    commit = BASELINE["commit"]
    if not REFERENCE.is_dir():
        return (
            f"{REFERENCE} does not exist; `python3 tools/migration.py build` creates "
            "it. `original show` and `original grep` read the pinned commit without it."
        )
    try:
        head = git("rev-parse", "HEAD", cwd=REFERENCE)
        changes = git(
            "--no-optional-locks",
            "status",
            "--porcelain",
            "--untracked-files=all",
            cwd=REFERENCE,
        )
    except (OSError, subprocess.CalledProcessError):
        return f"{REFERENCE} is not a Git worktree; move it aside and rerun the build."
    if head != commit:
        return (
            f"{REFERENCE} is at {head}, not the pinned {commit} of "
            "migration/baseline.json; check it out there before comparing."
        )
    if changes:
        return (
            f"{REFERENCE} has changes (`git -C {REFERENCE} status`); restore it to "
            "the pinned commit. `original show` and `original grep` are unaffected."
        )
    return None


def pinned_commit() -> str:
    """The baseline commit, after checking this clone has its objects."""
    commit = BASELINE["commit"]
    present = subprocess.run(
        ["git", "cat-file", "-e", f"{commit}^{{commit}}"],
        cwd=ROOT,
        stderr=subprocess.DEVNULL,
        check=False,
    )
    if present.returncode:
        raise RuntimeError(
            f"the pinned original {commit} is not in this clone; fetch it with "
            f"git fetch --no-tags --depth=1 origin {commit}"
        )
    return commit


def original_path(text: str) -> str:
    """A path inside the original's repository, or a refusal."""
    path = PurePosixPath(text)
    if path.is_absolute() or ".." in path.parts:
        raise RuntimeError(
            f"{text}: give a path relative to the original's root, such as src/map.cpp"
        )
    return str(path)


def in_original(commit: str, text: str) -> str:
    """The path as the original names it, with or without its `src/` prefix.

    `original grep` prints `src/...` paths while reviewers often quote a path
    from inside `src/`; both forms name one file or folder. A
    path in neither form is returned as given, for the caller's own refusal.
    """
    path = original_path(text)
    for candidate in (path, f"src/{path}"):
        exists = subprocess.run(
            ["git", "cat-file", "-e", f"{commit}:{candidate}"],
            cwd=ROOT,
            stderr=subprocess.DEVNULL,
            check=False,
        )
        if not exists.returncode:
            return candidate
    return path


def show_original(spec: str) -> int:
    """Print a file, or lines A-B numbered, from the pinned commit's object."""
    lines_match = re.search(r":(\d+)(?:-(\d+))?$", spec)
    commit = pinned_commit()
    path = in_original(commit, spec[: lines_match.start()] if lines_match else spec)
    shown = subprocess.run(
        ["git", "show", f"{commit}:{path}"],
        cwd=ROOT,
        capture_output=True,
        text=True,
        errors="replace",
        check=False,
    )
    if shown.returncode:
        raise RuntimeError(
            f"{path} is not in the original at {commit}; find it with "
            "python3 tools/migration.py original grep PATTERN"
        )
    if lines_match is None:
        print(shown.stdout, end="")
        return 0
    lines = shown.stdout.splitlines()
    start = int(lines_match[1])
    end = int(lines_match[2] or start)
    if not 1 <= start <= min(end, len(lines)):
        raise RuntimeError(f"{path} has {len(lines)} lines; give 1 <= A <= B")
    for number in range(start, min(end, len(lines)) + 1):
        print(f"{number:>6}  {lines[number - 1]}")
    return 0


def grep_original(pattern: str, paths: list[str]) -> int:
    """git grep -n over the pinned commit, printing path:line:text."""
    commit = pinned_commit()
    pathspecs = [in_original(commit, path) for path in paths] or ["src/"]
    command = ["git", "grep", "-n", "-E", "-e", pattern, commit, "--", *pathspecs]
    with subprocess.Popen(
        command, cwd=ROOT, stdout=subprocess.PIPE, text=True, errors="replace"
    ) as process:
        assert process.stdout is not None
        for line in process.stdout:
            sys.stdout.write(line.removeprefix(f"{commit}:"))
    if process.returncode == 1:
        print(f"no match in the original at {commit}", file=sys.stderr)
    return process.returncode


def command_original(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(
        prog="migration.py original",
        usage=ORIGINAL_USAGE,
        description=(
            "Read the pinned original (migration/baseline.json) from any worktree. "
            "show and grep read the pinned commit's Git objects, running "
            "`git show COMMIT:src/FILE` and `git grep -n -E PATTERN COMMIT -- src/`, "
            "so the reference worktree's state cannot affect them."
        ),
    )
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser(
        "path", help="print the reference worktree's path after checking it"
    )
    show = commands.add_parser("show", help="print a file, or lines A-B numbered")
    show.add_argument(
        "spec", metavar="FILE[:A-B]", help="for example src/map.cpp:80-120"
    )
    grep = commands.add_parser(
        "grep", help="search with an extended regular expression; prints path:line:text"
    )
    grep.add_argument("pattern")
    grep.add_argument("paths", nargs="*", metavar="PATH", help="default: src/")
    args = parser.parse_args(argv)
    if args.command == "show":
        return show_original(args.spec)
    if args.command == "grep":
        return grep_original(args.pattern, args.paths)
    if problem := reference_problem():
        print(f"original path: {problem}", file=sys.stderr)
        return 1
    print(REFERENCE)
    return 0


# Commands that parse their own arguments and need no build lock or evidence.
AGENT_COMMANDS: dict[str, Callable[[list[str]], int]] = {
    "exec": command_exec,
    "fmt": command_fmt,
    "original": command_original,
    "sanitized-tests": command_sanitized_tests,
    "slots": command_slots,
}
AGENT_EPILOG = f"""\
These take their own arguments, come first and take none of the options above:
  {EXEC_USAGE}
      run one command (cargo, rustc, a built binary) in the driver environment
  {FMT_USAGE}
      format the Rust workspace and Quick's Python scope at the pinned versions
  {ORIGINAL_USAGE}
      read the pinned original from any worktree
  {SANITIZED_TESTS_USAGE}
      run the Cargo tests under AddressSanitizer, without building a game
  {SLOTS_USAGE}
      list the runs that hold and wait for this clone's build slots
"""


def run_agent_command(argv: Sequence[str]) -> int | None:
    """Run `exec` when it is the first argument; None leaves argv to main()."""
    if not argv or argv[0] not in AGENT_COMMANDS:
        return None
    return AGENT_COMMANDS[argv[0]](list(argv[1:]))


def command_deep(
    args: argparse.Namespace, simulate_args: list[str], parser: argparse.ArgumentParser
) -> None:
    from deep import CallOptions, run_deep

    try:
        code = run_deep(
            ROOT,
            LOCAL,
            COMMON_LOCAL,
            args.jobs,
            simulate_args,
            options=CallOptions(args.member, args.resume, args.call_seconds),
        )
    except ValueError as error:
        parser.error(str(error))
    sys.exit(code)


def arguments(
    argv: list[str] | None = None,
) -> tuple[argparse.ArgumentParser, argparse.Namespace, list[str]]:
    parser = argparse.ArgumentParser(
        description=__doc__,
        epilog=AGENT_EPILOG,
        formatter_class=argparse.RawDescriptionHelpFormatter,
    )
    parser.add_argument(
        "action",
        choices=(
            "build",
            "verify",
            "tools",
            "simulate",
            "coverage",
            "rust-checks",
            "deep",
            "env",
            *AGENT_COMMANDS,
        ),
        nargs="?",
        default="verify",
    )
    parser.add_argument(
        "--jobs",
        type=int,
        help=(
            "default: the free cores, and in a build slot at least its share, read "
            "once the run has its slot; simulate gives the games half, "
            "a scenario's two games running in turn"
        ),
    )
    parser.add_argument(
        "--no-rust-checks",
        action="store_true",
        help="verify only: leave out rust-checks, which another job of the run makes",
    )
    parser.add_argument(
        "--ccache",
        action="store_true",
        help="Require the shared compiler cache (default: use it when ccache is available)",
    )
    parser.add_argument(
        "--no-ccache",
        action="store_true",
        help="Ordinary builds without the compiler cache (PCH enabled)",
    )
    parser.add_argument(
        "--ccache-bypass",
        action="store_true",
        help="Measure the same no-PCH configuration without cache reuse",
    )
    parser.add_argument(
        "--sanitize",
        action="store_true",
        help="build or simulate the ASan and UBSan flavours of both games",
    )
    parser.add_argument(
        "--tsan",
        action="store_true",
        help="C++ ThreadSanitizer builds only (Rust code is uninstrumented)",
    )
    parser.add_argument(
        "--threaded", action="store_true", help="SDL offscreen scenarios"
    )
    parser.add_argument(
        "--multiplayer", action="store_true", help="deep-tier mixed multiplayer"
    )
    parser.add_argument(
        "--member",
        action="append",
        default=[],
        metavar="NAME",
        help=(
            "deep only: repeat to select members once in canonical order (default: all); "
            "case selectors still go to every selected member. Before simulate-sanitized "
            "without simulate-soak, run python3 tools/migration.py build --jobs 2 "
            "at the same source revision for ordinary reference-gap probe linkage"
        ),
    )
    parser.add_argument(
        "--continue",
        dest="resume",
        action="store_true",
        help=(
            "deep only: continue the newest run where its last call stopped, with "
            "the run's own --jobs, --member and selectors; exit status 3 means "
            "unfinished, so call again"
        ),
    )
    parser.add_argument(
        "--call-seconds",
        type=float,
        default=6600,
        metavar="SECONDS",
        help=(
            "deep only: end this call within SECONDS (default and maximum 6600; "
            "more than 300, the margin a whole-set child keeps)"
        ),
    )
    # simulate forwards any further arguments to tools/simulate.py; deep, scenario selectors.
    args, simulate_args = parser.parse_known_args(argv)
    if args.action in AGENT_COMMANDS:
        parser.error(
            f"put {args.action} first, without the options above; see "
            f"python3 tools/migration.py {args.action} --help"
        )
    if (
        simulate_args
        and args.action not in ("simulate", "coverage", "deep")
        and (args.action != "build" or simulate_args != ["--instructions"])
    ):
        parser.error(f"unrecognized arguments: {' '.join(simulate_args)}")
    if args.member and args.action != "deep":
        parser.error("--member applies only to deep")
    if args.action != "deep" and (args.resume or args.call_seconds != 6600):
        parser.error("--continue and --call-seconds apply only to deep")
    if args.no_ccache and (args.ccache or args.ccache_bypass):
        parser.error("--no-ccache conflicts with --ccache/--ccache-bypass")
    args.jobs_given = args.jobs is not None
    if not args.jobs_given:
        args.jobs = workers()
    if args.jobs < 1:
        parser.error("--jobs must be positive")
    if args.no_rust_checks and args.action != "verify":
        parser.error("--no-rust-checks applies only to verify")
    return parser, args, simulate_args


def sanitizer_exec(args: argparse.Namespace) -> None:
    """Restart under the requested sanitizer's environment when it is not set.

    GCC 13's TSan cannot map its shadow under Linux 6.8's mmap randomization, so
    TSan-built programs that the build runs crash in it too (#678, #925). A
    TSan run restarts under `setarch -R`; build tools and games inherit it.
    """
    randomized = (
        args.tsan
        and not int(Path("/proc/self/personality").read_text(), 16) & ADDR_NO_RANDOMIZE
    )
    if (args.sanitize and not SANITIZE) or (args.tsan and not TSAN) or randomized:
        exported = os.environ | {
            SANITIZE_VARIABLE if args.sanitize else TSAN_VARIABLE: "1"
        }
        argv = [sys.executable, *sys.argv]
        if randomized:
            argv = ["setarch", "-R", *argv]
        os.execvpe(argv[0], argv, exported)


def profiling_options(args: argparse.Namespace, simulate_args: list[str]) -> list[str]:
    """The profiling options a simulate passes to its child, read as the child's
    parser reads them, abbreviations included; `build` takes only the full one."""
    if args.action != "simulate":
        return [o for o in simulate_args if o == "--instructions"]
    from simulation.cli import argument_parser

    child, _ = argument_parser(prog="tools/simulate.py").parse_known_args(simulate_args)
    return [
        option
        for option, given in (
            ("--instructions", child.instructions),
            ("--pass-count", child.pass_count),
        )
        if given
    ]


def check_options(
    parser: argparse.ArgumentParser, args: argparse.Namespace, simulate_args: list[str]
) -> None:
    """Refuse conflicting options, before any build or sanitizer restart."""
    args.sanitize = args.sanitize or SANITIZE
    args.tsan = args.tsan or TSAN
    profiling = profiling_options(args, simulate_args)
    if args.multiplayer and (
        args.action != "simulate"
        or args.sanitize
        or args.tsan
        or args.threaded
        or profiling
        or "--benchmark" in simulate_args
    ):
        parser.error("--multiplayer requires ordinary simulate without profiling")
    if args.sanitize and (args.tsan or args.threaded):
        parser.error("--sanitize conflicts with --tsan/--threaded")
    if (args.sanitize or args.tsan or args.threaded) and args.action not in (
        "build",
        "simulate",
    ):
        parser.error("sanitizer/threaded options apply to build and simulate")
    if args.action == "simulate" and args.tsan and not args.threaded:
        parser.error("--tsan simulation requires --threaded")
    for option in profiling:
        if args.tsan or args.threaded:
            parser.error(f"--tsan/--threaded conflicts with {option}")
        if args.sanitize:
            parser.error(f"--sanitize conflicts with {option}")
    check_selection(parser, args, simulate_args)


def check_selection(
    parser: argparse.ArgumentParser, args: argparse.Namespace, simulate_args: list[str]
) -> None:
    """Validate scenario selection for an ordinary `simulate`.

    Reads the child's arguments with its own parser to refuse an empty `""`
    selector and `--pass-count` without scenario names.
    """
    ordinary = args.action == "simulate" and not (args.threaded or args.multiplayer)
    if not ordinary:
        return
    from simulation.cli import argument_parser

    child = argument_parser(prog="tools/simulate.py").parse_args(simulate_args)
    if "" in child.names:
        parser.error(
            "an empty scenario selector matches every scenario; omit it or name "
            "scenarios (simulate --list lists them)"
        )
    if child.pass_count and not child.names:
        parser.error("--pass-count counts the scenarios a pass names; name scenarios")


def run_listing(argv: Sequence[str]) -> int | None:
    """List simulate's scenarios without building anything; None leaves argv to
    main(). The listing gets a run's options, refusals and child command line."""
    if "--list" not in argv:
        return None
    parser, args, simulate_args = arguments(list(argv))
    if args.action != "simulate" or "--list" not in simulate_args:
        return None
    check_options(parser, args, simulate_args)
    if args.threaded or args.multiplayer:
        parser.error(
            "--list lists tools/simulate.py's scenarios; drop --threaded/--multiplayer"
        )
    # The sanitizer setting a run's restart would export, so the child refuses
    # what it refuses for sanitized games; the driver does not restart.
    env = os.environ | ({SANITIZE_VARIABLE: "1"} if args.sanitize else {})
    return subprocess.run(
        simulate_command(args, simulate_args), env=env, check=False
    ).returncode


def main() -> None:
    parser, args, simulate_args = arguments()
    if args.action == "env":
        command_env()
        return
    check_options(parser, args, simulate_args)
    sanitizer_exec(args)
    if args.action == "deep":
        command_deep(args, simulate_args, parser)
    started = time.monotonic()
    if args.action != "rust-checks":
        # One that is there is only checked (#1411).
        with reference_lock(shared=REFERENCE.exists()):
            ensure_reference()
    env = environment()
    # `build --instructions` builds the instruction games without profiling;
    # a pass count's candidate is the same build, so its rises can be attributed.
    instruction_mode = args.action in ("simulate", "build") and bool(
        profiling_options(args, simulate_args)
    )
    if args.sanitize:
        env |= sanitized_rust_environment()
    if instruction_mode:
        env["CARGO_PROFILE_RELEASE_DEBUG"] = "line-tables-only"
    env["CARGO_BUILD_JOBS"] = str(args.jobs)
    cache_executable = (
        None
        if args.no_ccache or args.action == "rust-checks"
        else shutil.which("ccache", path=env["PATH"])
    )
    if (
        args.action != "rust-checks"
        and (args.ccache or args.ccache_bypass)
        and cache_executable is None
    ):
        parser.error("--ccache requires ccache on PATH")
    args.ccache = cache_executable is not None
    env["CARGO_TARGET_DIR"] = str(CARGO_TARGET_DIR)
    stamp = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%S.%fZ")
    evidence = LOCAL / "verification" / stamp
    evidence.mkdir(parents=True)
    report: dict[str, Any] = {
        "schema_version": 1,
        "jobs": args.jobs,
        "candidate_root": str(ROOT.resolve()),
        "baseline": BASELINE,
        "candidate_commit": git("rev-parse", "HEAD"),
        "candidate_status": git("status", "--short"),
        "action": args.action,
        "candidate_rust_enabled": args.action not in ("coverage", "rust-checks"),
        "started_at": stamp,
        "commands": [],
        "compiler_cache": {
            "enabled": args.ccache,
            "bypassed": args.ccache_bypass,
            "executable": cache_executable,
            "version": subprocess.check_output(
                [cache_executable, "--version"], env=env, text=True
            ).splitlines()[0]
            if cache_executable
            else None,
            "roles": {},
        },
        "passed": False,
    }

    def run(name: str, command: Sequence[str | Path], cwd: Path = ROOT) -> Path:
        log = evidence / f"{name}.log"
        start = time.monotonic()
        code = run_logged(
            command,
            cwd=cwd,
            env=slot_environment(env),
            log=log,
            phase=name,
            stream=name == "simulate",
        )
        report["commands"].append(
            {
                "name": name,
                "argv": list(map(str, command)),
                "cwd": str(cwd),
                "exit_code": code,
                "seconds": round(time.monotonic() - start, 3),
                "log": str(log.relative_to(ROOT)),
            }
        )
        if code:
            print(
                with_crash_stacks(name, log.read_text(errors="replace"), evidence),
                file=sys.stderr,
            )
            raise RuntimeError(f"{name} failed; see {log}")
        return log

    candidate_build = ROOT / CANDIDATE_BUILD.name
    builds = {"reference": REFERENCE_BUILD.resolve(), "candidate": candidate_build}
    if args.action == "coverage":
        builds = {"reference": LOCAL / "build-reference-coverage"}
    original_environment = env.copy()
    cache_before: dict[str, dict[str, int]] = {}

    def select_role(role: str) -> dict[str, str]:
        nonlocal env
        # Its cache commands and builds run inside the slot; name it to them.
        env = slot_environment(
            compiler_cache_environment(
                original_environment, role, bypass=args.ccache_bypass
            )
            if args.ccache
            else original_environment
        )
        if cache_executable:
            settings, text = compiler_cache_settings(cache_executable, env)
            (evidence / f"{role}-ccache-config.log").write_text(text)
            cache_before[role] = compiler_cache_statistics(cache_executable, env)
            report["compiler_cache"]["roles"][role] = {
                "settings": settings,
                "before": cache_before[role],
            }
        return env

    try:
        execution = Execution(
            args,
            simulate_args,
            report,
            evidence,
            builds,
            cache_executable,
            instruction_mode,
            run,
            select_role,
            partial(choose_jobs, args, report, (env, original_environment)),
        )
        commands = {
            "build": command_build,
            "verify": command_verify,
            "tools": command_tools,
            "simulate": command_simulate,
            "coverage": command_coverage,
            "rust-checks": command_rust_checks,
        }
        commands[args.action](execution)
        if args.action == "rust-checks":
            report["passed"] = True
            print("rust-checks: passed", flush=True)
            return
        ensure_reference()
        report["passed"] = True
    finally:
        if cache_executable:
            for role, before in cache_before.items():
                after = compiler_cache_statistics(
                    cache_executable,
                    compiler_cache_environment(
                        original_environment, role, bypass=args.ccache_bypass
                    ),
                )
                report["compiler_cache"]["roles"][role].update(
                    {
                        "after": after,
                        "delta": {
                            key: after.get(key, 0) - value
                            for key, value in before.items()
                        },
                    }
                )
        report["total_seconds"] = round(time.monotonic() - started, 3)
        (evidence / "report.json").write_text(json.dumps(report, indent=2) + "\n")
        print(f"Evidence: {evidence / 'report.json'}", flush=True)
    print(f"{args.action}: passed", flush=True)


if __name__ == "__main__":
    try:
        if (code := run_agent_command(sys.argv[1:])) is not None:
            sys.exit(code)
        if (code := run_listing(sys.argv[1:])) is not None:
            sys.exit(code)
        main()
    except (RuntimeError, subprocess.CalledProcessError) as error:
        sys.exit(str(error))
