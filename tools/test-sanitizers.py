#!/usr/bin/env python3
"""Exercise sanitized-game report capture and the original/candidate-only split (#505)."""

import ast
import contextlib
import io
import shutil
import subprocess
import sys
import tempfile
import unittest
from dataclasses import replace
from pathlib import Path
from typing import Any, cast
from unittest.mock import patch

from simulation import (
    candidate_alone,
    cli,
    configuration,
    core,
    game,
    memcheck,
    network_protocol,
    sanitizers,
)

import migration

# Leaks, overflows a signed int in Grow, then reads freed memory when given two arguments.
PROBE = r"""
#include <climits>
#include <cstdio>
#include <cstdlib>
__attribute__((noinline)) int Grow(int value) { return value + 1; }
int main(int argc, char **)
{
	std::fprintf(stderr, "[t] dbg: before\n");
	int grown = Grow(INT_MAX - 1 + (argc > 1));
	std::fprintf(stderr, "[t] dbg: after %d\n", grown & 1);
	void *volatile leaked = std::malloc(8);
	leaked = nullptr;
	int *freed = static_cast<int *>(std::malloc(sizeof(int)));
	std::free(freed);
	return argc > 2 ? freed[0] : 0;
}
"""

UBSAN = "UBSan {} in Grow(int): signed integer overflow: N + N cannot be represented in type 'int'"


def build_probe(root: Path, *, sanitize: bool = True) -> None:
    (root / "probe.cpp").write_text(PROBE)
    flags = migration.SANITIZER_FLAGS.split() if sanitize else []
    subprocess.run(
        ["g++", "-O1", "-g", *flags, "probe.cpp", "-o", "probe"], cwd=root, check=True
    )


@unittest.skipUnless(shutil.which("g++"), "needs g++ with its sanitizer runtimes")
class SanitizedGameTests(unittest.TestCase):
    def test_launched_game_reports_split_from_its_compared_log(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            build_probe(root)
            for arguments, exit_code, kinds in (
                (["x"], 0, {"UBSan"}),
                (["x", "y"], 1, {"UBSan", "ASan"}),
            ):
                with self.subTest(arguments=arguments):
                    run_dir = root / f"run-{len(arguments)}"
                    run_dir.mkdir()
                    with (
                        (run_dir / "stdout.log").open("wb") as out,
                        (run_dir / "stderr.log").open("wb") as err,
                    ):
                        launched = subprocess.run(
                            [
                                sys.executable,
                                str(core.ROOT / "tools/simulation/game_launcher.py"),
                                str(root / "probe"),
                                *arguments,
                            ],
                            env=sanitizers.environment(run_dir),
                            stdout=out,
                            stderr=err,
                        )
                    self.assertEqual(launched.returncode, exit_code)
                    with (
                        patch.object(
                            configuration,
                            "_current",
                            replace(
                                configuration.configuration(),
                                sanitize=True,
                                candidate_build=root,
                            ),
                        ),
                    ):
                        run = core.read_game({"dir": run_dir})
                    self.assertEqual(run["log"], ["dbg: before", "dbg: after 0"])
                    reports = run["sanitizer"].reports
                    self.assertEqual({key.split()[0] for key in reports}, kinds)
                    self.assertIn(UBSAN.format("probe.cpp"), reports)
                    if "ASan" in kinds:
                        self.assertTrue(
                            any(
                                key.startswith("ASan heap-use-after-free at ")
                                and key.endswith("/probe.cpp in main")
                                for key in reports
                            ),
                            reports,
                        )

    def test_a_game_that_a_module_starts_leaves_its_reports(self) -> None:
        """#1533: its leaks change nothing, and its reports are read, not compared."""
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            build_probe(root)
            run_dir = root / "games/run"
            sanitized = replace(
                configuration.configuration(), sanitize=True, candidate_build=root
            )
            with patch.object(configuration, "_current", sanitized):
                games = [
                    core.run_own_game(
                        [str(root / "probe"), *arguments],
                        run_dir,
                        cwd=root,
                        env={},
                        timeout=60,
                    )
                    for arguments in ([], ["x"], ["x", "y"])
                ]
                found = candidate_alone.reports(root / "games").reports
            self.assertEqual([game.returncode for game in games], [0, 0, 1])
            for game, after in zip(games, (1, 0, 0), strict=True):
                self.assertEqual(
                    game.stderr.decode(),
                    f"[t] dbg: before\n[t] dbg: after {after}\n",
                )
            self.assertEqual({key.split()[0] for key in found}, {"UBSan", "ASan"})
            self.assertFalse(run_dir.exists())

    def test_a_plan_that_a_module_builds_runs_with_the_options(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            build_probe(root)
            sanitized = replace(
                configuration.configuration(), sanitize=True, candidate_build=root
            )
            exits = []
            with (
                patch.object(configuration, "_current", sanitized),
                patch.object(game, "GAME_LOCK", root / "game.lock"),
            ):
                for arguments in ([], ["x", "y"]):
                    run_dir = root / f"run-{len(arguments)}"
                    run_dir.mkdir()
                    plan: core.Plan = {
                        "dir": run_dir,
                        "command": [str(root / "probe"), *arguments],
                        "env": {},
                        "build": root,
                        "timeout": 60,
                        "isolate": False,
                        "instructions": None,
                        "native_threads": False,
                    }
                    exits.append(core.execute_game(plan)["exit"])
                found = candidate_alone.reports(root).reports
            self.assertEqual(exits, [0, 1])
            self.assertEqual({key.split()[0] for key in found}, {"UBSan", "ASan"})

    @unittest.skipUnless(memcheck.installed(), "needs valgrind")
    def test_a_plan_that_a_module_builds_runs_under_valgrind(self) -> None:
        """Every launch of `execute_game`, and only under `--memcheck` (#1656)."""
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            build_probe(root, sanitize=False)
            for asked in (True, False):
                out = root / f"memcheck-{asked}"
                run_dir = out / "one/input/load"
                run_dir.mkdir(parents=True)
                plan: core.Plan = {
                    "dir": run_dir,
                    "command": [str(root / "probe"), "x", "y"],
                    "env": {},
                    "build": root,
                    "timeout": 60,
                    "isolate": False,
                    "instructions": None,
                    "native_threads": False,
                }
                checked = replace(
                    configuration.configuration(), sanitize=False, memcheck=asked
                )
                with (
                    self.subTest(asked=asked),
                    patch.object(configuration, "_current", checked),
                    patch.object(game, "GAME_LOCK", root / "game.lock"),
                ):
                    core.execute_game(plan)
                    found = list(candidate_alone.reports(out).reports)
                    self.assertEqual(len(found), int(asked), found)
                    self.assertEqual((run_dir / memcheck.REPORTS).is_dir(), asked)
                    if asked:
                        self.assertIn(
                            "Memcheck InvalidRead in main (probe.cpp:", found[0]
                        )
                        shutil.rmtree(run_dir / memcheck.REPORTS)
                        self.assertEqual(
                            list(candidate_alone.reports(out).reports),
                            ["launched without Valgrind: one/input/load"],
                        )


# What the simulation modules start themselves that is no game of a scenario. Every
# game goes through `game.py`, which gives a sanitized one its options.
OTHER_PROGRAMS = {
    "clocks.policy_cases": "a native probe of the clock",
    "console_adapter": "compilers",
    "content_protocol.certificate": "openssl",
    "coverage.gcov": "gcov and gcov-tool",
    "downloads.download": "curl",
    "instructions": "ar, ldd and Valgrind's version",
    "multiplayer.session": "`simulate --multiplayer`, which is no scenario",
    "preload": "rustc and gcc",
    "reference_counts": "git",
    "runtime": "compilers",
}
STARTS = {"run", "Popen", "call", "check_call", "check_output"}


def program_starts(path: Path) -> set[str]:
    """`module.function` of each call in `path` that starts a program."""
    found = set()

    def visit(node: ast.AST, function: str) -> None:
        if isinstance(node, ast.FunctionDef):
            function = node.name
        if (
            isinstance(node, ast.Call)
            and isinstance(node.func, ast.Attribute)
            and isinstance(node.func.value, ast.Name)
            and (
                (node.func.value.id == "subprocess" and node.func.attr in STARTS)
                or (
                    node.func.value.id == "os"
                    and node.func.attr.startswith(("exec", "spawn", "posix_spawn"))
                )
                or (node.func.attr == "benchmark_run")
            )
        ):
            found.add(f"{path.stem}.{function}")
        for child in ast.iter_child_nodes(node):
            visit(child, function)

    visit(ast.parse(path.read_text()), "")
    return found


class OwnGameTests(unittest.TestCase):
    def test_no_module_starts_a_game_without_the_shared_launcher(self) -> None:
        folder = core.ROOT / "tools/simulation"
        starts = {
            start
            for path in folder.glob("*.py")
            if path.stem not in ("game", "game_launcher")
            for start in program_starts(path)
        }
        unknown = {
            start
            for start in starts
            if not {start, start.split(".")[0]} & OTHER_PROGRAMS.keys()
        }
        self.assertEqual(
            unknown, set(), "a game starts through run_own_game or open_own_game"
        )
        used = starts | {start.split(".")[0] for start in starts}
        self.assertEqual(OTHER_PROGRAMS.keys() - used, set())


OVERFLOW = (
    "../src/a.cpp:3:7: runtime error: shift exponent 64\n"
    "    #0 0x5c5 in Foo(int) ../src/a.cpp:3\n\n"
)
OVERFLOW_KEY = "UBSan src/a.cpp in Foo(int): shift exponent N"


MEMCHECK_XML = """<valgrindoutput><args>
<vargv><exe>/usr/bin/valgrind.bin</exe><arg>--quiet</arg></vargv>
<argv><exe>/run/openttd-rust</exe></argv></args>
<error><kind>UninitCondition</kind><stack>
<frame><obj>/lib/libc.so.6</obj><fn>memcmp</fn></frame>
<frame><obj>/run/openttd-rust</obj><fn>kernels::orders::reallocate::h0123456789abcdef</fn>
<file>orders.rs</file><line>372</line></frame></stack>
<auxwhat>created by</auxwhat><stack><frame><obj>/run/openttd-rust</obj><fn>x</fn></frame></stack>
</error>
<error><kind>InvalidRead</kind><stack>
<frame><obj>/lib/libc.so.6</obj><fn>__strlen_avx2</fn></frame></stack></error>
<error><kind>Leak_DefinitelyLost</kind><stack><frame><fn>malloc</fn></frame></stack></error>
<error><kind>InvalidWrite</kind><stack>"""


# Valgrind's report of `table-without-header`'s crash, copied from a run of
# `saveload-load-errors`: without the code addresses, the crash handler's callers and the run's path.
CRASH_REPORT = """<valgrindoutput><args><argv><exe>/run/openttd-rust</exe></argv></args>
<error>
<unique>0x0</unique>
<tid>1</tid>
<kind>InvalidRead</kind>
<what>Invalid read of size 4</what>
<stack>
<frame><obj>/run/openttd-rust</obj><fn>openttd_kernels::saveload::save_load_ref</fn></frame>
<frame><obj>/run/openttd-rust</obj><fn>openttd_kernels::saveload::containers::save_load</fn></frame>
<frame><obj>/run/openttd-rust</obj><fn>openttd_kernels::saveload::object::sl_object</fn></frame>
<frame><obj>/run/openttd-rust</obj><fn>openttd_kernels::saveload::object::sl_object</fn></frame>
<frame><obj>/run/openttd-rust</obj><fn>&lt;openttd_kernels::saveload::vehicle_sl::SlVehicleType as openttd_kernels::saveload::descriptor::StructHandler&gt;::save</fn></frame>
<frame><obj>/run/openttd-rust</obj><fn>openttd_kernels::saveload::object::sl_object</fn></frame>
<frame><obj>/run/openttd-rust</obj><fn>&lt;openttd_kernels::saveload::vehicle_sl::VehsChunkHandler as openttd_kernels::saveload::chunks::RustChunkHandler&gt;::save</fn></frame>
<frame><obj>/run/openttd-rust</obj><fn>openttd_kernels::saveload::chunks::save_chunks</fn></frame>
<frame><obj>/run/openttd-rust</obj><fn>openttd_kernels::saveload::control::do_save</fn></frame>
<frame><obj>/run/openttd-rust</obj><fn>openttd_kernels::saveload::control::save_or_load</fn></frame>
<frame><obj>/run/openttd-rust</obj><fn>openttd_kernels::crashlog::write_savegame</fn></frame>
<frame><obj>/run/openttd-rust</obj><fn>openttd_kernels::crashlog::run_steps</fn></frame>
<frame><obj>/run/openttd-rust</obj><fn>openttd_kernels::crashlog::unix::handle_crash</fn></frame></stack>
<auxwhat>Address 0x31 is not stack'd, malloc'd or (recently) free'd</auxwhat>
</error>
"""


class CandidateAloneTests(unittest.TestCase):
    """`simulate --sanitize --candidate-alone` (#1533)."""

    def setUp(self) -> None:
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.out = Path(scratch.name)
        self.games: list[tuple[str, str]] = []
        self.pairs: list[core.Scenario] = []
        self.exit: int | str = 0
        self.save = "exit.sav"
        self.trace: list[str] | None = None
        # What the candidate's plain game, or a preparation game, writes.
        self.stderr = ""
        self.prepared_stderr: str | None = None
        self.memcheck = ""
        self.prepare_error: Exception | None = None
        # The pair's result.
        self.original: list[str] = []
        self.reference_only: list[str] = []
        self.pair_problems: list[str] = []
        self.pair_differences: list[dict[str, Any]] = []
        for name, value in (
            ("run_game", self.game),
            ("prepare_scenario", self.prepare),
        ):
            patcher = patch.object(candidate_alone, name, value)
            patcher.start()
            self.addCleanup(patcher.stop)

    def prepare(
        self, scenario: core.Scenario, job: core.Job, result: core.Result
    ) -> core.Scenario:
        self.assertEqual(set(job.binaries.values()), {Path("candidate")})
        self.assertEqual(set(job.builds.values()), {Path("candidate-build")})
        self.assertEqual(job.env[candidate_alone.CANDIDATE_BOTH], "1")
        if self.prepared_stderr is not None:
            folder = job.out / scenario["name"] / "input/reference/capture"
            folder.mkdir(parents=True)
            (folder / "stderr.log").write_text(self.prepared_stderr)
        if self.prepare_error is not None:
            raise self.prepare_error
        cast(dict[str, Any], scenario)["prepared"] = True
        return {**scenario, "role_inputs": {"candidate": {"save": "candidate.sav"}}}

    def game(self, scenario: core.Scenario, *arguments: object) -> dict[str, Any]:
        binary, folder, desync = arguments[0], cast(Path, arguments[2]), arguments[5]
        self.assertEqual(scenario["save"], "candidate.sav")
        self.assertEqual(desync, folder.parent.name == "snapshots")
        self.games.append((str(binary), folder.parent.name))
        folder.mkdir(parents=True)
        (folder / "stderr.log").write_text("" if desync else self.stderr)
        if self.memcheck and not desync:
            (folder / memcheck.REPORTS).mkdir()
            (folder / memcheck.REPORTS / "report.7.xml").write_text(self.memcheck)
        trace = (
            list(self.trace)
            if self.trace is not None and desync
            else (["save: exit.sav"] if desync else [])
        )
        return {"exit": self.exit, "trace": trace, "snapshots": [folder / self.save]}

    def pair(self, scenario: core.Scenario, *arguments: object) -> dict[str, Any]:
        self.assertNotIn("prepared", scenario)
        self.pairs.append(scenario)
        self.assertEqual(
            arguments,
            (
                {"reference": Path("reference"), "candidate": Path("candidate")},
                {
                    "reference": Path("reference-build"),
                    "candidate": Path("candidate-build"),
                },
                self.out,
                20,
                10,
                {"A": "B"},
                0,
            ),
        )
        return {
            "scenario": "one",
            "differences": list(self.pair_differences),
            "problems": list(self.pair_problems),
            "sanitizer": {
                "original": self.original,
                "reference_only": self.reference_only,
            },
        }

    def run_one(
        self, pair: bool = True, scenario: dict[str, Any] | None = None
    ) -> dict[str, Any]:
        self.games.clear()
        self.pairs.clear()
        return dict(
            candidate_alone.run(
                cast(Any, self.pair) if pair else None,
                cast(Any, scenario or {"name": "one"}),
                {"reference": Path("reference"), "candidate": Path("candidate")},
                {
                    "reference": Path("reference-build"),
                    "candidate": Path("candidate-build"),
                },
                self.out,
                20,
                10,
                {"A": "B"},
                0,
            )
        )

    def test_a_report_in_a_shared_preparation_folder_is_read(self) -> None:
        """`disasters`, `effects` and `aircraft` prepare beside the scenario."""
        roots = []

        def prepare(
            scenario: core.Scenario, job: core.Job, result: core.Result
        ) -> core.Scenario:
            roots.append(job.out)
            folder = job.out / "disaster-fixtures/world/sanitizer"
            folder.mkdir(parents=True)
            (folder / "report.7").write_text(
                "==7==ERROR: AddressSanitizer: heap-use-after-free on address 0x1\n"
                "    #0 0x55 in tile::hash ../rust/a.rs:5\n"
            )
            raise RuntimeError("the fixture's game failed")

        with patch.object(candidate_alone, "prepare_scenario", prepare):
            result = self.run_one()
        self.assertEqual(roots, [self.folder()])
        self.assertFalse(result["passed"])
        self.assertIn("heap-use-after-free", result["problems"][0])

    def folder(self) -> Path:
        return self.out / candidate_alone.FOLDER / "one"

    def test_a_clean_candidate_runs_no_original(self) -> None:
        result = self.run_one()
        self.assertTrue(result["passed"], result)
        self.assertEqual(self.pairs, [])
        self.assertEqual(
            self.games, [("candidate", "snapshots"), ("candidate", "plain")]
        )
        self.assertFalse(self.folder().exists())
        self.assertTrue(cli.clean_alone(result))

    def test_a_report_the_original_also_makes_is_not_a_fault(self) -> None:
        self.stderr, self.original = OVERFLOW, [OVERFLOW_KEY]
        result = self.run_one()
        self.assertEqual(len(self.pairs), 1)
        self.assertTrue(result["passed"], result)
        self.assertEqual(result["candidate_alone"]["reports"], [OVERFLOW_KEY])
        self.assertFalse(cli.clean_alone(result))

    def test_a_report_only_the_pairs_original_makes_is_not_a_fault(self) -> None:
        """`script-host-reload`: in the pair only the original plays the preparation."""
        self.prepared_stderr, self.reference_only = OVERFLOW, [OVERFLOW_KEY]
        result = self.run_one()
        self.assertEqual(len(self.pairs), 1)
        self.assertTrue(result["passed"], result)

    def test_a_report_of_the_candidate_fails_though_the_pair_passes(self) -> None:
        """The pair may not repeat it: it reads no preparation game's reports."""
        self.prepared_stderr = OVERFLOW
        result = self.run_one()
        self.assertEqual(len(self.pairs), 1)
        self.assertFalse(result["passed"])
        self.assertIn(f"candidate alone: {OVERFLOW_KEY}", result["problems"])
        self.assertTrue(self.folder().exists())

    def test_a_failed_rust_precondition_is_a_report(self) -> None:
        self.stderr = (
            "unsafe precondition(s) violated: ptr::copy_nonoverlapping requires\n"
        )
        result = self.run_one()
        self.assertFalse(result["passed"])
        self.assertIn("ptr::copy_nonoverlapping", result["problems"][0])

    def test_an_asan_report_is_read_from_its_file(self) -> None:
        def prepare(
            scenario: core.Scenario, job: core.Job, result: core.Result
        ) -> core.Scenario:
            folder = job.out / "one/input/server/sanitizer"
            folder.mkdir(parents=True)
            (folder / "report.7").write_text(
                "==7==ERROR: AddressSanitizer: heap-use-after-free on address 0x1\n"
                "    #0 0x55 in tile::hash ../rust/a.rs:5\n"
            )
            return {**scenario, "save": "candidate.sav"}

        with patch.object(candidate_alone, "prepare_scenario", prepare):
            result = self.run_one()
        self.assertIn("heap-use-after-free", result["problems"][0])

    def test_saveless_scenario_passes_candidate_alone_without_exit_save(self) -> None:
        def prepare(
            scenario: core.Scenario, job: core.Job, result: core.Result
        ) -> core.Scenario:
            return {**scenario, "saveless": True, "save": "candidate.sav"}

        def game_no_save(scenario: core.Scenario, *arguments: object) -> dict[str, Any]:
            folder, desync = cast(Path, arguments[2]), arguments[5]
            folder.mkdir(parents=True)
            (folder / "stderr.log").write_text("")
            return {
                "exit": 0,
                "trace": ["save: exit.sav"] if desync else [],
                "snapshots": [],
            }

        with (
            patch.object(candidate_alone, "prepare_scenario", prepare),
            patch.object(candidate_alone, "run_game", game_no_save),
        ):
            self.assertTrue(self.run_one()["passed"])
        with patch.object(candidate_alone, "prepare_scenario", prepare):
            failed = self.run_one()
        self.assertFalse(failed["passed"])
        self.assertIn("an exit save was written", failed["problems"][0])

    def test_a_failed_game_or_missing_save_fails(self) -> None:
        for code, save, shown in (
            (1, "exit.sav", "candidate exited with 1"),
            ("timeout", "exit.sav", "candidate exited with timeout"),
            (0, "dmp_cmds_1.sav", "an exit save is missing"),
        ):
            with self.subTest(shown):
                self.exit, self.save = code, save
                result = self.run_one()
                self.assertEqual(len(self.pairs), 1)
                self.assertFalse(result["passed"])
                self.assertIn(shown, result["problems"][0])

    def test_a_failed_preparation_is_the_pairs_to_judge(self) -> None:
        self.prepare_error = RuntimeError("needs two games")
        result = self.run_one()
        self.assertEqual(self.games, [])
        self.assertTrue(result["passed"], result)
        self.assertEqual(
            result["candidate_alone"]["unprepared"], ["RuntimeError: needs two games"]
        )
        self.pair_problems = ["snapshots: candidate exited with 1"]
        self.assertFalse(self.run_one()["passed"])

    def test_expected_original_cache_warning_passes_after_pair_fallback(self) -> None:
        """`water-commands` and `ownership-dispatch` emit a known original warning."""
        warning = "warning: infrastructure cache mismatch: company 1"
        self.trace = ["load: water-structures.sav", warning, "save: exit.sav"]
        result = self.run_one()
        self.assertEqual(len(self.pairs), 1)
        self.assertTrue(result["passed"], result["problems"])
        self.assertEqual(
            result["candidate_alone"]["warnings"],
            [f"snapshots: candidate logged {warning!r}"],
        )
        self.assertEqual(result["candidate_alone"]["failures"], [])
        self.assertFalse(cli.clean_alone(result))
        # Without a pair (--memcheck), any cache warning that is not recorded still fails.
        no_pair = self.run_one(pair=False)
        self.assertFalse(no_pair["passed"])
        self.assertIn(warning, no_pair["problems"][0])
        # A missing exit save beside a cache warning is still recorded as a failure.
        self.save = "dmp_cmds_1.sav"
        missing = self.run_one()
        self.assertFalse(missing["passed"])
        self.assertIn("an exit save is missing", missing["problems"][0])

    def test_without_a_pair_only_what_is_recorded_of_the_original_passes(self) -> None:
        warnings = [f"warning: town cache mismatch: town {town}" for town in (3, 20)]
        recorded = f"snapshots: candidate logged {warnings[0]!r}"
        report = "Memcheck InvalidRead in __strlen_avx2"
        other = (
            "Memcheck UninitCondition in kernels::orders::reallocate (orders.rs:372)"
        )
        records = {"one": {recorded: "its site", report: "its site"}}
        with patch.object(memcheck, "ORIGINAL", records):
            self.trace, self.memcheck = [*warnings[:1] * 2, "save: exit.sav"], ""
            stale = f"did not occur, so its record is stale: {report}"
            self.assertEqual(self.run_one(pair=False)["problems"], [stale])
            # A second warning is no part of the recorded one's text.
            self.trace, self.memcheck = [*warnings, "save: exit.sav"], MEMCHECK_XML
            self.assertEqual(
                self.run_one(pair=False)["problems"],
                [f"snapshots: candidate logged {warnings[1]!r}", other],
            )
            self.trace = [warnings[0], "save: exit.sav"]
            self.memcheck = MEMCHECK_XML.replace("UninitCondition", "Leak_Definite")
            result = self.run_one(pair=False)
            self.assertTrue(result["passed"], result["problems"])
            self.assertTrue(cli.clean_alone(result))
            self.assertEqual(
                result["notes"],
                [f"the original does so too: {x}: its site" for x in records["one"]],
            )
            # A run with a pair asks the original itself.
            self.assertEqual(self.run_one()["candidate_alone"]["warnings"], [recorded])

    def test_candidate_only_cache_warning_fails_via_pair(self) -> None:
        warning = "warning: town cache mismatch: town 1"
        self.trace = ["cmd: 1", warning, "save: exit.sav"]
        self.pair_differences = [
            {
                "snapshot": "snapshots/trace",
                "chunk": "",
                "element": "2",
                "field": "line",
                "reference": repr("save: exit.sav"),
                "candidate": repr(warning),
            }
        ]
        result = self.run_one()
        self.assertEqual(len(self.pairs), 1)
        self.assertFalse(result["passed"])
        self.assertEqual(result["differences"], self.pair_differences)

    def test_missing_candidate_command_log_fails_unless_gameless(self) -> None:
        self.trace = []
        failed = self.run_one()
        self.assertEqual(len(self.pairs), 1)
        self.assertFalse(failed["passed"])
        self.assertIn("candidate has no command log", failed["problems"][0])
        gameless = self.run_one(scenario={"name": "one", "gameless": True})
        self.assertTrue(gameless["passed"], gameless["problems"])
        self.assertEqual(self.pairs, [])

    def test_without_a_pair_a_report_fails_with_its_site(self) -> None:
        """`simulate --memcheck`: a game's XML, cut off as a stopped game leaves it."""
        self.assertTrue(self.run_one(pair=False)["passed"])
        self.memcheck = MEMCHECK_XML
        result = self.run_one(pair=False)
        self.assertEqual(self.pairs, [])
        self.assertFalse(result["passed"])
        self.assertEqual(
            result["problems"],
            [
                "Memcheck InvalidRead in __strlen_avx2",
                "Memcheck UninitCondition in kernels::orders::reallocate (orders.rs:372)",
            ],
        )
        self.assertTrue(self.folder().exists())
        self.memcheck, self.prepare_error = "", RuntimeError("no console")
        self.assertEqual(
            self.run_one(pair=False)["problems"], ["RuntimeError: no console"]
        )

    def test_only_the_originals_read_of_a_crashs_save_is_recorded(self) -> None:
        """The record of `saveload-load-errors` must hide no other report (#1656)."""
        name = "saveload-load-errors"
        others = [
            CRASH_REPORT.replace(old, new)
            for old, new in (
                ("0x31", "0x41"),
                ("size 4", "size 2"),
                ("VehsChunkHandler", "StnnChunkHandler"),
                ("crashlog::write_savegame", "session::autosave"),
            )
        ]
        for case, texts, unmatched, reported in (
            ("table-without-header", [CRASH_REPORT], 0, 0),
            # Three of each role, and one of an ordinary save, which names no game.
            ("table-without-header", [CRASH_REPORT, *others], 0, 7),
            # The same read in the crash of another fixture.
            ("riff-size", [CRASH_REPORT], 2, 2),
        ):
            folder = self.out / f"{case}-{len(texts)}"
            for role in ("reference", "candidate"):
                games = (
                    folder / name / "input" / role / case / "load" / memcheck.REPORTS
                )
                games.mkdir(parents=True)
                for number, text in enumerate(texts):
                    (games / f"report.{number}.xml").write_text(text)
            result = cast(core.Result, {"scenario": name, "notes": []})
            found = candidate_alone.reports(folder)
            stale = candidate_alone.settle_recorded(result, [], found)
            with self.subTest(case=case, reports=len(texts)):
                self.assertEqual(len(stale), unmatched)
                self.assertEqual(len(result["notes"]), 2 - unmatched)
                self.assertEqual(len(found.reports), reported, list(found.reports))

    def test_a_game_that_left_no_valgrind_report_is_not_clean(self) -> None:
        def game(scenario: core.Scenario, *arguments: object) -> dict[str, Any]:
            folder, desync = cast(Path, arguments[2]), arguments[5]
            folder.mkdir(parents=True)
            (folder / "stderr.log").write_text("")
            memcheck.command(folder)
            if folder.parent.name == "plain":
                (folder / memcheck.REPORTS / "report.7.xml").write_text("<a></a>")
            return {
                "exit": 0,
                "trace": ["save: exit.sav"] if desync else [],
                "snapshots": [folder / "exit.sav"],
            }

        with patch.object(candidate_alone, "run_game", game):
            result = self.run_one(pair=False)
        self.assertFalse(result["passed"])
        self.assertEqual(
            result["problems"],
            ["Memcheck wrote no report for one/snapshots/candidate"],
        )

    def test_the_option_needs_sanitized_games(self) -> None:
        for sanitize, extra in ((False, []), (True, ["--self"])):
            with (
                self.subTest(sanitize=sanitize),
                patch.object(migration, "SANITIZE", sanitize),
                patch.object(configuration, "_current", configuration.configuration()),
                patch.object(
                    sys, "argv", ["simulate.py", "--candidate-alone", *extra, "--list"]
                ),
                contextlib.redirect_stderr(io.StringIO()) as shown,
                self.assertRaises(SystemExit),
            ):
                cli.main(migration)
            self.assertIn("--candidate-alone requires --sanitize", shown.getvalue())

    def test_memcheck_wraps_each_game_of_the_ordinary_candidate(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            command = memcheck.command(Path(directory))
            self.assertEqual(command[0], "valgrind")
            self.assertIn(f"--xml-file={directory}/memcheck/report.%p.xml", command)
            self.assertTrue((Path(directory) / "memcheck").is_dir())
        for sanitize, extra, found, message in (
            (True, [], True, "runs the ordinary candidate alone"),
            (False, ["--self"], True, "runs the ordinary candidate alone"),
            (False, ["--prepare-aircraft-save"], True, "or fixture preparation"),
            (False, [], False, "needs valgrind on PATH"),
        ):
            with (
                self.subTest(message, sanitize=sanitize),
                patch.object(migration, "SANITIZE", sanitize),
                patch.object(memcheck, "installed", return_value=found),
                patch.object(configuration, "_current", configuration.configuration()),
                patch.object(
                    sys, "argv", ["simulate.py", "--memcheck", *extra, "--list"]
                ),
                contextlib.redirect_stderr(io.StringIO()) as shown,
                self.assertRaises(SystemExit),
            ):
                cli.main(migration)
            self.assertIn(message, shown.getvalue())


class ReportTests(unittest.TestCase):
    def test_ccache_relative_paths_match_between_game_builds(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            reference = root / ".local/reference/openttd"
            roles = {}
            for role, source in (
                ("reference", "../reference/openttd/src/a.cpp"),
                ("candidate", "../src/a.cpp"),
            ):
                run_dir = root / role
                run_dir.mkdir()
                (run_dir / "stdout.log").write_bytes(b"")
                (run_dir / "stderr.log").write_text(
                    f"{source}:3:7: runtime error: shift exponent 64\n"
                    f"    #0 0x5c5 in Foo(int) {source}:3\n\n"
                    "[t] dbg: unchanged\n"
                )
                (run_dir / sanitizers.REPORTS).mkdir()
                (run_dir / sanitizers.REPORTS / "report.42").write_text(
                    "==42==ERROR: AddressSanitizer: heap-buffer-overflow on address 0x1\n"
                    f"    #0 0x55 in Foo(int) {source}:{5 if role == 'reference' else 9}\n"
                )
                with (
                    patch.object(game, "ROOT", root),
                    patch.object(
                        configuration,
                        "_current",
                        configuration.Configuration(
                            migration.COMMON_LOCAL,
                            reference,
                            root / ".local/build-reference-sanitized",
                            root / "build-rust-sanitized",
                            True,
                        ),
                    ),
                ):
                    run = core.read_game({"dir": run_dir})
                self.assertEqual(run["log"], ["dbg: unchanged"])
                roles[role] = run["sanitizer"]
            self.assertEqual(
                sanitizers.compare(roles),
                sanitizers.Comparison(
                    [
                        "ASan heap-buffer-overflow at src/a.cpp in Foo(int)",
                        "UBSan src/a.cpp in Foo(int): shift exponent N",
                    ],
                    [],
                    [],
                ),
            )

    def test_asan_faults_in_different_files_are_not_shared(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            roles = {}
            for role, source in (
                ("reference", "src/a.cpp"),
                ("candidate", "src/b.cpp"),
            ):
                run_dir = root / role
                (run_dir / sanitizers.REPORTS).mkdir(parents=True)
                (run_dir / sanitizers.REPORTS / "report.42").write_text(
                    "==42==ERROR: AddressSanitizer: heap-buffer-overflow on address 0x1\n"
                    f"    #0 0x55 in Read() {root}/{source}:5\n"
                )
                roles[role] = sanitizers.Findings()
                sanitizers.file_findings(run_dir, (root,), roles[role])
            self.assertEqual(
                sanitizers.compare(roles),
                sanitizers.Comparison(
                    [],
                    ["ASan heap-buffer-overflow at src/b.cpp in Read()"],
                    ["ASan heap-buffer-overflow at src/a.cpp in Read()"],
                ),
            )

    def test_log_splitting(self) -> None:
        frame = "    #0 0x5c5 in Foo(int) {}/src/a.cpp:3"
        cases = (
            # A block ends at its closing blank line; game lines on both sides stay.
            (
                ["dbg: x", "{}/src/a.cpp:3:7: runtime error: shift exponent 64", frame]
                + ["", "dbg: y"],
                ["dbg: x", "dbg: y"],
                ["UBSan src/a.cpp in Foo(int): shift exponent N"],
            ),
            # vptr notes and shadow bytes belong to the block; the next line does not.
            (
                ["{}/src/b.cpp:9:1: runtime error: member call on address 0x60b"]
                + ["{}/src/b.cpp:2:7: note: object is of type 'B'", " 00 00 be be"]
                + ["              ^~~~~~~", frame, "dbg: z"],
                ["dbg: z"],
                ["UBSan src/b.cpp in Foo(int): member call on address N"],
            ),
            # The label line of a vptr report belongs to it, and so does the stack below.
            (
                [
                    "{}/src/base_station_base.h:250:10: runtime error: downcast of"
                    " address 0x5120000fcdc0 which does not point to an object of"
                    " type 'Station'",
                    "0x5120000fcdc0: note: object is of type 'Waypoint'",
                    " 00 00 00 00  60 94 60 bb 22 65 00 00  11 00 be be 32 3c 00 00",
                    "              ^~~~~~~~~~~~~~~~~~~~~~~",
                    "              vptr for 'Waypoint'",
                    "    #0 0x6522b8bafdd7 in Station* SpecializedStation<Station, false>"
                    "::Get<WindowNumber>(WindowNumber) {}/src/base_station_base.h:250",
                    "",
                    "dbg: v",
                ],
                ["dbg: v"],
                [
                    "UBSan src/base_station_base.h in Station* SpecializedStation"
                    "<Station, false>::Get<WindowNumber>(WindowNumber): downcast of"
                    " address N which does not point to an object of type 'Station'"
                ],
            ),
            # The summary line is dropped and no report means an unchanged log.
            (
                ["SUMMARY: UndefinedBehaviorSanitizer: undefined-behavior", "dbg: w"],
                ["dbg: w"],
                [],
            ),
        )
        for root in (Path("/work/candidate"), Path("/common/reference/openttd")):
            for lines, kept, keys in cases:
                with self.subTest(root=root, lines=lines):
                    log = [line.replace("{}", str(root)) for line in lines]
                    remaining, findings = sanitizers.split_log(
                        log, (Path("/work/candidate"), root)
                    )
                    self.assertEqual(remaining, kept)
                    self.assertEqual(sorted(findings.reports), keys)

    def test_rust_hash_and_runtime_frames_leave_the_asan_key(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            run_dir = Path(directory)
            (run_dir / sanitizers.REPORTS).mkdir()
            (run_dir / sanitizers.REPORTS / "report.42").write_text(
                "==42==ERROR: AddressSanitizer: heap-buffer-overflow on address 0x1\n"
                "READ of size 4 at 0x1 thread T0\n"
                "    #0 0x7f in memcpy ../../../../src/libsanitizer/asan/x.cpp:1\n"
                "    #1 0x55 in openttd_kernels::town::grow::h0123456789abcdef"
                " rust/town.rs:5\n"
            )
            findings = sanitizers.Findings()
            sanitizers.file_findings(run_dir, (), findings)
            self.assertEqual(
                list(findings.reports),
                [
                    "ASan heap-buffer-overflow at rust/town.rs in openttd_kernels::town::grow"
                ],
            )

    def test_comparison_categories(self) -> None:
        roles = {role: sanitizers.Findings() for role in ("reference", "candidate")}
        for role, key in (
            ("reference", "both"),
            ("candidate", "both"),
            ("candidate", "fault"),
            ("reference", "ported"),
        ):
            roles[role].add(key, key)
        self.assertEqual(
            sanitizers.compare(roles),
            sanitizers.Comparison(["both"], ["fault"], ["ported"]),
        )

    def test_network_waits_are_longer_under_memcheck_alone(self) -> None:
        checked = replace(configuration.configuration(), memcheck=True)
        self.assertEqual(network_protocol.step_limit(7200), 120)
        self.assertEqual(network_protocol.patience(), {})
        with patch.object(configuration, "_current", checked):
            self.assertEqual(network_protocol.step_limit(7200), 1200)
            self.assertEqual(network_protocol.step_limit(600), 600)
            self.assertEqual(network_protocol.patience()["max_init_time"], "32000")

    def test_own_games_wrap_with_memcheck_once(self) -> None:
        from simulation import startup

        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            checked = replace(configuration.configuration(), memcheck=True)
            seen: list[list[str]] = []

            def fake_run(
                command: list[str], **_: object
            ) -> subprocess.CompletedProcess[bytes]:
                seen.append(command)
                return subprocess.CompletedProcess(command, 0, b"", b"")

            def fake_popen(command: list[str], **_: object) -> object:
                seen.append(command)
                return object()

            with (
                patch.object(configuration, "_current", checked),
                patch.object(game.subprocess, "run", side_effect=fake_run),
                patch.object(game.subprocess, "Popen", side_effect=fake_popen),
            ):
                game.run_own_game(["game"], root / "own", cwd=root, env={}, timeout=10)
                game.open_own_game(["game"], root / "open", {})
                game.open_own_game(
                    ["valgrind", "--tool=memcheck", "game"], root / "pre", {}
                )
                inner = game.memcheck_command(["game"], root / "bg", child_reports=True)
                adopter = [sys.executable, "-c", startup.ADOPTER, "exits", *inner]
                game.open_own_game(adopter, root / "bg", {})
            self.assertEqual(seen[0][0], "valgrind")
            self.assertEqual(seen[0][-1], "game")
            self.assertEqual(seen[1][0], "valgrind")
            self.assertEqual(seen[1][-1], "game")
            self.assertEqual(seen[2], ["valgrind", "--tool=memcheck", "game"])
            # Background subreaper wraps the game itself with child reporting enabled.
            self.assertEqual(seen[3][0], sys.executable)
            self.assertEqual(seen[3][4], "valgrind")
            self.assertIn("--child-silent-after-fork=no", seen[3])
            self.assertEqual(seen[3][-1], "game")

            if memcheck.installed() and shutil.which("g++"):
                target = root / "child-bin"
                (root / "child.cpp").write_text(
                    "#include <cstdlib>\n"
                    "#include <unistd.h>\n"
                    "int main() {\n"
                    "  if (fork() == 0) {\n"
                    "    volatile int *p = static_cast<int *>(std::malloc(sizeof(int)));\n"
                    "    std::free(const_cast<int *>(p));\n"
                    "    return *p ? 1 : 0;\n"
                    "  }\n"
                    "  return 0;\n"
                    "}\n"
                )
                subprocess.run(
                    ["g++", "-O0", "-g", str(root / "child.cpp"), "-o", str(target)],
                    check=True,
                )
                run_dir = root / "adopter-run"
                run_dir.mkdir()
                with patch.object(configuration, "_current", checked):
                    wrapped = game.memcheck_command(
                        [str(target)], run_dir, child_reports=True
                    )
                    proc = game.open_own_game(
                        [
                            sys.executable,
                            "-c",
                            startup.ADOPTER,
                            str(run_dir / "exits"),
                            *wrapped,
                        ],
                        run_dir,
                        {},
                        stdin=subprocess.DEVNULL,
                    )
                    proc.communicate(timeout=60)
                self.assertEqual(proc.returncode, 0)
                xmls = sorted((run_dir / memcheck.REPORTS).glob("report.*.xml"))
                self.assertEqual(len(xmls), 2)
                for xml in xmls:
                    exe = Path(
                        memcheck.field(memcheck.field(xml.read_text(), "argv"), "exe")
                    ).name
                    self.assertEqual(exe, target.name)
                found = [key for key, _ in memcheck.reports(run_dir)]
                self.assertTrue(
                    any("InvalidRead" in key for key in found),
                    found,
                )

    def test_paired_sanitized_run_collects_roleless_prepare_reports(self) -> None:
        from simulation import files, scenario_runner

        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            ref_build, cand_build = root / "ref-build", root / "cand-build"
            ref_build.mkdir()
            cand_build.mkdir()
            # A tiny probe executable printing OpenTTD's search path plus a UBSan line.
            probe = cand_build / "openttd-rust"
            probe.write_text(
                f"#!{sys.executable}\n"
                "import sys\n"
                "sys.stderr.write('/home/.openttd/ added as search path\\n')\n"
                f"sys.stderr.write({OVERFLOW!r})\n"
            )
            probe.chmod(0o755)
            sanitized = replace(
                configuration.configuration(),
                sanitize=True,
                reference=root,
                reference_build=ref_build,
                candidate_build=cand_build,
            )

            def prepare(
                scenario: core.Scenario, job: core.Job, _result: core.Result
            ) -> core.Scenario:
                again = job.out / scenario["name"] / "input/no-seed/again"
                # Exercise files.personal_name -> files.start -> run_own_game in a roleless dir.
                self.assertEqual(
                    files.personal_name(again, probe, 30, {}, role="candidate"),
                    "openttd",
                )
                ref_dir = job.out / scenario["name"] / "input/no-seed/replay-game"
                ref_dir.mkdir(parents=True)
                (ref_dir / game.SANITIZER_ROLE).write_text("reference")
                (ref_dir / "stderr.log").write_text("")
                return scenario

            with (
                patch.object(configuration, "_current", sanitized),
                patch.object(scenario_runner, "prepare_scenario", prepare),
            ):
                result = scenario_runner.run_scenario(
                    {
                        "name": "startup-like",
                        "kind": "generate",
                        "ticks": 1,
                        "prepare_only": True,
                    },
                    {
                        "reference": ref_build / "openttd",
                        "candidate": cand_build / "openttd-rust",
                    },
                    {"reference": ref_build, "candidate": cand_build},
                    root / "out",
                    20,
                    30,
                    {},
                )
            self.assertFalse(result["passed"])
            self.assertEqual(
                result["problems"],
                [f"candidate-only sanitizer report: {OVERFLOW_KEY}"],
            )


if __name__ == "__main__":
    unittest.main()
