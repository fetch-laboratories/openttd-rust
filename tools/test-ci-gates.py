#!/usr/bin/env python3
"""Exercise CI request planning, publishing, and invalidation gates."""

import itertools
import json
import re
import subprocess
import unittest
from typing import Any, cast

import ci
import preflight_stamp
import yaml
from ci_test_support import (
    BASE,
    CODE,
    DOCS_ONLY_CASES,
    EARLIER_HEAD,
    HEAD,
    INVENTORY,
    MERGE,
    PARENT,
    PREVIOUS,
    PULL,
    QUEUE_REF,
    ROOT,
    RUN,
    TREE,
    TRIGGERS,
    WORKFLOWS,
    dispatched,
    evaluate,
    execute_invalidator,
    execute_publisher,
    execute_script,
    good_needs,
    inventory_cases,
    job,
    near_docs_only_paths,
    node,
    pending,
    quick_push,
    quick_runs,
    script_for,
    starts_workflow,
    tree,
    validation,
    workflow,
)


class GateTests(unittest.TestCase):
    def test_plan_checks_mergeability_and_marks_only_full_requests_pending(
        self,
    ) -> None:
        for mergeable, profile in itertools.product(
            (True, False, None), ("rust", "full")
        ):
            with self.subTest(mergeable=mergeable, profile=profile):
                env = {"PR": "170", "HEAD": HEAD, "PROFILE": profile}
                pull = dict(PULL, mergeable=mergeable)
                result = execute_script("ci-request.yml", "plan", pull, env=env)
                pending = [(HEAD, "pending")] if profile == "full" else []
                if mergeable is not True:
                    self.assertIn("unmergeable", result["error"])
                    pending = []
                else:
                    self.assertEqual(result["outputs"]["merge"], MERGE)
                states = [(s["sha"], s["state"]) for s in result["statuses"]]
                self.assertEqual(states, pending)

    def test_superseded_request_ends_cancelled_not_failed(self) -> None:
        jobs = workflow("ci-request.yml")["jobs"]
        superseded = jobs["superseded"]
        self.assertEqual(set(superseded["needs"]), set(jobs) - {"superseded"})
        # Quick runs the Rust checks for every profile, `rust` included.
        self.assertEqual(jobs["quick"]["if"], "needs.plan.outputs.carried == ''")
        self.assertIn("github.event_name != 'merge_group'", superseded["if"])
        self.assertEqual(superseded["permissions"]["actions"], "write")
        env = {"PR": "170", "HEAD": HEAD}
        for label, pull, cancelled in (
            ("current head", PULL, []),
            ("moved head", dict(PULL, head={"sha": PREVIOUS}), [123]),
            ("closed", dict(PULL, state="closed"), [123]),
        ):
            with self.subTest(label):
                result = execute_script("ci-request.yml", "superseded", pull, env=env)
                self.assertEqual(result["cancels"], cancelled)

    def test_requested_plan_bases_gates_on_the_merges_first_parent(self) -> None:
        # PULL's base SHA predates what merged into base since its last push; the
        # gates must count only the PR's own changes in the tested merge (#919).
        for profile in ("native", "full"):
            with self.subTest(profile=profile):
                env = {"PR": "170", "HEAD": HEAD, "PROFILE": profile}
                result = execute_script("ci-request.yml", "plan", PULL, env=env)
                self.assertEqual(result["outputs"]["base"], PARENT)
                self.assertNotEqual(BASE, PARENT)
        orphan = {MERGE: {"parents": [], "commit": {"tree": {"sha": TREE}}}}
        env = {"PR": "170", "HEAD": HEAD, "PROFILE": "native"}
        world = {"commits": orphan}
        result = execute_script("ci-request.yml", "plan", PULL, env=env, world=world)
        self.assertIn("no first parent", result["error"])

    def test_checker_only_full_requests_skip_builds(self) -> None:
        checker = [
            {"filename": "tools/lint-ratchet.py"},
            {"filename": "tools/test-cleanup-checks.py"},
            {"filename": "tools/test-deep.py"},
            {"filename": "tools/test-gui.py"},
            {"filename": "tools/test-harness-inventory.py"},
            {"filename": "tools/test-sanitizers.py"},
            {"filename": "tools/test-sim-modes.py"},
            {"filename": "tools/test-sim-speed.py"},
            {"filename": "tools/test-simulation.py"},
            {"filename": "tools/test-threaded.py"},
            {"filename": "tools/test-worlds.py"},
            {"filename": "migration/clippy-debt.json"},
            {"filename": "migration/lints/clippy.toml"},
            {"filename": "docs/roadmap.md"},
            {"filename": "AGENTS.md"},
        ]
        renamed = {
            "filename": "tools/cleanup_contract.py",
            "previous_filename": "tools/ci.py",
        }
        for label, profile, files, expected in (
            ("checker only", "full", checker, "true"),
            (
                "checker rename",
                "full",
                [dict(renamed, previous_filename="tools/lint-policy.py")],
                "true",
            ),
            ("rename from a built file", "full", [renamed], "false"),
            (
                "rename into packaged docs",
                "full",
                [{"filename": "docs/fonts.md", "previous_filename": "docs/x.md"}],
                "false",
            ),
            ("root Markdown", "full", [{"filename": "README.md"}], "false"),
            ("packaged docs", "full", [{"filename": "docs/desync.md"}], "false"),
            (
                "other Markdown",
                "full",
                [{"filename": "media/baseset/OpenTTD-font.md"}],
                "false",
            ),
            (
                "workflow",
                "full",
                [*checker, {"filename": ".github/workflows/ci-request.yml"}],
                "false",
            ),
            ("other tool", "full", [{"filename": "tools/simulate.py"}], "false"),
            ("tested tool", "full", [{"filename": "tools/deep.py"}], "false"),
            (
                "test beside its tool",
                "full",
                [*checker, {"filename": "tools/simulation/worlds.py"}],
                "false",
            ),
            ("near miss", "full", [{"filename": "tools/lint-ratchet.pyc"}], "false"),
            ("nested", "full", [{"filename": "src/tools/lint-ratchet.py"}], "false"),
            ("source", "full", [{"filename": "src/rust/x.h"}], "false"),
            ("no filename", "full", [{}], "false"),
            ("no files", "full", [], "false"),
            ("missing list", "full", None, "false"),
            ("comparison cap", "full", [{"filename": "docs/a.md"}] * 300, "false"),
            ("rust profile", "rust", checker, "false"),
            ("merge base is not the first parent", "full", checker, "false"),
        ):
            with self.subTest(label):
                env = {"PR": "170", "HEAD": HEAD, "PROFILE": profile}
                data: dict[str, object] = {} if files is None else {"files": files}
                # An overlapping base advance can give a stale test merge another
                # best common ancestor; only the first parent's own diff counts.
                merge_base = HEAD if label.startswith("merge base") else PARENT
                data["merge_base_commit"] = {"sha": merge_base}
                compare = f"""async args => {{
                  if (args.basehead !== '{PARENT}...{MERGE}') throw new Error('basehead');
                  return {{data: {json.dumps(data)}}};
                }}"""
                result = execute_script(
                    "ci-request.yml", "plan", PULL, env=env, compare=compare
                )
                self.assertEqual(result["outputs"]["checker"], expected)
        for name in ("native", "platform"):
            condition = job("ci-request.yml", name)["if"]
            for value, expected in (("true", False), ("false", True)):
                outputs = {"profile": "full", "checker": value, "carried": ""}
                needs = {"plan": {"result": "success", "outputs": outputs}}
                self.assertEqual(evaluate(condition, needs=needs), expected)

    def test_inert_files_exclude_every_build_input(self) -> None:
        sources = [ROOT / "CMakeLists.txt", *sorted((ROOT / "cmake").glob("*.cmake"))]
        tracked = set(
            subprocess.check_output(
                ["git", "ls-files", "-z"], cwd=ROOT, text=True
            ).split("\0")
        ) - {""}
        built = {
            match
            for path in sources
            for match in re.findall(
                r"\$\{CMAKE_SOURCE_DIR\}/([^\s\"@)]+)", path.read_text()
            )
        } & tracked
        for name in ("README.md", "docs/fonts.md", "docs/obg_format.txt"):
            self.assertIn(name, built)
        self.assertIn("docs/openttd.6", built)
        blocks = []
        for filename, name in (
            ("ci-request.yml", "plan"),
            ("ci-invalidate.yml", "invalidate"),
            ("ci-policy.yml", "policy"),
        ):
            script = script_for(filename, name)
            start = script.index("// Docs-only files, which no build")
            blocks.append(
                script[start : script.index(");", script.index("const inert")) + 2]
            )
        # Indentation follows each script's nesting; the code itself must match.
        self.assertEqual(len({" ".join(block.split()) for block in blocks}), 1)
        expected = DOCS_ONLY_CASES
        paths = sorted(built | near_docs_only_paths() | set(expected))
        verdicts = cast(
            dict[str, bool],
            node(
                blocks[0]
                + f"\nconsole.log(JSON.stringify(Object.fromEntries({json.dumps(paths)}.map(p => [p, inert(p)]))));"
            ),
        )
        for path in built:
            self.assertFalse(verdicts[path], path)
        for path, verdict in expected.items():
            self.assertEqual(verdicts[path], verdict, path)
        # The hook's rule and the workflows' rule are one rule.
        for path, verdict in verdicts.items():
            self.assertEqual(verdict, preflight_stamp.inert(path), path)

    def test_a_docs_only_push_starts_no_heavy_workflow(self) -> None:
        # A push that starts these would take the pending slot of their
        # branch-wide concurrency group from a code push, then skip its builds.
        filters = []
        for filename in ("ci-build.yml", "rust-migration.yml"):
            # YAML reads the key `on` as the boolean true.
            push = cast(dict[Any, Any], workflow(filename))[True]["push"]
            self.assertNotIn("paths-ignore", push)
            filters.append(push["paths"])
        self.assertEqual(filters[0], filters[1])
        # The filter is the rule: a path starts them unless it is docs-only.
        for path in sorted(near_docs_only_paths() | set(DOCS_ONLY_CASES)):
            self.assertEqual(
                starts_workflow(filters[0], path), not preflight_stamp.inert(path), path
            )
        # A push starts them when any one of its files does: Markdown that a
        # build packages beside a docs-only file still validates.
        mixed = ("docs/fonts.md", "docs/skills/x/agents/openai.yaml")
        self.assertEqual(
            [starts_workflow(filters[0], path) for path in mixed], [True, False]
        )
        built = [
            pattern.removeprefix("docs/")
            for pattern in filters[0]
            if pattern.startswith("docs/") and "*" not in pattern
        ]
        self.assertEqual(built, list(preflight_stamp.BUILT_DOCS))

    def test_checker_only_publisher_needs_quick_and_marks_no_tree(self) -> None:
        def needs(quick: str) -> dict[str, dict[str, Any]]:
            result = good_needs()
            result["plan"]["outputs"]["checker"] = "true"
            result["quick"]["result"] = quick
            for name in ("native", "platform"):
                result[name] = {"result": "skipped", "outputs": {}}
            return result

        passed = execute_publisher(needs("success"), PULL)
        self.assertEqual([s["context"] for s in passed["statuses"]], [ci.CONTEXT])
        self.assertEqual(passed["statuses"][0]["state"], "success")
        self.assertFalse(passed["failures"])
        for outcome in ("failure", "skipped", "cancelled"):
            with self.subTest(outcome):
                failed = execute_publisher(needs(outcome), PULL)
                self.assertEqual(failed["statuses"][0]["state"], "failure")
        moved = dict(PULL, head={"sha": "c" * 40, "ref": "t3/branch"})
        self.assertEqual(
            execute_publisher(needs("success"), moved)["statuses"][0]["state"],
            "failure",
        )
        # Without the plan's checker output, skipped builds still fail.
        unmarked = needs("success")
        del unmarked["plan"]["outputs"]["checker"]
        self.assertEqual(
            execute_publisher(unmarked, PULL)["statuses"][0]["state"], "failure"
        )

    def test_privileged_jobs_run_only_for_protected_full_requests(self) -> None:
        plan = job("ci-request.yml", "plan")["if"]
        repo = {"repo": {"full_name": "fork"}}
        same = {"label": {"name": "ci:full"}, "pull_request": {"head": repo}}
        fork = dict(same, pull_request={"head": {"repo": {"full_name": "other"}}})
        dispatch, pull_request = "workflow_dispatch", "pull_request"
        queue = {"merge_group": {"base_ref": "refs/heads/rust-migration"}}
        other = {"merge_group": {"base_ref": "refs/heads/master"}}
        for event, ref, on_demand, payload, expected in (
            (dispatch, "refs/heads/rust-migration", "true", {}, True),
            (dispatch, "refs/heads/feature", "true", {}, False),
            ("merge_group", QUEUE_REF, "true", queue, True),
            ("merge_group", QUEUE_REF, "", queue, True),
            ("merge_group", QUEUE_REF, "true", other, False),
            (pull_request, "refs/pull/1/merge", "false", same, True),
            (pull_request, "refs/pull/1/merge", "true", same, False),
            (pull_request, "refs/pull/1/merge", "false", fork, False),
            (pull_request, "refs/pull/1/merge", "false", {**same, "label": {}}, False),
        ):
            github = {"event_name": event, "ref": ref, "event": payload}
            github["repository"] = "fork"
            variables = {"CI_ON_DEMAND": on_demand}
            with self.subTest(event=event, ref=ref, on_demand=on_demand):
                result = evaluate(plan, github=github, vars=variables)
                self.assertEqual(result, expected)
        publish = job("ci-request.yml", "publish")["if"]
        for event, result, profile, expected in (
            (dispatch, "success", "full", True),
            (dispatch, "success", "rust", False),
            (dispatch, "failure", "full", False),
            # A merge group publishes a failed plan, so the queue drops the PR at once.
            ("merge_group", "success", "full", True),
            ("merge_group", "failure", "", True),
            ("merge_group", "cancelled", "", True),
            ("merge_group", "skipped", "", False),
        ):
            needs = {"plan": {"result": result, "outputs": {"profile": profile}}}
            github = {"event_name": event}
            self.assertEqual(evaluate(publish, needs=needs, github=github), expected)

    def test_publisher_requires_every_job_and_the_unchanged_head(self) -> None:
        cases = [("success", good_needs(), PULL, False, "success")]
        cases.append(("superseded", good_needs(), PULL, True, None))
        for creator in (None, {}, {"login": "writer", "type": "User"}):
            # A writer's status naming this run does not make the request this run's.
            with self.subTest(creator=creator):
                result = execute_publisher(
                    good_needs(), PULL, latest=pending(creator=creator)
                )
                self.assertEqual(result["statuses"], [])
                self.assertTrue(result["failures"])
        for name in good_needs():
            for outcome in ("failure", "skipped", "cancelled", "timed_out", ""):
                needs = good_needs()
                needs[name]["result"] = outcome
                cases.append((f"{name} {outcome}", needs, PULL, False, "failure"))
        for name in ("quick", "native", "platform"):
            needs = good_needs()
            del needs[name]
            cases.append((f"missing {name}", needs, PULL, False, "failure"))
            if name != "quick":
                needs = good_needs()
                needs[name]["outputs"] = {}
                cases.append((f"unproved {name}", needs, PULL, False, "failure"))
        for change, expected in (
            ({"head": {"sha": "c" * 40}}, "failure"),
            ({"state": "closed"}, "failure"),
            ({"base": {"ref": "master", "sha": BASE}}, "failure"),
            # Base advances and pending mergeability keep exact-head validation.
            ({"base": {"ref": "rust-migration", "sha": "e" * 40}}, "success"),
            ({"merge_commit_sha": "e" * 40}, "success"),
            ({"mergeable": None}, "success"),
            ({"mergeable": False}, "success"),
        ):
            pull = dict(PULL, **change)
            cases.append((str(change), good_needs(), pull, False, expected))
        for label, needs, pull, superseded, expected in cases:
            with self.subTest(label):
                result = execute_publisher(needs, pull, superseded)
                if expected is None:
                    self.assertEqual(result["statuses"], [])
                    self.assertTrue(result["failures"])
                    continue
                full, *marker = result["statuses"]
                observed = (full["state"], full["sha"], full["context"])
                self.assertEqual(observed, (expected, HEAD, ci.CONTEXT))
                if expected == "success":
                    self.assertFalse(result["failures"])
                    tree = ("Validated tree", TREE, full["target_url"])
                    observed = [
                        (m["context"], m["description"], m["target_url"])
                        for m in marker
                    ]
                    self.assertEqual(observed, [tree])

    def test_status_writers_share_a_non_cancelling_per_pr_concurrency_group(
        self,
    ) -> None:
        groups = []
        for filename, name in (
            ("ci-request.yml", "plan"),
            ("ci-request.yml", "publish"),
            ("ci-invalidate.yml", "invalidate"),
        ):
            concurrency = job(filename, name)["concurrency"]
            self.assertIs(concurrency["cancel-in-progress"], False)
            # Every waiting writer runs in turn: the default keeps only the newest.
            self.assertEqual(concurrency["queue"], "max")
            # Dispatch inputs are strings; pull_request and workflow_run give numbers.
            event = {
                "pull_request": {"number": 170},
                "workflow_run": {"pull_requests": [{"number": 170}]},
            }
            for inputs in ({"pr": "170"}, {}):
                group = concurrency["group"]
                groups.append(
                    evaluate(
                        group,
                        interpolate=True,
                        inputs=inputs,
                        github={"event_name": "workflow_dispatch", "event": event},
                    )
                )
        self.assertEqual(groups, ["validation-status-170"] * 6)
        # The invalidator's lock and its step name the same PR.
        invalidate = job("ci-invalidate.yml", "invalidate")
        (step,) = invalidate["steps"]
        self.assertEqual(
            invalidate["concurrency"]["group"],
            "validation-status-" + step["env"]["PR"],
        )

    def test_invalidator_runs_from_quick_and_dispatch_not_pull_request_target(
        self,
    ) -> None:
        for path in sorted(WORKFLOWS.glob("*.yml")):
            with self.subTest(path.name):
                self.assertNotIn(
                    "pull_request_target", yaml.safe_load(path.read_text())[True]
                )
        triggers = cast(dict[Any, Any], workflow("ci-invalidate.yml"))[True]
        self.assertEqual(
            triggers["workflow_run"],
            {"workflows": [workflow("ci-quick.yml")["name"]], "types": ["requested"]},
        )
        condition = job("ci-invalidate.yml", "invalidate")["if"]
        protected = "refs/heads/rust-migration"
        for label, event_name, ref, quick_event, variable, expected in (
            ("PR push", "workflow_run", protected, "pull_request", "true", True),
            ("dispatch", "workflow_dispatch", protected, None, "true", True),
            ("base push", "workflow_run", protected, "push", "true", False),
            ("merge group", "workflow_run", protected, "merge_group", "true", False),
            (
                "dispatch on a PR branch",
                "workflow_dispatch",
                "refs/heads/x",
                None,
                "true",
                False,
            ),
            (
                "bootstrap window, push",
                "workflow_run",
                protected,
                "pull_request",
                "",
                False,
            ),
            (
                "bootstrap window, dispatch",
                "workflow_dispatch",
                protected,
                None,
                "",
                False,
            ),
        ):
            with self.subTest(label):
                event = {"workflow_run": {"event": quick_event}} if quick_event else {}
                github = {"event_name": event_name, "ref": ref, "event": event}
                vars = {"CI_ON_DEMAND": variable}
                self.assertEqual(
                    evaluate(condition, github=github, vars=vars), expected
                )

    def test_invalidation_only_marks_current_unvalidated_head_pending(self) -> None:
        moved = dict(PULL, head={"sha": "c" * 40, "ref": "t3/branch"})
        status = {"context": ci.CONTEXT}
        unmarked = [(HEAD, "pending", ci.CONTEXT)]
        cases: list[tuple[str, dict[str, Any], object, list[tuple[str, str, str]]]] = []
        for event_name, trigger in TRIGGERS.items():
            cases += [
                (f"{event_name}: no status", {"trigger": trigger}, None, unmarked),
                # A head keeps any status of a request or run, whenever it was written.
                *(
                    (
                        f"{event_name}: {state} {description}",
                        {"trigger": trigger},
                        dict(
                            status, state=state, description=description, updated_at=at
                        ),
                        [],
                    )
                    for state, description in (
                        ("pending", "Full validation requested for PR #170"),
                        ("success", "Passed"),
                        (
                            "failure",
                            "Required validation failed, skipped, or was cancelled",
                        ),
                    )
                    for at in ("2026-10-07T11:59:59Z", "2099-01-01T00:00:00Z")
                ),
                (
                    f"{event_name}: closed",
                    {"trigger": trigger, "pull": dict(PULL, state="closed")},
                    None,
                    [],
                ),
                (
                    f"{event_name}: other base",
                    {
                        "trigger": trigger,
                        "pull": dict(PULL, base={"sha": BASE, "ref": "main"}),
                    },
                    None,
                    [],
                ),
            ]
        cases += [
            # An older push's run arrived after the head moved on.
            ("late run", {"trigger": quick_push(), "pull": moved}, None, []),
            (
                "run of another head",
                {"trigger": quick_push(head_sha=PREVIOUS)},
                None,
                [],
            ),
            # A dispatch reads the current head, whatever it is.
            (
                "dispatch, moved head",
                {"trigger": dispatched(), "pull": moved},
                None,
                [("c" * 40, "pending", ci.CONTEXT)],
            ),
            # The PR comes from the event, whichever it names.
            ("run for PR 171", {"trigger": quick_push(171)}, None, unmarked),
            ("dispatch for PR 171", {"trigger": dispatched("171")}, None, unmarked),
            ("run naming no PR", {"trigger": quick_push(None)}, None, []),
            ("dispatch of no number", {"trigger": dispatched("170x")}, None, []),
            ("dispatch of zero", {"trigger": dispatched("0")}, None, []),
        ]
        for label, options, latest, expected in cases:
            with self.subTest(label):
                pull = options.pop("pull", PULL)
                statuses = execute_invalidator(pull, latest, **options)
                observed = [(s["sha"], s["state"], s["context"]) for s in statuses]
                self.assertEqual(observed, expected)

    def test_statuses_that_say_nothing_of_the_head_are_replaced(self) -> None:
        # Publish's failure when the PR's head moved during its run.
        moved = dict(PULL, head={"sha": "c" * 40, "ref": "t3/branch"})
        (failure,) = execute_publisher(good_needs(), moved)["statuses"]
        self.assertEqual(failure["sha"], HEAD)
        # The invalidator's own placeholder after a failed file lookup.
        (placeholder,) = execute_invalidator(
            PULL, env={"CI_MERGE_QUEUE": "true"}, files=None
        )
        self.assertEqual(placeholder["state"], "pending")
        code = [{"filename": "src/game.cpp"}]
        changed = [*code, {"filename": ".github/workflows/ci-request.yml"}]
        pending = ("pending", "Request full CI for this PR head before merge")
        for latest in (failure, placeholder):
            for event_name, trigger in TRIGGERS.items():
                for mode, files, expected in (
                    ("", code, pending),
                    ("true", code, ("success", ci.QUEUED)),
                    # A workflow change, or a lookup that fails again, stays pending.
                    ("true", changed, pending),
                    ("true", None, pending),
                ):
                    with self.subTest(
                        latest["description"], event=event_name, mode=mode, files=files
                    ):
                        statuses = execute_invalidator(
                            PULL,
                            latest,
                            trigger=trigger,
                            env={"CI_MERGE_QUEUE": mode},
                            files=files,
                        )
                        observed = [(s["state"], s["description"]) for s in statuses]
                        self.assertEqual(observed, [expected])
        # A failure of the run itself, and a request's pending status, stay.
        needs = good_needs()
        needs["native"]["result"] = "failure"
        (failed,) = execute_publisher(needs, PULL)["statuses"]
        requested = execute_script(
            "ci-request.yml",
            "plan",
            dict(PULL, number=170),
            env={"PR": "170", "HEAD": HEAD, "PROFILE": "full"},
        )["statuses"][0]
        for latest in (failed, requested, dict(failure, description="PR head changed")):
            with self.subTest("kept", description=latest["description"]):
                self.assertEqual(execute_invalidator(PULL, latest), [])

    def test_unchanged_non_markdown_tree_carries_the_previous_head_result(self) -> None:
        # The marker comes first: should the second write fail, the head has no
        # Full validation status yet, so the next run or dispatch carries again.
        carried = [
            (HEAD, "success", "Validated tree", RUN, BASE),
            (HEAD, "success", ci.CONTEXT, RUN, None),
        ]
        pending = [(HEAD, "pending", ci.CONTEXT, None, None)]
        good = {"runs": EARLIER_HEAD, "previous": validation(tree=BASE)}
        behind = "async () => ({data: {behind_by: 1}})"
        missing = "async () => { throw new Error('Not Found'); }"
        other = "7" * 40
        bad_runs = (None, "", "run", RUN + "/extra", RUN.replace("fork", "other"))
        cases: list[tuple[str, dict[str, Any], list[Any]]] = [
            (f"matching tree, {name}", {"trigger": trigger}, carried)
            for name, trigger in TRIGGERS.items()
        ]
        # The listing follows the PR's own head branch.
        other_branch = dict(PULL, head={"sha": HEAD, "ref": "t3/other"})
        cases.append(("another head branch", {"pull": other_branch}, carried))
        # The previous head is the newest other head that ran Quick, in any order.
        cases += [
            (
                "several earlier heads",
                {
                    "runs": quick_runs(
                        (30, other), (45, PREVIOUS), (50, HEAD), (40, other)
                    ),
                    "statuses": {other: []},
                },
                carried,
            ),
            (
                "an older head with the result",
                {
                    "runs": quick_runs((45, PREVIOUS), (50, HEAD), (46, other)),
                    "statuses": {other: []},
                },
                pending,
            ),
        ]
        for index in (0, 1):
            for creator in (None, {}, {"login": "writer", "type": "User"}):
                forged = validation(tree=BASE)
                forged[index] = dict(forged[index], creator=creator)
                cases.append(
                    (
                        f"untrusted status {index}: {creator}",
                        {"previous": forged},
                        pending,
                    )
                )
                # A newer untrusted status must not expose an older trusted result.
                cases.append(
                    (
                        f"untrusted over trusted {index}: {creator}",
                        {"previous": [forged[index], *validation(tree=BASE)]},
                        pending,
                    )
                )
        for label, change in (
            ("no earlier run", {"runs": quick_runs()}),
            ("only runs of the head", {"runs": quick_runs((41, HEAD), (42, HEAD))}),
            ("malformed earlier head", {"runs": quick_runs((41, "9"), (42, HEAD))}),
            ("run listing failure", {"runs": missing}),
            ("head behind base", {"compare": behind}),
            ("lookup failure", {"compare": missing}),
            ("no previous result", {"previous": []}),
            ("pending result", {"previous": validation("pending", tree=BASE)}),
            ("failed result", {"previous": validation("failure", tree=BASE)}),
            ("failed marker", {"previous": validation(marker="failure", tree=BASE)}),
            ("other marker run", {"previous": validation(marker_run="old", tree=BASE)}),
            ("marker not a tree", {"previous": validation(tree="tree")}),
            ("marker missing", {"previous": validation(tree=BASE)[:1]}),
            *(
                (
                    f"run {run}",
                    {"previous": validation(run=run, marker_run=run, tree=BASE)},
                )
                for run in bad_runs
            ),
        ):
            cases.append((label, change, pending))
        for label, change, expected in cases:
            with self.subTest(label):
                carry: dict[str, Any] = {
                    "trees": {BASE: INVENTORY, TREE: tree(CODE)},
                    **good,
                    **change,
                }
                pull = carry.pop("pull", PULL)
                statuses = execute_invalidator(pull, **carry)
                observed = [
                    (
                        s["sha"],
                        s["state"],
                        s["context"],
                        s.get("target_url"),
                        s["description"] if s["context"] == "Validated tree" else None,
                    )
                    for s in statuses
                ]
                self.assertEqual(observed, expected)
        # A head with a status of its own keeps it.
        own: dict[str, Any] = {"trees": {BASE: INVENTORY, TREE: tree(CODE)}, **good}
        for event_name, trigger in TRIGGERS.items():
            with self.subTest("own status", event=event_name):
                statuses = execute_invalidator(
                    PULL,
                    {"context": ci.CONTEXT, "state": "pending"},
                    trigger=trigger,
                    **own,
                )
                self.assertEqual(statuses, [])
        # A write that fails leaves no Full validation, so a dispatch completes the carry.
        for rejected in ([0], [1]):
            with self.subTest("failed write", rejected=rejected):
                written = execute_invalidator(PULL, rejected=rejected, **own)
                latest = next((s for s in written if s["context"] == ci.CONTEXT), None)
                self.assertIsNone(latest)
                statuses = execute_invalidator(
                    PULL, latest, trigger=dispatched(), **own
                )
                self.assertEqual(
                    [s["context"] for s in statuses], ["Validated tree", ci.CONTEXT]
                )

    def test_carry_and_post_merge_refresh_share_the_inventory_rule(self) -> None:
        for after, expected in inventory_cases():
            for incomplete_side in (False, True):
                left, right = (
                    (after, INVENTORY) if incomplete_side else (INVENTORY, after)
                )
                with self.subTest(after=after, incomplete_side=incomplete_side):
                    statuses = execute_invalidator(
                        PULL,
                        runs=EARLIER_HEAD,
                        previous=validation(tree=BASE),
                        trees={BASE: left, TREE: right},
                    )
                    state = "success" if expected == "false" else "pending"
                    self.assertEqual(statuses[0]["state"], state)

    def test_write_jobs_never_check_out_or_run_candidate_code(self) -> None:
        # Structure is the behavior here: pull_request_target and workflow_run jobs,
        # and every job granted a write permission, execute only the github-script
        # body of the protected definition.
        privileged = []
        for path in sorted(WORKFLOWS.glob("*.yml")):
            definition = yaml.safe_load(path.read_text())
            triggers = definition[True]
            untrusted = isinstance(triggers, dict) and bool(
                {"pull_request_target", "workflow_run"} & set(triggers)
            )
            for name, body in definition["jobs"].items():
                permissions = body.get("permissions", definition.get("permissions", {}))
                writes = permissions == "write-all" or (
                    isinstance(permissions, dict) and "write" in permissions.values()
                )
                if not (writes or untrusted):
                    continue
                privileged.append((path.name, name))
                with self.subTest(workflow=path.name, job=name):
                    self.assertNotIn("uses", body)
                    for step in body["steps"]:
                        self.assertNotIn("run", step)
                        self.assertRegex(step["uses"], r"^actions/github-script@")
        self.assertIn(("ci-invalidate.yml", "invalidate"), privileged)


if __name__ == "__main__":
    unittest.main()
