#!/usr/bin/env python3
"""Compare scoped Admin conversion gaps using unchanged pinned bodies and the real VM.

Limits: native Linux; the logger records entry text and state rather than
game-log storage; extra control allocations have different failure timing; the
unchanged ScriptAllocator reads a fixture-only script_max_memory_megabytes of 1.
"""

import argparse
import os
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass
from pathlib import Path

import probe

ROOT = probe.ROOT
REFERENCE = probe.REFERENCE
extract = probe.body
MODES = ("O0", "O2")


@dataclass(frozen=True)
class CompileTask:
    command: list[probe.Argument]
    log: Path


@dataclass(frozen=True)
class LinkTask:
    mode: str
    command: list[probe.Argument]
    executable: Path
    log: Path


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


def _write_fixtures(out: Path) -> tuple[Path, Path]:
    admin = (REFERENCE / "src/script/api/script_admin.cpp").read_text()
    event = (REFERENCE / "src/script/api/script_event_types.cpp").read_text()
    squirrel = (REFERENCE / "src/script/squirrel.cpp").read_text()
    bodies = {
        "outgoing": extract(admin, "bool ScriptAdminMakeJSON("),
        "incoming": extract(event, "static bool ScriptEventAdminPortReadValue("),
        "get_object": extract(event, "SQInteger ScriptEventAdminPort::GetObject("),
        "allocator": extract(squirrel, "struct ScriptAllocator {") + ";",
    }
    original = out / "original.cpp"
    original.write_text(
        '#include "stdafx.h"\n#include <squirrel.h>\n'
        # Without it the header includes <cassert> again, which resets `assert`.
        "#define JSON_ASSERT(x) assert(x)\n"
        f'#include "{REFERENCE}/src/3rdparty/nlohmann/json.hpp"\n'
        '#include "script/api/script_log.hpp"\n#include "script/script_instance.hpp"\n'
        + bodies["outgoing"].replace("ScriptAdminMakeJSON", "OriginalOutgoing")
        + "\n"
        + bodies["incoming"].replace(
            "ScriptEventAdminPortReadValue", "OriginalReadValue"
        )
        + "\n"
        + bodies["get_object"]
        .replace(
            "SQInteger ScriptEventAdminPort::GetObject(HSQUIRRELVM vm)",
            "SQInteger OriginalGetObject(HSQUIRRELVM vm, const std::string &raw)",
        )
        .replace("this->json", "raw")
        .replace("ScriptEventAdminPortReadValue", "OriginalReadValue")
        # What ScriptAdmin::Send does with the outgoing body.
        + "\nstd::optional<std::string> OriginalMakeJSON(HSQUIRRELVM vm, SQInteger index, int depth)\n"
        "{\n\tnlohmann::json json;\n"
        "\tif (!OriginalOutgoing(json, vm, index, depth)) return std::nullopt;\n"
        "\treturn json.dump();\n}\n"
    )
    allocator = out / "allocator.cpp"
    allocator.write_text(
        '#include "stdafx.h"\n#include "3rdparty/fmt/format.h"\n#include <cstdint>\n'
        '#include "error_func.h"\n#include "script/script_fatalerror.hpp"\n#include <squirrel.h>\n'
        + "static struct { struct { uint32_t script_max_memory_megabytes = 1; } script; } _settings_game;\n"
        + bodies["allocator"]
        + "\nScriptAllocator *_squirrel_allocator = nullptr;\n"
        + "void *sq_vm_malloc(SQUnsignedInteger n) { return _squirrel_allocator->Malloc(n); }\n"
        + "void *sq_vm_realloc(void *p, SQUnsignedInteger a, SQUnsignedInteger b) { return _squirrel_allocator->Realloc(p,a,b); }\n"
        + "void sq_vm_free(void *p, SQUnsignedInteger n) { _squirrel_allocator->Free(p,n); }\n"
        + "void BeginAllocator() { _settings_game.script.script_max_memory_megabytes = 1; _squirrel_allocator = new ScriptAllocator; }\n"
        + "size_t EndAllocator() { auto n = _squirrel_allocator->GetAllocatedSize(); delete _squirrel_allocator; _squirrel_allocator = nullptr; return n; }\n"
    )
    return original, allocator


def _build_flags() -> list[str]:
    return [
        probe.compiler(),
        "-std=c++20",
        "-DFMT_HEADER_ONLY",
        "-DWITH_RUST",
        "-DUNIX",
        "-ffunction-sections",
        "-fdata-sections",
        "-I",
        str(ROOT / "src"),
        "-I",
        str(ROOT / "src/3rdparty/squirrel/include"),
        "-I",
        str(ROOT / "src/script/api"),
        "-I",
        str(ROOT / "build-rust/generated"),
        "-I",
        str(ROOT / "build-rust/generated-abi"),
        "-I",
        str(ROOT / "build-rust/generated/script/api"),
        *probe.target_flags(),
    ]


def _common_compile_tasks(
    out: Path, flags: list[str], allocator: Path
) -> tuple[list[Path], list[CompileTask]]:
    # Retain the actual bundled VM; verify its sources remain unchanged.
    common_sources = sorted((ROOT / "src/3rdparty/squirrel/squirrel").glob("*.cpp"))
    vm_sources = sorted((ROOT / "src/3rdparty/squirrel").rglob("*.cpp")) + sorted(
        (ROOT / "src/3rdparty/squirrel").rglob("*.h")
    )
    for source in vm_sources:
        if source.read_bytes() != (REFERENCE / source.relative_to(ROOT)).read_bytes():
            raise RuntimeError(f"Bundled VM source changed: {source}")
    common_sources += [
        ROOT / "src/core/string_consumer.cpp",
        ROOT / "src/core/utf8.cpp",
        allocator,
    ]
    objects: list[Path] = []
    tasks: list[CompileTask] = []
    for number, source in enumerate(common_sources):
        obj = out / f"vm-{number}.o"
        tasks.append(
            CompileTask(
                command=[*flags, "-O2", "-c", str(source), "-o", str(obj)],
                log=out / f"vm-{number}-compile.log",
            )
        )
        objects.append(obj)
    return objects, tasks


def _mode_tasks(
    out: Path, flags: list[str], original: Path, objects: list[Path]
) -> tuple[list[CompileTask], list[LinkTask]]:
    sources = [
        ROOT / "tools/migration/admin-conversion-comparison.cpp",
        original,
        ROOT / "src/script/admin_conversion.cpp",
        ROOT / "src/script/api/script_admin.cpp",
        ROOT / "src/script/api/script_event_types.cpp",
    ]
    compile_tasks: list[CompileTask] = []
    link_tasks: list[LinkTask] = []
    for mode in MODES:
        mode_objs: list[Path] = []
        for index, source in enumerate(sources):
            obj = out / f"{mode}-{index}.o"
            compile_tasks.append(
                CompileTask(
                    command=[*flags, f"-{mode}", "-c", str(source), "-o", str(obj)],
                    log=out / f"{mode}-{index}-compile.log",
                )
            )
            mode_objs.append(obj)
        executable = out / f"comparison-{mode}"
        link_tasks.append(
            LinkTask(
                mode=mode,
                executable=executable,
                log=out / f"{mode}-compile.log",
                command=[
                    *flags,
                    f"-{mode}",
                    *map(str, mode_objs),
                    *map(str, objects),
                    *probe.rust(define=False),
                    "-Wl,--gc-sections",
                    "-Wl,--wrap=openttd_rust_admin_conversion_get_object",
                    "-Wl,--wrap=openttd_rust_admin_conversion_make_json",
                    "-Wl,--wrap=openttd_rust_admin_conversion_destroy",
                    "-o",
                    str(executable),
                ],
            )
        )
    return compile_tasks, link_tasks


def _run_compile(task: CompileTask) -> None:
    probe.compile(task.command, task.log)


def _run_link(out: Path, task: LinkTask) -> tuple[str, int]:
    probe.compile(task.command, task.log)
    # Each process compares original and candidate on the same live VM.
    # Instance-key hashes depend on allocation addresses: separate processes may
    # legitimately visit stringification collisions in a different order.
    if not probe.RUN:
        return task.mode, 0
    return task.mode, len(
        probe.execute([task.executable], out / task.mode).splitlines()
    )


def main() -> None:
    args = _parse_args()
    out = probe.output("admin-conversion-comparison")
    original, allocator = _write_fixtures(out)
    if probe.migration.rust_configuration(probe.BUILD)["platform"] != "Linux":
        raise RuntimeError(
            "GNU link wrapping in this exception/owner fixture currently requires native Linux"
        )
    flags = _build_flags()
    objects, common_tasks = _common_compile_tasks(out, flags, allocator)
    mode_compile_tasks, link_tasks = _mode_tasks(out, flags, original, objects)
    with ThreadPoolExecutor(max_workers=_worker_count(args.jobs)) as pool:
        compile_futures = [
            pool.submit(_run_compile, task)
            for task in common_tasks + mode_compile_tasks
        ]
        for future in compile_futures:
            future.result()
        link_futures = [pool.submit(_run_link, out, task) for task in link_tasks]
        link_results = [future.result() for future in link_futures]
    counts = (
        {f"{mode}_records": count for mode, count in link_results} if probe.RUN else {}
    )
    probe.passed("Admin conversion comparison", **counts)


if __name__ == "__main__":
    main()
