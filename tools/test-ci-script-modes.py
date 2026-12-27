#!/usr/bin/env python3
"""Exercise the script API's mode enforcement check on the real API sources."""

import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CHECK = ROOT / ".github/script-missing-mode-enforcement.py"
CPP = "src/script/api"
RUST = "rust/openttd-kernels/src"


class ScriptModeTests(unittest.TestCase):
    def setUp(self) -> None:
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        for folder, pattern in ((CPP, "*.cpp"), (RUST, "script_*.rs")):
            (self.root / folder).mkdir(parents=True)
            for path in (ROOT / folder).glob(pattern):
                shutil.copy(path, self.root / folder)

    def check(self) -> tuple[int, str]:
        result = subprocess.run(
            [sys.executable, str(CHECK)], cwd=self.root, capture_output=True, text=True
        )
        self.assertEqual(result.stderr, "")
        return result.returncode, result.stdout

    def test_the_api_passes(self) -> None:
        code, output = self.check()
        self.assertEqual(code, 0, output)
        self.assertRegex(output, r"^OK \(\d+ functions\)$")

    def test_a_removed_guard_fails(self) -> None:
        for path, function, guard, reported in (
            # A Rust body that plans a command, and the C++ wrapper it answers to.
            (
                f"{RUST}/script_airport.rs",
                "fn remove_airport(",
                "enforce_company_mode_valid(",
                "ScriptAirport::RemoveAirport",
            ),
            # A Rust body that reads the script's company.
            (
                f"{RUST}/script_sign.rs",
                "fn is_valid_sign(",
                "enforce_deity_or_company_mode_valid(",
                "ScriptSign::IsValidSign",
            ),
            # A helper that holds the guard of several bodies.
            (
                f"{RUST}/script_order.rs",
                "fn enforce_primary_vehicle(",
                "enforce_company_mode_valid(",
                "ScriptOrder::UnshareOrders",
            ),
            # The one caller without a guard of a helper that leaves it to its callers.
            (
                f"{RUST}/script_company.rs",
                "fn reset_max_loan_amount_for_company(",
                "enforce_deity_mode(",
                "ScriptCompany::ResetMaxLoanAmountForCompany",
            ),
            # A native guard before a Rust body.
            (
                f"{CPP}/script_vehiclelist.cpp",
                "ScriptVehicleList_Station::ScriptVehicleList_Station(",
                "EnforceDeityOrCompanyModeValid_Void(",
                "ScriptVehicleList_Station::ScriptVehicleList_Station",
            ),
            # A Rust body whose command has a text of the script.
            (
                f"{RUST}/script_gamesettings.rs",
                "fn set_value(",
                "enforce_deity_or_company_mode_valid(",
                "ScriptGameSettings::SetValue",
            ),
        ):
            with self.subTest(function=function):
                source = self.root / path
                text = source.read_text()
                start = text.index(guard, text.index(function))
                source.write_text(text[:start] + "allow(" + text[start + len(guard) :])
                code, output = self.check()
                source.write_text(text)
                self.assertEqual(code, 1, output)
                self.assertIn(reported, output)

    def test_a_scan_that_misses_the_ported_api_fails(self) -> None:
        for path in (self.root / RUST).iterdir():
            path.unlink()
        code, output = self.check()
        self.assertEqual(code, 1, output)
        self.assertIn("expected at least", output)


if __name__ == "__main__":
    unittest.main()
