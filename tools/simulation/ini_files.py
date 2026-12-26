"""Configuration files that both games read and write back, compared as bytes (#1394, #1321).

Each case here is a folder of made-up files that each game gets in its own place: a start
reaches the title screen, ends after a tick and saves every configuration file as it does so,
and a second start reads what the first wrote. The cases hold files of every older version,
damaged and missing ones, and ones that cannot be written. A case with a console is a
dedicated server instead, which reads its files again when it starts another game, and logs
every critical error then. A last case ends a file inside a tar without a newline.
"""

import hashlib
import re
import stat
import subprocess
from collections.abc import Mapping
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass, field
from pathlib import Path

from . import base_sets, core, files
from .console import DATE
from .newgrf_loading import grf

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
REVISION = re.compile(r"^(OpenTTD Game Console Revision 7 - ).*$")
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
    # Folders beside the files, the rights of files, and files that are links to another.
    folders: tuple[str, ...] = ()
    modes: Mapping[str, int] = field(default_factory=dict)
    links: Mapping[str, str] = field(default_factory=dict)
    # What a dedicated server reads from its console, and what the original must log there.
    console: tuple[str, ...] = ()
    logs: tuple[str, ...] = ()
    # Whether there is a second graphics set: the build's, under another name.
    second_set: bool = False
    # The second start reads what the first wrote.
    starts: int = 2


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


def versioned(contents: bytes, version: str) -> bytes:
    return contents + f"[version]\nini_version = {version}\n".encode()


# One item for each conversion of an older version, and for each part that a save removes.
OLD_ITEMS = (
    b"[patches]\nmax_loan = 1\n[yapf]\nb = 2\n[gameopt]\nunits = metric\n"
    b"[linkgraph]\nrecalc_interval = 9\nrecalc_time = 40\n"
    b"[network]\nserver_advertise = true\nuse_relay_service = never\n"
    b"client_name = Generic\nserver_password = generic\n"
    b"[gui]\nautosave = quarterly\nright_mouse_wnd_close = true\n"
    b"[game_creation]\ngeneration_seed = 1\nmap_x = 7\ngeneration_seed = 2\n"
    b"[server_bind_addresses]\n127.0.0.1\n[servers]\ngeneric.invalid:3979\n"
    b"[bans]\n192.0.2.1\n[server_authorized_keys]\nAA11\n"
)
# Their new names, which a conversion must leave alone.
NEW_ITEMS = (
    b"[network]\nserver_advertise = true\nserver_game_type = invite-only\n"
    b"[gui]\nautosave = quarterly\nautosave_interval = 7\n"
    b"right_mouse_wnd_close = true\nright_click_wnd_close = sticky\n"
)
PRIVATE = (
    b"[private]\n[network]\nclient_name = Private\nserver_name = Private too\n"
    b"use_relay_service = ask\n[servers]\nprivate.invalid:3979\n[bans]\n192.0.2.3\n"
)
SECRETS = b"[secrets]\n[network]\nserver_password = secret\nrcon_password = too\n"
FAVOURITES = b"[fav_stations]\n01020304|5\n[badges_trains]\npower = ?!2\n"
FULL = {
    "openttd.cfg": versioned(b"[gui]\nautosave_interval = 11\n", "7"),
    "private.cfg": versioned(PRIVATE, "7"),
    "secrets.cfg": versioned(SECRETS, "7"),
    "favs.cfg": versioned(FAVOURITES, "7"),
}


def older(
    name: str, version: str, *expects: tuple[str, bytes], items: bytes = OLD_ITEMS
) -> Case:
    """A file of a version, beside a private and a secrets file that differ from it."""
    contents = FULL | {"openttd.cfg": versioned(items, version)}
    return Case(f"version-{name}", contents, expects, starts=1)


SEED = ("openttd.cfg", b"\ngeneration_seed = 1\n")
MADE_PRIVATE = ("private.cfg", b"\nclient_name = Private\n")
MADE_GENERIC = ("private.cfg", b"\nclient_name = Generic\n")
CLOSES = ("openttd.cfg", b"\nright_click_wnd_close = yes\n")
SAVES = ("openttd.cfg", b"\nautosave_interval = 30\n")
NEVER = ("private.cfg", b"\nuse_relay_service = never\n")
SECONDS = ("openttd.cfg", b"\nrecalc_interval = 18\nrecalc_time = 80\n")
PUBLIC = ("openttd.cfg", b"\nserver_game_type = public\n")
VERSIONS = (
    older("0", "0", MADE_GENERIC, PUBLIC, SECONDS, NEVER, SAVES, CLOSES),
    older("1", "1", MADE_PRIVATE, PUBLIC, SECONDS, NEVER, SAVES, CLOSES),
    older("2", "2", MADE_PRIVATE, SECONDS, NEVER, SAVES, CLOSES),
    older("3", "3", MADE_PRIVATE, NEVER, SAVES, CLOSES),
    older("4", "4", MADE_PRIVATE, SAVES, CLOSES),
    older("5", "5", MADE_PRIVATE, CLOSES),
    older("6", "6", MADE_PRIVATE),
    older("7", "7", MADE_PRIVATE, SEED),
    older("later", "8", MADE_PRIVATE, SEED),
    older("then-letters", "7x", MADE_PRIVATE, SEED),
    older("letters", "x", MADE_GENERIC),
    older("signed", "-1", MADE_GENERIC),
    older("positive", "+7", MADE_GENERIC),
    older("too-large", "99999999999", MADE_GENERIC),
    older("empty", "", MADE_GENERIC),
    # The defaults of the link graph are multiplied too.
    older("defaults", "1", ("openttd.cfg", b"\nrecalc_interval = 16\n"), items=b""),
    *(
        older(
            f"new-names-{version}",
            str(version),
            ("openttd.cfg", b"\nserver_game_type = invite-only\n"),
            ("openttd.cfg", b"\nautosave_interval = 7\n"),
            ("openttd.cfg", b"\nright_click_wnd_close = sticky\n"),
            items=NEW_ITEMS,
        )
        for version in range(6)
    ),
)


def old_words(
    autosave: tuple[str, int], relay: tuple[str, str], boolean: tuple[str, str]
) -> Case:
    """The words of the old settings, each with what the original makes of it."""
    (autosave_word, interval), (relay_word, taken) = autosave, relay
    boolean_word, game_type = boolean
    items = (
        f"[network]\nserver_advertise = {boolean_word}\nuse_relay_service = {relay_word}\n"
        f"[gui]\nautosave = {autosave_word}\nright_mouse_wnd_close = {boolean_word}\n"
    )
    closes = "yes" if game_type == "public" else "no"
    return older(
        f"words-{autosave_word}".replace(" ", "-"),
        "1",
        ("openttd.cfg", f"\nautosave_interval = {interval}\n".encode()),
        ("openttd.cfg", f"\nserver_game_type = {game_type}\n".encode()),
        ("openttd.cfg", f"\nright_click_wnd_close = {closes}\n".encode()),
        ("private.cfg", f"\nuse_relay_service = {taken}\n".encode()),
        items=items.encode(),
    )


# A bad word leaves what the setting has: the default, or the private file's `ask`.
WORDS = (
    old_words(("off", 0), ("never", "never"), ("true", "public")),
    old_words(("monthly", 10), ("ask", "ask"), ("false", "local")),
    old_words(("quarterly", 30), ("allow", "allow"), ("on", "public")),
    old_words(("half year", 60), ("Never", "ask"), ("off", "local")),
    old_words(("yearly", 120), ("", "ask"), ("1", "public")),
    old_words(("weekly", 10), ("0", "ask"), ("0", "local")),
    # A number stands for the word at its place.
    old_words(("4", 120), ("often", "ask"), ("True", "local")),
    old_words(("5", 10), ("never", "never"), ("2", "local")),
)

# The 18 numbers of the old difficulty; the fifth is the maximum loan in thousands.
DIFFICULTY = "2,1,3,2,400,3,1,2,0,2,3,2,1,1,0,1,1,2"
OTHER_ROWS = (
    b"currency = USD\nunits = metric\ntown_name = french\nlandscape = arctic\n"
    b"snow_line_height = 56\nroad_side = left\n"
)
OWN_GROUPS = (
    b"[locale]\ncurrency = CHF\n[game_creation]\ntown_name = german\n"
    b"landscape = tropic\nsnow_line_height = 5\n[vehicle]\nroad_side = right\n"
)
MAX_LOAN = b"\nmax_loan = %d\n"


def game_options(name: str, version: str, rows: bytes, *expects: bytes) -> Case:
    contents = versioned(rows, version)
    return Case(
        f"gameopt-{name}-{version}",
        {"openttd.cfg": contents},
        tuple(("openttd.cfg", text) for text in expects),
        starts=1,
    )


GAME_OPTIONS = tuple(
    case
    for version in ("0", "7")
    for case in (
        game_options(
            "difficulty",
            version,
            f"[difficulty]\nmax_loan = 100000\n[gameopt]\ndiff_custom = {DIFFICULTY}\n".encode(),
            MAX_LOAN % 400000,
        ),
        game_options(
            "zeros",
            version,
            b"[difficulty]\nmax_loan = 100000\n[gameopt]\ndiff_custom = "
            + b",".join([b"0"] * 18)
            + b"\n",
            MAX_LOAN % 100000,
        ),
        # A list of another length is an error, which the title screen queues.
        game_options(
            "short",
            version,
            b"[difficulty]\nmax_loan = 100000\n[gameopt]\ndiff_custom = 1,2,3\n",
            MAX_LOAN % 100000,
        ),
        game_options("rows", version, b"[gameopt]\n" + OTHER_ROWS),
        game_options("own-groups", version, OWN_GROUPS + b"[gameopt]\n" + OTHER_ROWS),
        # Only the original land generator takes no custom sea level.
        game_options(
            "sea-level",
            version,
            b"[game_creation]\nland_generator = 0\n"
            b"[difficulty]\nquantity_sea_lakes = 4\n",
            b"\nquantity_sea_lakes = 1\n",
        ),
    )
)


def without(name: str) -> dict[str, bytes]:
    return {file: contents for file, contents in FULL.items() if file != name}


CUT = b"[gui]\nautosave_interval = 11\n[network]\nserver_po"
DAMAGED = (
    # The private and the secret settings go with the version of the missing file.
    Case(
        "missing-openttd",
        without("openttd.cfg"),
        (("private.cfg", b"\nclient_name = \n"), ("secrets.cfg", b"_password = \n")),
    ),
    *(
        Case(
            f"missing-{name}", without(f"{name}.cfg"), ((f"{name}.cfg", b"[version]"),)
        )
        for name in ("private", "secrets", "favs")
    ),
    *(
        Case(
            f"cut-{name}",
            FULL | {f"{name}.cfg": FULL[f"{name}.cfg"][:length]},
            ((f"{name}.cfg", b"[version]"),),
        )
        for name, length in (("private", 40), ("secrets", 33), ("favs", 25))
    ),
    Case("cut-openttd", FULL | {"openttd.cfg": CUT}, (("openttd.cfg", b"server_po"),)),
    # Without its group a file gets no warning.
    Case(
        "no-warnings",
        FULL
        | {
            "private.cfg": FULL["private.cfg"].removeprefix(b"[private]\n"),
            "secrets.cfg": FULL["secrets.cfg"].removeprefix(b"[secrets]\n"),
        },
        (("private.cfg", b"[network]\nclient_name = Private\n"),),
    ),
    # A save that cannot make one file goes on with the next.
    *(
        Case(
            f"unwritable-{name}",
            FULL,
            (("favs.cfg", b"[version]"),),
            folders=(f"{name}.cfg.new",),
        )
        for name in ("openttd", "private", "secrets", "favs")
    ),
    Case(
        "failed-rename",
        without("private.cfg") | {"private.cfg/inside": b""},
        (("secrets.cfg", b"[version]"),),
        ("private.cfg failed; configuration not saved: ",),
    ),
    # Each save makes new files: rights and links are lost.
    Case(
        "rights-and-links",
        without("private.cfg") | {"elsewhere": FULL["private.cfg"]},
        (MADE_PRIVATE,),
        modes={"secrets.cfg": 0o600},
        links={"private.cfg": "elsewhere"},
    ),
)


OGFX = b"OGFX".hex().upper().encode()
CHOSEN = b"[graphicsset]\nname = OpenGFX\nshortname = " + OGFX + b"\n"


def graphics(name: str, contents: bytes, expected: bytes = CHOSEN) -> Case:
    """A start that finds the build's graphics set through the file, beside a second one."""
    return Case(
        f"graphics-{name}",
        {"openttd.cfg": versioned(contents, "7")},
        (("openttd.cfg", expected),),
        second_set=True,
    )


NEITHER = b"[graphicsset]\nname = Neither\nshortname = " + OGFX + b"\n"
PARAMETERS = b"extra_params = 1, 0\n"
GRAPHICS = (
    # Without a choice the game takes the second set, so each case below shows its choice.
    graphics("none", b"", b"[graphicsset]\nname = Second\n"),
    graphics("old-name", b"[misc]\ngraphicsset = OpenGFX\n"),
    graphics("name", b"[graphicsset]\nname = OpenGFX\n"),
    graphics(
        "both-names",
        b"[misc]\ngraphicsset = Second\n[graphicsset]\nname = OpenGFX\n",
    ),
    graphics("shortname", NEITHER),
    graphics("short-shortname", b"[graphicsset]\nname = OpenGFX\nshortname = 1\n"),
    # The parameters stay only where the extra NewGRF takes those of the version.
    graphics(
        "parameters",
        NEITHER + b"extra_version = 7000\n" + PARAMETERS,
        b"\nextra_params = 1 0\n",
    ),
    graphics(
        "other-version",
        NEITHER + b"extra_version = 1\n" + PARAMETERS,
        CHOSEN + b"[version]\n",
    ),
)


def made_grf(
    identifier: bytes, name: bytes, *actions: bytes, version: int = 8
) -> bytes:
    """A NewGRF that has a name and, with an action, a purpose."""
    action8 = b"\x08" + bytes((version,)) + identifier + name + b"\0Made up\0"
    return grf([action8, *actions], 2)


# To forbid another file is unsafe in a static one.
FORBIDS = b"\x0e\x01NONE"
GRFS = {
    "newgrf/one.grf": made_grf(b"CF01", b"One"),
    "newgrf/two.grf": made_grf(b"CF02", b"Two"),
    "newgrf/two-again.grf": made_grf(b"CF02", b"Two again"),
    "newgrf/unsafe.grf": made_grf(b"CF03", b"Unsafe", FORBIDS),
    "newgrf/system.grf": made_grf(b"\xffF04", b"System"),
    "newgrf/invalid.grf": made_grf(b"CF05", b"Invalid", version=9),
    "newgrf/still.grf": made_grf(b"CF06", b"Still"),
    "newgrf/moved.grf": made_grf(b"CF07", b"Moved"),
}
MANY = {f"newgrf/{i:03}.grf": made_grf(b"M%03d" % i, b"Many") for i in range(257)}


def listed(name: str, checksum: str = "") -> bytes:
    """The item of a file under a name that does not exist."""
    contents = GRFS[f"newgrf/{name}.grf"]
    identifier = contents[contents.index(b"\x08\x08CF") + 2 :][:4].hex().upper()
    checksum = checksum or md5_of_data(contents)
    return f"{identifier}|{checksum}|gone.grf".encode()


def md5_of_data(contents: bytes) -> str:
    """The checksum of a file is over its data section."""
    size = int.from_bytes(contents[10:14], "little")
    return hashlib.md5(contents[: 14 + size]).hexdigest().upper()


SERVER = (
    b"[network]\nreload_cfg = true\nserver_port = 0\nserver_admin_port = 0\n"
    b"[game_creation]\nmap_x = 6\nmap_y = 6\nstarting_year = 1950\ntown_name = english\n"
    b"[difficulty]\nmax_no_competitors = 0\nnumber_towns = 0\nindustry_density = 0\n"
)
BOUND = versioned(PRIVATE + b"[server_bind_addresses]\n127.0.0.1\n127.0.0.2\n", "7")
NEWGRFS = (
    b"[newgrf]\none.grf = 1 2,3\n"
    + listed("two")
    + b" = 4\ntwo-again.grf =\n"
    + listed("moved", "00" * 16)
    + b"\nmissing.grf = 1\n12345678|also-missing.grf =\n12|short.grf =\n"
    b"43463036|not-a-checksum|still.grf = 5 x\n"
    b"unsafe.grf =\nsystem.grf =\ninvalid.grf =\none.grf =\n= 7\n"
    b"[newgrf-static]\nunsafe.grf =\nstill.grf = 6,,7\nabsent-static.grf =\n"
)
GAME_SCRIPT = core.ROOT / "tools/simulation/generation-game/Sleep"
AI_INFO = b"""class Made extends AIInfo {
	function GetAuthor() { return "Made up"; }
	function GetName() { return "MadeAI"; }
	function GetDescription() { return "Made up"; }
	function GetVersion() { return 1; }
	function GetDate() { return "2026-12-26"; }
	function CreateInstance() { return "Made"; }
	function GetShortName() { return "MADE"; }
	function GetAPIVersion() { return "15"; }
	function GetSettings() {
		AddSetting({name = "a", description = "A", min_value = 0, max_value = 9,
			default_value = 1, flags = 0});
	}
}
RegisterAI(Made());
"""
AIS = {
    "ai/made/info.nut": AI_INFO,
    "ai/made/main.nut": b"class Made extends AIController { function Start() {} }\n",
    **{
        f"game/sleep/{name}": (GAME_SCRIPT / name).read_bytes()
        for name in ("info.nut", "main.nut")
    },
}
AI_PLAYERS = (
    b"[ai_players]\nnone = b=2\nMadeAI = a=1\nAbsentAI = a=2\nMadeAI = a=3 a=x\nMadeAI =\n"
    + b"".join(b"MadeAI = a=%d\n" % (i % 10) for i in range(4, 18))
    + b"[game_scripts]\nGenerationSleep = b=2\nnone =\n"
)
# A line may be read before there are commands. The second game reads the files that
# `saveconfig` left.
PLAYED = (
    *(
        "",
        "",
        "banlist",
        "ban 192.0.2.9",
        "banlist",
        "saveconfig",
        "ban 192.0.2.8",
        "newgame",
    ),
    *("", "", "banlist", "unban 192.0.2.3", "unban 1", "unban 9", "banlist"),
    *("setting server_name Renamed", "saveconfig", "exit"),
)
RELOADED = ("", "", "newgame", "", "", "exit")
SERVERS = (
    Case(
        "played",
        FULL
        | {"openttd.cfg": versioned(SERVER + AI_PLAYERS, "7"), "private.cfg": BOUND}
        | AIS,
        (
            ("private.cfg", b"\n[server_bind_addresses]\n127.0.0.1 = \n127.0.0.2 = \n"),
            ("openttd.cfg", b"\n[ai_players]\nnone = \nMadeAI = a=1\nMadeAI = "),
        ),
        ("The AI by the name 'AbsentAI' was no longer found",),
        console=PLAYED,
        logs=("  1) 192.0.2.3", "Unbanned 192.0.2.3.", "Unbanned 192.0.2.9."),
    ),
    Case(
        "newgrfs",
        FULL
        | {"openttd.cfg": versioned(SERVER + NEWGRFS, "7"), "private.cfg": BOUND}
        | GRFS,
        (("openttd.cfg", b"\n[newgrf-static]\n43463036|"),),
        console=RELOADED,
        logs=(
            "'missing.grf': not found",
            "'unsafe.grf': unsafe for static use",
            "'system.grf': system NewGRF",
            "incompatible to this version",
            "duplicate",
            "error in array",
        ),
    ),
    Case(
        "too-many-newgrfs",
        FULL
        | {
            "openttd.cfg": versioned(
                SERVER
                + b"[newgrf]\n"
                + b"".join(b"%03d.grf =\n" % i for i in range(257)),
                "7",
            ),
            "private.cfg": BOUND,
        }
        | MANY,
        (("openttd.cfg", b"|254.grf = \n[version]\n"),),
        console=RELOADED,
        logs=("Too many NewGRFs",),
    ),
)
CASES += (*VERSIONS, *WORDS, *GAME_OPTIONS, *DAMAGED, *GRAPHICS, *SERVERS)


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
    """What one start did: its exit, its reports, the files it leaves with the kind and the
    rights of each, and what a server logged on its console."""

    exit: int
    reports: list[str]
    files: dict[str, bytes]
    kinds: list[str]
    log: list[str]


@dataclass(frozen=True)
class Games:
    """Both games, and how to start them."""

    binaries: dict[str, Path]
    builds: dict[str, Path]
    timeout: int
    env: dict[str, str]


# A start that ends after a tick and saves the configuration.
OPTIONS = ("-snull", "-mnull", "-vnull:ticks=1")
# A server on any free port of this machine, which the cases' own files ask for.
SERVE = ("-snull", "-mnull", "-G", "1321", "-D", "127.0.0.1")
# The lines of the debug output that are compared.
REPORTS = ("ini [", "configuration not saved: ", "was no longer found")


@dataclass(frozen=True)
class Launch:
    """How a start runs: its locale, its options and what a server reads from its console."""

    locale: Mapping[str, str] = field(default_factory=dict)
    options: tuple[str, ...] = OPTIONS
    console: tuple[str, ...] = ()


def start(games: Games, role: str, run: Path, launch: Launch) -> Observation:
    """Reach the title screen, or serve a game that reads a console, with every folder of the
    user's below `run`."""
    environment = {key: value for key, value in games.env.items() if key not in LOCALE}
    environment |= {
        "HOME": str(run),
        "XDG_DATA_HOME": str(run / "data"),
        "XDG_CONFIG_HOME": str(run / "config"),
        **launch.locale,
    }
    completed = subprocess.run(
        [str(games.binaries[role]), "-c", str(run / "openttd.cfg"), *launch.options],
        cwd=games.builds[role],
        env=environment,
        # The server takes a line a tick, also of a pipe that is closed.
        input="".join(f"{line}\n" for line in launch.console).encode(),
        capture_output=True,
        timeout=games.timeout,
        check=False,
    )

    def lines(output: bytes) -> list[str]:
        text = output.decode(errors="surrogateescape").replace(str(run), "<run>")
        return [DATE.sub("", line) for line in text.splitlines()]

    paths = sorted(run.glob("*.cfg*"))
    written = {path.name: shared(path.read_bytes()) for path in paths if path.is_file()}
    kinds = [f"{path.name}: {stat.filemode(path.lstat().st_mode)}" for path in paths]
    reports = [
        line
        for line in lines(completed.stderr)
        if any(report in line for report in REPORTS)
    ]
    log = [REVISION.sub(r"\1<MASKED>", line) for line in lines(completed.stdout)]
    return Observation(
        completed.returncode, reports, written, kinds, log if launch.console else []
    )


def compare(where: str, reference: Observation, candidate: Observation) -> list[str]:
    """Every departure of the candidate in one start."""
    problems: list[str] = []
    if (reference.exit, candidate.exit) != (0, 0):
        problems.append(f"{where}: exits {reference.exit} and {candidate.exit}")
    pairs: list[tuple[str, list[str] | list[bytes], list[str] | list[bytes]]] = [
        ("reports", reference.reports, candidate.reports),
        ("files", reference.kinds, candidate.kinds),
        ("console logs", reference.log, candidate.log),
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


def arrange(case: Case, run: Path, build: Path) -> None:
    """Make the case's files in a game's folder."""
    if case.second_set:
        (run / "baseset").mkdir(parents=True)
        copied = base_sets.copy_graphics(build, "Second", "SGFX")
        for name, contents in copied.items():
            (run / "baseset" / name).write_bytes(contents)
    for name, contents in case.files.items():
        (run / name).parent.mkdir(parents=True, exist_ok=True)
        (run / name).write_bytes(contents)
    for name in case.folders:
        (run / name).mkdir()
    for name, mode in case.modes.items():
        (run / name).chmod(mode)
    for name, target in case.links.items():
        (run / name).symlink_to(target)


def unmet(case: Case, original: Observation) -> list[str]:
    """What the original's first start did not do, though the case is there for it."""
    problems = [
        f"the original's {name} does not hold {text!r}"
        for name, text in case.expects
        if text not in original.files.get(name, b"")
    ]
    for where, texts, lines in (
        ("report", case.reports, original.reports),
        ("log", case.logs, original.log),
    ):
        problems += [
            f"the original did not {where} {text!r}"
            for text in texts
            if not any(text in line for line in lines)
        ]
    return problems


def run_case(games: Games, case: Case, folder: Path) -> tuple[int, list[str]]:
    """The case's starts of both games: the bytes the original wrote, and every departure."""
    problems: list[str] = []
    for role in core.ROLES:
        arrange(case, folder / case.name / role, games.builds[role])
    size = 0
    launch = Launch(case.env, SERVE if case.console else OPTIONS, case.console)
    for number in ("first", "second")[: case.starts]:
        seen = {
            role: start(games, role, folder / case.name / role, launch)
            for role in core.ROLES
        }
        where = f"{case.name}, {number} start"
        problems += compare(where, seen["reference"], seen["candidate"])
        size = sum(map(len, seen["reference"].files.values()))
        if number == "first":
            found = unmet(case, seen["reference"])
            problems += [f"{where}: {problem}" for problem in found]
    return size, problems


def prepare(scenario: Scenario, job: core.Job, result: Result) -> Scenario:
    if not scenario.get("ini_files"):
        return scenario
    folder = job.out / scenario["name"] / "input"
    games = Games(job.binaries, job.builds, job.timeout, job.env)
    observed: dict[str, int] = {}
    problems: list[str] = []
    # A start mostly waits, for the disk and for its next tick.
    with ThreadPoolExecutor() as pool:
        ran = pool.map(lambda case: run_case(games, case, folder), CASES)
        for case, (size, found) in zip(CASES, ran, strict=True):
            observed[case.name] = size
            problems += found
    for listing in (PAST_THE_END, QUOTED_EMPTY):
        _, found = files.run_case(listing, job.binaries, folder, job.timeout, job.env)
        problems += found
    result["ini_files"] = observed
    if problems:
        raise RuntimeError("ini files: " + "; ".join(problems))
    return scenario
