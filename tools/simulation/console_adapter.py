"""Common fixture-only console compilation and frozen-object relinking."""

import json
import os
import shlex
import shutil
import subprocess
import threading
from collections import defaultdict
from collections.abc import Callable, Mapping
from pathlib import Path

# What an adapter that includes resolver-order.hpp wraps.
RESOLVER_ORDER = ("_Z21NetworkBackgroundLoopv", "connect", "getaddrinfo", "sendto")
# What an adapter that includes clock-step.hpp wraps.
CLOCK_STEP = ("_ZNSt6chrono3_V212steady_clock3nowEv", "clock_gettime")


def link_target(build: Path) -> str:
    """The game the tree links: the Rust build's, else the original's."""
    return "openttd-rust" if (build / "openttd-rust").exists() else "openttd"


def error_messages(build: Path) -> tuple[str, ...]:
    """What an adapter that includes error-messages-fixture.hpp wraps: ShowErrorMessage in
    the original. In the candidate it is an inline function, and an observer reports."""
    if link_target(build) == "openttd-rust":
        return ()
    return (
        "_Z16ShowErrorMessageO13EncodedStringS0_12WarningLeveliiS0_6PoolIDIh12CompanyIDTagLh15ELh255EE",
    )


def require_wrappers(adapter: Path, wraps: tuple[str, ...]) -> None:
    """Refuse a wrapped symbol without its `__wrap_`: the link passes when the callers' symbol
    is weak, as an inline function's is, and each call then jumps to address 0."""
    names = subprocess.check_output(["nm", "--defined-only", adapter], text=True)
    defined = {line.split()[-1] for line in names.splitlines() if line}
    missing = [symbol for symbol in wraps if "__wrap_" + symbol not in defined]
    if missing:
        raise RuntimeError(f"{adapter.name} wraps but does not define: {missing}")


def link_line(build: Path, env: Mapping[str, str] | None = None) -> list[str]:
    """The game's link command in the tree, as Ninja runs it: what an adapter
    relinks and what a continued run hashes (#1221)."""
    command = subprocess.check_output(
        ["ninja", "-t", "commands", link_target(build)],
        cwd=build,
        env=env,
        text=True,
    ).splitlines()[-1]
    return shlex.split(command.removeprefix(": && ").removesuffix(" && :"))


def console_adapter(
    build: Path,
    folder: Path,
    env: dict[str, str],
    source: Path,
    kind: str,
    wraps: tuple[str, ...] | None = (),
    replace_objects: tuple[str, ...] = (),
    native_test_support: bool = False,
) -> Path:
    """Relink a component console adapter with the frozen game's built objects. Without
    `wraps`, not even an empty one, the source only takes the place of objects, and has no
    console commands to register."""
    folder.mkdir(parents=True, exist_ok=True)
    commands = json.loads((build / "compile_commands.json").read_text())
    # Any source that both games compile serves, for the options of its command.
    entry = next(
        item for item in commands if item["file"].endswith("/script/squirrel.cpp")
    )
    compile_args = shlex.split(entry["command"])
    compile_args[compile_args.index("-o") + 1] = str(folder / f"{kind}.o")
    compile_args[compile_args.index("-c") + 1] = str(source)
    # Copied fixture text still finds its shared headers, such as vehicle-record-fixture.hpp.
    compile_args += [
        "-I" + str(Path(entry["file"]).parents[1]),  # src
        "-I" + str(folder),
        "-I" + str(Path(__file__).resolve().parent),
    ]
    import probe

    directory = Path(entry["directory"])
    if os.environ.get("PROBE_COMPILE_ONLY"):
        # Preflight's compile check (#923): the adapter source alone, not linked.
        command = probe.compile_only(compile_args)
        if command is None:
            raise RuntimeError(f"not a compile command: {compile_args[0]}")
        command, compile_env = probe.cached(command, env, directory)
        folder_of = probe.compile_folder(command, directory)
        subprocess.run(command, cwd=folder_of, env=compile_env, check=True)
        return folder / f"openttd-{kind}"
    # Preflight's adapter build (#1072) needs CI's diagnostics and symbol
    # resolution, not debug info: dropping it leaves both unchanged.
    checking = bool(os.environ.get("ADAPTER_BUILD_CHECK"))
    if checking:
        compile_args.append("-g0")
    compile_args, compile_env = probe.cached(compile_args, env, directory)
    folder_of = probe.compile_folder(compile_args, directory) if checking else directory
    subprocess.run(compile_args, cwd=folder_of, env=compile_env, check=True)
    require_wrappers(folder / f"{kind}.o", wraps or ())
    target = link_target(build)
    link_args = link_line(build, env)
    binary = folder / f"openttd-{kind}"
    link_args[link_args.index("-o") + 1] = str(binary)
    link_args = [
        arg
        for arg in link_args
        if not arg.startswith("-Wl,--dependency-file=")
        and not any(arg.endswith(suffix) for suffix in replace_objects)
    ]
    if native_test_support and target == "openttd-rust":
        import migration

        archive = migration.rust_archive(build)
        support = migration.rust_test_archive(build)
        archive_args = [arg for arg in link_args if (build / arg).resolve() == archive]
        if len(archive_args) != 1:
            raise RuntimeError("expected one production Rust archive in fixture link")
        link_args[link_args.index(archive_args[0])] = str(support)
    link_args += [
        str(folder / f"{kind}.o"),
        *(
            []
            if wraps is None
            else [
                "-Wl,--wrap=" + symbol
                for symbol in ("_Z22IConsoleStdLibRegisterv", *wraps)
            ]
        ),
        *(["-Wl,--strip-debug"] if checking else []),
        *(
            ["-fuse-ld=gold"]
            if checking
            and shutil.which("ld.gold", path=env.get("PATH"))
            and not any(arg.startswith("-flto") for arg in link_args)
            else []
        ),
    ]
    subprocess.run(link_args, cwd=build, env=env, check=True)
    return binary


# Held while one adapter of a run is built, so scenarios that need it wait for it.
_BUILDING: defaultdict[Path, threading.Lock] = defaultdict(threading.Lock)
_NAMING = threading.Lock()


def run_adapter(
    kind: str,
    build_adapter: Callable[[Path, Path, dict[str, str]], Path],
    native: Path,
    runtime: Path,
    env: dict[str, str],
) -> None:
    """Build an adapter where CI's bundle holds it, in the run's copy of the game,
    unless an earlier scenario of the run has. An adapter is a whole game relinked,
    at least 12 CPU-seconds, and most runs name several scenarios of one family."""
    import migration

    from . import continuation

    finished = runtime / kind
    with _NAMING:
        building = _BUILDING[finished]
    with building:
        if finished.is_dir():
            return
        lock = (
            migration.reference_lock(shared=True)
            if native == migration.REFERENCE_BUILD
            else migration.candidate_lock(native, shared=True)
        )
        # Renamed whole, so a build that fails or is cut short leaves no adapter.
        partial = runtime / f"{kind}.partial"
        shutil.rmtree(partial, ignore_errors=True)
        with lock:
            continuation.native_inputs(native)
            build_adapter(native, partial, env)
        partial.rename(finished)


def prepared_console(
    kind: str,
    build_adapter: Callable[[Path, Path, dict[str, str]], Path],
    binaries: Mapping[str, Path],
    builds: Mapping[str, Path],
    folder: Path,
    env: dict[str, str],
) -> dict[str, Path]:
    """Link the run's adapter into the scenario's folder, building it if CI's bundle
    or an earlier scenario has not."""
    import migration

    from .core import RUNTIME_DIRECTORIES
    from .models import CANDIDATE_BOTH
    from .runtime import prepared_adapter

    executables: dict[str, Path] = {}
    for role in binaries:
        target = folder / role
        executable = prepared_adapter(kind, role, builds, target)
        if executable is None:
            # A reference stop's second pass links the candidate for both roles.
            reference = env.get(CANDIDATE_BOTH) != "1" and (
                role == "reference" or binaries[role] == binaries["reference"]
            )
            native = (
                migration.REFERENCE_BUILD if reference else migration.CANDIDATE_BUILD
            )
            run_adapter(kind, build_adapter, native, builds[role], env)
            executable = prepared_adapter(kind, role, builds, target)
            if executable is None:
                raise RuntimeError(f"the {kind} adapter's build left no executable")
        executables[role] = executable
        for name in RUNTIME_DIRECTORIES:
            data = builds[role] / name
            if data.is_dir():
                (target / name).symlink_to(data, target_is_directory=True)
    return executables
