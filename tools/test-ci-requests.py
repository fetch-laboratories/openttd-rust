#!/usr/bin/env python3
"""Exercise ci.py request, wait, retry, and enqueue commands."""

import argparse
import contextlib
import io
import itertools
import json
import shutil
import subprocess
import tempfile
import unittest
from collections.abc import Mapping, Sequence
from functools import partial
from pathlib import Path
from typing import Any, TypedDict, cast
from unittest.mock import Mock, patch
from urllib.parse import unquote

import ci
import ci_log
import source_fixture
import vcs
from ci_test_support import (
    ACTIONS,
    BASE,
    ENQUEUE_EJECTED,
    GATE_STATUS,
    HEAD,
    MERGE,
    PARENT,
    PLACEHOLDER_STATUS,
    PREVIOUS,
    PULL,
    QUICK_RUNNING,
    RUN,
    EnqueueHarness,
    EnqueueWorld,
    comment,
    gateway_error,
    job_row,
    pull_and_statuses,
    requested,
    review,
    row,
    statuses_answer,
)
from joined_check import LOCK
from validation_execution import holders

REQUIRE_STAMP = ci.require_stamp


MERGE_BASE_TRAP = ci.merge_base_trap


def setUpModule() -> None:
    """No test asks the remote for the made-up heads' merge bases."""
    unittest.enterModuleContext(patch.object(ci, "merge_base_trap", return_value=None))


class QuickCheck(TypedDict):
    """The fields of a Quick check run that `latest_quick` and `ready` read."""

    conclusion: str
    started_at: str


class RequestTests(unittest.TestCase):
    def setUp(self) -> None:
        # Stamps are tools/test-preflight.py's; these tests read only the request.
        stamp = patch.object(ci, "require_stamp")
        self.stamp = stamp.start()
        self.addCleanup(stamp.stop)
        # The one-native-run rule has its own tests, on enqueue's recorded answers.
        first = patch.object(ci, "require_first_native")
        first.start()
        self.addCleanup(first.stop)
        # So has the test merge's base.
        merge = patch.object(ci, "refuse_stale_merge")
        self.stale_merge = merge.start()
        self.addCleanup(merge.stop)

    def test_request_and_ready_need_a_stamp_before_any_change(self) -> None:
        self.stamp.side_effect = ValueError("no preflight stamp")
        args = argparse.Namespace(
            repo="example/fork",
            pr=170,
            profile="native",
            bootstrap=False,
            unstamped=None,
            diagnose=None,
            head=None,
            wait=False,
        )
        with (
            patch.object(ci, "api", side_effect=pull_and_statuses([])),
            patch.object(ci, "gh") as gh,
        ):
            for command in (ci.request, ci.ready):
                with self.assertRaisesRegex(ValueError, "no preflight stamp"):
                    command(args)
            gh.assert_not_called()
        self.assertEqual(self.stamp.call_args.args, (170, HEAD, None))
        args.unstamped = "root: a seeded control"
        with self.assertRaisesRegex(ValueError, "no preflight stamp"):
            with patch.object(ci, "api", return_value=PULL):
                ci.ready(args)
        self.assertEqual(self.stamp.call_args.args, (170, HEAD, args.unstamped))

    def ready(
        self,
        quick: list[QuickCheck],
        runs: list[ci_log.Run] | None = None,
        **pull: object,
    ) -> list[tuple]:
        """Run ready on PULL with pull's changes, `quick` as the head's checks and
        `runs` as its pull_request runs of ci-quick.yml."""

        def answers(_repository: str, path: str) -> object:
            if path.startswith("pulls/"):
                return dict(PULL, **pull)
            if "actions/workflows/ci-quick.yml/runs" in path:
                return {"workflow_runs": runs or []}
            return {"check_runs": quick}

        args = argparse.Namespace(repo="example/fork", pr=170, unstamped=None)
        with (
            patch.object(ci, "api", side_effect=answers),
            patch.object(
                ci, "gh", side_effect=lambda *a: statuses_answer(*a) or ""
            ) as gh,
            patch("builtins.print"),
        ):
            ci.ready(args)
        return [call.args for call in gh.call_args_list if call.args[0] != "api"]

    def test_ready_restarts_a_quick_that_only_skipped(self) -> None:
        mark = ("pr", "ready", "170", "--repo", "example/fork")
        skipped = QuickCheck(conclusion="skipped", started_at="2026-11-12T01:00:00Z")
        passed = QuickCheck(conclusion="success", started_at="2026-11-12T00:59:00Z")
        self.assertEqual(self.ready([skipped], draft=False), [(*mark, "--undo"), mark])
        self.assertEqual(self.ready([skipped, passed], draft=False), [mark])
        self.assertEqual(self.ready([skipped], draft=True), [mark])
        self.assertEqual(self.ready([], draft=False), [mark])

    def test_ready_marks_nothing_again_while_quick_runs(self) -> None:
        """A draft's skip with Quick's run still going is a run, not a skip to
        restart (#1063); with no such run it is restarted as before."""
        mark = ("pr", "ready", "170", "--repo", "example/fork")
        skipped = QuickCheck(conclusion="skipped", started_at="2026-11-12T01:00:00Z")
        self.assertEqual(self.ready([skipped], [QUICK_RUNNING], draft=False), [mark])
        self.assertEqual(
            self.ready(
                [skipped], [{**QUICK_RUNNING, "status": "completed"}], draft=False
            ),
            [(*mark, "--undo"), mark],
        )

    def test_ready_marks_nothing_when_the_last_read_finds_two_merge_bases(self) -> None:
        # The first read of a pushed head still has its mergeability pending.
        reads = [dict(PULL, mergeable=None), dict(PULL, mergeable=False)]
        args = argparse.Namespace(repo="example/fork", pr=170, unstamped=None)
        with (
            patch.object(ci, "api", side_effect=reads),
            patch.object(ci, "ensure_full_status", return_value=None),
            patch.object(ci, "latest_quick", return_value=None),
            patch.object(ci, "merge_base_trap", return_value="two bases"),
            patch.object(ci, "gh") as gh,
            self.assertRaisesRegex(ValueError, "^two bases, and mark it ready again"),
        ):
            ci.ready(args)
        gh.assert_not_called()

    def test_ready_refuses_a_body_without_its_attribution_line(self) -> None:
        with self.assertRaisesRegex(ValueError, "attribution line"):
            self.ready([], draft=True, body="Agent: /x")

    def test_unstamped_request_is_logged_not_checked(self) -> None:
        with (
            tempfile.TemporaryDirectory() as directory,
            patch.object(
                ci.preflight_stamp, "common_local", return_value=Path(directory)
            ),
            patch.object(ci.preflight_stamp, "stamp_for") as stamp_for,
            patch("builtins.print"),
        ):
            REQUIRE_STAMP(917, HEAD, "seeded debug-assert control")
            stamp_for.assert_not_called()
            (entry,) = (Path(directory) / "overrides.log").read_text().splitlines()
        self.assertEqual(
            {k: v for k, v in json.loads(entry).items() if k in ("kind", "reason")},
            {"kind": "unstamped", "reason": "seeded debug-assert control"},
        )

    def test_each_profile_dispatches_captured_head_on_protected_ref(self) -> None:
        for profile in ci.PROFILES:
            with tempfile.TemporaryDirectory() as directory:
                args = argparse.Namespace(
                    repo="example/fork",
                    pr=170,
                    profile=profile,
                    bootstrap=False,
                    unstamped=None,
                    diagnose=None,
                    head=None,
                    wait=False,
                    request_file=Path(directory) / "request.json",
                )
                with (
                    patch.object(ci, "api", side_effect=pull_and_statuses([])),
                    patch.object(
                        ci,
                        "gh",
                        side_effect=lambda *args: json.dumps(
                            [] if args[0] == "variable" else [[]]
                        ),
                    ) as gh,
                ):
                    request_path = ci.request(args)
                invocation = gh.call_args.args
                self.assertIn(f"head={HEAD}", invocation)
                self.assertIn(f"profile={profile}", invocation)
                self.assertEqual(
                    invocation[invocation.index("--ref") + 1], "rust-migration"
                )
                record = json.loads(cast(Path, request_path).read_text())
                self.assertEqual(record["head"], HEAD)
                self.assertEqual(record["base"], BASE)
                request_id, head = record["request"].split("-")
                self.assertEqual((len(request_id), head), (32, HEAD))

    def test_full_request_stops_on_a_head_that_already_passed(self) -> None:
        passed = {
            "context": ci.CONTEXT,
            "state": "success",
            "target_url": RUN,
            "creator": ACTIONS,
        }
        for profile, statuses, bootstrap, dispatched in (
            ("full", [passed], False, False),
            ("full", [dict(passed, state="pending")], False, True),
            ("full", [dict(passed, state="failure")], False, True),
            ("full", [dict(passed, context="Validated tree")], False, True),
            ("full", [dict(passed, creator=None)], False, True),
            (
                "full",
                [dict(passed, creator={"login": "writer", "type": "User"})],
                False,
                True,
            ),
            ("full", [dict(passed, creator=None), passed], False, True),
            # The merge-queue status on a PR head is no Full of that head.
            ("full", [dict(passed, description=ci.QUEUED)], False, True),
            ("full", [passed], True, True),
            ("native", [passed], False, True),
        ):
            with (
                self.subTest(profile=profile, statuses=statuses, bootstrap=bootstrap),
                tempfile.TemporaryDirectory() as directory,
            ):
                args = argparse.Namespace(
                    repo="example/fork",
                    pr=170,
                    profile=profile,
                    bootstrap=bootstrap,
                    unstamped=None,
                    diagnose=None,
                    head=None,
                    wait=False,
                    request_file=Path(directory) / "request.json",
                )
                with (
                    patch.object(ci, "api", side_effect=pull_and_statuses(statuses)),
                    patch.object(
                        ci,
                        "gh",
                        side_effect=lambda *args, statuses=statuses: json.dumps(
                            [] if args[0] == "variable" else [statuses]
                        ),
                    ) as gh,
                    patch("builtins.print"),
                ):
                    path = ci.request(args)
                writes = [call for call in gh.call_args_list if call.args[0] != "api"]
                self.assertEqual(bool(writes), dispatched)
                self.assertEqual(path is not None, dispatched)

    def test_queue_mode_full_request_refuses_workflow_changes(self) -> None:
        code = [{"filename": "src/game.cpp"}]
        workflow = [*code, {"filename": ".github/workflows/ci-request.yml"}]
        renamed = [
            {"filename": "a.yml", "previous_filename": ".github/workflows/a.yml"}
        ]
        for mode, profile, bootstrap, files, refused in (
            ("true", "full", False, code, False),
            ("true", "full", False, workflow, True),
            ("true", "full", False, renamed, True),
            ("true", "full", False, [], True),
            ("true", "full", False, code * 3000, True),
            ("true", "full", False, [{}], True),
            # Today's mode, diagnosis profiles and root's bootstrap are unaffected.
            ("", "full", False, workflow, False),
            ("true", "native", False, workflow, False),
            ("true", "full", True, workflow, False),
        ):
            # Root unsets every gating variable for a bootstrap request.
            variables = [] if bootstrap else [{"name": "CI_MERGE_QUEUE", "value": mode}]

            def answer(
                *args: str, files: object = files, variables: object = variables
            ) -> str:
                if args[0] == "variable":
                    return json.dumps(variables)
                if args[-1].startswith("repos/example/fork/pulls/170/files"):
                    return json.dumps([files])
                return json.dumps([[]])

            with (
                self.subTest(mode=mode, profile=profile, files=len(files)),
                tempfile.TemporaryDirectory() as directory,
            ):
                args = argparse.Namespace(
                    repo="example/fork",
                    pr=170,
                    profile=profile,
                    bootstrap=bootstrap,
                    unstamped=None,
                    diagnose=None,
                    head=None,
                    wait=False,
                    request_file=Path(directory) / "request.json",
                )
                with (
                    patch.object(ci, "api", side_effect=pull_and_statuses([])),
                    patch.object(ci, "gh", side_effect=answer) as gh,
                    patch("builtins.print"),
                ):
                    if refused:
                        with self.assertRaisesRegex(ValueError, "bootstrap Full"):
                            ci.request(args)
                    else:
                        ci.request(args)
                writes = [
                    c for c in gh.call_args_list if c.args[0] in ("workflow", "pr")
                ]
                self.assertEqual(not writes, refused)

    def test_full_request_dispatches_when_variables_are_unreadable(self) -> None:
        def answer(*args: str) -> str:
            if args[0] == "variable":
                raise subprocess.CalledProcessError(1, ["gh", *args], stderr="HTTP 403")
            return json.dumps([[]])

        with tempfile.TemporaryDirectory() as directory:
            args = argparse.Namespace(
                repo="example/fork",
                pr=170,
                profile="full",
                bootstrap=False,
                unstamped=None,
                diagnose=None,
                head=None,
                wait=False,
                request_file=Path(directory) / "request.json",
            )
            with (
                patch.object(ci, "api", side_effect=pull_and_statuses([])),
                patch.object(ci, "gh", side_effect=answer) as gh,
                patch("builtins.print"),
            ):
                self.assertIsNotNone(ci.request(args))
            self.assertEqual(gh.call_args.args[:2], ("workflow", "run"))

    def test_run_discovery_uses_unique_request_identity(self) -> None:
        record = {
            "profile": "rust",
            "pr": 170,
            "request": "unique",
            "bootstrap": False,
        }
        run = {
            "id": 1,
            "display_title": "CI rust PR 170 unique",
            "event": "workflow_dispatch",
            "head_branch": "rust-migration",
        }
        other = dict(run, id=2, display_title="CI rust PR 170 other")
        self.assertEqual(ci.find_run(record, [other, run]), run)
        self.assertIsNone(ci.find_run(record, [dict(run, head_branch="untrusted")]))
        with self.assertRaises(ValueError):
            ci.find_run(record, [run, dict(run, id=3)])

    def test_base_advance_during_run_keeps_waiting_on_unchanged_head(self) -> None:
        run = {
            "id": 123,
            "status": "completed",
            "conclusion": "success",
            "html_url": "https://github.com/example/fork/actions/runs/123",
        }
        statuses = [
            {"context": ci.CONTEXT, "target_url": run["html_url"], "state": "success"}
        ]
        for mergeable in (None, False):
            pull = dict(
                PULL,
                mergeable=mergeable,
                base={"sha": "e" * 40, "ref": "rust-migration"},
            )
            with self.assertRaisesRegex(ValueError, "conflicts|mergeability"):
                ci.validate_pull(pull)
            with tempfile.TemporaryDirectory() as directory:
                path = Path(directory) / "request.json"
                record = {
                    "schema_version": 1,
                    "repository": "example/fork",
                    "pr": 170,
                    "head": HEAD,
                    "profile": "full",
                    "run_id": 123,
                }
                ci.write_request(path, record)
                with patch.object(ci, "api", side_effect=[pull, run]):
                    self.assertEqual(ci.status(path), (record, run))
                with patch.object(
                    ci, "api", side_effect=[pull, {"statuses": statuses}]
                ):
                    ci.verify_completion(record, run)
                moved = dict(pull, head={"sha": "c" * 40})
                with patch.object(ci, "api", side_effect=[moved, run]):
                    with self.assertRaisesRegex(ValueError, "head changed"):
                        ci.status(path)

    def test_status_and_wait_report_failed_child_while_other_jobs_continue(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "request.json"
            record = {
                "schema_version": 1,
                "repository": "example/fork",
                "pr": 170,
                "head": HEAD,
                "profile": "full",
                "run_id": 123,
            }
            ci.write_request(path, record)
            run = {
                "id": 123,
                "status": "in_progress",
                "conclusion": None,
                "html_url": RUN,
            }
            failed = {
                "name": "Linux / CI",
                "conclusion": "failure",
                "html_url": RUN + "/job/1",
            }
            pages = [
                {"jobs": [{"conclusion": "success"}, {"conclusion": None}]},
                {"jobs": [failed]},
            ]
            with (
                patch.object(ci, "api", side_effect=[PULL, run]),
                patch.object(ci, "gh", return_value=json.dumps(pages)) as gh,
            ):
                _, observed = cast(tuple[dict, dict[str, Any]], ci.status(path))
                self.assertIn("--paginate", gh.call_args.args)
                self.assertIn("filter=latest", gh.call_args.args[-1])
            self.assertEqual(observed["failed_jobs"], [failed])
            self.assertEqual(observed["status"], "in_progress")
            with (
                patch.object(ci, "status", return_value=(record, observed)),
                patch.object(ci, "verify_completion") as complete,
                patch.object(ci.time, "sleep") as sleep,
            ):
                with self.assertRaisesRegex(
                    ValueError, "Failed child jobs: Linux / CI"
                ):
                    ci.wait(path, 60, 15)
                complete.assert_not_called()
                sleep.assert_not_called()
            with (
                patch.object(ci, "status", return_value=(record, observed)),
                patch("sys.argv", ["ci.py", "status", str(path)]),
                patch("builtins.print"),
            ):
                self.assertEqual(ci.main(), 1)
            ci.verify_children({"repository": "example/fork"}, {"failed_jobs": []})

    def test_wait_times_out_with_exit_2_and_names_resume_command(self) -> None:
        running = {"status": "in_progress", "html_url": RUN, "failed_jobs": []}
        record = {"profile": "full", "head": HEAD}
        clock = itertools.count(0, 100)
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "request.json"
            with (
                patch.object(ci, "status", return_value=(record, running)),
                patch.object(ci.time, "monotonic", side_effect=lambda: next(clock)),
                patch.object(ci.time, "sleep") as sleep,
                patch("builtins.print"),
            ):
                with self.assertRaisesRegex(
                    ci.WaitTimeout, f"resume with: python3 tools/ci.py wait {path}$"
                ):
                    ci.wait(path, 540, 15)
            self.assertTrue(sleep.called)
            for argv, timeout in (
                (["ci.py", "request", "170", "--wait", "--timeout", "60"], 60),
                (["ci.py", "wait", str(path), "--timeout", "120"], 120),
            ):
                with (
                    patch("sys.argv", argv),
                    patch.object(ci, "request", return_value=path),
                    patch.object(
                        ci, "wait", side_effect=ci.WaitTimeout("resume")
                    ) as waited,
                    patch("builtins.print") as printed,
                ):
                    self.assertEqual(ci.main(), 2)
                self.assertEqual(waited.call_args.args[1:], (timeout, 15, False))
                printed.assert_called_once()

    def test_successful_run_without_full_status_is_rejected(self) -> None:
        record = {
            "repository": "example/fork",
            "pr": 170,
            "head": HEAD,
            "profile": "full",
        }
        run = {
            "conclusion": "success",
            "html_url": "https://github.com/example/fork/actions/runs/123",
        }
        with patch.object(ci, "api", side_effect=[PULL, {"statuses": []}]):
            with self.assertRaisesRegex(ValueError, "did not publish"):
                ci.verify_completion(record, run)
        for state in ("pending", "failure"):
            statuses = [
                {"context": ci.CONTEXT, "target_url": run["html_url"], "state": state}
            ]
            with patch.object(ci, "api", side_effect=[PULL, {"statuses": statuses}]):
                with self.assertRaises(ValueError):
                    ci.verify_completion(record, run)


class RequestPathTests(unittest.TestCase):
    """request waits out pending mergeability; wait takes a PR number (P3)."""

    PENDING = dict(PULL, mergeable=None, merge_commit_sha=None)

    def setUp(self) -> None:
        stamp = patch.object(ci, "require_stamp")
        self.stamp = stamp.start()
        self.addCleanup(stamp.stop)
        # The one-native-run rule has its own tests, on enqueue's recorded answers.
        first = patch.object(ci, "require_first_native")
        first.start()
        self.addCleanup(first.stop)
        # So has the test merge's base.
        merge = patch.object(ci, "refuse_stale_merge")
        self.stale_merge = merge.start()
        self.addCleanup(merge.stop)
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.directory = Path(directory.name)
        requests = patch.object(ci, "REQUESTS", self.directory / "requests")
        requests.start()
        self.addCleanup(requests.stop)

    def request(
        self, *pulls: dict, **options: object
    ) -> tuple[Path | None, list[tuple[str, ...]], str, int]:
        """Run request against successive reads of the PR, on a fake clock."""
        reads = iter(pulls)
        calls: list[tuple[str, ...]] = []
        args = argparse.Namespace(
            **{
                "repo": "example/fork",
                "pr": 170,
                "profile": "native",
                "bootstrap": False,
                "unstamped": None,
                "diagnose": None,
                "head": None,
                "wait": False,
                "request_file": None,
                **options,
            }
        )
        clock = itertools.count(0, 3)
        with (
            patch.object(ci, "api", side_effect=lambda _r, _p: next(reads)),
            patch.object(ci, "gh", side_effect=lambda *a: calls.append(a) or ""),
            patch.object(ci.time, "monotonic", side_effect=lambda: next(clock)),
            patch.object(ci.time, "sleep") as sleep,
            patch("builtins.print") as printed,
        ):
            try:
                path = ci.request(args)
            finally:
                self.output = "\n".join(str(c.args[0]) for c in printed.call_args_list)
                self.calls, self.sleeps = calls, sleep.call_count
        return path, calls, self.output, sleep.call_count

    def test_a_request_older_than_the_newest_page_still_finds_its_run(self) -> None:
        """Its run left the newest 100 before anyone waited on it."""
        name = f"{'c' * 32}-{HEAD}"
        record = {
            "schema_version": 1,
            "repository": "example/fork",
            "pr": 170,
            "head": HEAD,
            "profile": "native",
            "request": name,
            "bootstrap": False,
            "created_at": "2026-11-12T00:00:00Z",
        }
        own = {
            "id": 7,
            "html_url": "own",
            "display_title": f"CI native PR 170 {name}",
            "event": "workflow_dispatch",
            "head_branch": "rust-migration",
            "created_at": "2026-11-12T00:00:01Z",
        }
        for oldest, searched, found in (
            ("2026-11-13T00:00:00Z", 1, 7),
            ("2026-11-11T00:00:00Z", 0, None),  # Its run is not listed yet.
        ):
            newest = {"workflow_runs": [dict(own, display_title="", created_at=oldest)]}
            path = self.directory / "request.json"
            path.write_text(json.dumps(record))
            with (
                self.subTest(oldest=oldest),
                patch.object(ci, "api", return_value=newest),
                patch.object(
                    ci, "gh", return_value=json.dumps([{"workflow_runs": [own]}])
                ) as gh,
            ):
                run = ci.recorded_run(path, dict(record))
                self.assertEqual(gh.call_count, searched)
                self.assertEqual(run and run["id"], found)
                self.assertEqual(json.loads(path.read_text()).get("run_id"), found)
                for call in gh.call_args_list:  # An hour's allowance for clocks.
                    self.assertIn(
                        "created=2026-11-11T23:00:00Z", unquote(call.args[-1])
                    )

    def test_a_test_merge_older_than_the_bases_actions_starts_nothing(self) -> None:
        """#1569's `native` ran an old composite action under new workflows."""
        self.stale_merge.side_effect = ValueError("stale")
        with self.assertRaisesRegex(ValueError, "stale"):
            self.request(PULL)
        self.assertEqual(self.calls, [])
        self.assertEqual(list(ci.REQUESTS.glob("*")), [])
        self.assertEqual(self.stale_merge.call_args.args, ("example/fork", 170, MERGE))
        # A bootstrap run takes its workflows from the test merge too, and `rust`
        # runs on free runners alone.
        with patch.object(ci, "label_request") as label:
            self.request(PULL, PULL, profile="full", bootstrap=True)
        label.assert_called_once()
        _, calls, _, _ = self.request(PULL, profile="rust")
        self.assertIn("profile=rust", calls[0])

    def test_pending_then_mergeable_dispatches_the_pinned_head(self) -> None:
        path, calls, output, sleeps = self.request(self.PENDING, self.PENDING, PULL)
        self.assertEqual(sleeps, 2)
        self.assertEqual(output.count(f"Waiting up to {ci.MERGEABLE_WAIT} seconds"), 1)
        ((dispatch),) = calls
        self.assertEqual(dispatch[:2], ("workflow", "run"))
        self.assertIn(f"head={HEAD}", dispatch)
        self.assertTrue(
            output.endswith(
                f"Wait for it as a background job: python3 tools/ci.py wait {path}"
            )
        )

    def test_pending_then_conflict_or_closed_stops_at_once(self) -> None:
        for label, after, message in (
            ("conflict", dict(PULL, mergeable=False), "conflicts with rust-migration"),
            ("closed", dict(self.PENDING, state="closed"), "must be open"),
        ):
            with self.subTest(label), self.assertRaisesRegex(ValueError, message):
                self.request(self.PENDING, after)
            self.assertNotIn("Requested", self.output)

    def test_a_head_that_moves_while_pending_is_followed_once(self) -> None:
        # Just after a push GitHub still answers with the previous head.
        stale = dict(self.PENDING, head={"sha": PREVIOUS})
        path, calls, output, _ = self.request(stale, PULL, PULL)
        self.assertIsNotNone(path)
        self.assertIn("requesting for the new head", output)
        ((dispatch),) = calls
        self.assertIn(f"head={HEAD}", dispatch)
        self.assertEqual(
            [c.args[1] for c in self.stamp.call_args_list], [PREVIOUS, HEAD]
        )
        # A head that moves again is refused, and so is any move from a named head.
        moved = dict(PULL, head={"sha": PARENT})
        with self.assertRaisesRegex(ci.HeadMoved, "head changed"):
            self.request(stale, PULL, self.PENDING, moved)
        self.assertNotIn("Requested", self.output)
        named = dict(self.PENDING, head={"sha": PREVIOUS})
        with self.assertRaisesRegex(ci.HeadMoved, "head changed"):
            self.request(named, PULL, head=PREVIOUS)
        self.assertNotIn("requesting for the new head", self.output)

    def test_conflict_is_worded_apart_from_pending(self) -> None:
        with self.assertRaisesRegex(ValueError, "merge origin/rust-migration"):
            self.request(dict(PULL, mergeable=False))
        self.assertNotIn("Waiting", self.output)
        # Pending past the bound stops without dispatching, and says so.
        with self.assertRaisesRegex(ci.MergeabilityPending, "still computing"):
            self.request(*[self.PENDING] * (ci.MERGEABLE_WAIT // 3 + 2))
        self.assertNotIn("Requested", self.output)

    def test_head_option_refuses_another_remote_head(self) -> None:
        # GitHub keeps answering with another head: refused at the bound.
        reads = [PULL] * (ci.MERGEABLE_WAIT // 3 + 2)
        with self.assertRaisesRegex(ValueError, f"head on GitHub is {HEAD}, not"):
            self.request(*reads, head=PREVIOUS)
        self.assertEqual(self.output.count("waiting up to"), 1)
        self.stamp.assert_not_called()
        # Just after a push the first read shows the old head, then the pushed one.
        stale = dict(PULL, head={"sha": PREVIOUS})
        path, calls, output, sleeps = self.request(stale, PULL, PULL, head=HEAD)
        self.assertIsNotNone(path)
        self.assertEqual(sleeps, 1)
        self.assertIn(f"head={HEAD}", calls[0])
        path, calls, _, _ = self.request(PULL, head=HEAD[:12])
        self.assertIsNotNone(path)
        self.assertEqual(calls[0][:2], ("workflow", "run"))
        with patch("sys.argv", ["ci.py", "request", "170", "--head", "main"]):
            with patch("sys.stderr"), self.assertRaises(SystemExit):
                ci.main()

    def checkout(self, branch: str = "feature", url: str = "") -> tuple[str, str]:
        """A clone on BRANCH whose origin is URL, with origin/BRANCH at its HEAD,
        as ci.py's own checkout; returns the HEAD and an earlier commit."""
        root = self.directory / "checkout"
        git = partial(subprocess.run, cwd=root, check=True, capture_output=True)
        root.mkdir()
        git(["git", "init", "--quiet", "-b", branch])
        url = url or "https://github.com/example/fork.git"
        git(["git", "remote", "add", "origin", url])
        for message in ("Add: one", "Add: two"):
            git(
                ["git", "-c", "user.name=t", "-c", "user.email=t@t", "commit"]
                + ["--quiet", "--allow-empty", "-m", message]
            )
        rev = partial(subprocess.check_output, cwd=root, text=True)
        head = rev(["git", "rev-parse", "HEAD"]).strip()
        git(["git", "update-ref", f"refs/remotes/origin/{branch}", head])
        root_patch = patch.object(ci.vcs, "ROOT", root)
        root_patch.start()
        self.addCleanup(root_patch.stop)
        self.git = git
        return head, rev(["git", "rev-parse", "HEAD~1"]).strip()

    def pull(
        self, sha: str, repository: str = "example/fork", **fields: object
    ) -> dict:
        head = ci.PullHead(sha=sha, ref="feature", repo={"full_name": repository})
        return dict(PULL, head=head, **fields)

    def test_the_prs_checkout_waits_for_its_pushed_head(self) -> None:
        # The two cases of 2026-11-24: the first read still shows the old head.
        local, previous = self.checkout()
        stale, pushed = self.pull(previous), self.pull(local)
        path, calls, output, sleeps = self.request(stale, pushed, pushed)
        self.assertIsNotNone(path)
        self.assertEqual(sleeps, 1)
        ((dispatch),) = calls
        self.assertIn(f"head={local}", dispatch)
        self.assertIn(f"Using this checkout's HEAD {local}", output)

    def test_another_branch_or_a_detached_head_reads_github(self) -> None:
        local, previous = self.checkout(branch="other")
        path, calls, output, sleeps = self.request(self.pull(previous))
        self.assertEqual((sleeps, len(calls)), (0, 1))
        self.assertIn(f"head={previous}", calls[0])
        self.git(["git", "switch", "--quiet", "--detach", "HEAD"])
        path, calls, output, sleeps = self.request(self.pull(previous))
        self.assertIsNotNone(path)
        self.assertEqual(sleeps, 0)
        self.assertIn(f"head={previous}", calls[0])
        self.assertNotIn("this checkout", output)

    def test_an_unpushed_or_stale_checkout_refuses_at_once(self) -> None:
        local, previous = self.checkout()
        commit = ["git", "-c", "user.name=t", "-c", "user.email=t@t", "commit"]
        # Ahead: a commit made after the last push.
        self.git([*commit, "--quiet", "--allow-empty", "-m", "Add: unpushed"])
        ahead = ci.checkout_git("rev-parse", "HEAD")
        # Behind: origin has a commit this checkout lacks.
        cases = {"ahead": (ahead, local), "behind": (previous, local)}
        for name, (head, tracking) in cases.items():
            with self.subTest(name=name):
                self.git(["git", "reset", "--quiet", "--hard", head])
                self.git(["git", "update-ref", "refs/remotes/origin/feature", tracking])
                with self.assertRaisesRegex(
                    ValueError, "push, update the checkout"
                ) as caught:
                    self.request(self.pull(local))
                self.assertIn(head, str(caught.exception))
                self.assertIn(tracking, str(caught.exception))
                self.assertEqual((self.calls, self.sleeps), ([], 0))

    def test_a_same_named_branch_of_another_repository_reads_github(self) -> None:
        for url in (
            "git@github.com:example/other.git",
            "https://mirror-github.com/example/fork.git",
        ):
            with self.subTest(url=url):
                shutil.rmtree(self.directory / "checkout", ignore_errors=True)
                local, previous = self.checkout(url=url)
                path, calls, _, sleeps = self.request(self.pull(previous))
                self.assertEqual(sleeps, 0)
                self.assertIn(f"head={previous}", calls[0])

    def test_remote_urls_name_a_github_repository_only_on_github(self) -> None:
        cases = {
            "https://github.com/example/fork.git": "example/fork",
            "https://token@github.com/example/fork": "example/fork",
            "ssh://git@github.com:22/example/fork.git": "example/fork",
            "ssh://git@github.com/example/fork.git": "example/fork",
            "git@github.com:example/fork.git": "example/fork",
            "github.com:example/fork": "example/fork",
            "https://mirror-github.com/example/fork.git": None,
            "https://mirror.example?x@github.com/example/fork.git": None,
            "https://github.com.example/example/fork.git": None,
            "git@github.com:/example/fork.git": None,
            "https://github.com/example/fork/extra": None,
            "/srv/git/fork.git": None,
        }
        for url, expected in cases.items():
            with self.subTest(url=url):
                self.assertEqual(ci.github_repository(url), expected)

    def test_an_upstream_on_another_remote_does_not_name_the_branch(self) -> None:
        local, previous = self.checkout(branch="work")
        self.git(
            ["git", "remote", "add", "fork", "https://github.com/example/fork.git"]
        )
        self.git(["git", "update-ref", "refs/remotes/fork/feature", local])
        self.git(["git", "config", "branch.work.remote", "fork"])
        self.git(["git", "config", "branch.work.merge", "refs/heads/feature"])
        path, calls, output, sleeps = self.request(self.pull(previous))
        self.assertEqual(sleeps, 0)
        self.assertIn(f"head={previous}", calls[0])
        # On origin the same upstream names the PR's branch.
        self.git(["git", "config", "branch.work.remote", "origin"])
        self.git(["git", "update-ref", "refs/remotes/origin/feature", local])
        path, calls, output, sleeps = self.request(self.pull(local))
        self.assertIn(f"Using this checkout's HEAD {local}", output)

    def test_the_checkout_pin_is_not_retried_on_another_head(self) -> None:
        local, previous = self.checkout()
        pending = self.pull(local, mergeable=None, merge_commit_sha=None)
        with self.assertRaisesRegex(
            ValueError, f"checkout's HEAD {local} was the head"
        ):
            self.request(pending, self.pull(previous))
        self.assertEqual(self.calls, [])

    def test_an_explicit_head_wins_over_the_checkout(self) -> None:
        local, previous = self.checkout()
        path, calls, output, sleeps = self.request(self.pull(previous), head=previous)
        self.assertEqual(sleeps, 0)
        self.assertIn(f"head={previous}", calls[0])
        self.assertNotIn("this checkout", output)

    def test_request_with_wait_prints_no_separate_wait_command(self) -> None:
        _, _, output, _ = self.request(PULL, wait=True)
        self.assertNotIn("Wait for it", output)

    def record(self, name: str, **fields: object) -> Path:
        record = {
            "schema_version": 1,
            "repository": "example/fork",
            "pr": 170,
            "head": HEAD,
            "profile": "native",
            "request": f"{name}-{HEAD}",
            "bootstrap": False,
            "created_at": "2026-11-12T01:00:00Z",
            **fields,
        }
        path = ci.REQUESTS / f"{name}.json"
        ci.write_request(path, record)
        return path

    def wait_pr(
        self, *extra: str, runs: list[list[ci_log.Run]] | None = None
    ) -> tuple[int, Path | None, str, list[tuple[str, ...]]]:
        """Run `ci.py wait 170 ...`, recording the request file wait was given."""
        calls: list[tuple[str, ...]] = []

        def gh(*args: str) -> str:
            calls.append(args)
            return json.dumps([{"workflow_runs": page} for page in runs or []])

        pull = dict(PULL, number=170, created_at="2026-11-11T00:00:00Z")
        argv = ["ci.py", "wait", "170", "--repo", "example/fork", *extra]
        with (
            patch.object(ci, "api", return_value=pull),
            patch.object(ci, "gh", side_effect=gh),
            patch.object(ci, "wait") as waited,
            patch("sys.argv", argv),
            patch("builtins.print") as printed,
            patch("sys.stderr") as stderr,
        ):
            code = ci.main()
        output = "\n".join(str(c.args[0]) for c in printed.call_args_list)
        output += "".join(str(c.args[0]) for c in stderr.write.call_args_list)
        path = waited.call_args.args[0] if waited.called else None
        return code, path, output, calls

    def test_wait_on_a_pr_takes_the_newest_local_record_at_head(self) -> None:
        self.record("old", created_at="2026-11-12T00:00:00Z")
        newest = self.record("new", run_url=RUN)
        self.record("moved", head=PREVIOUS, created_at="2026-11-12T09:00:00Z")
        self.record("label", bootstrap=True, created_at="2026-11-12T09:00:00Z")
        code, path, output, calls = self.wait_pr()
        self.assertEqual((code, path), (0, newest))
        self.assertIn(f"newest native request for PR #170 at {HEAD}", output)
        self.assertIn(f"(from local record): {RUN}", output)
        self.assertEqual(len(calls), 1)

    def test_wait_on_a_pr_finds_a_remote_request_through_every_page(self) -> None:
        older = requested("native", "c" * 32, "2026-11-12T01:00:00Z")
        newer = requested("native", "e" * 32, "2026-11-12T03:00:00Z")
        foreign = [newer.copy() for _ in range(3)]
        foreign[0]["display_title"] = f"CI native PR 171 x-{HEAD}"
        foreign[1]["display_title"] = f"CI native PR 170 x-{PREVIOUS}"
        foreign[2]["head_branch"] = "untrusted"
        code, path, output, calls = self.wait_pr(runs=[[older, *foreign], [newer]])
        self.assertEqual(code, 0)
        self.assertEqual(path, ci.REQUESTS / f"{'e' * 32}-{HEAD}.json")
        record = json.loads(cast(Path, path).read_text())
        self.assertEqual((record["run_id"], record["profile"]), (3, "native"))
        self.assertIn("(from GitHub)", output)
        ((query),) = calls
        self.assertIn("--paginate", query)
        self.assertIn("created=2026-11-11T00%3A00%3A00Z..", query[-1])

    def test_wait_on_a_pr_chooses_among_local_and_remote_requests(self) -> None:
        local = self.record("c" * 32, created_at="2026-11-12T01:00:00Z")
        remote = requested("native", "e" * 32, "2026-11-12T02:00:00Z")
        # The local request is on GitHub too: one request, not two.
        listed = requested("native", "c" * 32, "2026-11-12T01:00:00Z")
        code, path, output, calls = self.wait_pr(runs=[[listed, remote]])
        self.assertEqual(code, 0)
        self.assertEqual(path, ci.REQUESTS / f"{'e' * 32}-{HEAD}.json")
        self.assertIn("(from GitHub)", output)
        self.assertEqual(len(calls), 1)
        # A newer local request GitHub does not list yet is still the newest.
        newest = self.record("f" * 32, created_at="2026-11-12T03:00:00Z")
        code, path, output, _ = self.wait_pr(runs=[[listed, remote]])
        self.assertEqual((code, path), (0, newest))
        self.assertIn("(from local record)", output)
        # With a newer remote request of another profile, that one is followed
        # and the other is named with the command that waits on it.
        rust = requested("rust", "a" * 32, "2026-11-12T04:00:00Z")
        code, path, output, _ = self.wait_pr(runs=[[listed, rust]])
        self.assertEqual((code, path), (0, ci.REQUESTS / f"{'a' * 32}-{HEAD}.json"))
        self.assertIn("also has a native request", output)
        self.assertIn("wait 170 --profile native", output)
        self.assertTrue(local.exists())

    def test_wait_on_a_pr_with_several_profiles_follows_the_newest(self) -> None:
        native = self.record("native")
        rust = self.record("rust", profile="rust", created_at="2026-11-12T05:00:00Z")
        code, path, output, _ = self.wait_pr()
        self.assertEqual((code, path), (0, rust))
        self.assertIn("also has a native request", output)
        self.assertIn("wait 170 --profile native", output)
        code, path, _, _ = self.wait_pr("--profile", "native")
        self.assertEqual((code, path), (0, native))

    def test_wait_on_a_pr_without_a_request_names_the_request_command(self) -> None:
        self.record("native")
        code, _, output, calls = self.wait_pr("--profile", "full")
        self.assertEqual(code, 1)
        self.assertIn("request 170 --profile full --wait", output)
        self.assertEqual(len(calls), 1)

    def test_wait_on_a_file_rejects_pr_options(self) -> None:
        path = self.record("native")
        with (
            patch("sys.argv", ["ci.py", "wait", str(path), "--profile", "rust"]),
            patch.object(ci, "wait") as waited,
            patch("sys.stderr"),
        ):
            self.assertEqual(ci.main(), 1)
        waited.assert_not_called()


class RetryTests(unittest.TestCase):
    """Reads survive a gateway error; nothing that writes is repeated (#1013)."""

    # The merge calls the last enqueue_after made.
    merge_calls = 0

    def run_gh(
        self, failures: int, *args: str
    ) -> tuple[str | None, list[tuple[str, ...]], Exception | None]:
        calls: list[tuple[str, ...]] = []

        def flaky(*arguments: str, **_: object) -> str:
            calls.append(arguments)
            if len(calls) <= failures:
                raise gateway_error(*arguments)
            return "answer\n"

        with (
            patch.object(ci.vcs, "gh", side_effect=flaky),
            patch.object(ci.time, "sleep"),
            patch("sys.stderr"),
        ):
            try:
                return ci.gh(*args), calls, None
            except subprocess.CalledProcessError as error:
                return None, calls, error

    def test_the_queue_read_is_a_read_and_the_new_writes_are_not(self) -> None:
        self.assertIn("mergeable", ci.QUEUE_STATE)
        self.assertTrue(
            ci.read_only(("api", "graphql", "-f", f"query={ci.QUEUE_STATE}"))
        )
        for write in (
            ("workflow", "run", "ci-invalidate.yml", "--ref", "rust-migration"),
            ("pr", "merge", "170", "--repo", "x/y", "--disable-auto"),
            ("variable", "delete", "CI_ON_DEMAND", "--repo", "x/y"),
            ("variable", "set", "CI_ON_DEMAND", "--body", "true", "--repo", "x/y"),
        ):
            self.assertFalse(ci.read_only(write))

    def test_a_read_that_fails_once_with_a_502_succeeds(self) -> None:
        queue = ("api", "graphql", "-f", f"query={ci.QUEUE_STATE}", "-F", "n=1")
        for read in (
            ("api", "repos/x/y/pulls/1"),
            ("api", "--paginate", "--slurp", "repos/x/y/actions/runs"),
            ("variable", "list", "--repo", "x/y"),
            ("repo", "view", "--json", "nameWithOwner"),
            ("pr", "list", "--repo", "x/y", "--state", "open"),
            queue,
            ("api", "graphql", "-f", f"query={ci.BASE_QUEUE}", "-F", "branch=b"),
        ):
            with self.subTest(read=read[:2]):
                answer, calls, _ = self.run_gh(1, *read)
                self.assertEqual((answer, len(calls)), ("answer", 2))
                _, calls, error = self.run_gh(5, *read)
                self.assertEqual(len(calls), ci.READ_ATTEMPTS)
                self.assertIsNotNone(error)

    def test_a_waiting_command_outlasts_a_dropped_connection(self) -> None:
        dropped = subprocess.CalledProcessError(
            1, "gh", stderr="dial tcp 140.82.114.6:443: i/o timeout"
        )
        gone = subprocess.CalledProcessError(1, "gh", stderr="Not Found (HTTP 404)")
        # An answer that quotes such an error is still an answer.
        answer = subprocess.CalledProcessError(
            1, "gh", output="i/o timeout", stderr="Not Found (HTTP 404)"
        )
        many = ci.WAIT_ATTEMPTS - 1
        boot = [
            "bootstrap",
            "170",
            "--agent",
            "/root/routine",
            "--model",
            "m",
            "--effort",
            "high",
        ]
        for argv, failures, calls, code in (
            (["queue-wait", "170"], [dropped] * many, many + 1, 0),
            (["queue-wait", "170"], [dropped] * (many + 1), many + 1, 1),
            (["queue-wait", "170"], [gone], 1, 1),
            (["queue-wait", "170"], [answer], 1, 1),
            (["wait", "170"], [dropped] * many, many + 1, 0),
            (["request", "170", "--wait"], [dropped] * many, many + 1, 0),
            (["ready", "170", "--wait"], [dropped] * many, many + 1, 0),
            (["ready", "170"], [dropped] * many, ci.READ_ATTEMPTS, 1),
            (["state", "170"], [dropped] * many, ci.READ_ATTEMPTS, 1),
            (boot, [dropped] * many, many + 1, 0),
            ([*boot, "--no-wait"], [dropped] * many, ci.READ_ATTEMPTS, 1),
        ):
            with (
                self.subTest(argv=argv, failures=len(failures)),
                patch.object(ci.vcs, "gh", side_effect=[*failures, "{}"]) as gh,
                patch.object(ci, "dispatch", lambda _: ci.gh("api", "x")),
                patch.object(ci.time, "sleep") as sleep,
                patch.object(ci, "attempts_now", ci.READ_ATTEMPTS),
                patch("sys.argv", ["ci.py", *argv]),
                patch("sys.stderr", new_callable=io.StringIO) as err,
            ):
                self.assertEqual(ci.main(), code)
                self.assertEqual(gh.call_count, calls)
                self.assertEqual(err.getvalue().count("trying again"), calls - 1)
                pauses = [call.args[0] for call in sleep.call_args_list]
                self.assertLessEqual(max(pauses, default=0), ci.LONGEST_PAUSE)

    def branch_queue(self, queue: object) -> tuple[ci.BranchQueue, tuple[str, ...]]:
        answer = json.dumps({"data": {"repository": {"mergeQueue": queue}}})
        with patch.object(ci, "gh", return_value=answer) as gh:
            read = ci.branch_queue("owner/name", "rust-migration")
        (arguments,) = (call.args for call in gh.call_args_list)
        return read, arguments

    def test_an_empty_base_queue_reads_as_empty(self) -> None:
        read, arguments = self.branch_queue({"entries": {"totalCount": 0, "nodes": []}})
        self.assertEqual(read, ci.BranchQueue((), 0))
        self.assertTrue(ci.read_only(arguments))
        self.assertEqual(arguments[2:4], ("--hostname", "github.com"))
        for value in ("owner=owner", "name=name", "branch=rust-migration"):
            # -f: a name such as 2048 must stay a String, not become an Int.
            self.assertEqual(arguments[arguments.index(value) - 1], "-f")

    def test_a_queued_base_names_each_pr_and_counts_past_the_page(self) -> None:
        nodes = [
            {"state": "QUEUED", "position": 1, "pullRequest": {"number": 1066}},
            {"state": "AWAITING_CHECKS", "position": 2, "pullRequest": {"number": 7}},
        ]
        read, _ = self.branch_queue({"entries": {"totalCount": 14, "nodes": nodes}})
        self.assertEqual(read.total, 14)
        self.assertEqual(
            read.entries,
            (
                {"state": "QUEUED", "position": 1, "number": 1066},
                {"state": "AWAITING_CHECKS", "position": 2, "number": 7},
            ),
        )
        self.assertEqual(
            ci.entry_text(read.entries[1]), "queued awaiting_checks at position 2"
        )

    def test_a_missing_base_queue_is_a_failed_read(self) -> None:
        node = {"state": "QUEUED", "position": 1, "pullRequest": None}
        for queue in (
            None,
            {"entries": None},
            {"entries": {"totalCount": 1, "nodes": None}},
            {"entries": {"totalCount": 1, "nodes": [None]}},
            {"entries": {"totalCount": 1, "nodes": [node]}},
            {"entries": {"totalCount": None, "nodes": []}},
        ):
            with (
                self.subTest(queue=queue),
                self.assertRaisesRegex(ci.QueueUnread, "owner/name rust-migration"),
            ):
                self.branch_queue(queue)

    def test_an_ordinary_number_is_no_gateway_error(self) -> None:
        for text, expected in (
            ("gh: HTTP 502: Bad Gateway (https://api.github.com/graphql)", True),
            ("HTTP 504: Gateway Timeout", True),
            ("error: 503 Service Unavailable", True),
            ("gh: Pull request #502 is already merged", False),
            ("run 503 not found (HTTP 404)", False),
            ("gh: Bad credentials (HTTP 401)", True),
            ("gh: Requires authentication (HTTP 401)", False),
            ("gh: Not Found (HTTP 404)", False),
            # What ended a queue-wait on #1385, and its kind (#1411).
            (
                'Post "https://api.github.com/graphql": dial tcp 140.82.114.6:443: '
                "i/o timeout",
                True,
            ),
            ('Get "https://api.github.com/x": net/http: TLS handshake timeout', True),
            ("read tcp 10.0.0.1:5->140.82.1.1:443: connection reset by peer", True),
            ('Get "https://api.github.com/x": EOF', True),
            ("dial tcp: lookup api.github.com: no such host", True),
            ("error connecting to api.github.com", True),
            ("gh: Merge conflict: dialogue timeout (HTTP 409)", False),
        ):
            error = subprocess.CalledProcessError(1, "gh", stderr=text)
            self.assertEqual(ci.transient(error), expected, text)

    def test_a_read_answered_bad_credentials_twice_returns_the_third_answer(
        self,
    ) -> None:
        calls: list[tuple[str, ...]] = []

        def unauthorized(*arguments: str, **_: object) -> str:
            calls.append(arguments)
            if len(calls) <= 2 or arguments[1] == "-X":
                raise subprocess.CalledProcessError(
                    1, ["gh", *arguments], stderr="gh: Bad credentials (HTTP 401)"
                )
            return "answer\n"

        with (
            patch.object(ci.vcs, "gh", side_effect=unauthorized),
            patch.object(ci.time, "sleep"),
            patch("sys.stderr"),
        ):
            self.assertEqual(ci.gh("api", "repos/x/y/pulls/1"), "answer")
            self.assertEqual(len(calls), 3)
            calls.clear()
            with self.assertRaises(subprocess.CalledProcessError):
                ci.gh("api", "-X", "PATCH", "repos/x/y/issues/comments/1")
            self.assertEqual(len(calls), 1)

    def test_writes_and_other_errors_are_not_repeated(self) -> None:
        for write in (
            ("workflow", "run", "ci-request.yml", "-f", "pr=1"),
            ("pr", "merge", "1", "--merge"),
            ("run", "rerun", "1", "--failed"),
            ("variable", "set", "CI_MACOS_HEAVY", "--body", "x"),
            ("api", "-X", "PATCH", "repos/x/y/issues/comments/1"),
            ("api", "repos/x/y/issues/1/comments", "-f", "body=x"),
            ("api", "graphql", "-f", "query=mutation { x }"),
        ):
            with self.subTest(write=write[:2]):
                _, calls, error = self.run_gh(1, *write)
                self.assertEqual(len(calls), 1)
                self.assertIsNotNone(error)
        with (
            patch.object(
                ci.vcs,
                "gh",
                side_effect=subprocess.CalledProcessError(1, "gh", stderr="HTTP 404"),
            ) as called,
            self.assertRaises(subprocess.CalledProcessError),
        ):
            ci.gh("api", "repos/x/y/pulls/1")
        self.assertEqual(called.call_count, 1)

    def enqueue_after(
        self,
        merge_failures: int,
        queued_after_failure: bool,
        state_failures: int,
        mergeable: str = "MERGEABLE",
    ) -> tuple[str, int]:
        """enqueue with gh's merge and queue-state calls failing as given."""
        merges = 0
        states = 0
        entry = {"state": "QUEUED", "position": 1}

        def fake(*args: str, **_: object) -> str:
            nonlocal merges, states
            if args[:2] == ("pr", "merge"):
                merges += 1
                self.merge_calls = merges
                if merges <= merge_failures:
                    raise gateway_error(*args)
                return ""
            states += 1
            if states <= state_failures:
                raise gateway_error(*args)
            queued = merges > merge_failures or queued_after_failure
            pull = {
                "mergeQueueEntry": entry if queued else None,
                "autoMergeRequest": None,
                "mergeable": mergeable,
            }
            return json.dumps({"data": {"repository": {"pullRequest": pull}}})

        args = argparse.Namespace(
            repo="example/fork", pr=170, retry=None, no_recheck=None, override=None
        )
        with (
            patch.object(ci.vcs, "gh", side_effect=fake),
            patch.object(ci, "api", return_value=PULL),
            patch.object(
                ci, "checked_gate", return_value=(HEAD, ci.PrRuns([], []), [], [])
            ),
            patch.object(ci, "requeue_gate"),
            patch.object(ci, "refuse_clash"),
            patch.object(ci.joined_check, "locked"),
            patch.object(ci, "clone_local"),
            patch.object(ci, "stacked_on", return_value=([], set())),
            patch.object(ci, "ensure_full_status", return_value=None),
            patch.object(ci.time, "sleep"),
            patch("sys.stderr"),
            patch("builtins.print"),
        ):
            return ci.enqueue(args), merges

    def test_a_lost_merge_answer_on_a_conflicting_pr_is_not_retried(self) -> None:
        with self.assertRaisesRegex(ValueError, "conflicts with rust-migration"):
            self.enqueue_after(1, False, 0, mergeable="CONFLICTING")
        self.assertEqual(self.merge_calls, 1)

    def test_enqueue_survives_a_502_on_the_merge_or_the_queue_read(self) -> None:
        # The merge took effect though its answer was lost: no second merge.
        self.assertEqual(self.enqueue_after(1, True, 0), ("queued at position 1", 1))
        # It did not: one more merge.
        self.assertEqual(self.enqueue_after(1, False, 0), ("queued at position 1", 2))
        # The merge answered; the queue-state read after it is retried.
        self.assertEqual(self.enqueue_after(0, False, 1), ("queued at position 1", 1))


class RunWaitTests(unittest.TestCase):
    """wait --run, --complete and the Quick waits, on a fake clock (#1013)."""

    def wait_run(
        self,
        argv: list[str],
        reads: list[tuple[str, str | None, list[ci_log.Job]]],
        latest: int | None = 1,
    ) -> tuple[int, str, list[str]]:
        """`reads` are successive (status, conclusion, jobs) of the attempt."""
        steps = iter(reads)
        paths: list[str] = []
        current: dict[str, Any] = {}

        def api(_repository: str, path: str) -> dict[str, Any]:
            paths.append(path)
            if path == "actions/runs/123":
                if latest is None:  # The latest-attempt lookup fails.
                    raise subprocess.CalledProcessError(1, "gh", stderr="HTTP 502")
                return {"run_attempt": latest}
            status, conclusion, jobs = next(steps, reads[-1])
            current["jobs"] = jobs
            return {"status": status, "conclusion": conclusion}

        def jobs(_repository: str, _run: int, attempt: int | None) -> list[object]:
            paths.append(f"jobs of attempt {attempt}")
            return current["jobs"]

        clock = itertools.count(0, 10)
        with (
            patch.object(ci, "api", side_effect=api),
            patch.object(ci, "run_jobs", side_effect=jobs),
            patch.object(ci, "failure_logs") as self.logs,
            patch.object(ci.time, "monotonic", side_effect=lambda: next(clock)),
            patch.object(ci.time, "sleep"),
            patch("sys.argv", ["ci.py", "wait", *argv, "--repo", "example/fork"]),
            patch("builtins.print") as printed,
            patch("sys.stderr") as stderr,
        ):
            code = ci.main()
        output = "\n".join(str(c.args[0]) for c in printed.call_args_list)
        output += "".join(str(c.args[0]) for c in stderr.write.call_args_list)
        return code, output, paths

    FAILED = job_row(1, "native / build", "failure")
    RUNNING = job_row(2, "platform / Windows", None)
    PASSED = job_row(2, "platform / Windows", "success")

    def test_complete_outlives_a_failed_job_and_exits_1_at_completion(self) -> None:
        reads: list[tuple[str, str | None, list[ci_log.Job]]] = [
            ("in_progress", None, [self.FAILED, self.RUNNING]),
            ("in_progress", None, [self.FAILED, self.RUNNING]),
            ("completed", "failure", [self.FAILED, self.PASSED]),
        ]
        code, output, paths = self.wait_run(["--run", "123", "--complete"], reads)
        self.assertEqual(code, 1)
        self.assertEqual(output.count("failed job: native / build"), 1)
        self.assertIn("gh run rerun 123 --failed", output)
        self.assertEqual(paths.count("actions/runs/123/attempts/1"), 3)
        # Without --complete the first failed job ends the wait.
        code, output, paths = self.wait_run(["--run", "123"], reads)
        self.assertEqual(code, 1)
        self.assertEqual(paths.count("actions/runs/123/attempts/1"), 1)
        self.assertIn("wait with --complete", output)
        # A passing run exits 0.
        code, _, _ = self.wait_run(["--run", RUN], [("completed", "success", [])])
        self.assertEqual(code, 0)

    def test_an_attempt_url_pins_that_attempt_and_resumes_on_it(self) -> None:
        url = RUN + "/attempts/1"
        code, output, paths = self.wait_run(
            ["--run", url, "--timeout", "30"],
            [("in_progress", None, [self.RUNNING])],
            latest=2,
        )
        self.assertEqual(code, 2)
        self.assertNotIn("actions/runs/123", paths)
        self.assertTrue(all("attempts/2" not in p for p in paths))
        self.assertIn(f"wait --run {url}", output)
        # Without one, the latest attempt read at the start is pinned.
        code, output, paths = self.wait_run(
            ["--run", "123", "--complete", "--timeout", "30"],
            [("in_progress", None, [self.RUNNING])],
            latest=2,
        )
        self.assertEqual(code, 2)
        self.assertIn("jobs of attempt 2", paths)
        self.assertIn(f"wait --run {RUN}/attempts/2 --complete", output)

    def test_a_pinned_attempts_failure_summary_reads_that_attempt(self) -> None:
        failed: list[tuple[str, str | None, list[ci_log.Job]]] = [
            ("completed", "failure", [self.FAILED])
        ]
        code, output, _ = self.wait_run(["--run", RUN + "/attempts/1"], failed, 2)
        self.assertEqual(code, 1)
        self.assertEqual(self.logs.call_args.args, ("example/fork", 123, 1))
        code, output, _ = self.wait_run(
            ["--run", RUN + "/attempts/1", "--complete"], failed, 2
        )
        self.assertEqual(self.logs.call_args.args, ("example/fork", 123, 1))
        self.assertIn("reruns attempt 2's failed jobs, not attempt 1's", output)

    def test_a_failed_attempt_lookup_keeps_the_pinned_summary(self) -> None:
        failed: list[tuple[str, str | None, list[ci_log.Job]]] = [
            ("completed", "failure", [self.FAILED])
        ]
        code, output, _ = self.wait_run(
            ["--run", RUN + "/attempts/1", "--complete"], failed, None
        )
        self.assertEqual(code, 1)
        self.assertIn("gh run rerun 123 --failed", output)
        self.assertEqual(self.logs.call_args.args, ("example/fork", 123, 1))

    def test_a_bare_number_is_still_a_pr(self) -> None:
        with (
            patch.object(ci, "resolve_request", return_value=Path("r.json")) as found,
            patch.object(ci, "wait") as waited,
            patch("sys.argv", ["ci.py", "wait", "123", "--repo", "example/fork"]),
        ):
            self.assertEqual(ci.main(), 0)
        self.assertEqual(found.call_args.args[1:], (123, None))
        self.assertEqual(waited.call_args.args[0], Path("r.json"))

    # What `ready` finds among the open PRs.
    clashes: Sequence[ci.Clash] = ()

    def quick(
        self,
        argv: list[str],
        checks: list[dict[str, object] | None],
        draft: bool = True,
        heads: list[str] | None = None,
        runs: list[ci_log.Run] | None = None,
    ) -> tuple[int, str, list[tuple[str, ...]]]:
        """Run argv against successive Quick check runs of the PR's head; the PR
        is a draft until marked ready, its head follows `heads`, and `runs` are
        its pull_request runs of ci-quick.yml."""
        reads = iter(checks)
        moves = iter(heads or [])
        calls: list[tuple[str, ...]] = []

        self.pull_reads = 0

        def api(_repository: str, path: str) -> dict[str, Any]:
            if path == "pulls/170":
                self.pull_reads += 1
                marked = any(call[:2] == ("pr", "ready") for call in calls)
                head = next(moves, (heads or [HEAD])[-1])
                return dict(PULL, draft=draft and not marked, head={"sha": head})
            if "actions/workflows/ci-quick.yml/runs" in path:
                return {"workflow_runs": runs or []}
            check = next(reads, checks[-1])
            return {"check_runs": [check] if check else []}

        clock = itertools.count(0, 10)
        with (
            patch.object(ci, "api", side_effect=api),
            patch.object(
                ci,
                "gh",
                side_effect=lambda *a: statuses_answer(*a) or calls.append(a) or "",
            ),
            patch.object(ci, "require_stamp"),
            patch.object(ci, "finished_clashes", return_value=self.clashes),
            patch.object(ci, "two_base_notes", return_value=[]),
            patch.object(ci, "failure_logs"),
            patch.object(ci.time, "monotonic", side_effect=lambda: next(clock)),
            patch.object(ci.time, "sleep"),
            patch("sys.argv", ["ci.py", *argv, "--repo", "example/fork"]),
            patch("builtins.print") as printed,
            patch("sys.stderr") as stderr,
        ):
            code = ci.main()
        output = "\n".join(str(c.args[0]) for c in printed.call_args_list)
        output += "".join(str(c.args[0]) for c in stderr.write.call_args_list)
        return code, output, calls

    def check(self, status: str, conclusion: str | None) -> dict[str, object]:
        return {
            "status": status,
            "conclusion": conclusion,
            "started_at": "2026-11-12T01:00:00Z",
            "html_url": "https://github.com/example/fork/runs/7",
            "details_url": RUN + "/job/7",
        }

    def test_ready_wait_and_wait_quick_return_0_1_and_2(self) -> None:
        skipped = dict(self.check("completed", "skipped"), started_at="")
        running = self.check("in_progress", None)
        for outcome, code in (("success", 0), ("failure", 1)):
            done = self.check("completed", outcome)
            with self.subTest(outcome=outcome):
                # Just after the ready mark only the draft's skip exists.
                status, _, calls = self.quick(
                    ["ready", "170", "--wait"], [skipped, None, running, done]
                )
                self.assertEqual(status, code)
                self.assertEqual(
                    calls, [("pr", "ready", "170", "--repo", "example/fork")]
                )
                status, _, _ = self.quick(["wait", "170", "--quick"], [running, done])
                self.assertEqual(status, code)
        status, output, _ = self.quick(
            ["wait", "170", "--quick", "--timeout", "30"], [running]
        )
        self.assertEqual(status, 2)
        self.assertIn("resume with: python3 tools/ci.py wait 170 --quick", output)
        status, output, _ = self.quick(
            ["ready", "170", "--wait", "--timeout", "30"], [skipped]
        )
        self.assertEqual(status, 2)
        # A skip alone is no verdict: on a draft wait --quick says to mark the
        # PR ready at once; on a ready PR it waits a while for the run first.
        status, output, _ = self.quick(["wait", "170", "--quick"], [skipped])
        self.assertEqual(status, 1)
        self.assertIn("ready 170 --wait", output)
        done = self.check("completed", "success")
        status, _, _ = self.quick(
            ["wait", "170", "--quick"], [skipped, skipped, done], draft=False
        )
        self.assertEqual(status, 0)
        status, output, _ = self.quick(
            ["wait", "170", "--quick"], [skipped], draft=False
        )
        self.assertEqual(status, 1)
        self.assertIn("ready 170 --wait", output)
        # A caller's timeout shorter than the grace is a timeout, exit 2.
        status, output, _ = self.quick(
            ["wait", "170", "--quick", "--timeout", "5"], [skipped], draft=False
        )
        self.assertEqual(status, 2)
        self.assertIn("wait 170 --quick", output)

    def test_wait_quick_waits_out_a_run_whose_check_has_not_appeared(self) -> None:
        """On a ready PR with only the draft's skip, an unfinished Quick run is
        waited for past MERGEABLE_WAIT (#1063)."""
        skipped = dict(self.check("completed", "skipped"), started_at="")
        done = self.check("completed", "success")
        # The clock moves 10 seconds a read: 40 skipped reads pass the grace.
        reads = 2 + ci.MERGEABLE_WAIT // 10
        status, output, _ = self.quick(
            ["wait", "170", "--quick"],
            [*[skipped] * reads, done],
            draft=False,
            runs=[QUICK_RUNNING],
        )
        self.assertEqual(status, 0)
        self.assertIn(f"in_progress: {QUICK_RUNNING['html_url']}", output)
        self.assertNotIn("only skipped", output)
        # With no unfinished run the skip is a draft's, refused as before.
        status, output, _ = self.quick(
            ["wait", "170", "--quick"],
            [*[skipped] * reads, done],
            draft=False,
            runs=[{**QUICK_RUNNING, "status": "completed"}],
        )
        self.assertEqual(status, 1)
        self.assertIn("ready 170 --wait", output)

    def test_ready_names_the_finished_prs_it_conflicts_with(self) -> None:
        self.clashes = [ci.Clash(171, ["tools/a.py", "tools/b.py"])]
        done = self.check("completed", "success")
        status, output, calls = self.quick(["ready", "170", "--wait"], [done])
        self.assertEqual(status, 0)
        self.assertEqual(calls, [("pr", "ready", "170", "--repo", "example/fork")])
        self.assertIn("Conflicts with #171, which is finished too, in", output)
        self.assertIn("tools/a.py, tools/b.py", output)
        self.assertIn("The PR whose re-check was accepted first lands first", output)

    def test_ready_wait_follows_the_head_it_marked(self) -> None:
        # A push lands between the ready mark and the wait: the wait stops.
        done = self.check("completed", "success")
        status, output, calls = self.quick(
            ["ready", "170", "--wait"], [done], heads=[HEAD, HEAD, PREVIOUS]
        )
        self.assertEqual(calls, [("pr", "ready", "170", "--repo", "example/fork")])
        self.assertEqual(status, 1)
        self.assertIn("PR head changed", output)

    def test_a_conflicting_pr_with_no_quick_run_ends_the_wait_at_once(self) -> None:
        """GitHub starts no Quick run for a push to a conflicting PR."""
        with patch.dict(PULL, mergeable=False):
            status, output, _ = self.quick(["wait", "170", "--quick"], [None])
        self.assertEqual(status, 1)
        self.assertEqual(self.pull_reads, 1)
        self.assertIn("conflicts with rust-migration", output)
        self.assertIn("Integration, step 1) and push", output)

    def test_a_conflicting_pr_with_only_a_skip_names_the_base_update(self) -> None:
        skipped = dict(self.check("completed", "skipped"), started_at="")
        with patch.dict(PULL, mergeable=False):
            # A ready PR whose only check is its draft's skip: no grace, no ready.
            for argv in (["wait", "170", "--quick"], ["ready", "170", "--wait"]):
                with self.subTest(argv=argv):
                    status, output, _ = self.quick(argv, [skipped], draft=False)
                    self.assertEqual(status, 1)
                    self.assertIn("merge origin/rust-migration", output)
                    self.assertIn("the new head's Quick starts by itself", output)
                    self.assertNotIn("ready 170", output)
            # A draft's push skips Quick's jobs: mark the new head ready after.
            status, output, _ = self.quick(["wait", "170", "--quick"], [skipped])
        self.assertEqual(status, 1)
        update = output.index("merge origin/rust-migration")
        self.assertGreater(output.index("ready 170 --wait"), update)

    def test_two_merge_bases_end_ready_and_the_wait_whatever_quick_says(self) -> None:
        running = self.check("in_progress", None)
        with (
            patch.dict(PULL, mergeable=False),
            patch.object(ci, "merge_base_trap", return_value="two bases") as trap,
        ):
            status, output, calls = self.quick(["wait", "170", "--quick"], [running])
            self.assertEqual((status, trap.call_count), (1, 1))
            self.assertIn("two bases, and run python3 tools/ci.py ready 170", output)
            # A real conflict that a landing turns into this one while Quick runs.
            done = self.check("completed", "success")
            trap.side_effect = [None, "two bases"]
            status, output, _ = self.quick(["wait", "170", "--quick"], [running, done])
            self.assertEqual(status, 1)
            self.assertIn("two bases, and run", output)
            trap.side_effect = None
            # Nothing is marked: the head cannot queue.
            status, output, calls = self.quick(["ready", "170", "--wait"], [running])
        self.assertEqual((status, calls), (1, []))
        self.assertIn("two bases, and mark it ready again", output)

    def test_ready_waits_for_the_head_this_checkout_pushed(self) -> None:
        """Just after a push GitHub still shows the previous head (#1667, #1674)."""
        done = self.check("completed", "success")
        with patch.object(ci, "checkout_head", return_value=HEAD):
            status, output, calls = self.quick(
                ["ready", "170", "--wait"], [done], heads=[PREVIOUS, PREVIOUS, HEAD]
            )
        self.assertEqual(status, 0)
        self.assertEqual(calls, [("pr", "ready", "170", "--repo", "example/fork")])
        self.assertIn("for the push to show", output)
        self.assertIn(f"PR #170 at {HEAD} marked ready", output)

    def test_a_conflicting_pr_waits_out_a_quick_already_running(self) -> None:
        running = self.check("in_progress", None)
        done = self.check("completed", "success")
        with patch.dict(PULL, mergeable=False):
            status, _, _ = self.quick(
                ["wait", "170", "--quick"], [running, running, done], draft=False
            )
        self.assertEqual(status, 0)


class MergeBaseTrapTests(unittest.TestCase):
    """GitHub's conflict on a branch with two merge bases, and Git's own answer."""

    def setUp(self) -> None:
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.git("init", "--quiet", "-b", "rust-migration")
        self.git("remote", "add", "origin", ".")
        self.write("base", "one")
        for name in ("first", "second"):
            self.git("switch", "--quiet", "-c", name, "rust-migration")
            self.write(name, name)
        self.git("switch", "--quiet", "-c", "feature", "first")
        self.merge("second")
        self.write("own", "own")
        self.git("switch", "--quiet", "rust-migration")
        self.merge("first")
        self.merge("second")
        checkout = patch.object(ci, "CHECKOUT", self.root)
        checkout.start()
        self.addCleanup(checkout.stop)

    def git(self, *arguments: str) -> str:
        identity = ("-c", "user.name=t", "-c", "user.email=t@t")
        return ci.vcs.git(*identity, *arguments, cwd=self.root).strip()

    def write(self, path: str, text: str) -> None:
        (self.root / path).write_text(text)
        self.git("add", path)
        self.git("commit", "--quiet", "-m", f"Add: {path}")

    def merge(self, name: str) -> None:
        self.git("merge", "--quiet", "--no-ff", "-m", f"Merge {name}", name)

    def trap(self) -> str | None:
        return MERGE_BASE_TRAP(self.git("rev-parse", "feature"))

    def test_two_merge_bases_without_a_conflict_are_named(self) -> None:
        trap = self.trap()
        assert trap is not None
        self.assertIn("has 2 merge bases", trap)
        self.assertIn("run the full preflight", trap)
        self.assertIn("run git fetch origin rust-migration, merge origin/", trap)
        # The step it names leaves one merge base.
        self.git("switch", "--quiet", "feature")
        self.merge("rust-migration")
        self.assertIsNone(self.trap())

    def test_a_real_conflict_stays_the_ordinary_one(self) -> None:
        self.write("own", "theirs")
        self.assertIsNone(self.trap())

    def test_one_merge_base_or_a_failed_read_says_nothing(self) -> None:
        self.git("branch", "--force", "feature", "first")
        self.assertIsNone(self.trap())
        self.git("remote", "set-url", "origin", "./absent")
        with patch("sys.stderr"):
            self.assertIsNone(self.trap())

    def test_a_refusal_names_the_trap_in_place_of_the_conflict(self) -> None:
        pull = dict(PULL, mergeable=False)
        with (
            patch.object(ci, "merge_base_trap", return_value="two bases"),
        ):
            with self.assertRaisesRegex(ValueError, "^two bases, and enqueue again"):
                ci.pull_checks(170, pull)
            # A draft too: ready would refuse the head.
            with self.assertRaisesRegex(ValueError, "^two bases, and mark it ready"):
                ci.pull_checks(170, dict(pull, draft=True))
        with self.assertRaisesRegex(ValueError, "is a draft"):
            ci.pull_checks(170, dict(pull, draft=True))


class QueueWaitTests(unittest.TestCase):
    """Recorded gh responses for each way a PR leaves, or stays in, the queue."""

    QUEUED = {
        "state": "OPEN",
        "mergeCommit": None,
        "mergeQueueEntry": {"state": "AWAITING_CHECKS", "position": 1},
        "autoMergeRequest": None,
    }
    MERGED = {
        "state": "MERGED",
        "mergeCommit": {"oid": MERGE},
        "mergeQueueEntry": None,
        "autoMergeRequest": None,
    }
    REMOVED = {
        "state": "OPEN",
        "mergeCommit": None,
        "mergeQueueEntry": None,
        "autoMergeRequest": None,
    }
    STUCK = {
        **QUEUED,
        "mergeQueueEntry": {
            "state": "UNMERGEABLE",
            "position": 2,
            "headCommit": None,
        },
    }
    RUNS = {
        "workflow_runs": [
            {
                "id": 7,
                "head_branch": f"gh-readonly-queue/rust-migration/pr-170-{BASE}",
                "created_at": "2026-11-11T01:00:00Z",
                "status": "completed",
                "conclusion": "failure",
                "html_url": "https://github.com/example/fork/actions/runs/7",
            },
            {
                "id": 6,
                "head_branch": f"gh-readonly-queue/rust-migration/pr-170-{PREVIOUS}",
                "created_at": "2026-11-11T00:00:00Z",
                "status": "completed",
                "conclusion": "success",
                "html_url": "https://github.com/example/fork/actions/runs/6",
            },
            {
                "id": 5,
                "head_branch": f"gh-readonly-queue/rust-migration/pr-1700-{BASE}",
                "created_at": "2026-11-11T02:00:00Z",
                "status": "completed",
                "conclusion": "failure",
                "html_url": "https://github.com/example/fork/actions/runs/5",
            },
        ]
    }
    JOBS = [
        {
            "jobs": [
                {"name": "quick / Quick validation", "conclusion": "success"},
                {
                    "name": "native / simulation (1)",
                    "conclusion": "failure",
                    "html_url": "https://github.com/example/fork/actions/runs/7/job/9",
                },
            ]
        }
    ]

    def run_main(
        self,
        states: list[dict[str, Any]],
        *extra: str,
        argv: list[str] | None = None,
        below: Sequence[int] = (),
    ) -> tuple[int, str, list[tuple[str, ...]]]:
        """`below` names the PRs it stacks on, whose states follow its own."""
        answers = iter(states)
        calls: list[tuple[str, ...]] = []

        def answer(*args: str) -> str:
            if args[1].endswith("pulls/170"):
                return json.dumps(
                    {
                        "node_id": "PR_170",
                        "head": {"sha": HEAD},
                        "created_at": "2026-11-11T00:00:00Z",
                    }
                )
            calls.append(args)
            if args[:2] == ("run", "cancel") and self.cancel_fails:
                raise subprocess.CalledProcessError(1, args, "", "HTTP 409")
            if f"query={ci.DEQUEUE}" in args or args[:2] == ("run", "cancel"):
                return ""
            if args[:2] == ("api", "graphql"):
                return json.dumps(
                    {"data": {"repository": {"pullRequest": next(answers)}}}
                )
            if args[:2] == ("pr", "merge"):
                if self.disarm_fails:
                    raise subprocess.CalledProcessError(1, args, "", "HTTP 500")
                return ""
            if "runs?event=merge_group" in args[-1]:
                return json.dumps([self.RUNS])
            if "/runs/7/jobs" in args[-1]:
                return json.dumps(self.JOBS)
            raise AssertionError(args)

        clock = itertools.count(0, 15)
        argv = argv or ["ci.py", "queue-wait", "170", "--repo", "example/fork", *extra]
        with (
            patch.object(ci, "gh", side_effect=answer),
            patch.object(ci, "stacked_on", return_value=(list(below), set())),
            patch.object(ci.time, "monotonic", side_effect=lambda: next(clock)),
            patch.object(ci.time, "sleep") as sleep,
            patch("sys.argv", argv),
            patch("builtins.print") as printed,
        ):
            code = ci.main()
        output = "\n".join(str(call.args[0]) for call in printed.call_args_list)
        self.assertTrue(all(call.args[0] <= 15 for call in sleep.call_args_list))
        return code, output, calls

    def dequeue(
        self,
        *states: dict[str, Any],
        jobs: Sequence[ci_log.Job] = (),
        runs: list[dict[str, Any]] | None = None,
    ) -> tuple[int, str, list[tuple[str, ...]]]:
        """`dequeue 170` while its group's run is in progress; the shared log is
        left in `self.log`."""
        run = self.RUNS["workflow_runs"][0]
        run = {**run, "status": "in_progress", "head_sha": MERGE}
        self.log = Path(self.enterContext(tempfile.TemporaryDirectory()))
        with (
            patch.object(
                self, "RUNS", {"workflow_runs": [run] if runs is None else runs}
            ),
            patch.object(self, "JOBS", [{"jobs": list(jobs)}]),
            patch.object(ci.preflight_stamp, "common_local", return_value=self.log),
        ):
            return self.run_main(
                list(states),
                argv=["ci.py", "dequeue", "170", "a fault", "--repo", "example/fork"],
            )

    def test_dequeue_takes_a_pr_out_cancels_its_run_and_logs_the_reason(self) -> None:
        url = str(self.RUNS["workflow_runs"][0]["html_url"])
        late = job_row(1, "quick / Rust checks", "failure")
        for label, jobs, refused, logged in (
            ("running", [], False, "a fault"),
            ("a job had failed", [late], False, None),
            ("the run had ended", [], True, None),
        ):
            with (
                self.subTest(label),
                patch.object(self, "cancel_fails", refused),
            ):
                code, output, calls = self.dequeue(self.QUEUED, jobs=jobs)
                self.assertEqual(code, 0)
                self.assertIn("PR #170 taken out of the merge queue", output)
                self.assertEqual(sum(f"query={ci.DEQUEUE}" in c for c in calls), 1)
                self.assertEqual(calls[-1][:3], ("run", "cancel", "7"))
                with patch.object(
                    ci.preflight_stamp, "common_local", return_value=self.log
                ):
                    self.assertEqual(ci.taken_out(170, HEAD), "a fault")
                    entry = ci.preflight_stamp.last_logged((ci.DEQUEUED,), url, MERGE)
                    self.assertEqual(entry and entry["reason"], logged)

    def test_a_pr_taken_out_before_its_run_is_listed_keeps_the_reason(self) -> None:
        code, _, _ = self.dequeue(self.QUEUED, runs=[])
        self.assertEqual(code, 0)
        with (
            patch.object(self, "RUNS", {"workflow_runs": []}),
            patch.object(ci.preflight_stamp, "common_local", return_value=self.log),
            patch.object(ci, "queue_runs", return_value=[]),
        ):
            code, output, _ = self.run_main([self.REMOVED, self.REMOVED])
            self.assertEqual(code, 3)
            self.assertIn("taken out with ci.py dequeue: a fault", output)
            gate = partial(ci.requeue_gate, "example/fork", 170, "opened")
            with self.assertRaisesRegex(ValueError, "a fault.*--retry"):
                gate(HEAD, None)
            gate(PREVIOUS, None)
            with patch("builtins.print"):
                gate(HEAD, "settled")
            gate(HEAD, None)

    def test_dequeue_refuses_a_pr_that_is_not_queued(self) -> None:
        code, _, calls = self.dequeue(self.REMOVED)
        self.assertEqual(code, 1)
        self.assertEqual(len(calls), 1)

    def test_an_unmergeable_pr_is_taken_out_of_the_queue_with_advice(self) -> None:
        """#1374 sat behind #1369, with which it conflicted (#1380)."""
        unread = subprocess.CalledProcessError(1, "git")
        for clash, advice in (
            ("PR #170 conflicts with PR #169", "with PR #169"),
            (unread, "Merge the head of the PR it conflicts with"),
        ):
            with (
                self.subTest(advice),
                patch.object(ci, "queue_clash", side_effect=[clash]),
            ):
                code, output, calls = self.run_main([self.QUEUED, self.STUCK])
                self.assertEqual(code, 1)
                self.assertIn("PR #170 taken out of the merge queue", output)
                self.assertIn(advice, output)
                self.assertEqual(sum(f"query={ci.DEQUEUE}" in c for c in calls), 1)

    def test_a_failed_group_that_reads_unmergeable_is_left_to_github(self) -> None:
        entry = {
            "state": "UNMERGEABLE",
            "position": 2,
            "headCommit": {"oid": MERGE},
        }
        failed = {**self.STUCK, "mergeQueueEntry": entry}
        code, _, calls = self.run_main([failed, self.REMOVED, self.REMOVED])
        self.assertEqual(code, 3)
        self.assertFalse(any(f"query={ci.DEQUEUE}" in call for call in calls))

    def test_a_pr_leaves_the_queue_once_the_one_below_it_has(self) -> None:
        run = {**self.RUNS["workflow_runs"][0], "status": "in_progress"}
        running = {"workflow_runs": [run]}
        # A run that ends just before it is cancelled refuses, and changes nothing.
        for refused in (False, True):
            with (
                self.subTest(refused=refused),
                patch.object(self, "RUNS", running),
                patch.object(self, "cancel_fails", refused),
            ):
                code, output, calls = self.run_main(
                    [self.QUEUED, self.REMOVED, self.QUEUED, self.REMOVED], below=[169]
                )
                self.assertEqual(code, 3)
                self.assertIn("#169, which it stacks on, left without merging", output)
                self.assertEqual(sum(f"query={ci.DEQUEUE}" in c for c in calls), 1)
                self.assertEqual(calls[-1][:3], ("run", "cancel", "7"))

    def test_a_lower_pr_read_once_as_out_of_the_queue_may_be_merging(self) -> None:
        code, _, calls = self.run_main(
            [self.QUEUED, self.REMOVED, self.QUEUED, self.MERGED, self.MERGED],
            below=[169],
        )
        self.assertEqual(code, 0)
        self.assertFalse(any(f"query={ci.DEQUEUE}" in call for call in calls))

    def wait_below(self, *reads: dict[str, Any]) -> bool:
        """`enqueue`'s wait for #169, whose successive states are `reads`; the
        last one stays."""
        states = itertools.chain(reads, itertools.repeat(reads[-1]))
        clock = itertools.count(0, ci.QUEUE_TIMEOUT // 4)
        with (
            patch.object(ci, "queue_state", side_effect=lambda *_: next(states)),
            patch.object(ci.time, "monotonic", side_effect=lambda: next(clock)),
            patch.object(ci.time, "sleep"),
            patch("builtins.print"),
        ):
            return ci.wait_below("example/fork", 170, [169])

    def test_enqueue_waits_for_a_lower_pr_to_merge(self) -> None:
        """GitHub dropped #1613 and #1620, each queued behind the PR whose head
        it held (#1604)."""
        self.assertFalse(ci.wait_below("example/fork", 170, []))
        # Two reads a turn; one read out of the queue may be a PR that is merging.
        self.assertTrue(
            self.wait_below(self.QUEUED, self.QUEUED, self.REMOVED, self.MERGED)
        )
        self.assertTrue(self.wait_below(self.QUEUED, self.REMOVED, self.MERGED))
        with self.assertRaisesRegex(ValueError, "#169, which PR #170 stacks on, left"):
            self.wait_below(self.QUEUED, self.REMOVED)
        with self.assertRaisesRegex(ci.WaitTimeout, r"ci\.py enqueue 170"):
            self.wait_below(self.QUEUED)

    def test_merged_prints_merge_commit(self) -> None:
        code, output, calls = self.run_main([self.QUEUED, self.QUEUED, self.MERGED])
        self.assertEqual(code, 0)
        self.assertEqual(
            output,
            f"queued awaiting_checks at position 1\nPR #170 merged: {MERGE}",
        )
        query = calls[0]
        self.assertIn("number=170", query)
        self.assertIn("owner=example", query)
        self.assertIn("name=fork", query)

    def test_removed_prints_failed_run_and_jobs(self) -> None:
        code, output, _ = self.run_main([self.QUEUED, self.REMOVED, self.REMOVED])
        self.assertEqual(code, 3)
        # The recorded answers hold no run or log: the summary says so in one
        # line and the removal's exit status stands (P2).
        self.assertIn("Could not read the failed jobs' logs", output.splitlines()[-1])
        self.assertIn("python3 tools/ci.py log 7 --repo example/fork", output)
        self.assertEqual(
            output.splitlines()[1:-1],
            [
                "leaving the merge queue",
                "PR #170 left the merge queue (open); merge-group run "
                "completed/failure: https://github.com/example/fork/actions/runs/7",
                "failed job: native / simulation (1) "
                "(https://github.com/example/fork/actions/runs/7/job/9)",
            ],
        )
        closed = dict(self.REMOVED, state="CLOSED")
        code, output, _ = self.run_main([closed, closed])
        self.assertEqual(code, 3)
        self.assertIn("left the merge queue (closed)", output)

    def test_open_read_between_leaving_the_queue_and_merged_keeps_waiting(
        self,
    ) -> None:
        # #938: GitHub reads a merging PR as open with no entry for a moment.
        code, output, _ = self.run_main([self.QUEUED, self.REMOVED, self.MERGED])
        self.assertEqual(code, 0)
        self.assertEqual(
            output.splitlines(),
            [
                "queued awaiting_checks at position 1",
                "leaving the merge queue",
                f"PR #170 merged: {MERGE}",
            ],
        )

    def test_queued_entry_names_its_state_once(self) -> None:
        # #938: an entry in state QUEUED printed "queued queued".
        entry = {"state": "QUEUED", "position": 2}
        queued = dict(self.QUEUED, mergeQueueEntry=entry)
        _, output, _ = self.run_main([queued, self.MERGED])
        self.assertEqual(output.splitlines()[0], "queued at position 2")

    disarm_fails = False
    cancel_fails = False

    def test_pending_auto_merge_keeps_waiting(self) -> None:
        pending = dict(self.REMOVED, autoMergeRequest={"enabledAt": "date"})
        # MERGEABLE, or UNKNOWN while GitHub computes it, is no reason to stop.
        for mergeable in (None, "MERGEABLE", "UNKNOWN"):
            with self.subTest(mergeable=mergeable):
                read = dict(pending, mergeable=mergeable) if mergeable else pending
                code, output, calls = self.run_main([read, self.MERGED])
                self.assertEqual(code, 0)
                self.assertTrue(
                    output.startswith("awaiting entry to the merge queue\n")
                )
                self.assertFalse([call for call in calls if call[0] == "pr"])

    def test_an_armed_conflicting_pr_out_of_the_queue_is_disarmed(self) -> None:
        conflicting = dict(
            self.REMOVED,
            autoMergeRequest={"enabledAt": "date"},
            mergeable="CONFLICTING",
        )
        disarm = ("pr", "merge", "170", "--repo", "example/fork", "--disable-auto")
        code, output, calls = self.run_main([conflicting, self.MERGED])
        self.assertEqual(code, 1)
        self.assertEqual(calls[1:], [disarm])
        self.assertEqual(len([c for c in calls if c[1] == "graphql"]), 1)
        self.assertIn("auto-merge is disarmed", output)
        self.assertIn("Merge origin/rust-migration into its branch", output)
        self.assertIn("run enqueue again", output)
        # A disarm that fails says how to do it by hand.
        self.disarm_fails = True
        code, output, _ = self.run_main([conflicting, conflicting])
        self.assertEqual(code, 1)
        self.assertIn(f"disarm it with `gh {' '.join(disarm)}`", output)
        # The disarm took effect though its answer was lost.
        unarmed = dict(conflicting, autoMergeRequest=None)
        code, output, _ = self.run_main([conflicting, unarmed])
        self.assertEqual(code, 1)
        self.assertIn("auto-merge is disarmed", output)
        # gh refuses to disarm a PR that entered the queue since the read: the
        # wait follows it in the queue.
        code, output, _ = self.run_main([conflicting, self.QUEUED, self.MERGED])
        self.assertEqual(code, 0)
        self.assertIn(f"PR #170 merged: {MERGE}", output)
        self.disarm_fails = False
        # A queued PR that conflicts is GitHub's to remove: it waits on.
        queued = dict(self.QUEUED, mergeable="CONFLICTING")
        code, _, calls = self.run_main([queued, self.MERGED])
        self.assertEqual(code, 0)
        self.assertFalse([call for call in calls if call[0] == "pr"])

    def test_land_wait_only_reads_and_outlasts_a_pr_not_queued_yet(self) -> None:
        """#1442: `queue-wait` calls a PR that never queued removed, and acts on
        one that conflicts; this waits for another agent's PR."""
        waiting = {**self.QUEUED, "mergeQueueEntry": None}
        clash = {**waiting, "mergeable": "CONFLICTING"}
        argv = ["ci.py", "land-wait", "170", "--repo", "example/fork"]
        argv += ["--interval", "15", "--timeout", "180"]
        code, output, calls = self.run_main(
            [waiting, waiting, clash, self.QUEUED, waiting, self.MERGED], argv=argv
        )
        self.assertEqual(code, 0)
        self.assertIn("PR #170: not queued yet", output)
        self.assertTrue(output.endswith(f"PR #170 merged: {MERGE}"))
        self.assertEqual({call[:2] for call in calls}, {("api", "graphql")})
        code, output, _ = self.run_main(
            [waiting, {**waiting, "state": "CLOSED"}], argv=argv
        )
        self.assertEqual(code, 1)
        # Several PRs: one after another, until the last has merged.
        code, output, _ = self.run_main(
            [self.MERGED, waiting, self.MERGED], argv=[*argv[:3], "171", *argv[3:]]
        )
        self.assertEqual(code, 0)
        self.assertIn("PR #170 merged", output)
        self.assertIn("PR #171 merged", output)
        # A timeout resumes with every PR still to be waited for, and no other.
        for states, left in (([waiting] * 9, "170 171"), ([self.MERGED], "171")):
            code, output, _ = self.run_main(
                states + [waiting] * 9, argv=[*argv[:3], "171", *argv[3:]]
            )
            self.assertEqual(code, 2)
            self.assertIn(f"land-wait {left} --repo example/fork", output)
        code, output, _ = self.run_main([waiting] * 9, argv=argv)
        self.assertEqual(code, 2)
        self.assertIn(
            "resume with: python3 tools/ci.py land-wait 170 --repo example/fork", output
        )

    def test_still_queued_times_out_with_resume_command(self) -> None:
        code, output, _ = self.run_main([self.QUEUED] * 5, "--timeout", "30")
        self.assertEqual(code, 2)
        prefix = "resume with: python3 tools/ci.py "
        last = output.splitlines()[-1]
        self.assertEqual(
            last,
            "PR #170 still queued after 30 seconds; "
            + prefix
            + "queue-wait 170 --repo example/fork",
        )
        # The printed command resumes on the same repository.
        resume = ["ci.py", *last.split(prefix, 1)[1].split()]
        code, _, calls = self.run_main([self.MERGED], argv=resume)
        self.assertEqual(code, 0)
        self.assertIn("owner=example", calls[0])
        self.assertIn("name=fork", calls[0])


class EnqueueTests(EnqueueHarness, unittest.TestCase):
    """Recorded gh answers for ci.py enqueue's gates (#922)."""

    def test_a_conflict_with_a_queued_pr_stops_before_the_merge(self) -> None:
        reason = "PR #170 conflicts with PR #169"
        with (
            patch.object(ci, "queue_clash", return_value=reason) as clash,
            self.assertRaisesRegex(ValueError, reason),
        ):
            self.enqueue()
        clash.assert_called_once_with("example/fork", 170, HEAD)
        self.assertFalse(any(call[:2] == ("pr", "merge") for call in self.calls))

    def test_a_pr_that_does_not_compile_behind_the_queue_stops_too(self) -> None:
        held: list[bool] = []

        def clash(*_: object) -> str:
            # Of two PRs queued at once, the second must see the first ahead.
            held.append(bool(holders(ci.clone_local() / LOCK)))
            return "the Rust does not compile behind #169"

        merge = ci.merge_pull

        def merged(repository: str, pr: int, head: str) -> None:
            held.append(bool(holders(ci.clone_local() / LOCK)))
            merge(repository, pr, head)

        with patch.object(ci, "merge_pull", merged):
            self.enqueue(entry={"state": "QUEUED", "position": 1})
        with (
            patch.object(ci, "build_clash", Mock(side_effect=clash)) as build,
            self.assertRaisesRegex(ValueError, "^PR #170: the Rust does not compile"),
        ):
            self.enqueue()
        build.assert_called_once_with("example/fork", 170, HEAD)
        self.assertEqual(held, [True, True])
        self.assertFalse(any(call[:2] == ("pr", "merge") for call in self.calls))

    def test_an_unread_queue_stops_with_its_reason(self) -> None:
        unread = ci.QueueUnread("no merge queue reads for example/fork")
        with (
            patch.object(ci, "branch_queue", side_effect=unread),
            self.assertRaisesRegex(ValueError, "no merge queue reads"),
        ):
            ci.queue_clash("example/fork", 170, HEAD)

    def test_red_quick_or_requested_run_refuses_before_queueing(self) -> None:
        red = dict(self.QUICK, conclusion="failure")
        for label, options, message in (
            ("red Quick", {"quick": red}, "runs/1"),
            (
                "no Quick",
                {"quick": None},
                # The refusal says what to do in each case (#940).
                r"no run\. .*ci\.py wait 170 --quick\. .*push a commit without \[skip ci\]",
            ),
            (
                "pending Quick",
                {"quick": dict(red, status="in_progress", conclusion=None)},
                "in_progress",
            ),
            # Quick's jobs still run, so its check has not appeared (#1063).
            (
                "running Quick, no check",
                {"quick": None, "quick_runs": [QUICK_RUNNING]},
                f"in_progress/None: {QUICK_RUNNING['html_url']}",
            ),
            (
                "running Quick, a draft's skip",
                {
                    "quick": dict(red, conclusion="skipped"),
                    "quick_runs": [QUICK_RUNNING],
                },
                f"in_progress/None: {QUICK_RUNNING['html_url']}",
            ),
            (
                "red request",
                {"requested": dict(self.REQUESTED, conclusion="failure")},
                "runs/2",
            ),
            (
                "other head",
                {
                    "requested": dict(
                        self.REQUESTED, display_title=f"CI native PR 170 x-{BASE}"
                    )
                },
                "--profile native",
            ),
        ):
            with self.subTest(label):
                with self.assertRaisesRegex(ValueError, message):
                    self.enqueue(**options)
                self.assertEqual(self.calls, [])

    # A merge-group run as GitHub returns it by ID: the failed Full a request names.
    FAILED_FULL = dict(
        ENQUEUE_EJECTED,
        id=3,
        event="merge_group",
        path=".github/workflows/ci-request.yml",
        display_title="CI full queue refs/heads/gh-readonly-queue/x",
    )

    def first_native(
        self, options: Mapping[str, object], diagnose: str | None = None
    ) -> str:
        """Run request's one-native-run check on an EnqueueWorld of `options`;
        return what it logged."""
        world = EnqueueWorld(**cast(dict[str, Any], dict(options)))

        def check() -> str:
            ci.require_first_native(
                "example/fork", 170, "2026-11-11T00:00:00Z", HEAD, diagnose
            )
            return self.overrides.read_text() if self.overrides.exists() else ""

        return self.within(world, check)

    def test_a_second_native_run_needs_the_failed_full_it_diagnoses(self) -> None:
        """The rule of workflow.md's checks, which only the doc held (#896)."""
        green = self.REQUESTED
        earlier = dict(green, id=1, display_title=f"CI native PR 170 x-{BASE}")
        # Run 8 is the one whose jobs the recorded answers hold.
        later = dict(green, id=8, created_at="2026-11-12T05:00:00Z")
        rust = dict(later, display_title=f"CI rust PR 170 r-{HEAD}")
        platform = dict(later, display_title=f"CI platform PR 170 p-{HEAD}")
        workflow = [{"filename": ".github/workflows/ci-quick.yml"}]
        for label, options in (
            ("green at the head", {}),
            (
                "green on an earlier commit",
                {"requested": earlier, "commits": [BASE, HEAD]},
            ),
            ("a later green rust run", {"dispatched": [green, rust]}),
            # A later run of any profile, red or still going, reopens nothing.
            (
                "a red native since",
                {"dispatched": [green, dict(later, conclusion="failure")]},
            ),
            (
                "a red platform run since",
                {"dispatched": [green, dict(platform, conclusion="failure")]},
            ),
            (
                "a platform run still going",
                {
                    "dispatched": [
                        green,
                        dict(platform, status="in_progress", conclusion=None),
                    ]
                },
            ),
            # A removal the request does not name waives nothing.
            ("removed by the queue since", {"queue": [self.EJECTED]}),
            # A workflow change queues on its bootstrap Full at the head, so it
            # needs no second native either.
            ("workflow files, green at the head", {"files": workflow}),
            (
                "workflow files, green on an earlier commit",
                {"requested": earlier, "commits": [BASE, HEAD], "files": workflow},
            ),
        ):
            with self.subTest(label):
                with self.assertRaisesRegex(
                    ValueError,
                    r"one `native` run.*runs/[12].*enqueue 170.*--diagnose RUN",
                ):
                    self.first_native(options)

    def test_native_runs_again_only_where_the_rule_allows(self) -> None:
        green = self.REQUESTED
        red = dict(green, conclusion="failure")
        rust = dict(green, display_title=f"CI rust PR 170 r-{HEAD}")
        earlier = dict(green, display_title=f"CI native PR 170 x-{BASE}")
        # A checker-only Full runs Quick alone, so no green Full is a native run.
        full = dict(earlier, display_title=f"CI full PR 170 f-{BASE}")
        for label, options in (
            ("no run yet", {"requested": None}),
            ("only a red native", {"requested": red}),
            ("only a green rust run", {"requested": rust}),
            (
                "a green Full on an earlier commit",
                {"requested": full, "commits": [BASE, HEAD]},
            ),
        ):
            with self.subTest(label):
                self.assertEqual(self.first_native(options), "")
        (entry,) = self.first_native(
            {"named": self.FAILED_FULL}, diagnose="3"
        ).splitlines()
        self.assertEqual(
            {k: v for k, v in json.loads(entry).items() if k in ("kind", "reason")},
            {"kind": "diagnose", "reason": self.EJECTED["html_url"]},
        )
        url = "https://github.com/example/fork/actions/runs/3"
        self.assertIn(url, self.first_native({"named": self.FAILED_FULL}, url))

    def test_diagnose_names_a_failed_full_of_this_pr(self) -> None:
        failed = self.FAILED_FULL
        requested = dict(
            failed,
            event="workflow_dispatch",
            head_branch="rust-migration",
            display_title=f"CI full PR 170 f-{HEAD}",
        )
        for label, named in (
            ("a requested Full", requested),
            ("a bootstrap Full", dict(requested, event="pull_request")),
            ("a cancelled group", dict(failed, conclusion="cancelled")),
        ):
            with self.subTest(label):
                self.assertTrue(self.first_native({"named": named}, "3"))
        other = "gh-readonly-queue/rust-migration/pr-171-" + BASE
        for label, named, message in (
            ("a green Full", dict(failed, conclusion="success"), "did not fail"),
            (
                "a Full still going",
                dict(failed, status="in_progress", conclusion=None),
                "did not fail",
            ),
            ("another PR's group", dict(failed, head_branch=other), "not a Full of"),
            (
                "another PR's request",
                dict(requested, display_title=f"CI full PR 171 f-{HEAD}"),
                "not a Full of",
            ),
            (
                "a failed native",
                dict(requested, display_title=f"CI native PR 170 n-{HEAD}"),
                "not a Full of",
            ),
            (
                "another workflow",
                dict(failed, path=".github/workflows/ci-build.yml"),
                "not a Full of",
            ),
        ):
            with self.subTest(label):
                with self.assertRaisesRegex(ValueError, message):
                    self.first_native({"named": named}, "3")
        with self.assertRaisesRegex(ValueError, "run ID or URL"):
            self.first_native({}, "the queue's run")
        # A URL names this repository's run, and no attempt or job of it.
        run = "actions/runs/3"
        for url in (
            f"https://github.com/another/fork/{run}",
            f"https://github.com/example/fork/{run}/attempts/7",
            f"https://github.com/example/fork/{run}/job/9",
        ):
            with self.subTest(url):
                with self.assertRaisesRegex(ValueError, "a run of example/fork"):
                    self.first_native({"named": failed}, url)

    def request_native(
        self, diagnose: str | None, **options: object
    ) -> tuple[list[str], list[tuple[str, ...]], str]:
        """Run `request --profile native` itself on an EnqueueWorld of `options`;
        return the request records it wrote, its gh writes and what it logged,
        whether or not it refused."""
        world = EnqueueWorld(**cast(dict[str, Any], options))
        args = argparse.Namespace(
            repo="example/fork",
            pr=170,
            profile="native",
            bootstrap=False,
            unstamped=None,
            diagnose=diagnose,
            head=HEAD,
            wait=False,
            request_file=None,
        )
        records: list[str] = []
        logged: list[str] = []

        def request() -> str:
            try:
                ci.request(args)
            except ValueError as refusal:
                self.refusal = str(refusal)
            records.extend(path.name for path in ci.REQUESTS.glob("*.json"))
            if self.overrides.exists():
                logged.append(self.overrides.read_text())
            return ""

        self.refusal = ""
        with patch.object(ci, "refuse_stale_merge"):
            self.within(world, request)
        return records, self.calls, "".join(logged)

    def test_request_refuses_before_any_record_or_dispatch(self) -> None:
        """The check is the request command's own, not only a function beside it."""
        records, calls, logged = self.request_native(None)
        self.assertIn("one `native` run", self.refusal)
        self.assertEqual((records, calls, logged), ([], [], ""))
        # With no green native yet, the same request dispatches and logs nothing.
        records, calls, logged = self.request_native(None, requested=None)
        self.assertEqual((self.refusal, len(records), logged), ("", 1, ""))
        self.assertEqual([call[:2] for call in calls], [("workflow", "run")])
        self.assertIn("profile=native", calls[0])
        # A named failed Full dispatches too, and the log names that run.
        records, calls, logged = self.request_native("3", named=self.FAILED_FULL)
        self.assertEqual((self.refusal, len(records)), ("", 1))
        self.assertEqual([call[:2] for call in calls], [("workflow", "run")])
        (entry,) = logged.splitlines()
        self.assertEqual(
            {k: v for k, v in json.loads(entry).items() if k in ("kind", "reason")},
            {"kind": "diagnose", "reason": self.EJECTED["html_url"]},
        )

    def test_green_head_queues_and_reports_entry_or_armed_auto_merge(self) -> None:
        entry = {"state": "AWAITING_CHECKS", "position": 2}
        reported, calls = self.enqueue(entry=entry)
        self.assertEqual(reported, "queued awaiting_checks at position 2")
        merge = calls[0]
        self.assertEqual(merge[:3], ("pr", "merge", "170"))
        self.assertEqual(merge[merge.index("--match-head-commit") + 1], HEAD)
        reported, _ = self.enqueue(entry={"state": "QUEUED", "position": 1})
        self.assertEqual(reported, "queued at position 1")
        reported, _ = self.enqueue(armed={"enabledAt": "date"})
        self.assertTrue(reported.startswith("auto-merge armed"))
        with self.assertRaisesRegex(ValueError, "neither queued"):
            self.enqueue()

    def test_enqueue_lists_unmarked_commits_and_still_queues(self) -> None:
        rows = [row(PREVIOUS, "Feature: Reviewed"), row(HEAD, "Fix: Unmarked")]
        reports = [
            comment(
                1,
                review(PREVIOUS, "/root/review-170-behaviour", "Disposition: accepted"),
                "t",
            )
        ]
        entry = {"state": "QUEUED", "position": 1}
        with patch.object(ci, "unreviewed_base_updates") as refusal:
            reported, calls = self.enqueue(
                rows=rows, reports=reports, no_recheck="rule-exempt fix", entry=entry
            )
        self.assertEqual(reported, "queued at position 1")
        self.assertEqual(calls[0][:3], ("pr", "merge", "170"))
        printed = [str(call.args[0]) for call in self.printed.call_args_list]
        self.assertIn(f"  {HEAD[:10]} Fix: Unmarked", printed)
        self.assertEqual(refusal.call_args.args[3][0].sha, PREVIOUS)

    def test_an_unreviewed_base_update_refuses_before_any_write(self) -> None:
        reports = [
            comment(1, review(PREVIOUS, "/root/r", "Disposition: accepted"), "t")
        ]
        with (
            patch.object(
                ci, "unreviewed_base_updates", side_effect=ValueError("no base review")
            ),
            self.assertRaisesRegex(ValueError, "no base review"),
        ):
            self.enqueue(reports=reports, entry={"state": "QUEUED", "position": 1})
        self.assertEqual(self.calls, [])

    def test_only_a_bootstrap_label_run_counts_as_a_request(self) -> None:
        # Every label starts a ci-request.yml run; one whose plan skipped tested
        # nothing and must not displace the passing request.
        later = {
            "status": "completed",
            "conclusion": "success",
            "created_at": "2026-11-12T05:00:00Z",
            "display_title": "CI full PR 170 bootstrap-1",
            "head_sha": HEAD,
        }
        unrelated = dict(later, id=4, conclusion="skipped", html_url="unrelated label")
        entry = {"state": "QUEUED", "position": 1}
        reported, _ = self.enqueue(labeled=[unrelated], entry=entry)
        self.assertTrue(reported.startswith("queued"))
        bootstrap = dict(later, id=5, conclusion="failure", html_url="bootstrap")
        with self.assertRaisesRegex(ValueError, "completed/failure: bootstrap"):
            self.enqueue(labeled=[unrelated, bootstrap])
        # Another PR's bootstrap, or one at a commit outside the PR, is not its.
        for other in (
            dict(bootstrap, display_title="CI full PR 171 bootstrap-1"),
            dict(bootstrap, head_sha=PREVIOUS),
        ):
            reported, _ = self.enqueue(labeled=[other], entry=entry)
            self.assertTrue(reported.startswith("queued"))

    def at(
        self, commit: str, run_id: int, created: str, **fields: object
    ) -> ci_log.Run:
        """A dispatched native run of PR 170 testing `commit`."""
        run = cast(ci_log.Run, dict(self.REQUESTED, **fields))
        run["id"] = run_id
        run["display_title"] = f"CI native PR 170 {'c' * 32}-{commit}"
        run["created_at"] = created
        run["html_url"] = f"https://github.com/example/fork/actions/runs/{run_id}"
        return run

    def test_a_green_run_on_an_earlier_pr_commit_counts(self) -> None:
        # #1026: a fix pushed after the passing run queues on Quick alone.
        entry = {"state": "QUEUED", "position": 1}
        earlier = self.at(PREVIOUS, 2, "2026-11-12T02:00:00Z")
        reported, _ = self.enqueue(
            requested=earlier, commits=[PREVIOUS, HEAD], entry=entry
        )
        self.assertTrue(reported.startswith("queued"))
        # A green run at the head passes as before.
        reported, _ = self.enqueue(commits=[PREVIOUS, HEAD], entry=entry)
        self.assertTrue(reported.startswith("queued"))

    def test_the_newest_run_on_the_pr_commits_decides(self) -> None:
        green = self.at(PARENT, 2, "2026-11-12T02:00:00Z")
        commits = [PARENT, PREVIOUS, HEAD]
        for label, newer, message in (
            (
                "failed on a later commit",
                self.at(PREVIOUS, 7, "2026-11-12T03:00:00Z", conclusion="failure"),
                f"native at {PREVIOUS}, is not green: completed/failure: .*runs/7",
            ),
            (
                "running at the head",
                self.at(
                    HEAD,
                    8,
                    "2026-11-12T03:00:00Z",
                    status="in_progress",
                    conclusion=None,
                ),
                f"native at {HEAD}, is not green: in_progress/None: .*runs/8",
            ),
        ):
            with self.subTest(label):
                with self.assertRaisesRegex(ValueError, message):
                    self.enqueue(dispatched=[newer, green], commits=commits)
                self.assertEqual(self.calls, [])

    def test_a_failed_run_names_each_failed_step_and_the_rerun(self) -> None:
        """Run 45776538246 (#1084): a shard lost a package download inside the
        composite setup action and its completion job failed with it. The one-line
        refusal names both jobs with their failed steps and the rerun (#1100)."""
        green = self.at(PREVIOUS, 2, "2026-11-12T02:00:00Z")
        failed = self.at(HEAD, 8, "2026-11-12T03:00:00Z", conclusion="failure")

        def job(number: int, name: str, step: str) -> ci_log.Job:
            return {
                "id": number,
                "run_id": 8,
                "name": name,
                "status": "completed",
                "conclusion": "failure",
                "html_url": f"https://github.com/example/fork/actions/runs/8/job/{number}",
                "steps": [
                    {"name": "Set up job", "conclusion": "success"},
                    {"name": step, "conclusion": "failure"},
                ],
            }

        jobs = [
            job(
                11,
                "native / simulation (1)",
                "Run ./.github/actions/native-environment",
            ),
            job(12, "native / complete", "Require every native job"),
            {**job(13, "native / build", "unused"), "conclusion": "success"},
        ]
        with self.assertRaises(ValueError) as refused:
            self.enqueue(
                dispatched=[failed, green], commits=[PREVIOUS, HEAD], jobs=jobs
            )
        message = str(refused.exception)
        self.assertNotIn("\n", message)
        self.assertIn(
            "failed jobs: native / simulation (1) at step "
            "'Run ./.github/actions/native-environment', native / complete at step "
            "'Require every native job'; ",
            message,
        )
        self.assertIn("gh run rerun 8 --failed --repo example/fork", message)
        self.assertNotIn("native / build", message)
        # Jobs GitHub does not return leave the refusal as it was.
        unread = subprocess.CalledProcessError(1, ["gh"], "", "HTTP 502")
        with self.assertRaises(ValueError) as refused:
            self.enqueue(
                dispatched=[failed, green], commits=[PREVIOUS, HEAD], jobs=unread
            )
        self.assertTrue(str(refused.exception).endswith("actions/runs/8"))

    def test_failed_steps_read_the_attempt_the_run_was_read_at(self) -> None:
        """A rerun between the two reads: the jobs are attempt 1's, as the run
        snapshot is, and no rerun is advised on them (#1100 review)."""
        run = self.at(HEAD, 8, "2026-11-12T03:00:00Z", conclusion="failure")
        run["run_attempt"] = 1
        job: ci_log.Job = {
            "id": 11,
            "run_id": 8,
            "name": "native / simulation (1)",
            "status": "completed",
            "conclusion": "failure",
            "html_url": "https://github.com/example/fork/actions/runs/8/job/11",
            "steps": [{"name": "Run scenarios", "conclusion": "failure"}],
        }
        with (
            patch.object(ci, "run_jobs", return_value=[job]) as jobs,
            patch.object(ci, "api", return_value={"run_attempt": 2}),
        ):
            message = ci.failed_steps("example/fork", run)
        jobs.assert_called_once_with("example/fork", 8, 1)
        self.assertIn("native / simulation (1) at step 'Run scenarios'", message)
        self.assertIn("attempt 2 has started since", message)
        self.assertNotIn("gh run rerun", message)
        # Read at its latest attempt, the run gets the rerun command.
        with (
            patch.object(ci, "run_jobs", return_value=[job]),
            patch.object(ci, "api", return_value={"run_attempt": 1}),
        ):
            message = ci.failed_steps("example/fork", run)
        self.assertIn("gh run rerun 8 --failed --repo example/fork", message)

    def test_a_run_outside_the_pr_commits_is_no_run(self) -> None:
        # A rebase or force-push drops the commits earlier runs tested.
        outside = self.at(PREVIOUS, 2, "2026-11-12T02:00:00Z")
        with self.assertRaisesRegex(ValueError, "no requested run.*--profile native"):
            self.enqueue(requested=outside, commits=[PARENT, HEAD])

    def test_a_bootstrap_not_yet_planned_is_pending(self) -> None:
        # Its jobs list is empty until the plan job starts: it may be a
        # bootstrap, so it holds the PR out like a running run.
        planning = {
            "id": 6,
            "status": "queued",
            "conclusion": None,
            "created_at": "2026-11-12T05:00:00Z",
            "display_title": "CI full PR 170 bootstrap-6",
            "head_sha": HEAD,
            "html_url": "planning",
        }
        with self.assertRaisesRegex(ValueError, "full bootstrap at .*queued/None"):
            self.enqueue(labeled=[planning])
        # Once finished without a plan job, it tested nothing.
        done = dict(planning, status="completed", conclusion="success")
        reported, _ = self.enqueue(
            labeled=[dict(done, conclusion="startup_failure")],
            entry={"state": "QUEUED", "position": 1},
        )
        self.assertTrue(reported.startswith("queued"))

    def test_a_passing_run_past_the_first_hundred_dispatches_is_found(self) -> None:
        others = [
            dict(
                self.REQUESTED,
                id=100 + n,
                display_title=f"CI native PR 171 {'c' * 32}-{HEAD}",
                created_at="2026-11-13T00:00:00Z",
            )
            for n in range(100)
        ]
        entry = {"state": "QUEUED", "position": 1}
        reported, _ = self.enqueue(
            pages=[others, [self.REQUESTED]], requested=None, entry=entry
        )
        self.assertTrue(reported.startswith("queued"))

    def test_equal_creation_times_resolve_by_id(self) -> None:
        created = "2026-11-12T02:00:00Z"
        red = self.at(HEAD, 7, created, conclusion="failure")
        green = self.at(PREVIOUS, 8, created)
        commits = [PREVIOUS, HEAD]
        entry = {"state": "QUEUED", "position": 1}
        for order in ([red, green], [green, red]):
            reported, _ = self.enqueue(dispatched=order, commits=commits, entry=entry)
            self.assertTrue(reported.startswith("queued"))
        for order in ([red, dict(green, id=6)], [dict(green, id=6), red]):
            with self.assertRaisesRegex(ValueError, "runs/7"):
                self.enqueue(dispatched=order, commits=commits)

    def test_a_truncated_comparison_counts_the_head_only(self) -> None:
        earlier = self.at(PREVIOUS, 2, "2026-11-12T02:00:00Z")
        commits = [PREVIOUS] + [f"{n:040x}" for n in range(248)] + [HEAD]
        self.assertEqual(len(commits), 250)
        reported, _ = self.enqueue(
            requested=earlier,
            commits=commits,
            total=250,
            entry={"state": "QUEUED", "position": 1},
        )
        self.assertTrue(reported.startswith("queued"))
        with self.assertRaisesRegex(ValueError, "no requested run"):
            self.enqueue(requested=earlier, commits=commits, total=251)
        with self.assertRaisesRegex(ValueError, "omits some of the PR's commits"):
            self.enqueue(commits=commits, total=251)
        with patch.object(
            ci.preflight_stamp, "log_override", return_value=Path("overrides.log")
        ) as logged:
            reported, _ = self.enqueue(
                commits=commits,
                total=251,
                no_recheck="verified head-only comparison",
                entry={"state": "QUEUED", "position": 1},
            )
        self.assertTrue(reported.startswith("queued"))
        logged.assert_called_once_with(
            "no-recheck", "PR #170", HEAD, "verified head-only comparison"
        )

    def test_a_workflow_change_needs_its_passing_run_at_the_head(self) -> None:
        # ci-invalidate.yml can carry a bootstrap's Full status across an inert
        # docs push; the bootstrap itself must be at the head (CI administration).
        bootstrap = {
            "id": 5,
            "status": "completed",
            "conclusion": "success",
            "created_at": "2026-11-12T05:00:00Z",
            "display_title": "CI full PR 170 bootstrap-5",
            "head_sha": PREVIOUS,
            "html_url": "bootstrap",
        }
        workflow = [{"filename": ".github/workflows/ci-quick.yml"}]
        with self.assertRaisesRegex(
            ValueError,
            f"changes .github/workflows/.*full bootstrap bootstrap.*{PREVIOUS}",
        ):
            self.enqueue(labeled=[bootstrap], commits=[PREVIOUS, HEAD], files=workflow)
        self.assertEqual(self.calls, [])
        entry = {"state": "QUEUED", "position": 1}
        reported, _ = self.enqueue(
            labeled=[dict(bootstrap, head_sha=HEAD)],
            commits=[PREVIOUS, HEAD],
            files=workflow,
            entry=entry,
        )
        self.assertTrue(reported.startswith("queued"))
        # Without a workflow change the same ancestor bootstrap counts.
        reported, _ = self.enqueue(
            labeled=[bootstrap], commits=[PREVIOUS, HEAD], entry=entry
        )
        self.assertTrue(reported.startswith("queued"))

    def test_a_workflow_change_needs_a_green_bootstrap_at_its_head(self) -> None:
        # A green native run at the head is not the bootstrap Full CI
        # administration requires; one on an earlier commit can carry its Full
        # status across an inert push.
        bootstrap = {
            "id": 5,
            "status": "completed",
            "conclusion": "success",
            "created_at": "2026-11-12T01:00:00Z",
            "display_title": "CI full PR 170 bootstrap-5",
            "head_sha": PREVIOUS,
            "html_url": "bootstrap",
        }
        workflow = [{"filename": ".github/workflows/ci-quick.yml"}]
        commits = [PREVIOUS, HEAD]
        for label, labeled, state in (
            ("ancestor bootstrap", [bootstrap], "none"),
            ("no bootstrap", [], "none"),
            (
                "red bootstrap at head",
                [dict(bootstrap, head_sha=HEAD, conclusion="failure")],
                "bootstrap",
            ),
        ):
            with self.subTest(label):
                with self.assertRaisesRegex(
                    ValueError, f"green bootstrap Full at its head {HEAD}: {state}"
                ):
                    self.enqueue(labeled=labeled, commits=commits, files=workflow)
        reported, _ = self.enqueue(
            labeled=[dict(bootstrap, head_sha=HEAD)],
            commits=commits,
            files=workflow,
            entry={"state": "QUEUED", "position": 1},
        )
        self.assertTrue(reported.startswith("queued"))

    def test_ejected_head_queues_again_once_only_with_retry(self) -> None:
        entry = {"state": "QUEUED", "position": 1}
        with self.assertRaisesRegex(ValueError, "runs/3.*--retry REASON"):
            self.enqueue(queue=[self.EJECTED])
        reported, _ = self.enqueue(
            queue=[self.EJECTED], retry="lost runner", entry=entry
        )
        self.assertTrue(reported.startswith("queued"))
        twice = [self.EJECTED, dict(self.EJECTED, created_at="2026-11-12T00:00:00Z")]
        with self.assertRaisesRegex(ValueError, "2 times.*root"):
            self.enqueue(queue=twice, retry="lost runner", entry=entry)
        passed = dict(self.EJECTED, conclusion="success")
        reported, _ = self.enqueue(queue=[passed], entry=entry)
        self.assertTrue(reported.startswith("queued"))

    def test_run_cancelled_by_a_job_timeout_counts_as_a_removal(self) -> None:
        # #938: a job timeout ends the merge-group run cancelled, not failed.
        entry = {"state": "QUEUED", "position": 1}
        cancelled = dict(self.EJECTED, conclusion="cancelled")
        with self.assertRaisesRegex(ValueError, "runs/3.*--retry REASON"):
            self.enqueue(queue=[cancelled])
        reported, _ = self.enqueue(queue=[cancelled], retry="job timeout", entry=entry)
        self.assertTrue(reported.startswith("queued"))
        twice = [cancelled, dict(self.EJECTED, created_at="2026-11-12T00:00:00Z")]
        with self.assertRaisesRegex(ValueError, "2 times.*root"):
            self.enqueue(queue=twice, retry="job timeout", entry=entry)

    def test_a_new_head_after_ejection_needs_a_stamp_and_the_joined_checks(
        self,
    ) -> None:
        entry = {"state": "QUEUED", "position": 1}
        reported, _ = self.enqueue(queue=[self.EJECTED], ejected=PREVIOUS, entry=entry)
        self.assertTrue(reported.startswith("queued"))
        self.assertEqual(self.stamp.call_args.args, (170, HEAD, None))
        for check in ("queue_clash", "build_clash"):
            with (
                self.subTest(check),
                patch.object(ci, check, Mock(return_value="clashes")),
                self.assertRaisesRegex(ValueError, "clashes"),
            ):
                self.enqueue(queue=[self.EJECTED], ejected=PREVIOUS, entry=entry)

    def test_a_run_that_dequeue_cancelled_is_no_failure_of_the_queue(self) -> None:
        entry = {"state": "QUEUED", "position": 1}
        taken = dict(
            self.EJECTED,
            id=33,
            conclusion="cancelled",
            created_at="2026-11-13T00:00:00Z",
            html_url="https://github.com/example/fork/actions/runs/33",
        )
        log = [("dequeue", "PR #170", HEAD), (ci.DEQUEUED, taken["html_url"], MERGE)]

        def logged(
            kinds: tuple[str, ...], subject: str, commit: str | None = None
        ) -> dict[str, str] | None:
            for kind, named, at in log:
                if kind in kinds and named == subject and commit in (None, at):
                    return {
                        "kind": kind,
                        "reason": "a fault",
                        "commit": at,
                        "at": "2026-11-13T00:01:00Z",
                    }
            return None

        # What cancelling a run leaves: the job it stopped, and the jobs that sum up.
        stopped = [
            job_row(1, "platform / Windows (x64) / CI", "cancelled"),
            job_row(2, "platform / Check Annotations", "failure"),
            job_row(3, "platform / complete", "failure"),
            job_row(4, "Publish validation result", "failure"),
        ]
        failed = [job_row(5, "native / simulation (1)", "failure"), *stopped]
        with (
            patch.object(ci.preflight_stamp, "last_logged", side_effect=logged),
            patch.object(ci, "run_jobs", return_value=stopped) as jobs,
        ):
            # The same head says why the reason is settled, and has its one retry left.
            with self.assertRaisesRegex(ValueError, r"\(a fault\).*--retry REASON"):
                self.enqueue(queue=[taken], entry=entry)
            for queue in ([taken], [taken, taken], [taken, self.EJECTED]):
                with self.subTest(retried=len(queue)):
                    reported, _ = self.enqueue(queue=queue, retry="fixed", entry=entry)
                    self.assertTrue(reported.startswith("queued"))
            twice = [taken, self.EJECTED, self.EJECTED]
            with self.assertRaisesRegex(ValueError, "2 times.*root"):
                self.enqueue(queue=twice, retry="fixed", entry=entry)
            # A new head owes what any enqueue asks, and no stamp.
            log[0] = ("dequeue", "PR #170", PREVIOUS)
            self.enqueue(queue=[taken], ejected=PREVIOUS, entry=entry)
            self.stamp.assert_not_called()
            # It does where the head taken out had failed by itself before, where the
            # run ended before the cancel, or where a job of it failed by itself.
            ended = dict(taken, conclusion="failure")
            for label, queue, rows in (
                ("before", [taken, self.EJECTED], stopped),
                ("ended", [ended], stopped),
                ("a job", [taken], failed),
            ):
                jobs.return_value = rows
                with self.subTest(label):
                    self.enqueue(queue=queue, ejected=PREVIOUS, entry=entry)
                    self.assertEqual(self.stamp.call_args.args, (170, HEAD, None))

    def test_the_last_removal_is_judged_and_not_an_older_failure(self) -> None:
        """A head fails, a fixed one is queued and taken out before GitHub lists
        its run: the failure listed is of the older head."""
        older = dict(self.EJECTED, id=3, created_at="2026-11-12T00:00:00Z")
        later = dict(older, created_at="9999-11-12T00:00:00Z")
        third = "c" * 40
        for label, run, tested, head, retry, stamps, answered in (
            ("a further fix owes no stamp", older, PREVIOUS, third, None, 0, False),
            ("a settled retry answers it", older, PREVIOUS, HEAD, "ok", 0, True),
            ("the head taken out had failed", older, HEAD, third, None, 1, False),
            ("a failure since is judged", later, PREVIOUS, third, None, 1, False),
            ("both hold", later, PREVIOUS, HEAD, "ok", 1, True),
        ):
            with (
                self.subTest(label),
                tempfile.TemporaryDirectory() as folder,
                patch.object(
                    ci.preflight_stamp, "common_local", return_value=Path(folder)
                ),
                patch.object(ci, "queue_runs", return_value=[run]),
                patch.object(ci, "ejected_head", return_value=tested),
                patch.object(ci, "require_stamp") as stamp,
                patch("builtins.print"),
            ):
                ci.preflight_stamp.log_override("dequeue", "PR #170", HEAD, "a fault")
                ci.requeue_gate("example/fork", 170, "opened", head, retry)
                self.assertEqual(stamp.call_count, stamps)
                self.assertEqual(ci.taken_out(170, HEAD) is None, answered)

    def test_a_new_head_after_ejection_without_a_stamp_is_refused(self) -> None:
        with (
            patch.object(ci, "queue_runs", return_value=[self.EJECTED]),
            patch.object(ci, "ejected_head", return_value=PREVIOUS),
            patch.object(ci.preflight_stamp, "stamp_for", return_value=None),
            self.assertRaisesRegex(ValueError, "no preflight stamp"),
        ):
            ci.requeue_gate("example/fork", 170, "opened", HEAD, None)

    def test_enqueue_refuses_a_body_without_its_attribution_line(self) -> None:
        for body in (
            "",
            "Agent: /x | Model: m",
            "Agent /x | Model: m | Reasoning effort: high",
        ):
            with (
                self.subTest(body=body),
                patch.dict(PULL, body=body),
                self.assertRaisesRegex(ValueError, "attribution line"),
            ):
                self.enqueue()
        self.assertEqual(self.calls, [])

    def test_enqueue_refuses_residue_no_open_issue_holds(self) -> None:
        # #1441: a line in the PR's own body holds nothing; a body edit passes.
        body = f"{PULL['body']}\n\n## Residue\n\n- The private cursors stay.\n"
        with (
            patch.dict(PULL, body=body),
            patch.object(ci, "closing_issues", return_value=set()),
            self.assertRaisesRegex(ValueError, "no open issue holds"),
        ):
            self.enqueue()
        self.assertEqual(self.merges(), [])

    def test_a_closing_colon_or_a_linked_issue_closes_the_holder(self) -> None:
        linked = json.dumps({"closingIssuesReferences": [{"number": 9}]})
        with patch.object(ci, "gh", return_value=linked):
            self.assertEqual(
                ci.closing_issues("example/fork", 170, "Closes: #1401"), {1401, 9}
            )

    def test_a_failed_read_refuses_rather_than_passes_residue(self) -> None:
        # A 503 past the retries must not let a handoff to #1041 through.
        body = "## Known limits\n\nFor #1041: broadcast addresses.\n"
        failure = subprocess.CalledProcessError(1, ["gh"], stderr="HTTP 503")
        missing = subprocess.CalledProcessError(1, ["gh"], stderr="HTTP 404")
        with (
            patch.object(ci, "closing_issues", return_value=set()),
            patch.object(ci, "api", side_effect=failure),
            self.assertRaisesRegex(ValueError, "cannot verify"),
        ):
            ci.unheld_residue("example/fork", 170, body)
        with (
            patch.object(ci, "closing_issues", return_value=set()),
            patch.object(ci, "api", side_effect=missing),
        ):
            self.assertEqual(ci.unheld_residue("example/fork", 170, body), [])

    def output(self) -> str:
        return "\n".join(str(c.args[0]) for c in self.printed.call_args_list)

    def merges(self) -> list[tuple[str, ...]]:
        return [call for call in self.calls if call[:2] == ("pr", "merge")]

    def dispatches(self) -> list[tuple[str, ...]]:
        return [call for call in self.calls if call[:2] == ("workflow", "run")]

    DISPATCH = (
        "workflow", "run", "ci-invalidate.yml", "--repo", "example/fork",
        "--ref", "rust-migration", "-f", "pr=170",
    )  # fmt: skip

    def test_enqueue_refuses_a_conflicting_pr_before_any_write(self) -> None:
        with self.assertRaisesRegex(
            ValueError,
            r"conflicts with rust-migration: merge origin/rust-migration .*"
            "enqueue again once Quick is green",
        ):
            self.enqueue(mergeables=[False])
        self.assertEqual(self.calls, [])

    def test_enqueue_dispatches_a_missing_full_validation_status(self) -> None:
        armed = {"enabledAt": "date"}
        text, calls = self.enqueue(statuses=[[], [], [GATE_STATUS]], armed=armed)
        self.assertEqual(
            text,
            "auto-merge armed: GitHub queues the PR once its pending required checks pass",
        )
        self.assertEqual(self.dispatches(), [self.DISPATCH])
        self.assertLess(calls.index(self.DISPATCH), calls.index(self.merges()[0]))
        self.assertEqual(self.status_reads, 3)
        # With the gate's status present nothing is dispatched.
        self.enqueue(armed=armed)
        self.assertEqual(self.dispatches(), [])
        self.assertEqual(len(self.merges()), 1)

    def test_enqueue_without_a_status_names_the_dispatch_and_queues_nothing(
        self,
    ) -> None:
        command = "gh " + " ".join(self.DISPATCH)
        failed = subprocess.CalledProcessError(1, "gh", "", "HTTP 422: no ref")
        for label, options in (
            ("never appears", {"statuses": [[]]}),
            ("dispatch fails", {"statuses": [[]], "dispatch_error": failed}),
        ):
            with self.subTest(label):
                with self.assertRaises(ValueError) as refused:
                    self.enqueue(**options)
                self.assertIn(command, str(refused.exception))
                self.assertIn(
                    "then run ci.py enqueue 170 again", str(refused.exception)
                )
                self.assertEqual(self.merges(), [])
                self.assertEqual(len(self.dispatches()), 1)

    def test_enqueue_on_a_foreign_status_or_a_kept_placeholder(self) -> None:
        foreign = dict(GATE_STATUS, creator={"login": "someone", "type": "User"})
        with self.assertRaisesRegex(ValueError, "set by someone.*push a commit"):
            self.enqueue(statuses=[[foreign]])
        self.assertEqual((self.dispatches(), self.merges()), ([], []))
        with self.assertRaisesRegex(
            ValueError, r"bootstrap Full .*file lookup failed.*pr=170"
        ):
            self.enqueue(statuses=[[PLACEHOLDER_STATUS]])
        self.assertEqual((len(self.dispatches()), self.merges()), (1, []))
        # A dispatch that replaces the placeholder lets the PR queue.
        self.enqueue(
            statuses=[[PLACEHOLDER_STATUS], [GATE_STATUS, PLACEHOLDER_STATUS]],
            armed={"enabledAt": "date"},
        )
        self.assertEqual((len(self.dispatches()), len(self.merges())), (1, 1))

    def ready(self, **options: object) -> list[tuple[str, ...]]:
        """Run ready on an EnqueueWorld of `options`; return its writes."""
        world = EnqueueWorld(**cast(dict[str, Any], options))
        args = argparse.Namespace(repo="example/fork", pr=170, unstamped=None)
        self.within(world, lambda: ci.ready(args))
        return self.calls

    def test_ready_dispatches_a_missing_status_before_the_mark(self) -> None:
        mark = ("pr", "ready", "170", "--repo", "example/fork")
        self.assertEqual(
            self.ready(statuses=[[], [GATE_STATUS]]), [self.DISPATCH, mark]
        )
        # Outside merge-queue tooling's window nothing is dispatched; it says why.
        unset = [{"name": "CI_ON_DEMAND", "value": ""}]
        self.assertEqual(self.ready(statuses=[[]], variables=unset), [mark])
        self.assertIn("bootstrap window", self.output())

    def test_a_workflow_change_holding_the_placeholder_is_not_dispatched(
        self,
    ) -> None:
        """In merge-queue mode the invalidator would write its placeholder again."""
        mark = ("pr", "ready", "170", "--repo", "example/fork")
        queue_mode = [
            {"name": "CI_ON_DEMAND", "value": "true"},
            {"name": "CI_MERGE_QUEUE", "value": "true"},
        ]
        workflow = [{"filename": ".github/workflows/ci-quick.yml"}]
        calls = self.ready(
            statuses=[[PLACEHOLDER_STATUS]], variables=queue_mode, files=workflow
        )
        self.assertEqual(calls, [mark])
        self.assertIn("needs root's reviewed bootstrap Full", self.output())
        self.assertEqual(self.status_reads, 1)

    def test_ready_marks_the_head_when_the_dispatch_fails(self) -> None:
        mark = ("pr", "ready", "170", "--repo", "example/fork")
        failed = subprocess.CalledProcessError(1, "gh", "", "HTTP 422: no ref")
        self.assertEqual(
            self.ready(statuses=[[]], dispatch_error=failed), [self.DISPATCH, mark]
        )
        self.assertIn("dispatching ci-invalidate.yml failed (HTTP 422", self.output())

    def test_ready_marks_nothing_after_a_push_during_the_status_wait(self) -> None:
        with self.assertRaisesRegex(ci.HeadMoved, "PR head changed"):
            self.ready(statuses=[[]], heads=[HEAD, PREVIOUS])
        self.assertEqual(self.calls, [self.DISPATCH])

    FAILED_READ = subprocess.CalledProcessError(1, "gh", "", "HTTP 500: boom")

    def test_enqueue_queues_nothing_once_the_pr_turns_conflicting(self) -> None:
        """The base moves during the status wait and the PR conflicts."""
        with self.assertRaisesRegex(ValueError, "conflicts with rust-migration"):
            self.enqueue(statuses=[[], [GATE_STATUS]], mergeables=[True, True, False])
        self.assertEqual((len(self.dispatches()), self.merges()), (1, []))

    def test_a_foreign_replaceable_status_is_dispatched_over(self) -> None:
        someone = {"login": "someone", "type": "User"}
        armed = {"enabledAt": "date"}
        moved = dict(GATE_STATUS, state="failure", description=ci.MOVED)
        for status in (PLACEHOLDER_STATUS, moved):
            foreign = dict(status, creator=someone)
            with self.subTest(status["description"]):
                self.enqueue(statuses=[[foreign], [GATE_STATUS]], armed=armed)
                self.assertEqual((len(self.dispatches()), len(self.merges())), (1, 1))

    def test_failed_reads_around_the_dispatch(self) -> None:
        armed = {"enabledAt": "date"}
        command = "gh " + " ".join(self.DISPATCH)
        # A failed variable read leaves the rule to the workflow: it dispatches.
        self.enqueue(
            statuses=[[], [GATE_STATUS]], variables=self.FAILED_READ, armed=armed
        )
        self.assertEqual((len(self.dispatches()), len(self.merges())), (1, 1))
        for label, options in (
            ("status read", {"statuses": [self.FAILED_READ]}),
            (
                "pull read after the dispatch",
                {"statuses": [[]], "heads": [HEAD, self.FAILED_READ]},
            ),
            ("status read after the dispatch", {"statuses": [[], self.FAILED_READ]}),
        ):
            with self.subTest(label):
                with self.assertRaises(ValueError) as refused:
                    self.enqueue(**options)
                self.assertIn("HTTP 500: boom", str(refused.exception))
                self.assertIn(command, str(refused.exception))
                self.assertEqual(self.merges(), [])
        # ready marks the head it read, whatever the status read said.
        mark = ("pr", "ready", "170", "--repo", "example/fork")
        self.assertEqual(self.ready(statuses=[self.FAILED_READ]), [mark])
        self.assertIn("HTTP 500: boom", self.output())

    def test_ready_marks_nothing_after_a_push_before_either_mark(self) -> None:
        # A push lands while Quick is read: no mark.
        with self.assertRaises(ci.HeadMoved):
            self.ready(push_at_quick=True)
        self.assertEqual(self.calls, [])
        # A push lands between returning a skipped ready PR to draft and the mark.
        mark = ("pr", "ready", "170", "--repo", "example/fork")
        skipped = dict(self.QUICK, conclusion="skipped")
        with self.assertRaises(ci.HeadMoved):
            self.ready(quick=skipped, heads=[HEAD, HEAD, PREVIOUS])
        self.assertEqual(self.calls, [(*mark, "--undo")])

    def test_ready_after_a_failed_read_in_the_status_wait(self) -> None:
        mark = ("pr", "ready", "170", "--repo", "example/fork")
        self.assertEqual(
            self.ready(statuses=[[], self.FAILED_READ]), [self.DISPATCH, mark]
        )
        self.assertIn("HTTP 500: boom", self.output())
        # The head is read again before the mark: a push meanwhile is not marked.
        with self.assertRaises(ci.HeadMoved):
            self.ready(statuses=[[], self.FAILED_READ], heads=[HEAD, HEAD, PREVIOUS])
        self.assertEqual(self.calls, [self.DISPATCH])

    def test_no_status_read_starts_past_the_deadline(self) -> None:
        with (
            patch.object(ci.time, "monotonic", side_effect=[0, 299, 300]),
            patch.object(ci.time, "sleep"),
            patch.object(ci, "api", return_value=PULL),
            patch.object(ci, "gh") as gh,
        ):
            reason = ci.await_full_status("example/fork", 170, HEAD, "retry")
        gh.assert_not_called()
        self.assertIn("300 seconds after the dispatch", reason or "")

    def test_the_status_wait_sleeps_no_further_than_its_deadline(self) -> None:
        with (
            patch.object(ci.time, "monotonic", side_effect=[0, 299, 299, 310]),
            patch.object(ci.time, "sleep") as sleep,
            patch.object(ci, "api", return_value=PULL),
            patch.object(ci, "gh", return_value=json.dumps([[]])),
        ):
            reason = ci.await_full_status("example/fork", 170, HEAD, "retry")
        self.assertEqual([c.args for c in sleep.call_args_list], [(1,)])
        self.assertEqual(
            reason,
            f"no Full validation status at {HEAD} 300 seconds after the dispatch; retry",
        )

    def test_enqueue_names_every_missing_acceptance(self) -> None:
        growth = {"kind": "growth", "counter": "tools_cpp", "added": {"t.cpp": 3}}
        lint = {
            "kind": "lint",
            "tool": "clippy",
            "site": "rust/x.rs | fn f | too_many_lines | item",
            "before": [],
            "after": [120],
        }
        carry = {"kind": "carry", "tool": "clippy", "from": "a", "to": "b"}
        records = [growth, lint, carry]

        def accepting(*accepted: Mapping[str, object]) -> dict[str, str]:
            return {
                "body": "Agent: /review | Model: m | Reasoning effort: high\n"
                "```cleanup-acceptance\n"
                + json.dumps({"head": PREVIOUS, "accept": list(accepted)})
                + "\n```"
            }

        entry = {"state": "QUEUED", "position": 1}
        for comments, missing in (
            ([], 2),
            ([accepting(growth)], 1),
            # The implementer's own block accepts nothing.
            (
                [
                    dict(
                        accepting(growth, lint),
                        body=accepting(growth, lint)["body"].replace(
                            "/review", "/implementation"
                        ),
                    )
                ],
                2,
            ),
        ):
            with (
                self.subTest(comments=len(comments), missing=missing),
                self.assertRaisesRegex(
                    ValueError, f"lacks {missing} cleanup"
                ) as raised,
            ):
                self.enqueue(records=records, comments=comments, entry=entry)
            self.assertEqual(self.calls, [])
            text = str(raised.exception)
            self.assertIn("too_many_lines", text)
            self.assertNotIn("carry", text)
        # An acceptance read at an earlier head holds at this one.
        reported, calls = self.enqueue(
            records=records, comments=[accepting(growth, lint)], entry=entry
        )
        self.assertTrue(reported.startswith("queued"))
        self.assertEqual(calls[0][:2], ("pr", "merge"))

    def test_records_are_read_from_commits(self) -> None:
        site = "rust/x.rs | impl Native | allow clippy::x"
        record = {
            "kind": "suppression",
            "tool": "rust",
            "site": site,
            "before": 0,
            "after": 1,
            "operation": "o",
            "source_contract": "s",
            "reason": "r",
            "retiring_owner": "w",
            "retirement_condition": "c",
        }
        item = "#[allow(clippy::x)]\nimpl Native { pub const N: u8 = 1; }\n"
        records = "migration/cleanup-records/t3-x.json"
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source_fixture.initialize(root, {"rust/x.rs": "pub struct Native;\n"})
            base = vcs.git("rev-parse", "HEAD", cwd=root).strip()

            def commit(files: Mapping[str, str]) -> str:
                for path, text in files.items():
                    (root / path).parent.mkdir(parents=True, exist_ok=True)
                    (root / path).write_text(text)
                vcs.git("add", "-A", cwd=root)
                vcs.git(
                    "-c",
                    "user.name=t",
                    "-c",
                    "user.email=t@example.invalid",
                    "commit",
                    "-qm",
                    "Change: x",
                    cwd=root,
                )
                return vcs.git("rev-parse", "HEAD", cwd=root).strip()

            reviewed = commit(
                {
                    "rust/x.rs": "pub struct Native;\n" + item,
                    records: json.dumps([record]),
                }
            )
            changed = commit(
                {"rust/x.rs": "pub struct Native;\n" + item.replace("1", "2")}
            )
            # The checkout stays at the base: records come from the commits.
            vcs.git("checkout", "-q", base, cwd=root)
            body = (
                "Agent: /review | Model: m | Reasoning effort: high\n"
                "```cleanup-acceptance\n"
                + json.dumps({"head": reviewed, "accept": [record]})
                + "\n```"
            )
            rooted = partial(vcs.git, cwd=root)
            for head in (reviewed, changed):
                with (
                    self.subTest(head=head),
                    patch.object(ci.cleanup_contract, "git", rooted),
                    patch.object(ci.cleanup_contract, "ROOT", root),
                    patch.object(
                        ci,
                        "api",
                        return_value={"merge_base_commit": {"sha": base}},
                    ),
                    patch.object(
                        ci.cleanup_contract, "discussion", return_value=[body]
                    ),
                ):
                    self.assertEqual(ci.added_records("example/fork", head), [record])
                    ci.missing_acceptances("example/fork", 170, PULL, head)
            with (
                patch.object(ci.cleanup_contract, "git", rooted),
                patch.object(
                    ci, "api", return_value={"merge_base_commit": {"sha": base}}
                ),
                self.assertRaisesRegex(ValueError, f"{PREVIOUS} is not in this clone"),
            ):
                ci.added_records("example/fork", PREVIOUS)

    def test_a_comparator_that_fails_is_an_error_not_a_changed_item(self) -> None:
        site = "rust/x.rs | impl Native | allow unsafe_code"
        crashed = subprocess.CompletedProcess([], 2, "", "ModuleNotFoundError: x")
        with (
            patch.object(ci.subprocess, "run", return_value=crashed),
            self.assertRaisesRegex(ValueError, "failed \\(exit 2\\).*ModuleNotFound"),
        ):
            ci.same_items([(site, PREVIOUS, HEAD)])

    def test_acceptances_command_lists_missing_and_clears_zero(self) -> None:
        for head, missing, unsafe, expected in (
            (
                None,
                ['growth tools_cpp {"a.cpp": 1}'],
                [],
                "1 missing cleanup acceptance(s):",
            ),
            (
                HEAD[:10],
                [],
                [
                    "changed unsafe_code since 1111111111: rust/x.rs | f | allow unsafe_code"
                ],
                "1 missing cleanup acceptance(s):",
            ),
            (HEAD[:10], [], [], "0 missing cleanup acceptances"),
        ):
            args = argparse.Namespace(pr=170, repo="example/fork", head=head)
            out = io.StringIO()
            with (
                self.subTest(head=head, missing=len(missing), unsafe=len(unsafe)),
                patch.object(ci, "api", return_value=PULL),
                patch.object(ci, "unaccepted_records", return_value=missing) as check,
                patch.object(
                    ci, "unreviewed_exempt_unsafe", return_value=unsafe
                ) as unsafe_check,
                contextlib.redirect_stdout(out),
            ):
                ci.acceptances_command(args)
            check.assert_called_once_with("example/fork", 170, PULL["body"], HEAD)
            unsafe_check.assert_called_once_with(
                ci.ReviewContext("example/fork", 170, PULL, HEAD)
            )
            self.assertIn(expected, out.getvalue())
            for line in [*missing, *unsafe]:
                self.assertIn(line, out.getvalue())
        mismatch = argparse.Namespace(pr=170, repo="example/fork", head=PREVIOUS[:10])
        with (
            patch.object(ci, "api", return_value=PULL),
            self.assertRaisesRegex(ValueError, f"head is {HEAD}, not {PREVIOUS[:10]}"),
        ):
            ci.acceptances_command(mismatch)

    def test_a_skipped_quick_counts_only_when_alone(self) -> None:
        skipped = dict(
            self.QUICK, conclusion="skipped", started_at="2026-11-12T01:00:05Z"
        )
        for runs in ([self.QUICK, skipped], [skipped, self.QUICK]):
            with patch.object(
                ci, "api", return_value={"check_runs": [dict(run) for run in runs]}
            ):
                self.assertEqual(ci.latest_quick("example/fork", HEAD), self.QUICK)
        with self.assertRaisesRegex(ValueError, "ci.py ready 170"):
            self.enqueue(quick=skipped)


class OwedNoteTests(unittest.TestCase):
    """Enqueue lists what still names each issue the merge closes (#1441)."""

    def test_an_issue_linked_in_the_sidebar_is_listed(self) -> None:
        out = io.StringIO()
        with (
            patch.object(ci, "closing_issues", return_value={1400}),
            patch.object(ci, "residue_read", return_value={"number": 1400}),
            patch.object(ci.residue_holders, "read_owed", return_value=["#736: row"]),
            contextlib.redirect_stdout(out),
        ):
            ci.print_owed("o/r", 7, "Part of #1400.", "abc")
        self.assertIn("#736: row", out.getvalue())

    def test_a_failed_read_is_a_note(self) -> None:
        out = io.StringIO()
        with (
            patch.object(ci, "closing_issues", side_effect=KeyError("refs")),
            patch.object(ci, "residue_read", side_effect=ValueError("down")),
            contextlib.redirect_stdout(out),
        ):
            ci.print_owed("o/r", 7, "Closes #1400.", "abc")
        self.assertIn("Could not list what still names #1400", out.getvalue())


if __name__ == "__main__":
    unittest.main()
