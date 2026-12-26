#!/usr/bin/env python3
"""Work a PR leaves is held by a comment on the open issue that does it (#1441).

The bodies are shortened from merged PRs: the losses Steering 48 found (#1499,
#1532, #1484) and forms that hold or hand nothing on.
"""

from __future__ import annotations

import unittest
from collections.abc import Collection

import residue_holders as rh

URL = "https://github.com/example/fork/issues"
# Issue or PR number -> (pull, open); comment id -> the number it is on.
REFS = {
    1041: rh.Ref(False, True),
    1043: rh.Ref(False, True),
    1397: rh.Ref(False, True),
    1401: rh.Ref(False, True),
    1495: rh.Ref(True, False),
    1520: rh.Ref(False, True),
    656: rh.Ref(False, False),
    1505: rh.Ref(False, True, tracker=True),
    1563: rh.Ref(True, True),
    1500: rh.Ref(False, False),
    736: rh.Ref(False, True),
}
COMMENTS = {11: 736, 12: 1401, 13: 656, 14: 1043, 15: 1505, 16: 1563}


def check(
    residue: str,
    limits: str = "None.",
    closes: Collection[int] = (),
    part: Collection[int] = (),
) -> list[str]:
    body = f"Agent: /x\n\n## Residue\n\n{residue}\n\n## Checks\n\nok\n\n## Known limits\n\n{limits}\n"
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
