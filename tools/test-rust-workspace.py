#!/usr/bin/env python3
"""Unit tests for tools/check-rust-workspace.py."""

import importlib.util
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location(
    "check_rust_workspace", ROOT / "tools/check-rust-workspace.py"
)
assert SPEC is not None and SPEC.loader is not None
MODULE = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = MODULE
SPEC.loader.exec_module(MODULE)


def write_tree(root: Path, files: dict[str, str]) -> None:
    for rel, content in files.items():
        path = root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content, encoding="utf-8")


BASE_WORKSPACE = """[workspace]
members = ["rust/demo"]
resolver = "3"

[workspace.package]
edition = "2024"
rust-version = "1.99"
license = "GPL-2.0-only"

[workspace.dependencies]
foo = { version = "=1.2.3", default-features = false }
"""

BASE_MEMBER = """[package]
name = "demo"
version = "0.1.0"
edition.workspace = true
rust-version.workspace = true
license.workspace = true
publish = false

[lints]
workspace = true

[dependencies]
foo = { workspace = true }
"""


class CheckRustWorkspaceTests(unittest.TestCase):
    def test_valid_workspace_passes(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_tree(
                root,
                {
                    "Cargo.toml": BASE_WORKSPACE,
                    "rust/demo/Cargo.toml": BASE_MEMBER,
                    "rust/demo/src/lib.rs": "pub fn f() { let _ = foo::bar(); }\n",
                },
            )
            self.assertEqual(MODULE.check_all(root), [])

    def test_unlisted_member_and_inline_dep_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_tree(
                root,
                {
                    "Cargo.toml": BASE_WORKSPACE,
                    "rust/demo/Cargo.toml": BASE_MEMBER.replace(
                        "foo = { workspace = true }", 'foo = "=1.2.3"'
                    ),
                    "rust/demo/src/lib.rs": "pub fn f() { let _ = foo::bar(); }\n",
                    "rust/extra/Cargo.toml": BASE_MEMBER.replace("demo", "extra"),
                },
            )
            errors = MODULE.check_all(root)
            self.assertTrue(any("rust/extra/Cargo.toml" in e for e in errors), errors)
            self.assertTrue(
                any("must inherit workspace = true" in e for e in errors), errors
            )

    def test_unpinned_or_default_features_dep_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            ws = BASE_WORKSPACE.replace(
                'foo = { version = "=1.2.3", default-features = false }',
                'foo = { version = "1.2.3" }',
            )
            write_tree(
                root,
                {
                    "Cargo.toml": ws,
                    "rust/demo/Cargo.toml": BASE_MEMBER,
                    "rust/demo/src/lib.rs": "pub fn f() { let _ = foo::bar(); }\n",
                },
            )
            errors = MODULE.check_all(root)
            self.assertTrue(any("exact '=x.y.z' pin" in e for e in errors), errors)
            self.assertTrue(
                any("default-features = false" in e for e in errors), errors
            )

    def test_unused_dependency_and_glob_reexport_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_tree(
                root,
                {
                    "Cargo.toml": BASE_WORKSPACE,
                    "rust/demo/Cargo.toml": BASE_MEMBER,
                    "rust/demo/src/lib.rs": "mod inner { pub struct A; }\npub use inner::*;\n",
                },
            )
            errors = MODULE.check_all(root)
            self.assertTrue(any("unused dependency 'foo'" in e for e in errors), errors)
            self.assertTrue(
                any("glob re-export is forbidden" in e for e in errors), errors
            )

    def test_commented_glob_reexport_ignored(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_tree(
                root,
                {
                    "Cargo.toml": BASE_WORKSPACE,
                    "rust/demo/Cargo.toml": BASE_MEMBER,
                    "rust/demo/src/lib.rs": "// pub use inner::*;\npub fn f() { let _ = foo::bar(); }\n",
                },
            )
            self.assertEqual(MODULE.check_all(root), [])


if __name__ == "__main__":
    unittest.main()
