#!/usr/bin/env python3
"""Exercise read-only evidence binding, stocktakes, base-update checks and Found-by counts."""

import contextlib
import io
import json
import os
import subprocess
import sys
import tempfile
import threading
import unittest
from argparse import Namespace
from dataclasses import replace
from pathlib import Path
from typing import Any
from unittest import mock

import base_update
import retrospective as facts

SCRIPT = Path(__file__).resolve().with_name("retrospective.py")


class RetrospectiveTests(unittest.TestCase):
    def pull(self, number: int = 1) -> facts.PullFacts:
        return facts.PullFacts(
            number,
            f"https://example.invalid/pull/{number}",
            "open",
            "a" * 40,
            "b" * 40,
            "rust-migration",
            "b" * 40,
            None,
            "unknown",
            True,
            None,
            None,
            [],
            ["tools/shared.py"],
            [{"event": "created_at", "at": "2026-11-06T00:00:00Z", "cause": None}],
        )

    def test_current_head_carried_status_and_stale_review_are_separate(self) -> None:
        pull = {
            "number": 1,
            "html_url": "https://example.invalid/pr/1",
            "state": "open",
            "head": {"sha": "a" * 40},
            "base": {"sha": "b" * 40, "ref": "rust-migration"},
            "mergeable": None,
            "created_at": "2026-11-06T00:00:00Z",
        }
        tip = {"commit": {"sha": "e" * 40}}
        status = {
            "context": "Full validation",
            "state": "success",
            "description": "Carried from cccccccccc: non-Markdown tree unchanged",
            "target_url": "https://example.invalid/run/1",
        }
        arrays = {
            "issues/1/comments?per_page=100": [
                {
                    "body": "Reviewed commit: `ccccccc`\nAgent: /root/review",
                    "html_url": "https://example.invalid/report",
                    "updated_at": "2026-11-06T01:00:00Z",
                }
            ],
            "pulls/1/reviews?per_page=100": [],
            f"commits/{'a' * 40}/statuses?per_page=100": [status],
            "pulls/1/files?per_page=100": [{"filename": "tools/shared.py"}],
        }
        # Breaks unless all five reads are in flight at the same time.
        reads = threading.Barrier(5, timeout=10)

        def listed(_repo: str, path: str) -> list[dict[str, Any]]:
            reads.wait()
            return arrays[path]

        def passed(_repo: str, _head: str) -> str:
            reads.wait()
            return status["target_url"]

        with (
            mock.patch.object(facts.ci, "api", side_effect=[pull, tip, pull, tip]),
            mock.patch.object(facts, "pages", side_effect=listed),
            mock.patch.object(facts.ci, "passed_run", side_effect=passed),
        ):
            result = facts.collect_pull("owner/repo", 1)
        self.assertEqual(result.head, "a" * 40)
        self.assertEqual((result.base, result.base_tip), ("b" * 40, "e" * 40))
        self.assertIsNone(result.mergeable)
        self.assertTrue(result.stable_snapshot)
        self.assertEqual(result.passing_full_url, status["target_url"])
        assert result.full is not None
        self.assertEqual(result.full["description"], status["description"])
        self.assertFalse(result.reports[0].matches_head)
        self.assertEqual(result.reports[0].url, "https://example.invalid/report")
        other = replace(result, number=2, files=["tools/shared.py", "tools/other.py"])
        self.assertEqual(
            facts.overlaps([result, other]),
            [{"prs": [1, 2], "files": ["tools/shared.py"]}],
        )

        current = dict(pull)

        def changed_files(_repo: str, path: str) -> list[dict[str, Any]]:
            if path == "pulls/1/files?per_page=100":
                current["head"] = {"sha": "d" * 40}
            return arrays[path]

        moved = {"commit": {"sha": "f" * 40}}
        for responses, listing in (
            ([pull, tip, current, tip], changed_files),
            ([pull, tip, pull, moved], lambda _repo, path: arrays[path]),
        ):
            with (
                mock.patch.object(facts.ci, "api", side_effect=responses),
                mock.patch.object(facts, "pages", side_effect=listing),
                mock.patch.object(
                    facts.ci, "passed_run", return_value=status["target_url"]
                ),
            ):
                changed = facts.collect_pull("owner/repo", 1)
            self.assertFalse(changed.stable_snapshot)

    def test_readiness_reads_prs_together_and_reports_them_in_order(self) -> None:
        later_done = threading.Event()

        def collect(_repo: str, number: int) -> facts.PullFacts:
            if number == 2:
                self.assertTrue(later_done.wait(10), "PR 1 waited for PR 2")
            else:
                later_done.set()
            return self.pull(number)

        argv = ["retrospective.py", "readiness", "--repo", "owner/repo", "2", "1", "2"]
        with (
            mock.patch.object(sys, "argv", argv),
            mock.patch.object(facts, "collect_pull", side_effect=collect),
            contextlib.redirect_stdout(io.StringIO()) as output,
        ):
            facts.main()
        result = json.loads(output.getvalue())
        self.assertEqual([pull["number"] for pull in result["pulls"]], [2, 1])
        self.assertEqual(
            result["overlaps"], [{"prs": [2, 1], "files": ["tools/shared.py"]}]
        )

    def test_stocktake_invokes_one_metric_for_both_endpoints(self) -> None:
        first = {
            "metric_version": 2,
            "metric_implementation": "same-code-hash",
            "metric_scope": "same-source-inventory",
            "baseline": "original",
            "head": "first",
            "original_total": 10,
            "whole_fork_retired": 3,
            "compiled_cpp": 9,
            "fork_cpp": 12,
            "candidate_cpp_upper_bound": 11,
            "rust": 4,
            "rust_code": 3,
            "rust_text": 1,
            "tooling": 2,
        }
        second = dict(
            first, head="second", whole_fork_retired=4, compiled_cpp=8, rust_code=5
        )
        with mock.patch.object(
            facts.subprocess,
            "check_output",
            side_effect=map(json.dumps, [first, second]),
        ) as metric:
            result = facts.stocktake("start", "end")
        commands = [call.args[0] for call in metric.call_args_list]
        self.assertEqual(commands[0][:-1], commands[1][:-1])
        self.assertEqual([command[-1] for command in commands], ["start", "end"])
        self.assertEqual(result["heads"], ["first", "second"])
        self.assertEqual(
            next(r for r in result["rows"] if r["metric"] == "compiled_cpp")["delta"],
            -1,
        )
        # #1221: root reads the Rust code and oracle text apart.
        self.assertLessEqual(
            {"rust_code", "rust_text"}, {r["metric"] for r in result["rows"]}
        )
        self.assertEqual(
            next(r for r in result["rows"] if r["metric"] == "rust_code")["delta"], 2
        )
        second["metric_version"] = 1
        with (
            mock.patch.object(
                facts.subprocess,
                "check_output",
                side_effect=map(json.dumps, [first, second]),
            ),
            self.assertRaises(ValueError),
        ):
            facts.stocktake("start", "end")


class BaseUpdateTests(unittest.TestCase):
    """Fixture histories: `main` is the PR branch, `origin/rust-migration` the base."""

    def setUp(self) -> None:
        self.temp = tempfile.TemporaryDirectory()
        self.repo = Path(self.temp.name)
        self.git("init", "-q", "-b", "main")
        self.git("config", "user.email", "fixture@example.invalid")
        self.git("config", "user.name", "Fixture")
        self.write(
            {
                "tools/x.py": "a\nb\nc\n",
                "docs/x.md": "a\nb\nc\n",
                "tools/old.py": "".join(f"line {n}\n" for n in range(9)),
            }
        )
        self.commit("init")
        self.git("branch", "base")

    def tearDown(self) -> None:
        self.temp.cleanup()

    def git(self, *arguments: str) -> str:
        return subprocess.run(
            ["git", *arguments],
            cwd=self.repo,
            check=True,
            capture_output=True,
            text=True,
        ).stdout.strip()

    def write(self, files: dict[str, str]) -> None:
        for name, text in files.items():
            (self.repo / name).parent.mkdir(parents=True, exist_ok=True)
            (self.repo / name).write_text(text)

    def commit(self, title: str) -> str:
        self.git("add", "-A")
        self.git("commit", "-q", "-m", title)
        return self.git("rev-parse", "HEAD")

    def on(self, branch: str, files: dict[str, str], title: str) -> None:
        self.git("checkout", "-q", branch)
        self.write(files)
        self.commit(title)
        self.git("checkout", "-q", "main")

    def merge(
        self, branch: str = "base", resolved: dict[str, str] | None = None
    ) -> str:
        """Merge `branch` into main, resolving conflicts with `resolved`."""
        subprocess.run(
            ["git", "merge", "-q", "--no-ff", "--no-commit", branch],
            cwd=self.repo,
            capture_output=True,
        )
        self.write(resolved or {})
        sha = self.commit("Update: merge")
        self.git("update-ref", "refs/remotes/origin/rust-migration", "base")
        return sha

    def conflict(self, path: str) -> None:
        self.on("base", {path: "a\nBASE\nc\n"}, "base side")
        self.on("main", {path: "a\nMINE\nc\n"}, "branch side")

    def cli(self, *arguments: str, where: str = "") -> tuple[int, str]:
        result = subprocess.run(
            [sys.executable, str(SCRIPT), "base-update", *arguments],
            cwd=self.repo / where,
            capture_output=True,
            text=True,
            env={**os.environ, "GIT_CONFIG_GLOBAL": os.devnull},
        )
        return result.returncode, result.stdout + result.stderr

    def classify(self, sha: str = "HEAD") -> base_update.Merge:
        return base_update.classify(self.repo, sha, "origin/rust-migration")

    def test_clean_merge_needs_only_ci(self) -> None:
        self.on("base", {"tools/x.py": "A\nb\nc\n"}, "base side")
        self.on("main", {"tools/x.py": "a\nb\nC\n"}, "branch side")
        sha = self.merge()
        code, out = self.cli()
        self.assertEqual(code, 0, out)
        self.assertIn(f"Base update {sha[:10]}: clean; needs only CI", out)
        self.assertIn("docs/workflow.md#integration", out)

    def test_conflict_kept_on_both_sides_needs_only_ci(self) -> None:
        self.conflict("tools/x.py")
        self.merge(resolved={"tools/x.py": "a\nMINE\nBASE\nc\n"})
        code, out = self.cli("--json")
        self.assertEqual(code, 0, out)
        result = json.loads(out)
        self.assertEqual(result["merges"][0]["classification"], "both-sides")
        self.assertEqual(result["merges"][0]["label"], "both-sides")
        self.assertIn("both-sides; needs only CI", result["status_line"])

    def test_conflict_resolved_with_an_edit_needs_review(self) -> None:
        self.conflict("tools/x.py")
        sha = self.merge(resolved={"tools/x.py": "a\nMERGED\nc\n"})
        code, out = self.cli(sha)
        self.assertEqual(code, base_update.EXIT_NEEDS_REVIEW, out)
        self.assertIn("needs review", out)
        self.assertIn("tools/x.py: conflict resolved with an edit", out)
        self.assertIn(
            "a fresh reviewer checks the conflict resolution in tools/x.py", out
        )
        self.assertIn(f"git show --remerge-diff {sha[:10]}", out)

    def test_relative_diff_config_and_a_subdirectory_keep_root_paths(self) -> None:
        self.conflict("tools/x.py")
        self.merge(resolved={"tools/x.py": "a\nMERGED\nc\n"})
        self.git("config", "diff.relative", "true")
        code, out = self.cli(where="tools")
        self.assertEqual(code, base_update.EXIT_NEEDS_REVIEW, out)
        self.assertIn("in tools/x.py", out)

    def test_reordered_sides_and_merge_time_edits_need_review(self) -> None:
        self.conflict("tools/x.py")
        self.merge(resolved={"tools/x.py": "a\nBASE\nMINE\nc\n"})
        self.assertEqual(self.classify().classification, base_update.NEEDS_REVIEW)
        self.on("base", {"docs/x.md": "a\nb\nc\nd\n"}, "base docs")
        self.merge(resolved={"tools/old.py": "edited during the merge\n"})
        merge = self.classify()
        self.assertEqual(merge.classification, base_update.NEEDS_REVIEW)
        self.assertEqual(
            [(f.path, f.reason) for f in merge.findings],
            [("tools/old.py", "merge-time edit outside any conflict")],
        )

    def test_conflict_outside_guarded_paths_is_clean(self) -> None:
        self.conflict("docs/x.md")
        self.merge(resolved={"docs/x.md": "a\nREWRITTEN\nc\n"})
        merge = self.classify()
        self.assertEqual(merge.classification, base_update.CLEAN)
        self.assertEqual(
            [(f.path, f.guarded) for f in merge.findings], [("docs/x.md", False)]
        )

    def test_rename_follows_the_guarded_path(self) -> None:
        lines = [f"line {n}\n" for n in range(9)]
        self.on(
            "base", {"tools/old.py": "".join(lines[:4] + ["BASE\n"] + lines[5:])}, "b"
        )
        self.git("mv", "tools/old.py", "tools/new name.py")
        self.write({"tools/new name.py": "".join(lines[:4] + ["MINE\n"] + lines[5:])})
        self.commit("rename on the branch")
        kept = lines[:4] + ["MINE\n", "BASE\n"] + lines[5:]
        self.merge(resolved={"tools/new name.py": "".join(kept)})
        merge = self.classify()
        self.assertEqual(merge.classification, base_update.BOTH_SIDES)
        self.assertEqual([f.path for f in merge.findings], ["tools/new name.py"])
        self.git("reset", "-q", "--hard", "HEAD^")
        edited = lines[:4] + ["EDITED\n"] + lines[5:]
        self.merge(resolved={"tools/new name.py": "".join(edited)})
        self.assertEqual(self.classify().classification, base_update.NEEDS_REVIEW)

    def test_merge_of_another_branch_is_not_a_base_update(self) -> None:
        self.git("branch", "feature")
        self.on("feature", {"docs/x.md": "a\nfeature\nc\n"}, "feature")
        sha = self.merge("feature")
        self.git("update-ref", "refs/remotes/origin/rust-migration", "base")
        code, out = self.cli(sha)
        self.assertEqual(code, base_update.EXIT_NOT_BASE, out)
        self.assertIn("not a base update", out)
        self.assertIn("is not on origin/rust-migration", out)
        code, out = self.cli("--base", "feature", sha)
        self.assertEqual(code, 0, out)

    def test_one_parent_commit_is_not_a_base_update(self) -> None:
        self.on("main", {"tools/x.py": "one parent\n"}, "ordinary commit")
        self.git("update-ref", "refs/remotes/origin/rust-migration", "base")
        code, out = self.cli()
        self.assertEqual(code, base_update.EXIT_NOT_BASE, out)
        self.assertIn("it has 1 parent; a base update has two", out)
        self.assertIn("--since REVIEWED_SHA", out)

    def test_since_classifies_every_merge_after_the_reviewed_head(self) -> None:
        reviewed = self.git("rev-parse", "HEAD")
        self.on("base", {"docs/x.md": "a\nb\nc\nbase\n"}, "base docs")
        first = self.merge()
        self.conflict("tools/x.py")
        second = self.merge(resolved={"tools/x.py": "a\nMERGED\nc\n"})
        self.write({"tools/x.py": "a\nMERGED\nc\nlater\n"})
        self.commit("a later commit")
        code, out = self.cli("--since", reviewed)
        self.assertEqual(code, base_update.EXIT_NEEDS_REVIEW, out)
        self.assertIn(f"{first[:10]} parents", out)
        self.assertIn(
            f"Base updates since {reviewed[:10]}: {first[:10]} clean,"
            f" {second[:10]} needs review",
            out,
        )
        code, out = self.cli("--since", second)
        self.assertEqual(code, 0, out)
        self.assertIn("No merges since", out)
        code, out = self.cli("--since", second, "--json")
        self.assertEqual(code, 0, out)
        result = json.loads(out)
        self.assertEqual(
            (result["merges"], result["review_files"], result["exit_code"]),
            ([], [], 0),
        )
        self.assertIn("No merges since", result["status_line"])
        code, out = self.cli("--since", reviewed, second)
        self.assertEqual(code, 2, out)
        self.assertIn("not both", out)
        self.git("branch", "elsewhere", reviewed)
        self.on("elsewhere", {"docs/x.md": "elsewhere\n"}, "not on this branch")
        code, out = self.cli("--since", "elsewhere")
        self.assertEqual(code, 2, out)
        self.assertIn("pass the reviewed head of this branch", out)

    def test_merges_since_reads_the_head_it_is_given(self) -> None:
        reviewed = self.git("rev-parse", "HEAD")
        self.on("base", {"docs/x.md": "a\nb\nc\nbase\n"}, "base docs")
        merged = self.merge()
        self.git("checkout", "-q", "-b", "elsewhere", reviewed)
        self.assertEqual(base_update.merges_since(self.repo, reviewed), [])
        self.assertEqual(
            base_update.merges_since(self.repo, reviewed, "main"), [merged]
        )

    def test_unparseable_or_unsupported_remerge_output_needs_review(self) -> None:
        self.conflict("tools/x.py")
        self.merge(resolved={"tools/x.py": "a\nMINE\nBASE\nc\n"})
        broken = "diff --git a/tools/x.py b/tools/x.py\n@@ -1,3 +1,2 @@\n a\n"
        for output in (broken, "warning: something new\n"):
            with mock.patch.object(base_update, "remerge", return_value=output):
                merge = self.classify()
            self.assertEqual(merge.label, "needs review: could not classify")
        failed = subprocess.CompletedProcess([], 128, b"", b"unknown option")
        real = base_update.git_bytes

        def old_git(cwd: Path, *arguments: str) -> subprocess.CompletedProcess[bytes]:
            return failed if "--remerge-diff" in arguments else real(cwd, *arguments)

        with mock.patch.object(base_update, "git_bytes", side_effect=old_git):
            merge = self.classify()
        self.assertTrue(merge.unclassified)
        self.assertIn("unknown option", merge.detail)
        args = Namespace(
            merge="HEAD", since=None, base="origin/rust-migration", json=False
        )
        with (
            mock.patch.object(base_update, "git_bytes", side_effect=old_git),
            mock.patch("builtins.print") as printed,
        ):
            code = base_update.run(args, self.repo)
        self.assertEqual(code, base_update.EXIT_NEEDS_REVIEW)
        self.assertIn(
            "needs review: could not classify", printed.call_args_list[-1].args[0]
        )

    def test_parser_reads_quoted_paths_and_marker_triples(self) -> None:
        text = (
            'diff --git "a/tools/\\303\\244.py" "b/tools/\\303\\244.py"\n'
            "remerge CONFLICT (modify/delete): gone\n"
        )
        [diff] = base_update.parse(text)
        self.assertEqual(diff.paths, ["tools/\u00e4.py"])
        self.assertIsNotNone(base_update.reason(diff))
        lone = base_update.FileDiff(
            ["x"], ["CONFLICT (content): x"], ["======="], [], 1
        )
        self.assertFalse(base_update.markers_only(lone))


class FoundByTests(unittest.TestCase):
    """`retrospective.py found-by` reads a merged PR's own commit list (#1213)."""

    def commit(self, n: int, message: str, parents: int = 1) -> dict[str, Any]:
        return {
            "sha": f"{n}" * 40,
            "commit": {"message": message},
            "parents": [{"sha": "f" * 40}] * parents,
        }

    def test_a_merged_pr_counts_each_form_from_its_commit_list(self) -> None:
        commits = [
            self.commit(0, "Feature: Before review\n\nFound-by: review"),
            self.commit(1, "Feature: Reviewed head"),
            self.commit(2, "Fix: Marked\n\nFound-by: review\nCo-Authored-By: A <a@b>"),
            self.commit(
                3, "Fix: Unread\n\nFound-by: review\n\nCo-Authored-By: A <a@b>"
            ),
            self.commit(4, "Update: Merge rust-migration into branch", parents=2),
            self.commit(5, "Change: Unmarked\n\nBody."),
            self.commit(6, "Cleanup #1227: Accept a record"),
            self.commit(7, "Doc: Correct a count"),
        ]
        report = facts.ci.PostedReport(
            "1" * 40, "/root/r", "2026-12-01T00:00:00Z", None
        )
        submitted = {
            "html_url": "https://github.com/owner/repo/pull/1204#pullrequestreview-1",
            "state": "COMMENTED",
            "body": f"Reviewed commit: {'1' * 40}\n"
            "Agent: /root/r | Model: m | Reasoning effort: high\n"
            "Disposition: accepted, whole PR behaviour",
            "commit_id": "1" * 40,
            "submitted_at": "2026-12-01T00:00:00Z",
        }
        listings = {
            "issues/1204/comments?per_page=100": [],
            # Submitted through GitHub's review form, so no comment holds it.
            "pulls/1204/reviews?per_page=100": [submitted],
            "pulls/1204/commits?per_page=100": commits,
        }

        def listing(repository: str, path: str) -> list[Any]:
            return listings[path]

        output = io.StringIO()
        with (
            mock.patch.object(facts.ci, "listing", side_effect=listing),
            mock.patch.object(facts.ci, "api", side_effect=AssertionError("compare")),
            contextlib.redirect_stdout(output),
        ):
            self.assertEqual(facts.found_by("owner/repo", [1204]), 0)
        self.assertEqual(
            output.getvalue().splitlines(),
            [
                "#1204: first report 2026-12-01T00:00:00Z at 1111111111; 5 commits "
                "after it: 1 with the trailer, 1 outside the block, 1 with none, "
                "2 `Cleanup` or `Doc` with none",
                f"  outside the block (a fix Git does not read): {'3' * 10} Fix: Unread",
                f"  no Found-by: {'5' * 10} Change: Unmarked",
            ],
        )
        (line,) = facts.found_by_rows(1204, [report], commits * 32)
        self.assertIn("not checked: GitHub lists at most 250", line)
        (line,) = facts.found_by_rows(1204, [report], commits[2:])
        self.assertIn("not checked: the reported commit 1111111111", line)


if __name__ == "__main__":
    unittest.main()
