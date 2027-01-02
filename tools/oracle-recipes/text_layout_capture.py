"""Pinned-original capture recipe for text-layout."""

import re
from collections.abc import Callable, Iterable, Sequence
from pathlib import Path
from typing import NamedTuple

from fonts_capture import write_fonts
from sprite_cache_capture import ConsoleRun, digest_lines, run_reference_console

RUN = re.compile(r" (\d+):(\d+)@")
SPRITE_GLYPH = 1 << 30
HEBREW_MIXED = "Train (\u05e8\u05db\u05d1\u05ea 12) goes"


class Layout(NamedTuple):
    part: str
    language: str
    text: str
    font: str
    width: int
    lines: list[list[list[tuple[int, int]]]]


def _parse_layouts(lines: Sequence[str]) -> list[Layout]:
    result: list[Layout] = []
    part = language = ""
    for line in lines:
        words = line.split(" ")
        if line.startswith("LAYOUT part language "):
            language = words[3]
        elif line.startswith("LAYOUT part "):
            part = " ".join(words[2:]).strip()
        elif line.startswith("LAYOUT text "):
            width = int(words[6].rstrip(":"))
            result.append(Layout(part, language, words[2], words[4], width, []))
        elif line.startswith("LAYOUT line "):
            result[-1].lines.append([])
        elif line.startswith("LAYOUT run "):
            run = [(int(char), int(glyph)) for char, glyph in RUN.findall(line)]
            result[-1].lines[-1].append(run)
    return result


def check_layouts(lines: Sequence[str]) -> None:
    """Anti-blindness invariants from the retired tools/simulation/fonts.py."""
    every = _parse_layouts(lines)

    def lines_of(
        part: str, language: str, text: str, width: int = 2**31 - 1
    ) -> list[list[list[tuple[int, int]]]]:
        for layout in every:
            if layout[:5] == (f"texts {part}", language, text, "mono", width):
                return layout.lines
        raise RuntimeError(f"the original did not lay out {part} {language} {text}")

    joined = lines_of("icu", "ar_EG", "arabic-joined")[0][0]
    ligature = lines_of("icu", "ar_EG", "arabic-ligature")[0][0]
    broken = lines_of("icu", "en_GB", "one-word", 47)
    left_to_right = [run[0][0] for run in lines_of("icu", "en_GB", "hebrew-mixed")[0]]
    right_to_left = [run[0][0] for run in lines_of("icu", "he_IL", "hebrew-mixed")[0]]
    fallback = [
        glyph for run in lines_of("sprite", "he_IL", "hebrew-mixed")[0] for glyph in run
    ]
    checks = {
        "two letters in four forms": len({glyph for _, glyph in joined}) == 4,
        "a ligature": len(ligature)
        == len("\u0633\u0644\u0627\u0645 \u0645\u062d\u0637\u0629") - 1,
        "a run from right to left": joined[0][0] > joined[-1][0],
        "a line break inside a run": len(broken) > 1
        and all(len(line) == 1 for line in broken),
        "runs in visual order": left_to_right != sorted(left_to_right),
        "a paragraph from right to left": left_to_right != right_to_left,
        "the fallback": [glyph & SPRITE_GLYPH != 0 for _, glyph in fallback]
        == [not "\u0590" <= char <= "\u05ff" for char in HEBREW_MIXED]
        and [char for char, _ in fallback] == list(range(len(HEBREW_MIXED))),
        "no lines without a width": [
            layout.lines for layout in every if layout.text == "no-width"
        ]
        == [[], []],
        "all parts": "LAYOUT complete" in lines,
    }
    if missing := [name for name, holds in checks.items() if not holds]:
        raise RuntimeError(f"text layout capture missed invariants: {missing}")


def _layout_script(folder: Path) -> list[str]:
    bitmap = f'font mono "{folder / "files/layout.bdf"}" 12'

    def texts(part: str, languages: Sequence[str]) -> list[str]:
        return [
            line
            for language in languages
            for line in (
                f"text_layout_scenario language {language}",
                f"text_layout_scenario texts {part}",
            )
        ]

    return [
        "text_layout_scenario begin",
        "text_layout_scenario sprites off",
        bitmap,
        *texts("icu", ("he_IL", "ar_EG", "th_TH", "en_GB")),
        "text_layout_scenario cache",
        "text_layout_scenario long",
        "text_layout_scenario no-width",
        "text_layout_scenario sprites on",
        *texts("mixed", ("en_GB",)),
        'font mono "" 0',
        *texts("sprite", ("he_IL", "en_GB")),
        "text_layout_scenario cache",
        "text_layout_scenario long",
        "text_layout_scenario no-width",
        "text_layout_scenario sprites off",
        "text_layout_scenario end",
    ]


def _fallback_script() -> list[str]:
    """Pure sprite-only startup matching default `cargo test` builds without FreeType/ICU.
    `widths sprite` ends with `SetScale(100)` (refreshing `FONTSIZES_REQUIRED` at 100% sprite
    widths); toggling `mono` size `0 -> 12 -> 0` forces `LoadStringWidthTable(FS_MONO)` at 100%."""
    return [
        "text_layout_scenario begin",
        "text_layout_scenario sprites on",
        "fonts_scenario widths sprite",
        'font mono "" 12',
        'font mono "" 0',
        "text_layout_scenario language he_IL",
        "text_layout_scenario texts fallback",
        "text_layout_scenario language en_GB",
        "text_layout_scenario texts fallback",
        "text_layout_scenario cache",
        "text_layout_scenario long",
        "text_layout_scenario no-width",
        "text_layout_scenario sprites off",
        "text_layout_scenario end",
    ]


def capture(binary: Path, out: Path, ref_lang_dir: Path) -> str:
    """Run the relinked reference text-layout console binary and return LAYOUT lines."""
    folder = out / "layout-input"
    write_fonts(folder)
    env = {"FONTCONFIG_FILE": str(folder / "fonts.conf")}
    completed = run_reference_console(
        binary,
        out / "run",
        _layout_script(folder),
        ref_lang_dir,
        ConsoleRun(
            args=("-d", "fontcache=2"),
            extra_env=env,
            ticks=5,
            seed=1402,
        ),
    )
    if completed.returncode != 0:
        raise RuntimeError(
            f"text_layout reference exited {completed.returncode}:\n{completed.stderr[-2000:]}"
        )
    printed = [
        line for line in completed.stderr.splitlines() if line.startswith("LAYOUT ")
    ]
    check_layouts(printed)

    fb_done = run_reference_console(
        binary,
        out / "run-fallback",
        _fallback_script(),
        ref_lang_dir,
        ConsoleRun(
            args=("-d", "fontcache=2"),
            extra_env=env,
            ticks=5,
            seed=1402,
        ),
    )
    if fb_done.returncode != 0:
        raise RuntimeError(
            f"text_layout fallback reference exited {fb_done.returncode}:\n{fb_done.stderr[-2000:]}"
        )
    fb_lines = [
        line for line in fb_done.stderr.splitlines() if line.startswith("LAYOUT ")
    ]
    return "\n".join([*printed, "LAYOUT mode fallback", *fb_lines]) + "\n"


LAYOUT_SECTIONS = (
    "icu-texts",
    "icu-extra",
    "mixed-texts",
    "sprite-texts",
    "sprite-extra",
    "fallback-texts",
    "fallback-extra",
)


class _LayoutFold:
    def __init__(self) -> None:
        self.mode = "icu"
        self.fallback_pass = False
        self.part = ""
        self.lang = ""
        self.groups: dict[str, dict[tuple[str, ...], list[str]]] = {
            sec: {} for sec in LAYOUT_SECTIONS
        }
        self.current_bucket: list[str] | None = None

    def _ingest_part(self, line: str) -> None:
        cmd, _, arg = line.removeprefix("LAYOUT part ").strip().partition(" ")
        self.current_bucket = None
        if cmd == "sprites":
            if self.fallback_pass:
                self.mode = "fallback"
            else:
                self.mode = "sprite" if arg == "on" else "icu"
            self.part = ""
        elif cmd == "language":
            self.lang = arg
        elif cmd == "texts":
            self.part = arg
        elif cmd in ("cache", "long", "no-width"):
            self.part = cmd
            self.current_bucket = self.groups[f"{self.mode}-extra"].setdefault(
                (cmd,), []
            )
        else:
            self.part = cmd

    def ingest(self, line: str) -> None:
        if line == "LAYOUT complete":
            return
        if line == "LAYOUT mode fallback":
            self.fallback_pass = True
            self.mode = "fallback"
            self.part = ""
            self.current_bucket = None
            return
        if line.startswith("LAYOUT part "):
            self._ingest_part(line)
            return
        if self.part in ("icu", "mixed", "sprite", "fallback") and line.startswith(
            ("LAYOUT text ", "LAYOUT characters ")
        ):
            words = line.split(" ")
            self.current_bucket = self.groups[f"{self.part}-texts"].setdefault(
                (self.lang, words[4], words[2]), []
            )
        if self.current_bucket is not None:
            self.current_bucket.append(line)

    def emit(self, section: Callable[[str, Iterable[str]], list[str]]) -> list[str]:
        out: list[str] = []
        for sec in LAYOUT_SECTIONS:
            rows = [
                f"{' '.join(key)} {digest_lines(grp)}"
                for key, grp in self.groups[sec].items()
            ]
            out.extend(section(sec, rows))
        return out


def convert(
    lines: Sequence[str],
    section: Callable[[str, Iterable[str]], list[str]],
) -> list[str]:
    """Fold pinned-original text-layout stream into compact hierarchical FNV-1a sections."""
    fold = _LayoutFold()
    for line in lines:
        fold.ingest(line)
    return fold.emit(section)
