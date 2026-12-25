#!/usr/bin/env python3
"""Run CI's Clippy for 64-bit Windows and 32-bit Linux, which this host is not (#1449).

    python3 tools/platform-clippy.py [--base origin/rust-migration]

A lint can fire, or an `#[expect]` go unfulfilled, on one platform only: a cast loses
bits at one width, and code under a `cfg` compiles nowhere else. CI runs Clippy for
these targets in `native` and the merge group alone. Clippy needs a target's
`rust-std` and neither a linker nor C++. The first run adds the targets to the
project's Rust toolchain, which every worktree shares.

With --base, as preflight runs it, it checks only when the change since the base
touches Rust or what Cargo and Clippy read. It prints the CPU-seconds each target took.
"""

import argparse
import resource
import subprocess
import sys
import time
import tomllib
from pathlib import Path

import stacked_base
import vcs
from validation_execution import file_lock

import migration

ROOT = migration.ROOT
# ci-windows.yml's and ci-build.yml's.
TARGETS = ("x86_64-pc-windows-msvc", "i686-unknown-linux-gnu")
INPUTS = (
    "rust",
    ".cargo",
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    "migration/lints",
)


def rust_changed(base: str) -> bool:
    return bool(vcs.git("diff", "--name-only", base, "HEAD", "--", *INPUTS, cwd=ROOT))


def add_targets(env: dict[str, str]) -> None:
    """Add to the pinned toolchain the targets it lacks."""
    channel = tomllib.loads((ROOT / "rust-toolchain.toml").read_text())
    version = channel["toolchain"]["channel"]
    sysroot = subprocess.check_output(
        ["rustc", "--print", "sysroot"], cwd=ROOT, env=env, text=True
    ).strip()

    def missing() -> list[str]:
        libraries = Path(sysroot) / "lib/rustlib"
        return [t for t in TARGETS if not (libraries / t / "lib").is_dir()]

    if not missing():
        return
    with file_lock(migration.COMMON_LOCAL / "rust-target.lock", label="Rust target"):
        if targets := missing():
            print(f"Adding {', '.join(targets)} to Rust {version}", flush=True)
            add = ["rustup", "target", "add", *targets, "--toolchain", version]
            subprocess.run(add, cwd=ROOT, env=env, check=True)


def children_cpu() -> float:
    used = resource.getrusage(resource.RUSAGE_CHILDREN)
    return used.ru_utime + used.ru_stime


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", help="check only if the change since it touches Rust")
    args = parser.parse_args()
    if args.base and not rust_changed(stacked_base.gate_base(args.base)):
        print("Platform Clippy: no Rust changed")
        return 0
    env = migration.driver_environment()
    add_targets(env)
    failed = 0
    for target in TARGETS:
        started, cpu = time.monotonic(), children_cpu()
        command = migration.clippy_command("--target", target)
        run = subprocess.run(
            command,
            cwd=ROOT,
            env=env,
            check=False,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
        )
        if run.returncode:
            failed += 1
            print(migration.failure_output("rust-clippy", run.stdout))
        print(
            f"Clippy for {target}: exit {run.returncode} after "
            f"{time.monotonic() - started:.0f}s, {children_cpu() - cpu:.0f} CPU-seconds",
            flush=True,
        )
    return int(failed > 0)


if __name__ == "__main__":
    sys.exit(main())
