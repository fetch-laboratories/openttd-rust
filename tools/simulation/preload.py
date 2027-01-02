"""Libraries that a scenario preloads into both games."""

import subprocess
import threading
from pathlib import Path

from .core import ROOT

NET_PRELOAD_SOURCE = ROOT / "rust/openttd-net-preload/src/lib.rs"
_BUILDING = threading.Lock()


def net_preload(
    out: Path,
    env: dict[str, str],
    *,
    is_sanitized: bool,
    is_tsan: bool = False,
) -> str:
    """Build or reuse `libopenttd_net_preload.so` and return its `LD_PRELOAD` value."""
    libraries = [
        str(
            library(NET_PRELOAD_SOURCE, "openttd_net_preload", out / "net-preload", env)
        )
    ]
    if is_tsan:
        libraries.insert(0, thread_sanitizer(env))
    elif is_sanitized:
        libraries.insert(0, address_sanitizer(env))
    return ":".join(libraries)


def library(source: Path, crate: str, folder: Path, env: dict[str, str]) -> Path:
    """Compile a library once in a run. Not with Cargo, which would resolve the whole
    workspace's crates, from the network on a machine that has none of them."""
    finished = folder / f"lib{crate}.so"
    with _BUILDING:
        if finished.is_file():
            return finished
        finished.parent.mkdir(parents=True, exist_ok=True)
        partial = finished.with_suffix(".partial")
        command = [
            *("rustc", "--edition", "2024", "--crate-name", crate),
            *("--crate-type", "cdylib", "-O", "-C", "panic=abort"),
            *(str(source), "-o", str(partial)),
        ]
        built = subprocess.run(
            command, cwd=ROOT, env=env, capture_output=True, text=True
        )
        if built.returncode:
            raise RuntimeError(f"the library {crate} does not build:\n{built.stderr}")
        partial.rename(finished)
    return finished


def address_sanitizer(env: dict[str, str]) -> str:
    """The full path of ASan's library, which must load before any other; the dynamic
    linker does not find it by its bare name."""
    found = subprocess.run(
        ["gcc", "-print-file-name=libasan.so"],
        env=env,
        capture_output=True,
        text=True,
        check=True,
    ).stdout.strip()
    if not Path(found).is_absolute():
        raise RuntimeError("gcc has no libasan.so")
    return found


def thread_sanitizer(env: dict[str, str]) -> str:
    """The full path of TSan's library, which must load before any other."""
    found = subprocess.run(
        ["gcc", "-print-file-name=libtsan.so"],
        env=env,
        capture_output=True,
        text=True,
        check=True,
    ).stdout.strip()
    if not Path(found).is_absolute():
        raise RuntimeError("gcc has no libtsan.so")
    return found
