"""Run the Windows game with the debug output its caller redirects.

`-d` opens a console, as the original's does, and `AllocConsole` would take the redirected
streams away. It fails for a process that already has a console, and then the game keeps the
streams it was given. So the harness runs a copy of the game that the system starts with one:
the copy differs in the subsystem its PE header names, and in nothing the game reads.
"""

import struct
from pathlib import Path

WINDOWS_GUI = 2
WINDOWS_CUI = 3
# IMAGE_DOS_HEADER.e_lfanew, and Subsystem behind the signature, the file header and its place
# in the optional header, which is the same for 32-bit and 64-bit images.
PE_OFFSET = 0x3C
SUBSYSTEM = 4 + 20 + 68


def console_copy(executable: Path) -> Path:
    """A copy of the game beside it that has a console from its start."""
    image = bytearray(executable.read_bytes())
    (header,) = struct.unpack_from("<I", image, PE_OFFSET)
    if image[:2] != b"MZ" or image[header : header + 4] != b"PE\0\0":
        raise ValueError(f"{executable} is not a Windows executable")
    (subsystem,) = struct.unpack_from("<H", image, header + SUBSYSTEM)
    if subsystem != WINDOWS_GUI:
        raise ValueError(f"{executable} has subsystem {subsystem}, not the GUI's")
    struct.pack_into("<H", image, header + SUBSYSTEM, WINDOWS_CUI)
    copy = executable.with_name(f"{executable.stem}-console{executable.suffix}")
    copy.write_bytes(image)
    return copy


def with_console(executable: Path) -> Path:
    """The game to run for its debug output: on Windows its console copy."""
    return console_copy(executable) if executable.suffix == ".exe" else executable
