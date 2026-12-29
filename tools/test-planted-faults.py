#!/usr/bin/env python3
"""Check where the fault planter puts its faults, and what it leaves alone."""

import argparse
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import planted_faults as pf
from rust_syntax import PARSER, parser_input

CODE = """
const LIMIT: u32 = 3 + 4;
#[cfg(test)]
mod tests { fn t() { if a < b { drop_it(); } } }
const fn fixed(a: u32) -> bool { a < 5 }
fn body(v: &mut V, a: u32, b: u32) -> u32 {
    let late;
    if a < b { late = 1; } else { late = 2; }
    if v.ready() && a == 7 { v.step(late); }
    if let Some(x) = v.next() { v.count += 1; }
    v.table(&(b + 9));
    a + 15
}
"""


def planted() -> set[tuple[str, str]]:
    root = PARSER.parse(parser_input(CODE)).root_node
    sites = pf.file_sites("rust/openttd-kernels/src/x.rs", CODE.encode(), root)
    return {(site.kind, site.original) for site in sites}


class SiteTests(unittest.TestCase):
    def test_each_kind_is_found_where_a_port_can_go_wrong(self) -> None:
        self.assertEqual(
            planted(),
            {
                ("condition", "a < b"),
                ("bound", "a < b"),
                ("condition", "v.ready() && a == 7"),
                ("operand", "v.ready() && a == 7"),
                ("constant", "7"),
                ("constant", "15"),
                ("statement", "v.step(late);"),
                ("statement", "v.count += 1;"),
                ("statement", "v.table(&(b + 9));"),
            },
        )

    def test_a_replacement_keeps_the_right_meaning_and_names_the_switch(self) -> None:
        root = PARSER.parse(parser_input(CODE)).root_node
        sites = pf.file_sites("rust/openttd-kernels/src/x.rs", CODE.encode(), root)
        texts = {(s.kind, s.original): s.text for s in sites}
        self.assertEqual(
            texts["bound", "a < b"],
            "(if @ON@ { (a) <= (b) } else { (a) < (b) })",
        )
        self.assertEqual(texts["condition", "a < b"], "((a < b) != @ON@)")
        self.assertEqual(
            texts["statement", "v.count += 1;"], "if !@ON@ { v.count += 1; }"
        )

    def test_a_constant_stays_within_its_type(self) -> None:
        for literal, wrong in (
            ("7", "8"),
            ("0x0F", "14"),
            ("255u8", "254u8"),
            ("1", "2"),
            ("0", "1"),
        ):
            self.assertEqual(pf.raised(literal), wrong)
        self.assertIsNone(pf.raised("1.5"))

    def test_chosen_sites_never_overlap(self) -> None:
        root = PARSER.parse(parser_input(CODE)).root_node
        sites = list(
            pf.file_sites("rust/openttd-kernels/src/x.rs", CODE.encode(), root)
        )
        for seed in range(20):
            chosen = sorted(pf.disjoint(sites, 99, seed), key=lambda s: s.start)
            for first, second in zip(chosen, chosen[1:], strict=False):
                self.assertLessEqual(first.end, second.start)

    def test_results_belong_to_one_planting_and_suite(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            args = argparse.Namespace(bundle=root / "bundle", out=root / "out")
            args.bundle.mkdir()
            manifest = args.bundle / pf.MANIFEST
            manifest.write_text('{"seed": 1}')
            (pf.results(args) / "verdicts.jsonl").write_text("")
            self.assertEqual(pf.results(args), args.out.resolve())
            with (
                mock.patch.object(pf, "comparison", return_value="a changed scenario"),
                self.assertRaisesRegex(SystemExit, "another planting or suite"),
            ):
                pf.results(args)
            manifest.write_text('{"seed": 2}')
            with self.assertRaisesRegex(SystemExit, "another planting"):
                pf.results(args)
            # Results from before they were stamped could be of any planting.
            (args.out / "inputs").unlink()
            with self.assertRaisesRegex(SystemExit, "another planting"):
                pf.results(args)

    def test_a_changed_input_of_a_scenario_is_another_suite(self) -> None:
        cases = (
            "rust/openttd-kernels/src/address/cases.txt"  # Read by `content-protocol`.
        )
        self.assertTrue((pf.ROOT / cases).is_file())
        with (
            tempfile.TemporaryDirectory() as directory,
            mock.patch.object(pf, "ROOT", Path(directory)),
        ):
            subprocess.run(["git", "init", "-q"], cwd=pf.ROOT, check=True)
            suites = [pf.comparison()]
            for name in ("tools/simulation/worlds.py", cases, "migration/saves/a.sav"):
                for text in ("one", "another"):
                    (pf.ROOT / name).parent.mkdir(parents=True, exist_ok=True)
                    (pf.ROOT / name).write_text(text)
                    suites.append(pf.comparison())
            self.assertEqual(len(set(suites)), len(suites))
            (pf.ROOT / "docs").mkdir()
            (pf.ROOT / "docs/porting.md").write_text("prose")
            self.assertEqual(pf.comparison(), suites[-1])


if __name__ == "__main__":
    unittest.main()
