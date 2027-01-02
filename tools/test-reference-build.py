#!/usr/bin/env python3
"""Tests of the reference build's idle check and of the lock it is asked under (#1411)."""

import contextlib
import io
import os
import shutil
import subprocess
import tempfile
import threading
import time
import unittest
from pathlib import Path
from types import SimpleNamespace
from typing import cast
from unittest.mock import Mock, patch

import reference_build
from validation_execution import holders

import migration

NINJA = shutil.which("ninja")
# The original's build in small: a version step whose first output never exists, an
# object of what it makes, and a program of that and another object. The version is the
# checkout's commit and whether it is changed, read as FindVersion.cmake reads it.
MANIFEST = """\
rule CUSTOM_COMMAND
  command = $COMMAND
rule cc
  command = cat $in > $out $FLAGS

build find_version: phony CMakeFiles/find_version generated/rev.cpp

build CMakeFiles/find_version generated/rev.cpp | ${{cmake_ninja_workdir}}generated/all: CUSTOM_COMMAND
  COMMAND = cd {source} && sh version.sh -DFIND_VERSION_BINARY_DIR={build}/generated
  restat = 1

build rev.o: cc generated/rev.cpp
build main.o: cc {source}/main.cpp
build openttd: cc rev.o main.o
build tool: cc main.o
build openttd_test: cc main.o
build all: phony openttd openttd_test
build build.ninja: cc {source}/CMakeLists.txt
  generator = 1
default all
"""

VERSION_STEP = """\
folder=${1#*=}
mkdir -p "$folder"
git update-index -q --refresh
{ git rev-parse HEAD; git diff-index HEAD; } > "$folder/new"
cmp -s "$folder/new" "$folder/rev.cpp" || cp "$folder/new" "$folder/rev.cpp"
rm "$folder/new"
"""


# The candidate's CMake globs: a step that re-checks the globbed folders each time and
# touches its stamp, on which the build file depends, only when a glob changed (#1727).
GLOB_STEP = """\
rule VERIFY_GLOBS
  command = {cmake} -P {build}/CMakeFiles/VerifyGlobs.cmake
  generator = 1
build {build}/CMakeFiles/VerifyGlobs.cmake_force: phony
build {build}/CMakeFiles/cmake.verify_globs: VERIFY_GLOBS | {build}/CMakeFiles/VerifyGlobs.cmake_force
  restat = 1
"""

GLOB_SCRIPT = """\
file(GLOB NEW_GLOB LIST_DIRECTORIES true "{source}/*.ini")
set(OLD_GLOB
  )
if(NOT "${{NEW_GLOB}}" STREQUAL "${{OLD_GLOB}}")
  message("-- GLOB mismatch!")
  file(TOUCH_NOCREATE "{build}/CMakeFiles/cmake.verify_globs")
endif()
"""
CMAKE = shutil.which("cmake")


@unittest.skipUnless(NINJA and os.name == "posix", "needs ninja and sh")
class OutdatedTests(unittest.TestCase):
    def setUp(self) -> None:
        top = Path(self.enterContext(tempfile.TemporaryDirectory())).resolve()
        self.source, self.build = top / "source", top / "build"
        self.source.mkdir()
        self.build.mkdir()
        self.git("init", "-q")
        self.git("config", "user.name", "t")
        self.git("config", "user.email", "t@t")
        (self.source / "main.cpp").write_text("main\n")
        (self.source / "version.sh").write_text(VERSION_STEP)
        self.manifest = MANIFEST.format(source=self.source, build=self.build)
        # CMake writes the build file; here its input is the build file itself.
        (self.source / "CMakeLists.txt").write_text(self.manifest)
        self.git("add", "-A")
        self.git("commit", "-qm", "x")
        (self.build / "build.ninja").write_text(self.manifest)
        self.ninja()

    def git(self, *arguments: str) -> None:
        subprocess.run(["git", *arguments], cwd=self.source, check=True)

    def ninja(self) -> None:
        subprocess.run([str(NINJA)], cwd=self.build, check=True, capture_output=True)

    def outdated(
        self, *targets: str, ignore_revision_metadata: bool = False
    ) -> str | None:
        return reference_build.outdated(
            self.build,
            self.source,
            str(NINJA),
            targets,
            ignore_revision_metadata=ignore_revision_metadata,
        )

    def test_a_finished_build_is_idle_though_ninja_plans_its_version_step(self) -> None:
        planned = subprocess.check_output([str(NINJA), "-n"], cwd=self.build, text=True)
        self.assertNotIn(reference_build.IDLE, planned)
        self.assertIsNone(self.outdated())

    def test_asking_writes_nothing(self) -> None:
        # A new time for the same text is what makes Git refresh its index.
        os.utime(self.source / "main.cpp", (1, 1))
        os.utime(self.build / "openttd")

        def files() -> dict[Path, tuple[int, bytes]]:
            return {
                path: (path.stat().st_mtime_ns, path.read_bytes())
                for top in (self.source, self.build)
                for path in top.rglob("*")
                if path.is_file()
            }

        before = files()
        self.assertIsNone(self.outdated())
        self.assertEqual(files(), before)

    def test_each_thing_left_to_do_is_a_reason(self) -> None:
        def newer(path: Path) -> None:
            later = time.time() + 5
            os.utime(path, (later, later))

        def edit(old: str, new: str) -> None:
            path = self.build / "build.ninja"
            self.assertIn(old, path.read_text())
            path.write_text(path.read_text().replace(old, new))

        for label, change in (
            ("a source", lambda: newer(self.source / "main.cpp")),
            ("a CMake input", lambda: newer(self.source / "CMakeLists.txt")),
            ("no object", lambda: (self.build / "main.o").unlink()),
            ("no version", lambda: (self.build / "generated/rev.cpp").unlink()),
            # Behind the version step, whose plan hides why these are stale.
            ("no program", lambda: (self.build / "openttd").unlink()),
            ("its object", lambda: newer(self.build / "rev.o")),
            (
                "its command",
                lambda: edit(
                    "openttd: cc rev.o main.o\n",
                    "openttd: cc rev.o main.o\n  FLAGS = 2>&1\n",
                ),
            ),
        ):
            with self.subTest(label):
                change()
                self.assertIsNotNone(self.outdated())
                for path in self.source.glob("*.*"):
                    os.utime(path, (1, 1))
                shutil.rmtree(self.build)
                self.build.mkdir()
                (self.build / "build.ninja").write_text(self.manifest)
                self.ninja()
                self.assertIsNone(self.outdated())

    def test_only_the_given_targets_count(self) -> None:
        (self.build / "openttd_test").unlink()
        self.assertIsNotNone(self.outdated())
        self.assertIsNone(self.outdated("openttd"))
        self.assertIsNotNone(self.outdated("tool"))

    def test_another_version_is_a_reason(self) -> None:
        self.git("commit", "-qm", "y", "--allow-empty")
        self.assertEqual(self.outdated(), "generated/rev.cpp would change")
        self.ninja()
        self.assertIsNone(self.outdated())
        (self.source / "new.cpp").write_text("")
        self.git("add", "-A")
        self.assertEqual(self.outdated(), "generated/rev.cpp would change")

    @unittest.skipUnless(CMAKE, "needs cmake")
    def test_a_glob_step_runs_apart_and_finds_a_new_file(self) -> None:
        names = {"source": self.source, "build": self.build, "cmake": CMAKE}
        stamp = self.build / "CMakeFiles/cmake.verify_globs"
        self.manifest = GLOB_STEP.format(**names) + self.manifest.replace(
            f"build build.ninja: cc {self.source}/CMakeLists.txt\n",
            f"build build.ninja: cc {self.source}/CMakeLists.txt | {stamp}\n",
        )
        (self.source / "CMakeLists.txt").write_text(self.manifest)
        self.git("commit", "-qam", "globs")
        (self.build / "build.ninja").write_text(self.manifest)
        stamp.parent.mkdir(exist_ok=True)
        (stamp.parent / "VerifyGlobs.cmake").write_text(GLOB_SCRIPT.format(**names))
        (self.build / "CMakeCache.txt").write_text(f"CMAKE_COMMAND:INTERNAL={CMAKE}\n")
        stamp.touch()
        self.ninja()
        planned = subprocess.check_output([str(NINJA), "-n"], cwd=self.build, text=True)
        self.assertIn("VerifyGlobs", planned)
        self.assertIsNone(self.outdated())
        before = stamp.stat().st_mtime_ns
        (self.source / "a.ini").write_text("")
        self.assertEqual(self.outdated(), "a CMake glob would find other files")
        self.assertEqual(stamp.stat().st_mtime_ns, before)

    def test_a_version_step_of_another_form_is_a_reason(self) -> None:
        path = self.build / "build.ninja"
        path.write_text(path.read_text().replace("find_version", "version"))
        self.assertIn("known form", self.outdated() or "")

    def test_failed_version_probe_returns_failed_reason_even_when_ignoring_metadata(
        self,
    ) -> None:
        (self.source / "version.sh").write_text("exit 1\n")
        for ignore in (False, True):
            with self.subTest(ignore_revision_metadata=ignore):
                self.assertEqual(
                    self.outdated(ignore_revision_metadata=ignore),
                    reference_build.VERSION_FAILED,
                )

    def test_ignore_revision_metadata_only_skips_git_metadata_lines(self) -> None:
        template = (
            "bool IsReleasedVersion() {{ return HasBit(_openttd_newgrf_version, {bit}); }}\n"
            'const std::string _openttd_revision = "{rev}";\n'
            'const std::string_view _openttd_revision_hash = "{sha}";\n'
            'const std::string_view _openttd_revision_year = "{year}";\n'
            "const uint8_t _openttd_revision_modified = {mod};\n"
            "const uint8_t _openttd_revision_tagged = 0;\n"
            'const std::string_view _openttd_content_version = "15.3";\n'
            "const uint32_t _openttd_newgrf_version = (15 + 16) << 24;\n"
        )
        version_script = 'folder=${1#*=}\nmkdir -p "$folder"\ncp "$PWD/rev.expected" "$folder/rev.cpp"\n'
        (self.source / "version.sh").write_text(version_script)
        (self.source / "rev.expected").write_text(
            template.format(
                bit=19, rev="20270102-g1111111111", sha="1" * 40, year="2027", mod=0
            )
        )
        self.ninja()
        self.assertIsNone(self.outdated())

        # Pure Git metadata change is skipped only when ignore_revision_metadata=True.
        (self.source / "rev.expected").write_text(
            template.format(
                bit=19, rev="20270102-g2222222222M", sha="2" * 40, year="2027", mod=2
            )
        )
        self.assertEqual(self.outdated(), reference_build.VERSION_CHANGED)
        self.assertIsNone(self.outdated(ignore_revision_metadata=True))

        # Generated C++ code change is never skipped.
        (self.source / "rev.expected").write_text(
            template.format(
                bit=20, rev="20270102-g2222222222M", sha="2" * 40, year="2027", mod=2
            )
        )
        self.assertEqual(
            self.outdated(ignore_revision_metadata=True),
            reference_build.VERSION_CHANGED,
        )


class SharedLockTests(unittest.TestCase):
    """build_reference beside a preflight that compiles against the reference."""

    def setUp(self) -> None:
        self.local = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.enterContext(patch.object(migration, "COMMON_LOCAL", self.local))
        self.built: list[str] = []
        self.stale = True
        self.enterContext(
            patch.object(migration, "stale_reference", side_effect=self.reason)
        )
        self.enterContext(
            patch.object(migration, "build_game", side_effect=self.build_game)
        )
        self.enterContext(contextlib.redirect_stdout(io.StringIO()))

    def reason(self, *_: object) -> str | None:
        return "stale" if self.stale else None

    def build_game(self, *_: object) -> None:
        (holder,) = holders(self.local / "reference.lock")
        self.built.append(holder["mode"])
        time.sleep(0.2)
        self.stale = False

    def start(self) -> threading.Thread:
        execution = cast(
            migration.Execution, SimpleNamespace(select_role=Mock(return_value={}))
        )
        run = threading.Thread(
            target=migration.build_reference,
            args=(execution, Path("/build"), []),
            daemon=True,
        )
        run.start()
        return run

    @unittest.skipIf(os.name == "nt", "Windows has no shared lock here")
    def test_a_current_reference_needs_no_lock_of_its_own(self) -> None:
        self.stale = False
        with migration.reference_lock(shared=True):
            run = self.start()
            run.join(20)
            self.assertFalse(run.is_alive())
        self.assertEqual(self.built, [])

    def test_a_stale_reference_waits_until_the_lock_is_its_own(self) -> None:
        with migration.reference_lock(shared=True):
            run = self.start()
            run.join(1)
            self.assertTrue(run.is_alive())
            self.assertEqual(self.built, [])
        run.join(20)
        self.assertEqual(self.built, ["exclusive"])

    def test_two_that_find_it_stale_build_it_once(self) -> None:
        with migration.reference_lock(shared=True):
            runs = [self.start(), self.start()]
            time.sleep(1)
        for run in runs:
            run.join(20)
            self.assertFalse(run.is_alive())
        self.assertEqual(self.built, ["exclusive"])


class CheckoutTests(unittest.TestCase):
    """What each run asks of the reference checkout before it starts."""

    def test_a_checkout_that_is_there_needs_the_lock_only_shared(self) -> None:
        for exists in (True, False):
            with (
                self.subTest(exists=exists),
                tempfile.TemporaryDirectory() as directory,
                patch.object(migration, "REFERENCE", Path(directory) / "openttd"),
                patch.object(migration, "reference_lock") as lock,
                patch.object(migration, "ensure_reference", side_effect=RuntimeError),
                patch.object(migration, "sanitizer_exec"),
                patch("sys.argv", ["migration.py", "build"]),
                self.assertRaises(RuntimeError),
            ):
                if exists:
                    migration.REFERENCE.mkdir()
                migration.main()
            lock.assert_called_once_with(shared=exists)

    def test_the_checkout_is_checked_without_a_write(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)

            def git(*arguments: str) -> str:
                identity = ("-c", "user.name=t", "-c", "user.email=t@t")
                command = ["git", *identity, *arguments]
                return subprocess.check_output(command, cwd=root, text=True).strip()

            git("init", "-q")
            (root / "a.cpp").write_text("a\n")
            git("add", "-A")
            git("commit", "-qm", "x")
            # A new time for the same text is what makes `git status` write.
            os.utime(root / "a.cpp", (1, 1))
            index = root / ".git/index"
            before = index.read_bytes()
            commit = {"commit": git("rev-parse", "HEAD")}
            with (
                patch.object(migration, "REFERENCE", root),
                patch.object(migration, "BASELINE", commit),
            ):
                migration.ensure_reference()
                self.assertEqual(index.read_bytes(), before)
                (root / "b.cpp").write_text("")
                with self.assertRaisesRegex(RuntimeError, "has changes"):
                    migration.ensure_reference()


class StaleReferenceTests(unittest.TestCase):
    def test_what_a_build_would_do_beyond_ninja_is_a_reason_too(self) -> None:
        build = Path(self.enterContext(tempfile.TemporaryDirectory()))
        execution = cast(
            migration.Execution,
            SimpleNamespace(
                args=SimpleNamespace(action="build", sanitize=True, tsan=False),
                instruction_mode=False,
                cache_executable=None,
                report={},
            ),
        )
        idle = self.enterContext(
            patch.object(migration.reference_build, "outdated", return_value=None)
        )
        configured = self.enterContext(
            patch.object(migration, "configured_as", return_value=False)
        )
        ensure = self.enterContext(patch.object(migration, "ensure_reference"))
        self.enterContext(
            patch.object(migration, "verify_compiler_cache_options", return_value={})
        )
        self.enterContext(
            patch("simulation.instructions.build_record", return_value="now")
        )
        (build / "CMakeCache.txt").write_text("CMAKE_MAKE_PROGRAM:FILEPATH=/ninja\n")

        def reason() -> str | None:
            return migration.stale_reference(execution, build, [], {})

        self.assertEqual(reason(), "not configured as asked")
        configured.return_value = True
        self.assertEqual(reason(), "no graphics")
        (build / migration.GRAPHICS).mkdir(parents=True)
        self.assertIsNone(reason())
        source = migration.REFERENCE.resolve()
        idle.assert_called_once_with(
            build,
            source,
            "/ninja",
            ["openttd", "regression_files"],
            ignore_revision_metadata=False,
        )
        idle.return_value = "work"
        self.assertEqual(reason(), "work")
        idle.return_value = None
        execution.instruction_mode = True
        record = build / "instruction-build.json"
        for text, stale in (
            (None, True),
            ("of an older executable", True),
            ("now", False),
        ):
            if text is not None:
                record.write_text(text)
            with self.subTest(record=text):
                self.assertEqual(reason() is not None, stale)
        # A changed checkout is refused, not rebuilt.
        ensure.side_effect = RuntimeError("Reference checkout has changes")
        with self.assertRaisesRegex(RuntimeError, "has changes"):
            reason()


if __name__ == "__main__":
    unittest.main()
