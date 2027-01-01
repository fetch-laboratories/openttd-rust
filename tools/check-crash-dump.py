#!/usr/bin/env python3
"""Check the dump that a crashed Linux server with Breakpad leaves.

`crashlog/breakpad.rs` calls Breakpad's writer from Rust, by its C++ symbol and over a record
that both must lay out alike. No simulation builds a game with Breakpad, so this check takes any
build that has it: it starts a server, crashes it and reads its `crash*.dmp`.
"""

import argparse
import os
import shutil
import signal
import struct
import tempfile
from collections.abc import Iterator
from pathlib import Path

from simulation import admin_protocol, core, crash_log
from simulation.network_protocol import clean_up

SAVE = core.ROOT / "migration/saves/aircraft-route.sav"
TIMEOUT = 60
THREADS, MODULES, EXCEPTION = 3, 4, 6
# The streams by their numbers in Breakpad's minidump_format.h: threads, modules, memory, the
# exception, the system, and Linux's cpuinfo, status, cmdline, environ, auxv, maps and DSO list.
STREAMS = {THREADS, MODULES, 5, EXCEPTION, 7} | {
    0x47670000 + number for number in (3, 4, 6, 7, 8, 9, 10)
}
# MD_EXCEPTION_CODE_LIN_DUMP_REQUESTED: the game asks for the dump, and no signal does.
DUMP_REQUESTED = 0xFFFFFFFF
THREAD_SIZE, MODULE_SIZE = 48, 108
# MDRawExceptionStream offsets (Breakpad minidump_format.h): exception_address and thread_context.
EXCEPTION_ADDRESS_OFFSET = 24
EXCEPTION_CONTEXT_OFFSET = 160
# MDRawContextAMD64.rip offset and minimum context size covering it.
AMD64_RIP_OFFSET = 0xF8
AMD64_RIP_END = 0x100


class Dump:
    """A minidump: a directory of streams, each of which has a type and a place."""

    def __init__(self, data: bytes) -> None:
        self.data = data
        magic, _, count, directory = struct.unpack_from("<4s3I", data)
        if magic != b"MDMP":
            raise RuntimeError("the dump is not a minidump")
        entries = [
            struct.unpack_from("<3I", data, directory + 12 * i) for i in range(count)
        ]
        # A writer that has nothing for a stream leaves its entry empty.
        self.streams = {kind: place for kind, size, place in entries if kind and size}

    def records(self, stream: int, size: int) -> Iterator[int]:
        """Where each record of a list is."""
        start = self.streams[stream]
        (count,) = struct.unpack_from("<I", self.data, start)
        return (start + 4 + size * i for i in range(count))

    def threads(self) -> list[int]:
        return [
            struct.unpack_from("<I", self.data, at)[0]
            for at in self.records(THREADS, THREAD_SIZE)
        ]

    def module_ranges(self) -> list[tuple[int, int, str]]:
        """Each module's `(base_of_image, size_of_image, basename)`."""
        found: list[tuple[int, int, str]] = []
        for at in self.records(MODULES, MODULE_SIZE):
            base, size = struct.unpack_from("<QI", self.data, at)
            (name,) = struct.unpack_from("<I", self.data, at + 20)
            (length,) = struct.unpack_from("<I", self.data, name)
            text = self.data[name + 4 : name + 4 + length].decode("utf-16-le")
            found.append((base, size, Path(text).name))
        return found

    def modules(self) -> list[str]:
        """The names of the modules, without their folders."""
        return [name for _, _, name in self.module_ranges()]

    def exception(self) -> tuple[int, int]:
        """The thread of the exception, and its code."""
        thread, _, code = struct.unpack_from("<3I", self.data, self.streams[EXCEPTION])
        return thread, code

    def exception_addresses(self) -> tuple[int, int]:
        """`(exception_address, MDRawContextAMD64.rip)` from the exception stream."""
        start = self.streams[EXCEPTION]
        (exception_address,) = struct.unpack_from(
            "<Q", self.data, start + EXCEPTION_ADDRESS_OFFSET
        )
        data_size, rva = struct.unpack_from(
            "<2I", self.data, start + EXCEPTION_CONTEXT_OFFSET
        )
        if data_size < AMD64_RIP_END or rva + data_size > len(self.data):
            raise RuntimeError(
                f"invalid AMD64 thread context (size={data_size}, rva={rva:#x})"
            )
        (context_rip,) = struct.unpack_from("<Q", self.data, rva + AMD64_RIP_OFFSET)
        return exception_address, context_rip


def crash(
    binary: Path, baseset: Path | None, folder: Path
) -> tuple[int, int, list[str]]:
    """The main thread, the exit code and the output of a server that crashes at rest."""
    settings: crash_log.Settings = {
        "network": {"participate_survey": "no", "server_game_type": "local"},
        "server_bind_addresses": {admin_protocol.HOST: ""},
    }
    port = crash_log.free_ports(1)[0]
    settings["network"]["server_port"] = str(port)
    core.prepare_run_dir(
        crash_log.game("dump", ["pause"], settings), binary.parent, folder
    )
    if baseset is not None:
        # The server has a home of its own, so it sees no set that is installed in another.
        shutil.copytree(baseset, folder / "baseset", dirs_exist_ok=True)
    host = crash_log.Host(port, TIMEOUT, dict(os.environ), Path())
    given = crash_log.Server(binary, SAVE, folder, host)
    server = crash_log.launch_on_terminal(given, host.env)
    try:
        server.wait("paused")
        crash_log.crash_at_rest(server, signal.SIGSEGV)
        code = server.exited("SIGSEGV")
        server.joined()
    finally:
        clean_up([server])
    return server.process.pid, code, server.lines


def dump_problems(dump: Dump, pid: int, binary_name: str) -> list[str]:
    """Verify the minidump streams, exception thread/code, and RIP inside a module."""
    if missing := STREAMS - dump.streams.keys():
        return [f"the dump lacks the streams {sorted(map(hex, missing))}"]
    thread, exception = dump.exception()
    exception_address, context_rip = dump.exception_addresses()
    ranges = dump.module_ranges()
    checks = {
        f"the exception is {exception:#x}": exception == DUMP_REQUESTED,
        "the exception is not the main thread's": thread == pid,
        "the main thread is not in the list": pid in dump.threads(),
        "the game is not among the modules": any(
            name == binary_name for _, _, name in ranges
        ),
        f"exception address {exception_address:#x} disagrees with context RIP {context_rip:#x}": (
            exception_address == context_rip
        ),
        "context RIP is zero": context_rip != 0,
        f"context RIP {context_rip:#x} is outside listed modules": any(
            base <= context_rip < base + size for base, size, _ in ranges
        ),
    }
    return [problem for problem, holds in checks.items() if not holds]


def problems(binary: Path, baseset: Path | None, folder: Path) -> list[str]:
    """What is wrong with the dump, without a path or a value of this machine."""
    pid, code, lines = crash(binary, baseset, folder)
    written = any(line.startswith("Crash dump written to ") for line in lines)
    dumps = [path.name for path in folder.glob("*.dmp")]
    if code != 2 or not written or len(dumps) != 1 or not dumps[0].startswith("crash"):
        return [
            f"exit code {code}, {len(dumps)} dumps, "
            f"and the console names one: {written}"
        ]
    dump = Dump((folder / dumps[0]).read_bytes())
    print(f"streams {sorted(map(hex, dump.streams))}, {len(dump.threads())} threads")
    found = dump_problems(dump, pid, binary.name)
    if len(list(folder.glob("crash*.sav"))) != 1:
        found.append("the save is missing")
    return found


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path, help="a game that was built with Breakpad")
    parser.add_argument(
        "--baseset",
        type=Path,
        help="a folder with a graphics set, for a build that has none beside its game",
    )
    arguments = parser.parse_args()
    binary = arguments.binary.resolve()
    with tempfile.TemporaryDirectory() as folder:
        if found := problems(binary, arguments.baseset, Path(folder) / "server"):
            raise SystemExit("crash dump: " + "; ".join(found))
    print("crash dump: read")


if __name__ == "__main__":
    main()
