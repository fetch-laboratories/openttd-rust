#!/usr/bin/env python3
"""Seed each pattern the code-standards inventory counts and check its count."""

import contextlib
import importlib.util
import io
import json
import subprocess
import tempfile
import unittest
from collections.abc import Iterable
from functools import partial
from pathlib import Path
from typing import TYPE_CHECKING
from unittest.mock import patch

import result_store

if TYPE_CHECKING:
    from rust_syntax import Node

SPEC = importlib.util.spec_from_file_location(
    "inventory", Path(__file__).with_name("code-standards-inventory.py")
)
assert SPEC and SPEC.loader
INVENTORY = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(INVENTORY)
RUST = f"{INVENTORY.RUST}/tile_cmd.rs"


def setUpModule() -> None:
    """Tests run main() on made-up trees: keep them out of the clone's own store."""
    stored = patch.object(INVENTORY.commit_cache, "enable")
    stored.start()
    unittest.addModuleCleanup(stored.stop)


ORIGINAL = b"""
CommandCost CmdBuildThing(DoCommandFlags flags, TileIndex tile)
{
	/* Check the tile first. */
	if (!IsValidTile(tile)) return CMD_ERROR;
	/* Two lines of
	 * explanation. */
	/* A closing delimiter alone
	 * on its own line adds no line.
	 */
	return CommandCost();
}
"""
PORT = b"""
pub(crate) fn cmd_build_thing(tile: TileIndex) -> u8 {
    // Check the tile first.
    if !valid(tile) {
        return 1;
    }
    0
}
#[cfg(test)]
mod tests {
    fn cmd_build_thing() {}
}
"""


class CommentTests(unittest.TestCase):
    def test_comment_lines_and_test_functions(self) -> None:
        rust = INVENTORY.functions(RUST, PORT, "rust", tests=False)
        self.assertEqual([(f.name, f.comments) for f in rust], [("cmd_build_thing", 1)])
        original = INVENTORY.functions("src/tile_cmd.cpp", ORIGINAL, "cpp")
        self.assertEqual(
            [(f.name, f.comments) for f in original], [("CmdBuildThing", 5)]
        )

    def test_normalized_name_in_its_module_pairs_once(self) -> None:
        rust = INVENTORY.functions(RUST, PORT, "rust", tests=False)
        original = INVENTORY.functions("src/tile_cmd.cpp", ORIGINAL, "cpp")
        pairs = INVENTORY.Matcher(rust, original, []).pairs()
        self.assertEqual(
            [(r.name, o.name, o.comments - r.comments) for r, o in pairs],
            [("cmd_build_thing", "CmdBuildThing", 4)],
        )

    def test_facade_export_pairs_the_largest_callee(self) -> None:
        facade = b"CommandCost CmdBuildThing(DoCommandFlags f, TileIndex t)\n{\n\treturn openttd_rust_build_thing(t);\n}\n"
        port = (
            b'pub extern "C" fn openttd_rust_build_thing(t: u32) -> u8 {\n    build(t)\n}\n'
            b"fn build(t: u32) -> u8 {\n    let a = 1;\n    let b = 2;\n    a + b\n}\n"
        )
        rust = INVENTORY.functions(f"{INVENTORY.RUST}/other.rs", port, "rust")
        original = INVENTORY.functions("src/tile_cmd.cpp", ORIGINAL, "cpp")
        facades = INVENTORY.functions("src/tile_cmd.cpp", facade, "cpp")
        pairs = INVENTORY.Matcher(rust, original, facades).pairs()
        self.assertEqual(
            [(r.name, o.name) for r, o in pairs], [("build", "CmdBuildThing")]
        )


class BaselineTests(unittest.TestCase):
    def test_the_revision_manifest_pins_the_original_not_the_working_tree(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            manifest = root / "migration/baseline.json"
            manifest.parent.mkdir()
            manifest.write_text(json.dumps({"commit": "a" * 40}))
            for command in (
                ["init", "-q"],
                ["add", "migration/baseline.json"],
                ["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "base"],
            ):
                subprocess.run(["git", *command], cwd=root, check=True)
            manifest.write_text(json.dumps({"commit": "b" * 40}))  # Dirty, uncommitted.
            with patch.object(INVENTORY, "ROOT", root):
                self.assertEqual(INVENTORY.baseline_commit("HEAD"), "a" * 40)


class SiteTests(unittest.TestCase):
    SOURCE = """
/// tile: u32 in a comment is not a site.
pub fn place(tile: u32, owner: u8, cargo: u32, vehicle: u8, count: u32) {}
struct Record { station: u16, town: u16, name: &'static str }
#[repr(transparent)]
pub struct TileIndex(pub u32);
pub const MAX_TILES: u32 = 4;
const TEXT: &str = "town: u16";
const RAW: &str = r#"town: u16"#; /* owner: u8 */
fn f() {
    c.error(0xFFFF);
    company::price(3);
    if stop_type == 1 && tracks == 0x30 {}
}
"""

    def test_each_kind_counts_its_seeded_sites(self) -> None:
        sites = INVENTORY.type_sites(RUST, self.SOURCE)
        found: dict[str, list[str]] = {}
        for site in sites:
            found.setdefault(site.kind, []).append(site.detail)
        self.assertEqual(
            found["bare integer"],
            [
                "tile: u32 (TileIndex)",
                "owner: u8 (CompanyID/Owner)",
                "station: u16 (StationID)",
                "town: u16 (TownID)",
            ],
        )
        self.assertEqual(found["wrapper"], ["TileIndex(u32)"])
        self.assertEqual(found["constant"], ["MAX_TILES", "TEXT", "RAW"])
        self.assertEqual(len(found["literal"]), 4)
        self.assertEqual([s.line for s in sites if s.kind == "wrapper"], [5])

    def test_only_an_export_shims_parameters_are_export_integers(self) -> None:
        # The parser counts bytes: characters would place each site in a shim early.
        source = (
            f"// {'é' * 200}"
            + """
#[unsafe(no_mangle)]
pub extern "C" fn shim(tile: u32) -> u8 {
    fn inner(town: u16) {}
    let owner: u8 = 0;
}
pub extern "C" fn callback(station: u16) {}
struct Services { get: extern "C" fn(engine: u16) }
fn plain(industry: u16) {}
"""
        )
        sites = INVENTORY.type_sites(RUST, source)
        names = {
            kind: [s.detail.split(":")[0] for s in sites if s.kind == kind]
            for kind in ("export integer", "bare integer")
        }
        self.assertEqual(
            names,
            {
                "export integer": ["tile", "station"],
                "bare integer": ["town", "owner", "engine", "industry"],
            },
        )
        found = INVENTORY.Measure("r", 0, sites, [], [], [])
        self.assertIn(
            "4 bare-integer sites outside export shims, 2 in them,",
            INVENTORY.totals_line(found),
        )

    def test_reviewed_homonyms_are_not_sites(self) -> None:
        for name, kind in (
            ("cargo", "u32"),
            ("vehicle", "u8"),
            ("expenses", "i64"),
            ("sprite", "usize"),
        ):
            self.assertTrue(INVENTORY.homonym(name, kind))
        self.assertFalse(INVENTORY.homonym("cargo", "u8"))
        self.assertFalse(INVENTORY.homonym("sprite", "u32"))

    def test_sprite_usize_index_is_excluded_while_integer_sprite_ids_remain(
        self,
    ) -> None:
        source = (
            "pub(crate) fn sprite_table_entry(self, piece: usize, sprite: usize) {}\n"
            "pub(crate) fn draw(sprite: u32, sprite_id: u16) {}\n"
        )
        found = [
            s.detail
            for s in INVENTORY.type_sites(RUST, source)
            if s.kind == "bare integer"
        ]
        self.assertEqual(
            found,
            [
                "sprite: u32 (Other domain masks)",
                "sprite_id: u16 (Other domain masks)",
            ],
        )

    def test_test_items_and_test_files_are_skipped_in_type_sites(self) -> None:
        source = """
#[cfg(test)]
fn helper(tile: u32) {}
#[test]
fn probe(owner: u8) {}
#[cfg(all(test, target_os = "linux"))]
fn linux_helper(town: u16) {}
#[cfg(test)]
mod tests {
    fn nested(station: u16) {}
}
#[cfg(any(test, feature = "x"))]
fn shared(tile: u32) {}
pub fn live(owner: u8) {}
"""
        found = [
            (s.kind, s.detail)
            for s in INVENTORY.type_sites(RUST, source)
            if s.kind == "bare integer"
        ]
        self.assertEqual(
            found,
            [
                ("bare integer", "tile: u32 (TileIndex)"),
                ("bare integer", "owner: u8 (CompanyID/Owner)"),
            ],
        )
        self.assertEqual(
            INVENTORY.type_sites(
                f"{INVENTORY.RUST}/foo/tests.rs", "fn f(tile: u32) {}"
            ),
            [],
        )
        helper_path = f"{INVENTORY.RUST}/test_helpers.rs"
        sites, _ = INVENTORY.file_rows(
            {helper_path: "fn f(tile: u32) {}\n"}, [helper_path], {helper_path}, False
        )
        self.assertEqual(sites, [])


class LongFunctionTests(unittest.TestCase):
    SOURCE = """
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_a(a: u8, b: u8, c: u8, d: u8, e: u8, f: u8, g: u8, h: u8) {}
pub unsafe extern "C" fn openttd_rust_b(a: u8, b: u8, c: u8, d: u8, e: u8, f: u8, g: u8, h: u8) {}
impl X {
    fn build(&mut self, tile: u32, flags: u16, a: u8, b: u8, c: u8, d: u8, e: u8) {}
    fn walk(&self, a: u8, b: u8, c: u8, d: u8, e: u8, f: u8, flags: u32) {}
    fn seven(&self, a: u8, b: u8, c: u8, d: u8, e: u8, f: u8) {}
    fn typed(&self, flags: DoCommandFlags, a: u8, b: u8, c: u8, d: u8, e: u8, f: u8) {}
    fn qualified(flags: crate::command_type::DoCommandFlags, a: u8, b: u8, c: u8, d: u8, e: u8, f: u8, g: u8) {}
}
#[cfg(test)]
mod tests {
    fn stub(a: u8, b: u8, c: u8, d: u8, e: u8, f: u8, g: u8, h: u8) {}
}
"""

    def test_each_class_counts_its_seeded_functions(self) -> None:
        found = [
            (site.kind, site.detail)
            for site in INVENTORY.long_functions(RUST, self.SOURCE)
        ]
        self.assertEqual(
            found,
            [
                ("ffi export", "openttd_rust_a: 8 parameters"),
                ("ffi export", "openttd_rust_b: 8 parameters"),
                ("command", "build: 8 parameters"),
                ("helper", "walk: 8 parameters"),
                ("command", "typed: 8 parameters"),
                ("command", "qualified: 8 parameters"),
            ],
        )

    def test_cfg_test_module_files_are_test_code(self) -> None:
        rust = {
            "src/lib.rs": "#[cfg(test)]\nmod test_tables;\nmod live;",
            "src/a/mod.rs": "#[cfg(test)]\npub(crate) mod stubs;",
        }
        self.assertEqual(
            INVENTORY.test_modules(rust),
            {
                "src/test_tables.rs",
                "src/test_tables/mod.rs",
                "src/a/stubs.rs",
                "src/a/stubs/mod.rs",
            },
        )


FINISHED_BASE = """
pub(crate) fn cmd_build_thing(flags: DoCommandFlags, tile: TileIndex) -> CommandCost {
    slope_raw(tile);
    CommandCost::default()
}
"""
SEEDS = {
    "raw adapter call": "    is_steep_slope_raw(tile);\n",
    "export call": "    unsafe { openttd_rust_cargo_by_label(label) };\n",
}


class ResidueGateTests(unittest.TestCase):
    """#901, #1221: growth of a residue class in a crate file fails; elsewhere it passes."""

    def test_each_class_is_found_outside_tests_and_export_shims(self) -> None:
        source = """
static POOL: GameState<Vec<u32>> = GameState::new(Vec::new());
fn set_flags(tile: TileIndex, execute: bool) { helper_raw(tile); openttd_rust_x(); s.get_raw(); }
fn alloc(b: Box<u8>) { let p = Box::into_raw(b); drop(unsafe { std::boxed::Box::from_raw(p) }); }
fn share(b: Rc<u8>) { let p = Rc::into_raw(b); drop(unsafe { std::rc::Rc::from_raw(p) }); }
fn share_across(a: Arc<u8>) { let p = Arc::into_raw(a); drop(unsafe { std::sync::Arc::from_raw(p) }); }
fn cmd_long(flags: u16, a: u8, b: u8, c: u8, d: u8, e: u8, f: u8, g: u8) {}
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_shim(tile: u32) { typed_raw(tile); openttd_rust_y(); }
#[cfg(test)]
mod tests {
    fn probe(execute: bool) { openttd_rust_z(); helper_raw(1); }
}
"""
        found = {(s.kind, s.detail) for s in INVENTORY.residue(RUST, source.lstrip())}
        self.assertEqual(
            found,
            {
                ("scratch pool", "POOL"),
                ("execute flag", "set_flags"),
                ("raw adapter call", "helper_raw"),
                ("raw adapter call", "get_raw"),
                ("export call", "openttd_rust_x"),
                ("long command", "cmd_long"),
            },
        )

    def gate(self, present: bool, base: str | None, head: str) -> int:
        """The gate over RUST, present in the crate at head or not, with no list."""

        def show_many(revision: str, paths: Iterable[str]) -> dict[str, str]:
            text = base if revision == "base" else head
            if text is None or RUST not in paths:
                return {}
            return {RUST: text}

        with (
            patch.object(INVENTORY, "KEPT_FIXTURE_CALLS", ()),
            patch.object(
                INVENTORY,
                "ORIGINAL_STATICS",
                tuple(e for e in INVENTORY.ORIGINAL_STATICS if e.path == RUST),
            ),
            patch.object(
                INVENTORY, "crate_files", return_value=[RUST] if present else []
            ),
            patch.object(INVENTORY, "show_many", side_effect=show_many),
            patch.object(INVENTORY, "renamed_from", return_value={}),
            patch.object(INVENTORY.subprocess, "check_output", return_value="base\n"),
            patch("builtins.print"),
        ):
            return INVENTORY.gate("origin/rust-migration", "head")

    def test_an_original_static_needs_an_entry_that_names_it(self) -> None:
        pool = "static OLD: GameState<Vec<u8>> = GameState::new(Vec::new());\n"
        aliased = "type Olds = Vec<u8>;\n" + pool.replace("Vec<u8>", "Olds")
        entry = INVENTORY.OriginalStatic(RUST, "OLD", "src/x.cpp: _old")
        other = INVENTORY.OriginalStatic(RUST, "OTHER", entry.original)
        qualified = pool.replace(
            "GameState<Vec", "crate::state::GameState<std::vec::Vec"
        )
        for source in (pool, aliased, qualified):
            head = FINISHED_BASE + source
            with self.subTest(source=source):
                self.assertEqual(self.gate(True, FINISHED_BASE, head), 1)
                with patch.object(INVENTORY, "ORIGINAL_STATICS", (entry,)):
                    self.assertEqual(self.gate(True, FINISHED_BASE, head), 0)
                    # Another static beside it, and an entry without its static.
                    second = head + pool.replace("OLD", "NEW")
                    self.assertEqual(self.gate(True, FINISHED_BASE, second), 1)
                    self.assertEqual(self.gate(True, head, FINISHED_BASE), 1)
                with patch.object(INVENTORY, "ORIGINAL_STATICS", (entry, other)):
                    self.assertEqual(self.gate(True, FINISHED_BASE, head), 1)

    def test_each_original_static_names_one_in_the_pinned_original(self) -> None:
        revision = INVENTORY.baseline_commit("HEAD")
        for entry in INVENTORY.ORIGINAL_STATICS:
            path, name = entry.original.split(": ")
            source = INVENTORY.show(revision, path)
            # At the top of the file, or in the function or class that holds it.
            self.assertRegex(
                source or "",
                r"(?m)^\t*(?:static (?:inline )?)?"
                # `NetworkAddressList`, `CommandQueue`, `CargoSummary`, `ErrorList` and
                # `CompanyPropertiesMap` are the original's names for a `std::vector`, `std::list`
                # or `std::map`.
                r"(?:std::array<)?"
                r"(?:(?:std::vector|ReusableBuffer)<[\w:<>]+(?: \*)?>|NetworkAddressList|CommandQueue|CargoSummary|ErrorList|CompanyPropertiesMap|std::string)"
                rf"(?:, [\w:]+>)? {name}(?:\[\w+\])?(?: = [^;]*|\{{\}})?;",
            )

    def test_seeded_violation_fails_in_every_crate_file(self) -> None:
        for kind, line in SEEDS.items():
            seeded = FINISHED_BASE.replace(
                "    slope_raw(tile);\n", "    slope_raw(tile);\n" + line
            )
            with self.subTest(kind=kind):
                self.assertEqual(self.gate(True, FINISHED_BASE, seeded), 1)
                self.assertEqual(self.gate(False, FINISHED_BASE, seeded), 0)
        flagged = FINISHED_BASE.replace(
            "tile: TileIndex)", "tile: TileIndex, execute: bool)"
        )
        self.assertEqual(self.gate(True, FINISHED_BASE, flagged), 1)
        typed = "pub(crate) fn cmd_build(flags: DoCommandFlags) {}\n"
        long = typed.replace(
            "flags: DoCommandFlags",
            "flags: DoCommandFlags, a: u8, b: u8, c: u8, d: u8, e: u8, f: u8, g: u8",
        )
        self.assertEqual(self.gate(True, typed, long), 1)
        self.assertEqual(self.gate(False, typed, long), 0)

    def test_a_new_file_named_in_no_list_fails_on_each_class(self) -> None:
        """#1221: a file absent at the base is compared with empty text."""
        for kind, line in SEEDS.items():
            seeded = FINISHED_BASE.replace(
                "    slope_raw(tile);\n", "    slope_raw(tile);\n" + line
            )
            with self.subTest(kind=kind):
                self.assertEqual(self.gate(True, None, seeded), 1)
        self.assertEqual(self.gate(True, None, "fn plain() {}\n"), 0)

    def test_crate_files_are_the_tracked_rust_files_under_the_crate(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            git = partial(subprocess.run, cwd=root, check=True, capture_output=True)
            git(["git", "init", "-q"])
            for path in (
                f"{INVENTORY.RUST}/a.rs",
                f"{INVENTORY.RUST}/deep/b.rs",
                f"{INVENTORY.RUST}/notes.txt",
                "rust/openttd-core/src/c.rs",
                "rust/openttd-kernels/build.rs",
                "rust/openttd-strgen/src/main.rs",
            ):
                (root / path).parent.mkdir(parents=True, exist_ok=True)
                (root / path).write_text("fn f() {}\n")
            git(["git", "add", "."])
            git(
                [
                    "git",
                    "-c",
                    "user.name=t",
                    "-c",
                    "user.email=t@t",
                    "commit",
                    "-qm",
                    "x",
                ]
            )
            with patch.object(INVENTORY, "ROOT", root):
                self.assertEqual(
                    INVENTORY.crate_files("HEAD"),
                    [
                        "rust/openttd-core/src/c.rs",
                        f"{INVENTORY.RUST}/a.rs",
                        f"{INVENTORY.RUST}/deep/b.rs",
                        "rust/openttd-strgen/src/main.rs",
                    ],
                )

    def kept_gate(
        self,
        head: str | None,
        fixture: bool,
        present: bool = True,
        base: str = FINISHED_BASE,
    ) -> tuple[int, list[str]]:
        """The gate over RUST with one kept-fixture entry for `openttd_rust_kept`."""
        entry = INVENTORY.KeptFixtureCall(
            RUST, "openttd_rust_kept", "tools/simulation/kept.cpp", "#725"
        )

        def show_many(revision: str, paths: Iterable[str]) -> dict[str, str]:
            found: dict[str, str] = {}
            if entry.fixture in paths and fixture:
                found[entry.fixture] = "// fixture\n"
            text = base if revision == "base" else head
            if RUST in paths and text is not None:
                found[RUST] = text
            return found

        with (
            patch.object(INVENTORY, "KEPT_FIXTURE_CALLS", (entry,)),
            patch.object(INVENTORY, "ORIGINAL_STATICS", ()),
            patch.object(
                INVENTORY, "crate_files", return_value=[RUST] if present else []
            ),
            patch.object(INVENTORY, "show_many", side_effect=show_many),
            patch.object(INVENTORY, "renamed_from", return_value={}),
            patch.object(INVENTORY.subprocess, "check_output", return_value="base\n"),
            patch("builtins.print") as printed,
        ):
            result = INVENTORY.gate("origin/rust-migration", "head")
        return result, [str(call.args[0]) for call in printed.call_args_list]

    def test_a_kept_fixture_call_passes_and_expires_with_its_fixture_or_call(
        self,
    ) -> None:
        kept = FINISHED_BASE.replace(
            "    slope_raw(tile);\n",
            "    slope_raw(tile);\n    unsafe { openttd_rust_kept(tile) };\n",
        )
        other = kept.replace("openttd_rust_kept", "openttd_rust_other")
        twice = kept.replace(
            "    unsafe { openttd_rust_kept(tile) };\n",
            "    unsafe { openttd_rust_kept(tile) };\n" * 2,
        )
        self.assertEqual(self.kept_gate(kept, fixture=True)[0], 0)
        self.assertEqual(self.kept_gate(twice, fixture=True)[0], 1)
        # A second call where the base already held the first is still one too many.
        again, lines = self.kept_gate(twice, fixture=True, base=kept)
        self.assertEqual(again, 1)
        self.assertTrue(any("2 calls" in line for line in lines))
        self.assertEqual(self.kept_gate(other, fixture=True)[0], 1)
        stale, lines = self.kept_gate(FINISHED_BASE, fixture=True)
        self.assertEqual(stale, 1)
        self.assertTrue(any("matches no call" in line for line in lines))
        gone, lines = self.kept_gate(kept, fixture=False)
        self.assertEqual(gone, 1)
        self.assertTrue(any("is gone" in line for line in lines))
        # The calling file gone from the crate: the entry still expires.
        removed, lines = self.kept_gate(None, fixture=True, present=False)
        self.assertEqual(removed, 1)
        self.assertTrue(any("matches no call" in line for line in lines))

    def tree_gate(
        self, base: dict[str, str], head: dict[str, str], renames: dict[str, str]
    ) -> list[str]:
        """The gate's printed lines over whole crate trees."""
        trees = {"base": base, "head": head}
        with (
            patch.object(INVENTORY, "KEPT_FIXTURE_CALLS", ()),
            patch.object(INVENTORY, "ORIGINAL_STATICS", ()),
            patch.object(
                INVENTORY,
                "crate_files",
                side_effect=lambda revision: [*trees[revision]],
            ),
            patch.object(
                INVENTORY,
                "show_many",
                side_effect=lambda revision, paths: {
                    p: trees[revision][p] for p in paths if p in trees[revision]
                },
            ),
            patch.object(INVENTORY, "renamed_from", return_value=renames),
            patch.object(INVENTORY.subprocess, "check_output", return_value="base\n"),
            patch("builtins.print") as printed,
        ):
            INVENTORY.gate("origin/rust-migration", "head")
        return [str(call.args[0]) for call in printed.call_args_list][:-1]

    def test_a_file_its_parent_declares_a_test_has_no_residue(self) -> None:
        """#1449: the attribute stands in the parent, which the file does not show."""
        parent, child = f"{INVENTORY.RUST}/foo.rs", f"{INVENTORY.RUST}/foo/bar_tests.rs"
        call = "fn probe() { openttd_rust_order_list_new(); }\n"
        production = {parent: "mod bar_tests;\n", child: call}
        tested = {parent: "#[cfg(test)]\nmod bar_tests;\n", child: call}
        found = [f"{child}:1: new export call: openttd_rust_order_list_new"]
        self.assertEqual(self.tree_gate({parent: ""}, tested, {}), [])
        self.assertEqual(self.tree_gate({parent: ""}, production, {}), found)
        # Unchanged text that stops being a test file is new production code.
        self.assertEqual(self.tree_gate(tested, production, {}), found)
        moved = {parent: "mod live;\n", child.replace("bar_tests", "live"): call}
        renames = {child.replace("bar_tests", "live"): child}
        self.assertEqual(
            self.tree_gate(tested, moved, renames),
            [found[0].replace("bar_tests", "live")],
        )
        self.assertEqual(self.tree_gate(production, production, {}), [])
        # A new crate changes no file the base has.
        added = {
            path.replace(INVENTORY.RUST, f"{INVENTORY.RUST_ROOT}/new-crate/src"): text
            for path, text in tested.items()
        }
        self.assertEqual(self.tree_gate(production, production | added, {}), [])

    def test_existing_and_renamed_occurrences_pass(self) -> None:
        self.assertEqual(self.gate(True, FINISHED_BASE, FINISHED_BASE), 0)
        moved = (
            FINISHED_BASE.replace("cmd_build_thing", "cmd_build_other") + "\n// moved\n"
        )
        self.assertEqual(self.gate(True, FINISHED_BASE, moved), 0)
        renamed = """
static SCRATCH: GameState<Vec<u8>> = GameState::new(Vec::new());
"""
        pool = renamed.replace("SCRATCH", "POOL")
        self.assertEqual(self.gate(True, pool, renamed), 0)
        self.assertEqual(self.gate(True, pool, pool + renamed), 1)

    def test_batch_gate_skips_unchanged_and_handles_renames_new_and_expired(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            git = partial(subprocess.run, cwd=root, check=True, capture_output=True)
            git(["git", "init", "-q"])
            commit = ["git", "-c", "user.name=t", "-c", "user.email=t@t", "commit"]
            crate = INVENTORY.RUST
            same = f"{crate}/same.rs"
            moved_old = f"{crate}/moved_old.rs"
            moved_new = f"{crate}/moved_new.rs"
            modified = f"{crate}/modified.rs"
            deleted = f"{crate}/deleted.rs"
            added = f"{crate}/added.rs"
            fixture = "tools/simulation/kept.cpp"
            files = {
                same: FINISHED_BASE,
                moved_old: FINISHED_BASE,
                modified: FINISHED_BASE,
                deleted: FINISHED_BASE,
                fixture: "// fixture\n",
            }
            for path, content in files.items():
                (root / path).parent.mkdir(parents=True, exist_ok=True)
                (root / path).write_text(content)
            git(["git", "add", "."])
            git([*commit, "-qm", "base"])
            base = git(["git", "rev-parse", "HEAD"], text=True).stdout.strip()
            git(["git", "mv", moved_old, moved_new])
            (root / deleted).unlink()
            (root / added).write_text("fn fresh() { extra_raw(); }\n")
            (root / modified).write_text(
                FINISHED_BASE + "fn more() { openttd_rust_extra(); }\n"
            )
            (root / fixture).unlink()
            git(["git", "add", "-A"])
            git([*commit, "-qm", "head"])
            entry = INVENTORY.KeptFixtureCall(
                same, "openttd_rust_kept", fixture, "#725"
            )
            seen: list[str] = []
            real_growth = INVENTORY.growth

            def spy(path: str, before: str, after: str) -> list[object]:
                seen.append(path)
                return real_growth(path, before, after)

            with (
                patch.object(INVENTORY, "ROOT", root),
                patch.object(INVENTORY, "KEPT_FIXTURE_CALLS", (entry,)),
                patch.object(INVENTORY, "growth", side_effect=spy),
                patch("builtins.print") as printed,
            ):
                blobs = INVENTORY.show_many(
                    "HEAD", (same, "missing.rs", INVENTORY.RUST_ROOT)
                )
                self.assertEqual(blobs, {same: FINISHED_BASE})
                self.assertEqual(INVENTORY.gate(base, "HEAD"), 1)
            lines = [str(call.args[0]) for call in printed.call_args_list]
            self.assertEqual(seen, [added, modified])
            self.assertTrue(any(f"{added}:1: new raw adapter call" in s for s in lines))
            self.assertTrue(any(f"{modified}:6: new export call" in s for s in lines))
            self.assertTrue(any("is gone; delete the entry" in s for s in lines))


SIGNAL = """
impl Signals {
    /// Temporary raw adapter of [`Self::update_signals_on_segment`].
    pub(crate) fn segment(self, tile: u32, side: u8, owner: u8) -> u8 {
        self.update_signals_on_segment(TileIndex(tile), DiagDirection(side), CompanyID(owner))
            .0
    }
    pub(crate) fn both(self, tile: u32, track: u8, owner: u8) {
        self.set_signals_on_both_dir(TileIndex(tile), Track(track), CompanyID(owner));
    }
    pub(crate) fn add_track(self, tile: u32, track: u8, owner: u8) {
        self.add_track_to_signal_buffer(TileIndex(tile), Track(track), CompanyID(owner));
    }
    pub(crate) fn add_side(self, tile: u32, side: u8, owner: u8) {
        self.add_side_to_signal_buffer(TileIndex(tile), DiagDirection(side), CompanyID(owner));
    }
    pub(crate) fn flush(self) {
        self.update_signals_in_buffer();
    }
    pub(crate) fn segment_raw(self, tile: u32) -> u8 {
        self.update(TileIndex(tile)).0
    }
    pub(crate) fn typed(self, tile: TileIndex) -> u8 {
        self.signals().segment(tile)
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_both(tile: u32) {
    both(TileIndex(tile))
}
"""
FLAGS = """
pub struct AirportFTAClassFlags(u8);
impl AirportFTAClassFlags {
    pub const fn from_flag(bit: AirportFTAClassFlag) -> Self {
        Self(crate::base_bitset_type::set_u8(0, bit.0))
    }
}
pub struct Shell {
    pub flags: u8,
    pub fta: AirportFTAClassFlags,
}
fn fta_flags(fta: *const c_void) -> u8 {
    0
}
fn fta_flags_test(fta: *const c_void, flag: AirportFTAClassFlag) -> bool {
    fta_flags(fta) & (1 << flag.0) != 0
}
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_fta_flags(fta: *const c_void) -> u8 {
    0
}
"""
SERVICES = """
pub struct Services {
    pub once: extern "C" fn(u32) -> u8,
    pub twice: unsafe extern "C" fn(),
    pub tested: extern "C" fn(),
    pub shared: extern "C" fn(),
    pub size: u32,
}
pub struct Other {
    pub shared: extern "C" fn(),
}
fn work(s: &Services) {
    (s.once)(1);
    unsafe { (s.twice)() };
    unsafe { (s.twice)() };
    (s.shared)();
}
#[cfg(test)]
mod tests {
    fn probe(s: &Services) {
        (s.tested)();
        (s.once)(2);
    }
}
"""


class CandidateTests(unittest.TestCase):
    """Candidate rows, outside residue and the gate."""

    def rows(self, source: str) -> set[tuple[str, str]]:
        rust = {RUST: source.lstrip()}
        return {
            (site.kind, site.detail)
            for site in INVENTORY.candidate_rows("head", rust, {RUST}, set())
        }

    def test_unsuffixed_adapters_are_listed_and_raw_ones_are_not(self) -> None:
        self.assertEqual(
            self.rows(SIGNAL),
            {
                ("unsuffixed adapter", name)
                for name in ("segment", "both", "add_track", "add_side", "flush")
            },
        )

    def test_accessor_and_constructor_forms_are_adapters_as_the_field_forms_are(
        self,
    ) -> None:
        accessors = (
            SIGNAL.replace("TileIndex(tile)", "TileIndex::from_base(tile)")
            .replace("Track(track)", "Track::from_underlying(track)")
            .replace("\n            .0\n", "\n            .to_underlying()\n")
            .replace(
                "self.update(TileIndex::from_base(tile)).0",
                "self.update(TileIndex::from_base(tile)).base()",
            )
        )
        self.assertNotIn(".0", accessors)
        self.assertEqual(self.rows(accessors), self.rows(SIGNAL))
        forwarded = (
            "fn wraps(tile: u32) -> u32 { other::wraps(TileIndex::from_base(tile)) }\n"
            "fn reads(tile: TileIndex) -> u32 { other::reads(tile).base() }\n"
            "fn enum_reads(t: Track) -> u8 { other::enum_reads(t).to_underlying() }\n"
            "fn argument(tile: u32) -> u32 { other::argument(tile.base()) }\n"
        )
        self.assertEqual(
            self.rows(forwarded),
            {("unsuffixed adapter", name) for name in ("wraps", "reads", "enum_reads")},
        )

    def test_a_same_name_alias_of_another_function_is_listed(self) -> None:
        aliases = (
            "fn foo(x: u32) -> u32 { other::foo(x) }\n"
            "fn bar(w: World) { w.bar() }\n"
            "fn rec(x: u32) -> u32 { rec(x) }\n"
            "impl A { fn get(self) { self.get() } fn put(self) { Self::put(self) } }\n"
        )
        self.assertEqual(
            self.rows(aliases),
            {("unsuffixed adapter", "foo"), ("unsuffixed adapter", "bar")},
        )

    def test_drop_keeps_the_name_the_language_gives_it(self) -> None:
        body = "fn drop(&mut self) { self.leave(); }"
        self.assertEqual(
            self.rows(f"impl<T: W> Drop for Timer<T> {{ {body} }}\n"), set()
        )
        for other in (f"impl Timer {{ {body} }}\n", f"impl Shed for T {{ {body} }}\n"):
            self.assertEqual(self.rows(other), {("unsuffixed adapter", "drop")})
        made = "fn default() -> Self { Self::new() }"
        self.assertEqual(
            self.rows(f"impl<T> Default for List<T> {{ {made} }}\n"), set()
        )
        self.assertEqual(
            self.rows(f"impl List {{ {made} }}\n"), {("unsuffixed adapter", "default")}
        )

    def test_an_array_of_vectors_is_a_pool(self) -> None:
        source = "static OLD: GameState<[Vec<u8>; 2]> = GameState::new(NONE);\n"
        found = [(s.kind, s.detail) for s in INVENTORY.residue(RUST, source)]
        self.assertEqual(found, [("scratch pool", "OLD")])

    def test_an_original_static_is_no_listed_pool(self) -> None:
        source = "static OLD: GameState<Vec<u8>> = GameState::new(Vec::new());\n"
        entry = INVENTORY.OriginalStatic(RUST, "OLD", "src/x.cpp: _old")

        def listed() -> list[str]:
            rows = INVENTORY.listed_rows("head", {RUST: source}, {RUST}, set(), False)
            return [row.detail for row in rows]

        with patch.object(INVENTORY, "ORIGINAL_STATICS", ()):
            self.assertEqual(listed(), ["OLD"])
        with patch.object(INVENTORY, "ORIGINAL_STATICS", (entry,)):
            self.assertEqual(listed(), [])

    def test_flag_bits_and_integer_flag_sets(self) -> None:
        self.assertEqual(
            self.rows(FLAGS),
            {
                ("integer flag set", "flags"),
                ("integer flag set", "fta_flags"),
                ("hand-built flag bit", "1 << flag.0"),
            },
        )

    def test_hand_built_bits_through_accessors_and_in_the_defining_file(self) -> None:
        accessors = FLAGS.replace("(1 << flag.0)", "(1 << flag.to_underlying())")
        self.assertEqual(
            self.rows(accessors),
            {
                ("integer flag set", "flags"),
                ("integer flag set", "fta_flags"),
                ("hand-built flag bit", "1 << flag.to_underlying()"),
            },
        )
        self.assertIn(
            ("hand-built flag bit", "1 << b.base()"),
            self.rows("fn f(b: Bit) -> u8 { 1 << b.base() }\n"),
        )
        self.assertIn(
            ("hand-built flag bit", "1 << bit.0"),
            self.rows("impl S { fn from(bit: B) -> Self { Self(1 << bit.0) } }\n"),
        )
        self.assertIn(("hand-built flag bit", "1 << flag.0"), self.rows(FLAGS))

    def test_a_service_with_one_non_test_call_site_is_listed(self) -> None:
        rows = self.rows(SERVICES)
        self.assertEqual(
            rows,
            {
                ("one-call service", 'once (extern "C" fn(u32) -> u8)'),
                ("one-call service", 'shared (extern "C" fn(); declared in 2 tables)'),
            },
        )

    def test_service_table_macro_preserves_one_call_services_and_integer_flags(
        self,
    ) -> None:
        macro_source = """
            crate::abi::service_table! {
                fn abi_service_table;
                /// Table doc.
                "OpenTTDOneServices" ["one"] => pub struct First {
                    pub capacity: usize = 1 << 20,
                    pub check: bool = 1 < 2 && 3 > 2,
                    pub flags: u32 = 0,
                    pub once: extern "C" fn(x: u32) -> u8 = default_once,
                    pub optional_cb: Option<unsafe extern "C" fn(*mut Opaque)> => class = None,
                    pub shared: extern "C" fn(),
                    pub twice: extern "C" fn(),
                }
                "OpenTTDTwoServices" ["two"] => pub struct Second {
                    pub shared: extern "C" fn(),
                }
            }
            fn caller(s: &First) {
                (s.once)(1);
                (s.shared)();
                (s.twice)();
                (s.twice)();
                if let Some(cb) = s.optional_cb { let _ = cb; }
            }
        """
        rows = self.rows(macro_source)
        self.assertEqual(
            rows,
            {
                ("integer flag set", "flags"),
                ("one-call service", 'once (extern "C" fn(x: u32) -> u8)'),
                ("one-call service", 'shared (extern "C" fn(); declared in 2 tables)'),
            },
        )

    def test_candidates_enter_no_residue_total_or_gate(self) -> None:
        kinds = {"one-call service", "unsuffixed adapter", "hand-built flag bit"}
        kinds.add("integer flag set")
        self.assertFalse(kinds & set(INVENTORY.RESIDUE))
        for source in (SIGNAL, FLAGS, SERVICES):
            residue = {site.kind for site in INVENTORY.residue(RUST, source.lstrip())}
            self.assertFalse(kinds & residue)

    def test_rows_print_before_the_comment_pairing(self) -> None:
        printed: list[str] = []

        def pairs(_head: str, _tests: object = None) -> list[object]:
            raise TimeoutError("yielded")

        with (
            patch.object(INVENTORY, "archive", return_value={RUST: SIGNAL.encode()}),
            patch.object(INVENTORY, "comment_pairs", side_effect=pairs),
            patch("sys.argv", ["code-standards-inventory.py", RUST]),
            patch("builtins.print", side_effect=lambda *a, **_: printed.append(*a)),
            self.assertRaises(TimeoutError),
        ):
            INVENTORY.main()
        self.assertIn(f"{RUST}:8: unsuffixed adapter: both", printed)


class TestModuleTests(unittest.TestCase):
    """Which files are test code, by their own text and their parents'."""

    def test_a_test_modules_file_and_its_modules_are_test_files(self) -> None:
        crate = "rust/openttd-kernels/src"
        tree = {
            f"{crate}/lib.rs": "#[cfg(test)]\nmod stubs;\nmod live;\n",
            f"{crate}/stubs.rs": "fn f() { assert!(a); }\nmod nested;\n",
            f"{crate}/stubs/nested.rs": "fn f() { assert!(a); }\n",
            f"{crate}/live.rs": "#![cfg(test)]\nfn f() { assert!(a); }\n",
            f"{crate}/road/tests.rs": "fn f() { assert!(a); }\n",
        }
        tests = INVENTORY.test_modules(tree)
        self.assertEqual(
            {path for path in tree if path in tests},
            set(tree) - {f"{crate}/lib.rs"},
        )

    def test_a_test_declaration_in_a_comment_or_string_is_not_one(self) -> None:
        for declaration in (
            "// #[cfg(test)] mod production;\n",
            'const NOTE: &str = "#[cfg(test)] mod production;";\n',
        ):
            with self.subTest(declaration=declaration):
                tree = {"src/lib.rs": declaration, "src/production.rs": "fn f() {}"}
                self.assertNotIn("src/production.rs", INVENTORY.test_modules(tree))

    def test_modules_resolve_inside_inline_modules_and_by_path(self) -> None:
        tree = {
            "src/lib.rs": (
                "mod checks;\n#[cfg(test)]\nmod outer { mod checks; }\n"
                '#[cfg(test)]\n#[path = "fixtures/table.rs"]\nmod table;\n'
                '#[cfg(any(test, feature = "test-kit"))]\nmod kit;\n'
                '#[cfg(any(test, feature = "harfbuzz"))]\nmod shaping;\n'
            ),
            "src/kit.rs": "fn f() { assert!(a); }\n",
            "src/shaping.rs": "fn f() { assert!(a); }\n",
            "src/checks.rs": "fn f() { assert!(a); }\n",
            "src/outer/checks.rs": "fn f() { assert!(a); }\n",
            "src/fixtures/table.rs": "fn f() { assert!(a); }\n",
        }
        tests = INVENTORY.test_modules(tree)
        self.assertNotIn("src/checks.rs", tests)
        self.assertNotIn("src/shaping.rs", tests)
        self.assertIn("src/kit.rs", tests)
        self.assertIn("src/outer/checks.rs", tests)
        self.assertIn("src/fixtures/table.rs", tests)
        relative = {
            "src/lib.rs": '#[cfg(test)]\nmod outer { #[path = "../checks.rs"] mod checks; }\n',
            "src/checks.rs": "fn f() { assert!(a); }\n",
        }
        self.assertIn("src/checks.rs", INVENTORY.test_modules(relative))


GAME_CODE = """\
fn live() -> &'static str { "one" }

macro_rules! table {
    ($($name:ident),*) => {
        $(
            struct $name;
            // Built in tests.
            #[cfg(test)]
            const _: u8 = 1;
        )*
        pick(all[test], live_index);
        Record { #[cfg(test)] probe: 1, size: 2 }
        last(#[cfg(test)] tail)
    };
}

table!([
    #[cfg(test)]
    base,
    from_base
]);

/// A fixture.
#[cfg(test)]
pub(crate) mod fixture {
    pub(crate) fn make() {}
}

#[cfg(any(test, feature = "probe"))]
fn shared() {}
"""


class GameCodeTests(unittest.TestCase):
    """--game-code: which files under rust/ change in more than tests (#1449)."""

    PATH = "rust/demo/src/lib.rs"

    def setUp(self) -> None:
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.enterContext(patch.object(INVENTORY, "ROOT", self.root))
        self.git("init", "--quiet")
        self.base = self.commit(
            {
                self.PATH: GAME_CODE + "#[cfg(test)]\nmod probe;\nmod live;\n",
                "rust/demo/src/probe.rs": "fn f() {}\n",
                "rust/demo/src/live.rs": "fn f() {}\n",
            }
        )

    def git(self, *arguments: str) -> str:
        identity = ("-c", "user.name=t", "-c", "user.email=t@t")
        command = ["git", *identity, *arguments]
        return subprocess.check_output(command, cwd=self.root, text=True).strip()

    def commit(self, files: dict[str, str]) -> str:
        for name, text in files.items():
            (self.root / name).parent.mkdir(parents=True, exist_ok=True)
            (self.root / name).write_text(text)
        self.git("add", "-A")
        self.git("commit", "--quiet", "-m", "x")
        return self.git("rev-parse", "HEAD")

    def changed(self, files: dict[str, str]) -> list[str]:
        self.git("checkout", "--quiet", "--detach", self.base)
        return INVENTORY.game_code(self.base, self.commit(files))

    def test_only_a_change_outside_test_code_counts(self) -> None:
        original = (self.root / self.PATH).read_text()
        for old, new, game in (
            ("fn make() {}", "fn make() { live(); }", False),
            ("/// A fixture.\n", "/// A\n/// fixture.\n", False),
            ("const _: u8 = 1;", "const _: u8 = 2;", False),
            ("            // Built in tests.\n", "", False),
            ("probe: 1", "probe: 3", False),
            ("size: 2", "size: 4", True),
            ("live_index", "other_index", True),
            (" tail)", " end)", True),
            ("    base,\n", "", True),
            (",\n    from_base", "", True),
            ('"one"', '"two"', True),
            ("struct $name;", "struct $name(u8);", True),
            ("fn shared() {}", "fn shared() { live(); }", True),
            ("#[cfg(test)]\npub", "pub", True),
        ):
            with self.subTest(old=old, new=new):
                self.assertEqual(original.count(old), 1)
                found = self.changed({self.PATH: original.replace(old, new)})
                self.assertEqual(found, [self.PATH] if game else [])

    def test_a_test_modules_file_does_not_count_and_others_do(self) -> None:
        for path, game in (
            ("rust/demo/src/probe.rs", False),
            ("rust/demo/src/live.rs", True),
            ("rust/demo/src/live/tests.rs", False),
            ("rust/demo/src/new.rs", True),
            ("rust/demo/Cargo.toml", True),
        ):
            with self.subTest(path=path):
                found = self.changed({path: "fn g() {}\n"})
                self.assertEqual(found, [path] if game else [])


class TestCodeTests(unittest.TestCase):
    def test_test_files_pair_with_no_original_body(self) -> None:
        files = {RUST: PORT, "src/tile_cmd.cpp": ORIGINAL}
        with (
            patch.object(INVENTORY, "archive", return_value=files),
            patch.object(INVENTORY, "baseline_commit", return_value="original"),
        ):
            self.assertEqual(len(INVENTORY.comment_pairs("head")), 1)
            self.assertEqual(INVENTORY.comment_pairs("head", {RUST}), [])

    def test_compare_finds_renames_across_the_rust_tree(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            run = partial(subprocess.run, cwd=root, check=True, capture_output=True)
            run(["git", "init", "--quiet"])
            source = root / "rust/demo/src/lib.rs"
            source.parent.mkdir(parents=True)
            source.write_text("fn f() { assert!(a); }\n")
            commit = ["git", "-c", "user.name=t", "-c", "user.email=t@t", "commit"]
            run(["git", "add", "-A"])
            run([*commit, "--quiet", "-m", "Add: lib"])
            run(["git", "mv", "rust/demo/src/lib.rs", "rust/demo/src/t\u00e9st.rs"])
            (root / "rust/demo/src/new.rs").write_text("fn g() {}\n")
            run(["git", "add", "-A"])
            run([*commit, "--quiet", "-m", "Move: test"])
            with patch.object(INVENTORY, "ROOT", root):
                self.assertEqual(
                    INVENTORY.renamed_from("HEAD~1", "HEAD", INVENTORY.RUST), {}
                )
                renames = INVENTORY.renamed_from("HEAD~1", "HEAD")
            self.assertEqual(
                renames, {"rust/demo/src/t\u00e9st.rs": "rust/demo/src/lib.rs"}
            )

    def test_a_comment_naming_a_test_attribute_is_not_one(self) -> None:
        source = b"// Unlike #[test] helpers:\nfn live(a: u8) {}\n#[cfg(all(test, unix))]\nfn probe() {}\n"
        names = [f.name for f in INVENTORY.functions(RUST, source, "rust", tests=False)]
        self.assertEqual(names, ["live"])


def function(name: str, scope: str, line: int, comments: int) -> object:
    remarks = [INVENTORY.Remark(f"absent {n}", 1) for n in range(comments)]
    return INVENTORY.Function(
        RUST, name, line, line, line + 3, comments, "", [], scope, remarks
    )


class MissingCommentTests(unittest.TestCase):
    """#1324: an original comment is missing only where neither file holds it."""

    CPP = "src/tile_cmd.cpp"
    ORIGINAL = b"""
void Moved(int a)
{
	/* First the tiles that
	 * touch the coast. */
	Coast(a);
	switch (a) {
		case 0: One(); // one tile
		case 1: Two(); // two tiles
	}
}
"""

    def missing(
        self, rust: str, shell: str | None = None, other: str = ""
    ) -> list[int]:
        """The missing lines per row where the candidate holds these files."""
        files = {RUST: rust.encode(), f"{INVENTORY.RUST}/other.rs": other.encode()}
        if shell is not None:
            files[self.CPP] = shell.encode()
        trees = {"head": files, "original": {self.CPP: self.ORIGINAL}}
        with (
            patch.object(INVENTORY, "archive", side_effect=lambda r, *_: trees[r]),
            patch.object(INVENTORY, "baseline_commit", return_value="original"),
        ):
            pairs, rows = INVENTORY.missing_rows("head", None, set())
            self.assertEqual(
                INVENTORY.missing_rows("head", {RUST}, set()), (pairs, rows)
            )
            self.assertEqual(INVENTORY.missing_rows("head", set(), set()), (0, []))
        self.assertEqual(pairs, 1)
        return [row.amount for row in rows]

    BODY = "/// Port of `Moved`.\nfn tile_cmd_moved(a: i32) {\n    coast(a);\n}\n"

    def test_a_comment_kept_elsewhere_in_either_file_is_not_missing(self) -> None:
        table = "fn table() {\n    one(); // One tile.\n    two(); // Two tiles\n}\n"
        helper = "fn coast(a: i32) {\n    // First the tiles\n    // that touch the coast.\n}\n"
        shell = "void Shell()\n{\n\t/* First the tiles that touch the coast. */\n}\n"
        self.assertEqual(self.missing(self.BODY), [4])
        self.assertEqual(self.missing(self.BODY + table), [2])
        self.assertEqual(self.missing(self.BODY + helper), [2])
        self.assertEqual(self.missing(self.BODY + table + helper), [])
        self.assertEqual(self.missing(self.BODY + table, shell), [])
        # A string or an identifier with the same words is no comment.
        literal = 'const A: &str = "First the tiles that touch the coast";\n'
        self.assertEqual(self.missing(self.BODY + table + literal), [2])

    def test_stored_comments_and_functions_give_the_same_rows(self) -> None:
        shell = "void Shell()\n{\n\t/* One tile */\n\topenttd_rust_shell();\n}\n"
        files = {RUST: self.BODY.encode(), self.CPP: shell.encode()}
        original = INVENTORY.functions(self.CPP, self.ORIGINAL, "cpp")
        with (
            tempfile.TemporaryDirectory() as folder,
            patch.object(INVENTORY, "archive", return_value=files),
            patch.object(INVENTORY, "baseline_commit", return_value="original"),
            patch.object(INVENTORY, "original_functions", return_value=original),
        ):

            def rows() -> tuple[object, dict[str, list[object]]]:
                pairs = INVENTORY.comment_pairs("head", set())
                return pairs, INVENTORY.tree_comments("head", set())

            def store() -> contextlib.closing[result_store.Store[object]]:
                path = Path(folder, "files")
                return contextlib.closing(result_store.Store(path, INVENTORY.anything))

            plain = rows()
            self.assertEqual(len(plain[1]["missing"]), 1)
            unread = AssertionError("parsed an unchanged file again")
            with store() as first, patch.object(INVENTORY, "FILES", first):
                self.assertEqual(rows(), plain)
                with (
                    patch.object(INVENTORY, "functions", side_effect=unread),
                    patch.object(INVENTORY, "remarks", side_effect=unread),
                ):
                    self.assertEqual(rows(), plain)  # Before the results are saved.
                    first.save()
                    with store() as second, patch.object(INVENTORY, "FILES", second):
                        self.assertEqual(rows(), plain)

    def test_a_long_comment_in_another_rust_file_is_not_missing(self) -> None:
        """#1340: `AfterLoadGame`'s comments moved to `animated_tile.rs`."""
        long = "fn moved() {\n    // First the tiles that touch the coast.\n}\n"
        short = "fn short() {\n    one(); // One tile\n    two(); // two tiles\n}\n"
        self.assertEqual(self.missing(self.BODY, other=long), [2])
        self.assertEqual(self.missing(self.BODY, other=short), [4])

    def test_a_reworded_comment_counts_through_the_difference_only(self) -> None:
        reworded = self.BODY.replace("    coast", "    // Coastal ones.\n    coast")
        self.assertEqual(self.missing(reworded), [3])


class CompareTests(unittest.TestCase):
    """--compare: each row at the merge base and the head, and what is new."""

    BASE = """
fn cmd_build(tile: u32) { old_raw(tile); }
impl A { fn update(a: u8, b: u8, c: u8, d: u8, e: u8, f: u8, g: u8, h: u8) {} }
impl B { fn update(a: u8, b: u8, c: u8, d: u8, e: u8, f: u8, g: u8, h: u8) {} }
"""

    def compare(
        self,
        trees: dict[str, dict[str, str]],
        files: list[str] | None = None,
        renames: dict[str, str] | None = None,
        pairs: dict[str, list[tuple[object, object]]] | None = None,
    ) -> list[str]:
        """Run --compare between revisions "base" and "head" and return its lines."""
        printed: list[str] = []

        def show(revision: str, path: str) -> str | None:
            return trees[revision].get(path)

        def archive(revision: str, *_paths: str) -> dict[str, bytes]:
            return {p: t.encode() for p, t in trees[revision].items()}

        with (
            patch.object(INVENTORY, "KEPT_FIXTURE_CALLS", ()),
            patch.object(INVENTORY, "show", side_effect=show),
            patch.object(INVENTORY, "archive", side_effect=archive),
            patch.object(INVENTORY, "renamed_from", return_value=renames or {}),
            patch.object(INVENTORY.subprocess, "check_output", return_value="base\n"),
            patch.object(
                INVENTORY,
                "comment_pairs",
                side_effect=lambda revision, _tests: (pairs or {}).get(revision, []),
            ),
            patch("builtins.print", side_effect=lambda *a, **_: printed.append(*a)),
        ):
            self.assertEqual(INVENTORY.compare("origin", "head", files or []), 0)
        # The store's notice goes to standard error.
        rows = [line for line in printed if "result from the cache" not in line]
        return "\n".join(rows).splitlines()

    def test_integers_of_export_shims_have_a_row_of_their_own(self) -> None:
        shim = 'pub extern "C" fn openttd_rust_shim(town: u16) {}\n'
        trees = {"base": {RUST: self.BASE}, "head": {RUST: self.BASE + shim}}
        lines = self.compare(trees)
        self.assertIn("| bare integer | 1 | 1 |", lines)
        self.assertIn("| export integer | 0 | 1 |", lines)
        with patch.object(INVENTORY, "show_row") as shown:
            INVENTORY.file_rows({RUST: shim}, [RUST], set(), True)
        self.assertEqual(
            [call.args[0].kind for call in shown.call_args_list], ["export integer"]
        )

    def test_a_named_file_outside_the_game_crates_is_not_measured(self) -> None:
        tool = "tools/helper.rs"
        notice = f"{tool}: not measured: outside the game crates"
        trees = {"base": {RUST: self.BASE}, "head": {RUST: self.BASE, tool: self.BASE}}
        self.assertIn(notice, self.compare(trees, files=[tool]))
        self.assertNotIn(notice, self.compare(trees, files=[RUST]))
        printed = io.StringIO()
        with (
            patch("sys.argv", ["inventory", tool]),
            patch.object(INVENTORY, "keep_file_results"),
            patch.object(INVENTORY, "rust_sources", return_value=trees["head"]),
            patch.object(INVENTORY, "measure"),
            patch.object(INVENTORY, "totals_line", return_value="totals"),
            contextlib.redirect_stdout(printed),
        ):
            INVENTORY.main()
        self.assertEqual(printed.getvalue(), f"{notice}\ntotals\n")

    def test_every_mode_but_the_gate_stores_results_under_every_source(self) -> None:
        events: list[str] = []
        cache = INVENTORY.commit_cache
        with (
            patch("sys.argv", ["inventory", "--compare", "origin"]),
            patch.object(cache, "enable", side_effect=lambda: events.append("on")),
            patch.object(
                INVENTORY, "compare", side_effect=lambda *_: events.append("compare")
            ),
            patch.object(
                INVENTORY, "gate", side_effect=lambda *_: events.append("gate")
            ),
            patch.object(INVENTORY, "rust_sources", return_value={RUST: ""}),
            patch.object(
                INVENTORY, "measure", side_effect=lambda *_: events.append("measure")
            ),
            patch.object(INVENTORY, "totals_line", return_value=""),
            contextlib.redirect_stdout(io.StringIO()),
        ):
            INVENTORY.main()
            for arguments in (["--gate", "origin"], [], [RUST]):
                with patch("sys.argv", ["inventory", *arguments]):
                    INVENTORY.main()
        self.assertEqual(
            events, ["on", "compare", "gate", "on", "measure", "on", "measure"]
        )
        with patch.object(cache, "result") as result:
            INVENTORY.kept("head", "name", str)
        _, scripts, parsers, *_ = result.call_args.args
        self.assertEqual(
            set(scripts), {"code-standards-inventory.py", "generate-abi.py"}
        )
        self.assertEqual(len(parsers), 3)

    def test_file_results_outlive_the_run_under_the_tools_key(self) -> None:
        cache = INVENTORY.commit_cache
        with (
            tempfile.TemporaryDirectory() as folder,
            patch.object(cache, "FOLDER", Path(folder)),
            patch.object(cache, "tool_key", return_value="key") as tool_key,
            patch.object(INVENTORY.atexit, "register") as at_exit,
        ):
            for computed in ([1], [2]):  # The second run reads the first one's.
                with patch.object(INVENTORY, "FILES", None):
                    INVENTORY.keep_file_results()
                    found = INVENTORY.per_file("kind", RUST, b"", lambda c=computed: c)
                    self.assertEqual(found, [1])
                    at_exit.call_args.args[0]()
            self.assertTrue(Path(folder, "files-key.sqlite").is_file())
        tool_key.assert_called_with(INVENTORY.SCRIPTS, INVENTORY.PARSER_PACKAGES)

    def test_a_stored_tree_gives_the_same_rows_for_any_files(self) -> None:
        """#1371: whole-tree results are read once, then serve any selection."""
        other = RUST.replace(".rs", "_other.rs")
        table = 'struct S { one: extern "C" fn(u8) }\nfn g(s: &S) { (s.one)(1); }\n'
        macro = "macro_rules! m { () => { unsafe { f() } }; }\n"
        allowed = "#[allow(unsafe_code)]\nfn h() { m!(); }\n"
        head = {RUST: self.BASE + table, other: macro + allowed}
        trees = {"base": {RUST: self.BASE}, "head": head}
        selections = ([], [RUST], [other])
        plain = [self.compare(trees, files) for files in selections]
        self.assertTrue(any("one-call service" in line for line in plain[1]))
        parts = ("test_modules", "services", "unsafe_macros", "tree_comments")
        with (
            tempfile.TemporaryDirectory() as folder,
            patch.object(INVENTORY.commit_cache, "FOLDER", Path(folder)),
            patch.object(INVENTORY.commit_cache, "resolved", lambda name: name),
            contextlib.redirect_stderr(io.StringIO()),
        ):
            for files, expected in zip(selections, plain, strict=True):
                self.assertEqual(self.compare(trees, files), expected)
            with contextlib.ExitStack() as stack:
                for part in parts:
                    failed = AssertionError(f"{part} read a stored tree again")
                    stack.enter_context(
                        patch.object(INVENTORY, part, side_effect=failed)
                    )
                for files, expected in zip(selections, plain, strict=True):
                    self.assertEqual(self.compare(trees, files), expected)

    def test_a_new_commit_parses_only_the_files_it_changed(self) -> None:
        """Per-file results give a new commit's rows as a run without them does."""
        other = RUST.replace(".rs", "_other.rs")
        table = 'struct S { one: extern "C" fn(u8) }\nfn g(s: &S) { (s.one)(1); }\n'
        allowed = "#[allow(unsafe_code)]\n"
        kept = "macro_rules! m { () => { unsafe { f() } }; }\n"
        trees = {"base": {RUST: self.BASE}}
        for commit, added in (
            ("one", ""),
            ("two", allowed + "fn h() { m!(); }\n" + allowed + "fn safe() {}\n"),
        ):
            trees[commit] = {RUST: self.BASE + table + added, other: kept}
        plain = {
            commit: self.compare({"base": trees["base"], "head": trees[commit]}, [])
            for commit in ("one", "two")
        }
        self.assertNotEqual(plain["one"], plain["two"])
        read: list[str] = []
        lists = INVENTORY.module_lists

        def module_lists(path: str, source: str) -> tuple[bool, list[str], list[str]]:
            read.append(path)
            return lists(path, source)

        with (
            tempfile.TemporaryDirectory() as folder,
            contextlib.closing(
                result_store.Store(Path(folder, "files"), INVENTORY.anything)
            ) as store,
            patch.object(INVENTORY, "FILES", store),
            patch.object(INVENTORY, "module_lists", module_lists),
        ):
            for commit in ("one", "two"):
                found = self.compare({"base": trees["base"], "head": trees[commit]}, [])
                self.assertEqual(found, plain[commit])
        # The base's file, both files of the first commit, the changed one of the next.
        self.assertEqual(read, [RUST, RUST, other, RUST])

    def test_a_walk_yields_each_node_before_its_children_in_order(self) -> None:
        def nested(node: "Node") -> list["Node"]:
            return [node, *(n for child in node.children for n in nested(child))]

        root = INVENTORY.PARSERS["rust"].parse(self.BASE.encode()).root_node
        self.assertEqual(list(INVENTORY.walk(root)), nested(root))

    def changed(self, lines: list[str]) -> list[str]:
        start = next(i for i, line in enumerate(lines) if "new or grown" in line)
        return lines[start + 1 :]

    def test_table_counts_both_sides_and_lists_new_rows(self) -> None:
        head = self.BASE + "const LIMIT: u8 = 4;\n"
        lines = self.compare({"base": {RUST: self.BASE}, "head": {RUST: head}}, [RUST])
        self.assertIn("| bare integer | 1 | 1 |", lines)
        self.assertIn("| raw adapter call | 1 | 1 |", lines)
        self.assertIn("| long helper | 2 | 2 |", lines)
        self.assertIn("| constant | 0 | 1 |", lines)
        self.assertNotIn("| wrapper | 0 | 0 |", lines)
        self.assertEqual(self.changed(lines), [f"{RUST}:5: constant: LIMIT"])

    def test_a_replaced_occurrence_is_new_and_a_moved_one_is_not(self) -> None:
        replaced = self.BASE.replace("old_raw", "new_raw")
        lines = self.compare(
            {"base": {RUST: self.BASE}, "head": {RUST: replaced}}, [RUST]
        )
        self.assertIn("| raw adapter call | 1 | 1 |", lines)
        self.assertEqual(self.changed(lines), [f"{RUST}:2: raw adapter call: new_raw"])
        moved = "\n\n// Moved down.\n" + self.BASE
        lines = self.compare({"base": {RUST: self.BASE}, "head": {RUST: moved}}, [RUST])
        self.assertEqual(self.changed(lines), [])

    def test_only_the_method_that_grew_is_listed(self) -> None:
        grown = self.BASE.replace(
            "impl A { fn update(a: u8,", "impl A { fn update(z: u8, a: u8,"
        )
        lines = self.compare({"base": {RUST: self.BASE}, "head": {RUST: grown}}, [RUST])
        self.assertEqual(
            self.changed(lines),
            [f"{RUST}:3: long helper: update: 9 parameters (grown from 8)"],
        )
        missing = {
            "base": [(function("f", "impl A::f", 2, 0), function("F", "F", 1, 1))],
            "head": [
                (function("f", "impl B::f", 2, 0), function("F", "F", 1, 1)),
                (function("f", "impl A::f", 9, 0), function("F", "F", 1, 3)),
            ],
        }
        lines = self.compare(
            {"base": {RUST: self.BASE}, "head": {RUST: self.BASE}},
            [RUST],
            pairs=missing,
        )
        self.assertIn("| missing comment lines | 1 | 4 |", lines)
        self.assertEqual(
            self.changed(lines),
            [
                f"{RUST}:2: missing comment lines: 1 (f; original {RUST}:1 F)",
                f"{RUST}:9: missing comment lines: 3 (f; original {RUST}:1 F) (grown from 1)",
            ],
        )

    def test_crate_files_are_selected_by_change_and_paired_through_renames(
        self,
    ) -> None:
        crate = INVENTORY.RUST
        same, new, moved = f"{crate}/same.rs", f"{crate}/new.rs", f"{crate}/moved.rs"
        old, changed = f"{crate}/old.rs", f"{crate}/changed.rs"
        outside = "tools/helper.rs"
        trees = {
            "base": {same: self.BASE, old: self.BASE, changed: self.BASE},
            "head": {
                same: self.BASE,
                new: self.BASE,
                moved: self.BASE + "fn x_raw() {}\n",
                changed: self.BASE + "fn more() {}\n",
                outside: "fn main() {}\n",
            },
        }
        lines = self.compare(trees, renames={moved: old})
        self.assertIn(f"- {moved} (at the base {old})", lines)
        self.assertIn(f"- {new}", lines)
        self.assertIn(f"- {changed}", lines)
        self.assertNotIn(f"- {same}", lines)
        self.assertNotIn(f"- {outside}", lines)
        # Only the new file's rows are new: the renamed one pairs with its old text.
        self.assertTrue(self.changed(lines))
        self.assertTrue(all(row.startswith(f"{new}:") for row in self.changed(lines)))
        lines = self.compare(trees, [same], renames={moved: old})
        self.assertEqual(
            [line for line in lines if line.startswith("- ")], [f"- {same}"]
        )

    def test_a_module_unsafe_allow_is_listed_in_a_file_the_branch_adds(
        self,
    ) -> None:
        """A new file's allow is listed; a changed or renamed file's is not (#1221)."""
        crate = INVENTORY.RUST
        added, kept = f"{crate}/added.rs", f"{crate}/kept.rs"
        moved, old = f"{crate}/moved.rs", f"{crate}/old.rs"
        allowed = (
            "//! Module.\n#![allow(\n    unsafe_code,\n    clippy::cast_sign_loss\n)]\n"
        )
        trees = {
            "base": {kept: allowed + self.BASE, old: allowed + self.BASE},
            "head": {
                added: allowed + self.BASE,
                kept: allowed + self.BASE + "fn more() {}\n",
                moved: allowed + self.BASE + "fn more() {}\n",
            },
        }
        lines = self.compare(trees, renames={moved: old})
        self.assertIn(
            "1 module-scope `unsafe_code` allows in files this branch adds:", lines
        )
        self.assertIn(f"{added}:2: module unsafe_code allow", lines)
        self.assertNotIn(f"{kept}:2: module unsafe_code allow", lines)
        self.assertNotIn(f"{moved}:2: module unsafe_code allow", lines)

    def test_only_a_file_level_allow_attribute_is_a_module_allow(self) -> None:
        source = (
            "/* outer /* inner */\n#![allow(unsafe_code)] */\n"
            "// #![allow(unsafe_code)]\n"
            "# ! [allow(unsafe_code)]\n"
            "#![allow(clippy::cast_sign_loss)]\n"
            "mod inline {\n    #![allow(unsafe_code)]\n}\n"
        )
        rows = INVENTORY.module_unsafe_allows(RUST, source)
        self.assertEqual([row.line for row in rows], [4])
        lints = (
            "#![/* lead */ allow(unsafe_code)]\n"
            "#![allow(dead_code /* unsafe_code */)]\n"
            '#![allow(dead_code, reason = "unsafe_code is checked elsewhere")]\n'
            "#![allow(clippy::unsafe_code)]\n"
        )
        rows = INVENTORY.module_unsafe_allows(RUST, lints)
        self.assertEqual([row.line for row in rows], [1])

    def test_an_allow_added_in_a_test_module_is_new_and_a_moved_one_is_not(
        self,
    ) -> None:
        tests = f"{INVENTORY.RUST}/vehicle/tests.rs"
        allowed = "#[allow(unsafe_code)]\nfn safe() {}\n"
        trees = {
            "base": {tests: "fn kept() {}\n"},
            "head": {tests: "fn kept() {}\n" + allowed},
        }
        lines = self.compare(trees)
        self.assertIn("| unsafe_code allow on a safe item | 0 | 1 |", lines)
        self.assertEqual(
            self.changed(lines), [f"{tests}:2: unsafe_code allow on a safe item: safe"]
        )
        trees["base"] = {tests: allowed}
        trees["head"] = {tests: "fn kept() {}\n\n" + allowed}
        lines = self.compare(trees)
        self.assertIn("| unsafe_code allow on a safe item | 1 | 1 |", lines)
        self.assertEqual(self.changed(lines), [])

    def test_no_selected_file_prints_the_notice(self) -> None:
        trees = {"base": {RUST: self.BASE}, "head": {RUST: self.BASE}}
        lines = self.compare(trees)
        self.assertEqual(
            lines,
            [
                f"No Rust file under {INVENTORY.GAME_CRATES} changed between base and head."
            ],
        )


class UnsafeAllowTests(unittest.TestCase):
    """Outer `unsafe_code` allows over items that need none (#1183 item 3)."""

    def rows(self, source: str) -> list[tuple[str, str]]:
        macros = INVENTORY.unsafe_macros({RUST: source})
        return [
            (row.kind, row.detail)
            for row in INVENTORY.unsafe_allow_rows(RUST, source, macros)
        ]

    def test_an_impl_allow_over_a_safe_item_counts_its_items(self) -> None:
        source = (
            "#[allow(unsafe_code)]\n"
            "impl Ref {\n"
            "    fn raw(self) -> u8 { unsafe { *self.0 } }\n"
            "    // A comment is no item.\n"
            "    fn safe(self) -> u8 { 1 }\n"
            "}\n"
            "#[allow(unsafe_code)]\n"
            "impl Other { fn raw(self) { unsafe { f() } } }\n"
        )
        self.assertEqual(
            self.rows(source),
            [("unsafe_code allow over safe items", "impl Ref: 1 of 2 items need it")],
        )

    def test_items_that_need_the_allow_and_unsafe_parents_give_no_row(self) -> None:
        source = (
            "#[allow(unsafe_code)]\n"
            '#[unsafe(no_mangle)]\npub extern "C" fn export() {}\n'
            '#[allow(unsafe_code)]\n#[export_name = "x"]\npub extern "C" fn named() {}\n'
            "#[allow(unsafe_code)]\nunsafe impl Send for Ref { }\n"
            "#[allow(unsafe_code)]\nunsafe trait Raw { fn safe(&self) {} }\n"
            "macro_rules! read { ($e:expr) => { unsafe { *$e } }; }\n"
            "#[allow(unsafe_code)]\nfn reads(p: *const u8) -> u8 { read!(p) }\n"
            "#[allow(unsafe_code)]\nfn wraps() { m!(unsafe { f() }) }\n"
            "#[allow(unsafe_code)]\nfn safe() -> u8 { 1 }\n"
            "mod inner {\n    #[allow(unsafe_code)]\n    const SAFE: u8 = 1;\n}\n"
        )
        self.assertEqual(
            self.rows(source),
            [
                ("unsafe_code allow on a safe item", "safe"),
                ("unsafe_code allow on a safe item", "inner::SAFE"),
            ],
        )

    def test_a_macro_name_with_a_safe_definition_does_not_count(self) -> None:
        source = (
            "macro_rules! m { ($e:expr) => { unsafe { *$e } }; }\n"
            "mod inner {\n"
            "    macro_rules! m { ($e:expr) => { $e }; }\n"
            "    #[allow(unsafe_code)]\n"
            "    fn safe(x: u8) -> u8 { m!(x) }\n"
            "}\n"
        )
        self.assertEqual(
            self.rows(source), [("unsafe_code allow on a safe item", "inner::safe")]
        )

    def test_a_macro_name_an_alias_can_supply_does_not_count(self) -> None:
        source = (
            "macro_rules! m { ($e:expr) => { unsafe { *$e } }; }\n"
            "macro_rules! safe_m { ($e:expr) => { $e }; }\n"
            "mod inner {\n"
            "    use crate::safe_m as m;\n"
            "    #[allow(unsafe_code)]\n"
            "    fn safe(x: u8) -> u8 { self::m!(x) }\n"
            "}\n"
        )
        self.assertEqual(
            self.rows(source), [("unsafe_code allow on a safe item", "inner::safe")]
        )

    def test_unsafe_in_a_comment_or_string_needs_no_allow(self) -> None:
        source = (
            "#[allow(unsafe_code)]\n"
            "fn quoted() {\n"
            "    // unsafe { f() }\n"
            '    let s = "unsafe { f() }";\n'
            "    /* #[unsafe(no_mangle)] */\n"
            "}\n"
        )
        self.assertEqual(
            self.rows(source), [("unsafe_code allow on a safe item", "quoted")]
        )

    def test_cpp_endif_trailing_comments_are_ignored_by_remarks(self) -> None:
        cpp = (
            "void f() {\n"
            "    // real explanation\n"
            "#ifdef FOO /* real guard note */\n"
            "    int x = 1; // inline note\n"
            "#endif /* FOO */\n"
            "  # endif // FOO\n"
            "}\n"
        )
        data = cpp.encode()
        tree = INVENTORY.PARSERS["cpp"].parse(data)
        found = [remark.words for remark in INVENTORY.remarks(tree.root_node, data)]
        self.assertEqual(found, ["real explanation", "real guard note", "inline note"])


if __name__ == "__main__":
    unittest.main()
