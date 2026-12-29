#!/usr/bin/env python3
"""Check where the fault planter puts its faults, its runtime, cache, and reporting."""

import argparse
import concurrent.futures
import contextlib
import io
import json
import stat
import subprocess
import tempfile
import unittest
from collections.abc import Callable
from pathlib import Path
from typing import Literal
from unittest import mock

import planted_faults as pf
from rust_syntax import PARSER, parser_input
from simulation import clocks, drivers, game, scenario_runner, sprite_cache
from simulation.models import Executed, Plan, Run, Scenario

import migration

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


def parse_sites(
    code: str, path: str = "rust/openttd-kernels/src/x.rs"
) -> list[pf.Site]:
    root = PARSER.parse(parser_input(code)).root_node
    return list(pf.file_sites(path, code.encode(), root))


def planted(code: str = CODE) -> set[tuple[str, str]]:
    return {(site.kind, site.original) for site in parse_sites(code)}


def make_bundle(root: Path, *, manifest: str = '{"seed": 1, "sites": {}}') -> Path:
    bundle = root / "bundle"
    (bundle / "candidate-runtime").mkdir(parents=True, exist_ok=True)
    (bundle / "reference-runtime").mkdir(parents=True, exist_ok=True)
    (bundle / "gui-input").mkdir(parents=True, exist_ok=True)
    (bundle / pf.MANIFEST).write_text(manifest)
    (bundle / "candidate-runtime/openttd-rust").write_bytes(b"candidate-bin-v1")
    (bundle / "reference-runtime/openttd").write_bytes(b"reference-bin-v1")
    (bundle / "gui-input/libopenttd_gui_input.so").write_bytes(b"gui-input-v1")
    for role in ("candidate", "reference"):
        for kind in pf.expected_adapters():
            adapter = bundle / f"{role}-runtime" / kind / f"openttd-{kind}"
            adapter.parent.mkdir(parents=True, exist_ok=True)
            adapter.write_bytes(f"{role}-{kind}-v1".encode())
    return bundle


def make_plan(
    folder: Path,
    command: list[str],
    *,
    build: Path,
    env: dict[str, str] | None = None,
) -> Plan:
    return {
        "dir": folder,
        "command": command,
        "env": env if env is not None else {},
        "build": build,
        "timeout": 60,
        "isolate": False,
        "instructions": None,
        "native_threads": False,
    }


class InlinePool:
    """Synchronous stand-in for `ProcessPoolExecutor` in unit tests."""

    def __enter__(self) -> "InlinePool":
        return self

    def __exit__(self, *_exc: object) -> None:
        return None

    def submit(
        self,
        fn: Callable[[str, str, dict[str, str], int], pf.Verdict],
        name: str,
        label: str,
        extra: dict[str, str],
        limit: int,
    ) -> concurrent.futures.Future[pf.Verdict]:
        future: concurrent.futures.Future[pf.Verdict] = concurrent.futures.Future()
        try:
            future.set_result(fn(name, label, extra, limit))
        except BaseException as exc:
            future.set_exception(exc)
        return future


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
        texts = {(s.kind, s.original): s.text for s in parse_sites(CODE)}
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
        sites = parse_sites(CODE)
        for seed in range(20):
            chosen = sorted(pf.disjoint(sites, 99, seed), key=lambda s: s.start)
            for first, second in zip(chosen, chosen[1:], strict=False):
                self.assertLessEqual(first.end, second.start)

    def test_cfg_keeps_production_code_and_skips_only_test_or_inactive_items(
        self,
    ) -> None:
        code = """
        #[cfg(unix)]
        mod unix_paths {
            pub fn open(n: u32) -> bool { if n < 10 { ping(); } n < 10 }
        }
        #[cfg(not(test))]
        fn prod_only(n: u32) { if n > 2 { work(); } }
        #[cfg(feature = "zlib")]
        fn zlib_only(n: u32) { if n > 3 { inflate(); } }
        #[cfg(any(feature = "lzo", test))]
        fn lzo_prod(n: u32) { if n > 4 { decode(); } }
        /// Doc mentioning #[cfg(test)] must not hide production code.
        fn doc_commented(n: u32) { if n > 5 { live(); } }
        #[cfg(test)]
        /* block comment between attr and item */
        mod block_commented_tests {
            fn skipped() { if x < 1 { nope(); } }
        }
        #[cfg(any(test, feature = "test-kit"))]
        mod test_kit_helper {
            fn skipped() { if x < 2 { nope(); } }
        }
        #[cfg(all(test, target_os = "linux"))]
        fn linux_test() { if x < 3 { nope(); } }
        #[test]
        fn unit_test() { if x < 4 { nope(); } }
        #[cfg(windows)]
        fn win_only() { if x < 5 { nope(); } }
        """
        functions = {site.function for site in parse_sites(code)}
        self.assertEqual(
            functions, {"open", "prod_only", "zlib_only", "lzo_prod", "doc_commented"}
        )

    def test_fileio_paths_unix_module_has_planted_sites(self) -> None:
        rel = "rust/openttd-kernels/src/fileio_func/paths.rs"
        source = (pf.ROOT / rel).read_bytes()
        root = PARSER.parse(parser_input(source.decode())).root_node
        unix_sites = [
            s for s in pf.file_sites(rel, source, root) if 98 <= s.line <= 413
        ]
        self.assertGreater(len(unix_sites), 20)

    def test_witness_and_test_fixture_code_are_excluded(self) -> None:
        code = """
        fn hit(branch: Witness) {
            crate::witness::hit(crate::witness::LANDSCAPE + branch as usize);
        }
        fn witness_search(flag: bool) {
            if flag { witness::hit(witness::RAIL_FOUND); }
        }
        mod testing {
            fn helper() { if a < 1 { fake(); } }
        }
        mod fixture {
            fn setup() { if b < 2 { mock(); } }
        }
        fn real_logic(bay_nr: u32, cost: u32) {
            crate::witness::hit(if bay_nr == 0 { A } else { B });
            witness::hit(X);
            w::hit(w::Y);
            w::add(w::Z, u64::from(cost > 5));
            crate::ground::hit(crate::ground::Witness::HalfRail);
            hit(Witness::SnowStart);
            if crate::witness::enabled() {
                if cost < 9 { crate::witness::hit(W); }
            }
            if cost < 7 { real_step(); }
        }
        """
        sites = parse_sites(code, "rust/openttd-kernels/src/ground.rs")
        self.assertEqual({s.function for s in sites}, {"real_logic"})
        self.assertEqual(
            {(s.kind, s.original) for s in sites},
            {
                ("condition", "cost < 7"),
                ("bound", "cost < 7"),
                ("constant", "7"),
                ("statement", "real_step();"),
            },
        )
        for skipped in (
            "fileio_func/fixture.rs",
            "viewport/testing.rs",
            "witness.rs",
            "tests.rs",
        ):
            self.assertIsNotNone(pf.SKIPPED_FILES.search(skipped), skipped)
        self.assertIsNone(pf.SKIPPED_FILES.search("ground.rs"))

    def test_multiline_bound_preserves_line_count_and_skips_uncollapsible(self) -> None:
        code = """fn check(a: u32, b: u32) -> bool {
    let ok = a
        .wrapping_add(1)
        <= b
            .wrapping_add(2);
    let commented = (a // inline comment inside operand stops flattening
        + 1)
        < b;
    ok && commented
}
"""
        sites = parse_sites(code)
        bounds = [s for s in sites if s.kind == "bound"]
        self.assertEqual(len(bounds), 1)
        bound = bounds[0]
        self.assertIn("wrapping_add(1)", bound.original)
        self.assertLessEqual(bound.text.count("\n"), bound.original.count("\n"))

        with tempfile.TemporaryDirectory() as directory:
            tree = Path(directory)
            target = tree / "rust/openttd-kernels/src/x.rs"
            target.parent.mkdir(parents=True)
            target.write_text(code)
            core_lib = tree / pf.LIB_FILE
            core_lib.parent.mkdir(parents=True)
            core_lib.write_text(pf.LIB_ANCHOR)

            def fake_git(_tree: Path, name: str) -> bytes:
                return (
                    code.encode()
                    if name == "rust/openttd-kernels/src/x.rs"
                    else pf.LIB_ANCHOR.encode()
                )

            with mock.patch.object(pf, "git_text", side_effect=fake_git):
                pf.write(tree, [bound], set())
            rewritten = target.read_text()
            self.assertEqual(rewritten.count("\n"), code.count("\n"))
            self.assertIn("openttd_core::planted::on(1)", rewritten)
            self.assertIn("pub mod planted;", core_lib.read_text())

            # Missing anchor must fail loudly instead of silently skipping `pub mod planted;`.
            with (
                mock.patch.object(
                    pf,
                    "git_text",
                    side_effect=lambda _t, n: (
                        code.encode() if n.endswith("x.rs") else b"// no forbid here\n"
                    ),
                ),
                self.assertRaisesRegex(RuntimeError, "inject"),
            ):
                pf.write(tree, [bound], set())


class CacheTests(unittest.TestCase):
    def test_original_key_hits_across_fault_labels_and_checks_env_and_build(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            games = root / "games"
            shared = root / "shared"
            shared.mkdir()
            preload = shared / "libpreload.so"
            preload.write_bytes(b"preload-bytes")
            build_a = root / "bundle-a/reference-runtime"
            build_b = root / "bundle-b/reference-runtime"
            for b in (build_a, build_b):
                b.mkdir(parents=True)
                (b / "openttd").write_bytes(b"ref-bin")

            def setup_run(
                label: str,
                *,
                save_bytes: bytes = b"save-data",
                build: Path = build_a,
                extra_env: dict[str, str] | None = None,
                extra_cmd: list[str] | None = None,
            ) -> Plan:
                scen = games / label / "prepared-scen"
                run_dir = scen / "prepared-scen/snapshots/reference"
                run_dir.mkdir(parents=True)
                save = scen / "input/prepared.sav"
                save.parent.mkdir(parents=True)
                save.write_bytes(save_bytes)
                (scen / "gui-input").symlink_to(shared)
                (run_dir / "openttd.cfg").write_text("[misc]\n")
                env = {
                    "HOME": str(run_dir),
                    "XDG_CONFIG_HOME": str(run_dir / "xdg-config"),
                    "OPENTTD_FAULT": label,
                    "OPENTTD_HARNESS_PRELOAD": str(scen / "gui-input/libpreload.so"),
                    **(extra_env or {}),
                }
                cmd = [
                    str(build / "openttd"),
                    "-c",
                    str(run_dir / "openttd.cfg"),
                    "-g",
                    str(save),
                    *(extra_cmd or []),
                ]
                return make_plan(run_dir, cmd, build=build, env=env)

            key1 = pf.original_key(setup_run("1"), games)
            key2 = pf.original_key(setup_run("2"), games)
            self.assertIsNotNone(key1)
            self.assertEqual(key1, key2)

            # Changed prepared save content invalidates cache.
            self.assertNotEqual(
                key1, pf.original_key(setup_run("3", save_bytes=b"other-save"), games)
            )
            # Changed non-fault env var or build directory invalidates cache.
            self.assertNotEqual(
                key1,
                pf.original_key(
                    setup_run("4", extra_env={"OPENTTD_ORDERS_CLIENT": "1"}), games
                ),
            )
            self.assertNotEqual(
                key1, pf.original_key(setup_run("5", build=build_b), games)
            )
            # External path under `games/` in env returns None (uncacheable).
            self.assertIsNone(
                pf.original_key(
                    setup_run(
                        "6", extra_env={"FONTCONFIG_FILE": str(games / "6/fonts.conf")}
                    ),
                    games,
                )
            )
            # Non-file external path under `games/` in command returns None.
            self.assertIsNone(
                pf.original_key(
                    setup_run("7", extra_cmd=[str(games / "7/out.sav")]), games
                )
            )
            # Prefix sibling (`games/80/...` referenced from `games/8/...`) is NOT normalized.
            other_label_file = games / "80/other.sav"
            other_label_file.parent.mkdir(parents=True)
            other_label_file.write_bytes(b"other-label")
            self.assertIsNone(
                pf.original_key(
                    setup_run("8", extra_cmd=[str(other_label_file)]), games
                )
            )

    def test_keep_and_recall_protect_shared_cache_from_mutation(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            first_dir = root / "games/1/scen/reference"
            first_dir.mkdir(parents=True)
            (first_dir / "exit.sav").write_bytes(b"SAV-BYTES")
            (first_dir / "stderr.log").write_text(f"opened {first_dir}/cfg\n")
            entry = root / "cache/key1"
            executed: Executed = {
                "dir": first_dir,
                "exit": 0,
                "seconds": 1.2,
                "command": ["cmd"],
                "instructions": None,
            }
            pf.keep(entry, executed)
            cached_sav = entry / "files/exit.sav"
            self.assertEqual(stat.S_IMODE(cached_sav.stat().st_mode) & 0o222, 0)

            second_dir = root / "games/2/scen/reference"
            second_dir.mkdir(parents=True)
            pf.recall(entry, make_plan(second_dir, ["cmd"], build=root))
            # Text log got path rewritten without altering the cached copy.
            self.assertIn(str(second_dir), (second_dir / "stderr.log").read_text())
            self.assertIn(str(first_dir), (entry / "files/stderr.log").read_text())
            # Hardlinked binary file is read-only; writable legacy entries are copied instead.
            self.assertEqual(
                stat.S_IMODE((second_dir / "exit.sav").stat().st_mode) & 0o222, 0
            )

            cached_sav.chmod(0o644)
            third_dir = root / "games/3/scen/reference"
            third_dir.mkdir(parents=True)
            pf.recall(entry, make_plan(third_dir, ["cmd"], build=root))
            (third_dir / "exit.sav").write_bytes(b"MUTATED")
            self.assertEqual(cached_sav.read_bytes(), b"SAV-BYTES")


class ResultsAndReportTests(unittest.TestCase):
    def test_results_bind_to_bundle_binaries_and_report_is_read_only(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            bundle = make_bundle(root)
            missing_out = root / "never-created"
            report_args = argparse.Namespace(
                bundle=bundle, out=missing_out, top=10, missed=False
            )
            with self.assertRaisesRegex(SystemExit, "no planted-fault results"):
                pf.report(report_args)
            self.assertFalse(missing_out.exists())

            args = argparse.Namespace(bundle=bundle, out=root / "out")
            (pf.results(args) / "verdicts.jsonl").write_text("")
            self.assertEqual(pf.results(args, create=False), args.out.resolve())

            with (
                mock.patch.object(pf, "comparison", return_value="a changed scenario"),
                self.assertRaisesRegex(SystemExit, "another planting or suite"),
            ):
                pf.results(args, create=False)

            # Swapping candidate binary without changing planted.json must be rejected.
            (bundle / "candidate-runtime/openttd-rust").write_bytes(b"candidate-bin-v2")
            with self.assertRaisesRegex(SystemExit, "another planting or suite"):
                pf.results(args, create=False)
            (bundle / "candidate-runtime/openttd-rust").write_bytes(b"candidate-bin-v1")
            self.assertEqual(pf.results(args, create=False), args.out.resolve())

            # Swapping reference binary must also be rejected.
            (bundle / "reference-runtime/openttd").write_bytes(b"reference-bin-v2")
            with self.assertRaisesRegex(SystemExit, "another planting or suite"):
                pf.results(args, create=False)
            (bundle / "reference-runtime/openttd").write_bytes(b"reference-bin-v1")

            # Swapping or removing an exported adapter or gui-input must be rejected.
            adapter = bundle / "candidate-runtime/engines/openttd-engines"
            original_adapter = adapter.read_bytes()
            adapter.write_bytes(b"rebuilt-engines-adapter")
            with self.assertRaisesRegex(SystemExit, "another planting or suite"):
                pf.results(args, create=False)
            adapter.unlink()
            with self.assertRaisesRegex(SystemExit, "lacks required adapter"):
                pf.results(args, create=False)
            adapter.write_bytes(original_adapter)

            gui_lib = bundle / "gui-input/libopenttd_gui_input.so"
            gui_lib.write_bytes(b"gui-input-v2")
            with self.assertRaisesRegex(SystemExit, "another planting or suite"):
                pf.results(args, create=False)
            gui_lib.write_bytes(b"gui-input-v1")

            (bundle / pf.MANIFEST).write_text('{"seed": 2, "sites": {}}')
            with self.assertRaisesRegex(SystemExit, "another planting"):
                pf.results(args, create=False)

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
            # Tracked file outside scenario trees also invalidates when modified.
            tracked = pf.ROOT / "rust/openttd-kernels/src/other.txt"
            tracked.parent.mkdir(parents=True, exist_ok=True)
            tracked.write_text("v1")
            subprocess.run(["git", "add", str(tracked)], cwd=pf.ROOT, check=True)
            suites.append(pf.comparison())
            tracked.write_text("v2")
            suites.append(pf.comparison())
            self.assertEqual(len(set(suites)), len(suites))
            # Docs and unrelated untracked scratch files do NOT break resume.
            (pf.ROOT / "docs").mkdir()
            (pf.ROOT / "docs/porting.md").write_text("prose")
            (pf.ROOT / "scratch.log").write_text("untracked note")
            self.assertEqual(pf.comparison(), suites[-1])

    def test_reach_persists_incrementally_resumes_and_invalidates_stale_verdicts(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            bundle = make_bundle(root)
            out = root / "out"
            args = argparse.Namespace(
                bundle=bundle, out=out, jobs=1, scenarios=[], rerun=False
            )
            calls: list[str] = []
            interrupt_second = True

            def fake_play(
                name: str, _label: str, extra: dict[str, str], _limit: int
            ) -> pf.Verdict:
                calls.append(name)
                if name == "scen-b" and interrupt_second:
                    raise KeyboardInterrupt("mid-run stop")
                payload = bytearray(4)
                payload[1 if name == "scen-a" else 2] = 1
                Path(extra["OPENTTD_FAULT_SITES"]).write_bytes(payload)
                return {
                    "scenario": name,
                    "passed": True,
                    "kind": "passed",
                    "seconds": 1.0,
                    "differences": [],
                    "problems": [],
                }

            with (
                mock.patch.object(pf, "names", return_value=["scen-a", "scen-b"]),
                mock.patch.object(pf, "workers", return_value=InlinePool()),
                mock.patch.object(
                    pf.concurrent.futures,
                    "as_completed",
                    side_effect=lambda futures: iter(futures),
                ),
                mock.patch.object(pf, "play", side_effect=fake_play),
                contextlib.redirect_stdout(io.StringIO()),
            ):
                # Interruption after first completed row must keep `scen-a` persisted.
                with self.assertRaises(KeyboardInterrupt):
                    pf.reach(args)
                partial = json.loads((out / "reach.json").read_text())
                self.assertEqual(set(partial), {"scen-a"})
                self.assertEqual(partial["scen-a"]["sites"], [1])

                # Resume schedules only the remaining scenario (`scen-b`), never `scen-a`.
                interrupt_second = False
                calls.clear()
                pf.reach(args)
                self.assertEqual(calls, ["scen-b"])
                self.assertEqual(
                    set(json.loads((out / "reach.json").read_text())),
                    {"scen-a", "scen-b"},
                )
                # Further resume schedules nothing.
                calls.clear()
                pf.reach(args)
                self.assertEqual(calls, [])

                verdicts = out / "verdicts.jsonl"
                selected = out / "selected.json"
                verdicts.write_text(
                    '{"fault": 1, "scenario": "scen-a", "passed": true}\n'
                )
                selected.write_text("[1]\n")

                # Rerun with changed reach invalidates stale verdicts and selection.
                def changed_play(
                    name: str, _label: str, extra: dict[str, str], _limit: int
                ) -> pf.Verdict:
                    Path(extra["OPENTTD_FAULT_SITES"]).write_bytes(bytes([0, 1, 1, 0]))
                    return {
                        "scenario": name,
                        "passed": True,
                        "kind": "passed",
                        "seconds": 1.0,
                        "differences": [],
                        "problems": [],
                    }

                rerun_args = argparse.Namespace(
                    bundle=bundle, out=out, jobs=1, scenarios=["scen-a"], rerun=True
                )
                with (
                    mock.patch.object(pf, "names", return_value=["scen-a"]),
                    mock.patch.object(pf, "play", side_effect=changed_play),
                ):
                    pf.reach(rerun_args)
                self.assertFalse(verdicts.exists())
                self.assertFalse(selected.exists())

    def test_switch_deduplicates_retries_inconclusive_and_persists_selection(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            sites = {
                str(n): {
                    "file": "rust/openttd-kernels/src/rail_cmd.rs",
                    "line": n * 10,
                    "function": f"f{n}",
                    "kind": "bound",
                    "start": 0,
                    "end": 5,
                    "original": "a < b",
                    "text": "t",
                }
                for n in (1, 2)
            }
            bundle = make_bundle(root, manifest=json.dumps({"seed": 1, "sites": sites}))
            out = root / "out"
            pf.results(argparse.Namespace(bundle=bundle, out=out))
            (out / "reach.json").write_text(
                json.dumps(
                    {"scen-a": {"passed": True, "seconds": 1.0, "sites": [1, 2]}}
                )
            )
            (out / "verdicts.jsonl").write_text(
                '{"fault": 1, "scenario": "scen-a", "tr'
            )
            played: list[tuple[str, str]] = []
            phase = "interrupt"

            def fake_play(
                name: str, label: str, _extra: dict[str, str], _limit: int
            ) -> pf.Verdict:
                played.append((name, label))
                if phase == "interrupt" and label == "2":
                    raise KeyboardInterrupt("stopped before second fault wrote")
                if phase == "timeout" and label == "2":
                    return {
                        "scenario": name,
                        "passed": False,
                        "kind": "timeout",
                        "seconds": 0.5,
                        "differences": ["plain/stdout/line"],
                        "problems": ["plain: candidate exited with timeout"],
                    }
                return {
                    "scenario": name,
                    "passed": False,
                    "kind": "diff",
                    "seconds": 0.5,
                    "differences": ["snapshots/exit.sav/x"],
                    "problems": [],
                }

            args = argparse.Namespace(
                bundle=bundle,
                out=out,
                jobs=1,
                scenarios=[],
                count=10,
                seed=1,
                faults=[1, 1, 2, 1],
                all=False,
            )

            def ordered_wait(
                running: dict[concurrent.futures.Future[pf.Verdict], int], **_kw: object
            ) -> tuple[
                set[concurrent.futures.Future[pf.Verdict]],
                set[concurrent.futures.Future[pf.Verdict]],
            ]:
                first = next(iter(running))
                return {first}, set(running) - {first}

            with (
                mock.patch.object(pf, "names", return_value=["scen-a"]),
                mock.patch.object(pf, "workers", return_value=InlinePool()),
                mock.patch.object(
                    pf.concurrent.futures, "wait", side_effect=ordered_wait
                ),
                mock.patch.object(pf, "play", side_effect=fake_play),
                contextlib.redirect_stdout(io.StringIO()),
                contextlib.redirect_stderr(io.StringIO()),
            ):
                # Stopped after fault 1's detection before fault 2 wrote anything:
                # selected.json persists both IDs so report() counts fault 2 pending!
                with self.assertRaises(KeyboardInterrupt):
                    pf.switch(args)
                self.assertEqual(
                    json.loads((out / "selected.json").read_text()), [1, 2]
                )
                partial_report = io.StringIO()
                with contextlib.redirect_stdout(partial_report):
                    pf.report(
                        argparse.Namespace(bundle=bundle, out=out, top=10, missed=False)
                    )
                self.assertIn(
                    "1 diff, 0 crash, 0 missed, 0 timeout, 0 harness_error, 1 pending",
                    partial_report.getvalue(),
                )
                self.assertIn("survivorship bias", partial_report.getvalue())
                self.assertIn("50%..100%", partial_report.getvalue())

                # Run 2: fault 1 is preserved; fault 2 hits a transient timeout once (no loop).
                phase = "timeout"
                played.clear()
                pf.switch(args)
                self.assertEqual(played, [("scen-a", "2")])

                # Run 3: fault 1 stays skipped; fault 2's prior timeout is retried and succeeds.
                phase = "resolve"
                played.clear()
                pf.switch(args)
                self.assertEqual(played, [("scen-a", "2")])

            final_report = io.StringIO()
            with contextlib.redirect_stdout(final_report):
                pf.report(
                    argparse.Namespace(bundle=bundle, out=out, top=10, missed=False)
                )
            self.assertIn(
                "2 diff, 0 crash, 0 missed, 0 timeout, 0 harness_error, 0 pending",
                final_report.getvalue(),
            )
            self.assertNotIn("survivorship bias", final_report.getvalue())

    def test_runner_verdict_classification_for_exits_and_prepare_only_hooks(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            binaries = {"reference": root / "ref", "candidate": root / "cand"}
            builds = {"reference": root / "ref-dir", "candidate": root / "cand-dir"}
            scenario: Scenario = {
                "name": "synthetic-modes",
                "kind": "generate",
                "ticks": 200,
                "seed": 1,
                "map_log2": 6,
                "land_generator": 0,
                "saveless": True,
                "short_checkpoint": True,
            }

            def run_with(
                outcomes: dict[
                    tuple[str, str], tuple[int | Literal["timeout"], list[str], bytes]
                ],
                tag: str,
            ) -> pf.VerdictKind:
                def fake_runner(
                    _scen: Scenario,
                    binary: Path,
                    _build: Path,
                    run_dir: Path,
                    _timeout: int,
                    _env: dict[str, str],
                    desync: bool,
                    **_kw: object,
                ) -> Run:
                    mode = "snapshots" if desync else "plain"
                    role = (
                        "reference" if binary == binaries["reference"] else "candidate"
                    )
                    code, trace, stdout = outcomes[mode, role]
                    return {
                        "dir": run_dir,
                        "exit": code,
                        "seconds": 0.1,
                        "command": [str(binary)],
                        "instructions": None,
                        "snapshots": [],
                        "log": [f"{role}-{mode}" if code != 0 else "same"],
                        "trace": trace,
                        "stdout": stdout,
                        "sanitizer": None,
                    }

                res = scenario_runner.run_scenario(
                    scenario,
                    binaries,
                    builds,
                    root / tag,
                    3,
                    60,
                    {},
                    game_runner=fake_runner,
                    prepared=True,
                )
                return pf.classify_verdict(
                    bool(res["passed"]), res["differences"], res["problems"]
                )

            # Candidate timeout leaving truncated stdout/log -> timeout (NOT diff).
            self.assertEqual(
                run_with(
                    {
                        ("snapshots", "reference"): (0, ["cmd: 1"], b"ok\n"),
                        ("snapshots", "candidate"): (0, ["cmd: 1"], b"ok\n"),
                        ("plain", "reference"): (0, [], b"full output\n"),
                        ("plain", "candidate"): ("timeout", [], b"partial"),
                    },
                    "cand-timeout",
                ),
                "timeout",
            )
            # Reference crash leaving truncated log/stdout -> harness_error (NOT diff).
            self.assertEqual(
                run_with(
                    {
                        ("snapshots", "reference"): (-11, [], b"short"),
                        ("snapshots", "candidate"): (0, ["cmd: 1"], b"full\n"),
                        ("plain", "reference"): (0, [], b"ok\n"),
                        ("plain", "candidate"): (0, [], b"ok\n"),
                    },
                    "ref-crash",
                ),
                "harness_error",
            )
            # Completed snapshots diff preserved even when plain later times out.
            self.assertEqual(
                run_with(
                    {
                        ("snapshots", "reference"): (0, ["cmd: 1"], b"ok\n"),
                        ("snapshots", "candidate"): (0, ["cmd: 2"], b"ok\n"),
                        ("plain", "reference"): (0, [], b"full\n"),
                        ("plain", "candidate"): ("timeout", [], b"partial"),
                    },
                    "completed-diff-then-timeout",
                ),
                "diff",
            )
            # Candidate crash leaving truncated log/stdout -> crash (NOT diff).
            self.assertEqual(
                run_with(
                    {
                        ("snapshots", "reference"): (0, ["cmd: 1"], b"full\n"),
                        ("snapshots", "candidate"): (-6, [], b"short"),
                        ("plain", "reference"): (0, [], b"ok\n"),
                        ("plain", "candidate"): (0, [], b"ok\n"),
                    },
                    "cand-crash",
                ),
                "crash",
            )

    def test_runner_verdict_classification_for_prepare_hooks(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            binaries = {"reference": root / "ref", "candidate": root / "cand"}
            builds = {"reference": root / "ref-dir", "candidate": root / "cand-dir"}

            # Prepare-only hook (`driver-selection`) raising RuntimeError on candidate diff,
            # candidate crash, and reference failure.
            driver_scenario = drivers.scenarios(False)[0]
            first_case = drivers.CASES[0]

            for label, ref_exit, cand_exit, cand_extra, expected_kind in (
                (
                    "drivers-diff",
                    first_case.exit,
                    first_case.exit,
                    ["diverged"],
                    "diff",
                ),
                ("drivers-crash", first_case.exit, -6, [], "crash"),
                (
                    "drivers-ref-fail",
                    first_case.exit + 1,
                    first_case.exit,
                    [],
                    "harness_error",
                ),
            ):

                def stub_start(
                    role: str,
                    case: drivers.Case,
                    _folder: Path,
                    _job: object,
                    *,
                    _ref_exit: int = ref_exit,
                    _cand_exit: int = cand_exit,
                    _cand_extra: list[str] = cand_extra,
                ) -> drivers.Observation:
                    base_lines = list(case.prints) + ["ok"]
                    cfg = [case.writes + b"\n"] if case.writes else []
                    if role == "candidate":
                        return drivers.Observation(
                            _cand_exit, [*base_lines, *_cand_extra], [], cfg
                        )
                    return drivers.Observation(_ref_exit, base_lines, [], cfg)

                with (
                    mock.patch.object(drivers, "CASES", (first_case,)),
                    mock.patch.object(drivers, "start", side_effect=stub_start),
                ):
                    driver_res = scenario_runner.run_scenario(
                        driver_scenario, binaries, builds, root / label, 3, 60, {}
                    )
                self.assertEqual(
                    pf.classify_verdict(
                        bool(driver_res["passed"]),
                        driver_res["differences"],
                        driver_res["problems"],
                    ),
                    expected_kind,
                    label,
                )

            # Real `clocks.prepare()` hook with `exit-status.json`: distinguish
            # reference/candidate timeouts (inconclusive) from candidate abort (`crash`),
            # candidate bad observation at exit 0 (`diff`), and trace diff (`diff`).
            clock_scenario = clocks.scenarios(False)[0]
            normalized_save = root / "clocks-norm.sav"
            normalized_save.write_bytes(b"sav")

            def run_clocks_capture(
                ref_exit: int | Literal["timeout"],
                cand_exit: int | Literal["timeout"],
                cand_log: list[str],
                tag: str,
            ) -> tuple[pf.VerdictKind, list[str]]:
                def fake_capture(
                    _self: game.Job,
                    _capture: object,
                    _execs: object,
                    folder: Path,
                ) -> dict[str, Run]:
                    out_runs: dict[str, Run] = {}
                    for role, code, log in (
                        ("reference", ref_exit, ["CLOCK saved-fractions true"]),
                        ("candidate", cand_exit, cand_log),
                    ):
                        save = folder / role / "fractions.sav"
                        save.parent.mkdir(parents=True, exist_ok=True)
                        (save.parent / game.EXIT_STATUS).write_text(
                            json.dumps({"exit": code, "build": str(builds[role])})
                        )
                        if code == 0:
                            save.write_bytes(b"same-save")
                        out_runs[role] = {
                            "dir": save.parent,
                            "exit": code,
                            "seconds": 0.1,
                            "command": [role],
                            "instructions": None,
                            "snapshots": [],
                            "log": log,
                            "trace": [],
                            "stdout": b"",
                            "sanitizer": None,
                        }
                    return out_runs

                run_root = root / tag
                with (
                    mock.patch.object(
                        clocks.core,
                        "normalize",
                        return_value=(normalized_save, {}),
                    ),
                    mock.patch.object(clocks, "native_probes", return_value=None),
                    mock.patch.object(clocks.core, "compare_pair", return_value=[]),
                    mock.patch.object(
                        game.Job, "prepared_console", return_value=binaries
                    ),
                    mock.patch.object(game.Job, "capture_pair", fake_capture),
                ):
                    res = scenario_runner.run_scenario(
                        clock_scenario, binaries, builds, run_root, 3, 60, {}
                    )
                prep = pf.prepare_exits(run_root, builds)
                return (
                    pf.classify_verdict(
                        bool(res["passed"]),
                        res["differences"],
                        res["problems"],
                        prepare_runs=prep,
                    ),
                    res["problems"],
                )

            ref_timeout_kind, ref_timeout_problems = run_clocks_capture(
                "timeout", 0, ["CLOCK saved-fractions true"], "clocks-ref-timeout"
            )
            self.assertIn("reference: clock capture failed", ref_timeout_problems[0])
            self.assertEqual(ref_timeout_kind, "timeout")

            cand_timeout_kind, cand_timeout_problems = run_clocks_capture(
                0, "timeout", [], "clocks-cand-timeout"
            )
            self.assertIn("candidate: clock capture failed", cand_timeout_problems[0])
            self.assertEqual(cand_timeout_kind, "timeout")

            cand_abort_kind, cand_abort_problems = run_clocks_capture(
                0, -6, [], "clocks-cand-abort"
            )
            self.assertIn("candidate: clock capture failed", cand_abort_problems[0])
            self.assertEqual(cand_abort_kind, "crash")

            cand_bad_obs_kind, cand_bad_obs_problems = run_clocks_capture(
                0, 0, ["CLOCK saved-fractions false"], "clocks-cand-bad-obs"
            )
            self.assertIn("candidate: clock capture failed", cand_bad_obs_problems[0])
            self.assertEqual(cand_bad_obs_kind, "diff")

            clock_diff_kind, clock_diff_problems = run_clocks_capture(
                0,
                0,
                ["CLOCK saved-fractions true", "CLOCK diverged 1"],
                "clocks-diff",
            )
            self.assertIn(
                "clock capture state or trace differs", clock_diff_problems[0]
            )
            self.assertEqual(clock_diff_kind, "diff")

    def test_runner_verdict_classification_for_sprite_cache_hook(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            binaries = {"reference": root / "ref", "candidate": root / "cand"}
            builds = {"reference": root / "ref-dir", "candidate": root / "cand-dir"}

            # Real `sprite_cache.prepare()` hook: reference killed (`exits [-9, 0]`) must
            # stay `harness_error` (both text-only and with exit-status.json); candidate
            # crash (`exits [0, -6]`) counts as `crash`.
            sprite_scenario = sprite_cache.scenarios(False)[0]
            for tag, ref_code, cand_code, expected_kind in (
                ("sprite-ref-killed", -9, 0, "harness_error"),
                ("sprite-cand-crash", 0, -6, "crash"),
            ):

                def fake_sprite_capture(
                    _self: game.Job,
                    _capture: object,
                    _execs: object,
                    folder: Path,
                    *,
                    _ref: int = ref_code,
                    _cand: int = cand_code,
                ) -> dict[str, Run]:
                    out_runs: dict[str, Run] = {}
                    for role, code in (("reference", _ref), ("candidate", _cand)):
                        rdir = folder / role
                        rdir.mkdir(parents=True, exist_ok=True)
                        (rdir / game.EXIT_STATUS).write_text(
                            json.dumps({"exit": code, "build": str(builds[role])})
                        )
                        out_runs[role] = {
                            "dir": rdir,
                            "exit": code,
                            "seconds": 0.1,
                            "command": [role],
                            "instructions": None,
                            "snapshots": [],
                            "log": [],
                            "trace": [],
                            "stdout": b"",
                            "sanitizer": None,
                        }
                    return out_runs

                run_root = root / tag
                with (
                    mock.patch.object(sprite_cache, "fixtures", return_value=None),
                    mock.patch.object(
                        game.Job, "prepared_console", return_value=binaries
                    ),
                    mock.patch.object(game.Job, "capture_pair", fake_sprite_capture),
                ):
                    sres = scenario_runner.run_scenario(
                        sprite_scenario, binaries, builds, run_root, 3, 60, {}
                    )
                self.assertEqual(
                    pf.classify_verdict(
                        bool(sres["passed"]), sres["differences"], sres["problems"]
                    ),
                    expected_kind,
                    tag,
                )
                self.assertEqual(
                    pf.classify_verdict(
                        bool(sres["passed"]),
                        sres["differences"],
                        sres["problems"],
                        prepare_runs=pf.prepare_exits(run_root, builds),
                    ),
                    expected_kind,
                    tag,
                )

            self.assertEqual(
                pf.classify_verdict(
                    False,
                    [],
                    ["harness error: RuntimeError: town-growth preparation failed"],
                ),
                "harness_error",
            )

    def test_report_separates_kinds_handles_edge_cases_and_truncated_jsonl(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            sites = {
                str(n): {
                    "file": "rust/openttd-kernels/src/rail_cmd.rs",
                    "line": n * 10,
                    "function": f"f{n}",
                    "kind": "bound",
                    "start": 0,
                    "end": 5,
                    "original": "a < b",
                    "text": "t",
                }
                for n in range(1, 8)
            }
            bundle = make_bundle(root, manifest=json.dumps({"seed": 1, "sites": sites}))
            out = root / "out"
            pf.results(argparse.Namespace(bundle=bundle, out=out))
            # scen-bad failed in reach and must be excluded from reached/print_scenarios;
            # fault 7 is reached ONLY by scen-bad (0 healthy runners -> NOT missed!).
            reach_data = {
                "scen-1": {"passed": True, "seconds": 2.0, "sites": [1, 2, 3, 4, 5, 6]},
                "scen-2": {"passed": True, "seconds": 3.0, "sites": [3, 4, 5, 6]},
                "scen-bad": {"passed": False, "seconds": 5.0, "sites": [1, 7]},
            }
            (out / "reach.json").write_text(json.dumps(reach_data))
            verdict_rows = [
                # Fault 1: semantic diff -> noticed (diff).
                {
                    "fault": 1,
                    "scenario": "scen-1",
                    "passed": False,
                    "differences": ["snapshots/exit.sav/x"],
                    "problems": [],
                },
                # Fault 2: candidate crash -> noticed (crash).
                {
                    "fault": 2,
                    "scenario": "scen-1",
                    "passed": False,
                    "differences": [],
                    "problems": ["plain: candidate exited with -6"],
                },
                # Fault 3: timeout on scen-1, passed on scen-2 -> errored (NOT noticed, NOT missed).
                {
                    "fault": 3,
                    "scenario": "scen-1",
                    "passed": False,
                    "differences": [],
                    "problems": ["plain: candidate exited with timeout"],
                },
                {
                    "fault": 3,
                    "scenario": "scen-2",
                    "passed": True,
                    "differences": [],
                    "problems": [],
                },
                # Fault 4: harness error on scen-1, passed on scen-2 -> errored.
                {
                    "fault": 4,
                    "scenario": "scen-1",
                    "passed": False,
                    "differences": [],
                    "problems": ["harness error: OSError: boom"],
                },
                {
                    "fault": 4,
                    "scenario": "scen-2",
                    "passed": True,
                    "differences": [],
                    "problems": [],
                },
                # Fault 5: passed on all healthy runners -> missed.
                {
                    "fault": 5,
                    "scenario": "scen-1",
                    "passed": True,
                    "differences": [],
                    "problems": [],
                },
                {
                    "fault": 5,
                    "scenario": "scen-2",
                    "passed": True,
                    "differences": [],
                    "problems": [],
                },
                # Fault 6: passed on scen-1 only -> pending (partial run!).
                {
                    "fault": 6,
                    "scenario": "scen-1",
                    "passed": True,
                    "differences": [],
                    "problems": [],
                },
                # Fault 7: verdict present, 0 healthy runners -> must NOT count as missed!
                {
                    "fault": 7,
                    "scenario": "scen-bad",
                    "passed": True,
                    "differences": [],
                    "problems": [],
                },
            ]
            # Append a truncated trailing JSONL line to verify graceful tolerance.
            log_path = out / "verdicts.jsonl"
            log_path.write_text(
                "\n".join(json.dumps(r) for r in verdict_rows)
                + '\n{"fault": 6, "scenario": "scen-2", "pas'
            )

            stdout, stderr = io.StringIO(), io.StringIO()
            with (
                contextlib.redirect_stdout(stdout),
                contextlib.redirect_stderr(stderr),
            ):
                pf.report(
                    argparse.Namespace(bundle=bundle, out=out, top=10, missed=True)
                )
            output = stdout.getvalue()
            self.assertIn("ignoring truncated trailing line", stderr.getvalue())
            self.assertIn(
                "verdicts: 1 diff, 1 crash, 1 missed, 1 timeout, 1 harness_error, 1 pending",
                output,
            )
            self.assertIn("survivorship bias", output)
            self.assertIn("in 2 healthy scenarios", output)
            self.assertIn("excluded 1 unhealthy scenarios", output)
            # Only fault 5 is missed; fault 7 (0 healthy runners) is NOT listed as missed.
            self.assertIn("5 rust/openttd-kernels/src/rail_cmd.rs:50", output)
            self.assertNotIn("7 rust/openttd-kernels/src/rail_cmd.rs:70", output)

            # Repair strips the truncated trailing line before appending.
            with contextlib.redirect_stderr(io.StringIO()):
                pf.repair_truncated_jsonl(log_path)
            lines = log_path.read_text().splitlines()
            self.assertEqual(len(lines), len(verdict_rows))
            for line in lines:
                json.loads(line)

            # Corrupt interior line must still raise ValueError.
            log_path.write_text(
                '{"bad\n{"fault": 1, "scenario": "scen-1", "passed": true}\n'
            )
            with self.assertRaises(ValueError):
                pf.verdicts_in(log_path)

    def test_build_smoke_check_requires_nonempty_reached_sites(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            tree = Path(directory)
            (tree / pf.MANIFEST).write_text('{"sites": {"1": {}}}\n')

            def fake_run(
                cmd: list[str],
                *,
                cwd: Path,
                env: dict[str, str] | None = None,
                **_kw: object,
            ) -> subprocess.CompletedProcess[bytes]:
                if len(cmd) >= 2 and cmd[1] == "-c":
                    (Path(cmd[3]) / "candidate-runtime").mkdir(parents=True)
                return subprocess.CompletedProcess(cmd, 0)

            with (
                mock.patch.object(pf.subprocess, "run", side_effect=fake_run),
                self.assertRaisesRegex(RuntimeError, "wrote no reached sites"),
            ):
                pf.build(argparse.Namespace(tree=tree))

            def writing_run(
                cmd: list[str],
                *,
                cwd: Path,
                env: dict[str, str] | None = None,
                **_kw: object,
            ) -> subprocess.CompletedProcess[bytes]:
                if len(cmd) >= 2 and cmd[1] == "-c":
                    (Path(cmd[3]) / "candidate-runtime").mkdir(parents=True)
                if env and (sites_path := env.get("OPENTTD_FAULT_SITES")):
                    Path(sites_path).write_bytes(bytes([0, 1]))
                return subprocess.CompletedProcess(cmd, 0)

            with (
                mock.patch.object(pf.subprocess, "run", side_effect=writing_run),
                contextlib.redirect_stdout(io.StringIO()),
            ):
                pf.build(argparse.Namespace(tree=tree))


class RuntimeTests(unittest.TestCase):
    def test_runtime_rejects_sentinels_and_records_concurrently(self) -> None:
        harness = (
            "mod planted {\n"
            + pf.RUNTIME.replace("#![allow", "#[allow")
            + "\nconst COUNT: u64 = 10;\n"
            "}\n"
            "fn main() {\n"
            "    match std::env::args().nth(1).unwrap().as_str() {\n"
            '        "sentinel" => {\n'
            "            assert!(!planted::on(0));\n"
            "            assert!(!planted::on(1));\n"
            "            assert!(!planted::on(u32::MAX - 1));\n"
            "            assert!(!planted::on(u32::MAX));\n"
            "            assert!(!planted::on(10));\n"
            "        }\n"
            '        "active" => {\n'
            "            assert!(!planted::on(1));\n"
            "            assert!(planted::on(3));\n"
            "            assert!(!planted::on(9));\n"
            "        }\n"
            '        "record" => {\n'
            "            let threads: Vec<_> = (1..=8u32).map(|id| std::thread::spawn(move || {\n"
            "                for _ in 0..500 { assert!(!planted::on(id)); }\n"
            "            })).collect();\n"
            "            for t in threads { t.join().unwrap(); }\n"
            "        }\n"
            "        _ => unreachable!(),\n"
            "    }\n"
            "}\n"
        )
        env_base = {
            k: v
            for k, v in migration.environment().items()
            if not k.startswith("OPENTTD_FAULT")
        }
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            src = root / "runtime_test.rs"
            binary = root / "runtime_test"
            src.write_text(harness)
            subprocess.run(
                ["rustc", "--edition=2024", str(src), "-o", str(binary)],
                env=env_base,
                check=True,
            )
            # Sentinels (RECORDING=u32::MAX-1, UNREAD=u32::MAX), 0, and >= COUNT must not crash or activate.
            for invalid in ("4294967294", "4294967295", "0", "10", "999", "bogus"):
                subprocess.run(
                    [str(binary), "sentinel"],
                    env={**env_base, "OPENTTD_FAULT": invalid},
                    check=True,
                )
            subprocess.run(
                [str(binary), "active"],
                env={**env_base, "OPENTTD_FAULT": "3"},
                check=True,
            )
            sites_file = root / "sites"
            subprocess.run(
                [str(binary), "record"],
                env={**env_base, "OPENTTD_FAULT_SITES": str(sites_file)},
                check=True,
            )
            self.assertEqual(
                list(sites_file.read_bytes()), [0, 1, 1, 1, 1, 1, 1, 1, 1, 0]
            )


if __name__ == "__main__":
    unittest.main()
