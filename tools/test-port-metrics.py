#!/usr/bin/env python3
"""Check original retirement against conversion and ownership history."""

import contextlib
import importlib.util
import io
import json
import random
import sqlite3
import tempfile
import threading
import time
import unittest
from pathlib import Path
from typing import Any
from unittest import mock

import code_lines

SPEC = importlib.util.spec_from_file_location(
    "port_metrics", Path(__file__).with_name("port-metrics.py")
)
assert SPEC and SPEC.loader
# Tests rebind BASELINE, which ModuleType does not declare.
METRICS: Any = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(METRICS)

ORIGINAL = "int a = 1;\nint b = 2;\n\nint c = 3;\n"
# A header long enough that Git pairs files sharing it at over 50% similarity.
LICENCE = "".join(f"/* Licence line {n} of the shared header. */\n" for n in range(12))


def counts(result: dict[str, int], *keys: str) -> tuple[int, ...]:
    return tuple(result[key] for key in keys)


class PortMetricsTests(unittest.TestCase):
    def setUp(self) -> None:
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        cache = tempfile.TemporaryDirectory()
        self.addCleanup(cache.cleanup)
        self.cache = Path(cache.name)
        for patch in (
            mock.patch.object(METRICS, "ROOT", self.root),
            mock.patch.object(METRICS, "BASELINE", None),
            mock.patch.object(METRICS, "cache_directory", return_value=self.cache),
        ):
            patch.start()
            self.addCleanup(patch.stop)
        METRICS.git("init", "-q")
        METRICS.git("config", "user.name", "Metric regression")
        METRICS.git("config", "user.email", "metrics@example.invalid")
        (self.root / "src").mkdir()
        self.write("src/town_cmd.cpp", ORIGINAL)
        self.write("src/town_gui.cpp", "int gui = 1;\n")
        METRICS.BASELINE = self.commit()

    def write(self, path: str, text: str) -> None:
        (self.root / path).write_text(text)

    def commit(self) -> str:
        METRICS.git("add", "-A")
        METRICS.git("commit", "-qm", "Change: Metric fixture")
        return METRICS.git("rev-parse", "HEAD").strip()

    def test_hunks_use_the_minimal_diff(self) -> None:
        # A seeded edit whose default diff is longer than its minimal one.
        r = random.Random(2)
        old = [f"l{r.randrange(40)}" for _ in range(3000)]
        new = [line for line in old if r.random() > 0.5]
        for _ in range(1500):
            new.insert(r.randrange(len(new) + 1), f"l{r.randrange(40)}")
        self.write("src/town_cmd.cpp", "\n".join(old) + "\n")
        base = self.commit()
        self.write("src/town_cmd.cpp", "\n".join(new) + "\n")
        head = self.commit()

        def changed(*options: str) -> int:
            diff = METRICS.git("diff", "-U0", *options, base, head)
            return sum(
                1
                for line in diff.splitlines()
                if line[:1] in "+-" and line[:3] not in ("+++", "---")
            )

        path = "src/town_cmd.cpp"
        counted = sum(b + d for _, b, _, d in METRICS.hunks(base, head, path, path))
        self.assertLess(changed("--diff-algorithm=minimal"), changed())
        self.assertEqual(counted, changed("--diff-algorithm=minimal"))

    def test_one_diff_gives_each_files_own_hunks(self) -> None:
        body = "".join(f"int v{n} = {n};\n" for n in range(40))
        self.write("src/town_cmd.cpp", body)
        self.write("src/moved.cpp", LICENCE + body)
        self.write("src/gone.cpp", ORIGINAL)
        (self.root / "src/data.bin").write_bytes(b"\0\1")
        base = self.commit()
        # Content that looks like a patch's own lines, a name Git quotes, a
        # rename with an edit, a file without its last line end and a binary one.
        self.write(
            "src/town_cmd.cpp", body.replace("int v3 = 3;\n", "") + "@@ -1 +1 @@"
        )
        self.write("src/\u00e9 b.cpp", "diff --git a/x b/x\n@@ -1,2 +3 @@\n--- a\n")
        (self.root / "src/moved.cpp").rename(self.root / "src/new.cpp")
        self.write("src/new.cpp", LICENCE + body + "int last = 1;\n")
        (self.root / "src/gone.cpp").unlink()
        (self.root / "src/data.bin").write_bytes(b"\0\2")
        head = self.commit()
        for renames in (True, False):
            changed = list(METRICS.changes(base, head, renames))
            found = METRICS.tree_hunks(base, head, renames)
            self.assertEqual(set(found), {(old, new) for _, old, new in changed})
            for _, old, new in changed:
                each = list(METRICS.hunks(base, head, old, new, renames))
                self.assertEqual(found[old, new], each, (old, new))
        self.assertIn("R", {status for status, _, _ in METRICS.changes(base, head)})

    def test_a_file_that_became_a_link_has_its_own_diff(self) -> None:
        base = self.commit_link("src/link.cpp", "int a;\nint b;\nint c;\n", None)
        head = self.commit_link("src/link.cpp", None, "town_cmd.cpp")
        self.assertEqual(METRICS.tree_hunks(base, head), {})
        path = "src/link.cpp"
        self.assertEqual(
            METRICS.file_hunks({}, base, head, (path, path)),
            list(METRICS.hunks(base, head, path, path)),
        )
        # Its diff deletes the file and then adds the link: no line survives.
        self.assertEqual(
            METRICS.surviving(METRICS.file_hunks({}, base, head, (path, path)), 3), {}
        )

    def commit_link(self, path: str, text: str | None, target: str | None) -> str:
        """A commit where path is a file with this text or a link to target."""
        (self.root / path).unlink(missing_ok=True)
        if text is not None:
            self.write(path, text)
        if target is not None:
            (self.root / path).symlink_to(target)
        return self.commit()

    def test_texts_read_ahead_equal_the_ones_read_alone(self) -> None:
        texts = {"a.cpp": "x\r\ny\rz\n", "b c.cpp": "", "d.cpp": "\u00e9"}
        for path, text in texts.items():
            (self.root / path).write_bytes(text.encode())
        (self.root / "e.cpp").write_bytes(b"int \xff;\n")
        head = self.commit()
        paths = [*texts, "e.cpp", "missing.cpp"]
        alone = [METRICS.show(head, path) for path in paths]
        METRICS.read_ahead("HEAD", paths)
        self.assertNotIn(("HEAD", "a.cpp"), METRICS._TEXTS)
        METRICS.read_ahead(head, paths)
        self.assertIn((head, "a.cpp"), METRICS._TEXTS)
        self.assertEqual([METRICS.show(head, path) for path in paths], alone)

    def test_surviving_lines_shift_by_the_hunks_before_them(self) -> None:
        # Two lines added after 2, 4 and 5 replaced by one, 9 removed.
        hunks = [(2, 0, 3, 2), (4, 2, 6, 1), (9, 1, 9, 0)]
        self.assertEqual(
            METRICS.surviving(hunks, 10), {1: 1, 2: 2, 3: 5, 6: 7, 7: 8, 8: 9, 10: 10}
        )
        self.assertEqual(METRICS.surviving([(0, 0, 1, 3)], 2), {1: 4, 2: 5})

    def test_an_old_commits_snapshot_is_newer_than_earlier_output(self) -> None:
        # The fixture's commit is dated 2001; a snapshot extracted from it must
        # still be newer than build output written before the extraction.
        self.write("src/rust.rs", "fn f() {}\n")
        METRICS.git("add", "-A")
        with mock.patch.dict(
            "os.environ", {"GIT_COMMITTER_DATE": "2001-01-01T00:00:00"}
        ):
            METRICS.git("commit", "-qm", "Change: Old")
        archive = METRICS.subprocess.check_output(
            ["git", "archive", "HEAD"], cwd=self.root
        )
        started = METRICS.time.time()
        destination = self.root / "snapshot"
        destination.mkdir()
        METRICS.extract(archive, destination)
        stamps = [p.stat().st_mtime for p in destination.rglob("*")]
        self.assertTrue(stamps)
        self.assertGreaterEqual(min(stamps), started - 1)

    def test_generated_declarations_count_as_glue_and_retire(self) -> None:
        rust = self.root / "rust/openttd-kernels/src"
        rust.mkdir(parents=True)
        (rust / "record.rs").write_text("// Fixture source.\n")
        (self.root / "tools").mkdir()
        self.write(
            "tools/generate-abi.py",
            "def shared_records(root): return []\n"
            "def generate(root):\n"
            "    return {'abi-record-probe.h': "
            "'#pragma once\\nstruct Probe {\\n    uint16_t id;\\n};\\n'}\n",
        )
        baseline = METRICS.BASELINE
        added = self.commit()
        keys = ("glue", "glue_removed", "net_glue")
        result = METRICS.metrics(baseline, added, whole_fork=True)
        self.assertEqual(counts(result, *keys), (3, 0, 3))
        self.assertEqual(result["areas"]["Boundary layer"]["glue"], 3)
        self.assertEqual(result["compiled_cpp"], 7)
        self.assertEqual(METRICS.generated_glue(added, all_lines=True), 4)
        self.assertEqual(counts(METRICS.metrics(added, added), *keys), (0, 0, 0))
        generator = self.root / "tools/generate-abi.py"
        generator.write_text(generator.read_text().replace("uint16_t id", "int16_t id"))
        replaced = self.commit()
        # Equal-sized declarations can still replace a field's type. Report
        # both sides of that change, rather than just the zero signed net.
        for all_lines in (False, True):
            result = METRICS.metrics(
                added, replaced, all_lines=all_lines, whole_fork=True
            )
            self.assertEqual(
                counts(result, *keys),
                (1, 1, 0),
            )
            self.assertEqual(
                result["areas"]["Boundary layer"]["glue"], 4 if all_lines else 3
            )
        (self.root / "tools/generate-abi.py").unlink()
        removed = self.commit()
        self.assertEqual(counts(METRICS.metrics(added, removed), *keys), (0, 3, -3))

    def test_evidence_inventory_uses_archived_inputs_and_keeps_area_series(
        self,
    ) -> None:
        for name in ("rust/openttd-kernels/src", "src/rust", "tools/migration"):
            (self.root / name).mkdir(parents=True, exist_ok=True)
        self.write("rust/openttd-kernels/src/record.rs", "// record input\n")
        self.write("src/rust/service.hpp", "int first;\n")
        self.write("tools/migration/shared.cpp", "void openttd_rust_probe();\n")
        self.write("tools/migration/crypto-vectors.cpp", "int oracle_only;\n")
        self.write("tools/migration/unknown.inc", "int unknown_dependency;\n")
        self.write(
            "tools/generate-abi.py",
            "def generate(root):\n"
            "    service = (root / 'src/rust/service.hpp').read_text()\n"
            "    return {'abi-record-probe.h': 'struct Probe {};\\n',\n"
            "            'abi-visit-Probe.hpp': service,\n"
            "            'abi-layout-probe.inc': 'Layout(Probe);\\n'}\n",
        )
        first = self.commit()
        self.write("src/rust/service.hpp", "int second;\nint third;\n")
        second = self.commit()
        # Dirty working inputs must never affect either archived endpoint.
        self.write("src/rust/service.hpp", "broken working input\n" * 10)
        before = METRICS.metrics(METRICS.BASELINE, first, whole_fork=True)
        after = METRICS.metrics(METRICS.BASELINE, second, whole_fork=True)
        evidence = before["evidence_cpp"]
        self.assertEqual(evidence["tracked"], 3)
        self.assertEqual(evidence["generated"], 2)
        self.assertEqual(evidence["candidate_shared"], 3)
        # Version 5 (#1221): the retired generator's name earns no exclusion.
        self.assertNotIn("reference_only", evidence)
        self.assertEqual(evidence["unresolved"], 2)
        self.assertEqual(after["evidence_cpp"]["generated"], 3)
        self.assertEqual(before["original_total"], 4)
        self.assertEqual(before["compiled_cpp"], 6)  # Four original + header + record.
        self.assertEqual(sum(r["compiled"] for r in before["areas"].values()), 6)
        self.assertEqual(before["fork_cpp"], 11)
        self.assertEqual(before["candidate_cpp_upper_bound"], 11)
        self.assertEqual(len({r["path"] for r in evidence["files"]}), 5)
        self.assertFalse(any("abi-record" in r["path"] for r in evidence["files"]))

    def test_generated_service_tables_count_as_records_and_not_outside_cpp(
        self,
    ) -> None:
        for name in ("rust/openttd-kernels/src", "src/rust", "tools"):
            (self.root / name).mkdir(parents=True, exist_ok=True)
        self.write("rust/openttd-kernels/src/table.rs", "// table input\n")
        self.write(
            "tools/generate-abi.py",
            "def generate(root):\n"
            "    return {\n"
            "        'abi-record-probe.h': 'struct Probe { uint8_t a; };\\n',\n"
            "        'abi-table-signs.h': 'struct OpenTTDSignServices {\\n"
            "            bool (*can_allocate)() noexcept;\\n};\\n',\n"
            "        'abi-visit-OpenTTDSignServices.hpp': 'void v() {}\\n',\n"
            "    }\n",
        )
        head = self.commit()
        records = METRICS.generated_records(head)
        self.assertEqual(set(records), {"abi-record-probe.h", "abi-table-signs.h"})
        measured = METRICS.metrics(METRICS.BASELINE, head, whole_fork=True)
        evidence = measured["evidence_cpp"]
        self.assertEqual(evidence["generated"], 1)
        self.assertFalse(any("abi-table-" in r["path"] for r in evidence["files"]))
        self.assertFalse(any("abi-record-" in r["path"] for r in evidence["files"]))
        # Four original + 1 record line + 3 service table lines.
        self.assertEqual(measured["areas"]["Boundary layer"]["glue"], 4)
        self.assertEqual(measured["compiled_cpp"], 8)

    def test_original_restoration_and_fork_glue_transitions(self) -> None:
        baseline = METRICS.BASELINE
        original, glue = self.root / "src/town_gui.cpp", self.root / "src/rust_glue.cpp"
        original.unlink()
        glue.write_text("int glue = 2;\n")
        deleted = self.commit()
        keys = ("retired", "glue", "glue_removed", "net_glue")
        self.assertEqual(
            counts(METRICS.metrics(baseline, deleted, all_lines=True), *keys),
            (1, 1, 0, 1),
        )
        original.write_text("int gui = 1;\n")
        restored = self.commit()
        self.assertEqual(
            counts(METRICS.metrics(deleted, restored, all_lines=True), *keys),
            (-1, 0, 0, 0),
        )
        renamed = self.root / "src/renamed_glue.inc"
        glue.rename(renamed)
        moved = self.commit()
        result = METRICS.metrics(restored, moved, all_lines=True)
        self.assertEqual(counts(result, "glue", "glue_removed"), (0, 0))
        renamed.write_text("#ifndef WITH_RUST\nint glue = 2;\n#endif\n")
        portable = self.commit()
        keys = ("glue", "glue_removed", "net_glue")
        self.assertEqual(
            counts(METRICS.metrics(moved, portable, all_lines=True), *keys), (2, 1, 1)
        )
        self.assertEqual(
            counts(METRICS.metrics(portable, moved, all_lines=True), *keys), (1, 2, -1)
        )
        renamed.unlink()
        removed = self.commit()
        self.assertEqual(
            counts(METRICS.metrics(portable, removed, all_lines=True), *keys),
            (0, 2, -2),
        )

    def test_an_original_paired_with_a_rust_file_still_retires(self) -> None:
        # Git pairs the deleted original with the added Rust file through the
        # shared header; against the pin no rename is paired, so it retires.
        self.write("src/ship_regions.h", LICENCE + "int ship = 1;\nint dock = 2;\n")
        baseline = METRICS.BASELINE = self.commit()
        (self.root / "src/ship_regions.h").unlink()
        rust = self.root / "rust/openttd-kernels/src"
        rust.mkdir(parents=True)
        (rust / "console.rs").write_text(LICENCE + "fn console() {}\n")
        head = self.commit()
        self.assertIn("R", {status for status, *_ in METRICS.changes(baseline, head)})
        self.assertEqual(METRICS.metrics(baseline, head)["retired"], 2)

    def test_fork_tests_keep_their_count_when_a_pairing_moves(self) -> None:
        # At the first commit Git pairs the deleted original with the fork
        # test, sharing two of its lines; at the second an added copy takes
        # the pairing. Against the pin the test counts 4 at both.
        original = "int rail = 1;\nint road = 2;\nint tram = 3;\nint ship = 4;\n"
        self.write("src/railtypelist.cpp", LICENCE + original)
        METRICS.BASELINE = self.commit()
        (self.root / "src/railtypelist.cpp").unlink()
        (self.root / "src/tests").mkdir()
        self.write(
            "src/tests/water.cpp",
            LICENCE + "int rail = 1;\nint road = 2;\nint w = 5;\nint x = 6;\n",
        )
        paired = self.commit()
        (self.root / "docs").mkdir()
        self.write("docs/railtypelist.txt", LICENCE + original)
        moved = self.commit()
        renamed = {
            rev: {
                old: new
                for status, old, new in METRICS.changes(METRICS.BASELINE, rev)
                if status == "R"
            }
            for rev in (paired, moved)
        }
        self.assertEqual(
            [renamed[paired], renamed[moved]],
            [
                {"src/railtypelist.cpp": "src/tests/water.cpp"},
                {"src/railtypelist.cpp": "docs/railtypelist.txt"},
            ],
        )
        for rev in (paired, moved):
            self.assertEqual(
                METRICS.growth_inventory(rev)["tests_cpp"], {"src/tests/water.cpp": 4}
            )

    def test_a_rust_file_renamed_in_a_pr_adds_no_lines(self) -> None:
        rust = self.root / "rust/openttd-kernels/src"
        rust.mkdir(parents=True)
        (rust / "old.rs").write_text(LICENCE + "fn kept() {}\n")
        base = self.commit()
        (rust / "old.rs").rename(rust / "new.rs")
        head = self.commit()
        self.assertEqual(METRICS.metrics(base, head)["rust"], 0)

    def test_conversion_counts_original_and_removed_glue(self) -> None:
        # A first port wraps two original lines; a second replaces its glue,
        # moves `#endif` and retires the remaining original blank and line.
        self.write(
            "src/town_cmd.cpp",
            "#ifdef WITH_RUST\nrust_a();\n\n#else\n"
            "int a = 1;\nint b = 2;\n#endif\n\nint c = 3;\n",
        )
        (self.root / "src/town_gui.cpp").unlink()  # Retired, but not simulation.
        first = self.commit()
        self.write(
            "src/town_cmd.cpp",
            "#if defined(WITH_RUST)\nrust_all();\n\n#else\n"
            "int a = 1;\nint b = 2;\n\nint c = 3;\n#endif\n",
        )
        second = self.commit()
        keys = ("retired", "glue", "glue_removed", "net_glue")
        self.assertEqual(
            counts(METRICS.metrics(METRICS.BASELINE, first, all_lines=True), *keys),
            (3, 5, 0, 5),
        )
        self.assertEqual(
            counts(METRICS.metrics(first, second, all_lines=True), *keys), (2, 3, 3, 0)
        )

        # Ownership metrics equal the whole-fork delta and reverse exactly.
        before = METRICS.source_metrics(METRICS.BASELINE, first, all_lines=True)
        after = METRICS.source_metrics(METRICS.BASELINE, second, all_lines=True)
        result = METRICS.metrics(first, second, all_lines=True)
        self.assertEqual(result["retired"], after["retired"] - before["retired"])
        reversed_result = METRICS.metrics(second, first, all_lines=True)
        self.assertEqual(reversed_result["retired"], -result["retired"])
        self.assertEqual(reversed_result["net_glue"], -result["net_glue"])

        # The whole-fork share counts only simulation sources, as a percentage.
        output = io.StringIO()
        argv = ["port-metrics.py", "--whole-fork", "--head", first, "--json"]
        with mock.patch("sys.argv", argv), contextlib.redirect_stdout(output):
            METRICS.main()
        whole = json.loads(output.getvalue())
        self.assertEqual(whole["base"], METRICS.BASELINE)
        self.assertEqual(
            counts(whole, "retired", "simulation_retired", "simulation_total"),
            (3, 2, 3),
        )
        self.assertAlmostEqual(whole["simulation_percent"], 200 / 3)
        self.assertEqual(whole["all_lines"]["simulation_percent"], 50)
        self.assertEqual(whole["original_total"], 4)
        self.assertEqual(whole["whole_fork_percent"], 75)

    def test_code_comments_guards_and_area_totals(self) -> None:
        self.assertEqual(
            METRICS.code_lines(
                "// comment\n\n#if defined(WITH_RUST)\n/* start\n end */ int x; // tail\n"
                'const char *s = R"(// not comment)";\n#endif\n',
                "src/test.cpp",
            ),
            {5, 6},
        )
        self.write(
            "src/town_cmd.cpp",
            "#ifdef WITH_RUST\n// glue\nrust_call();\n#else\n" + ORIGINAL + "#endif\n",
        )
        (self.root / "rust").mkdir()
        self.write("rust/lib.rs", "// comment\n\npub fn call() {}\n")
        (self.root / "tools").mkdir()
        self.write("tools/check.py", '# comment\n"""docstring"""\nx = 1\n')
        head = self.commit()
        result = METRICS.metrics(METRICS.BASELINE, head, whole_fork=True)
        self.assertEqual(
            counts(result, "rust", "tooling", "glue", "retired", "net_glue"),
            (1, 1, 1, 3, 1),
        )
        self.assertEqual(result["original_total"], 4)
        self.assertEqual(result["compiled_cpp"], 2)
        self.assertEqual(result["compiled_percent"], 50)
        self.assertEqual(
            result["totals"],
            dict(original=4, retired=3, remaining=1, glue=1, compiled=2),
        )
        self.assertEqual(sum(row["original"] for row in result["areas"].values()), 4)
        self.assertEqual(sum(row["compiled"] for row in result["areas"].values()), 2)
        for path, expected in {
            "src/command.cpp": "Simulation logic",
            "src/map.cpp": "Simulation storage",
            "src/town.h": "Simulation storage",
            "src/rust/ffi.h": "Boundary layer",
            "src/newgrf_act0.cpp": "NewGRF",
            "src/saveload/foo.cpp": "Save/load",
            "src/script/api/foo.cpp": "Script API",
            "src/network/foo.cpp": "Network",
            "src/core/pool_type.hpp": "Support",
            "src/gfx.cpp": "Graphics and viewport",
            "src/town_gui.cpp": "GUI",
            "src/os/unix/unix.cpp": "Platform",
            "src/table/foo.h": "Data tables",
            "src/3rdparty/foo.cpp": "Vendored",
            "src/tests/foo.cpp": "Upstream tests",
        }.items():
            self.assertEqual(METRICS.area(path), expected, path)

    def test_whole_fork_total_is_independent_of_branch_delta(self) -> None:
        self.write(
            "src/town_cmd.cpp",
            "#ifdef WITH_RUST\nrust_call();\n#else\n" + ORIGINAL + "#endif\n",
        )
        head = self.commit()
        code = METRICS.metrics(head, head, whole_fork=True)
        physical = METRICS.metrics(head, head, whole_fork=True, all_lines=True)
        self.assertEqual(code["retired"], 0)
        self.assertEqual(physical["retired"], 0)
        # These totals follow directly from the four-line original fixture:
        # its three statements retire; its blank line only counts physically.
        self.assertEqual(code["whole_fork_retired"], 3)
        self.assertEqual(physical["whole_fork_retired"], 4)
        output = io.StringIO()
        with (
            mock.patch("sys.argv", ["port-metrics.py", "--whole-fork"]),
            mock.patch.object(METRICS, "metrics", side_effect=[code, physical]),
            contextlib.redirect_stdout(output),
        ):
            METRICS.main()
        self.assertIn("Code: whole-fork retired 3 / 4 (75.00%)", output.getvalue())
        self.assertIn("All lines: whole-fork retired 4 / 5 (80.00%)", output.getvalue())

    def test_functions_attribute_remaining_lines(self) -> None:
        body = (
            "Foo::Foo() : a{1} {}\n"
            "/** Ported. */\nint Ported(int x)\n{\n\tint y = x;\n\treturn y;\n}\n\n"
            "int Facade(int x)\n{\n\treturn x * 2;\n}\n\n"
            "namespace {\nint Untouched()\n{\n\treturn '}';\n}\n}\n"
            "static const int _table[] = { 1, 2 };\n"
            "Bar::Bar() :\n\ta{1}\n{\n\tRemoved();\n}\n\n"
            "int InlineClose()\n{\n\tRemoved();\n\treturn []() { return 1; }(); }\n\n"
            "int InlineOpen() { Kept();\n\tRemoved();\n}\n"
        )
        self.write("src/town_cmd.cpp", body)
        METRICS.BASELINE = self.commit()
        self.write(
            "src/town_cmd.cpp",
            body.replace("\tint y = x;\n", "#ifndef WITH_RUST\n\tint y = x;\n#endif\n")
            .replace("x * 2", "RustFacade(x)")
            .replace("Removed();", "RustBody();"),
        )
        head = self.commit()
        output = io.StringIO()
        argv = ["port-metrics.py", "--functions", "Simulation logic", "--json"]
        with (
            mock.patch("sys.argv", [*argv, "--head", head]),
            contextlib.redirect_stdout(output),
        ):
            METRICS.main()
        result = json.loads(output.getvalue())
        self.assertEqual(
            [
                (r["function"], r["line"], r["remaining"], r["facade"])
                for r in result["functions"]
            ],
            [
                ("Foo::Foo", 1, 1, False),
                ("Ported", 3, 4, False),
                ("Facade", 9, 3, True),
                ("Untouched", 15, 4, False),
                ("Bar::Bar", 21, 4, False),
                ("InlineClose", 27, 3, False),
                ("InlineOpen", 32, 2, False),
                ("(file scope)", 14, 3, False),
            ],
        )
        self.assertEqual(
            sum(row["remaining"] for row in result["functions"]),
            result["areas"]["Simulation logic"]["remaining"],
        )

    def run_main(self, *arguments: str) -> tuple[str, str]:
        output, errors = io.StringIO(), io.StringIO()
        with (
            mock.patch("sys.argv", ["port-metrics.py", *arguments]),
            contextlib.redirect_stdout(output),
            contextlib.redirect_stderr(errors),
        ):
            METRICS.main()
        return output.getvalue(), errors.getvalue()

    def test_a_result_is_cached_by_revision_and_inputs(self) -> None:
        """#1213: a second call at the same revisions computes nothing."""
        self.write(
            "src/town_cmd.cpp",
            "#ifdef WITH_RUST\nrust();\n#else\n" + ORIGINAL + "#endif\n",
        )
        head = self.commit()
        tools = self.root / "tools-under-test"
        tools.mkdir()
        (tools / "tool.py").write_text("one = 1\n")
        calls: list[object] = []
        original = METRICS.metrics

        def counted(*args: object, **kwargs: object) -> object:
            calls.append(args)
            return original(*args, **kwargs)

        with (
            mock.patch.object(METRICS, "metrics", side_effect=counted),
            mock.patch.object(
                METRICS, "tool_sources", side_effect=lambda: sorted(tools.glob("*.py"))
            ),
        ):
            for flags in (("--whole-fork",), ("--whole-fork", "--json")):
                with self.subTest(flags=flags):
                    first, _ = self.run_main(*flags, "--head", head)
                    computed = len(calls)
                    second, notice = self.run_main(*flags, "--head", head)
                    self.assertEqual(second, first)
                    self.assertEqual(len(calls), computed)
                    self.assertIn("result from the cache", notice)

            def misses(*arguments: str) -> bool:
                before = len(calls)
                self.run_main(*arguments)
                return len(calls) > before

            (tools / "tool.py").write_text("one = 2\n")
            self.assertTrue(misses("--whole-fork", "--head", head))
            self.assertTrue(misses("--whole-fork", "--head", f"{head}~1"))
            self.assertTrue(misses("--functions", "Simulation logic", "--head", head))
            self.assertFalse(misses("--functions", "Simulation logic", "--head", head))
            self.assertTrue(misses("--functions", "Support", "--head", head))
            path = "src/town_cmd.cpp"
            plain = list(METRICS.hunks(METRICS.BASELINE, head, path, path))
            self.assertTrue(plain)
            attributes = self.root / ".git/info/attributes"
            attributes.write_text("*.cpp -diff\n")
            self.assertNotEqual(
                list(METRICS.hunks(METRICS.BASELINE, head, path, path)), plain
            )
            self.assertTrue(misses("--whole-fork", "--head", head))
            attributes.unlink()
        with mock.patch.dict("os.environ", {"GIT_DIFF_OPTS": "--unified=3"}):
            self.assertEqual(
                list(METRICS.hunks(METRICS.BASELINE, head, path, path)), plain
            )
        for folder in ("", "src/"):
            with self.subTest(gitattributes=folder):
                stray = self.root / folder / ".gitattributes"
                stray.write_text("*.cpp -diff\n")
                self.assertEqual(
                    list(METRICS.hunks(METRICS.BASELINE, head, path, path)), plain
                )
                stray.unlink()

    def test_an_incomplete_result_is_computed_again(self) -> None:
        """Review finding 10: a stored object lacking a printed field misses,
        also inside the all-line side."""
        self.write("src/town_gui.cpp", "int gui = 2;\n")
        head = self.commit()
        first, _ = self.run_main("--whole-fork", "--head", head)
        (stored,) = self.cache.glob("*.json")
        whole = json.loads(stored.read_text())
        nested = json.loads(stored.read_text())
        del nested["all_lines"]["whole_fork_percent"]
        broken = [{}, {"all_lines": {}}, nested]
        # #1221: each sub-key main reads, on both sides, misses when it is gone.
        area = METRICS.AREAS[0]
        for path in (
            ("areas", area),
            ("areas", area, "compiled"),
            ("totals", "remaining"),
            ("evidence_cpp", "unresolved"),
            ("embedded_cpp", "strings"),
            ("embedded_cpp", "candidate_shared"),
            ("boundary", "callback_slots"),
            ("rust_code",),
        ):
            for side in ((), ("all_lines",)):
                truncated = json.loads(json.dumps(whole))
                parent = truncated
                for key in (*side, *path[:-1]):
                    parent = parent[key]
                del parent[path[-1]]
                broken.append(truncated)
        # A fractional count is no count (review of #1229, finding 5).
        for path in (
            ("embedded_cpp", "strings"),
            ("embedded_cpp", "extraction_sites"),
            ("totals", "compiled"),
        ):
            fractional = json.loads(json.dumps(whole))
            target = fractional[path[0]]
            if path[0] == "totals":
                target[path[1]] = 1.5
            else:
                target[path[1]] = {"tools/x.py": 1.75}
            broken.append(fractional)
        for incomplete in map(json.dumps, broken):
            with self.subTest(incomplete=incomplete[:80]):
                stored.write_text(incomplete)
                again, notice = self.run_main("--whole-fork", "--head", head)
                self.assertEqual(again, first)
                self.assertNotIn("from the cache", notice)
        self.assertIn(
            "from the cache", self.run_main("--whole-fork", "--head", head)[1]
        )

    def test_a_truncated_function_row_is_computed_again(self) -> None:
        """#1221: function rows sit on the code-line side; a whole one is a hit."""
        self.write("src/town_gui.cpp", "int gui = 2;\n")
        head = self.commit()
        first, _ = self.run_main("--functions", "--head", head)
        (stored,) = self.cache.glob("*.json")
        whole = json.loads(stored.read_text())
        self.assertTrue(whole["functions"])
        self.assertNotIn("functions", whole["all_lines"])
        self.assertIn("from the cache", self.run_main("--functions", "--head", head)[1])
        for key in METRICS.FUNCTION_FIELDS:
            truncated = json.loads(json.dumps(whole))
            del truncated["functions"][0][key]
            with self.subTest(key=key):
                stored.write_text(json.dumps(truncated))
                again, notice = self.run_main("--functions", "--head", head)
                self.assertEqual(again, first)
                self.assertNotIn("from the cache", notice)
        # The same whole result serves a run without --functions.
        stored.write_text(json.dumps(whole))
        with mock.patch.object(METRICS, "cache_key", return_value=stored.stem):
            self.assertIn(
                "from the cache", self.run_main("--whole-fork", "--head", head)[1]
            )

    def test_a_big_file_threshold_does_not_change_the_hunks(self) -> None:
        """Review finding 9: the setting no key holds reaches no count."""
        base = METRICS.BASELINE
        self.write("src/town_cmd.cpp", ORIGINAL.replace("int b = 2;", "int b = 3;"))
        head = self.commit()
        path = "src/town_cmd.cpp"
        plain = list(METRICS.hunks(base, head, path, path))
        self.assertEqual(plain, [(2, 1, 2, 1)])
        METRICS.git("config", "core.bigFileThreshold", "1")
        self.assertEqual(list(METRICS.hunks(base, head, path, path)), plain)

    def test_calls_together_compute_once_and_a_bad_file_is_replaced(self) -> None:
        computed: list[int] = []
        started = threading.Event()

        def compute() -> dict[str, Any]:
            started.set()
            computed.append(1)
            time.sleep(0.3)
            return {"value": 1}

        results: list[dict[str, Any]] = []
        threads = [
            threading.Thread(
                target=lambda: results.append(METRICS.cached("k", compute))
            )
            for _ in range(2)
        ]
        with contextlib.redirect_stderr(io.StringIO()):
            for thread in threads:
                thread.start()
            for thread in threads:
                thread.join()
            self.assertEqual(computed, [1])
            self.assertEqual(results, [{"value": 1}, {"value": 1}])
            for bad in ("{not json", "[1, 2]"):
                with self.subTest(bad=bad):
                    (self.cache / "k.json").write_text(bad)
                    self.assertEqual(METRICS.cached("k", compute), {"value": 1})
                    self.assertEqual(
                        json.loads((self.cache / "k.json").read_text()), {"value": 1}
                    )
            self.assertEqual(len(computed), 3)

    def test_function_spans_separate_arguments_and_data(self) -> None:
        for text, expected in (
            (
                "int Callback(std::span<int> regs = {})\n{\n\treturn 1;\n}\n",
                [("Callback", 1, 2, 4)],
            ),
            (
                "struct Owner {\npublic:\nOwner() : a{1} {}\n"
                "protected:\nvoid Protected() {}\nprivate:\nvoid Private() {}\n};\n",
                [("Owner", 3, 3, 3), ("Protected", 5, 5, 5), ("Private", 7, 7, 7)],
            ),
            (
                "const Descriptor desc{\n\t[]() { Kept(); },\n};\n",
                [],
            ),
            (
                'namespace n {\nextern "C" {\nint Function() {}\n}\n}\n',
                [("Function", 3, 3, 3)],
            ),
            (
                "DEF_CMD_TRAIT(CMD_FIRST, First, {})\n"
                "DEF_CMD_TRAIT(CMD_SECOND, Second, {})\n\nvoid Function() {}\n",
                [("Function", 4, 4, 4)],
            ),
        ):
            with self.subTest(text=text):
                self.assertEqual(METRICS.spans(text, "src/town_cmd.cpp"), expected)

    def test_boundary_counts_private_callbacks_and_exports(self) -> None:
        (self.root / "rust").mkdir()
        self.write(
            "rust/lib.rs",
            "\n".join(
                (
                    "#[unsafe(no_mangle)]",
                    "#[allow(unsafe_code)]",
                    'pub(crate) unsafe extern "C" fn openttd_rust_call() {}',
                    "#[no_mangle]",
                    'extern "C" fn openttd_rust_old() {}',
                    "struct Services {",
                    '    pub call: extern "C" fn(),',
                    '    private: Option<unsafe extern "C" fn()>,',
                    "}",
                    'fn helper(callback: extern "C" fn()) {}',
                    'const EXAMPLE: &str = r#"#[no_mangle] pub extern "C" fn openttd_rust_fake() {}"#;',
                )
            ),
        )
        head = self.commit()
        self.assertEqual(METRICS.boundary(head), {"exports": 2, "callback_slots": 2})

    def test_embedded_cpp_counts_strings_recipes_and_extraction_sites(self) -> None:
        (self.root / "tools/simulation").mkdir(parents=True)
        (self.root / "tools/oracle-recipes").mkdir()
        self.write(
            "tools/simulation/stations.py",
            'COMMAND_SOURCE = r"""\nint a = 1;\n// note\nint b = 2;\n"""\n'
            'OTHER = "int c = 3;\\n"\n'
            "x = probe.body(text, 'void F(') + probe.body(text, 'void G(')\n",
        )
        self.write("tools/test-stations.py", 'EXAMPLE_SOURCE = "int d = 4;\\n"\n')
        self.write(
            "tools/oracle-recipes/case.patch",
            "--- a/capture.in\n+++ b/capture.in\n@@ -1 +1,2 @@\n int e;\n+int f = 5;\n",
        )
        head = self.commit()
        self.assertEqual(
            METRICS.embedded_cpp(head),
            {
                "strings": {"tools/simulation/stations.py:COMMAND_SOURCE": 2},
                "recipes": {"tools/oracle-recipes/case.patch": 1},
                "extraction_sites": {"tools/simulation/stations.py": 2},
                "candidate_shared": 2,
                "reference_only": 1,
            },
        )
        self.assertEqual(
            METRICS.embedded_cpp(head, all_lines=True)["strings"],
            {"tools/simulation/stations.py:COMMAND_SOURCE": 4},
        )

    def test_candidate_strings_raise_the_bound_and_rust_splits_by_kind(self) -> None:
        """#1221: a `*_SOURCE` string joins the upper bound and fork_cpp stays; a
        recipe joins neither; `rust` counts .rs, .txt and .toml apart."""
        crate = self.root / "rust/openttd-kernels"
        (crate / "src").mkdir(parents=True)
        (self.root / "tools/oracle-recipes").mkdir(parents=True)
        (crate / "src/lib.rs").write_text("fn one() {}\nfn two() {}\n")
        (crate / "src/oracle.txt").write_text("int a = 1;\n")
        (crate / "Cargo.toml").write_text('[package]\nname = "k"\nversion = "1"\n')
        without = self.commit()
        (self.root / "tools/stations.py").write_text(
            'COMMAND_SOURCE = """\nint a = 1;\nint b = 2;\n"""\n'
        )
        self.write(
            "tools/oracle-recipes/case.patch",
            "--- a/c\n+++ b/c\n@@ -1 +1,2 @@\n int e;\n+int f = 5;\n",
        )
        head = self.commit()
        before = METRICS.metrics(METRICS.BASELINE, without, whole_fork=True)
        after = METRICS.metrics(METRICS.BASELINE, head, whole_fork=True)
        self.assertEqual(after["fork_cpp"], before["fork_cpp"])
        self.assertEqual(
            after["candidate_cpp_upper_bound"],
            before["candidate_cpp_upper_bound"] + 2,
        )
        self.assertEqual(after["embedded_cpp"]["reference_only"], 1)
        self.assertEqual((after["rust_code"], after["rust_text"]), (2, 1))
        self.assertEqual(after["rust"] - after["rust_code"] - after["rust_text"], 3)
        lines = METRICS.metrics(METRICS.BASELINE, head, all_lines=True)
        self.assertEqual((lines["rust_code"], lines["rust_text"]), (2, 1))
        printed, _ = self.run_main("--whole-fork", "--head", head)
        self.assertIn("(.rs 2, .txt 1)", printed)
        self.assertIn("rust_code: 2 | rust_text: 1", printed)
        self.assertIn(
            "candidate-compiled Python strings 2 (in the upper bound)", printed
        )
        self.assertIn("reference-only oracle recipes 1", printed)

    def test_simulation_inventory(self) -> None:
        for path in (
            "src/town_cmd.cpp",
            *(
                f"src/{name}.cpp"
                for name in "command cheat goal story league signs misc_cmd vehiclelist elrail autoslope".split()
            ),
            "src/map_func.h",
            "src/openttd.cpp",
            "src/pathfinder/yapf/yapf.hpp",
            *(
                f"src/timer/timer_game_{clock}.{ext}"
                for clock in ("calendar", "economy", "common")
                for ext in ("cpp", "h")
            ),
        ):
            self.assertTrue(METRICS.simulation_source(path), path)
        for path in (
            "src/town_gui.cpp",
            "src/linkgraph/linkgraph_gui.cpp",
            "src/linkgraph/linkgraph_gui.h",
            "src/3rdparty/foo.cpp",
            "src/os/unix/unix.cpp",
            "src/core/pool_type.hpp",
            "src/timer/timer.h",
            "src/timer/timer_manager.h",
            "src/timer/timer_game_realtime.cpp",
            "src/timer/timer_game_tick.h",
        ):
            self.assertFalse(METRICS.simulation_source(path), path)


class Measured(Exception):
    """Stops main() at its first Git call, after argument parsing."""


class PortMetricsArgumentTests(unittest.TestCase):
    def merge_base_arguments(self, *argv: str) -> tuple[str, ...]:
        with (
            mock.patch("sys.argv", ["port-metrics.py", *argv]),
            mock.patch.object(METRICS, "keep_code_lines"),
            mock.patch.object(METRICS, "git", side_effect=Measured) as git,
            self.assertRaises(Measured),
        ):
            METRICS.main()
        return git.call_args.args

    def test_base_is_an_alias_of_target(self) -> None:
        self.assertEqual(
            self.merge_base_arguments(),
            ("merge-base", "origin/rust-migration", "HEAD"),
        )
        for flag in ("--base", "--target"):
            self.assertEqual(
                self.merge_base_arguments(flag, "other", "--head", "tip"),
                ("merge-base", "other", "tip"),
            )


class CodeLineStoreTests(unittest.TestCase):
    """A stored result is exactly the lexed one, and no other text reaches it."""

    SOURCE = "// comment\n\nint x; /* tail */\n#if A\nint y;\n#endif\n"

    def setUp(self) -> None:
        self.lines = code_lines
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.directory = Path(directory.name)
        self.forget()
        self.addCleanup(self.forget)

    def forget(self) -> None:
        """Drop this process's results and its store."""
        self.lines._code_lines.cache_clear()
        self.lines._without_comments.cache_clear()
        if self.lines.STORE is not None:
            self.lines.STORE.close()
        self.lines.STORE = None

    def fresh(self) -> code_lines.Store:
        """Start as a new run would: nothing in memory, the store read from disk."""
        self.forget()
        store = self.lines.Store(self.directory)
        self.lines.STORE = store
        return store

    def test_a_stored_result_equals_the_lexed_one_in_a_later_run(self) -> None:
        lexed = self.lines.code_lines(self.SOURCE, "a.cpp")
        self.assertEqual(lexed, {3, 5})
        store = self.fresh()
        self.assertEqual(self.lines.code_lines(self.SOURCE, "a.cpp"), lexed)
        store.close()
        (stored,) = self.directory.iterdir()
        with contextlib.closing(sqlite3.connect(stored)) as opened:
            rows = opened.execute("SELECT value FROM results").fetchall()
        self.assertEqual(rows, [("[3, 5]",)])
        # A later run reads the result and lexes nothing.
        store = self.fresh()
        with mock.patch.object(self.lines, "lexed", side_effect=AssertionError):
            self.assertEqual(self.lines.code_lines(self.SOURCE, "b.cpp"), lexed)
        self.assertEqual(store.added, {})

    def test_another_text_or_lexer_never_reaches_a_stored_result(self) -> None:
        store = self.fresh()
        self.lines.code_lines(self.SOURCE, "a.cpp")
        store.save()
        store = self.fresh()
        # The same text is Rust under another lexer, where `#if A` is code.
        self.assertEqual(self.lines.code_lines(self.SOURCE, "a.rs"), {3, 4, 5, 6})
        self.assertEqual(
            self.lines.code_lines(self.SOURCE + "int z;\n", "a.cpp"), {3, 5, 7}
        )
        self.assertEqual(len(store.added), 2)

    def store(self) -> code_lines.Store:
        """A run's store of its own, closed after the test."""
        store = self.lines.Store(self.directory)
        self.addCleanup(store.close)
        return store

    def test_runs_merge_and_a_damaged_store_is_replaced(self) -> None:
        first, second = self.store(), self.store()
        # Both runs are open before either saves, and each keeps its own.
        self.assertIsNone(first.get("two"))
        self.assertIsNone(second.get("one"))
        first.put("one", [1])
        second.put("two", [2])
        first.save()
        second.save()
        third = self.store()
        self.assertEqual((third.get("one"), third.get("two")), ([1], [2]))
        for store in (first, second, third):
            store.close()
        first.path.write_text("damaged " * 1000)
        self.fresh()
        self.assertEqual(self.lines.code_lines(self.SOURCE, "a.cpp"), {3, 5})
        self.assertFalse(first.path.exists())
        self.fresh()
        self.assertEqual(self.lines.code_lines(self.SOURCE, "a.cpp"), {3, 5})
        store = self.fresh()
        with mock.patch.object(self.lines, "lexed", side_effect=AssertionError):
            self.assertEqual(self.lines.code_lines(self.SOURCE, "a.cpp"), {3, 5})
        self.assertEqual(store.added, {})

    def test_a_killed_run_keeps_what_it_lexed(self) -> None:
        # A time limit ends a run by a signal, which runs no exit handler.
        store = self.store()
        store.INTERVAL = 0
        store.put("one", [1])
        self.assertEqual(self.store().get("one"), [1])

    def test_a_busy_store_keeps_the_results_for_the_next_save(self) -> None:
        store = self.store()
        store.WAIT = 0
        self.assertIsNone(store.get("one"))
        with contextlib.closing(sqlite3.connect(store.path)) as other:
            other.execute("BEGIN IMMEDIATE")
            store.put("one", [1])
            store.save()
            self.assertEqual((store.added, store.get("one")), ({"one": [1]}, [1]))
            other.rollback()
        store.save()
        self.assertEqual((store.added, self.store().get("one")), ({}, [1]))

    def test_a_result_of_another_shape_is_ignored(self) -> None:
        store = self.store()
        self.assertIsNone(store.get("key"))
        for other in ("text", '"text"', '[1, "2"]', "[true]", '{"1": 1}'):
            with contextlib.closing(sqlite3.connect(store.path)) as opened, opened:
                opened.execute(
                    "INSERT OR REPLACE INTO results VALUES ('key', ?)", (other,)
                )
            self.assertIsNone(store.get("key"), other)

    def test_an_unwritable_store_costs_no_result(self) -> None:
        occupied = self.directory / "file"
        occupied.write_text("")
        self.forget()
        store = self.lines.Store(occupied / "below")
        self.lines.STORE = store
        self.assertEqual(self.lines.code_lines(self.SOURCE, "a.cpp"), {3, 5})
        store.save()
        self.assertEqual(store.added, {})
        self.assertEqual(sorted(self.directory.iterdir()), [occupied])

    def test_text_that_utf8_cannot_encode_is_counted_with_and_without_a_store(
        self,
    ) -> None:
        text = "int x; // \udcff\n"
        self.assertEqual(self.lines.code_lines(text, "a.cpp"), {1})
        self.fresh()
        self.assertEqual(self.lines.code_lines(text, "a.cpp"), {1})

    def test_a_module_or_pygments_change_starts_an_empty_store(self) -> None:
        name = self.lines.Store(self.directory).path.name
        with mock.patch.object(self.lines.pygments, "__version__", "0"):
            self.assertNotEqual(self.lines.Store(self.directory).path.name, name)


if __name__ == "__main__":
    unittest.main()
