"""Sounds that both games load, play and mix (#1320).

No other scenario plays a sound: the runs use the null driver, and no unit test loads a
sample. `sound-console.cpp`, linked into both games, plays the sounds of made-up sets and
NewGRFs, asks the mixer for its output as a driver would, and prints a checksum and the first
values of it. Every file here is generated, the Opus streams included: any payload decodes, so
they need no encoder.

It also loads each song of two made-up music sets as the drivers of Windows would, which no driver
of Linux does, prints the tempos and blocks, and has the console command `dumpsmf` write them.

The Opus sounds load only in games built with the opusfile library. Both games must have it or
both lack it, and CI must have it.
"""

import math
import os
import re
import struct
from collections import Counter
from collections.abc import Iterable, Mapping, Sequence
from dataclasses import dataclass
from pathlib import Path

from . import core, midi
from .base_sets import SONGS as MUSIC_ENTRIES
from .base_sets import SOUNDS, base_set, cat, md5, music
from .console_adapter import console_adapter
from .newgrf_loading import change, dword, info, word

NAME = "sound-playback"
SOUND_COUNT = 73
NEW_FORMAT = 1 << 31


class Scenario(core.Scenario, total=False):
    sound: bool
    # The folder of sets and NewGRFs a preparation game finds.
    sound_files: str


Run = core.Run

# Personal folders of the two builds, below the run's home.
PERSONAL = (".openttd", ".openttd-rust")
GRFS = ("sound-v1.grf", "sound-v2.grf")
SETS = ("Old bank", "New bank", "Wrong count", "NoSound")
# What the original must show, so that the scenario cannot go blind.
REQUIRED = {
    **{f"set {name} true": 1 for name in SETS},
    "play Old bank ": 2 * SOUND_COUNT,
    "play New bank ": 2 * SOUND_COUNT,
    "play Wrong count ": 2 * SOUND_COUNT,
    "play newgrf ": 10,
    "rate ": 16,
    "volume ": 5,
    "many ": 3,
    "stop ": 4,
    "music ": 3,
    "place ": 100,
    "build ": 48,
    "override ": 3,
    "complete": 1,
}
# The refusals of the loaders, which `-d grf=2` logs.
LOGGED = re.compile(
    r"(SoundLoader_\w+: .*|LoadSound \[.*|LoadNewGRFSound \[.*|Incorrect number of sounds.*)"
)
# In the order of the two music sets.
DOS_SONGS = (
    midi.Song("a DOS song", midi.DOS_SONG),
    midi.Song("an endless DOS song", midi.ENDLESS_SONG),
)
SONGS = (*midi.LOADED, *DOS_SONGS, *midi.REFUSED)
LOADS = re.compile(r"midi \d+ (true|false) ")
CONSOLE_LOG = "midi-console.log"
# What the console says of `dumpsmf` before the first song, after a song, and after the last.
UNKNOWN = "Command 'dumpsmf' not found."
DUMPED = "File written successfully."
USAGE = "Write the current song to a Standard MIDI File. Usage: 'dumpsmf <filename>'."
NOT_DUMPED = ("An error occurred writing MIDI file.", USAGE)
NO_NAME = ("You must specify a filename to write MIDI data to.", USAGE)
NO_SONG = (
    "There is no MIDI file loaded currently, make sure music is playing, and you're using a "
    "driver that works with raw MIDI.",
    USAGE,
)
REFUSALS = (
    "SoundLoader_Wav: Unsupported format 3,",
    "SoundLoader_Wav: Unsupported channels 2,",
    "SoundLoader_Wav: Unsupported bits_per_sample 24,",
    "SoundLoader_Wav: Unexpected end of stream.",
    "LoadSound [old]: Failed to load sound",
    "LoadSound [new]: Failed to load sound",
    "LoadNewGRFSound [sound-v1]: Name not properly terminated",
    "LoadNewGRFSound [sound-v2]: Name not properly terminated",
    "LoadNewGRFSound [sound-v1]: does not contain any sound data",
    "Incorrect number of sounds in ",
)
OPUS_REFUSAL = "SoundLoader_Opus: Unsupported channels 2,"


def scenarios(_soak: bool) -> list[Scenario]:
    # The game after the capture only shows that a start still reaches one.
    return [
        {
            "name": NAME,
            "kind": "generate",
            "seed": 1320,
            "map_log2": 6,
            "ticks": 200,
            "land_generator": 0,
            "short_checkpoint": True,
            "prepare_only": True,
            "sound": True,
        }
    ]


def adapter(build: Path, folder: Path, env: dict[str, str]) -> Path:
    return console_adapter(
        build,
        folder,
        env,
        core.ROOT / "tools/simulation/sound-console.cpp",
        "sound",
        native_test_support=True,
    )


def tone(count: int, period: float, volume: float = 0.8) -> list[float]:
    """A wave that is nowhere silent for long, with an overtone that shifts its phase."""
    return [
        volume
        * (0.7 * math.sin(math.tau * i / period) + 0.3 * math.sin(i * 1.7 / period + 1))
        for i in range(count)
    ]


def pcm8(samples: Iterable[float]) -> bytes:
    return bytes(128 + round(127 * sample) for sample in samples)


def pcm16(samples: Iterable[float]) -> bytes:
    return b"".join(struct.pack("<h", round(32767 * sample)) for sample in samples)


def chunk(tag: bytes, data: bytes, size: int | None = None) -> bytes:
    return tag + dword(len(data) if size is None else size) + data


def form(
    rate: int = 11025,
    bits: int = 8,
    channels: int = 1,
    code: int = 1,
    more: bytes = b"",
) -> bytes:
    """A `fmt ` chunk, longer than usual with `more`."""
    fields = struct.pack("<HHIIHH", code, channels, rate, rate, 1, bits)
    return chunk(b"fmt ", fields + more)


def wav(*chunks: bytes) -> bytes:
    return b"RIFF" + dword(0) + b"WAVE" + b"".join(chunks)


def ogg_page(
    packets: Sequence[bytes], sequence: int, position: int, flags: int
) -> bytes:
    lacing = b"".join(
        b"\xff" * (len(packet) // 255) + bytes((len(packet) % 255,))
        for packet in packets
    )
    header = struct.pack("<4sBBqII", b"OggS", 0, flags, position, 1320, sequence)
    page = header + dword(0) + bytes((len(lacing),)) + lacing + b"".join(packets)
    checksum = 0
    for byte in page:
        checksum ^= byte << 24
        for _ in range(8):
            carry = checksum & 0x80000000
            checksum = (checksum << 1) & 0xFFFFFFFF ^ (0x04C11DB7 if carry else 0)
    return page[:22] + dword(checksum) + page[26:]


def opus(channels: int = 1) -> bytes:
    """An Ogg Opus stream of six fullband CELT packets of 20 ms with a made-up payload."""
    head = struct.pack("<8sBBHIhB", b"OpusHead", 1, channels, 0, 48000, 0, 0)
    tags = b"OpusTags" + dword(4) + b"none" + dword(0)
    toc = 31 << 3 | (channels - 1) << 2
    packets = [
        bytes((toc, *((i * 73 + n * 151 + (i * n) % 97) % 256 for i in range(60))))
        for n in range(1, 7)
    ]
    return (
        ogg_page([head], 0, 0, 2)
        + ogg_page([tags], 1, 0, 0)
        + ogg_page(packets[:3], 2, 3 * 960, 0)
        + ogg_page(packets[3:], 3, 6 * 960, 4)
    )


@dataclass(frozen=True)
class Sound:
    """A sound of a bank: its data, its name and the size the table gives where it is not the
    data's."""

    data: bytes
    name: bytes = b"a sound"
    size: int | None = None


EIGHT = pcm8(tone(900, 37))
SIXTEEN = pcm16(tone(700, 23))
OPUS = opus()
# The original also accepts a file without a `data` chunk, a `fmt ` chunk of less than 16 bytes
# and a `data` chunk before the `fmt ` one. It reads the first two for ever, and its assertion
# fails for the third.
CASES = (
    Sound(wav(form(), chunk(b"data", EIGHT))),
    Sound(wav(form(bits=16), chunk(b"data", SIXTEEN))),
    Sound(wav(form(rate=8123), chunk(b"data", EIGHT))),
    Sound(wav(form(rate=22050, bits=16), chunk(b"data", SIXTEEN))),
    # Raw samples, which only the old format takes.
    Sound(EIGHT, b"Corrupt sound"),
    Sound(
        wav(
            chunk(b"LIST", b"abcd"),
            form(rate=11024),
            chunk(b"fact", b"123456"),
            chunk(b"data", EIGHT),
        )
    ),
    Sound(wav(form(more=b"\x02\x00\x07\x07"), chunk(b"data", EIGHT))),
    # Wider fields than the entry's: 257 channels, 264 bits and a rate of 65536 more.
    Sound(wav(form(channels=257), chunk(b"data", EIGHT))),
    Sound(wav(form(bits=264), chunk(b"data", EIGHT))),
    Sound(wav(form(rate=65536 + 9000), chunk(b"data", EIGHT))),
    Sound(wav(form(code=3), chunk(b"data", EIGHT))),
    Sound(wav(form(channels=2), chunk(b"data", EIGHT))),
    Sound(wav(form(bits=24), chunk(b"data", EIGHT))),
    Sound(wav(form(bits=16), chunk(b"data", SIXTEEN[:-1]))),
    Sound(wav(form(), chunk(b"data", b""))),
    Sound(b"RIFF" + dword(0) + b"WAVY" + EIGHT),
    Sound(EIGHT, b"no size", 0),
    Sound(wav(form(channels=2)), b"bad \xff\x80 name\x01 \xc3"),
    Sound(wav(form(), chunk(b"data", EIGHT)), b"long" * 63),
    Sound(OPUS),
    Sound(OPUS[:-90]),
    Sound(opus(2)),
    Sound(OPUS[:56]),
    # A sound of more samples than the mixer's rate allows it to scale at once.
    Sound(wav(form(rate=44100), chunk(b"data", pcm8(tone(100_000, 311))))),
)


def bank(new_format: bool, count: int = SOUND_COUNT) -> bytes:
    """A sample file: the table of positions and sizes, then each name and its data. After the
    cases come short waves, each of its own period."""
    sounds = [
        *CASES,
        *(
            Sound(wav(form(bits=16), chunk(b"data", pcm16(tone(300 + n, 9 + n, 1)))))
            for n in range(count - len(CASES))
        ),
    ]
    table, body = b"", b""
    for sound in sounds:
        position = 8 * count + len(body)
        if new_format and not table:
            position |= NEW_FORMAT
        table += dword(position)
        table += dword(len(sound.data) if sound.size is None else sound.size)
        body += bytes((len(sound.name),)) + sound.name + sound.data
    return table + body


@dataclass(frozen=True)
class Entry:
    """A sound after an Action 11: `<name length> <name> 00 <data>`."""

    data: bytes
    name: bytes = b"grf sound"
    end: bytes = b"\x00"

    def contents(self) -> bytes:
        return bytes((len(self.name),)) + self.name + self.end + self.data


def container(actions: Sequence[bytes | Entry], version: int) -> bytes:
    """A NewGRF whose sounds are inline in container version 1, and in version 2 records of the
    sprite section that the data section refers to."""

    def length(value: int) -> bytes:
        return dword(value) if version == 2 else word(value)

    body, section, ident = length(4) + b"\xff" + dword(len(actions)), b"", 0
    for action in actions:
        if isinstance(action, bytes):
            body += length(len(action)) + b"\xff" + action
        elif version == 1:
            contents = b"\xff" + action.contents()
            body += word(len(contents)) + b"\xff" + contents
        else:
            ident += 1
            contents = b"\xff\xff" + action.contents()
            body += dword(4) + b"\xfd" + dword(ident)
            section += dword(ident) + dword(len(contents)) + contents
    body += length(0)
    if version == 1:
        return body
    signature = b"\x00\x00GRF\x82\r\n\x1a\n"
    return signature + dword(len(body) + 1) + b"\x00" + body + section + dword(0)


def newgrf(version: int) -> bytes:
    """Sounds of a wave, an Opus stream, no sound data and a name without its end. The second
    file imports one of the first's, and each overrides an original sound past the cases."""
    volume, priority, override = 0x08, 0x09, 0x0A
    imported = [] if version == 1 else [b"\xfe\x00" + b"SND1" + word(0)]
    sounds: list[bytes | Entry] = [
        Entry(wav(form(rate=16000, bits=16), chunk(b"data", SIXTEEN))),
        Entry(OPUS),
        Entry(EIGHT),
        Entry(wav(form(), chunk(b"data", EIGHT)), end=b"!"),
        Entry(wav(form(rate=7000), chunk(b"data", EIGHT)), b""),
        *imported,
    ]
    return container(
        [
            info(b"SND%d" % version),
            bytes((0x11,)) + word(len(sounds)),
            *sounds,
            change(0x0C, SOUND_COUNT, 1, [(volume, bytes((70 * version,)))]),
            change(0x0C, SOUND_COUNT + 4, 1, [(priority, b"\x05")]),
            change(0x0C, SOUND_COUNT + 4, 1, [(override, bytes((50 + version,)))]),
        ],
        version,
    )


def sound_set(name: str, shortname: str, samples: bytes, file: str) -> bytes:
    return base_set(SOUNDS, name, shortname, file=file, checksum=md5(samples))


def write_songs(folder: Path) -> None:
    """A music set of the songs that load, those of the DOS format last, and one of the
    others."""
    (folder / "dos.cat").write_bytes(cat(*((b"DOS song", s.data) for s in DOS_SONGS)))
    for name, songs, last in (
        ("songs", midi.LOADED, ("dos.cat",) * len(DOS_SONGS)),
        ("refusals", midi.REFUSED, ()),
    ):
        files = [f"{name}-{index}.mid" for index in range(len(songs))]
        for file, song in zip(files, songs, strict=True):
            (folder / file).write_bytes(song.data)
        entries = dict(zip(MUSIC_ENTRIES, (*files, *last), strict=False))
        assert len(entries) == len(files) + len(last), "a set has too many songs"
        names = "".join(f"{file} = A song\n" for file in files)
        dos = MUSIC_ENTRIES[len(files) : len(entries)]
        indices = "".join(f"{entry} = {index}\n" for index, entry in enumerate(dos))
        more = f"[names]\n{names}[catindex]\n{indices}"
        text = music(f"MIDI {name}", name.upper()[:4], entries, more)
        (folder / f"{name}.obm").write_bytes(text)


def write_files(folder: Path) -> None:
    """The sets and NewGRFs, in the folders of a personal directory."""
    banks = {
        "old": ("Old bank", "SOLD", bank(new_format=False)),
        "new": ("New bank", "SNEW", bank(new_format=True)),
        "wrong": ("Wrong count", "SWRO", bank(new_format=True, count=SOUND_COUNT - 1)),
    }
    (folder / "baseset").mkdir(parents=True)
    for file, (name, shortname, samples) in banks.items():
        (folder / f"baseset/{file}.cat").write_bytes(samples)
        text = sound_set(name, shortname, samples, f"{file}.cat")
        (folder / f"baseset/{file}.obs").write_bytes(text)
    write_songs(folder / "baseset")
    (folder / "newgrf").mkdir()
    for version, name in enumerate(GRFS, 1):
        (folder / "newgrf" / name).write_bytes(newgrf(version))


def install(scenario: Scenario, run_dir: Path) -> None:
    if source := scenario.get("sound_files"):
        for personal in PERSONAL:
            for file in Path(source).glob("*/*"):
                target = run_dir / personal / file.relative_to(source)
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes(file.read_bytes())


def game_args(scenario: Scenario) -> list[str]:
    return ["-d", "misc=6,grf=2"] if "sound_files" in scenario else []


def has_opus(executable: Path) -> bool:
    """Whether the game names the shared opusfile library, which a build links where it finds it.
    A run has a copy of the game, without its build folder."""
    return b"libopusfile.so" in executable.read_bytes()


def opus_games(executables: Mapping[str, Path]) -> bool:
    """Whether the Opus sounds load, which both games must agree on and CI must have."""
    found = {role: has_opus(executable) for role, executable in executables.items()}
    if len(set(found.values())) != 1:
        raise RuntimeError(f"sound: only one game has the opusfile library: {found}")
    if os.environ.get("GITHUB_ACTIONS") and not all(found.values()):
        raise RuntimeError("sound: CI's games need the opusfile library")
    return all(found.values())


def observations(run: Run) -> list[str]:
    """The console's lines and the loaders' messages, in their order."""
    lines = []
    for line in run["log"]:
        if line.startswith("SOUND "):
            lines.append(line.removeprefix("SOUND "))
        elif found := LOGGED.search(line):
            lines.append(found[1])
    return lines


def blind_spots(lines: list[str], opus_loads: bool) -> list[str]:
    """What the original's observations lack."""
    count = Counter(
        prefix for prefix in REQUIRED for line in lines if line.startswith(prefix)
    )
    missing = [prefix for prefix, least in REQUIRED.items() if count[prefix] < least]
    refusals = [*REFUSALS, *([OPUS_REFUSAL] if opus_loads else [])]
    text = "\n".join(lines)
    missing += [refusal for refusal in refusals if refusal not in text]
    rails = ("rail", "depot", "station", "tunnel")
    roads = ("road", "road-depot", "road-stop", "road-tunnel")
    water_and_air = ("canal", "buoy", "airport")
    for name in (*rails, *roads, *water_and_air):
        for sound in ("on", "off"):
            built = [x.split() for x in lines if x.startswith(f"build {name} {sound} ")]
            heard = [fields[3] for fields in built if fields[-2:] != ["0", "0"]]
            ends = [fields[3] for fields in built]
            done = ends.count("built") if sound == "on" else 0
            if heard != ["built"] * done or set(ends) != {"built", "failed"}:
                missing.append(f"the sound of a {name}, {sound}: {built}")
    loaded = any(re.match(r"play .* 48000 16 1 ", line) for line in lines)
    if loaded != opus_loads:
        missing.append(f"a loaded Opus sound: {loaded}, not {opus_loads}")
    return missing


def dumps(run: Path) -> tuple[list[str], dict[str, bytes]]:
    """What the console printed while the songs were loaded, and the files `dumpsmf` wrote."""
    text = (run / CONSOLE_LOG).read_text(encoding="utf-8").replace(str(run), "<RUN>")
    return text.splitlines(), {
        path.name: path.read_bytes() for path in (run / "screenshot").iterdir()
    }


def midi_blind_spots(
    lines: list[str], console: list[str], written: Mapping[str, bytes]
) -> list[str]:
    """Where the original did not load, refuse or write a song as its case says."""
    results = [found[1] for line in lines if (found := LOADS.match(line))]
    expected = [str(song.loads).lower() for song in SONGS]
    if results != expected:
        return [f"songs loaded: {core.first_difference(expected, results)}"]
    missing = []
    said = [UNKNOWN]
    for index, song in enumerate(SONGS):
        if song.loads:
            said.append(f"Dumping MIDI to '<RUN>/screenshot/{index}.mid'.")
            said += [DUMPED] if song.writes else NOT_DUMPED
            if written[f"{index}.mid"].endswith(midi.END) != song.writes:
                missing.append(f"{song.name}: written whole or not")
    said += [*NO_NAME, *NO_SONG, *NO_NAME, USAGE]
    # The log's first and last lines are about itself.
    if console[1:-1] != said:
        missing.append(f"console: {core.first_difference(said, console[1:-1])}")
    return missing


def prepare(scenario: Scenario, job: core.Job, result: core.Result) -> Scenario:
    folder = job.out / scenario["name"] / "input"
    write_files(folder / "files")
    executables = job.prepared_console("sound", adapter, folder)
    opus_loads = opus_games(executables)
    captures = job.capture_pair(
        lambda role: {
            **scenario,
            "sound_files": str(folder / "files"),
            "console": [
                f'script "{folder / role / "capture" / CONSOLE_LOG}"',
                "sound_scenario",
            ],
            "settings": {
                "misc": {"soundsset": "Old bank", "musicset": "MIDI songs"},
                "newgrf": dict.fromkeys(GRFS, ""),
            },
        },
        executables,
        folder,
    )
    if any(run["exit"] for run in captures.values()):
        exits = {role: run["exit"] for role, run in captures.items()}
        raise RuntimeError(f"sound: exits {exits}")
    original, port = (observations(captures[role]) for role in core.ROLES)
    if missing := blind_spots(original, opus_loads):
        raise RuntimeError(f"sound: the original did not show {missing}")
    console, files = zip(
        *(dumps(folder / role / "capture") for role in core.ROLES), strict=True
    )
    if missing := midi_blind_spots(original, console[0], files[0]):
        raise RuntimeError(f"sound: the original's songs differ from {missing}")
    if original != port:
        difference = core.first_difference(original, port)
        raise RuntimeError(f"sound: the games differ: {difference}")
    if console[0] != console[1]:
        difference = core.first_difference(*console)
        raise RuntimeError(f"sound: the consoles differ: {difference}")
    if files[0] != files[1]:
        names = files[0].keys() | files[1].keys()
        wrong = sorted(n for n in names if files[0].get(n) != files[1].get(n))
        raise RuntimeError(f"sound: the files of dumpsmf differ: {wrong}")
    core.findings(result)["sound_lines"] = len(original)
    return scenario
