#!/usr/bin/env python3
"""Exercise the PR file overlaps, stocktakes, base-update checks and Found-by counts."""

import contextlib
import io
import json
import os
import subprocess
import sys
import tempfile
import threading
import unittest
from argparse import Namespace
from pathlib import Path
from typing import Any
from unittest import mock

import base_update
import retrospective as facts
import row_union

SCRIPT = Path(__file__).resolve().with_name("retrospective.py")


class RetrospectiveTests(unittest.TestCase):
    def test_readiness_reads_prs_together_and_reports_them_in_order(self) -> None:
        later_done = threading.Event()

        def pull_files(_repo: str, number: int) -> list[dict[str, str]]:
            if number == 2:
                self.assertTrue(later_done.wait(10), "PR 1 waited for PR 2")
            else:
                later_done.set()
            names = ["tools/shared.py", f"tools/only-{number}.py"]
            return [{"filename": name} for name in names[number == 3 :]]

        argv = ["retrospective.py", "readiness", "--repo", "owner/repo"]
        with (
            mock.patch.object(sys, "argv", [*argv, "2", "1", "3", "2"]),
            mock.patch.object(facts.ci, "pull_files", side_effect=pull_files),
            contextlib.redirect_stdout(io.StringIO()) as output,
        ):
            facts.main()
        result = json.loads(output.getvalue())
        self.assertEqual([pull["number"] for pull in result["pulls"]], [2, 1, 3])
        self.assertEqual(
            result["overlaps"], [{"prs": [2, 1], "files": ["tools/shared.py"]}]
        )

    def test_stocktake_invokes_one_metric_for_both_endpoints(self) -> None:
        first = {
            "metric_version": 2,
            "metric_implementation": "same-code-hash",
            "metric_scope": "same-source-inventory",
            "baseline": "original",
            "head": "first",
            "original_total": 10,
            "whole_fork_retired": 3,
            "compiled_cpp": 9,
            "fork_cpp": 12,
            "candidate_cpp_upper_bound": 11,
            "rust": 4,
            "rust_code": 3,
            "rust_text": 1,
            "tooling": 2,
        }
        second = dict(
            first, head="second", whole_fork_retired=4, compiled_cpp=8, rust_code=5
        )
        with mock.patch.object(
            facts.subprocess,
            "check_output",
            side_effect=map(json.dumps, [first, second]),
        ) as metric:
            result = facts.stocktake("start", "end")
        commands = [call.args[0] for call in metric.call_args_list]
        self.assertEqual(commands[0][:-1], commands[1][:-1])
        self.assertEqual([command[-1] for command in commands], ["start", "end"])
        self.assertEqual(result["heads"], ["first", "second"])
        self.assertEqual(
            next(r for r in result["rows"] if r["metric"] == "compiled_cpp")["delta"],
            -1,
        )
        # #1221: root reads the Rust code and oracle text apart.
        self.assertLessEqual(
            {"rust_code", "rust_text"}, {r["metric"] for r in result["rows"]}
        )
        self.assertEqual(
            next(r for r in result["rows"] if r["metric"] == "rust_code")["delta"], 2
        )
        second["metric_version"] = 1
        with (
            mock.patch.object(
                facts.subprocess,
                "check_output",
                side_effect=map(json.dumps, [first, second]),
            ),
            self.assertRaises(ValueError),
        ):
            facts.stocktake("start", "end")


class BaseUpdateTests(unittest.TestCase):
    """Fixture histories: `main` is the PR branch, `origin/rust-migration` the base."""

    def setUp(self) -> None:
        self.temp = tempfile.TemporaryDirectory()
        self.repo = Path(self.temp.name)
        self.git("init", "-q", "-b", "main")
        self.git("config", "user.email", "fixture@example.invalid")
        self.git("config", "user.name", "Fixture")
        self.write(
            {
                "tools/x.py": "a\nb\nc\n",
                "docs/x.md": "a\nb\nc\n",
                "tools/old.py": "".join(f"line {n}\n" for n in range(9)),
            }
        )
        self.commit("init")
        self.git("branch", "base")

    def tearDown(self) -> None:
        self.temp.cleanup()

    def git(self, *arguments: str) -> str:
        return subprocess.run(
            ["git", *arguments],
            cwd=self.repo,
            check=True,
            capture_output=True,
            text=True,
        ).stdout.strip()

    def write(self, files: dict[str, str]) -> None:
        for name, text in files.items():
            (self.repo / name).parent.mkdir(parents=True, exist_ok=True)
            (self.repo / name).write_text(text)

    def commit(self, title: str) -> str:
        self.git("add", "-A")
        self.git("commit", "-q", "-m", title)
        return self.git("rev-parse", "HEAD")

    def on(self, branch: str, files: dict[str, str], title: str) -> None:
        self.git("checkout", "-q", branch)
        self.write(files)
        self.commit(title)
        self.git("checkout", "-q", "main")

    def merge(
        self, branch: str = "base", resolved: dict[str, str] | None = None
    ) -> str:
        """Merge `branch` into main, resolving conflicts with `resolved`."""
        subprocess.run(
            ["git", "merge", "-q", "--no-ff", "--no-commit", branch],
            cwd=self.repo,
            capture_output=True,
        )
        self.write(resolved or {})
        sha = self.commit("Update: merge")
        self.git("update-ref", "refs/remotes/origin/rust-migration", "base")
        return sha

    def conflict(self, path: str) -> None:
        self.on("base", {path: "a\nBASE\nc\n"}, "base side")
        self.on("main", {path: "a\nMINE\nc\n"}, "branch side")

    def cli(self, *arguments: str, where: str = "") -> tuple[int, str]:
        result = subprocess.run(
            [sys.executable, str(SCRIPT), "base-update", *arguments],
            cwd=self.repo / where,
            capture_output=True,
            text=True,
            env={**os.environ, "GIT_CONFIG_GLOBAL": os.devnull},
        )
        return result.returncode, result.stdout + result.stderr

    def classify(self, sha: str = "HEAD") -> base_update.Merge:
        return base_update.classify(self.repo, sha, "origin/rust-migration")

    def test_clean_merge_needs_only_ci(self) -> None:
        self.on("base", {"tools/x.py": "A\nb\nc\n"}, "base side")
        self.on("main", {"tools/x.py": "a\nb\nC\n"}, "branch side")
        sha = self.merge()
        code, out = self.cli()
        self.assertEqual(code, 0, out)
        self.assertIn(f"Base update {sha[:10]}: clean; needs only CI", out)
        self.assertIn("docs/workflow.md#integration", out)

    def test_conflict_kept_on_both_sides_needs_only_ci(self) -> None:
        self.conflict("tools/x.py")
        self.merge(resolved={"tools/x.py": "a\nMINE\nBASE\nc\n"})
        code, out = self.cli("--json")
        self.assertEqual(code, 0, out)
        result = json.loads(out)
        self.assertEqual(result["merges"][0]["classification"], "both-sides")
        self.assertEqual(result["merges"][0]["label"], "both-sides")
        self.assertIn("both-sides; needs only CI", result["status_line"])

    def test_conflict_resolved_with_an_edit_needs_review(self) -> None:
        self.conflict("tools/x.py")
        sha = self.merge(resolved={"tools/x.py": "a\nMERGED\nc\n"})
        code, out = self.cli(sha)
        self.assertEqual(code, base_update.EXIT_NEEDS_REVIEW, out)
        self.assertIn("needs review", out)
        self.assertIn("tools/x.py: conflict resolved with an edit", out)
        self.assertIn(
            "a fresh reviewer checks the conflict resolution in tools/x.py", out
        )
        self.assertIn(f"git show --remerge-diff {sha[:10]}", out)

    def list_conflict(self, path: str, start: str, base: str, main: str) -> None:
        """Both sides change the list of a file that has one, from `start`."""
        self.on("base", {path: start}, "the list")
        self.merge()
        self.on("base", {path: base}, "base side")
        self.on("main", {path: main}, "branch side")

    def test_the_rows_of_both_sides_in_a_list_need_only_ci(self) -> None:
        path = "rust/openttd-gui/src/lib.rs"
        wrapped = '    (\n        "b.cpp",\n        0,\n        &b::B_DESC,\n    ),\n'
        rows = [f'    ("{name}.cpp", 0, &{name}::DESC),\n' for name in "acde"]
        self.list_conflict(path, "[\n];\n", f"[\n{rows[0]}{rows[2]}];\n",
                           f"[\n{wrapped}{rows[3]}];\n")  # fmt: skip
        self.merge(resolved={path: f"[\n{rows[0]}{wrapped}{rows[2]}{rows[3]}];\n"})
        code, out = self.cli()
        self.assertEqual(code, 0, out)
        self.assertIn("both-sides; needs only CI", out)
        self.assertIn("a list that is the merge of its rows", out)

    def test_names_that_a_list_in_braces_wraps_are_rows(self) -> None:
        path = "rust/openttd-kernels/src/gui_api.rs"
        start = "pub use crate::m::{a, d};\n"
        base, main = (f"pub use crate::m::{{\n    a, {n}, d,\n}};\n" for n in "bc")
        self.list_conflict(path, start, base, main)
        head = self.git("rev-parse", "HEAD")
        rows = "".join(f"pub use crate::m::{name};\n" for name in "abcd")
        for resolved in ("pub use crate::m::{\n    a, b, c, d,\n};\n", rows):
            self.git("reset", "-q", "--hard", head)
            self.merge(resolved={path: resolved})
            self.assertEqual(self.classify().classification, base_update.BOTH_SIDES)
        self.git("reset", "-q", "--hard", head)
        self.merge(resolved={path: "pub use crate::m::{\n    a, b, d,\n};\n"})
        self.assertEqual(self.classify().classification, base_update.NEEDS_REVIEW)

    def test_a_list_put_in_shape_in_a_merge_without_a_conflict_is_clean(self) -> None:
        path = "rust/openttd-kernels/src/gui_api.rs"
        rows = "".join(f"pub use crate::m::{name};\n" for name in "abc")
        self.list_conflict(path, f"{rows}pub use crate::z::d;\n",
                           f"{rows}pub use crate::z::d;\npub use crate::z::e;\n",
                           f"pub use crate::a::{{x, y}};\n{rows}pub use crate::z::d;\n")  # fmt: skip
        head = self.git("rev-parse", "HEAD")
        added = "".join(f"pub use crate::a::{name};\n" for name in "xy")
        end = "".join(f"pub use crate::z::{name};\n" for name in "de")
        for resolved, classification in (
            (f"{added}{rows}{end}", base_update.BOTH_SIDES),
            (f"{added}{end}", base_update.NEEDS_REVIEW),
        ):
            self.git("reset", "-q", "--hard", head)
            self.merge(resolved={path: resolved})
            self.assertEqual(self.classify().classification, classification)

    def test_a_row_that_loses_its_attribute_needs_review(self) -> None:
        gate = '#[cfg(any(test, feature = "test-kit"))]\n'
        cases = {
            "rust/openttd-kernels/src/gui_api.rs": "pub use crate::m::{};\n",
            "rust/openttd-gui/src/lib.rs": "mod {};\n",
        }
        begin = self.git("rev-parse", "HEAD")
        for path, form in cases.items():
            a, b, c = (form.format(name) for name in "abc")
            for resolved, classification in (
                (f"{a}\n{gate}{c}{b}", base_update.NEEDS_REVIEW),
                (f"{a}\n{gate}{b}{gate}{c}", None),
            ):
                with self.subTest(path, resolved=resolved):
                    self.git("reset", "-q", "--hard", begin)
                    self.git("branch", "-f", "base", begin)
                    self.list_conflict(
                        path, f"{a}\n", f"{a}\n{gate}{b}", f"{a}\n{gate}{c}"
                    )
                    self.merge(resolved={path: resolved})
                    texts = [f"{a}\n{gate}{c}", f"{a}\n", f"{a}\n{gate}{b}", resolved]
                    self.assertEqual(
                        row_union.merges_items(path, texts), classification is None
                    )
                    if classification:
                        self.assertEqual(self.classify().classification, classification)

    def test_rows_on_both_sides_hide_no_import_moved_and_removed(self) -> None:
        path = "rust/openttd-kernels/src/gui_api.rs"
        a, b = (f"pub use crate::m::{name};\n" for name in "ab")
        gap = "".join(f"pub use crate::n::{name};\n" for name in "efg")
        moved = "pub use crate::z::b;\n"
        self.list_conflict(path, f"{a}{b}{gap}", f"{a}{gap}pub use crate::n::x;\n",
                           f"{a}{gap}pub use crate::n::w;\n{moved}")  # fmt: skip
        self.merge(
            resolved={
                path: f"{a}{gap}pub use crate::n::w;\n{moved}pub use crate::n::x;\n"
            }
        )
        merge = self.classify()
        self.assertEqual(merge.classification, base_update.NEEDS_REVIEW, merge)

    def test_the_rows_of_a_table_are_merged_too(self) -> None:
        path = "src/rust/window_openers.cpp"
        a, b, c, d = (f"\t.{n} = []() noexcept {{ {n.upper()}(); }},\n" for n in "abcd")
        other_b = b.replace("B()", "C()")
        added, both = (a, f"{a}{b}", f"{a}{c}"), base_update.BOTH_SIDES
        needs = base_update.NEEDS_REVIEW
        cases = {
            "the rows of both": (*added, f"{a}{b}{c}", both),
            "a row that each removed": (f"{a}{b}{c}{d}", f"{a}{c}{d}", f"{a}{b}{d}", f"{a}{d}", both),
            "a row left out": (*added, f"{a}{b}", needs),
            "a row changed": (*added, f"{a}{other_b}{c}", needs),
            "an edit before it": (*added, f"{d}{b}{c}", needs),
            "an edit after it": (*added, f"{a}{b}{c}{d}", needs),
            "one of two rows with a name": (a, f"{a}{b}", f"{a}{other_b}", f"{a}{b}", needs),
            "one of two rows with a name, ours": (a, f"{a}{b}", f"{a}{other_b}", f"{a}{other_b}", needs),
        }  # fmt: skip
        begin = self.git("rev-parse", "HEAD")
        for name, (start, base, main, resolved, classification) in cases.items():
            with self.subTest(name):
                self.git("reset", "-q", "--hard", begin)
                self.git("branch", "-f", "base", begin)
                self.list_conflict(path, start, base, main)
                self.merge(resolved={path: resolved})
                self.assertEqual(self.classify().classification, classification)

    def test_a_row_that_one_side_removed_goes(self) -> None:
        path = "rust/openttd-kernels/src/gui_api.rs"

        def listed(names: str) -> str:
            return f"pub use crate::m::{{\n    {', '.join(names)},\n}};\n"

        self.list_conflict(path, listed("abcdf"), listed("abcf"), listed("acdef"))
        head = self.git("rev-parse", "HEAD")
        for names, classification in (
            ("acef", base_update.BOTH_SIDES),
            ("abcef", base_update.NEEDS_REVIEW),
            ("acdef", base_update.NEEDS_REVIEW),
            ("ace", base_update.NEEDS_REVIEW),
        ):
            with self.subTest(names):
                self.git("reset", "-q", "--hard", head)
                self.merge(resolved={path: listed(names)})
                self.assertEqual(self.classify().classification, classification)

    def test_an_import_becomes_a_line_for_each_name(self) -> None:
        text = (
            "//! What it is.\n\nuse b::{\n    self, C as D,\n    e::{F, g::*},\n};\n"
            "use a::{self as z};\n#[doc(hidden)]\npub use c::{h, i};\n\n"
            "#[test]\nfn f() {\n    use x::{y, z};\n}\n"
        )
        rows = (
            "//! What it is.\n\nuse a as z;\nuse b;\nuse b::C as D;\nuse b::e::F;\n"
            "use b::e::g::*;\n#[doc(hidden)]\npub use c::h;\n#[doc(hidden)]\n"
            "pub use c::i;\n\n#[test]\nfn f() {\n    use x::{y, z};\n}\n"
        )
        self.assertEqual(row_union.one_name_a_line(text), rows)
        self.assertEqual(row_union.one_name_a_line(rows), rows)
        gate = "#[cfg(any(\n    test,\n    x,\n))]\n"
        self.assertEqual(
            row_union.one_name_a_line(
                f"{gate}#[y]\npub use c::{{h, i}};\nfn f() {{}}\n"
            ),
            f"{gate}#[y]\npub use c::h;\n{gate}#[y]\npub use c::i;\nfn f() {{}}\n",
        )
        item = f"{gate}fn f() {{\n    1;\n}}\n"
        self.assertEqual(row_union.one_name_a_line(item), item)
        with self.assertRaisesRegex(ValueError, "not understood"):
            row_union.one_name_a_line("use a::{\n    b, // why\n    c,\n};\n")

    def test_a_list_resolved_in_any_other_way_needs_review(self) -> None:
        # None is this branch's rows before the base's, which any file may keep.
        path = "rust/openttd-kernels/src/gui_api.rs"
        a, b, c, d = (f"pub use crate::m::{name};\n" for name in "abcd")
        other_b = "pub use crate::n::b;\n"
        added = (f"{a}", f"{a}{b}", f"{a}{c}")
        cases = {
            "a row left out": (*added, f"{a}{b}"),
            "a row twice": (*added, f"{a}{b}{c}{c}"),
            "a row of neither side": (*added, f"{a}{b}{c}{d}"),
            "a row changed": (*added, f"{a}{other_b}{c}"),
            "an edit before it": (*added, f"pub(crate) use crate::m::a;\n{b}{c}"),
            "an edit after it": (*added, f"{a}{b}{c}{d}\n"),
            "a name that both define": (a, f"{a}{b}", f"{a}{other_b}", f"{a}{b}{other_b}"),
            "one of two that define a name": (a, f"{a}{b}", f"{a}{other_b}", f"{a}{b}"),
            "a name twice on one side": (a, f"{a}{b}{other_b}", f"{a}{c}", f"{a}{c}{other_b}"),
            "a row that one side moved and the other removed": (f"{a}{b}", f"{a}{b.replace('m', 'l')}", f"{a}{c}", f"{a}{b.replace('m', 'l')}{c}"),
            "a row that one changed and the other removed": (f"{a}{b}", f"{a}pub(crate) {b[4:]}", f"{a}{c}", f"{a}pub(crate) {b[4:]}{c}"),
            "a row that both changed alike": (f"{a}{b}", f"{a}{other_b}", f"{a}{other_b}{d}", f"{a}{d}{other_b}"),
            "a row back that one side removed": (f"{a}{b}", a, f"{a}{b}{c}", f"{a}{c}{b}"),
            "a row that both changed": (f"{a}{b}", f"{a}{other_b}", f"{a}{c}", f"{a}{other_b}{c}"),
            "code": (a, f"{a}f();\n", f"{a}g();\n", f"{a}f();\ng();\n"),
            "a row under an attribute": (f"{a}#[x]\n", f"{a}#[x]\n{b}", f"{a}#[x]\n{c}", f"{a}#[x]\n{b}{c}"),
        }  # fmt: skip
        begin = self.git("rev-parse", "HEAD")
        for name, (start, base, main, resolved) in cases.items():
            with self.subTest(name):
                self.git("reset", "-q", "--hard", begin)
                self.git("branch", "-f", "base", begin)
                self.list_conflict(path, start, base, main)
                self.merge(resolved={path: resolved})
                merge = self.classify()
                self.assertEqual(merge.classification, base_update.NEEDS_REVIEW)

    def test_the_rows_of_both_sides_outside_the_lists_need_review(self) -> None:
        path = "rust/openttd-gui/src/other.rs"
        a, b, c = (f"use crate::m::{name};\n" for name in "abc")
        self.list_conflict(path, a, f"{a}{b}", f"{a}{c}")
        self.merge(resolved={path: f"{a}{b}{c}"})
        self.assertEqual(self.classify().classification, base_update.NEEDS_REVIEW)

    def test_phase6_shared_lists_pass_on_clean_row_merges_and_fail_on_edits(
        self,
    ) -> None:
        cases = {
            "kept-fixture-exports delete": (
                "tools/kept-fixture-exports.txt",
                "# h\na | x.cpp | #736\nb | x.cpp | #736\nc | x.cpp | #736\n",
                "# h\nb | x.cpp | #736\nc | x.cpp | #736\n",
                "# h\na | x.cpp | #736\nc | x.cpp | #736\n",
                "# h\nc | x.cpp | #736\n",
                base_update.BOTH_SIDES,
            ),
            "kept-fixture-exports both retag same row": (
                "tools/kept-fixture-exports.txt",
                "# h\na | x.cpp | #736\n",
                "# h\na | x.cpp | #1774\n",
                "# h\na | x.cpp | #1775\n",
                "# h\na | x.cpp | #1775\n",
                base_update.NEEDS_REVIEW,
            ),
            "memory-check swapped tail add": (
                "tools/simulation/memory-check.txt",
                "# h\ns1\n",
                "# h\ns1\ns2\n",
                "# h\ns1\ns3\n",
                "# h\ns1\ns2\ns3\n",
                base_update.BOTH_SIDES,
            ),
            "cmake add_files delete": (
                "src/table/CMakeLists.txt",
                "add_files(\n    a.h\n    b.h\n    c.h\n)\n",
                "add_files(\n    b.h\n    c.h\n)\n",
                "add_files(\n    a.h\n    c.h\n)\n",
                "add_files(\n    c.h\n)\n",
                base_update.BOTH_SIDES,
            ),
            "cmake logic edit needs review": (
                "src/CMakeLists.txt",
                "if(A)\n    set(X 1)\nendif()\n",
                "if(A)\n    set(X 2)\nendif()\n",
                "if(A)\n    set(X 3)\nendif()\n",
                "if(A)\n    set(X 2)\nendif()\n",
                base_update.NEEDS_REVIEW,
            ),
            "ffi header disjoint delete": (
                "src/rust/sample_ffi.h",
                'extern "C" {\nvoid fn_a();\nvoid fn_b();\nvoid fn_c();\n}\n',
                'extern "C" {\nvoid fn_b();\nvoid fn_c();\n}\n',
                'extern "C" {\nvoid fn_a();\nvoid fn_c();\n}\n',
                'extern "C" {\nvoid fn_c();\n}\n',
                base_update.BOTH_SIDES,
            ),
            "ffi header inline body needs review": (
                "src/rust/sample_ffi.h",
                "inline int f() { return 0; }\n",
                "inline int f() { return 1; }\n",
                "inline int f() { return 2; }\n",
                "inline int f() { return 1; }\n",
                base_update.NEEDS_REVIEW,
            ),
            "ffi header return inside inline body needs review": (
                "src/rust/sample_ffi.h",
                "inline int f(int x) {\n    return old_fn(x);\n}\n",
                "inline int f(int x) {\n    return new_a(x);\n}\n",
                "inline int f(int x) {\n    return new_b(x);\n}\n",
                "inline int f(int x) {\n    return new_a(x);\n    return new_b(x);\n}\n",
                base_update.NEEDS_REVIEW,
            ),
            "ffi header doc comment before inline body needs review": (
                "src/rust/sample_ffi.h",
                "/// doc\ninline bool f() { return true; }\nuint8_t f_abi();\n",
                "/// doc\ninline bool f() { return false; }\nuint8_t f_abi();\n",
                "/// doc\ninline bool f() { return true; }\nuint8_t g_abi();\n",
                "/// doc\ninline bool f() { return false; }\nuint8_t f_abi();\nuint8_t g_abi();\n",
                base_update.NEEDS_REVIEW,
            ),
            "ffi header multiline doc comment before conflict needs review": (
                "src/rust/sample_ffi.h",
                "/**\n * doc\n */\nvoid fn_a();\n",
                "/**\n * doc\n */\nvoid fn_b();\nvoid fn_a();\n",
                "/**\n * doc\n */\nvoid fn_c();\nvoid fn_a();\n",
                "/**\n * doc\n */\nvoid fn_b();\nvoid fn_c();\nvoid fn_a();\n",
                base_update.NEEDS_REVIEW,
            ),
            "gui.py Script fields swapped add": (
                "tools/simulation/gui.py",
                "class Script:\n    # a\n    a: bool = False\n",
                "class Script:\n    # a\n    a: bool = False\n    # b\n    b: bool = False\n",
                "class Script:\n    # a\n    a: bool = False\n    # c\n    c: bool = False\n",
                "class Script:\n    # a\n    a: bool = False\n    # b\n    b: bool = False\n    # c\n    c: bool = False\n",
                base_update.BOTH_SIDES,
            ),
            "gui.py Script multiline field default_factory": (
                "tools/simulation/gui.py",
                "class Script:\n    a: bool = False\n",
                "class Script:\n    a: bool = False\n    b: dict = field(\n        default_factory=dict\n    )\n",
                "class Script:\n    a: bool = False\n    c: bool = True\n",
                "class Script:\n    a: bool = False\n    b: dict = field(\n        default_factory=dict\n    )\n    c: bool = True\n",
                base_update.BOTH_SIDES,
            ),
            "gui.py function parameter conflict outside Script needs review": (
                "tools/simulation/gui.py",
                "def helper(\n    x: int,\n):\n    pass\n",
                "def helper(\n    x: int,\n    company: int, names: str | None = None\n):\n    pass\n",
                "def helper(\n    x: int,\n    flag: bool = False\n):\n    pass\n",
                "def helper(\n    x: int,\n    company: int, names: str | None = None\n    flag: bool = False\n):\n    pass\n",
                base_update.NEEDS_REVIEW,
            ),
            "gui.py local annotated variable outside Script needs review": (
                "tools/simulation/gui.py",
                "def helper():\n    x: bool = False\n",
                "def helper():\n    x: bool = False\n    y: bool = False\n",
                "def helper():\n    x: bool = False\n    z: bool = False\n",
                "def helper():\n    x: bool = False\n    y: bool = False\n    z: bool = False\n",
                base_update.NEEDS_REVIEW,
            ),
            "gui.py code needs review": (
                "tools/simulation/gui.py",
                "def run():\n    step_a()\n",
                "def run():\n    step_a()\n    step_b()\n",
                "def run():\n    step_a()\n    step_c()\n",
                "def run():\n    step_a()\n    step_b()\n    step_c()\n",
                base_update.NEEDS_REVIEW,
            ),
        }
        begin = self.git("rev-parse", "HEAD")
        for name, (path, start, base, main, resolved, expected) in cases.items():
            with self.subTest(name):
                self.git("reset", "-q", "--hard", begin)
                self.git("branch", "-f", "base", begin)
                self.list_conflict(path, start, base, main)
                self.merge(resolved={path: resolved})
                self.assertEqual(self.classify().classification, expected)

    def test_relative_diff_config_and_a_subdirectory_keep_root_paths(self) -> None:
        self.conflict("tools/x.py")
        self.merge(resolved={"tools/x.py": "a\nMERGED\nc\n"})
        self.git("config", "diff.relative", "true")
        code, out = self.cli(where="tools")
        self.assertEqual(code, base_update.EXIT_NEEDS_REVIEW, out)
        self.assertIn("in tools/x.py", out)

    def test_reordered_sides_and_merge_time_edits_need_review(self) -> None:
        self.conflict("tools/x.py")
        self.merge(resolved={"tools/x.py": "a\nBASE\nMINE\nc\n"})
        self.assertEqual(self.classify().classification, base_update.NEEDS_REVIEW)
        self.on("base", {"docs/x.md": "a\nb\nc\nd\n"}, "base docs")
        self.merge(resolved={"tools/old.py": "edited during the merge\n"})
        merge = self.classify()
        self.assertEqual(merge.classification, base_update.NEEDS_REVIEW)
        self.assertEqual(
            [(f.path, f.reason) for f in merge.findings],
            [("tools/old.py", "merge-time edit outside any conflict")],
        )

    def test_conflict_outside_guarded_paths_is_clean(self) -> None:
        self.conflict("docs/x.md")
        self.merge(resolved={"docs/x.md": "a\nREWRITTEN\nc\n"})
        merge = self.classify()
        self.assertEqual(merge.classification, base_update.CLEAN)
        self.assertEqual(
            [(f.path, f.guarded) for f in merge.findings], [("docs/x.md", False)]
        )

    def test_rename_follows_the_guarded_path(self) -> None:
        lines = [f"line {n}\n" for n in range(9)]
        self.on(
            "base", {"tools/old.py": "".join(lines[:4] + ["BASE\n"] + lines[5:])}, "b"
        )
        self.git("mv", "tools/old.py", "tools/new name.py")
        self.write({"tools/new name.py": "".join(lines[:4] + ["MINE\n"] + lines[5:])})
        self.commit("rename on the branch")
        kept = lines[:4] + ["MINE\n", "BASE\n"] + lines[5:]
        self.merge(resolved={"tools/new name.py": "".join(kept)})
        merge = self.classify()
        self.assertEqual(merge.classification, base_update.BOTH_SIDES)
        self.assertEqual([f.path for f in merge.findings], ["tools/new name.py"])
        self.git("reset", "-q", "--hard", "HEAD^")
        edited = lines[:4] + ["EDITED\n"] + lines[5:]
        self.merge(resolved={"tools/new name.py": "".join(edited)})
        self.assertEqual(self.classify().classification, base_update.NEEDS_REVIEW)

    def test_merge_of_another_branch_is_not_a_base_update(self) -> None:
        self.git("branch", "feature")
        self.on("feature", {"docs/x.md": "a\nfeature\nc\n"}, "feature")
        sha = self.merge("feature")
        self.git("update-ref", "refs/remotes/origin/rust-migration", "base")
        code, out = self.cli(sha)
        self.assertEqual(code, base_update.EXIT_NOT_BASE, out)
        self.assertIn("not a base update", out)
        self.assertIn("is not on origin/rust-migration", out)
        code, out = self.cli("--base", "feature", sha)
        self.assertEqual(code, 0, out)

    def test_one_parent_commit_is_not_a_base_update(self) -> None:
        self.on("main", {"tools/x.py": "one parent\n"}, "ordinary commit")
        self.git("update-ref", "refs/remotes/origin/rust-migration", "base")
        code, out = self.cli()
        self.assertEqual(code, base_update.EXIT_NOT_BASE, out)
        self.assertIn("it has 1 parent; a base update has two", out)
        self.assertIn("--since REVIEWED_SHA", out)

    def test_since_classifies_every_merge_after_the_reviewed_head(self) -> None:
        reviewed = self.git("rev-parse", "HEAD")
        self.on("base", {"docs/x.md": "a\nb\nc\nbase\n"}, "base docs")
        first = self.merge()
        self.conflict("tools/x.py")
        second = self.merge(resolved={"tools/x.py": "a\nMERGED\nc\n"})
        self.write({"tools/x.py": "a\nMERGED\nc\nlater\n"})
        self.commit("a later commit")
        code, out = self.cli("--since", reviewed)
        self.assertEqual(code, base_update.EXIT_NEEDS_REVIEW, out)
        self.assertIn(f"{first[:10]} parents", out)
        self.assertIn(
            f"Base updates since {reviewed[:10]}: {first[:10]} clean,"
            f" {second[:10]} needs review",
            out,
        )
        code, out = self.cli("--since", second)
        self.assertEqual(code, 0, out)
        self.assertIn("No merges since", out)
        code, out = self.cli("--since", second, "--json")
        self.assertEqual(code, 0, out)
        result = json.loads(out)
        self.assertEqual(
            (result["merges"], result["review_files"], result["exit_code"]),
            ([], [], 0),
        )
        self.assertIn("No merges since", result["status_line"])
        code, out = self.cli("--since", reviewed, second)
        self.assertEqual(code, 2, out)
        self.assertIn("not both", out)
        self.git("branch", "elsewhere", reviewed)
        self.on("elsewhere", {"docs/x.md": "elsewhere\n"}, "not on this branch")
        code, out = self.cli("--since", "elsewhere")
        self.assertEqual(code, 2, out)
        self.assertIn("pass the reviewed head of this branch", out)

    def test_merges_since_reads_the_head_it_is_given(self) -> None:
        reviewed = self.git("rev-parse", "HEAD")
        self.on("base", {"docs/x.md": "a\nb\nc\nbase\n"}, "base docs")
        merged = self.merge()
        self.git("checkout", "-q", "-b", "elsewhere", reviewed)
        self.assertEqual(base_update.merges_since(self.repo, reviewed), [])
        self.assertEqual(
            base_update.merges_since(self.repo, reviewed, "main"), [merged]
        )

    def test_unparseable_or_unsupported_remerge_output_needs_review(self) -> None:
        self.conflict("tools/x.py")
        self.merge(resolved={"tools/x.py": "a\nMINE\nBASE\nc\n"})
        broken = "diff --git a/tools/x.py b/tools/x.py\n@@ -1,3 +1,2 @@\n a\n"
        for output in (broken, "warning: something new\n"):
            with mock.patch.object(base_update, "remerge", return_value=output):
                merge = self.classify()
            self.assertEqual(merge.label, "needs review: could not classify")
        failed = subprocess.CompletedProcess([], 128, b"", b"unknown option")
        real = base_update.git_bytes

        def old_git(cwd: Path, *arguments: str) -> subprocess.CompletedProcess[bytes]:
            return failed if "--remerge-diff" in arguments else real(cwd, *arguments)

        with mock.patch.object(base_update, "git_bytes", side_effect=old_git):
            merge = self.classify()
        self.assertTrue(merge.unclassified)
        self.assertIn("unknown option", merge.detail)
        args = Namespace(
            merge="HEAD", since=None, base="origin/rust-migration", json=False
        )
        with (
            mock.patch.object(base_update, "git_bytes", side_effect=old_git),
            mock.patch("builtins.print") as printed,
        ):
            code = base_update.run(args, self.repo)
        self.assertEqual(code, base_update.EXIT_NEEDS_REVIEW)
        self.assertIn(
            "needs review: could not classify", printed.call_args_list[-1].args[0]
        )

    def test_parser_reads_quoted_paths_and_marker_triples(self) -> None:
        text = (
            'diff --git "a/tools/\\303\\244.py" "b/tools/\\303\\244.py"\n'
            "remerge CONFLICT (modify/delete): gone\n"
        )
        [diff] = base_update.parse(text)
        self.assertEqual(diff.paths, ["tools/\u00e4.py"])
        self.assertIsNotNone(base_update.reason(diff))
        lone = base_update.FileDiff(
            ["x"], ["CONFLICT (content): x"], ["======="], [], 1
        )
        self.assertFalse(base_update.markers_only(lone))


class FoundByTests(unittest.TestCase):
    """`retrospective.py found-by` reads a merged PR's own commit list (#1213)."""

    def commit(self, n: int, message: str, parents: int = 1) -> dict[str, Any]:
        return {
            "sha": f"{n}" * 40,
            "commit": {"message": message},
            "parents": [{"sha": "f" * 40}] * parents,
        }

    def test_a_merged_pr_counts_each_form_from_its_commit_list(self) -> None:
        commits = [
            self.commit(0, "Feature: Before review\n\nFound-by: review"),
            self.commit(1, "Feature: Reviewed head"),
            self.commit(2, "Fix: Marked\n\nFound-by: review\nCo-Authored-By: A <a@b>"),
            self.commit(
                3, "Fix: Unread\n\nFound-by: review\n\nCo-Authored-By: A <a@b>"
            ),
            self.commit(4, "Update: Merge rust-migration into branch", parents=2),
            self.commit(5, "Change: Unmarked\n\nBody."),
            self.commit(6, "Cleanup #1227: Accept a record"),
            self.commit(7, "Doc: Correct a count"),
        ]
        report = facts.ci.PostedReport(
            "1" * 40, "/root/r", "2026-12-01T00:00:00Z", None
        )
        submitted = {
            "html_url": "https://github.com/owner/repo/pull/1204#pullrequestreview-1",
            "state": "COMMENTED",
            "body": f"Reviewed commit: {'1' * 40}\n"
            "Agent: /root/r | Model: m | Reasoning effort: high\n"
            "Disposition: accepted, whole PR behaviour",
            "commit_id": "1" * 40,
            "submitted_at": "2026-12-01T00:00:00Z",
        }
        listings = {
            "issues/1204/comments?per_page=100": [],
            # Submitted through GitHub's review form, so no comment holds it.
            "pulls/1204/reviews?per_page=100": [submitted],
            "pulls/1204/commits?per_page=100": commits,
        }

        def listing(repository: str, path: str) -> list[Any]:
            return listings[path]

        output = io.StringIO()
        with (
            mock.patch.object(facts.ci, "listing", side_effect=listing),
            mock.patch.object(facts.ci, "api", side_effect=AssertionError("compare")),
            contextlib.redirect_stdout(output),
        ):
            self.assertEqual(facts.found_by("owner/repo", [1204]), 0)
        self.assertEqual(
            output.getvalue().splitlines(),
            [
                "#1204: first report 2026-12-01T00:00:00Z at 1111111111; 5 commits "
                "after it: 1 with the trailer, 1 outside the block, 1 with none, "
                "2 `Cleanup` or `Doc` with none",
                f"  outside the block (a fix Git does not read): {'3' * 10} Fix: Unread",
                f"  no Found-by: {'5' * 10} Change: Unmarked",
            ],
        )
        (line,) = facts.found_by_rows(1204, [report], commits * 32)
        self.assertIn("not checked: GitHub lists at most 250", line)
        (line,) = facts.found_by_rows(1204, [report], commits[2:])
        self.assertIn("not checked: the reported commit 1111111111", line)


if __name__ == "__main__":
    unittest.main()
