#!/usr/bin/env python3
"""Unit tests for tools/update-third-party-notices.py."""

from __future__ import annotations

import hashlib
import importlib.util
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location(
    "update_third_party_notices", ROOT / "tools/update-third-party-notices.py"
)
assert SPEC and SPEC.loader
MOD = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = MOD
SPEC.loader.exec_module(MOD)


def fake_package(
    directory: Path,
    crate: str,
    license_expr: str,
    files: dict[str, str],
    *,
    source: str | None = "registry+https://github.com/rust-lang/crates.io-index",
) -> dict[str, object]:
    name, version = crate.rsplit("-", 1)
    pkg_dir = directory / crate
    pkg_dir.mkdir(parents=True, exist_ok=True)
    for filename, content in files.items():
        (pkg_dir / filename).write_text(content, encoding="utf-8")
    return {
        "name": name,
        "version": version,
        "source": source,
        "license": license_expr,
        "license_file": None,
        "manifest_path": str(pkg_dir / "Cargo.toml"),
    }


class UpdateThirdPartyNoticesTests(unittest.TestCase):
    def test_selects_mit_unicode_and_bsd_and_preserves_manual_tail(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            metadata = {
                "packages": [
                    fake_package(
                        root,
                        "local-crate-0.1.0",
                        "GPL-2.0",
                        {"COPYING": "GPL text"},
                        source=None,
                    ),
                    fake_package(
                        root,
                        "dual-crate-1.2.3",
                        "MIT OR Apache-2.0",
                        {
                            "LICENSE-MIT": "MIT text  \r\n",
                            "LICENSE-APACHE": "Apache license body",
                        },
                    ),
                    fake_package(
                        root,
                        "unicode-crate-0.5.0",
                        "(MIT OR Apache-2.0) AND Unicode-3.0",
                        {
                            "LICENSE-MIT": "MIT body\n",
                            "LICENSE-UNICODE": "Unicode body\n",
                        },
                    ),
                    fake_package(
                        root,
                        "bsd-crate-2.0.0",
                        "BSD-3-Clause",
                        {"LICENSE": "BSD body\n"},
                    ),
                ]
            }
            notices = root / "THIRD_PARTY_NOTICES.txt"
            manual = (
                f"{MOD.BANNER}\nManual attribution section\n{MOD.BANNER}\n"
                "Hand-written note.\n"
            )
            notices.write_text(f"{MOD.PREAMBLE}\n\n\n{manual}", encoding="utf-8")

            digest = hashlib.sha256(manual.strip().encode()).hexdigest()
            with (
                patch.object(MOD, "cargo_metadata", return_value=metadata),
                patch.object(MOD, "MANUAL_SHA256", digest),
            ):
                self.assertEqual(MOD.check_or_write(root, notices, write=False), 1)
                self.assertEqual(MOD.check_or_write(root, notices, write=True), 0)
                self.assertEqual(MOD.check_or_write(root, notices, write=False), 0)
                # Without its hand-written section, or with another, it fails.
                whole = notices.read_text(encoding="utf-8")
                for damaged in (
                    whole.replace(manual, ""),
                    whole.replace("Hand-written", "Edited"),
                ):
                    notices.write_text(damaged, encoding="utf-8")
                    for write in (False, True):
                        self.assertEqual(MOD.check_or_write(root, notices, write), 1)
                    self.assertEqual(notices.read_text(encoding="utf-8"), damaged)
                notices.write_text(whole, encoding="utf-8")

            rendered = notices.read_text(encoding="utf-8")
            self.assertNotIn("local-crate-0.1.0", rendered)
            self.assertIn("bsd-crate-2.0.0", rendered)
            self.assertIn("dual-crate-1.2.3", rendered)
            self.assertIn("MIT text\n", rendered)
            self.assertNotIn("Apache license body", rendered)
            self.assertIn("MIT body\n\nUnicode body", rendered)
            self.assertIn("Manual attribution section", rendered)
            self.assertLess(
                rendered.index("bsd-crate-2.0.0"), rendered.index("dual-crate-1.2.3")
            )
            self.assertLess(
                rendered.index("unicode-crate-0.5.0"),
                rendered.index("Manual attribution section"),
            )

    def test_honors_explicit_license_file(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            pkg = fake_package(
                root,
                "custom-0.1.0",
                "",
                {"CUSTOM-LICENSE": "Custom text\n"},
            )
            pkg["license_file"] = "CUSTOM-LICENSE"
            collected = MOD.collect_packages({"packages": [pkg]})
            self.assertEqual(len(collected), 1)
            self.assertEqual(collected[0].body, "Custom text")

    def test_appends_copyright_footer_after_license(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            pkg = fake_package(
                root,
                "fiat-crypto-0.3.0",
                "MIT OR Apache-2.0 OR BSD-1-Clause",
                {
                    "LICENSE-MIT": "MIT body\n",
                    "COPYRIGHT": "SPDX-License-Identifier: MIT OR Apache-2.0 OR BSD-1-Clause\n\nTri-license note.\n",
                },
            )
            collected = MOD.collect_packages({"packages": [pkg]})
            self.assertEqual(len(collected), 1)
            self.assertEqual(
                collected[0].body,
                "MIT body\n\nSPDX-License-Identifier: MIT OR Apache-2.0 OR BSD-1-Clause\n\nTri-license note.",
            )


if __name__ == "__main__":
    unittest.main()
