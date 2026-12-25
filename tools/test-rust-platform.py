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

import migration

platform = runpy.run_path(str(Path(__file__).with_name("check-rust-platform.py")))
freshness = platform["freshness"]
check_windows_link = platform["check_windows_link"]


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
                '/out:src/settingsgen/settingsgen.exe @"inner response.rsp"',
                encoding="utf-8-sig",
            )
            result = SimpleNamespace(
                returncode=0,
                stdout=b"cl.exe /c settingsgen.cpp\ncmake -E vs_link_exe -- link.exe @link.rsp\nlink.exe /out:openttd.exe\n",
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
                                "tools",
                                "settingsgen",
                                "src/settingsgen/settingsgen",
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
    def test_deployment_and_profile_invalidation(self) -> None:
        for system, minimum in (
            ("Darwin", "11.0"),
            ("Darwin", "12.0"),
            ("Windows", ""),
        ):
            for invalidates in (True, False):
                with self.subTest(
                    system=system, minimum=minimum, invalidates=invalidates
                ):
                    self.trial(system, minimum, invalidates)

    def trial(self, system: str, minimum: str, invalidates: bool) -> None:
        with tempfile.TemporaryDirectory() as directory:
            build = Path(directory)
            archive = build / "archive"
            stamp = build / "rust-build-configuration.txt"
            successful = build / "rust-build-configuration.txt.successful"
            configuration = {"platform": system, "deployment_target": minimum}
            current = configuration.copy()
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
                    if system == "Darwin":
                        target = next(
                            arg.split("=", 1)[1]
                            for arg in argv
                            if str(arg).startswith("-DCMAKE_OSX_DEPLOYMENT_TARGET=")
                        )
                        trials.append(target)
                        current["deployment_target"] = target
                        effective = json.dumps(current).encode()
                    else:
                        units = (env or os.environ).get(
                            "CARGO_PROFILE_RELEASE_CODEGEN_UNITS"
                        )
                        trials.append(units)
                        effective = (
                            original if units is None else original + units.encode()
                        )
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
                    migration, "rust_configuration", side_effect=lambda _: current
                ),
            ):
                if invalidates:
                    freshness(build, build, configuration)
                    changed = "11.0" if minimum == "12.0" else "12.0"
                    expected = (
                        [minimum, changed, minimum, minimum]
                        if system == "Darwin"
                        else [None, "2", None, None]
                    )
                    self.assertEqual(trials, expected)
                    self.assertEqual(stamp.read_bytes(), original)
                else:
                    with self.assertRaises(RuntimeError):
                        freshness(build, build, configuration)


if __name__ == "__main__":
    unittest.main()
