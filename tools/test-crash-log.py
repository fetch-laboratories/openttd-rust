#!/usr/bin/env python3
"""Regression checks for the crash-log-survey scenario's masks."""

import json
import sys
import unittest
from pathlib import Path
from types import ModuleType

sys.path.insert(0, str(Path(__file__).resolve().parent))

from simulation import crash_log

GAMELOG = (
    "    Revision text changed to {}, savegame version 362, {}modified,"
    " _openttd_newgrf_version = {}"
)


def log(**changes: object) -> str:
    """A small log in the layout the game writes, with sorted keys."""
    record = {
        "date": "2000-01-01 00:00:00 (UTC)",
        "game": {"gamelog": ["start", GAMELOG.format("15.3", "not ", "0x1f")]},
        "info": {
            "compiler": {"extra": "a", "name": "GCC"},
            "openttd": {"bits": 64, "version": {"content": "15.3", "hash": "1"}},
        },
        "stacktrace": ["a [0x1]", "b"],
        "timers": {"date": "1"},
        **changes,
    }
    return json.dumps(record, indent=4, sort_keys=True)


class Masks(unittest.TestCase):
    def test_values_that_name_the_build_or_the_moment_are_cut(self) -> None:
        other = log(
            date="2001-01-01 00:00:00 (UTC)",
            game={"gamelog": ["start", GAMELOG.format("g1", "", "0x2")]},
            info={
                "compiler": {"extra": "b", "name": "GCC", "version": "1"},
                "openttd": {"bits": 64, "version": {"content": "15.3", "hash": "2"}},
            },
            stacktrace=["c"],
        )
        self.assertNotEqual(other, log())
        self.assertEqual(crash_log.masked(other), crash_log.masked(log()))

    def test_every_other_value_and_the_layout_are_kept(self) -> None:
        for changes in (
            {"timers": {"date": "2"}},
            {"game": {"gamelog": ["other"]}},
            {"zeal": []},
        ):
            with self.subTest(changes=changes):
                self.assertNotEqual(
                    crash_log.masked(log(**changes)), crash_log.masked(log())
                )
        flat = "\n".join(line.replace(": ", ":") for line in log().splitlines())
        self.assertNotEqual(crash_log.masked(flat), crash_log.masked(log()))

    def test_only_the_version_of_libpng_is_left_out(self) -> None:
        libraries = {"lzo": "2.10", "png": "1.6.43", "zlib": "1.3"}
        info = {"os": {"os": "Unix"}, "libraries": libraries}
        lines = json.dumps({"info": info}, indent=4).splitlines()
        rest = crash_log.without_libpng(lines)
        self.assertEqual(
            [line for line in lines if line not in rest],
            ['            "png": "1.6.43",'],
        )
        # A library elsewhere in the log, or without a version, stays.
        kept = ['        "png": "1.6.43",', '            "png": "",']
        self.assertEqual(crash_log.without_libpng(kept), kept)


class CrashDumpVerificationTests(unittest.TestCase):
    """Synthetic Breakpad AMD64 minidump checks in tools/check-crash-dump.py (#1719)."""

    @staticmethod
    def load_checker() -> ModuleType:
        import importlib.util

        spec = importlib.util.spec_from_file_location(
            "check_crash_dump", Path(__file__).with_name("check-crash-dump.py")
        )
        assert spec and spec.loader
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)
        return mod

    @staticmethod
    def build_minidump(checker: ModuleType, **overrides: int | bool) -> bytes:
        import struct

        pid = int(overrides.get("pid", 1234))
        exception_address = int(overrides.get("exception_address", 0x401234))
        context_rip = int(overrides.get("context_rip", 0x401234))
        module_base = int(overrides.get("module_base", 0x400000))
        module_size = int(overrides.get("module_size", 0x10000))
        context_size = int(overrides.get("context_size", 0x100))
        truncate_context = bool(overrides.get("truncate_context", False))

        streams = sorted(checker.STREAMS)
        buf = bytearray(32)  # header
        dir_offset = len(buf)
        buf.extend(b"\x00" * (12 * len(streams)))

        def add_blob(blob: bytes) -> int:
            rva = len(buf)
            buf.extend(blob)
            return rva

        # UTF-16-LE module name string
        name_bytes = "/usr/bin/openttd-rust".encode("utf-16-le")
        name_rva = add_blob(struct.pack("<I", len(name_bytes)) + name_bytes)

        # AMD64 thread context
        ctx = bytearray(max(context_size, 0x100))
        struct.pack_into("<Q", ctx, 0xF8, context_rip)
        actual_ctx = bytes(ctx[:context_size])
        ctx_rva = add_blob(actual_ctx)

        entries: list[tuple[int, int, int]] = []
        for kind in streams:
            if kind == checker.THREADS:
                thread = bytearray(48)
                struct.pack_into("<I", thread, 0, pid)
                payload = struct.pack("<I", 1) + bytes(thread)
            elif kind == checker.MODULES:
                module = bytearray(108)
                struct.pack_into("<QI", module, 0, module_base, module_size)
                struct.pack_into("<I", module, 20, name_rva)
                payload = struct.pack("<I", 1) + bytes(module)
            elif kind == checker.EXCEPTION:
                exc = bytearray(168)
                struct.pack_into("<3I", exc, 0, pid, 0, checker.DUMP_REQUESTED)
                struct.pack_into("<Q", exc, 24, exception_address)
                struct.pack_into(
                    "<2I",
                    exc,
                    160,
                    context_size,
                    0xFFFF_F000 if truncate_context else ctx_rva,
                )
                payload = bytes(exc)
            else:
                payload = b"\x00\x00\x00\x00"
            rva = add_blob(payload)
            entries.append((kind, len(payload), rva))

        struct.pack_into("<4s3I", buf, 0, b"MDMP", 0, len(entries), dir_offset)
        for i, (kind, size, rva) in enumerate(entries):
            struct.pack_into("<3I", buf, dir_offset + 12 * i, kind, size, rva)
        return bytes(buf)

    def test_valid_minidump_passes_rip_and_module_checks(self) -> None:
        checker = self.load_checker()
        data = self.build_minidump(checker)
        dump = checker.Dump(data)
        self.assertEqual(dump.module_ranges(), [(0x400000, 0x10000, "openttd-rust")])
        self.assertEqual(dump.exception_addresses(), (0x401234, 0x401234))
        self.assertEqual(checker.dump_problems(dump, 1234, "openttd-rust"), [])

    def test_rejects_zero_mismatched_outside_and_truncated_context(self) -> None:
        checker = self.load_checker()
        dump_cls = checker.Dump
        dump_problems = checker.dump_problems

        zero = dump_cls(
            self.build_minidump(checker, exception_address=0, context_rip=0)
        )
        self.assertTrue(
            any("zero" in p for p in dump_problems(zero, 1234, "openttd-rust"))
        )

        mismatch = dump_cls(
            self.build_minidump(
                checker, exception_address=0x401234, context_rip=0x402000
            )
        )
        self.assertTrue(
            any("disagrees" in p for p in dump_problems(mismatch, 1234, "openttd-rust"))
        )

        outside = dump_cls(
            self.build_minidump(
                checker, exception_address=0x900000, context_rip=0x900000
            )
        )
        self.assertTrue(
            any("outside" in p for p in dump_problems(outside, 1234, "openttd-rust"))
        )

        short_ctx = dump_cls(self.build_minidump(checker, context_size=0x40))
        with self.assertRaisesRegex(RuntimeError, "invalid AMD64 thread context"):
            short_ctx.exception_addresses()

        eof_ctx = dump_cls(self.build_minidump(checker, truncate_context=True))
        with self.assertRaisesRegex(RuntimeError, "invalid AMD64 thread context"):
            eof_ctx.exception_addresses()


if __name__ == "__main__":
    unittest.main()
