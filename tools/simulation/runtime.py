"""Package game runtimes and once-built scenario adapters for CI workers."""

import concurrent.futures
import os
import subprocess
from collections.abc import Mapping
from pathlib import Path
from types import ModuleType

from . import core
from .game import copy_runtime_unlocked, link_or_copy


def strip_debug(source: Path, destination: Path | None = None) -> None:
    command = ["objcopy", "--strip-debug", str(source)]
    if destination is not None:
        command.append(str(destination))
    subprocess.run(command, check=True)


def export(destination: Path, migration: ModuleType) -> None:
    """Capture under build locks; adapters must come from these exact game objects."""
    adapters = core.adapter_modules()
    destination.mkdir(parents=True)
    builds = {
        "reference": migration.REFERENCE_BUILD.resolve(),
        "candidate": core.ROOT / "build-rust",
    }
    for role, build in builds.items():
        lock = (
            migration.reference_lock(shared=True)
            if role == "reference"
            else migration.candidate_lock(build, shared=True)
        )
        with lock:
            source = build / ("openttd" if role == "reference" else "openttd-rust")
            runtime = destination / f"{role}-runtime"
            binary = copy_runtime_unlocked(build, source, runtime)

            def build_adapter(
                module: ModuleType, build: Path = build, runtime: Path = runtime
            ) -> None:
                folder = runtime / module.__name__.rsplit(".", 1)[1]
                executable = module.adapter(build, folder, migration.environment())
                for object_file in folder.glob("*.o"):
                    object_file.unlink()
                strip_debug(executable)

            # Each adapter compiles one source and relinks the game into its own
            # folder, so adapters build in parallel.
            workers = min(len(adapters), os.cpu_count() or 1)
            with concurrent.futures.ThreadPoolExecutor(workers) as pool:
                list(pool.map(build_adapter, adapters))
            if not (runtime / "instruction-build.json").is_file():
                strip_debug(binary)
    # Build the preload libraries once for every simulation shard.
    from . import gui, preload

    preload.library(
        gui.LIBRARY_SOURCE,
        "openttd_gui_input",
        destination / "gui-input",
        migration.environment(),
    )
    preload.library(
        preload.NET_PRELOAD_SOURCE,
        "openttd_net_preload",
        destination / "net-preload",
        migration.environment(),
    )


def prepared_adapter(
    kind: str, role: str, builds: Mapping[str, Path], folder: Path
) -> Path | None:
    source = builds[role] / kind / f"openttd-{kind}"
    if not source.is_file():
        return None
    folder.mkdir(parents=True, exist_ok=True)
    binary = folder / source.name
    link_or_copy(source, binary)
    return binary
