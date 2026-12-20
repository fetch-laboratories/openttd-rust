"""Pinned standard lexers for code-line metrics and boundary token scans."""

import atexit
import contextlib
import hashlib
import importlib
import json
import os
import re
import sys
from functools import lru_cache
from pathlib import Path

try:
    pygments = importlib.import_module("pygments")

    if pygments.__version__ != "2.19.2":
        raise ImportError("wrong Pygments version")
except ImportError:
    # Also covers tools/test-*.py imports: the documented python3 commands work
    # without changing the user's Python installation. uv caches the pinned env.
    os.execvp(
        "uv",
        [
            "uv",
            "run",
            "--no-project",
            "--with",
            "pygments==2.19.2",
            "python3",
            *sys.argv,
        ],
    )

# The pinned dependency may live only in the uv environment after re-exec.
lex = pygments.lex
lexers = importlib.import_module("pygments.lexers")
Comment = importlib.import_module("pygments.token").Comment
String = importlib.import_module("pygments.token").String

RUST_EXPORT = re.compile(
    r"#\[(?:unsafe\()?no_mangle\)?\]\s*(?:#\[[^\n]*\]\s*)*"
    r'(?:pub(?:\([^)]*\))?\s+)?(?:unsafe\s+)?extern\s+"C"\s+fn\s+'
    r"(openttd_rust_\w+)\s*\("
)


LEXERS = {
    "rust": lexers.RustLexer,
    "python": lexers.PythonLexer,
    "cpp": lexers.CppLexer,
}


def language(path: str) -> str:
    """The lexer a path selects. A result depends on the text and this alone."""
    return (
        "rust" if path.endswith(".rs") else "python" if path.endswith(".py") else "cpp"
    )


def lexed(text: str, lexer: str) -> list[tuple[object, str]]:
    instance = LEXERS[lexer](ensurenl=False, stripnl=False)
    instance.add_filter("tokenmerge")
    return list(lex(text, instance))


def tokens(text: str, path: str) -> list[tuple[object, str]]:
    return lexed(text, language(path))


# Lexing dominated the metric tools: the growth ratchet spent three quarters of
# 131 seconds lexing about 3,000 files, each twice, because it measures two
# revisions that share nearly every file. Each text is now lexed once in a run,
# and `persist` keeps code-line results across runs: the pinned original's files
# never change, and a commit changes few of the fork's.
class Store:
    """Code-line results on disk, keyed by lexer and text.

    The file name carries this module's own hash and the Pygments version, so a
    change to either starts an empty store and no entry outlives its meaning.
    """

    def __init__(self, directory: Path, prefix: str = "code-lines") -> None:
        version = hashlib.sha256(
            Path(__file__).read_bytes() + pygments.__version__.encode()
        ).hexdigest()[:20]
        self.path = directory / f"{prefix}-{version}.json"
        self._entries: dict[str, list[int]] | None = None
        self.added: dict[str, list[int]] = {}

    @property
    def entries(self) -> dict[str, list[int]]:
        """Lazily load stored results on first access."""
        if self._entries is None:
            self._entries = self.read()
        return self._entries

    def read(self) -> dict[str, list[int]]:
        """The stored results, or none when the file is missing or not a
        mapping of keys to line lists. Entries of that shape are trusted."""
        try:
            entries = json.loads(self.path.read_text())
        except (OSError, ValueError):
            return {}
        well_formed = isinstance(entries, dict) and all(
            isinstance(lines, list) and all(type(line) is int for line in lines)
            for lines in entries.values()
        )
        return entries if well_formed else {}

    def save(self) -> None:
        """Add this run's results to what is on disk. Two saves that overlap
        can drop one run's additions, which a later run lexes again. A store
        that cannot be written costs time, never a result."""
        if not self.added:
            return
        temporary = self.path.with_name(f"{self.path.name}.{os.getpid()}")
        try:
            self.path.parent.mkdir(parents=True, exist_ok=True)
            temporary.write_text(json.dumps(self.read() | self.added))
            os.replace(temporary, self.path)
        except OSError:
            with contextlib.suppress(OSError):
                temporary.unlink()
        self.added = {}


STORE: Store | None = None
MASK_STORE: Store | None = None


def persist_lines(directory: Path) -> None:
    """Keep code-line results in `directory` from this call until exit."""
    global STORE
    if STORE is None:
        STORE = Store(directory)
        atexit.register(STORE.save)


def persist_masks(directory: Path) -> None:
    """Keep mask-span results in `directory` from this call until exit."""
    global MASK_STORE
    if MASK_STORE is None:
        MASK_STORE = Store(directory, prefix="mask-spans")
        atexit.register(MASK_STORE.save)


def persist_repo_masks(root: Path) -> None:
    """Enable mask persistence when running against the real checkout."""
    try:
        import migration
    except ImportError:
        return
    if root == migration.ROOT:
        persist_masks(migration.COMMON_LOCAL / "growth-inputs")


def persist(directory: Path) -> None:
    """Keep code-line and mask-span results in `directory` from this call until exit."""
    persist_lines(directory)
    persist_masks(directory)


def _mask_spans(text: str, lexer: str, strings: bool) -> list[int] | None:
    spans: list[int] = []
    raw_parts: list[str] = []
    position = 0
    for kind, value in lexed(text, lexer):
        raw_parts.append(value)
        if (kind in Comment and kind not in Comment.Preproc) or (
            strings and kind in String and value != '"C"'
        ):
            for match in re.finditer(r"[^\n]+", value):
                spans.extend((position + match.start(), position + match.end()))
        position += len(value)
    # Pygments normalizes inputs such as a leading UTF-8 BOM, shifting offsets
    # relative to `text`. Refuse to store misaligned spans against `text`.
    if "".join(raw_parts) != text:
        return None
    return spans


def _apply_spans(text: str, spans: list[int]) -> str:
    if not spans:
        return text
    parts: list[str] = []
    cursor = 0
    for index in range(0, len(spans), 2):
        start, end = spans[index], spans[index + 1]
        parts.append(text[cursor:start])
        parts.append(" " * (end - start))
        cursor = end
    parts.append(text[cursor:])
    return "".join(parts)


def _ordinary_mask(text: str, lexer: str, strings: bool) -> str:
    return "".join(
        re.sub(r"[^\n]", " ", value)
        if kind in Comment
        and kind not in Comment.Preproc
        or strings
        and kind in String
        and value != '"C"'
        else value
        for kind, value in lexed(text, lexer)
    )


@lru_cache(maxsize=None)
def _code_lines(text: str, lexer: str) -> frozenset[int]:
    if STORE is None:
        return frozenset(counted(text, lexer))
    key = hashlib.sha256(f"{lexer}\0{text}".encode(errors="surrogatepass")).hexdigest()
    if key not in STORE.entries:
        STORE.added[key] = STORE.entries[key] = sorted(counted(text, lexer))
    return frozenset(STORE.entries[key])


def counted(text: str, lexer: str) -> set[int]:
    result, line = set(), 1
    for kind, value in lexed(text, lexer):
        for offset, part in enumerate(value.split("\n")):
            if kind not in Comment and kind not in String.Doc and part.strip():
                result.add(line + offset)
        line += value.count("\n")
    return result


def code_lines(text: str, path: str) -> set[int]:
    """1-based lines containing code; preprocessor and docstrings are comments."""
    return set(_code_lines(text, language(path)))


@lru_cache(maxsize=None)
def _without_comments(text: str, lexer: str, strings: bool) -> str:
    if MASK_STORE is None:
        return _ordinary_mask(text, lexer, strings)
    key = hashlib.sha256(
        f"{lexer}\0{int(strings)}\0{text}".encode(errors="surrogatepass")
    ).hexdigest()
    if key in MASK_STORE.entries:
        return _apply_spans(text, MASK_STORE.entries[key])
    spans = _mask_spans(text, lexer, strings)
    if spans is None:
        return _ordinary_mask(text, lexer, strings)
    MASK_STORE.added[key] = MASK_STORE.entries[key] = spans
    return _apply_spans(text, spans)


def without_comments(text: str, path: str, strings: bool = False) -> str:
    """Mask lexical comments (and optionally strings), retaining positions."""
    return _without_comments(text, language(path), strings)
