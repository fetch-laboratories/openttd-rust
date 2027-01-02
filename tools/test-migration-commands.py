#!/usr/bin/env python3
"""Check `migration.py fmt` with fake cargo and uvx, and `original` against a
temporary repository."""

import argparse
import contextlib
import io
import json
import os
import shlex
import subprocess
import sys
import tempfile
import time
import unittest
from collections.abc import Generator
from functools import partial
from pathlib import Path
from types import SimpleNamespace
from typing import cast
from unittest import mock

import quick_workflow
import validation_execution

import migration

RECORDER = """#!{python}
import json, os, sys
with open(os.environ["RECORD"], "a") as record:
    record.write(json.dumps([os.path.basename(sys.argv[0]), sys.argv[1:], os.getcwd()]) + "\\n")
sys.exit(int(os.environ.get("FAIL_" + os.path.basename(sys.argv[0]).upper(), "0")))
"""


def quick_ruff(subcommand: str) -> list[str]:
    """Quick's own pinned Ruff line, so these tests retype no version."""
    return migration.ruff_command(quick_workflow.ruff_lines(), subcommand)


class MigrationFmtTests(unittest.TestCase):
    def setUp(self) -> None:
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        root = Path(scratch.name).resolve()
        self.record = root / "record.jsonl"
        bin_directory = root / "bin"
        bin_directory.mkdir()
        for name in ("cargo", "uvx"):
            fake = bin_directory / name
            fake.write_text(RECORDER.format(python=sys.executable))
            fake.chmod(0o755)
        # No bootstrapped toolchain, so the fake cargo is the first on PATH.
        local = root / "local"
        local.mkdir()
        for name in ("LOCAL", "COMMON_LOCAL"):
            patch = mock.patch.object(migration, name, local)
            patch.start()
            self.addCleanup(patch.stop)
        patch = mock.patch.dict(
            os.environ,
            {
                "PATH": f"{bin_directory}{os.pathsep}{os.environ.get('PATH', '')}",
                "RECORD": str(self.record),
            },
        )
        patch.start()
        self.addCleanup(patch.stop)

    def fmt(self, *argv: str) -> tuple[int, str]:
        errors = io.StringIO()
        with (
            contextlib.redirect_stdout(io.StringIO()),
            contextlib.redirect_stderr(errors),
        ):
            code = migration.run_agent_command(["fmt", *argv])
        assert code is not None
        return code, errors.getvalue()

    def calls(self) -> list[list[str]]:
        lines = self.record.read_text().splitlines() if self.record.exists() else []
        calls = [json.loads(line) for line in lines]
        for _, _, cwd in calls:
            self.assertEqual(Path(cwd), migration.ROOT)
        return [[name, *argv] for name, argv, _ in calls]

    def test_formats_rust_and_quick_python_scope(self) -> None:
        self.assertEqual(self.fmt(), (0, ""))
        formatting = [word for word in quick_ruff("format") if word != "--check"]
        self.assertEqual(self.calls(), [["cargo", "fmt", "--all"], formatting])

    def test_check_writes_nothing_and_fails_on_changes(self) -> None:
        self.assertEqual(self.fmt("--check")[0], 0)
        self.assertEqual(
            self.calls(),
            [["cargo", "fmt", "--all", "--", "--check"], quick_ruff("format")],
        )
        with mock.patch.dict(os.environ, {"FAIL_CARGO": "1"}):
            code, errors = self.fmt("--check")
        self.assertEqual(code, 1)
        self.assertIn("run python3 tools/migration.py fmt", errors)

    def test_fix_runs_quick_lint_line_with_fix_before_formatting(self) -> None:
        self.assertEqual(self.fmt("--fix")[0], 0)
        calls = self.calls()
        self.assertEqual(calls[1], [*quick_ruff("check"), "--fix"])
        self.assertEqual(calls[2][-2:], ["format", "tools/"])

    def test_failure_runs_remaining_steps(self) -> None:
        with mock.patch.dict(os.environ, {"FAIL_CARGO": "101"}):
            code, errors = self.fmt()
        self.assertEqual(code, 1)
        self.assertIn("failed: cargo fmt --all", errors)
        self.assertEqual(len(self.calls()), 2)

    def test_check_and_fix_conflict(self) -> None:
        with self.assertRaises(SystemExit) as raised:
            self.fmt("--check", "--fix")
        self.assertEqual(raised.exception.code, 2)
        self.assertEqual(self.calls(), [])

    def test_ruff_line_selection(self) -> None:
        lines = ["uvx --from ruff==1.2.3 ruff check tools/", "uvx ty@0.1 check"]
        self.assertEqual(
            migration.ruff_command(lines, "check"),
            shlex.split(lines[0]),
        )
        with self.assertRaisesRegex(RuntimeError, "no `ruff format` line"):
            migration.ruff_command(lines, "format")


def git(cwd: Path, *args: str) -> str:
    return subprocess.check_output(
        ["git", "-c", "core.hooksPath=/dev/null", *args],
        cwd=cwd,
        text=True,
        env=os.environ
        | {
            "GIT_AUTHOR_NAME": "Test",
            "GIT_AUTHOR_EMAIL": "test@example.invalid",
            "GIT_COMMITTER_NAME": "Test",
            "GIT_COMMITTER_EMAIL": "test@example.invalid",
        },
    ).strip()


class MigrationOriginalTests(unittest.TestCase):
    """`original` against a temporary repository whose baseline is its first commit."""

    def setUp(self) -> None:
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name).resolve() / "fork"
        self.root.mkdir()
        git(self.root, "init", "-q")
        (self.root / "src").mkdir()
        (self.root / "src/map.cpp").write_text("one\ntwo TileAdd\nthree\n")
        (self.root / "README").write_text("TileAdd outside src\n")
        git(self.root, "add", ".")
        git(self.root, "commit", "-q", "-m", "original")
        self.commit = git(self.root, "rev-parse", "HEAD")
        # The candidate's own src/ differs, committed and in the working tree.
        (self.root / "src/map.cpp").write_text("fork TileAdd\n")
        git(self.root, "commit", "-q", "-am", "fork")
        (self.root / "src/map.cpp").write_text("dirty TileAdd\n")
        self.reference = self.root.parent / "common/.local/reference/openttd"
        patches = {
            "ROOT": self.root,
            "REFERENCE": self.reference,
            "BASELINE": {"tag": "15.3", "commit": self.commit},
        }
        for name, value in patches.items():
            patch = mock.patch.object(migration, name, value)
            patch.start()
            self.addCleanup(patch.stop)

    def original(self, *argv: str) -> tuple[int, str, str]:
        output, errors = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(output), contextlib.redirect_stderr(errors):
            try:
                code = migration.run_agent_command(["original", *argv])
            except RuntimeError as error:  # The entry point prints these and exits 1.
                code, errors = 1, io.StringIO(str(error))
        assert code is not None
        return code, output.getvalue(), errors.getvalue()

    def add_reference(self, commit: str) -> None:
        self.reference.parent.mkdir(parents=True)
        git(self.root, "worktree", "add", "-q", "--detach", str(self.reference), commit)

    def test_show_reads_the_pinned_commit(self) -> None:
        self.assertEqual(
            self.original("show", "src/map.cpp"), (0, "one\ntwo TileAdd\nthree\n", "")
        )
        code, output, _ = self.original("show", "./src/map.cpp:2-3")
        self.assertEqual((code, output), (0, "     2  two TileAdd\n     3  three\n"))
        self.assertEqual(self.original("show", "src/map.cpp:3")[1], "     3  three\n")

    def test_show_refusals_name_the_remedy(self) -> None:
        for spec in ("../outside", "/etc/passwd", "src/../../outside"):
            code, _, errors = self.original("show", spec)
            self.assertEqual(code, 1, spec)
            self.assertIn("relative to the original's root", errors)
        code, _, errors = self.original("show", "src/missing.cpp")
        self.assertEqual(code, 1)
        self.assertIn("original grep PATTERN", errors)
        code, _, errors = self.original("show", "src/map.cpp:4-5")
        self.assertEqual(code, 1)
        self.assertIn("has 3 lines", errors)

    def test_grep_prints_paths_without_commit_prefix(self) -> None:
        code, output, _ = self.original("grep", "Tile(Add|Sub)")
        self.assertEqual((code, output), (0, "src/map.cpp:2:two TileAdd\n"))
        code, output, _ = self.original("grep", "TileAdd", "README", "src")
        self.assertEqual(output.splitlines()[0], "README:1:TileAdd outside src")
        code, output, errors = self.original("grep", "absent")
        self.assertEqual((code, output), (1, ""))
        self.assertIn("no match", errors)
        self.assertEqual(self.original("grep", "x", "../src")[0], 1)

    def test_a_path_with_or_without_src_names_the_same_file(self) -> None:
        # grep prints src/... paths, which reviewers quote with or without src/.
        _, printed, _ = self.original("grep", "TileAdd", "map.cpp")
        self.assertEqual(printed, "src/map.cpp:2:two TileAdd\n")
        path = printed.split(":")[0]
        for spec in (f"{path}:2", "map.cpp:2", "./map.cpp:2"):
            self.assertEqual(
                self.original("show", spec), (0, "     2  two TileAdd\n", "")
            )
        self.assertEqual(self.original("grep", "TileAdd", "src/map.cpp")[1], printed)
        # A root file keeps its own path; a path in neither form is refused.
        self.assertEqual(self.original("show", "README")[1], "TileAdd outside src\n")
        self.assertEqual(self.original("show", "missing.cpp")[0], 1)

    def test_missing_pinned_commit_names_the_fetch(self) -> None:
        missing = "0" * 40
        with mock.patch.object(migration, "BASELINE", {"commit": missing}):
            code, _, errors = self.original("grep", "TileAdd")
        self.assertEqual(code, 1)
        self.assertIn(f"git fetch --no-tags --depth=1 origin {missing}", errors)

    def test_path_checks_the_reference_worktree(self) -> None:
        code, output, errors = self.original("path")
        self.assertEqual((code, output), (1, ""))
        self.assertIn("migration.py build", errors)
        self.add_reference(self.commit)
        self.assertEqual(self.original("path"), (0, f"{self.reference}\n", ""))
        (self.reference / "src/map.cpp").write_text("edited\n")
        code, output, errors = self.original("path")
        self.assertEqual((code, output), (1, ""))
        self.assertIn("has changes", errors)
        # A dirty reference worktree does not change what show reads.
        self.assertIn("two TileAdd", self.original("show", "src/map.cpp")[1])

    def test_path_refuses_a_reference_off_the_pin(self) -> None:
        self.add_reference("HEAD")
        code, output, errors = self.original("path")
        self.assertEqual((code, output), (1, ""))
        self.assertIn(f"not the pinned {self.commit}", errors)


class SimulateListTests(unittest.TestCase):
    """`simulate --list` lists and builds nothing; `build --instructions` builds
    the instruction games (#1063)."""

    def setUp(self) -> None:
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.local = Path(scratch.name)
        self.built: list[bool] = []
        for target, value in (
            ("LOCAL", self.local),
            ("ensure_reference", mock.Mock(side_effect=AssertionError("reference"))),
            ("build_games", mock.Mock(side_effect=self.build)),
            ("sanitizer_exec", mock.Mock()),
            ("SANITIZE", False),
            ("TSAN", False),
        ):
            patch = mock.patch.object(migration, target, value)
            patch.start()
            self.addCleanup(patch.stop)

    def build(self, execution: "migration.Execution") -> None:
        self.built.append(execution.instruction_mode)
        raise RuntimeError("built")

    def listing(self, *argv: str) -> tuple[int | None, list[list[str]], str]:
        """The listing's exit code, the child commands and stderr."""
        errors = io.StringIO()
        run = mock.Mock(return_value=subprocess.CompletedProcess([], 3))
        with (
            mock.patch.object(migration.subprocess, "run", run),
            contextlib.redirect_stderr(errors),
        ):
            try:
                code = migration.run_listing(["simulate", *argv])
            except SystemExit as error:
                code = error.code if isinstance(error.code, int) else -1
        self.assertEqual(self.built, [])
        self.assertFalse((self.local / "verification").exists())
        commands = [call.args[0] for call in run.call_args_list]
        return code, commands, errors.getvalue()

    def test_a_listing_runs_only_the_child_and_returns_its_code(self) -> None:
        for argv in (
            ["--list"],
            ["--soak", "--list", "NAME"],
            ["--instructions", "--list"],
        ):
            with self.subTest(argv):
                code, commands, _ = self.listing("--jobs", "4", *argv)
                self.assertEqual(code, 3)
                self.assertEqual(
                    commands,
                    [
                        [
                            sys.executable,
                            str(migration.ROOT / "tools/simulate.py"),
                            "--jobs",
                            "2",
                            *argv,
                        ]
                    ],
                )

    def test_a_listing_halves_jobs_as_a_run_does(self) -> None:
        _, (command,), _ = self.listing("--jobs", "2", "--benchmark", "1", "--list")
        self.assertEqual(command[2:], ["--jobs", "1", "--benchmark", "1", "--list"])

    def test_a_listing_gives_a_runs_refusals_with_nothing_built(self) -> None:
        for argv, refusal in (
            (["--threaded"], "drop --threaded/--multiplayer"),
            (["--multiplayer"], "drop --threaded/--multiplayer"),
            (
                ["--sanitize", "--instructions"],
                "--sanitize conflicts with --instructions",
            ),
            (
                ["--multiplayer", "--benchmark", "1"],
                "--multiplayer requires ordinary simulate without profiling",
            ),
        ):
            with self.subTest(argv):
                code, commands, errors = self.listing(*argv, "--list")
                self.assertEqual(code, 2)
                self.assertEqual(commands, [])
                self.assertIn(refusal, errors)

    def test_a_sanitized_listing_gets_the_sanitized_childs_refusals(self) -> None:
        """The real child, which lists without building: sanitized games take no
        --benchmark or --frozen-runtimes (review of #1065)."""
        for argv in (
            ["--jobs", "2", "--benchmark", "1"],
            ["--frozen-runtimes", "foo"],
        ):
            with self.subTest(argv):
                quiet = mock.Mock(
                    side_effect=partial(subprocess.run, capture_output=True)
                )
                with (
                    mock.patch.dict(os.environ, {migration.SANITIZE_VARIABLE: ""}),
                    mock.patch.object(migration.subprocess, "run", quiet),
                ):
                    plain = migration.run_listing(["simulate", *argv, "--list"])
                    sanitized = migration.run_listing(
                        ["simulate", "--sanitize", *argv, "--list"]
                    )
                self.assertEqual((plain, sanitized), (0, 2))
                self.assertEqual(self.built, [])

    def test_other_commands_are_left_to_main(self) -> None:
        for argv in (["simulate", "NAME"], ["coverage", "--list"], ["build"]):
            with self.subTest(argv):
                self.assertIsNone(migration.run_listing(argv))

    def test_build_instructions_builds_the_instruction_games(self) -> None:
        with (
            mock.patch.object(migration, "ensure_reference"),
            mock.patch.object(sys, "argv", ["migration.py", "build", "--instructions"]),
            mock.patch.object(migration, "reference_lock"),
            contextlib.redirect_stdout(io.StringIO()),
            self.assertRaisesRegex(RuntimeError, "built"),
        ):
            sys.argv.append("--no-ccache")
            migration.main()
        self.assertEqual(self.built, [True])

    def test_a_pass_count_builds_the_instruction_games(self) -> None:
        """A pass count's candidate is the stocktake's build (#1145), abbreviated
        or not, as the child's parser reads it."""
        for spelling in ("--pass-c", "--instr"):
            with (
                self.subTest(spelling),
                mock.patch.object(migration, "ensure_reference"),
                mock.patch.object(
                    sys,
                    "argv",
                    ["migration.py", "simulate", "NAME", spelling, "--no-ccache"],
                ),
                mock.patch.object(migration, "reference_lock"),
                contextlib.redirect_stdout(io.StringIO()),
                self.assertRaisesRegex(RuntimeError, "built"),
            ):
                migration.main()
        self.assertEqual(self.built, [True, True])
        self.built.clear()
        with (
            mock.patch.object(migration, "ensure_reference"),
            mock.patch.object(
                sys,
                "argv",
                ["migration.py", "simulate", "NAME", "--pass-count", "--no-ccache"],
            ),
            mock.patch.object(migration, "reference_lock"),
            contextlib.redirect_stdout(io.StringIO()),
            self.assertRaisesRegex(RuntimeError, "built"),
        ):
            migration.main()
        self.assertEqual(self.built, [True])
        args = argparse.Namespace(
            action="simulate", threaded=False, multiplayer=False, jobs=4
        )
        run = mock.Mock()
        with mock.patch.object(migration, "build_games"):
            migration.command_simulate(
                cast(
                    migration.Execution,
                    SimpleNamespace(
                        args=args,
                        simulate_args=["NAME", "--pass-c"],
                        report={"candidate_executable": "digest"},
                        run=run,
                    ),
                )
            )
        self.assertEqual(
            run.call_args.args[1][-4:],
            ["NAME", "--pass-c", "--candidate-sha256", "digest"],
        )

    def test_only_build_takes_instructions(self) -> None:
        for argv in (["build", "--soak"], ["verify", "--instructions"]):
            errors = io.StringIO()
            with (
                self.subTest(argv),
                contextlib.redirect_stderr(errors),
                self.assertRaises(SystemExit),
            ):
                migration.arguments(argv)
            self.assertIn("unrecognized arguments", errors.getvalue())


class BuildSlotOrderTests(unittest.TestCase):
    """A build takes its build slot before the build locks, and `simulate`'s
    games run after the slot is released (#1178)."""

    def test_a_childs_environment_names_the_slot_only_while_it_is_held(
        self,
    ) -> None:
        variable = migration.SLOT_VARIABLE
        env = {"PATH": "/bin", variable: "an earlier slot"}
        with mock.patch.dict(os.environ, {variable: "held"}):
            self.assertEqual(migration.slot_environment(env)[variable], "held")
        with mock.patch.dict(os.environ):
            os.environ.pop(variable, None)
            self.assertEqual(migration.slot_environment(env), {"PATH": "/bin"})

    def test_the_slot_comes_before_the_build_locks_and_not_over_the_games(
        self,
    ) -> None:
        events: list[str] = []

        def recorded(name: str, stop: bool = False) -> mock.Mock:
            @contextlib.contextmanager
            def lock(*_: object, **__: object) -> Generator[None, None, None]:
                events.append(f"enter {name}")
                if stop:
                    raise RuntimeError("stopped after the build lock")
                yield
                events.append(f"leave {name}")

            return mock.Mock(side_effect=lock)

        args = SimpleNamespace(
            action="build", sanitize=False, tsan=False, jobs=1, instructions=False
        )
        execution = cast(
            migration.Execution,
            SimpleNamespace(
                args=args,
                builds={"reference": Path("/reference"), "candidate": Path("/c")},
                report={},
                cache_executable=None,
                instruction_mode=False,
                select_role=mock.Mock(),
                choose_jobs=mock.Mock(side_effect=lambda: events.append("jobs")),
                run=mock.Mock(side_effect=lambda name, _: events.append(name)),
                simulate_args=[],
            ),
        )
        stale = mock.patch.object(migration, "games_built", return_value=False)
        with (
            stale,
            mock.patch.object(migration, "build_slot", recorded("slot")),
            mock.patch.object(migration, "reference_lock", recorded("lock", True)),
        ):
            with self.assertRaises(RuntimeError):
                migration.build_games(execution)
        self.assertEqual(events, ["enter slot", "jobs", "enter lock"])
        events.clear()
        with (
            stale,
            mock.patch.object(migration, "build_slot", recorded("slot")),
            mock.patch.object(execution, "builds", {"candidate": Path("/c")}),
            mock.patch.object(migration, "candidate_lock", recorded("candidate")),
            mock.patch.object(
                migration,
                "build_game",
                mock.Mock(side_effect=lambda *_: events.append("build")),
            ),
            mock.patch.object(migration, "profiling_options", return_value=[]),
            mock.patch.object(migration, "simulate_command", return_value=["sim"]),
        ):
            migration.command_simulate(execution)
        self.assertEqual(
            events,
            [
                "enter slot",
                "jobs",
                "enter candidate",
                "build",
                "leave candidate",
                "leave slot",
                "simulate",
            ],
        )


class BuiltGamesTests(unittest.TestCase):
    """Games that are all built take no build slot (#1727)."""

    def setUp(self) -> None:
        self.events: list[str] = []
        self.stale: dict[str, str | None] = {"reference": None, "candidate": None}

        def lock(name: str) -> mock.Mock:
            @contextlib.contextmanager
            def held(*_: object, shared: bool = False) -> Generator[None, None, None]:
                self.events.append(f"{name} {'shared' if shared else 'exclusive'}")
                yield

            return mock.Mock(side_effect=held)

        def reason(name: str) -> mock.Mock:
            def asked(*_: object) -> str | None:
                self.events.append(f"ask {name}")
                return self.stale[name]

            return mock.Mock(side_effect=asked)

        @contextlib.contextmanager
        def slot(*_: object, **__: object) -> Generator[None, None, None]:
            self.events.append("slot")
            yield

        for target, value in (
            ("reference_lock", lock("reference")),
            ("candidate_lock", lock("candidate")),
            ("stale_reference", reason("reference")),
            ("stale_game", reason("candidate")),
            ("build_slot", mock.Mock(side_effect=slot)),
            ("build_reference", mock.Mock()),
            (
                "build_game",
                mock.Mock(side_effect=lambda *_: self.events.append("build")),
            ),
        ):
            patch = mock.patch.object(migration, target, value)
            patch.start()
            self.addCleanup(patch.stop)
        self.enterContext(contextlib.redirect_stdout(io.StringIO()))
        self.args = SimpleNamespace(action="simulate", sanitize=False, tsan=False)
        self.execution = cast(
            migration.Execution,
            SimpleNamespace(
                args=self.args,
                builds={"reference": Path("/reference"), "candidate": Path("/c")},
                report={},
                cache_executable=None,
                instruction_mode=False,
                select_role=mock.Mock(return_value={}),
                choose_jobs=mock.Mock(side_effect=lambda: self.events.append("jobs")),
            ),
        )

    def test_built_games_are_asked_under_shared_locks_and_take_no_slot(self) -> None:
        migration.build_games(self.execution)
        self.assertEqual(
            self.events,
            [
                "reference shared",
                "ask reference",
                "candidate shared",
                "ask candidate",
                "jobs",
            ],
        )

    def test_a_game_with_work_left_takes_the_slot(self) -> None:
        for stale in ("reference", "candidate"):
            with self.subTest(stale=stale):
                self.events.clear()
                self.stale = {"reference": None, "candidate": None, stale: "work"}
                migration.build_games(self.execution)
                self.assertIn("slot", self.events)
                self.assertNotIn(
                    "ask candidate" if stale == "reference" else "-", self.events
                )

    def test_an_unreadable_build_takes_the_slot(self) -> None:
        cast(mock.Mock, migration.stale_game).side_effect = OSError("no cache")
        migration.build_games(self.execution)
        self.assertIn("slot", self.events)

    def test_other_trees_and_targets_are_not_asked(self) -> None:
        for action, sanitize, tsan in (
            ("tools", False, False),
            ("coverage", False, False),
            ("simulate", True, False),
            ("simulate", False, True),
        ):
            with self.subTest(action=action, sanitize=sanitize, tsan=tsan):
                self.events.clear()
                self.args.action, self.args.sanitize = action, sanitize
                self.args.tsan = tsan
                builds, common = migration.build_options(self.execution)
                built = migration.games_built(self.execution, builds, common)
                self.assertEqual((built, self.events), (False, []))


class StaleCandidateTests(unittest.TestCase):
    """stale_game asks of the candidate what build_game would do (#1727)."""

    def test_a_built_candidate_gets_build_games_report_entries(self) -> None:
        build = Path(self.enterContext(tempfile.TemporaryDirectory()))
        execution = cast(
            migration.Execution,
            SimpleNamespace(
                args=SimpleNamespace(action="simulate", sanitize=False, tsan=False),
                instruction_mode=False,
                cache_executable=None,
                report={},
            ),
        )
        idle = self.enterContext(
            mock.patch.object(migration.reference_build, "outdated", return_value=None)
        )
        configured = self.enterContext(
            mock.patch.object(migration, "configured_as", return_value=True)
        )
        self.enterContext(
            mock.patch.object(
                migration, "verify_compiler_cache_options", return_value={"c": "cc"}
            )
        )
        self.enterContext(
            mock.patch.object(
                migration, "rust_configuration", return_value={"target": "t"}
            )
        )
        self.enterContext(
            mock.patch("simulation.instructions.build_record", return_value="now")
        )
        (build / "CMakeCache.txt").write_text("CMAKE_MAKE_PROGRAM:FILEPATH=/ninja\n")
        (build / migration.GRAPHICS).mkdir(parents=True)

        def reason() -> str | None:
            return migration.stale_game(execution, "candidate", build, [], {})

        self.assertIsNone(reason())
        idle.assert_called_once_with(
            build, migration.ROOT, "/ninja", [], ignore_revision_metadata=True
        )
        self.assertEqual(configured.call_args.args[1], migration.ROOT)
        self.assertEqual(
            execution.report,
            {
                "candidate_compiler_settings": {"c": "cc"},
                "rust_configuration": {"target": "t"},
            },
        )
        execution.instruction_mode = True
        record = build / "instruction-build.json"
        self.assertIsNotNone(reason())
        record.write_text("then")
        self.assertIsNotNone(reason())
        record.write_text(json.dumps({"executable": "digest"}))
        with mock.patch(
            "simulation.instructions.build_record", return_value=record.read_text()
        ):
            self.assertIsNone(reason())
        self.assertEqual(execution.report["candidate_executable"], "digest")
        idle.return_value = "work"
        self.assertEqual(reason(), "work")

    def test_simulate_skips_version_only_stale_candidate(self) -> None:
        build = Path(self.enterContext(tempfile.TemporaryDirectory()))
        execution = cast(
            migration.Execution,
            SimpleNamespace(
                args=SimpleNamespace(action="simulate", sanitize=False, tsan=False),
                instruction_mode=False,
                cache_executable=None,
                report={},
            ),
        )
        idle = self.enterContext(
            mock.patch.object(
                migration.reference_build,
                "outdated",
                side_effect=lambda *_a, ignore_revision_metadata=False: (
                    None
                    if ignore_revision_metadata
                    else migration.reference_build.VERSION_CHANGED
                ),
            )
        )
        self.enterContext(
            mock.patch.object(migration, "configured_as", return_value=True)
        )
        self.enterContext(
            mock.patch.object(
                migration, "verify_compiler_cache_options", return_value={"c": "cc"}
            )
        )
        self.enterContext(
            mock.patch.object(
                migration, "rust_configuration", return_value={"target": "t"}
            )
        )
        (build / "CMakeCache.txt").write_text("CMAKE_MAKE_PROGRAM:FILEPATH=/ninja\n")
        (build / migration.GRAPHICS).mkdir(parents=True)

        # simulate + candidate passes ignore_revision_metadata=True and reuses the build.
        self.assertIsNone(migration.stale_game(execution, "candidate", build, [], {}))
        self.assertEqual(idle.call_args.kwargs, {"ignore_revision_metadata": True})
        self.assertEqual(
            execution.report,
            {
                "candidate_compiler_settings": {"c": "cc"},
                "rust_configuration": {"target": "t"},
            },
        )
        # Failed probe or code-level rev.cpp change on simulate + candidate still rebuilds.
        for reason in (
            migration.reference_build.VERSION_FAILED,
            migration.reference_build.VERSION_CHANGED,
            f"no {migration.reference_build.VERSION}",
        ):
            with self.subTest(reason=reason):
                idle.side_effect = None
                idle.return_value = reason
                self.assertEqual(
                    migration.stale_game(execution, "candidate", build, [], {}),
                    reason,
                )
        # build/verify and reference keep ignore_revision_metadata=False.
        idle.return_value = migration.reference_build.VERSION_CHANGED
        self.assertEqual(
            migration.stale_game(execution, "reference", build, [], {}),
            migration.reference_build.VERSION_CHANGED,
        )
        self.assertEqual(idle.call_args.kwargs, {"ignore_revision_metadata": False})
        for action in ("build", "verify"):
            execution.args.action = action
            with self.subTest(action=action):
                self.assertEqual(
                    migration.stale_game(execution, "candidate", build, [], {}),
                    migration.reference_build.VERSION_CHANGED,
                )
                self.assertEqual(
                    idle.call_args.kwargs, {"ignore_revision_metadata": False}
                )


class SlotsCommandTests(unittest.TestCase):
    """`migration.py slots` and the question a waiter asks through it (#1357)."""

    def test_it_lists_holders_and_waiters_with_branch_and_minutes(self) -> None:
        branch = migration.git("rev-parse", "--abbrev-ref", "HEAD")
        with (
            tempfile.TemporaryDirectory() as directory,
            mock.patch.object(migration, "COMMON_LOCAL", Path(directory)),
            contextlib.redirect_stdout(io.StringIO()) as output,
        ):
            slots = Path(directory) / migration.BUILD_SLOTS
            request = validation_execution.Request(True, time.time() - 600)
            label = f"preflight in {migration.ROOT}"
            turn = validation_execution._Turn(slots, label, request)
            turn.join()
            lock = slots / "build-slot-2.lock"
            with validation_execution.file_lock(lock, label="build in /gone"):
                self.assertEqual(migration.command_slots([]), 0)
            turn.leave()
        held, _, waiting = output.getvalue().partition("Waiting")
        self.assertRegex(held, r"2\. +0 min +build +unknown branch +\(/gone\)")
        self.assertIn(f"1.   10 min  preflight                {branch}", waiting)

    def test_a_waiter_is_reviewed_out_of_draft_or_with_accepted_reviews(self) -> None:
        import review_start

        repository = json.dumps({"nameWithOwner": "example/fork"})
        for pulls, accepted, code in (
            ([], None, 1),
            ([{"number": 7, "isDraft": False}], None, 0),
            ([{"number": 7, "isDraft": True}], True, 0),
            ([{"number": 7, "isDraft": True}], False, 1),
            (None, None, 2),
        ):
            answers = ["not JSON" if pulls is None else json.dumps(pulls), repository]
            with (
                self.subTest(pulls=pulls, accepted=accepted),
                mock.patch.object(migration, "git", return_value="t3/branch"),
                mock.patch.object(migration.vcs, "gh", side_effect=answers),
                mock.patch.object(review_start, "read_reviews"),
                mock.patch.object(review_start, "all_accepted", return_value=accepted),
            ):
                self.assertEqual(migration.command_slots(["--reviewed"]), code)


class SanitizedTestsTests(unittest.TestCase):
    """`migration.py sanitized-tests` (#1533)."""

    def run_command(self, *argv: str) -> tuple[int, list[str], dict[str, str]]:
        """Its exit status, and the Cargo command and environment it ran."""
        run = mock.Mock(return_value=subprocess.CompletedProcess([], 101))
        with (
            mock.patch.object(migration, "driver_environment", return_value={}),
            mock.patch.object(
                migration.subprocess, "check_output", return_value="host: a-b-c\n"
            ),
            mock.patch.object(migration.subprocess, "run", run),
            mock.patch.object(
                migration, "build_slot", return_value=contextlib.nullcontext()
            ),
            mock.patch.object(migration, "slot_environment", side_effect=dict),
        ):
            code = migration.command_sanitized_tests(list(argv))
        return code, run.call_args.args[0], run.call_args.kwargs["env"]

    def test_it_runs_every_test_sanitized_and_returns_cargos_status(self) -> None:
        code, command, env = self.run_command("--jobs", "3")
        self.assertEqual(code, 101)
        self.assertEqual(command[:3], ["cargo", "test", "--workspace"])
        self.assertIn("--no-fail-fast", command)
        self.assertEqual(command[command.index("--target") + 1], "a-b-c")
        # The tree `build --sanitize` fills, so neither compiles the other's again.
        self.assertEqual(
            command[command.index("--target-dir") + 1],
            str(migration.ROOT / "build-rust-sanitized/cargo-tests"),
        )
        self.assertEqual(command[-3:], ["--", "--test-threads", "3"])
        self.assertEqual(env["RUSTFLAGS"], migration.RUST_SANITIZER_FLAGS)
        self.assertIn("--cfg openttd_sanitized", env["RUSTFLAGS"])
        self.assertEqual(env["RUSTC_BOOTSTRAP"], "1")
        self.assertEqual(env["CARGO_BUILD_JOBS"], "3")
        self.assertIn("detect_leaks=0", env["ASAN_OPTIONS"])

    def test_filters_reach_the_tests_and_options_are_refused(self) -> None:
        _, command, _ = self.run_command("--jobs", "1", "pool::", "orders::")
        self.assertEqual(command[-2:], ["pool::", "orders::"])
        for argv in (["--jobs", "0"], ["--", "--shuffle"]):
            with (
                self.subTest(argv),
                contextlib.redirect_stderr(io.StringIO()),
                self.assertRaises(SystemExit),
            ):
                self.run_command(*argv)

    def test_a_symbolizer_off_the_path_is_found(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            system = Path(scratch)
            with mock.patch.object(migration.shutil, "which", return_value=None):
                self.assertNotIn(
                    "ASAN_SYMBOLIZER_PATH", migration.sanitized_test_environment(system)
                )
                for version in ("9", "18"):
                    folder = system / f"llvm-{version}/bin"
                    folder.mkdir(parents=True)
                    (folder / "llvm-symbolizer").touch()
                self.assertEqual(
                    migration.sanitized_test_environment(system)[
                        "ASAN_SYMBOLIZER_PATH"
                    ],
                    str(system / "llvm-18/bin/llvm-symbolizer"),
                )
            with mock.patch.object(
                migration.shutil, "which", return_value="/bin/llvm-symbolizer"
            ):
                self.assertEqual(
                    migration.sanitized_test_environment(system)[
                        "ASAN_SYMBOLIZER_PATH"
                    ],
                    "/bin/llvm-symbolizer",
                )


class SimulateSelectionTests(unittest.TestCase):
    """A bare simulate runs the default set without `--all`, while empty
    selectors and `--pass-count` without names still refuse before the
    reference check, the build and the sanitizer restart."""

    def setUp(self) -> None:
        for target, value in (
            ("ensure_reference", mock.Mock(side_effect=AssertionError("reference"))),
            ("build_games", mock.Mock(side_effect=AssertionError("built"))),
            ("sanitizer_exec", mock.Mock(side_effect=AssertionError("restarted"))),
            ("command_deep", mock.Mock(side_effect=AssertionError("deep"))),
            ("SANITIZE", False),
            ("TSAN", False),
        ):
            patch = mock.patch.object(migration, target, value)
            patch.start()
            self.addCleanup(patch.stop)

    def refusal(self, *argv: str) -> str:
        """Run the driver; the stderr of its exit 2, which built nothing."""
        errors = io.StringIO()
        with (
            mock.patch.object(sys, "argv", ["migration.py", *argv]),
            contextlib.redirect_stderr(errors),
            self.assertRaises(SystemExit) as exit,
        ):
            migration.main()
        self.assertEqual(exit.exception.code, 2, errors.getvalue())
        return errors.getvalue()

    def checked(self, *argv: str) -> list[str]:
        """The child's arguments once the driver's checks pass."""
        parser, args, simulate_args = migration.arguments(list(argv))
        migration.check_options(parser, args, simulate_args)
        return simulate_args

    def test_bare_simulate_passes_without_all(self) -> None:
        for argv, child in (
            ([], []),
            (["--self"], ["--self"]),
            (["--soak"], ["--soak"]),
            (["--sanitize"], []),
            (["--benchmark", "1", "--jobs", "1"], ["--benchmark", "1"]),
            (["--timeout", "600"], ["--timeout", "600"]),
            (["--list"], ["--list"]),
            (["--instructions"], ["--instructions"]),
            (["NAME"], ["NAME"]),
        ):
            with self.subTest(argv):
                self.assertEqual(self.checked("simulate", *argv), child)

    def test_named_listed_and_fixed_runs_pass(self) -> None:
        for argv, child in (
            (["NAME"], ["NAME"]),
            (["--timeout", "600", "NAME"], ["--timeout", "600", "NAME"]),
            (["--prepare-aircraft-save"], ["--prepare-aircraft-save"]),
            (["--prepare-water-save", "ferry"], ["--prepare-water-save", "ferry"]),
            (["--threaded"], []),
            (["--multiplayer"], []),
        ):
            with self.subTest(argv):
                self.assertEqual(self.checked("simulate", *argv), child)

    def test_empty_selectors_refuse(self) -> None:
        for argv, message in (
            (["simulate", ""], "empty scenario selector"),
            (["simulate", "NAME", ""], "empty scenario selector"),
        ):
            with self.subTest(argv):
                errors = self.refusal(*argv)
                self.assertIn(message, errors)
                self.assertIn("simulate --list", errors)

    def test_a_pass_count_needs_names_and_an_ordinary_build(self) -> None:
        for argv, message in (
            (["simulate", "--pass-count"], "--pass-count counts the scenarios"),
            (
                ["simulate", "--sanitize", "--pass-count", "NAME"],
                "--sanitize conflicts with --pass-count",
            ),
            (
                ["simulate", "--tsan", "--threaded", "--pass-count", "NAME"],
                "--tsan/--threaded conflicts with --pass-count",
            ),
            (
                ["simulate", "--multiplayer", "--pass-count", "NAME"],
                "--multiplayer requires ordinary simulate without profiling",
            ),
            (["build", "--pass-count"], "unrecognized arguments: --pass-count"),
            (
                ["simulate", "--sanitize", "--pass-c", "NAME"],
                "--sanitize conflicts with --pass-count",
            ),
            (
                ["simulate", "--sanitize", "--instr", "NAME"],
                "--sanitize conflicts with --instructions",
            ),
        ):
            with self.subTest(argv):
                self.assertIn(message, self.refusal(*argv))
        self.assertEqual(
            self.checked("simulate", "NAME", "--pass-count"), ["NAME", "--pass-count"]
        )

    def test_a_listing_refuses_as_a_run_does(self) -> None:
        errors = io.StringIO()
        with contextlib.redirect_stderr(errors), self.assertRaises(SystemExit):
            migration.run_listing(["simulate", "", "--list"])
        self.assertIn("empty scenario selector", errors.getvalue())

    def test_only_ordinary_local_builds_share_the_test_archive(self) -> None:
        cases = (
            # A sanitized build shares too: only these three inputs decide.
            ("build", False, {}, "ON"),
            ("simulate", False, {}, "ON"),
            ("build", True, {}, "OFF"),
            ("tools", False, {}, "OFF"),
            ("build", False, {"GITHUB_ACTIONS": "true"}, "OFF"),
        )
        for action, instruction_mode, variables, value in cases:
            with (
                self.subTest(action, instruction_mode=instruction_mode, **variables),
                mock.patch.dict(os.environ, variables),
            ):
                if not variables:
                    os.environ.pop("GITHUB_ACTIONS", None)
                self.assertEqual(
                    migration.shared_test_archive_option(action, instruction_mode),
                    f"-D{migration.SHARED_TEST_ARCHIVE}={value}",
                )

    def test_only_ordinary_local_builds_keep_line_tables_alone(self) -> None:
        """A speed count asks for CMake's `-g` again, since it shares build-rust."""
        cases = (
            ("build", False, {}, "-g1"),
            ("verify", False, {}, "-g1"),
            ("simulate", False, {}, "-g1"),
            ("build", True, {}, "-g"),
            ("simulate", True, {}, "-g"),
            ("tools", False, {}, None),
            ("build", False, {"GITHUB_ACTIONS": "true"}, None),
        )
        for action, instruction_mode, variables, level in cases:
            with (
                self.subTest(action, instruction_mode=instruction_mode, **variables),
                mock.patch.dict(os.environ, variables),
            ):
                if not variables:
                    os.environ.pop("GITHUB_ACTIONS", None)
                expected = (
                    []
                    if level is None
                    else [
                        f"-DCMAKE_{lang}_FLAGS_RELWITHDEBINFO=-O2 {level} -DNDEBUG"
                        for lang in ("C", "CXX")
                    ]
                )
                self.assertEqual(
                    migration.debug_info_options(action, instruction_mode), expected
                )

    def test_the_candidate_configure_passes_its_debug_level(self) -> None:
        """The reference keeps CMake's default whatever the mode."""
        import types
        from typing import cast

        cases = (
            ("candidate", False, "-g1"),
            ("candidate", True, "-g"),
            ("reference", False, None),
            ("reference", True, None),
        )
        with mock.patch.dict(os.environ):
            os.environ.pop("GITHUB_ACTIONS", None)
            for name, instruction_mode, level in cases:
                with self.subTest(name, instruction_mode=instruction_mode):
                    execution = cast(
                        migration.Execution,
                        types.SimpleNamespace(
                            args=types.SimpleNamespace(action="build"),
                            instruction_mode=instruction_mode,
                        ),
                    )
                    command = migration.configure_command(
                        execution, name, Path("/b"), ["-G", "Ninja"]
                    )
                    flags = [a for a in command if "_FLAGS_RELWITHDEBINFO=" in a]
                    self.assertEqual(
                        flags,
                        []
                        if level is None
                        else [
                            f"-DCMAKE_{lang}_FLAGS_RELWITHDEBINFO=-O2 {level} -DNDEBUG"
                            for lang in ("C", "CXX")
                        ],
                    )

    def test_the_test_archive_follows_the_configured_mode(self) -> None:
        """A tree built before #1348 keeps its old separate archive on disk."""
        configuration = {"target": "t", "archive_name": "libopenttd_gui.a"}
        with tempfile.TemporaryDirectory() as directory:
            build = Path(directory).resolve()
            configuration["target_dir"] = str(build / "cargo")
            for name in ("cargo", "cargo-native-test-support"):
                archive = build / name / "t/release/libopenttd_gui.a"
                archive.parent.mkdir(parents=True)
                archive.write_bytes(name.encode())
            for value, expected in (
                ("ON", "cargo"),
                ("OFF", "cargo-native-test-support"),
            ):
                (build / "CMakeCache.txt").write_text(
                    f"{migration.SHARED_TEST_ARCHIVE}:BOOL={value}\n"
                )
                with mock.patch.object(
                    migration, "rust_configuration", return_value=configuration
                ):
                    found = migration.rust_test_archive(build)
                self.assertEqual(found.read_bytes(), expected.encode())

    def test_build_targets_keeps_native_test_support_for_sanitized_candidates(
        self,
    ) -> None:
        import argparse

        cases = (
            ("candidate", "build", False, False, []),
            ("reference", "build", False, False, []),
            (
                "candidate",
                "build",
                True,
                False,
                [
                    "--target",
                    "openttd",
                    "regression_files",
                    "openttd_rust_native_test_support_build",
                ],
            ),
            (
                "reference",
                "build",
                True,
                False,
                ["--target", "openttd", "regression_files"],
            ),
            (
                "candidate",
                "simulate",
                False,
                True,
                [
                    "--target",
                    "openttd",
                    "regression_files",
                    "openttd_rust_native_test_support_build",
                ],
            ),
            (
                "reference",
                "simulate",
                False,
                True,
                ["--target", "openttd", "regression_files"],
            ),
            (
                "candidate",
                "coverage",
                False,
                False,
                ["--target", "openttd", "regression_files"],
            ),
            (
                "reference",
                "coverage",
                False,
                False,
                ["--target", "openttd", "regression_files"],
            ),
        )
        for name, action, sanitize, tsan, expected in cases:
            with self.subTest(name=name, action=action, sanitize=sanitize, tsan=tsan):
                args = argparse.Namespace(action=action, sanitize=sanitize, tsan=tsan)
                self.assertEqual(migration._build_targets(name, args), expected)


if __name__ == "__main__":
    unittest.main()
