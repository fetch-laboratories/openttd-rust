"""Which driver the game takes, and what it says of the others (#1521).

Every other scenario names its drivers, or takes the only ones that can start. Each case here is
one short start of both games in a tree of its own. The debug lines of the drivers name every
one that is probed, fails or is skipped, in order. Both games must print the same lines on
`stderr`, exit alike and leave the same files and the same configuration.

The `video-opengl` cases (#1522) draw through Mesa's software renderer, whose name the games
refuse and whose version and extensions Mesa changes on request.

A start under the null video driver counts a few ticks. A start under SDL's ends by a script.
In the case `mixes` the script also asks for the rates of the game, which name the mixer only
where the sound driver's thread has called it.

The `music` cases (#1643) play made-up sets through `extmidi`. Its player is a script that
writes down its arguments and ends, so that the game goes on to its next song. In place of
ending after the last song of the case, it asks the game to end and waits to be stopped. No
case depends on how long anything takes.
"""

import os
import re
import signal
import subprocess
import time
from collections.abc import Mapping
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass, field, replace
from datetime import date, timedelta
from pathlib import Path

from . import core, files, gui, ini_files, midi, preload
from .base_sets import cat, music
from .registry import sanitized

NAME = "driver-selection"
CONFIG_FILE = "work/openttd.cfg"
CONFIG = b"""[misc]
language = english.lng
prefer_sprite_font = true
%s
[gui]
autosave_on_exit = %s
[network]
client_name = Somebody
[music]
shuffle = false
%s
"""
LOG = "console.log"
MIXED = "Sound mixing times:"
HWACCEL_FILE = "work/hwaccel.dat"
NULL_VIDEO = "-vnull:ticks=5"
# A game that a script ends.
GAME = ("-b", "8bpp-simple", "-r", "640x480", "-g", "-G", "1521")
EXIT_SCRIPT = b"exit\n"
AT_MONTHS_END = {
    "work/scripts/game_start.scr": b"schedule on-next-calendar-month scripts/leave.scr"
}
DUMMY_SOUND = {"SDL_AUDIODRIVER": "dummy"}
DUMMY_VIDEO = {"SDL_VIDEODRIVER": "dummy"}


class Scenario(core.Scenario):
    drivers: bool


class Result(core.Result, total=False):
    """The number of lines each case's original printed."""

    drivers: dict[str, int]


@dataclass(frozen=True)
class Music:
    """What a case plays, and what the original must do with it."""

    # The lines of the section `music` beside the common ones.
    settings: bytes
    # The files that the player is asked to play, in order, each after the same arguments.
    played: tuple[str, ...] = ()
    arguments: tuple[str, ...] = ()
    # The converted songs in the end, of `DOS_SONGS`.
    converted: tuple[str, ...] = ()


@dataclass(frozen=True)
class Case:
    """One start. `prints` is what the original must print, so that no case goes blind."""

    name: str
    options: tuple[str, ...]
    prints: tuple[str, ...]
    exit: int = 0
    env: Mapping[str, str] = field(default_factory=dict)
    # Further lines of the section `misc`.
    misc: bytes = b""
    contents: Mapping[str, bytes] = field(default_factory=dict)
    # What the configuration must hold in the end.
    writes: bytes = b""
    # What the console's log must hold in both games.
    logs: str = ""
    # Ticks before the next month in the generated save, or 0 to not write one.
    from_save_ticks: int = 0
    # Lower bound on each game's wall time in seconds, or 0 for none.
    min_seconds: float = 0.0
    music: Music | None = None
    # Optional `gui-script.txt` run through `openttd_gui_input` when the case sends UI input.
    gui_script: str = ""
    # Substrings that must appear in strictly increasing line order on the original's `stderr`.
    print_order: tuple[str, ...] = ()



def sound(
    name: str,
    driver: str | None,
    prints: tuple[str, ...],
    *,
    code: int = 0,
    env: Mapping[str, str] = DUMMY_SOUND,
) -> Case:
    named = () if driver is None else (f"-s{driver}",)
    return Case(name, (NULL_VIDEO, "-mnull", *named), prints, code, env)


def video(name: str, prints: tuple[str, ...], contents: Mapping[str, bytes]) -> Case:
    """A start that probes the video drivers with hardware acceleration on."""
    return Case(
        name,
        ("-snull", "-mnull", *GAME),
        prints,
        env=DUMMY_VIDEO,
        misc=b"video_hw_accel = true",
        contents={"work/scripts/game_start.scr": EXIT_SCRIPT, **contents},
        writes=b"video_hw_accel = false",
    )


def opengl(name: str, *prints: str, env: Mapping[str, str]) -> Case:
    """A start that probes `sdl-opengl` where Mesa's software renderer can draw."""
    return replace(video(name, prints, {}), env={**gui.OPENGL, **env})


def refused(name: str, error: str, env: Mapping[str, str]) -> Case:
    """A start in which `sdl-opengl` finds fault with OpenGL, so that `sdl` draws."""
    return opengl(
        name,
        f"Probing video driver 'sdl-opengl' failed with error: {error}",
        "Successfully probed video driver 'sdl'",
        env=env,
    )


def invalid(name: str, value: str) -> str:
    return f"Invalid value for driver parameter {name}: {value}"


# The game counts its days from the year 0, Python from the year 1.
DAYS_OF_YEAR_0 = 366
# In place of an exit code.
TIMED_OUT = -1000
PLAYED = "work/played.log"
SAVE = "work/month-end.sav"
TUNES, OTHERS = "work/baseset/tunes", "work/gm/others"
# Where the game puts the songs that it converts.
CONVERTED = "work/content_download/baseset"


# A player goes on until it is stopped, also when the game has ended without stopping it.
GO_ON = "exec sleep 10000"
PLAYER_PID = "work/player.pid"


def player(songs: int, first: str = ":") -> bytes:
    """A player that asks the game to end at the case's last song, and then goes on. It runs
    the command `first` before anything else. The game must not show what it prints."""
    return f"""#!/bin/sh
echo $$ > player.pid
{first}
echo "the player's own error" >&2
{{ printf '[%s]' "$@"; echo; }} >> played.log
[ "$(wc -l < played.log)" -lt {songs} ] && exit
kill -TERM $PPID
{GO_ON}
""".encode()


# This one goes on at every song but the theme, and writes only that down. A game that does not
# stop it never plays the theme. SIGTERM does not stop it.
STOPPED_PLAYER = player(
    2, f"""trap '' TERM; case "$1" in */theme.mid) ;; *) {GO_ON};; esac"""
)
# Ignores INT and TERM before signalling `player.ready`, so clicking Stop on the jukebox must
# trigger `extmidi`'s hard-stop path immediately rather than waiting for game shutdown.
STOP_BUTTON_PLAYER = f"""#!/bin/sh
unset LD_PRELOAD
echo $$ > player.pid
trap '' INT TERM
{{ printf '[%s]' "$@"; echo; }} >> played.log
touch player.ready
{GO_ON}
""".encode()


def gui_steps(*steps: gui.Step, wait_for: str = "") -> str:
    """Render a short `gui-script.txt` from `gui.py` steps, optionally waiting for a file."""
    lines = [f"wait {wait_for}"] if wait_for else []
    for index, step in enumerate(steps):
        if step.approach:
            lines += [f"step {2 * index}", *step.approach]
        lines += [f"step {2 * index + 1}", *step.act, f"round {step.wait}"]
    lines.append("quit")
    return "".join(f"{line}\n" for line in lines)

MIDI_FILE = midi.smf(midi.ONE_NOTE)
SONG_SETS = {
    f"{TUNES}/tunes.obm": music(
        "Tunes",
        "TUNE",
        {
            "theme": "theme.mid",
            "old_0": "first.mid",
            "old_1": "my.tunes.cat",
            "old_2": "gone.mid",
            "old_4": "my.tunes.cat",
            "new_9": "my.tunes.cat",
            "ezy_0": "last.mid",
        },
        "[catindex]\nold_1 = 1\nold_4 = 2\nnew_9 = 0\n[names]\ntheme.mid = Theme\n"
        "first.mid = First\ngone.mid = Gone\nlast.mid = Last\n",
    ),
    f"{TUNES}/my.tunes.cat": cat(
        (b"Applauded", midi.APPLAUDED),
        (b"Ended", midi.DOS_SONG),
        (b"Converted before", midi.DOS_SONG),
    ),
    **{f"{TUNES}/{name}.mid": MIDI_FILE for name in ("theme", "first", "gone", "last")},
    # The songs of this one are found only in the old folder for music.
    f"{OTHERS}/others.obm": music(
        "Others",
        "OTHR",
        {
            "theme": "other.mid",
            "old_0": "other.mid",
            "new_0": "gm.cat",
            "new_1": "other.mid",
        },
        "[catindex]\nnew_0 = 0\n[names]\nother.mid = Other\n",
    ),
    f"{OTHERS}/gm.cat": cat((b"Applauded", midi.APPLAUDED)),
    f"{OTHERS}/other.mid": MIDI_FILE,
}
KEPT = b"converted before, and not a MIDI file"
KEPT_FILE = f"{CONVERTED}/mytunescat/2.mid"
DOS_SONGS = {
    "mytunescat/0.mid": (midi.APPLAUDED_HOLDS, midi.APPLAUDED_LACKS),
    "mytunescat/1.mid": (midi.DOS_SONG_HOLDS, midi.DOS_SONG_LACKS),
    "mytunescat/2.mid": ((KEPT,), ()),
    "gmcat/0.mid": (midi.APPLAUDED_HOLDS, midi.APPLAUDED_LACKS),
}
FIRST, LAST, THEME = (f"{TUNES}/{name}.mid" for name in ("first", "last", "theme"))
OTHER = f"{OTHERS}/other.mid"
APPLAUDED, ENDED = (f"{CONVERTED}/mytunescat/{index}.mid" for index in (0, 1))
OTHER_APPLAUDED = f"{CONVERTED}/gmcat/0.mid"


# Both the main thread and one for the game would print, in either order.
ONE_THREAD = "-vsdl:no_threads"
EXTMIDI = "Successfully loaded music driver 'extmidi'"


def playing(
    name: str,
    script: bytes,
    music: Music,
    driver: tuple[str, ...] = ("-mextmidi",),
    file: str = "timidity",
) -> Case:
    """A start that plays songs of `Tunes`, or of the set that `driver` names beside it. A
    player without a name is `timidity`, here one of the working folder."""
    return Case(
        name,
        (ONE_THREAD, "-snull", *driver, *GAME),
        (EXTMIDI,),
        env={**DUMMY_VIDEO, "PATH": ".:/usr/bin:/bin"},
        misc=b"musicset = Tunes",
        contents={**SONG_SETS, f"work/{file}": script},
        music=music,
    )


def with_files(case: Case, contents: Mapping[str, bytes]) -> Case:
    return replace(case, contents={**case.contents, **contents})


MUSIC_CASES = (
    # All songs but the theme, past one whose file is gone since the start, and round again.
    with_files(
        playing(
            "music-all",
            player(7, "rm -f baseset/tunes/gone.mid"),
            Music(
                b"playlist = 0",
                (FIRST, ENDED, KEPT_FILE, APPLAUDED, LAST, FIRST, ENDED),
                # Two spaces make an empty argument.
                arguments=("-x", "", "two"),
                converted=("mytunescat/0.mid", "mytunescat/1.mid", "mytunescat/2.mid"),
            ),
            ("-mextmidi:cmd=./player -x  two",),
            "player",
        ),
        {KEPT_FILE: KEPT},
    ),
    # The new style of the set of the command line, and the default player for an empty name.
    playing(
        "music-style",
        player(3),
        Music(
            b"playlist = 2",
            (OTHER_APPLAUDED, OTHER, OTHER_APPLAUDED),
            converted=("gmcat/0.mid",),
        ),
        ("-MOthers", "-mextmidi:cmd="),
    ),
    # The user's own list, with entries that name no song. SIGINT does not stop this player.
    playing(
        "music-custom",
        player(5, "trap '' INT"),
        Music(
            b"playlist = 4\ncustom_1 = 31,22,0,1,10,32,2,2" + b",0" * 25,
            (LAST, THEME, FIRST, FIRST, LAST),
        ),
    ),
    # A game that is left for the menu, which stops its song and plays the theme alone. That song
    # was converted, which made the command `dumpsmf`, but left it nothing to write.
    replace(
        with_files(
            playing(
                "music-menu",
                STOPPED_PLAYER,
                Music(
                    b"playlist = 4\ncustom_1 = 3" + b",0" * 32,
                    (THEME, THEME),
                    converted=("mytunescat/1.mid",),
                ),
            ),
            {
                **AT_MONTHS_END,
                "work/scripts/leave.scr": f"script {LOG}\ndumpsmf a.mid\npart\n".encode(),
            },
        ),
        options=(ONE_THREAD, "-snull", "-mextmidi", *GAME[:4], "-g", "month-end.sav"),
        from_save_ticks=4,
        # Only a game that was loaded comes to the end of its month.
        logs="There is no MIDI file loaded currently",
    ),
    # There is no such player until the first conversion makes the folder in its path.
    playing(
        "music-no-player",
        player(1),
        Music(b"playlist = 0", (ENDED,), converted=("mytunescat/1.mid",)),
        ("-mextmidi:cmd=content_download/baseset/mytunescat/../../../player",),
        "player",
    ),
    replace(
        playing(
            "music-stays",
            player(1, "trap '' INT TERM"),
            Music(b"playlist = 0", (FIRST,)),
        ),
        prints=(
            EXTMIDI,
            "extmidi: gracefully stopping failed, trying the hard way",
        ),
    ),
    # Clicking Stop in the jukebox stops an active extmidi player before later jukebox actions and
    # before game exit (the hard-stop line appears before the post-Stop volume slider line).
    replace(
        playing(
            "music-stop",
            STOP_BUTTON_PLAYER,
            Music(b"playlist = 0\nplaying = true", (FIRST,)),
        ),
        options=(
            ONE_THREAD,
            "-snull",
            "-mextmidi",
            "-b",
            "32bpp-optimized",
            *GAME[2:],
        ),
        prints=(
            EXTMIDI,
            "extmidi: gracefully stopping failed, trying the hard way",
            "extmidi: set volume not implemented",
        ),
        print_order=(
            "extmidi: set volume not implemented",
            "extmidi: gracefully stopping failed, trying the hard way",
            "extmidi: set volume not implemented",
        ),
        writes=b"playing = false",
        gui_script=gui_steps(
            gui.key("open jukebox", "shift+f12"),
            gui.click("jukebox: stop", 55, 49),
            gui.drag("jukebox: music volume", (127, 52), (150, 52)),
            wait_for="player.ready",
        ),
    ),
    # A song that is played is first converted, which music that is off never does.
    Case(
        "music-off",
        (NULL_VIDEO, "-snull", "-mextmidi", "-MOthers", *GAME[4:]),
        (EXTMIDI,),
        contents=SONG_SETS,
        music=Music(b"playing = false\nplaylist = 2"),
    ),
    # The null driver converts and plays nothing.
    Case(
        "music-null",
        (NULL_VIDEO, "-snull", "-mnull", *GAME[4:]),
        ("Successfully loaded music driver 'null'",),
        misc=b"musicset = Tunes",
        contents=SONG_SETS,
        music=Music(b"playlist = 0"),
    ),
)

LOADED = "Successfully loaded sound driver 'sdl'"
CASES = (
    *MUSIC_CASES,
    sound("sound-named", "sdl", (LOADED,)),
    sound("sound-parameters", "SDL:hz=22050,samples=512", (LOADED,)),
    sound("sound-bad-number", "sdl:hz=x", (invalid("hz", "x"),), code=1),
    sound("sound-no-number", "sdl:hz", (invalid("hz", ""),), code=1),
    sound("sound-other-parameter", "sdl:hzz=x", (LOADED,)),
    sound("sound-unknown", "nosuch:hz=1", ("No such sound driver: nosuch",), code=1),
    sound("sound-probed", None, ("Successfully probed sound driver 'sdl'",)),
    sound(
        "sound-probe-fails",
        None,
        (
            "Probing sound driver 'sdl' failed with error: ",
            "Successfully probed sound driver 'null'",
        ),
        env={"SDL_AUDIODRIVER": "none-such"},
    ),
    replace(
        sound("sound-configured", None, (LOADED,)),
        misc=b'sounddriver = "sdl:samples=2048"',
    ),
    sound(
        "sound-named-fails",
        "sdl",
        ("Unable to load driver 'sdl'. The error was: Audio target 'none-such'",),
        code=1,
        env={"SDL_AUDIODRIVER": "none-such"},
    ),
    Case(
        "mixes",
        ("-vsdl", "-ssdl", "-mnull", *GAME),
        (LOADED,),
        env={**DUMMY_VIDEO, **DUMMY_SOUND},
        contents={"work/scripts/game_start.scr": f"script {LOG}\nfps\nexit\n".encode()},
        logs=MIXED,
    ),
    Case(
        "music-unknown",
        (NULL_VIDEO, "-snull", "-mnosuch"),
        ("No such music driver: nosuch",),
        1,
    ),
    Case("music-probed", (NULL_VIDEO, "-snull"), ("Successfully probed music driver",)),
    video(
        "video-probed",
        (
            "Probing video driver 'sdl-opengl' failed with error: ",
            "Successfully probed video driver 'sdl'",
        ),
        {},
    ),
    video(
        "video-after-crash",
        (
            "Probing video driver 'sdl-opengl' skipped due to earlier crash",
            "Successfully probed video driver 'sdl'",
        ),
        {HWACCEL_FILE: b""},
    ),
    refused(
        "video-opengl-refused",
        "Software renderer detected, not using OpenGL",
        {"force_gl_renderer": ""},
    ),
    # It has one of the two extensions for vertex array objects, and the game wants both.
    refused(
        "video-opengl-lacks-extension",
        "Vertex array objects not supported",
        {"MESA_GL_VERSION_OVERRIDE": "2.1"},
    ),
    # It goes on until it has drawn, which removes the file that marks a probe. At this level it
    # also asks for the messages of OpenGL.
    replace(
        opengl(
            "video-opengl-probed",
            "Successfully probed video driver 'sdl-opengl'",
            env={},
        ),
        options=(
            "-d",
            "driver=6",
            "-snull",
            "-mnull",
            *GAME[:4],
            "-g",
            "month-end.sav",
        ),
        contents={**AT_MONTHS_END, "work/scripts/leave.scr": EXIT_SCRIPT},
        from_save_ticks=4,
        writes=b"video_hw_accel = true",
    ),
    # SDL driver parameters, startup errors, auto-resolution quirk, and threaded loop pace (#1522).
    Case(
        "video-display",
        ("-vsdl:display=0", "-snull", "-mnull", *GAME),
        ("Successfully loaded video driver 'sdl'",),
        env=DUMMY_VIDEO,
        contents={"work/scripts/game_start.scr": EXIT_SCRIPT},
    ),
    Case(
        "video-bad-display",
        ("-vsdl:display=x", "-snull", "-mnull", *GAME),
        (invalid("display", "x"),),
        exit=1,
        env=DUMMY_VIDEO,
    ),
    # With `SDL_MOUSE_AUTO_CAPTURE=1` in the environment, `SDL_SetHint(..., "0")` returns false
    # and the driver refuses to start; omitting `:no_mouse_capture` succeeds. The passing hint call
    # itself is also observed in `gui-window`'s `gui-calls.txt`.
    Case(
        "video-no-mouse-capture",
        ("-vsdl:no_mouse_capture", "-snull", "-mnull", *GAME),
        ("Unable to load driver 'sdl'. The error was: ",),
        exit=1,
        env={**DUMMY_VIDEO, "SDL_MOUSE_AUTO_CAPTURE": "1"},
    ),
    Case(
        "video-null-blitter",
        ("-vsdl", "-snull", "-mnull", "-b", "null", *GAME[2:]),
        ("Only real blitters supported",),
        exit=1,
        env=DUMMY_VIDEO,
    ),
    Case(
        "video-named-fails",
        ("-vsdl", "-snull", "-mnull", *GAME),
        ("Unable to load driver 'sdl'. The error was: ",),
        exit=1,
        env={"SDL_VIDEODRIVER": "none-such"},
    ),
    Case(
        "video-auto-resolution",
        ("-vsdl", "-snull", "-mnull", "-b", "8bpp-simple", *GAME[4:]),
        ("SDL2: using mode 640x480", "Successfully loaded video driver 'sdl'"),
        env=DUMMY_VIDEO,
        misc=b"resolution = 0,0",
        contents={"work/scripts/game_start.scr": EXIT_SCRIPT},
        writes=b"resolution = 640,480",
    ),
    # 74 ticks of 27 ms are 2.0 s, and the loop may catch up five; 1.8 s catches an unpaced loop.
    Case(
        "loop-pace",
        ("-vsdl", "-snull", "-mnull", *GAME[:4], "-g", "month-end.sav"),
        ("Successfully loaded video driver 'sdl'", "using thread for game-loop"),
        env=DUMMY_VIDEO,
        contents={**AT_MONTHS_END, "work/scripts/leave.scr": EXIT_SCRIPT},
        from_save_ticks=74,
        min_seconds=1.8,
    ),
)


def scenarios(_soak: bool) -> list[Scenario]:
    # The game after the cases only shows that a start still reaches one.
    return [
        {
            "name": NAME,
            "kind": "generate",
            "seed": 1521,
            "map_log2": 6,
            "ticks": 200,
            "land_generator": 0,
            "short_checkpoint": True,
            "prepare_only": True,
            "drivers": True,
        }
    ]


@dataclass(frozen=True)
class Observation:
    """What one game did in a case."""

    exit: int
    lines: list[str]
    tree: list[str]
    configuration: list[bytes]
    # What the player was asked to play, and the songs that the game converted.
    played: list[str]
    converted: dict[str, bytes]
    # Whether a player goes on after the game.
    player_left: bool
    seconds: float


def month_end(target: Path, ticks_before: int = 4) -> bytes:
    """A save `ticks_before` ticks before a new month (74 ticks per day)."""
    source = core.ROOT / "migration/saves/water-ferry.sav"
    today = date.fromordinal(core.save_moment(source)[0] - DAYS_OF_YEAR_0 + 1)
    first = (today.replace(day=1) + timedelta(days=31)).replace(day=1)
    last = {
        "date": first.toordinal() + DAYS_OF_YEAR_0 - 2,
        "date_fract": 74 - ticks_before,
    }
    fields = {**last, **{f"economy_{name}": value for name, value in last.items()}}
    core.patch(source, target, {"DATE": {0: fields}})
    return target.read_bytes()


def end_player(run: Path) -> bool:
    """End the case's last player, and tell whether the game had left it."""
    try:
        pid = int((run / PLAYER_PID).read_text())
        # A process that has ended has no folder, and one with a reused number another.
        if not Path(f"/proc/{pid}/cwd").samefile(run / "work"):
            return False
        os.kill(pid, signal.SIGKILL)
    except OSError:
        return False
    return True


def start(
    role: str, case: Case, run: Path, job: core.Job, gui_preload: str
) -> Observation:
    build, binary = job.builds[role], job.binaries[role]
    game = files.personal_name(run, binary, job.timeout, job.env)
    songs = case.music or Music(b"")
    # A game that its player ends must not ask.
    unasked = b"true" if songs.played else b"false"
    contents = {
        CONFIG_FILE: CONFIG % (case.misc, unasked, songs.settings),
        **case.contents,
    }
    if case.from_save_ticks:
        contents[SAVE] = month_end(run.with_suffix(".sav"), case.from_save_ticks)
    files.lay_out(files.Case(case.name, (), contents), run, binary, game)
    for name, data in contents.items():
        if data.startswith(b"#!"):
            (run / name).chmod(0o755)
    if case.gui_script:
        (run / "home").mkdir(parents=True, exist_ok=True)
        (run / "home" / gui.SCRIPT).write_text(case.gui_script)
    # Beside the game's binary it looks for what a build brings along.
    for name in ("baseset", "lang"):
        (run / "bin" / name).symlink_to(build / name)
    command = [str(run / "bin/openttd"), "-d", "driver=1", *case.options]
    env = {
        **job.env,
        "HOME": str(run / "home"),
        "XDG_DATA_HOME": str(run / "data"),
        "XDG_CONFIG_HOME": str(run / "config"),
        **({"LD_PRELOAD": gui_preload} if case.gui_script else {}),
        **case.env,
    }
    started = time.monotonic()
    try:
        completed = core.run_own_game(
            command, run, cwd=run / "work", env=env, timeout=job.timeout
        )
        code, stderr = completed.returncode, completed.stderr
    except subprocess.TimeoutExpired as error:
        # What the game did until then says more than that it did not end.
        code, stderr = TIMED_OUT, error.stderr or b""
    elapsed = time.monotonic() - started
    player_left = end_player(run)
    text = stderr.decode(errors="surrogateescape")
    # The time in front of a debug line, and the game's own folder.
    text = re.sub(r"(?m)^\[[-0-9: ]+\] ", "", text).replace(str(run), "<RUN>")
    configuration = (run / CONFIG_FILE).read_bytes()
    return Observation(
        code,
        text.splitlines(),
        sorted(
            str(path.relative_to(run))
            for path in (run / "work").rglob("*")
            if path.is_file()
        ),
        ini_files.shared(configuration).splitlines(keepends=True),
        played.read_text().replace(str(run), "<RUN>").splitlines()
        if (played := run / PLAYED).is_file()
        else [],
        {
            str(path.relative_to(run / CONVERTED)): path.read_bytes()
            for path in sorted((run / CONVERTED).rglob("*.mid"))
        },
        player_left,
        elapsed,
    )


def music_blind_spots(music: Music, original: Observation) -> list[str]:
    """What the original did not play or convert."""
    arguments = "".join(f"[{argument}]" for argument in music.arguments)
    played = [f"{arguments}[<RUN>/{song}]" for song in music.played]
    missing = []
    if played != original.played:
        difference = core.first_difference(played, original.played)
        missing.append(f"the original did not play {difference}")
    if original.converted.keys() != set(music.converted):
        missing.append(f"the original converted {sorted(original.converted)}")
    for name in music.converted:
        holds, lacks = DOS_SONGS[name]
        song = original.converted.get(name, b"")
        missing += [
            f"{name} lacks {part.hex(' ')}" for part in holds if part not in song
        ]
        missing += [f"{name} holds {part.hex(' ')}" for part in lacks if part in song]
    return missing


def _print_order_problems(case: Case, lines: list[str]) -> list[str]:
    cursor = -1
    for text in case.print_order:
        found = next(
            (i for i in range(cursor + 1, len(lines)) if text in lines[i]),
            None,
        )
        if found is None:
            return [
                f"{case.name}: the original did not print {case.print_order!r} in order"
            ]
        cursor = found
    return []


def run_case(
    case: Case, folder: Path, job: core.Job, gui_preload: str
) -> tuple[int, list[str]]:
    """Both games on one case: the lines of the original, and every departure."""
    with ThreadPoolExecutor() as pool:
        reference, candidate = pool.map(
            lambda role: start(role, case, folder / case.name / role, job, gui_preload),
            core.ROLES,
        )
    problems = [
        f"{case.name}: the original did not print {text!r}"
        for text in case.prints
        if not any(text in line for line in reference.lines)
    ]
    problems += _print_order_problems(case, reference.lines)
    if reference.exit != case.exit:
        problems.append(f"{case.name}: the original exits {reference.exit}")
    if case.writes and case.writes + b"\n" not in reference.configuration:
        problems.append(f"{case.name}: the original did not write {case.writes!r}")
    if case.music:
        problems += [
            f"{case.name}: {blind}"
            for blind in music_blind_spots(case.music, reference)
        ]
    if reference.exit != candidate.exit:
        problems.append(f"{case.name}: exits {reference.exit} and {candidate.exit}")
    problems += [
        f"{case.name}: the {role} left its player running"
        for role, game in zip(core.ROLES, (reference, candidate), strict=True)
        if game.player_left
    ]
    if case.min_seconds:
        problems += [
            f"{case.name}: the {role} finished in {game.seconds:.2f} s (< {case.min_seconds} s)"
            for role, game in zip(core.ROLES, (reference, candidate), strict=True)
            if game.seconds < case.min_seconds
        ]
    pairs = (
        ("stderr", reference.lines, candidate.lines),
        ("tree", reference.tree, candidate.tree),
        ("configuration", reference.configuration, candidate.configuration),
        ("what is played", reference.played, candidate.played),
    )
    problems += [
        f"{case.name}: {what} differs: {core.first_difference(original, port)}"
        for what, original, port in pairs
        if original != port
    ]
    problems += [
        f"{case.name}: the converted song {name} differs"
        for name in reference.converted.keys() & candidate.converted.keys()
        if reference.converted[name] != candidate.converted[name]
    ]
    if case.logs:
        for role in core.ROLES:
            log = folder / case.name / role / "work" / LOG
            if not log.is_file() or case.logs not in log.read_text(errors="replace"):
                problems.append(f"{case.name}: the {role} did not log {case.logs!r}")
    return len(reference.lines), problems


def prepare(scenario: Scenario, job: core.Job, result: Result) -> Scenario:
    if not scenario.get("drivers"):
        return scenario
    libraries = [
        str(
            preload.library(
                gui.LIBRARY_SOURCE, "openttd_gui_input", job.out / "gui-input", job.env
            )
        )
    ]
    if sanitized():
        libraries.insert(0, preload.address_sanitizer(job.env))
    gui_preload = ":".join(libraries)
    folder = job.out / scenario["name"] / "input"
    observed: dict[str, int] = {}
    problems: list[str] = []
    # The games of the music cases mostly wait for their players.
    with ThreadPoolExecutor(4) as pool:
        for case, (lines, found) in zip(
            CASES,
            pool.map(lambda case: run_case(case, folder, job, gui_preload), CASES),
            strict=True,
        ):
            observed[case.name] = lines
            problems += found
    result["drivers"] = observed
    if problems:
        raise RuntimeError(f"{NAME}: " + "; ".join(problems))
    return scenario
