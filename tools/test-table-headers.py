#!/usr/bin/env python3
"""Keep the tables C++ fills for Rust out of the headers core headers include."""

import contextlib
import importlib.util
import io
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path, PurePosixPath
from unittest import mock

spec = importlib.util.spec_from_file_location(
    "table_headers", Path(__file__).with_name("table-headers.py")
)
assert spec and spec.loader
checker = importlib.util.module_from_spec(spec)
spec.loader.exec_module(checker)

TABLE = "src/rust/shared_services_table.h"
WIDE = "src/rust/services_ffi.h"


def tree(files: dict[str, str]) -> dict[PurePosixPath, str]:
    sources = {WIDE: "#pragma once\n", TABLE: '#include "services_ffi.h"\n', **files}
    return {PurePosixPath(path): text for path, text in sources.items()}


class TableHeaderTests(unittest.TestCase):
    def hits(self, files: dict[PurePosixPath, str]) -> list[str]:
        return checker.violations(files)

    def test_direct_include_from_a_core_header_is_refused(self) -> None:
        hits = self.hits(
            tree({"src/vehicle_base.h": '#include "rust/shared_services_table.h"\n'})
        )
        self.assertEqual(hits, [f"src/vehicle_base.h -> {TABLE}"])

    def test_reach_through_a_fork_header_names_the_chain(self) -> None:
        files = tree(
            {
                "src/station_base.h": '#include "rust/station_ffi.h"\n',
                "src/rust/station_ffi.h": '#include "shared_services_table.h"\n',
            }
        )
        self.assertEqual(
            self.hits(files),
            [f"src/station_base.h -> src/rust/station_ffi.h -> {TABLE}"],
        )

    def test_angle_includes_resolve_through_each_search_path(self) -> None:
        for spelling in ("rust/shared_services_table.h", "shared_services_table.h"):
            with self.subTest(spelling=spelling):
                files = tree({"src/core/pool_type.hpp": f"#include <{spelling}>\n"})
                self.assertEqual(len(self.hits(files)), 1)

    def test_quoted_relative_include_from_a_subdirectory(self) -> None:
        files = tree(
            {
                "src/script/api/script_x.hpp": '# include "../../rust/shared_services_table.h"\n'
            }
        )
        self.assertEqual(len(self.hits(files)), 1)

    def test_splices_and_comments_inside_a_directive_are_read_as_the_compiler_does(
        self,
    ) -> None:
        for text in (
            '#include \\\n"rust/shared_services_table.h"\n',
            '#in\\\nclude "rust/shared_services_table.h"\n',
            '# /* note */ include "rust/shared_services_table.h"\n',
            "/* a */ #include <rust/shared_services_table.h> // b\n",
            "#include <rust//shared_services_table.h>\n",
            'const char *s = R"x(/*)x";\n#include "rust/shared_services_table.h"\n',
            'const char *s = R"(\n/*\n)";\n#include "rust/shared_services_table.h"\n',
        ):
            with self.subTest(text=text):
                self.assertEqual(len(self.hits(tree({"src/map_func.h": text}))), 1)

    def test_commented_out_includes_are_ignored(self) -> None:
        for text in (
            '/*\n#include "rust/shared_services_table.h"\n*/\n',
            '// #include "rust/shared_services_table.h"\n',
            '// note \\\n#include "rust/shared_services_table.h"\n',
            'const char *s = "/*";\n#include "rust/services_ffi.h"\nconst char *t = "*/";\n',
            'const char *s = R"(\n#include "rust/shared_services_table.h"\n)";\n',
        ):
            with self.subTest(text=text):
                self.assertEqual(self.hits(tree({"src/map_func.h": text})), [])

    def test_generated_setting_addresses_record_is_a_table(self) -> None:
        files = tree(
            {
                "src/settings_type.h": '#include "abi-record-settings.h"\n#include <abi-record-setting_addresses.h>\n',
            }
        )
        self.assertEqual(
            self.hits(files),
            ["src/settings_type.h -> generated-abi/abi-record-setting_addresses.h"],
        )

    def test_generated_service_table_is_refused_from_core_headers(self) -> None:
        for name, extra, expected in (
            (
                "direct quoted",
                {"src/signs_base.h": '#include "abi-table-signs.h"\n'},
                ["src/signs_base.h -> generated-abi/abi-table-signs.h"],
            ),
            (
                "direct angled",
                {"src/framerate_type.h": "#include <abi-table-framerate.h>\n"},
                ["src/framerate_type.h -> generated-abi/abi-table-framerate.h"],
            ),
            (
                "relative generated path",
                {
                    "src/sub/header.h": '#include "../../generated-abi/abi-table-signs.h"\n'
                },
                ["src/sub/header.h -> generated-abi/abi-table-signs.h"],
            ),
            (
                "transitive via boundary header",
                {
                    "src/signs_base.h": '#include "rust/signs_ffi.h"\n',
                    "src/rust/signs_ffi.h": '#include "abi-table-signs.h"\n',
                },
                [
                    "src/signs_base.h -> src/rust/signs_ffi.h -> generated-abi/abi-table-signs.h"
                ],
            ),
        ):
            with self.subTest(case=name):
                self.assertEqual(self.hits(tree(extra)), expected)

    def test_generated_service_table_allowed_from_non_core_includers(self) -> None:
        files = tree(
            {
                "src/signs_base.h": "struct OpenTTDSignServices;\n",
                "src/rust/signs_ffi.h": '#include "abi-table-signs.h"\n',
                "src/signs_cmd.cpp": '#include "rust/signs_ffi.h"\n',
                "src/rust/services_process.cpp": '#include "abi-table-framerate.h"\n',
                "src/tests/session.cpp": '#include "../rust/signs_ffi.h"\n',
            }
        )
        self.assertEqual(self.hits(files), [])

    def test_fillers_tests_and_wide_headers_pass(self) -> None:
        files = tree(
            {
                "src/vehicle_base.h": '#include "rust/services_ffi.h"\n#include <vector>\n',
                "src/rust/services.cpp": '#include "shared_services_table.h"\n',
                "src/tests/fixture.hpp": '#include "../rust/shared_services_table.h"\n',
                "src/rust/session_ffi.h": '#include "shared_services_table.h"\n',
                "src/station_cmd.cpp": '#include "rust/shared_services_table.h"\n',
            }
        )
        self.assertEqual(self.hits(files), [])

    def test_tree_passes(self) -> None:
        self.assertEqual(checker.violations(checker.tree(checker.ROOT)), [])


HEADER = PurePosixPath("src/rust/demo_ffi.h")
LAYOUT = PurePosixPath("rust/openttd-kernels/src/demo.rs")


def table(*lines: str, name: str = "OpenTTDDemoServices") -> dict[PurePosixPath, str]:
    body = "".join(f"\t{line}\n" if line else "\n" for line in lines)
    return {HEADER: f"#pragma once\nstruct {name} {{\n{body}}};\n"}


def member(name: str) -> str:
    return f"void (*{name})() noexcept OPENTTD_SERVICE_DEFAULT({name});"


def members(*names: str) -> tuple[str, ...]:
    return tuple(member(name) for name in names)


class SortTests(unittest.TestCase):
    """Service tables a change leaves less sorted are refused (#1145 item 2)."""

    def hits(
        self,
        head: dict[PurePosixPath, str],
        base: dict[PurePosixPath, str] | None = None,
        added: dict[PurePosixPath, str] | None = None,
    ) -> list[str]:
        return checker.unsorted(head, base or {}, added or {})

    def test_a_new_table_must_be_sorted(self) -> None:
        self.assertEqual(
            self.hits(table(*members("b", "a"))),
            [f"{HEADER}: OpenTTDDemoServices: a sorts before b (new table)"],
        )
        self.assertEqual(
            self.hits(table("uint8_t a, b;")),
            [f"{HEADER}: OpenTTDDemoServices: one line holds a, b (new table)"],
        )
        self.assertEqual(
            self.hits(table(*members("a", "b"), name="OpenTTDDemoLeaves")), []
        )
        self.assertEqual(self.hits(table(*members("a", "b"))), [])

    def test_a_tables_own_disorder_passes_and_new_disorder_is_refused(self) -> None:
        base = table(*members("b", "a", "d", "c"))
        for head in (
            table(*members("b", "a", "d", "c")),
            table(*members("b", "a", "aa", "d", "c")),
            table(*members("b", "d", "c")),
            table(*members("b", "a", "c")),
            table(*members("b", "a", "c", "d")),  # Sorting old members is free.
        ):
            with self.subTest(head=head):
                self.assertEqual(self.hits(head, base), [])
        for head, before, pair in (
            (table(*members("b", "a", "d", "c", "bb")), base, "bb sorts before c"),
            (table(*members("b", "a", "d", "c", "a0")), base, "a0 sorts before c"),
            (
                table(*members("a", "c", "b")),
                table(*members("a", "b", "c")),
                "b sorts before c",
            ),
            (table(*members("b", "z", "a", "d", "c")), base, "a sorts before z"),
        ):
            with self.subTest(head=head):
                self.assertEqual(
                    self.hits(head, before),
                    [f"{HEADER}: OpenTTDDemoServices: {pair} (new or moved member)"],
                )
        self.assertEqual(self.hits(table("uint8_t a, b;"), table("uint8_t a, b;")), [])
        self.assertEqual(
            self.hits(table("uint8_t a, b;"), table("uint8_t a;", "uint8_t b;")),
            [
                f"{HEADER}: OpenTTDDemoServices: one line holds a, b "
                "(new or moved member)"
            ],
        )

    def test_groups_comments_and_calling_conventions(self) -> None:
        for separator in ("", "/* Commands. */", "// Commands.", "///< Commands."):
            with self.subTest(separator=separator):
                self.assertEqual(
                    self.hits(table(member("b"), separator, member("a"))), []
                )
        self.assertEqual(
            len(self.hits(table(member("b") + " ///< The b; then a.", member("a")))),
            1,
        )
        self.assertEqual(
            self.hits(
                table(
                    "bool (OPENTTD_RUST_CALL *zeta)(void *);",
                    "const OpenTTDShared *alpha;",
                )
            ),
            [f"{HEADER}: OpenTTDDemoServices: alpha sorts before zeta (new table)"],
        )
        self.assertEqual(
            checker.members(
                "const X *(*water)() noexcept; ///< getter; avoids recursion."
            ),
            ("water",),
        )
        self.assertEqual(checker.members("uint32_t costs[4] = {};"), ("costs",))
        self.assertEqual(checker.members("/* a; b; */"), ())

    def test_every_member_on_a_line_and_multiline_comments(self) -> None:
        for line in ("void (*b)(), (*a)();", "void (*b)(); /* note */ void (*a)();"):
            with self.subTest(line=line):
                self.assertEqual(
                    self.hits(table(line)),
                    [
                        f"{HEADER}: OpenTTDDemoServices: a sorts before b (new table)",
                        f"{HEADER}: OpenTTDDemoServices: one line holds b, a "
                        "(new table)",
                    ],
                )
        self.assertEqual(
            self.hits(
                table(member("z"), "/* The commands,", "   int zz; */", member("a"))
            ),
            [],
        )

    def test_shifts_templates_and_braces_in_comments(self) -> None:
        self.assertEqual(checker.members("int a[1 << 2], b;"), ("a", "b"))
        self.assertEqual(
            checker.members("std::array<std::array<int, 2>, 3> x;"), ("x",)
        )
        self.assertEqual(checker.members("uint8_t x = 4 >> 1, y;"), ("x", "y"))
        self.assertEqual(
            self.hits(table(member("b"), "/* Not the end:", "};", "*/", member("a"))),
            [],
        )
        self.assertEqual(
            self.hits(table(member("z"), "/* }; */ " + member("a"))),
            [f"{HEADER}: OpenTTDDemoServices: a sorts before z (new table)"],
        )

    def test_typedef_and_template_definitions_are_tables(self) -> None:
        for opening, closing in (
            ("typedef struct OpenTTDDemoServices {", "} OpenTTDDemoServices;"),
            ("template <typename Spec> struct OpenTTDDemoServices {", "};"),
        ):
            with self.subTest(opening=opening):

                def text(
                    *names: str, opening: str = opening, closing: str = closing
                ) -> dict[PurePosixPath, str]:
                    body = "".join(f"\t{member(name)}\n" for name in names)
                    return {HEADER: f"{opening}\n{body}{closing}\n"}

                self.assertEqual(self.hits(text("b", "a", "aa"), text("b", "a")), [])
                self.assertEqual(
                    self.hits(text("b", "a", "c", "a0"), text("b", "a", "c")),
                    [
                        f"{HEADER}: OpenTTDDemoServices: a0 sorts before c "
                        "(new or moved member)"
                    ],
                )
                layout = '"OpenTTDDemoServices" ["probe"] => S { a };'
                self.assertEqual(
                    len(self.hits(text("b", "a"), text("b", "a"), {LAYOUT: layout})),
                    1,
                )

    def test_a_table_laid_out_in_a_new_crate_file_must_be_sorted(self) -> None:
        unsorted = table(*members("b", "a"))
        layout = 'crate::abi::layouts! {\n    "OpenTTDDemoServices" ["probe"] => S { a, b };\n}\n'
        self.assertEqual(
            self.hits(unsorted, unsorted, {LAYOUT: layout}),
            [
                f"{HEADER}: OpenTTDDemoServices: a sorts before b "
                f"(laid out in {LAYOUT}, which this change adds)"
            ],
        )
        self.assertEqual(self.hits(unsorted, unsorted), [])
        other = layout.replace("OpenTTDDemoServices", "OpenTTDOtherServices")
        self.assertEqual(self.hits(unsorted, unsorted, {LAYOUT: other}), [])

    def test_the_recorded_findings_are_refused(self) -> None:
        """1098-R1-5's slots and #1123's finding 5, reduced to their members."""
        before = members("get_vehicle", "grf_file_set_cargo_map", "industry_spec")
        after = members(
            "get_vehicle",
            "grf_file_set_cargo_map",
            "grf_file_railtype_list",
            "grf_file_tramtype_list",
            "grf_file_railtype_map",
            "industry_spec",
        )
        shared = "OpenTTDSharedServices"
        self.assertEqual(
            len(self.hits(table(*after, name=shared), table(*before, name=shared))),
            2,
        )
        tile = table(*members("trees", "industry_policy", "industry_costs"))
        layout = '"OpenTTDDemoServices" ["landscape"] => Tile { trees };'
        self.assertEqual(len(self.hits(tile, tile)), 0)
        self.assertEqual(len(self.hits(tile, tile, {LAYOUT: layout})), 2)

    def test_main_reports_every_check(self) -> None:
        for reach, order, growth, late, code in (
            ([], [], [], [], 0),
            (["x"], [], [], [], 1),
            ([], ["y"], [], [], 1),
            ([], [], ["z"], [], 1),
            ([], [], [], ["w"], 1),
        ):
            output = io.StringIO()
            with (
                self.subTest(reach=reach, order=order, growth=growth, late=late),
                mock.patch.object(sys, "argv", ["table-headers.py"]),
                mock.patch.object(checker, "violations", return_value=reach),
                mock.patch.object(checker, "sort_hits", return_value=order),
                mock.patch.object(checker, "table_growth_hits", return_value=growth),
                mock.patch.object(checker, "late_hits", return_value=late),
                mock.patch.object(checker, "tree", return_value={}),
                contextlib.redirect_stdout(output),
            ):
                self.assertEqual(checker.main(), code)
            self.assertIn(f"from core headers: {len(reach)}", output.getvalue())
            self.assertIn(f"less sorted: {len(order)}", output.getvalue())
            self.assertIn(f"core headers reach: {len(growth)}", output.getvalue())
            self.assertEqual("forward declaration" in output.getvalue(), bool(growth))

    def test_the_base_is_the_merge_base_and_its_crate_files(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)

            def git(*arguments: str) -> None:
                subprocess.run(
                    ["git", "-c", "user.name=t", "-c", "user.email=t@t", *arguments],
                    cwd=root,
                    check=True,
                    capture_output=True,
                )

            def write(files: dict[PurePosixPath, str]) -> None:
                for path, text in files.items():
                    (root / path).parent.mkdir(parents=True, exist_ok=True)
                    (root / path).write_text(text)

            git("init", "-q", "-b", "main")
            write(table(*members("b", "a")))
            # A name Git C-quotes in plain output must still match (review of #1229).
            present = PurePosixPath(checker.CRATE) / "données.rs"
            write({present: '"OpenTTDDemoServices" ["probe"] => S { a };'})
            # Nor one whose name holds a carriage return (re-check of #1229).
            returned = PurePosixPath(checker.CRATE) / "rail\rprobe.rs"
            write({returned: '"OpenTTDDemoServices" ["probe"] => S { a };'})
            git("add", "-A")
            git("commit", "-q", "-m", "base")
            git("checkout", "-q", "-b", "pass")
            # A file the merge base holds need not lay out a sorted table.
            self.assertEqual(checker.sort_hits(root, "main"), [])
            # One new since the merge base, named in no list, must.
            write({LAYOUT: '"OpenTTDDemoServices" ["probe"] => S { a };'})
            self.assertEqual(len(checker.sort_hits(root, "main")), 1)
            git("add", "-A")
            git("commit", "-q", "-m", "add")
            git("checkout", "-q", "main")
            git("commit", "-q", "--allow-empty", "-m", "later base")
            git("checkout", "-q", "pass")
            self.assertEqual(len(checker.sort_hits(root, "main")), 1)
            git("checkout", "-q", "main")
            git("merge", "-q", "pass")
            self.assertEqual(checker.sort_hits(root, "main"), [])


CORE = PurePosixPath("src/station_base.h")
TABLE_HEADER = PurePosixPath("src/rust/demo_table.h")


class LateIncludeTests(unittest.TestCase):
    """A system header a source first includes after safeguards.h (#1449)."""

    def hits(self, head: str, base: str) -> list[str]:
        files = {
            "src/safeguards.h": "",
            "src/stdafx.h": "#include <string>\n",
            "src/rust/rail.h": '#include "../stdafx.h"\n#include <atomic>\n',
            "src/wide.h": '#include "rust/rail.h"\n',
            "src/visit.cpp": '#include "safeguards.h"\n#include <abi-visit-X.hpp>\n',
        }
        stdafx = '#include "stdafx.h"\n'
        return checker.late_include_hits(
            tree({**files, "src/signal.cpp": stdafx + head}),
            tree({**files, "src/signal.cpp": stdafx + base}),
        )

    def test_a_header_added_below_or_cut_from_above_is_refused(self) -> None:
        guard = '#include "safeguards.h"\n'
        rail, wide = '#include "rust/rail.h"\n', '#include "wide.h"\n'
        late = ["src/signal.cpp: atomic"]
        for name, head, base, expected in (
            ("cut from above", guard + rail, wide + guard + rail, late),
            ("added below", guard + rail, guard, late),
            ("directly", guard + "#include <atomic>\n", guard, late),
            ("already late", guard + wide, guard + rail, []),
            ("above it", rail + guard + wide, guard, []),
            ("already in above", guard + "#include <string>\n", guard, []),
        ):
            with self.subTest(name):
                self.assertEqual(self.hits(head, base), expected)

    def test_the_tree_passes_against_its_base(self) -> None:
        self.assertEqual(checker.late_hits(checker.ROOT, "origin/rust-migration"), [])


class GrowthTests(unittest.TestCase):
    """A table grown where core headers reach it is refused (#1183 item 2)."""

    def hits(
        self, head: dict[PurePosixPath, str], base: dict[PurePosixPath, str]
    ) -> list[str]:
        return checker.growth_hits(head, base)

    def test_a_member_added_in_a_reached_header_fails_with_its_chain(self) -> None:
        reach = {CORE: '#include "rust/demo_ffi.h"\n'}
        base = {**reach, **table(*members("a", "b"))}
        head = {**reach, **table(*members("a", "b", "c"))}
        self.assertEqual(
            self.hits(head, base),
            [f"{HEADER}: OpenTTDDemoServices gains c (reached by {CORE} -> {HEADER})"],
        )

    def test_a_table_header_or_an_unreached_header_may_grow(self) -> None:
        base, head = table(*members("a")), table(*members("a", "b"))
        self.assertEqual(self.hits(head, base), [])
        reach = {CORE: '#include "rust/demo_table.h"\n'}
        self.assertEqual(
            self.hits(
                {**reach, TABLE_HEADER: head[HEADER]},
                {**reach, TABLE_HEADER: base[HEADER]},
            ),
            [],
        )

    def test_a_new_table_in_a_reached_header_fails(self) -> None:
        reach = {CORE: '#include "rust/demo_ffi.h"\n'}
        hits = self.hits({**reach, **table(*members("a"))}, reach)
        self.assertEqual(len(hits), 1)
        self.assertIn("OpenTTDDemoServices is new to this header", hits[0])

    def test_a_removed_member_passes_and_a_renamed_one_fails(self) -> None:
        reach = {CORE: '#include "rust/demo_ffi.h"\n'}
        base = {**reach, **table(*members("a", "b"))}
        self.assertEqual(self.hits({**reach, **table(*members("a"))}, base), [])
        hits = self.hits({**reach, **table(*members("a", "c"))}, base)
        self.assertEqual(len(hits), 1)
        self.assertIn("gains c", hits[0])

    def test_a_table_moved_out_of_its_table_header_fails(self) -> None:
        text = table(*members("a"))[HEADER]
        base = {
            CORE: '#include "rust/demo_ffi.h"\n',
            HEADER: '#pragma once\n#include "demo_table.h"\n',
            TABLE_HEADER: text,
        }
        head = {CORE: '#include "rust/demo_ffi.h"\n', HEADER: text}
        self.assertEqual(
            checker.violations(base), [f"{CORE} -> {HEADER} -> {TABLE_HEADER}"]
        )
        hits = self.hits(head, base)
        self.assertEqual(len(hits), 1)
        self.assertIn("is new to this header", hits[0])

    def test_a_table_declared_in_a_core_header_fails(self) -> None:
        text = table(*members("a"))[HEADER]
        hits = self.hits({CORE: text}, {})
        self.assertEqual(
            hits,
            [f"{CORE}: OpenTTDDemoServices is new to this header (reached by {CORE})"],
        )
        self.assertEqual(checker.service_tables({CORE: text}), {})

    def test_an_indented_table_in_a_core_header_fails(self) -> None:
        def header(*names: str) -> str:
            body = "".join(f"\t\t{member(name)}\n" for name in names)
            return (
                f"namespace demo {{\n\tstruct OpenTTDDemoServices {{\n{body}\t}};\n}}\n"
            )

        hits = self.hits({CORE: header("a", "b")}, {CORE: header("a")})
        self.assertEqual(
            hits, [f"{CORE}: OpenTTDDemoServices gains b (reached by {CORE})"]
        )

    def test_a_member_after_a_nested_declaration_is_read(self) -> None:
        def header(*names: str) -> str:
            body = "".join(f"\t\t{member(name)}\n" for name in names)
            nested = "\t\tstruct {\n\t\t\tint depth;\n\t\t} opts;\n"
            return (
                f"namespace demo {{\n\tstruct OpenTTDDemoServices {{\n"
                f"{nested}{body}\t}};\n}}\n"
            )

        hits = self.hits({CORE: header("a", "b")}, {CORE: header("a")})
        self.assertEqual(
            hits, [f"{CORE}: OpenTTDDemoServices gains b (reached by {CORE})"]
        )

    def test_the_tree_has_not_grown_against_its_base(self) -> None:
        self.assertEqual(
            checker.table_growth_hits(checker.ROOT, "origin/rust-migration"), []
        )


if __name__ == "__main__":
    unittest.main()
