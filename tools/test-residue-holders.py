#!/usr/bin/env python3
"""Work a PR leaves is held by a comment on the open issue that does it (#1441).

The bodies are shortened from merged PRs: the losses Steering 48 found (#1499,
#1532, #1484), the one Steering 49 found (#1595) and forms that hold or hand
nothing on. `owed` lists what still names an issue that is about to close.
"""

from __future__ import annotations

import subprocess
import tempfile
import unittest
from collections.abc import Collection
from pathlib import Path
from unittest import mock

import residue_holders as rh

URL = "https://github.com/example/fork/issues"
# Issue or PR number -> (pull, open); comment id -> the number it is on.
REFS = {
    1041: rh.Ref(False, True),
    1043: rh.Ref(False, True),
    1397: rh.Ref(False, True),
    1400: rh.Ref(False, True),
    1401: rh.Ref(False, True),
    1495: rh.Ref(True, False),
    1520: rh.Ref(False, True),
    1578: rh.Ref(False, True),
    656: rh.Ref(False, False),
    1505: rh.Ref(False, True, tracker=True),
    1563: rh.Ref(True, True),
    1500: rh.Ref(False, False),
    736: rh.Ref(False, True),
}
COMMENTS = {11: 736, 12: 1401, 13: 656, 14: 1043, 15: 1505, 16: 1563, 17: 1578}


def check(
    residue: str,
    limits: str = "None.",
    closes: Collection[int] = (),
    part: Collection[int] = (),
    stays: str = "Unchanged.",
) -> list[str]:
    body = (
        f"Agent: /x\n\n## Stays in C++\n\n{stays}\n\n## Residue\n\n{residue}\n\n"
        f"## Checks\n\nok\n\n## Known limits\n\n{limits}\n"
    )
    return rh.problems(body, set(closes), set(part), COMMENTS.get, REFS.get)


class HeldTests(unittest.TestCase):
    def test_a_linked_comment_on_an_open_issue_holds_an_item(self) -> None:
        self.assertEqual(check(f"- The mock stays: {URL}/736#issuecomment-11"), [])

    def test_none_and_a_later_pr_of_the_own_open_issue_hand_nothing_on(self) -> None:
        for residue in (
            "None.",
            "None beyond PR B.",
            "- The compiler: PR 2 of #1397, which keeps it open.",
        ):
            with self.subTest(residue=residue):
                self.assertEqual(check(residue, part={1397}), [])

    def test_a_note_under_known_limits_passes(self) -> None:
        limits = "- A face without a character map crashes the original.\n- The branch holds #1495's head."
        self.assertEqual(check("None.", limits), [])

    def test_a_standing_decision_holds_an_unsupported_platform(self) -> None:
        self.assertEqual(
            check("- The macOS files do not compile until macOS returns (ADR 0044)."),
            [],
        )

    def test_a_body_without_sections_has_no_items(self) -> None:
        self.assertEqual(rh.items(""), [])
        self.assertEqual(rh.items("Part of #1397. Residue: none"), [])

    def test_a_bot_footer_after_the_last_section_is_not_an_item(self) -> None:
        self.assertEqual(
            check("None.", "None.\n\n---\n<sup>Blacksmith</sup> #1041"), []
        )

    def test_a_lead_in_names_the_holder_of_each_entry(self) -> None:
        residue = f"Kept on [#736]({URL}/736#issuecomment-11):\n- `fleet-console.cpp`\n- `pbs-console.cpp`"
        self.assertEqual(check(residue), [])


class StaysTests(unittest.TestCase):
    def test_a_stay_naming_its_holder_needs_a_comment_on_it(self) -> None:
        # #1595: "until `main` is Rust (#1400)" with Residue "None".
        found = check("None.", stays="`rust_window.cpp` calls the bind until #1400.")
        self.assertEqual([f.split(":")[0] for f in found], ["Stays in C++"])

    def test_a_residue_link_on_the_named_issue_holds_the_stay(self) -> None:
        stays = "- The arrays that `tree_gui.cpp` reads (#736)."
        self.assertEqual(check(f"- {URL}/736#issuecomment-11", stays=stays), [])

    def test_a_stay_naming_no_issue_or_the_own_issue_passes(self) -> None:
        for stays in ("Nothing changes.", "- The faces, for PR 2 of #1397."):
            with self.subTest(stays=stays):
                self.assertEqual(check("None.", part={1397}, stays=stays), [])

    def test_a_stay_left_to_a_phase_is_refused(self) -> None:
        self.assertEqual(len(check("None.", stays="The slots stay until phase 6.")), 1)

    def test_a_phase_whose_issue_a_residue_link_holds_passes(self) -> None:
        # #1563's script-engine slots: "until phase 6 (#1578)", linked on #1578.
        stays = "- The script engine's slots, until phase 6 (#1578)."
        self.assertEqual(
            check(f"- The slots: {URL}/1578#issuecomment-17", stays=stays), []
        )

    def test_each_table_row_is_an_item(self) -> None:
        # #1540: one row's link held the whole table, and its last row went to phase 6.
        stays = (
            "| What | Removed by |\n| --- | --- |\n"
            f"| `settings.cpp`'s lists | [#736]({URL}/736#issuecomment-11) |\n"
            "| `script_gamesettings.cpp` | phase 6 |"
        )
        found = check("None.", stays=stays)
        self.assertEqual(len(found), 1, found)
        self.assertIn("script_gamesettings", found[0])


class OwedTests(unittest.TestCase):
    def test_each_text_naming_the_issue_is_listed_once(self) -> None:
        pulls = [
            (1595, "## Stays in C++\n\nThe bind, until `main` is Rust (#1400).\n"),
            (1626, f"## Residue\n\n- The cache step: {URL}/1400#issuecomment-5\n"),
            (1601, "## Residue\n\nNone, see #14000.\n"),
        ]
        issues = [
            (736, "| #1400 startup | 9 | 1,543 |\n| #1448 | 3 |"),
            (1400, "This issue: #1400."),
        ]
        tree = [
            'migration/cleanup-records/a.json:76:  "retiring_owner": "#1400"',
            "rust/x.rs:3: // #1401 only",
        ]
        found = rh.owed(1400, pulls, issues, tree)
        self.assertEqual(len(found), 4, found)
        self.assertTrue(found[0].startswith("PR #1595, Stays in C++"))
        self.assertTrue(found[2].startswith("#736: | #1400"))
        self.assertIn("cleanup-records", found[3])
        self.assertIn("Owed:", rh.owed_report(1400, found))

    def test_the_tree_search_finds_a_url_as_well_as_a_number(self) -> None:
        # tools/kept-fixture-exports.txt names #736's comment by its URL alone.
        with tempfile.TemporaryDirectory() as root:
            git = ["git", "-C", root, "-c", "user.name=t", "-c", "user.email=t@t"]
            subprocess.run([*git, "init", "-q"], check=True)
            Path(root, "tools").mkdir()
            Path(root, "tools", "kept.txt").write_text(
                f"# ({URL}/736#issuecomment-6804817013)\nx | y | #736\nz | #7360\n"
            )
            subprocess.run([*git, "add", "."], check=True)
            subprocess.run([*git, "commit", "-qm", "x"], check=True)
            with mock.patch.object(rh, "_gh", return_value="[]"):
                found = rh.read_owed(736, "o/r", "HEAD", root)
        self.assertEqual([f.split(":")[1] for f in found], ["1", "2"], found)

    def test_nothing_named_says_so(self) -> None:
        self.assertIn("Nothing", rh.owed_report(7, rh.owed(7, [], [], [])))


class RefusedTests(unittest.TestCase):
    def test_a_comment_on_the_issue_the_pr_closes_holds_nothing(self) -> None:
        # #1499: `select_blitter` linked its own issue, which the merge closed.
        found = check(
            f"- `select_blitter` stays: {URL}/1401#issuecomment-12 (phase 5).",
            closes={1401},
        )
        self.assertEqual(len(found), 1)
        self.assertIn("which this PR closes", found[0])

    def test_a_gap_named_for_an_issue_under_known_limits_needs_its_comment(
        self,
    ) -> None:
        # #1532: "For #1041" in the PR body, nothing on #1041.
        found = check(
            "None beyond PR B.",
            "For #1041: broadcast addresses on Windows.",
            part={1520},
        )
        self.assertEqual([f.split(":")[0] for f in found], ["Known limits"])

    def test_a_stay_with_no_holder_is_refused(self) -> None:
        # #1484: the cursors stay, named on no issue.
        self.assertEqual(len(check("- The private cursors stay.", part={1397})), 1)

    def test_none_that_hands_a_gap_to_another_issue_is_refused(self) -> None:
        self.assertEqual(len(check("None in the code. For #1043: a real driver.")), 1)

    def test_a_phase_a_closed_issue_or_a_missing_comment_holds_nothing(self) -> None:
        for residue in (
            "- The exception slots stay until phase 6.",
            f"- Left on {URL}/656#issuecomment-13.",
            f"- Left on {URL}/736#issuecomment-99.",
            "- The exports are in `migration/cleanup-records/x.json`.",
        ):
            with self.subTest(residue=residue):
                self.assertEqual(len(check(residue)), 1)

    def test_a_tracker_or_a_pr_does_not_hold_work(self) -> None:
        # #1563 parked phase-6 slots on phase 5's tracker #1505.
        for link, why in (
            (f"{URL}/1505#issuecomment-15", "a tracker"),
            (
                "https://github.com/example/fork/pull/1563#issuecomment-16",
                "on PR #1563",
            ),
        ):
            with self.subTest(link=link):
                found = check(f"- The exception slots stay: {link}")
                self.assertEqual(len(found), 1)
                self.assertIn(why, found[0])

    def test_a_later_pr_of_a_closed_own_issue_is_refused(self) -> None:
        self.assertEqual(len(check("- The HTTP queue: PR 2.", part={1500})), 1)

    def test_one_line_names_each_unheld_item(self) -> None:
        found = check(f"- A: #1043.\n- B: {URL}/1043#issuecomment-14\n- C stays.")
        self.assertEqual(len(found), 2)
        self.assertIn(rh.RULE, rh.message(7, found))


if __name__ == "__main__":
    unittest.main()
