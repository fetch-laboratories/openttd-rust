#!/usr/bin/env python3
"""Exercise merge-queue, cache pruning, and apt-install workflow scripts."""

import hashlib
import itertools
import json
import os
import re
import shutil
import socket
import subprocess
import tempfile
import unittest
from collections.abc import Iterable, Mapping
from pathlib import Path
from typing import Any, cast
from unittest import mock

import apt_archives
import ci
import yaml
from ci_test_support import (
    BASE,
    CODE,
    EARLIER_HEAD,
    GROUP,
    HEAD,
    INVENTORY,
    MERGE,
    PARENT,
    PREVIOUS,
    PULL,
    QUEUE,
    QUEUE_REF,
    ROOT,
    RUN,
    TREE,
    evaluate,
    execute_invalidator,
    execute_publisher,
    execute_script,
    good_needs,
    inventory_cases,
    job,
    node,
    pending,
    script_for,
    split_world,
    tree,
    validation,
    workflow,
)

EARLIER = "c" * 40  # An earlier group commit of the same PR head.


EARLIER_RUN = RUN.replace("123", "100")


def earlier_run(**fields: object) -> dict[str, object]:
    """The workflow run that tested EARLIER, before the queue rebuilt the group."""
    branch = f"gh-readonly-queue/rust-migration/pr-170-{PREVIOUS}"
    return {
        "id": 100,
        "path": ".github/workflows/ci-request.yml",
        "event": "merge_group",
        "head_branch": branch,
        "head_sha": EARLIER,
        "status": "completed",
        "conclusion": "success",
        **fields,
    }


def plan_queue(
    *,
    listed: Iterable[object] | None = None,
    commits: Mapping[str, object] | None = None,
    statuses: Mapping[str, Iterable[object]] | None = None,
    trees: object = None,
    **options: object,
) -> dict[str, Any]:
    """Plan a merge group for PR 170 whose earlier group EARLIER passed in run 100.

    EARLIER's tree BASE differs from the group's tree TREE only in Markdown.
    """
    runs = json.dumps(list(listed) if listed is not None else [earlier_run()])
    options.setdefault(
        "runs",
        f"""async args => {{
      if (args.workflow_id !== 'ci-request.yml' || args.event !== 'merge_group') throw new Error('runs');
      return {{data: {{workflow_runs: {runs}}}}};
    }}""",
    )
    earlier = {
        "parents": [{"sha": BASE}, {"sha": HEAD}],
        "commit": {"tree": {"sha": BASE}},
    }
    return execute_script(
        "ci-request.yml",
        "plan",
        options.pop("pull", PULL),
        env={"PR": "", "HEAD": "", "PROFILE": str(options.pop("profile", "full"))},
        trees=trees if trees is not None else {TREE: tree(CODE), BASE: INVENTORY},
        **split_world(
            {
                "commits": {MERGE: GROUP, EARLIER: earlier, **(commits or {})},
                "statuses": statuses
                if statuses is not None
                else {
                    EARLIER: validation(
                        run=EARLIER_RUN, marker_run=EARLIER_RUN, tree=BASE
                    )
                },
                **QUEUE,
                **options,
            }
        ),
    )


ORIGIN = "e" * 40  # The group commit an origin run built, before EARLIER.


def chain(
    *, second: str = HEAD, built: str = PREVIOUS, **fields: object
) -> dict[str, Any]:
    """plan_queue options where EARLIER carried a result built by run 50 on ORIGIN.

    `fields` change run 50, `second` ORIGIN's PR head and `built` its tree; the
    carried marker names tree PREVIOUS.
    """
    origin = RUN.replace("123", str(fields.get("id", 50)))
    branch = f"gh-readonly-queue/rust-migration/pr-170-{BASE}"
    run = earlier_run(id=50, head_sha=ORIGIN, head_branch=branch) | fields
    return {
        "statuses": {EARLIER: validation(run=origin, marker_run=origin, tree=PREVIOUS)},
        "commits": {
            ORIGIN: {
                "parents": [{"sha": BASE}, {"sha": second}],
                "commit": {"tree": {"sha": built}},
            }
        },
        "progress": {run["id"]: [run]},
        "trees": {TREE: tree(CODE), BASE: INVENTORY, PREVIOUS: INVENTORY},
    }


class MergeQueueTests(unittest.TestCase):
    def test_merge_group_plan_tests_the_group_commit_against_its_first_parent(
        self,
    ) -> None:
        # Mergeability is the PR's own merge, which the queue does not test.
        result = plan_queue(listed=[], pull=dict(PULL, mergeable=None))
        self.assertEqual(
            result["outputs"],
            {
                "head": HEAD,
                # The first parent is the base plus any PRs queued ahead, so a
                # second queued PR's gates count only its own changes.
                "base": PARENT,
                "merge": MERGE,
                "tree": TREE,
                "profile": "full",
                "pr": "170",
                "checker": "false",
                "carried": "",
                "carried-tree": "",
            },
        )
        observed = [(s["sha"], s["state"], s["target_url"]) for s in result["statuses"]]
        self.assertEqual(observed, [(MERGE, "pending", RUN)])
        group = QUEUE["payload"]["merge_group"]
        other_head = dict(GROUP, parents=[{"sha": PARENT}, {"sha": "e" * 40}])
        for label, change in (
            ("other base", {"head_ref": QUEUE_REF.replace("rust-migration", "master")}),
            ("no number", {"head_ref": QUEUE_REF.replace("pr-170", "pr-")}),
            ("zero", {"head_ref": QUEUE_REF.replace("pr-170", "pr-0")}),
            ("suffix", {"head_ref": QUEUE_REF + "x"}),
            ("missing ref", {"head_ref": None}),
            ("bad group commit", {"head_sha": "commit"}),
        ):
            with self.subTest(label):
                payload = {"merge_group": dict(group, **change)}
                failed = plan_queue(payload=payload)
                self.assertIn("Invalid validation request", failed["error"])
                self.assertEqual(failed["statuses"], [])
        for label, options in (
            ("other head", {"commits": {MERGE: other_head}}),
            (
                "one parent",
                {"commits": {MERGE: dict(GROUP, parents=[{"sha": PARENT}])}},
            ),
            ("closed", {"pull": dict(PULL, state="closed")}),
            ("other base", {"pull": dict(PULL, base={"ref": "master", "sha": BASE})}),
            ("native profile", {"profile": "native"}),
        ):
            with self.subTest(label):
                failed = plan_queue(**cast(dict[str, Any], options))
                self.assertTrue(failed["error"])
                self.assertEqual(failed["statuses"], [])

    def test_rebuilt_group_carries_an_earlier_run_of_the_same_head_and_tree(
        self,
    ) -> None:
        running = earlier_run(status="in_progress", conclusion=None)
        trusted = validation(run=EARLIER_RUN, marker_run=EARLIER_RUN, tree=BASE)
        bad_runs = (None, "", "run", RUN + "/extra", RUN.replace("fork", "other"))
        checker = (
            """async () => ({data: {merge_base_commit: {sha: '%s'},
          files: [{filename: 'tools/lint-ratchet.py'}]}})"""
            % PARENT
        )
        chained = RUN.replace("123", "50")
        carried = (EARLIER_RUN, BASE)
        cases: list[tuple[str, dict[str, Any], tuple[str, str], list[int]]] = [
            ("passed", {}, carried, []),
            (
                "still testing",
                {"listed": [running], "progress": {100: [running, earlier_run()]}},
                carried,
                [30000, 30000],
            ),
            # An earlier group that itself carried a result passes it on.
            (
                "carried earlier",
                chain(),
                (chained, PREVIOUS),
                [],
            ),
        ]
        normal: list[tuple[str, dict[str, Any], list[int]]] = [
            # The result must name the run that built it, never this or a later run.
            *(
                (f"result of run {origin}", chain(id=origin), [])
                for origin in (100 + 1, 123, 200)
            ),
            ("origin unknown", dict(chain(), progress={}), []),
            ("origin failed", chain(conclusion="failure"), []),
            ("origin running", chain(status="in_progress", conclusion=None), []),
            ("origin of another event", chain(event="workflow_dispatch"), []),
            (
                "origin of another workflow",
                chain(path=".github/workflows/other.yml"),
                [],
            ),
            (
                "origin of another PR",
                chain(head_branch=f"gh-readonly-queue/rust-migration/pr-17-{BASE}"),
                [],
            ),
            ("origin of another head", chain(second="e" * 40), []),
            ("origin built another tree", chain(built=BASE), []),
            # A direct result's marker must name the candidate group's own tree.
            (
                "marker names another tree",
                {
                    "statuses": {
                        EARLIER: validation(
                            run=EARLIER_RUN, marker_run=EARLIER_RUN, tree=PREVIOUS
                        )
                    },
                    "trees": {TREE: tree(CODE), BASE: INVENTORY, PREVIOUS: INVENTORY},
                },
                [],
            ),
            ("no earlier run", {"listed": []}, []),
            ("later run", {"listed": [earlier_run(id=200)]}, []),
            ("this run", {"listed": [earlier_run(id=123)]}, []),
            ("other event", {"listed": [earlier_run(event="pull_request")]}, []),
            ("failed", {"listed": [earlier_run(conclusion="failure")]}, []),
            ("cancelled", {"listed": [earlier_run(conclusion="cancelled")]}, []),
            ("bad commit", {"listed": [earlier_run(head_sha="commit")]}, []),
            (
                "still testing at the deadline",
                {
                    "listed": [running],
                    "progress": {100: [running] * 5},
                    "tick": 20 * 60000,
                },
                [30000, 30000],
            ),
            (
                "failed after the wait",
                {
                    "listed": [running],
                    "progress": {100: [earlier_run(conclusion="failure")]},
                },
                [30000],
            ),
            (
                "other head",
                {
                    "commits": {
                        EARLIER: dict(GROUP, parents=[{"sha": BASE}, {"sha": "e" * 40}])
                    }
                },
                [],
            ),
            (
                "other tree",
                {"trees": {TREE: tree(CODE), BASE: tree(dict(CODE, sha=MERGE))}},
                [],
            ),
            (
                "incomplete tree",
                {"trees": {TREE: tree(CODE), BASE: tree(CODE, truncated=True)}},
                [],
            ),
            (
                # Every earlier comparison holds: only the trees' files differ.
                "carried marker tree differs",
                {
                    **chain(),
                    "trees": {
                        TREE: tree(CODE),
                        BASE: INVENTORY,
                        PREVIOUS: tree(dict(CODE, sha=MERGE)),
                    },
                },
                [],
            ),
            ("no statuses", {"statuses": {EARLIER: []}}, []),
            (
                "listing fails",
                {"runs": "async () => { throw new Error('Not Found'); }"},
                [],
            ),
            ("status lookup fails", {"statuses": {}}, []),
            # A checker-only group runs Quick alone, which costs less than a wait.
            ("checker-only group", {"compare": checker}, []),
        ]
        for branch in ("pr-17", "pr-1700", "pr-170x", "master/pr-170"):
            name = f"gh-readonly-queue/rust-migration/{branch}-{PREVIOUS}"
            if branch.startswith("master"):
                name = f"gh-readonly-queue/{branch}-{PREVIOUS}"
            normal.append(
                (f"branch {branch}", {"listed": [earlier_run(head_branch=name)]}, [])
            )
        for state, marker in (
            ("pending", "success"),
            ("failure", "success"),
            ("success", "failure"),
        ):
            forged = validation(state, marker, EARLIER_RUN, EARLIER_RUN, BASE)
            normal.append(
                (f"result {state} {marker}", {"statuses": {EARLIER: forged}}, [])
            )
        for index in (0, 1):
            for creator in (None, {}, {"login": "writer", "type": "User"}):
                forged = [dict(status) for status in trusted]
                forged[index]["creator"] = creator
                normal.append(
                    (
                        f"untrusted {index} {creator}",
                        {"statuses": {EARLIER: forged}},
                        [],
                    )
                )
        for label, statuses in (
            (
                "marker of another run",
                validation(run=EARLIER_RUN, marker_run=RUN, tree=BASE),
            ),
            (
                "marker not a tree",
                validation(run=EARLIER_RUN, marker_run=EARLIER_RUN, tree="tree"),
            ),
            ("marker missing", trusted[:1]),
            *(
                (f"run {run}", validation(run=run, marker_run=run, tree=BASE))
                for run in bad_runs
            ),
        ):
            normal.append((label, {"statuses": {EARLIER: statuses}}, []))
        cases += [
            (label, options, ("", ""), delays) for label, options, delays in normal
        ]
        for label, options, (url, validated), delays in cases:
            with self.subTest(label):
                result = plan_queue(**options)
                outputs = result["outputs"]
                self.assertEqual(
                    (outputs["carried"], outputs["carried-tree"]), (url, validated)
                )
                self.assertEqual(result["delays"], delays)
                # The group is marked pending either way; only the publisher decides.
                self.assertEqual([s["state"] for s in result["statuses"]], ["pending"])
        # A requested Full of a PR head never carries a merge group's result.
        requested = execute_script(
            "ci-request.yml",
            "plan",
            PULL,
            env={"PR": "170", "HEAD": HEAD, "PROFILE": "full"},
            world={
                "commits": {MERGE: GROUP},
                "runs": f"async () => ({{data: {{workflow_runs: {json.dumps([earlier_run()])}}}}})",
            },
        )
        self.assertEqual(requested["outputs"]["carried"], "")

    def test_group_carry_uses_the_shared_inventory_rule(self) -> None:
        for after, expected in inventory_cases():
            for incomplete_side in (False, True):
                left, right = (
                    (after, INVENTORY) if incomplete_side else (INVENTORY, after)
                )
                with self.subTest(after=after, incomplete_side=incomplete_side):
                    result = plan_queue(trees={BASE: left, TREE: right})
                    carried = EARLIER_RUN if expected == "false" else ""
                    self.assertEqual(result["outputs"]["carried"], carried)

    def test_carried_group_skips_every_validation_job(self) -> None:
        for carried in ("", EARLIER_RUN):
            outputs = {"profile": "full", "checker": "false", "carried": carried}
            needs = {"plan": {"result": "success", "outputs": outputs}}
            for name in ("quick", "native", "platform"):
                with self.subTest(job=name, carried=carried):
                    condition = job("ci-request.yml", name)["if"]
                    self.assertEqual(evaluate(condition, needs=needs), not carried)

    def test_group_publisher_writes_the_group_commit(self) -> None:
        def observe(result: dict[str, Any]) -> list[tuple[object, ...]]:
            return [
                (s["sha"], s["state"], s["context"], s["target_url"], s["description"])
                for s in result["statuses"]
            ]

        passed = execute_publisher(
            dict(good_needs(), plan=dict(good_needs()["plan"])), PULL, queue=True
        )
        description = "All required validation passed for this PR head"
        self.assertEqual(
            observe(passed),
            [
                (MERGE, "success", ci.CONTEXT, RUN, description),
                (MERGE, "success", "Validated tree", RUN, TREE),
            ],
        )
        failed = good_needs()
        failed["native"]["result"] = "failure"
        self.assertEqual(
            observe(execute_publisher(failed, PULL, queue=True))[0][:4],
            (MERGE, "failure", ci.CONTEXT, RUN),
        )
        carried = good_needs()
        carried["plan"]["outputs"].update(
            {"carried": EARLIER_RUN, "carried-tree": BASE}
        )
        for name in ("quick", "native", "platform"):
            carried[name] = {"result": "skipped", "outputs": {}}
        result = execute_publisher(carried, PULL, queue=True)
        self.assertFalse(result["failures"])
        description = "Carried from run 100: non-Markdown tree unchanged"
        self.assertEqual(
            observe(result),
            [
                (MERGE, "success", ci.CONTEXT, EARLIER_RUN, description),
                (MERGE, "success", "Validated tree", EARLIER_RUN, BASE),
            ],
        )
        moved = execute_publisher(
            carried, dict(PULL, head={"sha": "e" * 40}), queue=True
        )
        self.assertEqual(observe(moved)[0][:4], (MERGE, "failure", ci.CONTEXT, RUN))
        # A failed plan marked nothing pending; the group still fails at once.
        unplanned = {"plan": {"result": "failure", "outputs": {}}}
        for name in ("quick", "native", "platform"):
            unplanned[name] = {"result": "skipped", "outputs": {}}
        result = execute_publisher(unplanned, PULL, queue=True, latest=None)
        self.assertEqual(
            observe(result),
            [(MERGE, "failure", ci.CONTEXT, RUN, "Merge group plan failed")],
        )
        self.assertTrue(result["failures"])
        superseded = execute_publisher(good_needs(), PULL, superseded=True, queue=True)
        self.assertEqual(superseded["statuses"], [])
        for creator in (None, {}, {"login": "writer", "type": "User"}):
            with self.subTest(creator=creator):
                forged = execute_publisher(
                    good_needs(), PULL, queue=True, latest=pending(creator=creator)
                )
                self.assertEqual(forged["statuses"], [])
                self.assertTrue(forged["failures"])
        # Outside the queue an unmarked head is still a superseded request.
        self.assertEqual(
            execute_publisher(good_needs(), PULL, latest=None)["statuses"], []
        )

    def test_group_runs_and_status_locks_are_per_run(self) -> None:
        definition = workflow("ci-request.yml")
        github = {"event_name": "merge_group", "run_id": 42, "event": QUEUE["payload"]}
        expressions = [
            definition["concurrency"]["group"],
            job("ci-request.yml", "plan")["concurrency"]["group"],
            job("ci-request.yml", "publish")["concurrency"]["group"],
        ]
        groups = [
            evaluate(group, interpolate=True, inputs={}, github=github)
            for group in expressions
        ]
        self.assertEqual(
            groups,
            [
                "requested-ci-queue-42-full",
                "validation-status-queue-42",
                "validation-status-queue-42",
            ],
        )

    def test_run_names_keep_request_titles_and_name_the_queue(self) -> None:
        name = workflow("ci-request.yml")["run-name"]
        for inputs, github, expected in (
            (
                {"profile": "rust", "pr": "170", "request": "unique"},
                {"event_name": "workflow_dispatch", "run_id": 7, "event": {}},
                "CI rust PR 170 unique",
            ),
            (
                # The head ends the request identifier, not the name (#922).
                {"profile": "rust", "pr": "170", "request": "unique", "head": HEAD},
                {"event_name": "workflow_dispatch", "run_id": 7, "event": {}},
                "CI rust PR 170 unique",
            ),
            (
                {},
                {
                    "event_name": "pull_request",
                    "run_id": 7,
                    "event": {"pull_request": {"number": 170}},
                },
                "CI full PR 170 bootstrap-7",
            ),
            (
                {},
                {"event_name": "merge_group", "run_id": 7, "event": QUEUE["payload"]},
                f"CI full queue {QUEUE_REF}",
            ),
        ):
            with self.subTest(github["event_name"]):
                self.assertEqual(
                    evaluate(name, interpolate=True, inputs=inputs, github=github),
                    expected,
                )

    def test_quick_reports_skipped_in_the_queue(self) -> None:
        # A required check must report on the group commit, and skipped counts as
        # passed; Full's own Quick runs these checks on the group.
        triggers = cast(dict[Any, Any], workflow("ci-quick.yml"))[True]
        self.assertIn("merge_group", triggers)
        self.assertIn("ready_for_review", triggers["pull_request"]["types"])
        # Quick's gate jobs share the reporting job's condition (#1063).
        for name, (event, checkout, draft, expected) in itertools.product(
            ("quick", "rust", "features", "python", "cleanup"),
            (
                ("pull_request", "", False, True),
                # A draft's checkpoint runs no Quick; ready_for_review runs it (#920).
                ("pull_request", "", True, False),
                ("push", "", False, True),
                ("merge_group", "", False, False),
                # Full calls Quick inside the merge group.
                ("merge_group", MERGE, False, True),
                # A requested profile or bootstrap calls Quick, draft or not.
                ("pull_request", MERGE, True, True),
            ),
        ):
            with self.subTest(job=name, event=event, draft=draft):
                observed = evaluate(
                    job("ci-quick.yml", name)["if"],
                    github={
                        "event_name": event,
                        "event": {"pull_request": {"draft": draft}},
                    },
                    inputs={"checkout-ref": checkout},
                )
                self.assertEqual(observed, expected)

    def test_a_prs_own_quick_checks_its_commits(self) -> None:
        """Only Full and `native` did, so a bad title first failed there (#1568)."""
        names = (
            "Checkout inherited commit hooks",
            "Check every introduced commit against captured base",
        )
        steps = {s.get("name"): s for s in job("ci-quick.yml", "cleanup")["steps"]}
        pull = {"head": {"sha": HEAD}, "base": {"ref": "rust-migration", "sha": BASE}}
        called = {"checkout-ref": MERGE, "base-ref": PARENT}
        for event, inputs, runs, compared in (
            ("pull_request", {}, True, ("origin/rust-migration", HEAD)),
            ("pull_request", called, True, (PARENT, f"{MERGE}^2")),
            ("workflow_dispatch", called, True, (PARENT, f"{MERGE}^2")),
            ("merge_group", called, True, (PARENT, f"{MERGE}^2")),
            ("push", {}, False, None),
        ):
            with self.subTest(event=event, inputs=inputs):
                given = {"checkout-ref": "", "base-ref": "", **inputs}
                payload = {"pull_request": pull} if event == "pull_request" else {}
                payload.setdefault("pull_request", {"head": {}, "base": {}})
                github = {"event_name": event, "event": payload}
                for name in names:
                    self.assertEqual(
                        evaluate(steps[name]["if"], github=github, inputs=given), runs
                    )
                if compared:
                    shown = tuple(
                        evaluate(
                            steps[names[1]]["env"][key],
                            interpolate=True,
                            github=github,
                            inputs=given,
                        )
                        for key in ("BASE", "HEAD")
                    )
                    self.assertEqual(shown, compared)

    def test_queue_mode_refuses_an_ordinary_full_for_workflow_changes(self) -> None:
        # Both status writers decide "changes no workflow definition" identically.
        blocks = []
        for filename, name in (
            ("ci-invalidate.yml", "invalidate"),
            ("ci-request.yml", "plan"),
        ):
            script = script_for(filename, name)
            start = script.index("// The queue runs the group commit's own workflow")
            end = script.index("};", script.index("const definitionsUnchanged")) + 2
            blocks.append(" ".join(script[start:end].split()))
        self.assertEqual(len(set(blocks)), 1)
        code = [{"filename": "src/game.cpp"}]
        changed = [*code, {"filename": ".github/workflows/ci-request.yml"}]
        bootstrap = {"event_name": "pull_request"}
        for label, mode, profile, options, files, refused in (
            ("code", "true", "full", {}, code, False),
            ("workflow", "true", "full", {}, changed, True),
            ("unreadable list", "true", "full", {}, None, True),
            ("file cap", "true", "full", {}, code * 3000, True),
            # Today's mode, diagnosis profiles and root's bootstrap are unaffected.
            ("mode unset", "", "full", {}, changed, False),
            ("native", "true", "native", {}, changed, False),
            ("bootstrap", "true", "full", bootstrap, changed, False),
        ):
            with self.subTest(label):
                env = {"PR": "170", "HEAD": HEAD, "PROFILE": profile}
                result = execute_script(
                    "ci-request.yml",
                    "plan",
                    dict(PULL, number=170),
                    env={**env, "CI_MERGE_QUEUE": mode},
                    world={"files": files, **options},
                )
                if refused:
                    self.assertTrue(result.get("error"))
                    self.assertEqual(result["statuses"], [])
                else:
                    self.assertNotIn("error", result)
                    pending = [HEAD] if profile == "full" else []
                    self.assertEqual([s["sha"] for s in result["statuses"]], pending)

    def test_queue_mode_satisfies_a_head_without_workflow_changes(self) -> None:
        code = [{"filename": "src/game.cpp"}]
        queued = (HEAD, "success", ci.CONTEXT, RUN, ci.QUEUED)
        pending = (
            HEAD,
            "pending",
            ci.CONTEXT,
            None,
            "Request full CI for this PR head before merge",
        )
        for label, mode, files, expected in (
            ("code", "true", code, queued),
            (
                "local action",
                "true",
                [{"filename": ".github/actions/apt-install/action.yml"}],
                queued,
            ),
            ("mode unset", "", code, pending),
            ("mode off", "false", code, pending),
            (
                "workflow",
                "true",
                [*code, {"filename": ".github/workflows/ci-request.yml"}],
                pending,
            ),
            (
                "workflow renamed away",
                "true",
                [
                    {
                        "filename": "tools/x.yml",
                        "previous_filename": ".github/workflows/x.yml",
                    }
                ],
                pending,
            ),
            (
                "workflow deleted",
                "true",
                [{"filename": ".github/workflows/x.yml", "status": "removed"}],
                pending,
            ),
            (
                "renamed into workflows",
                "true",
                [{"filename": ".github/workflows/x.yml", "previous_filename": "x.yml"}],
                pending,
            ),
            ("no filename", "true", [{}], pending),
            (
                "bad rename",
                "true",
                [{"filename": "a", "previous_filename": 1}],
                pending,
            ),
            ("no files", "true", [], pending),
            ("file cap", "true", code * 3000, pending),
            ("lookup failure", "true", None, pending),
        ):
            with self.subTest(label):
                statuses = execute_invalidator(
                    PULL, env={"CI_MERGE_QUEUE": mode}, files=files
                )
                observed = [
                    (
                        s["sha"],
                        s["state"],
                        s["context"],
                        s.get("target_url"),
                        s["description"],
                    )
                    for s in statuses
                ]
                self.assertEqual(observed, [expected])
        # A carried Full result still wins, so the head keeps a tested tree marker,
        # except that in queue mode only a bootstrap Full at the head itself admits
        # a workflow change (tools/ci.py:gate_run), so its earlier marker is not read.
        carry: dict[str, Any] = {
            "runs": EARLIER_HEAD,
            "previous": validation(tree=BASE),
            "trees": {BASE: INVENTORY, TREE: tree(CODE)},
        }
        changed = [*code, {"filename": ".github/workflows/ci-request.yml"}]
        carried = ["Validated tree", ci.CONTEXT]
        for label, mode, files, expected in (
            ("code", "true", code, carried),
            ("workflow", "true", changed, [ci.CONTEXT]),
            ("lookup failure", "true", None, [ci.CONTEXT]),
            ("workflow, mode unset", "", changed, carried),
            ("lookup failure, mode unset", "", None, carried),
        ):
            with self.subTest("carry", case=label):
                statuses = execute_invalidator(
                    PULL, env={"CI_MERGE_QUEUE": mode}, files=files, **carry
                )
                self.assertEqual([s["context"] for s in statuses], expected)
                if expected == [ci.CONTEXT]:
                    self.assertEqual(statuses[0]["state"], "pending")
        # A head with a status of its own keeps it.
        latest = {"context": ci.CONTEXT, "state": "pending"}
        self.assertEqual(
            execute_invalidator(
                PULL, latest, env={"CI_MERGE_QUEUE": "true"}, files=code
            ),
            [],
        )


class CacheTests(unittest.TestCase):
    def prune(self, caches: object) -> dict[str, Any]:
        script = script_for("ci-cache.yml", "prune")
        return cast(
            dict[str, Any],
            node(f"""
const deleted = [], failures = [], context = {{repo: {{}}}};
const core = {{info: () => {{}}, setFailed: value => failures.push(value)}};
const github = {{paginate: async () => {json.dumps(caches)}, rest: {{actions: {{
  getActionsCacheList: () => {{}}, deleteActionsCacheById: async value => deleted.push(value.cache_id)
}}}}}};
(async () => {{{script}}})().then(() => console.log(JSON.stringify({{deleted, failures}})));
"""),
        )

    def test_actual_cache_controller_keeps_one_entry_per_prefix_and_eight_gib(
        self,
    ) -> None:
        gib = 1024**3
        prefixes = "compiler-v1-linux compiler-v1-linux ccache-linux-v2-gcc"
        prefixes += " ccache-macos-v2-arm64 vcpkg-bin-x64-linux"
        prefixes += " ccache-msvc-v1-x64 ccache-msvc-v1-x64"
        caches = [
            {"id": i, "key": f"{prefix}-{str(i) * 40}", "created_at": f"2026-10-{i:02}"}
            | {"size_in_bytes": gib}
            for i, prefix in enumerate(prefixes.split(), start=1)
        ]
        self.assertEqual(self.prune(caches), {"deleted": [1, 6], "failures": []})
        caches[-1]["size_in_bytes"] = 5 * gib
        self.assertEqual(self.prune(caches), {"deleted": [1, 2, 3, 6], "failures": []})
        # Unmanaged caches are never removed.
        unmanaged = {"id": 99, "key": "unmanaged", "created_at": "date"}
        result = self.prune([unmanaged | {"size_in_bytes": 9 * gib}])
        self.assertEqual(result["deleted"], [])
        self.assertTrue(result["failures"])

    def package_cache(
        self,
        restored: Mapping[str, bytes],
        index: Mapping[str, bytes],
        fetched: Iterable[str],
        hook_runs: bool = True,
    ) -> tuple[dict[str, bytes], str, bool]:
        """Run the native-environment action's package-cache scripts in order,
        on stub sudo, apt-get and apt-cache: `restored` is what the cache
        restore wrote, `index` each archive name and the content apt's index
        lists for it, and `fetched` the names apt installs, downloading those
        its own directory lacks. `hook_runs` is whether apt's update reached the
        hook the setup registered. Return the archives the job would save, what
        the hook printed and whether the job saves."""
        action = yaml.safe_load(
            (ROOT / ".github/actions/native-environment/action.yml").read_text()
        )
        steps = action["runs"]["steps"]
        install = next(
            number
            for number, step in enumerate(steps)
            if step.get("uses") == "./.github/actions/apt-install"
        )
        cache = [step for step in steps if "package-cache" in step.get("if", "")]
        setup, record, collect = (step for step in cache if "run" in step)
        restore, save = (
            next(
                step for step in cache if step.get("uses") == f"actions/cache/{kind}@v4"
            )
            for kind in ("restore", "save")
        )
        # The cache restores and saves one directory, which is not the one apt
        # reads; the record follows the restore, and the save the collection.
        self.assertEqual(restore["with"]["path"], save["with"]["path"])
        self.assertEqual(restore["with"]["path"], setup["env"]["RESTORED"] + "/*.deb")
        self.assertNotEqual(setup["env"]["RESTORED"], setup["env"]["ARCHIVES"])
        order = [steps.index(step) for step in (setup, restore, record)]
        self.assertEqual(order, sorted(order))
        self.assertLess(order[-1], install)
        self.assertLess(install, steps.index(collect))
        self.assertLess(steps.index(collect), steps.index(save))
        with tempfile.TemporaryDirectory() as directory:
            folder = Path(directory)
            archives, kept, stubs = (
                folder / name for name in ("archives", "kept", "bin")
            )
            stubs.mkdir()
            records = "\n\n".join(
                "Package: {}\nVersion: {}\nArchitecture: {}\nSHA256: {}\n".format(
                    *cast(tuple[str, str, str], apt_archives.identity(Path(name))),
                    hashlib.sha256(content).hexdigest(),
                )
                for name, content in index.items()
            )
            (folder / "index").write_text(records)
            for name, body in (
                ("sudo", 'exec "$@"'),
                ("apt-get", "exit 0"),
                ("apt-cache", f'cat "{folder / "index"}"'),
            ):
                (stubs / name).write_text(f"#!/bin/bash\n{body}\n")
                (stubs / name).chmod(0o755)
            env = os.environ | {
                "PATH": f"{stubs}:{os.environ['PATH']}",
                "ARCHIVES": str(archives),
                "RESTORED": str(kept),
                "APT_CONF": str(folder / "conf"),
                "GITHUB_WORKSPACE": str(ROOT),
                "RUNNER_TEMP": directory,
                "GITHUB_OUTPUT": str(folder / "output"),
            }

            def run(script: str) -> str:
                return subprocess.run(
                    ["bash", "-euo", "pipefail", "-c", script],
                    env=env,
                    check=True,
                    capture_output=True,
                    text=True,
                ).stdout

            run(setup["run"])
            for name, content in restored.items():
                (kept / name).write_bytes(content)
            run(record["run"])
            conf = (folder / "conf").read_text()
            self.assertIn(f'Dir::Cache::archives "{archives}";', conf)
            # An update whose mirrors all failed returns 0 and skips the success
            # scripts, so the hook is one apt runs after every update.
            (hook,) = re.findall(r'APT::Update::Post-Invoke \{ "(.*)"; \};', conf)
            hooked = run(hook) if hook_runs else ""
            # apt installs from its own directory alone, by name and size.
            for name in fetched:
                if not (archives / name).exists():
                    (archives / name).write_bytes(index[name])
            installed = {name: (archives / name).read_bytes() for name in fetched}
            self.assertEqual(installed, {name: index[name] for name in fetched})
            run(collect["run"])
            output = dict(
                line.split("=", 1)
                for line in (folder / "output").read_text().splitlines()
            )
            saves = evaluate(
                save["if"],
                inputs={"package-cache": "true"},
                steps={"packages-new": {"outputs": output}},
            )
            saved = {path.name: path.read_bytes() for path in kept.glob("*.deb")}
            self.assertEqual(list(archives.glob("*.deb")), [])
        return saved, hooked, bool(saves)

    def test_paid_native_jobs_install_only_archives_the_index_vouches_for(self) -> None:
        """apt uses an archive of the expected name and size without reading its
        hash, so a kept one reaches apt's directory only once the index vouches
        for it (#896). `package_cache` asserts what apt installed."""
        lzo, png = "liblzo2-dev_2.10-2build4_amd64.deb", "libpng-dev_1.6.43-5_all.deb"
        epoch = "ccache_1%3a4.9.1-1_amd64.deb"
        index = {lzo: b"lzo 2.10", png: b"png", epoch: b"ccache"}
        wanted = list(index)
        # A cold cache: everything is downloaded, and the job saves.
        self.assertEqual(self.package_cache({}, index, wanted), (index, "", True))
        # A warm cache: nothing is discarded or downloaded, and nothing is saved.
        self.assertEqual(self.package_cache(index, index, wanted), (index, "", False))
        # A restored archive of the right name and size but other content is
        # discarded, downloaded again, and saved over.
        damaged = dict(index, **{lzo: b"lzo 2.1X"})
        saved, hooked, saves = self.package_cache(damaged, index, wanted)
        self.assertEqual((saved, saves), (index, True))
        self.assertIn(f"discarded {lzo}", hooked)
        self.assertNotIn(png, hooked)
        # So are a version the index no longer lists and a name apt never writes.
        stale = "liblzo2-dev_2.09-1_amd64.deb"
        saved, hooked, saves = self.package_cache(
            dict(index, **{stale: b"lzo 2.09", "junk.deb": b"x"}), index, wanted
        )
        self.assertEqual((saved, saves), (index, False))
        self.assertIn(f"discarded {stale}", hooked)
        self.assertIn("discarded junk.deb", hooked)
        # With no index to read, no kept archive is trusted.
        self.assertEqual(self.package_cache(index, {}, []), ({}, mock.ANY, False))
        # Where apt never runs the hook, it finds no kept archive: the damaged
        # one is not installed, and everything is downloaded.
        for kept in (damaged, index):
            saved, hooked, saves = self.package_cache(
                kept, index, wanted, hook_runs=False
            )
            self.assertEqual((saved, hooked, saves), (index, "", kept is damaged))

    def test_each_native_job_caches_packages_only_on_its_paid_runner(self) -> None:
        """A free runner's cache is GitHub's 10 GiB, which ci-cache.yml bounds."""
        action = yaml.safe_load(
            (ROOT / ".github/actions/native-environment/action.yml").read_text()
        )
        for step in action["runs"]["steps"]:
            if "package-cache" in step.get("if", ""):
                self.assertFalse(
                    evaluate(step["if"], inputs={"package-cache": "false"})
                )
        native = workflow("rust-migration.yml")["jobs"]
        reference = workflow("ci-build.yml")["jobs"]["platform-reference"]
        for body in (
            *(native[name] for name in ("build", "comparisons", "simulation")),
            reference,
        ):
            (step,) = [
                step
                for step in body["steps"]
                if step.get("uses") == "./.github/actions/native-environment"
            ]
            variable = re.fullmatch(
                r"\$\{\{ vars\.(\w+) \|\| 'ubuntu-24\.04' \}\}", body["runs-on"]
            )
            assert variable
            self.assertEqual(
                step["with"]["package-cache"],
                f"${{{{ startsWith(vars.{variable[1]}, 'blacksmith-') }}}}",
            )

    def test_pruning_follows_only_protected_push_runs(self) -> None:
        predicate = job("ci-cache.yml", "prune")["if"]
        for event, branch, expected in (
            ("push", "rust-migration", True),
            ("pull_request", "rust-migration", False),
            ("push", "feature", False),
        ):
            github = {
                "event": {"workflow_run": {"event": event, "head_branch": branch}}
            }
            self.assertEqual(evaluate(predicate, github=github), expected)

    def test_cache_controller_normalizes_uv_keys_and_prefers_protected_refs(
        self,
    ) -> None:
        gib = 1024**3
        protected = "refs/heads/rust-migration"
        pr_ref = "refs/pull/42/merge"
        base = "setup-uv-2-x86_64-unknown-linux-gnu-3.12"
        hashes = [f"{digit}" * 64 for digit in "123456789abc"]
        # Distinct suffixes (-rust, -python, -cleanup, and none) stay separate;
        # older 64-hex hashes under the same normalized prefix are pruned.
        caches = [
            {
                "id": 1,
                "key": f"{base}-{hashes[0]}-rust",
                "ref": protected,
                "created_at": "2026-10-01",
                "size_in_bytes": gib,
            },
            {
                "id": 2,
                "key": f"{base}-{hashes[1]}-rust",
                "ref": protected,
                "created_at": "2026-10-02",
                "size_in_bytes": gib,
            },
            {
                "id": 3,
                "key": f"{base}-{hashes[2]}-python",
                "ref": protected,
                "created_at": "2026-10-01",
                "size_in_bytes": gib,
            },
            {
                "id": 4,
                "key": f"{base}-{hashes[3]}-python",
                "ref": pr_ref,
                "created_at": "2026-10-09",
                "size_in_bytes": gib,
            },
            {
                "id": 5,
                "key": f"{base}-{hashes[4]}-cleanup",
                "ref": protected,
                "created_at": "2026-10-03",
                "size_in_bytes": gib,
            },
            {
                "id": 6,
                "key": f"{base}-{hashes[5]}-cleanup",
                "ref": protected,
                "created_at": "2026-10-04",
                "size_in_bytes": gib,
            },
            {
                "id": 7,
                "key": f"{base}-{hashes[6]}",
                "ref": protected,
                "created_at": "2026-10-01",
                "size_in_bytes": gib,
            },
            {
                "id": 8,
                "key": f"{base}-{hashes[7]}",
                "ref": protected,
                "created_at": "2026-10-05",
                "size_in_bytes": gib,
            },
        ]
        # Non-protected entry (4) is pruned before older protected hashes
        # (7, 1, 5); one protected entry per normalized suffix (2, 3, 6, 8) remains.
        self.assertEqual(self.prune(caches), {"deleted": [4, 7, 1, 5], "failures": []})
        # Under the 8 GiB cap, a newer non-protected entry evicts before older
        # protected entries.
        cap_caches = [
            {
                "id": 10,
                "key": f"ccache-linux-v2-gcc-{'a' * 40}",
                "ref": protected,
                "created_at": "2026-10-01",
                "size_in_bytes": 5 * gib,
            },
            {
                "id": 11,
                "key": f"compiler-v1-linux-{'b' * 40}",
                "ref": protected,
                "created_at": "2026-10-02",
                "size_in_bytes": 3 * gib,
            },
            {
                "id": 12,
                "key": f"ccache-macos-v2-arm64-{'c' * 40}",
                "ref": pr_ref,
                "created_at": "2026-10-10",
                "size_in_bytes": 2 * gib,
            },
        ]
        self.assertEqual(self.prune(cap_caches), {"deleted": [12], "failures": []})


APT_STUB = r"""#!/bin/bash
kind=install
for arg; do
  case $arg in
    update) kind=update ;;
    --download-only) kind=download ;;
  esac
done
# The host apt uses: the lowest priority of a list, else the first.
host=$(awk 'match($0, /:\/\/[^\/]*\/ubuntu/) {
  host = substr($0, RSTART + 3, RLENGTH - 10)
  rank = 1e9
  if (match($0, /priority:[0-9]+/)) rank = substr($0, RSTART + 9) + 0
  if (best == "" || rank < low) { best = host; low = rank }
} END { print best }' "$APT_IN_USE")
echo "$kind $host" >> "$APT_LOG"
result=$(head -n 1 "$APT_RESULTS")
sed -i 1d "$APT_RESULTS"
# As apt does, an update fails on a mirror list that an active source uses and
# that holds no active line; a stanza with `Enabled: no` is not read.
if [ "$kind" = update ]; then
  for file in "$APT_ETC"/sources.list "$APT_ETC"/sources.list.d/*.sources \
      "$APT_ETC"/sources.list.d/*.list; do
    [ -f "$file" ] || continue
    for list in $(awk 'BEGIN { RS = "" }
        tolower($0) !~ /enabled:[[:space:]]*(no|false|off|without|disable)/' "$file" |
        grep -v '^[[:space:]]*#' | grep -o 'mirror+file:[^[:space:]]*' |
        sed 's/^mirror+file://'); do
      grep -q '^[[:space:]]*[^#[:space:]]' "$list" 2>/dev/null || exit 100
    done
  done
fi
exit "${result:-0}"
"""


SECURITY = "http://security.ubuntu.com/ubuntu/\tpriority:3\n"


class AptInstallTests(unittest.TestCase):
    """The apt-install action's script against stub apt-get, sudo and timeout
    commands and temporary sources (#1026)."""

    def install(
        self, files: Mapping[str, str], in_use: str, results: Iterable[int]
    ) -> tuple[int, list[str], dict[str, str], str]:
        """Run the script with `files` under a temporary /etc/apt, apt-get
        answering `results` in turn and logging the first host of `in_use`:
        the exit code, apt-get's calls, the files afterwards and the warnings."""
        (step,) = yaml.safe_load(
            (ROOT / ".github/actions/apt-install/action.yml").read_text()
        )["runs"]["steps"]
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            etc = root / "etc/apt"
            (etc / "sources.list.d").mkdir(parents=True)
            for name, text in files.items():
                (etc / name).write_text(text.replace("ETC", str(etc)))
            bin_dir = root / "bin"
            bin_dir.mkdir()
            for name, text in (
                ("apt-get", APT_STUB),
                ("sudo", '#!/bin/bash\nexec "$@"\n'),
                ("timeout", '#!/bin/bash\nshift\nexec "$@"\n'),
            ):
                (bin_dir / name).write_text(text)
                (bin_dir / name).chmod(0o755)
            (root / "results").write_text("".join(f"{r}\n" for r in results))
            env = dict(
                os.environ,
                PATH=f"{bin_dir}:{os.environ['PATH']}",
                PACKAGES="valgrind",
                APT_IN_USE=str(etc / in_use),
                APT_ETC=str(etc),
                APT_LOG=str(root / "log"),
                APT_RESULTS=str(root / "results"),
            )
            script = step["run"].replace("/etc/apt", str(etc))
            done = subprocess.run(
                ["bash", "--noprofile", "--norc", "-eo", "pipefail", "-c", script],
                env=env,
                stdin=subprocess.DEVNULL,
                capture_output=True,
                text=True,
                check=False,
                timeout=60,
            )
            log = (root / "log").read_text().splitlines()
            # Every file, so a test can read a source the script wrote.
            after = {
                str(path.relative_to(etc)): path.read_text().replace(str(etc), "ETC")
                for path in sorted(etc.rglob("*"))
                if path.is_file()
            }
        self.stdout = done.stdout
        warnings = "\n".join(
            line for line in done.stdout.splitlines() if line.startswith("::warning")
        )
        return done.returncode, log, after, warnings

    HOSTED = {
        "apt-mirrors.txt": "http://us-east-2.ec2.archive.ubuntu.com/ubuntu/\t"
        "priority:1\nhttp://archive.ubuntu.com/ubuntu/\tpriority:2\n" + SECURITY,
        "sources.list.d/ubuntu.sources": "Types: deb\n"
        "URIs: mirror+file:ETC/apt-mirrors.txt\nSuites: noble noble-updates\n",
    }

    def test_each_failed_attempt_moves_to_a_host_not_yet_tried(self) -> None:
        # GitHub's hosted image: a mirror list, its EC2 host first.
        # The index updates, the download stalls, then Azure's update stalls.
        code, log, after, warnings = self.install(
            self.HOSTED, "apt-mirrors.txt", [0, 1, 1, 0, 0, 0]
        )
        self.assertEqual(code, 0)
        self.assertEqual(
            log,
            [
                "update us-east-2.ec2.archive.ubuntu.com",
                "download us-east-2.ec2.archive.ubuntu.com",
                # The changed mirror list invalidates the index: update again.
                "update azure.archive.ubuntu.com",
                "update archive.ubuntu.com",
                "download archive.ubuntu.com",
                "install archive.ubuntu.com",
            ],
        )
        self.assertIn(
            "attempt 1 failed or stalled on us-east-2.ec2.archive.ubuntu.com; "
            "retrying on azure.archive.ubuntu.com",
            warnings,
        )
        self.assertIn(
            "attempt 2 failed or stalled on azure.archive.ubuntu.com; "
            "retrying on archive.ubuntu.com",
            warnings,
        )
        # The security source and the rest of the list keep their hosts.
        self.assertTrue(after["apt-mirrors.txt"].endswith(SECURITY))
        self.assertEqual(
            after["sources.list.d/ubuntu.sources"],
            self.HOSTED["sources.list.d/ubuntu.sources"],
        )

    def test_a_retry_moves_every_entry_off_the_stalled_host(self) -> None:
        # apt takes a list's lowest priority first, whatever its line; a retry
        # that left the stalled host in front would try it again.
        files = dict(
            self.HOSTED,
            **{
                "apt-mirrors.txt": "http://azure.archive.ubuntu.com/ubuntu/\t"
                "priority:2\nhttp://us-east-2.ec2.archive.ubuntu.com/ubuntu/\t"
                "priority:1\n" + SECURITY
            },
        )
        code, log, after, warnings = self.install(
            files, "apt-mirrors.txt", [0, 1, 0, 0, 0]
        )
        self.assertEqual(code, 0)
        self.assertEqual(
            log,
            [
                "update us-east-2.ec2.archive.ubuntu.com",
                "download us-east-2.ec2.archive.ubuntu.com",
                "update azure.archive.ubuntu.com",
                "download azure.archive.ubuntu.com",
                "install azure.archive.ubuntu.com",
            ],
        )
        self.assertIn("stalled on us-east-2.ec2.archive.ubuntu.com", warnings)
        self.assertEqual(
            after["apt-mirrors.txt"],
            "http://azure.archive.ubuntu.com/ubuntu/\tpriority:2\n"
            "http://azure.archive.ubuntu.com/ubuntu/\tpriority:1\n" + SECURITY,
        )

    def test_a_retry_moves_every_active_list_off_its_host(self) -> None:
        # Two mirror lists for different suites, each on its own host: the one
        # a retry did not pick must not keep its stalled host.
        files = {
            "main-mirrors.txt": "http://us-east-2.ec2.archive.ubuntu.com/ubuntu/\n",
            "updates-mirrors.txt": "http://mirror.example.net/ubuntu/\n",
            "sources.list.d/ubuntu.sources": "Types: deb\n"
            "URIs: mirror+file:ETC/main-mirrors.txt\nSuites: noble\n\n"
            "Types: deb\nURIs: mirror+file:ETC/updates-mirrors.txt\n"
            "Suites: noble-updates\n",
        }
        code, log, after, _ = self.install(
            files, "updates-mirrors.txt", [0, 1, 0, 0, 0]
        )
        self.assertEqual(code, 0)
        self.assertEqual(
            log,
            [
                "update mirror.example.net",
                "download mirror.example.net",
                "update azure.archive.ubuntu.com",
                "download azure.archive.ubuntu.com",
                "install azure.archive.ubuntu.com",
            ],
        )
        for name in ("main-mirrors.txt", "updates-mirrors.txt"):
            self.assertEqual(after[name], "http://azure.archive.ubuntu.com/ubuntu/\n")

    def test_a_first_attempt_that_succeeds_rewrites_nothing(self) -> None:
        code, log, after, warnings = self.install(
            self.HOSTED, "apt-mirrors.txt", [0, 0, 0]
        )
        self.assertEqual(code, 0)
        host = "us-east-2.ec2.archive.ubuntu.com"
        self.assertEqual(log, [f"update {host}", f"download {host}", f"install {host}"])
        self.assertEqual(after, self.HOSTED)
        self.assertEqual(warnings, "")

    def test_a_configured_azure_mirror_is_not_tried_twice(self) -> None:
        # A container image: plain deb lines, pointed at Azure first.
        files = {
            "sources.list": "deb http://azure.archive.ubuntu.com/ubuntu noble main\n"
            "deb http://security.ubuntu.com/ubuntu noble-security main\n"
        }
        azure, archive = "azure.archive.ubuntu.com", "archive.ubuntu.com"
        for label, results, code, tail in (
            ("to success", [0, 1, 0, 1, 0, 0], 0, [f"install {archive}"]),
            ("to failure", [0, 1, 0, 1, 1], 1, []),
        ):
            with self.subTest(label):
                status, log, after, warnings = self.install(
                    files, "sources.list", results
                )
                self.assertEqual(status, code)
                self.assertEqual(
                    log,
                    [
                        f"update {azure}",
                        f"download {azure}",
                        f"update {archive}",
                        f"download {archive}",
                        # Sources unchanged since its update: the index is reused.
                        f"download {archive}",
                        *tail,
                    ],
                )
                self.assertIn(
                    f"attempt 2 failed or stalled on {archive}; retrying on {archive}",
                    warnings,
                )
                self.assertEqual(
                    after["sources.list"],
                    files["sources.list"].replace(f"//{azure}/", f"//{archive}/"),
                )

    FALLBACK = "sources.list.d/apt-install-fallback.sources"
    # Sources that name no Ubuntu archive in an active line (run 45526257014).
    UNNAMED = {
        "empty sources.list.d": {},
        "an unused mirror list": {
            "apt-mirrors.txt": HOSTED["apt-mirrors.txt"],
            "sources.list.d/ubuntu.sources": "# Types: deb\n"
            "# URIs: mirror+file:ETC/apt-mirrors.txt\n# Suites: noble\n",
        },
        "a disabled stanza": {
            "sources.list.d/ubuntu.sources": "Types: deb\n"
            "URIs: http://us-east-2.ec2.archive.ubuntu.com/ubuntu/\n"
            "Suites: noble\nComponents: main\nEnabled: no\n",
        },
        # apt reads `false` as `no` too (review of #1065).
        "a stanza disabled as false": {
            "sources.list.d/ubuntu.sources": "Types: deb\n"
            "URIs: http://us-east-2.ec2.archive.ubuntu.com/ubuntu/\n"
            "Suites: noble\nComponents: main\nEnabled: false\n",
        },
    }

    def test_sources_naming_no_archive_get_azure_then_canonicals_archive(
        self,
    ) -> None:
        codename = subprocess.run(
            ["bash", "-c", ". /etc/os-release && echo $VERSION_CODENAME"],
            capture_output=True,
            text=True,
            check=True,
        ).stdout.strip()
        azure, archive = "azure.archive.ubuntu.com", "archive.ubuntu.com"
        for (label, files), (results, hosts) in itertools.product(
            self.UNNAMED.items(),
            (
                # The first download fails: Azure on the second attempt.
                ([0, 1, 0, 0, 0], [azure, azure, azure]),
                # Azure's update fails too: Canonical's archive on the third.
                ([0, 1, 1, 0, 0, 0], [azure, archive, archive, archive]),
            ),
        ):
            with self.subTest(label, attempts=len(hosts)):
                code, log, after, warnings = self.install(files, self.FALLBACK, results)
                self.assertEqual(code, 0)
                # The first attempt runs on the sources as found.
                self.assertEqual(
                    log,
                    [
                        "update ",
                        "download ",
                        *(f"update {host}" for host in hosts[:-2]),
                        f"download {hosts[-1]}",
                        f"install {hosts[-1]}",
                    ],
                )
                self.assertIn(
                    "attempt 1 failed or stalled on the sources as found; "
                    f"retrying on {azure}",
                    warnings,
                )
                self.assertEqual(
                    after.pop(self.FALLBACK),
                    "Types: deb\n"
                    f"URIs: http://{hosts[-1]}/ubuntu\n"
                    f"Suites: {codename} {codename}-updates {codename}-backports "
                    f"{codename}-security\n"
                    "Components: main restricted universe multiverse\n"
                    "Signed-By: /usr/share/keyrings/ubuntu-archive-keyring.gpg\n",
                )
                if len(hosts) == 4:
                    self.assertIn(
                        f"attempt 2 failed or stalled on {azure}; retrying on {archive}",
                        warnings,
                    )

    EMPTY = "# http://us-east-2.ec2.archive.ubuntu.com/ubuntu/\n"
    # A deb822 file: a stanza on a mirror list with no active line, then a
    # working repository that must stay (review of #1065).
    BROKEN = (
        "Types: deb\nURIs: mirror+file:ETC/apt-mirrors.txt\nSuites: noble\n"
        "Components: main\nEnabled: yes\n\n"
        "Types: deb\nURIs: file:REPO\nSuites: ./\nTrusted: yes\n"
    )

    def test_an_entry_using_a_mirror_list_with_no_active_line_is_set_aside(
        self,
    ) -> None:
        """apt fails its whole update on such a list, so the fallback source
        alone would not save the job (review of #1065)."""
        disabled = (
            "Types: deb\nURIs: mirror+file:ETC/apt-mirrors.txt\nSuites: noble\n"
            "Components: main\nEnabled: no\n\n"
            "Types: deb\nURIs: file:REPO\nSuites: ./\nTrusted: yes\n\n"
        )
        for label, name, before, after_text in (
            ("deb822", "sources.list.d/ubuntu.sources", self.BROKEN, disabled),
            (
                "one-line",
                "sources.list",
                "deb mirror+file:ETC/apt-mirrors.txt noble main\n",
                "# deb mirror+file:ETC/apt-mirrors.txt noble main\n",
            ),
        ):
            with self.subTest(label):
                files = {"apt-mirrors.txt": self.EMPTY, name: before}
                code, log, after, warnings = self.install(
                    files, self.FALLBACK, [0, 0, 0, 0]
                )
                self.assertEqual(code, 0)
                azure = "azure.archive.ubuntu.com"
                # The first update fails on the empty list; Azure's succeeds.
                self.assertEqual(
                    log,
                    [
                        "update ",
                        f"update {azure}",
                        f"download {azure}",
                        f"install {azure}",
                    ],
                )
                self.assertIn(f"retrying on {azure}", warnings)
                self.assertIn(self.FALLBACK, after)
                self.assertEqual(after[name], after_text)

    @unittest.skipUnless(shutil.which("apt-get"), "needs apt-get")
    def test_real_apt_updates_only_once_the_entry_is_set_aside(self) -> None:
        """An isolated apt update, as the stub models it: it fails on the
        sources as found and succeeds on them as the script leaves them, with
        the working stanza still read."""
        _, _, after, _ = self.install(
            {
                "apt-mirrors.txt": self.EMPTY,
                "sources.list.d/ubuntu.sources": self.BROKEN,
            },
            self.FALLBACK,
            [0, 0, 0, 0],
        )
        # The fallback names the internet archive; this update stays offline.
        del after[self.FALLBACK]
        found = {
            "apt-mirrors.txt": self.EMPTY,
            "sources.list.d/ubuntu.sources": self.BROKEN,
        }
        self.assertEqual(self.real_update(found)[0], 100)
        self.assertEqual(self.real_update(after), (0, True))

    def real_update(self, files: Mapping[str, str]) -> tuple[int, bool]:
        """apt-get update over `files` under a temporary Dir, with an empty
        local repository at REPO: its exit code and whether it read REPO."""
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            etc, repo = root / "etc", root / "repo"
            for path in (
                etc / "sources.list.d",
                root / "state/lists/partial",
                root / "cache/archives/partial",
                repo,
            ):
                path.mkdir(parents=True)
            (repo / "Packages").write_text("")
            for name, text in files.items():
                (etc / name).write_text(
                    text.replace("ETC", str(etc)).replace("REPO", str(repo))
                )
            done = subprocess.run(
                [
                    "apt-get",
                    *("-o", f"Dir::Etc={etc}", "-o", f"Dir::State={root / 'state'}"),
                    *("-o", f"Dir::Cache={root / 'cache'}", "-o", "Debug::NoLocking=1"),
                    *("-o", "Dir::State::status=/dev/null", "update"),
                ],
                capture_output=True,
                text=True,
                check=False,
                timeout=60,
            )
            read = any(
                "_repo_" in path.name for path in (root / "state/lists").iterdir()
            )
        return done.returncode, read

    def test_a_failed_attempt_prints_the_sources_active_lines(self) -> None:
        files = self.UNNAMED["an unused mirror list"]
        _, _, _, _ = self.install(files, self.FALLBACK, [0, 1, 0, 0, 0])
        group = self.stdout.split("::group::apt sources after attempt 1\n")[1]
        group = group.split("::endgroup::")[0]
        self.assertIn("/sources.list.d/ubuntu.sources:\n", group)
        self.assertIn(
            "/apt-mirrors.txt:\nhttp://us-east-2.ec2.archive.ubuntu.com/ubuntu/", group
        )
        # Commented lines are left out: they are what apt does not read.
        self.assertNotIn("# URIs", group)
        self.assertNotIn("attempt 2", self.stdout)
        # The last attempt's failure prints them too.
        self.install(files, self.FALLBACK, [0, 1, 1, 1, 1])
        self.assertIn("::group::apt sources after attempt 3\n", self.stdout)

    def test_another_mirror_list_a_source_names_is_rewritten(self) -> None:
        # Blacksmith's runners name their own list, not apt-mirrors.txt.
        files = {
            "blacksmith-ubuntu-mirrors.txt": "http://mirror.example.net/ubuntu/\n",
            "sources.list.d/ubuntu.sources": "Types: deb\n"
            "URIs: mirror+file:ETC/blacksmith-ubuntu-mirrors.txt\n",
        }
        code, log, after, _ = self.install(
            files, "blacksmith-ubuntu-mirrors.txt", [1, 0, 0, 0]
        )
        self.assertEqual(code, 0)
        self.assertEqual(
            log,
            [
                "update mirror.example.net",
                "update azure.archive.ubuntu.com",
                "download azure.archive.ubuntu.com",
                "install azure.archive.ubuntu.com",
            ],
        )
        self.assertEqual(
            after["blacksmith-ubuntu-mirrors.txt"],
            "http://azure.archive.ubuntu.com/ubuntu/\n",
        )


class StalledNetworkTests(unittest.TestCase):
    """#1528: a fetch in actions/checkout stood still for 25 minutes in run 51837924499,
    until its job's limit, and the queue dropped the PR."""

    def test_every_workflow_that_checks_out_limits_a_stalled_transfer(self) -> None:
        limits = {
            "GIT_HTTP_LOW_SPEED_LIMIT": 1,
            "GIT_HTTP_LOW_SPEED_TIME": 60,
            "RUSTUP_DOWNLOAD_TIMEOUT": 60,
        }
        checked = 0
        for path in sorted((ROOT / ".github/workflows").glob("*.yml")):
            if "uses: actions/checkout@" not in path.read_text():
                continue
            checked += 1
            environment = workflow(path.name).get("env", {})
            self.assertEqual(environment, environment | limits, path.name)
        self.assertGreater(checked, 0)

    def test_git_gives_up_on_a_server_that_stands_still(self) -> None:
        limits = workflow("ci-quick.yml")["env"]
        environment: dict[str, str] = {str(k): str(v) for k, v in limits.items()}
        environment |= {"PATH": os.environ["PATH"], "GIT_HTTP_LOW_SPEED_TIME": "1"}
        with socket.create_server(("127.0.0.1", 0)) as server:
            # The connection opens, as the system accepts it, and nothing answers.
            done = subprocess.run(
                ["git", "ls-remote", f"http://127.0.0.1:{server.getsockname()[1]}/x"],
                env=environment,
                capture_output=True,
                text=True,
                check=False,
                timeout=60,
            )
        self.assertNotEqual(done.returncode, 0)
        self.assertIn("too slow", done.stderr)

    def test_a_failed_vcpkg_setup_starts_again_from_nothing(self) -> None:
        for name, suffix in (("windows", "bat"), ("linux", "sh")):
            steps = {s.get("name"): s for s in job(f"ci-{name}.yml", name)["steps"]}
            step = steps["Setup vcpkg"]
            # A failed step leaves an annotation that fails the run.
            self.assertNotIn("continue-on-error", step)
            for results, code in (
                (["clone", "bootstrap", "good"], 0),
                (["bootstrap"] * 3, 1),
            ):
                with (
                    self.subTest(name=name, results=results),
                    tempfile.TemporaryDirectory() as directory,
                ):
                    root = Path(directory)
                    answers = root / "answers"
                    answers.write_text("".join(f"{result}\n" for result in results))
                    # As git does, refuse a folder that is there, and leave none
                    # when a clone fails.
                    clone = f"""#!/bin/bash
read -r result < "$ANSWERS"
sed -i 1d "$ANSWERS"
folder=${{!#}}
if [ -e "$folder" ] || [ "$result" = clone ]; then exit 128; fi
mkdir "$folder"
printf '#!/bin/bash\\n[ %s = good ]\\n' "$result" > "$folder/bootstrap-vcpkg.{suffix}"
chmod +x "$folder/bootstrap-vcpkg.{suffix}"
"""
                    for command, text in (("git", clone), ("sleep", "#!/bin/bash\n")):
                        (root / command).write_text(text)
                        (root / command).chmod(0o755)
                    done = subprocess.run(
                        ["bash", "--noprofile", "--norc", "-e", "-c", step["run"]],
                        env={
                            "PATH": f"{root}:{os.environ['PATH']}",
                            "ANSWERS": str(answers),
                            "RUNNER_TEMP": directory,
                        },
                        capture_output=True,
                        check=False,
                        timeout=60,
                    )
                    self.assertEqual(done.returncode, code, done.stderr)
                    self.assertEqual(answers.read_text(), "")

    def test_only_an_audit_that_ran_out_of_time_is_retried(self) -> None:
        steps = {s.get("name"): s for s in job("ci-quick.yml", "rust")["steps"]}
        script = cast(str, steps["Audit Rust dependencies"]["run"])
        for results, code, runs in (
            ([0], 0, 1),
            ([1], 1, 1),
            ([124, 0], 0, 2),
            ([124, 1], 1, 2),
            ([124, 124, 124], 124, 3),
        ):
            with (
                self.subTest(results=results),
                tempfile.TemporaryDirectory() as directory,
            ):
                root = Path(directory)
                answers = root / "answers"
                answers.write_text("".join(f"{result}\n" for result in results))
                for name, text in (
                    ("curl", ""),
                    ("sha256sum", "cat > /dev/null\n"),
                    ("tar", ""),
                    (
                        "timeout",
                        'read -r code < "$ANSWERS"\nsed -i 1d "$ANSWERS"\nexit "$code"\n',
                    ),
                ):
                    (root / name).write_text(f"#!/bin/bash\n{text}")
                    (root / name).chmod(0o755)
                done = subprocess.run(
                    ["bash", "--noprofile", "--norc", "-e", "-c", script],
                    env={
                        "PATH": f"{root}:{os.environ['PATH']}",
                        "ANSWERS": str(answers),
                        "TMPDIR": directory,
                    },
                    capture_output=True,
                    check=False,
                    timeout=60,
                )
                self.assertEqual(done.returncode, code, done.stderr)
                left = len(answers.read_text().splitlines())
                self.assertEqual(len(results) - left, runs)


if __name__ == "__main__":
    unittest.main()
