"""Configuration files that both games read and write back, compared as bytes (#1394).

No other scenario compares a written configuration file. Each case here is a folder of
made-up files that each game gets in its own place: a start reaches the title screen, ends
after a tick and saves every configuration file as it does so, and a second start reads what
the first wrote. A last case ends a file inside a tar without a newline.
"""

import re
import subprocess
from collections.abc import Mapping
from dataclasses import dataclass, field
from pathlib import Path

from . import core, files

NAME = "ini-round-trip"


class Scenario(core.Scenario):
    ini_files: bool


class Result(core.Result, total=False):
    """The number of bytes each case's original wrote in its last start."""

    ini_files: dict[str, int]


# What a run draws at random, and the revision, which the two builds do not share.
MASKED = re.compile(
    rb"^(network_id|client_secret_key|client_public_key|server_invite_code_secret"
    rb"|version_string) = .*$",
    re.MULTILINE,
)
VERSION_NUMBER = re.compile(rb"^(version_number) = ([0-9A-F]{8})$", re.MULTILINE)
# The bit of `_openttd_newgrf_version` that only a build of a release tag sets.
RELEASE_BIT = 1 << 19
# A line of 2,500 bytes, which the reader takes in three parts: the later ones are items too.
LONG = b"long = " + b"".join(b"%04d," % i for i in range(500)) + b"\n"
# Lines in every form the reader knows, in groups the game does not use and so keeps.
LINES = (
    b"  ; a comment before any group \t\r\n"
    b"orphan = 1\n"
    b"# one more, still waiting for its group\n"
    b"\n"
    b"[unknown]\r\n"
    b"plain = value\r\n"
    b"\n"
    b"  # before an item  \n"
    b"\tindented\t=\tby tabs\t\n"
    b"plain = a duplicate\n"
    b'"quoted name" = "  outer spaces  "\n'
    b'"[bracket" = "inner " quotes"\n'
    b'"open = never closed\n'
    b'one-quote = "\n'
    b'unclosed = "never closed\n'
    b'closed-only = never opened"\n'
    b'quoted-empty = ""\n'
    b"absent\n"
    b"absent-too =\n"
    b"= only a value\n"
    b"separators == \t= many\n"
    b"spaces in the value\n"
    b"[unclosed\n"
    b"a = 1\n"
    b"[closed] and more\n"
    b"b = 2\n"
    b"[]\n"
    b"c = 3\n"
    b"[unknown]\n"
    b"d = a second group of the name\n"
    b"before\0after = nothing\n"
    b"\xff\xfe = \xc3\x28 and h\xc3\xa9t \xee\x80\x80\n"
    b"control\x01\x1f = \x02\x7f\n" + LONG
)
# Sections the game reads, some of them wrong. The base set is only an unknown one: the
# original has no strings yet to say that a `shortname` is malformed, and ends there.
SECTIONS = (
    b"[misc]\nlanguage = english.lng\nresolution = 800,600\n"
    b"[graphicsset]\nshortname = 41424344\nextra_version = 3\nextra_params = 1,2\n"
    b"[newgrf]\nmissing.grf = 1 2 3\n12345678|also-missing.grf = 1 x\n"
    b"[newgrf-static]\nstatic.grf =\n"
    b"[preset-one]\nkept.grf = 4\n"
    b"[ai_players]\nnone =\nAbsentAI = a=1\n"
    b"[game_scripts]\nAbsentGS = b=2\n"
)
# Client settings: both custom playlists of the music window and a company default.
PLAYLISTS = tuple(
    b"custom_%d = " % number + b",".join(b"%d" % song for song in songs) + b"\n"
    for number, songs in ((1, range(1, 34)), (2, range(33, 0, -1)))
)
CLIENT = (
    b"[music]\n" + b"".join(PLAYLISTS) + b"[company]\nengine_renew_money = 250000\n"
)
# A name of one byte more than its limit, which cuts its last character in two.
LONG_NAME = b"n" * 78 + b"\xc3\xa9"
# Made-up keys: a list keeps a key that differs from another in case only.
KEYS = (b"[server_authorized_keys]\nAB12\nab12\nCD34\n", b"[rcon_authorized_keys]\n")
CURRENT = LINES + SECTIONS + CLIENT + b"[version]\nini_version = 7\n; the last comment"
# A file from before the versions: the game takes settings over from old places, and removes
# old groups and, from the groups it keeps, old items.
OLD = (
    b"[patches]\nvehicle_speed = 1\n[patches-too]\na = 1\n[yapf]\nb = 2\n"
    b"[gameopt]\ncurrency = USD\n"
    b"[game_creation]\ngeneration_seed = 1\nmap_x = 7\ngeneration_seed = 2\n"
    b"[network]\nserver_advertise = true\nuse_relay_service = never\nclient_name = Old\n"
    b"[gui]\nautosave = quarterly\nright_mouse_wnd_close = true\n"
    b"[servers]\nexample.invalid:3979\n[bans]\n192.0.2.1\n192.0.2.2 =\n"
    b"[last]\nitem = without a newline"
)


@dataclass(frozen=True)
class Case:
    name: str
    files: dict[str, bytes]
    # What the original's files must hold after the first start, so that no case goes blind.
    expects: tuple[tuple[str, bytes], ...]
    # What it must report in that start.
    reports: tuple[str, ...] = ()
    env: Mapping[str, str] = field(default_factory=dict)


# Where the game looks for the locale; a start has only the case's own.
LOCALE = ("LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG")
# The custom currency's texts keep their spaces, inner quotes and characters.
CURRENCY = (
    b'[currency]\nrate = 5\nseparator = " "\nto_euro = 2005\n'
    b'prefix = "\xe2\x82\xac "inner" "\nsuffix = " cr\xc3\xa9dits"\n'
)
# The font settings: the names keep their inner quotes and characters and lose the outer quotes,
# and the sizes stay between 0 and 72. No system has these fonts.
FONTS = (
    b'small_font = " an "inner" quote "\n'
    b"medium_font = \xc3\x9cnkn\xc3\xb6wn Sans, Bold Oblique\n"
    b"large_font = absent/folder/large.ttf\n"
    b'mono_font = " "\n'
)
FONT_SIZES = (
    b"small_size = 73\nmedium_size = -5\nlarge_size = 4294967295\nmono_size = 12\n"
    b"global_aa = false\nprefer_sprite_font = true\n"
)


def language(
    name: str, expected: str, files: dict[str, bytes] | None = None, **env: str
) -> Case:
    """A start in the locale `env` that must choose the pack `expected`. Each locale is one
    that a single pack matches: among several the last in the directory's order wins."""
    chosen = ("openttd.cfg", f"\nlanguage = {expected}.lng\n".encode())
    return Case(f"language-{name}", files or {}, (chosen,), env=env)


CASES = (
    Case(
        "current",
        {
            "openttd.cfg": CURRENT,
            "private.cfg": b"[private]\n[network]\nclient_name = Somebody\n"
            b"server_name = " + LONG_NAME + b"\n"
            b"connect_to_ip = example.invalid:3979\n"
            b"last_joined = example.invalid:3980#1\n"
            b"[bans]\n192.0.2.3\n"
            + b"".join(KEYS)
            + b"[admin_authorized_keys]\nEF56\n",
            "secrets.cfg": b"[secrets]\n[network]\nserver_password = made-up server\n"
            b"rcon_password = made-up rcon\nadmin_password = made-up admin\n"
            b"server_invite_code = +madeup\n",
            "favs.cfg": b"[fav_stations]\n01020304|5\nFFFFFFFF|0 = 1\nnone\n"
            b"[badges_trains]\npower = ?!2\nlivery\n",
            "hotkeys.cfg": b"[global]\nconsole = F5,CTRL+G\nmenu =\n",
            "windows.cfg": b"[music]\npref_sticky = true\npref_width = 400\n",
        },
        (
            ("openttd.cfg", b"\n[unknown]\nplain = value\n\n# before an item\n"),
            ("openttd.cfg", b'"quoted name" =   outer spaces  \n'),
            ("openttd.cfg", b"\n; the last comment\n"),
            ("private.cfg", b"; This file possibly contains private information"),
            ("private.cfg", b"client_name = Somebody\n"),
            ("private.cfg", b"\nserver_name = " + b"n" * 78 + b"\n"),
            ("private.cfg", b"\nconnect_to_ip = example.invalid:3979\n"),
            ("private.cfg", b"\nlast_joined = example.invalid:3980#1\n"),
            (
                "private.cfg",
                b"[server_authorized_keys]\nAB12 = \nab12 = \nCD34 = \n",
            ),
            ("private.cfg", b"[rcon_authorized_keys]\n[admin_authorized_keys]\n"),
            ("private.cfg", b"[admin_authorized_keys]\nEF56 = \n"),
            ("secrets.cfg", b"\nserver_password = made-up server\n"),
            ("secrets.cfg", b"\nrcon_password = made-up rcon\n"),
            ("secrets.cfg", b"\nadmin_password = made-up admin\n"),
            ("secrets.cfg", b"\nserver_invite_code = +madeup\n"),
            *(("openttd.cfg", playlist) for playlist in PLAYLISTS),
            ("openttd.cfg", b"\nengine_renew_money = 250000\n"),
            ("secrets.cfg", b"; Do not share this file with others"),
            ("favs.cfg", b"01020304|5 = \n"),
            ("hotkeys.cfg", b"console = F5,CTRL+G\nmenu = \n"),
            ("windows.cfg", b"pref_width = 400\n"),
            ("openttd.cfg", b"\none-quote = \nunclosed = never closed\n"),
        ),
        ("' is outside of group", "invalid group name '[unclosed'"),
    ),
    Case(
        "old",
        {"openttd.cfg": OLD},
        (
            ("openttd.cfg", b"right_click_wnd_close = yes\n"),
            ("openttd.cfg", b"\n[last]\nitem = without a newline\n"),
            ("private.cfg", b"client_name = Old\n"),
            ("private.cfg", b"192.0.2.2 = \n"),
        ),
    ),
    Case("empty", {}, (("openttd.cfg", b"\n[misc]\n"),)),
    Case(
        "currency",
        {"openttd.cfg": CURRENCY},
        (("openttd.cfg", CURRENCY),),
    ),
    Case(
        "fonts",
        {"openttd.cfg": b"[misc]\n" + FONTS + FONT_SIZES},
        (
            ("openttd.cfg", b'\nsmall_font =  an "inner" quote \n'),
            (
                "openttd.cfg",
                b"\nmedium_font = \xc3\x9cnkn\xc3\xb6wn Sans, Bold Oblique\n",
            ),
            ("openttd.cfg", b"\nlarge_font = absent/folder/large.ttf\n"),
            ("openttd.cfg", b"\nprefer_sprite_font = true\n"),
        ),
    ),
    language(
        "configured",
        "german",
        {"openttd.cfg": b"[misc]\nlanguage = german.lng\n"},
        LANGUAGE="fr_FR",
    ),
    language("first", "french", LANGUAGE="fr_FR", LC_ALL="de_DE", LANG="nl_NL"),
    language("lc-all", "dutch", LC_ALL="nl_NL", LC_MESSAGES="de_DE", LANG="fr_FR"),
    language("lc-messages", "czech", LC_MESSAGES="cs_CZ.UTF-8", LANG="de_DE"),
    language("lang", "polish", LANGUAGE="", LC_ALL="", LC_MESSAGES="", LANG="pl_PL"),
    language("two-letters", "swedish", LANG="sv_FI"),
    language("no-match", "english", LANG="xx_YY"),
    language("short", "english", LANG="C"),
    # More than a quarter of the Chuvash pack is missing.
    language("unfinished", "english", LANG="cv_RU"),
)


def filler(length: int) -> bytes:
    """The comment that fills a block of a tar beside `length` bytes."""
    return b";" + b"-" * (512 - length - 2) + b"\n"


def sound_set() -> bytes:
    """A base set that ends in the last byte of a block, in the middle of its description."""
    start = b"[files]\nsamples =\n[metadata]\nname = At the end\nshortname = ATND\nversion = 1\n"
    end = b"description = It reads on into "
    return start + filler(len(start) + len(end)) + end


# The reader compares its place with the end of the file before each line only, so the last
# line goes on in the header of the next entry, up to the first NUL after its name.
PAST_THE_END = files.Case(
    "past-the-end-of-a-member",
    ("It reads on into next-entry.txt",),
    files={
        "work/baseset/set.tar": files.member("set.obs", sound_set())
        + files.member("next-entry.txt")
    },
    env=files.HOME,
)


# An empty value and none are written alike, but only without one does a set say that it has
# no such file: an empty name is a file whose checksum is missing.
QUOTED_EMPTY = files.Case(
    "quoted-empty-value",
    ("md5s. field missing",),
    files={
        "work/baseset/empty.obs": b'[files]\nsamples = ""\n'
        b"[metadata]\nname = Empty\nshortname = EMPT\nversion = 1\ndescription = Empty\n"
    },
    env=files.HOME,
)


def scenarios(_soak: bool) -> list[Scenario]:
    # The game after the cases only shows that a start still reaches one.
    return [
        {
            "name": NAME,
            "kind": "generate",
            "seed": 1394,
            "map_log2": 6,
            "ticks": 200,
            "land_generator": 0,
            "short_checkpoint": True,
            "ini_files": True,
        }
    ]


def shared(contents: bytes) -> bytes:
    """A written file without what the two builds or two runs do not share."""

    def without_release(line: re.Match[bytes]) -> bytes:
        return b"%s = %08X" % (line[1], int(line[2], 16) & ~RELEASE_BIT)

    return VERSION_NUMBER.sub(without_release, MASKED.sub(rb"\1 = <MASKED>", contents))


@dataclass(frozen=True)
class Observation:
    """What one start did: its exit, the reader's reports, and the files it leaves."""

    exit: int
    reports: list[str]
    files: dict[str, bytes]


@dataclass(frozen=True)
class Games:
    """Both games, and how to start them."""

    binaries: dict[str, Path]
    builds: dict[str, Path]
    timeout: int
    env: dict[str, str]


# A start that ends after a tick and saves the configuration.
OPTIONS = ("-snull", "-mnull", "-vnull:ticks=1")


def start(
    games: Games,
    role: str,
    run: Path,
    locale: Mapping[str, str],
    options: tuple[str, ...] = OPTIONS,
) -> Observation:
    """Reach the title screen, with every folder of the user's below `run`."""
    environment = {key: value for key, value in games.env.items() if key not in LOCALE}
    environment |= {
        "HOME": str(run),
        "XDG_DATA_HOME": str(run / "data"),
        "XDG_CONFIG_HOME": str(run / "config"),
        **locale,
    }
    completed = subprocess.run(
        [str(games.binaries[role]), "-c", str(run / "openttd.cfg"), *options],
        cwd=games.builds[role],
        env=environment,
        capture_output=True,
        timeout=games.timeout,
        check=False,
    )
    output = completed.stderr.decode(errors="surrogateescape").splitlines()
    written = {
        path.name: shared(path.read_bytes()) for path in sorted(run.glob("*.cfg*"))
    }
    reports = [line for line in output if "ini [" in line]
    return Observation(completed.returncode, reports, written)


def compare(where: str, reference: Observation, candidate: Observation) -> list[str]:
    """Every departure of the candidate in one start."""
    problems: list[str] = []
    if (reference.exit, candidate.exit) != (0, 0):
        problems.append(f"{where}: exits {reference.exit} and {candidate.exit}")
    pairs: list[tuple[str, list[str] | list[bytes], list[str] | list[bytes]]] = [
        ("reports", reference.reports, candidate.reports),
        ("names of the files", [*reference.files], [*candidate.files]),
    ]
    pairs += [
        (
            name,
            contents.splitlines(keepends=True),
            candidate.files.get(name, b"").splitlines(keepends=True),
        )
        for name, contents in reference.files.items()
    ]
    problems += [
        f"{where}: {what} differ: {core.first_difference(original, port)}"
        for what, original, port in pairs
        if original != port
    ]
    return problems


def run_case(games: Games, case: Case, folder: Path) -> tuple[int, list[str]]:
    """Two starts of both games: the bytes the original wrote, and every departure."""
    problems: list[str] = []
    for role in core.ROLES:
        run = folder / case.name / role
        run.mkdir(parents=True)
        for name, contents in case.files.items():
            (run / name).write_bytes(contents)
    size = 0
    for number in ("first", "second"):
        seen = {
            role: start(games, role, folder / case.name / role, case.env)
            for role in core.ROLES
        }
        written = seen["reference"].files
        where = f"{case.name}, {number} start"
        problems += compare(where, seen["reference"], seen["candidate"])
        size = sum(map(len, written.values()))
        if number == "first":
            problems += [
                f"{where}: the original's {name} does not hold {text!r}"
                for name, text in case.expects
                if text not in written.get(name, b"")
            ]
            problems += [
                f"{where}: the original did not report {text!r}"
                for text in case.reports
                if not any(text in line for line in seen["reference"].reports)
            ]
    return size, problems


def prepare(scenario: Scenario, job: core.Job, result: Result) -> Scenario:
    if not scenario.get("ini_files"):
        return scenario
    folder = job.out / scenario["name"] / "input"
    games = Games(job.binaries, job.builds, job.timeout, job.env)
    observed: dict[str, int] = {}
    problems: list[str] = []
    for case in CASES:
        observed[case.name], found = run_case(games, case, folder)
        problems += found
    for listing in (PAST_THE_END, QUOTED_EMPTY):
        _, found = files.run_case(listing, job.binaries, folder, job.timeout, job.env)
        problems += found
    result["ini_files"] = observed
    if problems:
        raise RuntimeError("ini files: " + "; ".join(problems))
    return scenario
