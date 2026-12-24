#!/usr/bin/env python3
"""Compare only identified ScriptList owner, real-VM and persistence gaps.

Full unchanged game regressions are primary; this closes only listed gaps.
Limits: command disabling uses a host bool sentinel; save/clone TileList bodies
are extracted unchanged without world population; modification-token wrap
after 2^31 changes and evaded invalid-iterator valuation are not exercised;
load nonnumeric/integer failed-getter and unrepresentable float cases are
excluded (#67). The cargo fixture initializes the scalar collector without
world validation; failed station/cargo/company policy and missing HasData
probes are unexecuted, while their validation and goods-guard bodies and
order are checked unchanged.
"""

import argparse
import os
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass
from pathlib import Path

import probe

ROOT = probe.ROOT
REFERENCE = probe.REFERENCE
BINDING_APIS = (("ai", "AI"), ("game", "GS"), ("template", "Template"))
MODES = ("O0", "O2")
EXPORTER = Path("cmake/scripts/SquirrelExport.cmake")


@dataclass(frozen=True)
class CompileTask:
    command: list[probe.Argument]
    log: Path


@dataclass(frozen=True)
class BindingTask:
    apilc: str
    apiuc: str
    label: str
    source: Path
    target: Path


@dataclass(frozen=True)
class LinkTask:
    mode: str
    label: str
    command: list[probe.Argument]
    binary: Path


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


def _write_allocator(out: Path) -> Path:
    squirrel = (REFERENCE / "src/script/squirrel.cpp").read_text()
    allocator_body = probe.body(squirrel, "struct ScriptAllocator {") + ";"
    if allocator_body not in (ROOT / "src/script/squirrel.cpp").read_text():
        raise RuntimeError("Original VM allocator changed")
    allocator = out / "allocator.cpp"
    allocator.write_text(
        '#include "stdafx.h"\n#include "3rdparty/fmt/format.h"\n#include "error_func.h"\n'
        '#include "script/script_fatalerror.hpp"\n#include <squirrel.h>\n'
        "static struct { struct { uint32_t script_max_memory_megabytes = 1; } script; } _settings_game;\n"
        + allocator_body
        + "\nScriptAllocator *_squirrel_allocator = nullptr;\n"
        "void *sq_vm_malloc(SQUnsignedInteger n) { return _squirrel_allocator->Malloc(n); }\n"
        "void *sq_vm_realloc(void *p, SQUnsignedInteger a, SQUnsignedInteger b) { return _squirrel_allocator->Realloc(p,a,b); }\n"
        "void sq_vm_free(void *p, SQUnsignedInteger n) { _squirrel_allocator->Free(p,n); }\n"
        "void BeginAllocator() { _squirrel_allocator = new ScriptAllocator; }\n"
        "size_t EndAllocator() { auto n = _squirrel_allocator->GetAllocatedSize(); delete _squirrel_allocator; _squirrel_allocator = nullptr; return n; }\n"
    )
    return allocator


def _write_tile_persistence(out: Path) -> Path:
    tile_source = (REFERENCE / "src/script/api/script_tilelist.cpp").read_text()
    signatures = (
        "bool ScriptTileList::SaveObject(",
        "ScriptObject *ScriptTileList::CloneObject(",
    )
    bodies = [probe.body(tile_source, signature) for signature in signatures]
    if any(
        body not in (ROOT / "src/script/api/script_tilelist.cpp").read_text()
        for body in bodies
    ):
        raise RuntimeError("TileList persistence/clone changed")
    tile = out / "tile-persistence.cpp"
    tile.write_text(
        '#include "stdafx.h"\n#include "script/api/script_tilelist.hpp"\n'
        + "\n".join(bodies)
        + "\n"
    )
    return tile


def _write_cargo_reducer(out: Path) -> None:
    # Scalar cargo gaps use exact original Update/SetValue/destructor and planned
    # traversal bodies. Only direct collector construction omits world lookup;
    # saved-game regressions remain the actual station/cargo validity evidence.
    station_source = (REFERENCE / "src/script/api/script_stationlist.cpp").read_text()
    candidate_station = (ROOT / "src/script/api/script_stationlist.cpp").read_text()
    validation = probe.body(station_source, "CargoCollector::CargoCollector(")
    validation_body = validation[
        validation.index("{") + 1 : validation.rfind("}")
    ].strip()
    active_station = candidate_station
    # The goods entry is the station record's in the candidate.
    candidate_validation = validation_body.replace("\n\t", "\n\t\t").replace(
        "Station::Get(station_id)->goods[cargo]",
        "Station::Get(station_id)->Record().goods[cargo]",
    )
    if candidate_validation not in active_station:
        raise RuntimeError("Station-before-cargo validation body/order changed")
    guards = "if (collector.GE() == nullptr) return;\n\tif (!collector.GE()->HasData()) return;"
    candidate_guards = guards.replace(
        "collector.GE()->HasData()", "HasData(*collector.GE())"
    )
    if candidate_guards not in active_station or guards not in station_source:
        raise RuntimeError("Null goods / HasData guard order changed")
    cargo_signatures = (
        "class CargoCollector {",
        "CargoCollector::~CargoCollector()",
        "void CargoCollector::SetValue()",
        "void CargoCollector::Update(",
    )
    cargo_bodies = {
        signature: probe.body(station_source, signature)
        for signature in cargo_signatures
    }
    initializer = station_source[
        station_source.index("CargoCollector::CargoCollector(") :
    ]
    initializer = initializer[: initializer.index("{")]
    cargo_text = "\n".join(
        body + (";" if name == "class CargoCollector {" else "")
        for name, body in cargo_bodies.items()
    )
    cargo_text = cargo_text.replace(
        cargo_bodies["void CargoCollector::Update("],
        "template <ScriptStationList_Cargo::CargoSelector Tselector>\n"
        + cargo_bodies["void CargoCollector::Update("],
    )
    cargo_text += "\n" + initializer + "{ /* Direct fixture: no world access. */ }\n"
    planned = probe.body(station_source, "void ScriptStationList_CargoPlanned::Add(")
    planned_loop = planned[
        planned.index("FlowStatMap::const_iterator iter") : planned.rfind("}")
    ]
    planned_loop = planned_loop.replace("collector.GE()->GetData().flows", "flows")
    cargo_text += (
        "\ntemplate <ScriptStationList_Cargo::CargoSelector Tselector>\nvoid OriginalCargoPlanned(CargoCollector &collector, const FlowStatMap &flows) {\n"
        + planned_loop
        + "}\n"
    )
    filtered = probe.body(
        station_source,
        "ScriptStationList_CargoPlannedFromByVia::ScriptStationList_CargoPlannedFromByVia(",
    )
    filtered_loop = filtered[
        filtered.index("FlowStatMap::const_iterator iter") : filtered.rfind("}")
    ]
    filtered_loop = filtered_loop.replace("collector.GE()->GetData().flows", "flows")
    cargo_text += (
        "\nvoid OriginalCargoFind(CargoCollector &collector, const FlowStatMap &flows, StationID from) {\nconstexpr auto CS_FROM_BY_VIA = ScriptStationList_Cargo::CS_FROM_BY_VIA;\n"
        + filtered_loop
        + "}\n"
    )
    cargo_text = cargo_text.replace("CargoCollector", "ReferenceCargoCollector")
    # Reader type deduction accepts both native shares and the Rust borrowing
    # facade; the copied reference traversal and reduction expressions stay intact.
    cargo_text = cargo_text.replace(
        "const FlowStat::SharesMap *shares", "const auto *shares"
    )
    cargo_text = cargo_text.replace(
        "FlowStat::SharesMap::const_iterator flow_iter", "auto flow_iter"
    )
    (out / "cargo-reducer.hpp").write_text(cargo_text)


def _run_binding(out: Path, task: BindingTask) -> tuple[str, str, bytes]:
    probe.compile(
        [
            "cmake",
            f"-DSCRIPT_API_SOURCE_FILE={task.source / 'src/script/api/squirrel_export.sq.hpp.in'}",
            f"-DSCRIPT_API_BINARY_FILE={task.target}",
            f"-DSCRIPT_API_FILE={task.source / 'src/script/api/script_list.hpp'}",
            f"-DAPIUC={task.apiuc}",
            f"-DAPILC={task.apilc}",
            "-P",
            str(task.source / EXPORTER),
        ],
        out / f"bindings-{task.label}-{task.apilc}-compile.log",
    )
    return task.apilc, task.label, task.target.read_bytes()


def _run_compile(task: CompileTask) -> None:
    probe.compile(task.command, task.log)


def _run_link(task: LinkTask) -> tuple[str, str, bytes]:
    probe.compile(task.command, f"{task.binary}.log")
    if not probe.RUN:
        return task.mode, task.label, b""
    return task.mode, task.label, probe.execute([task.binary], task.binary)


def _vm_compile_tasks(
    out: Path,
    flags: list[str],
    vm_sources: list[Path],
    allocator: Path,
) -> tuple[dict[str, list[Path]], list[CompileTask]]:
    # VM and allocator are real unchanged code. Each label uses its actual string
    # helpers and resolves relative includes beside its own source copy.
    objects: dict[str, list[Path]] = {}
    tasks: list[CompileTask] = []
    for group, source_root in (("reference", REFERENCE), ("rust", ROOT)):
        objects[group] = []
        group_flags: list[probe.Argument] = [
            *flags,
            *(["-DWITH_RUST"] if group == "rust" else []),
            "-O2",
            "-I",
            str(source_root / "src"),
            "-I",
            str(source_root / "src/3rdparty/squirrel/include"),
        ]
        for number, source in enumerate(vm_sources + [allocator]):
            if source.is_relative_to(REFERENCE):
                source = source_root / source.relative_to(REFERENCE)
            obj = out / f"vm-{group}-{number}.o"
            tasks.append(
                CompileTask(
                    command=[*group_flags, "-c", str(source), "-o", str(obj)],
                    log=out / f"vm-{group}-{number}-compile.log",
                )
            )
            objects[group].append(obj)
    return objects, tasks


def _mode_tasks(
    out: Path,
    flags: list[str],
    tile: Path,
    objects: dict[str, list[Path]],
) -> tuple[list[CompileTask], list[LinkTask]]:
    fixture = ROOT / "tools/migration/script-list-comparison.cpp"
    compile_tasks: list[CompileTask] = []
    link_tasks: list[LinkTask] = []
    for mode in MODES:
        for label, source in probe.LABELS:
            label_flags: list[probe.Argument] = [
                *flags,
                *(["-DWITH_RUST"] if label == "candidate" else []),
                f"-{mode}",
                "-I",
                source / "src",
                "-I",
                source / "src/3rdparty/squirrel/include",
            ]
            sources = [
                fixture,
                tile,
                source / "src/script/api/script_list.cpp",
                source / "src/core/string_consumer.cpp",
                source / "src/core/utf8.cpp",
            ]
            mode_objs: list[Path] = []
            for index, unit in enumerate(sources):
                obj = out / f"{label}-{mode}-{index}.o"
                compile_tasks.append(
                    CompileTask(
                        command=[*label_flags, "-c", unit, "-o", obj],
                        log=out / f"{label}-{mode}-{index}-compile.log",
                    )
                )
                mode_objs.append(obj)
            binary = out / f"{label}-{mode}"
            group = "rust" if label == "candidate" else "reference"
            link_tasks.append(
                LinkTask(
                    mode=mode,
                    label=label,
                    binary=binary,
                    command=[
                        *label_flags,
                        *mode_objs,
                        *objects[group],
                        *(probe.rust(define=False) if label == "candidate" else []),
                        "-Wl,--gc-sections",
                        "-o",
                        binary,
                    ],
                )
            )
    return compile_tasks, link_tasks


def _check_bindings(results: list[tuple[str, str, bytes]]) -> None:
    if not probe.RUN:
        return
    generated = {(apilc, label): content for apilc, label, content in results}
    for apilc, _apiuc in BINDING_APIS:
        if generated[(apilc, "reference")] != generated[(apilc, "candidate")]:
            raise RuntimeError(f"ScriptList {apilc} generated bindings changed")


def _check_outputs(out: Path, results: list[tuple[str, str, bytes]]) -> bytes:
    if not probe.RUN:
        return b""
    outputs = {(mode, label): data for mode, label, data in results}
    for mode in MODES:
        probe.same(
            outputs[(mode, "reference")],
            outputs[(mode, "candidate")],
            f"candidate-{mode}",
            out,
        )
    return outputs[(MODES[-1], "reference")]


def main() -> None:
    args = _parse_args()
    out = probe.output("script-list-comparison")
    allocator = _write_allocator(out)
    tile = _write_tile_persistence(out)
    _write_cargo_reducer(out)
    vm_sources = sorted((REFERENCE / "src/3rdparty/squirrel/squirrel").glob("*.cpp"))
    for source in vm_sources:
        if source.read_bytes() != (ROOT / source.relative_to(REFERENCE)).read_bytes():
            raise RuntimeError("Bundled VM source changed")
    # The inherited export parser tracks access markers without recognizing an
    # un-inherited nested helper class. Preserve the actual List API in all modes.
    if (ROOT / EXPORTER).read_bytes() != (REFERENCE / EXPORTER).read_bytes():
        raise RuntimeError("Original binding generator changed")
    flags = [
        probe.compiler(),
        "-std=c++20",
        "-DFMT_HEADER_ONLY",
        "-DUNIX",
        "-DPOINTER_IS_64BIT",
        "-Wno-multichar",
        "-ffunction-sections",
        "-fdata-sections",
        "-I",
        str(out),
        "-I",
        str(ROOT / "build-rust/generated"),
        "-I",
        str(ROOT / "build-rust/generated-abi"),
    ]
    # Compile-only mode (#933) runs no generator, and no compile reads the bindings.
    binding_tasks = [
        BindingTask(
            apilc, apiuc, label, source, out / f"bindings-{label}-{apilc}.sq.hpp"
        )
        for apilc, apiuc in (BINDING_APIS if probe.RUN else ())
        for label, source in probe.LABELS
    ]
    objects, vm_tasks = _vm_compile_tasks(out, flags, vm_sources, allocator)
    mode_compile_tasks, link_tasks = _mode_tasks(out, flags, tile, objects)
    with ThreadPoolExecutor(max_workers=_worker_count(args.jobs)) as pool:
        binding_futures = [
            pool.submit(_run_binding, out, task) for task in binding_tasks
        ]
        compile_futures = [
            pool.submit(_run_compile, task) for task in vm_tasks + mode_compile_tasks
        ]
        _check_bindings([future.result() for future in binding_futures])
        for future in compile_futures:
            future.result()
        link_futures = [pool.submit(_run_link, task) for task in link_tasks]
        link_results = [future.result() for future in link_futures]
    output = _check_outputs(out, link_results)
    probe.passed("ScriptList comparison", records_at_O0_and_O2=len(output.splitlines()))


if __name__ == "__main__":
    main()
