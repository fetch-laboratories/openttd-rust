#!/usr/bin/env python3
"""Exercise the production-use scan and shrinking baseline on a fixture tree."""

import contextlib
import importlib.util
import io
import random
import re
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from source_fixture import initialize

SPEC = importlib.util.spec_from_file_location(
    "orphans", Path(__file__).with_name("orphan-exports.py")
)
assert SPEC and SPEC.loader
ORPHANS = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(ORPHANS)


def export(name: str) -> str:
    return (
        f'#[unsafe(no_mangle)]\npub unsafe extern "C" fn openttd_rust_{name}() {{}}\n'
    )


class OrphanTests(unittest.TestCase):
    def test_declarations_are_not_users_and_bindings_are(self) -> None:
        files = {
            "rust/lib.rs": export("call")
            + export("table")
            + export("orphan")
            + 'const EXAMPLE: &str = r#"#[no_mangle] pub extern "C" fn openttd_rust_fake() {}"#;',
            "src/owner.h": 'extern "C" void openttd_rust_call();\n',
            "src/rust/ffi.h": "const Thing *openttd_rust_table(\n int, void (*callback)());\n"
            "void openttd_rust_orphan();\n",
            "src/owner.cpp": "void Run() { openttd_rust_call(); }\n"
            "const Services table{.callback = openttd_rust_table};\n"
            '// openttd_rust_orphan();\nconst char *s = "openttd_rust_orphan";\n',
            "src/tests/test.cpp": "void Test() { openttd_rust_orphan(); }",
            "tools/probe.cpp": "void Probe() { openttd_rust_orphan(); }",
            "migration/windows-abi.cpp": "void Probe() { openttd_rust_orphan(); }",
        }
        self.assertEqual(
            ORPHANS.violations(files), {"no production user | openttd_rust_orphan"}
        )
        files["rust/lib.rs"] += export("missing")
        files["src/owner.cpp"] += "\nvoid Run2() { openttd_rust_missing(); }"
        self.assertEqual(
            ORPHANS.violations(files),
            {
                "no production user | openttd_rust_orphan",
                "no declaration | openttd_rust_missing",
            },
        )

    def test_kept_fixture_exports_leave_with_their_fixture(self) -> None:
        files = {
            "rust/lib.rs": export("kept") + export("unlisted"),
            "src/rust/ffi.h": "void openttd_rust_kept();\nvoid openttd_rust_unlisted();\n",
            "src/tests/kept.cpp": "void Test() { openttd_rust_kept(); }",
            "src/tests/other.cpp": "void Test() { openttd_rust_unlisted(); }",
        }
        kept = ORPHANS.kept_fixtures(
            "# comment\nopenttd_rust_kept | src/tests/kept.cpp | #725\n"
        )
        self.assertEqual(
            ORPHANS.violations(files, kept=kept),
            {"no production user | openttd_rust_unlisted"},
        )
        files["src/tests/kept.cpp"] = "// openttd_rust_kept();\nvoid Test() {}"
        self.assertEqual(
            ORPHANS.violations(files, kept=kept),
            {
                "no production user | openttd_rust_kept",
                "no production user | openttd_rust_unlisted",
                "kept fixture no longer uses its export | openttd_rust_kept",
            },
        )
        # A declaration alone is not a use, with or without its linkage.
        for declaration in (
            "void openttd_rust_kept();\nvoid Test() {}",
            'extern "C" void openttd_rust_kept();\nvoid Test() {}',
            'extern "C" { void openttd_rust_kept(); }\nvoid Test() {}',
            "  void\n  openttd_rust_kept();\nvoid Test() {}",
            "const Foo *\nopenttd_rust_kept(int a,\n    int b) noexcept;\nvoid Test() {}",
        ):
            files["src/tests/kept.cpp"] = declaration
            self.assertIn(
                "kept fixture no longer uses its export | openttd_rust_kept",
                ORPHANS.violations(files, kept=kept),
            )
        # A real call still counts, after a declaration on the same line.
        for call in (
            "void Test() { openttd_rust_kept(); }",
            "void Test() { int x = openttd_rust_kept(1);\n(void)x; }",
            'extern "C" { void openttd_rust_kept(); }\nvoid Test() { openttd_rust_kept(); }',
        ):
            files["src/tests/kept.cpp"] = call
            self.assertNotIn(
                "kept fixture no longer uses its export | openttd_rust_kept",
                ORPHANS.violations(files, kept=kept),
            )
        unowned = ORPHANS.kept_fixtures(
            "openttd_rust_kept | src/tests/kept.cpp | later\n"
        )
        self.assertIn(
            "kept fixture row names no owner issue | openttd_rust_kept",
            ORPHANS.violations(files, kept=unowned),
        )

    def test_uncalled_free_functions_and_the_exports_they_hold(self) -> None:
        files = {
            "src/rust/ffi.h": "uint8_t openttd_rust_dead(uint32_t);\n"
            "uint8_t openttd_rust_tested(uint32_t);\n"
            "uint8_t openttd_rust_live(uint32_t);\n",
            "src/train.h": "bool Dead(TileIndex tile);\nbool Tested(TileIndex t);\n",
            "src/train_cmd.cpp": "namespace {\n#if 1\n"
            "static bool Live(TileIndex t)\n{\n\treturn openttd_rust_live(t.base());\n}\n"
            "#endif\n}\n"
            "bool Dead(TileIndex tile)\n{\n\treturn openttd_rust_dead(tile.base()) != 0;\n}\n"
            "bool Tested(TileIndex t) { return openttd_rust_tested(t.base()); }\n"
            "bool Callback(int32_t v) { return v != 0; }\n"
            "void Console() noexcept { Embedded(); }\n"
            "struct S { bool Member() { return true; } };\n"
            "void Run()\n{\n\tLive(TileIndex{});\n}\n",
            "src/main.cpp": "int main() { Run(); }\n",
            "src/tests/train.cpp": 'TEST_CASE("x") { CHECK(Tested(TileIndex{})); }\n',
            "src/table/settings/game.ini": "post_cb  = Callback\n",
            "tools/simulation/console.py": 'SOURCE = "Embedded();"\n',
            "src/3rdparty/lib.cpp": "void Vendored() {}\n",
        }
        uncalled, test_only, held = ORPHANS.uncalled_free_functions(files)
        # main is the program's entry; Console calls a function only a tools/
        # Python file names, and nothing calls Console.
        self.assertEqual(
            uncalled, {"Dead": "src/train_cmd.cpp:9", "Console": "src/train_cmd.cpp:15"}
        )
        self.assertEqual(test_only, {"Tested": "src/train_cmd.cpp:13"})
        self.assertEqual(held, {"openttd_rust_dead": {"Dead"}})

    def test_a_call_statement_is_not_a_declaration_of_a_free_function(self) -> None:
        self.assertFalse(ORPHANS.declares("\n\tLive(x);", "Live", typed=True))
        self.assertTrue(ORPHANS.declares("\nbool Live(int x);", "Live", typed=True))
        self.assertTrue(ORPHANS.declares("\n\tLive(x);", "Live"))

    def test_a_python_word_is_a_use_only_as_a_call(self) -> None:
        files = {
            "src/bits.hpp": "inline int AB(int x) { return x; }\n",
            "tools/protocol.py": 'KEY = "AB" * 32  # AB\n',
        }
        self.assertEqual(
            ORPHANS.uncalled_free_functions(files)[0], {"AB": "src/bits.hpp:1"}
        )
        files["tools/protocol.py"] = 'SOURCE = "return AB (1);"\n'
        self.assertEqual(ORPHANS.uncalled_free_functions(files)[0], {})

    def test_a_brace_that_two_branches_open_hides_nothing_after_it(self) -> None:
        branches = (
            "#if FULL == 0\nvoid Draw(int x) {\n#else\nvoid Draw(char x) {\n"
            "#if DEEP\nint a;\n#else\nint b;\n#endif\n#endif\n}\n"
            "void Dead() {}\nint main() { Draw(1); }\n"
        )
        self.assertEqual(
            ORPHANS.uncalled_free_functions({"src/a.cpp": branches})[0],
            {"Dead": "src/a.cpp:12"},
        )
        with self.assertRaisesRegex(ValueError, "src/a.cpp: line 2: this brace never"):
            ORPHANS.uncalled_free_functions({"src/a.cpp": "\nvoid F() { if (x) {\n}\n"})

    def test_a_wrapper_of_an_export_is_no_user_of_it(self) -> None:
        def scan(caller: str) -> dict[str, set[str]]:
            files = {
                "rust/lib.rs": export("due_abi"),
                "src/rust/ffi.h": "uint8_t openttd_rust_due_abi(int);\n"
                'extern "C++" inline bool openttd_rust_due(int a) '
                "{ return openttd_rust_due_abi(a) != 0; }\n",
                "src/vehicle.cpp": caller,
            }
            return ORPHANS.scan(files, broad=True)

        member = "bool Vehicle::Due() const { return openttd_rust_due(1); }\n"
        self.assertEqual(
            scan(member),
            {"no production user | openttd_rust_due_abi": {"Vehicle::Due"}},
        )
        self.assertEqual(scan(member + "void Run() { v->Due(); }\n"), {})
        self.assertEqual(scan("void Run() { openttd_rust_due(1); }\n"), {})

    def test_the_uncalled_function_baseline_gates_and_names_owners(self) -> None:
        found = {"openttd_rust_dead": "Dead"}
        self.assertEqual(
            ORPHANS.uncalled_errors(found, "openttd_rust_dead | #975 Dead\n", ""),
            ["uncalled baseline cannot grow: openttd_rust_dead"],
        )
        row = "openttd_rust_dead | #975 Dead\n"
        self.assertEqual(ORPHANS.uncalled_errors(found, row, row), [])
        self.assertEqual(
            ORPHANS.uncalled_errors(
                found, "openttd_rust_dead | Dead\n", "openttd_rust_dead | Dead\n"
            ),
            ["row names no owner issue: openttd_rust_dead"],
        )
        self.assertTrue(ORPHANS.uncalled_errors(found, "", ""))

    def test_visibility_and_intervening_attributes(self) -> None:
        for visibility in ("", "pub ", "pub(crate) "):
            for attribute in (
                "",
                "#[allow(unsafe_code)]\n",
                '#[expect(\n    unsafe_code,\n    reason = "a [x]"\n)]\n#[inline]\n',
                "#[cfg(any([a], b))]\n",
            ):
                source = (
                    "#[unsafe(no_mangle)]\n"
                    + attribute
                    + visibility
                    + 'unsafe extern "C" fn openttd_rust_test() {}'
                )
                self.assertEqual(
                    ORPHANS.violations({"rust/lib.rs": source}),
                    {
                        "no declaration | openttd_rust_test",
                        "no production user | openttd_rust_test",
                    },
                )

    def test_instantiation_only_member_is_no_production_user(self) -> None:
        files = {
            "rust/lib.rs": export("reassign"),
            "src/rust/ffi.h": "uint32_t openttd_rust_reassign(List *, uint8_t, uint8_t);\n",
            "src/cargopacket.h": "class VehicleCargoList {\n"
            "\ttemplate <MoveToAction Tfrom, MoveToAction Tto> uint Reassign(uint amount);\n"
            "};\n",
            "src/rust/storage.hpp": "template <VehicleCargoList::MoveToAction Tfrom, "
            "VehicleCargoList::MoveToAction Tto>\n"
            "uint VehicleCargoList::Reassign(uint amount) "
            "{ return openttd_rust_reassign(this->state, Tfrom, Tto); }\n"
            "template uint VehicleCargoList::Reassign<VehicleCargoList::MTA_DELIVER, "
            "VehicleCargoList::MTA_KEEP>(uint);\n"
            "template uint VehicleCargoList::Reassign<VehicleCargoList::MTA_LOAD, "
            "VehicleCargoList::MTA_KEEP>(uint);\n",
            "src/tests/cargo.cpp": "void Test(VehicleCargoList &l) "
            "{ l.Reassign<VehicleCargoList::MTA_LOAD, VehicleCargoList::MTA_KEEP>(1); }\n",
        }
        self.assertEqual(
            ORPHANS.violations(files), {"no production user | openttd_rust_reassign"}
        )
        files["src/economy.cpp"] = (
            "void Load(VehicleCargoList &l) "
            "{ l.Reassign<VehicleCargoList::MTA_LOAD, VehicleCargoList::MTA_KEEP>(1); }\n"
        )
        self.assertEqual(ORPHANS.violations(files), set())

    def test_uncalled_plain_member_is_reported_not_enforced(self) -> None:
        files = {
            "rust/lib.rs": export("age"),
            "src/rust/ffi.h": "void openttd_rust_age(List *);\n",
            "src/cargopacket.h": "class VehicleCargoList {\n\tvoid AgeCargo();\n};\n",
            "src/rust/storage.hpp": "void VehicleCargoList::AgeCargo() "
            "{ openttd_rust_age(this->state); }\n",
            "src/script/api/script_list.cpp": "void ScriptList::Bound() "
            "{ openttd_rust_age(nullptr); }\n",
        }
        self.assertEqual(ORPHANS.violations(files), set())
        self.assertEqual(ORPHANS.violations(files, broad=True), set())
        del files["src/script/api/script_list.cpp"]  # Generated bindings call these.
        self.assertEqual(ORPHANS.violations(files), set())
        self.assertEqual(
            ORPHANS.scan(files, broad=True),
            {"no production user | openttd_rust_age": {"VehicleCargoList::AgeCargo"}},
        )
        files["src/vehicle.cpp"] = "void Tick(Vehicle *v) { v->cargo.AgeCargo(); }\n"
        self.assertEqual(ORPHANS.violations(files, broad=True), set())

    def test_cli_ratchet_and_stale_entries(self) -> None:
        with (
            tempfile.TemporaryDirectory() as directory,
            patch.object(ORPHANS, "ROOT", Path(directory)),
        ):
            root = Path(directory)
            initialize(
                root,
                {
                    "rust/lib.rs": export("orphan"),
                    "src/rust/ffi.h": "void openttd_rust_orphan();\n",
                    ORPHANS.BASELINE: "no production user | openttd_rust_orphan\n",
                },
            )

            def check() -> int:
                with (
                    patch.object(
                        sys, "argv", ["orphan-exports.py", "--base-ref", "HEAD"]
                    ),
                    contextlib.redirect_stdout(io.StringIO()),
                ):
                    return ORPHANS.main()

            self.assertEqual(check(), 0)
            (root / "rust/lib.rs").write_text(export("orphan") + export("new"))
            self.assertEqual(check(), 1)
            with (root / ORPHANS.BASELINE).open("a") as output:
                output.write(
                    "no production user | openttd_rust_new\nno declaration | openttd_rust_new\n"
                )
            self.assertEqual(check(), 1)  # Adding exemptions never fixes it.
            (root / "rust/lib.rs").write_text(export("orphan"))
            (root / "src/use.inc").write_text("void Run() { openttd_rust_orphan(); }")
            self.assertEqual(check(), 1)  # Retired exemptions must disappear.
            (root / ORPHANS.BASELINE).write_text("")
            self.assertEqual(check(), 0)

    def test_cli_reads_a_kept_fixture_outside_its_source_folders(self) -> None:
        """The ratchet scans src/ and rust/; a kept row's tools/ fixture still counts."""
        with (
            tempfile.TemporaryDirectory() as directory,
            patch.object(ORPHANS, "ROOT", Path(directory)),
        ):
            root = Path(directory)
            initialize(
                root,
                {
                    "rust/lib.rs": export("kept"),
                    "src/rust/ffi.h": "void openttd_rust_kept();\n",
                    "tools/probe.inc": "void Probe() { openttd_rust_kept(); }\n",
                    ORPHANS.KEPT_FIXTURES: "openttd_rust_kept | tools/probe.inc | #736\n",
                    ORPHANS.BASELINE: "",
                },
            )

            def check() -> int:
                with (
                    patch.object(
                        sys, "argv", ["orphan-exports.py", "--base-ref", "HEAD"]
                    ),
                    contextlib.redirect_stdout(io.StringIO()),
                ):
                    return ORPHANS.main()

            self.assertEqual(check(), 0)
            (root / "tools/probe.inc").write_text("void Probe() {}\n")
            self.assertEqual(check(), 1)

    def test_uncalled_baseline_only_shrinks(self) -> None:
        """#737 batch O: --report-uncalled is enforced against an owned baseline."""
        found = {"openttd_rust_age": "VehicleCargoList::AgeCargo"}
        row = "openttd_rust_age | #656 vehicle pool: fleet-console.cpp calls AgeCargo\n"
        self.assertEqual(ORPHANS.uncalled_errors(found, row, row), [])
        self.assertEqual(
            ORPHANS.uncalled_errors(found, "", ""),
            [
                "new export held only by uncalled members: openttd_rust_age (VehicleCargoList::AgeCargo)"
            ],
        )
        self.assertEqual(
            ORPHANS.uncalled_errors({}, row, row),
            ["remove retired row: openttd_rust_age"],
        )

    def test_cli_enforces_the_uncalled_baseline(self) -> None:
        files = {
            "rust/lib.rs": export("age"),
            "src/rust/ffi.h": "void openttd_rust_age(List *);\n",
            "src/cargopacket.h": "class VehicleCargoList {\n\tvoid AgeCargo();\n};\n",
            "src/rust/storage.hpp": "void VehicleCargoList::AgeCargo() "
            "{ openttd_rust_age(this->state); }\n",
            ORPHANS.BASELINE: "",
            ORPHANS.UNCALLED: "",
        }
        with (
            tempfile.TemporaryDirectory() as directory,
            patch.object(ORPHANS, "ROOT", Path(directory)),
        ):
            root = Path(directory)
            initialize(root, files)

            def check() -> int:
                with (
                    patch.object(
                        sys, "argv", ["orphan-exports.py", "--base-ref", "HEAD"]
                    ),
                    contextlib.redirect_stdout(io.StringIO()),
                ):
                    return ORPHANS.main()

            self.assertEqual(check(), 1)
            (root / ORPHANS.UNCALLED).write_text(
                "openttd_rust_age | #656 vehicle pool: fleet-console.cpp\n"
            )
            self.assertEqual(check(), 1)  # A new row is growth against the base.

    def test_operator_default_argument_and_objective_cpp_calls_are_uses(
        self,
    ) -> None:
        self.assertFalse(ORPHANS.declares("\n\tres << Cost(e);", "Cost", typed=True))
        self.assertTrue(
            ORPHANS.declares("\nstd::vector<int> Cost(int e);", "Cost", typed=True)
        )
        self.assertFalse(ORPHANS.declares("\n\tin >> Cost(e);", "Cost", typed=True))
        shifted = "std::array<int, 1 << 2> Dead();\nstd::array<int, 1 << 2> Dead() { return {}; }\n"
        self.assertTrue(
            ORPHANS.declares("std::array<int, 1 << 2> Dead();", "Dead", typed=True)
        )
        uncalled, _, _ = ORPHANS.uncalled_free_functions({"src/a.cpp": shifted})
        self.assertEqual(uncalled, {"Dead": "src/a.cpp:2"})
        files = {
            "src/engine_gui.cpp": "static std::string Cost(const Engine &e) { return {}; }\n"
            "void Preview(std::ostream &res)\n{\n\tres << Cost(e);\n}\n"
            "int Default() { return 1; }\n"
            "int Caller(int value = Default())\n{\n\treturn value;\n}\n"
            "void Hotkey(int key) {}\n"
            "int main() { Preview(out); Caller(); }\n",
            "src/video/cocoa/cocoa_wnd.mm": "- (void)touch:(id)item\n{\n"
            "\tHotkey(item.hotkey);\n}\n",
        }
        uncalled, _, _ = ORPHANS.uncalled_free_functions(files)
        self.assertEqual(uncalled, {})

    def test_baselines_batch_loading_and_missing_files(self) -> None:
        with (
            tempfile.TemporaryDirectory() as directory,
            patch.object(ORPHANS, "ROOT", Path(directory)),
        ):
            root = Path(directory)
            initialize(root, {ORPHANS.UNCALLED: "old | #1\n"})
            (root / ORPHANS.UNCALLED).write_text("new | #2\n")
            (root / ORPHANS.UNCALLED_FREE).write_text("seeded | #3\n")
            blobs = ORPHANS._git_blobs(
                "HEAD",
                (ORPHANS.UNCALLED, ORPHANS.UNCALLED_FREE, "tools"),
            )
            self.assertEqual(blobs, {ORPHANS.UNCALLED: "old | #1\n"})
            self.assertEqual(
                ORPHANS.baselines("HEAD", ORPHANS.UNCALLED, blobs),
                ("new | #2\n", "old | #1\n"),
            )
            self.assertEqual(
                ORPHANS.baselines("HEAD", ORPHANS.UNCALLED_FREE, blobs),
                ("seeded | #3\n", "seeded | #3\n"),
            )
            self.assertEqual(
                ORPHANS.baselines("HEAD", ORPHANS.UNCALLED_FUNCTIONS, blobs),
                ("", ""),
            )

    def test_the_gate_exempts_abi_checks_and_platform_entries(self) -> None:
        found = {
            "Dead": "src/a.cpp:1",
            "CheckAbi_ship_cmd": "src/ship_cmd.cpp:9",
            "WinMain": "src/os/windows/win32_main.cpp:47",
        }
        self.assertEqual(ORPHANS.refused_uncalled(found), {"Dead": "src/a.cpp:1"})

    def test_cli_refuses_a_function_left_uncalled(self) -> None:
        """A change that deletes a function's last caller deletes the function."""
        files = {
            "src/a.cpp": "void Live()\n{\n}\nint main() { Live(); }\n",
            ORPHANS.BASELINE: "",
            ORPHANS.UNCALLED_FREE: "",
        }
        with (
            tempfile.TemporaryDirectory() as directory,
            patch.object(ORPHANS, "ROOT", Path(directory)),
        ):
            root = Path(directory)
            initialize(root, files)

            def check() -> tuple[int, str]:
                output = io.StringIO()
                with (
                    patch.object(
                        sys, "argv", ["orphan-exports.py", "--base-ref", "HEAD"]
                    ),
                    contextlib.redirect_stdout(output),
                ):
                    return ORPHANS.main(), output.getvalue()

            self.assertEqual(check()[0], 0)
            (root / "src/a.cpp").write_text("void Live()\n{\n}\nint main() {}\n")
            code, output = check()
            self.assertEqual(code, 1)
            self.assertIn("new uncalled free function: Live (src/a.cpp:1)", output)
            (root / ORPHANS.UNCALLED_FREE).write_text("Live | #975 owner\n")
            code, output = check()
            self.assertEqual(code, 1)  # The baseline only shrinks.
            self.assertIn("uncalled-free-function baseline cannot grow: Live", output)
            (root / ORPHANS.UNCALLED_FREE).write_text("")
            (root / "src/a.cpp").write_text(
                "bool CheckAbi_a() { return true; }\nint main() {}\n"
            )
            self.assertEqual(check()[0], 0)

    def test_help_and_unknown_options_run_no_check(self) -> None:
        for argv, code in ((["--help"], 0), (["-h"], 0), (["--bsae-ref", "X"], 2)):
            output = io.StringIO()
            with (
                patch.object(sys, "argv", ["orphan-exports.py", *argv]),
                patch.object(ORPHANS, "check_uncalled") as check,
                patch.object(ORPHANS, "report_uncalled") as report,
                patch.object(ORPHANS.baseline_ratchet, "main") as ratchet,
                contextlib.redirect_stdout(output),
                contextlib.redirect_stderr(output),
                self.assertRaises(SystemExit) as raised,
            ):
                ORPHANS.main()
            self.assertEqual(raised.exception.code, code, argv)
            for checker in (check, report, ratchet):
                checker.assert_not_called()
        self.assertIn("--report-uncalled", output.getvalue())

    def test_options_reach_their_checks(self) -> None:
        with (
            patch.object(sys, "argv", ["orphan-exports.py", "--report-uncalled"]),
            patch.object(ORPHANS, "check_uncalled") as check,
            patch.object(ORPHANS, "report_uncalled", return_value=0) as report,
        ):
            self.assertEqual(ORPHANS.main(), 0)
        report.assert_called_once_with()
        check.assert_not_called()
        with (
            patch.object(sys, "argv", ["orphan-exports.py", "--base-ref", "base"]),
            patch.object(
                ORPHANS.stacked_base, "gate_base", return_value="fork"
            ) as fork,
            patch.object(ORPHANS, "check_uncalled", return_value=0) as check,
            patch.object(ORPHANS.baseline_ratchet, "main", return_value=1) as ratchet,
        ):
            self.assertEqual(ORPHANS.main(), 1)
        fork.assert_called_once()
        check.assert_called_once_with("fork")
        ratchet.assert_called_once()

    def test_shared_gate_matches_direct_gate_on_mm_ini_and_kept_fixtures(self) -> None:
        files = {
            "rust/lib.rs": export("mm_only") + export("ini_only") + export("kept_mm"),
            "src/rust/mm_only.h": 'extern "C" void openttd_rust_mm_only();',
            "src/rust/ini_only.h": 'extern "C" void openttd_rust_ini_only();',
            "src/widget.cpp": (
                "template <class T> void Widget::Run() { openttd_rust_mm_only(); }\n"
                "template void Widget::Run<int>();\n"
                "template <class T> void Settings::Load() { openttd_rust_ini_only(); }\n"
                "template void Settings::Load<int>();\n"
            ),
            "src/mac.mm": "void Use(Widget &w) { w.Run<int>(); }\n",
            "src/settings.ini": "var = s.Load<int>();\n",
        }
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            kept_path = root / "src/kept.mm"
            kept_path.parent.mkdir(parents=True)
            kept_path.write_text(
                'extern "C" void openttd_rust_kept_mm();\n'
                "void Keep() { openttd_rust_kept_mm(); }\n"
            )
            kept = (ORPHANS.KeptFixture("openttd_rust_kept_mm", "src/kept.mm", "#1"),)
            narrow = {
                k: v
                for k, v in files.items()
                if Path(k).suffix in {".cpp", ".h", ".hpp", ".inc", ".rs"}
            }
            with patch.object(ORPHANS, "ROOT", root):
                expected = ORPHANS.gate_violations(narrow, kept=kept)
                self.assertIn("no production user | openttd_rust_mm_only", expected)
                self.assertIn("no production user | openttd_rust_ini_only", expected)
                self.assertNotIn("no declaration | openttd_rust_kept_mm", expected)
                self.assertNotIn("no production user | openttd_rust_kept_mm", expected)
                prepared = ORPHANS._prepare(files)
                with patch.object(ORPHANS, "_SHARED_GATE", ({}, kept, set())):
                    ORPHANS._stash_shared_gate(prepared, files)
                    self.assertEqual(ORPHANS._SHARED_GATE[2], expected)
        # Also verify the non-extra-kept-fixture branch retains src/*.rs sources.
        rs_files = {
            "rust/lib.rs": export("src_rs"),
            "src/rust/src_rs.h": 'extern "C" void openttd_rust_src_rs();',
            "src/example.rs": "fn f() { openttd_rust_src_rs(); }\n",
            "src/unused.mm": "void Ignore() {}\n",
        }
        narrow_rs = {k: v for k, v in rs_files.items() if not k.endswith(".mm")}
        expected_rs = ORPHANS.gate_violations(narrow_rs, kept=())
        self.assertEqual(expected_rs, set())
        prepared_rs = ORPHANS._prepare(rs_files)
        with patch.object(ORPHANS, "_SHARED_GATE", ({}, (), set())):
            ORPHANS._stash_shared_gate(prepared_rs, rs_files)
            self.assertEqual(ORPHANS._SHARED_GATE[2], expected_rs)

    def test_persisted_mask_handles_utf8_bom_without_misalignment(self) -> None:
        import code_lines

        source = (
            "\ufeff#[unsafe(no_mangle)] /* inline */ "
            'pub extern "C" fn openttd_rust_bom() {}\n'
        )
        expected = code_lines._ordinary_mask(source, "rust", True)
        with tempfile.TemporaryDirectory() as directory:
            store = code_lines.Store(Path(directory), prefix="mask-spans")
            with patch.object(code_lines, "MASK_STORE", store):
                code_lines._without_comments.cache_clear()
                first = code_lines.without_comments(source, "rust/bom.rs", strings=True)
                second = code_lines.without_comments(
                    source, "rust/bom.rs", strings=True
                )
            code_lines._without_comments.cache_clear()
        self.assertEqual(first, expected)
        self.assertEqual(second, expected)
        self.assertEqual(store.added, {})
        violations = ORPHANS.violations({"rust/bom.rs": source})
        self.assertIn("no declaration | openttd_rust_bom", violations)
        self.assertIn("no production user | openttd_rust_bom", violations)

    def test_header_guards_and_directives_do_not_mask_first_declaration(self) -> None:
        files = {
            "src/company_func.h": (
                "#ifndef COMPANY_FUNC_H\n"
                "#define COMPANY_FUNC_H\n"
                "\n"
                '#include "command_type.h"\n'
                "#if defined(A) || \\\n"
                "    defined(B)\n"
                "#pragma once\n"
                "#endif\n"
                "\n"
                "void FirstDecl(int owner);\n"
                "void SecondDecl(int owner);\n"
                "#endif\n"
            ),
            "src/company.cpp": (
                "void FirstDecl(int owner) { (void)owner; }\n"
                "void SecondDecl(int owner) { (void)owner; }\n"
            ),
            "src/tests/company.cpp": 'TEST_CASE("x") { FirstDecl(0); }\n',
        }
        uncalled, test_only, _ = ORPHANS.uncalled_free_functions(files)
        self.assertEqual(uncalled, {"SecondDecl": "src/company.cpp:2"})
        self.assertEqual(test_only, {"FirstDecl": "src/company.cpp:1"})

    def test_statement_uses_pair_each_name_with_its_statement(self) -> None:
        pieces = "a b ab int void ( ) { } ; , return \n * &".split(" ")
        chance = random.Random(1)
        found = declared = 0
        for _ in range(4000):
            text = " ".join(chance.choices(pieces, k=chance.randrange(1, 40)))
            expected = [
                (name, statement)
                for statement in re.split(r"(?<=[;{}])", text)
                for name in re.findall(r"\b\w+\b", statement)
                if name in {"a", "ab"}
            ]
            uses = list(ORPHANS.statement_uses(text, {"a", "ab"}))
            self.assertEqual(uses, expected, text)
            found += len(uses)
            for name, statement in uses:
                for typed, pattern in (
                    (True, ORPHANS.DECLARES_TYPED),
                    (False, ORPHANS.DECLARES_UNTYPED),
                ):
                    # The early refusals hold only where the pattern refuses too.
                    if ORPHANS.declares(statement, name, typed):
                        declared += 1
                    elif (match := pattern.fullmatch(statement)) and match[2] == name:
                        self.assertIn(statement.split()[0], ORPHANS.CALL_FREE)
        self.assertGreater(found, 1000)
        self.assertGreater(declared, 10)

    def test_define_macro_replacement_bodies_stay_scanned(self) -> None:
        files = {
            "src/macros.h": (
                "#ifndef MACROS_H\n"
                "#define MACROS_H\n"
                "#define CALL_SINGLE(x) SingleMacroTarget(x)\n"
                "#define CALL_MULTI(x) \\\n"
                "    MultiMacroTarget(x)\n"
                "#define ALIAS AliasMacroTarget\n"
                "#endif\n"
            ),
            "src/macros.cpp": (
                "void SingleMacroTarget(int x) { (void)x; }\n"
                "void MultiMacroTarget(int x) { (void)x; }\n"
                "void AliasMacroTarget() {}\n"
            ),
        }
        uncalled, test_only, _ = ORPHANS.uncalled_free_functions(files)
        self.assertEqual(uncalled, {})
        self.assertEqual(test_only, {})

    def test_permanent_abi_export_requires_boundary_header_and_live_probe(self) -> None:
        abi_export = export("abi_layout_named")
        header = (
            'extern "C" size_t openttd_rust_abi_layout_named('
            "const char *name, size_t item);\n"
        )
        # Passes when declared in src/rust/abi_ffi.h and called in either probe.
        for probe_path in (
            "src/tests/abi_layout.hpp",
            "tools/migration/windows-abi.cpp",
        ):
            files = {
                "rust/lib.rs": abi_export,
                "src/rust/abi_ffi.h": header,
                probe_path: 'void Probe() { openttd_rust_abi_layout_named("x", 0); }\n',
            }
            self.assertEqual(ORPHANS.violations(files), set(), probe_path)

        # Removing the last live probe caller fails, including comments/strings/decls.
        for probe_source in (
            "void Probe() {}\n",
            '// openttd_rust_abi_layout_named("x", 0);\n',
            'const char *s = "openttd_rust_abi_layout_named";\n',
            'extern "C" size_t openttd_rust_abi_layout_named(const char *, size_t);\n',
        ):
            files = {
                "rust/lib.rs": abi_export,
                "src/rust/abi_ffi.h": header,
                "src/tests/abi_layout.hpp": probe_source,
                "tools/migration/windows-abi.cpp": "void Probe() {}\n",
            }
            self.assertEqual(
                ORPHANS.violations(files),
                {"no production user | openttd_rust_abi_layout_named"},
                probe_source,
            )

        # Declaring only outside src/rust/abi_ffi.h fails even with a live probe.
        live_probe = 'void Probe() { openttd_rust_abi_layout_named("x", 0); }\n'
        for other_header in ("src/other.h", "src/rust/other_ffi.h"):
            files = {
                "rust/lib.rs": abi_export,
                other_header: header,
                "src/tests/abi_layout.hpp": live_probe,
            }
            self.assertEqual(
                ORPHANS.violations(files),
                {"no production user | openttd_rust_abi_layout_named"},
                other_header,
            )

        # Removing the declaration completely reports both violations.
        files = {
            "rust/lib.rs": abi_export,
            "src/tests/abi_layout.hpp": live_probe,
        }
        self.assertEqual(
            ORPHANS.violations(files),
            {
                "no declaration | openttd_rust_abi_layout_named",
                "no production user | openttd_rust_abi_layout_named",
            },
        )

    def test_cli_reads_permanent_abi_probe_outside_src(self) -> None:
        """The ratchet loads tools/migration/windows-abi.cpp for permanent ABI exports."""
        with (
            tempfile.TemporaryDirectory() as directory,
            patch.object(ORPHANS, "ROOT", Path(directory)),
        ):
            root = Path(directory)
            initialize(
                root,
                {
                    "rust/lib.rs": export("abi_layout_named"),
                    "src/rust/abi_ffi.h": (
                        'extern "C" size_t openttd_rust_abi_layout_named('
                        "const char *name, size_t item);\n"
                    ),
                    "tools/migration/windows-abi.cpp": (
                        'void Probe() { openttd_rust_abi_layout_named("x", 0); }\n'
                    ),
                    ORPHANS.BASELINE: "",
                },
            )

            def check() -> tuple[int, str]:
                output = io.StringIO()
                with (
                    patch.object(
                        sys, "argv", ["orphan-exports.py", "--base-ref", "HEAD"]
                    ),
                    contextlib.redirect_stdout(output),
                ):
                    return ORPHANS.main(), output.getvalue()

            self.assertEqual(check()[0], 0)
            (root / "tools/migration/windows-abi.cpp").write_text("void Probe() {}\n")
            code, output = check()
            self.assertEqual(code, 1)
            self.assertIn("no production user | openttd_rust_abi_layout_named", output)

    def test_real_orphan_export_baseline_is_empty(self) -> None:
        self.assertEqual((ORPHANS.ROOT / ORPHANS.BASELINE).read_bytes(), b"")


if __name__ == "__main__":
    unittest.main()
