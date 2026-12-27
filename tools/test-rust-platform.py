#!/usr/bin/env python3
"""Check platform freshness against effective configuration and archive changes."""

import contextlib
import hashlib
import io
import json
import os
import runpy
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from typing import Any
from unittest.mock import Mock, patch

from windows_console import console_copy

import migration

platform = runpy.run_path(str(Path(__file__).with_name("check-rust-platform.py")))
freshness = platform["freshness"]
check_windows_link = platform["check_windows_link"]


class XAudio2Tests(unittest.TestCase):
    def test_a_cache_without_the_librarys_name_is_read_again(self) -> None:
        """A build directory from before the name was read knows only that it exists."""
        modules = Path(__file__).parents[1] / "cmake"
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            (root / "windows.h").write_text(
                "#define NTDDI_WIN8 1\n#define _WIN32_WINNT_WIN8 1\n"
            )
            (root / "xaudio2.h").write_text('#define XAUDIO2_DLL_A "stub_8.dll"\n')
            (root / "CMakeLists.txt").write_text(
                "cmake_minimum_required(VERSION 3.17)\nproject(probe CXX)\n"
                f'list(APPEND CMAKE_MODULE_PATH "{modules.as_posix()}")\n'
                "find_package(Xaudio2)\n"
                'message(STATUS "found=${XAUDIO2_FOUND} name=${XAUDIO2_DLL}")\n'
            )
            seeded = ["-DXAUDIO2_FOUND=1", f"-DCMAKE_CXX_FLAGS=-I{root.as_posix()}"]
            for arguments in (seeded, []):
                result = subprocess.run(
                    ["cmake", "-S", root, "-B", root / "build", *arguments],
                    capture_output=True,
                    text=True,
                )
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertIn("found=1 name=stub_8.dll", result.stdout)


class WindowsTargetTests(unittest.TestCase):
    def test_32_bit_windows_is_refused_before_any_other_guard(self) -> None:
        script = Path(__file__).parents[1] / "cmake/WindowsRust.cmake"

        def configure(width: int) -> str:
            result = subprocess.run(
                ["cmake", f"-DCMAKE_SIZEOF_VOID_P={width}", "-P", str(script)],
                capture_output=True,
                text=True,
            )
            self.assertNotEqual(result.returncode, 0)
            return " ".join(result.stderr.split())

        self.assertIn(
            "32-bit Windows (x86, i686-pc-windows-msvc) is unsupported", configure(4)
        )
        # In script mode x64 passes the width check and stops at the next guard.
        self.assertIn("Windows Rust requires native Windows", configure(8))

    def test_metadata_accepts_neither_windows_i686_nor_the_linux_test_proxy(
        self,
    ) -> None:
        for target in ("i686-pc-windows-msvc", "i686-unknown-linux-gnu"):
            with (
                self.subTest(target=target),
                patch.object(
                    migration, "cmake_cache", return_value={"RUST_TARGET": target}
                ),
                self.assertRaisesRegex(RuntimeError, "supported validated target"),
            ):
                migration.rust_configuration(Path("build"))


class CrossTargetTests(unittest.TestCase):
    def test_the_browser_toolchain_is_refused_as_any_other_cross_target(self) -> None:
        script = Path(__file__).parents[1] / "cmake/Rust.cmake"
        # The variables emsdk's toolchain file sets; EMSCRIPTEN once passed this check.
        options = ["-DCMAKE_SYSTEM_NAME=Emscripten", "-DEMSCRIPTEN=ON"]
        result = subprocess.run(
            ["cmake", *options, "-P", str(script)], capture_output=True, text=True
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("requires a supported native target", result.stderr)


class WindowsConsoleTests(unittest.TestCase):
    def test_the_copy_differs_from_the_game_in_its_subsystem_alone(self) -> None:
        image = bytearray(range(256)) * 2
        image[:2], image[0x3C:0x40] = b"MZ", (0x80).to_bytes(4, "little")
        image[0x80:0x84] = b"PE\0\0"
        subsystem = slice(0x80 + 92, 0x80 + 94)
        image[subsystem] = b"\2\0"
        with tempfile.TemporaryDirectory() as directory:
            game = Path(directory) / "openttd.exe"
            game.write_bytes(image)
            copy = console_copy(game)
            self.assertEqual(copy.parent, game.parent)
            self.assertEqual(game.read_bytes(), image)
            image[subsystem] = b"\3\0"
            self.assertEqual(copy.read_bytes(), image)
            # A game that has a console already would prove nothing about the copy.
            with self.assertRaisesRegex(ValueError, "subsystem 3"):
                console_copy(copy)


class WindowsLinkTests(unittest.TestCase):
    def test_native_group_in_nested_response_files(self) -> None:
        with tempfile.TemporaryDirectory(prefix="Rust link ") as directory:
            build = Path(directory)
            arguments = [
                "kernel32.lib",
                "kernel32.lib",
                "C:/Program Files/SDK/native.lib",
                "/defaultlib:libcmt",
            ]
            group = 'kernel32.lib kernel32.lib "C:/Program Files/SDK/native.lib" /defaultlib:libcmt'
            (build / "link.rsp").write_text(
                '/out:openttd.exe @"inner response.rsp"',
                encoding="utf-8-sig",
            )
            result = SimpleNamespace(
                returncode=0,
                stdout=b"cl.exe /c openttd.cpp\ncmake -E vs_link_exe -- link.exe @link.rsp\nlink.exe /out:openttd_test.exe\n",
            )
            for content, accepted in (
                (group, True),
                (group.replace("kernel32.lib kernel32.lib", "kernel32.lib"), False),
                (group.replace(" /defaultlib", " unrelated.lib /defaultlib"), False),
                (group.replace("kernel32.lib", "kernel32.lib.other"), False),
            ):
                with self.subTest(content=content):
                    (build / "inner response.rsp").write_text(content)
                    with patch.dict(
                        check_windows_link.__globals__, run=lambda *args: result
                    ):

                        def check() -> None:
                            check_windows_link(
                                build,
                                build,
                                "game",
                                "game",
                                "openttd",
                                {"native_libraries": arguments},
                            )

                        if accepted:
                            check()
                        else:
                            with self.assertRaises(RuntimeError):
                                check()
            (build / "inner response.rsp").unlink()
            with patch.dict(check_windows_link.__globals__, run=lambda *args: result):
                with self.assertRaises(FileNotFoundError):
                    check()


class MainTests(unittest.TestCase):
    def test_the_game_is_checked_with_or_without_a_generators_build(self) -> None:
        """A Windows merge that changes no build rule names no --tools (#1452)."""
        main = platform["main"]
        game = ["check_build game", "redirected_console"]
        generators = ["check_build tools", "refusals", "freshness", "fresh_generators"]
        names = [step.split()[0] for step in game + generators]
        for tools, expected in (
            ([], game),
            (["--tools", "tools"], game + generators),
        ):
            stubs = Mock()
            with (
                tempfile.TemporaryDirectory() as directory,
                patch.dict(main.__globals__, {n: getattr(stubs, n) for n in names}),
                patch("sys.argv", ["check", "--target", "x86_64-pc-windows-msvc"]),
                contextlib.redirect_stdout(io.StringIO()),
            ):
                sys.argv += ["--build", "build", "--output", directory, *tools]
                main()
            called = [
                f"{name} {args[1]}" if name == "check_build" else name
                for name, args, _ in stubs.mock_calls
            ]
            self.assertEqual(called, expected)


class FreshnessTests(unittest.TestCase):
    def test_profile_invalidation(self) -> None:
        for invalidates in (True, False):
            with self.subTest(invalidates=invalidates):
                self.trial(invalidates)

    def trial(self, invalidates: bool) -> None:
        with tempfile.TemporaryDirectory() as directory:
            build = Path(directory)
            archive = build / "archive"
            stamp = build / "rust-build-configuration.txt"
            successful = build / "rust-build-configuration.txt.successful"
            configuration = {"platform": "Windows"}
            original = json.dumps(configuration).encode()
            stamp.write_bytes(original)
            archive.touch()
            successful.write_text(hashlib.sha256(original).hexdigest())
            previous = original
            trials: list[str | None] = []

            def run(
                argv: list[Any], log: Path, env: dict[str, str] | None = None
            ) -> SimpleNamespace:
                nonlocal previous
                if "-S" in argv:
                    units = (env or os.environ).get(
                        "CARGO_PROFILE_RELEASE_CODEGEN_UNITS"
                    )
                    trials.append(units)
                    effective = original if units is None else original + units.encode()
                    if invalidates:
                        stamp.write_bytes(effective)
                elif stamp.read_bytes() != previous:
                    modified = archive.stat().st_mtime_ns + 1_000_000_000
                    os.utime(archive, ns=(modified, modified))
                    previous = stamp.read_bytes()
                    successful.write_text(hashlib.sha256(previous).hexdigest())
                return SimpleNamespace(returncode=0)

            with (
                patch.dict(os.environ, {}, clear=True),
                patch.dict(freshness.__globals__, run=run),
                patch.object(migration, "rust_archive", return_value=archive),
                patch.object(
                    migration, "rust_configuration", return_value=configuration
                ),
            ):
                if invalidates:
                    freshness(build, build, configuration)
                    self.assertEqual(trials, [None, "2", None, None])
                    self.assertEqual(stamp.read_bytes(), original)
                else:
                    with self.assertRaises(RuntimeError):
                        freshness(build, build, configuration)


if __name__ == "__main__":
    unittest.main()
