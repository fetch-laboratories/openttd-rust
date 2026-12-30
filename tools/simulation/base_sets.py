"""Base sets that both games read, compare and choose between (#1394).

Every other run uses the one complete set of each kind that a build brings along. Each case
here is a folder of made-up sets and one start of both games, whose output must match. Most
start with `-h`, which scans for the sets, logs why it refuses or replaces one, and lists the
rest; it ends before any set is used. The others use a set with a wrong or missing file, which
the game reports before it goes on to the title screen.
"""

import hashlib
import re
from collections.abc import Iterable, Mapping
from dataclasses import dataclass
from pathlib import Path

from . import core, files

NAME = "base-sets"
GRAPHICS = ("base", "logos", "arctic", "tropical", "toyland", "extra")
SONGS = (
    "theme",
    *(f"{group}_{i}" for group in ("old", "new", "ezy") for i in range(10)),
)
SOUNDS = ("samples",)
DEBUG = ("-d", "misc=9,grf=1")
WRONG = "0" * 32


class Scenario(core.Scenario):
    base_sets: bool


class Result(core.Result, total=False):
    """The number of lines each case's original printed."""

    base_sets: dict[str, int]


def md5(contents: bytes) -> str:
    return hashlib.md5(contents, usedforsecurity=False).hexdigest()


# What every file of a set holds here where its contents do not matter.
DATA = b"some data"


def base_set(
    entries: Iterable[str], name: str, shortname: str, /, **changes: str | None
) -> bytes:
    """The text of a set whose every file is `file` with the checksum `checksum`. Any other
    keyword replaces a line of its metadata, or leaves it out where it is None."""
    file = changes.pop("file", "data")
    checksum = changes.pop("checksum", md5(DATA))
    values = {
        "name": name,
        "shortname": shortname,
        "version": "1",
        "description": "A set",
        "palette": "DOS",
        **changes,
    }
    lines = [
        "[metadata]",
        *(f"{key} = {value}" for key, value in values.items() if value is not None),
        "[files]",
        *(f"{entry} = {file}" for entry in entries),
        "[md5s]",
        f"{file} = {checksum}",
        "[origin]",
        "default = Look elsewhere",
    ]
    return "\n".join(lines).encode() + b"\n"


def sounds(name: str, shortname: str, /, **changes: str | None) -> bytes:
    return base_set(SOUNDS, name, shortname, **changes)


def graphics(name: str, shortname: str, /, **changes: str | None) -> bytes:
    return base_set(GRAPHICS, name, shortname, **changes)


def loose(sets: Mapping[str, bytes]) -> dict[str, bytes]:
    """The sets as files of the working directory's folder, beside the file they name."""
    return {"work/baseset/data": DATA} | {
        f"work/baseset/{name}": contents for name, contents in sets.items()
    }


def in_tar(*sets: bytes) -> dict[str, bytes]:
    """Sounds sets in one tar, whose members the game reads in the order of their names."""
    members = [files.member("data", DATA)]
    members += [files.member(f"{i}.obs", contents) for i, contents in enumerate(sets)]
    return {"work/baseset/sets.tar": b"".join(members)}


def cat(*songs: tuple[bytes, bytes]) -> bytes:
    """A CAT file of songs, each a name and its data."""
    start = 8 * len(songs)
    table, entries = b"", b""
    for name, data in songs:
        table += start.to_bytes(4, "little") + len(data).to_bytes(4, "little")
        entries += bytes([len(name)]) + name + data
        start = 8 * len(songs) + len(entries)
    return table + entries


SONG_FILES = cat((b"First song", b""), (b"Second \xff song", b""))


def music(name: str, shortname: str, songs: Mapping[str, str], more: str) -> bytes:
    """A music set with the files of `songs` and none for its other entries."""
    text = base_set((), name, shortname).decode()
    listed = "\n".join(
        f"{song} = {songs[song]}" if song in songs else song for song in SONGS
    )
    sums = "\n".join(f"{file} = {WRONG}" for file in sorted(set(songs.values())))
    text = text.replace("[files]\n", f"[files]\n{listed}\n")
    return text.replace("[md5s]\n", f"[md5s]\n{sums}\n").encode() + more.encode()


# A GRF of container version 2: its checksum ends with its data section.
SECTION = bytes(2) + b"GRF\x82\r\n\x1a\n" + (4).to_bytes(4, "little") + b"data"
CONTAINER = SECTION + b"and sprites"
# One whose data section claims more than a GiB, which the game does not believe.
HUGE = SECTION[:10] + (1 << 30).to_bytes(4, "little") + b"data"

FIELDS = ("name", "description", "shortname", "version")
LISTED = tuple(
    files.Case(name, expects, contents, env=files.HOME, args=DEBUG)
    for name, expects, contents in (
        (
            "complete",
            (
                "Adding Pictures ([1]) as base graphics set",
                "Adding Noises ([1, 20, 3]) as base sounds set",
                "Adding Tunes ([1]) as base music set",
                "            Noises: In short",
            ),
            loose(
                {
                    "a.obg": graphics("Pictures", "PICT", blitter="32bpp"),
                    "b.obs": sounds(
                        "Noises",
                        "NOIS",
                        version="1.20.3",
                        description="In full\ndescription.de = Kurz\ndescription. = In short\ndescription.de = Knapp",
                        url="https://example.invalid",
                    ),
                    "c.obm": base_set((), "Tunes", "TUNE").replace(
                        b"[files]\n", b"[files]\n" + "\n".join(SONGS).encode() + b"\n"
                    ),
                }
            ),
        ),
        (
            "checksums",
            (
                "MD5 checksum mismatch for: data",
                "File is missing: none",
                "md5s.data is malformed: 12",
                "(1 corrupt file)",
                "(6 corrupt files)",
                "(unusable: 1 missing file)",
                "(unusable: 6 missing files)",
                "origin.data field missing",
            ),
            loose(
                {
                    f"{shortname}{kind}.obs": sounds(
                        f"{shortname} {kind}", shortname, **change
                    )
                    for shortname, kind, change in (
                        ("WRNG", "wrong", {"checksum": WRONG}),
                        ("TTDO", "wrong", {"checksum": WRONG}),
                        ("NONE", "missing", {"file": "none"}),
                        ("TTDW", "missing", {"file": "none"}),
                        ("MALF", "malformed", {"checksum": "12"}),
                        ("TTDD", "malformed", {"checksum": "12"}),
                    )
                }
                | {
                    "wrong.obg": graphics("Wrong", "GWRG", checksum=WRONG),
                    "missing.obg": graphics("Missing", "GMIS", file="none"),
                    "origin.obs": sounds("No origin", "NORG").replace(
                        b"default", b"other"
                    ),
                    "no-sum.obs": sounds("No sum", "NSUM").replace(
                        b"data = ", b"other = "
                    ),
                }
            ),
        ),
        (
            "missing-fields",
            tuple(f"metadata.{field} field missing." for field in (*FIELDS, "palette"))
            + (
                "files.base field missing",
                "files.samples field missing",
                "Is the file readable for the user running OpenTTD?",
            ),
            loose(
                {
                    f"{field}{kind}.obs": sounds("Fields", "FLDS", **{field: value})
                    for field in FIELDS
                    for kind, value in (("-absent", None), ("-empty", ""))
                }
                | {
                    "palette.obg": graphics("Fields", "FLDS", palette=None),
                    # No value means that there is no such file, but not in a graphics set.
                    "no-value.obg": graphics("No value", "NVAL").replace(
                        b"base = data", b"base"
                    ),
                    "no-value.obs": sounds("No value", "NVAL").replace(
                        b"samples = data", b"samples"
                    ),
                    "no-files.obs": sounds("No files", "NFIL").replace(
                        b"samples", b"other"
                    ),
                    "nothing.obs": b"",
                }
            ),
        ),
        (
            "versions",
            tuple(
                f"metadata.version field is invalid: {version}"
                for version in ("1.", ".1", "x", "1..2", "4294967296", "1,2", "-1")
            )
            + ("Adding Last ([4294967295, 0]) as base sounds set",),
            loose(
                {
                    f"{i}.obs": sounds("Versions", "VERS", version=version)
                    for i, version in enumerate(
                        ("1.", ".1", "x", "1..2", "4294967296", "1,2", "-1")
                    )
                }
                | {"last.obs": sounds("Last", "LAST", version="4294967295.0")}
            ),
        ),
        (
            "two-versions",
            (
                "Removing Up (1.9) as base sounds set (duplicate, lower version)",
                "Adding Up (1.10) as base sounds set",
                "Not adding Down (1.9) as base sounds set (duplicate, lower version)",
                "Not adding Same (1) as base sounds set (duplicate, lower version)",
                "Not adding New name (1) as base sounds set (duplicate, lower version)",
                "Removing Old name (1) as base sounds set (duplicate, lower version)",
            ),
            in_tar(
                sounds("Up", "UPUP", version="1.9"),
                sounds("Up", "UPUP", version="1.10"),
                sounds("Down", "DOWN", version="1.10"),
                sounds("Down", "DOWN", version="1.9"),
                sounds("Same", "SAME"),
                sounds("Same", "OTHR"),
                sounds("Short", "ABCD"),
                sounds("New name", "ABCDEF"),
                sounds("Old name", "EFGH"),
                sounds("Newer name", "EFGH", version="2"),
            ),
        ),
        (
            "valid-files-first",
            (
                "Not adding Good (2) as base sounds set (duplicate, fewer valid files)",
                "Removing Bad (2) as base sounds set (duplicate, fewer valid files)",
                "Adding Bad (1) as base sounds set",
            ),
            in_tar(
                sounds("Good", "GOOD"),
                sounds("Good", "GOOD", version="2", checksum=WRONG),
                sounds("Bad", "BADB", version="2", checksum=WRONG),
                sounds("Bad", "BADB"),
            ),
        ),
        (
            "wide-names",
            (
                "            \u4e2d\u6587\u97f3: A set",
                "A name of more than 18 columns: A set",
            ),
            loose(
                {
                    "wide.obs": sounds("\u4e2d\u6587\u97f3", "WIDE"),
                    "accents.obs": sounds("\u00c9t\u00e9", "ETEE"),
                    "long.obs": sounds("A name of more than 18 columns", "LONG"),
                }
            ),
        ),
        (
            "container-version-2",
            (
                "Adding Section ([1]) as base graphics set",
                "Adding Whole ([1]) as base graphics set",
                "MD5 checksum mismatch for: container",
                "Unexpectedly large offset for NewGRF",
            ),
            {
                "work/baseset/container": CONTAINER,
                "work/baseset/huge": HUGE,
                "work/baseset/section.obg": graphics(
                    "Section", "SECT", file="container", checksum=md5(SECTION)
                ),
                "work/baseset/whole.obg": graphics(
                    "Whole", "WHOL", file="container", checksum=md5(CONTAINER)
                ),
                "work/baseset/huge.obg": graphics(
                    "Huge", "HUGE", file="huge", checksum=md5(HUGE)
                ),
                # Only a graphics set looks for the section.
                "work/baseset/sounds.obs": sounds(
                    "Sounds", "SNDS", file="container", checksum=md5(CONTAINER)
                ),
            },
        ),
        (
            "songs",
            (
                "Invalid base music set song index: songs/gm.cat/one",
                "Base music set song missing from CAT file: songs/gm.cat/2",
                "Base music set song name missing: songs/b.mid",
                "Adding Songs ([1]) as base music set",
            ),
            {
                "work/gm/songs/gm.cat": SONG_FILES,
                "work/gm/songs/a.mid": DATA,
                "work/gm/songs/b.mid": DATA,
                "work/gm/songs/named.obm": music(
                    "Songs",
                    "SONG",
                    {
                        "theme": "a.mid",
                        "old_0": "gm.cat",
                        "old_1": "gm.cat",
                        "new_3": "gm.cat",
                        "ezy_9": "none.mid",
                    },
                    "[catindex]\nold_0 = 1\nold_1 = 2\nnew_3 = one\n"
                    "[names]\na.mid = Theme\n[timingtrim]\na.mid = 1:2\n",
                ),
                "work/gm/songs/unnamed.obm": music(
                    "Unnamed",
                    "UNNM",
                    {"old_0": "a.mid", "old_1": "b.mid"},
                    "[names]\na.mid = A\n",
                ),
            },
        ),
    )
)


@dataclass(frozen=True)
class Used:
    """A start that uses the set `name` of the user's own folder."""

    name: str
    option: str
    files: Mapping[str, bytes]
    expects: tuple[str, ...]
    # The files of the graphics set each build brings along are added to the folder.
    copies_graphics: bool = False


USED = (
    Used(
        "corrupt sounds",
        "-S",
        {"data": DATA, "a.obs": sounds("corrupt sounds", "CRPT", checksum=WRONG)},
        (
            "Trying to load sound set 'corrupt sounds', but it is incomplete.",
            "\tdata is corrupt (Look elsewhere)",
        ),
    ),
    Used(
        "missing sounds",
        "-S",
        {"a.obs": sounds("missing sounds", "MISS", file="none")},
        ("\tnone is missing (Look elsewhere)",),
    ),
    Used(
        "corrupt graphics",
        "-I",
        {},
        (
            "Trying to load graphics set 'corrupt graphics', but it is incomplete.",
            " is corrupt (",
        ),
        copies_graphics=True,
    ),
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
            "prepare_only": True,
            "base_sets": True,
        }
    ]


def copy_graphics(build: Path, name: str, shortname: str) -> dict[str, bytes]:
    """The files of the build's graphics set, under another name."""
    listing = next(iter(sorted((build / "baseset/opengfx").glob("*.obg"))))
    text = listing.read_text(encoding="utf-8")
    text = re.sub(r"(?m)^name\s*=.*$", f"name = {name}", text, count=1)
    text = re.sub(r"(?m)^shortname\s*=.*$", f"shortname = {shortname}", text, count=1)
    return {path.name: path.read_bytes() for path in listing.parent.glob("*.grf")} | {
        "copy.obg": text.encode()
    }


def corrupt_graphics(build: Path) -> dict[str, bytes]:
    """A copy of the build's graphics set with one checksum changed."""
    copy = copy_graphics(build, "corrupt graphics", "CGFX")
    text = copy["copy.obg"].decode()
    text = re.sub(
        r"(?m)^(\S+\.grf\s*=\s*)[0-9a-fA-F]{32}", rf"\g<1>{WRONG}", text, count=1
    )
    return copy | {"copy.obg": text.encode()}


def use(case: Used, role: str, folder: Path, job: core.Job) -> tuple[int, list[str]]:
    """Reach the title screen with the case's set: the exit, and what the game reports, in
    which the folders and the time of a debug line are left out."""
    run = folder / case.name.replace(" ", "-") / role
    binary = job.binaries[role]
    game = files.personal_name(run, binary, job.timeout, job.env)
    contents = dict(case.files)
    if case.copies_graphics:
        contents |= corrupt_graphics(job.builds[role])
    tree = {f"home/.{game}/baseset/{name}": data for name, data in contents.items()}
    files.lay_out(files.Case(case.name, (), tree), run, binary, game)
    completed = core.run_own_game(
        [
            str(binary),
            *("-c", str(run / "openttd.cfg"), "-snull", "-mnull", "-vnull:ticks=1"),
            *(case.option, case.name),
        ],
        run,
        cwd=job.builds[role],
        env=job.env
        | {
            "HOME": str(run / "home"),
            "XDG_DATA_HOME": str(run / "data"),
            "XDG_CONFIG_HOME": str(run / "config"),
        },
        timeout=job.timeout,
    )
    output = completed.stderr.decode(errors="surrogateescape")
    output = output.replace(str(run), "<RUN>").replace(f"/.{game}/", "/.openttd/")
    return completed.returncode, files.kept(output.splitlines())


def use_case(case: Used, folder: Path, job: core.Job) -> tuple[int, list[str]]:
    """Both games on one set: the lines of the original, and every departure."""
    reference, candidate = (use(case, role, folder, job) for role in core.ROLES)
    problems = [
        f"{case.name}: the original did not print {text!r}"
        for text in case.expects
        if not any(text in line for line in reference[1])
    ]
    if reference[0] != candidate[0]:
        problems.append(f"{case.name}: exits {reference[0]} and {candidate[0]}")
    if reference[1] != candidate[1]:
        difference = core.first_difference(reference[1], candidate[1])
        problems.append(f"{case.name}: output differs: {difference}")
    return len(reference[1]), problems


def prepare(scenario: Scenario, job: core.Job, result: Result) -> Scenario:
    if not scenario.get("base_sets"):
        return scenario
    folder = job.out / scenario["name"] / "input"
    observed: dict[str, int] = {}
    problems: list[str] = []
    for case in LISTED:
        observed[case.name], found = files.run_case(
            case, job.binaries, folder, job.timeout, job.env
        )
        problems += found
    for used in USED:
        observed[used.name], found = use_case(used, folder, job)
        problems += found
    result["base_sets"] = observed
    if problems:
        raise RuntimeError("base sets: " + "; ".join(problems))
    return scenario
