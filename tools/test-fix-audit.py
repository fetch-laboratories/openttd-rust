#!/usr/bin/env python3
"""Unit tests for tools/fix_audit.py (#1729)."""

from __future__ import annotations

import importlib
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

try:
    importlib.import_module("tree_sitter")
    importlib.import_module("tree_sitter_rust")
except ImportError:
    os.execvp(
        "uv",
        [
            "uv",
            "run",
            "--no-project",
            "--with",
            "tree-sitter==0.25.2",
            "--with",
            "tree-sitter-rust==0.24.0",
            "python3",
            *sys.argv,
        ],
    )

TOOLS = Path(__file__).resolve().parent
sys.path.insert(0, str(TOOLS))

fix_audit = importlib.import_module("fix_audit")


def _git(cwd: Path, *args: str) -> str:
    return subprocess.check_output(["git", *args], cwd=cwd, text=True).strip()


def _init_repo(root: Path, base_files: dict[str, str]) -> str:
    _git(root, "init", "-b", "rust-migration")
    _git(root, "config", "user.email", "test@example.com")
    _git(root, "config", "user.name", "Test")
    for rel, content in base_files.items():
        path = root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content)
    _git(root, "add", ".")
    _git(root, "commit", "-m", "Base commit")
    return _git(root, "rev-parse", "HEAD")


def _commit(root: Path, updates: dict[str, str], message: str) -> str:
    for rel, content in updates.items():
        path = root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content)
    _git(root, "add", ".")
    _git(root, "commit", "-m", message)
    return _git(root, "rev-parse", "HEAD")


class FixAuditTests(unittest.TestCase):
    def test_detects_all_mechanical_blockers_and_respects_guards(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            base = _init_repo(
                root,
                {
                    "rust/openttd-kernels/src/base_media.rs": (
                        "layouts! {\n"
                        "    #[derive(Clone, Debug)]\n"
                        '    "OpenTTDSong" ["base_media"] => pub struct Song {\n'
                        "        pub title: NativeVec<u8>,\n"
                        "    }\n"
                        "}\n"
                    ),
                    "rust/openttd-kernels/src/existing.rs": (
                        "pub fn get_status_text() -> u32 { 1 }\n"
                    ),
                },
            )
            fix = _commit(
                root,
                {
                    "rust/openttd-kernels/src/bad.rs": (
                        "#[derive(Clone, Debug)]\n"
                        "pub struct Entry { pub song: Song }\n"
                        "\n"
                        '#[expect(unsafe_code, reason = "borrows global")]\n'
                        "pub(crate) fn with_resolutions<R>(f: impl FnOnce(&[u32]) -> R) -> R {\n"
                        "    f(unsafe { &*PTR })\n"
                        "}\n"
                        "\n"
                        '#[expect(unsafe_code, reason = "guarded borrow")]\n'
                        "pub(crate) fn with_guarded<R>(f: impl FnOnce(&mut u32) -> R) -> R {\n"
                        "    f(&mut unsafe { &*CELL.get() }.borrow_mut())\n"
                        "}\n"
                        "\n"
                        '#[expect(unsafe_code, reason = "caller lifetime")]\n'
                        "pub(crate) fn token<'a>(p: *const u8) -> &'a [u8] {\n"
                        "    unsafe { std::slice::from_raw_parts(p, 1) }\n"
                        "}\n"
                        "\n"
                        "#[allow(unsafe_code)]\n"
                        "fn raw_allow() {}\n"
                        "\n"
                        "fn build_flow(st: St, mut show: impl FnMut(u32)) {\n"
                        "    unsafe { st.with_flows(|_| { show(1); }); }\n"
                        "}\n"
                        "\n"
                        "fn copy_list(a: &mut Vec<Entry>, b: &Vec<Entry>) {\n"
                        "    a.clone_from(b);\n"
                        "}\n"
                        "\n"
                        "fn get_status_text() -> u32 { 2 }\n"
                        "const CO_E_NOTINITIALIZED: i32 = 0x8004_01F0_u32 as i32;\n"
                        "fn added_alloc_and_assert(x: &[u8]) -> Vec<u8> {\n"
                        "    native_assert!(!x.is_empty());\n"
                        "    x.to_vec()\n"
                        "}\n"
                        "\n"
                        "#[cfg(test)]\n"
                        "mod tests {\n"
                        "    fn initialized_bytes(buf: &[MaybeUninit<u8>]) -> Vec<u8> {\n"
                        "        buf.iter().map(|b| unsafe { b.assume_init() }).collect()\n"
                        "    }\n"
                        "    #[test]\n"
                        "    fn test_only_assert_and_clone() {\n"
                        "        let v = vec![1].clone();\n"
                        "        assert_eq!(v.len(), 1);\n"
                        "    }\n"
                        "}\n"
                    ),
                    "src/video/video_driver.cpp": (
                        "void EnumRates() {\n"
                        "    std::vector<int> rates;\n"
                        "    rates.push_back(60);\n"
                        "}\n"
                    ),
                },
                "Fix: introduce every defect class",
            )
            result = fix_audit.audit_commits(
                [fix],
                fix,
                base,
                root,
                stage1_reports=[
                    "## Findings\n- **Major** `bad.rs:10` test Stage-1 Major.\n"
                ],
            )
            kinds = {b.kind for b in result.blockers}
            self.assertEqual(
                kinds,
                {
                    "safe_closure_unsafe",
                    "safe_unbounded_lifetime",
                    "allow_unsafe_code",
                    "safe_closure_in_unsafe",
                    "clone_from_derived_heap",
                    "safe_assume_init",
                },
            )
            # RefCell-guarded `with_guarded` must NOT be flagged.
            self.assertNotIn("with_guarded", {b.name for b in result.blockers})
            # Duplicate symbol + hex literal detected.
            dup_texts = "\n".join(s.text for s in result.dup_symbols)
            self.assertIn("fn get_status_text also exists at", dup_texts)
            self.assertIn("const CO_E_NOTINITIALIZED uses hex literal", dup_texts)
            # Production alloc/assert include Rust + C++, exclude inline #[cfg(test)].
            self.assertEqual(len(result.assertions), 1)
            self.assertIn("native_assert!", result.assertions[0].text)
            alloc_paths = {s.path for s in result.allocations}
            self.assertEqual(
                alloc_paths,
                {"rust/openttd-kernels/src/bad.rs", "src/video/video_driver.cpp"},
            )
            # Stage-1 Major extracted.
            self.assertEqual(len(result.stage1_majors), 1)

    def test_delegated_safe_closure_unsafe_detected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            base = _init_repo(root, {"rust/openttd-kernels/src/lib.rs": ""})
            fix = _commit(
                root,
                {
                    "rust/openttd-kernels/src/content.rs": (
                        "fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> R {\n"
                        "    f(unsafe { &mut *STATE.get() })\n"
                        "}\n"
                        "pub(crate) fn read_info<R>(f: impl FnOnce(&Info) -> R) -> R {\n"
                        "    with_state(|s| f(&s.info))\n"
                        "}\n"
                    )
                },
                "Fix: add delegated closure borrow",
            )
            result = fix_audit.audit_blockers_at_head(fix, base, root)
            self.assertEqual(
                [(b.kind, b.name) for b in result.blockers],
                [("safe_closure_unsafe", "read_info")],
            )

    def test_clean_small_fix_needs_no_audit_and_cli_exits_zero(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            base = _init_repo(
                root,
                {
                    "rust/openttd-kernels/src/clean.rs": "pub fn answer() -> u32 { 41 }\n",
                },
            )
            fix = _commit(
                root,
                {
                    "rust/openttd-kernels/src/clean.rs": "pub fn answer() -> u32 { 42 }\n",
                },
                "Fix: return 42",
            )
            proc = subprocess.run(
                [
                    sys.executable,
                    str(TOOLS / "fix_audit.py"),
                    "--commits",
                    fix,
                    "--head",
                    fix,
                    "--base-ref",
                    base,
                    "--repo-root",
                    str(root),
                    "--json",
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(proc.returncode, 0, proc.stderr)
            payload = json.loads(proc.stdout)
            self.assertEqual(payload["blockers"], [])
            self.assertFalse(payload["needs_audit"])

    def test_reverted_base_line_is_not_flagged_as_blocker(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            base_src = (
                '#[expect(unsafe_code, reason = "legacy")]\n'
                "pub(crate) fn legacy_with<R>(f: impl FnOnce(&mut u32) -> R) -> R {\n"
                "    f(unsafe { &mut *PTR })\n"
                "}\n"
            )
            base = _init_repo(root, {"rust/openttd-kernels/src/legacy.rs": base_src})
            _commit(
                root,
                {
                    "rust/openttd-kernels/src/legacy.rs": base_src.replace(
                        "pub(crate)", "pub"
                    )
                },
                "Draft: widen visibility",
            )
            revert = _commit(
                root,
                {"rust/openttd-kernels/src/legacy.rs": base_src},
                "Fix: revert back to pub(crate)",
            )
            result = fix_audit.audit_commits([revert], revert, base, root)
            self.assertEqual(result.blockers, [])

    def test_allow_unsafe_inner_attribute_and_second_allow_in_legacy_file(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            legacy = "#[allow(unsafe_code)]\nfn old_fn() {}\n"
            base = _init_repo(
                root, {"rust/openttd-kernels/src/legacy_allow.rs": legacy}
            )
            fix = _commit(
                root,
                {
                    "rust/openttd-kernels/src/legacy_allow.rs": (
                        legacy + "\n#[allow(unsafe_code)]\nfn added_fn() {}\n"
                    ),
                    "rust/openttd-kernels/src/inner_allow.rs": (
                        "#![allow(unsafe_code)]\npub fn foo() {}\n"
                    ),
                },
                "Fix: add inner and second allow(unsafe_code)",
            )
            head_res = fix_audit.audit_blockers_at_head(fix, base, root)
            commit_res = fix_audit.audit_commits([fix], fix, base, root)
            for res in (head_res, commit_res):
                paths = sorted(
                    b.path for b in res.blockers if b.kind == "allow_unsafe_code"
                )
                self.assertEqual(
                    paths,
                    [
                        "rust/openttd-kernels/src/inner_allow.rs",
                        "rust/openttd-kernels/src/legacy_allow.rs",
                    ],
                )

    def test_owned_return_unsafe_helper_and_where_for_lifetime_do_not_false_block(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            base = _init_repo(root, {"rust/openttd-kernels/src/lib.rs": ""})
            fix = _commit(
                root,
                {
                    "rust/openttd-kernels/src/config.rs": (
                        "fn file_name(ptr: *const u8) -> Vec<u8> {\n"
                        "    unsafe { std::slice::from_raw_parts(ptr, 4) }.to_vec()\n"
                        "}\n"
                        "pub(crate) fn get_grf_preset_list(mut cb: impl FnMut(&[u8])) {\n"
                        "    let owned = file_name(std::ptr::null());\n"
                        "    cb(&owned);\n"
                        "}\n"
                        "pub(crate) fn with_where<F>(f: F) -> usize\n"
                        "where\n"
                        "    F: for<'a> FnOnce(&'a u8) -> usize,\n"
                        "{\n"
                        "    let x = unsafe { 1_u8 };\n"
                        "    f(&x)\n"
                        "}\n"
                    )
                },
                "Fix: add sound owned-return helper caller and where-bound fn",
            )
            self.assertEqual(
                fix_audit.audit_blockers_at_head(fix, base, root).blockers, []
            )
            self.assertEqual(
                fix_audit.audit_commits([fix], fix, base, root).blockers, []
            )

    def test_clone_from_precision_line_shift_string_and_test_files(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            base_mod = (
                "#[derive(Clone, Debug)]\n"
                "pub struct Item { pub label: String }\n"
                "#[derive(Clone, Copy)]\n"
                "pub struct TileView<'w> { pub world: &'w World }\n"
                "pub struct Holder {\n"
                "    items: Vec<Item>,\n"
                "    tiles: Vec<TileView<'static>>,\n"
                "    name: String,\n"
                "}\n"
                "impl Holder {\n"
                "    fn existing_copy(&mut self, other: &Self) {\n"
                "        self.items.clone_from(&other.items);\n"
                "    }\n"
                "}\n"
            )
            base = _init_repo(
                root,
                {
                    "rust/openttd-kernels/src/town/tunnel_tests.rs": (
                        "#[derive(Clone)]\n"
                        "pub struct World { pub tiles: HashMap<u32, u32> }\n"
                    ),
                    "rust/openttd-kernels/src/holder.rs": base_mod,
                },
            )
            # Insert a comment above untouched existing_copy, add String::clone_from and
            # Vec<CopyStruct>::clone_from: NONE should hard-block.
            fix = _commit(
                root,
                {
                    "rust/openttd-kernels/src/holder.rs": (
                        "// shifted line 1\n"
                        "// shifted line 2\n"
                        + base_mod.replace(
                            "}\n",
                            "    fn copy_name_and_tiles(&mut self, other: &Self) {\n"
                            "        self.name.clone_from(&other.name);\n"
                            "        self.tiles.clone_from(&other.tiles);\n"
                            "    }\n"
                            "}\n",
                            1,
                        )
                    )
                },
                "Fix: shift lines and add String and Copy-vec clone_from",
            )
            self.assertEqual(
                fix_audit.audit_blockers_at_head(fix, base, root).blockers, []
            )
            self.assertEqual(
                fix_audit.audit_commits([fix], fix, base, root).blockers, []
            )


if __name__ == "__main__":
    unittest.main()
