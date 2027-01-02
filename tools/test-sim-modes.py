#!/usr/bin/env python3
"""Exercise Valgrind selection, platform subsets, sanitizers, and reference stops."""

import contextlib
import io
import json
import os
import subprocess
import sys
import tempfile
import unittest
import unittest.mock
from collections.abc import Callable
from pathlib import Path
from types import SimpleNamespace
from typing import Any, cast
from unittest.mock import patch

from simulation import (
    cli as simulation_cli,
)
from simulation import (
    console_settings,
    platform_subset,
    reference_stops,
    registry,
    sanitizers,
    scenario_runner,
)
from simulation import core as simulate
from simulation import (
    game as game_module,
)
from simulation import instructions as ir
from simulation import models as simulate_models

import migration

simulate.scenario_modules()


class ValgrindTests(unittest.TestCase):
    def test_a_missing_valgrind_or_tool_is_named(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            host = root / "bin/valgrind"
            with patch.object(migration, "COMMON_LOCAL", root / "local"):
                for found, reason in (
                    (None, "valgrind is not installed"),
                    (str(host), "has no Callgrind tool"),
                ):
                    with (
                        patch.object(ir.shutil, "which", return_value=found),
                        self.assertRaisesRegex(RuntimeError, reason),
                    ):
                        ir.select_valgrind({})
                (root / "lib/valgrind").mkdir(parents=True)
                (root / "lib/valgrind/callgrind-amd64-linux").touch()
                env: dict[str, str] = {}
                with patch.object(ir.shutil, "which", return_value=str(host)):
                    self.assertEqual(ir.select_valgrind(env), host)
                self.assertEqual(env["VALGRIND_LIB"], str(root / "lib/valgrind"))


class PlatformSubsetTests(unittest.TestCase):
    def test_generation_requires_no_jobs_before_and_after_initialization(self) -> None:
        for recalc_time, jobs in (
            (0, {}),
            (18000, {}),
            (18000, {0: {"join_date": 999999}}),
        ):
            with (
                self.subTest(recalc_time=recalc_time, jobs=jobs),
                patch.object(platform_subset.core, "read_save", return_value={}),
                patch.object(
                    platform_subset.core,
                    "rows",
                    side_effect=lambda _state, chunk, recalc_time=recalc_time, jobs=jobs: (
                        {
                            "PATS": {0: {"linkgraph.recalc_time": recalc_time}},
                            "DATE": {0: {"economy_date": 0}},
                            "LGRJ": jobs,
                        }[chunk]
                    ),
                ),
            ):
                case = cast(
                    platform_subset.Scenario, {"kind": "generate", "ticks": 56388}
                )
                run = cast(simulate.Run, {"snapshots": [Path("checkpoint.sav")]})
                if jobs:
                    with self.assertRaisesRegex(ValueError, "unexpectedly has"):
                        platform_subset.check_no_join(case, run)
                else:
                    platform_subset.check_no_join(case, run)

    def test_prepared_inputs_are_identical_and_reject_a_due_join(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            first = platform_subset.scenarios(root / "one")
            second = platform_subset.scenarios(root / "two")
            for a, b in zip(first, second, strict=True):
                self.assertEqual(a["ticks"], 56388)
                self.assertEqual(a["settings"]["gui"]["threaded_saves"], "false")
                if a["kind"] != "save":
                    continue
                source = Path(a["save"])
                self.assertEqual(source.read_bytes(), Path(b["save"]).read_bytes())
                platform_subset.check_no_join(
                    a, cast(simulate.Run, {"snapshots": [source]})
                )
                jobs = simulate.rows(source, "LGRJ")
                target = root / "due.sav"
                simulate.patch(
                    source,
                    target,
                    {"LGRJ": {next(iter(jobs)): {"join_date": a["platform_end_date"]}}},
                )
                with self.assertRaisesRegex(ValueError, "join due"):
                    platform_subset.check_no_join(
                        a, cast(simulate.Run, {"snapshots": [target]})
                    )

    def test_stored_capture_requires_every_record_and_snapshot(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            value = platform_subset.identity()
            for name in platform_subset.NAMES:
                for mode, _ in platform_subset.MODES:
                    key = f"{name}/{mode}"
                    folder = root / "captures" / key
                    (folder / "save/autosave").mkdir(parents=True)
                    (folder / "stdout.log").write_bytes(b"")
                    (folder / "stderr.log").write_bytes(b"")
                    (folder / "save/autosave/exit.sav").write_bytes(b"snapshot")
                    value["captures"][key] = {
                        "exit": 0,
                        "seconds": 1.0,
                        "command": [],
                        "snapshots": ["exit.sav"],
                    }
            manifest = root / "bundle.json"
            manifest.write_text(json.dumps(value))
            self.assertEqual(platform_subset.load_bundle(root), value)
            first = next(iter(value["captures"]))
            (root / "captures" / first / "save/autosave/exit.sav").unlink()
            with self.assertRaisesRegex(ValueError, "Missing or failed"):
                platform_subset.load_bundle(root)
            value["captures"].pop(first)
            manifest.write_text(json.dumps(value))
            with self.assertRaisesRegex(ValueError, "omitted"):
                platform_subset.load_bundle(root)

    def test_only_the_linux_half_reads_the_originals_settings_tables(self) -> None:
        """#1665: the Windows host has no original sources, and the Linux half
        has checked the same scenarios' console lines."""
        case = {
            "name": "play",
            "kind": "generate",
            "console": ["setting difficulty.disasters 1"],
        }
        started: list[str] = []

        def run_game(
            scenario: simulate.Scenario,
            executable: Path,
            build: Path,
            run_dir: Path,
            *arguments: object,
            **options: object,
        ) -> object:
            game_module.prepare_run_dir(scenario, build, run_dir)
            started.append(run_dir.name)
            return {"exit": 0, "seconds": 1.0, "command": [], "snapshots": []}

        def run_scenario(
            scenario: simulate.Scenario,
            binaries: dict[str, Path],
            builds: dict[str, Path],
            out: Path,
            *arguments: object,
            game_runner: Callable[..., object],
            **options: object,
        ) -> dict[str, object]:
            game_runner(
                scenario,
                binaries["candidate"],
                builds["candidate"],
                out / "candidate",
                1,
                {},
                False,
                isolate=False,
            )
            return {"passed": True, "plain_speed": None}

        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "bundle/opengfx").mkdir(parents=True)

            def copy_runtime(*arguments: object, **options: object) -> Path:
                (root / "output/runtime/baseset").mkdir(parents=True)
                return root / "output/runtime/openttd"

            bundle = {**platform_subset.identity(), "captures": {}, "input_hashes": {}}
            for target, name, value in (
                (platform_subset, "load_bundle", lambda folder: bundle),
                (platform_subset, "NAMES", ("play",)),
                (platform_subset.core, "scenario_list", lambda soak: [case]),
                (platform_subset, "with_console", lambda executable: executable),
                (platform_subset, "check_no_join", lambda case, run: None),
                (platform_subset.core, "copy_runtime", copy_runtime),
                (platform_subset.core, "run_game", run_game),
                (platform_subset.core, "run_scenario", run_scenario),
                (game_module, "hook_modules", lambda scenario, hook: []),
                (game_module, "write_config", lambda *arguments: None),
                (
                    console_settings,
                    "configuration",
                    lambda: SimpleNamespace(reference=root / "absent"),
                ),
            ):
                patcher = patch.object(target, name, value)
                patcher.start()
                self.addCleanup(patcher.stop)
            arguments = ["--output", str(root / "output")]
            self.assertEqual(
                platform_subset.main(
                    [
                        *arguments,
                        *("--stored-reference", str(root / "bundle")),
                        *("--candidate", str(root / "openttd.exe")),
                    ]
                ),
                0,
            )
            self.assertEqual(started, ["candidate"])
            with self.assertRaisesRegex(RuntimeError, "no settings tables"):
                game_module.prepare_run_dir(
                    cast(simulate.Scenario, {**case, "console_checked": False}),
                    root,
                    root / "linux",
                )


class SanitizedLaunchTests(unittest.TestCase):
    """#1241: sanitized games' stack, protocol games' options and the Rust
    evidence tests' build."""

    @unittest.skipUnless(sys.platform == "linux", "Linux child resource policy")
    def test_the_launcher_raises_a_sanitized_games_stack(self) -> None:
        import resource

        _, hard = resource.getrlimit(resource.RLIMIT_STACK)
        before = resource.getrlimit(resource.RLIMIT_STACK)
        wanted = 1 << 30 if hard == resource.RLIM_INFINITY else min(1 << 30, hard)
        for options, expected in (
            ({"ASAN_OPTIONS": "detect_leaks=0"}, wanted),
            ({}, before[0]),
        ):
            env = {k: v for k, v in os.environ.items() if k != "ASAN_OPTIONS"} | options
            with self.subTest(options=options):
                result = subprocess.run(
                    [
                        sys.executable,
                        str(simulate.ROOT / "tools/simulation/game_launcher.py"),
                        sys.executable,
                        "-c",
                        "import resource; print(resource.getrlimit(resource.RLIMIT_STACK)[0])",
                    ],
                    capture_output=True,
                    text=True,
                    env=env,
                    check=False,
                )
                if os.geteuid() == 0:
                    self.skipTest("the launcher refuses to run as root")
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(int(result.stdout), expected)
        self.assertEqual(resource.getrlimit(resource.RLIMIT_STACK), before)

    def popen(self, environments: list[dict[str, str]]) -> Callable[..., Any]:
        def start(command: list[str], **options: object) -> SimpleNamespace:
            environments.append(cast(dict[str, str], options["env"]))
            return SimpleNamespace(stdout=io.StringIO(""))

        return start

    def test_protocol_games_turn_leak_detection_off_when_sanitized(self) -> None:
        from simulation import admin_protocol, network_protocol

        with tempfile.TemporaryDirectory() as scratch:
            out = Path(scratch)
            for sanitize in (True, False):
                environments: list[dict[str, str]] = []
                with (
                    self.subTest(sanitize=sanitize),
                    patch.object(game_module, "sanitized", return_value=sanitize),
                    patch.object(subprocess, "Popen", self.popen(environments)),
                    patch.object(
                        network_protocol.core,
                        "rows",
                        return_value=[{"tick_counter": 1}],
                    ),
                ):
                    folder = out / f"admin-{sanitize}"
                    folder.mkdir()
                    admin_protocol.launch(out / "openttd", folder, [], 10, {})
                    peer = network_protocol.start(
                        out / "openttd",
                        out / f"client-{sanitize}",
                        out / "source.sav",
                        "127.0.0.1",
                        1,
                        "client",
                        10,
                        {},
                    )
                    # It writes its log to the folder, which goes at the end.
                    peer.reader.join()
                    self.assertEqual(len(environments), 2)
                    for env in environments:
                        if sanitize:
                            self.assertIn("detect_leaks=0", env["ASAN_OPTIONS"])
                        else:
                            self.assertNotIn("ASAN_OPTIONS", env)


ASAN_STOP = """=================================================================
==75306==ERROR: AddressSanitizer: stack-use-after-scope on address 0x73ec7f538984 at pc 0x5848240ea3b3 bp 0x7fff7cfea500 sp 0x7fff7cfea4f0
READ of size 2 at 0x73ec7f538984 thread T0
    #0 0x5848240ea3b2 in OrthogonalTileIterator::OrthogonalTileIterator(OrthogonalTileArea const&) ../reference/openttd/src/tilearea_type.h:179
    #1 0x584828c574e2 in OrthogonalTileArea::begin() const ../reference/openttd/src/tilearea.cpp:155
    #2 0x584828fd65f2 in PlaceTreeGroupAroundTile(StrongType::Typedef<unsigned int, TileIndexTag, StrongType::Compare, StrongType::Integer, StrongType::Compatible<int>, StrongType::Compatible<long> >, TreeType, unsigned int, unsigned int, bool) ../reference/openttd/src/tree_cmd.cpp:455
    #3 0x5848295edffe in PlaceTreeProc(StrongType::Typedef<unsigned int, TileIndexTag>) ../reference/openttd/src/tree_gui.cpp:137
"""
ASSERTION_STOP = (
    "  Crash:\n    Reason: Assertion failed at line 164 of"
    " ../reference/openttd/src/core/pool_type.hpp: index < this->first_unused\n"
)


# The end of the log of `town-data-import` in each game: the original's ID was a town's.
TOWN_LOG = (
    "TOWN data missing.json 0 0 1 4124395101 4171005426 12345 12345\n"
    "TOWN data-error 1 Could not find valid location to found 1 town. / \n"
    "TOWN data empty-spiral.json 0 0 1 4124395101 4171005426 12345 12345\n"
)
TOWN_RAN_ON = (
    "TOWN data missing.json 0 0 1 4124395101 4171005426 12345 12345\n"
    "TOWN data empty-spiral.json 0 0 0 123852756 2901388326 12345 12345\n"
)


# No active scenario has a recorded stop now, so the tests record these two.
ASAN_RECORD = sanitizers.ReferenceStop(
    site="PlaceTreeGroupAroundTile (src/tree_cmd.cpp)",
    reason="a range for over an area returned by reference from an ended temporary",
    kind="stack-use-after-scope",
    function="PlaceTreeGroupAroundTile",
    exit=1,
)
TOWN_DATA_RECORD = sanitizers.ReferenceStop(
    site="LoadTownData (src/genworld.cpp)",
    reason="reads an uninitialized town ID when a spiral lies outside the map",
    line="Reason: Assertion failed at line 164 of src/core/pool_type.hpp:"
    " index < this->first_unused",
    exit=2,
    ran_on=r"TOWN data missing\.json 0 0 1 (\d+ \d+) 12345 12345\n"
    r"(?P<error>TOWN data empty-spiral\.json 0 0 0 (?!\1 )\d+ \d+ 12345 12345)",
)


PREPARE_RUN_DIR = game_module.prepare_run_dir
WRITE_CONFIG = game_module.write_config


class ReferenceStopTests(unittest.TestCase):
    """#1241: a sanitized reference its own memory error stops is a recorded
    reference stop, and the candidate then runs the scenario in both roles.
    The proofs are copied from #893's kept logs."""

    def setUp(self) -> None:
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        records = patch.dict(
            sanitizers.REFERENCE_STOPS,
            {
                "asan-stop": ASAN_RECORD,
                "asan-stop-reload": ASAN_RECORD,
                "town-data-import": TOWN_DATA_RECORD,
            },
        )
        records.start()
        self.addCleanup(records.stop)
        self.out = Path(scratch.name)
        self.binaries: dict[str, Path] = {
            role: self.out / "bin" / role for role in simulate.ROLES
        }
        self.builds: dict[str, Path] = {
            role: self.out / f"{role}-runtime" for role in simulate.ROLES
        }
        for build in self.builds.values():
            build.mkdir()
        # Where the reference stops ("final", "preparation" or None), with
        # which proof and status, and the faults of the other games.
        self.stop: str | None = "final"
        self.proof = "asan"
        # The games' stderr.log, and whether the scenario's check refuses the reference's.
        self.logs: dict[str, str] = {}
        # None gives each stop's own exit.
        self.proof_status: int | str | None = None
        self.candidate_fault: str | None = None
        self.second_fault: str | None = None
        self.preparation = False
        self.reference_fails_final = False
        for target, name, value in (
            (reference_stops, "sanitized", lambda: True),
            (game_module, "sanitized", lambda: False),
            (game_module, "hook_modules", self.hooks),
            (scenario_runner, "hook_modules", self.hooks),
            (registry, "scenario_modules", lambda: []),
            (scenario_runner, "save_moment", lambda path: (1, 0, 74)),
            (scenario_runner, "compare_saves", lambda *args: []),
            (game_module.subprocess, "run", self.game),
            (game_module, "prepare_run_dir", self.prepare_run_dir),
            (game_module, "write_config", self.write_config),
            (game_module, "read_game", self.read),
        ):
            patcher = patch.object(target, name, value)
            patcher.start()
            self.addCleanup(patcher.stop)

    def hooks(self, scenario: simulate.Scenario, hook: str) -> list[Any]:
        def prepare(
            scenario: simulate.Scenario, job: simulate.Job, result: simulate.Result
        ) -> simulate.Scenario:
            if self.preparation:
                runs = job.capture_pair(
                    scenario, job.binaries, job.out / scenario["name"] / "input"
                )
                if any(run["exit"] for run in runs.values()):
                    raise RuntimeError("missing landscape command output")
            return scenario

        def check(
            scenario: simulate.Scenario,
            run: simulate.Run,
            mode: str,
            role: str,
            result: simulate.Result,
        ) -> None:
            game_module.branch_witnesses(scenario, run, role, "stop", ["branch"])
            if self.logs and "reference-stops" not in run["dir"].parts:
                if (run["dir"] / "stderr.log").read_text() != TOWN_LOG:
                    raise RuntimeError("town data empty-spiral.json")

        module = SimpleNamespace(prepare=prepare, check=check)
        return [module] if hasattr(module, hook) else []

    def game(
        self, command: list[str], **options: object
    ) -> subprocess.CompletedProcess[str]:
        """One game: its exit status and files, by its role, stage and pass."""
        out = cast(io.BufferedWriter, options["stdout"])
        folder = Path(out.name).parent
        env = cast(dict[str, str], options["env"])
        role = Path(command[2]).name
        stage = "preparation" if "input" in folder.parts else "final"
        cast(io.BufferedWriter, options["stderr"]).write(
            self.logs.get(role, "").encode()
        )
        if simulate_models.CANDIDATE_BOTH in env:
            code = self.second_game(folder, stage)
        elif role == "reference":
            code = self.reference_game(folder, stage, out)
        else:
            code = self.candidate_game(folder)
        if "OPENTTD_WITNESS" in env and self.second_fault != "counter":
            (folder / "branch-witnesses.json").write_text('{"stop.branch": 1}')
        return subprocess.CompletedProcess(command, code)

    @staticmethod
    def report(folder: Path, name: str, text: str) -> None:
        (folder / "sanitizer").mkdir(exist_ok=True)
        (folder / "sanitizer" / name).write_text(text)

    def reference_game(self, folder: Path, stage: str, out: io.BufferedWriter) -> int:
        """The first pass's reference: it stops where the record says."""
        if stage != self.stop:
            return int(stage == "final" and self.reference_fails_final)
        if self.proof == "asan":
            self.report(folder, "report.75306", ASAN_STOP)
        elif self.proof == "assertion":
            out.write(ASSERTION_STOP.encode())
        if self.proof_status == "timeout":
            # The harness kills the game with its proof already written.
            raise subprocess.TimeoutExpired("openttd", 10)
        if self.proof_status is None:
            return sanitizers.REFERENCE_STOPS[self.name].exit
        return int(self.proof_status)

    def candidate_game(self, folder: Path) -> int:
        """The first pass's candidate, clean unless a fault is set."""
        if self.candidate_fault == "report":
            self.report(folder, "report.1", "==1==ERROR: x")
        if self.candidate_fault == "launch":
            raise OSError("exec format error")
        return int(self.candidate_fault == "exit")

    def second_game(self, folder: Path, stage: str) -> int:
        """A second-pass game: the candidate, in either role."""
        if self.second_fault == f"report {stage}":
            self.report(folder, "report.2", "==2==ERROR: y")
        return int(self.second_fault == "exit" and stage == "final")

    def candidate_setup(self, build: Path, fault: str) -> None:
        """A first-pass candidate game whose setup fails at `fault`."""
        if self.candidate_fault == fault and build == self.builds["candidate"]:
            raise RuntimeError(f"candidate {fault} failed")

    def prepare_run_dir(
        self, scenario: simulate.Scenario, build: Path, run_dir: Path
    ) -> None:
        if "reference-stops" not in run_dir.parts:
            self.candidate_setup(build, "folder")
        PREPARE_RUN_DIR(scenario, build, run_dir)

    def write_config(
        self, scenario: simulate.Scenario, build: Path, run_dir: Path
    ) -> None:
        if "reference-stops" not in run_dir.parts:
            self.candidate_setup(build, "config")
        WRITE_CONFIG(scenario, build, run_dir)

    def read(self, executed: simulate.Executed) -> simulate.Run:
        folder = executed["dir"]
        desync = self.second_fault == "desync" and "reference-stops" in folder.parts
        trace = ["save: exit.sav"]
        if desync:
            trace.append("warning: infrastructure cache mismatch: company 1")
        return simulate.Run(
            **executed,
            snapshots=[folder / "exit.sav"],
            log=[],
            trace=trace,
            stdout=b"",
            sanitizer=None,
        )

    def run_stop(self, name: str = "asan-stop") -> simulate.Result:
        self.name = name
        scenario = {
            "name": name,
            "kind": "play",
            "seed": 1,
            "ticks": 74,
            "short_checkpoint": True,
        }
        with contextlib.redirect_stdout(io.StringIO()):
            return reference_stops.run(
                scenario_runner.run_scenario,
                cast(simulate.Scenario, scenario),
                self.binaries,
                self.builds,
                self.out / "runs",
                20,
                10,
                {},
            )

    def test_a_proven_stop_runs_the_candidate_in_both_roles(self) -> None:
        for name, proof, preparation in (
            ("asan-stop", "asan", False),
            ("asan-stop-reload", "asan", True),
            ("town-data-import", "assertion", False),
        ):
            with self.subTest(name=name):
                self.proof, self.preparation = proof, preparation
                self.stop = "preparation" if preparation else "final"
                result = self.run_stop(name)
                self.assertTrue(result["passed"], result["problems"])
                self.assertEqual(
                    result["reference_stop"],
                    {
                        "site": sanitizers.REFERENCE_STOPS[name].site,
                        "reason": sanitizers.REFERENCE_STOPS[name].reason,
                    },
                )
                self.assertFalse((self.out / "runs" / name).exists())
                self.assertFalse((self.out / "runs/reference-stops" / name).exists())

    def test_a_reference_that_its_error_let_run_on_needs_its_own_proof(self) -> None:
        """The other outcome of `LoadTownData`'s read, copied from #1657's kept logs."""
        self.stop, name = None, "town-data-import"
        self.logs = {"reference": TOWN_RAN_ON, "candidate": TOWN_LOG}
        result = self.run_stop(name)
        self.assertTrue(result["passed"], result["problems"])
        self.assertIn("reference_stop", result)
        same_state = TOWN_RAN_ON.replace(
            "123852756 2901388326", "4124395101 4171005426"
        )
        for log, shown in (
            # The town grew without a random number, another count, or no such line.
            (same_state, "not proven"),
            (
                TOWN_RAN_ON.replace("spiral.json 0 0 0", "spiral.json 1 0 0"),
                "not proven",
            ),
            ("TOWN data missing.json 0 0 1 1 2 12345 12345\n", "not proven"),
            ("TOWN data x.json\n" + TOWN_RAN_ON, "the candidate differ before"),
            # The random state after the last input that the error does not touch.
            (
                TOWN_RAN_ON.replace("4124395101", "4124395102"),
                "candidate differ before",
            ),
            # The reference behaves as the candidate does.
            (TOWN_LOG, "the record is stale"),
        ):
            with self.subTest(log=log):
                self.logs["reference"] = log
                self.failed(shown, name=name)
        self.logs["reference"], self.reference_fails_final = TOWN_RAN_ON, True
        self.failed("nor its other outcome with exit 0", name=name)

    def failed(self, *contains: str, name: str = "asan-stop") -> None:
        result = self.run_stop(name)
        self.assertFalse(result["passed"])
        self.assertNotIn("reference_stop", result)
        shown = "\n".join(result["problems"])
        for text in contains:
            self.assertIn(text, shown)

    def test_a_stop_without_its_proof_or_beside_a_failed_candidate_fails(self) -> None:
        # The proof's own game ended well; the reference failed elsewhere.
        self.proof_status, self.stop, self.preparation = 0, "preparation", True
        self.reference_fails_final = True
        self.failed("not proven", "reference exited with 1")
        self.stop, self.preparation, self.reference_fails_final = "final", False, False
        self.proof_status, self.proof = None, "none"
        self.failed("not proven", "reference exited with 1")
        self.proof = "asan"
        # The harness's timeout and an outside kill are not the recorded stop.
        self.proof_status = "timeout"
        self.failed("not proven", "reference exited with timeout")
        self.proof_status = -9
        self.failed("not proven", "reference exited with -9")
        self.proof_status = None
        for fault, shown in (
            ("exit", "candidate game snapshots/candidate exited with 1"),
            ("report", "candidate game snapshots/candidate left report.1"),
            (
                "launch",
                "candidate game snapshots/candidate did not complete its launch",
            ),
            (
                "config",
                "candidate game snapshots/candidate did not complete its launch",
            ),
            ("folder", "no candidate game ran beside snapshots/reference"),
        ):
            with self.subTest(fault=fault):
                self.candidate_fault = fault
                # The second pass would pass, but the first pass decides.
                self.failed(shown)

    def test_a_stop_that_did_not_occur_is_stale(self) -> None:
        self.stop = None
        self.failed("did not occur: the record is stale")

    def test_the_second_pass_must_be_clean(self) -> None:
        for fault, shown in (
            ("report final", "sanitizer report snapshots/candidate/sanitizer/report.2"),
            (
                "report preparation",
                "sanitizer report input/reference/capture/sanitizer",
            ),
            ("exit", "snapshots: candidate exited with 1"),
            ("desync", "logged 'warning: infrastructure cache mismatch: company 1'"),
            ("counter", "candidate wrote no branch-witnesses.json"),
        ):
            with self.subTest(fault=fault):
                self.second_fault = fault
                self.preparation = fault == "report preparation"
                result = self.run_stop()
                self.assertFalse(result["passed"])
                self.assertIn("reference_stop", result)
                self.assertIn(shown, "\n".join(result["problems"]))

    def test_the_second_pass_links_both_adapters_from_the_candidate_tree(self) -> None:
        from simulation import console_adapter

        linked: list[Path] = []
        trees = {
            "REFERENCE_BUILD": self.out / "ref",
            "CANDIDATE_BUILD": self.out / "cand",
        }

        def build(native: Path, target: Path, env: dict[str, str]) -> Path:
            linked.append(native)
            target.mkdir(parents=True)
            (target / "openttd-towns").write_text(native.name)
            return target / "openttd-towns"

        same: dict[str, Path] = {
            role: self.binaries["candidate"] for role in simulate.ROLES
        }
        with (
            patch.object(migration, "REFERENCE_BUILD", trees["REFERENCE_BUILD"]),
            patch.object(migration, "CANDIDATE_BUILD", trees["CANDIDATE_BUILD"]),
            patch.object(
                migration, "reference_lock", lambda shared: contextlib.nullcontext()
            ),
            patch.object(
                migration,
                "candidate_lock",
                lambda tree, shared: contextlib.nullcontext(),
            ),
        ):
            for env, expected in (
                ({simulate_models.CANDIDATE_BOTH: "1"}, [trees["CANDIDATE_BUILD"]] * 2),
                ({}, [trees["REFERENCE_BUILD"]] * 2),
            ):
                linked.clear()
                run = self.out / f"run-{len(env)}"
                builds: dict[str, Path] = {
                    role: run / f"{role}-runtime" for role in simulate.ROLES
                }
                console_adapter.prepared_console(
                    "towns", build, same, builds, run / "scenario", env
                )
                self.assertEqual(linked, expected)

    def test_the_summary_counts_reference_stops_apart(self) -> None:
        result = {"passed": True, "snapshots": 1, "scenario": "a"}
        stopped = dict(
            result, scenario="b", reference_stop={"site": "S", "reason": "r"}
        )
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            simulation_cli.summary(
                {"results": [result, stopped], "seconds": 1, "passed": True}, self.out
            )
        self.assertIn(
            "Simulation: 1/2 scenarios equal, 1 reference stops", output.getvalue()
        )
        self.assertEqual(
            simulation_cli.sanitizer_summary([result, stopped])["reference_stops"],
            {"S": ["b"]},
        )


class WrappedSymbols(unittest.TestCase):
    def test_a_wrap_that_the_adapter_does_not_define_is_refused(self) -> None:
        """`town-house-definitions-reload` jumped to 0 through such a wrap of a weak symbol."""
        from simulation import console_adapter

        names = "0000000000000000 T __wrap_connect\n0000000000000010 T main\n"
        with patch.object(
            console_adapter.subprocess, "check_output", return_value=names
        ):
            console_adapter.require_wrappers(Path("a.o"), ("connect",))
            with self.assertRaisesRegex(RuntimeError, "not define: .'sendto'"):
                console_adapter.require_wrappers(Path("a.o"), ("connect", "sendto"))


if __name__ == "__main__":
    unittest.main()
