#!/usr/bin/env python3
"""Check generated ABI probes against their Rust declarations."""

import os
import re
import runpy
import subprocess
import tempfile
import unittest
from pathlib import Path
from typing import cast
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
GENERATOR = runpy.run_path(str(ROOT / "tools/generate-abi.py"))
LAYOUT = re.compile(r'Layout\("([^"]+)", \{(.*)\}\);')
ITEM = re.compile(r"\w+\((?:[^()]|\([^()]*\))*\)")


def layouts(fragments: dict[str, str]) -> dict[str, tuple[str, list[str]]]:
    """Map each generated layout name to its fragment and ordered items."""
    result: dict[str, tuple[str, list[str]]] = {}
    for path, contents in fragments.items():
        if path.startswith("abi-layout-"):
            for line in contents.splitlines():
                name, values = cast(re.Match[str], LAYOUT.fullmatch(line)).groups()
                result[name] = (path, ITEM.findall(values))
    return result


class GeneratedAbiTests(unittest.TestCase):
    def test_embedded_record_precedes_container_and_void_stays_opaque(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            rust = root / "rust/openttd-kernels/src"
            rust.mkdir(parents=True)
            (rust / "record.rs").write_text(
                'layouts! { "Other" ["test"] => Other {}; }\n'
                "shared_records! {\n    fn abi_record;\n"
                '    "AContainer" ["test"] => pub struct Container {\n'
                "        pub value: Value,\n        pub context: *mut c_void,\n"
                "        pub choice: Choice,\n"
                "    }\n"
                '    "ZChoice" ["test"] => pub union Choice {\n'
                "        pub wide: u64,\n        pub narrow: u8,\n    }\n"
                '    "ZValue" ["test"] => pub struct Value {\n'
                "        pub number: u32,\n"
                '        pub bytes: [u8; 3] => "std::array<uint8_t, 3>",\n    }\n}\n'
            )
            header = "\n".join(
                GENERATOR["record_header"]("test", GENERATOR["shared_records"](root))
            )
            source = root / "record.cpp"
            (root / "record.h").write_text(header)
            source.write_text(
                '#include "record.h"\n#include <type_traits>\n'
                "static_assert(std::is_same_v<decltype(AContainer::value), ZValue>);\n"
                "static_assert(std::is_union_v<ZChoice>);\n"
                "static_assert(sizeof(ZChoice) == sizeof(uint64_t));\n"
                "static_assert(offsetof(ZChoice, wide) == offsetof(ZChoice, narrow));\n"
                "static_assert(std::is_same_v<decltype(AContainer::context), void *>);\n"
                "static_assert(std::is_same_v<decltype(ZValue::bytes), std::array<uint8_t, 3>>);\n"
            )
            subprocess.run(
                ["c++", "-std=c++20", "-fsyntax-only", str(source)], check=True
            )

    def test_callback_record_uses_rust_signature_and_native_calling_convention(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            rust = root / "rust/openttd-kernels/src"
            rust.mkdir(parents=True)
            (rust / "record.rs").write_text(
                'layouts! { "Legacy" ["ops"] => Legacy {}; }\n'
                "shared_records! {\n fn abi_record;\n"
                '"Ops" ["ops"] => pub struct Ops {\n'
                "pub context: *mut c_void,\n"
                'pub allocate: unsafe extern "C" fn(*mut c_void, usize) -> *mut c_void,\n'
                'pub destroy: unsafe extern "C" fn(*mut c_void, *mut c_void),\n'
                "    }\n}\n"
            )
            (root / "ops.h").write_text(
                "\n".join(
                    GENERATOR["record_header"]("ops", GENERATOR["shared_records"](root))
                )
            )
            source = root / "ops.cpp"
            body = (
                '#include "ops.h"\n#include <type_traits>\n'
                "using Allocate = void *(OPENTTD_RUST_CALL *)(void *, std::size_t) noexcept;\n"
                "using Destroy = void (OPENTTD_RUST_CALL *)(void *, void *) noexcept;\n"
                "static_assert(std::is_same_v<decltype(Ops::allocate), Allocate>);\n"
                "static_assert(std::is_same_v<decltype(Ops::destroy), Destroy>);\n"
            )
            # Production and standalone fixtures use different source include roots.
            for include_root, header in [
                ("src/rust", "call_ffi.h"),
                ("src", "rust/call_ffi.h"),
            ]:
                with self.subTest(include_root=include_root):
                    source.write_text(f'#include "{header}"\n' + body)
                    subprocess.run(
                        [
                            "c++",
                            "-std=c++20",
                            "-fsyntax-only",
                            "-I",
                            str(ROOT / include_root),
                            str(source),
                        ],
                        check=True,
                    )

    def test_each_layout_and_visitor_lists_exactly_its_declared_fields(self) -> None:
        fragments = GENERATOR["generate"]()
        generated = layouts(fragments)
        records = list(GENERATOR["declarations"]())
        shared = GENERATOR["shared_records"]()
        self.assertEqual(
            set(generated),
            {name for name, *_ in records} | {record.cpp for record in shared},
        )
        for name, group, _, fields, _ in shared:
            with self.subTest(record=name):
                self.assertEqual(
                    generated[name],
                    (
                        f"abi-layout-{group}.inc",
                        [f"sizeof({name})", f"alignof({name})"]
                        + [
                            item
                            for field in fields
                            for item in (
                                f"offsetof({name}, {field.name})",
                                f"sizeof({name}::{field.name})",
                            )
                        ],
                    ),
                )
        for name, group, _, fields, width, _ in records:
            with self.subTest(name=name):
                path, items = generated[name]
                self.assertEqual(path, f"abi-layout-{group}.inc")
                self.assertEqual(items[:2], [f"sizeof({name})", f"alignof({name})"])
                offsets = [
                    re.fullmatch(rf"offsetof\({re.escape(name)}, (\w+)\)", item)
                    for item in items[2:]
                ]
                cpp = [cpp for _, cpp in fields]
                self.assertEqual(
                    [match and match[1] for match in offsets[: len(cpp)]], cpp
                )
                self.assertEqual(
                    items[2 + len(cpp) :],
                    [f"sizeof(decltype({name}::{dict(fields)[width]}))"]
                    if width
                    else [],
                )
                visitor = fragments.get(f"abi-visit-{name}.hpp", "")
                visits = re.findall(r'visit\("(\w+)", table\.(\w+)\);', visitor)
                self.assertIn(visits, ([], [(field, field) for field in cpp]))
                self.assertNotIn("reinterpret_cast", visitor)

    def test_new_layout_group_registers_without_shared_probe_edits(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            rust = root / "rust/openttd-kernels/src"
            probes = root / "tools/migration/windows-abi"
            rust.mkdir(parents=True)
            probes.mkdir(parents=True)
            # Production schema declarations are the fixture, including the real
            # native-test shared record; only group placement changes here. The
            # file's other layouts join the existing "local" probe, so the shared
            # record's group is the only new one.
            fixture = ROOT / "rust/openttd-kernels/src/native_test_support.rs"
            (rust / "fixture.rs").write_text(
                re.sub(
                    r'\["(?!record_test")\w+"\] =>',
                    '["local"] =>',
                    fixture.read_text(),
                ).replace('"record_test"', '"new_group"')
            )
            (rust / "tile_type.rs").write_text(
                (ROOT / "rust/openttd-kernels/src/tile_type.rs").read_text()
            )
            (rust / "layout.rs").write_text(
                'layouts! { "Native" ["local"] => Native {}; }'
            )
            (probes / "local.inc").write_text(
                'static void Local() {\n#include "abi-layout-local.inc"\n}\nABI_PROBE(Local);\n'
            )
            fragments = GENERATOR["generate"](root)
            self.assertEqual(
                fragments["abi-layouts.inc"], '#include "abi-layout-new_group.inc"\n'
            )
            self.assertEqual(
                fragments["abi-required-layouts.inc"],
                '#include "abi-layout-local.inc"\n#include "abi-layout-new_group.inc"\n',
            )
            self.assertEqual(
                fragments["abi-probes.inc"], '#include "windows-abi/local.inc"\n'
            )

    def test_native_required_layouts_reject_missing_duplicate_and_extra(self) -> None:
        native = (ROOT / "tools/migration/windows-abi.cpp").read_text()
        guard = native[
            native.index(
                "static std::set<std::string_view> _unchecked_layouts;"
            ) : native.index("static void Layouts()")
        ]
        setup = native[
            native.index("#define Layout(name, ...)") : native.index("\n\tLayouts();")
        ]
        finish = native[
            native.index("\tfor (auto name : _unchecked_layouts)") : native.index(
                "\n\n\t/* Opaque owner"
            )
        ]
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            rust = root / "rust/openttd-kernels/src"
            rust.mkdir(parents=True)
            (rust / "fixture.rs").write_text(
                'layouts! { fn abi_layout; "Native" ["local"] => Native {}; '
                '"Other" ["elsewhere"] => Other {}; }\n'
            )
            GENERATOR["write_fragments"](root, GENERATOR["generate"](root))
            source = root / "guard.cpp"
            source.write_text(
                "#include <set>\n#include <string_view>\n"
                "#include <initializer_list>\n#include <cstdio>\n#include <cstdlib>\n"
                "#define CHECK(value) do { if (!(value)) std::abort(); } while (0)\n"
                # Isolate membership from layout values: even a name accepted by
                # Rust metadata must belong to the required schema, not replace it.
                "static int AbiLayoutMismatch(const char *, "
                "std::initializer_list<size_t>) { return -1; }\n"
                + guard
                + "int main(int, char **argv) {\n"
                + setup
                + '\nstd::string_view mode = argv[1];\nLayout("Native", {});\n'
                'if (mode == "duplicate") Layout("Native", {});\n'
                'if (mode == "extra") Layout("Extra", {});\n'
                'if (mode != "missing") Layout("Other", {});\n' + finish + "\n}\n"
            )
            executable = root / "guard"
            subprocess.run(
                [
                    os.environ.get("CXX", "c++"),
                    "-std=c++20",
                    str(source),
                    "-o",
                    str(executable),
                ],
                check=True,
                capture_output=True,
            )
            for mode in ("complete", "missing", "duplicate", "extra"):
                with self.subTest(mode=mode):
                    result = subprocess.run(
                        [str(executable), mode], capture_output=True, text=True
                    )
                    self.assertEqual(result.returncode == 0, mode == "complete")
                    if mode == "missing":
                        self.assertIn("missing ABI layout: Other", result.stderr)

    def test_generation_is_deterministic_and_build_directory_only(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            subprocess.run(
                [
                    "python3",
                    "-X",
                    "utf8=0",
                    str(ROOT / "tools/generate-abi.py"),
                    directory,
                ],
                env={**os.environ, "LC_ALL": "C", "PYTHONCOERCECLOCALE": "0"},
                check=True,
            )
            self.assertEqual(
                GENERATOR["generate"](),
                {path.name: path.read_text() for path in Path(directory).iterdir()},
            )
        self.assertFalse(list((ROOT / "src").rglob("abi-layout-*.inc")))

    def test_nested_shared_record_is_complete_before_its_value_use(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            rust = root / "rust/openttd-kernels/src"
            rust.mkdir(parents=True)
            (rust / "records.rs").write_text(
                'layouts! { "LegacyRecord" ["nested"] => Legacy {}; }\n'
                "shared_records! { fn abi_record;\n"
                '"AParent" ["nested"] => pub struct Parent {\n'
                "pub child: Child, pub tail: u16, pub link: *const External, pub legacy: *mut Legacy,\n    }\n"
                '"ZChild" ["nested"] => pub struct Child {\n'
                "pub field: u32,\n    }\n"
                '"External" ["external"] => pub struct External { pub value: u8, }\n}\n'
            )
            fragments = GENERATOR["generate"](root)
            header = root / "abi-record-nested.h"
            header.write_text(fragments[header.name])
            subprocess.run(
                [
                    os.environ.get("CXX", "c++"),
                    "-std=c++20",
                    "-x",
                    "c++",
                    "-fsyntax-only",
                    "-",
                ],
                input=(
                    f'#include "{header}"\n#include <type_traits>\n'
                    "static_assert(std::is_same_v<decltype(AParent::child), ZChild>);\n"
                    "static_assert(offsetof(AParent, tail) == sizeof(ZChild));\n"
                    "static_assert(std::is_same_v<decltype(AParent::link), const External *>);\n"
                    "static_assert(std::is_same_v<decltype(AParent::legacy), LegacyRecord *>);\n"
                ),
                text=True,
                check=True,
            )

    def test_shared_record_opaque_pointer_class_keys(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            rust = root / "rust/openttd-kernels/src"
            rust.mkdir(parents=True)
            source = rust / "probe.rs"
            prefix = (
                'layouts! { "Other" ["probe"] => Other {}; }\n'
                "pub struct NativeClass { _private: [u8; 0] }\n"
                "pub struct NativeStruct { _private: [u8; 0] }\n"
                "shared_records! { fn abi_record;\n"
                '"Probe" ["probe"] => pub struct Probe {\n'
            )
            source.write_text(
                prefix
                + "pub class_pointer: *mut NativeClass => class,\n"
                + "pub const_class: *const NativeClass => class,\n"
                + "pub struct_pointer: *mut NativeStruct => struct,\n"
                + "pub default_struct: *const NativeStruct,\n    }\n}\n"
            )
            fragments = GENERATOR["generate"](root)
            with self.subTest(behavior="native declarations agree with class keys"):
                compiler = os.environ.get("CXX", "c++")
                header = root / "abi-record-probe.h"
                header.write_text(fragments[header.name])
                subprocess.run(
                    [
                        compiler,
                        "-std=c++20",
                        "-Werror=mismatched-tags",
                        "-x",
                        "c++",
                        "-fsyntax-only",
                        "-",
                    ],
                    input=(
                        f'#include "{header}"\n'
                        "class NativeClass {};\nstruct NativeStruct {};\n"
                        "static_assert(sizeof(Probe) == 4 * sizeof(void *));\n"
                    ),
                    text=True,
                    check=True,
                )
            for fields, error in (
                (
                    "pub first: *mut NativeClass => class, pub second: *const NativeClass",
                    "conflicting pointee tags",
                ),
                ("pub value: u8 => class", "pointee tag requires an opaque pointer"),
                ("pub value: *mut NativeClass => union", "unsupported pointee tag"),
            ):
                with self.subTest(error=error):
                    source.write_text(prefix + fields + "\n    }\n}\n")
                    with self.assertRaisesRegex(ValueError, error):
                        GENERATOR["generate"](root)

    def test_shared_record_native_types_and_arrays(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            rust = root / "rust/openttd-kernels/src"
            rust.mkdir(parents=True)
            source = rust / "probe.rs"
            prefix = (
                'layouts! { "Other" ["probe"] => Other {}; }\n'
                "shared_records! { fn abi_record;\n"
                '"Probe" ["probe"] => pub struct Probe {\n'
            )
            source.write_text(
                prefix
                + 'pub list: [u8; 4] => "std::array<uint8_t, 4>",\n'
                + "pub plain: [u16; COUNT],\n"
                + "pub grid: [[u16; 3]; 2],\n"
                + 'pub kinds: [u8; 3] => "Kind[3]",\n'
                + 'pub flags: u32 => "Flags",\n'
                + "pub last: u8,\n    }\n}\n"
            )
            fragments = GENERATOR["generate"](root)
            header = fragments["abi-record-probe.h"]
            with self.subTest(behavior="native type and bounds follow the field name"):
                self.assertIn("\tstd::array<uint8_t, 4> list;\n", header)
                self.assertIn("\tuint16_t plain[COUNT];\n", header)
                self.assertIn("\tuint16_t grid[2][3];\n", header)
                self.assertIn("\tKind kinds[3];\n", header)
                self.assertIn("\tFlags flags;\n", header)
            with self.subTest(
                behavior="layout checks every field after a comma in a type"
            ):
                _, items = layouts(fragments)["Probe"]
                for field in ("list", "plain", "grid", "kinds", "flags", "last"):
                    self.assertIn(f"offsetof(Probe, {field})", items)
                    self.assertIn(f"sizeof(Probe::{field})", items)
            with self.subTest(
                behavior="the declaration compiles with the includer's types"
            ):
                path = root / "abi-record-probe.h"
                path.write_text(header)
                subprocess.run(
                    [
                        os.environ.get("CXX", "c++"),
                        "-std=c++20",
                        "-x",
                        "c++",
                        "-fsyntax-only",
                        "-",
                    ],
                    input=(
                        "#include <array>\n#include <cstdint>\n"
                        "using Kind = uint8_t;\nstruct Flags { uint32_t value; };\n"
                        "constexpr int COUNT = 5;\n"
                        f'#include "{path}"\n'
                        "static_assert(sizeof(Probe::grid) == 12 && sizeof(Probe::plain) == 10);\n"
                    ),
                    text=True,
                    check=True,
                )
            for fields, error in (
                ("pub value: [u8 3]", "unsupported record field type"),
                ('pub value: u8 => "Kind', "invalid record field"),
            ):
                with self.subTest(error=error):
                    source.write_text(prefix + fields + "\n    }\n}\n")
                    with self.assertRaisesRegex(ValueError, error):
                        GENERATOR["generate"](root)

    def test_shared_record_scalar_wrappers_resolve_in_the_record_module(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            rust = root / "rust/openttd-kernels/src"
            (rust / "script").mkdir(parents=True)
            transparent = "#[repr(transparent)]\n#[derive(Clone, Copy)]\n"
            (rust / "rail_type.rs").write_text(
                transparent
                + "pub struct RailType(u8);\n"
                + transparent
                + "pub struct Private(u16);\n"
                + transparent
                + "pub struct Crate(pub(crate) u64);\n"
            )
            (rust / "script/rail.rs").write_text(
                transparent + "pub struct RailType(pub(crate) i32);\n"
            )
            (rust / "company_type.rs").write_text(
                transparent + "pub struct CompanyID(pub u8);\n"
                "pub type Owner = CompanyID;\n"
            )
            source = rust / "probe.rs"
            prefix = (
                "use crate::rail_type::{Private as Renamed, RailType};\n"
                "use crate::company_type::Owner;\n"
                'layouts! { "Other" ["probe"] => Other {}; }\n'
                "shared_records! { fn abi_record;\n"
                '"Probe" ["probe"] => pub struct Probe {\n'
            )
            source.write_text(
                prefix
                + "pub imported: RailType,\n"
                + "pub renamed: Renamed,\n"
                + "pub visible: Crate,\n"
                + "pub qualified: crate::script::rail::RailType,\n"
                + "pub alias: Owner,\n"
                + "pub local: crate::company_type::Owner,\n"
                + "    }\n}\n"
            )
            header = GENERATOR["generate"](root)["abi-record-probe.h"]
            for field, native in (
                ("imported", "uint8_t"),
                ("renamed", "uint16_t"),
                ("visible", "uint64_t"),
                ("qualified", "int32_t"),
                ("alias", "uint8_t"),
                ("local", "uint8_t"),
            ):
                with self.subTest(field=field):
                    self.assertIn(f"\t{native} {field};\n", header)
            with self.subTest(error="two candidates name both"):
                source.write_text(prefix + "pub twice: RailType,\n    }\n}\n")
                source.write_text(
                    source.read_text().replace(
                        "use crate::rail_type::{Private as Renamed, RailType};\n", ""
                    )
                )
                with self.assertRaisesRegex(
                    ValueError,
                    "ambiguous record field type: RailType in rail_type, script::rail",
                ):
                    GENERATOR["generate"](root)

    def test_shared_record_scalars_follow_relative_imports_reexports_and_scope(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            rust = root / "rust/openttd-kernels/src"
            (rust / "outer").mkdir(parents=True)
            transparent = "#[repr(transparent)]\n"
            (rust / "outer/model.rs").write_text(
                transparent + "pub struct RailType(u8);\n"
            )
            (rust / "script.rs").write_text(
                transparent + "pub struct RailType(pub(crate) i32);\n"
            )
            (rust / "facade.rs").write_text("pub use crate::outer::model::RailType;\n")
            (rust / "outer/probe.rs").write_text(
                "use super::model::{RailType as Rail};\n"
                "use crate::script::RailType;\n"
                "pub type Through = crate::facade::RailType;\n"
                'layouts! { "Other" ["probe"] => Other {}; }\n'
                "shared_records! { fn abi_record;\n"
                '"Probe" ["probe"] => pub struct Probe {\n'
                "pub relative: Rail,\n"
                "pub reexported: Through,\n"
                "pub outer: RailType,\n"
                "    }\n}\n"
                "#[cfg(test)]\nmod tests {\n"
                "    use crate::outer::model::RailType;\n"
                "    const BRACE: char = '}';\n"
                "}\n"
            )
            header = GENERATOR["generate"](root)["abi-record-probe.h"]
            for field, native in (
                ("relative", "uint8_t"),
                ("reexported", "uint8_t"),
                ("outer", "int32_t"),
            ):
                with self.subTest(field=field):
                    self.assertIn(f"\t{native} {field};\n", header)

    def test_a_qualified_scalar_is_not_a_record_of_the_same_name(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            rust = root / "rust/openttd-kernels/src"
            rust.mkdir(parents=True)
            (rust / "game.rs").write_text("#[repr(transparent)]\npub struct Id(u8);\n")
            (rust / "script.rs").write_text(
                'layouts! { "Other" ["probe"] => Other {}; }\n'
                "shared_records! { fn abi_record;\n"
                '"ScriptId" ["probe"] => pub struct Id {\n'
                "pub value: u32,\n    }\n"
                '"Probe" ["probe"] => pub struct Probe {\n'
                "pub game: crate::game::Id,\n"
                "pub game_pointer: *mut crate::game::Id,\n"
                "pub script: Id,\n    }\n}\n"
            )
            header = GENERATOR["generate"](root)["abi-record-probe.h"]
            self.assertIn("\tuint8_t game;\n", header)
            self.assertIn("\tuint8_t *game_pointer;\n", header)
            self.assertIn("\tScriptId script;\n", header)

    def test_scalars_through_module_reexports_imports_and_literals(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            rust = root / "rust/openttd-kernels/src"
            rust.mkdir(parents=True)
            (rust / "game.rs").write_text("#[repr(transparent)]\npub struct Id(u8);\n")
            (rust / "facade.rs").write_text("pub use crate::game as model;\n")
            (rust / "script.rs").write_text(
                'layouts! { "Other" ["probe"] => Other {}; }\n'
                "shared_records! { fn abi_record;\n"
                '"ScriptId" ["probe"] => pub struct Id {\n'
                "pub value: u32,\n    }\n}\n"
            )
            (rust / "probe.rs").write_text(
                "use crate::game::Id;\n"
                'const TEXT: &str = "mod demo { {";\n'
                "/* a comment's { and mod other { */\n"
                'const RAW: &str = r#"}"#;\n'
                "shared_records! { fn abi_record;\n"
                '"Probe" ["probe"] => pub struct Probe {\n'
                "pub imported: Id,\n"
                "pub through_module: crate::facade::model::Id,\n"
                "pub qualified: crate::game::Id,\n"
                "pub record: crate::script::Id,\n"
                "    }\n}\n"
            )
            header = GENERATOR["generate"](root)["abi-record-probe.h"]
            for field, native in (
                ("imported", "uint8_t"),
                ("through_module", "uint8_t"),
                ("qualified", "uint8_t"),
                ("record", "ScriptId"),
            ):
                with self.subTest(field=field):
                    self.assertIn(f"\t{native} {field};\n", header)

    def probe_header(self, files: dict[str, str]) -> str:
        """The `probe` record header generated from a tree of the given files."""
        return GENERATOR["generate"](self.tree(files)).get("abi-record-probe.h", "")

    RECORD = (
        'layouts! { "Other" ["probe"] => Other {}; }\n'
        "shared_records! { fn abi_record;\n"
        '"Probe" ["probe"] => pub struct Probe {\n'
        "pub value: u32,\n    }\n}\n"
    )

    def test_nested_block_comments_hide_their_braces_quotes_and_macros(self) -> None:
        """#1221: Rust nests block comments; the readers end one at its balanced end."""
        unbalanced = "mod rail {\n    /* outer /* inner */ { still comment */\n}\n"
        quote = '/* outer /* inner */ " */\nmod rail { const NAME: &str = "}"; }\n'
        for name, text in (("brace", unbalanced), ("quote", quote)):
            with self.subTest(case=name):
                header = self.probe_header({"probe.rs": text + self.RECORD})
                self.assertIn("\tuint32_t value;\n", header)
        spans = list(GENERATOR["literal_spans"](quote))
        self.assertEqual(spans[0], (0, quote.index("\n")))
        self.assertIn('"}"', [quote[a:b] for a, b in spans])
        hidden = (
            "/* shared_records! { fn abi_record;\n"
            '"Hidden" ["probe"] => pub struct Hidden {\npub x: u8,\n    }\n}\n */\n'
            # A raw string holding a whole, otherwise valid block: only the masked
            # search keeps it out (review of #1229, finding 3).
            'const TEXT: &str = r#"shared_records! { fn abi_record;\n'
            '"Quoted" ["probe"] => pub struct Quoted {\npub y: u8,\n    }\n}"#;\n'
            '/* layouts! { "Commented" ["probe"] => Commented {}; } */\n'
            # Layout entry text in a string is no declaration (finding 2).
            'const GHOST: &str = r#"// "Ghost" ["probe"] => Ghost {};"#;\n'
        )
        header = self.probe_header({"probe.rs": hidden + self.RECORD})
        self.assertIn("struct Probe", header)
        self.assertNotIn("Hidden", header)
        self.assertNotIn("Quoted", header)
        declared = [
            declaration.cpp
            for declaration in GENERATOR["declarations"](
                self.tree({"probe.rs": hidden + self.RECORD})
            )
        ]
        self.assertEqual(declared, ["Other"])

    def tree(self, files: dict[str, str]) -> Path:
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        root = Path(directory.name)
        rust = root / "rust/openttd-kernels/src"
        rust.mkdir(parents=True)
        for name, text in files.items():
            (rust / name).write_text(text)
        return root

    def test_a_use_of_the_modules_own_name_names_the_module(self) -> None:
        """#1221: `use rail::rail;` beside `mod rail` (a function, which compiles) or in a
        function body (a nested module, hoisted by the scanner) once recursed without end;
        rustc reads the module-level `rail::T` as the outer module's `u8`."""
        record = (
            'layouts! { "Other" ["probe"] => Other {}; }\n'
            "shared_records! { fn abi_record;\n"
            '"Probe" ["probe"] => pub struct Probe {\n'
            "pub value: rail::T,\n    }\n}\n"
        )
        function = "mod rail { pub type T = u8; pub fn rail() {} }\nuse rail::rail;\n"
        scoped = (
            "mod rail {\n    pub type T = u8;\n"
            "    pub mod rail { pub type T = u16; }\n}\n"
            "fn scope() {\n    use rail::rail;\n    let _: rail::T = 0;\n}\n"
        )
        for name, text in (("function", function), ("scoped", scoped)):
            with self.subTest(case=name):
                header = self.probe_header({"probe.rs": text + record})
                self.assertIn("\tuint8_t value;\n", header)
        # A function-local `use` binds nothing at module level, so the module's
        # own import of `rail` (whose `T` is u16) stands (review of #1229, finding 1).
        imported = (
            "pub mod rail {\n    pub type T = u16;\n"
            "    pub mod rail { pub type T = u8; }\n}\n"
        )
        local = (
            "use crate::imported::rail;\n"
            "fn scope() {\n    use rail::rail;\n    let _: rail::T = 0;\n}\n"
        )
        header = self.probe_header(
            {"imported.rs": imported, "probe.rs": local + record}
        )
        self.assertIn("\tuint16_t value;\n", header)
        # Nor does one inside a macro's parenthesized token tree (re-check of #1229).
        ignored = (
            "macro_rules! ignore { ($($t:tt)*) => {}; }\n"
            "use crate::imported::rail;\n"
            "ignore!(\n    use rail::rail;\n);\n"
        )
        header = self.probe_header(
            {"imported.rs": imported, "probe.rs": ignored + record}
        )
        self.assertIn("\tuint16_t value;\n", header)

    def test_only_item_level_braced_layouts_are_declarations(self) -> None:
        """Closure check of #1229: the generator reads the invocations build.rs
        registers, braced ones, at item level or in an inline module; layout tokens
        in another macro's input or in parentheses or brackets are none."""
        source = (
            'layouts! { "Braced" ["probe"] => Braced {}; }\n'
            'mod inner {\n    crate::abi::layouts! { "Inner" ["probe"] => Inner {}; }\n}\n'
            'crate::abi::layouts!( "Parenthesized" ["probe"] => Parenthesized {}; );\n'
            'layouts![ "Bracketed" ["probe"] => Bracketed {}; ];\n'
            "macro_rules! discard { ($($t:tt)*) => {}; }\n"
            'discard!(layouts! { fn abi_layout; "Ghost" ["probe"] => u8 {}; });\n'
            'discard! { layouts! { fn abi_layout; "Hidden" ["probe"] => u8 {}; } }\n'
        )
        declared = [
            declaration.cpp
            for declaration in GENERATOR["declarations"](
                self.tree({"probe.rs": source})
            )
        ]
        self.assertEqual(declared, ["Braced", "Inner"])

    def test_synthetic_tree_aliases_widths_and_callback_retirement(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            rust = root / "rust/openttd-kernels/src"
            headers = root / "src/rust"
            rust.mkdir(parents=True)
            headers.mkdir(parents=True)
            (rust / "unrelated.rs").write_text('"Other" ["new"] => Local {};')
            source = rust / "nested" / "probe.rs"
            source.parent.mkdir()
            source.write_text(
                "layouts! {\n"
                '    "Probe" ["new"] => crate::nested::Local {\n'
                "        call => callback, // Native name differs.\n"
                "        r#type => kind,\n"
                "        size,\n"
                "    } width size: u16;\n"
                "}\n"
            )
            (headers / "probe.h").write_text(
                "struct Probe { void (*callback)() noexcept; int r; };"
            )
            self.assertEqual(
                list(GENERATOR["declarations"](root)),
                [
                    (
                        "Probe",
                        "new",
                        "crate::nested::Local",
                        [("call", "callback"), ("r#type", "kind"), ("size", "size")],
                        "size",
                        "u16",
                    )
                ],
            )
            source.write_text(
                'layouts! { "Probe" ["new"] => Local { call => callback }; }'
            )
            fragments = GENERATOR["generate"](root)
            self.assertEqual(
                layouts(fragments),
                {
                    "Probe": (
                        "abi-layout-new.inc",
                        [
                            "sizeof(Probe)",
                            "alignof(Probe)",
                            "offsetof(Probe, callback)",
                        ],
                    )
                },
            )
            self.assertIn(
                'visit("callback", table.callback)', fragments["abi-visit-Probe.hpp"]
            )
            output = root / "build"
            GENERATOR["write_fragments"](output, fragments)
            source.write_text('layouts! { "Replacement" ["new"] => Local {}; }')
            with self.assertRaisesRegex(ValueError, "callback table absent"):
                GENERATOR["generate"](root)
            (headers / "probe.h").rename(headers / "probe.retired")
            GENERATOR["write_fragments"](output, GENERATOR["generate"](root))
            self.assertFalse((output / "abi-visit-Probe.hpp").exists())
            (headers / "probe.retired").rename(headers / "probe.h")
            source.write_text('layouts! { "Probe" ["new"] => Local {}; }')
            with self.assertRaisesRegex(ValueError, "callbacks absent"):
                GENERATOR["generate"](root)

    def test_multi_crate_scalars_and_reexports_resolve_across_crates(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            core = root / "rust/openttd-core/src"
            kernels = root / "rust/openttd-kernels/src"
            core.mkdir(parents=True)
            kernels.mkdir(parents=True)
            (core / "types.rs").write_text(
                "#[repr(transparent)]\npub struct CoreId(pub u16);\n"
            )
            (core / "lib.rs").write_text(
                "pub mod types;\npub use crate::types::CoreId;\n"
            )
            (kernels / "record.rs").write_text(
                "use openttd_core::CoreId;\n"
                'layouts! { "Legacy" ["multi"] => Legacy {}; }\n'
                "shared_records! {\n    fn abi_record;\n"
                '    "MultiRecord" ["multi"] => pub struct MultiRecord {\n'
                "        pub direct: openttd_core::types::CoreId,\n"
                "        pub reexported: CoreId,\n"
                "    }\n}\n"
            )
            records = GENERATOR["shared_records"](root)
            self.assertEqual(len(records), 1)
            self.assertEqual(
                [(f.name, f.cpp_type) for f in records[0].fields],
                [("direct", "uint16_t"), ("reexported", "uint16_t")],
            )

    def test_generate_reads_and_scans_each_rust_source_once(self) -> None:
        root = self.tree(
            {
                "scalar.rs": "#[repr(transparent)]\npub struct MyId(pub u32);\n",
                "layout.rs": 'layouts! { "Legacy" ["single"] => Legacy {}; }\n',
                "record.rs": (
                    "use crate::scalar::MyId;\n"
                    "shared_records! {\n    fn abi_record;\n"
                    '    "Single" ["single"] => pub struct Single {\n'
                    "        pub id: MyId,\n"
                    "        pub legacy: *mut Legacy,\n"
                    "    }\n}\n"
                ),
            }
        )
        globals_dict = GENERATOR["generate"].__globals__
        orig_paths = globals_dict["rust_source_paths"]
        orig_declarations = globals_dict["declarations"]
        orig_shared_records = globals_dict["shared_records"]
        orig_module_texts = globals_dict["module_texts"]
        orig_literal_spans = globals_dict["literal_spans"]
        orig_read_text = Path.read_text

        counts = {
            "rust_source_paths": 0,
            "declarations": 0,
            "shared_records": 0,
            "module_texts": 0,
            "literal_spans": 0,
        }
        rs_reads: list[Path] = []

        def count_paths(*args: object, **kwargs: object) -> object:
            counts["rust_source_paths"] += 1
            return orig_paths(*args, **kwargs)

        def count_declarations(*args: object, **kwargs: object) -> object:
            counts["declarations"] += 1
            return orig_declarations(*args, **kwargs)

        def count_shared_records(*args: object, **kwargs: object) -> object:
            counts["shared_records"] += 1
            return orig_shared_records(*args, **kwargs)

        def count_module_texts(*args: object, **kwargs: object) -> object:
            counts["module_texts"] += 1
            return orig_module_texts(*args, **kwargs)

        def count_literal_spans(*args: object, **kwargs: object) -> object:
            counts["literal_spans"] += 1
            return orig_literal_spans(*args, **kwargs)

        def count_read_text(
            self: Path, encoding: str | None = None, errors: str | None = None
        ) -> str:
            if self.suffix == ".rs":
                rs_reads.append(self)
            return orig_read_text(self, encoding=encoding, errors=errors)

        with (
            patch.dict(
                globals_dict,
                {
                    "rust_source_paths": count_paths,
                    "declarations": count_declarations,
                    "shared_records": count_shared_records,
                    "module_texts": count_module_texts,
                    "literal_spans": count_literal_spans,
                },
            ),
            patch.object(Path, "read_text", count_read_text),
        ):
            fragments = GENERATOR["generate"](root)

        self.assertIn("abi-record-single.h", fragments)
        self.assertEqual(
            counts,
            {
                "rust_source_paths": 1,
                "declarations": 1,
                "shared_records": 1,
                "module_texts": 3,
                "literal_spans": 3,
            },
        )
        self.assertEqual(
            sorted(rs_reads),
            sorted((root / "rust/openttd-kernels/src").glob("*.rs")),
        )


if __name__ == "__main__":
    unittest.main()
