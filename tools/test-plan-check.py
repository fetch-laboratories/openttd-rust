#!/usr/bin/env python3
"""Unit tests for tools/plan-check.py (#1799)."""

from __future__ import annotations

import importlib.util
import sys
import unittest
from pathlib import Path
from types import ModuleType

TOOLS_DIR = Path(__file__).resolve().parent
ROOT = TOOLS_DIR.parent


def _load_plan_check() -> ModuleType:
    spec = importlib.util.spec_from_file_location(
        "plan_check_mod", TOOLS_DIR / "plan-check.py"
    )
    assert spec is not None and spec.loader is not None
    mod = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = mod
    spec.loader.exec_module(mod)
    return mod


pc = _load_plan_check()


class PlanCheckDeleteTests(unittest.TestCase):
    def test_surviving_includes_and_local_includes(self) -> None:
        files = {
            "src/foo.h": '#pragma once\n#include "bar.h"\n',
            "src/bar.h": "#pragma once\n",
            "src/caller.cpp": '#include "foo.h"\n',
            "tools/migration/windows-abi.cpp": '#include "../simulation/fix.hpp"\n',
            "tools/simulation/fix.hpp": '#include "bar.h"\n',
        }
        deleted = pc.expand_deletions(files, ["src/foo.h", "tools/simulation/fix.hpp"])
        surv = pc.find_surviving_includes(files, deleted)
        self.assertEqual(surv["src/foo.h"], ["src/caller.cpp"])
        self.assertEqual(
            surv["tools/simulation/fix.hpp"], ["tools/migration/windows-abi.cpp"]
        )
        local = pc.find_deleted_local_includes(files, deleted)
        self.assertEqual(local["src/foo.h"], ["src/bar.h"])
        self.assertEqual(local["tools/simulation/fix.hpp"], ["src/bar.h"])

    def test_surviving_path_refs_cmake_sim_imports_and_dotpaths(self) -> None:
        files = {
            "src/tests/tilearea.cpp": "void f() {}\n",
            "src/rust/company_adapter.cpp": "void g() {}\n",
            "src/CMakeLists.txt": "add_files(tilearea.cpp\n rust/company_adapter.cpp)\n",
            "src/tests/CMakeLists.txt": "add_files(tilearea.cpp)\n",
            "rust/openttd-gui/src/new_win.rs": "/// Ported from src/tests/tilearea.cpp\npub fn x() {}\n",
            "tools/simulation/objectives.py": "def run(): pass\n",
            "tools/simulation/registry.py": "from . import (\n    gui,\n    objectives,\n)\n",
            "tools/simulation/other.py": "from .objectives import run\n",
            ".github/workflows/demo.yml": "name: demo\n",
        }
        self.assertEqual(
            pc.expand_deletions(files, ["./.github/workflows/demo.yml"]),
            {".github/workflows/demo.yml"},
        )
        refs = pc.find_surviving_path_refs(
            files,
            {
                "src/tests/tilearea.cpp",
                "src/rust/company_adapter.cpp",
                "tools/simulation/objectives.py",
            },
        )
        self.assertEqual(refs["src/tests/tilearea.cpp"], ["src/tests/CMakeLists.txt"])
        self.assertEqual(refs["src/rust/company_adapter.cpp"], ["src/CMakeLists.txt"])
        self.assertEqual(
            refs["tools/simulation/objectives.py"],
            ["tools/simulation/other.py", "tools/simulation/registry.py"],
        )

    def test_orphan_delta_catches_free_inclass_alias_static_and_fixture(self) -> None:
        files = {
            "src/rust/fake_ffi.h": (
                'extern "C" {\n'
                "extern unsigned int _fake_static_var; ///< trailing comment\n"
                "extern int &_fake_alias_mask;\n"
                "int openttd_rust_fake_inclass(void);\n"
                "int *openttd_rust_fake_alias(void);\n"
                "void openttd_rust_fake_kept(void);\n"
                "}\n"
            ),
            "src/fake_hdr.h": (
                "struct FakeStruct {\n"
                "    int FakeInClassHit() const { return openttd_rust_fake_inclass(); }\n"
                "};\n"
                "inline int FakeFreeHelper(int x) { return x + 1; }\n"
            ),
            "src/fake_impl.cpp": (
                '#include "fake_hdr.h"\n'
                "int &_fake_alias_mask = *openttd_rust_fake_alias();\n"
            ),
            "rust/openttd-kernels/src/fake.rs": (
                '#[unsafe(export_name = "_fake_static_var")]\n'
                "pub(crate) static FAKE_STATIC: u32 = 1;\n"
                '#[unsafe(no_mangle)]\npub extern "C" fn openttd_rust_fake_inclass() -> i32 { 0 }\n'
                '#[unsafe(no_mangle)]\npub extern "C" fn openttd_rust_fake_alias() -> *mut i32 { core::ptr::null_mut() }\n'
                '#[unsafe(no_mangle)]\npub extern "C" fn openttd_rust_fake_kept() {}\n'
            ),
            "tools/simulation/fake-fixture.hpp": (
                "inline int FixtureFakeOnly(int x) { return x; }\n"
            ),
            "tools/simulation/fake-console.cpp": (
                '#include "fake_hdr.h"\n'
                '#include "fake-fixture.hpp"\n'
                "void run(FakeStruct &s) {\n"
                "    _fake_static_var = 2;\n"
                "    int a = _fake_alias_mask;\n"
                "    int b = s.FakeInClassHit() + FakeFreeHelper(a) + FixtureFakeOnly(a);\n"
                "    openttd_rust_fake_kept();\n"
                "}\n"
            ),
            "tools/kept-fixture-exports.txt": (
                "openttd_rust_fake_kept | tools/simulation/fake-console.cpp | #1776\n"
            ),
        }
        # Baseline (no deletions) has zero delta.
        self.assertEqual(pc.compute_orphan_delta(files, set(), set()), {})

        delta = pc.compute_orphan_delta(
            files, {"tools/simulation/fake-console.cpp"}, set()
        )
        self.assertIn("new uncalled C++ free functions", delta)
        self.assertTrue(
            any(
                row.startswith("FakeFreeHelper |")
                for row in delta["new uncalled C++ free functions"]
            )
        )
        self.assertIn("new uncalled C++ in-class member wrappers calling Rust", delta)
        self.assertTrue(
            any(
                row.startswith("FakeInClassHit |")
                for row in delta[
                    "new uncalled C++ in-class member wrappers calling Rust"
                ]
            )
        )
        self.assertIn("new uncalled C++ alias globals backed by Rust exports", delta)
        self.assertTrue(
            any(
                row.startswith("_fake_alias_mask |")
                for row in delta[
                    "new uncalled C++ alias globals backed by Rust exports"
                ]
            )
        )
        self.assertIn("new uncalled Rust exported data statics", delta)
        self.assertTrue(
            any(
                row.startswith("_fake_static_var |")
                for row in delta["new uncalled Rust exported data statics"]
            )
        )
        self.assertIn(
            "new uncalled fixture helpers in tools/simulation/*-fixture.hpp", delta
        )
        self.assertTrue(
            any(
                row.startswith("FixtureFakeOnly |")
                for row in delta[
                    "new uncalled fixture helpers in tools/simulation/*-fixture.hpp"
                ]
            )
        )
        self.assertIn(
            "new orphan-exports / stale kept-fixture-exports violations", delta
        )
        self.assertTrue(
            any(
                "openttd_rust_fake_kept" in row
                for row in delta[
                    "new orphan-exports / stale kept-fixture-exports violations"
                ]
            )
        )

    def test_scenario_refs_and_floor_warnings(self) -> None:
        files = {
            "tools/simulation/memcheck.txt": "\n".join(f"scen-{i}" for i in range(10)),
            "tools/simulation/memory-check.txt": "scen-0\nscen-1\n",
            "tools/test-simulation.py": "assert 'scen-0'\nassert 'fonts-extra'\n",
            "migration/ci-scenario-seconds/scen-0.json": "12.345\n",
            "migration/ci-scenario-seconds/fonts.json": "4.5\n",
        }
        refs, warns = pc.find_scenario_refs(files, set(), ["scen-0", "fonts"])
        self.assertEqual(
            refs["scen-0"],
            [
                "migration/ci-scenario-seconds/scen-0.json",
                "tools/simulation/memcheck.txt",
                "tools/simulation/memory-check.txt",
                "tools/test-simulation.py",
            ],
        )
        self.assertEqual(refs["fonts"], ["migration/ci-scenario-seconds/fonts.json"])
        self.assertTrue(any("memcheck.txt" in w and "10 -> 9" in w for w in warns))

    def test_check_rust_symbols_extern_static_mut_and_enclosing_cfg(self) -> None:
        files = {
            "rust/openttd-kernels/src/strings.rs": (
                "mod units;\n"
                "pub mod public_mod;\n"
                '#[unsafe(no_mangle)]\npub extern "C" fn openttd_rust_demo() {}\n'
                "pub static mut DEMO_GLOBAL: u32 = 0;\n"
            ),
            "rust/openttd-kernels/src/demo.rs": (
                '#[cfg(feature = "sdl2")]\n'
                "pub fn gated_fn() {}\n"
                "pub struct Alpha;\n"
                '#[cfg(feature = "allegro")]\n'
                "impl Alpha\n"
                "where\n"
                "    Self: Sized,\n"
                "{\n"
                "    pub(crate) fn get() {}\n"
                "}\n"
                "impl Beta {\n"
                "    pub fn get() {}\n"
                "}\n"
                "#[cfg(test)]\n"
                "mod tests {\n"
                "    fn pixels() {}\n"
                "}\n"
            ),
        }
        res = pc.check_rust_symbols(
            files,
            [
                "strings::units",
                "openttd_rust_demo",
                "DEMO_GLOBAL",
                "Alpha::get",
                "Gamma::get",
                "gated_fn",
                "demo::pixels",
            ],
        )
        self.assertEqual(
            res["strings::units"],
            ["rust/openttd-kernels/src/strings.rs:1: private mod units"],
        )
        self.assertEqual(
            res["openttd_rust_demo"],
            ["rust/openttd-kernels/src/strings.rs:4: pub fn openttd_rust_demo"],
        )
        self.assertEqual(
            res["DEMO_GLOBAL"],
            ["rust/openttd-kernels/src/strings.rs:5: pub static DEMO_GLOBAL"],
        )
        self.assertEqual(
            res["Alpha::get"],
            [
                'rust/openttd-kernels/src/demo.rs:9: pub(crate) fn get [cfg(feature = "allegro")]'
            ],
        )
        self.assertEqual(res["Gamma::get"], [])
        self.assertEqual(
            res["gated_fn"],
            [
                'rust/openttd-kernels/src/demo.rs:2: pub fn gated_fn [cfg(feature = "sdl2")]'
            ],
        )
        self.assertEqual(
            res["demo::pixels"],
            ["rust/openttd-kernels/src/demo.rs:16: private fn pixels [cfg(test)]"],
        )

    def test_summarize_real_saves(self) -> None:
        pad = ROOT / "migration/saves/padhattan-ridge-2016.sav"
        if not pad.is_file():
            self.skipTest("save fixture absent")
        out = pc.summarize_save(pad)
        self.assertIn("NGRF: 0 entries", out)
        self.assertIn("construction.command_pause_level=1", out)
        self.assertIn("command_pause_level=1 blocks paused", out)

        grown = ROOT / "migration/saves/world-modern-grown.sav"
        if grown.is_file():
            out_g = pc.summarize_save(grown)
            self.assertIn("NGRF: 10 entries", out_g)
            self.assertIn("PLYR[0] is AI", out_g)

        rc = ROOT / "migration/saves/road-crossing.sav"
        if rc.is_file():
            out_r = pc.summarize_save(rc)
            self.assertIn("MAPH max_height=8", out_r)

    def test_load_files_at_ref_and_symbol_refs(self) -> None:
        files = pc.load_files(ROOT, "HEAD")
        self.assertIn("tools/orphan-exports.py", files)
        self.assertGreater(len(files), 500)
        refs = pc.find_symbol_refs(
            {
                "tools/a.py": "def helper_x(): pass\n",
                "tools/b.py": "helper_x()\n",
            },
            {"tools/a.py"},
            ["helper_x"],
        )
        self.assertEqual(refs, {"helper_x": ["tools/b.py:1: helper_x()"]})


if __name__ == "__main__":
    unittest.main()
