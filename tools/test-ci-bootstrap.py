#!/usr/bin/env python3
"""Exercise ci.py bootstrap's CI_ON_DEMAND window, restore, invalidation and audit."""

import contextlib
import io
import json
import os
import signal
import stat
import subprocess
import sys
import tempfile
import unittest
from collections.abc import Callable, Generator
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, TypeVar
from unittest.mock import patch

import ci
import ci_log
from ci_test_support import HEAD, PREVIOUS, PULL, gateway_error, job_row

REPO = "example/fork"
PR = 170
RUN_ID = 555
RUN_URL = f"https://github.com/{REPO}/actions/runs/{RUN_ID}"
WORKFLOW_FILES = [{"filename": ".github/workflows/ci-linux.yml"}]
NON_WORKFLOW_FILES = [{"filename": "tools/ci.py"}]
OTHER_A = "1" * 40
OTHER_A_NEW = "2" * 40
OTHER_B = "3" * 40
OTHER_C = "4" * 40
AGENT = "/root/routine-bootstrap-170"
MODEL = "claude-sonnet-5-6"
EFFORT = "medium"
ATTRIBUTION = f"Agent: {AGENT} | Model: {MODEL} | Reasoning effort: {EFFORT}"


T = TypeVar("T")


def pull_with_repo(
    head_repo: object = None,
    *,
    use_default_repo: bool = True,
    **overrides: object,
) -> dict[str, Any]:
    repo_val = {"full_name": REPO} if use_default_repo else head_repo
    return {
        **PULL,
        "head": {"sha": HEAD, "ref": "t3/branch", "repo": repo_val},
        **overrides,
    }


def bootstrap_run(
    status: str = "in_progress",
    conclusion: str | None = None,
    created_at: str = "2099-01-01T00:00:00Z",
) -> dict[str, Any]:
    return {
        "id": RUN_ID,
        "display_title": f"CI full PR {PR} bootstrap-{RUN_ID}",
        "event": "pull_request",
        "head_branch": "t3/branch",
        "head_sha": HEAD,
        "status": status,
        "conclusion": conclusion,
        "created_at": created_at,
        "html_url": RUN_URL,
    }


def cli_args(request_file: Path, *extra: str) -> list[str]:
    return [
        "ci.py",
        "bootstrap",
        str(PR),
        "--repo",
        REPO,
        "--agent",
        AGENT,
        "--model",
        MODEL,
        "--effort",
        EFFORT,
        "--request-file",
        str(request_file),
        "--interval",
        "1",
        *extra,
    ]


@dataclass
class FakeGitHub:
    """In-memory mock of GitHub's variables, PRs, runs, jobs and comments."""

    on_demand: str | None = "true"
    pull: dict[str, Any] = field(default_factory=pull_with_repo)
    pulls_reads: list[dict[str, Any]] = field(default_factory=list)
    files: list[dict[str, str]] = field(default_factory=lambda: list(WORKFLOW_FILES))
    open_snapshots: list[list[dict[str, Any]]] = field(
        default_factory=lambda: [
            [{"number": PR, "headRefOid": HEAD}],
            [{"number": PR, "headRefOid": HEAD}],
        ]
    )
    workflow_runs: list[list[dict[str, Any]]] = field(
        default_factory=lambda: [[bootstrap_run()]]
    )
    run_states: list[dict[str, Any]] = field(
        default_factory=lambda: [
            bootstrap_run("in_progress", None),
            bootstrap_run("completed", "success"),
        ]
    )
    job_states: list[list[ci_log.Job]] = field(
        default_factory=lambda: [
            [job_row(1, "plan", "success")],
            [job_row(1, "plan", "success"), job_row(2, "quick", "success")],
        ]
    )
    commit_statuses: list[dict[str, Any]] = field(
        default_factory=lambda: [
            {"context": ci.CONTEXT, "state": "success", "target_url": RUN_URL}
        ]
    )
    # Fault hooks keyed by operation name.
    on_delete: Callable[[], None] | None = None
    on_variable_list: Callable[[int], None] | None = None
    on_set_hook: Callable[[int], None] | None = None
    on_set: list[Exception | None] = field(default_factory=list)
    verify_override: str | None = None
    verify_error: Exception | None = None
    on_add_label: Callable[[], None] | None = None
    on_plan_jobs: Callable[[int], None] | None = None
    invalidate_errors: dict[int, subprocess.CalledProcessError] = field(
        default_factory=dict
    )
    list_after_error: Exception | None = None
    comment_error: Exception | None = None

    events: list[str] = field(default_factory=list)
    invalidated: list[int] = field(default_factory=list)
    comments: list[str] = field(default_factory=list)
    label_calls: list[tuple[str, ...]] = field(default_factory=list)
    _var_list_count: int = 0
    _list_count: int = 0
    _jobs_count: int = 0
    _set_count: int = 0

    def _next(self, items: list[T]) -> T:
        return items.pop(0) if len(items) > 1 else items[0]

    def _variable_list(self) -> str:
        self._var_list_count += 1
        self.events.append(f"variable-list:{self.on_demand}")
        if self.on_variable_list is not None:
            self.on_variable_list(self._var_list_count)
        if self._set_count > 0:
            if self.verify_error is not None:
                raise self.verify_error
            if self.verify_override is not None:
                val = self.verify_override
                rows = [{"name": "CI_ON_DEMAND", "value": val}] if val else []
                return json.dumps(rows)
        rows = (
            [{"name": "CI_ON_DEMAND", "value": self.on_demand}]
            if self.on_demand is not None
            else []
        )
        return json.dumps(rows)

    def _handle_variable(self, args: tuple[str, ...]) -> str:
        if args[1] == "list":
            return self._variable_list()
        if args[1] == "delete":
            self.events.append("variable-delete")
            if self.on_delete is not None:
                self.on_delete()
            self.on_demand = None
            return ""
        if args[1] == "set":
            self.events.append("variable-set")
            self._set_count += 1
            if self.on_set_hook is not None:
                self.on_set_hook(self._set_count)
            if self.on_set:
                fault = self.on_set.pop(0)
                if fault is not None:
                    raise fault
            self.on_demand = "true"
            return ""
        raise AssertionError(f"Unexpected variable call: {args}")

    def _handle_pr(self, args: tuple[str, ...]) -> str:
        if args[1] == "list":
            self._list_count += 1
            self.events.append(f"pr-list-{self._list_count}")
            if self._list_count >= 2 and self.list_after_error is not None:
                raise self.list_after_error
            return json.dumps(self._next(self.open_snapshots))
        if args[1] == "edit":
            self.label_calls.append(args)
            if "--add-label" in args:
                self.events.append("add-label")
                if self.on_add_label is not None:
                    self.on_add_label()
            elif "--remove-label" in args:
                self.events.append("remove-label")
            return ""
        raise AssertionError(f"Unexpected pr call: {args}")

    def _handle_workflow(self, args: tuple[str, ...]) -> str:
        if args[1:3] == ("run", ci.INVALIDATE):
            pr_arg = next(a for a in args if a.startswith("pr="))
            number = int(pr_arg.split("=", 1)[1])
            self.events.append(f"invalidate:{number}")
            if number in self.invalidate_errors:
                raise self.invalidate_errors[number]
            self.invalidated.append(number)
            return ""
        raise AssertionError(f"Unexpected workflow call: {args}")

    def _handle_api(self, args: tuple[str, ...]) -> str:
        if "--method" in args and "POST" in args:
            self.events.append("post-comment")
            if self.comment_error is not None:
                raise self.comment_error
            body_arg = next(a for a in args if a.startswith("body="))
            self.comments.append(body_arg.removeprefix("body="))
            return json.dumps(
                {"html_url": f"https://github.com/{REPO}/pull/{PR}#issuecomment-99"}
            )
        path = args[-1]
        if path.endswith(f"/pulls/{PR}/files?per_page=100"):
            return json.dumps([self.files])
        if "/jobs?" in path:
            self._jobs_count += 1
            self.events.append(f"jobs-{self._jobs_count}:{self.on_demand}")
            if self.on_plan_jobs is not None:
                self.on_plan_jobs(self._jobs_count)
            jobs = self._next(self.job_states)
            if self._jobs_count == 1 and self.on_demand == "true":
                # Mirror ci-request.yml's `vars.CI_ON_DEMAND != 'true'` gate on plan.
                return json.dumps([{"jobs": [job_row(1, "plan", "skipped")]}])
            return json.dumps([{"jobs": jobs}])
        raise AssertionError(f"Unexpected gh api call: {args}")

    def gh(self, *args: str) -> str:
        if args[0] == "variable":
            return self._handle_variable(args)
        if args[0] == "pr":
            return self._handle_pr(args)
        if args[0] == "workflow":
            return self._handle_workflow(args)
        if args[0] == "api":
            return self._handle_api(args)
        raise AssertionError(f"Unexpected gh call: {args}")

    def api(self, _repository: str, path: str) -> dict[str, Any]:
        if path == f"pulls/{PR}":
            if self.pulls_reads:
                return self._next(self.pulls_reads)
            return self.pull
        if path == f"actions/workflows/{ci.WORKFLOW}/runs?per_page=100":
            return {"workflow_runs": self._next(self.workflow_runs)}
        if path == f"actions/runs/{RUN_ID}":
            return self._next(self.run_states)
        if path == f"commits/{HEAD}/status":
            return {"statuses": self.commit_statuses}
        raise AssertionError(f"Unexpected api call: {path}")


class BootstrapTests(unittest.TestCase):
    def setUp(self) -> None:
        stamp = patch.object(ci, "require_stamp")
        self.stamp = stamp.start()
        self.addCleanup(stamp.stop)
        checkout = patch.object(ci, "checkout_head", return_value=None)
        checkout.start()
        self.addCleanup(checkout.stop)

    @contextlib.contextmanager
    def run_cli(
        self, fake: FakeGitHub, *extra: str
    ) -> Generator[tuple[int, str, str, Path], None, None]:
        with tempfile.TemporaryDirectory() as tmp:
            req = Path(tmp) / "bootstrap.json"
            stdout, stderr = io.StringIO(), io.StringIO()
            with (
                patch.object(ci, "gh", side_effect=fake.gh),
                patch.object(ci, "api", side_effect=fake.api),
                patch.object(ci, "failure_logs") as self.failure_logs,
                patch.object(ci.time, "sleep"),
                patch("sys.argv", cli_args(req, *extra)),
                patch("sys.stdout", stdout),
                patch("sys.stderr", stderr),
            ):
                code = ci.main()
            yield code, stdout.getvalue(), stderr.getvalue(), req

    def test_happy_path_no_other_prs_pushed_waits_for_full_run(self) -> None:
        fake = FakeGitHub(
            workflow_runs=[[], [bootstrap_run("queued", None)]],
            run_states=[
                bootstrap_run("in_progress", None),
                bootstrap_run("in_progress", None),
                bootstrap_run("completed", "success"),
            ],
            job_states=[
                [job_row(1, "plan", None)],
                [job_row(1, "plan", "success")],
                [job_row(1, "plan", "success"), job_row(2, "quick", None)],
            ],
        )
        with self.run_cli(fake) as (code, out, err, req):
            self.assertEqual(code, 0, err)
            self.assertEqual(fake.on_demand, "true")
            self.assertEqual(fake.invalidated, [])
            self.assertEqual(len(fake.comments), 1)
            comment = fake.comments[0]
            self.assertIn(f"Bootstrap Full window audit (`{HEAD}`):", comment)
            self.assertIn("`CI_ON_DEMAND` unset", comment)
            self.assertIn("`CI_ON_DEMAND=true` restored", comment)
            self.assertIn(RUN_URL, comment)
            self.assertIn("`plan` conclusion: `success`", comment)
            self.assertIn("none (no other open PR changed head or opened", comment)
            self.assertIn(ATTRIBUTION, comment)
            self.assertIn(f"full CI passed for {HEAD}", out)
            # Ordering: snapshot before delete, CI_ON_DEMAND stays unset through
            # pending and successful plan observations, then verified restore
            # precedes the post-window snapshot, audit comment, and full wait.
            idx = fake.events.index
            self.assertLess(idx("pr-list-1"), idx("variable-delete"))
            self.assertLess(idx("variable-delete"), idx("add-label"))
            self.assertLess(idx("add-label"), idx("jobs-1:None"))
            self.assertLess(idx("jobs-1:None"), idx("jobs-2:None"))
            self.assertLess(idx("jobs-2:None"), idx("variable-set"))
            verify_idx = fake.events.index(
                "variable-list:true", idx("variable-set") + 1
            )
            self.assertLess(idx("variable-set"), verify_idx)
            self.assertLess(verify_idx, idx("pr-list-2"))
            self.assertLess(idx("pr-list-2"), idx("post-comment"))
            self.assertLess(idx("post-comment"), idx("jobs-3:true"))
            # Request record persisted run_id and run_url.
            saved = json.loads(req.read_text())
            self.assertEqual(saved["run_id"], RUN_ID)
            self.assertEqual(saved["run_url"], RUN_URL)
            self.assertTrue(saved["bootstrap"])

    def test_no_wait_flag_exits_after_restore_and_audit(self) -> None:
        fake = FakeGitHub()
        with patch.object(ci, "wait") as waited:
            with self.run_cli(fake, "--no-wait") as (code, out, err, req):
                self.assertEqual(code, 0, err)
                waited.assert_not_called()
                self.assertEqual(fake.on_demand, "true")
                self.assertEqual(len(fake.comments), 1)
                self.assertIn(f"python3 tools/ci.py wait {req}", out)

    def test_explicit_wait_flag_matches_request_cli(self) -> None:
        fake = FakeGitHub()
        with self.run_cli(fake, "--wait") as (code, out, err, _):
            self.assertEqual(code, 0, err)
            self.assertIn(f"full CI passed for {HEAD}", out)

    def test_removes_existing_ci_full_label_before_readding(self) -> None:
        fake = FakeGitHub(pull=pull_with_repo(labels=[{"name": "ci:full"}]))
        with self.run_cli(fake, "--no-wait") as (code, _out, err, _):
            self.assertEqual(code, 0, err)
            self.assertIn("remove-label", fake.events)
            self.assertLess(
                fake.events.index("remove-label"), fake.events.index("add-label")
            )

    def test_prs_pushed_or_opened_during_window_trigger_invalidate(self) -> None:
        fake = FakeGitHub(
            open_snapshots=[
                [
                    {"number": PR, "headRefOid": HEAD},
                    {"number": 179, "headRefOid": OTHER_A},  # closed in window
                    {"number": 180, "headRefOid": OTHER_A},  # pushed in window
                    {"number": 181, "headRefOid": OTHER_B},  # unchanged
                ],
                [
                    {"number": PR, "headRefOid": HEAD},
                    {"number": 180, "headRefOid": OTHER_A_NEW},
                    {"number": 181, "headRefOid": OTHER_B},
                    {"number": 182, "headRefOid": OTHER_C},  # opened in window
                ],
            ]
        )
        with self.run_cli(fake, "--no-wait") as (code, _out, err, _):
            self.assertEqual(code, 0, err)
            self.assertEqual(fake.on_demand, "true")
            self.assertEqual(fake.invalidated, [180, 182])
            self.assertLess(
                fake.events.index("variable-set"), fake.events.index("invalidate:180")
            )
            comment = fake.comments[0]
            self.assertIn(f"PR #180: `{OTHER_A}` -> `{OTHER_A_NEW}`", comment)
            self.assertIn(f"PR #182: opened at `{OTHER_C}`", comment)
            self.assertNotIn("PR #179", comment)
            self.assertNotIn("PR #181", comment)
            self.assertNotIn(f"PR #{PR}:", comment)

    def test_plan_failure_or_skip_or_startup_failure_restores_on_demand(self) -> None:
        cases = [
            (
                "plan failure",
                [bootstrap_run("in_progress", None)],
                [[job_row(1, "plan", "failure")]],
                "plan job concluded failure",
                "`plan` conclusion: `failure`",
            ),
            (
                "plan skipped",
                [bootstrap_run("completed", "skipped")],
                [[job_row(1, "plan", "skipped")]],
                "plan job concluded skipped",
                "`plan` conclusion: `skipped`",
            ),
            (
                "workflow startup_failure without plan job",
                [bootstrap_run("completed", "startup_failure")],
                [[]],
                "concluded startup_failure before plan completed",
                "stopped before `plan` completed",
            ),
        ]
        for label, runs, jobs, err_text, comment_text in cases:
            with self.subTest(label):
                fake = FakeGitHub(
                    workflow_runs=[runs],
                    job_states=jobs,
                    open_snapshots=[
                        [
                            {"number": PR, "headRefOid": HEAD},
                            {"number": 180, "headRefOid": OTHER_A},
                        ],
                        [
                            {"number": PR, "headRefOid": HEAD},
                            {"number": 180, "headRefOid": OTHER_A_NEW},
                        ],
                    ],
                )
                with self.run_cli(fake) as (code, _out, err, _):
                    self.assertEqual(code, 1)
                    self.assertEqual(fake.on_demand, "true")
                    self.assertIn("variable-set", fake.events)
                    self.assertEqual(fake.invalidated, [180])
                    self.assertIn(err_text, err)
                    self.assertEqual(len(fake.comments), 1)
                    self.assertIn(RUN_URL, fake.comments[0])
                    self.assertIn(comment_text, fake.comments[0])
                    self.assertIn(ATTRIBUTION, fake.comments[0])
                    self.failure_logs.assert_called_once_with(REPO, RUN_ID, None)

    def test_exception_during_dispatch_restores_on_demand(self) -> None:
        def boom() -> None:
            raise subprocess.CalledProcessError(1, ["gh"], stderr="HTTP 422: bad label")

        fake = FakeGitHub(
            on_add_label=boom,
            open_snapshots=[
                [
                    {"number": PR, "headRefOid": HEAD},
                    {"number": 180, "headRefOid": OTHER_A},
                ],
                [
                    {"number": PR, "headRefOid": HEAD},
                    {"number": 180, "headRefOid": OTHER_A_NEW},
                ],
            ],
        )
        with self.run_cli(fake) as (code, _out, err, _):
            self.assertEqual(code, 1)
            self.assertEqual(fake.on_demand, "true")
            self.assertIn("variable-set", fake.events)
            self.assertEqual(fake.invalidated, [180])
            self.assertIn("HTTP 422: bad label", err)
            self.assertEqual(len(fake.comments), 1)
            self.assertIn("Bootstrap Full run: none", fake.comments[0])
            self.assertIn(ATTRIBUTION, fake.comments[0])

    def test_head_moved_before_label_restores_on_demand_and_comment_error_does_not_mask(
        self,
    ) -> None:
        moved = {**PULL, "head": {"sha": PREVIOUS, "ref": "t3/branch"}}
        fake = FakeGitHub(
            pulls_reads=[pull_with_repo(), moved],
            comment_error=subprocess.CalledProcessError(
                1, ["gh"], stderr="HTTP 500: comment failed"
            ),
        )
        with self.run_cli(fake) as (code, _out, err, _):
            self.assertEqual(code, 1)
            self.assertEqual(fake.on_demand, "true")
            self.assertIn("PR head changed", err)
            self.assertIn("Warning: could not post bootstrap audit comment", err)

    def test_keyboard_interrupt_and_sigterm_restore_on_demand(self) -> None:
        window_push = [
            [
                {"number": PR, "headRefOid": HEAD},
                {"number": 180, "headRefOid": OTHER_A},
            ],
            [
                {"number": PR, "headRefOid": HEAD},
                {"number": 180, "headRefOid": OTHER_A_NEW},
            ],
        ]
        # KeyboardInterrupt inside wait_for_plan restores, invalidates and audits.
        fake_int = FakeGitHub(
            open_snapshots=[list(s) for s in window_push],
            on_plan_jobs=lambda _n: (_ for _ in ()).throw(KeyboardInterrupt()),
        )
        with tempfile.TemporaryDirectory() as tmp:
            req = Path(tmp) / "bootstrap.json"
            with (
                patch.object(ci, "gh", side_effect=fake_int.gh),
                patch.object(ci, "api", side_effect=fake_int.api),
                patch.object(ci.time, "sleep"),
                patch("sys.argv", cli_args(req)),
                patch("sys.stdout", io.StringIO()),
                patch("sys.stderr", io.StringIO()),
                self.assertRaises(KeyboardInterrupt),
            ):
                ci.main()
            self.assertEqual(fake_int.on_demand, "true")
            self.assertIn("variable-set", fake_int.events)
            self.assertEqual(fake_int.invalidated, [180])
            self.assertEqual(len(fake_int.comments), 1)
            self.assertIn("KeyboardInterrupt", fake_int.comments[0])

        # SIGTERM during wait_for_plan restores, invalidates, audits, and exits 143.
        previous_handler = signal.getsignal(signal.SIGTERM)
        fake_term = FakeGitHub(
            open_snapshots=[list(s) for s in window_push],
            on_plan_jobs=lambda _n: os.kill(os.getpid(), signal.SIGTERM),
        )
        with self.run_cli(fake_term) as (code, _out, err, _):
            self.assertEqual(code, 128 + signal.SIGTERM)
            self.assertEqual(fake_term.on_demand, "true")
            self.assertIn("variable-set", fake_term.events)
            self.assertEqual(fake_term.invalidated, [180])
            self.assertEqual(len(fake_term.comments), 1)
            self.assertIn(f"signal {signal.SIGTERM}", fake_term.comments[0])
            self.assertIn(f"signal {signal.SIGTERM}", err)
        self.assertEqual(signal.getsignal(signal.SIGTERM), previous_handler)

        # SIGTERM arriving WHILE restore is in flight is deferred until verified
        # restore completes, then invalidation and audit run before exiting 143.
        fake_during_set = FakeGitHub(
            open_snapshots=[list(s) for s in window_push],
            on_set_hook=lambda _n: os.kill(os.getpid(), signal.SIGTERM),
        )
        with self.run_cli(fake_during_set) as (code, _out, err, _):
            self.assertEqual(code, 128 + signal.SIGTERM)
            self.assertEqual(fake_during_set.on_demand, "true")
            self.assertIn("variable-set", fake_during_set.events)
            self.assertEqual(fake_during_set.invalidated, [180])
            self.assertEqual(len(fake_during_set.comments), 1)
            self.assertIn(f"signal {signal.SIGTERM}", err)
        self.assertEqual(signal.getsignal(signal.SIGTERM), previous_handler)

    def test_plan_timeout_restores_on_demand_and_exits_2(self) -> None:
        for label, runs, jobs, expected in (
            ("run never appeared", [[]], [[]], "did not appear within"),
            (
                "plan stayed in_progress",
                [[bootstrap_run("in_progress", None)]],
                [[job_row(1, "plan", None)]],
                "plan job did not complete within",
            ),
        ):
            with self.subTest(label):
                fake = FakeGitHub(workflow_runs=runs, job_states=jobs)
                with patch.object(ci.time, "monotonic", side_effect=[0.0, 5.0, 10.0]):
                    with self.run_cli(fake, "--plan-timeout", "5") as (
                        code,
                        out,
                        _err,
                        _,
                    ):
                        self.assertEqual(code, 2)
                        self.assertEqual(fake.on_demand, "true")
                        self.assertIn("variable-set", fake.events)
                        self.assertIn(expected, out)
                        self.assertEqual(len(fake.comments), 1)

    def test_pre_mutation_refusals_make_no_writes(self) -> None:
        # 1. Missing preflight stamp.
        self.stamp.side_effect = ValueError("no preflight stamp")
        fake = FakeGitHub()
        with self.run_cli(fake) as (code, _out, err, _):
            self.assertEqual(code, 1)
            self.assertIn("no preflight stamp", err)
            self.assertNotIn("variable-delete", fake.events)
        self.stamp.side_effect = None

        # 2. Non-workflow PR.
        fake = FakeGitHub(files=NON_WORKFLOW_FILES)
        with self.run_cli(fake) as (code, _out, err, _):
            self.assertEqual(code, 1)
            self.assertIn("does not change .github/workflows/", err)
            self.assertNotIn("variable-delete", fake.events)

        # 3. Cross-fork PR and deleted fork PR.
        for head_repo in ({"full_name": "other/fork"}, None):
            with self.subTest(head_repo=head_repo):
                fake = FakeGitHub(
                    pull=pull_with_repo(head_repo, use_default_repo=False)
                )
                with self.run_cli(fake) as (code, _out, err, _):
                    self.assertEqual(code, 1)
                    self.assertIn("same repository", err)
                    self.assertNotIn("variable-delete", fake.events)

        # 4. CI_ON_DEMAND already unset or not 'true'.
        for initial in (None, "false"):
            with self.subTest(on_demand=initial):
                fake = FakeGitHub(on_demand=initial)
                with self.run_cli(fake) as (code, _out, err, _):
                    self.assertEqual(code, 1)
                    self.assertIn("not 'true'", err)
                    self.assertIn("gh variable set CI_ON_DEMAND --body true", err)
                    self.assertNotIn("variable-delete", fake.events)

        # 5. PR head moved between validation and snapshot.
        fake = FakeGitHub(open_snapshots=[[{"number": PR, "headRefOid": PREVIOUS}]])
        with self.run_cli(fake) as (code, _out, err, _):
            self.assertEqual(code, 1)
            self.assertIn("head changed before unsetting CI_ON_DEMAND", err)
            self.assertNotIn("variable-delete", fake.events)

    def test_invalid_attribution_refused_before_any_github_call(self) -> None:
        bad_cases = [
            ("no-leading-slash", MODEL, EFFORT),
            ("/", MODEL, EFFORT),
            ("/root/bad agent", MODEL, EFFORT),
            (AGENT, "model with space", EFFORT),
            (AGENT, MODEL, "effort with space"),
        ]
        for agent, model, effort in bad_cases:
            with self.subTest(agent=agent, model=model, effort=effort):
                with self.assertRaises(ValueError):
                    ci.bootstrap_actor(agent, model, effort)

    def test_delete_failure_only_restores_if_variable_was_unset(self) -> None:
        # Permission error where variable remained 'true': do not call variable set.
        def forbidden() -> None:
            raise subprocess.CalledProcessError(1, ["gh"], stderr="HTTP 403 Forbidden")

        fake_403 = FakeGitHub(on_delete=forbidden)
        with self.run_cli(fake_403) as (code, _out, err, _):
            self.assertEqual(code, 1)
            self.assertIn("HTTP 403 Forbidden", err)
            self.assertNotIn("variable-set", fake_403.events)
            self.assertEqual(fake_403.on_demand, "true")

        # Dropped connection AFTER GitHub deleted the variable: restore
        # immediately, invalidate any PR pushed during the window, post the
        # audit comment, and still exit 1 with the original delete error.
        window_push = [
            [
                {"number": PR, "headRefOid": HEAD},
                {"number": 180, "headRefOid": OTHER_A},
            ],
            [
                {"number": PR, "headRefOid": HEAD},
                {"number": 180, "headRefOid": OTHER_A_NEW},
            ],
        ]
        fake_drop = FakeGitHub(open_snapshots=[list(s) for s in window_push])

        def drop_after_delete() -> None:
            fake_drop.on_demand = None
            raise subprocess.CalledProcessError(1, ["gh"], stderr="unexpected EOF")

        fake_drop.on_delete = drop_after_delete
        with self.run_cli(fake_drop) as (code, _out, err, _):
            self.assertEqual(code, 1)
            self.assertIn("unexpected EOF", err)
            self.assertIn("variable-set", fake_drop.events)
            self.assertEqual(fake_drop.on_demand, "true")
            self.assertEqual(fake_drop.invalidated, [180])
            self.assertEqual(len(fake_drop.comments), 1)
            self.assertIn("unexpected EOF", fake_drop.comments[0])
            self.assertIn("PR #180:", fake_drop.comments[0])

        # Outage where BOTH delete AND the recovery variable read fail:
        # attempt idempotent restore anyway; when restore succeeds, run
        # post-window invalidation and audit before returning the delete error.

    def test_delete_outage_attempts_restore_and_runs_post_window_or_warns(
        self,
    ) -> None:
        window_push = [
            [
                {"number": PR, "headRefOid": HEAD},
                {"number": 180, "headRefOid": OTHER_A},
            ],
            [
                {"number": PR, "headRefOid": HEAD},
                {"number": 180, "headRefOid": OTHER_A_NEW},
            ],
        ]
        fake_outage_ok = FakeGitHub(open_snapshots=[list(s) for s in window_push])

        def drop_and_fail_read() -> None:
            fake_outage_ok.on_demand = None
            raise subprocess.CalledProcessError(1, ["gh"], stderr="unexpected EOF")

        def fail_second_read(count: int) -> None:
            if count == 2:
                raise subprocess.CalledProcessError(1, ["gh"], stderr="HTTP 502")

        fake_outage_ok.on_delete = drop_and_fail_read
        fake_outage_ok.on_variable_list = fail_second_read
        with self.run_cli(fake_outage_ok) as (code, _out, err, _):
            self.assertEqual(code, 1)
            self.assertIn("unexpected EOF", err)
            self.assertIn("variable-set", fake_outage_ok.events)
            self.assertEqual(fake_outage_ok.on_demand, "true")
            self.assertEqual(fake_outage_ok.invalidated, [180])
            self.assertEqual(len(fake_outage_ok.comments), 1)
            self.assertIn("PR #180:", fake_outage_ok.comments[0])

        fake_outage_fail = FakeGitHub(
            on_set=[subprocess.CalledProcessError(1, ["gh"], stderr="HTTP 503")]
            * ci.READ_ATTEMPTS
        )

        def drop_and_outage() -> None:
            fake_outage_fail.on_demand = None
            raise subprocess.CalledProcessError(1, ["gh"], stderr="unexpected EOF")

        def fail_after_first_read(count: int) -> None:
            if count >= 2:
                raise subprocess.CalledProcessError(1, ["gh"], stderr="HTTP 503")

        fake_outage_fail.on_delete = drop_and_outage
        fake_outage_fail.on_variable_list = fail_after_first_read
        with self.run_cli(fake_outage_fail) as (code, _out, err, _):
            self.assertEqual(code, 1)
            self.assertIn("variable-set", fake_outage_fail.events)
            self.assertIn("CI_ON_DEMAND IS UNSET", err)
            self.assertIn("gh variable set CI_ON_DEMAND --body true", err)

    def test_restore_retries_transient_error_and_warns_loudly_on_failure(self) -> None:
        # Transient 502 on first variable set succeeds on retry.
        fake_retry = FakeGitHub(on_set=[gateway_error("variable", "set"), None])
        with self.run_cli(fake_retry, "--no-wait") as (code, _out, err, _):
            self.assertEqual(code, 0, err)
            self.assertEqual(fake_retry.on_demand, "true")
            self.assertEqual(fake_retry.events.count("variable-set"), 2)

        # Signal-killed restore subprocess (negative return code) is retried.
        fake_sig = FakeGitHub(
            on_set=[subprocess.CalledProcessError(-signal.SIGTERM, ["gh"]), None]
        )
        with self.run_cli(fake_sig, "--no-wait") as (code, _out, err, _):
            self.assertEqual(code, 0, err)
            self.assertEqual(fake_sig.on_demand, "true")
            self.assertEqual(fake_sig.events.count("variable-set"), 2)

        # Permanent error on variable set prints emergency banner and exits 1.
        perm = subprocess.CalledProcessError(1, ["gh"], stderr="HTTP 403 Forbidden")
        fake_perm = FakeGitHub(on_set=[perm])
        with self.run_cli(fake_perm, "--no-wait") as (code, _out, err, _):
            self.assertEqual(code, 1)
            self.assertIn("CI_ON_DEMAND IS UNSET", err)
            self.assertIn("gh variable set CI_ON_DEMAND --body true", err)

        # Verification read-back mismatch prints emergency banner and exits 1.
        fake_mismatch = FakeGitHub(verify_override="false")
        with self.run_cli(fake_mismatch, "--no-wait") as (code, _out, err, _):
            self.assertEqual(code, 1)
            self.assertIn("CI_ON_DEMAND IS UNSET", err)
            self.assertIn("verification failed", err)

    def test_partial_invalidation_failure_and_list_failure_and_comment_failure(
        self,
    ) -> None:
        # One PR invalidation fails while the next PR still succeeds; audit is
        # posted and the command fails (exit 1) with the retry and wait commands.
        fake = FakeGitHub(
            open_snapshots=[
                [
                    {"number": PR, "headRefOid": HEAD},
                    {"number": 180, "headRefOid": OTHER_A},
                    {"number": 182, "headRefOid": OTHER_B},
                ],
                [
                    {"number": PR, "headRefOid": HEAD},
                    {"number": 180, "headRefOid": OTHER_A_NEW},
                    {"number": 182, "headRefOid": OTHER_C},
                ],
            ],
            invalidate_errors={
                180: subprocess.CalledProcessError(1, ["gh"], stderr="HTTP 500")
            },
        )
        with self.run_cli(fake, "--no-wait") as (code, _out, err, req):
            self.assertEqual(code, 1)
            self.assertEqual(fake.on_demand, "true")
            self.assertEqual(fake.invalidated, [182])
            self.assertIn("dispatching ci-invalidate.yml for PR #180 failed", err)
            self.assertIn("invalidating window PR(s) #180 failed", err)
            self.assertIn(
                f"  gh workflow run {ci.INVALIDATE} --repo {REPO} "
                f"--ref {ci.PROTECTED_REF} -f pr=180\n",
                err,
            )
            self.assertIn(f"\n  python3 tools/ci.py wait {req}\n", err)
            self.assertIn("dispatch failed: HTTP 500", fake.comments[0])
            self.assertIn("PR #182:", fake.comments[0])

        # Post-window open PR listing failure posts the audit and fails (exit 1)
        # with manual recovery instructions.
        fake_list = FakeGitHub(
            list_after_error=subprocess.CalledProcessError(
                1, ["gh"], stderr="HTTP 500: list down"
            )
        )
        with self.run_cli(fake_list, "--no-wait") as (code, _out, err, req):
            self.assertEqual(code, 1)
            self.assertEqual(fake_list.on_demand, "true")
            self.assertIn("Warning: could not list open PRs", err)
            self.assertIn("post-window open PR listing failed", err)
            self.assertIn(
                f"  gh workflow run {ci.INVALIDATE} --repo {REPO} "
                f"--ref {ci.PROTECTED_REF} -f pr=N\n",
                err,
            )
            self.assertIn(f"\n  python3 tools/ci.py wait {req}\n", err)
            self.assertIn("could not list open PRs", fake_list.comments[0])

        # Audit comment failure on happy path prints the unsent comment and exits 1.
        fake_comment = FakeGitHub(
            comment_error=subprocess.CalledProcessError(
                1, ["gh"], stderr="HTTP 500: comments down"
            )
        )
        with self.run_cli(fake_comment, "--no-wait") as (code, _out, err, req):
            self.assertEqual(code, 1)
            self.assertEqual(fake_comment.on_demand, "true")
            self.assertIn("Bootstrap audit comment (not posted due to error):", err)
            self.assertIn(ATTRIBUTION, err)
            self.assertIn(f"python3 tools/ci.py wait {req}", err)

    def test_full_run_failure_during_wait_exits_1_after_restore(self) -> None:
        # In-progress run with a failed child job fails fast and prints logs.
        fake = FakeGitHub(
            run_states=[bootstrap_run("in_progress", None)],
            job_states=[
                [job_row(1, "plan", "success")],
                [job_row(1, "plan", "success"), job_row(2, "native", "failure")],
            ],
        )
        with self.run_cli(fake) as (code, _out, err, _):
            self.assertEqual(code, 1)
            self.assertEqual(fake.on_demand, "true")
            self.assertEqual(len(fake.comments), 1)
            self.assertIn("Failed child jobs: native", err)
            self.failure_logs.assert_called_once_with(REPO, RUN_ID, None)

        # Completed failed run reports conclusion and prints logs.
        fake_done = FakeGitHub(run_states=[bootstrap_run("completed", "failure")])
        with self.run_cli(fake_done) as (code, _out, err, _):
            self.assertEqual(code, 1)
            self.assertEqual(fake_done.on_demand, "true")
            self.assertIn(f"Requested CI concluded failure: {RUN_URL}", err)
            self.failure_logs.assert_called_once_with(REPO, RUN_ID, None)

    def test_signal_witness_sigterm_during_restore_keeps_gh_alive(self) -> None:
        """Under tools/signal-witness.py, process-group SIGTERM during
        `gh variable set` must not kill the restore subprocess or skip
        post-window invalidation and audit."""
        if sys.platform != "linux":
            self.skipTest("signal-witness.py is Linux-only")
        tools_dir = Path(__file__).resolve().parent
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            state_path = root / "state.json"
            state_path.write_text(
                json.dumps(
                    {
                        "on_demand": "true",
                        "pr_list_calls": 0,
                        "invalidated": [],
                        "comments": [],
                    }
                )
            )
            fake_gh = root / "gh"
            fake_gh.write_text(
                f"#!{sys.executable}\n"
                + FAKE_GH_WITNESS_SCRIPT.format(
                    state_path=json.dumps(str(state_path)),
                    repo=json.dumps(REPO),
                    pr=PR,
                    head=json.dumps(HEAD),
                    run_id=RUN_ID,
                    run_url=json.dumps(RUN_URL),
                    other_a=json.dumps(OTHER_A),
                    other_a_new=json.dumps(OTHER_A_NEW),
                )
            )
            fake_gh.chmod(fake_gh.stat().st_mode | stat.S_IXUSR)
            req = root / "bootstrap.json"
            harness = (
                "import sys; sys.path.insert(0, "
                + repr(str(tools_dir))
                + "); import ci; "
                "ci.require_stamp = lambda *_a, **_k: None; "
                "ci.checkout_head = lambda *_a, **_k: None; "
                "raise SystemExit(ci.main())"
            )
            env = {**os.environ, "PATH": f"{root}:{os.environ.get('PATH', '')}"}
            proc = subprocess.run(
                [
                    sys.executable,
                    str(tools_dir / "signal-witness.py"),
                    "--",
                    sys.executable,
                    "-c",
                    harness,
                    *cli_args(req, "--no-wait")[1:],
                ],
                env=env,
                capture_output=True,
                text=True,
                timeout=30,
            )
            state = json.loads(state_path.read_text())
            self.assertEqual(proc.returncode, 128 + signal.SIGTERM, proc.stderr)
            self.assertEqual(state["on_demand"], "true")
            self.assertEqual(state["invalidated"], [180])
            self.assertEqual(len(state["comments"]), 1)
            self.assertIn("PR #180:", state["comments"][0])
            self.assertIn(ATTRIBUTION, state["comments"][0])


FAKE_GH_WITNESS_SCRIPT = """
import json, os, signal, sys, time
from pathlib import Path

STATE = Path({state_path})
args = sys.argv[1:]
state = json.loads(STATE.read_text())

def save() -> None:
    STATE.write_text(json.dumps(state))

def witness_pid() -> int:
    # Ancestor chain: gh -> python(ci.py) -> python(signal-witness.py)
    pid = os.getppid()
    for _ in range(4):
        stat_text = Path(f"/proc/{{pid}}/stat").read_text()
        ppid = int(stat_text.rsplit(") ", 1)[1].split()[1])
        cmdline = Path(f"/proc/{{ppid}}/cmdline").read_bytes()
        if b"signal-witness.py" in cmdline:
            return ppid
        pid = ppid
    return os.getppid()

if args[:2] == ["variable", "list"]:
    rows = [{{"name": "CI_ON_DEMAND", "value": state["on_demand"]}}] if state["on_demand"] is not None else []
    print(json.dumps(rows))
elif args[:2] == ["variable", "delete"]:
    state["on_demand"] = None
    save()
elif args[:2] == ["variable", "set"]:
    os.kill(witness_pid(), signal.SIGTERM)
    time.sleep(0.25)
    state["on_demand"] = "true"
    save()
elif args[:2] == ["pr", "list"]:
    state["pr_list_calls"] += 1
    save()
    sha = {other_a} if state["pr_list_calls"] == 1 else {other_a_new}
    print(json.dumps([{{"number": {pr}, "headRefOid": {head}}}, {{"number": 180, "headRefOid": sha}}]))
elif args[:2] == ["pr", "edit"]:
    pass
elif args[:3] == ["workflow", "run", "ci-invalidate.yml"]:
    pr_arg = next(a for a in args if a.startswith("pr="))
    state["invalidated"].append(int(pr_arg.split("=", 1)[1]))
    save()
elif args[0] == "api":
    if "--method" in args and "POST" in args:
        body = next(a for a in args if a.startswith("body=")).removeprefix("body=")
        state["comments"].append(body)
        save()
        print(json.dumps({{"html_url": "https://github.com/example/fork/pull/170#issuecomment-1"}}))
    elif args[-1].endswith("/pulls/{pr}"):
        print(json.dumps({{
            "state": "open",
            "head": {{"sha": {head}, "ref": "t3/branch", "repo": {{"full_name": {repo}}}}},
            "base": {{"sha": "b" * 40, "ref": "rust-migration"}},
            "labels": [],
            "mergeable": True,
            "merge_commit_sha": "d" * 40,
            "body": "Agent: /impl | Model: m | Reasoning effort: high",
            "created_at": "2026-11-11T00:00:00Z",
        }}))
    elif "/files?" in args[-1]:
        print(json.dumps([[{{"filename": ".github/workflows/ci-linux.yml"}}]]))
    elif "/workflows/ci-request.yml/runs" in args[-1]:
        print(json.dumps({{"workflow_runs": [{{
            "id": {run_id},
            "display_title": "CI full PR {pr} bootstrap-{run_id}",
            "event": "pull_request",
            "head_branch": "t3/branch",
            "head_sha": {head},
            "status": "in_progress",
            "conclusion": None,
            "created_at": "2099-01-01T00:00:00Z",
            "html_url": {run_url},
        }}]}}))
    elif "/jobs?" in args[-1]:
        print(json.dumps([{{"jobs": [{{
            "id": 1,
            "run_id": {run_id},
            "name": "plan",
            "status": "completed",
            "conclusion": "success",
            "html_url": "https://github.com/example/fork/actions/runs/555/job/1",
        }}]}}]))
"""


if __name__ == "__main__":
    unittest.main()
