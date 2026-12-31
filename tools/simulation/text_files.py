"""The texts that the `gui-*` scenarios of the text file window open (#1508).

Every line that the games show here is the harness's own. The numbers of the lines matter: a link
stays where it was in the text before, so a text that follows has long lines at those places.
"""

import gzip
import lzma
from collections.abc import Mapping

from . import base_sets, files, newgrf_income

WIDE = " ".join(f"word{number}" for number in range(60))


def filler(what: str, count: int) -> list[str]:
    return [f"Line {number} of {what}, which says little." for number in range(count)]


# Line 4 and those after it hold the links; the next text covers them with its own line 4 to 14.
README = "\n".join(
    (
        "\ufeff# The manual of the harness",
        "",
        "It has headings, links and a line that is wider than the window.",
        "",
        "See [the second part](#the-second-part) or [the third](#third-part-with-signs-35).",
        "Its list [[in brackets](#the-second-part)] and [a missing one](#no-such-part).",
        "",
        "Files: [changes](./changelog.md) and [the text on fonts](./docs/fonts.md#fonts-for-text).",
        "A file with [an anchor that it lacks](./docs/fonts.md#nothing) and [upper case](./docs/FONTS.TXT).",
        "Nothing: [a missing file](./gone.md), [a picture](./picture.png), [above](../README.md).",
        "Among others: [web](https://example.org/), [mail](mailto:nobody), [end](./changelog.md).",
        "",
        WIDE,
        "Not a link: [text] (./changelog.md), [open](./changelog.md and [](#the-second-part).",
        "",
        "Tabs\tand \x01control characters\r",
        *filler("the first part", 40),
        "## The   Second -- Part",
        *filler("the second part", 40),
        "### Third: part, [with signs](./changelog.md) (3.5) -",
        *filler("the third part", 40),
        "#",
        "The last line has no end.",
    )
)

# The window shows 20 versions, and cuts the text two lines before the next one.
CHANGELOG = "\n".join(
    (
        "## Changes",
        "",
        *(
            line
            for version in range(22, 0, -1)
            for line in (
                f"### Version {version}.0, whose heading is as long as the links of the manual",
                "",
                f"- Add: What came with version {version}, in a line that is long enough for a link",
                f"- Fix: What version {version - 1} broke, in another line that is long enough",
                "",
                "",
            )
        ),
    )
)

FONTS = "\n".join(
    (
        "# On fonts",
        "",
        *filler("the introduction", 30),
        "## Fonts for text",
        "",
        "Back to [the changes](./more.md), which [are](./more.txt) elsewhere.",
        *filler("the text", 30),
    )
)

HELP_FILES: Mapping[str, str | bytes] = {
    "README.md": README,
    "changelog.md": CHANGELOG,
    "COPYING.md": "\n".join(
        # No font has the last character, for which the game searches and then warns.
        (
            "A license without headings.",
            "",
            *filler("the license", 10),
            "\U0010fffd",
        )
    ),
    "docs/fonts.md": FONTS,
    # Its links are no links, as it is no Markdown.
    "docs/more.txt": "\n".join(("# No heading", "", "[no link](./fonts.md)")),
    "docs/more.md": "\n".join(("# More", "", "[Fonts](./fonts.md#fonts-for-text)")),
    "docs/FONTS.TXT": "\n".join(("# Loud", "", *filler("the loud text", 5))),
}


def script(name: str) -> dict[str, str | bytes]:
    """An AI that does nothing, in a folder of its own."""
    folder = f"ai/{name.lower()}"
    info = f"""class {name} extends AIInfo {{
	function GetAuthor() {{ return "OpenTTD-Rust"; }}
	function GetName() {{ return "{name}"; }}
	function GetShortName() {{ return "{name[:4].upper()}"; }}
	function GetDescription() {{ return "Has texts to read."; }}
	function GetVersion() {{ return 1; }}
	function GetAPIVersion() {{ return "15"; }}
	function GetDate() {{ return "2026-12-31"; }}
	function CreateInstance() {{ return "{name}AI"; }}
}}
RegisterAI({name}());
"""
    main = f"class {name}AI extends AIController {{ function Start() {{ while (true) this.Sleep(100); }} }}\n"
    return {f"{folder}/info.nut": info, f"{folder}/main.nut": main}


def game_script(name: str) -> dict[str, str | bytes]:
    """A game script that does nothing, with a readme, in a tar. The game finds a member of a tar
    only by the directory that the tar lies in, and a file beside a loose script in any case."""
    made = {
        file.removeprefix("ai/"): text.replace("AIInfo", "GSInfo")
        .replace("AIController", "GSController")
        .replace("RegisterAI", "RegisterGS")
        for file, text in script(name).items()
        if isinstance(text, str)
    }
    made[f"{name.lower()}/readme.txt"] = "\n".join(
        filler("the game script's readme", 30)
    )
    members = (files.member(file, text.encode()) for file, text in made.items())
    return {f"game/{name.lower()}.tar": b"".join(members)}


def pages(what: str) -> bytes:
    """More than the 8 KiB that one step of the decompression gives."""
    return "\n".join((f"# {what}", "", WIDE, *filler(what, 300))).encode()


def compressed(what: str) -> bytes:
    return gzip.compress(pages(what), mtime=0)


GAME_SCRIPT_FILES = game_script("Teller")

UNTRUSTED = "\n".join(
    (
        "# A NewGRF",
        "",
        "It may link to [its own part](#its-own-part), but to",
        "no [site](https://example.org/) and no [file](./license.txt).",
        *filler("the introduction", 20),
        "## Its own part",
        *filler("its own part", 20),
    )
)
NEWGRF = "newgrf/texts/newgrf-texts.grf"
MUSIC = "Texts"

FILES: Mapping[str, str | bytes] = {
    # The extension counts before the language, so this one has a `.txt` read.
    **script("Reader"),
    "ai/reader/readme.txt": pages("the text in no language"),
    "ai/reader/readme_en_GB.md": "# Not read, as text comes before Markdown",
    "ai/reader/changelog_en_GB.txt.gz": compressed("the changes in British English"),
    "ai/reader/changelog_en.txt.gz": compressed("the changes in English"),
    "ai/reader/changelog.txt.gz": compressed("the changes in no language"),
    "ai/reader/license.md.xz": lzma.compress(pages("the license")),
    **script("Writer"),
    "ai/writer/changelog_en.txt.gz": compressed("Writer's changes in English"),
    "ai/writer/changelog.txt.gz": compressed("Writer's changes in no language"),
    **script("Silent"),
    NEWGRF: newgrf_income.income(),
    "newgrf/texts/readme.md": UNTRUSTED,
    "newgrf/texts/license.txt": "\n".join(filler("the NewGRF's license", 5)),
    "baseset/texts/texts.obm": base_sets.music(
        MUSIC,
        "TXTS",
        {"theme": "theme.mid"},
        "[names]\ntheme.mid = Theme\n",
    ).replace(base_sets.WRONG.encode(), base_sets.md5(base_sets.DATA).encode()),
    "baseset/texts/theme.mid": base_sets.DATA,
    "baseset/texts/readme.txt": "\n".join(filler("the music's readme", 30)),
    # A smaller window beside the one that it belongs to.
    "windows.cfg": "[textfile]\npref_width = 380\npref_height = 200\n",
}
