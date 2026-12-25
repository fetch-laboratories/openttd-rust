#!/usr/bin/env python3
"""Compare strgen/settingsgen with the pinned original's.

settingsgen's output; strgen's strings.h and every language file, and for good and
malformed input its files, both output streams and exit code. Both tools get the same
relative paths in directories of their own, so that messages compare unedited.
The former integer_probe.cpp parser/builder/consumer observations now live in
Rust tests (#736 U; migration/evidence-replacements/736-u-vectors.json).
"""

import os
import re
import shutil
import subprocess
from collections.abc import Mapping, Sequence
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass, field
from pathlib import Path

import probe

import migration

REFERENCE = probe.REFERENCE
TOOLS = probe.ROOT / ".local/build-tools-rust"
OUT = probe.ROOT / ".local/generator-comparison"
LANG = REFERENCE / "src/lang"
TREES = {
    "reference": (migration.REFERENCE_BUILD / "src").resolve(),
    "candidate": TOOLS / "src",
}


@dataclass(frozen=True)
class Case:
    """One run of strgen: its arguments and the files its directory holds before it."""

    name: str
    arguments: Sequence[str | Path]
    files: Mapping[str, bytes] = field(default_factory=dict)
    runs: int = 1


@dataclass(frozen=True)
class Outcome:
    code: int
    stdout: bytes
    stderr: bytes
    files: Mapping[str, bytes]
    # The files the last run did not write: an unchanged strings.h rebuilds nothing.
    untouched: frozenset[str]


def run_case(case: Case, tree: str, env: Mapping[str, str]) -> Outcome:
    directory = OUT / "strgen" / case.name / tree
    shutil.rmtree(directory, ignore_errors=True)
    directory.mkdir(parents=True)
    for name, contents in case.files.items():
        path = directory / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(contents)
    command = [str(TREES[tree] / "strgen/strgen"), *map(str, case.arguments)]
    for _run in range(case.runs):
        for path in directory.rglob("*"):
            if path.is_file():
                os.utime(path, (0, 0))
        result = subprocess.run(
            command, cwd=directory, env=env, capture_output=True, check=False
        )
    paths = [path for path in sorted(directory.rglob("*")) if path.is_file()]
    names = {path: str(path.relative_to(directory)) for path in paths}
    return Outcome(
        result.returncode,
        result.stdout,
        result.stderr,
        {name: path.read_bytes() for path, name in names.items()},
        frozenset(name for path, name in names.items() if path.stat().st_mtime == 0),
    )


def compare_case(case: Case, env: Mapping[str, str]) -> Outcome:
    reference, candidate = (run_case(case, tree, env) for tree in TREES)
    if reference != candidate:
        differing = [
            name
            for name in sorted({*reference.files, *candidate.files})
            if reference.files.get(name) != candidate.files.get(name)
        ]
        raise RuntimeError(
            f"strgen differs from the original in {case.name}: files {differing}, "
            f"untouched {sorted(reference.untouched ^ candidate.untouched)}\n"
            f"reference: {reference.code} {reference.stdout[-600:]!r} {reference.stderr[-600:]!r}\n"
            f"candidate: {candidate.code} {candidate.stdout[-600:]!r} {candidate.stderr[-600:]!r}"
        )
    return reference


HEAD = b"##name Test\n##ownname Test\n##isocode en_GB\n"
MASTER = (
    HEAD
    + b"##plural 0\n##id 0x10\n"
    + b'STR_NUM :{NUM} item{P "" s}\n'
    + b"STR_CARGO :{CARGO_LONG} {STRING2} {COMMA}\n"
    + b"STR_BIG :{BIG_FONT}{BLACK}text\n"
    + b"STR_TOWN :{TOWN}\n"
    + b"##id 0x900\nSTR_TAB :other tab\n"
)
TRANSLATION = HEAD + b"##plural 0\n##gender m f\n##case gen dat\n"

# Lines after a valid head; each names the message or behaviour it reaches.
MASTER_LINES = {
    "good": b"STR_A   :a {STRING}\n### STR_X :x\n# STR_Y :y\n\t STR_B\t: b \r\n\n##id 0x10\nSTR_C::c",
    "no-delimiter": b"STR_A a\nSTR_B :b\n",
    "case-in-master": b"STR_A.gen :a\n",
    "used-twice": b"STR_A :a\nSTR_A :b\n",
    "id-in-use": b"STR_A :a\n##id 0\nSTR_B :b\n",
    "invalid-utf8": b"STR_A :a\xff\n",
    "overlong-utf8": b"STR_A :\xc0\x80\n",
    "surrogate": b"# \xff comment\nSTR_A :\xed\xa0\x80\n",
    "unwanted-zero-width": b"STR_A :a\xe2\x80\x8b\n",
    "unwanted-control": b"STR_A :a\x01\n",
    "unwanted-private": b"STR_A :\xee\x80\x80\n",
    "unwanted-special": b"STR_A :\xef\xbf\xbd\n",
    "embedded-nul": b"STR_A :a\x00b\n",
    "name-bytes": b"STR_\xff\xc3 :a\nSTR_B.\xfe :b\n",
    "undefined-command": b"STR_A :{NOSUCH}{NUM}\nSTR_B :{NUM\nSTR_C :{99999999999:NUM}\n",
    "missing-argument-number": b"STR_A :{1NUM}\n",
    "command-without-case": b"STR_A :{NUM.gen}\n",
    "unknown-case": b"STR_A :{STRING.gen}\n",
    "empty-case": b"STR_A :{STRING.}\n",
    "too-many-strings": b"##id 0xFFFF\nSTR_A :a\nSTR_B :b\n",
    "past-last-id": b"##id 0x20000\nSTR_A :a\n",
    "id-junk": b"##id junk\n",
    "id-prefix": b"##id 0x1fg\nSTR_A :a\n##id 0X8\nSTR_B :b\n",
    "id-negative": b"##id -1\n",
    "id-out-of-range": b"##id 4294967296\n",
    "plural": b"##plural 14\nSTR_A :{NUM}{P a b c}\n",
    "plural-invalid": b"##plural 15\n",
    "plural-wraps": b"##plural 256\nSTR_A :a\n",
    "plural-junk": b"##plural junk\n",
    "unknown-pragma": b"##nosuch pragma\n",
    "empty-pragma": b"##\n",
    "gender-in-master": b"##gender m f\n",
    "case-pragma-in-master": b"##case gen\n",
    "textdir": b"##textdir rtl\nSTR_A :a\n",
    "textdir-invalid": b"##textdir up\n",
    "separators": b"##digitsep {NBSP}\n##digitsepcur \n##decimalsep  ;\nSTR_A :a\n",
    "separator-seven": b"##digitsep 1234567\n",
    "separator-six": b"##digitsep 123456\n##digitsep 1\nSTR_A :a\n",
    "name-too-long": b"##name " + b"n" * 31 + b"\n",
    "name-longest": b"##name " + b"n" * 30 + b"\nSTR_A :a\n",
    "isocode-too-long": b"##isocode " + b"i" * 15 + b"\n",
    "winlangid": b"##winlangid 0xFFFF\n##grflangid 0x7E\nSTR_A :a\n",
    "winlangid-invalid": b"##winlangid 0x10000\n",
    "winlangid-negative": b"##winlangid -1\n",
    "winlangid-negative-hex": b"##winlangid -0x80000001\n",
    "winlangid-junk": b"##winlangid 0xjunk\n",
    "grflangid-invalid": b"##grflangid 0x7F\n",
    "grflangid-negative": b"##grflangid -5\n",
}
# English strings compiled as the language itself, where errors come from the writer.
ENGLISH_LINES = {
    "characters": b"STR_A :{}{{}{NBSP}{LRM}{UP_ARROW}{RED}x{SMALL_LEFT_ARROW}\n",
    "trailing-letters": b"STR_A :{BLACK foo}{NUM bar}\n",
    "choices": b'STR_A :{NUM} {P one many}{COMMA}{P 0 a b}{P 1:0 "" "x y"}\n',
    "choice-offset": b"STR_A :{CARGO_LONG}{P 0:1 a b}{DECIMAL}{P a b}\n",
    "plural-without-command": b"STR_A :{P a b}\n",
    "plural-offset-missing": b"STR_A :{NUM}{P 0:x a b}\n",
    "plural-no-default": b"STR_A :{TOWN}{P a b}\n",
    "plural-empty-command": b"STR_A :{NUM}{P 3 a b}\n",
    "plural-empty-with-offset": b"STR_A :{NUM}{P 3:0 a b}\n",
    "plural-offset-too-large": b"STR_A :{NUM}{P 0:1 a b}\n",
    "plural-no-words": b"STR_A :{NUM}{P }\n",
    "plural-fewer-words": b"STR_A :{NUM}{P a}\n",
    "plural-more-words": b"STR_A :{NUM}{P a b c}\n",
    "plural-quotes": b'STR_A :{NUM}{P "a b}\n',
    "plural-long-word": b"STR_A :{NUM}{P a " + b"w" * 256 + b"}\n",
    "plural-longest-word": b"STR_A :{NUM}{P a " + b"w" * 255 + b"}\n",
    "gender-unknown": b"STR_A :{G=m}\n",
    "gender-empty": b"STR_A :{G=}\n",
    "gender-no-command": b"STR_A :{G 0 a b}\n",
    "gender-without-gender": b"STR_A :{NUM}{G 0 a b}\n",
    "gender-word-count": b"STR_A :{TOWN}{G 0 a b}\n",
    "parameter-on-non-consumer": b"STR_A :{0:BLACK}\n",
    "parameter-invalid": b"STR_A :{32:NUM}\n",
    "parameter-duplicate": b"STR_A :{0:NUM}{0:COMMA}\n",
    "parameter-order": b"STR_A :{1:NUM}{0:COMMA}{3:CARGO_LONG}{5:STRING2}\n",
    "missing-brace": b"STR_A :{NUM}{BLACK\n",
    "undefined-command": b"STR_A :{NUM}{NOSUCH}{NUM}\n",
    "length-one-byte": b"STR_A :" + b"x" * 0xBF + b"\n",
    "length-two-bytes": b"STR_A :" + b"x" * 0xC0 + b"\n",
    "length-longest": b"STR_A :" + b"x" * 0x3FFF + b"\n",
    "length-too-long": b"STR_A :" + b"x" * 0x4000 + b"\n",
}
# Translations of MASTER.
TRANSLATION_LINES = {
    "good": b'STR_NUM :{NUM} Ding{P "" e}\nSTR_CARGO :{2:COMMA} {0:CARGO_LONG} {1:STRING.gen}\nSTR_TOWN :{G=f}{TOWN}{G 0 a b}\nSTR_BIG :{BIG_FONT}{RED}Text\n',
    "cases": b"STR_BIG :{BIG_FONT}t\nSTR_BIG.gen :{BIG_FONT}g{BLACK}\nSTR_BIG.dat :{BIG_FONT}d\n",
    "case-only": b"STR_NUM.gen :{NUM}{P x y}\n",
    "case-unknown": b"STR_NUM.nosuch :{NUM}\n",
    "case-empty": b"STR_NUM. :{NUM}\n",
    "used-twice": b"STR_TOWN :{TOWN}\nSTR_TOWN :{TOWN}\n",
    "not-in-master": b"STR_NOSUCH :a\n",
    "no-delimiter": b"STR_NUM\n",
    "missing-non-consuming": b"STR_BIG :text\n",
    "extra-non-consuming": b"STR_BIG :{BIG_FONT}{TINY_FONT}text\n",
    "missing-parameter": b"STR_CARGO :{CARGO_LONG}\n",
    "other-parameter": b"STR_NUM :{COMMA}\n",
    "extra-parameter": b"STR_NUM :{NUM}{NUM}\n",
    "plural-words": b"STR_NUM :{NUM}{P a b c}\n",
    "gender-words": b"STR_TOWN :{TOWN}{G a}\n",
    "gender-invalid": b"STR_TOWN :{TOWN}{G=x}\n",
    "undefined-command": b"STR_NUM :{NUM}{NOSUCH}\n",
    "id": b"##id 0xFFFF\nSTR_TAB :a\n##id 0x10000\nSTR_NUM :{NUM}\n",
    "genders-too-many": b"##gender 3 4 5 6 7 8 9\n",
    "genders-most": b"##gender 3 4 5 6 7 8\nSTR_TAB :{G=8}\n",
    "cases-too-many": b"##case 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17\n",
    "gender-long": b"##gender abcdefghijklmnopq\nSTR_TAB :{G=abcdefghijklmno}\n",
    "gender-long-unknown": b"##gender abcdefghijklmnopq\nSTR_TAB :{G=abcdefghijklmnop}\n",
    "gender-quotes": b'##gender "a b" "c\n',
}


def written_cases() -> list[Case]:
    """Small inputs for each message of strgen that input can cause, and its quirks."""
    cases = []
    for name, lines in MASTER_LINES.items():
        master = {"english.txt": HEAD + lines}
        cases.append(Case(f"master-{name}", ["-d", "out"], master))
        cases.append(Case(f"master-{name}-lng", ["-w", "english.txt"], master))
    for name, lines in ENGLISH_LINES.items():
        files = {"english.txt": HEAD + lines, "x.txt": HEAD}
        cases.append(Case(f"english-{name}", ["english.txt"], files))
        cases.append(Case(f"english-{name}-untranslated", ["-w", "-t", "x.txt"], files))
    for name, lines in TRANSLATION_LINES.items():
        files = {"english.txt": MASTER, "x.txt": TRANSLATION + lines}
        cases.append(Case(f"translation-{name}", ["-w", "x.txt"], files))
    good = {"english.txt": MASTER, "lang/x.txt": TRANSLATION, "out/keep": b""}
    old = b"/* old */\n"
    for name, arguments, files in (
        ("no-input", [], {}),
        ("no-input-language", ["x.txt"], {}),
        ("no-language", ["x.txt"], good),
        ("no-name", [], {"english.txt": b"STR_A :a\n"}),
        ("master-errors", ["lang/x.txt"], good | {"english.txt": MASTER + b"STR_A\n"}),
        ("several", ["-w", "-d", "out", "lang/x.txt", "english.txt"], good),
        ("several-stop", ["x.txt", "lang/x.txt"], good | {"x.txt": HEAD + b"a\n"}),
        ("new-destination", ["-d", "new/deep"], good),
        ("new-destination-language", ["-w", "-d", "new", "lang/x.txt"], good),
        ("destination-is-file", ["-d", "english.txt"], good),
        ("strings-is-directory", ["-d", "out"], good | {"out/strings.h/x": b""}),
        ("strings-replaced", ["-d", "out"], good | {"out/strings.h": old}),
        (
            "no-argument",
            ["lang/english.txt"],
            good | {"lang/english.txt": HEAD + b"STR_BIG :{NUM}\n"},
        ),
        (
            "temporary-replaces",
            ["-d", "out"],
            good | {"tmp.xxx/x": b"", "out/strings.h": old},
        ),
        ("empty-source", ["-s", ""], good),
        ("source-slash", ["-s", "lang/", "x"], good | {"lang/english.txt": b"a\n"}),
        ("extension", ["lang/x"], good | {"lang/x": TRANSLATION}),
        ("extensions", ["lang/x.y.z"], good | {"lang/x.y.z": TRANSLATION}),
        ("help", ["-h"], {}),
        ("help-question", ["-?"], {}),
        ("help-long", ["--help"], {}),
        ("options-joined", ["-twdout", "lang/x.txt"], good),
        (
            "options-long",
            ["--todo", "--warning", "--dest_dir", "out", "lang/x.txt"],
            good,
        ),
        ("option-after-language", ["lang/x.txt", "-w"], good),
        ("export-commands", ["-export-commands"], {}),
        ("export-plurals", ["-export-plurals"], {}),
        ("export-pragmas", ["-export-pragmas"], {}),
        ("option-unknown", ["-x"], good),
        ("option-dash", ["-"], good),
        ("option-no-value", ["-s"], good),
    ):
        cases.append(Case(f"tool-{name}", arguments, files))
    cases.append(Case("tool-strings-unchanged", ["-d", "out"], good, runs=2))
    return cases


def language_cases() -> list[Case]:
    """The build's runs over the pinned language files, and one over several with -t."""
    names = re.findall(
        r"\$\{CMAKE_CURRENT_SOURCE_DIR\}/(\w+)\.txt",
        (LANG / "CMakeLists.txt").read_text(),
    )
    languages = sorted({*names, "english"})
    source: list[str | Path] = ["-s", LANG, "-d", "out"]
    out = {"out/keep": b""}
    return [
        Case("strings", source, out),
        *(
            Case(f"language-{name}", ["-w", *source, LANG / f"{name}.txt"], out)
            for name in languages
        ),
        Case(
            "language-several",
            ["-t", *source, *(LANG / f"{name}.txt" for name in languages[:6])],
            out,
        ),
    ]


def pragma_cases() -> list[Case]:
    original = (LANG / "english.txt").read_bytes()
    return [
        Case(
            f"pragma-{index}",
            [],
            {"english.txt": original.replace(b"##id 0x0000", pragma, 1)},
        )
        for index, pragma in enumerate(
            (
                b"##id 0x-",
                b"##id 999999999999999999999junk",
                b"##winlangid -0x80000001",
                b"##id 0x\x00\xff",
            )
        )
    ]


def compare_settings(env: Mapping[str, str]) -> int:
    settings_dir = REFERENCE / "src/table/settings"
    settings_inputs = [
        str(settings_dir / name)
        for name in re.findall(
            r"\$\{CMAKE_CURRENT_SOURCE_DIR\}/(\w+\.ini)",
            (settings_dir / "CMakeLists.txt").read_text(),
        )
    ]
    outputs = []
    for name, tool_dir in TREES.items():
        output = OUT / f"{name}-settings.h"
        output.unlink(missing_ok=True)
        command = [
            str(tool_dir / "settingsgen/settingsgen"),
            "-o",
            str(output),
            "-b",
            str(REFERENCE / "src/table/settings.h.preamble"),
            "-a",
            str(REFERENCE / "src/table/settings.h.postamble"),
            *settings_inputs,
        ]
        probe.compile(command, OUT / f"{name}-settingsgen.log", env, cwd=OUT)
        outputs.append(output.read_bytes())
    assert outputs[0] == outputs[1], "settingsgen output mismatch"
    return 1


def main() -> None:
    probe.output("generator-comparison")
    settings = compare_settings(probe.ENV)
    languages, pragmas, written = language_cases(), pragma_cases(), written_cases()
    cases = [*languages, *pragmas, *written]
    assert len({case.name for case in cases}) == len(cases), "a case name repeats"
    with ThreadPoolExecutor(max_workers=os.cpu_count()) as pool:
        outcomes = dict(
            zip(
                (case.name for case in cases),
                pool.map(lambda case: compare_case(case, probe.ENV), cases),
                strict=True,
            )
        )
    for case in languages:
        assert outcomes[case.name].code == 0, f"{case.name} failed in both"
    for case in pragmas:
        assert outcomes[case.name].code == 2, f"{case.name} passed in both"
    generated = settings + sum(
        len(outcomes[case.name].files) - len(case.files) for case in languages
    )
    probe.passed(
        "Generator comparison",
        generated_outputs=generated,
        malformed_strgen_pragmas=len(pragmas),
    )
    probe.passed("Strgen behaviour", written_inputs=len(written))


if __name__ == "__main__":
    main()
