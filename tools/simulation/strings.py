"""Language packs, collation, search, text cursor, filters, currencies and formatted
strings (#1396).

`cargo test` has no ICU and no other scenario prints an order, a search or a cursor
position, so `strings-console.cpp`, linked into both games, calls the functions of
`string_func.h`, `string_base.h`, `stringfilter_type.h`, `language.h` and `currency.h` in
every language and prints what they give. Damaged packs beside the games' own show which
files the list leaves out and which `ReadLanguagePack` refuses.

No other scenario prints most formatted text either. The console formats every string of
every language with parameters it learns from the types the formatter leaves in them, then
crafted texts, numbers and units, and, in a saved game, the names of its objects.
"""

import re
from collections import Counter
from pathlib import Path

from . import core
from .console_adapter import console_adapter

NAME = "strings-languages"


class Scenario(core.Scenario, total=False):
    strings: bool
    # The folder of damaged packs a preparation game also finds.
    damaged_packs: str


Run = core.Run

# Where the header of `language.h` holds the fields the damaged packs change.
VERSION, ISOCODE, OFFSETS, NEWGRFLANGID = 4, 72, 88, 182
HEADER_SIZE = 572
LAST_TAB = OFFSETS + 31 * 2
# Personal folders of the two builds, below the run's home.
PERSONAL = (".openttd", ".openttd-rust")
UNREADABLE = ("header-cut-short.lng", "wrong-version.lng")
REFUSED = ("xa_XA", "xb_XB", "xc_XC")
LISTING = re.compile(
    r"([^/\s]+\.lng)( is not a valid language file|'s language ID is already known)"
)
# What the original must show, so that the scenario cannot go blind.
REQUIRED = {
    "language de_DE ": 1,
    "read ar_EG ar_EG 1 ": 1,
    "case ": 50,
    "gender ": 50,
    "order tr_TR ": 40,
    "cursor th_TH ": 40,
    "filter zh_TW ": 52,
    "valid ": 6,
    "unknown-language true": 1,
    "allowed ": 7,
    "new-year 2002 8 2 true": 1,
    "new-year 2001 8 8 false": 1,
    "news ": 1,
    "text ": 14000,
    "formatted zh_TW ": 70,
    "cargoes ": 60,
    "crafted ": 100,
    "plural ": 15,
    "number currency ": 92,
    "number time ": 16,
    "speed ": 40,
    "cargo ": 30,
    "generated ": 180,
    "accepted ": 4,
    "complete": 1,
    **{f"refused {iso} true": 1 for iso in REFUSED},
}


# The objects whose names the saved game must show, in each language and before and after the
# custom names.
NAMED = (
    "company",
    "company-number",
    "president",
    "town",
    "station",
    "waypoint",
    "vehicle",
    "group",
    "engine",
    "industry",
    "sign",
    "depot",
)
REQUIRED_NAMES = {
    "made others true true true true true": 1,
    "complete": 1,
    **{
        f"name {iso}{custom}{cached} {kind} ": 1
        for iso in ("en_GB", "pl_PL")
        for custom in ("", "-custom")
        for cached in ("", "-cached")
        for kind in NAMED
    },
}
SAVE = core.ROOT / "migration/saves/padhattan-ridge-2000.sav"


def scenarios(_soak: bool) -> list[Scenario]:
    # The game after the capture only shows that a start still reaches one.
    return [
        {
            "name": NAME,
            "kind": "generate",
            "seed": 1396,
            "map_log2": 6,
            "ticks": 200,
            "land_generator": 0,
            "short_checkpoint": True,
            "prepare_only": True,
            "strings": True,
        }
    ]


def adapter(build: Path, folder: Path, env: dict[str, str]) -> Path:
    return console_adapter(
        build,
        folder,
        env,
        core.ROOT / "tools/simulation/strings-console.cpp",
        "strings",
        native_test_support=True,
    )


def damaged(pack: bytes) -> dict[str, bytes]:
    """Damaged copies of a pack: two whose header the list refuses, and three that it
    takes, each with an ID and a code no pack uses."""

    def renamed(number: int) -> bytearray:
        copy = bytearray(pack)
        copy[ISOCODE : ISOCODE + 5] = REFUSED[number].encode()
        copy[NEWGRFLANGID] = 0x70 + number
        return copy

    version = bytearray(pack)
    version[VERSION] ^= 1
    tab = renamed(1)
    tab[LAST_TAB : LAST_TAB + 2] = (2049).to_bytes(2, "little")
    packs = (pack[: HEADER_SIZE - 1], version)
    return {
        **dict(zip(UNREADABLE, map(bytes, packs), strict=True)),
        "no-text.lng": bytes(renamed(0)[:HEADER_SIZE]),
        "tab-too-long.lng": bytes(tab),
        "text-past-the-end.lng": bytes(renamed(2)[: len(pack) // 2]),
    }


def install(scenario: Scenario, run_dir: Path) -> None:
    if source := scenario.get("damaged_packs"):
        for name in PERSONAL:
            folder = run_dir / name / "lang"
            folder.mkdir(parents=True)
            for pack in Path(source).iterdir():
                (folder / pack.name).write_bytes(pack.read_bytes())


def game_args(scenario: Scenario) -> list[str]:
    return ["-d", "misc=3"] if "damaged_packs" in scenario else []


def observations(run: Run) -> tuple[list[str], list[str]]:
    """The console's lines, and the files the list leaves out, whose order is each
    directory's own."""
    lines = [
        line.removeprefix("STRINGS ")
        for line in run["log"]
        if line.startswith("STRINGS ")
    ]
    left_out = sorted(
        "".join(found) for found in LISTING.findall("\n".join(run["log"]))
    )
    return lines, left_out


def lacking(lines: list[str], required: dict[str, int]) -> list[str]:
    """The starts of lines of which there are fewer than `required` says."""
    count = Counter(
        prefix for prefix in required for line in lines if line.startswith(prefix)
    )
    return [prefix for prefix, least in required.items() if count[prefix] < least]


def blind_spots(lines: list[str], left_out: list[str]) -> list[str]:
    """What the original's observations lack."""
    missing = lacking(lines, REQUIRED)
    missing += [
        name
        for name in UNREADABLE
        if f"{name} is not a valid language file" not in left_out
    ]
    return missing


def prepare(scenario: Scenario, job: core.Job, result: core.Result) -> Scenario:
    folder = job.out / scenario["name"] / "input"
    packs = folder / "packs"
    packs.mkdir(parents=True)
    english = job.builds["reference"] / "lang/english.lng"
    for name, contents in damaged(english.read_bytes()).items():
        (packs / name).write_bytes(contents)
    executables = job.prepared_console("strings", adapter, folder)
    captures = job.capture_pair(
        {**scenario, "damaged_packs": str(packs), "console": ["strings_scenario"]},
        executables,
        folder,
    )
    if any(run["exit"] for run in captures.values()):
        exits = {role: run["exit"] for role, run in captures.items()}
        raise RuntimeError(f"strings: exits {exits}")
    original, port = (observations(captures[role]) for role in core.ROLES)
    if missing := blind_spots(*original):
        raise RuntimeError(f"strings: the original did not show {missing}")
    for ours, theirs in zip(original, port, strict=True):
        if ours != theirs:
            raise RuntimeError(
                f"strings: the games differ: {core.first_difference(ours, theirs)}"
            )
    core.findings(result)["strings_lines"] = len(original[0])
    core.findings(result)["strings_names"] = len(names(scenario, job, executables))
    return scenario


def names(scenario: Scenario, job: core.Job, executables: dict[str, Path]) -> list[str]:
    """The names of a saved game's objects, which both games must print alike."""
    folder = job.out / scenario["name"] / "names"
    source, _ = core.normalize(SAVE, folder / "normalized")
    capture: Scenario = {
        **scenario,
        "kind": "save",
        "save": str(source),
        "ticks": 1,
        "console": ["strings_scenario names"],
    }
    captures = job.capture_pair(capture, executables, folder)
    original, port = (observations(captures[role])[0] for role in core.ROLES)
    if missing := lacking(original, REQUIRED_NAMES):
        raise RuntimeError(f"strings: the original did not name {missing}")
    if original != port:
        raise RuntimeError(
            f"strings: the names differ: {core.first_difference(original, port)}"
        )
    return original
