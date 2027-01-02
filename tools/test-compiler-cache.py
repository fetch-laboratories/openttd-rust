#!/usr/bin/env python3
"""Check shared cache provenance and explicit return to ordinary CMake mode."""

import json
import os
import shutil
import subprocess
import tempfile
import unittest
from collections import Counter
from pathlib import Path
from unittest.mock import patch

import probe

import migration

CONFIG = migration.ROOT / "migration/ccache.conf"


class CompilerCacheTests(unittest.TestCase):
    def test_provenance_and_ambient_policy_overrides(self) -> None:
        original = {
            "PATH": "/bin",
            "CCACHE_SLOPPINESS": "time_macros",
            "CCACHE_BASEDIR": "/tmp",
        }
        reference = migration.compiler_cache_environment(original, "reference")
        candidate = migration.compiler_cache_environment(original, "candidate")
        self.assertNotEqual(reference["CCACHE_DIR"], candidate["CCACHE_DIR"])
        self.assertEqual(reference["PATH"], "/bin")
        self.assertNotIn("CCACHE_SLOPPINESS", reference)
        # Ambient base_dir is replaced by the role root that holds source and build.
        self.assertEqual(
            reference["CCACHE_BASEDIR"], str(migration.COMMON_ROOT.resolve())
        )
        self.assertEqual(candidate["CCACHE_BASEDIR"], str(migration.ROOT.resolve()))
        # Every worktree of a clone shares one cache per role.
        self.assertEqual(
            Path(candidate["CCACHE_DIR"]).parent,
            migration.COMMON_LOCAL / "compiler-cache",
        )
        self.assertEqual(original["CCACHE_SLOPPINESS"], "time_macros")
        self.assertEqual(
            migration.compiler_cache_environment(original, "candidate", bypass=True)[
                "CCACHE_DISABLE"
            ],
            "1",
        )
        with self.assertRaises(ValueError):
            migration.compiler_cache_environment(original, "../reference")

    def test_a_game_build_drops_only_the_worktrees_own_include_path(self) -> None:
        own = str(migration.CANDIDATE_BUILD / "generated-abi")
        for before, after in (
            (own, None),
            (f"{own}:/deps/include", "/deps/include"),
            ("/deps/include", "/deps/include"),
            (None, None),
        ):
            env = {"PATH": "/bin"} | ({"CPATH": before} if before else {})
            for role in ("reference", "candidate"):
                with self.subTest(before=before, role=role):
                    found = migration.compiler_cache_environment(env, role)
                    self.assertEqual(found.get("CPATH"), after)
            # Preflight's probes find the records through it.
            check = migration.compiler_cache_environment(env, "check")
            self.assertEqual(check.get("CPATH"), before)

    @unittest.skipUnless(
        shutil.which("ccache") and shutil.which("g++"), "ccache or g++ not installed"
    )
    def test_a_second_worktree_hits_without_preprocessing(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            base = Path(directory).resolve()
            counted: list[Counter[str]] = []
            for name in ("one", "two"):
                root = base / name
                (root / "build-rust/generated-abi").mkdir(parents=True)
                (root / "build-rust/generated-abi/record.h").write_text(
                    "struct R {};\n"
                )
                (root / "a.cpp").write_text('#include "record.h"\nR r;\n')
                log = base / f"{name}.log"
                with (
                    patch.object(migration, "ROOT", root),
                    patch.object(migration, "CANDIDATE_BUILD", root / "build-rust"),
                    patch.object(migration, "COMMON_LOCAL", base / ".local"),
                    patch.dict(os.environ),
                ):
                    os.environ.pop("CPATH", None)
                    env = migration.compiler_cache_environment(
                        migration.environment(), "candidate"
                    )
                env["CCACHE_CONFIGPATH"] = str(CONFIG)
                env["CCACHE_STATSLOG"] = str(log)
                subprocess.run(
                    ["ccache", "g++", "-c", f"-I{root}/build-rust/generated-abi"]
                    + [str(root / "a.cpp"), "-o", "a.o"],
                    cwd=root / "build-rust",
                    env=env,
                    check=True,
                )
                counted.append(Counter(log.read_text().splitlines()))
        self.assertEqual(counted[0]["cache_miss"], 1)
        self.assertEqual(counted[1]["direct_cache_hit"], 1)

    def test_disabled_mode_clears_launchers_and_pch_override(self) -> None:
        options = migration.compiler_cache_options(None)
        self.assertIn("-DCMAKE_C_COMPILER_LAUNCHER=", options)
        self.assertIn("-DCMAKE_CXX_COMPILER_LAUNCHER=", options)
        self.assertIn("-DCMAKE_DISABLE_PRECOMPILE_HEADERS=OFF", options)
        with tempfile.TemporaryDirectory() as directory:
            build = Path(directory)
            (build / "CMakeCache.txt").write_text(
                "CMAKE_C_COMPILER_LAUNCHER:STRING=/usr/bin/ccache\nCMAKE_CXX_COMPILER_LAUNCHER:STRING=/usr/bin/ccache\nCMAKE_DISABLE_PRECOMPILE_HEADERS:BOOL=ON\n"
            )
            with self.assertRaises(RuntimeError):
                migration.verify_compiler_cache_options(build, None)
            migration.verify_compiler_cache_options(build, "/usr/bin/ccache")

    @unittest.skipUnless(
        shutil.which("ccache", path=migration.environment()["PATH"]),
        "ccache not installed",
    )
    def test_cache_key_ignores_workflow_and_driver_edits(self) -> None:
        identity = migration.compiler_cache_compatibility()
        self.assertEqual(set(identity["policy"]), {"migration/ccache.conf"})

    def test_candidate_max_size_overrides_config_without_changing_it(self) -> None:
        original = {"PATH": "/bin", "CCACHE_MAXSIZE": "1G"}
        reference = migration.compiler_cache_environment(original, "reference")
        candidate = migration.compiler_cache_environment(original, "candidate")
        self.assertEqual(candidate["CCACHE_MAXSIZE"], "20G")
        self.assertEqual(reference["CCACHE_MAXSIZE"], "5G")
        self.assertEqual(original["CCACHE_MAXSIZE"], "1G")

    def test_policy_accepts_candidate_max_size(self) -> None:
        executable = shutil.which("ccache", path=migration.environment()["PATH"])
        if executable is None:
            self.skipTest("ccache not installed")
        candidate = migration.compiler_cache_environment(
            migration.environment(), "candidate"
        )
        settings, _ = migration.compiler_cache_settings(executable, candidate)
        self.assertRegex(settings["max_size"], r"^20(\.0)? ?GB?$")
        reference = migration.compiler_cache_environment(
            migration.environment(), "reference"
        )
        ref_settings, _ = migration.compiler_cache_settings(executable, reference)
        self.assertRegex(ref_settings["max_size"], r"^5(\.0)? ?GB?$")


class CompileCheckCacheTests(unittest.TestCase):
    """probe.cached, through which preflight's compile check compiles (#1350)."""

    def setUp(self) -> None:
        if not shutil.which("ccache") or not shutil.which("g++"):
            self.skipTest("ccache or g++ not installed")
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name).resolve()
        for name, value in (
            ("COMMON_LOCAL", self.root / ".local"),
            ("LOCAL", self.root / ".local"),
        ):
            self.enterContext(patch.object(migration, name, value))
        self.enterContext(patch.object(probe, "ROOT", self.root))
        self.log = self.root / "ccache.log"
        self.env = {
            "PATH": os.environ["PATH"],
            "PROBE_COMPILE_ONLY": "fresh",
            "CCACHE_STATSLOG": str(self.log),
        }
        self.write("src/core/value.h", "inline int value = 1;\n")
        self.write("tools/fixture.cpp", '#include "value.h"\nint used = value;\n')
        (self.root / ".local/scratch").mkdir(parents=True)

    def write(self, name: str, text: str) -> None:
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)

    def compile(self) -> tuple[int, str]:
        """The compile's exit code, and hit, miss or neither."""
        self.log.unlink(missing_ok=True)
        flags = ["-I.local/scratch", "-I", "src", "-Isrc/core", "-fsyntax-only"]
        argv, env = probe.cached(
            ["g++", *flags, "tools/fixture.cpp"], self.env, self.root
        )
        self.assertEqual(Path(argv[0]).name, "ccache")
        result = subprocess.run(argv, cwd=self.root, env=env, capture_output=True)
        counted = Counter(self.log.read_text().splitlines())
        hit = counted["direct_cache_hit"] + counted["preprocessed_cache_hit"]
        return result.returncode, (
            "hit" if hit else "miss" if counted["cache_miss"] else ""
        )

    def test_a_repeat_hits_until_a_header_changes(self) -> None:
        self.assertEqual(self.compile(), (0, "miss"))
        self.assertEqual(self.compile(), (0, "hit"))
        self.write("src/core/value.h", "inline int value = 2;\n")
        self.assertEqual(self.compile(), (0, "miss"))
        self.write("src/core/value.h", "inline int other = 2;\n")
        # A failure is never stored, so it is compiled and fails each time.
        for _ in range(2):
            code, use = self.compile()
            self.assertNotEqual(code, 0)
            self.assertNotEqual(use, "hit")

    def test_a_new_header_shadowing_an_included_one_is_compiled(self) -> None:
        # Direct mode alone hits here: every header it read before is unchanged.
        for shadow in ("src/value.h", ".local/scratch/value.h", "tools/value.h"):
            with self.subTest(shadow=shadow):
                self.compile()
                self.assertEqual(self.compile(), (0, "hit"))
                self.write(shadow, "inline int other = 1;\n")
                self.assertNotEqual(self.compile()[0], 0)
                (self.root / shadow).unlink()
                self.assertEqual(self.compile(), (0, "hit"))

    def test_a_file_with_a_name_of_its_own_leaves_the_entry_in_place(self) -> None:
        # A port adds and deletes such files in most PRs; none can be read here.
        self.assertEqual(self.compile(), (0, "miss"))
        self.write("src/rust/owned_table.h", "#error unread\n")
        self.write("tools/console.cpp", "#error unread\n")
        self.assertEqual(self.compile(), (0, "hit"))
        (self.root / "src/rust/owned_table.h").unlink()
        self.assertEqual(self.compile(), (0, "hit"))

    def test_a_namesake_no_search_reaches_is_preprocessed_not_compiled(
        self,
    ) -> None:
        # As a port deletes src/window.cpp, which the reference also has: every
        # probe compiled again on each such merge (#1572).
        self.write("src/other/value.h", "#error unread\n")
        self.assertEqual(self.compile(), (0, "miss"))
        (self.root / "src/other/value.h").unlink()
        self.assertEqual(self.compile(), (0, "hit"))
        self.assertIn("preprocessed_cache_hit", self.log.read_text().splitlines())
        self.assertEqual(self.compile(), (0, "hit"))
        self.assertIn("direct_cache_hit", self.log.read_text().splitlines())

    def test_a_new_header_shadowing_the_systems_is_compiled(self) -> None:
        self.write("tools/fixture.cpp", "#include <stdlib.h>\nint used = abs(1);\n")
        self.assertEqual(self.compile(), (0, "miss"))
        self.assertEqual(self.compile(), (0, "hit"))
        self.write("src/stdlib.h", "inline int other = 1;\n")
        self.assertNotEqual(self.compile()[0], 0)

    def test_a_new_header_shadowing_the_references_is_compiled(self) -> None:
        reference = self.root / ".local/reference/openttd"
        self.enterContext(patch.object(probe, "REFERENCE", reference))
        self.write(".local/reference/openttd/src/pinned.h", "inline int value = 1;\n")
        self.write("tools/fixture.cpp", '#include "pinned.h"\nint used = value;\n')
        command = ["g++", "-Isrc", f"-I{reference}/src", "-fsyntax-only"]

        def run() -> int:
            argv, env = probe.cached(
                [*command, "tools/fixture.cpp"], self.env, self.root
            )
            return subprocess.run(
                argv, cwd=self.root, env=env, capture_output=True
            ).returncode

        self.assertEqual((run(), run()), (0, 0))
        self.assertIn("direct_cache_hit", self.log.read_text().splitlines())
        self.write("src/pinned.h", "inline int other = 1;\n")
        self.assertNotEqual(run(), 0)

    def test_a_header_a_compile_asked_for_and_missed_is_compiled(self) -> None:
        # As tools/simulation/sprite-group-fixture.hpp asks for the original's.
        self.write(
            "tools/fixture.cpp",
            '#if __has_include("late.h")\n#include "late.h"\n#endif\nint used;\n',
        )
        self.assertEqual(self.compile(), (0, "miss"))
        self.assertEqual(self.compile(), (0, "hit"))
        self.write("src/late.h", "#error read\n")
        self.assertNotEqual(self.compile()[0], 0)

    def test_a_header_shadowing_across_trees_is_compiled(self) -> None:
        # As src/tests/ reaches tools/simulation/: no option or source names it.
        self.write("src/tests/fixture.cpp", '#include "../../tools/sim/shared.h"\n')
        self.write("tools/sim/shared.h", '#include "value.h"\nint used = value;\n')
        command = ["g++", "-Isrc/core", "-fsyntax-only", "src/tests/fixture.cpp"]

        def code() -> int:
            argv, env = probe.cached(command, self.env, self.root)
            return subprocess.run(
                argv, cwd=self.root, env=env, capture_output=True
            ).returncode

        self.assertEqual((code(), code()), (0, 0))
        self.assertIn("direct_cache_hit", self.log.read_text().splitlines())
        self.write("tools/sim/value.h", "inline int other = 1;\n")
        self.assertNotEqual(code(), 0)

    def worktree(self, name: str) -> Path:
        """A worktree of its own beside the others, with one fixture that reads
        a record header from a folder of the worktree that only CPATH names."""
        root = self.root / name
        for path, text in (
            ("build-rust/generated-abi/record.h", "struct R {};\n"),
            ("tools/fixture.cpp", '#include "record.h"\nR r;\n'),
        ):
            (root / path).parent.mkdir(parents=True, exist_ok=True)
            (root / path).write_text(text)
        self.enterContext(patch.object(migration, "ROOT", root))
        self.enterContext(patch.object(probe, "ROOT", root))
        return root

    def uses(self) -> str:
        counted = Counter(self.log.read_text().splitlines())
        self.log.unlink()
        return next(
            use
            for use in ("direct_cache_hit", "preprocessed_cache_hit", "cache_miss")
            if counted[use]
        )

    def test_a_second_worktree_hits_the_firsts_compile(self) -> None:
        # CPATH names the worktree's own ABI headers; ccache hashed it as it
        # stood, so every worktree compiled each probe again (#1572).
        found = []
        for name in ("one", "two"):
            with self.subTest(worktree=name):
                root = self.worktree(name)
                env = self.env | {"CPATH": str(root / "build-rust/generated-abi")}
                argv, env = probe.cached(
                    ["g++", "-fsyntax-only", "tools/fixture.cpp"], env, root
                )
                self.assertNotIn("CPATH", env)
                subprocess.run(argv, cwd=root, env=env, check=True)
                found.append(self.uses())
        self.assertEqual(found, ["cache_miss", "direct_cache_hit"])

    def test_a_second_worktree_hits_an_adapter_built_against_another_tree(
        self,
    ) -> None:
        # The reference build is outside every worktree (#1572).
        from simulation import console_adapter

        build = self.root / "build-reference"
        (build / "src/script").mkdir(parents=True)
        (build / "src/script/squirrel.cpp").write_text("")
        (build / "compile_commands.json").write_text(
            json.dumps(
                [
                    {
                        "directory": str(build),
                        "file": str(build / "src/script/squirrel.cpp"),
                        "command": "g++ -o CMakeFiles/squirrel.cpp.o -c "
                        + str(build / "src/script/squirrel.cpp"),
                    }
                ]
            )
        )
        found = []
        for name in ("one", "two"):
            with self.subTest(worktree=name):
                root = self.worktree(name)
                env = self.env | {"CPATH": str(root / "build-rust/generated-abi")}
                self.enterContext(patch.dict(os.environ, PROBE_COMPILE_ONLY="fresh"))
                console_adapter.console_adapter(
                    build,
                    root / ".local/adapter",
                    env,
                    root / "tools/fixture.cpp",
                    "fixture",
                )
                found.append(self.uses())
        self.assertEqual(found, ["cache_miss", "direct_cache_hit"])

    def test_an_adapter_reads_a_relative_folder_from_its_build(self) -> None:
        # The review of #1585: run from the worktree, a relative CPATH folder
        # named the worktree's header, not the build's.
        from simulation import console_adapter

        build = self.root / "build-reference"
        for path, text in (
            ("src/script/squirrel.cpp", ""),
            ("overlay/record.h", "struct R {};\n"),
        ):
            (build / path).parent.mkdir(parents=True, exist_ok=True)
            (build / path).write_text(text)
        (build / "compile_commands.json").write_text(
            json.dumps(
                [
                    {
                        "directory": str(build),
                        "file": str(build / "src/script/squirrel.cpp"),
                        "command": "g++ -o CMakeFiles/squirrel.cpp.o -c "
                        + str(build / "src/script/squirrel.cpp"),
                    }
                ]
            )
        )
        root = self.worktree("one")
        (root / "overlay").mkdir()
        (root / "overlay/record.h").write_text("#error the worktree's\n")
        self.enterContext(patch.dict(os.environ, PROBE_COMPILE_ONLY="fresh"))
        # Its re-check: CPLUS_INCLUDE_PATH, which GCC reads as -isystem folders.
        # Its closure check: a host without ccache.
        for variable in ("CPATH", "CPLUS_INCLUDE_PATH"):
            for ccache in (True, False):
                with (
                    self.subTest(variable=variable, ccache=ccache),
                    patch.object(
                        probe.shutil,
                        "which",
                        side_effect=shutil.which if ccache else lambda *_, **__: None,
                    ),
                ):
                    console_adapter.console_adapter(
                        build,
                        root / ".local/adapter",
                        self.env | {variable: "overlay"},
                        root / "tools/fixture.cpp",
                        "fixture",
                    )
        # A relative path in the command itself keeps the build's folder too.
        self.assertEqual(
            probe.compile_folder(["ccache", "g++", "-Ioverlay", "/a.cpp"], build),
            build,
        )
        self.assertEqual(
            probe.compile_folder(["ccache", "g++", f"-I{build}", "/a.cpp"], build),
            root,
        )
        self.assertEqual(
            probe.compile_folder(["g++", f"-I{build}", "/a.cpp"], build), build
        )

    def test_a_warning_is_replayed_on_a_hit(self) -> None:
        self.write("tools/fixture.cpp", "int main() { int unused; }\n")
        command = ["g++", "-Wall", "-fsyntax-only", "tools/fixture.cpp"]
        argv, env = probe.cached(command, self.env, self.root)
        texts = [
            subprocess.run(argv, cwd=self.root, env=env, capture_output=True).stderr
            for _ in range(2)
        ]
        self.assertIn(b"unused", texts[0])
        self.assertEqual(texts[0], texts[1])
        self.assertIn("direct_cache_hit", self.log.read_text().splitlines())

    def test_only_the_checks_compiles_run_through_ccache(self) -> None:
        plain = {"PATH": self.env["PATH"]}
        compile_ = ["g++", "-c", "a.cpp", "-o", "a.o"]
        for command, env in (
            (compile_, plain),
            (["g++", "a.o", "-o", "a"], self.env),
            (["g++", "a.cpp", "-o", "a"], self.env),
            (["ar", "-c", "a.cpp"], self.env),
            (compile_, self.env | {"PATH": "/nonexistent"}),
        ):
            with self.subTest(command=command, env=env):
                self.assertEqual(probe.cached(command, env, self.root), (command, env))
        for name in ("PROBE_COMPILE_ONLY", "ADAPTER_BUILD_CHECK"):
            argv, env = probe.cached(compile_, plain | {name: "1"}, self.root)
            self.assertEqual(argv[1:], compile_)
            self.assertEqual(Path(env["CCACHE_DIR"]).name, "check")
            self.assertEqual(env["CCACHE_MAXSIZE"], "5G")

    def test_unincluded_cpp_retirements_keep_direct_hit_while_included_cpp_invalidates(
        self,
    ) -> None:
        reference = self.root / ".local/reference/openttd"
        self.enterContext(patch.object(probe, "REFERENCE", reference))
        self.write(".local/reference/openttd/src/window_gui.cpp", "int orig = 1;\n")
        self.write(".local/reference/openttd/src/string.cpp", "int s_orig = 1;\n")
        self.write("src/window_gui.cpp", "int fork_gui = 1;\n")
        self.write("src/string.cpp", "int s_fork = 1;\n")
        self.write("tools/inc_cpp.cpp", '#include "string.cpp"\nint used = s_fork;\n')
        cmd = [
            "g++",
            "-Isrc",
            "-Isrc/core",
            f"-I{reference}/src",
            "-fsyntax-only",
            "tools/fixture.cpp",
        ]

        def run() -> list[str]:
            self.log.unlink(missing_ok=True)
            argv, env = probe.cached(cmd, self.env, self.root)
            res = subprocess.run(argv, cwd=self.root, env=env, capture_output=True)
            self.assertEqual(res.returncode, 0, res.stderr.decode(errors="replace"))
            return self.log.read_text().splitlines()

        run()
        self.assertIn("direct_cache_hit", run())
        # Retiring an un-included `.cpp` file leaves direct mode intact (#1798).
        (self.root / "src/window_gui.cpp").unlink()
        self.assertIn("direct_cache_hit", run())
        # Removing an `#include`d `.cpp` file still invalidates direct mode.
        (self.root / "src/string.cpp").unlink()
        self.assertIn("preprocessed_cache_hit", run())


if __name__ == "__main__":
    unittest.main()
