#!/usr/bin/env python3
"""Exercise ci-policy.yml decisions and docs-only path classification."""

import contextlib
import itertools
import json
import os
import re
import subprocess
import tempfile
import tomllib
import unittest
from collections.abc import Callable, Generator
from pathlib import Path
from typing import Any, cast

import quick_workflow
import stacked_base
import yaml
from ci_test_support import (
    BASE,
    HEAD,
    INVENTORY,
    MERGE,
    ON_DEMAND,
    PULL,
    PUSHED,
    QUEUE_MODE,
    ROOT,
    RUN,
    TREE,
    entry,
    evaluate,
    inventory_cases,
    job,
    run_policy,
    runs,
    tree,
    validation,
    workflow,
)

import migration


class PolicyTests(unittest.TestCase):
    def test_platform_matrix_matches_profile_and_cadence(self) -> None:
        jobs = workflow("ci-build.yml")["jobs"]
        # A direct dispatch is the cadence; controller dispatches carry a checkout.
        dispatch = "workflow_dispatch"
        all_linux, x64 = ["clang", "sdl2", "dedicated"], ["x64"]
        for profile, checkout, event, heavy, covered, linux, windows, rust32 in (
            ("full", "merge", dispatch, "", "", all_linux, x64, True),
            # Native adds Clang and the 32-bit Rust job (#904), and Dedicated and Windows on
            # free runners (#1573), before the queue.
            ("native", "merge", dispatch, "", "", all_linux, x64, True),
            ("platform", "merge", dispatch, "", "", all_linux, x64, True),
            ("", "", dispatch, "", "", [], x64, False),
            # A covered push refreshes every cached flavour Full restores and tests nothing.
            ("", "", "push", "false", "true", all_linux, x64, False),
            ("", "", "push", "true", "", all_linux, x64, True),
            ("", "", "pull_request", "true", "", ["sdl2"], x64, False),
        ):
            contexts: dict[str, Any] = {
                "inputs": {"checkout-ref": checkout, "profile": profile},
                "github": {"event_name": event},
                "needs": {
                    "policy": {"outputs": {"heavy": heavy, "covered": covered}},
                },
            }
            with self.subTest(profile=profile, event=event, covered=covered):
                for name, axis, expected in (
                    ("linux", "flavour", linux),
                    ("windows", "arch", windows),
                ):
                    body = jobs[name]
                    matrix = body["strategy"]["matrix"][axis]
                    selected = (
                        (
                            matrix
                            if isinstance(matrix, list)
                            else evaluate(matrix, **contexts)
                        )
                        if evaluate(body["if"], **contexts)
                        else []
                    )
                    self.assertEqual(selected, expected)
                self.assertEqual(evaluate(jobs["rust-32bit"]["if"], **contexts), rust32)

    def test_only_native_runs_windows_on_the_free_runner(self) -> None:
        """Native builds Windows on GitHub's free runner; every other caller keeps
        CI_WINDOWS_HEAVY, the paid runner the user chose (#1573, ADR 0008)."""
        free = workflow("ci-build.yml")["jobs"]["windows"]["with"]["free-runner"]
        runner = workflow("ci-windows.yml")["jobs"]["windows"]["runs-on"]
        paid = "blacksmith-4vcpu-windows-2025"
        for profile, checkout, expected in (
            ("native", "merge", "windows-2022"),
            ("platform", "merge", paid),
            ("full", "merge", paid),
            ("", "", paid),
        ):
            with self.subTest(profile=profile):
                chosen = evaluate(
                    free, inputs={"profile": profile, "checkout-ref": checkout}
                )
                self.assertEqual(
                    evaluate(
                        runner,
                        inputs={"free-runner": chosen},
                        vars={"CI_WINDOWS_HEAVY": paid},
                    ),
                    expected,
                )

    def test_the_paid_windows_runner_leaves_the_windows_crate_out(self) -> None:
        """The tests of openttd-gui compile the core a second time, which the paid
        runner must not pay for (#1588, ADR 0008); native's free runner checks it,
        in a job of its own beside the build (#1661)."""
        commands = {}
        for name in ("windows", "rust"):
            (step,) = (
                step
                for step in job("ci-windows.yml", name)["steps"]
                if step.get("name") == "Rust checks for actual selected target"
            )
            commands[name] = step
        paid, free = commands["windows"], commands["rust"]
        self.assertEqual(paid["env"]["LEFT_OUT"], "--exclude openttd-gui")
        # Cargo rejects --features openttd-gui/freetype when --exclude openttd-gui deselects
        # openttd-gui, so the paid runner enables openttd-kernels/freetype directly (#1517).
        self.assertEqual(
            paid["run"]
            .replace(" $LEFT_OUT ", " ")
            .replace("openttd-kernels/freetype", "openttd-gui/freetype"),
            free["run"],
            "same commands",
        )
        self.assertNotIn("LEFT_OUT", free["run"])
        self.assertNotIn("if", free)
        for command in ("clippy", "test"):
            self.assertIn(f"cargo {command} --workspace $LEFT_OUT ", paid["run"])
        rust = job("ci-windows.yml", "rust")
        self.assertEqual(rust["runs-on"], "windows-2022")
        for cache_only in (False, True):
            for chosen in (False, True):
                inputs = {"free-runner": chosen, "cache-only": cache_only}
                ran = tuple(
                    bool(evaluate(body["if"], inputs=inputs)) for body in (rust, paid)
                )
                # Exactly one job checks Rust on a test run, none on a cache refresh.
                expected = (False, False) if cache_only else (chosen, not chosen)
                self.assertEqual(ran, expected, (cache_only, chosen))

    def test_quick_names_the_tests_a_passing_file_skipped(self) -> None:
        """A test file that skips for want of a tool passes, so its line says how
        many tests did not run (#1471), and Quick installs those tools."""
        steps = job("ci-quick.yml", "python")["steps"]
        (packages,) = (
            step["with"]["packages"]
            for step in steps
            if step.get("uses") == "./.github/actions/apt-install"
        )
        self.assertEqual(set(packages.split()), {"valgrind", "ccache"})
        (run,) = (
            step["run"]
            for step in steps
            if step.get("run", "").strip() == quick_workflow.TOOL_TESTS.strip()
        )
        suite = """import unittest
class Tests(unittest.TestCase):
    def test_run(self): pass
    @unittest.skipIf({skip}, "no tool")
    def test_one(self): pass
    @unittest.skipIf({skip}, "no tool")
    def test_two(self): pass
unittest.main()
"""
        with tempfile.TemporaryDirectory() as directory:
            tools = Path(directory) / "tools"
            tools.mkdir()
            for name, skip in (("all", False), ("some", True)):
                (tools / f"test-{name}.py").write_text(suite.format(skip=skip))
            result = subprocess.run(
                ["bash", "-c", run], cwd=directory, capture_output=True, text=True
            )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertRegex(result.stdout, r"(?m)^PASS +[\d.]+s tools/test-all\.py$")
        self.assertRegex(
            result.stdout, r"(?m)^PASS +[\d.]+s tools/test-some\.py \(2 skipped\)$"
        )

    def test_quick_validation_needs_every_other_quick_job(self) -> None:
        """The required check reports the split jobs, so a job added later
        cannot be left out of it (#1063)."""
        jobs = workflow("ci-quick.yml")["jobs"]
        self.assertEqual(jobs["quick"]["name"], "Quick validation")
        toolchain = tomllib.loads((migration.ROOT / "rust-toolchain.toml").read_text())
        components = set(toolchain["toolchain"]["components"])
        self.assertEqual(set(jobs["quick"]["needs"]), set(jobs) - {"quick"})
        for name, body in jobs.items():
            if name != "quick":
                self.assertNotIn("needs", body, name)
                # Each job keys its own uv cache on Quick's own pins (#940).
                (uv,) = (s for s in body["steps"] if "setup-uv" in s.get("uses", ""))
                self.assertEqual(uv["with"]["cache-suffix"], name)
                # Each installs every component rust-toolchain.toml names. Without
                # one, each cargo call downloads it, and parallel ones collide (#1661).
                (rust,) = (
                    s
                    for s in body["steps"]
                    if s.get("name") == "Install pinned Rust compiler"
                )
                named = re.search(r"--component (\S+)", rust["run"])
                assert named, name
                self.assertLessEqual(components, set(named[1].split(",")), name)

    def test_quick_validation_fails_unless_every_job_succeeded(self) -> None:
        """A skipped required check passes, so the reporting job always runs
        and its one step fails on any other result (#1063)."""
        body = job("ci-quick.yml", "quick")
        (step,) = body["steps"]
        needed = body["needs"]
        contexts: dict[str, Any] = {"inputs": {"checkout-ref": MERGE}, "github": {}}
        for failed, result in itertools.product(
            needed, ("failure", "cancelled", "skipped", "success")
        ):
            needs = {
                name: {"result": result if name == failed else "success"}
                for name in needed
            }
            with self.subTest(job=failed, result=result):
                # always(): the job runs whatever the others did.
                self.assertTrue(evaluate(body["if"], needs=needs, **contexts))
                runs = evaluate(step["if"], needs=needs, **contexts)
                self.assertEqual(runs, result != "success")
                if not runs:
                    continue
                # The step that runs fails the job, as its own shell exits.
                results = evaluate(
                    step["env"]["RESULTS"], interpolate=True, needs=needs, **contexts
                )
                done = subprocess.run(
                    [
                        "bash",
                        "--noprofile",
                        "--norc",
                        "-eo",
                        "pipefail",
                        "-c",
                        step["run"],
                    ],
                    env=dict(os.environ, RESULTS=str(results)),
                    capture_output=True,
                    text=True,
                    check=False,
                )
                self.assertNotEqual(done.returncode, 0)
                self.assertIn(f"{result}", done.stdout)

    def test_rust_audit_is_gated_on_manifest_or_lockfile_changes(self) -> None:
        """The pinned cargo-audit release skips PR/queue runs when Cargo
        manifests and Cargo.lock are unchanged, and still runs on push or
        manifest edits."""
        steps = job("ci-quick.yml", "rust")["steps"]
        (gate,) = (
            s
            for s in steps
            if s.get("name") == "Check whether Rust dependencies changed"
        )
        (audit,) = (s for s in steps if s.get("name") == "Audit Rust dependencies")
        self.assertEqual(gate.get("id"), "rust-deps")
        audit_run = audit["run"]
        self.assertRegex(audit_run, r'sha256="[0-9a-f]{64}"')
        self.assertIn("sha256sum -c -", audit_run)
        self.assertIn("--file ./Cargo.lock", audit_run)
        self.assertTrue(
            evaluate(audit["if"], steps={"rust-deps": {"outputs": {"needed": "true"}}})
        )
        self.assertFalse(
            evaluate(audit["if"], steps={"rust-deps": {"outputs": {"needed": "false"}}})
        )
        with tempfile.TemporaryDirectory() as directory:
            repo = Path(directory)
            git_env = {
                **os.environ,
                "GIT_AUTHOR_NAME": "t",
                "GIT_AUTHOR_EMAIL": "t@example.com",
                "GIT_COMMITTER_NAME": "t",
                "GIT_COMMITTER_EMAIL": "t@example.com",
            }
            for cmd in (
                ["git", "init", "-q"],
                ["git", "checkout", "-q", "-b", "main"],
            ):
                subprocess.run(cmd, cwd=repo, env=git_env, check=True)
            (repo / "Cargo.toml").write_text("[workspace]\n")
            (repo / "Cargo.lock").write_text("version = 4\n")
            (repo / "rust/core").mkdir(parents=True)
            (repo / "rust/core/Cargo.toml").write_text("[package]\nname = 'core'\n")
            (repo / "rust/core/lib.rs").write_text("pub fn f() {}\n")
            subprocess.run(["git", "add", "."], cwd=repo, env=git_env, check=True)
            subprocess.run(
                ["git", "commit", "-q", "-m", "base"], cwd=repo, env=git_env, check=True
            )
            base = subprocess.check_output(
                ["git", "rev-parse", "HEAD"], cwd=repo, text=True
            ).strip()

            def run_gate(event: str, base_ref: str) -> str:
                out_file = repo / "github_output"
                out_file.write_text("")
                done = subprocess.run(
                    [
                        "bash",
                        "--noprofile",
                        "--norc",
                        "-eo",
                        "pipefail",
                        "-c",
                        gate["run"],
                    ],
                    cwd=repo,
                    env={
                        **git_env,
                        "BASE_REF": base_ref,
                        "GITHUB_EVENT_NAME": event,
                        "GITHUB_OUTPUT": str(out_file),
                    },
                    capture_output=True,
                    text=True,
                    check=True,
                )
                self.assertEqual(done.returncode, 0)
                return out_file.read_text().strip()

            (repo / "rust/core/lib.rs").write_text("pub fn f() -> u32 { 1 }\n")
            subprocess.run(
                ["git", "commit", "-qam", "rust only"],
                cwd=repo,
                env=git_env,
                check=True,
            )
            self.assertEqual(run_gate("pull_request", base), "needed=false")
            self.assertEqual(run_gate("merge_group", base), "needed=false")
            self.assertEqual(run_gate("push", base), "needed=true")
            self.assertEqual(run_gate("pull_request", ""), "needed=true")

            (repo / "rust/core/Cargo.toml").write_text(
                "[package]\nname = 'core'\nversion = '0.2.0'\n"
            )
            subprocess.run(
                ["git", "commit", "-qam", "member manifest"],
                cwd=repo,
                env=git_env,
                check=True,
            )
            self.assertEqual(run_gate("pull_request", base), "needed=true")

            subprocess.run(
                ["git", "reset", "-q", "--hard", "HEAD~1"],
                cwd=repo,
                env=git_env,
                check=True,
            )
            (repo / "Cargo.lock").write_text("version = 4\n# changed\n")
            subprocess.run(
                ["git", "commit", "-qam", "lockfile"], cwd=repo, env=git_env, check=True
            )
            self.assertEqual(run_gate("pull_request", base), "needed=true")

    def test_semantic_subset_requires_the_protected_cadence(self) -> None:
        jobs = workflow("ci-build.yml")["jobs"]
        for event, checkout, branch, expected in (
            ("workflow_dispatch", "", "rust-migration", True),
            ("workflow_dispatch", "merge", "rust-migration", False),
            ("workflow_dispatch", "", "feature", False),
            ("pull_request", "", "feature", False),
            ("push", "", "rust-migration", False),
        ):
            self.assertEqual(
                evaluate(
                    jobs["platform-reference"]["if"],
                    inputs={"checkout-ref": checkout},
                    github={"event_name": event, "ref": "refs/heads/" + branch},
                ),
                expected,
            )
        for name, matrix, selected in (("windows", {"arch": "x64"}, True),):
            for result in ("success", "failure", "skipped"):
                self.assertEqual(
                    evaluate(
                        jobs[name]["with"]["semantic-subset"],
                        matrix=matrix,
                        needs={"platform-reference": {"result": result}},
                    ),
                    selected and result == "success",
                )

    def test_platform_cache_refresh_is_only_a_covered_protected_push(self) -> None:
        build = workflow("ci-build.yml")["jobs"]
        protected = "refs/heads/rust-migration"
        for name in ("linux", "windows"):
            # A covered push runs the cached builds only to refresh their caches.
            outputs = {"heavy": "false", "covered": "true"}
            runs_covered = evaluate(
                build[name]["if"],
                inputs={"checkout-ref": "", "profile": ""},
                needs={
                    "policy": {"result": "success", "outputs": outputs},
                },
                github={"event_name": "push"},
            )
            self.assertTrue(runs_covered, name)
            for checkout, event, ref, covered, expected in (
                ("", "push", protected, "true", True),
                ("merge", "push", protected, "true", False),
                ("", "pull_request", protected, "true", False),
                ("", "push", "refs/heads/master", "true", False),
                ("", "push", protected, "false", False),
            ):
                result = evaluate(
                    build[name]["with"]["cache-only"],
                    inputs={"checkout-ref": checkout},
                    github={"event_name": event, "ref": ref},
                    needs={"policy": {"outputs": {"covered": covered}}},
                )
                self.assertEqual(result, expected)

    def test_a_covered_push_refreshes_no_cache_the_queue_saved(self) -> None:
        """With CI_QUEUE_SAVES_CACHES the queue's run saves the paid jobs' compiler
        caches under the commit the queue pushes. The native job of that push
        refreshes nothing once it finds the entry itself; a save that failed
        leaves none (#896)."""
        protected = "refs/heads/rust-migration"
        queued = "refs/heads/gh-readonly-queue/rust-migration/pr-1-x"
        native = {
            step["name"]: step["if"]
            for step in job("rust-migration.yml", "build")["steps"]
            if "name" in step and "if" in step
        }
        tools = "Build native Rust generators without the game"
        verify = "Compare original and migration builds"
        refresh = "Refresh compiler caches for an already validated merged tree"
        save = "Save bounded protected-branch compiler caches"
        for label, event, ref, checkout, covered, variable, hit, expected in (
            # The entry of this commit, for these compilers, was restored.
            (
                "covered push, saved",
                "push",
                protected,
                "",
                "true",
                "true",
                "true",
                set(),
            ),
            # A restore-key match is an older commit's entry, and a failed or
            # evicted save leaves none: both refresh and save as before.
            (
                "covered push, older entry",
                "push",
                protected,
                "",
                "true",
                "true",
                "false",
                {tools, refresh, save},
            ),
            (
                "covered push, no entry",
                "push",
                protected,
                "",
                "true",
                "true",
                "",
                {tools, refresh, save},
            ),
            (
                "covered push, variable unset",
                "push",
                protected,
                "",
                "true",
                "",
                "",
                {tools, refresh, save},
            ),
            # An entry saved before the variable was unset still hits; with the
            # variable unset the push does what it did before.
            (
                "covered push, saved, variable unset",
                "push",
                protected,
                "",
                "true",
                "",
                "true",
                {tools, refresh, save},
            ),
            # A rerun of an uncovered push finds its own entry and validates again.
            (
                "uncovered push, own entry",
                "push",
                protected,
                "",
                "",
                "true",
                "true",
                {tools, verify, save},
            ),
            (
                "uncovered push",
                "push",
                protected,
                "",
                "",
                "",
                "",
                {tools, verify, save},
            ),
            (
                "queue run",
                "merge_group",
                queued,
                "group",
                "",
                "true",
                "false",
                {tools, verify, save},
            ),
            (
                "queue run, variable unset",
                "merge_group",
                queued,
                "group",
                "",
                "",
                "false",
                {tools, verify},
            ),
            (
                "requested run",
                "workflow_dispatch",
                protected,
                "merge",
                "",
                "true",
                "false",
                {tools, verify},
            ),
        ):
            ran = {
                name
                for name in (tools, verify, refresh, save)
                if evaluate(
                    native[name],
                    inputs={"checkout-ref": checkout},
                    github={"event_name": event, "ref": ref},
                    needs={"policy": {"outputs": {"covered": covered}}},
                    vars={"CI_QUEUE_SAVES_CACHES": variable},
                    steps={"cache": {"outputs": {"hit": hit}}},
                )
            }
            self.assertEqual(ran, expected, label)
        # The hit is the restore's own exact match, on the key the save writes, and
        # the save looks its own entry up under that key.
        action = yaml.safe_load(
            (ROOT / ".github/actions/native-cache/action.yml").read_text()
        )
        restored, confirmed = [
            step
            for step in action["runs"]["steps"]
            if step.get("uses") == "actions/cache/restore@v4"
        ]
        (saved,) = [
            step
            for step in action["runs"]["steps"]
            if step.get("uses") == "actions/cache/save@v4"
        ]
        hit = "${{ steps." + restored["id"] + ".outputs.cache-hit }}"
        self.assertEqual(action["outputs"]["hit"]["value"], hit)
        self.assertEqual(restored["with"]["path"], saved["with"]["path"])
        self.assertEqual(
            restored["with"]["key"].replace("steps.identity.outputs", "inputs"),
            saved["with"]["key"],
        )
        self.assertEqual(confirmed["with"], saved["with"] | {"lookup-only": True})
        self.assertEqual(confirmed["if"], saved["if"])
        self.assertGreater(
            action["runs"]["steps"].index(confirmed),
            action["runs"]["steps"].index(saved),
        )
        self.assertEqual(
            action["outputs"]["saved"]["value"],
            "${{ steps." + confirmed["id"] + ".outputs.cache-hit }}",
        )

        # Windows: only a protected push or, with the variable, the queue's run saves.
        windows = {
            step["name"]: step
            for step in job("ci-windows.yml", "windows")["steps"]
            if "name" in step
        }
        self.assertEqual(
            windows["Save compiler cache"]["with"]["key"],
            "${{ steps.compiler-cache.outputs.cache-primary-key }}",
        )
        found = windows["Look up the saved compiler cache"]
        self.assertEqual(
            found["with"],
            windows["Save compiler cache"]["with"] | {"lookup-only": True},
        )
        for event, variable, expected in (
            ("merge_group", "true", True),
            ("merge_group", "", False),
            ("push", "true", False),
        ):
            looks = evaluate(
                found["if"],
                github={"event_name": event},
                vars={"CI_QUEUE_SAVES_CACHES": variable},
            )
            self.assertEqual(looks, expected, (event, variable))
        for name in ("Save compiler cache", "Trim compiler cache"):
            # A native run on the free runner saves to GitHub's cache, which no paid
            # run reads (#1573).
            for event, ref, variable, free, expected in (
                ("push", protected, "", False, True),
                ("merge_group", queued, "true", False, True),
                ("merge_group", queued, "", False, False),
                ("workflow_dispatch", protected, "true", False, False),
                ("pull_request", "refs/pull/1/merge", "true", False, False),
                ("workflow_dispatch", protected, "", True, True),
            ):
                saves_cache = evaluate(
                    windows[name]["if"],
                    github={"event_name": event, "ref": ref},
                    vars={"CI_QUEUE_SAVES_CACHES": variable},
                    inputs={"free-runner": free},
                    steps={"compiler-cache": {"outputs": {"cache-hit": ""}}},
                )
                self.assertEqual(
                    bool(saves_cache), expected, (name, event, variable, free)
                )

    def test_a_push_the_queue_confirmed_saved_starts_no_paid_runner(self) -> None:
        """The queue's run confirms each save it finds again with a named step, and the
        push of its commit starts neither paid job; any doubt starts them (#896)."""
        steps = {}
        for output, filename, name, step_name, lookup in (
            (
                "native-saved",
                "rust-migration.yml",
                "build",
                "Confirm the saved native compiler caches",
                {"save-caches": "saved"},
            ),
            (
                "windows-saved",
                "ci-windows.yml",
                "windows",
                "Confirm the saved Windows compiler cache",
                {"saved-cache": "cache-hit"},
            ),
        ):
            steps[output] = step_name
            names = [step.get("id") for step in job(filename, name)["steps"]]
            (confirm,) = [
                step
                for step in job(filename, name)["steps"]
                if step.get("name") == step_name
            ]
            ((source, key),) = lookup.items()
            self.assertIn(source, names)
            for hit, expected in (("true", True), ("false", False), ("", False)):
                self.assertEqual(
                    evaluate(confirm["if"], steps={source: {"outputs": {key: hit}}}),
                    expected,
                    (output, hit),
                )

        def confirmed(
            conclusion: str = "success", head: str = PUSHED
        ) -> list[dict[str, Any]]:
            return [{"head_sha": head, "steps": None}] + [
                {"head_sha": head, "steps": [{"name": name, "conclusion": conclusion}]}
                for name in steps.values()
            ]

        saves = {**QUEUE_MODE, "CI_QUEUE_SAVES_CACHES": "true"}
        both = dict.fromkeys(steps, "true")
        for label, variables, jobs, expected in (
            ("confirmed", saves, confirmed(), both),
            ("one", saves, confirmed()[:2], {"native-saved": "true"}),
            ("skipped", saves, confirmed("skipped"), {}),
            # A carried result names a run that saved under another commit.
            ("another commit's run", saves, confirmed(head=HEAD), {}),
            ("no steps", saves, [], {}),
            ("lookup failed", saves, None, {}),
            ("variable unset", QUEUE_MODE, confirmed(), {}),
        ):
            result = run_policy(
                variables=variables,
                files=[{"filename": "src/code.cpp"}],
                statuses={PUSHED: validation()},
                jobs=jobs,
            )
            covered = {"heavy": "false", "covered": "true"}
            self.assertEqual(result["outputs"], covered | expected, label)

        policy = workflow("ci-policy.yml")
        # PyYAML reads the `on:` key as True.
        exported = cast(dict[Any, Any], policy)[True]["workflow_call"]["outputs"]
        for output in steps:
            self.assertEqual(
                exported[output]["value"], "${{ jobs.policy.outputs." + output + " }}"
            )
            self.assertEqual(
                policy["jobs"]["policy"]["outputs"][output],
                "${{ steps.policy.outputs." + output + " }}",
            )
        # Reading a run's jobs needs this in the policy and in each workflow calling it.
        for filename in (
            "ci-policy.yml",
            "ci-build.yml",
            "rust-migration.yml",
            "ci-request.yml",
        ):
            self.assertEqual(workflow(filename)["permissions"]["actions"], "read")

        build = workflow("ci-build.yml")["jobs"]
        native = job("rust-migration.yml", "build")
        for heavy, covered_push, saved, expected in (
            ("false", "true", "true", False),
            ("false", "true", "", True),
            ("true", "", "", True),
        ):
            needs: dict[str, Any] = {
                "policy": {
                    "outputs": {"heavy": heavy, "covered": covered_push}
                    | dict.fromkeys(steps, saved)
                },
            }
            for body in (native, build["windows"]):
                self.assertEqual(
                    evaluate(
                        body["if"],
                        inputs={"checkout-ref": "", "profile": ""},
                        needs=needs,
                        github={"event_name": "push"},
                    ),
                    expected,
                    (heavy, saved, body["name"] if "name" in body else "native"),
                )

    def recorded_commands(
        self,
        name: str,
        selected: tuple[str, ...],
        commands: tuple[str, ...],
        variables: dict[str, str],
    ) -> list[list[str]]:
        """Run the selected steps of a platform's job on stubs of `commands`, with
        W: as github.workspace: each call's step time limit, CARGO_TARGET_DIR, CARGO_BUILD_TARGET and command line."""
        recorder = """#!/bin/sh
printf '%s|%s|%s|%s\\n' "$STEP" "$CARGO_TARGET_DIR" "$CARGO_BUILD_TARGET" "$(basename "$0") $*" >> "$LOG"
"""
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            stubs, log = root / "stubs", root / "log"
            for folder in (stubs, root / "build"):
                folder.mkdir()
            for command in commands:
                (stubs / command).write_text(recorder)
                (stubs / command).chmod(0o755)
            for step in job(f"ci-{name}.yml", name)["steps"]:
                if step.get("name") not in selected:
                    continue
                self.assertTrue(runs(step, False, {}), step["name"])
                environment = {
                    key: cast(
                        str,
                        evaluate(value, interpolate=True, github={"workspace": "W:"}),
                    )
                    for key, value in step.get("env", {}).items()
                }
                subprocess.run(
                    ["bash", "--noprofile", "--norc", "-eo", "pipefail"],
                    input=step["run"],
                    text=True,
                    cwd=root,
                    check=True,
                    env={
                        "PATH": f"{stubs}:{os.environ['PATH']}",
                        "LOG": str(log),
                        "STEP": str(step.get("timeout-minutes", "")),
                    }
                    | variables
                    | environment,
                )
            return [line.split("|", 3) for line in log.read_text().splitlines()]

    def test_cache_refresh_skips_exactly_the_test_and_evidence_steps(self) -> None:
        windows = {
            "Rust checks for actual selected target",
            "Test",
            "Decide whether the build rules changed",
            "Fresh Rust native generators",
            "Validate refusals and actual archive freshness",
            "Retain native Windows Rust and test evidence",
        }
        linux = {
            "Test",
            "Rust tests of the libcurl client",
            "Rust tests of font and text-layout libraries",
            "Dump of a crashed server",
        }
        for filename, name, skipped in (
            ("ci-linux.yml", "linux", linux),
            ("ci-windows.yml", "windows", windows),
        ):
            steps = job(filename, name)["steps"]
            outputs = {step["id"]: {"outputs": {}} for step in steps if "id" in step}
            observed = {
                step.get("name")
                for step in steps
                if runs(step, False, outputs) and not runs(step, True, outputs)
            }
            self.assertEqual(observed, skipped, filename)
        linux_job = job("ci-linux.yml", "linux")
        self.assertNotIn("if", linux_job)
        by_name = {step.get("name"): step for step in linux_job["steps"]}
        self.assertNotIn("if", by_name["Restore compiler cache"])
        self.assertNotIn("clang", by_name["Build"]["run"])
        for step_name in ("Trim compiler cache", "Save compiler cache"):
            predicate = by_name[step_name]["if"]
            self.assertNotIn("clang", predicate)
            for compiler in ("clang", "gcc"):
                self.assertTrue(
                    evaluate(
                        predicate,
                        inputs={"compiler": compiler},
                        github={
                            "event_name": "push",
                            "ref": "refs/heads/rust-migration",
                        },
                        steps={"compiler-cache": {"outputs": {"cache-hit": "false"}}},
                    )
                )

    def test_dedicated_runs_the_libcurl_clients_tests_and_needs_one(self) -> None:
        """No job ran the five tests that only the `curl` feature builds (#1576)."""
        steps = {s.get("name"): s for s in job("ci-linux.yml", "linux")["steps"]}
        step = steps["Rust tests of the libcurl client"]
        calls = workflow("ci-build.yml")["jobs"]["linux"]["with"]
        for flavour, cache_only, expected in (
            ("dedicated", False, True),
            ("dedicated", True, False),
            ("sdl2", False, False),
            ("clang", False, False),
        ):
            with self.subTest(flavour=flavour, cache_only=cache_only):
                given = evaluate(
                    calls["extra-cmake-parameters"],
                    interpolate=True,
                    matrix={"flavour": flavour},
                )
                inputs = {"cache-only": cache_only, "extra-cmake-parameters": given}
                self.assertEqual(evaluate(step["if"], inputs=inputs), expected)
        for said, code, passes in (
            ("test result: ok. 5 passed; 0 failed", 0, True),
            ("test result: ok. 0 passed; 0 failed", 0, False),
            ("test result: ok. 5 passed; 0 failed", 1, False),
        ):
            with (
                self.subTest(said=said, code=code),
                tempfile.TemporaryDirectory() as directory,
            ):
                cargo = Path(directory) / "cargo"
                cargo.write_text(f"#!/bin/sh\necho '{said}'\nexit {code}\n")
                cargo.chmod(0o755)
                environment = {
                    "PATH": f"{directory}:{os.environ['PATH']}",
                    "RUNNER_TEMP": directory,
                }
                ran = subprocess.run(
                    ["bash", "-e", "-c", step["run"]],
                    env=os.environ | environment,
                    capture_output=True,
                )
                self.assertEqual(ran.returncode == 0, passes)

    def test_dedicated_runs_the_font_and_layout_library_tests_and_needs_each_module(
        self,
    ) -> None:
        """Dedicated runs feature-gated font/layout oracle tests and fails if either module matches 0 (#1777)."""
        steps = {s.get("name"): s for s in job("ci-linux.yml", "linux")["steps"]}
        step = steps["Rust tests of font and text-layout libraries"]
        calls = workflow("ci-build.yml")["jobs"]["linux"]["with"]
        for flavour, cache_only, expected in (
            ("dedicated", False, True),
            ("dedicated", True, False),
            ("sdl2", False, False),
            ("clang", False, False),
        ):
            with self.subTest(flavour=flavour, cache_only=cache_only):
                given = evaluate(
                    calls["extra-cmake-parameters"],
                    interpolate=True,
                    matrix={"flavour": flavour},
                )
                inputs = {"cache-only": cache_only, "extra-cmake-parameters": given}
                self.assertEqual(evaluate(step["if"], inputs=inputs), expected)
        cases = (
            ("_74", 3, 2, 0, True),
            ("_74", 3, 0, 0, False),
            ("_74", 0, 2, 0, False),
            ("_74", 3, 2, 1, False),
            ("", 3, 2, 0, False),
        )
        for suffix, fonts_n, layout_n, code, passes in cases:
            with (
                self.subTest(
                    suffix=suffix, fonts_n=fonts_n, layout_n=layout_n, code=code
                ),
                tempfile.TemporaryDirectory() as directory,
            ):
                sed = Path(directory) / "sed"
                sed.write_text(f"#!/bin/sh\nprintf '%s\\n' '{suffix}'\n")
                sed.chmod(0o755)
                cargo = Path(directory) / "cargo"
                cargo.write_text(
                    "#!/bin/sh\n"
                    'case "$*" in\n'
                    f'  *fontcache::oracle_tests*) echo "test result: ok. {fonts_n} passed; 0 failed" ;;\n'
                    f'  *gfx_layout::oracle_tests*) echo "test result: ok. {layout_n} passed; 0 failed" ;;\n'
                    '  *) echo "test result: ok. 0 passed; 0 failed" ;;\n'
                    "esac\n"
                    f"exit {code}\n"
                )
                cargo.chmod(0o755)
                environment = {
                    "PATH": f"{directory}:{os.environ['PATH']}",
                    "RUNNER_TEMP": directory,
                }
                ran = subprocess.run(
                    ["bash", "-e", "-c", step["run"]],
                    env=os.environ | environment,
                    capture_output=True,
                )
                self.assertEqual(ran.returncode == 0, passes)

    @contextlib.contextmanager
    def scratch_merges(
        self,
    ) -> Generator[tuple[Callable[[dict[str, str]], None], Callable[..., str]]]:
        """A scratch repository for the step that decides whether the build rules
        changed: a function that commits files, and one that runs the step's own
        script on the newest commit and returns what it decides."""
        steps = {s.get("name"): s for s in job("ci-windows.yml", "windows")["steps"]}
        decide = steps["Decide whether the build rules changed"]
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory) / "tree"
            output = Path(directory) / "output"
            root.mkdir()

            def git(*arguments: str) -> None:
                identity = ["-c", "user.name=t", "-c", "user.email=t@example.invalid"]
                subprocess.run(["git", *identity, *arguments], cwd=root, check=True)

            def commit(files: dict[str, str]) -> None:
                for path, text in files.items():
                    (root / path).parent.mkdir(parents=True, exist_ok=True)
                    (root / path).write_text(text)
                git("add", ".")
                git("commit", "--quiet", "--allow-empty", "-m", "change")

            def changed(merge: str = MERGE, rename: tuple[str, ...] = ()) -> str:
                if rename:
                    git("mv", *rename)
                    git("commit", "--quiet", "-m", "rename")
                output.write_text("")
                subprocess.run(
                    ["bash", "-eo", "pipefail", "-c", decide["run"]],
                    cwd=root,
                    env={**os.environ, "MERGE": merge, "GITHUB_OUTPUT": str(output)},
                    check=True,
                    capture_output=True,
                )
                return output.read_text().strip().removeprefix("changed=")

            git("init", "--quiet")
            yield commit, changed

    def test_file_names_in_the_top_source_list_are_no_build_rule(self) -> None:
        """src/CMakeLists.txt returns before its file lists in a generators-only
        build, so adding, removing or moving a bare file name there changes nothing
        the build-rule steps test; any other line does (#1661)."""
        top = "if(OPTION_TOOLS_ONLY)\n    return()\nendif()\n"

        def lists(*lines: str) -> str:
            return top + "\n".join(["add_files(", *lines, ")", ""])

        with self.scratch_merges() as (commit, changed):
            commit({"src/CMakeLists.txt": lists("    a.cpp", "    a.h")})
            for name, text, expected in (
                ("added", lists("    a.cpp", "    a.h", "    b.cpp"), "false"),
                ("removed and moved", lists("    b.cpp", "    a.cpp"), "false"),
                ("renamed", lists("    os/c.mm", "    a.cpp"), "false"),
                ("condition added", lists("    a.cpp", "    CONDITION WIN32"), "true"),
                ("condition removed", lists("    a.cpp"), "true"),
                ("name and comment", lists("    b.cpp") + "#\n", "true"),
                ("return removed", lists("    b.cpp")[len(top) :] + "#\n", "true"),
            ):
                with self.subTest(name):
                    commit({"src/CMakeLists.txt": text})
                    self.assertEqual(changed(), expected)
                    self.assertEqual(changed(""), "true")
            # A source beside the name changes nothing; a build file beside it does.
            commit({"src/CMakeLists.txt": lists()})
            for line, path, expected in (
                ("    d.cpp", "src/d.cpp", "false"),
                ("    e.cpp", "cmake/Other.cmake", "true"),
            ):
                with self.subTest(path):
                    commit({"src/CMakeLists.txt": lists(line), path: "x"})
                    self.assertEqual(changed(), expected)

    def test_windows_tests_the_build_rules_only_where_a_merge_changes_them(
        self,
    ) -> None:
        """#1452: the step's own script on scratch merges. No merge named, as on the
        platform cadence, or none to compare with runs both steps."""
        steps = {s.get("name"): s for s in job("ci-windows.yml", "windows")["steps"]}
        with self.scratch_merges() as (commit, changed):
            commit({})
            self.assertEqual(changed(), "true")
            for paths, expected in (
                (["src/town_cmd.cpp", "rust/openttd-kernels/src/town.rs"], "false"),
                (["docs/ci.md", "tools/ci.py", "src/core/CMakeLists.txt"], "false"),
                (["src/town_cmd.cpp", "cmake/Rust.cmake"], "true"),
                (["src/CMakeLists.txt"], "true"),
                (["src/script/CMakeLists.txt"], "true"),
                (["src/script/api/CMakeLists.txt"], "true"),
                (["rust/openttd-kernels/Cargo.toml"], "true"),
                (["rust/openttd-kernels/build.rs"], "true"),
                (["rust/openttd-kernels/src/vehicle_transactions/build.rs"], "false"),
                (["rust/openttd-strgen/src/lib.rs"], "true"),
                (["src/strgen/strgen_base.cpp"], "true"),
                (["Cargo.lock"], "true"),
                ([".cargo/config.toml"], "true"),
                (["tools/check-rust-platform.py"], "true"),
                ([".github/workflows/ci-windows.yml"], "true"),
                ([".github/actions/native-cache/action.yml"], "true"),
                # GitHub's forms build nothing (#1661).
                ([".github/PULL_REQUEST_TEMPLATE.md"], "false"),
            ):
                with self.subTest(paths=paths):
                    commit(dict.fromkeys(paths, str(paths)))
                    self.assertEqual(changed(), expected)
                    self.assertEqual(changed(""), "true")
            # A renamed build file counts by its old name.
            self.assertEqual(changed(rename=("cmake/Rust.cmake", "notes.txt")), "true")
        generators = steps["Fresh Rust native generators"]
        check = steps["Validate refusals and actual archive freshness"]
        for value, expected in (("false", False), ("true", True), ("", True)):
            contexts: dict[str, Any] = {
                "inputs": {"cache-only": False},
                "steps": {"build-rules": {"outputs": {"changed": value}}},
            }
            self.assertEqual(
                bool(evaluate(generators["if"], **contexts)), expected, value
            )
            # The game's own checks run either way, without the generators' build.
            self.assertTrue(evaluate(check["if"], **contexts), value)
            command = cast(str, evaluate(check["run"], interpolate=True, **contexts))
            self.assertIn("--build build ", command)
            self.assertEqual("--tools .local/build-tools-windows" in command, expected)

    def test_every_build_and_quick_job_has_a_limit(self) -> None:
        """A hung job otherwise holds its runner for GitHub's six hours."""
        for filename, names in (
            ("ci-windows.yml", ("windows",)),
            ("ci-linux.yml", ("linux",)),
            ("ci-quick.yml", ("rust", "python")),
        ):
            for name in names:
                self.assertLessEqual(job(filename, name)["timeout-minutes"], 45)
        # This job holds a stacked PR's group; its limit falls after the hold's own
        # end, with time for the other gates, and before the queue's 90 minutes.
        cleanup = job("ci-quick.yml", "cleanup")["timeout-minutes"]
        self.assertGreaterEqual(cleanup, stacked_base.HOLD_SECONDS // 60 + 10)
        self.assertLess(cleanup, 90)

    def test_heavy_predicates_bypass_skipped_policy_but_respect_cancellation(
        self,
    ) -> None:
        dispatch = "workflow_dispatch"
        for filename, names in (
            ("ci-build.yml", ("linux", "windows", "rust-32bit")),
            ("rust-migration.yml", ("build", "comparisons", "simulation")),
        ):
            jobs = workflow(filename)["jobs"]
            for name in names:
                cases = [
                    (False, "head", "", "full", "push", True),
                    (False, "", "true", "full", "push", True),
                    (False, "", "false", "full", "push", False),
                    (True, "head", "true", "full", "push", False),
                    (True, "", "true", "full", "push", False),
                ]
                if filename == "ci-build.yml" and name == "windows":
                    cases += [
                        (False, "", "", "", dispatch, True),
                        (True, "", "", "", dispatch, False),
                    ]
                if filename == "ci-build.yml" and name == "linux":
                    cases += [
                        (False, "", "", "", dispatch, False),
                        (True, "", "", "", dispatch, False),
                    ]
                if name == "rust-32bit":
                    cases = [
                        (False, "head", "", "full", dispatch, True),
                        (False, "head", "", "platform", dispatch, True),
                        (False, "head", "", "native", dispatch, True),
                        (False, "", "true", "", "push", True),
                        (False, "", "false", "", "push", False),
                        (False, "", "", "", dispatch, False),
                        (True, "", "", "", dispatch, False),
                    ]
                for cancelled, checkout, heavy, profile, event, expected in cases:
                    needs = {
                        "policy": {
                            "result": "skipped" if checkout else "success",
                            "outputs": {"heavy": heavy},
                        }
                    }
                    needs["build"] = {"result": "success"}
                    with self.subTest(filename=filename, job=name, cancelled=cancelled):
                        result = evaluate(
                            jobs[name]["if"],
                            cancelled=cancelled,
                            inputs={"checkout-ref": checkout, "profile": profile},
                            needs=needs,
                            github={"event_name": event},
                        )
                        self.assertEqual(result, expected)

    def test_protected_push_groups(self) -> None:
        def groups(filename: str, event: str = "push") -> list[object]:
            github = {"workflow": filename, "event_name": event, "run_id": 1}
            github["ref"] = "refs/heads/rust-migration"
            group = workflow(filename)["concurrency"]["group"]
            return [
                evaluate(
                    group, interpolate=True, inputs={}, github=github | {"sha": sha}
                )
                for sha in ("code-merge", "later-merge")
            ]

        # Heavy post-merge validation coalesces queued pushes to the newest tip.
        for filename in ("ci-build.yml", "rust-migration.yml"):
            first, second = groups(filename)
            self.assertEqual(first, second)
        first, second = groups("ci-quick.yml")
        self.assertNotEqual(first, second)
        # A cadence dispatch never displaces a queued push validation.
        dispatched = groups("ci-build.yml", "workflow_dispatch")
        self.assertNotEqual(groups("ci-build.yml"), dispatched)

    def test_platform_annotations_run_after_each_platform_and_gate_completion(
        self,
    ) -> None:
        jobs = workflow("ci-build.yml")["jobs"]
        deps = ["platform-reference", "linux", "windows", "rust-32bit"]
        annotations = jobs["check_annotations"]
        self.assertEqual(annotations["needs"], deps)
        all_skipped = {name: {"result": "skipped"} for name in deps}
        for checkout, event, overrides, expected in (
            ("", "workflow_dispatch", {"windows": "success"}, True),
            ("", "workflow_dispatch", {"platform-reference": "success"}, True),
            ("", "workflow_dispatch", {}, False),
            ("", "push", {name: "success" for name in deps}, False),
            ("", "pull_request", {}, False),
            ("", "pull_request", {"linux": "success"}, True),
            ("head", "workflow_dispatch", {}, True),
        ):
            needs = all_skipped | {k: {"result": v} for k, v in overrides.items()}
            with self.subTest(checkout=checkout, event=event, overrides=overrides):
                self.assertEqual(
                    evaluate(
                        annotations["if"],
                        inputs={"checkout-ref": checkout},
                        github={"event_name": event},
                        needs=needs,
                    ),
                    expected,
                )
        run = jobs["complete"]["steps"][0]["run"]
        script = run.split("<<'PY'\n", 1)[1].rsplit("PY\n", 1)[0]
        for profile, platforms in (
            ("full", ["linux", "windows"]),
            ("platform", ["linux", "windows"]),
            ("native", ["linux", "windows"]),
        ):
            required = ["check_annotations", *platforms, "rust-32bit"]
            cases = [
                (None, "success"),
                *itertools.product(
                    required, ("failure", "skipped", "cancelled", "missing")
                ),
            ]
            for failed, result in cases:
                needs = {name: {"result": "success"} for name in required}
                if failed:
                    if result == "missing":
                        del needs[failed]
                    else:
                        needs[failed]["result"] = result
                with (
                    self.subTest(profile=profile, failed=failed, result=result),
                    tempfile.TemporaryDirectory() as directory,
                ):
                    output = Path(directory) / "output"
                    env = {
                        **os.environ,
                        "PROFILE": profile,
                        "RESULTS": json.dumps(needs),
                    }
                    env["GITHUB_OUTPUT"] = str(output)
                    completed = subprocess.run(
                        ["python3", "-c", script], capture_output=True, env=env
                    )
                    self.assertEqual(completed.returncode == 0, failed is None)
                    self.assertEqual(output.exists(), failed is None)

    def test_coverage_lookup_retries_transients_and_falls_back_only_after_exhaustion(
        self,
    ) -> None:
        source = tree(entry("src/main.cpp"))
        for failure, recover, expected_calls, expected in (
            ({"status": 500}, True, 2, {"heavy": "false"}),
            ({"status": 503}, False, 3, {"heavy": "true"}),
            ({"status": 429}, False, 3, {"heavy": "true"}),
            ({"code": "ECONNRESET"}, False, 3, {"heavy": "true"}),
            *[({"status": code}, False, 1, {}) for code in (400, 401, 403, 404, 422)],
            ({}, False, 1, {}),
        ):
            error = f"Object.assign(new Error('API failed'), {json.dumps(failure)})"
            compare = f"""async () => {{
              if (++calls === 1 || !{json.dumps(recover)}) throw {error};
              return {{data: {{files: [{{filename: 'docs/readme.md'}}]}}}};
            }}"""
            with self.subTest(failure=failure, recover=recover):
                result = run_policy(trees={BASE: source, TREE: source}, compare=compare)
                self.assertEqual(result["calls"], expected_calls)
                self.assertEqual(result["outputs"], expected)
                self.assertEqual(result["delays"], [1000, 2000][: expected_calls - 1])
                self.assertEqual("error" in result, not expected)

    def test_clippy_steps_outside_the_gate_run_the_gates_command(self) -> None:
        """#1098's 32-bit Clippy failed on lints the gate force-warns: each
        platform's Clippy line is migration.clippy_command for its target, with
        the gate's configuration directory (#1100)."""

        directory = "${{ github.workspace }}/" + migration.CLIPPY_CONFIGURATION
        for filename, name, target in (
            ("ci-build.yml", "rust-32bit", '"$RUST_TARGET"'),
            ("ci-windows.yml", "rust", '"$RUST_TARGET"'),
            ("ci-windows.yml", "windows", '"$RUST_TARGET"'),
        ):
            with self.subTest(f"{filename}:{name}"):
                expected = " ".join(migration.clippy_command("--target", target))
                (step,) = [
                    step
                    for step in job(filename, name)["steps"]
                    if "cargo clippy" in step.get("run", "")
                ]
                # The paid Windows runner leaves openttd-gui out, so it names
                # openttd-kernels/freetype directly instead of openttd-gui/freetype.
                lines = [
                    (
                        line.strip()
                        .replace(" $LEFT_OUT ", " ")
                        .replace("openttd-kernels/freetype", "openttd-gui/freetype")
                        if name == "windows"
                        else line.strip()
                    )
                    for line in step["run"].splitlines()
                    if "cargo clippy" in line
                ]
                self.assertEqual(lines, [expected])
                self.assertEqual(step["env"]["CLIPPY_CONF_DIR"], directory)

    def test_bootstrap_on_demand_and_docs_classification(self) -> None:
        readme = tree(entry("README.md"))
        renamed = {"filename": "README.md", "previous_filename": "tools/tool.py"}
        for on_demand, event, files, expected in (
            ("", "pull_request", [], "true"),
            ("false", "pull_request", [], "true"),
            ("true", "pull_request", [], "false"),
            ("true", "push", [{"filename": "docs/roadmap.md"}], "false"),
            ("true", "push", [{"filename": "tools/ci.py"}], "true"),
            ("true", "push", [renamed], "true"),
            ("true", "push", [{"filename": "docs/new.md"}] * 300, "true"),
            ("true", "push", [{"filename": "README.md"}], "true"),
            ("true", "push", [{"filename": "docs/multiplayer.md"}], "true"),
            ("true", "push", [{"filename": "AGENTS.md"}], "false"),
            ("true", "push", [], "true"),
            ("true", "push", None, "true"),
        ):
            count = None if files is None else len(files)
            with self.subTest(on_demand=on_demand, event=event, files=count):
                trees = {BASE: readme, TREE: readme}
                result = run_policy(
                    event=event,
                    variables={"CI_ON_DEMAND": on_demand},
                    files=files,
                    trees=trees,
                )
                self.assertEqual(result["outputs"]["heavy"], expected)

    def test_docs_fast_path_checks_tree_types_and_complete_inventories(self) -> None:
        code = entry("src/game.cpp")
        link = entry("docs/module.md", mode="160000", kind="commit")
        doc = entry("docs/module.md")
        files = [{"filename": "docs/module.md"}]
        renamed = [{"filename": "docs/new.md", "previous_filename": "docs/module.md"}]
        docs_before, docs_after = tree(code, doc), tree(code, dict(doc, sha=MERGE))
        cases = [
            (tree(code, link), tree(code, dict(link, sha=MERGE)), files, "true"),
            (tree(code), tree(code, dict(link, sha=MERGE)), files, "true"),
            (tree(code, link), tree(code), files, "true"),
            (
                tree(code, link),
                tree(code, dict(link, path="docs/new.md")),
                renamed,
                "true",
            ),
            (docs_before, docs_after, files, "false"),
        ]
        for bad in (dict(docs_before, truncated=True), dict(docs_before, tree=[{}])):
            cases += [
                (bad, docs_after, files, "true"),
                (docs_before, bad, files, "true"),
            ]
        for left, right, changed, expected in cases:
            with self.subTest(left=left, right=right, files=changed):
                result = run_policy(files=changed, trees={BASE: left, TREE: right})
                self.assertEqual(result["outputs"]["heavy"], expected)

    def test_only_matching_successful_merged_tree_skips_validation(self) -> None:
        bad_runs = (None, "", "run", RUN + "/extra", RUN.replace("fork", "other"))
        for full, marker, same_run, tree_sha, merged, run, expected in (
            ("success", "success", True, TREE, True, RUN, "false"),
            ("success", "success", True, "other", True, RUN, "true"),
            ("pending", "success", True, TREE, True, RUN, "true"),
            ("failure", "success", True, TREE, True, RUN, "true"),
            ("success", "failure", True, TREE, True, RUN, "true"),
            ("success", "success", False, TREE, True, RUN, "true"),
            ("success", "success", True, TREE, False, RUN, "true"),
            *(("success", "success", True, TREE, True, r, "true") for r in bad_runs),
        ):
            statuses = validation(
                full, marker, run, run if same_run else "old", tree_sha
            )
            pull = dict(PULL, merged_at="date" if merged else None)
            files = [{"filename": "src/code.cpp"}]
            with self.subTest(full=full, marker=marker, run=run, merged=merged):
                for variables in (ON_DEMAND, QUEUE_MODE):
                    result = run_policy(
                        variables=variables,
                        files=files,
                        pulls=[pull],
                        statuses={HEAD: statuses},
                    )
                    self.assertEqual(result["outputs"]["heavy"], expected)
                # A merge-queue merge pushes the tested group commit itself, which
                # needs no merged PR.
                if merged:
                    result = run_policy(
                        variables=QUEUE_MODE, files=files, statuses={PUSHED: statuses}
                    )
                    self.assertEqual(result["outputs"]["heavy"], expected)

    def test_queue_mode_coverage_trusts_only_the_publishers_statuses(self) -> None:
        files = [{"filename": "src/code.cpp"}]
        merged = [dict(PULL, merged_at="date")]
        trusted = validation()
        for index in (0, 1):
            for creator in (None, {}, {"login": "writer", "type": "User"}):
                forged = [dict(status) for status in trusted]
                forged[index]["creator"] = creator
                with self.subTest(index=index, creator=creator):
                    for result in (
                        run_policy(
                            variables=QUEUE_MODE,
                            files=files,
                            statuses={PUSHED: forged},
                        ),
                        run_policy(
                            variables=QUEUE_MODE,
                            files=files,
                            pulls=merged,
                            statuses={HEAD: forged},
                        ),
                    ):
                        self.assertEqual(result["outputs"]["heavy"], "true")
                    # A newer untrusted status hides an older trusted one.
                    result = run_policy(
                        variables=QUEUE_MODE,
                        files=files,
                        statuses={PUSHED: [forged[index], *trusted]},
                    )
                    self.assertEqual(result["outputs"]["heavy"], "true")
        # An untested pushed commit still finds the merged PR head's result.
        result = run_policy(
            variables=QUEUE_MODE,
            files=files,
            pulls=merged,
            statuses={PUSHED: validation("failure"), HEAD: trusted},
        )
        self.assertEqual(result["outputs"], {"heavy": "false", "covered": "true"})

    def test_coverage_is_unchanged_without_queue_mode(self) -> None:
        files = [{"filename": "src/code.cpp"}]
        merged = [dict(PULL, merged_at="date")]
        # The pushed commit's own statuses count only in merge-queue mode.
        result = run_policy(files=files, statuses={PUSHED: validation()})
        self.assertEqual(result["outputs"], {"heavy": "true"})
        # Merged PR heads keep the combined-status rule, which sees no creator.
        forged = [dict(status, creator=None) for status in validation()]
        result = run_policy(files=files, pulls=merged, statuses={HEAD: forged})
        self.assertEqual(result["outputs"], {"heavy": "false", "covered": "true"})

    def test_markdown_tree_differences_require_complete_inventories(self) -> None:
        for after, expected in inventory_cases():
            for incomplete_side in (False, True):
                left, right = (
                    (after, INVENTORY) if incomplete_side else (INVENTORY, after)
                )
                with self.subTest(after=after, incomplete_side=incomplete_side):
                    outputs = run_policy(
                        files=[{"filename": "src/game.cpp"}],
                        trees={BASE: left, TREE: right},
                        pulls=[dict(PULL, merged_at="date")],
                        statuses={HEAD: validation(tree=BASE)},
                    )["outputs"]
                    covered = "true" if expected == "false" else None
                    self.assertEqual(outputs["heavy"], expected)
                    self.assertEqual(outputs.get("covered"), covered)


if __name__ == "__main__":
    unittest.main()
