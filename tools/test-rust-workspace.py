#!/usr/bin/env python3
"""Unit tests for tools/check-rust-workspace.py."""

import importlib.util
import subprocess
import sys
import tempfile
import threading
import unittest
from pathlib import Path
from unittest.mock import patch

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


def ends(combos: list[tuple[str, ...]]) -> list[tuple[str, ...]]:
    """What a local run checks of the combinations: no feature, and all of them."""
    return [combos[0], combos[-1]]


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
                    "rust/demo/src/lib.rs": (
                        "// pub use inner::*;\n"
                        'const S: &str = "pub use inner::*;";\n'
                        "pub fn f() { let _ = (S, foo::bar()); }\n"
                    ),
                },
            )
            self.assertEqual(MODULE.check_all(root), [])

    def test_commented_dependency_and_obscured_glob_reexport_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_tree(
                root,
                {
                    "Cargo.toml": BASE_WORKSPACE,
                    "rust/demo/Cargo.toml": BASE_MEMBER,
                    "rust/demo/src/lib.rs": (
                        "// foo::bar();\n"
                        "mod inner { pub struct A; }\n"
                        "pub /* comment */ (crate) use inner::*;\n"
                    ),
                },
            )
            errors = MODULE.check_all(root)
            self.assertTrue(any("unused dependency 'foo'" in e for e in errors), errors)
            self.assertTrue(
                any("glob re-export is forbidden" in e for e in errors), errors
            )

    def test_additive_feature_sets_bounds_growth(self) -> None:
        self.assertEqual(MODULE.additive_feature_sets([]), [])
        self.assertEqual(MODULE.additive_feature_sets(["a"]), [(), ("a",)])
        self.assertEqual(
            MODULE.additive_feature_sets(["b", "a"]),
            [(), ("a",), ("b",), ("a", "b")],
        )
        self.assertEqual(
            MODULE.additive_feature_sets(["c", "a", "b"]),
            [
                (),
                ("a",),
                ("b",),
                ("c",),
                ("a", "b"),
                ("a", "c"),
                ("b", "c"),
                ("a", "b", "c"),
            ],
        )
        self.assertEqual(
            len(MODULE.additive_feature_sets(["d", "c", "b", "a"])),
            12,
        )
        kit = MODULE.additive_feature_sets(["d", "c", "b", "a", "test-kit"])
        self.assertEqual(len(kit), 13)
        self.assertIn(("test-kit",), kit)
        self.assertIn(("a", "b", "c", "d", "test-kit"), kit)

    def test_additive_feature_sets_keep_only_the_given_pairs(self) -> None:
        self.assertEqual(
            MODULE.additive_feature_sets(["c", "a", "b"], {("a", "c")}),
            [(), ("a",), ("b",), ("c",), ("a", "c"), ("a", "b", "c")],
        )
        self.assertEqual(
            MODULE.additive_feature_sets(["c", "a", "b"], set()),
            [(), ("a",), ("b",), ("c",), ("a", "b", "c")],
        )

    def test_distinct_feature_sets_drop_what_cargo_turns_on_already(self) -> None:
        table = {"a": [], "b": ["a"], "c": ["b", "dep:foo"]}
        combos = [(), ("a",), ("b",), ("c",), ("a", "b"), ("a", "c"), ("a", "b", "c")]
        self.assertEqual(
            MODULE.distinct_feature_sets(combos, table),
            [(), ("a",), ("b",), ("c",)],
        )

    def test_gated_feature_pairs_follow_gates_modules_macros_and_build_code(
        self,
    ) -> None:
        features = [*"abcdefghij", "test-kit"]
        with tempfile.TemporaryDirectory() as tmp:
            crate = Path(tmp) / "demo"
            write_tree(
                crate,
                {
                    # A gated `mod name;` meets nothing in the file that holds it.
                    "src/lib.rs": (
                        '#[cfg(feature = "a")]\nmod a_mod;\n'
                        '#[cfg(feature = "b")]\npub mod b_mod;\n'
                        '#[cfg(feature = "d")]\n#[path = "elsewhere/p.rs"]\nmod p;\n'
                        "mod plain;\nmod generated;\n"
                        "macro_rules! m {\n"
                        '    () => { #[cfg(feature = "e")] fn e() {} };\n'
                        "}\n"
                        '// feature = "j" in a comment is no gate\n'
                    ),
                    # A module's gate meets the gates in its files.
                    "src/a_mod.rs": (
                        '#[cfg(feature = "c")]\nfn f() {}\n'
                        '#[cfg(feature = "test-kit")]\nfn kit() {}\n'
                    ),
                    "src/b_mod.rs": "mod inner;\n",
                    # One gate meets itself, and nested modules meet theirs.
                    "src/b_mod/inner.rs": (
                        '#[cfg(any(feature = "f", feature = "g"))]\nfn f() {}\n'
                    ),
                    "src/elsewhere/p.rs": '#[cfg(feature = "g")]\nfn g() {}\n',
                    # A macro's gates meet those of the files that call it.
                    "src/plain.rs": 'm!();\n#[cfg(feature = "h")]\nfn h() {}\n',
                    # Code that the build script writes meets the file including it.
                    "src/generated.rs": (
                        'include!(concat!(env!("OUT_DIR"), "/gen.rs"));\n'
                        'pub fn j() -> bool { cfg!(feature = "j") }\n'
                    ),
                    "build.rs": (
                        '#[path = "build/gen.rs"]\nmod gen;\n'
                        "fn main() {\n"
                        '    let both = env::var_os("CARGO_FEATURE_A").is_some();\n'
                        '    let _ = (both, env::var_os("CARGO_FEATURE_B"));\n'
                        "}\n"
                    ),
                    "build/gen.rs": (
                        'pub const GATE: &str = "#[cfg(feature = \\"i\\")]";\n'
                    ),
                },
            )
            self.assertEqual(
                MODULE.gated_feature_pairs(crate, features),
                {
                    ("a", "c"),
                    ("b", "f"),
                    ("b", "g"),
                    ("f", "g"),
                    ("d", "g"),
                    ("e", "h"),
                    ("i", "j"),
                    # The build script's reads meet the file that includes its code.
                    ("a", "b"),
                    ("a", "i"),
                    ("a", "j"),
                    ("b", "i"),
                    ("b", "j"),
                },
            )

    def test_gated_feature_pairs_pair_a_file_no_module_reaches_with_all(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            crate = Path(tmp) / "demo"
            write_tree(
                crate,
                {
                    "src/lib.rs": "mod shown { mod hidden; }\n",
                    "src/shown/hidden.rs": '#[cfg(feature = "a")]\nfn a() {}\n',
                    "src/quiet.rs": "fn nothing() {}\n",
                },
            )
            self.assertEqual(
                MODULE.gated_feature_pairs(crate, ["a", "b", "c", "test-kit"]),
                {("a", "b"), ("a", "c"), ("b", "c")},
            )

    def test_gated_feature_pairs_keep_gated_uses_and_modules_of_one_name(
        self,
    ) -> None:
        # Two backends bind one name, which a third feature replaces (#1664 review).
        with tempfile.TemporaryDirectory() as tmp:
            crate = Path(tmp) / "demo"
            write_tree(
                crate,
                {
                    "src/lib.rs": (
                        "mod http;\n"
                        '#[cfg(feature = "e")]\nmod engine;\n'
                        '#[cfg(feature = "f")]\n#[path = "other.rs"]\nmod engine;\n'
                    ),
                    "src/http.rs": (
                        '#[cfg(all(feature = "a", not(feature = "t")))]\n'
                        "use crate::one as client;\n"
                        '#[cfg(feature = "b")]\nuse crate::two as client;\n'
                    ),
                    "src/engine.rs": "",
                    "src/other.rs": "",
                },
            )
            self.assertEqual(
                MODULE.gated_feature_pairs(crate, ["a", "b", "e", "f", "t"]),
                {("a", "b"), ("a", "t"), ("b", "t"), ("e", "f")},
            )

    def test_build_script_reads_meet_the_files_that_read_what_it_sets(
        self,
    ) -> None:
        # The script sets a cfg on a feature that a file joins with two others.
        with tempfile.TemporaryDirectory() as tmp:
            crate = Path(tmp) / "demo"
            write_tree(
                crate,
                {
                    "src/lib.rs": "mod uses;\nmod plain;\n",
                    "src/uses.rs": (
                        '#[cfg(all(feature = "b", not(fallback), not(feature = "c")))]\n'
                        "fn x() {}\n"
                    ),
                    "src/plain.rs": '#[cfg(feature = "d")]\nfn d() {}\n',
                    "build.rs": (
                        "fn main() {\n"
                        '    if env::var_os("CARGO_FEATURE_A").is_some() {\n'
                        '        println!("cargo:rustc-link-lib=a");\n'
                        "    } else {\n"
                        '        println!("cargo:rustc-cfg=fallback");\n'
                        "    }\n"
                        "}\n"
                    ),
                },
            )
            self.assertEqual(
                MODULE.gated_feature_pairs(crate, ["a", "b", "c", "d"]),
                {("a", "b"), ("a", "c"), ("b", "c")},
            )
            # A cfg it sets that gates a module reaches the module's files
            # (#1664 closure check).
            write_tree(
                crate,
                {
                    "src/lib.rs": "mod uses;\nmod plain;\n#[cfg(not(fallback))]\nmod backend;\n",
                    "src/backend.rs": "mod inner;\n",
                    "src/backend/inner.rs": '#[cfg(feature = "d")]\nfn d() {}\n',
                },
            )
            self.assertEqual(
                MODULE.gated_feature_pairs(crate, ["a", "b", "c", "d"]),
                {("a", "b"), ("a", "c"), ("b", "c"), ("a", "d")},
            )
            self.assertIsNone(
                MODULE.build_script_outputs('println!("cargo:rustc-cfg={x}");')
            )
            self.assertEqual(
                MODULE.build_script_outputs(
                    'const N: &str = "OPENTTD_N";\n'
                    'println!("cargo:rustc-env={N}=1");\n'
                    'for (name, default) in [("OPENTTD_V", "0")] {\n'
                    '    println!("cargo:rustc-env={name}={default}");\n'
                    "}\n"
                ),
                {"OPENTTD_N", "OPENTTD_V"},
            )

    def test_build_script_reads_leave_out_only_reads_that_link(self) -> None:
        known = {"a", "b", "c", "d", "e", "f"}
        links = (
            "fn main() {\n"
            '    if env::var_os("CARGO_FEATURE_A").is_some() {\n'
            '        if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {\n'
            '            println!("cargo:rustc-link-lib=a");\n'
            "        }\n"
            "    }\n"
            '    for (feature, library) in [("CARGO_FEATURE_B", "b"), ("CARGO_FEATURE_C", "c")] {\n'
            '        if env::var_os(feature).is_some() && env::var_os("CARGO_CFG_WINDOWS").is_none() {\n'
            '            println!("cargo:rustc-link-lib={library}");\n'
            "        }\n"
            "    }\n"
            '    const NAME: &str = "OPENTTD_X";\n'
            "    let _ = env::var(NAME);\n"
            '    for (name, default) in [("OPENTTD_Y", "0")] {\n'
            "        let _ = env::var(name).unwrap_or(default.into());\n"
            "    }\n"
        )
        self.assertEqual(MODULE.build_script_reads(links + "}\n", known), set())
        # Reads kept in locals and used together (#1664 review) meet.
        stored = (
            '    let d = env::var_os("CARGO_FEATURE_D").is_some();\n'
            '    let e = env::var_os("CARGO_FEATURE_E").is_some();\n'
            '    if d && e { println!("cargo:rustc-cfg=both"); }\n'
        )
        self.assertEqual(
            MODULE.build_script_reads(links + stored + "}\n", known), {"d", "e"}
        )
        # A read whose `else` sets something for the compiler stays (#1664 re-check).
        fallback = (
            '    if env::var_os("CARGO_FEATURE_F").is_some() {\n'
            '        println!("cargo:rustc-link-lib=f");\n'
            "    } else {\n"
            '        println!("cargo:rustc-cfg=no_f");\n'
            "    }\n"
        )
        self.assertEqual(
            MODULE.build_script_reads(links + stored + fallback + "}\n", known),
            {"d", "e", "f"},
        )
        # A read that also sets something for the compiler meets the others.
        icu = '    if env::var_os("CARGO_FEATURE_F").is_some() { link_f(); }\n'
        self.assertEqual(
            MODULE.build_script_reads(links + stored + icu + "}\n", known),
            {"d", "e", "f"},
        )
        # A name the script computes may be any feature.
        computed = '    let _ = env::var_os(format!("CARGO_FEATURE_{}", key()));\n'
        unknown = "    let _ = env::var_os(key());\n"
        for read in (computed, unknown):
            self.assertEqual(
                MODULE.build_script_reads(links + read + "}\n", known), known
            )

    def test_gated_feature_pairs_count_expansions_in_unreached_files(self) -> None:
        # The child of an inline module gets its only gate from a macro (#1664 review).
        with tempfile.TemporaryDirectory() as tmp:
            crate = Path(tmp) / "demo"
            write_tree(
                crate,
                {
                    "src/lib.rs": (
                        'macro_rules! mk { () => { #[cfg(feature = "b")] fn x() {} }; }\n'
                        '#[cfg(feature = "a")]\nmod shown {\n    mod hidden;\n}\n'
                    ),
                    "src/shown/hidden.rs": "mk!();\n",
                },
            )
            self.assertEqual(
                MODULE.gated_feature_pairs(crate, ["a", "b", "c"]),
                {("a", "b"), ("a", "c"), ("b", "c")},
            )

    def test_the_number_of_feature_sets_is_the_recorded_one(self) -> None:
        # Two gates in one file pair up; in two files they do not (#1675).
        gate = '#[cfg(feature = "{0}")]\nfn {0}() {{}}\n'
        table: dict[str, list[str]] = {"a": [], "b": [], "c": []}
        crate = MODULE.CrateInfo("demo", "demo", {"features": table})
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            lib = "demo/src/lib.rs"
            write_tree(
                root,
                {
                    lib: "mod x;\nmod y;\n",
                    "demo/src/x.rs": gate.format("a"),
                    "demo/src/y.rs": gate.format("b"),
                },
            )
            check = MODULE.check_feature_set_count
            self.assertEqual(check(root, crate, {"demo": 5}), [])
            write_tree(root, {"demo/src/x.rs": gate.format("a") + gate.format("b")})
            (error,) = check(root, crate, {"demo": 5})
            self.assertIn("demo has 6 feature sets", error)
            self.assertIn("records 5", error)
            self.assertEqual(check(root, crate, {"demo": 6}), [])
            # A record left too high would let the next growth pass.
            self.assertEqual(len(check(root, crate, {"demo": 7})), 1)
            # A crate that gets features needs a record.
            self.assertEqual(len(check(root, crate, {})), 1)
            bare = MODULE.CrateInfo("bare", "demo", {})
            self.assertEqual(check(root, bare, {}), [])

    def test_every_run_compares_the_number_of_feature_sets(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_tree(
                root,
                {
                    "Cargo.toml": BASE_WORKSPACE,
                    "rust/demo/Cargo.toml": BASE_MEMBER + "\n[features]\na = []\n",
                    "rust/demo/src/lib.rs": "pub fn f() { let _ = foo::bar(); }\n",
                },
            )
            with (
                patch.object(MODULE, "ROOT", root),
                patch.object(MODULE, "FEATURE_SETS", {"demo": 2}) as recorded,
            ):
                self.assertEqual(MODULE.check_all(root), [])
                recorded["demo"] = 1
                (error,) = MODULE.check_all(root)
            self.assertIn("demo has 2 feature sets", error)

    def test_effective_base_ref_respects_ci_and_preflight_env(self) -> None:
        self.assertIsNone(MODULE.effective_base_ref(None, {}))
        self.assertEqual(
            MODULE.effective_base_ref(None, {MODULE.PREFLIGHT_BASE_ENV: "abc123"}),
            "abc123",
        )
        self.assertIsNone(
            MODULE.effective_base_ref(
                None, {MODULE.PREFLIGHT_BASE_ENV: "abc123", "CI": "true"}
            )
        )
        self.assertIsNone(
            MODULE.effective_base_ref(
                None, {MODULE.PREFLIGHT_BASE_ENV: "abc123", "GITHUB_ACTIONS": "true"}
            )
        )
        self.assertEqual(
            MODULE.effective_base_ref(
                "explicit", {MODULE.PREFLIGHT_BASE_ENV: "abc123", "CI": "true"}
            ),
            "explicit",
        )

    def test_feature_checks_run_side_by_side_in_folders_of_their_own(self) -> None:
        crate = MODULE.CrateInfo("demo", "rust/demo", {})
        combos = [(), ("a",), ("b",), ("a", "b"), ("c",), ("a", "c")]

        def run_all(
            ci: str,
            cores: int,
            *,
            root: Path = Path("/none"),
            env: dict[str, str] | None = None,
        ) -> tuple[list[str], list[str], int, set[Path]]:
            lock = threading.Lock()
            busy: set[str] = set()
            used: set[Path] = set()
            seen: list[str] = []
            most = 0
            # The first checks wait for each other, so that they do run at once.
            together = threading.Barrier(cores if ci == "true" else 1)

            def fake_run(
                cmd: list[str], *, env: dict[str, str], **_: object
            ) -> subprocess.CompletedProcess[str]:
                nonlocal most
                folder = env["CARGO_TARGET_DIR"]
                combo = cmd[cmd.index("--features") + 1] if "--features" in cmd else ""
                with lock:
                    self.assertNotIn(folder, busy)
                    busy.add(folder)
                    used.add(Path(folder))
                    seen.append(combo)
                    most = max(most, len(busy))
                    first = len(seen) <= together.parties
                if first:
                    together.wait(timeout=30)
                with lock:
                    busy.remove(folder)
                failed = combo in ("b", "a,c")
                return subprocess.CompletedProcess(cmd, int(failed), "", "broken")

            call_env = {"CARGO_TARGET_DIR": "/none/target"} if env is None else env
            with (
                patch.dict(MODULE.os.environ, {"CI": ci, "GITHUB_ACTIONS": ci}),
                patch.object(MODULE.os, "cpu_count", return_value=cores),
                patch.object(MODULE.subprocess, "run", side_effect=fake_run),
            ):
                errors = MODULE.cargo_check_features(root, crate, combos, call_env)
            return errors, sorted(seen), most, used

        every = sorted(",".join(combo) for combo in combos)
        expected = [
            f"demo failed feature combination [{name}]:\nbroken"
            for name in ("b", "a,c")
        ]
        parallel_folders = {
            Path("/none/target"),
            Path("/none/target-features-1"),
            Path("/none/target-features-2"),
        }
        self.assertEqual(run_all("true", 3), (expected, every, 3, parallel_folders))
        self.assertFalse(
            any(
                a != b and a.is_relative_to(b)
                for a in parallel_folders
                for b in parallel_folders
            )
        )
        self.assertEqual(run_all("", 3), (expected, every, 1, {Path("/none/target")}))
        # Empty/unset CARGO_TARGET_DIR falls back to root/target siblings, and
        # trailing slashes or dot paths still produce sibling target folders.
        self.assertEqual(
            run_all("true", 2, env={})[3],
            {Path("/none/target"), Path("/none/target-features-1")},
        )
        self.assertEqual(
            run_all("true", 2, env={"CARGO_TARGET_DIR": ""})[3],
            {Path("/none/target"), Path("/none/target-features-1")},
        )
        self.assertEqual(
            run_all("true", 2, env={"CARGO_TARGET_DIR": "/none/target/"})[3],
            {Path("/none/target"), Path("/none/target-features-1")},
        )
        with tempfile.TemporaryDirectory() as tmp:
            resolved = Path(tmp).resolve()
            self.assertEqual(
                run_all("true", 2, root=resolved, env={"CARGO_TARGET_DIR": "."})[3],
                {resolved, resolved.with_name(f"{resolved.name}-features-1")},
            )

    def test_feature_powerset_skips_locally_unless_feature_surface_changes(
        self,
    ) -> None:
        member_with_features = (
            BASE_MEMBER + "\n[features]\nalpha = []\nbeta = []\ngamma = []\n"
        )
        # No source gates two features together, so CI checks no pair alone.
        expected_combos = [
            (),
            ("alpha",),
            ("beta",),
            ("gamma",),
            ("alpha", "beta", "gamma"),
        ]
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_tree(
                root,
                {
                    "Cargo.toml": BASE_WORKSPACE,
                    "rust/demo/Cargo.toml": member_with_features,
                    "rust/demo/build.rs": "fn main() {}\n",
                    "rust/demo/src/lib.rs": "pub fn f() { let _ = foo::bar(); }\n",
                },
            )
            env = MODULE.clean_git_env()
            subprocess.run(["git", "init", "-q"], cwd=root, env=env, check=True)
            subprocess.run(["git", "add", "-A"], cwd=root, env=env, check=True)
            subprocess.run(
                [
                    "git",
                    "-c",
                    "user.name=t",
                    "-c",
                    "user.email=t@example.invalid",
                    "commit",
                    "-qm",
                    "Add: base",
                ],
                cwd=root,
                env=env,
                check=True,
            )
            base = subprocess.check_output(
                ["git", "rev-parse", "HEAD"], cwd=root, env=env, text=True
            ).strip()

            def record_checks(base_ref: str | None) -> list[list[tuple[str, ...]]]:
                recorded: list[list[tuple[str, ...]]] = []

                def fake_cargo(
                    _root: Path,
                    _crate: object,
                    combos: list[tuple[str, ...]],
                    _env: dict[str, str],
                ) -> list[str]:
                    recorded.append(list(combos))
                    return []

                with (
                    patch.object(
                        MODULE, "cargo_check_features", side_effect=fake_cargo
                    ),
                    patch("builtins.print"),
                ):
                    self.assertEqual(
                        MODULE.check_all(
                            root, feature_powerset=True, base_ref=base_ref
                        ),
                        [],
                    )
                return recorded

            # Ordinary non-feature edit: skipped locally, always checked without base_ref (CI).
            lib_rs = root / "rust/demo/src/lib.rs"
            lib_rs.write_text(
                "pub fn f() { let _ = foo::bar(); }\npub fn g() {}\n",
                encoding="utf-8",
            )
            self.assertEqual(record_checks(base), [])
            self.assertEqual(record_checks(None), [expected_combos])

            # Adding a cfg(feature = "...") gate triggers the additive check locally.
            lib_rs.write_text(
                'pub fn f() { let _ = foo::bar(); }\n#[cfg(feature = "alpha")]\npub fn g() {}\n',
                encoding="utf-8",
            )
            self.assertEqual(record_checks(base), [ends(expected_combos)])

            # Untracked file with a feature gate triggers locally.
            lib_rs.write_text("pub fn f() { let _ = foo::bar(); }\n", encoding="utf-8")
            extra_rs = root / "rust/demo/src/extra.rs"
            extra_rs.write_text(
                '#[cfg(feature = "beta")]\npub fn h() {}\n', encoding="utf-8"
            )
            self.assertEqual(record_checks(base), [ends(expected_combos)])
            extra_rs.unlink()

            # Manifest edit triggers locally.
            manifest = root / "rust/demo/Cargo.toml"
            manifest.write_text(member_with_features + "# comment\n", encoding="utf-8")
            self.assertEqual(record_checks(base), [ends(expected_combos)])
            manifest.write_text(member_with_features, encoding="utf-8")

            # build.rs edit triggers locally.
            build_rs = root / "rust/demo/build.rs"
            build_rs.write_text("fn main() { /* edited */ }\n", encoding="utf-8")
            self.assertEqual(record_checks(base), [ends(expected_combos)])
            build_rs.write_text("fn main() {}\n", encoding="utf-8")

            # Unresolvable base ref fails closed and runs the checks.
            self.assertEqual(record_checks("nonexistent-ref"), [expected_combos])

    def test_non_gate_edit_in_feature_gated_file_or_module_triggers_checks(
        self,
    ) -> None:
        member_with_features = (
            BASE_MEMBER + "\n[features]\nalpha = []\nbeta = []\ngamma = []\n"
        )
        expected_combos = [
            (),
            ("alpha",),
            ("beta",),
            ("gamma",),
            ("alpha", "beta"),
            ("alpha", "gamma"),
            ("beta", "gamma"),
            ("alpha", "beta", "gamma"),
        ]
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            lib_initial = (
                '#[cfg(feature = "alpha")]\n'
                "mod gated;\n"
                "pub fn f() { let _ = foo::bar(); }\n"
                "pub fn plain() {}\n"
            )
            gated_initial = "pub fn inside() -> u32 { 1 }\n"
            write_tree(
                root,
                {
                    "Cargo.toml": BASE_WORKSPACE,
                    "rust/demo/Cargo.toml": member_with_features,
                    "rust/demo/src/lib.rs": lib_initial,
                    "rust/demo/src/gated.rs": gated_initial,
                    "rust/demo/src/unrelated.rs": "pub fn alone() {}\n",
                },
            )
            env = MODULE.clean_git_env()
            subprocess.run(["git", "init", "-q"], cwd=root, env=env, check=True)
            subprocess.run(["git", "add", "-A"], cwd=root, env=env, check=True)
            subprocess.run(
                [
                    "git",
                    "-c",
                    "user.name=t",
                    "-c",
                    "user.email=t@example.invalid",
                    "commit",
                    "-qm",
                    "Add: base",
                ],
                cwd=root,
                env=env,
                check=True,
            )
            base = subprocess.check_output(
                ["git", "rev-parse", "HEAD"], cwd=root, env=env, text=True
            ).strip()

            def record_checks() -> list[list[tuple[str, ...]]]:
                recorded: list[list[tuple[str, ...]]] = []

                def fake_cargo(
                    _root: Path,
                    _crate: object,
                    combos: list[tuple[str, ...]],
                    _env: dict[str, str],
                ) -> list[str]:
                    recorded.append(list(combos))
                    return []

                with (
                    patch.object(
                        MODULE, "cargo_check_features", side_effect=fake_cargo
                    ),
                    patch("builtins.print"),
                ):
                    self.assertEqual(
                        MODULE.check_all(root, feature_powerset=True, base_ref=base),
                        [],
                    )
                return recorded

            # Ordinary edit in a file with no feature gates stays skipped locally.
            unrelated = root / "rust/demo/src/unrelated.rs"
            unrelated.write_text("pub fn alone() -> u32 { 2 }\n", encoding="utf-8")
            self.assertEqual(record_checks(), [])
            unrelated.write_text("pub fn alone() {}\n", encoding="utf-8")

            # Editing a non-gate line in a file containing cfg(feature = "...") triggers checks.
            lib_rs = root / "rust/demo/src/lib.rs"
            lib_rs.write_text(
                lib_initial.replace("plain() {}", "plain() { let _ = 1; }"),
                encoding="utf-8",
            )
            self.assertEqual(record_checks(), [ends(expected_combos)])
            lib_rs.write_text(lib_initial, encoding="utf-8")

            # Editing a module file declared behind cfg(feature = "...") triggers checks.
            gated_rs = root / "rust/demo/src/gated.rs"
            gated_rs.write_text("pub fn inside() -> u32 { 2 }\n", encoding="utf-8")
            self.assertEqual(record_checks(), [ends(expected_combos)])
            gated_rs.write_text(gated_initial, encoding="utf-8")

            # Removing the last feature gate in a file still triggers checks via the diff.
            lib_rs.write_text("pub fn f() { let _ = foo::bar(); }\n", encoding="utf-8")
            self.assertEqual(record_checks(), [ends(expected_combos)])

    def test_reverse_dependency_change_invalidates_dependent_crate_features(
        self,
    ) -> None:
        workspace = """[workspace]
members = ["rust/openttd-core", "rust/openttd-kernels"]
resolver = "3"

[workspace.package]
edition = "2024"
rust-version = "1.99"
license = "GPL-2.0-only"

[workspace.dependencies]
openttd-core = { path = "rust/openttd-core", version = "0.1.0" }
"""
        core_manifest = """[package]
name = "openttd-core"
version = "0.1.0"
edition.workspace = true
rust-version.workspace = true
license.workspace = true
publish = false

[lints]
workspace = true
"""
        kernels_manifest = """[package]
name = "openttd-kernels"
version = "0.1.0"
edition.workspace = true
rust-version.workspace = true
license.workspace = true
publish = false

[features]
alpha = []
beta = []
gamma = []

[lints]
workspace = true

[dependencies]
openttd-core = { workspace = true }
"""
        expected_combos = [
            (),
            ("alpha",),
            ("beta",),
            ("gamma",),
            ("alpha", "beta"),
            ("alpha", "gamma"),
            ("beta", "gamma"),
            ("alpha", "beta", "gamma"),
        ]
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_tree(
                root,
                {
                    "Cargo.toml": workspace,
                    "rust/openttd-core/Cargo.toml": core_manifest,
                    "rust/openttd-core/src/lib.rs": "pub fn shared() -> u32 { 1 }\n",
                    "rust/openttd-kernels/Cargo.toml": kernels_manifest,
                    "rust/openttd-kernels/src/lib.rs": "pub fn run() -> u32 { openttd_core::shared() }\n",
                },
            )
            env = MODULE.clean_git_env()
            subprocess.run(["git", "init", "-q"], cwd=root, env=env, check=True)
            subprocess.run(["git", "add", "-A"], cwd=root, env=env, check=True)
            subprocess.run(
                [
                    "git",
                    "-c",
                    "user.name=t",
                    "-c",
                    "user.email=t@example.invalid",
                    "commit",
                    "-qm",
                    "Add: base",
                ],
                cwd=root,
                env=env,
                check=True,
            )
            base = subprocess.check_output(
                ["git", "rev-parse", "HEAD"], cwd=root, env=env, text=True
            ).strip()

            (root / "rust/openttd-core/src/lib.rs").write_text(
                "pub fn shared() -> u32 { 2 }\n", encoding="utf-8"
            )
            recorded: list[tuple[str, list[tuple[str, ...]]]] = []

            def fake_cargo(
                _root: Path,
                crate: MODULE.CrateInfo,
                combos: list[tuple[str, ...]],
                _env: dict[str, str],
            ) -> list[str]:
                recorded.append((crate.name, list(combos)))
                return []

            with (
                patch.object(MODULE, "cargo_check_features", side_effect=fake_cargo),
                patch("builtins.print"),
            ):
                self.assertEqual(
                    MODULE.check_all(root, feature_powerset=True, base_ref=base),
                    [],
                )
            self.assertEqual(recorded, [("openttd-kernels", ends(expected_combos))])


if __name__ == "__main__":
    unittest.main()
