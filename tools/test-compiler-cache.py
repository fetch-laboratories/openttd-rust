#!/usr/bin/env python3
"""Check shared cache provenance and explicit return to ordinary CMake mode."""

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
        self.assertTrue(identity["prefix"].startswith("compiler-v1-"))

    def test_candidate_max_size_overrides_config_without_changing_it(self) -> None:
        original = {"PATH": "/bin", "CCACHE_MAXSIZE": "1G"}
        reference = migration.compiler_cache_environment(original, "reference")
        candidate = migration.compiler_cache_environment(original, "candidate")
        self.assertEqual(candidate["CCACHE_MAXSIZE"], "20G")
        self.assertEqual(reference["CCACHE_MAXSIZE"], "5G")
        self.assertEqual(original["CCACHE_MAXSIZE"], "1G")
        config = (migration.ROOT / "migration/ccache.conf").read_text().splitlines()
        self.assertIn("max_size = 5G", config)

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
            self.assertEqual(env["CCACHE_MAXSIZE"], "2G")


if __name__ == "__main__":
    unittest.main()
