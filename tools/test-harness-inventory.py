#!/usr/bin/env python3
"""Exercise the harness inventory guards on the tree and constructed changes."""

import copy
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import harness_inventory as hi

ROOT = Path(__file__).resolve().parents[1]
RECORDED = hi.load((ROOT / hi.INVENTORY).read_text())
TREE, UNREAD = hi.tree_inventory()


class InventoryTests(unittest.TestCase):
    def setUp(self) -> None:
        self.tree, self.recorded = copy.deepcopy(TREE), copy.deepcopy(RECORDED)
        self.tree["comparisons"] = copy.deepcopy(RECORDED["comparisons"])

    def errors(self, base: hi.Inventory | None = None) -> list[str]:
        return hi.errors(self.tree, self.recorded, base or RECORDED)

    def test_unchanged_tree_matches_its_inventory(self) -> None:
        self.assertEqual(self.errors(), [])
        self.assertEqual(UNREAD, [])
        command = [sys.executable, str(ROOT / "tools/harness_inventory.py")]
        subprocess.run([*command, "--base-ref", "HEAD"], check=True, cwd=ROOT)

    def test_removed_comparison_driver_can_be_recorded(self) -> None:
        del self.tree["comparisons"]["core-boundary-comparison.py"]
        self.assertIn("comparison drivers differ", " ".join(self.errors()))
        del self.recorded["comparisons"]["core-boundary-comparison.py"]
        self.assertEqual(self.errors(), [])

    def test_zero_missing_or_fewer_cases_fail(self) -> None:
        recorded = {"a.py": ["A passed: 27 O0 records, 3 cases"]}
        for printed, message in (
            ([], "no case inventory"),
            (["A passed: 0 O0 records, 3 cases"], "zero count"),
            (["A passed: 26 O0 records, 3 cases"], "fewer cases"),
            (["A other: 27 O0 records, 3 cases"], "fewer cases"),
        ):
            errors = hi.case_errors(recorded, {"a.py": printed})
            self.assertRegex(" ".join(errors), message)
        more = {"a.py": ["A passed: 28 O0 records, 3 cases"]}
        self.assertEqual(hi.case_errors(recorded, more), [])
        self.recorded["comparisons"]["core-boundary-comparison.py"] = [
            "M passed: 0 lines"
        ]
        self.tree["comparisons"] = self.recorded["comparisons"]
        self.assertRegex(" ".join(self.errors()), "zero count")

    def test_a_new_scenario_needs_a_time_and_a_place_in_the_budget(self) -> None:
        self.assertEqual(hi.budget_errors(["a", "b"], {"a": 6, "b": 4}, 10), [])
        for names, seconds, message in (
            (["a", "b"], {"a": 1}, "no time for scenario b"),
            (["a"], {"a": 1, "b": 1}, "time for no scenario: b"),
            (["a", "b"], {"a": 6, "b": 5}, "11 s of a budget of 10 s"),
        ):
            (error,) = hi.budget_errors(names, seconds, 10)
            self.assertIn(message, error)

    def test_invalid_timings_and_budget_ratchet_fail(self) -> None:
        for bad in (
            0,
            -1.5,
            True,
            False,
            "5",
            None,
            float("nan"),
            float("inf"),
            float("-inf"),
        ):
            with self.subTest(bad_second=bad):
                (error,) = hi.budget_errors(["a"], {"a": bad}, 10)
                self.assertIn("invalid time for scenario a", error)
            with self.subTest(bad_budget=bad):
                (error,) = hi.budget_errors(["a"], {"a": 1}, bad)
                self.assertIn("invalid budget", error)
        self.assertEqual(hi.budget_errors(["a"], {"a": 5}, 10, base_budget=10), [])
        self.assertEqual(hi.budget_errors(["a"], {"a": 5}, 8, base_budget=10), [])
        (error,) = hi.budget_errors(["a"], {"a": 5}, 12, base_budget=10)
        self.assertIn("budget raised", error)
        self.assertIn("without a matching budget_raise", error)
        valid_raise = {"from": 10, "to": 12, "reason": "Phase 5 gui scenarios (#999)"}
        for bad_raise in (
            {"from": 9, "to": 12, "reason": "wrong base"},
            {"from": 10, "to": 13, "reason": "wrong target"},
            {"from": 10, "to": 12, "reason": "   "},
            "not a dict",
        ):
            with self.subTest(bad_raise=bad_raise):
                (error,) = hi.budget_errors(
                    ["a"],
                    {"a": 5},
                    12,
                    base_budget=10,
                    raise_info=hi.BudgetRaise(bad_raise),
                )
                self.assertIn("without a matching budget_raise", error)
        # Valid budget_raise requires root authorization when checked.
        (error,) = hi.budget_errors(
            ["a"],
            {"a": 5},
            12,
            base_budget=10,
            raise_info=hi.BudgetRaise(valid_raise, authorized=False),
        )
        self.assertIn("lacks root authorization", error)
        self.assertEqual(
            hi.budget_errors(
                ["a"],
                {"a": 5},
                12,
                base_budget=10,
                raise_info=hi.BudgetRaise(valid_raise, authorized=True),
            ),
            [],
        )

    def test_budget_raise_authorization_requires_trusted_root_and_matching_reason(
        self,
    ) -> None:
        # Trusted /root PR or trusted /root budget-approval comment matching
        # {from, to, reason} authorizes; untrusted associations, subagents,
        # quoted attributions, and mismatched reasons do not.
        reason = "Phase 5 gui scenarios (#999)"
        root_pr = hi.AuthoredText(
            "Agent: /root | Model: m | Reasoning effort: high\n", "MEMBER"
        )
        impl_pr = hi.AuthoredText(
            "Agent: /impl | Model: m | Reasoning effort: high\n", "MEMBER"
        )
        untrusted_root_pr = hi.AuthoredText(root_pr.body, "NONE")
        self.assertTrue(hi.root_authorized_budget_raise(root_pr, [], 10, 12, reason))
        self.assertFalse(
            hi.root_authorized_budget_raise(untrusted_root_pr, [], 10, 12, reason)
        )
        approval_body = (
            "Agent: /root | Model: m | Reasoning effort: high\n\n"
            f'```budget-approval\n{{"from": 10, "to": 12, "reason": "{reason}"}}\n```\n'
        )
        trusted_approval = hi.AuthoredText(approval_body, "MEMBER")
        self.assertTrue(
            hi.root_authorized_budget_raise(impl_pr, [trusted_approval], 10, 12, reason)
        )
        # Changing the proposed purpose invalidates an approval for the old purpose.
        self.assertFalse(
            hi.root_authorized_budget_raise(
                impl_pr, [trusted_approval], 10, 12, "Different unrelated reason"
            )
        )
        # Missing reason in approval block is rejected.
        no_reason = hi.AuthoredText(
            "Agent: /root | Model: m | Reasoning effort: high\n\n"
            '```budget-approval\n{"from": 10, "to": 12}\n```\n',
            "OWNER",
        )
        self.assertFalse(
            hi.root_authorized_budget_raise(impl_pr, [no_reason], 10, 12, reason)
        )
        # Untrusted commenter claiming Agent: /root is rejected.
        for bad_assoc in ("NONE", "CONTRIBUTOR", "FIRST_TIME_CONTRIBUTOR", ""):
            untrusted = hi.AuthoredText(approval_body, bad_assoc)
            self.assertFalse(
                hi.root_authorized_budget_raise(impl_pr, [untrusted], 10, 12, reason)
            )
        self.assertFalse(
            hi.root_authorized_budget_raise(impl_pr, [trusted_approval], 10, 14, reason)
        )
        subagent = hi.AuthoredText(
            approval_body.replace("Agent: /root ", "Agent: /root/review-1-behaviour "),
            "MEMBER",
        )
        self.assertFalse(
            hi.root_authorized_budget_raise(impl_pr, [subagent], 10, 12, reason)
        )
        quoted = hi.AuthoredText(
            "Agent: /impl | Model: m | Reasoning effort: high\n\n"
            "> Agent: /root | Model: m | Reasoning effort: high\n"
            f'```budget-approval\n{{"from": 10, "to": 12, "reason": "{reason}"}}\n```\n',
            "MEMBER",
        )
        self.assertFalse(
            hi.root_authorized_budget_raise(impl_pr, [quoted], 10, 12, reason)
        )

        # CI rejects missing/unreadable PR context; local preflight allows pending before PR creation.
        with (
            mock.patch.object(hi, "git", return_value="a" * 40),
            mock.patch.object(
                hi, "pull_budget_discussion", return_value=(None, [], "a" * 40)
            ),
            mock.patch.dict(os.environ, {"GITHUB_ACTIONS": "true"}, clear=False),
        ):
            authorized, _ = hi.verify_budget_raise_authorization(10, 12, reason)
            self.assertIs(authorized, False)
        with (
            mock.patch.object(hi, "git", return_value="a" * 40),
            mock.patch.object(
                hi, "pull_budget_discussion", return_value=(None, [], "a" * 40)
            ),
            mock.patch.dict(os.environ, {}, clear=True),
        ):
            authorized, note = hi.verify_budget_raise_authorization(10, 12, reason)
            self.assertIsNone(authorized)
            self.assertIn("pending root authorization", note)
        with (
            mock.patch.object(hi, "git", return_value="a" * 40),
            mock.patch.object(
                hi, "pull_budget_discussion", return_value=(root_pr, [], "a" * 40)
            ),
            mock.patch.dict(os.environ, {"GITHUB_ACTIONS": "true"}, clear=False),
        ):
            authorized, _ = hi.verify_budget_raise_authorization(10, 12, reason)
            self.assertIs(authorized, True)

        # pull_budget_discussion preserves author_association from PR and comment API payloads.
        def fake_gh(*args: str, **_kwargs: object) -> str:
            endpoint = args[-1]
            if endpoint.endswith("/pulls/42"):
                return json.dumps(
                    {
                        "head": {"sha": "a" * 40},
                        "body": impl_pr.body,
                        "author_association": "CONTRIBUTOR",
                    }
                )
            if endpoint.endswith("/issues/42/comments"):
                return json.dumps(
                    [[{"body": approval_body, "author_association": "NONE"}]]
                )
            if endpoint.endswith("/pulls/42/reviews"):
                return json.dumps([[]])
            raise AssertionError(f"unexpected gh call: {args}")

        with (
            mock.patch.object(
                hi, "_resolve_pull_target", return_value=("o/r", 42, "a" * 40)
            ),
            mock.patch.object(hi.vcs, "gh", side_effect=fake_gh),
        ):
            pr_body, comments, _ = hi.pull_budget_discussion("a" * 40)
            self.assertEqual(pr_body, hi.AuthoredText(impl_pr.body, "CONTRIBUTOR"))
            assert pr_body is not None
            self.assertEqual(comments, [hi.AuthoredText(approval_body, "NONE")])
            self.assertFalse(
                hi.root_authorized_budget_raise(pr_body, comments, 10, 12, reason)
            )

    def test_masks_cannot_grow_or_widen_but_can_shrink(self) -> None:
        widened = [mask.replace("revision.text", "*") for mask in RECORDED["masks"]]
        for masks in ([*RECORDED["masks"], "MAPS:*"], widened):
            self.tree["masks"] = self.recorded["masks"] = sorted(masks)
            self.assertRegex(" ".join(self.errors()), "mask added or widened")
        self.tree["masks"] = self.recorded["masks"] = RECORDED["masks"][1:]
        self.assertEqual(self.errors(), [])
        self.recorded["masks"] = RECORDED["masks"]
        self.assertIn("only in the inventory", " ".join(self.errors()))

    def test_record_rejects_empty_or_zero_runs_before_writing(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            tools = root / "tools"
            tools.mkdir()
            for name in (
                "run-comparisons.py",
                "harness_inventory.py",
                "stacked_base.py",
                "vcs.py",
                "validation_execution.py",
            ):
                shutil.copyfile(ROOT / "tools" / name, tools / name)
            inventory = root / hi.INVENTORY
            inventory.parent.mkdir()
            driver = "fixture-comparison.py"
            recorded = copy.deepcopy(RECORDED)
            recorded["comparisons"] = {driver: ["Fixture passed: 3 cases"]}
            original = json.dumps(recorded)
            for line, code in (
                ("", 1),
                ("Fixture passed: 0 cases", 1),
                ("Fixture passed: 2 cases", 1),
                ("Fixture passed: 4 cases", 0),
            ):
                with self.subTest(line=line):
                    inventory.write_text(original)
                    (tools / driver).write_text(
                        "print('test result: ok. 1 passed; 0 failed; 0 ignored; "
                        "0 measured; 108 filtered out; finished in 0.00s')\n"
                        f"print({line!r})\n"
                    )
                    run = subprocess.run(
                        [sys.executable, str(tools / "run-comparisons.py"), "--record"],
                        cwd=root,
                        capture_output=True,
                        text=True,
                    )
                    self.assertEqual(run.returncode, code, run.stdout + run.stderr)
                    if code:
                        self.assertEqual(inventory.read_text(), original)
                    else:
                        self.assertEqual(
                            hi.load(inventory.read_text())["comparisons"],
                            {driver: [line]},
                        )

    def test_scenario_key_no_tool_reads_fails(self) -> None:
        scenario = {"name": "a", "check_signs": True, "chekc_signs": True}
        with tempfile.TemporaryDirectory() as directory:
            source = Path(directory) / "signs.py"
            source.write_text(
                'SCENARIOS = [{"name": "a", "chekc_signs": True}]\n'
                'def check(s):\n    return s["name"], s.get("check_signs")\n'
            )
            self.assertEqual(hi.unread_keys([scenario], [source]), ["chekc_signs"])


if __name__ == "__main__":
    unittest.main()
