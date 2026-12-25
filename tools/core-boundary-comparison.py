#!/usr/bin/env python3
"""Run the #736 C++ calling-boundary sections against the original and the candidate.

tools/migration/core-boundary-comparison.cpp keeps only fork C++ glue observations
that Rust tests cannot make (#736 U and P). Each section builds once per label and must
pass its pinned-original literals in both; the encoded assertion modes compare
exit, stdout and normalized stderr between labels, and the packet section requires
the candidate's stdout to equal the original's at -O0 and -O2 -DNDEBUG.
Linux only (GNU ld --wrap).
"""

import argparse
import os
import re
import subprocess
from collections.abc import Sequence
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass
from pathlib import Path

import probe

FIXTURE = probe.ROOT / "tools/migration/core-boundary-comparison.cpp"
# Section: (optimization, defines, sources relative to the label's tree).
SECTIONS = {
    "INTEGER": (
        "-O0",
        ["-DSETTINGSGEN"],
        ["core/string_consumer.cpp", "core/string_builder.cpp", "core/utf8.cpp"],
    ),
    "UTF8": (
        "-O2",
        [],
        [
            "core/utf8.cpp",
            "core/string_consumer.cpp",
            "core/string_builder.cpp",
            "core/string_inplace.cpp",
        ],
    ),
    "MATH": ("-O2", [], ["core/math_func.cpp"]),
    "BYTES": ("-O2", [], ["string.cpp", "core/string_consumer.cpp"]),
}
ENCODED_SOURCES = [
    "core/string_builder.cpp",
    "core/string_consumer.cpp",
    "core/utf8.cpp",
]
ENCODED_FUNCTIONS = {
    "src/strings.cpp": (
        "EncodedString GetEncodedStringWithArgs(StringID str, std::span<const StringParameter> params)",
        "EncodedString EncodedString::ReplaceParam(size_t param, StringParameter &&data) const",
    ),
    "src/saveload/saveload.cpp": (
        "void FixSCCEncoded(std::string &str, bool fix_code)",
        "void FixSCCEncodedNegative(std::string &str)",
    ),
}
# The candidate's saveload.cpp keeps neither body; its fixture calls their adapter directly.
ENCODED_REFERENCE_ONLY = frozenset({"src/saveload/saveload.cpp"})
ENCODED_MODES = {
    "debug": [],
    "debug-with-assert": ["-DWITH_ASSERT"],
    "ndebug": ["-DNDEBUG"],
    "ndebug-with-assert": ["-DNDEBUG", "-DWITH_ASSERT"],
}
PACKET_SOURCES = [
    "network/core/packet.cpp",
    "string.cpp",
    "core/string_builder.cpp",
    "core/string_consumer.cpp",
    "core/string_inplace.cpp",
    "core/utf8.cpp",
]
PACKET_MODES = {"O0": ["-O0"], "O2": ["-O2", "-DNDEBUG"]}
SANITIZE = ["-fsanitize=address,undefined", "-fno-omit-frame-pointer", "-g", "-no-pie"]


def build(
    out: Path, name: str, label: str, section: str, flags: Sequence[probe.Argument]
) -> Path:
    source = dict(probe.LABELS)[label]
    binary = out / f"{label}-{name}"
    command = [
        probe.compiler(),
        "-std=c++20",
        "-DFMT_HEADER_ONLY",
        "-ffunction-sections",
        "-fdata-sections",
        f"-DCORE_BOUNDARY_{section}",
        "-I",
        source / "src",
        FIXTURE,
        *flags,
        "-Wl,--gc-sections",
        "-o",
        binary,
    ]
    if label == "candidate":
        command += probe.rust()
        if section == "MATH":
            command += ["-Wl,--wrap=openttd_rust_int_sqrt"]
            command += ["-Wl,--wrap=openttd_rust_soft_clamp"]
    probe.compile(command, f"{binary}.log")
    return binary


def scoped(out: Path, label: str, source: Path) -> Path:
    """The encoded section's original or candidate production bodies, verbatim."""
    header = '#include "stdafx.h"\n#include "strings_func.h"\n#include "core/string_builder.hpp"\n#include "core/string_consumer.hpp"\n#include "core/utf8.hpp"\n#include "table/control_codes.h"\n#ifdef WITH_RUST\n#include "rust/encoded_adapter.hpp"\n#endif\n'
    parts = [
        probe.body((source / filename).read_text(), signature + "\n{") + "\n"
        for filename, signatures in ENCODED_FUNCTIONS.items()
        if label == "reference" or filename not in ENCODED_REFERENCE_ONLY
        for signature in signatures
    ]
    path = out / f"{label}-encoded-scoped.cpp"
    path.write_text(header + "\n".join(parts))
    return path


def outcome(binary: Path, argument: str) -> tuple[int, bytes, bytes]:
    result = subprocess.run(
        [str(binary), argument], env=probe.ENV, capture_output=True, check=False
    )
    stderr = result.stderr
    # libc assertion paths differ between trees; keep the expression and signal.
    found = re.search(rb"Assertion [`'](.+)' failed", stderr)
    if result.returncode == -6 and found:
        stderr = b"assert-expression " + found[1] + b"\n"
    return result.returncode, result.stdout, stderr


@dataclass(frozen=True)
class SectionTask:
    section: str
    label: str
    source: Path
    optimization: str
    defines: list[str]
    sources: list[str]


@dataclass(frozen=True)
class EncodedTask:
    mode: str
    label: str
    source: Path
    flags: list[str]
    scoped_source: Path


@dataclass(frozen=True)
class PacketTask:
    mode: str
    label: str
    source: Path
    flags: list[str]


def _parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--jobs",
        type=int,
        default=min(4, os.cpu_count() or 1),
        help="maximum parallel compile/run tasks",
    )
    args = parser.parse_args()
    if args.jobs < 1:
        parser.error("--jobs must be positive")
    return args


def _worker_count(jobs: int) -> int:
    # Keep compile-only queue collection single-threaded for deterministic order.
    return 1 if os.environ.get("PROBE_COMPILE_QUEUE") else jobs


def _run_section(out: Path, task: SectionTask) -> None:
    flags: list[probe.Argument] = [
        task.optimization,
        *task.defines,
        *(task.source / "src" / name for name in task.sources),
    ]
    binary = build(out, task.section.lower(), task.label, task.section, flags)
    if probe.RUN:
        probe.execute([binary], binary, stderr="merged")


def _run_encoded(
    out: Path, task: EncodedTask
) -> tuple[str, str, list[tuple[int, bytes, bytes]] | None]:
    sources = [task.scoped_source]
    sources += [task.source / "src" / name for name in ENCODED_SOURCES]
    binary = build(
        out,
        f"encoded-{task.mode}",
        task.label,
        "ENCODED",
        ["-O0", *sources, *task.flags],
    )
    if not probe.RUN:
        return task.mode, task.label, None
    probe.execute([binary, "--logs"], f"{binary}-logs")
    results = [
        outcome(binary, argument)
        for argument in ("--assert-numeric", "--assert-string")
    ]
    return task.mode, task.label, results


def _run_encoded_sanitized(out: Path, scoped_source: Path) -> None:
    sources = [scoped_source]
    sources += [probe.ROOT / "src" / name for name in ENCODED_SOURCES]
    sanitized = build(
        out,
        "encoded-sanitized",
        "candidate",
        "ENCODED",
        ["-O0", *sources, "-DNDEBUG", *SANITIZE],
    )
    env = probe.ENV | {
        "ASAN_OPTIONS": "detect_leaks=1:abort_on_error=1",
        "UBSAN_OPTIONS": "halt_on_error=1:print_stacktrace=1",
    }
    for argument in ("--logs", "--copy-throw") if probe.RUN else ():
        probe.execute([sanitized, argument], f"{sanitized}{argument}", env=env)


def _run_packet(out: Path, task: PacketTask) -> tuple[str, str, bytes | None]:
    sources = [task.source / "src" / name for name in PACKET_SOURCES]
    binary = build(
        out,
        f"packet-{task.mode}",
        task.label,
        "PACKET",
        [*task.flags, "-DUNIX", "-Werror=mismatched-tags", *sources],
    )
    if not probe.RUN:
        return task.mode, task.label, None
    return task.mode, task.label, probe.execute([binary], binary)


def _check_encoded(
    results: list[tuple[str, str, list[tuple[int, bytes, bytes]] | None]],
) -> None:
    if not probe.RUN:
        return
    outcomes = {(mode, label): value for mode, label, value in results}
    for mode in ENCODED_MODES:
        if outcomes[(mode, "reference")] != outcomes[(mode, "candidate")]:
            raise RuntimeError(f"Encoded assertion outcomes differ in {mode}")


def _check_packet(out: Path, results: list[tuple[str, str, bytes | None]]) -> None:
    if not probe.RUN:
        return
    outputs = {(mode, label): value for mode, label, value in results}
    for mode in PACKET_MODES:
        reference = outputs[(mode, "reference")]
        candidate = outputs[(mode, "candidate")]
        if reference is None or not reference.endswith(b"packet boundary passed\n"):
            raise RuntimeError(f"Packet boundary stream incomplete in {mode}")
        if candidate is None:
            raise RuntimeError(f"Packet boundary candidate output missing in {mode}")
        probe.same(reference, candidate, f"packet-{mode}", out)


def main() -> None:
    args = _parse_args()
    out = probe.output("core-boundary-comparison")
    # Write each label's scoped source once before spawning parallel builds.
    scoped_sources = {
        label: scoped(out, label, source) for label, source in probe.LABELS
    }
    section_tasks = [
        SectionTask(section, label, source, optimization, defines, sources)
        for section, (optimization, defines, sources) in SECTIONS.items()
        for label, source in probe.LABELS
    ]
    encoded_tasks = [
        EncodedTask(mode, label, source, flags, scoped_sources[label])
        for mode, flags in ENCODED_MODES.items()
        for label, source in probe.LABELS
    ]
    packet_tasks = [
        PacketTask(mode, label, source, flags)
        for mode, flags in PACKET_MODES.items()
        for label, source in probe.LABELS
    ]
    with ThreadPoolExecutor(max_workers=_worker_count(args.jobs)) as pool:
        section_futures = [
            pool.submit(_run_section, out, task) for task in section_tasks
        ]
        encoded_futures = [
            pool.submit(_run_encoded, out, task) for task in encoded_tasks
        ]
        sanitized_future = pool.submit(
            _run_encoded_sanitized, out, scoped_sources["candidate"]
        )
        packet_futures = [pool.submit(_run_packet, out, task) for task in packet_tasks]
    for future in section_futures:
        future.result()
    _check_encoded([future.result() for future in encoded_futures])
    sanitized_future.result()
    _check_packet(out, [future.result() for future in packet_futures])
    builds = len(section_tasks) + len(encoded_tasks) + 1 + len(packet_tasks)
    probe.passed("Core boundary comparison", sections=len(SECTIONS) + 2, builds=builds)


if __name__ == "__main__":
    main()
