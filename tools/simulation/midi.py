"""Songs that scenarios give to both games: standard MIDI files, and the format of the DOS game's
`gm.cat` (#1643).

The builders write what a case needs byte for byte, also where it breaks the format. No song
may make the original read outside its data or reach `NOT_REACHED()`: a track that starts with
running status or lacks its end, a chunk of the DOS format without its end, and a note there
before the channel's first program do.
"""

import struct
from collections.abc import Iterable
from dataclasses import dataclass

END = b"\xff\x2f\x00"


def varlen(value: int) -> bytes:
    """A number of seven bits in each byte, the highest first."""
    encoded = bytes((value & 0x7F,))
    while value := value >> 7:
        encoded = bytes((value & 0x7F | 0x80,)) + encoded
    return encoded


def meta(kind: int, data: bytes) -> bytes:
    return bytes((0xFF, kind)) + varlen(len(data)) + data


def tempo(microseconds: int) -> bytes:
    return meta(0x51, microseconds.to_bytes(3, "big"))


def sysex(data: bytes, status: int = 0xF0) -> bytes:
    """A system exclusive message, or with status 0xF7 one that is continued or an escape."""
    return bytes((status,)) + varlen(len(data)) + data


def note(pitch: int, channel: int = 0, velocity: int = 64) -> bytes:
    return bytes((0x90 | channel, pitch, velocity))


def events(*timed: tuple[int, bytes]) -> bytes:
    return b"".join(varlen(delta) + event for delta, event in timed)


def chunk(data: bytes, tag: bytes = b"MTrk", length: int | None = None) -> bytes:
    size = len(data) if length is None else length
    return tag + struct.pack(">I", size) + data


def track(*timed: tuple[int, bytes]) -> bytes:
    return chunk(events(*timed, (0, END)))


def smf(
    *tracks: bytes, kind: int = 0, division: int = 96, count: int | None = None
) -> bytes:
    """A standard MIDI file with a division of `division` ticks for each quarter note."""
    number = len(tracks) if count is None else count
    header = struct.pack(">HHH", kind, number, division)
    return chunk(header, b"MThd") + b"".join(tracks)


@dataclass(frozen=True)
class Song:
    """A song, and whether the original loads it and writes it whole again."""

    name: str
    data: bytes
    loads: bool = True
    writes: bool = True


ONE_NOTE = track((3, note(60)))
MEBIBYTE = 1 << 20


def text_track(size: int) -> bytes:
    """A track whose chunk holds `size` bytes, nearly all of them a text, and a note."""
    frame = len(events((0, note(1)), (0, meta(1, bytes(MEBIBYTE // 2))), (0, END)))
    text = bytes(size - frame + MEBIBYTE // 2)
    return track((0, note(1)), (0, meta(1, text)))


def equal_ticks() -> bytes:
    """Five tracks that all have 14 notes and 5 tempos at the same ticks: only the original's
    own way to sort says in which order the 70 blocks and the 25 tempos come out."""
    return smf(
        *(
            track(
                *(
                    timed
                    for step in range(14)
                    for timed in (
                        (10, note(step, part)),
                        *(
                            [(0, tempo(400_001 + 1_000 * step + part))]
                            * (step % 3 == 0)
                        ),
                    )
                )
            )
            for part in range(5)
        ),
        kind=1,
    )


LOADED = (
    Song(
        "every message and running status",
        smf(
            track(
                (0, meta(3, b"a name")),
                (0, b"\xc1\x20"),
                (0, note(60, 1)),
                # Running status, also after messages that end it in the standard.
                (30, b"\x40\x41"),
                (1, meta(1, b"text")),
                (0, b"\x43\x00"),
                (0, sysex(b"\x7e\x7f\x09\x01\xf7")),
                (0, b"\x45\x46"),
                (127, b"\x81\x3c\x10"),
                (128, b"\xa1\x3c\x11"),
                (16_383, b"\xb1\x07\x64"),
                (16_384, b"\xe1\x01\x40"),
                (0, b"\xd1\x22"),
                (5, b"\x23"),
                (2_097_152, b"\xc2\x05"),
                (0, meta(0x7F, b"")),
            )
        ),
    ),
    Song("equal ticks", equal_ticks()),
    Song(
        "tempos on and between blocks",
        smf(
            track((0, tempo(500_003)), (100, tempo(300_007)), (150, tempo(700_001))),
            track(
                (50, note(1)),
                (50, note(2)),
                (77, note(3)),
                (200, note(4)),
                (400, note(5)),
            ),
            # The second of two tempos at one tick holds, and one after the last block does not.
            track((250, tempo(700_009)), (50, tempo(900_001)), (900, tempo(1))),
            kind=1,
            division=97,
        ),
    ),
    Song("no tempo", smf(track((7, note(1)), (1_000, note(2))), division=0x7FFF)),
    Song(
        "no tempo at the start", smf(track((9, note(1)), (9, tempo(7)), (9, note(2))))
    ),
    Song(
        "system exclusive and escapes",
        smf(
            track(
                (0, sysex(b"\x43\x12\x00")),
                # Two events that continue it, each of which becomes a message of its own.
                (10, sysex(b"\x43\x12\x01", 0xF7)),
                (10, sysex(b"\x43\x12\x02\xf7", 0xF7)),
                # The message has ended, so these are escapes, whose bytes are kept as they are.
                (10, sysex(b"\x93\x3c\x40\xc3\x01", 0xF7)),
                (0, sysex(b"", 0xF7)),
                (10, sysex(b"")),
                (10, sysex(bytes(range(100)) * 2 + b"\xf7", 0xF0)),
            )
        ),
    ),
    Song(
        "an escape that no file can hold",
        smf(track((0, note(1)), (5, sysex(b"\xf3\x01", 0xF7)), (5, note(2)))),
        writes=False,
    ),
    Song(
        "deltas beyond the standard",
        smf(
            track(
                (0x0FFF_FFFF, note(1)),
                # Too long for the writer, which leaves it out.
                (0x1FFF_FFFF, note(2)),
                # The time passes 32 bits, and the block comes first.
                (0xE000_0000, note(3)),
            )
        ),
    ),
    Song("no tracks", smf()),
    Song("a track without events", smf(track(), kind=1)),
    Song("more data than tracks", smf(ONE_NOTE, b"MTrk and more", count=1)),
    Song("a chunk of 1 MiB", smf(text_track(MEBIBYTE))),
)
REFUSED = tuple(
    Song(name, data, loads=False)
    for name, data in (
        ("a short header", smf()[:-1]),
        ("another header", b"MThe" + smf(ONE_NOTE)[4:]),
        ("a header of 7 bytes", smf(ONE_NOTE).replace(b"\x06", b"\x07", 1)),
        ("format 2", smf(ONE_NOTE, kind=2)),
        ("SMPTE time", smf(ONE_NOTE, division=0xE728)),
        ("no ticks", smf(ONE_NOTE, division=0)),
        ("fewer tracks than the header says", smf(ONE_NOTE, count=2)),
        ("another chunk", smf(ONE_NOTE, chunk(events((0, END)), b"MTrl"), kind=1)),
        ("an empty chunk", smf(chunk(b""))),
        ("a truncated track", smf(chunk(events((0, note(1)), (0, END)), length=99))),
        ("a chunk above 1 MiB", smf(text_track(MEBIBYTE + 1))),
        (
            "a tempo of two bytes",
            smf(track((0, note(1)), (0, meta(0x51, b"\x07\xa1")))),
        ),
        ("an end with data", smf(chunk(events((0, note(1)), (0, meta(0x2F, b"\0")))))),
        ("a real-time message", smf(track((0, note(1)), (0, b"\xf8")))),
        ("a delta without an event", smf(chunk(events((0, note(1))) + b"\x05"))),
        *(
            (name, smf(chunk(events((0, note(1)), (0, cut)))))
            for name, cut in (
                ("a program without its number", b"\xc0"),
                ("a meta event without its kind", b"\xff"),
                ("a meta event without its length", b"\xff\x01"),
                ("half a tempo", b"\xff\x51\x03\x07"),
                ("a system exclusive message without its length", b"\xf0"),
                ("half a system exclusive message", b"\xf0\x05\x43\x12"),
                ("an escape without its length", b"\xf7"),
                ("half an escape", b"\xf7\x05\x90\x01"),
            )
        ),
        ("half a message", smf(chunk(events((0, note(1)), (0, b"\x90\x01"))))),
        ("half a delta", smf(chunk(events((0, note(1))) + b"\x81"))),
        ("an empty text at the end", smf(chunk(events((0, meta(1, b"")))))),
        (
            "a text past the end",
            smf(chunk(events((0, note(1)), (0, b"\xff\x01\x05ab")))),
        ),
    )
)


def dos_part(data: bytes) -> bytes:
    """A segment or a master track: the distance to the next one, two bytes that the game
    skips, and the data."""
    return struct.pack("<HH", len(data) + 4, 0) + data


def dos_song(speed: int, segments: Iterable[bytes], tracks: dict[int, bytes]) -> bytes:
    """A song of the DOS game, whose tracks belong to a channel each. A track is a delay, and
    then events with the delay after each. Such a song need not say when a track ends, since
    one track ends them all."""
    parts = [dos_part(segment) for segment in segments]
    return b"".join(
        (
            bytes((speed, len(parts))),
            *parts,
            bytes((len(tracks),)),
            *(bytes((channel,)) + dos_part(data) for channel, data in tracks.items()),
        )
    )


CALL, RETURN, END_SONG, APPLAUSE = b"\xfe", b"\xfd", b"\xff", b"\xc0\x7e"


def dos_track(*timed: tuple[bytes, int], start: int = 0) -> bytes:
    """A track of the DOS format from events and the delay after each."""
    return varlen(start) + b"".join(event + varlen(delay) for event, delay in timed)


# The song calls each of its segments, one of them twice, and ends with the end command, while
# another track still has a note to play. A channel's notes are as loud as its program says.
DOS_SONG = dos_song(
    100,
    [
        # A return needs no delay after it: the caller's follows.
        dos_track((b"\x90\x3c\x40", 5), (b"\x3e\x40", 0)) + RETURN,
        dos_track((b"\x90\x40\x7f", 9), start=2) + RETURN,
    ],
    {
        0: dos_track(
            (b"\xc0\x1e", 0),
            (b"\x90\x30\x40", 3),
            (CALL + b"\x01", 4),
            (CALL + b"\x00", 0),
            # Two programs become a third, but keep their own loudness.
            (b"\xc0\x57", 1),
            (CALL + b"\x00", 200),
            (b"\x90\x50\x40", 1),
        ),
        3: dos_track(
            (b"\xc3\x3f", 0),
            (b"\x93\x31\x40", 6),
            (b"\x31\x00", 2),
            # A new speed, one that is no speed, two controllers of the game's own, a common one.
            (b"\xb3\x00\x5a", 0),
            (b"\x00\x00", 0),
            (b"\x5b\x7f", 0),
            (b"\x7e\x01", 0),
            (b"\x07\x64", 3),
            (b"\xe3\x12\x34", 1),
            (b"\x83\x33\x40", 90),
            (END_SONG, 0),
        ),
        9: dos_track((b"\x99\x24\x7f", 12), (b"\x26\x40", 100), start=1),
    },
)
DOS_SONG_HOLDS = (
    b"\x90\x30\x37",  # 64 * 110 / 128
    b"\x90\x40\x6d",  # 127 * 110 / 128, in the second segment
    b"\x90\x3e\x37",
    b"\x90\x3e\x39",  # 64 * 115 / 128, once the program has changed
    b"\xc0\x3e",
    b"\xc3\x3e",
    b"\x93\x31\x3f",  # 64 * 127 / 128
    b"\x93\x31\x00",
    b"\x93\x33\x3f",  # A note off with a loudness starts a note.
    b"\x99\x24\x4f",  # 127 * 80 / 128
    b"\x99\x26\x28",
    b"\xb3\x5b\x1e",
    b"\xb3\x07\x64",
    b"\xe3\x12\x34",
)
# The bank select and the controller 126, which the game keeps for itself, and the note after
# the end.
DOS_SONG_LACKS = (b"\xb3\x00", b"\xb3\x7e", b"\x90\x50")
# This one plays until the game stops it after 100,000 ticks. Its second speed is higher than the
# rate of the ticks, so that the 16 bits of the game's counter overflow again and again.
ENDLESS_SONG = dos_song(
    255,
    [],
    {
        4: dos_track(
            (b"\xc4\x05", 0),
            (b"\x94\x20\x40", 10_000),
            (b"\x21\x40", 10_000),
            (b"\xb4\x00\xff", 0),
            *((bytes((0x94, pitch, 64)), 10_000) for pitch in range(0x22, 0x2C)),
            (END_SONG, 0),
        )
    },
)
# This one ends with the applause, but plays the tick to its end.
APPLAUDED = dos_song(
    255,
    [],
    {
        2: dos_track((b"\xc2\x12", 0), (b"\x92\x11\x40", 7), (APPLAUSE, 1)),
        5: dos_track(
            (b"\xc5\x05", 0), (b"\x95\x12\x7f", 7), (b"\x13\x7f", 1), (b"\x14\x7f", 1)
        ),
    },
)
APPLAUDED_HOLDS = (b"\x92\x11\x2a", b"\x95\x12\x59", b"\x95\x13\x59")
APPLAUDED_LACKS = (b"\xc2\x7e", b"\x95\x14")
