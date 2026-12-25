#!/usr/bin/env python3
"""Seed independent cleanup gate failures, including relocations and constant data."""

import argparse
import contextlib
import importlib
import importlib.util
import io
import json
import os
import subprocess
import sys
import tempfile
import unittest
from collections import Counter
from collections.abc import Generator, Mapping, Sequence
from functools import partial
from pathlib import Path
from types import ModuleType
from typing import TypedDict
from unittest.mock import patch

import cleanup_contract
from baseline_ratchet import debt_errors
from cleanup_contract import associated_pull, reviewed
from rust_syntax import boundary_ids
from source_fixture import initialize
from vcs import git


class DispatchInputs(TypedDict):
    """The inputs ci-request.yml's workflow_dispatch carries."""

    pr: str
    head: str
    profile: str


class DispatchEvent(TypedDict):
    inputs: DispatchInputs


class PullHead(TypedDict):
    sha: str


class Pull(TypedDict):
    """The fields of a pull request that `pull_discussion` reads."""

    number: int
    head: PullHead


class Suppression(TypedDict):
    """A suppression proposal of the cleanup records."""

    kind: str
    tool: str
    site: str
    operation: str
    before: int
    after: int
    source_contract: str
    reason: str
    retiring_owner: str
    retirement_condition: str


class LintException(TypedDict):
    """A lint exception proposal of the cleanup records."""

    kind: str
    tool: str
    site: str
    before: list[int]
    after: list[int]
    operation: str
    source_contract: str
    reason: str
    retiring_owner: str
    retirement_condition: str


class Span(TypedDict):
    """A compiler diagnostic's span, as Cargo's JSON gives it."""

    is_primary: bool
    file_name: str
    byte_start: int
    byte_end: int


class Code(TypedDict):
    code: str


class Diagnostic(TypedDict):
    code: Code
    message: str
    spans: list[Span]


class CompilerMessage(TypedDict):
    """One line of Cargo's JSON output."""

    reason: str
    message: Diagnostic


class GrowthDelta(TypedDict):
    counter: str
    old: int
    new: int
    added: dict[str, int]


class GrowthProposal(GrowthDelta):
    kind: str
    reason: str
    existing_alternatives: str
    retiring_owner: str
    retirement_condition: str


def load(name: str) -> ModuleType:
    spec = importlib.util.spec_from_file_location(
        name, Path(__file__).with_name(name + ".py")
    )
    assert spec and spec.loader
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


REPO = Path(__file__).resolve().parents[1]

# Quick runs this file in the merge group too; each case states its own event.
os.environ.pop("GITHUB_EVENT_NAME", None)

LINT = load("lint-ratchet")
POLICY = load("lint-policy")
GROWTH = load("growth-ratchet")


class DebtTests(unittest.TestCase):
    def test_only_growth_fails(self) -> None:
        baseline = {"one item/site": [101, 102]}
        self.assertFalse(debt_errors(baseline, baseline, baseline))
        for grown in (
            {"other site": [101]},
            {"one item/site": [101, 103]},
            {"one item/site": [101, 102, 102]},
        ):
            self.assertTrue(debt_errors(grown, baseline, baseline))
        # Improvements and retired rows pass whether or not they are recorded.
        for improved in ({}, {"one item/site": [101]}, {"one item/site": [100, 101]}):
            self.assertFalse(debt_errors(improved, baseline, baseline))
            self.assertFalse(debt_errors(improved, improved, baseline))
        # The recorded file may not grow past what base allows.
        self.assertTrue(debt_errors({"new": [1]}, {"new": [1]}, {}))
        self.assertTrue(
            debt_errors(
                {"one item/site": [100]},
                {"one item/site": [101]},
                {"one item/site": [100]},
            )
        )

    def test_intentional_debt_needs_exact_reviewed_operation(self) -> None:
        proposal = {
            "kind": "lint",
            "tool": "clippy",
            "site": "operation",
            "before": [],
            "after": [1],
            "operation": "native parameter list",
            "source_contract": "original helper takes eight arguments",
            "reason": "preserve behavior",
            "retiring_owner": "owner",
            "retirement_condition": "native boundary retires",
        }
        accepted, later = "a" * 40, "b" * 40
        body = (
            "Agent: /review | Model: gpt-6.1-sol | Reasoning effort: high\n```cleanup-acceptance\n"
            + json.dumps({"head": accepted, "accept": [proposal]})
            + "\n```"
        )
        # The acceptance binds to the record, so it holds at a later head too.
        for head, comments, event, expected, shown in (
            (accepted, [body], "merge_group", {"operation": [1]}, "accepted_at"),
            (later, [body], "merge_group", {"operation": [1]}, "accepted_at"),
            (later, [], "pull_request", {"operation": [1]}, "pending review: lint"),
            (later, [], "workflow_dispatch", {"operation": [1]}, "pending review"),
            (later, [], "merge_group", {}, "lacks its reviewer's acceptance"),
        ):
            output = io.StringIO()
            with (
                self.subTest(head=head, event=event),
                patch.object(LINT, "EVENT", event),
                patch.object(
                    LINT,
                    "context",
                    return_value=("/implementation", [proposal], comments, head),
                ),
                contextlib.redirect_stdout(output),
            ):
                self.assertEqual(
                    LINT.reviewed_debt("clippy", {"operation": [1]}, {}),
                    expected,
                )
                self.assertIn(shown, output.getvalue())
        # A changed `after` is a different record; its old acceptance is void.
        with (
            patch.object(
                LINT,
                "context",
                return_value=(
                    "/implementation",
                    [dict(proposal, after=[2])],
                    [body],
                    later,
                ),
            ),
            patch.object(LINT, "EVENT", "merge_group"),
            contextlib.redirect_stdout(io.StringIO()),
        ):
            self.assertEqual(
                LINT.reviewed_debt("clippy", {"operation": [2]}, {}),
                {},
            )

    def test_rust_identity_survives_lines_and_qualifies_impl(self) -> None:
        text = "impl A { unsafe fn run() { use_it(); } }\nimpl B { fn run() {} }"
        key = LINT.rust_site("x.rs", text, text.index("fn run"), "missing_safety_doc")
        moved = "// extra line\n\n" + text.replace("use_it();", "use_it(); more();")
        key2 = LINT.rust_site(
            "x.rs", moved, moved.index("fn run"), "missing_safety_doc"
        )
        self.assertEqual(key, key2)
        a = LINT.rust_site("x.rs", text, text.index("fn run"), "too_many_arguments")
        b = LINT.rust_site("x.rs", text, text.rindex("fn run"), "too_many_arguments")
        self.assertNotEqual(a, b)

    def test_a_longer_word_or_raw_identifier_starts_no_rust_item(self) -> None:
        text = (
            "fn switch(mode: u8) {\n"
            "    let r#mod = 1;\n"
            "    for x in y.iter().enumerate() { a(); }\n"
            "    match mode { 0 => { b(); } _ => structure { fnord: c() } }\n"
            "}\n"
            "impl<T> A<T> { fn run() { d(); } }\n"
            "macro_rules! names { () => { e(); } }\n"
            "mod inner { enum E { F } }\n"
        )
        _, found = LINT.rust_items("words.rs", text)
        self.assertEqual(
            [name for _, _, name in found],
            [
                "fn switch",
                "impl < T > A < T >",
                "impl < T > A < T >::fn run",
                "macro_rules! names",
                "mod inner",
                "mod inner::enum E",
            ],
        )

    def test_a_base_row_keyed_by_a_longer_word_joins_the_item_around_it(self) -> None:
        def key(item: str) -> str:
            return f"rust/a.rs | {item} | undocumented_unsafe_blocks | {LINT.ITEM}"

        text = "fn run(mode: u8) { match mode { _ => {} } let r#mod = 1; }\nmod m {}\n"
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            initialize(root, {"rust/a.rs": text})
            LINT.item_names.cache_clear()
            with (
                patch.object(LINT, "ROOT", root),
                patch.object(LINT, "git", partial(git, cwd=root)),
            ):
                rows = LINT.rekeyed(
                    {
                        key("fn run"): [1],
                        key("fn run::mod e"): [1, 1],
                        key("fn run::mod ="): [1],
                        # Rows of items the base lacks stay stale rows.
                        key("fn run::mod gone"): [1],
                        key("fn run::enum erate"): [1],
                        key("mod m"): [1],
                    },
                    "HEAD",
                )
            LINT.item_names.cache_clear()
        self.assertEqual(
            rows,
            {
                key("fn run"): [1] * 4,
                key("fn run::mod gone"): [1],
                key("fn run::enum erate"): [1],
                key("mod m"): [1],
            },
        )

    def test_clippy_deduplicates_targets_but_preserves_two_sites(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            path = "rust/test.rs"
            (root / "rust").mkdir()
            text = (
                "fn run() { let é = 1; if é > 0 { use_it(); } if é > 0 { use_it(); } }"
            )
            (root / path).write_text(text)
            records = []
            for start in (text.index("{ use_it();"), text.rindex("{ use_it();")):
                span = {
                    "is_primary": True,
                    "file_name": path,
                    "byte_start": len(text[:start].encode()),
                    "byte_end": len(text[: start + 11].encode()),
                }
                records.append(
                    json.dumps(
                        {
                            "reason": "compiler-message",
                            "message": {
                                "code": {"code": "clippy::too_many_arguments"},
                                "message": "this function has too many arguments (8/7)",
                                "spans": [span],
                            },
                        }
                    )
                )
            rows = LINT.clippy_rows("\n".join(records * 2), root)
            self.assertEqual(list(rows.values()), [[8, 8]])
            self.assertTrue(debt_errors(rows, rows, LINT.clippy_rows(records[0], root)))

    def test_only_retained_clippy_families_are_collected_and_ratcheted(self) -> None:
        retained = {
            "too_many_arguments": 8,
            "missing_safety_doc": 1,
            "disallowed_macros": 1,
            "unwrap_used": 1,
            "missing_debug_implementations": 1,
            "allow_attributes_without_reason": 1,
            "undocumented_unsafe_blocks": 1,
            "allow_attributes": 1,
        }
        removed = (
            "too_many_lines",
            "cognitive_complexity",
            "excessive_nesting",
            "cast_possible_truncation",
            "cast_sign_loss",
            "cast_possible_wrap",
            "multiple_unsafe_ops_per_block",
            "semicolon_outside_block",
        )
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "rust").mkdir()
            (root / "rust/test.rs").write_text("pub unsafe fn run() {}")
            diagnostic = {
                "reason": "compiler-message",
                "message": {
                    "code": {"code": ""},
                    "message": "",
                    "spans": [
                        {
                            "is_primary": True,
                            "file_name": "rust/test.rs",
                            "byte_start": 0,
                            "byte_end": 22,
                        }
                    ],
                },
            }
            import migration

            for lint, magnitude in {**retained, **dict.fromkeys(removed, 1)}.items():
                with self.subTest(lint=lint):
                    diagnostic["message"]["code"]["code"] = (
                        lint
                        if lint in migration.RUSTC_DEBT_LINTS
                        else "clippy::" + lint
                    )
                    diagnostic["message"]["message"] = f"measured ({magnitude}/0)"
                    rows = LINT.clippy_rows(json.dumps(diagnostic), root)
                    if lint in removed:
                        self.assertEqual(rows, {})
                        continue
                    self.assertEqual(list(rows.values()), [[magnitude]])
                    self.assertFalse(debt_errors(rows, rows, rows))
                    self.assertFalse(debt_errors({}, rows, rows))
                    key = next(iter(rows))
                    self.assertTrue(debt_errors({key: [magnitude + 1]}, rows, rows))

    def test_only_an_assert_evaluated_at_compile_time_is_left_out(self) -> None:
        cases = {
            "const item": ("const _: () = assert!(A <= B);\n", False),
            "inline const block": (
                "pub fn f() { const { assert!(A <= B) }; }\n",
                False,
            ),
            "const item in a function": (
                "pub fn f() { const _: () = assert!(A <= B); }\n",
                False,
            ),
            "const fn": ("pub const fn f(ok: bool) { assert!(ok); }\n", True),
            "closure as a const's value": (
                "pub const CHECK: fn(bool) = |ok| assert!(ok);\n",
                True,
            ),
            "function": ("pub fn f(ok: bool) { assert!(ok); }\n", True),
        }
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "rust").mkdir()
            for name, (text, counted) in cases.items():
                with self.subTest(name):
                    (root / "rust/x.rs").write_text(text)
                    start = len(text[: text.index("assert!")].encode())
                    diagnostic = {
                        "reason": "compiler-message",
                        "message": {
                            "code": {"code": "clippy::disallowed_macros"},
                            "message": "use of a disallowed macro `std::assert`",
                            "spans": [
                                {
                                    "is_primary": True,
                                    "file_name": "rust/x.rs",
                                    "byte_start": start,
                                    "byte_end": start + 7,
                                }
                            ],
                        },
                    }
                    rows = LINT.clippy_rows(json.dumps(diagnostic), root)
                    self.assertEqual(bool(rows), counted, rows)

    def test_ruff_item_identity_and_growth(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            file = root / "tool.py"
            file.write_text("class C:\n    def work(self):\n        pass\n")
            diagnostic = {
                "filename": str(file),
                "location": {"row": 2},
                "message": "Too many branches (15 > 12)",
                "code": "PLR0912",
            }
            before = LINT.ruff_rows(json.dumps([diagnostic]), root)
            file.write_text("\n\n" + file.read_text())
            diagnostic["location"]["row"] = 4
            self.assertEqual(before, LINT.ruff_rows(json.dumps([diagnostic]), root))
            diagnostic["message"] = "Too many branches (16 > 12)"
            self.assertTrue(
                debt_errors(
                    LINT.ruff_rows(json.dumps([diagnostic]), root), before, before
                )
            )

    def test_ruff_rows_uses_cached_python_scopes(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            file = root / "tool.py"
            file.write_text(
                "x = 1\n"
                "class C:\n"
                "    def work(self):\n"
                "        def helper():\n"
                "            return 1\n"
                "        return helper()\n"
                "    y = 2\n"
            )
            diagnostics = [
                {
                    "filename": str(file),
                    "location": {"row": row},
                    "message": "Too many branches (15 > 12)",
                    "code": "PLR0912",
                }
                for row in (1, 3, 5, 7)
            ]
            with patch.object(
                LINT, "python_scopes", wraps=LINT.python_scopes
            ) as scopes:
                rows = LINT.ruff_rows(json.dumps(diagnostics), root)
            self.assertEqual(scopes.call_count, 1)
            self.assertEqual(
                rows,
                {
                    "tool.py |  | PLR0912": [15],
                    "tool.py | C | PLR0912": [15],
                    "tool.py | C.work | PLR0912": [15],
                    "tool.py | C.work.helper | PLR0912": [15],
                },
            )

    def test_dump_debt_formats_one_line_per_site_and_round_trips(self) -> None:
        data = {
            "version": "rustc 1.99.0",
            "sites": {
                "b.rs | fn b | lint | id": [1, 1, 2],
                "a.rs | fn a | lint | id": [1],
            },
            "schema": 1,
            "inventory_head": "abc",
        }
        rendered = LINT.dump_debt(data)
        self.assertEqual(json.loads(rendered), data)
        self.assertTrue(rendered.endswith("\n"))
        self.assertEqual(
            rendered.splitlines(),
            [
                "{",
                '  "inventory_head": "abc",',
                '  "schema": 1,',
                '  "sites": {',
                '    "a.rs | fn a | lint | id": [1],',
                '    "b.rs | fn b | lint | id": [1, 1, 2]',
                "  },",
                '  "version": "rustc 1.99.0"',
                "}",
            ],
        )
        empty = LINT.dump_debt({**data, "sites": {}})
        self.assertEqual(json.loads(empty), {**data, "sites": {}})
        self.assertIn('  "sites": {},', empty.splitlines())


class PolicyTests(unittest.TestCase):
    def test_original_name_suppression_requires_exact_item_review(self) -> None:
        import migration

        source = (
            "pub struct Native;\n#[allow(non_upper_case_globals)]\n"
            "impl Native { pub const OriginalName: u8 = 1; }\n"
        )
        site = next(iter(POLICY.rust_suppressions("rust/x.rs", source)))
        proposal = {
            "kind": "suppression",
            "tool": "rust",
            "site": site,
            "before": 0,
            "after": 1,
            "operation": "Native::OriginalName",
            "source_contract": "original header enumerator spelling",
            "reason": "Keep the original's public vocabulary",
            "retiring_owner": "header consumer",
            "retirement_condition": "When the corresponding API is removed",
        }
        head = "a" * 40

        def acceptance(
            agent: str = "/review",
            sha: str = head,
            payload: dict[str, str | int | float] | None = None,
        ) -> str:
            return (
                f"Agent: {agent} | Model: test | Reasoning effort: high\n"
                "```cleanup-acceptance\n"
                + json.dumps(
                    {"head": sha, "accept": [proposal if payload is None else payload]}
                )
                + "\n```"
            )

        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            initialize(root, {"rust/x.rs": "pub struct Native;\n"})
            (root / "rust/x.rs").write_text(source)
            subprocess.run(
                [
                    "rustc",
                    "--crate-type",
                    "lib",
                    "-D",
                    "warnings",
                    "--out-dir",
                    str(root),
                    str(root / "rust/x.rs"),
                ],
                check=True,
                capture_output=True,
                env=migration.environment(),
            )
            merged = ["--event", "merge_group"]
            for comments, proposals, flags, expected in (
                ([], [proposal], merged, 1),
                # A proposal awaiting its acceptance is pending review: it
                # passes with no event, a PR's events and a requested run.
                ([], [proposal], [], 0),
                ([], [proposal], ["--event", "workflow_dispatch"], 0),
                ([], [], [], 1),
                ([acceptance()], [proposal], merged, 0),
                ([acceptance("/impl")], [proposal], merged, 1),
                # An acceptance names the head it read and holds at later heads.
                ([acceptance(sha="b" * 40)], [proposal], merged, 0),
                (
                    [acceptance(payload=dict(proposal, after=2))],
                    [dict(proposal, after=2)],
                    merged,
                    1,
                ),
            ):
                with (
                    self.subTest(comments=len(comments), flags=flags),
                    patch.object(POLICY, "ROOT", root),
                    patch.object(POLICY, "git", partial(git, cwd=root)),
                    patch.object(cleanup_contract, "ROOT", root),
                    patch.object(cleanup_contract, "git", partial(git, cwd=root)),
                    patch.object(
                        POLICY,
                        "context",
                        return_value=("/impl", proposals, comments, head),
                    ),
                    patch("sys.argv", ["lint-policy.py", "--base-ref", "HEAD", *flags]),
                    contextlib.redirect_stdout(io.StringIO()),
                ):
                    self.assertEqual(POLICY.main(), expected)
            # Quick's steps pass no --event: the runner's event decides.
            for event, expected in (("merge_group", 1), ("pull_request", 0)):
                with (
                    patch.dict("os.environ", {"GITHUB_EVENT_NAME": event}),
                    patch.object(POLICY, "ROOT", root),
                    patch.object(POLICY, "git", partial(git, cwd=root)),
                    patch.object(cleanup_contract, "ROOT", root),
                    patch.object(cleanup_contract, "git", partial(git, cwd=root)),
                    patch.object(
                        POLICY, "context", return_value=("/impl", [proposal], [], head)
                    ),
                    patch("sys.argv", ["lint-policy.py", "--base-ref", "HEAD"]),
                    contextlib.redirect_stdout(io.StringIO()),
                ):
                    self.assertEqual(POLICY.main(), expected)
        # An incomplete or mistyped proposal is a malformed record.
        for key, value in (
            ("before", False),
            ("before", 0.0),
            ("after", True),
            ("after", 1.0),
            *((key, " ") for key in cleanup_contract.CONTRACT),
        ):
            with self.assertRaisesRegex(
                cleanup_contract.ContractError, f"^r: field {key} must be "
            ):
                cleanup_contract.proposal(dict(proposal, **{key: value}), "r")
        for forbidden in (
            "rust/x.rs | module | allow non_upper_case_globals",
            "rust/x.rs | mod nested | allow non_upper_case_globals",
            "rust/x.rs | fn work | allow warnings",
            "rust/x.rs | fn work | allow clippy::all",
            "rust/x.rs | fn work | allow clippy::pedantic",
            "rust/x.rs | fn work | allow clippy :: all",
            "rust/x.rs | fn work | allow clippy::r#all",
            "rust/x.rs | fn work | allow unused",
            "rust/x.rs | fn work | allow rust_2024_compatibility",
            "tools/x.py | work | noqa:F401",
            *POLICY.rust_suppressions(
                "rust/x.rs",
                '#[allow(non_upper_case_globals)] #[doc="impl Native"] '
                "pub mod nested { pub const OriginalName: u8 = 1; }",
            ),
        ):
            exact = dict(proposal, site=forbidden)
            comment = (
                "Agent: /review | Model: test | Reasoning effort: high\n"
                "```cleanup-acceptance\n"
                + json.dumps({"head": head, "accept": [exact]})
                + "\n```"
            )
            self.assertFalse(
                POLICY.accepted_suppression(
                    forbidden, 0, 1, ("/impl", [exact], [comment], head)
                )
            )
        for attribute in ("#![allow(warnings)]", "# ! [allow(warnings)]"):
            self.assertEqual(
                list(POLICY.rust_suppressions("rust/x.rs", attribute + "\nfn x() {}")),
                ["rust/x.rs | module | allow warnings"],
            )

    def test_suppression_names_the_shared_record_it_is_on(self) -> None:
        source = (
            "shared_records! { fn layout;\n"
            "    /// A record.\n"
            '    #[expect(clippy::x, reason = "its name")]\n'
            "    #[derive(Clone)]\n"
            '    "Town" ["town"] => pub struct Town {\n'
            "        #[allow(clippy::y)]\n"
            "        pub index: u16,\n"
            "    }\n}\n"
        )
        self.assertEqual(
            list(POLICY.rust_suppressions("rust/x.rs", source)),
            [
                "rust/x.rs | struct Town | allow clippy::x",
                "rust/x.rs | module | allow clippy::y",
            ],
        )

    def test_suppression_names_the_macro_whose_body_holds_it(self) -> None:
        source = (
            "mod raw {\n    macro_rules! reader {\n        ($f:ident) => {\n"
            '            #[expect(unsafe_code, reason = "one load")]\n'
            "            pub(crate) fn $f(p: *const u8) -> u8 { unsafe { *p } }\n"
            "            #[allow(clippy::x)]\n            pub(crate) mod inner {}\n"
            "            #![allow(clippy::y)]\n        };\n    }\n}\n"
        )
        self.assertEqual(
            list(POLICY.rust_suppressions("rust/x.rs", source)),
            [
                "rust/x.rs | mod raw > macro reader | allow unsafe_code",
                "rust/x.rs | module | allow clippy::x",
                "rust/x.rs | module | allow clippy::y",
            ],
        )
        scope = "mod raw > macro reader"
        self.assertEqual(
            POLICY.fidelity_sites({"rust/x.rs": source}),
            {f"rust/x.rs | {scope} | allow unsafe_code"},
        )
        # A review of the macro's body covers that body alone.
        changed = source.replace("{ *p }", "{ *p.add(1) }")
        self.assertTrue(POLICY.same_code("rust/x.rs", source, source, scope))
        self.assertFalse(POLICY.same_code("rust/x.rs", source, changed, scope))

    def test_suppression_cannot_move_between_named_rust_targets(self) -> None:
        import migration

        source = (
            "pub struct A; pub struct B;\n"
            "impl A { #[allow(non_upper_case_globals)] pub const Original: u8 = 1; }\n"
            "impl B { #[allow(non_upper_case_globals)] pub const Original: u8 = 1; }\n"
            "pub mod a { #[allow(non_upper_case_globals)] pub const Original: u8 = 1; }\n"
            "pub mod b { #[allow(non_upper_case_globals)] pub const Original: u8 = 1; }\n"
            "#[allow(non_snake_case)] pub const fn First() {}\n"
            "#[allow(non_snake_case)] pub const fn Second() {}\n"
            '#[allow(non_upper_case_globals)] #[doc="impl Native"] '
            "pub mod nested { pub const OriginalName: u8 = 1; }\n"
        )
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "fixture.rs"
            path.write_text(source)
            subprocess.run(
                [
                    "rustc",
                    "--crate-type",
                    "lib",
                    "-D",
                    "warnings",
                    "--out-dir",
                    directory,
                    str(path),
                ],
                check=True,
                capture_output=True,
                env=migration.environment(),
            )
        before = POLICY.rust_suppressions("rust/x.rs", source)
        for first, second in (
            ("impl A", "impl B"),
            ("mod a", "mod b"),
            ("fn First", "fn Second"),
        ):
            with self.subTest(first=first, second=second):
                # Compare the two complete target identities, not line offsets.
                sites = [site for site in before if first in site or second in site]
                self.assertEqual(len(sites), 2)
                self.assertTrue(all(before[site] == 1 for site in sites))
                self.assertNotEqual(sites[0], sites[1])

    def test_discovered_ruff_overrides_cannot_hide_ordinary_diagnostics(self) -> None:
        for path, table in (
            (".ruff.toml", "lint"),
            ("tools/ruff.toml", "lint"),
            ("tools/.ruff.toml", "lint"),
            ("tools/pyproject.toml", "tool.ruff.lint"),
        ):
            with self.subTest(path=path), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                initialize(
                    root,
                    {
                        "ruff.toml": '[lint]\nselect=["F"]\n',
                        "tools/x.py": "import unused\n",
                    },
                )
                command = ["uvx", "--from", "ruff==0.16.8", "ruff", "check", "tools/"]
                self.assertEqual(
                    subprocess.run(command, cwd=root, capture_output=True).returncode, 1
                )
                (root / path).write_text(f'[{table}]\nignore=["F401"]\n')
                subprocess.run(["git", "add", "."], cwd=root, check=True)
                self.assertEqual(
                    subprocess.run(command, cwd=root, capture_output=True).returncode, 0
                )

                with (
                    patch.object(POLICY, "ROOT", root),
                    patch.object(POLICY, "git", partial(git, cwd=root)),
                    patch.object(cleanup_contract, "ROOT", root),
                    patch.object(cleanup_contract, "git", partial(git, cwd=root)),
                    patch("sys.argv", ["lint-policy.py", "--base-ref", "HEAD"]),
                ):
                    self.assertEqual(POLICY.main(), 1)

    def test_selection_exclusion_per_file_ignore_and_threshold(self) -> None:
        for before, after in (
            ({"lint": {"select": ["F", "B"]}}, {"lint": {"select": ["F"]}}),
            ({"lint": {}}, {"lint": {"per-file-ignores": {"*.py": ["F"]}}}),
            ({"exclude": []}, {"exclude": ["tools/"]}),
            ({"too-many-lines-threshold": 100}, {"too-many-lines-threshold": 101}),
            ({"unsafe_code": "deny"}, {"unsafe_code": "allow"}),
        ):
            self.assertTrue(POLICY.config_errors(before, after))
        self.assertFalse(
            POLICY.config_errors({"select": ["F"]}, {"select": ["F", "B"]})
        )

    def test_suppressions_ignore_strings_but_detect_blankets_and_noqa(self) -> None:
        before = {
            "x.rs": 'const X: &str = "#[allow(warnings)]"; // #[allow(all)]\nfn x() {}',
            "x.py": 'text = "# noqa"\n',
        }
        self.assertFalse(POLICY.suppressions(before))
        after = {
            "x.rs": "#![allow(warnings)]\n#[allow(clippy::all)]\nfn x() {}",
            "x.py": "import x # noqa: F401\n",
        }
        self.assertEqual(sum(POLICY.suppressions(after).values()), 3)


class GrowthTests(unittest.TestCase):
    def test_import_aliases_and_tuple_callback_fields_count_growth(self) -> None:
        before = boundary_ids({"rust/x.rs": "struct S { value: u8 }"})
        after = boundary_ids(
            {
                "rust/x.rs": 'mod a { pub type Callback = extern "C" fn(); } use a::Callback as Renamed; use Renamed as Twice; struct S { callback: Twice } #[repr(C)] struct Tuple(pub u8, pub Twice, pub Option<Renamed>); #[repr(C)] enum E { First(Twice), Second(Twice) }'
            }
        )
        self.assertEqual(
            after["callback_slots"],
            {
                "rust/x.rs | S.callback",
                "rust/x.rs | Tuple.1",
                "rust/x.rs | Tuple.2",
                "rust/x.rs | E::First.0",
                "rust/x.rs | E::Second.0",
            },
        )
        growth = GROWTH.increases(
            {"callback_slots": dict.fromkeys(before["callback_slots"], 1)},
            {"callback_slots": dict.fromkeys(after["callback_slots"], 1)},
        )
        self.assertEqual(growth[0]["new"], 5)

    def test_each_counter_is_independent(self) -> None:
        for counter in (
            "tools_cpp",
            "tests_cpp",
            "exports",
            "callback_slots",
            "generated_records",
            "outside_cpp",
        ):
            before = {counter: {"one": 1}, "other": {"gone": 100}}
            after = {counter: {"one": 2}, "other": {}}
            self.assertEqual(GROWTH.increases(before, after)[0]["counter"], counter)

    def test_ast_covers_export_name_unprefixed_alias_and_option(self) -> None:
        rows = boundary_ids(
            {
                "rust/x.rs": '#[unsafe(export_name="renamed")] pub extern "C" fn x() {}\n#[unsafe(no_mangle)] extern "C" fn plain() {}\n#[unsafe(export_name="data")] static DATA: u8 = 0;\ntype Callback = unsafe extern "C" fn(u8);\nstruct S { a: Callback, b: Option<Callback>, c: extern "Rust" fn() }\nfn arguments(callback: Callback) {}'
            }
        )
        self.assertEqual(
            rows["exports"],
            {"rust/x.rs | renamed", "rust/x.rs | plain", "rust/x.rs | data"},
        )
        self.assertEqual(rows["callback_slots"], {"rust/x.rs | S.a", "rust/x.rs | S.b"})
        with self.assertRaisesRegex(ValueError, "macro boundary"):
            boundary_ids(
                {
                    "rust/x.rs": 'macro_rules! export { () => { #[no_mangle] extern "C" fn x() {} } }'
                }
            )

    def test_compiler_pretty_syntax_keeps_boundary_declarations(self) -> None:
        text = '#[unsafe(no_mangle)] pub extern "C" fn entry() { if #[allow(non_exhaustive_omitted_patterns)] match a { true => false, _ => true } {} let _ = builtin # offset_of(Binding<A, B>, entry); } struct S { callback: extern "C" fn() }'
        rows = boundary_ids({"rust/expanded.rs": text}, expanded=True)
        self.assertEqual(rows["exports"], {"rust/expanded.rs | entry"})
        self.assertEqual(rows["callback_slots"], {"rust/expanded.rs | S.callback"})
        with self.assertRaisesRegex(ValueError, "parse error"):
            boundary_ids(
                {"rust/expanded.rs": "fn x() { builtin # unknown(); }"}, expanded=True
            )

    def test_real_metrics_distinguish_original_test_lines(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            initialize(root, {"src/tests/x.cpp": "int original = 1;\n"})
            original = subprocess.check_output(
                ["git", "rev-parse", "HEAD"], cwd=root, text=True
            ).strip()
            (root / "src/tests/x.cpp").write_text("int original = 1;\nint fork = 2;\n")
            (root / "tools").mkdir()
            (root / "tools/x.cpp").write_text("int evidence = 3;\n")
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(
                [
                    "git",
                    "-c",
                    "user.name=test",
                    "-c",
                    "user.email=t@invalid",
                    "commit",
                    "-qm",
                    "Add: fork",
                ],
                cwd=root,
                check=True,
            )
            with (
                patch.object(GROWTH.METRICS, "ROOT", root),
                patch.object(GROWTH.METRICS, "BASELINE", original),
            ):
                rows = GROWTH.METRICS.growth_inventory("HEAD")
                self.assertEqual(rows["tests_cpp"], {"src/tests/x.cpp": 1})
                self.assertEqual(rows["tools_cpp"], {"tools/x.cpp": 1})

    def test_commit_association_cannot_accept_another_pr_head(self) -> None:
        wrong = {"head": {"sha": "other"}, "state": "open"}
        merged = {"head": {"sha": "tested"}, "state": "closed", "merged_at": "date"}
        self.assertEqual(associated_pull([wrong, merged], "tested"), merged)
        self.assertIsNone(associated_pull([wrong], "tested"))

    def pr_context(
        self,
        pulls: Mapping[str, Sequence[Mapping[str, object]]],
        unknown: frozenset[str] = frozenset(),
        event: Mapping[str, object] | None = None,
    ) -> str:
        """Run `pull_discussion` on a two-parent commit with no network.

        GitHub's commit lookup fails for the `unknown` commits, as it does for an
        unpushed local merge. Without an `event` payload there is no event file.
        The commit's parents are read from it, never from HEAD, so a push's
        earlier merge reads its own PR.
        """
        shas = {"merge^1": "first", "merge^2": "second"}

        def fake_git(*args: str) -> str:
            if args[:2] == ("rev-list", "--parents"):
                assert args[-1] == "merge", args
                return "merge first second\n"
            assert args[0] == "rev-parse", args
            return shas[args[1]] + "\n"

        def fake_gh(*args: str, capture_stderr: bool = False) -> str:
            route = args[1].removeprefix("repos/fork/")
            if route.startswith("commits/"):
                sha = route.split("/")[1]
                if sha in unknown:
                    reason = "gh: No commit found for SHA (HTTP 422)"
                    raise subprocess.CalledProcessError(1, ["gh"], "", reason)
                return json.dumps(pulls.get(sha, []))
            number = int(route.removeprefix("pulls/"))
            head = next(
                pull["head"]
                for found in pulls.values()
                for pull in found
                if pull["number"] == number
            )
            body = f"Agent: PR{number} | Model: m | Reasoning effort: e"
            return json.dumps({"head": head, "body": body})

        with (
            tempfile.TemporaryDirectory() as directory,
            patch.dict("os.environ", {"GITHUB_REPOSITORY": "fork"}) as environment,
            patch.object(cleanup_contract, "git", fake_git),
            patch.object(cleanup_contract, "gh", fake_gh),
            patch.object(cleanup_contract, "discussion", return_value=[]),
        ):
            environment.pop("GITHUB_EVENT_PATH", None)
            if event is not None:
                path = Path(directory) / "event.json"
                path.write_text(json.dumps(event))
                environment["GITHUB_EVENT_PATH"] = str(path)
            author, _, head = cleanup_contract.pull_discussion("merge")
        return f"{'PR ' + author[2:] if author else None} at {head}"

    def test_local_merge_head_reads_its_own_pr(self) -> None:
        # A local `Update: Merge integration N` merge is the PR head; its second
        # parent is the base branch, which has no associated PR head.
        own: dict[str, object] = {
            "number": 7,
            "head": {"sha": "merge"},
            "state": "open",
        }
        self.assertEqual(self.pr_context({"merge": [own]}), "PR 7 at merge")

    def test_ci_merge_checkout_reads_second_parent_pr(self) -> None:
        # CI's synthetic merge commit has no PR; its second parent is the PR head.
        pr: dict[str, object] = {
            "number": 9,
            "head": {"sha": "second"},
            "state": "open",
        }
        self.assertEqual(self.pr_context({"second": [pr]}), "PR 9 at second")
        self.assertEqual(self.pr_context({}), "None at second")
        # A push of the merge to the base branch reads the PR it merged.
        merged: dict[str, object] = {
            "number": 4,
            "head": {"sha": "second"},
            "state": "closed",
            "merged_at": "date",
            "merge_commit_sha": "merge",
        }
        self.assertEqual(self.pr_context({"second": [merged]}), "PR 4 at second")

    def test_a_requested_run_reads_its_pr_by_number(self) -> None:
        # ci-request.yml's workflow_dispatch names the PR; the commit lookup
        # finds none once the branch has moved.
        event = DispatchEvent(
            inputs=DispatchInputs(pr="13", head="second", profile="native")
        )
        captured = Pull(number=13, head=PullHead(sha="second"))
        moved = Pull(number=13, head=PullHead(sha="later"))
        self.assertEqual(
            self.pr_context({"elsewhere": [captured]}, event=event), "PR 13 at second"
        )
        with self.assertRaisesRegex(cleanup_contract.ContractError, "PR head changed"):
            self.pr_context({"elsewhere": [moved]}, event=event)
        stderr = io.StringIO()
        with contextlib.redirect_stderr(stderr):
            self.assertEqual(self.pr_context({}), "None at second")
        self.assertEqual(
            stderr.getvalue(),
            "no pull request found for second; acceptances unchecked\n",
        )

    def test_merge_group_reads_the_queued_pr(self) -> None:
        # Full in the merge queue checks out the group commit: its first parent is
        # the base or the group of the PR queued ahead, its second this PR's head.
        # GitHub associates no PR with an unmerged group commit.
        event = {"merge_group": {"head_sha": "merge", "base_ref": "refs/heads/x"}}
        queued: dict[str, object] = {
            "number": 12,
            "head": {"sha": "second"},
            "state": "open",
        }
        self.assertEqual(
            self.pr_context({"second": [queued]}, event=event), "PR 12 at second"
        )
        # A second queued entry: the PR ahead already merged as the first parent.
        ahead: dict[str, object] = {
            "number": 11,
            "head": {"sha": "ahead"},
            "state": "closed",
            "merged_at": "date",
            "merge_commit_sha": "first",
        }
        pulls = {"first": [ahead], "second": [queued]}
        self.assertEqual(self.pr_context(pulls, event=event), "PR 12 at second")
        # The PR ahead still queued is never read in place of this one.
        self.assertEqual(
            self.pr_context(
                {"first": [dict(ahead, state="open")], "second": [queued]}, event=event
            ),
            "PR 12 at second",
        )

    def test_unknown_head_lookup_is_no_pr(self) -> None:
        # GitHub errors for an unpushed commit; that is no PR, not an abort.
        self.assertEqual(
            self.pr_context({}, unknown=frozenset({"merge"})), "None at second"
        )

    def test_a_failed_read_is_not_an_unknown_commit(self) -> None:
        """The gate then says GitHub could not be read, not that no PR exists."""
        for reason, unknown in (
            ("gh: No commit found for SHA: abc (HTTP 422)", True),
            ("gh: Not Found (HTTP 404)", True),
            ("gh: Bad Gateway (HTTP 502)", False),
            ("error connecting to api.github.com", False),
        ):
            failed = subprocess.CalledProcessError(1, ["gh"], "", reason)
            with (
                self.subTest(reason=reason),
                patch.object(cleanup_contract, "gh", side_effect=failed),
            ):
                if unknown:
                    self.assertEqual(cleanup_contract.commit_pulls("fork", "abc"), [])
                else:
                    with self.assertRaises(subprocess.CalledProcessError):
                        cleanup_contract.commit_pulls("fork", "abc")

    def test_unpushed_local_merge_reads_first_parent_pr(self) -> None:
        # The first parent is the open PR's pushed head and the second is the base,
        # whose own merged PR (merged by another commit) must never match.
        own: dict[str, object] = {
            "number": 5,
            "head": {"sha": "first"},
            "state": "open",
        }
        base: dict[str, object] = {
            "number": 3,
            "head": {"sha": "second"},
            "state": "closed",
            "merged_at": "date",
            "merge_commit_sha": "base-merge",
        }
        self.assertEqual(
            self.pr_context(
                {"first": [own], "second": [base]}, unknown=frozenset({"merge"})
            ),
            "PR 5 at first",
        )
        self.assertEqual(
            self.pr_context({"second": [base]}, unknown=frozenset({"merge"})),
            "None at second",
        )

    def test_review_requires_head_payload_and_different_agent(self) -> None:
        delta = {"counter": "exports", "old": 1, "new": 2, "added": {"x": 1}}
        proposal = dict(
            delta,
            kind="growth",
            reason="source contract",
            existing_alternatives="none available",
            retiring_owner="owner",
            retirement_condition="native shell removed",
        )

        def report(agent: str, head: str) -> str:
            return (
                f"Agent: {agent} | Model: gpt-6.1-sol | Reasoning effort: high\n```cleanup-acceptance\n"
                + json.dumps({"head": head, "accept": [proposal]})
                + "\n```"
            )

        head, earlier = "a" * 40, "b" * 40
        for comments in ([], [report("/implementation", head)]):
            self.assertFalse(
                growth_accepted(delta, ("/implementation", [proposal], comments, head))
            )
        for accepted_at in (head, earlier):
            self.assertTrue(
                growth_accepted(
                    delta,
                    (
                        "/implementation",
                        [proposal],
                        [report("/review", accepted_at)],
                        head,
                    ),
                )
            )
        # The block must name the commit its reviewer read, whatever it accepts.
        for malformed in ("", "stale", "a" * 39, "A" * 40):
            with self.assertRaisesRegex(
                cleanup_contract.ContractError, "head a full 40-digit SHA"
            ):
                reviewed(proposal, [report("/review", malformed)], "/impl", head)
        # Rewording why or until when keeps the acceptance; what is excepted
        # does not change without a new one.
        for field in (
            "reason",
            "existing_alternatives",
            "retiring_owner",
            "retirement_condition",
        ):
            reworded = dict(proposal, **{field: "reworded"})
            self.assertTrue(
                reviewed(
                    reworded, [report("/review", "a" * 40)], "/implementation", "head"
                )
            )
        for changed in (
            dict(proposal, added={"x": 2}),
            dict(proposal, added={"y": 1}),
            dict(proposal, counter="callback_slots"),
            dict(proposal, retiring_owner="owner", extra="field"),
        ):
            self.assertFalse(
                reviewed(
                    changed, [report("/review", "a" * 40)], "/implementation", "head"
                )
            )
        lint = Suppression(
            kind="suppression",
            tool="rust",
            site="rust/x.rs | impl A | allow x",
            operation="A::B",
            before=0,
            after=1,
            source_contract="original spelling",
            reason="keep the original's name",
            retiring_owner="owner",
            retirement_condition="when the API goes",
        )
        comment = acceptance_comment("a" * 40, lint)
        self.assertTrue(
            reviewed(
                dict(lint, source_contract="the original header's spelling"),
                [comment],
                "/implementation",
                "head",
            )
        )
        for key, value in (("site", "rust/x.rs | impl C | allow x"), ("after", 2)):
            self.assertFalse(
                reviewed(
                    dict(lint, **{key: value}), [comment], "/implementation", "head"
                )
            )

    def test_growth_acceptance_binds_added_keys_not_counter_totals(self) -> None:
        reviewed_delta = {
            "counter": "tests_cpp",
            "old": 4786,
            "new": 4795,
            "added": {"src/tests/x.cpp": 9},
        }
        proposal = dict(
            reviewed_delta,
            kind="growth",
            reason="source contract",
            existing_alternatives="none available",
            retiring_owner="owner",
            retirement_condition="native shell removed",
        )
        totals_free = {k: v for k, v in proposal.items() if k not in ("old", "new")}

        def accepted(
            delta: Mapping[str, object], offered: Mapping[str, object]
        ) -> bool:
            return growth_accepted(
                dict(delta),
                (
                    "/implementation",
                    [dict(offered)],
                    [acceptance_comment("a" * 40, offered)],
                    "head",
                ),
            )

        # Another PR's merge moved the counter's totals, not this PR's keys.
        moved = dict(reviewed_delta, old=4790, new=4799)
        self.assertTrue(accepted(moved, proposal))
        self.assertTrue(accepted(moved, totals_free))
        for changed in (
            dict(moved, added={"src/tests/x.cpp": 10}),
            dict(moved, added={"src/tests/x.cpp": 9, "src/tests/y.cpp": 1}),
            dict(moved, counter="tools_cpp"),
        ):
            self.assertFalse(accepted(changed, proposal))

    def test_growth_acceptance_holds_at_a_later_head_for_every_counter(self) -> None:
        # No source is read: an edit to the excepted file or declaration that
        # leaves the record equal keeps the acceptance, for every counter.
        earlier, later = "a" * 40, "b" * 40
        for counter, key in (
            ("tools_cpp", "tools/x.cpp"),
            ("tests_cpp", "src/tests/x.cpp"),
            ("outside_cpp", "build/generated/x.cpp"),
            ("generated_records", "abi-record-x.h"),
            ("exports", "rust/expanded.rs | openttd_rust_x"),
            ("callback_slots", "rust/expanded.rs | Services.callback"),
        ):
            delta = GrowthDelta(counter=counter, old=1, new=2, added={key: 1})
            proposal = GrowthProposal(
                **delta,
                kind="growth",
                reason="source contract",
                existing_alternatives="none available",
                retiring_owner="owner",
                retirement_condition="native shell removed",
            )
            comment = acceptance_comment(earlier, proposal)
            with self.subTest(counter=counter):
                self.assertTrue(
                    growth_accepted(
                        delta, ("/implementation", [proposal], [comment], later)
                    )
                )
                grown = GrowthDelta(counter=counter, old=1, new=3, added={key: 2})
                self.assertFalse(
                    growth_accepted(
                        grown,
                        (
                            "/implementation",
                            [dict(proposal, **grown)],
                            [comment],
                            later,
                        ),
                    )
                )


class PushGrowthTests(unittest.TestCase):
    """A push to the base may carry several merges, each bound to its own PR's
    proposals (run 48343039580): `--event push` judges each first-parent commit
    against its own first parent."""

    @staticmethod
    def proposal(key: str) -> GrowthProposal:
        # The totals are not bound (growth-ratchet.BOUND): other merges move them.
        return GrowthProposal(
            counter="exports",
            old=0,
            new=1,
            added={key: 1},
            kind="growth",
            reason="source contract",
            existing_alternatives="none available",
            retiring_owner="owner",
            retirement_condition="native shell removed",
        )

    @contextlib.contextmanager
    def pushed(
        self, records: Sequence[list[GrowthProposal]], retire: bool = False
    ) -> Generator[tuple[Path, list[str], list[str]]]:
        """A base, then one merge per PR, each adding its records file and one
        export key; yields the repository, the merges and the PR heads. With
        `retire`, each later PR deletes the earlier PRs' records files, as the
        tools batch's retirement does, so the head's tree lacks them."""
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            initialize(root, {"README": "base\n"})
            git("branch", "-M", "main", cwd=root)
            merges, heads = [], []
            for number, added in enumerate(records, 1):
                git("checkout", "-qb", f"pr{number}", cwd=root)
                path = root / f"migration/cleanup-records/pr{number}.json"
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(json.dumps(added))
                if retire:
                    for earlier in range(1, number):
                        git(
                            "rm",
                            "-q",
                            f"migration/cleanup-records/pr{earlier}.json",
                            cwd=root,
                        )
                git("add", ".", cwd=root)
                heads.append(commit(root))
                git("checkout", "-q", "main", cwd=root)
                git(
                    "-c",
                    "user.name=test",
                    "-c",
                    "user.email=test@example.invalid",
                    "merge",
                    "-q",
                    "--no-ff",
                    "-m",
                    f"Merge pull request #{number}",
                    f"pr{number}",
                    cwd=root,
                )
                merges.append(git("rev-parse", "HEAD", cwd=root).strip())
            yield root, merges, heads

    def judge(
        self, root: Path, merges: list[str], heads: list[str], event: str
    ) -> tuple[int, str]:
        """Run the gate on the push with no network: merge N adds export key
        kN, and its PR's discussion accepts PR N's proposal."""
        base = git("rev-parse", f"{merges[0]}^1", cwd=root).strip()
        keys = {base: {}} | {
            merge: {f"k{n}": 1 for n in range(1, index + 2)}
            for index, merge in enumerate(merges)
        }

        def inventory(revision: str) -> dict[str, dict[str, int]]:
            sha = git("rev-parse", revision, cwd=root).strip()
            return {"exports": keys[sha]}

        def discussion(merge: str) -> tuple[str, list[str], str]:
            number = merges.index(merge) + 1
            accepted = acceptance_comment(
                heads[number - 1], self.proposal(f"k{number}")
            )
            return f"/impl{number}", [accepted], heads[number - 1]

        argv = ["growth-ratchet.py", "--base-ref", base, "--event", event]
        out = io.StringIO()
        with (
            patch.object(sys, "argv", argv),
            patch.object(GROWTH.METRICS, "git", partial(git, cwd=root)),
            patch.object(GROWTH.METRICS, "growth_inventory", inventory),
            patch.object(GROWTH.METRICS, "boundary", lambda _: 0),
            patch.object(GROWTH.METRICS, "keep_code_lines", lambda: None),
            patch.object(cleanup_contract, "ROOT", root),
            patch.object(cleanup_contract, "git", partial(git, cwd=root)),
            patch.object(cleanup_contract, "pull_discussion", discussion),
            contextlib.redirect_stdout(out),
            contextlib.redirect_stderr(io.StringIO()),
        ):
            code = GROWTH.main()
        return code, out.getvalue()

    def test_the_growth_gate_turns_the_store_on(self) -> None:
        """#1371: main reaches enable() before it measures."""
        with (
            patch.object(sys, "argv", ["growth-ratchet.py"]),
            patch.object(GROWTH.stacked_base, "gate_base", return_value="HEAD"),
            patch.object(GROWTH.METRICS, "persist"),
            patch.object(GROWTH.commit_cache, "enable", side_effect=SystemExit("on")),
            self.assertRaisesRegex(SystemExit, "on"),
        ):
            GROWTH.main()

    def test_the_growth_gate_reads_a_commit_once(self) -> None:
        """#1371: a later run takes both results from the store."""
        head = git("rev-parse", "HEAD").strip()
        expected = {"inventory": {"exports": {"a": 1}}, "boundary": {"exports": 2}}
        with (
            tempfile.TemporaryDirectory() as folder,
            patch.object(GROWTH.commit_cache, "FOLDER", Path(folder)),
            patch.object(
                GROWTH.METRICS, "growth_inventory", return_value=expected["inventory"]
            ) as inventory,
            patch.object(
                GROWTH.METRICS, "boundary", return_value=expected["boundary"]
            ) as boundary,
            contextlib.redirect_stderr(io.StringIO()),
        ):
            for revision in ("HEAD", head):
                self.assertEqual(GROWTH.measured(revision), expected)
            inventory.assert_called_once_with(head)
            boundary.assert_called_once_with(head)
            with patch.object(GROWTH.METRICS, "BASELINE", "another pin"):
                GROWTH.measured(head)
            self.assertEqual(inventory.call_count, 2)

    def test_each_merge_of_a_push_is_judged_with_its_own_pr(self) -> None:
        records = [[self.proposal("k1")], [self.proposal("k2")]]
        # The second merge retires the first's records: each merge's own commit
        # holds its proposal, and the checked-out tree no longer does.
        with self.pushed(records, retire=True) as (root, merges, heads):
            self.assertFalse((root / "migration/cleanup-records/pr1.json").exists())
            code, out = self.judge(root, merges, heads, "push")
            self.assertEqual(code, 0, out)
            steps = [line for line in out.splitlines() if line.startswith("step ")]
            base = git("rev-parse", f"{merges[0]}^1", cwd=root).strip()
            self.assertEqual(
                steps, [f"step {base}..{merges[0]}", f"step {merges[0]}..{merges[1]}"]
            )
            self.assertEqual(out.count('"accepted_at"'), 2)
            # As at base, one comparison reads both PRs' keys as one growth,
            # which neither proposal binds (the recorded failure).
            code, out = self.judge(root, merges, heads, "merge_group")
            self.assertEqual(code, 1)
            self.assertNotIn("step ", out)
            self.assertIn("exports has no proposal", out)
            # `context` with a revision reads that commit's records alone.
            with (
                patch.object(cleanup_contract, "ROOT", root),
                patch.object(cleanup_contract, "git", partial(git, cwd=root)),
            ):
                proposals = cleanup_contract.records_between(
                    f"{merges[1]}^1", merges[1]
                )
            self.assertEqual(proposals, [self.proposal("k2")])

    def test_a_merge_without_its_proposal_fails_the_push(self) -> None:
        with self.pushed([[], [self.proposal("k2")]]) as (root, merges, heads):
            code, out = self.judge(root, merges, heads, "push")
            self.assertEqual(code, 1)
            self.assertIn(f"..{merges[0]} fails", out)
            self.assertNotIn(f"..{merges[1]} fails", out)


def growth_accepted(
    delta: Mapping[str, object],
    contract: tuple[str, list[Mapping[str, object]], list[str], str],
) -> bool:
    """Whether the growth gate passes `delta` in the merge group."""
    with contextlib.redirect_stdout(io.StringIO()):
        return not GROWTH.unaccepted([dict(delta)], contract, "merge_group")


def acceptance_comment(head: str, proposal: Mapping[str, object]) -> str:
    return (
        "Agent: /review | Model: test | Reasoning effort: high\n"
        "```cleanup-acceptance\n"
        + json.dumps({"head": head, "accept": [proposal]})
        + "\n```"
    )


def commit(root: Path) -> str:
    git(
        "-c",
        "user.name=test",
        "-c",
        "user.email=test@example.invalid",
        "commit",
        "-qam",
        "Change: fixture",
        cwd=root,
    )
    return git("rev-parse", "HEAD", cwd=root).strip()


Item = tuple[str, ...]


def items(keys: Mapping[str, object]) -> set[Item]:
    return {tuple(key.split(" | ")[:2]) for key in keys}


RUFF_SITE = "tools/simulation/admin_protocol.py | prepare | PLR0913"


class CarryTests(unittest.TestCase):
    OLD = "rust/a.rs | fn curve_limit | too_many_arguments | 4a33eacd5fa65f2b2e28"
    NEW = "rust/a.rs | fn get_curve_speed_limit | too_many_arguments | 4a33eacd5fa65f2b2e28"
    # The ledger, the review comments and the CI event the check runs with.
    kind = "clippy"
    comments: Sequence[str] = ()
    event = "pull_request"

    def ratchet(
        self,
        previous: dict[str, list[int]],
        head: dict[str, list[int]],
        *carries: Mapping[str, object],
        recorded: dict[str, list[int]] | None = None,
        at_base: set[Item] | None = None,
        at_head: set[Item] | None = None,
    ) -> tuple[list[str], str]:
        """Run the check for `self.kind` on `self.event`, with `self.comments`;
        items default to those the debt rows name."""
        base_items = items(previous) if at_base is None else at_base
        head_items = items(head) if at_head is None else at_head

        def exists(kind: str, key: str, revision: str | None) -> bool:
            item = tuple(key.split(" | ")[:2])
            return item in (base_items if revision else head_items)

        output = io.StringIO()
        with (
            patch.object(
                LINT,
                "context",
                return_value=("/impl", list(carries), list(self.comments), "h"),
            ),
            patch.object(LINT, "item_exists", exists),
            patch.object(LINT, "EVENT", self.event),
            contextlib.redirect_stdout(output),
        ):
            measured, stored = LINT.check(
                self.kind,
                head,
                head if recorded is None else recorded,
                previous,
                "b",
            )
        return measured + stored, output.getvalue()

    @staticmethod
    def carry(old: str, new: str, tool: str = "clippy") -> dict[str, str]:
        return {"kind": "carry", "tool": tool, "from": old, "to": new}

    @staticmethod
    def exception(tool: str, site: str, after: list[int]) -> LintException:
        return {
            "kind": "lint",
            "tool": tool,
            "site": site,
            "before": [],
            "after": after,
            "operation": "native parameter list",
            "source_contract": "the original helper takes eight arguments",
            "reason": "preserve behaviour",
            "retiring_owner": "owner",
            "retirement_condition": "the native boundary retires",
        }

    def test_an_accepted_exception_needs_its_recorded_row(self) -> None:
        """#1231: #1230 merged an accepted exception with no ledger row."""
        for kind, key in (("clippy", self.NEW), ("ruff", RUFF_SITE)):
            proposal = self.exception(kind, key, [8])
            self.kind = kind
            self.comments = [acceptance_comment("a" * 40, proposal)]
            for event in ("pull_request", "merge_group"):
                self.event = event
                with self.subTest(kind=kind, event=event):
                    run = partial(self.ratchet, {}, {key: [8]}, proposal)
                    errors, printed = run(recorded={})
                    self.assertIn("accepted_at", printed)
                    self.assertEqual(
                        errors,
                        [
                            f"debt not recorded: {key}: [8] exceeds recorded []; "
                            "run with --write"
                        ],
                    )
                    self.assertEqual(run()[0], [])

    def test_a_pending_exception_or_lowered_row_needs_its_recorded_row(self) -> None:
        proposal = self.exception("clippy", self.NEW, [8])
        errors, printed = self.ratchet({}, {self.NEW: [8]}, proposal, recorded={})
        self.assertIn("pending review", printed)
        self.assertEqual(len(errors), 1)
        self.assertTrue(errors[0].startswith(f"debt not recorded: {self.NEW}"))
        errors, _ = self.ratchet(
            {self.OLD: [9, 8]}, {self.OLD: [9, 8]}, recorded={self.OLD: [9]}
        )
        self.assertEqual(
            errors,
            [
                f"debt not recorded: {self.OLD}: [9, 8] exceeds recorded [9]; "
                "run with --write"
            ],
        )
        # An improvement still passes unrecorded.
        self.assertEqual(
            self.ratchet({self.OLD: [9]}, {self.OLD: [8]}, recorded={self.OLD: [9]}),
            ([], ""),
        )

    def test_unambiguous_rename_and_move_need_no_carry(self) -> None:
        moved = self.OLD.replace("rust/a.rs", "rust/curve.rs")
        for new, values in ((self.NEW, [9]), (moved, [9]), (self.NEW, [8])):
            with self.subTest(new=new, values=values):
                errors, printed = self.ratchet({self.OLD: [9]}, {new: values})
                self.assertEqual(errors, [])
                self.assertIn(f"carried: {self.OLD} -> {new}", printed)

    def test_pairing_needs_a_real_rename(self) -> None:
        # Both functions exist at base and head; one improves and the other grows.
        both = items({self.OLD: 0, self.NEW: 0})
        errors, _ = self.ratchet(
            {self.OLD: [8]}, {self.NEW: [8]}, at_base=both, at_head=both
        )
        self.assertTrue(errors)
        # The new item existed at base: an existing function grew.
        errors, _ = self.ratchet({self.OLD: [8]}, {self.NEW: [8]}, at_base=both)
        self.assertTrue(errors)
        # The old item still exists at head: it improved, and something else grew.
        errors, _ = self.ratchet({self.OLD: [8]}, {self.NEW: [8]}, at_head=both)
        self.assertTrue(errors)
        # A different file and a different name never pair without a carry.
        far = self.NEW.replace("rust/a.rs", "rust/b.rs")
        errors, printed = self.ratchet({self.OLD: [8]}, {far: [8]})
        self.assertTrue(errors)
        errors, _ = self.ratchet({self.OLD: [8]}, {far: [8]}, self.carry(self.OLD, far))
        self.assertEqual(errors, [])

    def test_rename_is_recorded_once(self) -> None:
        # Recorded under its new key only: passes.
        self.assertEqual(self.ratchet({self.OLD: [9]}, {self.NEW: [9]})[0], [])
        # Old row left behind: the next change could restore the old item.
        for recorded in ({self.OLD: [9]}, {self.OLD: [9], self.NEW: [9]}):
            with self.subTest(recorded=recorded):
                errors, _ = self.ratchet(
                    {self.OLD: [9]}, {self.NEW: [9]}, recorded=recorded
                )
                self.assertIn(
                    f"rename not recorded: {self.OLD}; run with --write", errors
                )

    def test_stale_rows_allow_nothing_new(self) -> None:
        # The base file still lists an item that no longer exists at base.
        errors, _ = self.ratchet(
            {self.OLD: [9]}, {}, recorded={self.OLD: [9]}, at_base=set()
        )
        self.assertEqual(errors, [])
        errors, _ = self.ratchet({self.OLD: [9]}, {self.OLD: [9]}, at_base=set())
        self.assertTrue(errors)
        # An improvement left unrecorded keeps its row and still passes.
        errors, _ = self.ratchet(
            {self.OLD: [9]}, {self.OLD: [8]}, recorded={self.OLD: [9]}
        )
        self.assertEqual(errors, [])

    def test_ambiguous_renames_pair_by_item_then_file_or_need_a_carry(self) -> None:
        other_old = self.OLD.replace("curve_limit", "brake_limit")
        other_new = self.NEW.replace("get_curve_speed_limit", "get_brake_limit")
        moved = other_old.replace("rust/a.rs", "rust/b.rs")
        # A move keeps its item name, so it pairs even beside a rename.
        errors, _ = self.ratchet(
            {self.OLD: [9], other_old: [10]}, {self.NEW: [9], moved: [10]}
        )
        self.assertEqual(errors, [])
        # Two renames in one file are ambiguous and need declared carries.
        previous = {self.OLD: [9], other_old: [9]}
        head = {self.NEW: [9], other_new: [9]}
        errors, printed = self.ratchet(previous, head)
        self.assertTrue(errors)
        self.assertIn("carry candidates", printed)
        errors, _ = self.ratchet(
            previous,
            head,
            self.carry(self.OLD, self.NEW),
            self.carry(other_old, other_new),
        )
        self.assertEqual(errors, [])

    def test_growth_and_invalid_carries_fail(self) -> None:
        other = self.NEW.replace("too_many_arguments", "missing_safety_doc")
        for previous, head, carry in (
            ({self.OLD: [9]}, {self.NEW: [10]}, self.carry(self.OLD, self.NEW)),
            (
                {self.OLD: [9]},
                {self.OLD: [9], self.NEW: [9]},
                self.carry(self.OLD, self.NEW),
            ),
            (
                {self.OLD: [9], self.NEW: [8]},
                {self.NEW: [9]},
                self.carry(self.OLD, self.NEW),
            ),
            ({self.OLD: [1]}, {other: [1]}, self.carry(self.OLD, other)),
        ):
            with self.subTest(head=head, carry=carry):
                errors, printed = self.ratchet(previous, head, carry)
                self.assertTrue(errors)
                self.assertIn("invalid carry", printed)

    def test_carries_cannot_multiply_retired_debt(self) -> None:
        other = self.NEW.replace("get_curve_speed_limit", "another")
        for head, carries in (
            ({self.NEW: [9, 9]}, [self.carry(self.OLD, self.NEW)]),
            ({self.NEW: [9], other: [9]}, []),
            (
                {self.NEW: [9], other: [9]},
                [self.carry(self.OLD, self.NEW), self.carry(self.OLD, other)],
            ),
        ):
            self.assertTrue(self.ratchet({self.OLD: [9]}, head, *carries)[0])

    def test_merge_base_needs_common_history(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            initialize(root, {"a.txt": "a\n"})
            first = git("rev-parse", "HEAD", cwd=root).strip()
            git("checkout", "-q", "--orphan", "unrelated", cwd=root)
            (root / "a.txt").write_text("b\n")
            git("add", "-A", cwd=root)
            commit(root)
            git("checkout", "-q", "--detach", first, cwd=root)
            with patch.object(LINT, "git", partial(git, cwd=root)):
                self.assertEqual(LINT.merge_base(first), first)
                with self.assertRaises(SystemExit):
                    LINT.merge_base("unrelated")

    def test_write_records_a_rename_found_by_the_check(self) -> None:
        signature = "(a: u8, b: u8, c: u8, d: u8, e: u8, f: u8, g: u8, h: u8) {}\n"
        old = "rust/a.rs | fn curve_limit | too_many_arguments | " + LINT.ITEM
        new = old.replace("curve_limit", "get_curve_speed_limit")
        debt = {"schema": 1, "version": "1.99.0", "inventory_head": "x"}
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            initialize(
                root,
                {
                    "rust/a.rs": "fn curve_limit" + signature,
                    "migration/clippy-debt.json": json.dumps(
                        {**debt, "sites": {old: [8]}}
                    ),
                },
            )
            base = git("rev-parse", "HEAD", cwd=root).strip()
            text = "fn get_curve_speed_limit" + signature
            (root / "rust/a.rs").write_text(text)
            commit(root)
            span = {
                "is_primary": True,
                "file_name": "rust/a.rs",
                "byte_start": 0,
                "byte_end": len(text.encode()),
            }
            replay = root / "clippy.json"
            replay.write_text(
                json.dumps(
                    {
                        "reason": "compiler-message",
                        "message": {
                            "code": {"code": "clippy::too_many_arguments"},
                            "message": "this function has too many arguments (8/7)",
                            "spans": [span],
                        },
                    }
                )
            )
            argv = ["lint-ratchet.py", "clippy", "--base-ref", base, "--input"]
            results = []
            for extra in ([], ["--write"], []):
                LINT.item_names.cache_clear()
                with (
                    patch.object(LINT, "ROOT", root),
                    patch.object(LINT, "git", partial(git, cwd=root)),
                    patch.object(LINT, "context", return_value=("", [], [], "h")),
                    patch("sys.argv", [*argv, str(replay), *extra]),
                    contextlib.redirect_stdout(io.StringIO()),
                ):
                    results.append(LINT.main())
            LINT.item_names.cache_clear()
            self.assertEqual(results, [1, 0, 0])
            recorded = json.loads((root / "migration/clippy-debt.json").read_text())
            self.assertEqual(recorded["sites"], {new: [8]})

    def test_write_records_an_accepted_exception(self) -> None:
        signature = "(a: u8, b: u8, c: u8, d: u8, e: u8, f: u8, g: u8, h: u8) {}\n"
        site = "rust/a.rs | fn curve_limit | too_many_arguments | " + LINT.ITEM
        debt = {"schema": 1, "version": "1.99.0", "inventory_head": "x"}
        proposal = self.exception("clippy", site, [8])
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            initialize(
                root,
                {
                    "rust/a.rs": "fn other() {}\n",
                    "migration/clippy-debt.json": json.dumps({**debt, "sites": {}}),
                },
            )
            base = git("rev-parse", "HEAD", cwd=root).strip()
            text = "fn curve_limit" + signature
            (root / "rust/a.rs").write_text(text)
            commit(root)
            span: Span = {
                "is_primary": True,
                "file_name": "rust/a.rs",
                "byte_start": 0,
                "byte_end": len(text.encode()),
            }
            diagnostic: CompilerMessage = {
                "reason": "compiler-message",
                "message": {
                    "code": {"code": "clippy::too_many_arguments"},
                    "message": "this function has too many arguments (8/7)",
                    "spans": [span],
                },
            }
            replay = root / "clippy.json"
            replay.write_text(json.dumps(diagnostic))
            argv = ["lint-ratchet.py", "clippy", "--base-ref", base, "--input"]
            contract = (
                "/impl",
                [proposal],
                [acceptance_comment("a" * 40, proposal)],
                "h",
            )
            results = []
            for extra in ([], ["--write"], []):
                LINT.item_names.cache_clear()
                with (
                    patch.object(LINT, "ROOT", root),
                    patch.object(LINT, "git", partial(git, cwd=root)),
                    patch.object(LINT, "context", return_value=contract),
                    patch("sys.argv", [*argv, str(replay), *extra]),
                    contextlib.redirect_stdout(io.StringIO()),
                ):
                    results.append(LINT.main())
            LINT.item_names.cache_clear()
            self.assertEqual(results, [1, 0, 0])
            recorded = json.loads((root / "migration/clippy-debt.json").read_text())
            self.assertEqual(recorded["sites"], {site: [8]})

    def test_a_newer_linter_passes_once_its_version_is_recorded(self) -> None:
        debt = {"schema": 1, "inventory_head": "x", "sites": {}}
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            ledger = root / "migration/ruff-debt.json"
            initialize(
                root,
                {"migration/ruff-debt.json": json.dumps(debt | {"version": "ruff 1"})},
            )
            base = git("rev-parse", "HEAD", cwd=root).strip()
            replay = root / "ruff.json"
            replay.write_text("[]")

            def check(*extra: str) -> tuple[int, str]:
                output = io.StringIO()
                with (
                    patch.object(LINT, "ROOT", root),
                    patch.object(LINT, "git", partial(git, cwd=root)),
                    patch.object(LINT, "collect", return_value=("[]", "ruff 2")),
                    patch("sys.argv", ["", "ruff", "--base-ref", base, *extra]),
                    contextlib.redirect_stdout(output),
                ):
                    return LINT.main(), output.getvalue()

            code, output = check()
            self.assertEqual(code, 1)
            self.assertIn("records ruff 1, not ruff 2; run with --write", output)
            # A replay carries no version to compare.
            self.assertEqual(check("--input", str(replay))[0], 0)
            self.assertEqual(check("--write")[0], 0)
            self.assertEqual(json.loads(ledger.read_text())["version"], "ruff 2")
            self.assertEqual(check()[0], 0)

    def test_only_a_newly_counted_family_starts_from_its_recorded_rows(self) -> None:
        """#891: the family a change adds to CLIPPY_DEBT_LINTS is admitted from
        its recorded first inventory; existing families keep the base allowance."""
        text = "fn a() { assert!(true); }\nfn b(a: u8, b: u8, c: u8, d: u8, e: u8, f: u8, g: u8, h: u8) {}\n"
        macro = "rust/a.rs | fn a | disallowed_macros | " + LINT.ITEM
        arguments = "rust/a.rs | fn b | too_many_arguments | " + LINT.ITEM

        def diagnostic(lint: str, start: int, message: str) -> str:
            span: dict[str, object] = {"is_primary": True, "file_name": "rust/a.rs"}
            span |= {"byte_start": start, "byte_end": start + 1}
            body = {"code": {"code": "clippy::" + lint}, "message": message}
            return json.dumps(
                {"reason": "compiler-message", "message": body | {"spans": [span]}}
            )

        def run(counted: str, rows: dict[str, list[int]], replay: list[str]) -> int:
            debt = {"schema": 1, "version": "1.99.0", "inventory_head": "x"}
            with tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                initialize(
                    root,
                    {
                        "rust/a.rs": text,
                        "tools/migration.py": f"CLIPPY_DEBT_LINTS = ({counted})\n",
                        "migration/clippy-debt.json": json.dumps(debt | {"sites": {}}),
                    },
                )
                base = git("rev-parse", "HEAD", cwd=root).strip()
                (root / "migration/clippy-debt.json").write_text(
                    json.dumps(debt | {"sites": rows})
                )
                commit(root)
                (root / "clippy.json").write_text("\n".join(replay))
                argv = ["lint-ratchet.py", "clippy", "--base-ref", base, "--input"]
                LINT.item_names.cache_clear()
                with (
                    patch.object(LINT, "ROOT", root),
                    patch.object(LINT, "git", partial(git, cwd=root)),
                    patch.object(LINT, "context", return_value=("", [], [], "h")),
                    patch("sys.argv", [*argv, str(root / "clippy.json")]),
                    contextlib.redirect_stdout(io.StringIO()),
                ):
                    return LINT.main()

        old = '"too_many_arguments", "missing_safety_doc"'
        site = diagnostic("disallowed_macros", 9, "use of a disallowed macro")
        grown = diagnostic("too_many_arguments", 30, "too many arguments (8/7)")
        self.assertEqual(run(old, {macro: [1]}, [site]), 0)
        self.assertEqual(run(old, {macro: [1], arguments: [8]}, [site, grown]), 1)
        self.assertEqual(run(old + ', "disallowed_macros"', {macro: [1]}, [site]), 1)

    def test_attribute_and_signature_changes_invalidate_acceptance(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            original = "#[cfg_attr(test, allow(dead_code))]\npub fn work() {}\n"
            initialize(root, {"rust/x.rs": original})
            accepted = git("rev-parse", "HEAD", cwd=root).strip()
            site = "rust/x.rs | fn work | allow dead_code"
            proposal = {"kind": "suppression"}
            comment = acceptance_comment(accepted, proposal)
            for changed in (
                original.replace(
                    "cfg_attr(test, allow(dead_code))", "allow(dead_code)"
                ),
                original.replace("pub fn", "pub unsafe fn"),
                original.replace("pub fn", "fn"),
            ):
                (root / "rust/x.rs").write_text(changed)
                predicate = partial(POLICY.unchanged_scope, site)
                with (
                    patch.object(POLICY, "ROOT", root),
                    patch.object(POLICY, "git", partial(git, cwd=root)),
                ):
                    self.assertFalse(
                        reviewed(proposal, [comment], "/impl", "new-head", predicate)
                    )
            # A comment is not the item's code: a reworded contract keeps it.
            (root / "rust/x.rs").write_text(
                original.replace("pub fn", "/// changed contract\npub fn")
            )
            with (
                patch.object(POLICY, "ROOT", root),
                patch.object(POLICY, "git", partial(git, cwd=root)),
            ):
                predicate = partial(POLICY.unchanged_scope, site)
                self.assertTrue(
                    reviewed(proposal, [comment], "/impl", "new-head", predicate)
                )

    def test_suppression_carry_and_fidelity_reasons(self) -> None:
        old = "rust/a.rs | impl Flag > const ReplaceProtection | allow non_upper_case_globals"
        new = old.replace("rust/a.rs", "rust/group.rs")
        before, after = Counter({old: 1}), Counter({new: 1})
        carry = self.carry(old, new, "rust")
        for carries, grown, expected in (
            ([carry], after, []),
            ([], after, [f"new suppression: {new} (1)"]),
            ([carry], Counter({new: 2}), [f"new suppression: {new} (2)"]),
            (
                [
                    self.carry(
                        old, "rust/a.rs | module | allow non_upper_case_globals", "rust"
                    )
                ],
                Counter({"rust/a.rs | module | allow non_upper_case_globals": 1}),
                [
                    "new suppression: rust/a.rs | module | allow non_upper_case_globals (1)"
                ],
            ),
        ):
            with (
                patch.object(
                    POLICY, "context", return_value=("/impl", carries, [], "h")
                ),
                contextlib.redirect_stdout(io.StringIO()),
            ):
                errors, _ = POLICY.suppression_errors(before, grown)
                self.assertEqual(errors, expected)
        reason = 'reason = "original GroupFlag::ReplaceProtection enumerator"'
        source = (
            "pub struct GroupFlag;\n"
            f"#[allow(clippy::cast_sign_loss, {reason})]\n"
            "impl GroupFlag { pub const ReplaceProtection: u8 = -1_i8 as u8; }\n"
            f"#[expect(clippy::cast_possible_truncation, {reason})]\n"
            "pub fn length(x: u32) -> u8 { x as u8 }\n"
        )
        reasoned = POLICY.fidelity_sites({"rust/x.rs": source})
        self.assertEqual(
            reasoned,
            {
                "rust/x.rs | impl GroupFlag | allow clippy::cast_sign_loss",
                "rust/x.rs | fn length | allow clippy::cast_possible_truncation",
            },
        )
        with patch.object(POLICY, "context", side_effect=AssertionError):
            self.assertEqual(
                POLICY.suppression_errors(
                    Counter(), POLICY.suppressions({"rust/x.rs": source}), reasoned
                ),
                ([], []),
            )
        for rejected in (
            source.replace(f", {reason}", ""),
            source.split("#[expect", 1)[0].replace(
                "impl GroupFlag", "#[allow(clippy::cast_sign_loss)]\nimpl GroupFlag"
            ),
            source.replace(reason, 'reason = " "'),
            f"#![allow(clippy::cast_sign_loss, {reason})]\npub const Original: u8 = 1;\n",
            f"#[allow(clippy::cast_sign_loss, {reason})]\n"
            "pub mod nested { pub const Original: u8 = 1; }\n",
            f"#[allow(non_upper_case_globals, {reason})]\nimpl A {{ const Original: u8 = 1; }}\n",
            f"#[allow(nonstandard_style, {reason})]\nimpl A {{ const Original: u8 = 1; }}\n",
            f"#[allow(clippy::cast_lossless, {reason})]\nfn widen(x: u8) -> u32 {{ x as u32 }}\n",
        ):
            with self.subTest(rejected=rejected):
                self.assertEqual(POLICY.fidelity_sites({"rust/x.rs": rejected}), set())

    def test_a_suppression_only_the_base_removed_is_not_added(self) -> None:
        # Base removed an allow after the branch forked; the branch's
        # unchanged copy is not a suppression it adds.
        allowed = "#[allow(clippy::too_many_arguments)]\npub fn wide() {}\n"
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            initialize(root, {"rust/x.rs": allowed, "rust/y.rs": "pub fn y() {}\n"})
            fork = git("rev-parse", "HEAD", cwd=root).strip()
            (root / "rust/x.rs").write_text("pub fn wide() {}\n")
            tip = commit(root)
            git("checkout", "-q", "-b", "work", fork, cwd=root)
            (root / "rust/y.rs").write_text("pub fn y() {}\npub fn z() {}\n")
            head = commit(root)
            for given in (fork, tip):
                with (
                    self.subTest(given=given),
                    patch.object(POLICY, "ROOT", root),
                    patch.object(POLICY, "git", partial(git, cwd=root)),
                    patch.object(cleanup_contract, "ROOT", root),
                    patch.object(cleanup_contract, "git", partial(git, cwd=root)),
                    patch.object(
                        POLICY, "context", return_value=("/impl", [], [], head)
                    ),
                    patch("sys.argv", ["lint-policy.py", "--base-ref", given]),
                    contextlib.redirect_stdout(io.StringIO()),
                    contextlib.redirect_stderr(io.StringIO()),
                ):
                    self.assertEqual(POLICY.main(), 0)

    def test_acceptance_binds_to_the_record_and_unsafe_code_to_its_item(
        self,
    ) -> None:
        for rule, kept in (("non_upper_case_globals", True), ("unsafe_code", False)):
            with self.subTest(rule=rule):
                self.check_item_binding(rule, kept)

    def test_unsafe_code_acceptance_survives_a_comment_only_change(self) -> None:
        """A reworded contract keeps the acceptance; a changed operation voids it."""
        body = (
            "/// Reads a live record.\n///\n/// # Safety\n/// `p` names a live record.\n"
            "#[allow(unsafe_code)]\npub unsafe fn read(p: *const u8) -> u8 {\n"
            "    /** The tag. */\n    let _ = 1/* unused */;\n"
            '    let _ = b"x y";\n    let _ = r#"a\n/// b"#;\n'
            "    let _ = stringify!(><);\n    let _ = stringify!(/** Alpha */ 1);\n"
            "    // SAFETY: the caller's live record.\n    unsafe { *p }\n}\n"
        )
        kept = {
            "doc and SAFETY lines": body.replace(
                "names a live record.",
                "names a record the game keeps live,\n/// as the original's callers do.",
            ).replace("the caller's live record.", "the module contract."),
            "block doc": body.replace("/** The tag. */", "/** The record's tag. */"),
            "inline block comment": body.replace("1/* unused */;", "1;"),
        }
        voided = {
            "operation": body.replace("unsafe { *p }", "unsafe { *p.add(1) }"),
            "byte string spacing": body.replace('b"x y"', 'b"x  y"'),
            "raw string line": body.replace("/// b", "/// c"),
            "raw string prefix": body.replace('r#"a', 'br#"a'),
            "raw string word": body.replace('r#"a', 'r#"      a'),
            "macro spacing": body.replace("stringify!(><)", "stringify!(> <)"),
            "macro doc": body.replace("/** Alpha */ 1", "/** Beta */ 1"),
        }
        script = Path(__file__).with_name("lint-policy.py")
        site = "rust/x.rs | fn read | allow unsafe_code"
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            initialize(root, {"rust/x.rs": body})
            accepted = git("rev-parse", "HEAD", cwd=root).strip()
            for name, text in [*kept.items(), *voided.items()]:
                (root / "rust/x.rs").write_text(text)
                head = commit(root)
                with self.subTest(change=name):
                    with patch.object(POLICY, "git", partial(git, cwd=root)):
                        same = POLICY.unchanged_scope(site, accepted, head)
                    # `ci.py enqueue` asks the same question through --same-item.
                    done = subprocess.run(
                        [
                            sys.executable,
                            str(script),
                            "--same-item",
                            site,
                            accepted,
                            head,
                        ],
                        capture_output=True,
                        text=True,
                        env={**os.environ, "GIT_DIR": str(root / ".git")},
                    )
                    self.assertEqual(same, name in kept)
                    self.assertEqual(
                        done.returncode,
                        0 if name in kept else POLICY.ITEM_DIFFERS,
                        done.stderr,
                    )

    def test_a_comment_in_an_impl_header_leaves_its_site(self) -> None:
        sites = [
            POLICY.rust_suppressions(
                "rust/x.rs",
                f"#[allow(unsafe_code)]\nimpl Native {comment}{{ fn f() {{}} }}\n",
            )
            for comment in ("", "/* before */ ", "/* after */ ")
        ]
        self.assertEqual(sites[0], sites[1])
        self.assertEqual(sites[1], sites[2])

    def check_item_binding(self, rule: str, kept_when_item_changes: bool) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            initialize(root, {"rust/x.rs": "pub struct Native;\npub fn other() {}\n"})
            base = git("rev-parse", "HEAD", cwd=root).strip()
            allowed = (
                f"#[allow({rule})]\nimpl Native {{ pub const OriginalName: u8 = 1; }}\n"
            )
            (root / "rust/x.rs").write_text(
                "pub struct Native;\npub fn other() {}\n" + allowed
            )
            reviewed_head = commit(root)
            site = f"rust/x.rs | impl Native | allow {rule}"
            proposal = {
                "kind": "suppression",
                "tool": "rust",
                "site": site,
                "before": 0,
                "after": 1,
                "operation": "Native::OriginalName",
                "source_contract": "original enumerator spelling",
                "reason": "Keep the original's public vocabulary",
                "retiring_owner": "header consumer",
                "retirement_condition": "When the corresponding API is removed",
            }
            comment = acceptance_comment(reviewed_head, proposal)
            (root / "rust/x.rs").write_text(
                "pub struct Native;\npub fn other() { let _ = 1; }\n" + allowed
            )
            unchanged = commit(root)
            (root / "rust/x.rs").write_text(
                "pub struct Native;\npub fn other() {}\n"
                + allowed.replace("= 1", "= 2")
            )
            changed = commit(root)
            for head, expected in (
                (unchanged, 0),
                (changed, 0 if kept_when_item_changes else 1),
            ):
                git("checkout", "-q", head, cwd=root)
                with (
                    patch.object(POLICY, "ROOT", root),
                    patch.object(POLICY, "git", partial(git, cwd=root)),
                    patch.object(cleanup_contract, "ROOT", root),
                    patch.object(cleanup_contract, "git", partial(git, cwd=root)),
                    patch.object(
                        POLICY,
                        "context",
                        return_value=("/impl", [proposal], [comment], head),
                    ),
                    patch(
                        "sys.argv",
                        [
                            "lint-policy.py",
                            "--base-ref",
                            base,
                            "--event",
                            "merge_group",
                        ],
                    ),
                    contextlib.redirect_stdout(io.StringIO()),
                ):
                    self.assertEqual(POLICY.main(), expected)
            # Two commits compare without a checkout, as `ci.py enqueue` does.
            with patch.object(POLICY, "git", partial(git, cwd=root)):
                self.assertTrue(POLICY.unchanged_scope(site, reviewed_head, unchanged))
                self.assertFalse(POLICY.unchanged_scope(site, reviewed_head, changed))
            # A lint exception binds to its record, whatever its item's text.
            row = "rust/x.rs | fn other | too_many_arguments | 4a33eacd5fa65f2b2e28"
            lint = dict(
                proposal, kind="lint", tool="clippy", site=row, before=[], after=[9]
            )
            comment = acceptance_comment(reviewed_head, lint)
            for head in (unchanged, changed):
                git("checkout", "-q", head, cwd=root)
                with (
                    patch.object(LINT, "ROOT", root),
                    patch.object(LINT, "git", partial(git, cwd=root)),
                    patch.object(
                        LINT, "context", return_value=("/impl", [lint], [comment], head)
                    ),
                    patch.object(LINT, "EVENT", "merge_group"),
                    contextlib.redirect_stdout(io.StringIO()),
                ):
                    self.assertEqual(
                        LINT.reviewed_debt("clippy", {row: [9]}, {}),
                        {row: [9]},
                    )


class ExpectFoldTests(unittest.TestCase):
    """A suppression is one site under `allow` and `expect` (#1259)."""

    REASON = 'reason = "reads the original\'s live record"'
    UNSAFE = (
        "#[allow(unsafe_code)]\npub unsafe fn read(p: *const u8) -> u8 {{\n"
        "    // SAFETY: the caller's live record.\n    unsafe {{ *p }}\n}}\n"
    )

    @staticmethod
    def policy(
        root: Path, base: str, contract: tuple[str, list[object], list[str], str]
    ) -> tuple[int, str]:
        output = io.StringIO()
        with (
            patch.object(POLICY, "ROOT", root),
            patch.object(POLICY, "git", partial(git, cwd=root)),
            patch.object(cleanup_contract, "ROOT", root),
            patch.object(cleanup_contract, "git", partial(git, cwd=root)),
            patch.object(POLICY, "context", return_value=contract),
            patch(
                "sys.argv",
                ["lint-policy.py", "--base-ref", base, "--event", "merge_group"],
            ),
            contextlib.redirect_stdout(output),
        ):
            return POLICY.main(), output.getvalue()

    @staticmethod
    def same_item(root: Path, site: str, accepted: str, head: str) -> int:
        """`--same-item`'s status, as `ci.py enqueue` asks it."""
        return subprocess.run(
            [
                sys.executable,
                str(Path(__file__).with_name("lint-policy.py")),
                "--same-item",
                site,
                accepted,
                head,
            ],
            capture_output=True,
            text=True,
            env={**os.environ, "GIT_DIR": str(root / ".git")},
            check=False,
        ).returncode

    def test_an_allow_becoming_expect_needs_no_record(self) -> None:
        allowed = "#[allow(clippy::inline_always)]\n#[inline(always)]\nfn f() {}\n"
        expected = allowed.replace(
            "allow(clippy::inline_always)",
            f"expect(clippy::inline_always, {self.REASON})",
        )
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            initialize(root, {"rust/a.rs": allowed})
            base = git("rev-parse", "HEAD", cwd=root).strip()
            (root / "rust/a.rs").write_text(expected)
            head = commit(root)
            status, shown = self.policy(root, base, ("/impl", [], [], head))
            self.assertEqual(status, 0, shown)
            self.assertIn("lint policy: 0 errors", shown)

    def test_a_carry_matches_either_keyword(self) -> None:
        old = "rust/a.rs | fn before | allow clippy::inline_always"
        new = "rust/a.rs | fn after | expect clippy::inline_always"
        before = POLICY.suppressions(
            {"rust/a.rs": "#[allow(clippy::inline_always)]\nfn before() {}\n"}
        )
        after = POLICY.suppressions(
            {
                "rust/a.rs": f"#[expect(clippy::inline_always, {self.REASON})]\n"
                "fn after() {}\n"
            }
        )
        # The counted sites spell both keywords `allow`.
        self.assertEqual(list(after), [new.replace("expect", "allow")])
        for spelled in (
            (old, new),
            (old, new.replace("expect", "allow")),
            (old.replace("allow", "expect"), new),
        ):
            carry = {
                "kind": "carry",
                "tool": "rust",
                "from": spelled[0],
                "to": spelled[1],
            }
            with (
                self.subTest(carry=carry),
                patch.object(
                    POLICY, "context", return_value=("/impl", [carry], [], "h")
                ),
                contextlib.redirect_stdout(io.StringIO()),
            ):
                self.assertEqual(POLICY.suppression_errors(before, after), ([], []))

    def accepted_unsafe_code(
        self, record_keyword: str, change: Mapping[str, str]
    ) -> tuple[int, str, int]:
        """Lint policy's status and output, and --same-item's status, for an
        `unsafe_code` record accepted at one head and checked at a later head
        whose item `change` rewrites."""
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            initialize(root, {"rust/x.rs": "pub fn other() {}\n"})
            base = git("rev-parse", "HEAD", cwd=root).strip()
            source = self.UNSAFE.format()
            (root / "rust/x.rs").write_text("pub fn other() {}\n" + source)
            accepted = commit(root)
            site = "rust/x.rs | fn read | allow unsafe_code"
            proposal = {
                "kind": "suppression",
                "tool": "rust",
                "site": site,
                "before": 0,
                "after": 1,
                "operation": "read",
                "source_contract": "the caller's live record",
                "reason": "dereferences the original's record",
                "retiring_owner": "record owner",
                "retirement_condition": "When the record is owned in Rust",
            }
            comment = acceptance_comment(accepted, proposal)
            for old, new in change.items():
                source = source.replace(old, new)
            (root / "rust/x.rs").write_text("pub fn other() {}\n" + source)
            head = commit(root)
            # The author may rewrite the record's site to the new keyword.
            record = dict(proposal, site=site.replace("allow", record_keyword))
            status, shown = self.policy(
                root, base, ("/impl", [record], [comment], head)
            )
            return (
                status,
                shown,
                self.same_item(root, str(record["site"]), accepted, head),
            )

    def test_an_accepted_unsafe_code_item_keeps_its_acceptance_as_expect(
        self,
    ) -> None:
        # Without a reason, `#[expect(unsafe_code)]` is non-exempt and keeps
        # its acceptance when converted from `allow`.
        converted = {"allow(unsafe_code)": "expect(unsafe_code)"}
        for keyword in ("allow", "expect"):
            with self.subTest(record=keyword):
                status, shown, same = self.accepted_unsafe_code(keyword, converted)
                self.assertEqual(status, 0, shown)
                self.assertIn("reviewed suppression at", shown)
                self.assertEqual(same, 0)

    def test_a_conditional_lint_attribute_keeps_its_condition(self) -> None:
        """`cfg_attr(unix, allow(X), ...)` becoming `expect` keeps the item's
        code; a changed condition, sibling literal or macro input does not."""
        # A sibling literal, and a macro whose input spells a lint call.
        sibling = (
            'export_name = "review  symbol", '
            'doc = stringify!(allow(marker, reason = "old"))'
        )
        original = f"cfg_attr(unix, allow(unsafe_code), {sibling})"
        source = self.UNSAFE.format().replace("allow(unsafe_code)", original)
        site = "rust/x.rs | fn read | allow unsafe_code"
        converted = f"cfg_attr(unix, expect(unsafe_code, {self.REASON}), {sibling})"
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            initialize(root, {"rust/x.rs": source})
            accepted = git("rev-parse", "HEAD", cwd=root).strip()
            self.assertEqual(POLICY.rust_suppressions("rust/x.rs", source)[site], 1)
            for name, attribute, same in (
                ("keyword", converted, 0),
                (
                    "condition",
                    converted.replace("unix", "windows"),
                    POLICY.ITEM_DIFFERS,
                ),
                (
                    "sibling literal",
                    converted.replace("review  symbol", "review symbol"),
                    POLICY.ITEM_DIFFERS,
                ),
                (
                    "sibling macro input",
                    converted.replace('"old"', '"new"'),
                    POLICY.ITEM_DIFFERS,
                ),
            ):
                (root / "rust/x.rs").write_text(source.replace(original, attribute))
                head = commit(root)
                with self.subTest(change=name):
                    self.assertEqual(self.same_item(root, site, accepted, head), same)

    def test_a_changed_item_or_lint_list_voids_the_acceptance(self) -> None:
        allowed = f"allow(unsafe_code, {self.REASON})"
        for name, change in (
            (
                "body",
                {
                    "allow(unsafe_code)": allowed,
                    "unsafe { *p }": "unsafe { *p.add(1) }",
                },
            ),
            (
                "lint list",
                {
                    "allow(unsafe_code)": allowed.replace(
                        "unsafe_code,", "unsafe_code, clippy::inline_always,"
                    )
                },
            ),
        ):
            with self.subTest(change=name):
                status, shown, same = self.accepted_unsafe_code("allow", change)
                self.assertEqual(status, 1, shown)
                self.assertIn(
                    "new suppression: rust/x.rs | fn read | allow unsafe_code (1)"
                    " lacks its reviewer's acceptance",
                    shown,
                )
                self.assertEqual(same, POLICY.ITEM_DIFFERS)


class ExemptUnsafeCodeTests(unittest.TestCase):
    """Item-scoped `#[expect(unsafe_code, reason = "...")]` exemption (#1292)."""

    REASON = 'reason = "reads the original\'s live record"'
    SITE = "rust/x.rs | fn read | allow unsafe_code"
    EXEMPT = (
        f"#[expect(unsafe_code, {REASON})]\n"
        "pub unsafe fn read(p: *const u8) -> u8 {\n"
        "    // SAFETY: the caller's live record.\n    unsafe { *p }\n}\n"
    )
    OTHER = (
        f"#[expect(unsafe_code, {REASON})]\n"
        "pub unsafe fn other(p: *const u8) -> u8 {\n"
        "    // SAFETY: the caller's live record.\n    unsafe { *p }\n}\n"
    )

    @staticmethod
    def run_cli(
        root: Path, before: str, after: str
    ) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [
                sys.executable,
                str(Path(__file__).with_name("lint-policy.py")),
                "--changed-exempt-unsafe",
                before,
                after,
            ],
            capture_output=True,
            text=True,
            env={**os.environ, "GIT_DIR": str(root / ".git")},
            check=False,
        )

    def test_item_scoped_expect_unsafe_code_needs_no_record(self) -> None:
        self.assertEqual(POLICY.fidelity_sites({"rust/x.rs": self.EXEMPT}), {self.SITE})
        with patch.object(POLICY, "context", side_effect=AssertionError):
            self.assertEqual(
                POLICY.suppression_errors(
                    Counter(),
                    POLICY.suppressions({"rust/x.rs": self.EXEMPT}),
                    POLICY.fidelity_sites({"rust/x.rs": self.EXEMPT}),
                ),
                ([], []),
            )
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            initialize(root, {"rust/x.rs": "pub fn seed() {}\n"})
            base = git("rev-parse", "HEAD", cwd=root).strip()
            (root / "rust/x.rs").write_text("pub fn seed() {}\n" + self.EXEMPT)
            head = commit(root)
            status, shown = ExpectFoldTests.policy(root, base, ("/impl", [], [], head))
            self.assertEqual(status, 0, shown)
            self.assertIn("lint policy: 0 errors", shown)

    def test_non_exempt_unsafe_code_attributes_still_require_a_record(self) -> None:
        cases = (
            (
                "allow with reason",
                f"#[allow(unsafe_code, {self.REASON})]\n"
                "pub unsafe fn read(p: *const u8) -> u8 { unsafe { *p } }\n",
            ),
            (
                "expect without reason",
                "#[expect(unsafe_code)]\n"
                "pub unsafe fn read(p: *const u8) -> u8 { unsafe { *p } }\n",
            ),
            (
                "expect blank reason",
                '#[expect(unsafe_code, reason = " ")]\n'
                "pub unsafe fn read(p: *const u8) -> u8 { unsafe { *p } }\n",
            ),
            (
                "inner expect",
                f"#![expect(unsafe_code, {self.REASON})]\n"
                "pub unsafe fn read(p: *const u8) -> u8 { unsafe { *p } }\n",
            ),
            (
                "module expect",
                f"#[expect(unsafe_code, {self.REASON})]\n"
                "pub mod inner { pub fn read() {} }\n",
            ),
            (
                "mixed expect and allow",
                f"#[expect(unsafe_code, {self.REASON})]\n"
                f"#[allow(unsafe_code, {self.REASON})]\n"
                "pub unsafe fn read(p: *const u8) -> u8 { unsafe { *p } }\n",
            ),
        )
        for name, source in cases:
            with self.subTest(case=name):
                self.assertEqual(POLICY.fidelity_sites({"rust/x.rs": source}), set())
                with tempfile.TemporaryDirectory() as directory:
                    root = Path(directory)
                    initialize(root, {"rust/x.rs": "pub fn seed() {}\n"})
                    base = git("rev-parse", "HEAD", cwd=root).strip()
                    (root / "rust/x.rs").write_text("pub fn seed() {}\n" + source)
                    head = commit(root)
                    status, shown = ExpectFoldTests.policy(
                        root, base, ("/impl", [], [], head)
                    )
                    self.assertEqual(status, 1, shown)
                    self.assertIn("new suppression:", shown)

    def test_attribute_scopes_name_the_next_item_past_comments(self) -> None:
        text = """#![allow(dead_code)]
#[first]
// between
#[second] /* and */ #[third]
fn one() { #[inner] let x = 1; }
mod outer {
    impl Trait for Kind {
        #[cfg(test)]
        #[method]
        fn go(&self) {}
        #[trailing]
    }
    struct Named { #[field] a: u8 }
}
make! { #[inside_a_macro] fn hidden() {} }
"""
        found = POLICY.attribute_scopes("rust/a.rs", text)
        lines = text.splitlines()
        self.assertEqual(
            {
                lines[row][column:].split("]")[0]: at
                for (row, column), at in found.items()
            },
            {
                "#[first": "fn one",
                "#[second": "fn one",
                "#[third": "fn one",
                "#[inner": "module",
                "#[cfg(test)": "mod outer > impl Trait for Kind > fn go",
                "#[method": "mod outer > impl Trait for Kind > fn go",
                "#[field": "mod outer > struct Named > field a",
            },
        )

    def test_changed_exempt_unsafe_reports_branch_edits_only(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            initialize(root, {"rust/x.rs": self.EXEMPT})
            base = git("rev-parse", "HEAD", cwd=root).strip()
            same = self.run_cli(root, base, base)
            self.assertEqual(same.returncode, 0, same.stderr)
            self.assertEqual(json.loads(same.stdout), [])

            # Comment-only edit returns [].
            reworded = self.EXEMPT.replace(
                "the caller's live record.", "the module contract."
            ).replace(self.REASON, 'reason = "reworded reason"')
            (root / "rust/x.rs").write_text(reworded)
            comment_head = commit(root)
            done = self.run_cli(root, base, comment_head)
            self.assertEqual(done.returncode, 0, done.stderr)
            self.assertEqual(json.loads(done.stdout), [])

            # Branch commit modifying body IS reported; reverting returns [].
            modified = self.EXEMPT.replace("unsafe { *p }", "unsafe { *p.add(1) }")
            (root / "rust/x.rs").write_text(modified)
            changed_head = commit(root)
            done = self.run_cli(root, base, changed_head)
            self.assertEqual(done.returncode, 0, done.stderr)
            self.assertEqual(json.loads(done.stdout), [self.SITE])

            (root / "rust/x.rs").write_text(self.EXEMPT)
            reverted_head = commit(root)
            done = self.run_cli(root, base, reverted_head)
            self.assertEqual(done.returncode, 0, done.stderr)
            self.assertEqual(json.loads(done.stdout), [])

            # Branch commit adding a new exempt item IS reported.
            (root / "rust/x.rs").write_text(self.EXEMPT + self.OTHER)
            added_head = commit(root)
            done = self.run_cli(root, base, added_head)
            self.assertEqual(done.returncode, 0, done.stderr)
            self.assertEqual(
                json.loads(done.stdout), ["rust/x.rs | fn other | allow unsafe_code"]
            )

            # Non-ancestor and missing commits exit non-zero with stderr message.
            for bad_before, bad_after in (
                (added_head, base),
                ("0" * 40, base),
                (base, "no-such-ref"),
            ):
                with self.subTest(before=bad_before, after=bad_after):
                    done = self.run_cli(root, bad_before, bad_after)
                    self.assertNotEqual(done.returncode, 0)
                    self.assertTrue(done.stderr.strip())

    def test_changed_exempt_unsafe_skips_clean_base_merges_and_flags_conflicts(
        self,
    ) -> None:
        base_only = self.OTHER.replace("other", "from_base")
        branch_only = self.OTHER.replace("other", "from_branch")
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            initialize(
                root,
                {
                    "rust/x.rs": self.EXEMPT,
                    "rust/shared.rs": "pub fn shared() {}\n",
                },
            )
            fork = git("rev-parse", "HEAD", cwd=root).strip()

            # Base adds a new file verbatim and another item in rust/shared.rs.
            (root / "rust/base_file.rs").write_text(base_only)
            (root / "rust/shared.rs").write_text("pub fn shared() {}\n" + base_only)
            git("add", "rust/base_file.rs", "rust/shared.rs", cwd=root)
            base_tip = commit(root)

            # Branch adds its own item in rust/shared.rs.
            git("checkout", "-q", "-b", "branch", fork, cwd=root)
            (root / "rust/shared.rs").write_text(branch_only + "pub fn shared() {}\n")
            branch_before = commit(root)

            # Merge base into branch cleanly: base_file.rs matches p2 verbatim,
            # and from_base in shared.rs matches p2's item verbatim.
            git(
                "-c",
                "user.name=test",
                "-c",
                "user.email=test@example.invalid",
                "merge",
                "-q",
                "--no-ff",
                "--no-commit",
                base_tip,
                cwd=root,
            )
            (root / "rust/base_file.rs").write_text(base_only)
            (root / "rust/shared.rs").write_text(
                branch_only + "pub fn shared() {}\n" + base_only
            )
            clean_merge = commit(root)
            done = self.run_cli(root, branch_before, clean_merge)
            self.assertEqual(done.returncode, 0, done.stderr)
            self.assertEqual(json.loads(done.stdout), [])

            # A merge whose conflict resolution edits an exempt item body
            # (differing from both p1 and p2) IS reported.
            git("checkout", "-q", "-b", "conflict", branch_before, cwd=root)
            git(
                "-c",
                "user.name=test",
                "-c",
                "user.email=test@example.invalid",
                "merge",
                "-q",
                "--no-ff",
                "--no-commit",
                base_tip,
                cwd=root,
            )
            resolved = base_only.replace("unsafe { *p }", "unsafe { *p.add(2) }")
            (root / "rust/base_file.rs").write_text(base_only)
            (root / "rust/shared.rs").write_text(
                branch_only + "pub fn shared() {}\n" + resolved
            )
            conflict_merge = commit(root)
            done = self.run_cli(root, branch_before, conflict_merge)
            self.assertEqual(done.returncode, 0, done.stderr)
            self.assertEqual(
                json.loads(done.stdout),
                ["rust/shared.rs | fn from_base | allow unsafe_code"],
            )

    def test_changed_exempt_unsafe_catches_body_edit_before_allow_to_expect_conversion(
        self,
    ) -> None:
        """A body edit on `#[allow(unsafe_code)]` followed by a separate conversion to
        reasoned `#[expect(unsafe_code)]` is still reported (PR #1297 review)."""
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            git("init", "-q", "-b", "main", cwd=root)
            (root / "rust").mkdir()
            source = root / "rust/x.rs"
            source.write_text(
                '#[allow(unsafe_code, reason = "raw ptr")]\n'
                "pub unsafe fn f(p: *const u8) -> u8 {\n"
                "    unsafe { *p }\n"
                "}\n"
            )
            git("add", "rust/x.rs", cwd=root)
            before = commit(root)
            source.write_text(
                '#[allow(unsafe_code, reason = "raw ptr")]\n'
                "pub unsafe fn f(p: *const u8) -> u8 {\n"
                "    unsafe { *p.add(1) }\n"
                "}\n"
            )
            commit(root)
            source.write_text(
                '#[expect(unsafe_code, reason = "raw ptr")]\n'
                "pub unsafe fn f(p: *const u8) -> u8 {\n"
                "    unsafe { *p.add(1) }\n"
                "}\n"
            )
            converted = commit(root)
            done = self.run_cli(root, before, converted)
            self.assertEqual(done.returncode, 0, done.stderr)
            self.assertEqual(
                json.loads(done.stdout),
                ["rust/x.rs | fn f | allow unsafe_code"],
            )


class RetiredThresholdTests(unittest.TestCase):
    def test_only_the_three_retired_thresholds_may_be_removed(self) -> None:
        for key, before in (
            ("too-many-lines-threshold", 100),
            ("cognitive-complexity-threshold", 25),
            ("excessive-nesting-threshold", 5),
        ):
            self.assertTrue(POLICY.permitted_change(key, before, None))
            self.assertFalse(POLICY.permitted_change(key, before, before + 1))
        for key, before in (("too-many-arguments-threshold", 7), ("max-args", 5)):
            self.assertFalse(POLICY.permitted_change(key, before, None))

    def test_disallowed_macros_may_only_grow(self) -> None:
        key, macros = "disallowed-macros", ["std::assert", "std::panic"]
        self.assertTrue(POLICY.permitted_change(key, None, macros))
        self.assertTrue(POLICY.permitted_change(key, macros[:1], macros))
        self.assertFalse(POLICY.permitted_change(key, macros, macros[:1]))
        self.assertFalse(POLICY.permitted_change(key, macros, None))

    def test_only_the_original_names_lint_may_be_switched_off(self) -> None:
        for key, allowed in (("non_upper_case_globals", True), ("missing_docs", False)):
            self.assertEqual(POLICY.permitted_change(key, None, "allow"), allowed)
        key = "non_upper_case_globals"
        self.assertFalse(POLICY.permitted_change(key, "warn", "allow"))

    def test_the_toolchain_may_only_move_to_a_newer_release(self) -> None:
        for before, after, allowed in (
            ("1.99.0", "1.100.0", True),
            ("1.99.0", "1.98.0", False),
            ("1.99.0", "nightly", False),
            ("1.99.0", None, False),
        ):
            with self.subTest(after=after):
                self.assertEqual(
                    POLICY.permitted_change("channel", before, after), allowed
                )

    def test_a_new_crate_may_adopt_the_workspace_lints(self) -> None:
        self.assertFalse(
            POLICY.config_errors(
                {"lints": {}}, {"lints": {"workspace": True}}, "new/Cargo.toml"
            )
        )
        self.assertTrue(
            POLICY.config_errors(
                {"lints": {"workspace": True}}, {"lints": {}}, "old/Cargo.toml"
            )
        )
        self.assertTrue(
            POLICY.config_errors(
                {"lints": {}}, {"lints": {"workspace": False}}, "new/Cargo.toml"
            )
        )

    def test_table_style_rust_lint_entries_permit_tightening_only(self) -> None:
        self.assertFalse(
            POLICY.config_errors(
                {"workspace": {"lints": {"clippy": {"all": "warn"}}}},
                {
                    "workspace": {
                        "lints": {
                            "clippy": {
                                "all": {"level": "warn", "priority": -1},
                                "cargo": {"level": "warn", "priority": -1},
                            }
                        }
                    }
                },
                "Cargo.toml",
            )
        )
        self.assertTrue(
            POLICY.config_errors(
                {"workspace": {"lints": {"clippy": {"all": "warn"}}}},
                {
                    "workspace": {
                        "lints": {"clippy": {"all": {"level": "allow", "priority": -1}}}
                    }
                },
                "Cargo.toml",
            )
        )


class OrdinaryRustTests(unittest.TestCase):
    def test_debt_collection_repeats_the_gate_clippy_command(self) -> None:
        """Cargo replays the gate's run only for the same command, build
        directory and configuration; a second check of the crate costs a pass."""
        import migration

        gate = migration.clippy_command()
        for lint in LINT.CLIPPY:
            expected = lint if lint in migration.RUSTC_DEBT_LINTS else "clippy::" + lint
            self.assertIn(expected, gate)
        self.assertEqual(gate[gate.index("--") + 1 :][:2], ["-D", "warnings"])
        calls = []

        def run(command: list[str], **options: object) -> object:
            calls.append((command, options))
            return subprocess.CompletedProcess(command, 0, "", "")

        with (
            patch.object(LINT.subprocess, "run", run),
            patch.object(
                LINT.subprocess, "check_output", lambda *a, **k: "rustc 1.99.0"
            ),
        ):
            LINT.collect("clippy", migration.ROOT)
        # The second replays only the non-test library unit (#891).
        ((command, options), (library, _)) = calls
        self.assertEqual(command, migration.clippy_command("--message-format=json"))
        self.assertEqual(
            library,
            migration.clippy_command("--message-format=json", targets="--lib"),
        )
        self.assertEqual(
            [part for part in command if part != "--message-format=json"], gate
        )
        env = options["env"]
        assert isinstance(env, dict)
        self.assertEqual(env["CARGO_TARGET_DIR"], str(migration.CARGO_TARGET_DIR))
        self.assertEqual(
            env["CLIPPY_CONF_DIR"], migration.environment()["CLIPPY_CONF_DIR"]
        )

    def test_a_failed_clippy_gate_shows_errors_without_debt_warnings(self) -> None:
        import migration

        log = (
            "    Checking x v0.1.0 (/x)\n"
            "warning: this function has too many arguments (8/7)\n  --> a.rs:1:1\n\n"
            "warning: `x` (lib) generated 1 warning\n"
            "error: equal expressions as operands to `==`\n  --> b.rs:2:2\n"
            "1 | true == true\n\n"
            "error: could not compile `x` (lib test) due to 1 previous error\n"
        )
        shown = migration.failure_output("rust-clippy", log)
        self.assertEqual(
            shown,
            "    Checking x v0.1.0 (/x)\n"
            "error: equal expressions as operands to `==`\n  --> b.rs:2:2\n"
            "1 | true == true\n\n"
            "error: could not compile `x` (lib test) due to 1 previous error\n",
        )
        self.assertEqual(migration.failure_output("rust-check", log), log)
        # Every header form starts a diagnostic: with a code, a lint path, or neither.
        for header in ("error[E0425]: ", "error: ", "error[clippy::eq_op]: "):
            coded = (
                "warning[W1]: debt\n  --> a.rs:1:1\n" + header + "cause\n  --> b.rs\n"
            )
            self.assertEqual(
                migration.failure_output("rust-clippy", coded),
                header + "cause\n  --> b.rs\n",
            )

    def rust_checks(self) -> dict[str, list[str]]:
        """Each command `migration.py rust-checks` runs, by step name."""
        import migration

        ran: dict[str, list[str]] = {}

        def run(
            name: str, command: Sequence[str | Path], cwd: Path = migration.ROOT
        ) -> Path:
            ran[name] = [str(part) for part in command]
            return cwd

        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            execution = migration.Execution(
                args=argparse.Namespace(),
                simulate_args=[],
                report={},
                evidence=root,
                builds={},
                cache_executable=None,
                instruction_mode=False,
                run=run,
                select_role=lambda role: {},
                choose_jobs=lambda: None,
            )
            with patch.object(migration, "COMMON_LOCAL", root):
                migration.command_rust_checks(execution)
        return ran

    def test_four_rust_checks_fail_on_distinct_seeded_violations(self) -> None:
        import migration

        env = migration.environment()
        env["RUSTUP_TOOLCHAIN"] = "1.99.0"
        commands = self.rust_checks()
        # Clippy checks the test targets; compiling them here too only repeats it.
        self.assertNotIn("--all-targets", commands["rust-check"])
        cases = [
            ("rust-fmt", "pub fn x( )->i32{1}\n", "Diff in"),
            (
                "rust-check",
                "pub fn x() { missing(); }\n",
                "cannot find function `missing`",
            ),
            (
                "rust-check",
                '#[cfg(not(feature = "native-test-support"))]\npub fn x() { missing(); }\n',
                "cannot find function `missing`",
            ),
            (
                "rust-clippy",
                "pub fn x() -> bool { true == true }\n",
                "equal expressions",
            ),
            (
                "rust-clippy",
                '#[cfg(feature = "native-test-support")]\npub fn x() -> u8 { "x" }\n',
                "mismatched types",
            ),
            (
                "rust-tests",
                '#[test]\nfn failure() { panic!("seeded"); }\n',
                "seeded",
            ),
            (
                "rust-tests",
                '#[cfg(not(feature = "native-test-support"))]\n#[test]\nfn failure() { missing(); }\n',
                "cannot find function `missing`",
            ),
        ]
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "src").mkdir()
            (root / "Cargo.toml").write_text(
                '[package]\nname="openttd-kernels"\nversion="0.1.0"\nedition="2024"\n'
                "[features]\nnative-test-support = []\n"
            )
            (root / "src/lib.rs").write_text("")
            lock = subprocess.run(
                ["cargo", "generate-lockfile", "--offline"],
                cwd=root,
                env=env,
                capture_output=True,
            )
            self.assertEqual(lock.returncode, 0, lock.stderr.decode())
            for name, source, expected in cases:
                (root / "src/lib.rs").write_text(source)
                result = subprocess.run(
                    commands[name], cwd=root, env=env, capture_output=True
                )
                self.assertNotEqual(result.returncode, 0, name)
                self.assertIn(expected, (result.stdout + result.stderr).decode())
            (root / "migration/lints").mkdir(parents=True)
            (root / "migration/lints/clippy.toml").write_text(
                "too-many-arguments-threshold = 7\n"
            )
            (root / "src/lib.rs").write_text(
                "#![allow(clippy::all)]\n#[allow(clippy::too_many_arguments)]\npub fn many(a:i32,b:i32,c:i32,d:i32,e:i32,f:i32,g:i32,h:i32) { let _ = (a,b,c,d,e,f,g,h); }"
            )
            raw, _ = LINT.collect("clippy", root)
            self.assertIn("too_many_arguments", raw)
            # A Clippy error stops the collection and is shown as rust-checks
            # shows it, not as a count of debt.
            (root / "src/lib.rs").write_text("pub fn x() -> bool { true == true }\n")
            with self.assertRaisesRegex(ValueError, "equal expressions"):
                LINT.collect("clippy", root)
            # Cargo prints the library's warning summary directly above the test
            # target's error, with no blank line: the error must survive.
            # A lint error has no code; a compiler error has one (`error[E0425]`).
            for body, header, cause in (
                ("bool { true == true }", "error: ", "equal expressions"),
                ("i32 { missing }", "error[E0425]: ", "cannot find value"),
            ):
                (root / "src/lib.rs").write_text(
                    "pub unsafe fn undocumented() {}\n"
                    f"#[cfg(test)]\npub fn bad() -> {body}\n"
                )
                result = subprocess.run(
                    migration.clippy_command("-j1"),
                    cwd=root,
                    env=env,
                    capture_output=True,
                    text=True,
                )
                self.assertNotEqual(result.returncode, 0)
                raw = result.stdout + result.stderr
                # Cargo checks the library and its test target in either order,
                # so the error may sit directly below a warning summary, or no
                # warning may print at all. Whatever the order, no error line
                # may be lost; the synthetic case pins the adjacency itself.
                errors = [line for line in raw.splitlines() if line.startswith("error")]
                self.assertTrue(any(line.startswith(header + cause) for line in errors))
                self.assertTrue(any("could not compile" in line for line in errors))
                shown = migration.failure_output("rust-clippy", raw).splitlines()
                for line in errors:
                    self.assertIn(line, shown)
                self.assertFalse([line for line in shown if line.startswith("warning")])
            (root / "tools").mkdir()
            (root / "tools/x.py").write_text(
                "def many(x):  # noqa: C901\n"
                + "".join(f"    if x == {i}:\n        return {i}\n" for i in range(12))
            )
            raw, _ = LINT.collect("ruff", root)
            self.assertIn("C901", raw)


class TrackedRecordTests(unittest.TestCase):
    # A merged carry record, which a later branch may repeat exactly.
    MERGED = {
        "kind": "carry",
        "tool": "clippy",
        "from": "old.rs:foo",
        "to": "new.rs:foo",
    }

    @contextlib.contextmanager
    def branch(self, files: Mapping[str, str]) -> Generator[tuple[Path, str]]:
        """A base commit holding a merged PR's records, then a branch with `files`."""
        merged = json.dumps([self.MERGED])
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            initialize(root, {"migration/cleanup-records/merged.json": merged})
            base = git("rev-parse", "HEAD", cwd=root).strip()
            git("checkout", "-qb", "tools/921-x", cwd=root)
            for path, text in files.items():
                (root / path).parent.mkdir(parents=True, exist_ok=True)
                (root / path).write_text(text)
            with (
                patch.object(cleanup_contract, "ROOT", root),
                patch.object(cleanup_contract, "git", partial(git, cwd=root)),
            ):
                yield root, base

    def test_only_records_the_change_adds_count(self) -> None:
        carry = {"kind": "carry", "tool": "rust", "from": "a", "to": "b"}
        own = "migration/cleanup-records/tools-921-x.json"
        merged = "migration/cleanup-records/merged.json"
        with self.branch({own: json.dumps([self.MERGED, carry])}) as (root, base):
            # The merged file is inert; this branch's identical claim counts.
            self.assertEqual(cleanup_contract.tracked(base), [self.MERGED, carry])
            # A changed file counts only the records it lacked at base.
            (root / merged).write_text(json.dumps([self.MERGED, dict(carry, to="c")]))
            self.assertEqual(
                cleanup_contract.tracked(base),
                [dict(carry, to="c"), self.MERGED, carry],
            )
            (root / merged).write_text(json.dumps([self.MERGED]))
            # Writing keeps this branch's records, adds new ones once and leaves
            # the merged PR's unchanged file in place (#1100).
            other = dict(carry, to="w")
            with contextlib.redirect_stdout(io.StringIO()):
                cleanup_contract.write([carry, other])
            self.assertEqual(
                sorted(p.name for p in (root / "migration/cleanup-records").iterdir()),
                ["merged.json", "tools-921-x.json"],
            )
            written = json.loads((root / own).read_text())
            self.assertEqual(written, [self.MERGED, carry, other])
            self.assertEqual(
                cleanup_contract.tracked(base), [self.MERGED, carry, other]
            )

    def test_retiring_deletes_only_files_unchanged_since_base(self) -> None:
        """The tools batch's `--retire-records`: a merged file goes; the branch's
        own file and a merged file the branch changed stay (#1100)."""
        carry = {"kind": "carry", "tool": "rust", "from": "a", "to": "b"}
        records = "migration/cleanup-records"
        own = f"{records}/tools-921-x.json"
        with self.branch({own: json.dumps([carry])}) as (root, base):
            # A second merged file, which the branch then changes.
            edited = root / records / "edited.json"
            edited.write_text(json.dumps([carry]))
            git("add", str(edited), cwd=root)
            base = commit(root)
            edited.write_text(json.dumps([carry, self.MERGED]))
            self.assertEqual(cleanup_contract.retire(base), [f"{records}/merged.json"])
            self.assertEqual(
                sorted(p.name for p in (root / records).iterdir()),
                ["edited.json", "tools-921-x.json"],
            )

    def test_same_item_never_reports_an_unreadable_file_as_changed(self) -> None:
        script = Path(__file__).with_name("lint-policy.py")
        site = "rust/absent.rs | impl Native | allow unsafe_code"
        done = subprocess.run(
            [sys.executable, str(script), "--same-item", site, "HEAD", "HEAD"],
            capture_output=True,
            text=True,
        )
        self.assertNotIn(done.returncode, (0, POLICY.ITEM_DIFFERS), done.stderr)
        # A read that fails after an earlier one succeeded is still an error.
        real = subprocess.check_output(["which", "git"], text=True).strip()
        with tempfile.TemporaryDirectory() as directory:
            shim = Path(directory) / "git"
            count = Path(directory) / "shows"
            env = {**os.environ, "PATH": f"{directory}{os.pathsep}{os.environ['PATH']}"}
            path = "rust/openttd-kernels/src/utf8.rs"
            present = next(
                site
                for site in POLICY.rust_suppressions(path, (REPO / path).read_text())
                if POLICY.rule_name(site) == "unsafe_code" and POLICY.item_scoped(site)
            )

            def same_item(failing_read: int) -> subprocess.CompletedProcess[str]:
                count.unlink(missing_ok=True)
                shim.write_text(
                    "#!/bin/sh\n"
                    f'if [ "$1" = show ]; then echo x >> {count}; '
                    f'[ "$(wc -l < {count})" -ge {failing_read} ] && exit 1; fi\n'
                    f'exec {real} "$@"\n'
                )
                shim.chmod(0o755)
                return subprocess.run(
                    [
                        sys.executable,
                        str(script),
                        "--same-item",
                        present,
                        "HEAD",
                        "HEAD",
                    ],
                    capture_output=True,
                    text=True,
                    env=env,
                )

            second = same_item(2)
            # Two reads answer the comparison: a third, failing read is never made,
            # so the equal item is equal (a reader that reads again would say 3).
            third = same_item(3)
        self.assertNotIn(second.returncode, (0, POLICY.ITEM_DIFFERS), second.stderr)
        self.assertEqual(third.returncode, 0, third.stderr)

    def test_a_committed_record_file_with_a_non_ascii_name_is_read(self) -> None:
        record = {"kind": "carry", "tool": "rust", "from": "a", "to": "b"}
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            initialize(root, {"README": "x\n"})
            base = git("rev-parse", "HEAD", cwd=root).strip()
            path = root / "migration/cleanup-records/t3-cleanup-café.json"
            path.parent.mkdir(parents=True)
            path.write_text(json.dumps([record]))
            git("add", "-A", cwd=root)
            head = commit(root)
            with (
                patch.object(cleanup_contract, "ROOT", root),
                patch.object(cleanup_contract, "git", partial(git, cwd=root)),
            ):
                self.assertEqual(cleanup_contract.records_between(base, head), [record])
                self.assertEqual(cleanup_contract.records_between(base), [record])

    def test_lint_policy_rejects_a_malformed_file_with_no_delta(self) -> None:
        path = "migration/cleanup-records/tools-921-x.json"
        with self.branch({path: "[[]]"}) as (root, base):
            output = io.StringIO()
            with (
                patch.object(POLICY, "ROOT", root),
                patch.object(POLICY, "git", partial(git, cwd=root)),
                patch.object(cleanup_contract, "ROOT", root),
                patch.object(cleanup_contract, "git", partial(git, cwd=root)),
                patch("sys.argv", ["lint-policy.py", "--base-ref", base]),
                contextlib.redirect_stdout(output),
                self.assertRaises(SystemExit) as stop,
            ):
                cleanup_contract.run(POLICY.main)
            self.assertEqual(stop.exception.code, 1)
            self.assertEqual(
                output.getvalue(),
                f"cleanup records: {path} record 1: a record must be a JSON object\n",
            )

    def test_malformed_records_fail_in_one_line_naming_record_and_field(self) -> None:
        path = "migration/cleanup-records/tools-921-x.json"
        growth = {"kind": "growth", "counter": "tools_cpp", "added": {"t.cpp": 1}}
        for text, message in (
            ("[] []", f"{path}: invalid JSON at line 1: Extra data"),
            ("{}", f"{path}: the file must hold a JSON list of records"),
            ("[[]]", f"{path} record 1: a record must be a JSON object"),
            ('[{"kind": "carry"}]', f"{path} record 1: field tool must be text"),
            (
                json.dumps([self.MERGED, {"kind": "contract"}]),
                f"{path} record 2: field kind must be one of",
            ),
            (
                json.dumps([dict(growth, added={"t.cpp": "1"})]),
                f"{path} record 1: field added must be counts",
            ),
            (
                json.dumps([dict(growth, reason="r", retiring_owner="o")]),
                f"{path} record 1: field existing_alternatives must be text",
            ),
        ):
            with self.subTest(text=text), self.branch({path: text}) as (_, base):
                output = io.StringIO()
                with (
                    contextlib.redirect_stdout(output),
                    self.assertRaises(SystemExit) as stop,
                ):
                    cleanup_contract.run(lambda: len(cleanup_contract.tracked(base)))
                self.assertEqual(stop.exception.code, 1)
                self.assertEqual(len(output.getvalue().splitlines()), 1)
                self.assertTrue(
                    output.getvalue().startswith(f"cleanup records: {message}")
                )

    def test_malformed_acceptance_comment_names_its_block(self) -> None:
        proposal = {"kind": "carry"}
        signed = "Agent: /review | Model: test | Reasoning effort: high\n"
        for block, message in (
            ('{"head": "h"} {}', "comment 1 by /review block 1: invalid JSON"),
            ('{"head": "' + "a" * 40 + '", "accept": {}}', "block 1: field accept"),
            ('{"head": 1, "accept": []}', "comment 1 by /review block 1: field"),
            ('{"head": "h", "accept": []}', "head a full 40-digit SHA"),
            ('{"head": "", "accept": [{"kind": "carry"}]}', "40-digit SHA"),
        ):
            comment = signed + "```cleanup-acceptance\n" + block + "\n```"
            with (
                self.subTest(block=block),
                self.assertRaisesRegex(cleanup_contract.ContractError, message),
            ):
                reviewed(proposal, [comment], "/impl", "h")
        # A block that accepts nothing, such as a quoted proposal, is no acceptance.
        quoted = signed + "```cleanup-acceptance\n{}\n```"
        self.assertFalse(reviewed(proposal, [quoted], "/impl", "h"))

    def test_moved_suppression_passes_after_one_write(self) -> None:
        source = "#[allow(clippy::inline_always)]\n#[inline(always)]\nfn f() {}\n"
        with self.branch({}) as (root, _):
            (root / "rust").mkdir()
            (root / "rust/a.rs").write_text(source)
            git("add", "-A", cwd=root)
            commit(root)
            base = git("rev-parse", "HEAD", cwd=root).strip()
            (root / "rust/a.rs").rename(root / "rust/b.rs")
            git("add", "-A", cwd=root)

            def policy(*flags: str) -> tuple[int, str]:
                output = io.StringIO()
                with (
                    patch.object(POLICY, "ROOT", root),
                    patch.object(POLICY, "git", partial(git, cwd=root)),
                    patch.object(cleanup_contract, "ROOT", root),
                    patch.object(cleanup_contract, "git", partial(git, cwd=root)),
                    patch("sys.argv", ["lint-policy.py", "--base-ref", base, *flags]),
                    contextlib.redirect_stdout(output),
                ):
                    return POLICY.main(), output.getvalue()

            status, shown = policy()
            self.assertEqual(status, 1)
            self.assertIn("ready carry: ", shown)
            self.assertEqual(policy("--write")[0], 0)
            self.assertEqual(policy()[0], 0)
            records = json.loads(
                (root / "migration/cleanup-records/tools-921-x.json").read_text()
            )
            self.assertEqual(
                [(r["from"], r["to"]) for r in records],
                [
                    (
                        "rust/a.rs | fn f | allow clippy::inline_always",
                        "rust/b.rs | fn f | allow clippy::inline_always",
                    )
                ],
            )

    def test_growth_awaiting_acceptance_fails_only_in_the_merge_group(self) -> None:
        delta = {"counter": "tools_cpp", "old": 1, "new": 2, "added": {"t.cpp": 1}}
        proposal = dict(
            delta,
            kind="growth",
            reason="r",
            existing_alternatives="none",
            retiring_owner="o",
            retirement_condition="c",
        )
        for proposals, comments, event, failed, shown in (
            ([proposal], [], "pull_request", False, "pending review: growth tools_cpp"),
            ([proposal], [], "workflow_dispatch", False, "pending review: growth"),
            ([proposal], [], "merge_group", True, "lacks its reviewer's acceptance"),
            ([], [], "pull_request", True, "has no proposal in the cleanup records"),
            (
                [proposal],
                [acceptance_comment("a" * 40, proposal)],
                "merge_group",
                False,
                '"accepted_at": "h"',
            ),
        ):
            output = io.StringIO()
            with self.subTest(event=event), contextlib.redirect_stdout(output):
                contract = ("/impl", proposals, comments, "h")
                self.assertEqual(GROWTH.unaccepted([delta], contract, event), failed)
                self.assertIn(shown, output.getvalue())


if __name__ == "__main__":
    unittest.main()
