#!/usr/bin/env python3
"""Check coverage merging and scenario attribution against small independent fixtures."""

import contextlib
import io
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from typing import cast
from unittest.mock import patch

from simulation import coverage, game
from simulation.sanitizers import REFERENCE_STOPS, ReferenceStop


class CoverageTests(unittest.TestCase):
    def test_merge_original_functions_and_report(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            # Reach the root through a symlink (#867): gcov reports the path that the
            # compiler was given, and both must name the original.
            (Path(directory) / "real/src").mkdir(parents=True)
            root = Path(directory) / "linked"
            root.symlink_to("real")
            (root / "src/shared.h").write_text(
                "inline int shared(int n) {\n  return n + 1;\n}\n"
            )
            (root / "src/original.cpp").write_text(
                '#include "shared.h"\n'
                "int other(int);\n"
                "int never(int n) { return n ? 10 : 20; }\n"
                "int value(int n) { if (n) return 1; return 0; }\n"
                "int main(int argc, char **) { (void)value(argc - 1); (void)shared(other(1)); }\n"
            )
            (root / "src/other.cpp").write_text(
                '#include "shared.h"\nint other(int n) { return shared(n); }\n'
            )
            (root / "src/3rdparty").mkdir()
            (root / "build/generated").mkdir(parents=True)
            # CMake leaves such notes, whose source is gone, in a build (#1719).
            (root / "build/CompilerId.gcno").write_bytes(b"no notes")
            (root / "build/generated/made.cpp").write_text("int made() { return 1; }\n")
            # One source by its full path and one from the build, as Ninja and ccache do.
            sources = (
                str(root / "src/original.cpp"),
                "../src/other.cpp",
                "generated/made.cpp",
            )
            for number, source in enumerate(sources):
                subprocess.run(
                    ["g++", "--coverage", "-O0", "-c", source, "-o", f"{number}.o"],
                    cwd=root / "build",
                    check=True,
                )
            subprocess.run(
                ["g++", "--coverage", "0.o", "1.o", "2.o", "-o", "game"],
                cwd=root / "build",
                check=True,
            )
            env = dict(os.environ, GCOV_PREFIX_STRIP="0", GCOV_EXIT_AT_ERROR="1")
            for name, games in (("false", [[]]), ("true", [["x"], ["x"]])):
                prefix = root / name
                for number, arguments in enumerate(games):
                    subprocess.run(
                        [str(root / "build/game"), *arguments],
                        env=dict(env, GCOV_PREFIX=str(prefix / str(number))),
                        check=True,
                    )
                with patch.object(coverage.migration, "REFERENCE", root):
                    # A game that was killed leaves its folder empty.
                    (prefix / "killed").mkdir()
                    self.assertEqual(coverage.collect(prefix, root / f"{name}.json"), 1)
                self.assertFalse(prefix.exists())
                (root / "traces").mkdir(exist_ok=True)
                (root / f"{name}.json").rename(root / f"traces/{name}.json")
            hits: coverage.Hits = {}
            merged = coverage.merge(
                coverage.indexed(coverage.read_traces(root / "traces"), hits)
            )
            self.assertEqual(list((root / "traces").iterdir()), [])
            self.assertEqual(list(merged), ["original.cpp", "other.cpp", "shared.h"])
            result = coverage.summarize(merged, hits, ["false", "true"])
            files = {file["file"]: file for file in result["files"]}
            functions = {
                function["demangled_name"]: function
                for file in result["files"]
                for function in file["functions"]
            }
            self.assertEqual(functions["never(int)"]["execution_count"], 0)
            self.assertEqual(functions["never(int)"]["branches_covered"], 0)
            self.assertEqual(functions["value(int)"]["execution_count"], 3)
            self.assertEqual(functions["value(int)"]["branches"], 2)
            self.assertEqual(functions["value(int)"]["branches_covered"], 2)
            # Two objects include the header, and each of the three games calls it twice.
            self.assertEqual(functions["shared(int)"]["execution_count"], 6)
            self.assertEqual(
                (files["shared.h"]["lines"], files["shared.h"]["lines_covered"]), (2, 2)
            )
            self.assertEqual(files["original.cpp"]["lines_covered"], 2)
            self.assertEqual(result["unique_lines"], {"false": [], "true": []})
            text = coverage.markdown(result)
            self.assertIn(
                "| `original.cpp` | 2 of 3 (66.67%) | 2 of 4 (50.00%) |", text
            )

    def test_unique_physical_lines_ignore_function_instances(self) -> None:
        def trace(points: list[tuple[str, int, str]]) -> coverage.Trace:
            return {
                file: {
                    "lines": [
                        {
                            "line_number": line,
                            "count": 1,
                            "branches": [1, 0],
                            "function_name": function,
                        }
                        for source, line, function in points
                        if source == file
                    ],
                    "functions": [],
                }
                for file in sorted({point[0] for point in points})
            }

        first = trace(
            [("a.cpp", 1, "f<int>"), ("a.cpp", 1, "f<char>"), ("a.cpp", 2, "g")]
        )
        second = trace([("a.cpp", 2, "g"), ("b.cpp", 1, "h")])
        hits: coverage.Hits = {}
        merged = coverage.merge(
            coverage.indexed(iter((("one", first), ("two", second))), hits)
        )
        # `g` ran in both, and the inputs keep their own counts.
        self.assertEqual(
            [line for line in merged["a.cpp"]["lines"] if line["line_number"] == 2],
            [{"line_number": 2, "count": 2, "branches": [2, 0], "function_name": "g"}],
        )
        self.assertEqual(second["b.cpp"]["lines"][0]["count"], 1)
        result = coverage.summarize(merged, hits, ["one", "two"])
        self.assertEqual(result["totals"]["lines"], 3)
        self.assertEqual(
            result["unique_lines"], {"one": [("a.cpp", 1)], "two": [("b.cpp", 1)]}
        )

    def test_fresh_hook_environment_keeps_only_current_scenario_prefix(self) -> None:
        with patch.dict(os.environ, {}, clear=True):
            self.assertNotIn(
                "OPENTTD_COVERAGE_PREFIX", coverage.migration.environment()
            )
            first = coverage.migration.SCENARIO_COVERAGE_PREFIX.set("first")
            try:
                self.assertEqual(
                    coverage.migration.environment()["OPENTTD_COVERAGE_PREFIX"], "first"
                )
                second = coverage.migration.SCENARIO_COVERAGE_PREFIX.set("second")
                try:
                    self.assertEqual(
                        coverage.migration.environment()["OPENTTD_COVERAGE_PREFIX"],
                        "second",
                    )
                finally:
                    coverage.migration.SCENARIO_COVERAGE_PREFIX.reset(second)
                self.assertEqual(
                    coverage.migration.environment()["OPENTTD_COVERAGE_PREFIX"], "first"
                )
            finally:
                coverage.migration.SCENARIO_COVERAGE_PREFIX.reset(first)
            self.assertNotIn(
                "OPENTTD_COVERAGE_PREFIX", coverage.migration.environment()
            )

    def test_missing_profiles_fail(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "empty-process").mkdir()
            with self.assertRaisesRegex(RuntimeError, "Missing process coverage"):
                coverage.collect(root, root / "report.json")

    def test_a_game_that_ends_by_exit_writes_its_counters(self) -> None:
        """The original's crash handler calls `_exit`, which skips gcov's own writing."""
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "game.cpp").write_text(
                "#include <unistd.h>\nint main() { _exit(2); }\n"
            )
            execution = SimpleNamespace(
                run=lambda _, command: subprocess.run(command, check=True)
            )
            exit_object = root / "exit.o"
            with patch.object(coverage.migration, "COVERAGE_EXIT", exit_object):
                coverage.migration.build_coverage_exit(
                    cast(coverage.migration.Execution, execution)
                )
            for name, extra in (
                ("plain", []),
                ("wrapped", ["-Wl,--wrap=_exit", str(exit_object)]),
            ):
                subprocess.run(
                    ["g++", "--coverage", "game.cpp", *extra, "-o", name],
                    cwd=root,
                    check=True,
                )
                env = dict(os.environ, GCOV_PREFIX=str(root / f"{name}-counters"))
                done = subprocess.run([str(root / name)], env=env, check=False)
                self.assertEqual(done.returncode, 2)
                counters = list((root / f"{name}-counters").rglob("*.gcda"))
                self.assertEqual(len(counters), int(name == "wrapped"))

    def test_missing_notes_fail(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            data = Path(directory) / "game/gone/a.gcda"
            data.parent.mkdir(parents=True)
            data.touch()
            with self.assertRaisesRegex(RuntimeError, "Missing instrumentation notes"):
                coverage.collect(Path(directory), Path(directory) / "report.json")

    def test_one_failed_scenario_ends_no_other(self) -> None:
        """Failures are named in the report. Where the original stops by its own fault, its
        counters up to there are kept, but only for that stop alone."""
        stop = ReferenceStop(
            site="LoadTownData (src/genworld.cpp)",
            reason="reads an uninitialized town ID when a spiral lies outside the map",
            line="Reason: Assertion failed at line 164 of src/core/pool_type.hpp:"
            " index < this->first_unused",
            exit=2,
        )
        with (
            patch.dict(REFERENCE_STOPS, {"town-data-import": stop}),
            tempfile.TemporaryDirectory() as directory,
        ):
            root = Path(directory)
            # As a header's own line reads in the log of the coverage build.
            line = stop.line.replace("src/core/", "/o/src/script/api/../../core/")
            self.assertNotEqual(line, stop.line)

            def run(
                scenario: dict[str, str],
                _: object,
                __: object,
                folder: Path,
                *___: object,
            ) -> object:
                for game_name, code in (("input", 0), ("snapshots", stop.exit)):
                    run_dir = folder / game_name
                    run_dir.mkdir()
                    (run_dir / "stdout.log").write_text(f"{line}\n" if code else "")
                    (run_dir / "exit-status.json").write_text(
                        json.dumps({"build": str(root), "exit": code})
                    )
                return {"passed": False, "problems": []}

            def measure_all(names: list[str]) -> coverage.Left:
                with (
                    patch.object(
                        coverage.core,
                        "run_scenario",
                        side_effect=lambda *a, game_runner: run(*a),
                    ),
                    contextlib.redirect_stdout(io.StringIO()),
                ):
                    return coverage.measure_all(
                        cast(
                            list[coverage.core.Scenario],
                            [{"name": name} for name in names],
                        ),
                        coverage.Original(root / "game", root, root, timeout=1),
                        jobs=1,
                    )

            left = measure_all(["broken", "town-data-import"])
            self.assertIn("scenario failed: broken", left["failed"]["broken"])
            self.assertTrue((root / "runs/broken/result.json").is_file())
            # The known stop is no failure of its own; these games left no counters.
            self.assertIn("Missing process", left["failed"]["town-data-import"])
            shutil.rmtree(root / "runs")
            shutil.rmtree(root / "profiles")
            line = "Reason: Assertion failed at line 1 of src/other.cpp: false"
            left = measure_all(["town-data-import"])
            self.assertIn("scenario failed", left["failed"]["town-data-import"])
            text = coverage.markdown(
                {
                    "totals": coverage.counts([]),
                    "files": [],
                    "unique_lines": {},
                    "failed": {"broken": "RuntimeError: why"},
                    "silent": {"killed": 2},
                    "stopped": ["ended"],
                }
            )
            self.assertIn("which failed (1)", text)
            self.assertIn("- `broken`: RuntimeError", text)
            self.assertIn("measured in part (1)", text)
            self.assertIn("- `killed`: 2 games", text)
            self.assertIn("by its own fault: `ended`", text)

    def test_show_names_the_scenarios_that_reach_a_line(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "src").mkdir()
            (root / "src/a.cpp").write_text("one\n\ttwo\nthree\n")
            reached = {f"s{number}": number for number in range(1, 8)}
            coverage.write_hits({"a.cpp": {2: reached, 3: {}}}, root / "hits")
            (root / "report.json").write_text(
                json.dumps(
                    {
                        "failed": {"broken": "why"},
                        "silent": {"s1": 1},
                        "stopped": ["ended"],
                    }
                )
            )
            with patch.object(coverage.migration, "REFERENCE", root):
                self.assertEqual(
                    coverage.show(root, ["src/a.cpp:1-2", "a.cpp:3"]),
                    [
                        "a.cpp:2: two",
                        "    7 scenarios, s7 7, s6 6, s5 5, s4 4, s3 3, s2 2, s1 1",
                        "a.cpp:3: three",
                        "    0 scenarios",
                        "Failed and not counted: broken",
                        "Counted up to the original's own stop: ended",
                        "Counted without the games that wrote no counters: s1",
                    ],
                )
                with self.assertRaisesRegex(SystemExit, "no measured source"):
                    coverage.show(root, ["b.cpp:1"])

    def test_coverage_environment_reaches_own_and_native_thread_games(self) -> None:
        self.assertEqual(game.coverage_environment({}), {})
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            prefix = root / "gcov"
            env = {"OPENTTD_COVERAGE_PREFIX": str(prefix)}
            first = game.coverage_environment(env)
            second = game.coverage_environment(env)
            self.assertEqual(first["GCOV_PREFIX_STRIP"], "0")
            self.assertEqual(first["GCOV_EXIT_AT_ERROR"], "1")
            self.assertTrue(Path(first["GCOV_PREFIX"]).parent == prefix)
            self.assertNotEqual(first["GCOV_PREFIX"], second["GCOV_PREFIX"])

            script = (
                "import os; print(os.environ.get('GCOV_PREFIX', ''), "
                "os.environ.get('GCOV_PREFIX_STRIP', ''))"
            )
            own = game.run_own_game(
                [sys.executable, "-c", script],
                root / "own",
                cwd=root,
                env=env,
                timeout=30,
            )
            self.assertEqual(own.returncode, 0)
            self.assertIn(f"{prefix}/", own.stdout.decode())
            self.assertIn(" 0", own.stdout.decode())

            proc = game.open_own_game(
                [sys.executable, "-c", script],
                root,
                env,
            )
            opened = proc.communicate(timeout=30)[0]
            self.assertEqual(proc.returncode, 0)
            self.assertIn(f"{prefix}/", opened)

            native_dir = root / "native"
            native_dir.mkdir()
            plan: game.Plan = {
                "dir": native_dir,
                "command": [sys.executable, "-c", script],
                "env": env,
                "build": root,
                "timeout": 30,
                "isolate": False,
                "instructions": None,
                "native_threads": True,
            }
            executed = game.execute_game(plan)
            self.assertEqual(executed["exit"], 0)
            self.assertIn(f"{prefix}/", (native_dir / "stdout.log").read_text())


if __name__ == "__main__":
    unittest.main()
