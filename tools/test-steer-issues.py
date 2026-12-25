#!/usr/bin/env python3
"""Check which roadmap lines docs/skills/steer/issues.py reads as exclusions."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "docs/skills/steer/issues.py"
SPEC = importlib.util.spec_from_file_location("steer_issues", SCRIPT)
assert SPEC and SPEC.loader
ISSUES = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = ISSUES  # dataclasses read the module
SPEC.loader.exec_module(ISSUES)


class ExclusionTests(unittest.TestCase):
    LINES = [
        "## Trackers and exclusions",
        "- #1 is active.",
        "- #2 is paused until the queue is empty.",
        "Exclusions (return condition not yet met):",
        "- #3 is deferred until the end.",
        "- #4 (vendoring) is reconsidered after the end.",
        "",
        "Next paragraph names #5.",
        "- #6 follows.",
    ]

    def test_every_item_under_exclusions_is_one_however_it_is_worded(self) -> None:
        self.assertEqual(
            ISSUES.exclusion_lines(self.LINES),
            [self.LINES[2], self.LINES[4], self.LINES[5]],
        )

    def test_an_issue_only_exclusions_name_is_excluded(self) -> None:
        for number, status in (
            (1, "placed: roadmap"),
            (2, "EXCLUDED: check its return condition"),
            (4, "EXCLUDED: check its return condition"),
            (6, "placed: roadmap"),
            (9, "UNPLACED"),
        ):
            issue = ISSUES.Issue(number, "t", [], 0, "")
            with self.subTest(number=number):
                self.assertEqual(ISSUES.classify(issue, self.LINES, [issue]), status)


if __name__ == "__main__":
    unittest.main()
