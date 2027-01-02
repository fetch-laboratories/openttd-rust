#!/usr/bin/env python3
"""Exercise ci.py state, logs, comments, reports, reviewer, and review gates."""

import argparse
import contextlib
import io
import itertools
import json
import os
import re
import subprocess
import sys
import tempfile
import threading
import unittest
from collections.abc import Iterable, Mapping, Sequence
from dataclasses import dataclass, field, replace
from datetime import datetime, timezone
from pathlib import Path
from typing import Any, cast
from unittest.mock import patch
from urllib.parse import unquote

import annotation_check
import ci
import ci_log
import preflight_stamp
import review_report
import review_report_comment
import review_start
import status_comment
from ci_test_support import (
    ACCOUNT,
    BASE,
    HEAD,
    MERGE,
    PARENT,
    PREVIOUS,
    PULL,
    QUICK_RUNNING,
    ROOT,
    WORKFLOWS,
    EnqueueHarness,
    FakeComments,
    FakeGitHub,
    Racing,
    World,
    comment,
    queue_state,
    quick_run,
    requested,
    review,
    row,
    workflow,
)

GROWTH_X = {"kind": "growth", "counter": "x", "added": {"src/a.cpp": 1}}


def setUpModule() -> None:
    """No test asks the remote for the made-up heads' merge bases."""
    unittest.enterModuleContext(patch.object(ci, "merge_base_trap", return_value=None))


class FoundByTests(unittest.TestCase):
    """enqueue lists post-review commits without `Found-by:` (#1183 item 1)."""

    FIRST = "1" * 40
    ROWS = [
        row("0" * 40, "Feature: Before review"),
        row(FIRST, "Feature: Reviewed head"),
        row("2" * 40, "Fix: A review fix\n\nFound-by: review"),
        row("3" * 40, "Update: Merge rust-migration into branch", parents=2),
        row("4" * 40, "Fix: An unmarked fix\n\nBody."),
    ]

    def reports(self, *shas: str) -> list[ci.PostedReport]:
        return [
            ci.PostedReport(sha, "/root/review-170-behaviour", f"t{n}", None)
            for n, sha in enumerate(shas)
        ]

    def test_the_list_holds_an_unmarked_commit_only(self) -> None:
        lines = ci.found_by_lines(
            ci.Comparison(self.ROWS, True), self.reports(self.FIRST)
        )
        self.assertIn("1 commit(s) after the first review report", lines[0])
        self.assertEqual(lines[1:], [f"  {'4' * 10} Fix: An unmarked fix"])

    def test_a_truncated_comparison_or_an_unknown_commit_is_not_checked(self) -> None:
        for comparison, reports in (
            (ci.Comparison(self.ROWS, False), self.reports(self.FIRST)),
            (ci.Comparison(self.ROWS, True), self.reports("5" * 40)),
        ):
            (line,) = ci.found_by_lines(comparison, reports)
            self.assertIn("not checked", line)

    def test_a_first_report_corrected_after_the_second_stays_first(self) -> None:
        first = comment(1, review(self.FIRST, "/root/a", "Disposition: accepted"), "t")
        first.update(
            created_at="2026-12-01T01:00:00Z", updated_at="2026-12-01T09:00:00Z"
        )
        second = comment(2, review("4" * 40, "/root/b", "Disposition: accepted"), "t")
        second.update(
            created_at="2026-12-01T05:00:00Z", updated_at="2026-12-01T05:00:00Z"
        )
        reports = ci.posted_reports([second, first])
        self.assertEqual([r.sha for r in reports], [self.FIRST, "4" * 40])
        lines = ci.found_by_lines(ci.Comparison(self.ROWS, True), reports)
        self.assertIn(f"({self.FIRST[:10]})", lines[0])


class FoundByReviewTests(unittest.TestCase):
    """What counts as a report and as a trailer (#1197's review)."""

    def test_a_report_with_two_attributions_starts_nothing(self) -> None:
        other = comment(
            1, review("1" * 40, "/root/other", "Disposition: accepted"), "t"
        )
        other.update(created_at="2026-12-01T01:00:00Z")
        twice = comment(2, review("2" * 40, "/root/a", "Disposition: accepted"), "t")
        twice["body"] += "\nAgent: /root/b | Model: m | Reasoning effort: high"
        twice.update(created_at="2026-12-01T02:00:00Z")
        valid = comment(3, review("3" * 40, "/root/c", "Disposition: accepted"), "t")
        valid.update(created_at="2026-12-01T03:00:00Z")
        self.assertEqual(
            [r.sha for r in ci.posted_reports([twice, other, valid])],
            ["1" * 40, "3" * 40],
        )

    def test_only_the_trailer_block_holds_found_by(self) -> None:
        for message, found in (
            ("Fix: X\n\nFound-by: review\n", True),
            ("Fix: X\n\nBody.\n\nFound-by: review\nCo-Authored-By: A <a@b>\n", True),
            ("Fix: X\n\nFound-by: review\n\nMore prose after it.\n", False),
            ("Fix: X\n\nFound-by: review\nand a prose line\n", False),
            ("Found-by: review\n", False),
            ("Fix: X\n\nFound-by: review\n# Please enter the message\n", True),
            ("Fix: X\n\nFound-by:review\n", True),
            ("Fix: X\n\n  indented prose\nFound-by: review\n", False),
        ):
            with self.subTest(message=message):
                self.assertEqual(ci.has_found_by(message), found)

    def test_the_reader_tells_the_trailer_from_a_line_outside_it(self) -> None:
        """#1213: three answers, on #1204's form among others."""
        cases = (
            ("Fix: X\n\nFound-by: review\n\nCo-Authored-By: A <a@b>\n", "outside"),
            ("Fix: X\n\nFound-by: review\n\nMore prose after it.\n", "outside"),
            (
                "Fix: X\n\nBody.\n\nFound-by: review\nCo-Authored-By: A <a@b>\n",
                "trailer",
            ),
            ("Fix: X\n\nBody.\n", "none"),
            ("Fix: X\n\n# Found-by: review\n", "none"),
            (
                "Fix: X\n\n# ------------------------ >8 ------------------------\n"
                "Found-by: review\n",
                "none",
            ),
        )
        for message, form in cases:
            with self.subTest(message=message):
                self.assertEqual(ci.found_by_form(message), form)

    def test_the_list_names_each_form_apart(self) -> None:
        rows = [
            row("1" * 40, "Feature: Reviewed"),
            row("2" * 40, "Fix: Marked\n\nFound-by: review\nCo-Authored-By: A <a@b>"),
            row("3" * 40, "Fix: Unmarked\n\nBody."),
            row("4" * 40, "Fix: Unread\n\nFound-by: review\n\nCo-Authored-By: A <a@b>"),
            row("5" * 40, "Fix: Unread too\n\nFound-by: unit test\n\nProse."),
        ]
        reports = [ci.PostedReport("1" * 40, "/root/r", "t", None)]
        lines = ci.found_by_lines(ci.Comparison(rows, True), reports)
        self.assertIn("1 commit(s)", lines[0])
        self.assertIn("no `Found-by:` trailer", lines[0])
        self.assertEqual(lines[1], f"  {'3' * 10} Fix: Unmarked")
        self.assertIn("2 commit(s)", lines[2])
        self.assertIn("outside the trailer block", lines[2])
        self.assertEqual(
            lines[3:],
            [
                f"  {'4' * 10} Fix: Unread: Found-by: review",
                f"  {'5' * 10} Fix: Unread too: Found-by: unit test",
            ],
        )

    def test_a_cleanup_or_doc_commit_is_not_named(self) -> None:
        """#1324: seven such commits merged unmarked, and none was a fix."""
        rows = [
            row("1" * 40, "Feature: Reviewed"),
            row("2" * 40, "Cleanup: Drop a record"),
            row("3" * 40, "Cleanup #1227: Accept a record"),
            row("4" * 40, "Doc: Correct a count"),
            row("5" * 40, "Codechange: Unmarked"),
            row("6" * 40, "Doc: Unread\n\nFound-by: review\n\nProse."),
            row("7" * 40, "Documented: Not the prefix"),
        ]
        reports = [ci.PostedReport("1" * 40, "/root/r", "t", None)]
        lines = ci.found_by_lines(ci.Comparison(rows, True), reports)
        self.assertEqual(
            [line for line in lines if line.startswith("  ")],
            [
                f"  {'5' * 10} Codechange: Unmarked",
                f"  {'7' * 10} Documented: Not the prefix",
                f"  {'6' * 10} Doc: Unread: Found-by: review",
            ],
        )
        (line,) = ci.found_by_lines(ci.Comparison(rows[:4], True), reports)
        self.assertIn("no commit after the first review report", line)

    def test_an_empty_message_is_listed_not_raised(self) -> None:
        rows = [row("1" * 40, "Feature: Reviewed"), row("2" * 40, "")]
        reports = [ci.PostedReport("1" * 40, "/root/r", "t", None)]
        lines = ci.found_by_lines(ci.Comparison(rows, True), reports)
        self.assertEqual(lines[1:], [f"  {'2' * 10} (no message)"])


class BaseReviewRepo(unittest.TestCase):
    """A branch and its base in a scratch repository that stands for this clone."""

    def setUp(self) -> None:
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.repo = Path(temp.name)
        self.git("init", "-q", "-b", "main")
        self.git("config", "user.email", "fixture@example.invalid")
        self.git("config", "user.name", "Fixture")
        self.write({"tools/x.py": "a\nb\nc\n", "tools/y.py": "a\nb\nc\n"})
        self.reviewed = self.commit("init")
        self.git("branch", "base")
        self.ref("base")
        patcher = patch.object(ci, "CHECKOUT", self.repo)
        patcher.start()
        self.addCleanup(patcher.stop)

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

    def ref(self, branch: str) -> None:
        self.git("update-ref", "refs/remotes/origin/rust-migration", branch)

    def on(self, branch: str, files: dict[str, str], title: str) -> None:
        self.git("checkout", "-q", branch)
        self.write(files)
        self.commit(title)
        self.git("checkout", "-q", "main")

    def merge(self, path: str = "", branch: str = "base", text: str = "") -> str:
        """Merge `branch` into main; with a path, after a conflict there that
        the merge resolves with `text` (an edit) or both sides kept."""
        if path:
            self.on(branch, {path: "a\nBASE\nc\n"}, "base side")
            self.on("main", {path: "a\nMINE\nc\n"}, "branch side")
        else:
            self.on(
                branch,
                {"docs/x.md": f"{branch} {self.git('rev-parse', branch)}\n"},
                "docs",
            )
        subprocess.run(
            ["git", "merge", "-q", "--no-ff", "--no-commit", branch],
            cwd=self.repo,
            capture_output=True,
        )
        if path:
            self.write({path: text or "a\nMINE\nBASE\nc\n"})
        sha = self.commit("Update: Merge rust-migration into main")
        if branch == "base":
            self.ref("base")
        return sha


class BaseReviewTests(BaseReviewRepo):
    """enqueue refuses a conflicted base update with no base review (#1183 item 4)."""

    def reports(self, *rows: tuple[str, str, str]) -> list[ci.PostedReport]:
        """Reports of (reviewed commit, agent's last part, closing line), in order."""
        first = review(
            self.reviewed, "/root/review-170-behaviour", "Disposition: accepted"
        )
        comments = [comment(0, first, "2026-12-01T00:00:00Z")]
        for n, (sha, name, closing) in enumerate(rows, 1):
            body = review(sha, f"/root/{name}", closing)
            comments.append(comment(n, body, f"2026-12-01T0{n}:00:00Z"))
        return ci.posted_reports(comments)

    def check(self, reports: list[ci.PostedReport], answer: str = "diverged") -> None:
        head = self.git("rev-parse", "HEAD")
        with patch.object(ci, "api", return_value={"status": answer}):
            ci.unreviewed_base_updates("example/fork", 170, head, reports)

    def test_a_conflicted_merge_after_the_first_report_is_refused(self) -> None:
        merged = self.merge("tools/x.py", text="a\nMERGED\nc\n")
        with self.assertRaisesRegex(
            ValueError, "no base review or re-check covers"
        ) as raised:
            self.check(self.reports())
        self.assertIn(f"{merged[:10]} in tools/x.py", str(raised.exception))
        self.assertIn(
            f"ci.py reviewer 170 base --commits {merged}", str(raised.exception)
        )

    def test_a_base_report_on_the_merge_passes(self) -> None:
        merged = self.merge("tools/x.py", text="a\nMERGED\nc\n")
        self.check(
            self.reports((merged, "review-170-base-behaviour", "Disposition: accepted"))
        )
        scoped = f"Disposition: accepted, scoped behaviour of {merged[:10]}"
        self.check(self.reports((self.reviewed, "review-170-base-behaviour", scoped)))

    def test_a_report_on_the_later_of_two_merges_leaves_the_earlier(self) -> None:
        first = self.merge("tools/x.py", text="a\nMERGED\nc\n")
        second = self.merge("tools/y.py", text="a\nMERGED\nc\n")
        self.git("merge-base", "--is-ancestor", first, second)
        reports = self.reports(
            (second, "review-170-base-behaviour", "Disposition: accepted")
        )
        with self.assertRaisesRegex(ValueError, "1 base update") as raised:
            self.check(reports)
        self.assertIn(first[:10], str(raised.exception))
        self.assertNotIn(f"--commits {second}", str(raised.exception))

    def test_clean_and_both_sides_merges_pass(self) -> None:
        self.merge()
        self.merge("tools/x.py")
        self.check(self.reports())

    def test_a_recheck_after_the_merge_does_not_cover_it(self) -> None:
        merged = self.merge("tools/x.py", text="a\nMERGED\nc\n")
        self.write({"tools/z.py": "later\n"})
        later = self.commit("Fix: Later")
        reports = self.reports(
            (later, "review-170-recheck", "Disposition: accepted, re-check")
        )
        with self.assertRaisesRegex(ValueError, merged[:10]):
            self.check(reports)

    def test_a_recheck_covers_the_merges_its_scope_names(self) -> None:
        first = self.merge("tools/x.py", text="a\nMERGED\nc\n")
        second = self.merge("tools/y.py", text="a\nMERGED\nc\n")
        scoped = f"Disposition: accepted, re-check and base update {first[:10]}"
        with self.assertRaisesRegex(ValueError, "1 base update") as raised:
            self.check(self.reports((second, "review-170-recheck", scoped)))
        self.assertIn(f"--commits {second}", str(raised.exception))
        self.check(
            self.reports((second, "review-170-recheck", f"{scoped} and {second[:10]}"))
        )

    def test_a_stated_scope_covers_what_it_names_and_no_other(self) -> None:
        first = self.merge("tools/x.py", text="a\nMERGED\nc\n")
        second = self.merge("tools/y.py", text="a\nMERGED\nc\n")
        scoped = f"Disposition: accepted, scoped behaviour of {first[:10]}"
        reports = self.reports((second, "review-170-base-behaviour", scoped))
        with self.assertRaises(ValueError) as raised:
            self.check(reports)
        self.assertIn(f"--commits {second}", str(raised.exception))
        self.assertNotIn(f"--commits {first}", str(raised.exception))

    def test_a_sha_outside_the_scope_covers_nothing(self) -> None:
        first = self.merge("tools/x.py", text="a\nMERGED\nc\n")
        second = self.merge("tools/y.py", text="a\nMERGED\nc\n")
        closing = f"Also read {first} in passing.\nDisposition: accepted"
        reports = self.reports((second, "review-170-base-behaviour", closing))
        with self.assertRaises(ValueError) as raised:
            self.check(reports)
        self.assertIn(f"--commits {first}", str(raised.exception))
        self.assertNotIn(f"--commits {second}", str(raised.exception))

    def test_a_stale_local_base_refuses_and_another_branch_passes(self) -> None:
        stale = self.git("rev-parse", "base")
        self.merge("tools/x.py", text="a\nMERGED\nc\n")
        self.ref(stale)
        with self.assertRaisesRegex(ValueError, "git fetch origin rust-migration"):
            self.check(self.reports(), answer="behind")
        self.git("branch", "feature", self.reviewed)
        self.git("reset", "-q", "--hard", self.reviewed)
        self.merge("tools/x.py", branch="feature", text="a\nMERGED\nc\n")
        self.check(self.reports(), answer="diverged")


class BaseCoverageTests(BaseReviewRepo):
    """What an accepted base review covers besides conflicts (#1340)."""

    ITEM = (
        '#[expect(unsafe_code, reason = "a live record")]\n'
        "fn {name}(p: *const u8) -> u8 {{ unsafe {{ *p.add({n}) }} }}\n"
    )
    PATH = "rust/a.rs"
    SITE = f"{PATH} | fn read | allow unsafe_code"
    OTHER = f"{PATH} | fn other | allow unsafe_code"

    def text(self, read: int = 0, other: int = 0) -> str:
        filler = "// Lines that keep the edits below in separate hunks.\n" * 8
        return (
            self.ITEM.format(name="read", n=read)
            + filler
            + self.ITEM.format(name="other", n=other)
        )

    def add(self, files: dict[str, str], title: str = "Fix: Adopt") -> str:
        self.write(files)
        return self.commit(title)

    def base_merge(self, files: dict[str, str]) -> str:
        """Merge a base that changed `files`, without a conflict."""
        self.on("base", files, "base side")
        self.git("merge", "-q", "--no-ff", "-m", "Update: Merge base", "base")
        self.ref("base")
        return self.git("rev-parse", "HEAD")

    def comparison(self) -> ci.Comparison:
        rows: list[ci.CommitRow] = []
        for line in self.git(
            "rev-list", "--reverse", "--topo-order", "--parents", "HEAD", "^base"
        ).splitlines():
            sha, *parents = line.split()
            rows.append(
                {
                    "sha": sha,
                    "commit": {"message": self.git("log", "-1", "--format=%B", sha)},
                    "parents": [{"sha": parent} for parent in parents],
                }
            )
        return ci.Comparison(rows, True)

    def facts(
        self,
        reviewed: str,
        named: list[str],
        items: tuple[str, ...] = (),
        disposition: str = "accepted",
    ) -> tuple[ci.ReviewContext, ci.PrReviewFacts]:
        """The branch at its head, whose first review accepted `self.start` and
        whose base review read `reviewed` and names `named`."""
        block = json.dumps(
            {
                "head": reviewed,
                "accept": [{"kind": "unsafe_item", "site": site} for site in items],
            }
        )
        closing = (
            f"```cleanup-acceptance\n{block}\n```\n"
            f"Disposition: {disposition}, base update {' '.join(named)}"
        )
        comments = [
            comment(
                n,
                review(sha, f"/root/review-170-{name}", text),
                f"2026-12-01T0{n}:00:00Z",
            )
            for n, (sha, name, text) in enumerate(
                (
                    (self.start, "behaviour", "Disposition: accepted"),
                    (self.start, "porting", "Disposition: accepted"),
                    (reviewed, "base-behaviour", closing),
                ),
                1,
            )
        ]
        head = self.git("rev-parse", "HEAD")
        found = ci.independent_reviews(170, comments, [], head, "/implementation")
        files = [{"filename": self.PATH}]
        ctx = ci.ReviewContext(
            "example/fork", 170, PULL, head, files, found.reports, self.comparison()
        )
        return ctx, found

    def setUp(self) -> None:
        super().setUp()
        self.git("checkout", "-q", "base")
        self.add({self.PATH: self.text(), "tools/x.py": "a\n"}, "base start")
        self.git("checkout", "-q", "main")
        self.git("reset", "-q", "--hard", "base")
        self.ref("base")
        self.start = self.add({"tools/mine.py": "mine\n"}, "Feature: Mine")
        self.game = self.enterContext(
            patch.object(review_start, "changes_game_rust", return_value=True)
        )

    def gate(
        self, reviewed: str, named: list[str], disposition: str = "accepted"
    ) -> None:
        ctx, found = self.facts(reviewed, named, disposition=disposition)
        ci.review_gate(ctx, found)

    def refused(self, reviewed: str, named: list[str], **options: str) -> None:
        with self.assertRaisesRegex(ValueError, r"substantive commit\(s\)"):
            self.gate(reviewed, named, **options)

    def test_a_named_adoption_commit_and_a_docs_commit_are_covered(self) -> None:
        merged = self.base_merge({"tools/x.py": "base\n"})
        adopted = self.add({"tools/x.py": "adopted\n"})
        records = self.add({"migration/cleanup-records/b.json": "[]\n"})
        self.refused(records, [merged])
        self.refused(records, [adopted, records])
        self.gate(records, [merged[:10], adopted[:10], records[:10]])
        self.add({"docs/design/x.md": "words\n"}, "Doc: Words")
        self.gate(records, [merged, adopted, records])
        self.refused(
            records, [merged, adopted, records], disposition="findings to remediate"
        )

    def test_a_later_commit_and_a_review_fix_are_not(self) -> None:
        merged = self.base_merge({"tools/x.py": "base\n"})
        later = self.add({"tools/x.py": "later\n"})
        self.refused(merged, [merged, later])
        self.gate(later, [merged, later])
        # The merge changed no file of this one, which the reviewer read all the same.
        apart = self.add({"tools/mine.py": "moved onto the base's name\n"})
        self.refused(apart, [merged, later])
        self.gate(apart, [merged, later, apart])
        fix = self.add(
            {"tools/x.py": "fixed\n"}, "Fix: Bound\n\nFound-by: review\nX-By: y"
        )
        self.refused(fix, [merged, later, apart, fix])

    def test_a_commit_before_the_named_merge_is_covered(self) -> None:
        """#1537: e74ad38515 readied the branch for the merge that followed it."""
        early = self.add({"tools/mine.py": "early\n"})
        merged = self.base_merge({"tools/x.py": "base\n"})
        self.refused(merged, [merged])
        self.refused(merged, [early])
        self.gate(merged, [early, merged])

    def pending(
        self, reviewed: str, named: list[str], *items: str, owned: bool = False
    ) -> list[str]:
        """The items still pending; with `owned`, base_owned clears those that
        base updates alone changed, else it is left out to judge base reviews."""
        ctx, _ = self.facts(reviewed, named, items)
        environment = {"GIT_DIR": str(self.repo / ".git")}
        with (
            patch.dict(os.environ, environment),
            patch.object(
                ci, "changed_exempt_unsafe_sites", return_value=[self.SITE, self.OTHER]
            ),
            patch.object(
                ci,
                "base_owned",
                side_effect=ci.base_owned if owned else lambda *_: set(),
            ),
        ):
            return ci.changed_unsafe_since_review(ctx)[1]

    def test_an_item_only_base_updates_changed_needs_no_review(self) -> None:
        """#1574 (and #1328 before it): a clean base update brought the change,
        so no review names it; the branch's own change still needs one."""

        def text(base: int = 0, own: int = 0, other: int = 0) -> str:
            return (
                '#[expect(unsafe_code, reason = "a live record")]\n'
                "fn read(p: *const u8) -> u8 {\n"
                f"    let a = {base};\n"
                + "    let _ = a;\n" * 3
                + f"    unsafe {{ *p.add({own}) }}\n}}\n"
                + "// Lines that keep the edits below in separate hunks.\n" * 8
                + self.ITEM.format(name="other", n=other)
            )

        self.base_merge({self.PATH: text()})
        self.add({self.PATH: text(own=5)})
        reviewed = self.start = self.add({"tools/x.py": "reviewed\n"})
        # The base changes `other`, and `read` apart from the branch's change.
        self.on("base", {self.PATH: text(base=1, other=1)}, "base side")
        self.git("merge", "-q", "--no-ff", "-m", "Update: Merge base", "base")
        self.ref("base")
        merged = self.git("rev-parse", "HEAD")
        self.assertEqual(
            self.git("show", f"{merged}:{self.PATH}"), text(1, 5, 1).rstrip()
        )
        self.assertEqual(self.pending(reviewed, [], owned=True), [])
        # The branch's own edit after the review needs one again.
        self.add({self.PATH: text(1, 6, 1)})
        self.assertEqual(self.pending(reviewed, [], owned=True), [self.SITE])
        # With no base update since the review, nothing is the base's.
        self.start = merged
        self.assertEqual(self.pending(merged, [], owned=True), [self.SITE, self.OTHER])

    def test_a_sole_behaviour_review_is_the_one_that_read_the_items(self) -> None:
        self.add({self.PATH: self.text(read=1)})
        ctx, _ = self.facts(self.start, [])
        reports = [r for r in ctx.reports or () if r.agent.endswith("-behaviour")][:1]
        for game, pending in ((True, []), (False, [self.SITE])):
            self.game.return_value = game
            with (
                self.subTest(game=game),
                patch.object(
                    ci, "changed_exempt_unsafe_sites", return_value=[self.SITE]
                ),
            ):
                found = ci.changed_unsafe_since_review(replace(ctx, reports=reports))
                self.assertEqual(found[1], pending)

    def test_a_listed_item_is_judged_while_its_code_is_equal(self) -> None:
        merged = self.base_merge({self.PATH: self.text(read=1, other=1)})
        self.assertEqual(self.pending(merged, [merged], self.SITE), [self.OTHER])
        spelled = self.SITE.replace("allow", "expect")
        self.assertEqual(self.pending(merged, [merged], spelled), [self.OTHER])
        # An edit elsewhere in the file leaves it judged; one to the item does not.
        self.add({self.PATH: self.text(read=1, other=2)})
        self.assertEqual(self.pending(merged, [merged], self.SITE), [self.OTHER])
        self.add({self.PATH: self.text(read=3, other=2)})
        self.assertEqual(
            self.pending(merged, [merged], self.SITE), [self.SITE, self.OTHER]
        )

    def test_a_listed_item_is_judged_whatever_changed_it(self) -> None:
        """#1590: review fixes had changed the four items the report listed."""
        merged = self.base_merge({"tools/x.py": "b\n"})
        fix = self.add(
            {self.PATH: self.text(read=1, other=1)}, "Fix: Bound\n\nFound-by: review"
        )
        items = (self.SITE, self.OTHER)
        self.assertEqual(self.pending(fix, [merged], *items), [])
        # The report judged the item at its commit, not as a later one left it.
        self.assertEqual(self.pending(merged, [merged], *items), [*items])

    def test_only_an_accepted_report_on_the_pr_judges_its_items(self) -> None:
        reviewed = self.add({self.PATH: self.text(read=1)})
        ctx, found_reviews = self.facts(reviewed, [], (self.SITE,))
        report = found_reviews.reports[-1]
        for name, changed, judged in (
            ("simulation", {"agent": "/root/review-170-simulation"}, {self.SITE}),
            ("findings", {"disposition": "findings to remediate"}, set()),
            ("another commit", {"sha": "f" * 40}, set()),
        ):
            with (
                self.subTest(name),
                patch.dict(os.environ, {"GIT_DIR": str(self.repo / ".git")}),
            ):
                found = ci.judged_by_report(
                    ctx, [replace(report, **changed)], [self.SITE, self.OTHER]
                )
                self.assertEqual(found, judged)


def cadence_job(
    job_id: int, name: str, conclusion: str, ran: bool = True
) -> ci_log.Job:
    return {
        "id": job_id,
        "run_id": 9,
        "name": name,
        "status": "completed",
        "conclusion": conclusion,
        "html_url": f"https://github.com/example/fork/actions/runs/9/job/{job_id}",
        "runner_id": 7 if ran else 0,
        "steps": [{"name": "Build", "number": 1, "conclusion": conclusion}]
        if ran
        else [],
    }


def cadence_run(run_id: int, attempt: int, **fields: object) -> ci_log.Run:
    run = {
        "id": run_id,
        "status": "completed",
        "conclusion": "failure",
        "html_url": f"https://github.com/example/fork/actions/runs/{run_id}",
        "run_attempt": attempt,
        "created_at": "2026-12-08T19:24:17Z",
    }
    return cast(ci_log.Run, {**run, **fields})


# The newest completed push run of Quick on rust-migration, as `cadence` reads it.
PUSH_QUICK = cadence_run(30, 1, conclusion="success", head_sha="5fde69e39b")


@dataclass
class CadenceRead:
    """What one `ci.py cadence` run printed, exited with and read."""

    code: int
    out: str
    paths: list[str]


class CadenceTests(unittest.TestCase):
    """`cadence` reads the direct dispatches on rust-migration back to the newest
    that passed, each at its latest attempt; any failure is `red`, exit 1."""

    WINDOWS = cadence_job(6, "Windows (x64) / CI", "failure")

    def read(
        self,
        runs: list[ci_log.Run],
        jobs: Mapping[str, list[ci_log.Job]],
        *flags: str,
        quick: list[ci_log.Run] | None = None,
        merges: Mapping[str, int] | None = None,
    ) -> CadenceRead:
        """Run `cadence` with `flags`; `jobs` is keyed `RUN/ATTEMPT`, `quick` is
        the completed push runs of Quick on rust-migration, a pass by default,
        and `merges` the merges since each commit, 3 by default."""
        paths: list[str] = []

        def gh(*args: str) -> str:
            path = args[-1]
            paths.append(path)
            if "ci-quick.yml/runs?" in path:
                return json.dumps(
                    [{"workflow_runs": [PUSH_QUICK] if quick is None else quick}]
                )
            if "/runs?event=" in path:
                number = int(path.rsplit("&page=", 1)[1])
                size = ci.CADENCE_PAGE
                return json.dumps(
                    {"workflow_runs": runs[(number - 1) * size : number * size]}
                )
            if path.endswith("/runs/30/attempts/1"):
                return json.dumps(cadence_run(30, 1, head_sha="5fde69e39b"))
            if match := re.search(r"runs/(\d+)/attempts/(\d+)/jobs", path):
                return json.dumps([{"jobs": jobs[f"{match[1]}/{match[2]}"]}])
            raise AssertionError(path)

        def git(*args: str, **_: object) -> str:
            if args[0] == "show":
                return "# Roadmap\n\nCounted at merge 442 (`ab8175195b`, #1623).\n"
            if args[0] == "rev-list":
                return str((merges or {}).get(args[-1].partition("..")[0], 3))
            return ""

        argv = ["ci.py", "cadence", "--repo", "example/fork", *flags]
        out = io.StringIO()
        with (
            patch.object(sys, "argv", argv),
            patch.object(ci, "gh", gh),
            patch.object(ci.vcs, "git", git),
            contextlib.redirect_stdout(out),
        ):
            try:
                code = ci.main()
            except SystemExit as exit:
                code = int(exit.code or 0)
        return CadenceRead(code, out.getvalue(), paths)

    def test_a_failed_cadence_reads_the_latest_attempt_as_red(self) -> None:
        attempts = {"9/3": [self.WINDOWS]}
        read = self.read([cadence_run(9, 3)], attempts)
        self.assertEqual(read.code, 1)
        self.assertTrue(
            read.out.startswith(
                "red: https://github.com/example/fork/actions/runs/9/attempts/3"
            )
        )
        self.assertIn("Windows (x64) / CI", read.out)
        self.assertIn(
            "actions/workflows/ci-build.yml/runs?event=workflow_dispatch&branch=rust-migration",
            read.paths[0],
        )
        self.assertTrue(all("attempts/2" not in path for path in read.paths))
        read = self.read([cadence_run(9, 3)], attempts, "--json")
        self.assertEqual((read.code, json.loads(read.out)[0]["state"]), (0, "red"))

    def test_each_red_push_since_the_cadence_that_passed_is_named(self) -> None:
        """Runs 52135433875 and 52047680711, the second out of time, stood
        unread behind later pushes that passed (#1604); each exits 1 as a red
        cadence does."""
        passed = [cadence_run(7, 1, conclusion="success")]
        failed = cadence_run(30, 1, head_sha="5fde69e39b")
        timeout = cadence_run(31, 1, conclusion="cancelled", head_sha="337485232d")
        read = self.read(passed, {}, quick=[PUSH_QUICK, failed, timeout])
        self.assertEqual(read.code, 1)
        named = read.out.splitlines()[1:3]
        for line, conclusion, number, head in (
            (named[0], "cancelled", 31, "337485232d"),
            (named[1], "failure", 30, "5fde69e39b"),
        ):
            self.assertTrue(
                line.startswith(
                    f"Quick validation {conclusion} on rust-migration: "
                    f"https://github.com/example/fork/actions/runs/{number} at {head}. "
                    "A red base stops merges until root judges it"
                ),
                line,
            )
        (path,) = [path for path in read.paths if "ci-quick.yml" in path]
        self.assertIn("event=push&branch=rust-migration&created=", path)
        self.assertIn("&created=2026-12-08T19%3A24%3A17Z..", path)
        # A rerun hides the failure only once it has passed; a first run, never.
        rerun = cadence_run(30, 2, status="in_progress", conclusion=None)
        read = self.read(passed, {}, quick=[rerun])
        self.assertEqual(read.code, 1)
        self.assertIn("runs/30 at 5fde69e39b. A red base", read.out)
        first = cadence_run(32, 1, status="in_progress", conclusion=None)
        for label, quick in (
            ("it passed", [PUSH_QUICK]),
            ("no push run yet", []),
            ("still running", [first]),
        ):
            with self.subTest(label):
                read = self.read(passed, {}, quick=quick)
                self.assertEqual((read.code, len(read.out.splitlines())), (0, 2))
        read = self.read(passed, {}, "--json", quick=[failed])
        self.assertEqual(read.code, 0)
        self.assertFalse(any("ci-quick.yml" in path for path in read.paths))

    def test_a_red_cadence_is_read_until_a_later_cadence_passes(self) -> None:
        later = [
            cadence_run(11, 1, status="in_progress", conclusion=None),
            cadence_run(10, 2),
            cadence_run(7, 1, conclusion="success"),
            cadence_run(6, 1),
        ]
        read = self.read(later, {"10/2": [self.WINDOWS]})
        self.assertEqual(read.code, 1)
        states = [line.split(":")[0] for line in read.out.splitlines()[:-1]]
        self.assertEqual(states, ["running", "red", "passed"])
        self.assertTrue(all("runs/6/" not in path for path in read.paths))
        read = self.read([], {})
        self.assertEqual(read.code, 0)
        self.assertTrue(read.out.startswith("No platform cadence run found\nStocktake"))

    def test_the_listing_is_read_past_its_first_page(self) -> None:
        size = ci.CADENCE_PAGE
        runs = [cadence_run(100 + n, 1) for n in range(size)]
        runs += [cadence_run(50, 1), cadence_run(49, 1, conclusion="success")]
        jobs = {f"{100 + n}/1": [self.WINDOWS] for n in range(size)}
        jobs["50/1"] = [self.WINDOWS]
        read = self.read(runs, jobs)
        states = [line.split(":")[0] for line in read.out.splitlines()[:-1]]
        self.assertEqual(states, ["red"] * (size + 1) + ["passed"])
        self.assertEqual(read.code, 1)

    def test_what_is_due_is_counted_in_merges(self) -> None:
        """The platform cadence stood 24 merges overdue, unseen (#1604)."""
        passed = [cadence_run(7, 1, conclusion="success", head_sha="d84a628dcc")]
        read = self.read(passed, {}, merges={"d84a628dcc": 34, "ab8175195b": 12})
        self.assertEqual(read.code, 0)
        self.assertEqual(
            read.out.splitlines()[1:],
            [
                "Platform cadence: 34 merges since the last, one every 10: 24 overdue",
                "Stocktake: 12 merges since the last, one every 12: due now",
            ],
        )


class ReviewReportTests(unittest.TestCase):
    def test_agent_and_disposition_come_from_the_report_or_are_unknown(self) -> None:
        attribution = "Agent: /root/r | Model: m-1 | Reasoning effort: high"
        fence = '```cleanup-acceptance\n{"accept": ["x"]}\n```'
        for body, agent, disposition, scope in (
            (
                f"x\n{attribution}\nDisposition: accepted, whole PR",
                "/root/r",
                "accepted",
                "whole PR",
            ),
            (
                f"{attribution}\n**Disposition:** findings to remediate, group 2\n",
                "/root/r",
                "findings to remediate",
                "group 2",
            ),
            (
                f"Disposition: accepted\n{fence}\n{attribution}",
                "/root/r",
                "accepted",
                None,
            ),
            (f"{attribution}\nAccepted.", "/root/r", "accepted", None),
            (f"{attribution}\nLooks fine to me", "/root/r", "unknown", None),
            (
                "no attribution\nDisposition: accepted",
                "unknown",
                "accepted",
                None,
            ),
            ("", "unknown", "unknown", None),
        ):
            with self.subTest(body=body):
                (report,) = ci.review_report.review_reports(
                    [comment(1, f"Reviewed commit: {HEAD}\n" + body, "t")], [], HEAD
                )
                self.assertEqual(
                    (report.agent, report.disposition, report.scope),
                    (agent, disposition, scope),
                )

    def test_quoted_earlier_report_does_not_take_the_disposition(self) -> None:
        earlier = review(PREVIOUS, "/root/old", "Disposition: findings to remediate")
        attribution = "Agent: /root/new | Model: m-1 | Reasoning effort: high"
        quoted = "\n".join("> " + line for line in earlier.splitlines())
        for body in (
            f"Reviewed commit: {HEAD}\n{attribution}\n```\n{earlier}\n```\n"
            "Disposition: accepted, group 1",
            f"Reviewed commit: {HEAD}\n{attribution}\n{quoted}\n"
            "Disposition: accepted, group 1",
            f"**Reviewed commit:** `{HEAD}`\n{attribution}\n~~~\n{earlier}\n~~~\n"
            "Disposition: accepted, group 1",
        ):
            with self.subTest(body=body):
                reports = ci.review_report.review_reports(
                    [comment(1, body, "t")], [], HEAD
                )
                self.assertEqual(
                    [(r.sha, r.agent, r.disposition) for r in reports],
                    [(HEAD, "/root/new", "accepted")],
                )

    def test_only_a_comment_that_opens_with_the_header_is_a_report(self) -> None:
        earlier = review(PREVIOUS, "/root/old", "Disposition: findings to remediate")
        attribution = "Agent: /root/new | Model: m-1 | Reasoning effort: high"
        for body in (
            # Prose that quotes a header in inline code, then a disposition.
            f"{attribution}\nThe earlier report said `Reviewed commit: {PREVIOUS}`.\n"
            "Disposition: accepted, group 1",
            # An earlier report in a tilde fence ahead of the real header.
            f"~~~\n{earlier}\n~~~\nReviewed commit: {HEAD}\n{attribution}\n"
            "Disposition: accepted, group 1",
            f"{attribution}\nReviewed commit: {HEAD}\nDisposition: accepted",
        ):
            with self.subTest(body=body):
                reports = ci.review_report.review_reports(
                    [comment(1, body, "t")], [], HEAD
                )
                self.assertEqual(reports, [])

    def test_github_reviews_and_older_heads_are_reported_as_such(self) -> None:
        reviews: list[review_report.Review] = [
            {
                "commit_id": PREVIOUS,
                "html_url": "r",
                "submitted_at": "t",
                "state": "COMMENTED",
                "body": review(PREVIOUS, "/root/g", "Disposition: accepted"),
            }
        ]
        (report,) = ci.review_report.review_reports([], reviews, HEAD)
        self.assertEqual(
            (report.source, report.matches_head, report.agent, report.disposition),
            ("GitHub review: COMMENTED", False, "/root/g", "accepted"),
        )


class RunSearchTests(unittest.TestCase):
    """listed_runs reads a PR's runs back to its opening past GitHub's
    1,000-run search limit."""

    def test_a_saturated_search_is_split_until_each_part_is_whole(self) -> None:
        opened = datetime(2026, 11, 1, tzinfo=timezone.utc)
        until = datetime(2026, 11, 3, tzinfo=timezone.utc)
        middle = datetime(2026, 11, 2, tzinfo=timezone.utc)
        spans: list[tuple[datetime, datetime]] = []

        def gh(*args: str) -> str:
            created = unquote(args[-1].split("created=")[1].split("&")[0])
            start, end = (
                datetime.fromisoformat(part.replace("Z", "+00:00"))
                for part in created.split("..")
            )
            spans.append((start, end))
            if (start, end) == (opened, until):
                # Cut at the limit: only the newest runs come back.
                runs, total = [{"id": 3}], 1001
            elif start >= middle:
                runs, total = [{"id": 3}, {"id": 2}], 2
            else:
                # The run at the middle is listed by both halves.
                runs, total = [{"id": 2}, {"id": 1}], 2
            return json.dumps([{"total_count": total, "workflow_runs": runs}])

        with patch.object(ci, "gh", side_effect=gh):
            # `failures --since` gives a bare date.
            runs = ci.listed_runs("example/fork", "runs?event=x", "2026-11-01", until)
        self.assertEqual(sorted(run["id"] for run in runs), [1, 2, 3])
        self.assertEqual(spans[0], (opened, until))
        self.assertEqual(min(start for start, _ in spans), opened)
        self.assertEqual(len(spans), 3)

    def test_a_whole_search_is_read_once(self) -> None:
        with patch.object(
            ci,
            "gh",
            return_value=json.dumps([{"total_count": 1, "workflow_runs": [{"id": 1}]}]),
        ) as gh:
            runs = ci.workflow_runs(
                "example/fork", "pull_request", "2026-11-01T00:00:00Z"
            )
        self.assertEqual([run["id"] for run in runs], [1])
        self.assertEqual(gh.call_count, 1)
        self.assertIn(
            "event=pull_request&created=2026-11-01T00%3A00%3A00Z..",
            gh.call_args.args[-1],
        )


class StateTests(unittest.TestCase):
    """ci.py state PR against recorded, paginated gh answers (P1)."""

    RUST_RED = requested(
        "rust",
        "c" * 32,
        "2026-11-12T02:00:00Z",
        conclusion="failure",
    )
    NATIVE_GREEN = requested(
        "native",
        "e" * 32,
        "2026-11-12T04:00:00Z",
        conclusion="success",
    )
    NATIVE_OLD = requested(
        "native",
        "f" * 32,
        "2026-11-12T01:00:00Z",
        conclusion="failure",
    )

    # What `state` finds among the open PRs.
    clashes: Sequence[ci.Clash] = ()

    def world(self) -> World:
        """Rust red, then on a second page native green over an older red run."""
        return World(runs=[[self.RUST_RED], [self.NATIVE_GREEN, self.NATIVE_OLD]])

    def state(
        self, *argv: str, world: World | None = None
    ) -> tuple[int, str, list[tuple[str, ...]]]:
        """Run `ci.py state 170` (or `argv`) against a FakeGitHub of `world`."""
        github = FakeGitHub(world or self.world())
        with (
            tempfile.TemporaryDirectory() as directory,
            patch.object(ci, "REQUESTS", Path(directory)),
            patch.object(ci, "api", side_effect=github.api),
            patch.object(ci, "gh", side_effect=github.gh),
            patch.object(ci, "added_records", return_value=github.world.records),
            patch.object(ci, "stacked_on", return_value=([], set())),
            patch.object(ci, "finished_clashes", return_value=self.clashes),
            patch.object(ci, "two_base_notes", return_value=[]),
            # Its fixtures' commits are in no clone; EnqueueTests read them.
            patch.object(ci, "unreviewed_base_updates"),
            patch(
                "sys.argv",
                ["ci.py", *(argv or ("state", "170")), "--repo", "example/fork"],
            ),
            patch("builtins.print") as printed,
        ):
            code = ci.main()
        output = "\n".join(str(c.args[0]) for c in printed.call_args_list)
        self.listed = github.listed
        return code, output, github.calls

    def test_one_screen_with_mixed_profiles_and_bounded_reports(self) -> None:
        reports = [
            comment(
                1,
                review(PREVIOUS, "/root/old", "Disposition: accepted, whole PR"),
                "2026-11-12T01:00:00Z",
            ),
            comment(
                2,
                "Status: working\nAgent: /root/impl | Model: m | Reasoning effort: high",
                "2026-11-12T01:30:00Z",
            ),
            comment(
                3,
                review(
                    HEAD, "/root/new", "Disposition: findings to remediate, group 1"
                ),
                "2026-11-12T05:00:00Z",
            ),
            comment(
                4,
                f"Reviewed commit: {HEAD}\nno attribution, no disposition",
                "2026-11-12T06:00:00Z",
            ),
        ] + [
            comment(
                10 + n,
                review(
                    HEAD,
                    "/root/review-170-behaviour" if n == 2 else f"/root/r{n}",
                    "Disposition: accepted",
                ),
                f"2026-11-12T0{n}:10:00Z",
            )
            for n in range(4)
        ]
        code, output, calls = self.state(
            world=replace(self.world(), comments=[reports[:3], reports[3:]])
        )
        self.assertEqual(code, 0)
        lines = output.splitlines()
        url = "https://github.com/example/fork/pull/170#issuecomment-"
        self.assertEqual(
            lines[:6],
            [
                "PR #170 open, ready: Port the thing",
                f"head {HEAD}, mergeable: yes (clean)",
                "Quick at head: success https://github.com/example/fork/runs/1",
                "native at head: success https://github.com/example/fork/actions/runs/04",
                "rust at head: failure https://github.com/example/fork/actions/runs/02",
                "Queue: not queued",
            ],
        )
        self.assertEqual(lines[6], "Review reports: 7, newest first")
        self.assertEqual(lines[7], f"  unknown: unknown at head {url}4")
        self.assertEqual(
            lines[8], f"  /root/new: findings to remediate (group 1) at head {url}3"
        )
        self.assertEqual(lines[12], f"  2 older: {url}1, {url}10")
        self.assertIn(f"/root/r3: accepted at head {url}13", output)
        self.assertNotIn("/root/impl", output)
        self.assertEqual(len(lines), 14)
        # enqueue reads every page, as state does: native's green run on the
        # second page is the newest.
        self.assertEqual(lines[13], "enqueue checks: pass")
        # Every listing is paginated.
        self.assertTrue(
            all("--paginate" in call for call in calls if call[1] != "graphql")
        )

    def test_a_conflict_with_a_finished_pr_ends_the_screen(self) -> None:
        self.clashes = [ci.Clash(171, ["tools/a.py"])]
        _, output, _ = self.state()
        clash, step = output.splitlines()[-2:]
        self.assertEqual(
            clash, "Conflicts with #171, which is finished too, in tools/a.py"
        )
        self.assertIn("The PR whose re-check was accepted first lands first", step)
        _, output, _ = self.state("state", "170", "--json")
        self.assertEqual(
            json.loads(output)["clashes"],
            [
                {
                    "number": 171,
                    "files": ["tools/a.py"],
                    "order": "",
                    "queued": False,
                    "accepted_at": None,
                }
            ],
        )
        self.clashes = [
            ci.Clash(
                172,
                ["tools/a.py"],
                order="ahead",
                queued=False,
                accepted_at="2027-01-01T17:00:00Z",
            )
        ]
        _, output, _ = self.state()
        clash, step = output.splitlines()[-2:]
        self.assertEqual(
            clash,
            "Conflicts with #172 (accepted 2027-01-01T17:00:00Z; ahead) in tools/a.py",
        )
        self.assertIn("python3 tools/ci.py land-wait 172", step)

    def test_old_acceptance_is_at_its_sha_not_invalid(self) -> None:
        old = comment(
            1,
            review(PREVIOUS[:12], "/root/old", "Disposition: accepted, whole PR"),
            "t",
        )
        _, output, _ = self.state(world=replace(self.world(), comments=[[old]]))
        self.assertIn(
            f"  /root/old: accepted (whole PR) at {PREVIOUS[:10]}, not head", output
        )

    def test_queue_lines(self) -> None:
        failed: ci.QueueRun = {
            "id": 7,
            "head_branch": f"gh-readonly-queue/rust-migration/pr-170-{BASE}",
            "created_at": "2026-11-11T01:00:00Z",
            "status": "completed",
            "conclusion": "cancelled",
            "html_url": "https://github.com/example/fork/actions/runs/7",
            "head_sha": MERGE,
        }
        passed = failed.copy()
        passed["conclusion"] = "success"
        queued = queue_state(entry={"state": "QUEUED", "position": 2})
        green = World(runs=[[self.NATIVE_GREEN]])
        for world, line in (
            (replace(green, queue=queued), "Queue: queued at position 2"),
            (green, "Queue: not queued"),
            (replace(green, group=[passed]), "Queue: not queued"),
            (
                replace(green, group=[failed]),
                "Queue: not queued; last merge-group run cancelled: "
                + failed["html_url"],
            ),
            (replace(green, queue=queue_state("MERGED")), "Queue: merged"),
        ):
            with self.subTest(line):
                _, output, _ = self.state(world=world)
                self.assertIn(line + "\n", output)

    def test_a_running_quick_without_its_check_shows_as_running(self) -> None:
        """No Quick validation check yet, Quick's jobs still running (#1063)."""
        running = World(
            runs=[[self.NATIVE_GREEN]], quick=None, quick_runs=[QUICK_RUNNING]
        )
        _, output, _ = self.state(world=running)
        self.assertIn(f"Quick at head: in_progress {QUICK_RUNNING['html_url']}", output)
        self.assertIn("enqueue checks: blocked: Quick validation at", output)
        _, output, _ = self.state(world=replace(running, quick_runs=[]))
        self.assertNotIn(QUICK_RUNNING["html_url"], output)

    def test_a_conflict_shows_in_enqueue_checks_past_a_failed_run_read(self) -> None:
        green = World(runs=[[self.NATIVE_GREEN]])
        failed = subprocess.CalledProcessError(1, "gh", "", "HTTP 502")
        with patch.dict(PULL, mergeable=False):
            for label, read in (("read", None), ("failed read", failed)):
                with (
                    self.subTest(label),
                    patch.object(
                        ci, "read_pr_runs", side_effect=read, wraps=ci.read_pr_runs
                    ),
                ):
                    _, output, _ = self.state(world=green)
                self.assertIn(
                    "enqueue checks: blocked: The PR conflicts with rust-migration",
                    output,
                )
        with patch.dict(PULL, mergeable=None):
            _, output, _ = self.state(world=green)
        self.assertEqual(output.splitlines()[-1], "enqueue checks: pass")

    def test_green_head_passes_enqueue_checks_only_as_checks(self) -> None:
        green = World(runs=[[self.NATIVE_GREEN]])
        code, output, calls = self.state(world=green)
        self.assertEqual(code, 0)
        self.assertEqual(output.splitlines()[-1], "enqueue checks: pass")
        self.assertFalse([call for call in calls if call[0] != "api"])
        red = replace(green, quick=quick_run("failure"))
        _, output, _ = self.state(world=red)
        self.assertIn("enqueue checks: blocked: Quick validation at", output)
        growth = {"kind": "growth", "counter": "tools_cpp", "added": {"t.cpp": 1}}
        _, output, _ = self.state(world=replace(green, records=[growth]))
        self.assertIn("enqueue checks: blocked: PR #170 at", output)
        self.assertIn("growth tools_cpp", output)

    def test_newest_run_below_head_is_shown_as_enqueue_reads_it(self) -> None:
        # Equal creation times resolve by id, in the gate and here alike.
        created = "2026-11-12T03:00:00Z"
        red = requested("rust", "c" * 32, created, "failure")
        red["id"] = 7
        green = requested("native", "e" * 32, created, "success")
        green["id"] = 8
        green["display_title"] = f"CI native PR 170 {'e' * 32}-{PREVIOUS}"
        world = World(runs=[[red, green]], commits=[PREVIOUS, HEAD])
        _, output, _ = self.state(world=world)
        lines = output.splitlines()
        self.assertIn(f"rust at head: failure {red['html_url']}", lines)
        self.assertIn(
            f"Newest requested run, native at {PREVIOUS[:10]}, 1 commit(s) below "
            f"head: success {green['html_url']}",
            lines,
        )
        self.assertEqual(lines[-1], "enqueue checks: pass")
        _, raw, _ = self.state("state", "170", "--json", world=world)
        newest = json.loads(raw)["newest_request"]
        self.assertEqual(
            (newest["profile"], newest["commit"], newest["behind"]),
            ("native", PREVIOUS, 1),
        )
        # With the ids swapped the red run at the head is the newest.
        swapped = replace(world, runs=[[{**red, "id": 9}, green]])
        _, output, _ = self.state(world=swapped)
        self.assertNotIn("Newest requested run", output)
        self.assertIn("enqueue checks: blocked: The newest requested run", output)
        _, raw, _ = self.state("state", "170", "--json", world=swapped)
        self.assertEqual(json.loads(raw)["newest_request"]["behind"], 0)

    def test_one_read_of_the_runs_serves_the_view_and_the_checks(self) -> None:
        # A run requested while state reads must not split its view from its
        # verdict.
        green = requested("native", "e" * 32, "2026-11-12T02:00:00Z", "success")
        green["display_title"] = f"CI native PR 170 {'e' * 32}-{PREVIOUS}"
        red = requested("native", "f" * 32, "2026-11-12T08:00:00Z", "failure")
        world = World(
            runs=[[green]], later_runs=[[red, green]], commits=[PREVIOUS, HEAD]
        )
        _, output, _ = self.state(world=world)
        self.assertEqual(self.listed, 1)
        self.assertIn(
            f"Newest requested run, native at {PREVIOUS[:10]}, 1 commit(s) below "
            f"head: success {green['html_url']}",
            output,
        )
        self.assertEqual(output.splitlines()[-1], "enqueue checks: pass")

    def test_moved_head_prints_no_mixed_view(self) -> None:
        code, output, _ = self.state(
            world=replace(self.world(), heads=[HEAD, PREVIOUS])
        )
        self.assertEqual(code, 1)
        (line,) = output.splitlines()
        self.assertIn(f"head moved from {HEAD} to {PREVIOUS}", line)
        self.assertTrue(line.endswith("run python3 tools/ci.py state 170 again"))

    def test_json_and_status_alias_show_the_same_facts(self) -> None:
        _, text, _ = self.state()
        _, alias, _ = self.state("status", "170")
        self.assertEqual(alias, text)
        _, raw, _ = self.state("state", "170", "--json")
        facts = json.loads(raw)
        self.assertEqual(facts["head"], HEAD)
        self.assertEqual(sorted(facts["requests"]), ["native", "rust"])
        self.assertEqual(facts["queue"], {"queued": False, "text": "not queued"})
        self.assertEqual(
            text.splitlines()[-1], "enqueue checks: " + facts["enqueue_checks"]
        )


JOB_URL = "https://github.com/example/fork/actions/runs/7/job/9"


RAW_LOG = (
    "﻿2026-11-12T01:00:00.1000000Z ##[group]Run actions/checkout\n"
    "2026-11-12T01:00:01.0000000Z checked out\n"
    "2026-11-12T01:00:05.0000000Z ##[group]Run cargo test\n"
    "2026-11-12T01:00:06.0000000Z \x1b[31merror[E0308]\x1b[0m: mismatched types\n"
    "  continuation of the error\n"
    "2026-11-12 not GitHub's envelope\n"
    "2026-11-12T01:00:06.5000000Z " + "x" * 400 + "\n"
    "2026-11-12T01:00:07.0000000Z ##[error]Process completed with exit code 101.\n"
    "2026-11-12T01:00:07.5000000Z Post job cleanup, in the same second\n"
    "2026-11-12T01:00:09.0000000Z Post job cleanup\n"
)


def log_step(
    number: int, name: str, conclusion: str, start: int, end: int
) -> ci_log.Step:
    """A step of a job of run 7, from second `start` past 01:00 to `end`."""
    return {
        "number": number,
        "name": name,
        "conclusion": conclusion,
        "started_at": f"2026-11-12T01:00:{start:02}Z",
        "completed_at": f"2026-11-12T01:00:{end:02}Z",
    }


def log_job(
    job_id: int = 9,
    attempt: int = 1,
    conclusion: str | None = "failure",
    steps: list[ci_log.Step] | None = None,
    name: str = "native / test",
) -> ci_log.Job:
    """A job of run 7 as the jobs API lists it, by default failing in step 2;
    without a conclusion it is still running."""
    if steps is None:
        steps = [
            log_step(1, "Checkout", "success", 0, 2),
            log_step(2, "Test", "failure", 5, 7),
            log_step(3, "Post", "success", 9, 10),
        ]
    url = JOB_URL if job_id == 9 else JOB_URL.replace("/9", f"/{job_id}")
    return {
        "id": job_id,
        "run_id": 7,
        "run_attempt": attempt,
        "name": name,
        "status": "in_progress" if conclusion is None else "completed",
        "conclusion": conclusion,
        "html_url": url,
        "steps": steps,
    }


def passed(job: ci_log.Job) -> list[ci_log.Step]:
    """The job's steps, each concluding success."""
    steps = [step.copy() for step in job.get("steps") or []]
    for step in steps:
        step["conclusion"] = "success"
    return steps


def log_run(
    attempt: int = 1, status: str = "completed", conclusion: str | None = "failure"
) -> ci_log.Run:
    """Run 7 as the runs API gives it."""
    return {
        "id": 7,
        "run_attempt": attempt,
        "status": status,
        "conclusion": conclusion,
        "html_url": "https://github.com/example/fork/actions/runs/7",
    }


class LogTests(unittest.TestCase):
    """ci.py log against recorded jobs and logs, with the cache in a temporary
    directory (P2)."""

    RUN = log_run()

    def setUp(self) -> None:
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.cache = Path(directory.name)
        patcher = patch.object(ci_log, "LOGS", self.cache)
        patcher.start()
        self.addCleanup(patcher.stop)

    def log(
        self,
        *argv: str,
        jobs: list[ci_log.Job],
        logs: Iterable[str | None] = (RAW_LOG,),
        run: ci_log.Run | None = None,
    ) -> tuple[int, str, list[int]]:
        """Run `ci.py log ARGV`; `logs` are the successive downloads."""
        answers = iter(logs)
        downloads: list[int] = []

        def download(_repository: str, job_id: int) -> str | None:
            downloads.append(job_id)
            return next(answers)

        def api(_repository: str, path: str) -> object:
            if path == "actions/runs/7":
                return run or self.RUN
            (job,) = [j for j in jobs if path == f"actions/jobs/{j['id']}"]
            return job

        pages = json.dumps([{"jobs": jobs[:1]}, {"jobs": jobs[1:]}])
        with (
            patch.object(ci, "api", side_effect=api),
            patch.object(ci, "gh", return_value=pages),
            patch.object(ci_log, "download", side_effect=download),
            patch("sys.argv", ["ci.py", *argv, "--repo", "example/fork"]),
            patch("builtins.print") as printed,
        ):
            code = ci.main()
        output = "\n".join(str(c.args[0]) for c in printed.call_args_list)
        return code, output, downloads

    def test_failing_step_without_colour_or_stamps_and_one_download(self) -> None:
        jobs = [log_job(8, conclusion="success", steps=[], name="quick")]
        code, output, downloads = self.log("log", "7", jobs=[*jobs, log_job()])
        self.assertEqual(code, 0)
        self.assertNotIn("\x1b", output)
        self.assertNotIn("01:00:06", output)
        self.assertIn(f"== native / test (failure): {JOB_URL}", output)
        self.assertIn("Failing step: 2 Test (failure)", output)
        self.assertIn("  4: error[E0308]: mismatched types", output)
        self.assertIn("  8: ##[error]Process completed with exit code 101.", output)
        # Only stamps in GitHub's envelope are removed; unstamped lines stay in
        # their step; long lines are cut; other steps' lines are left out.
        self.assertIn("  6: 2026-11-12 not GitHub's envelope", output)
        self.assertIn("  5:   continuation of the error", output)
        self.assertIn("x" * ci_log.WIDTH + " [cut]", output)
        self.assertNotIn("checked out", output)
        self.assertNotIn("Post job cleanup", output)
        self.assertNotIn("still running", output)
        cached = self.cache / "example/fork/7/attempt-1/9.log"
        self.assertEqual(cached.read_text(), RAW_LOG)
        self.assertEqual(downloads, [9])
        # Later reads, filtered or raw, come from the cache.
        _, grepped, again = self.log(
            "logs", "7", "--grep", "mismatch", jobs=[log_job()]
        )
        self.assertEqual(
            grepped.splitlines()[-1], "  4: error[E0308]: mismatched types"
        )
        _, full, _ = self.log("log", JOB_URL, "--full", jobs=[log_job()])
        self.assertIn("\x1b[31merror[E0308]", full)
        self.assertEqual(again, [])

    def test_unavailable_or_empty_log_is_not_cached(self) -> None:
        cached = self.cache / "example/fork/7/attempt-1/9.log"
        _, output, _ = self.log("log", "7", jobs=[log_job()], logs=[None])
        self.assertIn("No log: GitHub has no log for it yet (404)", output)
        self.assertIn(f"it was not cached. Job: {JOB_URL}", output)
        self.assertFalse(cached.exists())
        _, output, _ = self.log("log", "7", jobs=[log_job()], logs=["\n"])
        self.assertIn("GitHub served an empty log", output)
        self.assertFalse(cached.exists())
        _, output, downloads = self.log("log", "7", jobs=[log_job()])
        self.assertIn("Failing step: 2 Test", output)
        self.assertEqual(downloads, [9])
        self.assertTrue(cached.exists())

    def test_download_tells_a_missing_log_from_an_api_error(self) -> None:
        def result(code: int, stdout: bytes, stderr: bytes) -> object:
            return subprocess.CompletedProcess(["gh"], code, stdout, stderr)

        with patch.object(ci_log.subprocess, "run") as run:
            run.return_value = result(1, b"", b"gh: Not Found (HTTP 404)")
            self.assertIsNone(ci_log.download("example/fork", 9))
            run.return_value = result(1, b"partial", b"gh: Server Error (HTTP 502)")
            with self.assertRaises(subprocess.CalledProcessError):
                ci_log.download("example/fork", 9)
            run.return_value = result(0, b"ok \xff", b"")
            self.assertEqual(ci_log.download("example/fork", 9), "ok �")
        failed = subprocess.CalledProcessError(1, ["gh"], "", "HTTP 502")
        with patch.object(ci_log, "download", side_effect=failed):
            with self.assertRaises(subprocess.CalledProcessError):
                ci_log.job_log("example/fork", log_job())
        self.assertEqual(list(self.cache.rglob("*")), [])

    def test_second_attempt_reads_its_own_log(self) -> None:
        first = self.cache / "example/fork/7/attempt-1/9.log"
        first.parent.mkdir(parents=True)
        first.write_text("2026-11-12T01:00:06.0000000Z error: first attempt\n")
        retried = log_job(19, attempt=2)
        run = log_run(attempt=2)
        _, output, downloads = self.log("log", "7", jobs=[retried], run=run)
        self.assertIn("Run 7 attempt 2 (failure)", output)
        self.assertIn("mismatched types", output)
        self.assertNotIn("first attempt", output)
        self.assertEqual(downloads, [19])
        self.assertTrue((self.cache / "example/fork/7/attempt-2/19.log").exists())

    def test_two_writers_publish_the_same_log(self) -> None:
        path = self.cache / "example/fork/7/attempt-1/9.log"
        both = threading.Barrier(2, timeout=5)
        replace = os.replace
        errors: list[BaseException] = []

        def meet_then_replace(source: str, target: Path) -> None:
            both.wait()
            replace(source, target)

        def writer() -> None:
            try:
                ci_log.store(path, RAW_LOG)
            except BaseException as error:
                errors.append(error)

        with patch.object(ci_log.os, "replace", side_effect=meet_then_replace):
            threads = [threading.Thread(target=writer) for _ in range(2)]
            for thread in threads:
                thread.start()
            for thread in threads:
                thread.join()
        self.assertEqual(errors, [])
        self.assertEqual(path.read_text(), RAW_LOG)
        self.assertEqual(list(path.parent.iterdir()), [path])

    def test_failed_write_leaves_no_temporary_file(self) -> None:
        path = self.cache / "example/fork/7/attempt-1/9.log"
        with (
            patch.object(ci_log.os, "replace", side_effect=OSError("disk full")),
            self.assertRaises(OSError),
        ):
            ci_log.store(path, RAW_LOG)
        self.assertEqual(list(path.parent.iterdir()), [])

    def test_attempt_url_reads_that_attempt_not_the_latest(self) -> None:
        first = log_job()
        rerun = log_job(19, attempt=2, conclusion="success", steps=passed(first))
        runs = {
            "actions/runs/7": log_run(attempt=2, conclusion="success"),
            "actions/runs/7/attempts/1": log_run(),
        }

        def gh(*args: str) -> str:
            jobs = [first] if "/attempts/1/jobs" in args[-1] else [rerun]
            return json.dumps([{"jobs": jobs}])

        url = "https://github.com/example/fork/actions/runs/7/attempts/1"
        with (
            patch.object(ci, "api", side_effect=lambda _, path: runs[path]),
            patch.object(ci, "gh", side_effect=gh),
            patch.object(ci_log, "download", return_value=RAW_LOG),
            patch("sys.argv", ["ci.py", "log", url]),
            patch("builtins.print") as printed,
        ):
            self.assertEqual(ci.main(), 0)
        output = "\n".join(str(c.args[0]) for c in printed.call_args_list)
        self.assertIn("Run 7 attempt 1 (failure)", output)
        self.assertIn("Failing step: 2 Test (failure)", output)
        self.assertTrue((self.cache / "example/fork/7/attempt-1/9.log").exists())

    def test_cancelled_job_without_a_failed_step_shows_its_tail(self) -> None:
        lost = log_job(conclusion="cancelled", steps=passed(log_job()))
        _, output, _ = self.log("log", "7", jobs=[lost])
        self.assertIn("== native / test (cancelled)", output)
        self.assertIn("No failed step: the job ended cancelled", output)
        self.assertIn("Post job cleanup", output)

    def test_running_jobs_are_named_and_have_no_log_yet(self) -> None:
        running = log_job(
            10,
            conclusion=None,
            steps=[],
            name="native / simulation (1)",
        )
        run = log_run(status="in_progress", conclusion=None)
        _, output, _ = self.log("log", "7", jobs=[log_job(), running], run=run)
        self.assertIn("Run 7 attempt 1 (in_progress)", output)
        self.assertIn(
            "1 jobs still running: the failures shown may not be the last", output
        )
        self.assertIn("docs/workflow.md (Removal)", output)
        self.assertIn("Failing step: 2 Test", output)
        _, output, downloads = self.log(
            "log", "7", "--job", "simulation", jobs=[log_job(), running], run=run
        )
        self.assertIn(
            "No log: the job is still running; GitHub serves no log yet", output
        )
        self.assertIn(running["html_url"], output)
        self.assertEqual(downloads, [])
        _, output, _ = self.log("log", "7", jobs=[running], run=run)
        self.assertIn("No failed job yet", output)

    def test_targets_name_a_run_a_job_or_a_request(self) -> None:
        url = "https://github.com/example/fork/actions/runs/7/attempts/2"
        args = argparse.Namespace(pr=None, target=url, repo=None, profile=None)
        self.assertEqual(ci.log_target(args), ci.LogTarget("example/fork", 7, 2))
        args.target = JOB_URL
        self.assertEqual(ci.log_target(args), ci.LogTarget("example/fork", 7, None, 9))
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "request.json"
            ci.write_request(
                path, {"schema_version": 1, "repository": "example/fork", "run_id": 7}
            )
            args.target = str(path)
            with patch.object(ci, "api", return_value=self.RUN):
                self.assertEqual(ci.log_target(args), ci.LogTarget("example/fork", 7))
        args.target = None
        with self.assertRaisesRegex(ValueError, "python3 tools/ci.py log --pr N"):
            ci.log_target(args)

    def test_pr_names_the_run_it_selected(self) -> None:
        rust = requested("rust", "c" * 32, "2026-11-12T02:00:00Z")
        group = {
            "id": 3,
            "head_branch": f"gh-readonly-queue/rust-migration/pr-170-{BASE}",
            "head_sha": MERGE,
            "created_at": "2026-11-12T03:00:00Z",
            "run_attempt": 2,
            "html_url": "https://github.com/example/fork/actions/runs/3",
        }
        answers = {
            "pulls/170": dict(PULL, created_at="2026-11-11T00:00:00Z"),
            f"commits/{MERGE}": {"parents": [{"sha": PARENT}, {"sha": PREVIOUS}]},
        }
        with (
            patch.object(ci, "api", side_effect=lambda _, path: answers[path]),
            patch.object(
                ci,
                "dispatched_runs",
                return_value=[ci.DispatchedRun(rust, "rust", f"{'c' * 32}-{HEAD}")],
            ),
            patch.object(ci, "queue_runs", return_value=[group]),
            patch("builtins.print") as printed,
        ):
            self.assertEqual(ci.pr_run("example/fork", 170, None), 3)
            self.assertEqual(ci.pr_run("example/fork", 170, "rust"), 2)
        lines = [str(c.args[0]) for c in printed.call_args_list]
        self.assertEqual(
            lines[0],
            "Selected the newest merge-group run for PR #170: run 3 attempt 2, "
            f"tested head {PREVIOUS} (PR head {HEAD}): "
            "https://github.com/example/fork/actions/runs/3",
        )
        self.assertIn("Also found: requested rust run 2", lines[1])
        self.assertIn(
            f"requested rust run for PR #170: run 2 attempt 1, tested head {HEAD}",
            lines[2],
        )

    def test_failed_wait_prints_the_summary_and_keeps_its_status(self) -> None:
        record = {"repository": "example/fork", "profile": "native", "head": HEAD}
        failing = dict(self.RUN, status="in_progress", failed_jobs=[log_job()])
        argv = ["ci.py", "wait", "request.json"]
        for summary, expected in (
            (["Run 7 attempt 1 (failure)", "Failing step: 2 Test"], "Failing step"),
            (
                subprocess.CalledProcessError(1, ["gh"], "", "HTTP 502"),
                "Could not read",
            ),
        ):
            with (
                patch.object(ci, "status", return_value=(record, failing)),
                patch.object(ci, "log_lines", side_effect=[summary]),
                patch("sys.argv", argv),
                patch("builtins.print") as printed,
            ):
                self.assertEqual(ci.main(), 1)
            output = "\n".join(str(c.args[0]) for c in printed.call_args_list)
            self.assertIn("Failed child jobs: native / test", output)
            self.assertIn(expected, output.splitlines()[-1])
        # A failure that is not the run's (a moved head) prints no summary.
        with (
            patch.object(ci, "status", side_effect=ValueError("PR head changed")),
            patch.object(ci, "log_lines") as lines,
            patch("sys.argv", argv),
            patch("builtins.print"),
        ):
            self.assertEqual(ci.main(), 1)
        lines.assert_not_called()


def attribution(agent: str) -> str:
    return f"Agent: {agent} | Model: m-1 | Reasoning effort: high"


class CommentTests(unittest.TestCase):
    """ci.py comment against recorded comments (P4)."""

    def run_comment(
        self, github: FakeComments, *argv: str, body: str | None = None
    ) -> tuple[int, str, str]:
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "status.md"
            if body is not None:
                path.write_text(body)
                argv = (*argv, "--body-file", str(path))
            with (
                patch.object(status_comment, "gh", side_effect=github.gh),
                patch(
                    "sys.argv", ["ci.py", "comment", *argv, "--repo", "example/fork"]
                ),
                patch("sys.stdout", new_callable=io.StringIO) as out,
                patch("sys.stderr", new_callable=io.StringIO) as err,
            ):
                code = ci.main()
        return code, out.getvalue(), err.getvalue()

    def test_lone_review_report_is_neither_chosen_nor_overwritten(self) -> None:
        report = review(HEAD, "/root/rev", "Disposition: accepted, whole PR")
        github = FakeComments([(report, ACCOUNT)])
        code, out, _ = self.run_comment(github, "170", "--agent", "/root/rev", "--show")
        self.assertEqual(code, 0)
        self.assertIn("No status comment for /root/rev on PR #170.", out)
        self.assertNotIn("1000", out)
        code, out, _ = self.run_comment(
            github,
            "170",
            "--agent",
            "/root/rev",
            "--model",
            "m-1",
            "--effort",
            "high",
            body="Status: re-check started",
        )
        self.assertEqual(code, 0)
        self.assertEqual([w[0] for w in github.writes], ["POST"])
        self.assertEqual(github.store[0]["body"], report)
        self.assertEqual(
            github.store[1]["body"],
            "<!-- status comment: /root/rev -->\nStatus: re-check started\n\n"
            + attribution("/root/rev"),
        )
        self.assertIn("Show it again: python3 tools/ci.py comment 170 --repo", out)

    def test_a_resumed_agent_takes_over_the_stopped_agents_comment(self) -> None:
        """A resumed task keeps one status comment (#1142, #1143, #1144): the
        new agent takes the stopped one's over, and the comment says whose it
        was through every later write."""
        old = (
            "<!-- status comment: /root/a -->\nStatus: review fixes\n\n"
            + attribution("/root/a")
        )
        github = FakeComments([("unrelated", "someone"), (old, ACCOUNT)])
        flags = ("170", "--agent", "/root/b", "--take-over", "1001")
        code, out, _ = self.run_comment(
            github, *flags, "--model", "m-1", "--effort", "high"
        )
        self.assertEqual(code, 0)
        self.assertIn("Took over /root/a's status comment", out)
        self.assertEqual(
            [w[:2] for w in github.writes],
            [("PATCH", "repos/example/fork/issues/comments/1001")],
        )
        taken = (
            "<!-- status comment: /root/b -->\nTaken over from /root/a.\n\n"
            "Status: review fixes\n\n" + attribution("/root/b")
        )
        self.assertEqual(github.store[1]["body"], taken)
        # --show leaves the line out and names it; a later write puts it back,
        # once, whether or not the body brings it.
        code, out, err = self.run_comment(github, "170", "--agent", "/root/b", "--show")
        self.assertEqual(
            out.strip(), "Status: review fixes\n\n" + attribution("/root/b")
        )
        self.assertIn("Taken over from /root/a", err)
        for label, body in (
            ("--show's body", out),
            ("a body with the line", "Taken over from /root/a.\n\n" + out),
        ):
            with self.subTest(label):
                code, _, _ = self.run_comment(
                    github, "170", "--agent", "/root/b", body=body
                )
                self.assertEqual(code, 0)
                self.assertEqual(github.store[1]["body"], taken)
        # With --body-file, that body.
        github = FakeComments([(old, ACCOUNT)])
        code, _, _ = self.run_comment(
            github,
            *flags[:-1],
            "1000",
            body="Status: resumed\n" + attribution("/root/b"),
        )
        self.assertEqual(
            github.store[0]["body"],
            "<!-- status comment: /root/b -->\nTaken over from /root/a.\n\n"
            "Status: resumed\n" + attribution("/root/b"),
        )

    def test_a_take_over_refuses_what_it_may_not_take(self) -> None:
        old = "<!-- status comment: /root/a -->\nStatus\n\n" + attribution("/root/a")
        mine = "<!-- status comment: /root/b -->\nMine\n\n" + attribution("/root/b")
        report = review(HEAD, "/root/a", "Disposition: accepted, whole PR")
        elsewhere = FakeComments.comment(1000, old, issue=171)
        options = ("--model", "m-1", "--effort", "high")
        cases: list[tuple[str, list[tuple[str, str]], tuple[str, ...], str]] = [
            (
                "another account's",
                [(old, "someone")],
                options,
                "was written by someone",
            ),
            (
                "unmarked",
                [("Status\n" + attribution("/root/a"), ACCOUNT)],
                options,
                "no status-comment marker",
            ),
            (
                "already this agent's",
                [(mine, ACCOUNT)],
                options,
                "is already /root/b's",
            ),
            (
                "a report",
                [("<!-- status comment: /root/a -->\n" + report, ACCOUNT)],
                options,
                "review report",
            ),
            (
                "this agent has one",
                [(old, ACCOUNT), (mine, ACCOUNT)],
                options,
                "would leave two",
            ),
            (
                "no attribution for the new agent",
                [(old, ACCOUNT)],
                (),
                "pass --model and --effort",
            ),
        ]
        for label, bodies, extra, reason in cases:
            with self.subTest(label):
                github = FakeComments(bodies)
                code, _, err = self.run_comment(
                    github, "170", "--agent", "/root/b", "--take-over", "1000", *extra
                )
                self.assertEqual(code, 1)
                self.assertIn(reason, err)
                self.assertEqual(github.writes, [])
        with self.subTest("on another PR"):
            github = FakeComments([(old, ACCOUNT)])
            github.reads_by_id[1000] = elsewhere
            code, _, err = self.run_comment(
                github, "170", "--agent", "/root/b", "--take-over", "1000", *options
            )
            self.assertIn("not PR #170", err)
            self.assertEqual(github.writes, [])
        with self.subTest("the earlier agent's attribution in the body"):
            github = FakeComments([(old, ACCOUNT)])
            code, _, err = self.run_comment(
                github,
                "170",
                "--agent",
                "/root/b",
                "--take-over",
                "1000",
                body="Status\n" + attribution("/root/a"),
            )
            self.assertIn("attribution names /root/a, not /root/b", err)
            self.assertEqual(github.writes, [])
        # The last read before the write is one fresh listing, which shows both
        # that no status comment of /root/b has appeared and that the comment
        # taken is unchanged: a comment or an edit landing at any earlier read
        # is refused.
        github = Racing([(old, ACCOUNT)], mine, at=0)
        code, _, _ = self.run_comment(
            github, "170", "--agent", "/root/b", "--take-over", "1000", *options
        )
        self.assertEqual(code, 0)
        self.assertEqual(github.reads[-2:], ["comments?per_page=100", "PATCH"])
        reads = len(github.reads) - 1
        for at in range(1, reads + 1):
            for edit in (False, True):
                with self.subTest(f"{'an edit' if edit else 'a comment'} at read {at}"):
                    late = "edited" if edit else mine
                    github = Racing([(old, ACCOUNT)], late, at, edit)
                    code, _, err = self.run_comment(
                        github,
                        "170",
                        "--agent",
                        "/root/b",
                        "--take-over",
                        "1000",
                        *options,
                    )
                    self.assertEqual((code, github.writes), (1, []), github.reads)
        for ids in ("1000", "0"):
            with self.subTest(f"--take-over {ids} beside --show"):
                github = FakeComments([(old, ACCOUNT)])
                code, _, err = self.run_comment(
                    github, "170", "--agent", "/root/b", "--take-over", ids, "--show"
                )
                self.assertEqual((code, github.writes), (1, []))

    def test_marked_comment_is_replaced_and_found_again(self) -> None:
        marked = "<!-- status comment: /root/a -->\nStatus: old\n\n" + attribution(
            "/root/a"
        )
        github = FakeComments([("unrelated", "someone"), (marked, ACCOUNT)])
        new = "Status: new\n\n" + attribution("/root/a")
        code, out, _ = self.run_comment(github, "170", "--agent", "/root/a", body=new)
        self.assertEqual(code, 0)
        self.assertEqual(
            github.writes[0][:2], ("PATCH", "repos/example/fork/issues/comments/1001")
        )
        self.assertEqual(
            github.store[1]["body"], "<!-- status comment: /root/a -->\n" + new
        )
        self.assertIn("#issuecomment-1001", out)
        code, out, err = self.run_comment(github, "170", "--agent", "/root/a", "--show")
        self.assertEqual(out.strip(), new)
        self.assertIn("Status comment: https://github.com/example/fork/pull/170", err)

    def test_change_since_the_first_read_refuses_the_patch(self) -> None:
        marked = "<!-- status comment: /root/a -->\nStatus\n\n" + attribution("/root/a")
        github = FakeComments([(marked, ACCOUNT)])
        github.reads_by_id[1000] = FakeComments.comment(
            1000, marked, updated="2026-11-12T03:00:00Z"
        )
        code, _, err = self.run_comment(
            github,
            "170",
            "--agent",
            "/root/a",
            body="Status: mine\n" + attribution("/root/a"),
        )
        self.assertEqual(code, 1)
        self.assertIn("changed since it was read", err)
        self.assertEqual(github.writes, [])

    def test_several_marked_comments_are_listed_not_chosen(self) -> None:
        marked = "<!-- status comment: /root/a -->\nStatus\n\n" + attribution("/root/a")
        github = FakeComments([(marked, ACCOUNT), (marked, ACCOUNT)])
        for extra in (("--show",), ("--model", "m-1", "--effort", "high")):
            code, _, err = self.run_comment(
                github,
                "170",
                "--agent",
                "/root/a",
                *extra,
                body=None if extra[0] == "--show" else "x",
            )
            self.assertEqual(code, 1)
            self.assertIn("2 status comments for /root/a on PR #170: 1000 ", err)
            self.assertIn("#issuecomment-1001", err)
        self.assertEqual(github.writes, [])

    def test_agent_paths_match_exactly(self) -> None:
        marked = "<!-- status comment: /root/ab -->\nStatus\n\n" + attribution(
            "/root/ab"
        )
        github = FakeComments(
            [(marked, ACCOUNT), ("Old status\n" + attribution("/root/ab"), ACCOUNT)]
        )
        code, out, _ = self.run_comment(github, "170", "--agent", "/root/a", "--show")
        self.assertIn("No status comment for /root/a", out)
        self.assertNotIn("1001", out)
        code, _, err = self.run_comment(
            github, "170", "--agent", "/root/a", body="x\n" + attribution("/root/ab")
        )
        self.assertIn("attribution names /root/ab, not /root/a", err)
        code, _, _ = self.run_comment(
            github,
            "170",
            "--agent",
            "/root/a",
            "--model",
            "m-1",
            "--effort",
            "high",
            body="x",
        )
        self.assertEqual(code, 0)
        self.assertEqual([w[0] for w in github.writes], ["POST"])
        self.assertTrue(
            github.store[0]["body"].startswith("<!-- status comment: /root/ab -->")
        )

    def test_forged_or_conflicting_attribution_is_refused(self) -> None:
        forged = "<!-- status comment: /root/a -->\nForged\n\n" + attribution("/root/a")
        github = FakeComments([(forged, "someone-else")])
        refusals = {
            "x\n"
            + attribution("/root/a")
            + "\n"
            + attribution("/root/a"): "exactly one",
            "x\nAgent: /root/a | Model: m-1": "exactly one",
            "<!-- status comment: /root/b -->\nx\n" + attribution("/root/a"): "marker",
            "x": "pass --model and --effort",
        }
        for body, reason in refusals.items():
            code, _, err = self.run_comment(
                github, "170", "--agent", "/root/a", body=body
            )
            self.assertEqual(code, 1, body)
            self.assertIn(reason, err)
        code, _, err = self.run_comment(
            github,
            "170",
            "--agent",
            "/root/a",
            "--model",
            "m-2",
            body="x\n" + attribution("/root/a"),
        )
        self.assertIn("conflicts with the body's line", err)
        self.assertEqual(github.writes, [])
        # Another account's marker is not this agent's status comment.
        code, _, _ = self.run_comment(
            github, "170", "--agent", "/root/a", body="Mine\n" + attribution("/root/a")
        )
        self.assertEqual([w[0] for w in github.writes], ["POST"])
        self.assertEqual(github.store[0]["body"], forged)

    def test_create_that_times_out_after_landing_is_found_not_repeated(self) -> None:
        github = FakeComments([], post="times out")
        body = "Status\n" + attribution("/root/a")
        code, out, _ = self.run_comment(github, "170", "--agent", "/root/a", body=body)
        self.assertEqual(code, 0)
        self.assertIn("did not answer", out)
        self.assertIn("#issuecomment-2000", out)
        self.assertEqual([w[0] for w in github.writes], ["POST"])
        failing = FakeComments([], post="fails")
        code, _, err = self.run_comment(failing, "170", "--agent", "/root/a", body=body)
        self.assertEqual(code, 1)
        self.assertIn("none is on PR #170; run the same command again", err)
        self.assertEqual([w[0] for w in failing.writes], ["POST"])
        # A refusal shows GitHub's reason, and a repeat would meet it again.
        for status, repeat in (("422", False), ("502", True), ("429", True)):
            refusal = f"gh: Body is too long (HTTP {status})"
            with self.subTest(status=status):
                refused = FakeComments([], post="fails", reason=refusal)
                code, _, err = self.run_comment(
                    refused, "170", "--agent", "/root/a", body=body
                )
                self.assertEqual(code, 1)
                self.assertIn(refusal, err)
                self.assertEqual("run the same command again" in err, repeat)

    def test_show_with_nothing_to_show_creates_nothing(self) -> None:
        github = FakeComments([])
        code, out, _ = self.run_comment(github, "170", "--agent", "/root/a", "--show")
        self.assertEqual(code, 0)
        self.assertIn("No status comment for /root/a on PR #170.", out)
        self.assertIn("--body-file FILE --model MODEL --effort EFFORT", out)
        self.assertEqual(github.writes, [])
        code, _, err = self.run_comment(github, "171", "--agent", "/root/a", "--show")
        self.assertIn("#171 is an issue; name it with --issue", err)
        code, out, _ = self.run_comment(
            github, "--issue", "171", "--agent", "/root/a", "--show"
        )
        self.assertIn("on issue #171", out)

    def test_a_plan_review_is_a_report(self) -> None:
        """`Reviewed plan:` is a report header too (#1063), in every form the
        report writer accepts."""
        plan = (
            "Reviewed plan: #171 at 1007aa96f8\n\n"
            + attribution("/root/rev")
            + "\n\nplan accepted"
        )
        bold = plan.replace("Reviewed plan:", "**Reviewed plan:**")
        self.assertEqual(review_report.reviewed_plan(bold), (171, "1007aa96f8"))
        for body in (plan, bold):
            self.assertTrue(status_comment.is_report(body))


class ReportTests(unittest.TestCase):
    """ci.py report: post or replace a review report from a file (#1063)."""

    REPORT = review(HEAD, "/root/rev", "Disposition: accepted, whole PR behaviour")

    def run_report(
        self,
        github: FakeComments,
        *argv: str,
        body: str | None = None,
        ledger: Path | None = None,
    ) -> tuple[int, str, str]:
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "report.md"
            ledger_dir = ledger if ledger is not None else Path(directory) / "ledger"
            if body is not None:
                path.write_text(body)
                argv = (*argv, "--body-file", str(path))
            with (
                patch.object(status_comment, "gh", side_effect=github.gh),
                patch.object(review_report_comment, "ISSUE_LEDGER", ledger_dir),
                patch("sys.argv", ["ci.py", "report", *argv, "--repo", "example/fork"]),
                patch("sys.stdout", new_callable=io.StringIO) as out,
                patch("sys.stderr", new_callable=io.StringIO) as err,
            ):
                code = ci.main()
        return code, out.getvalue(), err.getvalue()

    def test_no_report_posts_the_body_unchanged(self) -> None:
        github = FakeComments([])
        code, out, _ = self.run_report(
            github, "170", "--agent", "/root/rev", body=self.REPORT + "\n"
        )
        self.assertEqual(code, 0)
        self.assertEqual(
            github.writes,
            [
                (
                    "POST",
                    "repos/example/fork/issues/170/comments",
                    {"body": self.REPORT + "\n"},
                )
            ],
        )
        self.assertIn("#issuecomment-2000", out)
        code, out, _ = self.run_report(github, "170", "--agent", "/root/rev", "--show")
        self.assertEqual(out, self.REPORT + "\n\n")

    def test_one_report_is_patched_unless_it_changed_since_read(self) -> None:
        old = review(HEAD, "/root/rev", "Disposition: findings to remediate, whole PR")
        status = "<!-- status comment: /root/rev -->\nStatus\n" + attribution(
            "/root/rev"
        )
        other = review(HEAD, "/root/other", "Disposition: accepted, whole PR porting")
        github = FakeComments([(other, ACCOUNT), (status, ACCOUNT), (old, ACCOUNT)])
        code, _, _ = self.run_report(
            github, "170", "--agent", "/root/rev", body=self.REPORT
        )
        self.assertEqual(code, 0)
        self.assertEqual(
            github.writes,
            [
                (
                    "PATCH",
                    "repos/example/fork/issues/comments/1002",
                    {"body": self.REPORT},
                )
            ],
        )
        # Another agent's report and the agent's own status comment are left alone.
        self.assertEqual([c["body"] for c in github.store[:2]], [other, status])
        changed = FakeComments([(old, ACCOUNT)])
        changed.reads_by_id[1000] = FakeComments.comment(
            1000, old, updated="2026-11-12T03:00:00Z"
        )
        code, _, err = self.run_report(
            changed, "170", "--agent", "/root/rev", body=self.REPORT
        )
        self.assertEqual(code, 1)
        self.assertIn("changed since it was read", err)
        self.assertEqual(changed.writes, [])

    def test_two_reports_by_the_agent_are_refused_and_listed(self) -> None:
        github = FakeComments([(self.REPORT, ACCOUNT), (self.REPORT, ACCOUNT)])
        code, _, err = self.run_report(
            github, "170", "--agent", "/root/rev", body=self.REPORT
        )
        self.assertEqual(code, 1)
        self.assertIn("2 reports by /root/rev on PR #170: 1000", err)
        self.assertIn("#issuecomment-1001", err)
        self.assertEqual(github.writes, [])

    def test_a_body_the_readers_cannot_read_is_refused_before_any_write(self) -> None:
        fenced = (
            f"Reviewed commit: {HEAD}\n```\n{attribution('/root/rev')}\n```\n"
            "Disposition: accepted, whole PR"
        )
        for body, refusal in (
            ("Findings: none\n" + self.REPORT, "opens with `Reviewed commit: <sha>`"),
            (
                review(HEAD, "/root/other", "Disposition: accepted"),
                "has ['/root/other']",
            ),
            (fenced, "has none"),
            # An attribution inside a sentence or a four-backtick fence is none
            # (review of #1065).
            (
                f"Reviewed commit: {HEAD}\nAs {attribution('/root/rev')} said.\n"
                "Disposition: accepted, whole PR",
                "has none",
            ),
            (fenced.replace("```", "````"), "has none"),
            # A mixed closer does not close a fence, and an unclosed fence runs
            # to the end (re-check of #1065).
            (
                f"Reviewed commit: {HEAD}\n````\n````~\n{attribution('/root/rev')}\n"
                "````\nDisposition: accepted, whole PR",
                "has none",
            ),
            (
                f"Reviewed commit: {HEAD}\n```\n{attribution('/root/rev')}\n"
                "Disposition: accepted, whole PR",
                "has none",
            ),
            (review(HEAD, "/root/rev", "Looks fine."), "gives no disposition"),
            (
                f"Reviewed plan: #170 at {HEAD}\n{attribution('/root/rev')}\nplan accepted",
                "opens with `Reviewed commit: <sha>`",
            ),
        ):
            github = FakeComments([])
            with self.subTest(refusal):
                code, _, err = self.run_report(
                    github, "170", "--agent", "/root/rev", body=body
                )
                self.assertEqual(code, 1)
                self.assertIn(refusal, err)
                self.assertEqual(github.writes, [])
        # A fenced attribution alone cannot make a report of unknown authorship.
        self.assertEqual(review_report.agent(fenced), review_report.UNKNOWN)

    def test_a_plan_review_goes_on_its_issue(self) -> None:
        plan = f"Reviewed plan: #171 at {HEAD}\n\n{attribution('/root/rev')}\n\nplan accepted"
        github = FakeComments([])
        code, _, err = self.run_report(
            github, "--issue", "171", "--agent", "/root/rev", body=plan
        )
        self.assertEqual((code, err), (0, ""))
        self.assertEqual(
            github.writes,
            [("POST", "repos/example/fork/issues/171/comments", {"body": plan})],
        )
        for body in (
            plan.replace("#171", "#170"),
            plan.replace("plan accepted", "accepted"),
            plan.replace("plan accepted", "plan acceptedly"),
        ):
            code, _, _ = self.run_report(
                FakeComments([]), "--issue", "171", "--agent", "/root/rev", body=body
            )
            self.assertEqual(code, 1)

    def test_a_create_that_does_not_answer_finds_the_landed_report(self) -> None:
        github = FakeComments([], post="times out")
        code, out, _ = self.run_report(
            github, "170", "--agent", "/root/rev", body=self.REPORT
        )
        self.assertEqual(code, 0)
        self.assertIn("did not answer", out)
        self.assertIn("#issuecomment-2000", out)
        self.assertEqual([w[0] for w in github.writes], ["POST"])

    def test_issue_plan_report_from_fresh_checkout_appends_even_with_existing_reports(
        self,
    ) -> None:
        first = f"Reviewed plan: #171 at {HEAD}\n\n{attribution('/root/rev')}\n\nfindings to remediate"
        second = f"Reviewed plan: #171 at {HEAD}\n\n{attribution('/root/rev')}\n\nplan accepted"
        # Existing report from an earlier checkout: a fresh checkout posts a new comment.
        github = FakeComments([(first, ACCOUNT)])
        code, out, err = self.run_report(
            github, "--issue", "171", "--agent", "/root/rev", body=second
        )
        self.assertEqual((code, err), (0, ""))
        self.assertEqual([w[0] for w in github.writes], ["POST"])
        self.assertEqual(github.store[0]["body"], first)
        self.assertEqual(github.store[1]["body"], second)
        self.assertIn("#issuecomment-2001", out)
        # With two existing reports on the issue, a third checkout still appends and refuses nothing.
        code, out, err = self.run_report(
            github, "--issue", "171", "--agent", "/root/rev", body=second
        )
        self.assertEqual((code, err), (0, ""))
        self.assertEqual([w[0] for w in github.writes], ["POST", "POST"])
        self.assertEqual(len(github.store), 3)
        # --show from a fresh checkout prints the newest and lists the others on stderr.
        code, out, err = self.run_report(
            github, "--issue", "171", "--agent", "/root/rev", "--show"
        )
        self.assertEqual(code, 0)
        self.assertEqual(out.strip(), second)
        self.assertIn("#issuecomment-1000", err)
        self.assertIn("#issuecomment-2001", err)

    def test_issue_plan_report_rewrite_from_same_checkout_patches_only_its_own(
        self,
    ) -> None:
        earlier = f"Reviewed plan: #171 at {HEAD}\n\n{attribution('/root/rev')}\n\nfindings to remediate"
        draft = f"Reviewed plan: #171 at {HEAD}\n\n{attribution('/root/rev')}\n\nfindings to remediate"
        revised = f"Reviewed plan: #171 at {HEAD}\n\n{attribution('/root/rev')}\n\nplan accepted"
        github = FakeComments([(earlier, ACCOUNT)])
        with tempfile.TemporaryDirectory() as checkout_ledger:
            ledger = Path(checkout_ledger)
            code, _, err = self.run_report(
                github,
                "--issue",
                "171",
                "--agent",
                "/root/rev",
                body=draft,
                ledger=ledger,
            )
            self.assertEqual((code, err), (0, ""))
            self.assertEqual([w[0] for w in github.writes], ["POST"])
            code, _, err = self.run_report(
                github,
                "--issue",
                "171",
                "--agent",
                "/root/rev",
                body=revised,
                ledger=ledger,
            )
            self.assertEqual((code, err), (0, ""))
            self.assertEqual(
                [(w[0], w[1]) for w in github.writes],
                [
                    ("POST", "repos/example/fork/issues/171/comments"),
                    ("PATCH", "repos/example/fork/issues/comments/2001"),
                ],
            )
            self.assertEqual(github.store[0]["body"], earlier)
            self.assertEqual(github.store[1]["body"], revised)
            code, out, err = self.run_report(
                github,
                "--issue",
                "171",
                "--agent",
                "/root/rev",
                "--show",
                ledger=ledger,
            )
            self.assertEqual(code, 0)
            self.assertEqual(out.strip(), revised)
            self.assertIn("Report:", err)
            self.assertIn("#issuecomment-2001", err)
            self.assertIn("Other report:", err)
            self.assertIn("#issuecomment-1000", err)

    def test_issue_plan_report_timeout_excludes_earlier_identical_report(self) -> None:
        plan = f"Reviewed plan: #171 at {HEAD}\n\n{attribution('/root/rev')}\n\nplan accepted"
        # Timeout where the second copy landed: records the new comment, not the earlier one.
        with tempfile.TemporaryDirectory() as ledger_dir:
            ledger = Path(ledger_dir)
            github = FakeComments([(plan, ACCOUNT)], post="times out")
            code, out, _ = self.run_report(
                github,
                "--issue",
                "171",
                "--agent",
                "/root/rev",
                body=plan,
                ledger=ledger,
            )
            self.assertEqual(code, 0)
            self.assertIn("#issuecomment-2001", out)
            revised = plan.replace("plan accepted", "findings to remediate")
            github.post = "ok"
            code, _, err = self.run_report(
                github,
                "--issue",
                "171",
                "--agent",
                "/root/rev",
                body=revised,
                ledger=ledger,
            )
            self.assertEqual((code, err), (0, ""))
            self.assertEqual(
                github.writes[-1][1], "repos/example/fork/issues/comments/2001"
            )
            self.assertEqual(github.store[0]["body"], plan)
            self.assertEqual(github.store[1]["body"], revised)
        # Failure where nothing landed: fails and records nothing despite the identical earlier report.
        with tempfile.TemporaryDirectory() as ledger_dir:
            ledger = Path(ledger_dir)
            github = FakeComments([(plan, ACCOUNT)], post="fails")
            code, _, err = self.run_report(
                github,
                "--issue",
                "171",
                "--agent",
                "/root/rev",
                body=plan,
                ledger=ledger,
            )
            self.assertEqual(code, 1)
            self.assertIn("run the same command again", err)
            self.assertEqual(list(ledger.iterdir()), [])


class AnnotationCheckTests(unittest.TestCase):
    """tools/annotation_check.py, which replaces OpenTTD/actions/annotation-check
    in ci-build.yml: the action's rule, retried reads, every page, and annotation
    checks skipped (#1100)."""

    REPO = "example/fork"

    @staticmethod
    def check(name: str, number: int, annotations: int) -> annotation_check.CheckRun:
        return {
            "name": name,
            "id": number,
            "output": {"annotations_count": annotations},
        }

    @staticmethod
    def annotation(path: str, level: str) -> annotation_check.Annotation:
        return {
            "path": path,
            "start_line": 1,
            "annotation_level": level,
            "message": "m",
        }

    def counted(
        self,
        checks: list[annotation_check.CheckRun],
        annotations: Mapping[int, list[annotation_check.Annotation]],
    ) -> tuple[int, str]:
        """The script's exit and output over a fake suite, one page per listing."""

        def read(path: str) -> str:
            if path == f"repos/{self.REPO}/actions/runs/7":
                suite: annotation_check.WorkflowRun = {"check_suite_id": 9}
                return json.dumps(suite)
            listing, query = path.split("?")
            self.assertEqual(query, "per_page=100&page=1")
            if listing == f"repos/{self.REPO}/check-suites/9/check-runs":
                return json.dumps({"check_runs": checks})
            return json.dumps(annotations[int(listing.split("/")[-2])])

        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = annotation_check.main(["--run", "7", "--repo", self.REPO], read)
        return code, out.getvalue()

    def test_counts_as_the_action_did(self) -> None:
        checks = [self.check("platform / Linux / CI", 1, 3), self.check("plan", 2, 0)]
        code, out = self.counted(
            checks,
            {
                1: [
                    self.annotation(".github", "warning"),
                    self.annotation(".github", "notice"),
                    self.annotation(".github", "failure"),
                    self.annotation("src/x.cpp", "warning"),
                ]
            },
        )
        self.assertEqual(code, 1)
        self.assertEqual(out.count("(ignored)"), 2)
        self.assertIn("::error::2 annotation(s) found", out)
        code, out = self.counted(checks, {1: [self.annotation(".github", "warning")]})
        self.assertEqual((code, out.splitlines()[-1]), (0, "No annotations found"))

    def test_skips_annotation_checks_whose_failure_tells_the_next_nothing(self) -> None:
        """Run 45903829551: one check's API error left a failure annotation that the
        later checks counted. Every annotation check is skipped, and named."""
        names = [
            "platform / Check windows annotations",
            "Check linux annotations",
            "platform / Check Annotations",
        ]
        checks = [self.check(name, n, 1) for n, name in enumerate(names)]
        code, out = self.counted(checks, {})
        self.assertEqual(code, 0)
        for name in names:
            self.assertIn(f"{name}: skipped, an annotation check", out)
        for name in ("platform / Linux (Clang) / CI", "Check out annotations here"):
            self.assertIsNone(annotation_check.ANNOTATION_CHECK.search(name))

    def test_only_the_annotation_jobs_run_the_script_and_bear_its_names(self) -> None:
        running = set()
        for path in sorted(WORKFLOWS.glob("*.yml")):
            for key, body in workflow(path.name)["jobs"].items():
                runs = any(
                    "annotation_check.py" in step.get("run", "")
                    for step in body.get("steps", [])
                )
                name = body.get("name", "")
                named = bool(annotation_check.ANNOTATION_CHECK.search(name))
                with self.subTest(path.name, job=key):
                    self.assertEqual(runs, named)
                if not runs:
                    continue
                running.add((path.name, key))
                checkout, run = body["steps"][-2:]
                self.assertEqual(checkout["with"]["ref"], "${{ github.workflow_sha }}")
                self.assertEqual(
                    checkout["with"]["sparse-checkout"], "tools/annotation_check.py"
                )
                self.assertEqual(run["env"], {"GH_TOKEN": "${{ github.token }}"})
                self.assertEqual(run["run"], "python3 -I tools/annotation_check.py")
        self.assertEqual(running, {("ci-build.yml", "check_annotations")})

    def test_reads_every_page(self) -> None:
        asked = []

        def read(path: str) -> str:
            asked.append(path)
            page = int(path.rsplit("=", 1)[1])
            items = [page] * (annotation_check.PAGE if page < 3 else 1)
            return json.dumps({"items": items})

        items = annotation_check.pages(read, "listing", "items")
        self.assertEqual(len(items), 2 * annotation_check.PAGE + 1)
        self.assertEqual(asked[-1], "listing?per_page=100&page=3")

    @staticmethod
    def outcomes(*errors: str) -> list[Any]:
        """Each `gh api` call's outcome in turn: an error's stderr, or "" for a body."""
        return [
            subprocess.CalledProcessError(1, ["gh"], "", error)
            if error
            else subprocess.CompletedProcess(["gh"], 0, '{"ok": true}', "")
            for error in errors
        ]

    def test_tries_a_failed_read_again_and_fails_after_the_last(self) -> None:
        attempts = annotation_check.ATTEMPTS
        server = "gh: Server Error (HTTP 500)"
        for outcomes, read, calls in (
            ([server, ""], True, 2),
            (["HTTP 502: Bad Gateway (https://api.github.com/x)", ""], True, 2),
            (["error connecting to api.github.com", ""], True, 2),
            ([server] * attempts, False, attempts),
            (["gh: Not Found (HTTP 404)", ""], False, 1),
        ):
            with (
                self.subTest(outcomes),
                patch.object(
                    annotation_check.subprocess,
                    "run",
                    side_effect=self.outcomes(*outcomes),
                ) as run,
                patch.object(annotation_check.time, "sleep") as sleep,
                contextlib.redirect_stderr(io.StringIO()),
            ):
                if read:
                    self.assertEqual(annotation_check.gh_api("x"), '{"ok": true}')
                else:
                    with self.assertRaisesRegex(annotation_check.ReadError, "HTTP"):
                        annotation_check.gh_api("x")
                self.assertEqual(run.call_count, calls)
                self.assertEqual(sleep.call_count, calls - 1)

    def test_an_unreadable_suite_fails_the_check(self) -> None:
        def read(path: str) -> str:
            raise annotation_check.ReadError(f"could not read {path}: HTTP 500")

        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = annotation_check.main(["--run", "7", "--repo", self.REPO], read)
        self.assertEqual(code, 1)
        self.assertIn("::error::could not read", out.getvalue())

    def test_runs_alone_from_any_directory(self) -> None:
        """The job checks out only the script, so it imports nothing from tools/."""
        with tempfile.TemporaryDirectory() as directory:
            done = subprocess.run(
                [
                    sys.executable,
                    "-I",
                    str(ROOT / "tools/annotation_check.py"),
                    "--help",
                ],
                cwd=directory,
                capture_output=True,
                text=True,
            )
        self.assertEqual(done.returncode, 0, done.stderr)


@dataclass
class ReviewerFixture:
    """What GitHub holds for example/fork #170 beyond its reports."""

    models: dict[str, str] = field(default_factory=dict)
    extra: list[status_comment.Comment] = field(default_factory=list)
    submitted: list[review_report.Review] = field(default_factory=list)
    files: tuple[str, ...] = ("rust/openttd-kernels/src/x.rs",)


class ReviewerTests(unittest.TestCase):
    """ci.py reviewer: the review row's call within the review limits (#1091)."""

    URL = "https://github.com/example/fork/pull/170"
    # A role table of the tests' own, so that the real one may name any model
    # (#1357). The hosts differ, which shows that a call reads its own column.
    TEAM = (
        "| Role | Under Claude Code root | Under Codex root |\n"
        "| --- | --- | --- |\n"
        "| Planning | `claude-planner`, medium | `gpt-planner`, low |\n"
        "| Independent review | `claude-reviewer`, high | `gpt-reviewer`, xhigh |\n"
    )

    def fixture_row(self) -> dict[str, tuple[str, str]]:
        with tempfile.TemporaryDirectory() as directory:
            team = Path(directory) / "team.md"
            team.write_text(self.TEAM)
            return review_start.review_row(team)

    def report(
        self,
        number: int,
        agent: str,
        model: str = "gpt-6.2-sol",
        disposition: str = "findings to remediate",
    ) -> status_comment.Comment:
        body = (
            f"Reviewed commit: {HEAD}\n"
            f"Agent: /root/{agent} | Model: {model} | Reasoning effort: high\n"
            f"Disposition: {disposition}, whole PR"
        )
        return FakeComments.comment(
            number, body, updated=f"2026-11-25T2{number % 10}:00:00Z"
        )

    def run_reviewer(
        self,
        agents: list[str],
        *argv: str,
        ledger: Path,
        pr: ReviewerFixture | None = None,
        fix_audit_result: dict[str, Any] | None = None,
    ) -> tuple[int, str, str]:
        pr = pr or ReviewerFixture()
        models, submitted, files = pr.models, pr.submitted, pr.files
        comments = [
            self.report(1000 + i, a, models.get(a, "gpt-6.2-sol"))
            for i, a in enumerate(agents)
        ] + pr.extra

        def gh(
            *args: str, payload: str | None = None, timeout: float | None = None
        ) -> str:
            path = next(a for a in args if a.startswith("repos/"))
            if path.endswith("/pulls/170"):
                return json.dumps({"head": {"sha": HEAD}, "html_url": self.URL})
            if path.endswith("/issues/170/comments?per_page=100"):
                return json.dumps([comments])
            if path.endswith("/pulls/170/reviews?per_page=100"):
                return json.dumps([submitted])
            if path.endswith("/pulls/170/files?per_page=100"):
                return json.dumps([[{"filename": name} for name in files]])
            raise AssertionError(args)

        with (
            patch.object(status_comment, "gh", side_effect=gh),
            patch.object(review_start, "LEDGER", ledger),
            patch.object(review_start, "review_row", return_value=self.fixture_row()),
            patch.object(review_start, "changes_game_rust", return_value=True),
            patch.object(review_start, "run_fix_audit", return_value=fix_audit_result),
            patch.dict(os.environ, {"CLAUDECODE": "1"}),
            patch(
                "sys.argv",
                ["ci.py", "reviewer", "170", *argv, "--repo", "example/fork"],
            ),
            patch("sys.stdout", new_callable=io.StringIO) as out,
            patch("sys.stderr", new_callable=io.StringIO) as err,
        ):
            try:
                code = ci.main()
            except SystemExit as stop:
                code = int(stop.code or 0)
        return code, out.getvalue(), err.getvalue()

    def test_the_review_row_comes_from_the_role_table(self) -> None:
        row = self.fixture_row()
        claude, codex = ("claude-reviewer", "high"), ("gpt-reviewer", "xhigh")
        self.assertEqual(
            row, {"Under Claude Code root": claude, "Under Codex root": codex}
        )
        with patch.object(review_start, "review_row", return_value=row):
            self.assertEqual(review_start.own_row({"CLAUDECODE": "1"}), claude)
            self.assertEqual(review_start.own_row({}), codex)
        self.assertEqual(
            review_start.target(*codex),
            {
                "providerInstanceId": "codex",
                "model": "gpt-reviewer",
                "options": {"reasoningEffort": "xhigh"},
            },
        )

    def test_the_real_role_table_has_a_known_model_under_every_host(self) -> None:
        """Whichever model it names: only a cell that cannot be read fails."""
        row = review_start.review_row()
        self.assertTrue(row)
        for host, (model, effort) in row.items():
            with self.subTest(host):
                self.assertEqual(review_start.target(model, effort)["model"], model)

    def test_gemini_models_map_to_antigravity_with_thought_level(self) -> None:
        self.assertEqual(
            review_start.target("gemini-4-neon", "xhigh"),
            {
                "providerInstanceId": "antigravity",
                "model": "gemini-4-neon",
                "options": {"thought_level": "xhigh"},
            },
        )

    def test_stages_are_read_from_names_old_and_new(self) -> None:
        for agent, stage in (
            ("/root/review-170-behaviour", "behaviour"),
            ("/root/review-170-porting-2", "porting"),
            ("/root/review-170-pr-behaviour", "behaviour"),
            ("/root/review-170-recheck", "recheck"),
            ("/root/review-170-recheck-2", "recheck"),
            ("/root/review-170-records-recheck", "recheck"),
            ("/root/review-170-base-behaviour", "base"),
            ("/root/review-170-base85-behaviour", "base"),
            ("/root/review-170-records-porting-3", "scoped"),
            ("/root/review-170-porting-control", "scoped"),
            # Nested reviewer paths without the PR number (#1755, #1758, #1762).
            ("/root/implement-1512-pr4/review-behaviour", "behaviour"),
            ("/root/implement-1517-pr1b/review-porting", "porting"),
            ("/root/implement-1517-pr1b/review-porting-2", "porting"),
            ("/root/implement-1517-pr1b/review-pr-behaviour", "behaviour"),
            ("/root/implement-1517-pr1b/review-recheck", "recheck"),
            ("/root/implement-1517-pr1b/review-recheck-2", "recheck"),
            ("/root/implement-1517-pr1b/review-base", "base"),
            ("/root/implement-1517-pr1b/review-base-behaviour", "base"),
            ("/root/implement-1517-pr1b/review-records", "scoped"),
            ("/root/implement-1517-pr1b/review-records-porting", "scoped"),
            ("/root/implement-1517-pr1b/review-simulation", "scoped"),
            ("/root/implement-1517-pr1b/review-simulation-behaviour", "scoped"),
            ("/root/implement-1517-pr1b/review-porting-control", "scoped"),
            # A different PR's number or a doubled prefix stays scoped.
            ("/root/review-999-behaviour", "scoped"),
            ("/root/review-999-base-behaviour", "scoped"),
            ("/root/review-170-review-behaviour", "scoped"),
        ):
            self.assertEqual(review_start.stage(170, agent), stage, agent)

    def test_nested_reviewer_paths_keep_stage_one_rounds_and_scoped_kinds(self) -> None:
        """#1755: nested `/root/implement-<...>/review-{behaviour,porting}`
        reports count as round-1 Stage-1 reviews and allow a re-check, and
        nested scoped names keep their kind (`simulation` vs `records`)."""
        for name, expected_kind in (
            ("review-behaviour", "behaviour"),
            ("review-porting", "porting"),
            ("review-recheck", "recheck"),
            ("review-base", "base"),
            ("review-base-behaviour", "base"),
            ("review-records", "records"),
            ("review-records-porting", "records"),
            ("review-simulation", "simulation"),
            ("review-simulation-behaviour", "simulation"),
            ("review-porting-control", "records"),
        ):
            found = review_start.Review(name, review_start.stage(170, name), "1")
            self.assertEqual(review_start.kind_of(170, found), expected_kind, name)

        comments = [
            comment(
                1,
                review(
                    HEAD,
                    "/root/implement-1517-pr1b/review-behaviour",
                    "Disposition: findings to remediate, whole PR behaviour",
                ),
                "2026-12-01T01:00:00Z",
            ),
            comment(
                2,
                review(
                    HEAD,
                    "/root/implement-1517-pr1b/review-porting",
                    "Disposition: accepted, whole PR porting",
                ),
                "2026-12-01T02:00:00Z",
            ),
        ]
        facts = ci.independent_reviews(
            170, comments, [], HEAD, "/root/implement-1517-pr1b"
        )
        self.assertEqual([r.stage for r in facts.reviews], ["behaviour", "porting"])
        self.assertEqual(
            review_start.rounds(
                (r.stage for r in facts.reviews), review_start.FIRST_STAGE
            ),
            1,
        )
        self.assertIsNone(
            review_start.refusal(
                170, "recheck", facts.reviews, review_start.FIRST_STAGE
            )
        )
        stage_one = ci.ci_review_gate.stage_one_reports(
            170, review_start.FIRST_STAGE, facts
        )
        self.assertEqual(set(stage_one), {"behaviour", "porting"})
        recheck = comment(
            3,
            review(
                HEAD,
                "/root/implement-1517-pr1b/review-recheck",
                "Disposition: accepted, re-check",
            ),
            "2026-12-01T03:00:00Z",
        )
        after = ci.independent_reviews(
            170, [*comments, recheck], [], HEAD, "/root/implement-1517-pr1b"
        )
        self.assertEqual(
            review_start.rounds(
                (r.stage for r in after.reviews), review_start.FIRST_STAGE
            ),
            2,
        )
        ctx = ci.ReviewContext(
            "example/fork",
            170,
            PULL,
            HEAD,
            [{"filename": "src/a.cpp"}],
            after.reports,
            ci.Comparison([row(HEAD, "Fix: Done\n\nFound-by: review")], True),
        )
        self.assertFalse(ci.review_gate(ctx, after))

        # Ledger-backed path (#1762): `ci.py reviewer` logs `review-<PR>-*` starts,
        # then reviewers post under nested `/root/implement-<...>/review-*` paths.
        with tempfile.TemporaryDirectory() as directory:
            ledger = Path(directory)
            for kind in ("behaviour", "porting"):
                code, _, err = self.run_reviewer([], kind, ledger=ledger)
                self.assertEqual(code, 0, err)
            nested = [
                "implement-1512-pr4/review-behaviour",
                "implement-1512-pr4/review-porting",
            ]
            code, out, err = self.run_reviewer(nested, "--check", ledger=ledger)
            self.assertEqual(code, 0, err)
            self.assertIn("2 reviews (1/3 rounds)", out)
            self.assertIn("  recheck: allowed", out)
            # Matched starts cannot be re-dispatched or released as unreported.
            code, _, err = self.run_reviewer(
                nested, "behaviour", "--again", ledger=ledger
            )
            self.assertEqual(code, 1)
            self.assertIn("no behaviour start", err)
            code, _, err = self.run_reviewer(
                nested, "--release", "review-170-behaviour", ledger=ledger
            )
            self.assertEqual(code, 1)
            self.assertIn("review-170-behaviour has reported", err)
            # Starting the first re-check succeeds with its canonical name.
            code, out, err = self.run_reviewer(
                nested, "recheck", "--commits", "c1", ledger=ledger
            )
            self.assertEqual(code, 0, err)
            self.assertIn("/root/review-170-recheck,", json.loads(out)["task"])
            # When that re-check reports findings under a nested alias, the
            # closure check gets `review-170-recheck-2` without colliding.
            findings_recheck = self.report(
                1009,
                "implement-1512-pr4/review-recheck",
                "gpt-6.2-sol",
                disposition="findings to remediate",
            )
            code, out, err = self.run_reviewer(
                nested,
                "recheck",
                "--commits",
                "c2",
                ledger=ledger,
                pr=ReviewerFixture(extra=[findings_recheck]),
            )
            self.assertEqual(code, 0, err)
            self.assertIn("/root/review-170-recheck-2,", json.loads(out)["task"])

        # Two distinct reports (nested + canonical) are never collapsed into one.
        both = [
            *comments[:1],
            comment(
                4,
                review(
                    HEAD,
                    "/root/review-170-behaviour",
                    "Disposition: accepted, whole PR behaviour",
                ),
                "2026-12-01T04:00:00Z",
            ),
        ]
        distinct = ci.independent_reviews(
            170, both, [], HEAD, "/root/implement-1517-pr1b"
        )
        self.assertEqual(
            [r.name for r in distinct.reviews],
            ["review-behaviour", "review-170-behaviour"],
        )
        self.assertEqual(
            review_start.rounds(
                (r.stage for r in distinct.reviews), review_start.FIRST_STAGE
            ),
            2,
        )

    def test_the_first_call_is_on_the_review_row_with_the_fixed_message(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            code, out, err = self.run_reviewer([], "behaviour", ledger=Path(directory))
            self.assertEqual(code, 0, err)
            call = json.loads(out)
            self.assertEqual(
                call["target"],
                {
                    "providerInstanceId": "claudeAgent",
                    "model": "claude-reviewer",
                    "options": {"effort": "high"},
                },
            )
            self.assertEqual(call["isolation"], "worktree")
            self.assertEqual(
                call["task"],
                f"Review PR {self.URL} under `docs/review-brief.md` for behaviour. You are "
                "/root/review-170-behaviour, on claude-reviewer at high effort. Review the whole PR.",
            )
            # The start is counted before its report lands: a second is refused.
            code, _, err = self.run_reviewer([], "behaviour", ledger=Path(directory))
            self.assertEqual(code, 1)
            self.assertIn("a second whole-PR behaviour review", err)

    def test_a_sessions_model_and_effort_replace_the_rows(self) -> None:
        gemini = ("--model", "gemini-4-neon", "--effort", "xhigh")
        cases = (
            (gemini, "antigravity", "gemini-4-neon", {"thought_level": "xhigh"}),
            (gemini[2:], "claudeAgent", "claude-reviewer", {"effort": "xhigh"}),
        )
        for options, provider, model, chosen in cases:
            with self.subTest(options), tempfile.TemporaryDirectory() as directory:
                ledger = Path(directory)
                code, out, err = self.run_reviewer(
                    [], "behaviour", *options, ledger=ledger
                )
                self.assertEqual(code, 0, err)
                call = json.loads(out)
                self.assertEqual(
                    call["target"],
                    {
                        "providerInstanceId": provider,
                        "model": model,
                        "options": chosen,
                    },
                )
                self.assertIn(f"on {model} at xhigh effort", call["task"])
                # A printed start is kept as it was.
                code, _, err = self.run_reviewer(
                    [], "behaviour", "--again", *options, ledger=ledger
                )
                self.assertEqual(code, 1)
                self.assertIn("--release the start", err)

    def test_a_re_check_names_every_first_stage_report(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            agents = ["review-170-behaviour", "review-170-porting"]
            code, out, err = self.run_reviewer(
                agents, "recheck", "--commits", "aaa", "bbb", ledger=Path(directory)
            )
            self.assertEqual(code, 0, err)
            task = json.loads(out)["task"]
            self.assertIn(
                "You are /root/review-170-recheck, on claude-reviewer at high effort.",
                task,
            )
            self.assertIn("commits aaa bbb against the findings in", task)
            self.assertIn("#issuecomment-1000 ", task)
            self.assertIn("#issuecomment-1001, and judge and accept", task)

    def test_a_re_check_with_findings_gets_one_closure_check(self) -> None:
        """The closure check reads the commits after the re-check against the
        re-check's findings alone, and is the last review."""
        agents = ["review-170-behaviour", "review-170-porting", "review-170-recheck"]
        with tempfile.TemporaryDirectory() as directory:
            code, out, err = self.run_reviewer(
                agents, "recheck", "--commits", "c1", "c2", ledger=Path(directory)
            )
            self.assertEqual(code, 0, err)
            task = json.loads(out)["task"]
            self.assertIn("You are /root/review-170-recheck-2,", task)
            self.assertTrue(
                task.endswith(
                    "commits c1 c2 against the findings in "
                    f"{self.URL}#issuecomment-1002, and judge and accept every "
                    "cleanup record and `unsafe_code` item still pending at the "
                    "reviewed head. Name on the closing line each base-update merge "
                    "whose conflict resolutions you read."
                ),
                task,
            )
            # Its start counts before its report lands, and it is the last.
            code, out, err = self.run_reviewer(
                agents, "recheck", "--commits", "c3", ledger=Path(directory)
            )
            self.assertEqual((code, out), (1, ""))
            self.assertIn("has no report", err)
            code, out, err = self.run_reviewer(
                agents + ["review-170-recheck-2"],
                "recheck",
                "--commits",
                "c3",
                ledger=Path(directory),
            )
            self.assertEqual((code, out), (1, ""))
            self.assertIn("a review after its 3 rounds", err)

    def test_a_note_after_the_disposition_still_calls_for_the_closure_check(
        self,
    ) -> None:
        agents = ["review-170-behaviour", "review-170-porting"]
        noted = self.report(1009, "review-170-recheck")
        noted["body"] += "\n\nNote: the CI run is still pending."
        with tempfile.TemporaryDirectory() as directory:
            code, out, err = self.run_reviewer(
                agents,
                "recheck",
                "--commits",
                "c",
                ledger=Path(directory),
                pr=ReviewerFixture(extra=[noted]),
            )
        self.assertEqual(code, 0, err)
        self.assertIn("/root/review-170-recheck-2,", json.loads(out)["task"])

    def test_an_edited_re_check_keeps_its_place_before_the_closure_check(
        self,
    ) -> None:
        """Reports are ordered by when they were posted, not last edited."""
        agents = ["review-170-behaviour", "review-170-porting"]
        first = self.report(1008, "review-170-recheck")
        first["created_at"] = "2026-11-25T21:00:00Z"
        first["updated_at"] = "2026-11-25T23:30:00Z"
        closure = self.report(1009, "review-170-recheck-2")
        closure["created_at"] = "2026-11-25T22:00:00Z"
        closure["updated_at"] = "2026-11-25T22:00:00Z"
        with tempfile.TemporaryDirectory() as directory:
            _, out, _ = self.run_reviewer(
                agents,
                "--check",
                ledger=Path(directory),
                pr=ReviewerFixture(extra=[first, closure]),
            )
        self.assertIn("Past the limits: 0\n", out)

    def test_a_closure_check_printed_again_needs_its_re_check_findings(
        self,
    ) -> None:
        agents = ["review-170-behaviour", "review-170-porting", "review-170-recheck"]
        with tempfile.TemporaryDirectory() as directory:
            ledger = Path(directory)
            code, _, err = self.run_reviewer(
                agents, "recheck", "--commits", "c", ledger=ledger
            )
            self.assertEqual(code, 0, err)
            # The re-check's reviewer corrects its report to accepted.
            corrected = ReviewerFixture(
                extra=[self.report(1002, "review-170-recheck", disposition="accepted")]
            )
            code, out, err = self.run_reviewer(
                agents[:2], "recheck", "--again", ledger=ledger, pr=corrected
            )
            self.assertEqual((code, out), (1, ""))
            self.assertIn("after an accepted one", err)
            # Or withdraws its disposition, so the report is no review at all.
            code, out, err = self.run_reviewer(
                agents[:2], "recheck", "--again", ledger=ledger
            )
            self.assertEqual((code, out), (1, ""))
            self.assertIn("#issuecomment-1002 no longer records a disposition", err)
            # Or edits it into an accepted scoped review at the same URL.
            scoped = ReviewerFixture(
                extra=[
                    self.report(
                        1002, "review-170-records-porting", disposition="accepted"
                    )
                ]
            )
            code, out, err = self.run_reviewer(
                agents[:2], "recheck", "--again", ledger=ledger, pr=scoped
            )
            self.assertEqual((code, out), (1, ""))
            self.assertIn("is now a scoped review", err)
            # Still with findings, the same start prints again.
            code, out, err = self.run_reviewer(
                agents, "recheck", "--again", ledger=ledger
            )
            self.assertEqual(code, 0, err)
            self.assertIn("review-170-recheck-2", out)

    def test_no_closure_check_after_an_accepted_or_unreported_re_check(self) -> None:
        agents = ["review-170-behaviour", "review-170-porting"]
        accepted = ReviewerFixture(
            extra=[self.report(1009, "review-170-recheck", disposition="accepted")]
        )
        with tempfile.TemporaryDirectory() as directory:
            code, _, err = self.run_reviewer(
                agents, "recheck", "--commits", "c", ledger=Path(directory), pr=accepted
            )
            self.assertEqual(code, 1)
            self.assertIn("a second re-check after an accepted one", err)
        with tempfile.TemporaryDirectory() as directory:
            ledger = Path(directory)
            self.assertEqual(
                self.run_reviewer(agents, "recheck", "--commits", "c", ledger=ledger)[
                    0
                ],
                0,
            )
            code, _, err = self.run_reviewer(
                agents, "recheck", "--commits", "d", ledger=ledger
            )
            self.assertEqual(code, 1)
            self.assertIn("has no report", err)

    def test_a_records_review_judges_the_records_not_the_fixes(self) -> None:
        agents = ["review-170-behaviour", "review-170-porting", "review-170-recheck"]
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            code, out, err = self.run_reviewer(
                agents, "records", "--commits", "c1", "c2", ledger=root / "records"
            )
            self.assertEqual(code, 0, err)
            self.assertEqual(
                json.loads(out)["task"],
                f"Do a records review of PR {self.URL} under `docs/review-brief.md`. "
                "You are /root/review-170-records-porting, on claude-reviewer at high "
                "effort. Judge the cleanup records and `unsafe_code` items the "
                "commits c1 c2 change and any other cleanup record or `unsafe_code` "
                "item still pending at the reviewed head.",
            )
            # A re-check also accepts every pending record and unsafe_code item.
            code, out, err = self.run_reviewer(
                agents[:2], "recheck", "--commits", "c1", ledger=root / "recheck"
            )
            self.assertEqual(code, 0, err)
            self.assertIn(
                "judge and accept every cleanup record and `unsafe_code` item still "
                "pending at the reviewed head.",
                json.loads(out)["task"],
            )
            # A base review also accepts pending cleanup records; simulation
            # reviews keep their commit-only prompt.
            code, out, err = self.run_reviewer(
                agents, "base", "--commits", "c3", ledger=root / "base"
            )
            self.assertEqual(code, 0, err)
            self.assertTrue(
                json.loads(out)["task"].endswith(
                    "Review the commits c3, and judge and accept any cleanup "
                    "record still pending at the reviewed head. Name on the closing "
                    "line each commit you read, and list each `unsafe_code` item you "
                    'judged as its section "A base review" says.'
                ),
                json.loads(out)["task"],
            )
            code, out, err = self.run_reviewer(
                agents, "simulation", "--commits", "c3", ledger=root / "simulation"
            )
            self.assertEqual(code, 0, err)
            self.assertTrue(
                json.loads(out)["task"].endswith("Review the commits c3."),
                json.loads(out)["task"],
            )

    def test_fix_audit_gate_blocks_mechanical_defects_and_enforces_two_step_recheck(
        self,
    ) -> None:
        agents = ["review-170-behaviour", "review-170-porting"]
        with tempfile.TemporaryDirectory() as directory:
            ledger = Path(directory)
            # 1. Stage-1 porting refuses mechanical blockers without reserving a start.
            blocked_porting = {
                "commits": [HEAD],
                "blockers": [
                    {
                        "kind": "safe_closure_unsafe",
                        "path": "rust/openttd-kernels/src/driver.rs",
                        "line": 132,
                        "name": "with_resolutions",
                        "detail": "unsafe borrow closure",
                    }
                ],
                "needs_audit": True,
                "report": "BLOCKERS (1): safe_closure_unsafe",
            }
            code, out, err = self.run_reviewer(
                [], "porting", ledger=ledger, fix_audit_result=blocked_porting
            )
            self.assertEqual(code, 1)
            self.assertEqual(out, "")
            self.assertIn("mechanical unsafe/allocation blocker", err)
            self.assertEqual(review_start.started(170), [])

            # 2. Recheck refuses mechanical blockers even when --audited is passed.
            code, out, err = self.run_reviewer(
                agents,
                "recheck",
                "--commits",
                "aaa",
                "--audited",
                "checked",
                ledger=ledger,
                fix_audit_result=blocked_porting,
            )
            self.assertEqual(code, 1)
            self.assertEqual(out, "")
            self.assertEqual(review_start.started(170), [])

            # 3. Clean blockers + risk sites pauses (exit 2) on first call,
            #    refuses premature --audited, and emits call on second call with --audited.
            needs_audit = {
                "commits": ["aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"],
                "blockers": [],
                "needs_audit": True,
                "report": "Fix-commit audit: 1 allocation site",
            }
            code, out, err = self.run_reviewer(
                agents,
                "recheck",
                "--commits",
                "aaa",
                "--audited",
                "premature",
                ledger=ledger,
                fix_audit_result=needs_audit,
            )
            self.assertEqual(code, 2)
            self.assertEqual(out, "")
            self.assertIn("Pass --audited only after inspecting", err)
            self.assertEqual(review_start.started(170), [])

            # Second call without --audited still asks for --audited.
            code, out, err = self.run_reviewer(
                agents,
                "recheck",
                "--commits",
                "aaa",
                ledger=ledger,
                fix_audit_result=needs_audit,
            )
            self.assertEqual(code, 2)
            self.assertIn("Audit report already shown", err)

            # Second call WITH --audited succeeds and reserves the recheck.
            code, out, err = self.run_reviewer(
                agents,
                "recheck",
                "--commits",
                "aaa",
                "--audited",
                "checked: allocation matches original",
                ledger=ledger,
                fix_audit_result=needs_audit,
            )
            self.assertEqual(code, 0, err)
            self.assertIn("/root/review-170-recheck,", json.loads(out)["task"])

            # 4. New commit set invalidates prior receipt and requires a fresh audit.
            changed_commits = {
                "commits": [
                    "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                    "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
                ],
                "blockers": [],
                "needs_audit": True,
                "report": "Fix-commit audit: 2 commits",
            }
            code, out, err = self.run_reviewer(
                [*agents, "review-170-recheck"],
                "recheck",
                "--commits",
                "aaa",
                "bbb",
                "--audited",
                "stale",
                ledger=ledger,
                fix_audit_result=changed_commits,
            )
            self.assertEqual(code, 2)
            self.assertIn("Pass --audited only after inspecting", err)

            # 5. --override bypassing a blocker or two-step audit logs to overrides.log.
            log_path = ledger / "overrides.log"
            with patch.object(preflight_stamp, "common_local", return_value=ledger):
                code, out, err = self.run_reviewer(
                    [],
                    "porting",
                    "--override",
                    "root verified sound guard",
                    ledger=ledger,
                    fix_audit_result=blocked_porting,
                )
            self.assertEqual(code, 0, err)
            self.assertIn("Override, logged in", err)
            self.assertIn("/root/review-170-porting,", json.loads(out)["task"])
            logged = [json.loads(line) for line in log_path.read_text().splitlines()]
            self.assertEqual(len(logged), 1)
            self.assertEqual(logged[0]["kind"], "reviewer-override")
            self.assertEqual(logged[0]["reason"], "root verified sound guard")

            with patch.object(preflight_stamp, "common_local", return_value=ledger):
                code, out, err = self.run_reviewer(
                    [*agents, "review-170-recheck"],
                    "recheck",
                    "--commits",
                    "aaa",
                    "bbb",
                    "--override",
                    "root audited diff directly",
                    ledger=ledger,
                    fix_audit_result=changed_commits,
                )
            self.assertEqual(code, 0, err)
            self.assertIn("Override, logged in", err)
            logged = [json.loads(line) for line in log_path.read_text().splitlines()]
            self.assertEqual(len(logged), 2)
            self.assertEqual(logged[1]["reason"], "root audited diff directly")

    def test_closure_check_passes_latest_recheck_report_to_fix_audit(self) -> None:
        recheck_findings = FakeComments.comment(
            1009,
            f"Reviewed commit: {HEAD}\n"
            "Agent: /root/review-170-recheck | Model: gpt-6.2-sol | Reasoning effort: high\n"
            "- **Major** `foo.rs:10` recheck finding\n"
            "Disposition: findings to remediate, re-check",
            updated="2026-11-25T29:00:00Z",
        )
        captured: list[tuple[str, ...]] = []

        def fake_audit(
            commits: list[str],
            head: str,
            base: str,
            stage1_reports: tuple[str, ...] = (),
            *,
            blockers_only: bool = False,
        ) -> None:
            captured.append(stage1_reports)
            return None

        with (
            tempfile.TemporaryDirectory() as directory,
            patch.object(review_start, "run_fix_audit", side_effect=fake_audit),
        ):
            ledger = Path(directory)
            # Call run_reviewer's inner flow via direct ci.main patch without overriding run_fix_audit.
            pr = ReviewerFixture(extra=[recheck_findings])
            comments = [
                self.report(1000, "review-170-behaviour", "gpt-6.2-sol"),
                self.report(1001, "review-170-porting", "gpt-6.2-sol"),
                *pr.extra,
            ]

            def gh(*args: str, **kwargs: object) -> str:
                path = next(a for a in args if a.startswith("repos/"))
                if path.endswith("/pulls/170"):
                    return json.dumps({"head": {"sha": HEAD}, "html_url": self.URL})
                if path.endswith("/issues/170/comments?per_page=100"):
                    return json.dumps([comments])
                if path.endswith("/pulls/170/reviews?per_page=100"):
                    return json.dumps([[]])
                if path.endswith("/pulls/170/files?per_page=100"):
                    return json.dumps([[{"filename": "src/a.cpp"}]])
                raise AssertionError(args)

            with (
                patch.object(status_comment, "gh", side_effect=gh),
                patch.object(review_start, "LEDGER", ledger),
                patch.object(
                    review_start, "review_row", return_value=self.fixture_row()
                ),
                patch.object(review_start, "changes_game_rust", return_value=True),
                patch.dict(os.environ, {"CLAUDECODE": "1"}),
                patch(
                    "sys.argv",
                    [
                        "ci.py",
                        "reviewer",
                        "170",
                        "recheck",
                        "--commits",
                        "c2",
                        "--repo",
                        "example/fork",
                    ],
                ),
                patch("sys.stdout", new_callable=io.StringIO),
                patch("sys.stderr", new_callable=io.StringIO),
            ):
                code = ci.main()
        self.assertEqual(code, 0)
        self.assertEqual(len(captured), 1)
        self.assertEqual(len(captured[0]), 1)
        self.assertIn("recheck finding", captured[0][0])

    def test_root_own_reading_does_not_consume_review_round(self) -> None:
        root_reading = FakeComments.comment(
            1009,
            f"Reviewed commit: {HEAD}\n"
            "Agent: /root | Model: gemini-4-neon | Reasoning effort: high\n"
            "Disposition: accepted, post-R3 reading",
            updated="2026-11-25T29:00:00Z",
        )
        with tempfile.TemporaryDirectory() as directory:
            code, out, err = self.run_reviewer(
                ["review-170-behaviour", "review-170-porting", "review-170-recheck"],
                "--check",
                ledger=Path(directory),
                pr=ReviewerFixture(extra=[root_reading]),
            )
            self.assertEqual(code, 0, err)
            self.assertIn("2/3 rounds", out)
            self.assertIn("recheck: allowed", out)
        # posted_reports and independent_reviews also exclude bare /root readings.
        behaviour = self.report(1000, "review-170-behaviour", "gpt-6.2-sol")
        self.assertEqual(
            [r.agent for r in ci.posted_reports([behaviour, root_reading], head=HEAD)],
            ["/root/review-170-behaviour"],
        )
        facts = ci.independent_reviews(170, [behaviour, root_reading], [], HEAD, "")
        self.assertEqual([r.name for r in facts.reviews], ["review-170-behaviour"])
        self.assertEqual(
            review_start.rounds(
                (r.stage for r in facts.reviews), review_start.FIRST_STAGE
            ),
            1,
        )

    def test_all_accepted_reads_the_re_check_before_the_first_stage(self) -> None:
        """The build-slot queue serves such a pull request first (#1357)."""

        def accepted(**dispositions: str) -> bool:
            reviews = [
                review_start.Review(
                    f"review-170-{stage}",
                    stage,
                    str(at),
                    f"{self.URL}#{at}" if disposition else None,
                    disposition or "unknown",
                )
                for at, (stage, disposition) in enumerate(dispositions.items())
            ]
            return review_start.all_accepted(reviews, review_start.FIRST_STAGE)

        found = "findings to remediate"
        self.assertTrue(accepted(behaviour="accepted", porting="accepted"))
        self.assertFalse(accepted(behaviour="accepted"))
        self.assertFalse(accepted(behaviour="accepted", porting=found))
        first = {"behaviour": found, "porting": "accepted"}
        self.assertTrue(accepted(**first, recheck="accepted"))
        self.assertFalse(accepted(**first, recheck=found))
        # Started and not reported yet.
        done = {"behaviour": "accepted", "porting": "accepted"}
        self.assertFalse(accepted(**done, recheck=""))

    def test_only_records_reviews_beside_an_open_re_check_are_past_limits(
        self,
    ) -> None:
        """The audit reads each scoped review as the kind it was started as, so a
        simulation review beside an open re-check is within the limits (#1100)."""
        url = f"{self.URL}#issuecomment-1"

        def review(name: str, at: str, reported: bool = True) -> review_start.Review:
            stage = review_start.stage(170, name)
            return review_start.Review(name, stage, at, url if reported else None)

        first = [
            review("review-170-behaviour", "1"),
            review("review-170-porting", "2"),
            review("review-170-recheck", "3", reported=False),
        ]
        for name, past in (
            ("review-170-simulation-behaviour", []),
            ("review-170-records-porting", ["review-170-records-porting"]),
        ):
            with self.subTest(name):
                self.assertEqual(
                    review_start.past_limits(170, [*first, review(name, "4")]), past
                )

    def test_a_records_review_waits_while_a_re_check_has_no_report(self) -> None:
        """#1096: a records review started beside an open re-check repeated its
        acceptance of the pending records (#1100)."""
        first = ["review-170-behaviour", "review-170-porting"]
        with tempfile.TemporaryDirectory() as directory:
            ledger = Path(directory)
            # A PR whose fixes need no re-check still gets its records review;
            # suppose that start's dispatch failed.
            code, records, err = self.run_reviewer(
                first, "records", "--commits", "c1", ledger=ledger
            )
            self.assertEqual(code, 0, err)
            code, _, err = self.run_reviewer(
                first, "recheck", "--commits", "c1", ledger=ledger
            )
            self.assertEqual(code, 0, err)
            for argv in (["records", "--commits", "c2"], ["records", "--again"]):
                with self.subTest(argv):
                    code, out, err = self.run_reviewer(first, *argv, ledger=ledger)
                    self.assertEqual((code, out), (1, ""))
                    self.assertIn("re-check review-170-recheck has no report", err)
                    self.assertIn("--release NAME", err)
            # Released, the re-check holds nothing.
            code, _, _ = self.run_reviewer(
                first, "--release", "review-170-recheck", ledger=ledger
            )
            self.assertEqual(code, 0)
            code, again, err = self.run_reviewer(
                first, "records", "--again", ledger=ledger
            )
            self.assertEqual((code, again), (0, records), err)
            # Reported, it holds nothing either.
            code, _, err = self.run_reviewer(
                [*first, "review-170-recheck"],
                "records",
                "--commits",
                "c3",
                ledger=ledger / "fresh",
            )
            self.assertEqual(code, 0, err)

    def test_no_review_after_the_third_round_even_with_an_override(self) -> None:
        """ADR 0059: the first stage is one round and any later review another;
        no review starts after the third, whatever --override says (#1574)."""
        rounds = [
            "review-170-behaviour",
            "review-170-porting",
            "review-170-recheck",
            "review-170-base-behaviour",
        ]
        with (
            tempfile.TemporaryDirectory() as directory,
            patch.object(
                preflight_stamp, "log_override", return_value=Path("overrides.log")
            ) as logged,
        ):
            ledger = Path(directory)
            for kind in ("recheck", "base", "simulation", "records"):
                with self.subTest(kind):
                    code, out, err = self.run_reviewer(
                        rounds, kind, "--commits", "c1", ledger=ledger
                    )
                    self.assertEqual((code, out), (1, ""))
                    self.assertIn("a review after its 3 rounds", err)
            logged.assert_not_called()
            self.assertFalse((ledger / "170.json").exists())
            # An override passes no round.
            for kind in ("recheck", "base", "records"):
                with self.subTest(override=kind):
                    code, out, err = self.run_reviewer(
                        rounds,
                        kind,
                        "--commits",
                        "c1",
                        "--override",
                        "a late fix",
                        ledger=ledger,
                    )
                    self.assertEqual((code, out), (1, ""))
                    self.assertIn("accepts any pending cleanup record itself", err)
            logged.assert_not_called()
            self.assertFalse((ledger / "170.json").exists())
            # A second whole-PR review at the cap is a fourth round too.
            for kind in ("behaviour", "porting"):
                with self.subTest(override=kind):
                    code, out, err = self.run_reviewer(
                        rounds, kind, "--override", "a late fix", ledger=ledger
                    )
                    self.assertEqual((code, out), (1, ""))
                    self.assertIn("a review after its 3 rounds", err)
            logged.assert_not_called()
            self.assertFalse((ledger / "170.json").exists())

            # A start an older CLI reserved past the cap is not printed again,
            # even when the reports that fill the rounds were posted after it.
            def reserve(at: str) -> Path:
                where = ledger / f"late-{at[:4]}"
                where.mkdir()
                (where / "170.json").write_text(
                    json.dumps(
                        [
                            {
                                "name": "review-170-records-porting",
                                "kind": "records",
                                "at": at,
                                "call": {"task": "Review PR 170", "target": {}},
                            }
                        ]
                    )
                )
                return where

            for at in ("2099-01-01T00:00:00Z", "2000-01-01T00:00:00Z"):
                late = reserve(at)
                for extra in ((), ("--override", "a late fix")):
                    with self.subTest(at=at, extra=extra):
                        code, out, err = self.run_reviewer(
                            rounds, "records", "--again", *extra, ledger=late
                        )
                        self.assertEqual((code, out), (1, ""))
                        self.assertIn("a review after its 3 rounds", err)
                # Within the cap the same retry prints the call.
                code, out, err = self.run_reviewer(
                    rounds[:3], "records", "--again", ledger=late
                )
                self.assertEqual(code, 0, err)
            logged.assert_not_called()
            # Below the cap an override still passes a stage limit, such as a
            # second whole-PR review.
            code, _, _ = self.run_reviewer(
                rounds[:3], "behaviour", "--override", " ", ledger=ledger
            )
            self.assertEqual(code, 1)
            code, out, err = self.run_reviewer(
                rounds[:3], "behaviour", "--override", "a late fix", ledger=ledger
            )
            self.assertEqual(code, 0, err)
            self.assertIn("/root/review-170-behaviour-2,", json.loads(out)["task"])
            logged.assert_called_with(
                "reviewer-override",
                "PR #170 review-170-behaviour-2",
                HEAD,
                "a late fix",
            )

    def test_a_re_check_waits_for_every_first_stage_report(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            ledger = Path(directory)
            self.assertEqual(self.run_reviewer([], "porting", ledger=ledger)[0], 0)
            code, _, err = self.run_reviewer(
                ["review-170-behaviour"], "recheck", "--commits", "c", ledger=ledger
            )
            self.assertEqual(code, 1)
            self.assertIn("it needs a porting report", err)
            agents = ["review-170-behaviour", "review-170-porting"]
            code, _, err = self.run_reviewer(
                agents, "recheck", "--commits", "c", ledger=ledger
            )
            self.assertEqual(code, 0, err)

    def test_a_start_can_be_printed_again_or_released(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            ledger = Path(directory)
            _, first, _ = self.run_reviewer([], "behaviour", ledger=ledger)
            code, again, _ = self.run_reviewer(
                [], "behaviour", "--again", ledger=ledger
            )
            self.assertEqual((code, again), (0, first))
            self.assertEqual(len(json.loads((ledger / "170.json").read_text())), 1)
            code, out, _ = self.run_reviewer(
                [], "--release", "review-170-behaviour", ledger=ledger
            )
            self.assertEqual(code, 0)
            self.assertEqual(json.loads((ledger / "170.json").read_text()), [])
            self.assertEqual(self.run_reviewer([], "behaviour", ledger=ledger)[0], 0)
            # A start whose reviewer reported is a review, not a start to free.
            code, _, err = self.run_reviewer(
                ["review-170-behaviour"],
                "--release",
                "review-170-behaviour",
                ledger=ledger,
            )
            self.assertEqual(code, 1)
            self.assertIn("has reported", err)

    def test_a_ledger_it_cannot_read_is_named_not_taken_as_empty(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            (Path(directory) / "170.json").write_text("{not json")
            code, _, err = self.run_reviewer([], "behaviour", ledger=Path(directory))
        self.assertEqual(code, 1)
        self.assertIn("is not a ledger of starts", err)

    def test_reports_with_no_disposition_spend_nothing_and_any_model_counts(
        self,
    ) -> None:
        open_ended = FakeComments.comment(
            1100,
            f"Reviewed commit: {HEAD}\n"
            "Agent: /root/review-170-behaviour | Model: gpt-6.2-sol | Reasoning effort: high\n"
            "Still reading.",
        )
        submitted: list[review_report.Review] = [
            {
                "html_url": "https://github.com/example/fork/pull/170#pullrequestreview-9",
                "state": "COMMENTED",
                "commit_id": HEAD,
                "submitted_at": "2026-11-25T20:00:00Z",
                "body": "Agent: /root/review-170-porting | Model: claude-opus-5-5 | "
                "Reasoning effort: medium\nDisposition: accepted, whole PR",
            }
        ]
        with tempfile.TemporaryDirectory() as directory:
            ledger = Path(directory)
            for kind in ("behaviour", "porting"):
                code, _, err = self.run_reviewer(
                    [], kind, ledger=ledger, pr=ReviewerFixture(extra=[open_ended])
                )
                self.assertEqual(code, 0, err)
        with tempfile.TemporaryDirectory() as directory:
            ledger = Path(directory)
            code, _, err = self.run_reviewer(
                [], "behaviour", ledger=ledger, pr=ReviewerFixture(submitted=submitted)
            )
            self.assertEqual(code, 0, err)
            code, _, err = self.run_reviewer(
                [], "porting", ledger=ledger, pr=ReviewerFixture(submitted=submitted)
            )
            self.assertEqual(code, 1)
            self.assertIn("a second whole-PR porting review", err)

    def test_a_re_check_needs_the_first_stage_the_pr_shape_needs(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            ledger = Path(directory)
            only = ["review-170-behaviour"]
            code, _, err = self.run_reviewer(
                only, "recheck", "--commits", "c", ledger=ledger
            )
            self.assertEqual(code, 1)
            self.assertIn("it needs a porting report", err)
            # A PR with no game code has the behaviour review alone.
            code, _, err = self.run_reviewer(
                only,
                "recheck",
                "--commits",
                "c",
                ledger=ledger,
                pr=ReviewerFixture(files=("tools/x.py",)),
            )
            self.assertEqual(code, 0, err)

    def test_the_first_stage_asks_whether_rust_changes_reach_the_game(self) -> None:
        both, rust = review_start.FIRST_STAGE, ["tools/x.py", "rust/a.rs"]
        for output, code, expected in (
            ('["rust/a.rs"]', 0, both),
            ("[]", 0, ("behaviour",)),
            ("", 1, both),
        ):
            done = subprocess.CompletedProcess([], code, output, "fatal: no commit")
            with (
                self.subTest(output=output, code=code),
                patch.object(review_start.subprocess, "run", return_value=done) as run,
                patch("sys.stderr", new_callable=io.StringIO),
            ):
                review_start.changes_game_rust.cache_clear()
                self.addCleanup(review_start.changes_game_rust.cache_clear)
                self.assertEqual(review_start.first_stage(rust, "abc"), expected)
                self.assertEqual(run.call_args.args[0][-1], "abc")
                self.assertIn(review_start.PROTECTED, run.call_args.args[0])
                # A merged PR is measured from the branch before its merge (#1604).
                merged: review_start.Pull = {
                    "html_url": "",
                    "head": {"sha": "abc"},
                    "merged_at": "2026-12-27T03:00:00Z",
                    "merge_commit_sha": "fed",
                }
                review_start.first_stage(rust, "abc", review_start.base_of(merged))
                self.assertIn("fed^1", run.call_args.args[0])
                merged["merged_at"] = None  # An open PR's is GitHub's test merge.
                self.assertEqual(review_start.base_of(merged), review_start.PROTECTED)
                run.reset_mock()
                self.assertEqual(review_start.first_stage(["src/a.h"], "abc"), both)
                self.assertEqual(
                    review_start.first_stage(["docs/a.md"], "abc"), ("behaviour",)
                )
                run.assert_not_called()

    def test_an_ambiguous_retry_is_refused(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            ledger = Path(directory)
            for commit in ("a", "b"):
                self.run_reviewer([], "records", "--commits", commit, ledger=ledger)
            code, _, err = self.run_reviewer([], "records", "--again", ledger=ledger)
            self.assertEqual(code, 1)
            self.assertIn("name the one whose dispatch failed", err)
            code, out, _ = self.run_reviewer(
                [], "records", "--again", "review-170-records-porting", ledger=ledger
            )
            self.assertEqual(code, 0)
            self.assertIn("the commits a change and any other", json.loads(out)["task"])

    def test_a_ledger_entry_without_a_usable_call_is_refused(self) -> None:
        entry = {
            "name": "review-170-behaviour",
            "kind": "behaviour",
            "at": "x",
            "call": None,
        }
        with tempfile.TemporaryDirectory() as directory:
            (Path(directory) / "170.json").write_text(json.dumps([entry]))
            code, _, err = self.run_reviewer(
                [], "behaviour", "--again", ledger=Path(directory)
            )
        self.assertEqual(code, 1)
        self.assertIn("is not a ledger of starts", err)

    def test_a_comment_with_two_attributions_is_no_review(self) -> None:
        two = FakeComments.comment(
            1200,
            f"Reviewed commit: {HEAD}\n"
            "Agent: /root/review-170-behaviour | Model: gpt-6.2-sol | Reasoning effort: high\n"
            "Agent: /root/review-170-porting | Model: gpt-6.2-sol | Reasoning effort: high\n"
            "Disposition: accepted, whole PR",
        )
        with tempfile.TemporaryDirectory() as directory:
            code, _, err = self.run_reviewer(
                [], "behaviour", ledger=Path(directory), pr=ReviewerFixture(extra=[two])
            )
        self.assertEqual(code, 0, err)

    def test_records_reviews_past_the_limit_are_reported(self) -> None:
        chain = ["review-170-behaviour", "review-170-porting", "review-170-recheck"] + [
            f"review-170-records-porting-{n}" for n in (1, 2, 3, 4)
        ]
        with tempfile.TemporaryDirectory() as directory:
            _, out, _ = self.run_reviewer(chain, "--check", ledger=Path(directory))
            self.assertIn(
                "Past the limits: 3 (review-170-records-porting-2, "
                "review-170-records-porting-3, review-170-records-porting-4)",
                out,
            )
            self.assertFalse((Path(directory) / "170.json").exists())

    def test_report_accepts_any_model_and_still_checks_format(self) -> None:
        other = (
            f"Reviewed commit: {HEAD}\n"
            "Agent: /root/rev | Model: claude-opus-5-5 | Reasoning effort: medium\n"
            "Disposition: accepted, whole PR"
        )
        missing_header = (
            "Agent: /root/rev | Model: claude-opus-5-5 | Reasoning effort: medium\n"
            "Disposition: accepted, whole PR"
        )
        missing_disposition = (
            f"Reviewed commit: {HEAD}\n"
            "Agent: /root/rev | Model: claude-opus-5-5 | Reasoning effort: medium\n"
            "Still reading."
        )
        duplicate = (
            f"Reviewed commit: {HEAD}\n"
            "Agent: /root/rev | Model: claude-opus-5-5 | Reasoning effort: medium\n"
            "Agent: /root/rev | Model: claude-opus-5-5 | Reasoning effort: medium\n"
            "Disposition: accepted, whole PR"
        )

        def post(github: FakeComments, body: str) -> tuple[int, str]:
            with tempfile.TemporaryDirectory() as directory:
                path = Path(directory) / "report.md"
                path.write_text(body)
                with (
                    patch.object(status_comment, "gh", side_effect=github.gh),
                    patch(
                        "sys.argv",
                        [
                            "ci.py",
                            "report",
                            "170",
                            "--agent",
                            "/root/rev",
                            "--body-file",
                            str(path),
                            "--repo",
                            "example/fork",
                        ],
                    ),
                    patch("sys.stdout", new_callable=io.StringIO),
                    patch("sys.stderr", new_callable=io.StringIO) as err,
                ):
                    return ci.main(), err.getvalue()

        github = FakeComments([])
        code, err = post(github, other)
        self.assertEqual(code, 0, err)
        self.assertEqual(len(github.writes), 1)
        for label, bad, expected in (
            ("missing header", missing_header, "opens with `Reviewed commit: <sha>`"),
            ("missing disposition", missing_disposition, "gives no disposition"),
            ("duplicate attribution", duplicate, "exactly one attribution line"),
        ):
            with self.subTest(label):
                rejected = FakeComments([])
                code, err = post(rejected, bad)
                self.assertEqual(code, 1)
                self.assertIn(expected, err)
                self.assertEqual(rejected.writes, [])


class FailureCountTests(unittest.TestCase):
    def test_count_leaves_out_control_branches_unless_asked(self) -> None:
        runs = [
            {
                "id": 1,
                "html_url": "u1",
                "name": "Quick validation",
                "event": "pull_request",
                "head_branch": "control/900-x",
                "conclusion": "failure",
                "run_attempt": 1,
            },
            {
                "id": 2,
                "html_url": "u2",
                "name": "Requested validation",
                "event": "workflow_dispatch",
                "head_branch": "rust-migration",
                "display_title": "CI native PR 901 r " + HEAD,
                "conclusion": "failure",
                "run_attempt": 1,
            },
            {
                "id": 3,
                "html_url": "u3",
                "name": "Requested validation",
                "event": "merge_group",
                "head_branch": f"gh-readonly-queue/rust-migration/pr-902-{BASE}",
                "conclusion": "failure",
                "run_attempt": 1,
            },
            {
                "id": 4,
                "html_url": "u4",
                "name": "Quick validation",
                "event": "pull_request",
                "head_branch": "tools/1-x",
                "conclusion": "failure",
                "run_attempt": 1,
            },
            {
                "id": 5,
                "html_url": "u5",
                "name": "Quick validation",
                "event": "workflow_dispatch",
                "head_branch": "rust-migration",
                "display_title": "CI native PR 999 r " + HEAD,
                "conclusion": "success",
                "run_attempt": 1,
            },
        ]
        refs = {"pulls/901": "control/901-y", "pulls/902": "tools/902-z"}

        def gh(*args: str) -> str:
            self.assertIn("actions/runs?created=", args[-1])
            return json.dumps([{"workflow_runs": runs}])

        for controls, expected in (
            (False, "2 failed attempts since 2026-11-10, leaving out 2 on control/"),
            (True, "4 failed attempts since 2026-11-10"),
        ):
            args = argparse.Namespace(
                repo="example/fork", since="2026-11-10", controls=controls
            )
            api_calls: list[str] = []

            def fake_api(_: str, path: str, calls: list[str] = api_calls) -> dict:
                calls.append(path)
                return {"head": {"ref": refs[path]}}

            with (
                patch.object(ci, "gh", side_effect=gh),
                patch.object(ci, "api", side_effect=fake_api),
                patch("builtins.print") as printed,
            ):
                ci.failures(args)
            self.assertEqual(printed.call_args.args[0], expected)
            # Passing attempt-1 run (#999) never queries pulls/999.
            self.assertNotIn("pulls/999", api_calls)

    def test_count_reads_failed_prior_attempts_of_passed_and_in_progress_reruns(
        self,
    ) -> None:
        runs = [
            {
                "id": 10,
                "html_url": "https://example/runs/10",
                "name": "Requested validation",
                "display_title": "CI native PR 10",
                "event": "pull_request",
                "head_branch": "tools/10",
                "status": "completed",
                "conclusion": "success",
                "run_attempt": 2,
            },
            {
                "id": 11,
                "html_url": "https://example/runs/11",
                "name": "Quick validation",
                "display_title": "In progress rerun",
                "event": "pull_request",
                "head_branch": "tools/11",
                "status": "in_progress",
                "conclusion": None,
                "run_attempt": 3,
            },
        ]
        attempts = {
            "actions/runs/10/attempts/1": {"conclusion": "failure"},
            "actions/runs/11/attempts/1": {"conclusion": "timed_out"},
            "actions/runs/11/attempts/2": {"conclusion": "failure"},
        }
        args = argparse.Namespace(
            repo="example/fork", since="2026-11-10", controls=False
        )
        with (
            patch.object(ci, "gh", return_value=json.dumps([{"workflow_runs": runs}])),
            patch.object(ci, "api", side_effect=lambda _, path: attempts[path]),
            patch("builtins.print") as printed,
        ):
            ci.failures(args)
        lines = [call.args[0] for call in printed.call_args_list]
        self.assertEqual(
            lines,
            [
                "https://example/runs/10/attempts/1 Requested validation: CI native PR 10",
                "https://example/runs/11/attempts/1 Quick validation: In progress rerun",
                "https://example/runs/11/attempts/2 Quick validation: In progress rerun",
                "3 failed attempts (2 runs) since 2026-11-10, leaving out 0 on control/",
            ],
        )


def pr_review(
    number: int,
    commit_id: str,
    body: str,
    at: str,
    state: str = "COMMENTED",
) -> review_report.Review:
    return {
        "html_url": f"https://github.com/example/fork/pull/170#pullrequestreview-{number}",
        "state": state,
        "body": body,
        "commit_id": commit_id,
        "submitted_at": at,
    }


class ReviewGateTests(unittest.TestCase):
    """Unified report deduplication, Stage-1/re-check gate, and exempt
    unsafe_code enforcement in ci.py (#1292, #939 A1)."""

    ENTRY: dict[str, object] = {"state": "QUEUED", "position": 1}

    def enqueue(self, **options: object) -> tuple[str, list[tuple[str, ...]]]:
        return EnqueueHarness().enqueue(**options)

    def test_missing_stage_one_reports_and_tools_vs_game_code(self) -> None:
        with self.assertRaisesRegex(
            ValueError, "behaviour.*ci.py reviewer 170 behaviour"
        ):
            self.enqueue(reports=[])
        reported, _ = self.enqueue(entry=self.ENTRY)
        self.assertTrue(reported.startswith("queued"))
        behaviour = comment(
            1,
            review(HEAD, "/root/review-170-behaviour", "Disposition: accepted"),
            "2026-11-12T03:00:00Z",
        )
        porting = comment(
            2,
            review(HEAD, "/root/review-170-porting", "Disposition: accepted"),
            "2026-11-12T03:05:00Z",
        )
        for path in ("src/foo.cpp", "rust/lib.rs"):
            with (
                self.subTest(path=path),
                self.assertRaisesRegex(
                    ValueError, "porting.*ci.py reviewer 170 porting"
                ),
            ):
                self.enqueue(files=[{"filename": path}], reports=[behaviour])
        reported, _ = self.enqueue(
            files=[{"filename": "rust/lib.rs"}],
            reports=[behaviour, porting],
            entry=self.ENTRY,
        )
        self.assertTrue(reported.startswith("queued"))

    def test_a_stack_queues_only_behind_its_queued_lower_pr(self) -> None:
        behaviour = comment(
            1,
            review(PREVIOUS, "/root/review-170-behaviour", "Disposition: accepted"),
            "2026-11-12T03:00:00Z",
        )
        stack = {
            "rows": [row(PREVIOUS, "Feature: Own"), row(HEAD, "Feature: Lower")],
            "reports": [behaviour],
            "entry": self.ENTRY,
        }
        for lower, refused in ((set(), "commit\\(s\\) after behaviour"), ({HEAD}, "")):
            with (
                self.subTest(refused=refused),
                # The lower PR merges while enqueue waits; then every check runs anew.
                patch.object(
                    ci,
                    "stacked_on",
                    side_effect=[([169], lower)] * 2 + [([], lower)] * 2,
                ),
                patch.object(ci, "wait_below", side_effect=[True, False]) as waited,
                self.assertRaisesRegex(ValueError, refused)
                if refused
                else contextlib.nullcontext(),
            ):
                reported, _ = self.enqueue(**stack)
                self.assertTrue(reported.startswith("queued"))
                below = [call.args[2] for call in waited.call_args_list]
                self.assertEqual(below, [[169], []])
        error = ValueError("contains commits of #169")
        for override in (None, "root read it"):
            with (
                self.subTest(override=override),
                patch.object(ci, "stacked_on", side_effect=error),
                self.assertRaisesRegex(ValueError, "contains commits of #169"),
            ):
                self.enqueue(**stack, override=override)

    def test_self_review_rejected_and_cannot_be_overridden(self) -> None:
        own = comment(
            1,
            review(HEAD, "/implementation", "Disposition: accepted"),
            "2026-11-12T03:00:00Z",
        )
        for no_recheck in (None, "bypass"):
            with (
                self.subTest(no_recheck=no_recheck),
                self.assertRaisesRegex(
                    ValueError, "behaviour.*rejected self-review by /implementation"
                ),
            ):
                self.enqueue(reports=[own], no_recheck=no_recheck)

    def test_state_a_requires_every_stage_one_sha_to_cover_head(self) -> None:
        rows = [row(PREVIOUS, "Feature: A"), row(HEAD, "Fix: B")]
        behaviour_old = comment(
            1,
            review(PREVIOUS, "/root/review-170-behaviour", "Disposition: accepted"),
            "2026-11-12T03:00:00Z",
        )
        porting_head = comment(
            2,
            review(HEAD, "/root/review-170-porting", "Disposition: accepted"),
            "2026-11-12T03:05:00Z",
        )
        with self.assertRaisesRegex(
            ValueError, r"1 substantive commit\(s\) after behaviour"
        ):
            self.enqueue(
                files=[{"filename": "rust/lib.rs"}],
                rows=rows,
                reports=[behaviour_old, porting_head],
            )
        behaviour_head = comment(
            3,
            review(HEAD, "/root/review-170-behaviour", "Disposition: accepted"),
            "2026-11-12T03:10:00Z",
        )
        reported, _ = self.enqueue(
            files=[{"filename": "rust/lib.rs"}],
            rows=rows,
            reports=[behaviour_head, porting_head],
            entry=self.ENTRY,
        )
        self.assertTrue(reported.startswith("queued"))

    def test_duplicate_comment_and_submitted_review_count_as_one_recheck(self) -> None:
        behaviour = comment(
            1,
            review(
                PREVIOUS,
                "/root/review-170-behaviour",
                "Disposition: findings to remediate",
            ),
            "2026-11-12T03:00:00Z",
        )
        recheck_body = review(
            HEAD, "/root/review-170-recheck", "Disposition: findings to remediate"
        )
        recheck_comment = comment(2, recheck_body, "2026-11-12T04:00:00Z")
        recheck_review = pr_review(10, HEAD, recheck_body, "2026-11-12T05:00:00Z")
        rows = [row(PREVIOUS, "Feature: A"), row(HEAD, "Fix: B")]
        with self.assertRaisesRegex(ValueError, "recheck reported findings"):
            self.enqueue(
                rows=rows,
                reports=[behaviour, recheck_comment],
                reviews=[recheck_review],
            )
        closure_findings = pr_review(
            11,
            HEAD,
            review(
                HEAD,
                "/root/review-170-recheck-2",
                "Disposition: findings to remediate",
            ),
            "2026-11-12T06:00:00Z",
        )
        with self.assertRaisesRegex(
            ValueError,
            r"(?s)closure check reported findings.*ci\.py enqueue 170 --override",
        ):
            self.enqueue(
                rows=rows,
                reports=[behaviour, recheck_comment],
                reviews=[recheck_review, closure_findings],
                entry=self.ENTRY,
            )
        closure_accepted = pr_review(
            12,
            HEAD,
            review(HEAD, "/root/review-170-recheck-2", "Disposition: accepted"),
            "2026-11-12T06:00:00Z",
        )
        reported, _ = self.enqueue(
            rows=rows,
            reports=[behaviour, recheck_comment],
            reviews=[recheck_review, closure_accepted],
            entry=self.ENTRY,
        )
        self.assertTrue(reported.startswith("queued"))

    def test_round_three_gate_blocks_unaccepted_findings_and_allows_exempt_after_acceptance(
        self,
    ) -> None:
        """At the 3-round limit (ADR 0059, #1637): unaccepted findings always demand
        --override (rejecting --no-recheck); accepted round-3 reviews pass cleanly
        at head and still allow --no-recheck REASON for rule-exempt follow-ups."""
        rows = [
            row(PREVIOUS, "Feature: A"),
            row(MERGE, "Fix: Round 1"),
            row(HEAD, "Fix: Follow-up"),
        ]
        behaviour = comment(
            1,
            review(
                PREVIOUS,
                "/root/review-170-behaviour",
                "Disposition: findings to remediate",
            ),
            "2026-11-12T01:00:00Z",
        )
        recheck = comment(
            2,
            review(
                MERGE,
                "/root/review-170-recheck",
                "Disposition: findings to remediate",
            ),
            "2026-11-12T02:00:00Z",
        )
        base_review = comment(
            2,
            review(MERGE, "/root/review-170-base", "Disposition: accepted"),
            "2026-11-12T02:00:00Z",
        )
        base_review_2 = comment(
            3,
            review(MERGE, "/root/review-170-base-2", "Disposition: accepted"),
            "2026-11-12T03:00:00Z",
        )
        behaviour_accepted = comment(
            1,
            review(PREVIOUS, "/root/review-170-behaviour", "Disposition: accepted"),
            "2026-11-12T01:00:00Z",
        )

        # 1. Accepted closure check at HEAD queues cleanly without --override.
        closure_at_head = comment(
            3,
            review(HEAD, "/root/review-170-recheck-2", "Disposition: accepted"),
            "2026-11-12T03:00:00Z",
        )
        reported, _ = self.enqueue(
            rows=rows, reports=[behaviour, recheck, closure_at_head], entry=self.ENTRY
        )
        self.assertTrue(reported.startswith("queued"))

        # 2. Unaccepted closure check or Round-3 re-check (after scoped base)
        # rejects both plain enqueue and --no-recheck, demanding --override.
        closure_findings = comment(
            3,
            review(
                MERGE,
                "/root/review-170-recheck-2",
                "Disposition: findings to remediate",
            ),
            "2026-11-12T03:00:00Z",
        )
        round_three_findings = comment(
            3,
            review(
                MERGE,
                "/root/review-170-recheck",
                "Disposition: findings to remediate",
            ),
            "2026-11-12T03:00:00Z",
        )
        for case, reports, pattern in (
            (
                "closure-findings",
                [behaviour, recheck, closure_findings],
                r"(?s)closure check reported findings.*ci\.py enqueue 170 --override",
            ),
            (
                "base-plus-round3-findings",
                [behaviour, base_review, round_three_findings],
                r"(?s)recheck reported findings.*ci\.py enqueue 170 --override",
            ),
            (
                "stage1-findings-plus-two-base",
                [behaviour, base_review, base_review_2],
                r"(?s)behaviour reported findings.*ci\.py enqueue 170 --override",
            ),
        ):
            for no_recheck in (None, "exempt"):
                with (
                    self.subTest(case=case, no_recheck=no_recheck),
                    self.assertRaisesRegex(ValueError, pattern) as raised,
                ):
                    self.enqueue(rows=rows, reports=reports, no_recheck=no_recheck)
                text = str(raised.exception)
                self.assertNotIn("ci.py reviewer 170 recheck", text)
                self.assertNotIn("--no-recheck", text)
            with patch.object(
                ci.preflight_stamp, "log_override", return_value=Path("overrides.log")
            ) as logged:
                reported, _ = self.enqueue(
                    rows=rows,
                    reports=reports,
                    override=f"root verified {case}",
                    entry=self.ENTRY,
                )
            self.assertTrue(reported.startswith("queued"))
            logged.assert_called_once_with(
                "enqueue-override", "PR #170", HEAD, f"root verified {case}"
            )

        # 3. Accepted Round-3 review (Stage 1 + base + accepted recheck, or accepted
        # closure check) followed by an uncovered commit still blocks plain enqueue,
        # allows --no-recheck REASON for rule-exempt fixes, and allows --override.
        round_three_accepted = comment(
            3,
            review(MERGE, "/root/review-170-recheck", "Disposition: accepted"),
            "2026-11-12T03:00:00Z",
        )
        closure_before_head = comment(
            3,
            review(MERGE, "/root/review-170-recheck-2", "Disposition: accepted"),
            "2026-11-12T03:00:00Z",
        )
        for case, reports, pattern in (
            (
                "base-plus-round3-accepted",
                [behaviour, base_review, round_three_accepted],
                r"(?s)1 substantive commit\(s\) after recheck.*--no-recheck.*ci\.py enqueue 170 --override",
            ),
            (
                "closure-accepted-before-head",
                [behaviour, recheck, closure_before_head],
                r"(?s)1 substantive commit\(s\) after closure check.*--no-recheck.*ci\.py enqueue 170 --override",
            ),
            (
                "stage1-accepted-plus-two-base",
                [behaviour_accepted, base_review, base_review_2],
                r"(?s)2 substantive commit\(s\) after behaviour.*--no-recheck.*ci\.py enqueue 170 --override",
            ),
        ):
            with (
                self.subTest(case=case, mode="plain"),
                self.assertRaisesRegex(ValueError, pattern) as raised,
            ):
                self.enqueue(rows=rows, reports=reports)
            self.assertNotIn("ci.py reviewer 170 recheck", str(raised.exception))
            with patch.object(
                ci.preflight_stamp, "log_override", return_value=Path("overrides.log")
            ) as logged:
                reported, _ = self.enqueue(
                    rows=rows,
                    reports=reports,
                    no_recheck="Minor-only fix",
                    entry=self.ENTRY,
                )
            self.assertTrue(reported.startswith("queued"))
            logged.assert_called_once_with(
                "no-recheck", "PR #170", HEAD, "Minor-only fix"
            )
            with patch.object(
                ci.preflight_stamp, "log_override", return_value=Path("overrides.log")
            ) as logged:
                reported, _ = self.enqueue(
                    rows=rows,
                    reports=reports,
                    override=f"root verified {case}",
                    entry=self.ENTRY,
                )
            self.assertTrue(reported.startswith("queued"))
            logged.assert_called_once_with(
                "enqueue-override", "PR #170", HEAD, f"root verified {case}"
            )

    def test_submitted_only_review_feeds_unreviewed_base_updates(self) -> None:
        submitted = pr_review(
            1,
            HEAD,
            review(HEAD, "/root/review-170-behaviour", "Disposition: accepted"),
            "2026-11-12T03:00:00Z",
        )
        with patch.object(ci, "unreviewed_base_updates") as check:
            reported, _ = self.enqueue(
                reports=[], reviews=[submitted], entry=self.ENTRY
            )
        self.assertTrue(reported.startswith("queued"))
        self.assertEqual(len(check.call_args.args[3]), 1)
        self.assertEqual(check.call_args.args[3][0].sha, HEAD)

    def test_clean_base_update_merge_passes_without_recheck(self) -> None:
        behaviour = comment(
            1,
            review(PREVIOUS, "/root/review-170-behaviour", "Disposition: accepted"),
            "2026-11-12T03:00:00Z",
        )
        merge_rows = [
            row(PREVIOUS, "Feature: A"),
            row(HEAD, "Update: Merge rust-migration", parents=2),
        ]
        with (
            patch.object(
                ci.base_update,
                "git_bytes",
                return_value=subprocess.CompletedProcess([], 0, b"", b""),
            ) as git_bytes,
            patch.object(ci, "unreviewed_base_updates"),
        ):
            reported, _ = self.enqueue(
                rows=merge_rows, reports=[behaviour], entry=self.ENTRY
            )
        self.assertTrue(reported.startswith("queued"))
        git_bytes.assert_called_once()
        with (
            patch.object(
                ci.base_update,
                "git_bytes",
                return_value=subprocess.CompletedProcess([], 1, b"", b""),
            ),
            patch.object(ci, "unreviewed_base_updates"),
            self.assertRaisesRegex(
                ValueError, r"1 substantive commit\(s\) after behaviour"
            ),
        ):
            self.enqueue(rows=merge_rows, reports=[behaviour], entry=self.ENTRY)
        # Single-parent rows never invoke git merge-base.
        with patch.object(ci.base_update, "git_bytes") as git_bytes:
            self.enqueue(
                rows=[row(HEAD, "Feature: A")],
                reports=[
                    comment(
                        1,
                        review(
                            HEAD, "/root/review-170-behaviour", "Disposition: accepted"
                        ),
                        "2026-11-12T03:00:00Z",
                    )
                ],
                entry=self.ENTRY,
            )
        git_bytes.assert_not_called()

    def test_state_c_accepted_recheck_and_post_recheck_commit(self) -> None:
        rows = [row(PREVIOUS, "Feature: A"), row(HEAD, "Fix: B")]
        behaviour = comment(
            1,
            review(
                PREVIOUS,
                "/root/review-170-behaviour",
                "Disposition: findings to remediate",
            ),
            "2026-11-12T03:00:00Z",
        )
        recheck_head = comment(
            2,
            review(HEAD, "/root/review-170-recheck", "Disposition: accepted"),
            "2026-11-12T04:00:00Z",
        )
        reported, _ = self.enqueue(
            rows=rows, reports=[behaviour, recheck_head], entry=self.ENTRY
        )
        self.assertTrue(reported.startswith("queued"))
        recheck_old = comment(
            2,
            review(PREVIOUS, "/root/review-170-recheck", "Disposition: accepted"),
            "2026-11-12T04:00:00Z",
        )
        with self.assertRaisesRegex(
            ValueError, r"1 substantive commit\(s\) after recheck"
        ):
            self.enqueue(rows=rows, reports=[behaviour, recheck_old])
        with patch.object(
            ci.preflight_stamp, "log_override", return_value=Path("overrides.log")
        ) as logged:
            reported, _ = self.enqueue(
                rows=rows,
                reports=[behaviour, recheck_old],
                no_recheck="rule-exempt doc fix",
                entry=self.ENTRY,
            )
        self.assertTrue(reported.startswith("queued"))
        logged.assert_called_once_with(
            "no-recheck", "PR #170", HEAD, "rule-exempt doc fix"
        )

    # What each of enqueue's review checks raises, in place of its own reading.
    DEMANDS: Mapping[str, dict[str, Any]] = {
        "unreviewed_base_updates": {
            "side_effect": ci.ReviewDemand(
                "a merge", ("base",), "; ci.py reviewer 170 base"
            )
        },
        "unaccepted": {"return_value": [GROWTH_X]},
        "changed_unsafe_since_review": {"return_value": (BASE, ["f | unsafe_code"])},
    }

    def reports_of(self, *names: str) -> list[Mapping[str, Any]]:
        """Reports at PREVIOUS in order; a name ending in `!` has findings."""
        return [
            comment(
                n,
                review(
                    PREVIOUS,
                    f"/root/review-170-{name.rstrip('!')}",
                    "Disposition: "
                    + ("findings to remediate" if name.endswith("!") else "accepted"),
                ),
                f"2026-11-12T0{n}:00:00Z",
            )
            for n, name in enumerate(names, 1)
        ]

    def test_enqueue_names_only_a_review_that_reviewer_starts(self) -> None:
        """Every state of one to three rounds, with each check's demand: the
        review enqueue names starts, or enqueue leaves the rest to root."""
        rows = [row(PREVIOUS, "Feature: A"), row(HEAD, "Fix: B")]
        later = ("recheck", "recheck!", "base-behaviour", "records-porting")
        states = [
            (
                *first,
                *(
                    f"{name.rstrip('!')}-{n}{'!' * name.endswith('!')}"
                    for n, name in enumerate(rest)
                ),
            )
            for first in ((), ("behaviour",), ("behaviour!", "porting"))
            for count in range(3)
            for rest in itertools.product(later, repeat=count)
        ]
        named: set[str] = set()
        left = 0
        for state in states:
            reports = self.reports_of(*state)
            for check in (None, *self.DEMANDS):
                demand = (
                    patch.object(ci, check, **self.DEMANDS[check])
                    if check
                    else contextlib.nullcontext()
                )
                quiet = patch.object(ci, "unreviewed_base_updates")
                unsafe = patch.object(
                    ci, "changed_unsafe_since_review", return_value=("", [])
                )
                with self.subTest(state=state, check=check):
                    with quiet, unsafe, demand:
                        try:
                            self.enqueue(
                                files=[{"filename": "rust/x.rs"}],
                                rows=rows,
                                reports=reports,
                                entry=self.ENTRY,
                            )
                            continue
                        except ValueError as error:
                            text = str(error)
                    kinds = re.findall(r"ci\.py reviewer 170 (\w+)", text)
                    if not kinds:
                        self.assertIn("ci.py enqueue 170 --override", text)
                        left += 1
                    for kind in kinds:
                        named.add(kind)
                        argv = [kind] + ["--commits", "c"] * (
                            kind not in review_start.FIRST_STAGE
                        )
                        with tempfile.TemporaryDirectory() as directory:
                            code, _, err = ReviewerTests().run_reviewer(
                                [],
                                *argv,
                                ledger=Path(directory),
                                pr=ReviewerFixture(extra=cast(Any, reports)),
                            )
                        self.assertEqual(code, 0, err)
        self.assertEqual(
            named, {"behaviour", "porting", "recheck", "base", "records", "simulation"}
        )
        self.assertGreater(left, 0)

    def test_enqueue_respects_in_flight_starts_and_partial_stage_one(self) -> None:
        rows = [row(PREVIOUS, "Feature: A"), row(HEAD, "Fix: B")]
        files = [{"filename": "rust/x.rs"}]
        beh_start = [
            {
                "name": "review-170-behaviour",
                "kind": "behaviour",
                "at": "2026-11-12T01:00:00Z",
            }
        ]
        both_starts = [
            *beh_start,
            {
                "name": "review-170-porting",
                "kind": "porting",
                "at": "2026-11-12T01:01:00Z",
            },
        ]
        recheck_start = [
            {
                "name": "review-170-recheck",
                "kind": "recheck",
                "at": "2026-11-12T03:00:00Z",
            }
        ]
        # behaviour started in ledger, porting not started, plus a pending record:
        # enqueue names only porting (never behaviour or premature records).
        with (
            patch.object(ci, "unreviewed_base_updates"),
            patch.object(ci, "unaccepted", return_value=[GROWTH_X]),
            patch.object(ci, "changed_unsafe_since_review", return_value=("", [])),
            self.assertRaises(ValueError) as raised,
        ):
            self.enqueue(files=files, rows=rows, reports=[], starts=beh_start)
        text = str(raised.exception)
        self.assertEqual(re.findall(r"ci\.py reviewer 170 (\w+)", text), ["porting"])
        self.assertNotIn("--override", text)
        # Both Stage-1 reviews in flight: wait for reports, no start or override.
        with (
            patch.object(ci, "unreviewed_base_updates"),
            patch.object(ci, "unaccepted", return_value=[GROWTH_X]),
            patch.object(ci, "changed_unsafe_since_review", return_value=("", [])),
            self.assertRaises(ValueError) as raised,
        ):
            self.enqueue(files=files, rows=rows, reports=[], starts=both_starts)
        text = str(raised.exception)
        self.assertEqual(re.findall(r"ci\.py reviewer 170 (\w+)", text), [])
        self.assertIn("--release", text)
        self.assertNotIn("--override", text)
        # Re-check in flight after Stage-1 findings: wait for it, no override.
        s1 = self.reports_of("behaviour!", "porting")
        with (
            patch.object(ci, "unreviewed_base_updates"),
            patch.object(ci, "changed_unsafe_since_review", return_value=("", [])),
            self.assertRaises(ValueError) as raised,
        ):
            self.enqueue(files=files, rows=rows, reports=s1, starts=recheck_start)
        text = str(raised.exception)
        self.assertEqual(re.findall(r"ci\.py reviewer 170 (\w+)", text), [])
        self.assertIn("Started review(s) awaiting a report: review-170-recheck", text)
        self.assertNotIn("--override", text)
        # In-flight base review covers base demand: enqueue waits instead of
        # recommending a duplicate start that would consume the final round.
        accepted = self.reports_of("behaviour", "porting")
        base_start = [
            {
                "name": "review-170-base-behaviour",
                "kind": "base",
                "at": "2026-11-12T04:00:00Z",
            }
        ]
        with (
            patch.object(
                ci,
                "unreviewed_base_updates",
                **self.DEMANDS["unreviewed_base_updates"],
            ),
            patch.object(ci, "changed_unsafe_since_review", return_value=("", [])),
            self.assertRaises(ValueError) as raised,
        ):
            self.enqueue(
                files=files,
                rows=[row(PREVIOUS, "Feature: A")],
                reports=accepted,
                starts=base_start,
            )
        text = str(raised.exception)
        self.assertEqual(re.findall(r"ci\.py reviewer 170 (\w+)", text), [])
        self.assertIn(
            "Started review(s) awaiting a report: review-170-base-behaviour", text
        )
        self.assertNotIn("--override", text)

    def test_final_round_base_review_clears_both_base_and_cleanup_acceptance(
        self,
    ) -> None:
        """Round 3 base review after an accepted re-check covers both the
        conflicted merge and a pending JSON cleanup record without needing
        a fourth round or an override."""
        record = {
            "kind": "growth",
            "counter": "tools_cpp",
            "added": {"tools/x.cpp": 1},
            "existing_alternatives": "none",
            "reason": "test",
            "retiring_owner": "#736",
            "retirement_condition": "retired",
        }
        prior = self.reports_of("behaviour!", "porting", "recheck")
        rows = [
            row(PREVIOUS, "Feature: A"),
            row(HEAD, "Update: Merge rust-migration", parents=2),
        ]
        base_demand = ci.ReviewDemand(
            f"PR #170 at {HEAD} has 1 base update(s) with conflicts",
            ("base",),
            f"\nHave one review name them all: python3 tools/ci.py reviewer 170 base --commits {HEAD}",
        )
        with (
            patch.object(ci, "is_base_update_merge", return_value=True),
            patch.object(ci, "unreviewed_base_updates", side_effect=base_demand),
            patch.object(ci, "changed_unsafe_since_review", return_value=("", [])),
            self.assertRaises(ValueError) as raised,
        ):
            self.enqueue(
                files=[{"filename": "rust/x.rs"}],
                rows=rows,
                reports=prior,
                records=[record],
            )
        text = str(raised.exception)
        self.assertEqual(re.findall(r"ci\.py reviewer 170 (\w+)", text), ["base"])
        self.assertIn("lacks 1 cleanup acceptance", text)
        # The base review accepts the pending record in its report; the second
        # enqueue passes with no fourth round and no override.
        fence = (
            "```cleanup-acceptance\n"
            + json.dumps(
                {
                    "head": HEAD,
                    "accept": [
                        {
                            "kind": "growth",
                            "counter": "tools_cpp",
                            "added": {"tools/x.cpp": 1},
                        }
                    ],
                }
            )
            + "\n```"
        )
        base_report = comment(
            4,
            review(
                HEAD,
                "/root/review-170-base-behaviour",
                f"{fence}\nDisposition: accepted, base behaviour for {HEAD[:10]}",
            ),
            "2026-11-12T04:00:00Z",
        )
        merge = ci.base_update.Merge(HEAD, [], ci.base_update.NEEDS_REVIEW, [])
        self.assertEqual(
            ci.covered(170, [merge], [HEAD], ci.posted_reports([base_report])),
            {HEAD},
        )
        with (
            patch.object(ci, "is_base_update_merge", return_value=True),
            patch.object(ci, "unreviewed_base_updates"),
            patch.object(ci, "changed_unsafe_since_review", return_value=("", [])),
        ):
            reported, _ = self.enqueue(
                files=[{"filename": "rust/x.rs"}],
                rows=rows,
                reports=[*prior, base_report],
                records=[record],
                comments=[{"body": base_report["body"]}],
                entry=self.ENTRY,
            )
        self.assertTrue(reported.startswith("queued"))

    def test_tools_only_pr_refuses_porting_after_three_rounds(self) -> None:
        agents = [
            "review-170-behaviour",
            "review-170-recheck",
            "review-170-recheck-2",
        ]
        tools_only = ReviewerFixture(files=("tools/ci.py",))
        with tempfile.TemporaryDirectory() as directory:
            code, out, err = ReviewerTests().run_reviewer(
                agents, "porting", ledger=Path(directory), pr=tools_only
            )
        self.assertEqual((code, out), (1, ""))
        self.assertIn("a review after its 3 rounds", err)
        # On a tools-only PR, an unrequired porting review counts as a round.
        self.assertEqual(
            review_start.rounds(["behaviour", "porting"], ("behaviour",)), 2
        )

    def test_accepted_recheck_with_post_recheck_commit_keeps_no_recheck_hint(
        self,
    ) -> None:
        rows = [row(PREVIOUS, "Feature: A"), row(HEAD, "Fix: B")]
        reports = self.reports_of("behaviour!", "recheck")
        with (
            patch.object(ci, "unreviewed_base_updates"),
            self.assertRaises(ValueError) as raised,
        ):
            self.enqueue(rows=rows, reports=reports)
        text = str(raised.exception)
        self.assertNotIn("ci.py reviewer 170 recheck", text)
        self.assertIn("--no-recheck", text)
        self.assertIn("ci.py reviewer 170 simulation", text)
        self.assertIn("ci.py enqueue 170 --override", text)

    def test_duplicate_first_stage_counts_as_a_round(self) -> None:
        self.assertEqual(review_start.rounds([]), 1)
        self.assertEqual(review_start.rounds(["behaviour", "porting"]), 1)
        self.assertEqual(review_start.rounds(["behaviour", "behaviour"]), 2)
        self.assertEqual(
            review_start.rounds(["behaviour", "porting", "behaviour", "recheck"]), 3
        )

    def test_override_passes_each_review_check_and_never_ci(self) -> None:
        rows = [row(PREVIOUS, "Feature: A"), row(HEAD, "Fix: B")]
        used = self.reports_of("behaviour!", "recheck!", "base-behaviour")
        clean = [
            comment(
                1,
                review(HEAD, "/root/review-170-behaviour", "Disposition: accepted"),
                "2026-11-12T01:00:00Z",
            )
        ]
        cases: tuple[tuple[str | None, list[Mapping[str, Any]], str], ...] = (
            (None, used, "recheck reported findings"),
            (None, [], "lacks required independent Stage-1"),
            ("unreviewed_base_updates", clean, "a merge"),
            ("changed_unsafe_since_review", clean, "f | unsafe_code"),
        )
        for check, reports, text in cases:
            quiet = patch.object(ci, "unreviewed_base_updates")
            demand = (
                patch.object(ci, check, **self.DEMANDS[check])
                if check
                else contextlib.nullcontext()
            )
            harness = EnqueueHarness()
            with (
                self.subTest(text),
                quiet,
                demand,
                patch.object(
                    ci.preflight_stamp,
                    "log_override",
                    return_value=Path("overrides.log"),
                ) as logged,
            ):
                with self.assertRaises(ValueError) as raised:
                    harness.enqueue(rows=rows, reports=reports)
                self.assertIn(text, str(raised.exception))
                logged.assert_not_called()
                with self.assertRaisesRegex(ValueError, "non-empty REASON"):
                    harness.enqueue(rows=rows, reports=reports, override=" ")
                red = {**EnqueueHarness.QUICK, "conclusion": "failure"}
                with self.assertRaisesRegex(ValueError, "is not green"):
                    harness.enqueue(
                        rows=rows, reports=reports, override="read it", quick=red
                    )
                logged.assert_not_called()
                with self.assertRaisesRegex(
                    ValueError, "either --no-recheck or --override"
                ):
                    harness.enqueue(
                        rows=rows,
                        reports=reports,
                        no_recheck="doc fix",
                        override="read it",
                    )
                logged.assert_not_called()
                reported, _ = harness.enqueue(
                    rows=rows, reports=reports, override="read it", entry=self.ENTRY
                )
                self.assertTrue(reported.startswith("queued"))
                logged.assert_called_once_with(
                    "enqueue-override", "PR #170", HEAD, "read it"
                )
                self.assertIn(text, str(harness.printed.call_args_list))
        # The merge group refuses a record without an acceptance whatever enqueue
        # is told, so --override passes none: it prints root's block (#1574).
        with (
            patch.object(ci, "unreviewed_base_updates"),
            patch.object(ci, "unaccepted", return_value=[GROWTH_X]),
            patch.object(ci.preflight_stamp, "log_override") as logged,
            self.assertRaises(ValueError) as raised,
        ):
            EnqueueHarness().enqueue(rows=rows, reports=clean, override="read it")
        logged.assert_not_called()
        text = str(raised.exception)
        self.assertIn("growth x", text)
        self.assertIn("--override passes no cleanup acceptance", text)
        block = re.search(r"```cleanup-acceptance\n(.*?)\n```", text, re.S)
        assert block is not None
        self.assertEqual(json.loads(block[1]), {"head": HEAD, "accept": [GROWTH_X]})
        # Local clone errors are never swallowed by --override.
        with (
            patch.object(
                ci,
                "unreviewed_base_updates",
                side_effect=ValueError("Commit abc is not in this clone"),
            ),
            patch.object(ci.preflight_stamp, "log_override") as logged,
            self.assertRaisesRegex(ValueError, "not in this clone"),
        ):
            EnqueueHarness().enqueue(rows=rows, reports=clean, override="read it")
        logged.assert_not_called()

    def test_post_closure_changed_exempt_unsafe_refused_and_listed(self) -> None:
        site = "rust/foo.rs | fn f | allow unsafe_code"
        rows = [row(PREVIOUS, "Feature: A"), row(HEAD, "Fix: B")]
        files = [{"filename": "rust/foo.rs"}]
        closure_reports = [
            comment(
                1,
                review(
                    PREVIOUS,
                    "/root/review-170-behaviour",
                    "Disposition: findings to remediate",
                ),
                "2026-11-12T01:00:00Z",
            ),
            comment(
                2,
                review(
                    PREVIOUS,
                    "/root/review-170-porting",
                    "Disposition: findings to remediate",
                ),
                "2026-11-12T02:00:00Z",
            ),
            comment(
                3,
                review(
                    PREVIOUS,
                    "/root/review-170-recheck",
                    "Disposition: findings to remediate",
                ),
                "2026-11-12T03:00:00Z",
            ),
            comment(
                4,
                review(
                    PREVIOUS,
                    "/root/review-170-recheck-2",
                    "Disposition: findings to remediate",
                ),
                "2026-11-12T04:00:00Z",
            ),
        ]
        # Refused after closure (3 rounds used) even with --no-recheck; no override
        # logged, and no fourth-round reviewer command is printed.
        with (
            patch.object(ci, "changed_exempt_unsafe_sites", return_value=[site]),
            patch.object(ci.preflight_stamp, "log_override") as logged,
            self.assertRaisesRegex(
                ValueError,
                f"(?s)exempt unsafe_code.*{re.escape(site)}.*"
                r"a review after its 3 rounds.*ci\.py enqueue 170 --override",
            ) as raised,
        ):
            self.enqueue(
                files=files,
                rows=rows,
                reports=closure_reports,
                no_recheck="cannot skip unsafe",
            )
        self.assertNotIn("ci.py reviewer 170 records", str(raised.exception))
        logged.assert_not_called()
        # With Round 3 still open (2 rounds used), enqueue still names records.
        two_rounds = [
            *closure_reports[:2],
            comment(
                3,
                review(PREVIOUS, "/root/review-170-recheck", "Disposition: accepted"),
                "2026-11-12T03:00:00Z",
            ),
        ]
        with (
            patch.object(ci, "changed_exempt_unsafe_sites", return_value=[site]),
            patch.object(ci.preflight_stamp, "log_override") as logged,
            self.assertRaisesRegex(
                ValueError,
                f"(?s)exempt unsafe_code.*{re.escape(site)}.*"
                f"ci\\.py reviewer 170 records --commits "
                f"{PREVIOUS[:10]}\\.\\.{HEAD[:10]}",
            ),
        ):
            self.enqueue(
                files=files,
                rows=rows,
                reports=two_rounds,
                no_recheck="cannot skip unsafe",
            )
        logged.assert_not_called()
        # Non-records / non-accepted reviews do not clear changed unsafe_code.
        for label, extra in (
            (
                "simulation",
                comment(
                    5,
                    review(
                        HEAD,
                        "/root/review-170-simulation-behaviour",
                        "Disposition: accepted",
                    ),
                    "2026-11-12T05:00:00Z",
                ),
            ),
            (
                "base",
                comment(
                    5,
                    review(
                        HEAD, "/root/review-170-base-behaviour", "Disposition: accepted"
                    ),
                    "2026-11-12T05:00:00Z",
                ),
            ),
            (
                "records with findings",
                comment(
                    5,
                    review(
                        HEAD,
                        "/root/review-170-records-porting",
                        "Disposition: findings to remediate",
                    ),
                    "2026-11-12T05:00:00Z",
                ),
            ),
        ):
            with (
                self.subTest(label),
                patch.object(
                    ci, "changed_exempt_unsafe_sites", return_value=[site]
                ) as check,
            ):
                facts = ci.independent_reviews(
                    170, [*closure_reports, extra], [], HEAD, "/implementation"
                )
                self.assertEqual(
                    ci.unreviewed_exempt_unsafe(
                        ci.ReviewContext(
                            "example/fork",
                            170,
                            PULL,
                            HEAD,
                            files,
                            facts.reports,
                            ci.Comparison(rows, True),
                        )
                    ),
                    [f"changed unsafe_code since {PREVIOUS[:10]}: {site}"],
                )
                check.assert_called_once_with(PREVIOUS, HEAD)
        # Accepted records review at head clears exempt unsafe_code; closure check
        # with findings still requires root's --override (never silently bypassed).
        accepted_records = comment(
            6,
            review(HEAD, "/root/review-170-records-porting", "Disposition: accepted"),
            "2026-11-12T06:00:00Z",
        )
        with patch.object(ci, "changed_exempt_unsafe_sites") as check:
            facts = ci.independent_reviews(
                170, [*closure_reports, accepted_records], [], HEAD, "/implementation"
            )
            self.assertEqual(
                ci.unreviewed_exempt_unsafe(
                    ci.ReviewContext(
                        "example/fork", 170, PULL, HEAD, files, facts.reports
                    )
                ),
                [],
            )
            with self.assertRaises(ValueError) as raised:
                self.enqueue(
                    files=files,
                    rows=rows,
                    reports=[*closure_reports, accepted_records],
                    entry=self.ENTRY,
                )
            self.assertIn("closure check reported findings", str(raised.exception))
            self.assertNotIn("unsafe_code", str(raised.exception))
            with patch.object(
                ci.preflight_stamp, "log_override", return_value=Path("overrides.log")
            ):
                reported, _ = self.enqueue(
                    files=files,
                    rows=rows,
                    reports=[*closure_reports, accepted_records],
                    override="root verified",
                    entry=self.ENTRY,
                )
        check.assert_not_called()
        self.assertTrue(reported.startswith("queued"))

    def test_no_recheck_empty_rejected_and_state_never_logs_override(self) -> None:
        with self.assertRaisesRegex(ValueError, "non-empty REASON"):
            self.enqueue(no_recheck="   ")
        findings = comment(
            1,
            review(
                HEAD, "/root/review-170-behaviour", "Disposition: findings to remediate"
            ),
            "2026-11-12T03:00:00Z",
        )
        world = World(runs=[[StateTests.NATIVE_GREEN]], comments=[[findings]])
        with patch.object(ci.preflight_stamp, "log_override") as logged:
            code, output, _ = StateTests().state(world=world)
        self.assertEqual(code, 0)
        self.assertIn("enqueue checks: blocked:", output)
        self.assertIn("behaviour reported findings", output)
        logged.assert_not_called()

    def test_changed_exempt_unsafe_sites_subprocess_wrapper(self) -> None:
        site = "rust/x.rs | mod m | allow unsafe_code"
        ok = subprocess.CompletedProcess([], 0, json.dumps([site]), "")
        with patch.object(ci.subprocess, "run", return_value=ok) as run:
            self.assertEqual(ci.changed_exempt_unsafe_sites(PREVIOUS, HEAD), [site])
        run.assert_called_once_with(
            [
                sys.executable,
                str(ci.CHECKOUT / "tools" / "lint-policy.py"),
                "--changed-exempt-unsafe",
                PREVIOUS,
                HEAD,
            ],
            capture_output=True,
            text=True,
        )
        failed = subprocess.CompletedProcess([], 1, "", "bad object deadbeef")
        with (
            patch.object(ci.subprocess, "run", return_value=failed),
            self.assertRaisesRegex(ValueError, "git fetch origin.*bad object deadbeef"),
        ):
            ci.changed_exempt_unsafe_sites(PREVIOUS, HEAD)
        bad_json = subprocess.CompletedProcess([], 0, '{"not": "a list"}', "")
        with (
            patch.object(ci.subprocess, "run", return_value=bad_json),
            self.assertRaisesRegex(ValueError, "Unexpected output"),
        ):
            ci.changed_exempt_unsafe_sites(PREVIOUS, HEAD)

    def test_accepted_scoped_simulation_review_covers_post_recheck_fix(self) -> None:
        """A CI-found simulation fix after an accepted re-check passes once a
        scoped `simulation-behaviour` review accepts it, while unsafe edits
        still require records review (PR #1297 review)."""
        files = [{"filename": "rust/openttd-kernels/src/a.rs"}]
        rows = [
            {
                "sha": PREVIOUS,
                "commit": {"message": "Fix: initial"},
                "parents": [{"sha": BASE}],
            },
            {
                "sha": MERGE,
                "commit": {"message": "Fix: review"},
                "parents": [{"sha": PREVIOUS}],
            },
            {
                "sha": HEAD,
                "commit": {"message": "Fix: simulation"},
                "parents": [{"sha": MERGE}],
            },
        ]
        stage_and_recheck = [
            comment(
                1,
                review(
                    PREVIOUS,
                    "/root/review-170-behaviour",
                    "Disposition: findings to remediate",
                ),
                "2026-11-12T01:00:00Z",
            ),
            comment(
                2,
                review(PREVIOUS, "/root/review-170-porting", "Disposition: accepted"),
                "2026-11-12T01:05:00Z",
            ),
            comment(
                3,
                review(MERGE, "/root/review-170-recheck", "Disposition: accepted"),
                "2026-11-12T02:00:00Z",
            ),
        ]
        sim_findings = comment(
            4,
            review(
                HEAD,
                "/root/review-170-simulation-behaviour",
                "Disposition: findings to remediate, simulation",
            ),
            "2026-11-12T03:00:00Z",
        )
        # Round-3 scoped simulation findings after an accepted re-check must
        # reject both plain enqueue and --no-recheck, demanding --override.
        for no_recheck in (None, "exempt"):
            with (
                self.subTest(case="round3-scoped-findings", no_recheck=no_recheck),
                patch.object(ci, "changed_exempt_unsafe_sites", return_value=[]),
                self.assertRaisesRegex(
                    ValueError,
                    r"(?s)1 substantive commit\(s\) after recheck.*ci\.py enqueue 170 --override",
                ) as raised,
            ):
                self.enqueue(
                    files=files,
                    rows=rows,
                    reports=[*stage_and_recheck, sim_findings],
                    no_recheck=no_recheck,
                )
            text = str(raised.exception)
            self.assertNotIn("--no-recheck", text)
            self.assertNotIn("ci.py reviewer 170 recheck", text)
        with (
            patch.object(ci, "changed_exempt_unsafe_sites", return_value=[]),
            patch.object(
                ci.preflight_stamp, "log_override", return_value=Path("overrides.log")
            ) as logged,
        ):
            reported, _ = self.enqueue(
                files=files,
                rows=rows,
                reports=[*stage_and_recheck, sim_findings],
                override="root verified simulation fix",
                entry=self.ENTRY,
            )
        self.assertTrue(reported.startswith("queued"))
        logged.assert_called_once_with(
            "enqueue-override", "PR #170", HEAD, "root verified simulation fix"
        )
        sim_accepted = comment(
            5,
            review(
                HEAD,
                "/root/review-170-simulation-behaviour",
                f"Disposition: accepted, {HEAD[:10]}",
            ),
            "2026-11-12T03:30:00Z",
        )
        # Passes ordinary review gate when no unsafe_code changed.
        with patch.object(ci, "changed_exempt_unsafe_sites", return_value=[]):
            reported, _ = self.enqueue(
                files=files,
                rows=rows,
                reports=[*stage_and_recheck, sim_accepted],
                entry=self.ENTRY,
            )
        self.assertTrue(reported.startswith("queued"))
        # Still blocks if the simulation fix changed an exempt unsafe_code body.
        with (
            patch.object(
                ci,
                "changed_exempt_unsafe_sites",
                return_value=[
                    "rust/openttd-kernels/src/a.rs | fn f | allow unsafe_code"
                ],
            ) as check,
            self.assertRaisesRegex(ValueError, "changed 1 exempt unsafe_code"),
        ):
            self.enqueue(
                files=files, rows=rows, reports=[*stage_and_recheck, sim_accepted]
            )
        check.assert_called_once_with(MERGE, HEAD)

    def test_submitted_review_uses_explicit_header_sha_over_platform_commit_id(
        self,
    ) -> None:
        """A submitted GitHub review whose body names commit A does not credit
        a later pushed commit B attached as `commit_id` (PR #1297 review)."""
        rows = [
            {
                "sha": PREVIOUS,
                "commit": {"message": "Add: A"},
                "parents": [{"sha": BASE}],
            },
            {
                "sha": HEAD,
                "commit": {"message": "Fix: B"},
                "parents": [{"sha": PREVIOUS}],
            },
        ]
        submitted_for_a = {
            "html_url": "https://github.com/example/fork/pull/170#pullrequestreview-9",
            "state": "COMMENTED",
            "commit_id": HEAD,
            "submitted_at": "2026-11-12T03:00:00Z",
            "body": review(
                PREVIOUS, "/root/review-170-behaviour", "Disposition: accepted"
            ),
        }
        with self.assertRaisesRegex(
            ValueError,
            rf"1 substantive commit\(s\) after behaviour \({PREVIOUS[:10]}\)",
        ):
            self.enqueue(rows=rows, reports=[], reviews=[submitted_for_a])
        # A submitted review with no explicit header still falls back to commit_id.
        no_header = {
            "html_url": "https://github.com/example/fork/pull/170#pullrequestreview-10",
            "state": "COMMENTED",
            "commit_id": HEAD,
            "submitted_at": "2026-11-12T03:05:00Z",
            "body": (
                "Agent: /root/review-170-behaviour | Model: m | Reasoning effort: high\n\n"
                "Disposition: accepted\n"
            ),
        }
        reported, _ = self.enqueue(
            rows=rows, reports=[], reviews=[no_header], entry=self.ENTRY
        )
        self.assertTrue(reported.startswith("queued"))


if __name__ == "__main__":
    unittest.main()
