#!/usr/bin/env python3
"""Check threaded witness failures and TSan conflict identity/control handling (#506)."""

import os
import re
import subprocess
import tempfile
import unittest
from pathlib import Path
from typing import cast
from unittest.mock import patch

from simulation import core, game, sanitizers, thread_sanitizer, threaded

import migration

CONTROL = r"""
#include <atomic>
#include <mutex>
#include <thread>
volatile int state = 0;
std::atomic<bool> ready{false};
std::mutex lock;
void worker()
{
    while (!ready.load(std::memory_order_relaxed)) {}
    for (int i = 0; i < 1000; ++i) {
#ifdef LOCKED
        std::lock_guard<std::mutex> guard(lock);
#endif
        state = state + 1;
    }
}
int main()
{
    std::thread a(worker), b(worker);
    ready.store(true, std::memory_order_relaxed);
    a.join(); b.join();
}
"""


def report(root: Path, other: str = "Pause", global_name: str = "_pause_mode") -> str:
    return (
        "==================\nWARNING: ThreadSanitizer: data race (pid=42)\n"
        "  Read of size 1 at 0x123 by main thread:\n"
        f"    #0 GetGameInterval() {root}/src/video.cpp:12 (openttd+0x1)\n\n"
        "  Previous write of size 1 at 0x123 by thread T2:\n"
        f"    #0 {other}() {root}/src/command.cpp:22 (openttd+0x2)\n\n"
        f"  Location is global '{global_name}' of size 1 at 0x123 (openttd+0x3)\n\n"
        "SUMMARY: ThreadSanitizer: data race\n==================\n"
        "ThreadSanitizer: reported 1 warnings\n"
    )


# What the adapter logs of threads, copied from a run of `simulate --threaded`.
STARTED_THREADS = [
    "THREAD506 started ottd:http",
    "THREAD506 started ottd:game",
    "THREAD506 started ottd:linkgraph",
]


class ThreadedTests(unittest.TestCase):
    def test_reports_keep_actual_roles_in_same_build_pairs(self) -> None:
        reference, candidate = sanitizers.Findings(), sanitizers.Findings()
        # A reference repeat's second slot is still the original executable.
        reference.add("original-repeat-only", "full original report")
        reference.add("shared", "original shared report")
        candidate.add("shared", "candidate shared report")
        candidate.add("candidate-only", "full candidate report")
        result: threaded.Result = {
            "scenario": "paired",
            "passed": True,
            "seconds": 0,
            "problems": [],
            "differences": [],
            "sanitizer": {},
        }
        threaded.finish_reports(
            result, {"reference": reference, "candidate": candidate}
        )
        self.assertEqual(result["sanitizer"]["original"], ["shared"])
        self.assertEqual(
            result["sanitizer"]["reference_only"], ["original-repeat-only"]
        )
        self.assertEqual(result["sanitizer"]["candidate_only"], ["candidate-only"])
        self.assertEqual(
            result["problems"], ["candidate-only sanitizer report: candidate-only"]
        )
        self.assertFalse(result["passed"])

    def test_library_atomic_race_allocation_and_lock_order(self) -> None:
        race = (
            "==================\nWARNING: ThreadSanitizer: data race (pid=42)\n"
            "  Write of size 1 at 0x123 by main thread (mutexes: write M0):\n"
            "    #0 pthread_mutex_destroy ../../src/libsanitizer/tsan/a.cpp:3 (libtsan.so+0x1)\n"
            "    #1 <null> <null> (libgallium.so+0x123)\n\n"
            "  Previous atomic read of size 1 at 0x123 by thread T8:\n"
            "    #0 pthread_mutex_lock ../../src/libsanitizer/tsan/a.cpp:4 (libtsan.so+0x2)\n"
            "    #1 <null> <null> (libgallium.so+0x456)\n\n"
            "  Location is heap block of size 120 at 0x120 allocated by main thread:\n"
            "    #0 calloc ../../src/libsanitizer/tsan/a.cpp:5 (libtsan.so+0x3)\n"
            "    #1 <null> <null> (libgallium.so+0x789)\n\n"
            "SUMMARY: ThreadSanitizer: data race\n==================\n"
        )
        lock = (
            "==================\nWARNING: ThreadSanitizer: lock-order-inversion (potential deadlock) (pid=42)\n"
            "  Cycle in lock order graph: M0 (0x123) => M1 (0x456) => M0\n\n"
            "  Mutex M1 acquired here while holding mutex M0 in main thread:\n"
            "    #0 <null> <null> (libdbus.so+0x111)\n\n"
            "  Mutex M0 acquired here while holding mutex M1 in main thread:\n"
            "    #0 <null> <null> (libdbus.so+0x222)\n\n"
            "SUMMARY: ThreadSanitizer: lock-order-inversion (potential deadlock)\n==================\n"
        )
        text = race + lock + "ThreadSanitizer: reported 2 warnings\n"
        with tempfile.TemporaryDirectory() as directory:
            run = Path(directory)
            folder = run / sanitizers.REPORTS
            folder.mkdir()
            path = folder / "report.42"
            path.write_text(text)
            original = thread_sanitizer.findings(run, (), ())
            self.assertEqual(len(original.reports), 2)
            path.write_text(
                text.replace("at 0x123", "at 0xabc")
                .replace("at 0x120", "at 0xdef")
                .replace("T8", "T99")
                .replace("pid=42", "pid=99")
                .replace("M0", "M9")
                .replace("M1", "M8")
            )
            self.assertEqual(
                original.reports.keys(),
                thread_sanitizer.findings(run, (), ()).reports.keys(),
            )
            for old, new in (
                ("libgallium.so+0x456", "libgallium.so+0x999"),
                ("libgallium.so+0x789", "libgallium.so+0x999"),
                ("libdbus.so+0x222", "libdbus.so+0x999"),
            ):
                path.write_text(text.replace(old, new))
                changed = thread_sanitizer.findings(run, (), ())
                self.assertEqual(
                    len(
                        sanitizers.compare(
                            {"reference": original, "candidate": changed}
                        ).candidate_only
                    ),
                    1,
                )

    def test_lock_cycle_preserves_directed_stack_order(self) -> None:
        def lock_report(offsets: tuple[str, ...]) -> str:
            nodes = [f"M{i}" for i in range(len(offsets))]
            cycle = " => ".join(f"{node} (0x123)" for node in nodes) + " => M0"
            stacks = "".join(
                f"  Mutex {nodes[(i + 1) % len(nodes)]} acquired here while holding mutex {node} in main thread:\n"
                f"    #0 <null> <null> (libfixture.so+{offset})\n\n"
                for i, (node, offset) in enumerate(zip(nodes, offsets, strict=True))
            )
            return (
                "==================\nWARNING: ThreadSanitizer: lock-order-inversion (potential deadlock) (pid=42)\n"
                f"  Cycle in lock order graph: {cycle}\n\n{stacks}"
                "SUMMARY: ThreadSanitizer: lock-order-inversion (potential deadlock)\n"
                "==================\nThreadSanitizer: reported 1 warnings\n"
            )

        with tempfile.TemporaryDirectory() as directory:
            run = Path(directory)
            (run / sanitizers.REPORTS).mkdir()
            path = run / sanitizers.REPORTS / "report.42"
            path.write_text(lock_report(("0xa", "0xb", "0xc")))
            original = thread_sanitizer.findings(run, (), ())
            for offsets, equal in (
                (("0xb", "0xc", "0xa"), True),
                (("0xa", "0xc", "0xb"), False),
            ):
                path.write_text(lock_report(offsets))
                self.assertEqual(
                    original.reports.keys()
                    == thread_sanitizer.findings(run, (), ()).reports.keys(),
                    equal,
                )
            for invalid in (
                lock_report(("0xa", "0xb", "0xc")).replace(" => M0\n", " => M1\n"),
                lock_report(("0xa", "0xb", "0xc")).replace(
                    "  Cycle in lock order graph:", "  Missing cycle:"
                ),
            ):
                path.write_text(invalid)
                with self.assertRaises(RuntimeError):
                    thread_sanitizer.findings(run, (), ())

    def test_conflict_stacks_and_global_identity(self) -> None:
        with tempfile.TemporaryDirectory(prefix="tsan-0x123-") as directory:
            root = Path(directory)
            roles = {}
            for role in ("reference", "candidate"):
                run = root / role
                (run / sanitizers.REPORTS).mkdir(parents=True)
                source = root / f"{role}-source"
                text = report(source)
                if role == "candidate":
                    text = (
                        re.sub(
                            r"(?<= at )0x[0-9a-f]+|(?<=\(openttd\+)0x[0-9a-f]+",
                            "0xabc",
                            text,
                        )
                        .replace("T2", "T9")
                        .replace("pid=42", "pid=99")
                        .replace(":12", ":90")
                    )
                (run / sanitizers.REPORTS / "report.42").write_text(text)
                roles[role] = thread_sanitizer.findings(run, (source,), ())
            self.assertEqual(len(sanitizers.compare(roles).original), 1)
            for other, name in (("Resume", "_pause_mode"), ("Pause", "_game_speed")):
                (run / sanitizers.REPORTS / "report.42").write_text(
                    report(source, other, name)
                )
                roles["candidate"] = thread_sanitizer.findings(run, (source,), ())
                comparison = sanitizers.compare(roles)
                self.assertEqual(len(comparison.candidate_only), 1)
                self.assertEqual(len(comparison.reference_only), 1)
                self.assertEqual(comparison.original, [])
            for invalid in (
                "",
                "FATAL: ThreadSanitizer: unexpected memory mapping",
                "WARNING: ThreadSanitizer: other (pid=42)",
                report(source).replace("  Previous write", "  Missing write"),
                report(source).replace("  Location is global", "  Missing global"),
                report(source).split("SUMMARY:")[0],
                report(source).rsplit("==================", 1)[0],
                report(source).replace("reported 1 warnings", "reported 2 warnings"),
                report(source).replace("SUMMARY:", "Missing summary:"),
            ):
                (run / sanitizers.REPORTS / "report.42").write_text(invalid)
                with self.assertRaises(RuntimeError):
                    thread_sanitizer.findings(run, (source,), ())

    def test_stack_location_normalizes_worker_thread_ids(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            run = Path(directory)
            (run / sanitizers.REPORTS).mkdir()
            path = run / sanitizers.REPORTS / "report.42"
            text = re.sub(
                r"  Location is global .+",
                "  Location is stack of thread T2.",
                report(run),
            )
            path.write_text(text)
            original = thread_sanitizer.findings(run, (run,), ())
            path.write_text(text.replace("T2", "T99"))
            self.assertEqual(
                original.reports.keys(),
                thread_sanitizer.findings(run, (run,), ()).reports.keys(),
            )

    def test_runtime_control(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "src").mkdir()
            (root / "src/control.cpp").write_text(CONTROL)
            for locked in (False, True):
                executable = root / f"control-{locked}"
                subprocess.run(
                    [
                        "g++",
                        "-O1",
                        "-g",
                        *migration.TSAN_FLAGS.split(),
                        *(["-DLOCKED"] if locked else []),
                        str(root / "src/control.cpp"),
                        "-o",
                        str(executable),
                    ],
                    check=True,
                )
                run = root / f"run-{locked}"
                run.mkdir()
                executed = subprocess.run(
                    thread_sanitizer.command([str(executable)]),
                    env=os.environ | thread_sanitizer.environment(run),
                    capture_output=True,
                    timeout=20,
                )
                self.assertEqual(executed.returncode, 0, executed.stderr)
                thread_sanitizer.check_started(executed.stderr.decode())
                found = thread_sanitizer.findings(run, (root,), ())
                self.assertEqual(bool(found.reports), not locked)
                if not locked:
                    self.assertTrue(
                        all(
                            "global 'state'" in key
                            and "worker() at src/control.cpp" in key
                            for key in found.reports
                        )
                    )

    def test_aborted_tsan_start_fails_the_run(self) -> None:
        # GCC 13's TSan prints this and exits 0 under `exitcode=0`, writing no report.
        fatal = "FATAL: ThreadSanitizer: unexpected memory mapping 0x5aab-0x5aac"
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            binary = root / "openttd"
            binary.write_text(f"#!/bin/sh\necho '{fatal}' >&2\n")
            binary.chmod(0o755)
            build = root / "reference-runtime"

            def prepare(
                scenario: threaded.Scenario,
                build: Path,
                run: Path,
                env: dict[str, str],
                desync: bool,
            ) -> tuple[list[str], dict[str, str]]:
                run.mkdir(parents=True)
                return [], env | thread_sanitizer.environment(run)

            scenario = cast(threaded.Scenario, {"name": "aborted"})
            with (
                patch.object(migration, "TSAN", True),
                patch.object(game, "GAME_LOCK", root / "game.lock"),
                patch.object(threaded, "prepare", prepare),
                self.assertRaisesRegex(RuntimeError, f"TSan aborted the run: {fatal}"),
            ):
                threaded.run_game(
                    scenario,
                    binary,
                    build,
                    root / "a/b/c/run",
                    20,
                    dict(os.environ),
                    False,
                    reports={"reference": sanitizers.Findings()},
                )

    def test_missing_save_and_wrong_runtime_markers_fail(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source, _ = core.normalize(
                core.ROOT / "migration/saves/opus-55-167-002.sav", root / "input"
            )
            save = root / "save/autosave/exit.sav"
            save.parent.mkdir(parents=True)
            date = 727960
            moment = (date, 0, 84677)
            core.patch(
                source,
                save,
                {
                    "DATE": {
                        0: {
                            "date": date,
                            "date_fract": 0,
                            "economy_date": date - 1,
                            "economy_date_fract": 73,
                            "tick_counter": moment[2],
                        }
                    }
                },
            )
            (root / "console.log").write_text("Current date: 1993-02-01\n")
            scenario: threaded.Scenario = {
                "name": "test",
                "kind": "save",
                "save": "input",
                "ticks": 0,
                "snapshot_minimum": 0,
                "moment": moment,
                "link_graph_jobs": 5,
            }
            log = [
                "THREAD506 started ottd:game",
                "dbg: [driver:1] using thread for game-loop",
            ]
            run: threaded.Run = {
                "dir": root,
                "log": log,
                "trace": [],
                "exit": 0,
                "seconds": 0,
                "command": [],
                "instructions": None,
                "snapshots": [save],
                "stdout": b"",
                "sanitizer": None,
            }
            threaded.check(scenario, run)
            for old, new in (
                ("ottd:game", "ottd:other"),
                ("using thread", "using no thread"),
            ):
                run["log"] = [line.replace(old, new) for line in log]
                with self.subTest(old=old), self.assertRaises(RuntimeError):
                    threaded.check(scenario, run)
            run["log"] = log
            for label, patch_data in (
                ("economy_date", {"DATE": {0: {"economy_date": date}}}),
                ("economy_date_fract", {"DATE": {0: {"economy_date_fract": 0}}}),
                ("terraform_limit", {"PLYR": {0: {"terraform_limit": 0}}}),
                ("clear_limit", {"PLYR": {0: {"clear_limit": 0}}}),
                ("tree_limit", {"PLYR": {0: {"tree_limit": 0}}}),
            ):
                bad = root / f"bad-{label}.sav"
                core.patch(save, bad, patch_data)
                backup = save.read_bytes()
                save.write_bytes(bad.read_bytes())
                with self.subTest(label=label), self.assertRaises(RuntimeError):
                    threaded.check(scenario, run)
                save.write_bytes(backup)
            save.unlink()
            with self.assertRaises(RuntimeError):
                threaded.check(scenario, run)

    def test_the_prepared_input_leaves_no_join_due_and_the_run_starts_workers(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source, _ = core.normalize(
                core.ROOT / "migration/saves/opus-55-167-002.sav", root / "input"
            )
            save = root / "save/autosave/exit.sav"
            save.parent.mkdir(parents=True)
            loaded = threaded.without_joins(source, save)
            state = core.read_save(save)
            jobs = core.rows(state, "LGRJ")
            date = core.rows(state, "DATE")[0]["economy_date"]
            self.assertEqual(loaded, len(jobs))
            self.assertEqual(
                {job["join_date"] for job in jobs.values()}, {date + threaded.JOIN_DAYS}
            )
            self.assertEqual(core.rows(state, "PATS")[0]["linkgraph.recalc_time"], 9000)
            # The input stands for the title game too, whose jobs start workers first.
            workers = [
                line for line in STARTED_THREADS if line.endswith("ottd:linkgraph")
            ] * (2 * loaded)
            self.assertEqual(len(workers), 2 * loaded)
            run = cast(
                threaded.Run, {"dir": root, "log": STARTED_THREADS[:2] + workers}
            )
            # An exit save with one job more than its input: the run started a worker.
            scenario = cast(threaded.Scenario, {"link_graph_jobs": loaded - 1})
            threaded.check_workers(scenario, run, source)
            for count, log in (
                (loaded, workers),
                (0, workers),
                # A job that was scheduled, or loaded, without the start of its worker.
                (loaded - 1, workers[1:]),
                (loaded - 1, []),
            ):
                scenario["link_graph_jobs"], run["log"] = count, log
                with (
                    self.subTest(count=count, workers=len(log)),
                    self.assertRaises(RuntimeError),
                ):
                    threaded.check_workers(scenario, run, source)


if __name__ == "__main__":
    unittest.main()
