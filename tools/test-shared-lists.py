#!/usr/bin/env python3
"""The shape of the lists that every window port edits, and the merge of them (#1699)."""

import json
import subprocess
import tempfile
import unittest
from pathlib import Path

import shared_lists

API = "rust/openttd-kernels/src/gui_api.rs"
OPENERS = "src/rust/window_openers.cpp"
BUDGET = {"measurement": "how", "budget": 9}


def initializers(names: str) -> str:
    rows = "".join(f"\t.{n} = []() noexcept {{ {n.upper()}(); }},\n" for n in names)
    return f"static const T t{{\n{rows}}};\n"


class SharedListsTests(unittest.TestCase):
    def setUp(self) -> None:
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.git("init", "-q", "-b", "main")
        self.git("config", "user.name", "Test")
        self.git("config", "user.email", "test@example.invalid")

    def git(self, *arguments: str) -> str:
        return shared_lists.git(self.root, *arguments)

    def write(self, files: dict[str, str]) -> None:
        for name, text in files.items():
            (self.root / name).parent.mkdir(parents=True, exist_ok=True)
            (self.root / name).write_text(text)

    def merge(
        self, start: dict[str, str], ours: dict[str, str], theirs: dict[str, str]
    ) -> int:
        """Merge theirs into ours, and settle the lists."""
        for branch, files in (("main", start), ("theirs", theirs), ("ours", ours)):
            if branch != "main":
                self.git("checkout", "-q", "-b", branch, "main")
            self.write(files)
            self.git("add", "-A")
            self.git("commit", "-q", "-m", branch)
        with self.assertRaises(subprocess.CalledProcessError):
            self.git("merge", "-q", "theirs")
        return shared_lists.resolve(self.root)

    def text(self, path: str) -> str:
        return (self.root / path).read_text()

    def test_a_branch_from_before_the_shape_merges_into_it(self) -> None:
        times = {"a": 1.0, "c": 3.0}
        theirs = {
            API: "".join(f"pub use crate::m::{n};\n" for n in "acd"),
            shared_lists.BUDGET: json.dumps(BUDGET),
            f"{shared_lists.SECONDS}/a.json": "1.0\n",
            f"{shared_lists.SECONDS}/c.json": "3.5\n",
            f"{shared_lists.SECONDS}/d.json": "4.0\n",
        }
        code = self.merge(
            {
                API: "pub use crate::m::{a, c};\n",
                shared_lists.BUDGET: json.dumps(BUDGET | {"seconds": times}),
            },
            {
                API: "pub use crate::m::{\n    a, b, c,\n};\n",
                shared_lists.BUDGET: json.dumps(
                    BUDGET | {"seconds": {"b": 2.0, "c": 3.0}}, indent=2
                ),
            },
            theirs,
        )
        self.assertEqual(code, 0)
        self.assertEqual(self.git("diff", "--name-only", "--diff-filter=U"), "")
        self.assertEqual(
            self.text(API), "".join(f"pub use crate::m::{n};\n" for n in "abcd")
        )
        self.assertEqual(json.loads(self.text(shared_lists.BUDGET)), BUDGET)
        self.assertEqual(
            shared_lists.scenario_times(self.root), {"b": 2.0, "c": 3.5, "d": 4.0}
        )

    def test_rows_that_the_sides_removed_go(self) -> None:
        code = self.merge(
            {OPENERS: initializers("abcd")},
            {OPENERS: initializers("acd")},
            {OPENERS: initializers("abd")},
        )
        self.assertEqual(code, 0)
        self.assertEqual(self.text(OPENERS), initializers("ad"))

    def test_what_both_sides_changed_is_left_with_its_conflict(self) -> None:
        cases = {
            "one row": (
                "pub use crate::m::a;\n",
                "pub use crate::n::a;\n",
                "pub use crate::o::a;\n",
            ),
            "code": ("fn f() {}\n", "fn g() {}\n", "fn h() {}\n"),
        }
        for name, (start, ours, theirs) in cases.items():
            with self.subTest(name):
                self.setUp()
                self.assertEqual(
                    self.merge({API: start}, {API: ours}, {API: theirs}), 1
                )
                self.assertIn("<<<<<<<", self.text(API))
                self.assertEqual(
                    self.git("diff", "--name-only", "--diff-filter=U").strip(), API
                )

    def test_an_import_that_one_moved_and_the_other_removed_is_left(self) -> None:
        a, b = (f"pub use crate::m::{name};\n" for name in "ab")
        gap = "".join(f"pub use crate::n::{name};\n" for name in "efg")
        code = self.merge(
            {API: f"{a}{b}{gap}"},
            {API: f"{a}{gap}pub use crate::n::w;\npub use crate::z::b;\n"},
            {API: f"{a}{gap}pub use crate::n::x;\n"},
        )
        self.assertEqual(code, 1)
        self.assertIn("<<<<<<<", self.text(API))

    def test_a_list_that_git_merged_alone_gets_the_shape(self) -> None:
        rows = "".join(f"pub use crate::m::{name};\n" for name in "abc")
        code = self.merge(
            {API: rows, OPENERS: initializers("a")},
            {API: f"pub use crate::a::{{x, y}};\n{rows}", OPENERS: initializers("ab")},
            {API: f"{rows}pub use crate::z::e;\n", OPENERS: initializers("ac")},
        )
        self.assertEqual(code, 0)
        self.assertEqual(shared_lists.shape_errors(self.root), [])
        self.assertEqual(self.text(OPENERS), initializers("abc"))
        self.assertEqual(self.git("diff", "--name-only"), "")

    def test_a_conflict_elsewhere_is_named(self) -> None:
        code = self.merge({"x": "a\n"}, {"x": "b\n"}, {"x": "c\n"})
        self.assertEqual(code, 1)

    def test_the_check_names_an_import_of_several_items(self) -> None:
        self.write({API: "pub use crate::m::a;\npub use crate::m::b;\n"})
        self.assertEqual(shared_lists.shape_errors(self.root), [])
        self.write({API: "pub use crate::m::{a, b};\n"})
        (error,) = shared_lists.shape_errors(self.root)
        self.assertIn(f"{API}: an import names several items", error)

    def test_the_lists_of_the_checkout_have_the_shape(self) -> None:
        self.assertEqual(shared_lists.shape_errors(shared_lists.ROOT), [])
        for path in shared_lists.RUST:
            text = (shared_lists.ROOT / path).read_text()
            self.assertEqual(shared_lists.shaped(text), text, path)

    def test_phase6_shared_lists_and_debt_jsons_resolve_cleanly(self) -> None:
        kept = "tools/kept-fixture-exports.txt"
        mem = "tools/simulation/memory-check.txt"
        cmake = "src/CMakeLists.txt"
        reg = "tools/simulation/registry.py"
        abi = "tools/migration/windows-abi.cpp"
        ffi = "src/rust/sample_ffi.h"
        gui = "tools/simulation/gui.py"
        debt = "migration/clippy-debt.json"
        start = {
            kept: "# header\nexp_a | f.cpp | #736\nexp_b | f.cpp | #736\nexp_c | f.cpp | #736\n",
            mem: "# header\nscen-a\nscen-b\nscen-c\n",
            cmake: "add_files(\n    a.cpp\n    b.cpp\n    c.cpp\n)\n",
            reg: "    from . import (\n        alpha,\n        beta,\n        gamma,\n    )\n",
            abi: '#include "a.h"\n#include "b.h"\n#include "c.h"\n',
            ffi: (
                'extern "C" {\n'
                "void OPENTTD_RUST_CALL fn_a();\n"
                "void OPENTTD_RUST_CALL fn_b();\n"
                "void OPENTTD_RUST_CALL fn_c();\n"
                "}\n"
            ),
            gui: (
                "@dataclass(frozen=True)\nclass Script:\n"
                "    # Base field.\n    base_flag: bool = False\n"
            ),
            debt: shared_lists.dump_debt(
                {
                    "inventory_head": "aaa",
                    "schema": 1,
                    "version": "1.99.0",
                    "sites": {"k1": [1], "k2": [1], "k3": [1]},
                }
            ),
        }
        ours = {
            kept: "# header\nexp_b | f.cpp | #736\nexp_c | f.cpp | #736\n",
            mem: "# header\nscen-b\nscen-c\n",
            cmake: "add_files(\n    b.cpp\n    c.cpp\n)\n",
            reg: "    from . import (\n        beta,\n        gamma,\n    )\n",
            abi: '#include "b.h"\n#include "c.h"\n',
            ffi: (
                'extern "C" {\n'
                "void OPENTTD_RUST_CALL fn_b();\n"
                "void OPENTTD_RUST_CALL fn_c();\n"
                "}\n"
            ),
            gui: (
                "@dataclass(frozen=True)\nclass Script:\n"
                "    # Base field.\n    base_flag: bool = False\n"
                "    # Ours.\n    ours_flag: bool = False\n"
            ),
            debt: shared_lists.dump_debt(
                {
                    "inventory_head": "aaa",
                    "schema": 1,
                    "version": "1.99.0",
                    "sites": {"k2": [1], "k3": [1]},
                }
            ),
        }
        theirs = {
            kept: "# header\nexp_a | f.cpp | #736\nexp_c | f.cpp | #736\n",
            mem: "# header\nscen-a\nscen-c\n",
            cmake: "add_files(\n    a.cpp\n    c.cpp\n)\n",
            reg: "    from . import (\n        alpha,\n        gamma,\n    )\n",
            abi: '#include "a.h"\n#include "c.h"\n',
            ffi: (
                'extern "C" {\n'
                "void OPENTTD_RUST_CALL fn_a();\n"
                "void OPENTTD_RUST_CALL fn_c();\n"
                "}\n"
            ),
            gui: (
                "@dataclass(frozen=True)\nclass Script:\n"
                "    # Base field.\n    base_flag: bool = False\n"
                "    # Theirs.\n    theirs_flag: bool = False\n"
            ),
            debt: shared_lists.dump_debt(
                {
                    "inventory_head": "bbb",
                    "schema": 1,
                    "version": "1.99.0",
                    "sites": {"k1": [1], "k3": [1]},
                }
            ),
        }
        code = self.merge(start, ours, theirs)
        self.assertEqual(code, 0)
        self.assertEqual(self.git("diff", "--name-only", "--diff-filter=U"), "")
        self.assertEqual(self.text(kept), "# header\nexp_c | f.cpp | #736\n")
        self.assertEqual(self.text(mem), "# header\nscen-c\n")
        self.assertEqual(self.text(cmake), "add_files(\n    c.cpp\n)\n")
        self.assertEqual(self.text(reg), "    from . import (\n        gamma,\n    )\n")
        self.assertEqual(self.text(abi), '#include "c.h"\n')
        self.assertEqual(
            self.text(ffi), 'extern "C" {\nvoid OPENTTD_RUST_CALL fn_c();\n}\n'
        )
        self.assertIn("ours_flag: bool = False", self.text(gui))
        self.assertIn("theirs_flag: bool = False", self.text(gui))
        merged_debt = json.loads(self.text(debt))
        self.assertEqual(merged_debt["inventory_head"], "bbb")
        self.assertEqual(merged_debt["sites"], {"k3": [1]})

    def test_debt_json_double_shrink_merges_and_growth_or_cmake_logic_is_left(
        self,
    ) -> None:
        debt = "migration/clippy-debt.json"
        cmake = "src/CMakeLists.txt"
        # Double-shrink (ours shrank, theirs deleted; or both shrank comparably) merges cleanly.
        d_start = shared_lists.dump_debt(
            {
                "inventory_head": "a",
                "schema": 1,
                "version": "1.99.0",
                "sites": {"k1": [1, 1, 1, 1], "k2": [1, 1, 1]},
            }
        )
        d_ours = shared_lists.dump_debt(
            {
                "inventory_head": "a",
                "schema": 1,
                "version": "1.99.0",
                "sites": {"k1": [1, 1, 1], "k2": [1, 1]},
            }
        )
        d_theirs = shared_lists.dump_debt(
            {
                "inventory_head": "b",
                "schema": 1,
                "version": "1.99.0",
                "sites": {"k2": [1]},
            }
        )
        self.assertEqual(
            self.merge({debt: d_start}, {debt: d_ours}, {debt: d_theirs}), 0
        )
        self.assertEqual(json.loads(self.text(debt))["sites"], {"k2": [1]})
        # Empty headerless list after both sides delete all rows produces "" (not "\n").
        self.setUp()
        baseline = "tools/orphan-export-baseline.txt"
        self.assertEqual(
            self.merge({baseline: "a\nb\n"}, {baseline: "b\n"}, {baseline: "a\n"}), 0
        )
        self.assertEqual(self.text(baseline), "")
        # Growth on one side + change on the other, or CMake logic conflict, stays unmerged.
        self.setUp()
        g_start = shared_lists.dump_debt(
            {
                "inventory_head": "a",
                "schema": 1,
                "version": "1.99.0",
                "sites": {"k": [1, 1]},
            }
        )
        g_ours = shared_lists.dump_debt(
            {
                "inventory_head": "a",
                "schema": 1,
                "version": "1.99.0",
                "sites": {"k": [1, 1, 1]},
            }
        )
        g_theirs = shared_lists.dump_debt(
            {
                "inventory_head": "b",
                "schema": 1,
                "version": "1.99.0",
                "sites": {"k": [1]},
            }
        )
        code = self.merge(
            {debt: g_start, cmake: "if(FOO)\n    set(X 1)\nendif()\n"},
            {debt: g_ours, cmake: "if(FOO)\n    set(X 2)\nendif()\n"},
            {debt: g_theirs, cmake: "if(FOO)\n    set(X 3)\nendif()\n"},
        )
        self.assertEqual(code, 1)
        unmerged = set(self.git("diff", "--name-only", "--diff-filter=U").splitlines())
        self.assertEqual(unmerged, {debt, cmake})


if __name__ == "__main__":
    unittest.main()
