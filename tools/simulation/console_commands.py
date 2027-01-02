"""What the console's commands print, and the games they start, save and load (#1399).

Both games start once in the same tree of files and run the same scripts. `autoexec.scr` asks
for the help of every command in the menu and starts a game. A command that changes the game
takes effect when the main loop next looks, so each start's `game_start.scr` prints where it is
and runs the alias `next`, which the step before it defined: it schedules the next step for the
start of a month. The console's log, the tree and the saves must match.

The null video driver never takes a screenshot off its queue, ignores `exit`, and makes the exit
save itself. So a second, short start runs `screenshot` and `exit` under SDL's dummy driver.
"""

import os
import re
import shutil
import struct
import zlib
from collections.abc import Mapping
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass, field
from pathlib import Path
from typing import cast
from xml.sax.saxutils import escape

from . import core, files, ini_files

NAME = "console-commands"
LOG = "console.log"
TICKS = 48_000
# Nanoseconds since 1970: the files of a tree are older than all that a run writes.
WHEN = 1_000_000_000 * 10**9


class Scenario(core.Scenario):
    console_commands: bool


class Result(core.Result, total=False):
    """The number of lines the original logged, and of saves that were compared."""

    console_commands: dict[str, int]


CONFIG = b"""[misc]
language = english.lng
savegame_format = none
screenshot_format = bmp
prefer_sprite_font = true
[gui]
autosave_on_exit = %s
threaded_saves = false
newgrf_developer_tools = true
[network]
client_name = Somebody
[game_creation]
map_x = 6
map_y = 6
starting_year = 1950
land_generator = 1
[difficulty]
max_no_competitors = 0
[ai_players]
none =
"""

HELPED = """
alias authorized_key ban banlist cd clear client_name clients companies connect content
debug_level dump_info echo echoc exec exit font fps fps_wnd gamelog getdate getseed getsysdate
help info_cmd join kick list_ai list_ai_libs list_aliases list_cmds list_dirs list_game
list_game_libs list_heightmaps list_saves list_scenarios list_settings load load_heightmap
load_save load_scenario ls move newgame newgrf_profile part pause pwd quit rcon reconnect reload
reload_ai reload_newgrfs rescan_ai rescan_game rescan_newgrf reset_company reset_enginepool
resetengines restart return rm save saveconfig say say_client say_company schedule screenshot
script scrollto server_info setting setting_newgame start_ai status stop_ai unban unpause zoomto
""".split()
ALIASES = """
ak clean_company del developer dir info list_patches max_clients name net_frame_freq newmap patch
players server_pw set set_newgame spectate
""".split()

# Commands with nothing after them, where they do nothing but print, and with too much.
ALONE = """
cd companies dump_info echo echoc exec fps gamelog getdate getseed list_dirs load load_heightmap
load_save load_scenario pwd reload_ai rm save schedule scrollto setting setting_newgame stop_ai
zoomto
""".split()
CROWDED = """
cd companies dump_info echo echoc fps gamelog getdate getseed list_dirs list_settings load
load_heightmap load_save load_scenario newgame pause reload_ai restart rm save schedule
screenshot scrollto setting setting_newgame start_ai stop_ai unpause zoomto
""".split()
ARITY = "\n".join(
    [*ALONE, *(f"{name} one two three four five six seven eight" for name in CROWDED)]
)

DIRECTORIES = """
baseset newgrf ai ailib gs gslib scenario heightmap save autosave screenshot social_integration
SAVE nowhere
""".split()

STATE = """getseed
getdate
companies
"""

LONG = b"echo " + b"a" * 1500

# What is not text: a line of 1,500 bytes, a NUL, and lines of nothing but their ends.
RAW = (
    LONG
    + b"\necho before\0after\n\r\n\n\recho after a return\necho two ends\r\r\n"
    + b"echo no end"
)

# The first step is what `newgame` in the menu leads to. Each script prints a line of its own.
STEPS: dict[str, str] = {
    "scripts": """exec scripts/nest.scr
exec scripts/none.scr
exec scripts/none.scr 0
exec scripts/none.scr 1
exec scripts
exec scripts/raw.scr
exec scripts/returns.scr
echo back from returns.scr
exec scripts/returns-in-alias.scr
echo back from returns-in-alias.scr
schedule on-next-calendar-day scripts/self.scr
schedule on-next-calendar-month
schedule on-next-calendar-month scripts/none.scr
schedule on-next-calendar-month scripts/returns.scr
schedule on-next-calendar-month scripts/returns.scr
alias turn "alias turn next"
schedule on-next-calendar-month scripts/self.scr
""",
    "state": """dump_info roadtypes
dump_info RailTypes
dump_info cargotypes
dump_info nothing
getsysdate
fps
fps_wnd
clear
gamelog
echoc -1 below
echoc 0 first
echoc 16 last
echoc 17 beyond
echoc red word
echo %s
""".replace("%s", '"%A {} é"')
    + "".join(f"list_dirs {name}\n" for name in DIRECTORIES)
    + """pause
pause
unpause
unpause
next
""",
    "font": """font
font huge
font small "" 11
font medium 12
font LARGE nosuchfont 20
font mono nosuchfont
font mono "" 10 left
font mono "" 10
font medium "serif.ttf" 14
font medium 0
font mono "serif.ttf" 12
font mono "OpenTTD Serif, Oblique"
font medium "tiny.bdf" 12
font mono "No Such Font" 0
font medium "" 0
font mono "" 10
next
""",
    "view": """zoomto 0
save zoomed-in
zoomto 5
save zoomed-out
zoomto 6
zoomto -1
zoomto x
setting gui.zoom_min 1
setting gui.zoom_max 3
zoomto 0
zoomto 4
help zoomto
zoomto 2
scrollto instant 0
save corner
scrollto instant 4095
save other-corner
scrollto instant 4096
scrollto 0x20 0x1F
save scrolling
scrollto instant 0x20 0x1F
save scrolled
scrollto 64 0
scrollto 0 64
scrollto instant 63 63
scrollto instant
scrollto instant x
scrollto 1 y
next
""",
    "engines": """rescan_newgrf
rescan_newgrf
resetengines
save engines-reset
reset_enginepool
save engines-renewed
reload_newgrfs
save newgrfs-reloaded
next
""",
    "ais": """list_ai
start_ai nosuch
start_ai Idle.x
start_ai Idle.9
start_ai nosuch.1
start_ai Idle.1 "depth=2"
start_ai idle
companies
stop_ai 1
stop_ai 0
stop_ai 9
stop_ai x
stop_ai 255
reload_ai 1
reload_ai 9
reload_ai x
reload_ai 2
companies
stop_ai 3
companies
rescan_ai
rescan_game
list_game
save ais
stop_ai 2
next
""",
    "restart": "save before\nrestart\n",
    "restart-current": "restart current\n",
    "newgame": "newgame x\nnewgame 7\n",
    "reload-nothing": "reload\nnext\n",
    "load-name": """load nosuch
load fixed
load 99999
load before
""",
    "reload": """start_ai Idle
stop_ai 1
reload_ai 1
reload
""",
    "load-number": """cd fixed
ls
load 1
""",
    # In this game are vehicles.
    "vehicles": """reset_enginepool
resetengines
companies
dump_info roadtypes
save vehicles
cd ..
load_save before.sav
""",
    "load-scenario": """load_scenario nosuch
load_scenario mountains.png
load_scenario valley
load_scenario valley.scn
""",
    "reload-scenario": "reload\n",
    "load-heightmap": """load_heightmap nosuch
load_heightmap valley.scn
load_heightmap 0
""",
    "reload-heightmap": "save heightmap\nreload\n",
    "screenshots": """screenshot heightmap no_con
screenshot giant size 10 10
screenshot normal size x 10
screenshot big size 10 y
screenshot normal size 10
screenshot minimap one two
screenshot viewport no_con one two
next
""",
    "arity": "exec scripts/arity.scr\npart\n",
}

SCRIPTS: dict[str, bytes] = {
    "autoexec.scr": "\n".join(
        [
            f"script {LOG}",
            *(f"help {name}" for name in [*HELPED, *ALIASES]),
            "exec scripts/arity.scr",
            "start_ai",
            "start_ai Idle",
            "stop_ai 1",
            "reload_ai 1",
            "reload",
            "part",
            "pause",
            "unpause",
            "reset_enginepool",
            "reload_newgrfs",
            "newgame -5",
            "newgame 5",
            "",
        ]
    ).encode(),
    "game_start.scr": f"echo start\n{STATE}next\n".encode(),
    "arity.scr": (ARITY + "\n").encode(),
    "nest.scr": b"echo nested\nexec scripts/none.scr\nexec scripts/nest.scr\necho unnested\n",
    "raw.scr": RAW,
    "returns.scr": b"echo returning\nreturn\necho never\n",
    "returns-in-alias.scr": b'alias leave "echo leaving; return; echo in the same line"\n'
    b"leave\necho never\n",
    # The script it schedules is itself, until `turn` is the next step.
    "self.scr": b"echo self\nschedule on-next-calendar-month scripts/self.scr\nturn\n",
}


def step_scripts() -> dict[str, bytes]:
    """Each step's script, which first defines what the next start or `next` leads to."""
    names = [*STEPS]
    scripts = {}
    for name, following in zip(names, [*names[1:], None], strict=True):
        lines = [f'echo "step {name}"']
        if following is not None:
            schedule = f"schedule on-next-calendar-month scripts/step-{following}.scr"
            lines.append(f'alias next "{schedule}"')
        scripts[f"step-{name}.scr"] = ("\n".join(lines) + "\n" + STEPS[name]).encode()
    first = f"schedule on-next-calendar-month scripts/step-{names[0]}.scr"
    autoexec = SCRIPTS["autoexec.scr"].split(b"\n", 1)
    scripts["autoexec.scr"] = (
        autoexec[0] + f'\nalias next "{first}"\n'.encode() + autoexec[1]
    )
    return scripts


AI_INFO = b"""class Idle extends AIInfo {
	function GetAuthor() { return "OpenTTD-Rust"; }
	function GetName() { return "Idle"; }
	function GetShortName() { return "IDLE"; }
	function GetDescription() { return "Does nothing."; }
	function GetVersion() { return 1; }
	function GetAPIVersion() { return "15"; }
	function GetDate() { return "2026-12-26"; }
	function CreateInstance() { return "IdleAI"; }
	function GetSettings() {
		AddSetting({name = "depth", description = "", easy_value = 1, medium_value = 1,
			hard_value = 1, custom_value = 1, min_value = 0, max_value = 3, flags = 0});
	}
}
RegisterAI(Idle());
"""
AI_MAIN = b"""class IdleAI extends AIController {
	function Start() { while (true) this.Sleep(1000); }
}
"""


def heightmap() -> bytes:
    """A grey picture of 64 by 64: a slope."""

    def chunk(kind: bytes, data: bytes) -> bytes:
        checksum = struct.pack(">I", zlib.crc32(kind + data))
        return struct.pack(">I", len(data)) + kind + data + checksum

    header = struct.pack(">IIBBBBB", 64, 64, 8, 0, 0, 0, 0)
    rows = b"".join(b"\0" + bytes(2 * (x + y) for x in range(64)) for y in range(64))
    return b"\x89PNG\r\n\x1a\n" + b"".join(
        (
            chunk(b"IHDR", header),
            chunk(b"IDAT", zlib.compress(rows)),
            chunk(b"IEND", b""),
        )
    )


def vehicles_save(folder: Path) -> bytes:
    """A small game with aircraft. Its link graph job ends a year later than saved: the game
    waits for the job's thread by a pause, and the null driver counts its ticks meanwhile."""
    source = core.normalize(core.ROOT / "migration/saves/aircraft-route.sav", folder)[0]
    data = bytearray(source.read_bytes())
    chunk = core.parse_save(data)["LGRJ"]
    header = cast(list[core.Field], chunk["header"])
    for _, body in chunk["elements"]:
        begin, end, _ = core.field_spans(body, header)["join_date"]
        at = data.index(body) + begin
        date = int.from_bytes(data[at : at + end - begin], "big") + 365
        data[at : at + end - begin] = date.to_bytes(end - begin, "big")
    return bytes(data)


# What the original must log, so that the scenario reaches what it names.
MARKERS = (
    "Maximum 'exec' depth reached",
    "Encountered error while trying to read from script file 'scripts'.",
    "was already scheduled to execute at the start of next calendar month.",
    "replacing the previously scheduled script file 'scripts/returns.scr'.",
    "Script file 'scripts/none.scr' not found.",
    "leaving",
    "This command is only available in-game and in the editor.",
    "AIs can only be managed in a game.",
    "No game loaded to reload.",
    "The given seed must be a valid number.",
    "The colour must be a number between 0 and 16.",
    "Invalid zoom level. Valid range is 0 to 5.",
    "Current client settings limit zoom levels to range 1 to 3.",
    "The lowest zoom-in level allowed by current client settings is 1.",
    "The highest supported zoom-out level is 5.",
    "Tile does not exist.",
    "NewGRF scanning is already running.",
    "This can only be done when there are no vehicles in the game.",
    "Failed to load the specified AI.",
    "The version is not a valid number.",
    "Company is not controlled by an AI.",
    "Unknown company. Company range is between 1 and 15.",
    "AI reloaded.",
    "AI stopped, company deleted.",
    "'fixed' is not a savegame.",
    "'nosuch' cannot be found.",
    "Map successfully saved to 'heightmap.sav'.",
    "Game is already paused.",
    "Game is already unpaused.",
    "'no_con' can only be used in combination with 'viewport'.",
    "'size' can only be used in combination with 'normal' or 'big'.",
    "Invalid width 'x'",
    "Invalid height 'y'",
    "[not found]",
    "Invalid category name: nowhere",
    "Tram ELRL",
    "Label: PASS",
    'Requested: "serif.ttf", size 0',
    'Requested: "OpenTTD Serif, Oblique", size 12',
    'Requested: "No Such Font", size 0',
    'Currently active: "sprite", size',
    "Using system fallback font instead.",
    "Generation Seed: 5",
    "Generation Seed: 7",
)
# Minimal 1-glyph bitmap font (only 'A') so loading it as medium triggers missing-glyph fallback
# warnings through `error_gui.rs` into `console.log`.
TINY_BDF = b"""STARTFONT 2.1
FONT -Test-Tiny-Medium-R-Normal--12-120-75-75-P-70-ISO10646-1
SIZE 12 75 75
FONTBOUNDINGBOX 8 12 0 -3
STARTPROPERTIES 7
FAMILY_NAME "Tiny"
WEIGHT_NAME "Medium"
PIXEL_SIZE 12
FONT_ASCENT 9
FONT_DESCENT 3
CHARSET_REGISTRY "ISO10646"
CHARSET_ENCODING "1"
ENDPROPERTIES
CHARS 1
STARTCHAR char65
ENCODING 65
SWIDTH 500 0
DWIDTH 6 0
BBX 5 7 0 0
BITMAP
70
88
88
F8
88
88
88
ENDCHAR
ENDFONT
"""
EXIT_FONT_MARKER = "to see how to solve this."
# One start for each step that changes the game, and the first.
STARTS = 12

# What two runs do not share: the time of day, the frame rates, and the revision of the build.
DATE = re.compile(r"^System Date: \d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2}$")
RATES = re.compile(r"\d+\.\d\d(?=ms|fps)")
REVISION = re.compile(
    r"^Revision text changed to [^,]+(, savegame version 362, )(?:not )?modified, "
    r"_openttd_newgrf_version = 0x[0-9a-f]{8}$"
)

EXIT_OPTIONS = ("-vsdl:no_threads", "-b", "8bpp-simple", "-r", "640x480")
EXIT_SCRIPT = f"""script {LOG}
font medium "tiny.bdf" 12
font medium "" 0
screenshot heightmap picture
exit
"""


def write_fontconfig(conf: Path, font_dir: Path) -> Path:
    """Write a hermetic Fontconfig file pointing only at `font_dir`."""
    font_dir.mkdir(parents=True, exist_ok=True)
    conf.write_text(
        "\n".join(
            [
                '<?xml version="1.0"?>',
                "<fontconfig>",
                f"<dir>{escape(str(font_dir))}</dir>",
                '<cachedir prefix="xdg">fontconfig</cachedir>',
                "</fontconfig>",
                "",
            ]
        )
    )
    return conf


def scenarios(_soak: bool) -> list[Scenario]:
    # The game after the commands only shows that a start still reaches one.
    return [
        {
            "name": NAME,
            "kind": "generate",
            "seed": 1399,
            "map_log2": 6,
            "ticks": 200,
            "land_generator": 0,
            "short_checkpoint": True,
            "prepare_only": True,
            "console_commands": True,
        }
    ]


@dataclass(frozen=True)
class Start:
    """What both games start with: their files, the options, and the environment."""

    contents: Mapping[str, bytes]
    options: tuple[str, ...]
    env: Mapping[str, str] = field(default_factory=dict)


def start(role: str, run: Path, setup: Start, job: core.Job) -> files.Observation:
    """One game in a tree of its own: its exit, what its console logged, and the tree."""
    build = job.builds[role]
    game = files.personal_name(run, job.binaries[role], job.timeout, job.env)
    files.lay_out(files.Case(NAME, (), setup.contents), run, job.binaries[role], game)
    # Beside the game's binary it looks for what a build brings along.
    for name in ("baseset", "lang"):
        (run / "bin" / name).symlink_to(build / name)
    for name in setup.contents:
        os.utime(run / name, ns=(WHEN, WHEN))
    completed = core.run_own_game(
        [str(run / "bin/openttd"), "-snull", "-mnull", *setup.options],
        run,
        cwd=run / "work",
        env={
            **job.env,
            "HOME": str(run / "home"),
            "XDG_DATA_HOME": str(run / "data"),
            "XDG_CONFIG_HOME": str(run / "config"),
            "XDG_CACHE_HOME": str(run / "cache"),
            **setup.env,
        },
        timeout=job.timeout,
    )
    log = run / "work" / LOG
    if completed.returncode or not log.is_file():
        error = completed.stderr.decode(errors="replace")[-2000:]
        raise RuntimeError(f"{NAME}: {role} exits {completed.returncode}: {error}")

    def neutral(text: str) -> str:
        text = text.replace(str(run), "<RUN>")
        return re.sub(rf"(?<=[/.]){re.escape(game)}(?=/)", "openttd", text)

    return files.Observation(
        completed.returncode,
        [neutral(line) for line in log.read_text(errors="surrogateescape").split("\n")],
        sorted(
            neutral(str(path.relative_to(run)))
            for path in (run / "work").rglob("*")
            if path.is_file()
        ),
    )


def start_both(
    folder: Path, setup: Start, job: core.Job
) -> tuple[files.Observation, files.Observation]:
    """The original and the candidate, side by side."""
    with ThreadPoolExecutor() as pool:
        reference, candidate = pool.map(
            lambda role: start(role, folder / role, setup, job), core.ROLES
        )
    return reference, candidate


def masked(lines: list[str]) -> list[str]:
    """The log without what two runs do not share. A line that has not the form it must have
    stays as it is, and so differs."""
    kept = []
    for line in lines:
        text = DATE.sub("System Date: <DATE>", line)
        text = REVISION.sub(r"Revision text changed to <REVISION>\1<VERSION>", text)
        kept.append(RATES.sub("<N>", text))
    return kept


def configuration(run: Path) -> list[bytes]:
    """The configuration file that `font` and the end of the game wrote."""
    text = (run / "work/openttd.cfg").read_bytes()
    return ini_files.shared(text).splitlines(keepends=True)


def pictures(run: Path) -> dict[str, bytes]:
    folder = run / "work/screenshot"
    return {path.name: path.read_bytes() for path in sorted(folder.glob("*"))}


def compare_saves(folder: Path, names: list[str]) -> list[str]:
    """Every departure of the candidate's saves from the original's."""
    problems = []
    for name in names:
        saves: dict[str, Path] = {role: folder / role / name for role in core.ROLES}
        if differences := core.compare_pair(saves):
            problems.append(f"{name} differs: {differences[:3]}")
    return problems


def compare(
    what: str, reference: files.Observation, candidate: files.Observation
) -> list[str]:
    pairs = (
        ("log", masked(reference.lines), masked(candidate.lines)),
        ("tree", reference.tree, candidate.tree),
    )
    return [
        f"{what}: {part} differs: {core.first_difference(original, port)}"
        for part, original, port in pairs
        if original != port
    ]


def saves_of(seen: files.Observation) -> list[str]:
    return [name for name in seen.tree if re.match(r"work/save/[^/]+\.sav$", name)]


def run_steps(folder: Path, job: core.Job) -> tuple[dict[str, int], list[str]]:
    """The chain of steps: the size of what the original did, and every departure."""
    game = vehicles_save(folder / "source")
    fallback_dir = folder / "fonts-fallback"
    fallback_dir.mkdir(parents=True, exist_ok=True)
    sans_ref = (job.builds["reference"] / "baseset/OpenTTD-Sans.ttf").read_bytes()
    sans_cand = (job.builds["candidate"] / "baseset/OpenTTD-Sans.ttf").read_bytes()
    if sans_ref != sans_cand:
        raise RuntimeError(f"{NAME}: OpenTTD-Sans.ttf differs between builds")
    serif_ref = (job.builds["reference"] / "baseset/OpenTTD-Serif.ttf").read_bytes()
    serif_cand = (job.builds["candidate"] / "baseset/OpenTTD-Serif.ttf").read_bytes()
    if serif_ref != serif_cand:
        raise RuntimeError(f"{NAME}: OpenTTD-Serif.ttf differs between builds")
    shutil.copyfile(
        job.builds["reference"] / "baseset/OpenTTD-Sans.ttf",
        fallback_dir / "OpenTTD-Sans.ttf",
    )
    fonts_conf = write_fontconfig(folder / "fonts-fallback.conf", fallback_dir)
    contents = {
        "work/openttd.cfg": CONFIG % b"false",
        "work/serif.ttf": serif_ref,
        "work/tiny.bdf": TINY_BDF,
        "work/ai/idle/info.nut": AI_INFO,
        "work/ai/idle/main.nut": AI_MAIN,
        "work/save/fixed/vehicles.sav": game,
        "work/scenario/valley.scn": game,
        "work/scenario/heightmap/mountains.png": heightmap(),
        **{
            f"work/scripts/{name}": text
            for name, text in {**SCRIPTS, **step_scripts()}.items()
        },
    }
    setup = Start(
        contents,
        (f"-vnull:ticks={TICKS}",),
        {"FONTCONFIG_FILE": str(fonts_conf)},
    )
    reference, candidate = start_both(folder, setup, job)
    problems = [
        f"the original did not log {text!r}"
        for text in MARKERS
        if not any(text in line for line in reference.lines)
    ]
    problems += [
        f"the original did not reach step {name}"
        for name in STEPS
        if f"step {name}" not in reference.lines
    ]
    for line, count in {"start": STARTS, "nested": 10, "self": 2, "never": 0}.items():
        if reference.lines.count(line) != count:
            found = reference.lines.count(line)
            problems.append(f"the original logged {line!r} {found} times, not {count}")
    problems += compare("steps", reference, candidate)
    written = [configuration(folder / role) for role in core.ROLES]
    if written[0] != written[1]:
        difference = core.first_difference(*written)
        problems.append(f"steps: configuration differs: {difference}")
    saves = saves_of(reference)
    if not problems:
        problems += compare_saves(folder, saves)
    return {"lines": len(reference.lines), "saves": len(saves)}, problems


def run_exit(folder: Path, job: core.Job) -> list[str]:
    """`screenshot`, missing-fallback warning, and `exit` under a driver that takes both."""
    fonts_conf = write_fontconfig(folder / "fonts-empty.conf", folder / "fonts-empty")
    contents = {
        "work/openttd.cfg": CONFIG % b"true",
        "work/tiny.bdf": TINY_BDF,
        "work/scripts/game_start.scr": EXIT_SCRIPT.encode(),
    }
    options = (*EXIT_OPTIONS, "-g", "-G", "1399")
    setup = Start(
        contents,
        options,
        {"SDL_VIDEODRIVER": "dummy", "FONTCONFIG_FILE": str(fonts_conf)},
    )
    reference, candidate = start_both(folder, setup, job)
    seen = {role: pictures(folder / role) for role in core.ROLES}
    problems = compare("exit", reference, candidate)
    if not any(EXIT_FONT_MARKER in line for line in reference.lines):
        problems.append(f"exit: the original did not log {EXIT_FONT_MARKER!r}")
    if [*seen["reference"]] != ["picture.bmp"]:
        problems.append(f"exit: the original wrote pictures {[*seen['reference']]}")
    if seen["reference"] != seen["candidate"]:
        problems.append("exit: the pictures differ")
    if "work/save/autosave/exit.sav" not in reference.tree:
        problems.append("exit: the original left no exit save")
    if not problems:
        problems += compare_saves(folder, ["work/save/autosave/exit.sav"])
    return problems


def prepare(scenario: Scenario, job: core.Job, result: Result) -> Scenario:
    if not scenario.get("console_commands"):
        return scenario
    folder = job.out / scenario["name"] / "input"
    observed, problems = run_steps(folder / "steps", job)
    problems += run_exit(folder / "exit", job)
    result["console_commands"] = observed
    if problems:
        raise RuntimeError(f"{NAME}: " + "; ".join(problems))
    return scenario
