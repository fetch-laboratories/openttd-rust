"""Shared C/C++ `#include` directive scanner and path normalizer (#1719).

Used by `tools/table-headers.py` and `tools/orphan-exports.py` so both checks
agree on what constitutes a C/C++ `#include` directive across comments, raw
string literals, and backslash line splices.
"""

import functools
import re
from pathlib import PurePosixPath

INCLUDE = re.compile(r'^[ \t]*#[ \t]*include[ \t]*([<"])([^>"\n]+)[>"]', re.M)
# Translation phases 2 and 3: a comment becomes one space. Header names after `#include`,
# raw strings and other literals are kept whole, so "//" or "/*" inside one is not taken
# for a comment.
LEXEME = re.compile(
    r"^[ \t]*#[ \t]*include[ \t]*<[^>\n]*>"
    r"|//[^\n]*|/\*.*?\*/"
    r'|\b(?:u8|u|U|L)?R"(?P<delimiter>[^()\\\s]{0,16})\(.*?\)(?P=delimiter)"'
    r'|"(?:\\.|[^"\\\n])*"'
    r"|'(?:\\.|[^'\\\n])*'",
    re.S | re.M,
)


def lexeme(match: re.Match[str]) -> str:
    """A comment becomes a space and a raw string an empty one; anything else stays."""
    if match.group(0)[0] == "/":
        return " "
    return '""' if match.group("delimiter") is not None else match.group(0)


def directives(text: str) -> str:
    """The text as the preprocessor reads directives: splices joined, comments spaces."""
    joined = text.replace("\\\r\n", "").replace("\\\n", "")
    return LEXEME.sub(lexeme, joined)


def normal(path: PurePosixPath) -> PurePosixPath:
    """Fold `..` and `.` parts, as the file system does for an existing directory."""
    parts: list[str] = []
    for part in path.parts:
        if part == "..":
            if parts:
                parts.pop()
        elif part != ".":
            parts.append(part)
    return PurePosixPath(*parts)


@functools.cache  # The late-include check reads two trees that share most files.
def include_lines(text: str) -> list[tuple[str, str]]:
    """The form, `<` or `"`, and name of each `#include`, in order."""
    return [(form, name.strip()) for form, name in INCLUDE.findall(directives(text))]
