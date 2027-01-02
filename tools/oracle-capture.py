"""Recapture #736's frozen oracles from the pinned original and check them byte for byte.

Each recipe names the retired fixture at its scaffold commit, the patch in
tools/oracle-recipes/ that turns it into an original-only capture program, the
pinned bodies it includes, and the conversion of its printed stream into the
committed oracle. The program is built at -O0 and at -O2 -DNDEBUG against the
pinned sources only; both streams must match before conversion. No candidate
header, archive or library is compiled or linked. The recipes `window_descs` and
`toolbar_arrangements` build nothing: gdb reads the descriptions of windows from the reference
build, and calls its functions that choose the buttons of a toolbar.

    python3 tools/oracle-capture.py [name ...]

A recipe records how an oracle was made; it is provenance, not a CI check. A PR
that changes an oracle, a recipe or the pin reruns it for the oracles it touches.
"""

import argparse
import importlib.util
import itertools
import json
import os
import re
import shlex
import subprocess
import sys
from collections.abc import Callable, Iterable, Iterator, Sequence
from dataclasses import dataclass, field
from pathlib import Path
from typing import Protocol, cast

import probe

import migration

ROOT = migration.ROOT
RECIPES = ROOT / "tools/oracle-recipes"
KERNELS = ROOT / "rust/openttd-kernels/src"
GUI = ROOT / "rust/openttd-gui/src"
WIDTH = 100


def runs(refs: Sequence[int]) -> list[str]:
    """Case references with runs written `i*n`, wrapped at WIDTH characters."""
    tokens = []
    for value, group in itertools.groupby(refs):
        count = len(list(group))
        tokens.append(str(value) if count == 1 else f"{value}*{count}")
    rows: list[str] = []
    for token in tokens:
        if rows and len(rows[-1]) + 1 + len(token) <= WIDTH:
            rows[-1] += " " + token
        else:
            rows.append(token)
    return rows


def section(name: str, outputs: Iterable[str]) -> list[str]:
    """One oracle.rs section: each distinct output once, then the case references."""
    ids: dict[str, int] = {}
    refs = [ids.setdefault(output, len(ids)) for output in outputs]
    return ["@@ " + name, *ids, "%%", *runs(refs)]


def nested(lengths: Sequence[int], order: Sequence[int]) -> Iterator[int]:
    """Original-order indices of a nest of `lengths`, enumerated outermost-first in `order`."""
    strides = [1] * len(lengths)
    for d in reversed(range(len(lengths) - 1)):
        strides[d] = strides[d + 1] * lengths[d + 1]
    for digits in itertools.product(*(range(lengths[d]) for d in order)):
        yield sum(v * strides[d] for d, v in zip(order, digits, strict=True))


def streams(lines: Sequence[str]) -> dict[str, list[str]]:
    """Printed `<stream> <fields>` lines grouped by stream, in print order."""
    out: dict[str, list[str]] = {}
    for line in lines:
        name, _, rest = line.partition(" ")
        out.setdefault(name, []).append(rest)
    return out


def income(lines: Sequence[str]) -> list[str]:
    s = streams(lines)
    lengths = (7, 3, 5, 7, 6, 7, 6)
    cases = s["income"]
    return [
        *section(
            "income",
            (
                " ".join(cases[i].split()[:2])
                for i in nested(lengths, (3, 6, 0, 1, 2, 4, 5))
            ),
        ),
        *section(
            "var18",
            (cases[i].split()[2] for i in nested(lengths, (5, 4, 3, 6, 1, 2, 0))),
        ),
        *section("transfer", (" ".join(v.split()[:2]) for v in s["transfer"])),
        *section("transfer-callback", (" ".join(v.split()[2:]) for v in s["transfer"])),
        *section("invalid", s["invalid"]),
    ]


def pool(lines: Sequence[str]) -> list[str]:
    s = streams(lines)
    return [*section("lifetime", s["lifetime"]), *section("cursor", s["cursor"])]


def tile_loop(lines: Sequence[str]) -> list[str]:
    s = streams(lines)
    return [*section("loop", s["loop"]), *section("mutation", s["mutation"])]


def tunnel(lines: Sequence[str]) -> list[str]:
    return section("tunnel", streams(lines)["tunnel"])


def pair_runs(pairs: Sequence[tuple[int, int]]) -> list[str]:
    """Ordered (random, parameter) pairs as greedy `count:first1:first2:delta1:delta2`
    runs, each delta modulo 2^32 and taken from the run's first two pairs."""
    runs = []
    i = 0
    while i < len(pairs):
        j = i
        delta = (0, 0)
        if i + 1 < len(pairs):
            delta = tuple(
                (b - a) % 2**32 for a, b in zip(pairs[i], pairs[i + 1], strict=True)
            )
            j = i + 1
            while (
                j + 1 < len(pairs)
                and tuple(
                    (b - a) % 2**32 for a, b in zip(pairs[j], pairs[j + 1], strict=True)
                )
                == delta
            ):
                j += 1
        first = pairs[i]
        runs.append(f"{j - i + 1}:{first[0]}:{first[1]}:{delta[0]}:{delta[1]}")
        i = j + 1
    return runs


def production(lines: Sequence[str]) -> list[str]:
    outputs = []
    for case in streams(lines)["I"]:
        fields = [int(v) for v in case.split()]
        pairs = [(fields[i], fields[i + 1]) for i in range(10, len(fields), 2)]
        outputs.append(" ".join([*map(str, fields[:10]), *pair_runs(pairs)]))
    return section("I", outputs)


# The builtin animation nest: seed, tick, gfx, frame, loop, ambient, custom.
BUILTIN = (4, 22, 15, 26, 3, 2, 2)


def builtin_skipped(index: Sequence[int]) -> bool:
    """The capture skips the toffee quarry (gfx 165, index 12) past its 70-entry table
    (frame 70, index 15, onwards)."""
    return index[2] == 12 and index[3] >= 15


def industry_lifecycle(lines: Sequence[str]) -> list[str]:
    s = streams(lines)
    present = [
        i
        for i in itertools.product(*(range(n) for n in BUILTIN))
        if not builtin_skipped(i)
    ]
    cases = dict(zip(present, s["B"], strict=True))
    # Stored custom, gfx, tick, frame, loop, ambient, seed outermost-first, for long runs.
    order = (6, 2, 1, 3, 4, 5, 0)
    stored = []
    for digits in itertools.product(*(range(BUILTIN[d]) for d in order)):
        index = [0] * len(BUILTIN)
        for d, v in zip(order, digits, strict=True):
            index[d] = v
        if not builtin_skipped(index):
            stored.append(cases[tuple(index)])
    return [
        *section("toffee", s["T"]),
        *section("lifecycle", s["L"]),
        *section("builtin", stored),
        *section("acceptance", s["A"]),
    ]


def linkgraph_schedule(lines: Sequence[str]) -> list[str]:
    return section("trace", streams(lines)["trace"])


def train_edge(lines: Sequence[str]) -> list[str]:
    """Curve limits with even (original-model) trials first, then the swaps in trial order."""
    s = streams(lines)
    curve = s["curve"][0::2] + s["curve"][1::2]
    return section("curve", curve) + section("swap", s["swap"])


def by_stream(lines: Sequence[str]) -> list[str]:
    """One section per stream, in print order: for `auth_endpoints` each endpoint result in
    call order, both roles interleaved; for `blitters` each observation of one blitter."""
    s = streams(lines)
    return [line for case, results in s.items() for line in section(case, results)]


def policy(lines: Sequence[str]) -> list[str]:
    s = streams(lines)
    return [line for kind in "HRZAP" for line in section(kind, s[kind])]


def sea_set(lines: Sequence[str]) -> list[str]:
    """Each stream's insert summary and cutoff result, then each set's tiles in iteration order."""
    s = streams(lines)
    orders: dict[str, list[str]] = {}
    for line in s["order"]:
        name, _, tile = line.partition(" ")
        orders.setdefault(name, []).append(tile)
    return [
        *section("insert", s["insert"]),
        *section("cutoff", s["cutoff"]),
        *(
            row
            for name, tiles in orders.items()
            for row in section(f"order-{name}", tiles)
        ),
    ]


def yapf_base(lines: Sequence[str]) -> list[str]:
    """Each stream's printed rows, the dump streams' text lines among them, in print order."""
    s = streams(lines)
    return [
        *(
            row
            for name in ("chain", "slot", "heap", "names", "dump1", "dump2")
            for row in section(name, s[name])
        )
    ]


def engine_tables(lines: Sequence[str]) -> list[str]:
    return section("engine", streams(lines)["engine"])


def cargo_tables(lines: Sequence[str]) -> list[str]:
    s = streams(lines)
    return [row for name in ("cargo", "climate") for row in section(name, s[name])]


def airport_tables(lines: Sequence[str]) -> list[str]:
    s = streams(lines)
    names = ("machine", "position", "spec", "tile")
    return [row for name in names for row in section(name, s[name])]


def industry_house_tables(lines: Sequence[str]) -> list[str]:
    s = streams(lines)
    names = ("industry", "layout", "tile", "house")
    return [row for name in names for row in section(name, s[name])]


def type_tables(lines: Sequence[str]) -> list[str]:
    s = streams(lines)
    return [row for name in ("rail", "road") for row in section(name, s[name])]


def setting_tables(lines: Sequence[str]) -> list[str]:
    return [row for name, rows in streams(lines).items() for row in section(name, rows)]


def manager_faces(lines: Sequence[str]) -> list[str]:
    return list(lines)


def orders(lines: Sequence[str]) -> list[str]:
    """Each kind's cases: a case's length, then its elements' sorted IDs in rows."""
    return [row for name, rows in streams(lines).items() for row in section(name, rows)]


# The original's command headers and bodies name these parameters differently; the port's
# structs follow the bodies.
BODY_NAMES = {
    ("CmdIndustrySetProduction", "text"): "custom_news",
    ("CmdPlaceHouse", "house_protected"): "is_protected",
}


def spelled(name: str) -> str:
    """A C++ type as its prototype spells it, without `const &`; `Owner` is an alias."""
    name = name.removeprefix("const ").rstrip(" &")
    return "CompanyID" if name == "Owner" else name


def command_arguments(lines: Sequence[str]) -> list[str]:
    """Each command's parameter names and types and its result types, the bytes read and
    written back, and the callbacks it accepts.

    The program prints the types it compiled; an integer by its width and any other as the
    compiler names it, after `?`. The prototypes give the parameters' names, and those other
    types' names, each of which must stand for one compiled type.
    """
    headers = "\n".join(
        path.read_text() for path in sorted((probe.REFERENCE / "src").glob("*_cmd.h"))
    )
    prototypes = {
        name: (result, parameters)
        for result, name, parameters in re.findall(
            r"^(CommandCost|std::tuple<[^;()]*>) (Cmd\w+)\(DoCommandFlags flags"
            r"(?:, )?([^;]*)\);",
            headers,
            re.MULTILINE,
        )
    }
    s = streams(lines)
    names: list[str] = []
    commands: list[str] = []
    compiled_as: dict[str, str] = {}
    for index, row in enumerate(s["command"]):
        number, name, location, *types = row.split()
        assert int(number) == index
        names.append(name)
        result, parameters = prototypes[name]
        declared = [p.rsplit(maxsplit=1) for p in parameters.split(", ") if p]
        fields = [parameter.lstrip("&") for _, parameter in declared]
        spellings = [spelled(kind) for kind, _ in declared]
        results = result.removeprefix("std::tuple<").removesuffix(">").split(", ")[1:]
        arrow = types.index("->")
        assert arrow == len(fields) and len(types) == arrow + 1 + len(results)
        for i, spelling in enumerate([*spellings, "->", *map(spelled, results)]):
            if types[i].startswith("?"):
                assert compiled_as.setdefault(spelling, types[i]) == types[i], spelling
                types[i] = spelling
        named = [
            f"{BODY_NAMES.get((name, parameter), parameter)}:{kind}"
            for parameter, kind in zip(fields, types[:arrow], strict=True)
        ]
        commands.append(" ".join([name, location, *named, *types[arrow:]]))
    assert len(set(compiled_as.values())) == len(compiled_as)
    tuples = [
        section(
            stream,
            (
                " ".join([names[int(n)], *rest])
                for n, *rest in map(str.split, s[stream])
            ),
        )
        for stream in ("arguments", "results")
    ]
    callbacks = (probe.REFERENCE / "src/network/network_command.cpp").read_text()
    callbacks = callbacks[callbacks.index("_callback_tuple = std::make_tuple(") :]
    callbacks = callbacks[: callbacks.index(");")]
    return [
        *section("command", commands),
        *itertools.chain(*tuples),
        *section(
            "callback",
            re.findall(
                r"^\t(?:\(CommandCallback \*\)|&)(\w+)", callbacks, re.MULTILINE
            ),
        ),
        *section("accepted", (row.partition(" ")[2] for row in s["accepted"])),
        *section("traits", (row.partition(" ")[2] for row in s["traits"])),
    ]


@dataclass(frozen=True)
class Recipe:
    # Below the core crate's sources, or a whole path.
    oracle: str | Path
    # The retired fixture as `commit:path`, or None when the patch creates the program.
    fixture: str | None
    convert: Callable[[Sequence[str]], list[str]]
    # (include name, pinned source, start marker, end marker): bodies in source order.
    # An empty end marker takes the body through its matching brace (probe.body).
    extract: tuple[tuple[str, str, str, str], ...] = ()
    sources: tuple[str, ...] = ()
    flags: tuple[str, ...] = field(default=("-DUNIX",))
    # Library flags appended after all sources on the link command line.
    libs: tuple[str, ...] = ()
    # The retired Python driver as `commit:path`: its CASES and scenario() drive the
    # program as two endpoint processes and print `<case> <result>` for each call.
    driver: str | None = None
    # A script of tools/oracle-recipes/ that gdb runs on the reference build, in place of a
    # program: it reads what the original holds when `main` begins.
    debugger: str | None = None
    # Optional hook run before compiling to generate input headers in `out`.
    prepare: Callable[[Path], None] | None = None
    # Retired console adapter sources (`commit:path`, first compiled) relinked strictly against
    # `migration.REFERENCE_BUILD`'s `openttd`, driven by a Python script in `tools/oracle-recipes/`.
    console_sources: tuple[str, ...] = ()
    console_script: str | None = None


def prepare_heightmap_inputs(out: Path) -> None:
    """Emit all 210 PNG/BMP inputs of `tools/simulation/heightmap_files.py` and a manifest."""
    from simulation import heightmap_files

    inputs_dir = out / "heightmap-inputs"
    inputs_dir.mkdir(exist_ok=True)
    lines = [
        "#pragma once",
        "#include <cstddef>",
        "struct HeightmapInputCase { const char *name; bool is_png; };",
        "static const HeightmapInputCase HEIGHTMAP_INPUTS[] = {",
    ]
    for name, given in heightmap_files.heightmap_inputs().items():
        if given.data is not None:
            (inputs_dir / name).write_bytes(given.data)
        else:
            (inputs_dir / name).unlink(missing_ok=True)
        is_png = "true" if name.endswith(".png") else "false"
        lines.append(f'\t{{ "{name}", {is_png} }},')
    lines.append("};")
    (out / "heightmap-inputs.inc").write_text("\n".join(lines) + "\n")


def heightmap_codec(lines: Sequence[str]) -> list[str]:
    """Strip expected ancillary libpng warnings and emit `case`, `dim-stderr`, and `load-stderr`."""
    from simulation import heightmap_files

    inputs = heightmap_files.heightmap_inputs()
    s = streams(lines)
    cases = s["case"]
    dim_stderr: list[str] = []
    load_stderr: list[str] = []
    for kind, target in (("dim-stderr", dim_stderr), ("load-stderr", load_stderr)):
        for row in s[kind]:
            name, _, raw = row.partition(" ")
            said = [] if raw == "-" else raw.split(" | ")
            for dropped in inputs[name].ancillary:
                try:
                    del said[said.index(dropped)]
                except ValueError:
                    raise RuntimeError(
                        f"{name} ({kind}): missing ancillary line {dropped!r} in {said!r}"
                    ) from None
            target.append(" | ".join(said) if said else "-")
    return [
        *section("case", cases),
        *section("dim-stderr", dim_stderr),
        *section("load-stderr", load_stderr),
    ]


def prepare_midi_songs(out: Path) -> None:
    """Emit all 41 songs of `tools/simulation/midi.py` plus `APPLAUDED` as C++ byte tables."""
    from simulation import midi

    songs = [
        *[(s.name, s.data, False) for s in midi.LOADED],
        *[(s.name, s.data, False) for s in midi.REFUSED],
        ("a DOS song", midi.DOS_SONG, True),
        ("an endless DOS song", midi.ENDLESS_SONG, True),
    ]
    lines = ["#pragma once", "#include <cstddef>", "#include <cstdint>"]
    for index, (_, data, _) in enumerate(songs):
        hex_bytes = ", ".join(f"0x{b:02x}" for b in data)
        lines.append(f"static const uint8_t MIDI_SONG_{index}[] = {{ {hex_bytes} }};")
    applauded = ", ".join(f"0x{b:02x}" for b in midi.APPLAUDED)
    lines.append(f"static const uint8_t MIDI_DOS_APPLAUDED[] = {{ {applauded} }};")
    lines.append(
        "struct MidiSongCase { const char *name; const uint8_t *data; size_t len; bool is_dos; };"
    )
    lines.append("static const MidiSongCase MIDI_SONGS[] = {")
    for index, (name, data, is_dos) in enumerate(songs):
        flag = "true" if is_dos else "false"
        lines.append(f'\t{{ "{name}", MIDI_SONG_{index}, {len(data)}, {flag} }},')
    lines.append("};")
    (out / "midi-songs.inc").write_text("\n".join(lines) + "\n")


RECIPE: dict[str, Recipe] = {
    "heightmap_codec": Recipe(
        oracle="heightmap/codec-oracle.txt",
        fixture=None,
        convert=heightmap_codec,
        extract=(
            (
                "heightmap-original.inc",
                "src/heightmap.cpp",
                "static const uint MAX_HEIGHTMAP_SIDE_LENGTH_IN_PIXELS",
                "\n/**\n * Converts a given greyscale map",
            ),
            (
                "heightmap-original.inc",
                "src/heightmap.cpp",
                "static bool ReadHeightMap(",
                "\n/**\n * Load a heightmap from file",
            ),
        ),
        sources=("src/bmp.cpp", "src/random_access_file.cpp"),
        prepare=prepare_heightmap_inputs,
        flags=(
            "-DUNIX",
            "-DWITH_PNG",
            "-DFMT_HEADER_ONLY",
            "-Wno-multichar",
            "-I",
            str(probe.migration.REFERENCE_BUILD / "generated"),
        ),
        libs=("-lpng16", "-lz"),
    ),
    "midi_file": Recipe(
        oracle="midifile/reader/midi-file-oracle.txt",
        fixture=None,
        convert=by_stream,
        extract=(
            (
                "midifile-original.inc",
                "src/music/midifile.cpp",
                "static MidiFile *_midifile_instance = nullptr;",
                "\nstd::string MidiFile::GetSMFFile(",
            ),
        ),
        prepare=prepare_midi_songs,
        flags=("-DUNIX",),
    ),
    "win32_music": Recipe(
        oracle="dmusic/win32-music-oracle.txt",
        fixture=None,
        convert=by_stream,
        extract=(
            (
                "win32-m-original.inc",
                "src/music/win32_m.cpp",
                "struct PlaybackSegment {",
                "\nstatic FMusicDriver_Win32",
            ),
            (
                "win32-m-original.inc",
                "src/music/win32_m.cpp",
                "static uint8_t ScaleVolume(",
                "\nvoid MusicDriver_Win32::PlaySong(",
            ),
            (
                "dmusic-original.inc",
                "src/music/dmusic.cpp",
                "static constexpr REFERENCE_TIME MS_TO_REFTIME",
                "\nstatic FMusicDriver_DMusic",
            ),
            (
                "dmusic-original.inc",
                "src/music/dmusic.cpp",
                "bool DLSFile::ReadDLSArticulation(",
                "\nstd::optional<std::string_view> MusicDriver_DMusic::Start(",
            ),
        ),
        flags=("-DUNIX",),
    ),
    "command_arguments": Recipe(
        oracle="endian_buffer/command-arguments-oracle.txt",
        fixture=None,
        convert=command_arguments,
        extract=tuple(
            (include, "src/network/network_command.cpp", start, end)
            for include, start, end in (
                (
                    "command-callbacks-original.inc",
                    "/** Typed list of all possible callbacks. */",
                    "\n#ifdef SILENCE_GCC_FUNCTION_POINTER_CAST",
                ),
                (
                    "command-unpack-original.inc",
                    "inline constexpr size_t _callback_tuple_size",
                    "\n\ntemplate <size_t... i>",
                ),
                (
                    "command-unpack-original.inc",
                    "template <typename T> struct CallbackArgsHelper;",
                    "\n\n/* Helpers to generate the command dispatch table",
                ),
                (
                    "command-unpack-original.inc",
                    "template <Commands Tcmd, size_t cb> static void UnpackNetworkCommand(",
                    "\ntemplate <Commands Tcmd> static void NetworkReplaceCommandClientId(",
                ),
                (
                    "command-unpack-original.inc",
                    "using UnpackNetworkCommandProc =",
                    "\nusing UnpackDispatchT",
                ),
                (
                    "command-unpack-original.inc",
                    "template <Commands Tcmd, size_t Tcb>\nconstexpr",
                    "\n\ntemplate <Commands Tcmd, size_t... i>",
                ),
            )
        ),
        # The original's strgen wrote table/strings.h into the reference build. No callback
        # or command body is linked: the program compares their types alone.
        flags=(
            "-DUNIX",
            "-DFMT_HEADER_ONLY",
            "-Wno-multichar",
            "-ffunction-sections",
            "-fdata-sections",
            "-Wl,--gc-sections",
            "-I",
            str(probe.migration.REFERENCE_BUILD / "generated"),
        ),
    ),
    "blitters": Recipe(
        oracle="blitter/oracle.txt",
        fixture=None,
        convert=by_stream,
        sources=(
            "src/blitter/32bpp_anim.cpp",
            "src/blitter/32bpp_anim_sse2.cpp",
            "src/blitter/32bpp_anim_sse4.cpp",
            "src/blitter/32bpp_base.cpp",
            "src/blitter/32bpp_optimized.cpp",
            "src/blitter/32bpp_simple.cpp",
            "src/blitter/32bpp_sse2.cpp",
            "src/blitter/32bpp_sse4.cpp",
            "src/blitter/32bpp_ssse3.cpp",
            "src/blitter/40bpp_anim.cpp",
            "src/blitter/8bpp_base.cpp",
            "src/blitter/8bpp_optimized.cpp",
            "src/blitter/8bpp_simple.cpp",
            "src/blitter/null.cpp",
            "src/cpu.cpp",
            "src/palette.cpp",
        ),
        # CMake defines POINTER_IS_64BIT, which chooses between two bodies of the SSE4 blitters.
        flags=(
            "-DUNIX",
            "-DWITH_SSE",
            "-DPOINTER_IS_64BIT",
            "-DFMT_HEADER_ONLY",
            "-Wno-multichar",
        ),
    ),
    "engine_tables": Recipe(
        oracle="table/engines-oracle.txt",
        fixture=None,
        convert=engine_tables,
        extract=(
            (
                "engine-tables-original.inc",
                "src/table/engines.h",
                "/**\n * Writes the properties of a train into the EngineInfo struct.",
                "\n#endif /* ENGINES_H */",
            ),
        ),
        flags=("-DUNIX", "-DFMT_HEADER_ONLY", "-Wno-multichar"),
    ),
    "cargo_tables": Recipe(
        oracle="table/cargo_const-oracle.txt",
        fixture=None,
        convert=cargo_tables,
        # The original's strgen wrote table/strings.h into the reference build.
        flags=(
            "-DUNIX",
            "-DFMT_HEADER_ONLY",
            "-I",
            str(probe.migration.REFERENCE_BUILD / "generated"),
        ),
    ),
    "airport_tables": Recipe(
        oracle="table/airport_movement-oracle.txt",
        fixture=None,
        convert=airport_tables,
        extract=(
            (
                "airport-original.inc",
                "src/airport.cpp",
                "/**\n * Define a generic airport.",
                "\n/**\n * Rotate the airport moving data",
            ),
            (
                "airport-original.inc",
                "src/airport.cpp",
                "AirportFTAClass::AirportFTAClass(",
                "\n/**\n * Get the finite state machine",
            ),
        ),
        # The original's strgen wrote table/strings.h into the reference build. The headers'
        # unused inline functions name globals that no source here defines.
        flags=(
            "-DUNIX",
            "-DFMT_HEADER_ONLY",
            "-ffunction-sections",
            "-Wl,--gc-sections",
            "-I",
            str(probe.migration.REFERENCE_BUILD / "generated"),
        ),
    ),
    "industry_house_tables": Recipe(
        oracle="table/build_industry-oracle.txt",
        fixture=None,
        convert=industry_house_tables,
        # The original's strgen wrote table/strings.h into the reference build. The headers'
        # unused inline functions name globals that no source here defines.
        flags=(
            "-DUNIX",
            "-DFMT_HEADER_ONLY",
            "-ffunction-sections",
            "-Wl,--gc-sections",
            "-I",
            str(probe.migration.REFERENCE_BUILD / "generated"),
        ),
    ),
    "manager_faces": Recipe(
        oracle="company_manager_face/oracle.txt",
        fixture=None,
        convert=manager_faces,
        extract=(
            (
                "manager-faces-original.inc",
                "src/core/random_func.cpp",
                "uint32_t Randomizer::Next()",
                "",
            ),
            (
                "manager-faces-original.inc",
                "src/company_cmd.cpp",
                "static std::vector<FaceSpec> _faces;",
                "/**\n * Get a face code representation",
            ),
            (
                "manager-faces-original.inc",
                "src/company_cmd.cpp",
                "std::optional<CompanyManagerFace> ParseCompanyManagerFaceCode(",
                "",
            ),
            (
                "manager-faces-original.inc",
                "src/saveload/company_sl.cpp",
                "static const FaceVar *FindFaceVar(",
                "",
            ),
            (
                "manager-faces-original.inc",
                "src/saveload/company_sl.cpp",
                "CompanyManagerFace ConvertFromOldCompanyManagerFace(",
                "",
            ),
        ),
        sources=("src/core/string_consumer.cpp", "src/core/utf8.cpp"),
        # The original's strgen wrote table/strings.h into the reference build.
        flags=(
            "-DUNIX",
            "-DFMT_HEADER_ONLY",
            "-I",
            str(probe.migration.REFERENCE_BUILD / "generated"),
        ),
    ),
    "std_sort": Recipe(
        oracle="std_sort/order-oracle.txt",
        fixture=None,
        convert=orders,
    ),
    "viewport_drag": Recipe(
        oracle="viewport/drag-oracle.txt",
        fixture=None,
        convert=orders,
        extract=(
            (
                "map.inc",
                "src/map.cpp",
                "extern const TileIndexDiffC _tileoffs_by_dir[] = {",
                "\n\n/**",
            ),
            ("map.inc", "src/map.cpp", "uint DistanceManhattan(", ""),
            (
                "autorail.inc",
                "src/table/autorail.h",
                "static const HighLightStyle _autorail_piece",
                "",
            ),
            (
                "drag.inc",
                "src/viewport.cpp",
                "static HighLightStyle GetAutorailHT(",
                "",
            ),
            (
                "drag.inc",
                "src/viewport.cpp",
                "bool TileHighlightData::IsDraggingDiagonal(",
                "",
            ),
            (
                "drag.inc",
                "src/viewport.cpp",
                "/**\n * returns information about the 2x1 piece",
                "/**\n * Handle the mouse while dragging",
            ),
            ("drag.inc", "src/viewport.cpp", "static void ClampSmoothScroll(", ""),
        ),
        flags=("-DUNIX", "-DFMT_HEADER_ONLY"),
    ),
    "kdtree": Recipe(
        oracle="kdtree/order-oracle.txt",
        fixture=None,
        convert=orders,
    ),
    "viewport_sorter": Recipe(
        oracle="viewport/sorter-oracle.txt",
        fixture=None,
        convert=orders,
        extract=(
            (
                "record.inc",
                "src/viewport_sprite_sorter.h",
                "/** Parent sprite that should be drawn */",
                "/** Type for method for checking",
            ),
            (
                "plain.inc",
                "src/viewport.cpp",
                "static void ViewportSortParentSprites(",
                "",
            ),
            (
                "sse41.inc",
                "src/viewport_sprite_sorter_sse4.cpp",
                "#ifdef POINTER_IS_64BIT",
                "/**\n * Check whether the current CPU",
            ),
        ),
        flags=(
            "-DUNIX",
            "-DFMT_HEADER_ONLY",
            "-I",
            str(probe.migration.REFERENCE_BUILD / "generated"),
        ),
    ),
    "sea_set": Recipe(
        oracle="landscape_generation/sea-set-oracle.txt",
        fixture=None,
        convert=sea_set,
        extract=(
            (
                "sea-map-original.inc",
                "src/map.cpp",
                "extern const TileIndexDiffC _tileoffs_by_diagdir[] = {",
                "\n\n/**",
            ),
            ("sea-map-original.inc", "src/map.cpp", "uint DistanceFromEdge(", ""),
            (
                "sea-count-original.inc",
                "src/landscape.cpp",
                "static bool CountConnectedSeaTiles(",
                "",
            ),
        ),
    ),
    "session_pause": Recipe(
        oracle="session/pause-oracle.txt",
        fixture=None,
        convert=lambda lines: [
            *section("pause", streams(lines)["pause"]),
            *section("query", streams(lines)["query"]),
        ],
        extract=(
            (
                "session-pause-original.inc",
                "src/misc_cmd.cpp",
                "CommandCost CmdPause(",
                "",
            ),
            (
                "session-pause-flags.inc",
                "src/command_type.h",
                "enum class DoCommandFlag : uint8_t {",
                "/**\n * Command flags for the command table",
            ),
        ),
    ),
    "policy": Recipe(
        oracle="town/policy-oracle.txt",
        fixture="45843e22f6:tools/simulation/town-reference-gaps.cpp",
        convert=policy,
        extract=tuple(
            ("town-tunnel-original.hpp", "src/town_cmd.cpp", signature, "")
            for signature in (
                "static bool CanRoadContinueIntoNextTile(",
                "static bool GrowTownWithTunnel(",
                "template <>\nTown::SuppliedHistory SumHistory(",
                "void SetTownRatingTestMode(",
                "static int GetRating(",
                "void ChangeTownRating(",
                "void UpdateTownRadius(",
                "CommandCost CheckIfAuthorityAllowsNewStation(",
                "CommandCost CheckforTownRating(",
            )
        )
        + (
            (
                "town-percent-original.hpp",
                "src/town.h",
                "uint8_t PctTransported() const",
                "",
            ),
        ),
        flags=("-DUNIX", "-fno-strict-overflow"),
    ),
    "production": Recipe(
        oracle="industry/production-oracle.txt",
        fixture="45843e22f6:tools/migration/industry-production-gap.cpp",
        convert=production,
        extract=(
            (
                "industry-production-reference.inc",
                "src/newgrf_industries.cpp",
                "void IndustryProductionCallback(Industry *ind, int reason)",
                "/**\n * Check whether an industry temporarily",
            ),
        ),
        flags=("-DUNIX", "-fno-strict-overflow"),
    ),
    "industry_lifecycle": Recipe(
        oracle="industry/lifecycle-oracle.txt",
        fixture="a30091d652:tools/migration/industry-lifecycle-gap.cpp",
        convert=industry_lifecycle,
        extract=tuple(
            (
                "industry-lifecycle-reference.inc",
                "src/newgrf_industrytiles.cpp",
                signature,
                "",
            )
            for signature in (
                "static bool DoTriggerIndustryTileAnimation(",
                "bool TriggerIndustryTileAnimation_ConstructionStageChanged(",
                "bool TriggerIndustryTileAnimation(",
                "bool TriggerIndustryAnimation(",
                "static void DoTriggerIndustryTileRandomisation(",
                "static void DoReseedIndustry(",
                "void TriggerIndustryTileRandomisation(",
                "void TriggerIndustryRandomisation(",
            )
        )
        + (
            (
                "industry-acceptance-reference.inc",
                "src/industry_cmd.cpp",
                "static void AddAcceptedCargo_Industry(",
                "",
            ),
            (
                "industry-animation-reference.inc",
                "src/table/industry_land.h",
                "static const uint8_t _industry_anim_offs_toffee[]",
                "\n\n/* this is ONLY used for the Bubble Generator*/",
            ),
        )
        + tuple(
            (
                "industry-animation-reference.inc",
                "src/industry_cmd.cpp",
                f"static void {name}(",
                "",
            )
            for name in (
                "AnimateSugarSieve",
                "AnimateToffeeQuarry",
                "AnimateBubbleCatcher",
                "AnimatePowerPlantSparks",
                "AnimateToyFactory",
                "AnimatePlasticFountain",
                "AnimateOilWell",
                "AnimateMineTower",
                "AnimateTile_Industry",
            )
        )
        + (
            (
                "industry-graphics-reference.inc",
                "src/industry_map.h",
                "enum IndustryGraphics :",
                "\n\n/**\n * Get the industry ID of the given tile",
            ),
        ),
        flags=("-DUNIX", "-fno-strict-overflow"),
    ),
    "linkgraph_schedule": Recipe(
        oracle="linkgraph_schedule/schedule-oracle.txt",
        fixture="f0f67cf819:tools/simulation/linkgraph-schedule-reference.cpp",
        convert=linkgraph_schedule,
        extract=tuple(
            (
                "scheduler-original.inc",
                "src/linkgraph/linkgraphschedule.cpp",
                signature,
                "",
            )
            for signature in (
                "void LinkGraphSchedule::SpawnNext()",
                "bool LinkGraphSchedule::IsJoinWithUnfinishedJobDue() const",
                "void LinkGraphSchedule::JoinNext()",
                "void LinkGraphSchedule::SpawnAll()",
                "void LinkGraphSchedule::Clear()",
                "void LinkGraphSchedule::ShiftDates(",
                "void StateGameLoop_LinkGraphPauseControl()",
                "void AfterLoad_LinkGraphPauseControl()",
                "void OnTick_LinkGraph()",
            )
        )
        + tuple(
            (
                "scheduler-queue-original.inc",
                "src/linkgraph/linkgraphschedule.h",
                signature,
                "",
            )
            for signature in ("void Queue(", "void Dequeue(")
        ),
    ),
    "train_edge": Recipe(
        oracle="train/edge-oracle.txt",
        fixture="a00b377774:tools/migration/train-edge-comparison.cpp",
        convert=train_edge,
        extract=tuple(
            ("train-reference.inc", "src/train_cmd.cpp", signature, "")
            for signature in (
                "uint16_t Train::GetCurveSpeedLimit() const",
                "static void SwapTrainFlags(uint16_t *swap_flag1, uint16_t *swap_flag2)",
                "static void UpdateStatusAfterSwap(Train *v)",
                "void ReverseTrainSwapVeh(Train *v, int l, int r)",
            )
        ),
    ),
    "auth_endpoints": Recipe(
        oracle="auth/endpoints-oracle.txt",
        fixture="24c0fc242b:tools/migration/auth-comparison.cpp",
        convert=by_stream,
        sources=(
            "src/network/core/packet.cpp",
            "src/string.cpp",
            "src/core/string_builder.cpp",
            "src/core/string_consumer.cpp",
            "src/core/string_inplace.cpp",
            "src/core/utf8.cpp",
            "src/3rdparty/monocypher/monocypher.cpp",
        ),
        flags=(
            "-DUNIX",
            "-DFMT_HEADER_ONLY",
            "-ffunction-sections",
            "-fdata-sections",
            "-Wl,--gc-sections",
        ),
        driver="24c0fc242b:tools/auth-comparison.py",
    ),
    "type_tables": Recipe(
        oracle="table/types-oracle.txt",
        fixture=None,
        convert=type_tables,
        # The original's strgen wrote table/strings.h into the reference build.
        flags=(
            "-DUNIX",
            "-DFMT_HEADER_ONLY",
            "-Wno-multichar",
            "-ffunction-sections",
            "-Wl,--gc-sections",
            "-I",
            str(probe.migration.REFERENCE_BUILD / "generated"),
        ),
    ),
    "setting_tables": Recipe(
        oracle="table/settings-oracle.txt",
        fixture=None,
        convert=setting_tables,
        # The original's own build wrote table/settings.h. The bodies of the callbacks never run,
        # so what they name elsewhere stays unresolved; what a table's row names, the program
        # defines.
        flags=(
            "-DUNIX",
            "-DWITH_FREETYPE",
            "-DFMT_HEADER_ONLY",
            "-Wno-multichar",
            "-no-pie",
            "-Wl,--unresolved-symbols=ignore-all",
            "-I",
            str(probe.migration.REFERENCE_BUILD / "generated"),
            "-I",
            str(probe.migration.REFERENCE_BUILD / "generated/script/api"),
            "-I",
            str(probe.REFERENCE / "src/script/api"),
            "-I",
            str(probe.REFERENCE / "src/3rdparty/squirrel/include"),
        ),
    ),
    "yapf_base": Recipe(
        oracle="yapf_base/oracle.txt",
        fixture=None,
        convert=yapf_base,
        extract=(
            (
                "yapf-base-original.inc",
                "src/pathfinder/yapf/yapf_base.hpp",
                "template <class Types>\nclass CYapfBaseT {",
                "",
            ),
            (
                "yapf-node-rail-original.inc",
                "src/pathfinder/yapf/yapf_node_rail.hpp",
                "/** key for cached segment cost for rail YAPF */",
                "\n#endif /* YAPF_NODE_RAIL_HPP */",
            ),
        ),
        sources=("src/misc/dbg_helpers.cpp",),
        flags=("-DUNIX", "-DFMT_HEADER_ONLY"),
    ),
    "tunnel": Recipe(
        oracle="town/tunnel-oracle.txt",
        fixture="d9cae2c923:tools/simulation/town-reference-gaps.cpp",
        convert=tunnel,
        extract=(
            (
                "town-tunnel-original.hpp",
                "src/town_cmd.cpp",
                "static bool CanRoadContinueIntoNextTile(",
                "",
            ),
            (
                "town-tunnel-original.hpp",
                "src/town_cmd.cpp",
                "static bool GrowTownWithTunnel(",
                "",
            ),
        ),
    ),
    "tile_loop": Recipe(
        oracle="tile_loop/comparison-oracle.txt",
        fixture="7f8d7a2652^:tools/simulation/landscape-loop-reference.cpp",
        convert=tile_loop,
        extract=(
            (
                "landscape-loop-reference.inc",
                "src/landscape.cpp",
                "void RunTileLoop()",
                "\nvoid InitializeLandscape()",
            ),
        ),
    ),
    "pool": Recipe(
        oracle="vehicle/scheduler/pool-oracle.txt",
        fixture=None,
        convert=pool,
        sources=("src/core/pool_func.cpp",),
        flags=("-DUNIX", "-DFMT_HEADER_ONLY"),
    ),
    "income": Recipe(
        oracle="cargo_payment/income-oracle.txt",
        fixture="1b8b85c524:tools/migration/cargo-income-gap.cpp",
        convert=income,
        extract=(
            (
                "cargo-reference.inc",
                "src/economy.cpp",
                "static inline int32_t BigMulS(",
                "typedef std::vector<Industry *>",
            ),
            (
                "cargo-reference.inc",
                "src/economy.cpp",
                "Money GetTransportedGoodsIncome(",
                "/** The industries",
            ),
            (
                "cargo-reference.inc",
                "src/economy.cpp",
                "Money CargoPayment::PayTransfer(",
                "/**\n * Prepare the vehicle",
            ),
        ),
    ),
    "window_descs": Recipe(
        oracle=GUI / "desc-oracle.txt",
        fixture=None,
        convert=list,
        debugger="window_descs.py",
    ),
    "toolbar_arrangements": Recipe(
        oracle=GUI / "toolbar_gui/arrangement/toolbar-oracle.txt",
        fixture=None,
        convert=list,
        debugger="toolbar_arrangements.py",
    ),
    "sprite_cache": Recipe(
        oracle="spritecache/sprite-cache-oracle.txt",
        fixture=None,
        convert=lambda lines: _convert_console("sprite_cache_capture.py", lines),
        console_sources=(
            "49f45ae31c:tools/simulation/sprite-cache-console.cpp",
            "49f45ae31c:tools/simulation/grf-config-fixture.hpp",
        ),
        console_script="sprite_cache_capture.py",
    ),
    "fonts": Recipe(
        oracle="fontcache/fonts-oracle.txt",
        fixture=None,
        convert=lambda lines: _convert_console("fonts_capture.py", lines),
        console_sources=(
            "49f45ae31c:tools/simulation/text-layout-console.cpp",
            "49f45ae31c:tools/simulation/fonts-console.cpp",
        ),
        console_script="fonts_capture.py",
    ),
    "text_layout": Recipe(
        oracle="gfx_layout/text-layout-oracle.txt",
        fixture=None,
        convert=lambda lines: _convert_console("text_layout_capture.py", lines),
        console_sources=(
            "49f45ae31c:tools/simulation/text-layout-console.cpp",
            "49f45ae31c:tools/simulation/fonts-console.cpp",
        ),
        console_script="text_layout_capture.py",
    ),
}


def tabbed(text: str) -> str:
    """Text without trailing whitespace, each line's leading spaces as tabs (#920).

    The commit checker rejects both in C++ diffs, so a program copied back into a
    recipe passes it.
    """
    lines = []
    for raw in text.splitlines():
        line = raw.rstrip()
        body = line.lstrip(" \t")
        tabs, spaces = divmod(len(line[: len(line) - len(body)].expandtabs(4)), 4)
        if not tabs and spaces > 1:
            # Alignment spaces may follow a tab; two leading ones fail the checker.
            tabs, spaces = 1, 0
        lines.append("\t" * tabs + " " * spaces + body)
    return "\n".join(lines) + "\n"


def program(name: str, recipe: Recipe, out: Path) -> Path:
    """Write the patched capture program and its extracted bodies into `out`."""
    # The patch names a non-source file, so the commit checker does not read the
    # patch's own diff headers as C++ source.
    (out / "capture.in").unlink(missing_ok=True)
    if recipe.fixture is not None:
        fixture = subprocess.check_output(
            ["git", "show", recipe.fixture], cwd=ROOT, text=True
        )
        (out / "capture.in").write_text(fixture)
    with (RECIPES / f"{name}.patch").open() as patch:
        subprocess.run(["patch", "-s", "-p1", "-d", str(out)], stdin=patch, check=True)
    (out / "capture.cpp").write_text(tabbed((out / "capture.in").read_text()))
    (out / "capture.in").unlink()
    includes: dict[str, list[str]] = {}
    for include, path, start, end in recipe.extract:
        text = (probe.REFERENCE / path).read_text()
        if end:
            offset = text.index(start)
            body = text[offset : text.index(end, offset)]
        else:
            body = probe.body(text, start)
        includes.setdefault(include, []).append(body)
    for include, bodies in includes.items():
        (out / include).write_text("\n\n".join(bodies) + "\n")
    if recipe.prepare is not None:
        recipe.prepare(out)
    return out / "capture.cpp"


def driven(recipe: Recipe, binary: Path, out: Path) -> str:
    """The retired driver's reference-with-reference transcripts, one result per line."""
    assert recipe.driver is not None
    (out / "driver.py").write_text(
        subprocess.check_output(["git", "show", recipe.driver], cwd=ROOT, text=True)
    )
    spec = importlib.util.spec_from_file_location("driver", out / "driver.py")
    assert spec is not None and spec.loader is not None
    driver = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(driver)
    return "".join(
        f"{case.name} {result}\n"
        for case in driver.CASES
        for _, _, result in driver.scenario(binary, binary, probe.ENV, case)
    )


def debugged(script: str, out: Path) -> str:
    """What a gdb script prints of the reference build."""
    captured = out / "printed.txt"
    captured.unlink(missing_ok=True)
    with migration.reference_lock(shared=True):
        subprocess.run(
            [
                *("gdb", "-batch", "-nx", "-x", str(RECIPES / script)),
                str(migration.REFERENCE_BUILD / "openttd"),
            ],
            env={**os.environ, "OPENTTD_CAPTURED": str(captured)},
            stdout=subprocess.DEVNULL,
            check=True,
        )
    return captured.read_text()


class _ConsoleRecipe(Protocol):
    def capture(self, binary: Path, out: Path, ref_lang_dir: Path) -> str: ...

    def convert(
        self,
        lines: Sequence[str],
        make_section: Callable[[str, Iterable[str]], list[str]],
    ) -> list[str]: ...


def _load_recipe_script(script: str) -> _ConsoleRecipe:
    """Import a capture recipe script from `tools/oracle-recipes/`."""
    recipes_dir = str(RECIPES)
    if recipes_dir not in sys.path:
        sys.path.insert(0, recipes_dir)
    name = Path(script).stem
    spec = importlib.util.spec_from_file_location(name, RECIPES / script)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    sys.modules[name] = module
    spec.loader.exec_module(module)
    return cast("_ConsoleRecipe", module)


def _convert_console(script: str, lines: Sequence[str]) -> list[str]:
    return _load_recipe_script(script).convert(lines, section)


def reference_console(name: str, recipe: Recipe, out: Path) -> str:
    """Compile retired adapter sources strictly against `migration.REFERENCE_BUILD` and run."""
    assert recipe.console_script is not None and recipe.console_sources
    extracted: list[Path] = []
    for spec in recipe.console_sources:
        _, _, rel = spec.partition(":")
        dest = out / Path(rel).name
        dest.write_text(
            subprocess.check_output(["git", "show", spec], cwd=ROOT, text=True)
        )
        extracted.append(dest)
    ref_build = migration.REFERENCE_BUILD
    with migration.reference_lock(shared=True):
        commands = json.loads((ref_build / "compile_commands.json").read_text())
        entry = next(
            item for item in commands if item["file"].endswith("/script/squirrel.cpp")
        )
        obj = out / f"{name}.o"
        compile_args = shlex.split(entry["command"])
        compile_args[compile_args.index("-o") + 1] = str(obj)
        compile_args[compile_args.index("-c") + 1] = str(extracted[0])
        compile_args += ["-I" + str(probe.REFERENCE / "src"), "-I" + str(out)]
        subprocess.run(compile_args, cwd=Path(entry["directory"]), check=True)
        link_cmd = subprocess.check_output(
            ["ninja", "-t", "commands", "openttd"], cwd=ref_build, text=True
        ).splitlines()[-1]
        link_args = shlex.split(link_cmd.removeprefix(": && ").removesuffix(" && :"))
        binary = out / f"openttd-{name}"
        link_args[link_args.index("-o") + 1] = str(binary)
        link_args = [
            arg for arg in link_args if not arg.startswith("-Wl,--dependency-file=")
        ]
        link_args += [str(obj), "-Wl,--wrap=_Z22IConsoleStdLibRegisterv"]
        subprocess.run(link_args, cwd=ref_build, check=True)
        module = _load_recipe_script(recipe.console_script)
        return module.capture(binary, out, ref_build / "lang")


def compiled(name: str, recipe: Recipe, out: Path) -> list[str]:
    """What the recipe's program prints at each level of optimization."""
    source = program(name, recipe, out)
    printed = []
    compiler = probe.compiler(
        probe.BUILD
        if (probe.BUILD / "CMakeCache.txt").exists()
        else probe.migration.REFERENCE_BUILD
    )
    for level in (["-O0"], ["-O2", "-DNDEBUG"]):
        binary = out / ("capture" + "".join(level).replace("-", "_"))
        command = [
            compiler,
            "-std=c++20",
            *level,
            *recipe.flags,
            "-I",
            str(probe.REFERENCE / "src"),
            "-I",
            str(out),
            str(source),
        ]
        command += [str(probe.REFERENCE / s) for s in recipe.sources]
        subprocess.run([*command, *recipe.libs, "-o", str(binary)], check=True)
        if recipe.driver is None:
            printed.append(subprocess.check_output([str(binary)], text=True))
        else:
            printed.append(driven(recipe, binary, out))
    return printed


def capture(name: str) -> bool:
    recipe = RECIPE[name]
    out = probe.output(f"oracle-capture/{name}")
    if recipe.debugger is not None:
        printed = [debugged(recipe.debugger, out)]
    elif recipe.console_script is not None:
        printed = [reference_console(name, recipe, out)]
    else:
        printed = compiled(name, recipe, out)
    if printed[0] != printed[-1]:
        print(f"{name}: -O0 and -O2 streams differ", file=sys.stderr)
        return False
    oracle = KERNELS / recipe.oracle
    committed = [
        line for line in oracle.read_text().splitlines() if not line.startswith("#")
    ]
    # A committed oracle carries no trailing whitespace (the commit checker's rule).
    captured = [line.rstrip() for line in recipe.convert(printed[0].splitlines())]
    if captured != committed:
        (out / "captured.txt").write_text("\n".join(captured) + "\n")
        print(
            f"{name}: recapture differs from {oracle.relative_to(ROOT)}; see {out}/captured.txt",
            file=sys.stderr,
        )
        return False
    rows = len(printed[0].splitlines())
    print(f"{name}: recapture matches {oracle.relative_to(ROOT)} ({rows} printed rows)")
    return True


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("names", nargs="*", metavar="name", help=", ".join(RECIPE))
    names = parser.parse_args().names or list(RECIPE)
    unknown = sorted(set(names) - set(RECIPE))
    if unknown:
        parser.error("unknown recipe: " + ", ".join(unknown))
    return 0 if all([capture(name) for name in names]) else 1


if __name__ == "__main__":
    sys.exit(main())
