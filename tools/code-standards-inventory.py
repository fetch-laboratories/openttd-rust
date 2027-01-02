#!/usr/bin/env python3
"""Code-standards inventory: the rows steering re-measures (#854).

At a revision (default HEAD) it counts, over rust/<crate>/src:
- explanatory comment lines missing inside Rust bodies matched to the pinned
  original's bodies. Per pair it is the smaller of two counts: original comment
  lines minus Rust ones, and the lines of original comments whose words are in
  no comment of the Rust file nor of the candidate's own copy of the original's
  C++ file, so a comment that moved with its code to a helper or stayed in a C++
  shell is not missing (#1324). A short comment that also occurs elsewhere in
  either file is credited. One of four or more words is also credited from any
  other non-test Rust file of the kernels crate (#1340); a shorter one would
  match there by chance;
- primitive-integer parameters and fields whose name names a concept with a
  named type, those of `extern "C"` export shims apart: exports pass base
  integers by rule, so a departure is among the others, as are `repr(C)` and
  service-table fields, which the rules allow too (#1411);
- transparent wrapper types and named constants;
- literal sites that stand for a named value;
- Rust functions with more than seven parameters, as FFI exports, commands
  (taking the command's `flags`, as `u16` or `DoCommandFlags`) and helpers (#874), outside test code
  and `#[cfg(test)]` modules.

With file paths it prints those files' residue instead of the totals, including
the residue classes (#901): calls to `*_raw` adapters and
`openttd_rust_*` exports outside export shims, Rust-internal `execute: bool`
parameters and `GameState<Vec<...>>` scratch pools. It also lists candidates
for the implementer and reviewer to judge, which enter no total and no gate:
service fields (`extern "C" fn` struct fields) whose only non-test call site in
the crate is in the given files (`one-call service`), functions that only
forward their parameters to another without the `_raw` suffix (`unsuffixed
adapter`), `1 << X.0` (or `X.base()`, `X.to_underlying()`) shifts outside a set
type's `Self(...)` constructor
(`hand-built flag bit`), functions and fields named `*flags*` of a
primitive integer type (`integer flag set`), and, test modules included, an
outer `unsafe_code` allow on an `impl`, `trait` or inline `mod` over a member
item that needs none (`unsafe_code allow over safe items`) or on a function,
constant or static that needs none (`unsafe_code allow on a safe item`). Rows print as they are found,
before the slower comment pairing. `--gate BASE_REF` fails when
any Rust file under rust/<crate>/src gains one of those, or a command
over seven parameters, against the merge base; existing occurrences pass, and a
file new since the base is compared with empty text (#1221). The Rust
and the candidate C++ come from the revision's archive, the original from the
baseline commit that the revision's own migration/baseline.json pins. Counts are estimates for stocktakes,
not a gate: matching is by facade, export and name, as the 2026-11-06 overhaul
measured them. `--compare BASE_REF` prints, for the files given or else the
Rust files under rust/<crate>/src that the base lacks or that changed,
renames followed, a table of every row at the merge base and at the head, then
each row new or grown at the head; it gates nothing. It also lists, whether new
or not, each file-level `#![allow(...)]` naming `unsafe_code` in a selected file
that has no path at the base: new code scopes `unsafe_code` to the items that
need it. `--game-code BASE_REF` prints, as JSON, the files under rust/ whose
change since the merge base reaches the game: all but those that differ only in
test code and the comments directly before it. `ci.py` reads it to tell whether a
pull request needs a porting review (#1449).
"""

import argparse
import atexit
import hashlib
import importlib
import importlib.util
import io
import json
import posixpath
import re
import subprocess
import sys
import tarfile
from collections import Counter, defaultdict
from collections.abc import Callable, Iterable, Iterator
from dataclasses import asdict, dataclass, field
from functools import cache, partial
from pathlib import Path, PurePosixPath
from types import ModuleType
from typing import Any, Protocol, TypeGuard, TypeVar

import commit_cache
import result_store
import stacked_base
import vcs

ROOT = Path(__file__).resolve().parents[1]
RUST = "rust/openttd-kernels/src"
GAME_CRATES = "rust/<crate>/src"
RUST_ROOT = "rust"
COMMENTS = ("comment", "line_comment", "block_comment")


def is_crate_source(path: str) -> bool:
    """Whether path is a Rust source under a game crate (`rust/<crate>/src/**/*.rs`)."""
    parts = PurePosixPath(path).parts
    return (
        len(parts) >= 4
        and parts[0] == RUST_ROOT
        and parts[2] == "src"
        and path.endswith(".rs")
    )


def crate_relative(path: str) -> PurePosixPath:
    """Path relative to its crate's `src/` directory."""
    parts = PurePosixPath(path).parts
    if len(parts) >= 4 and parts[0] == RUST_ROOT and parts[2] == "src":
        return PurePosixPath(*parts[3:])
    return PurePosixPath(path).relative_to(RUST)


try:
    tree_sitter = importlib.import_module("tree_sitter")
    tree_sitter_cpp = importlib.import_module("tree_sitter_cpp")
    tree_sitter_rust = importlib.import_module("tree_sitter_rust")
except ImportError:
    import os

    os.execvp(
        "uv",
        [
            "uv",
            "run",
            "--no-project",
            "--with",
            "tree-sitter==0.25.2",
            "--with",
            "tree-sitter-rust==0.24.0",
            "--with",
            "tree-sitter-cpp==0.23.4",
            "python3",
            *sys.argv,
        ],
    )


class Node(Protocol):
    type: str
    start_byte: int
    end_byte: int
    children: list["Node"]
    named_children: list["Node"]
    prev_named_sibling: "Node | None"
    prev_sibling: "Node | None"
    parent: "Node | None"

    def child_by_field_name(self, name: str) -> "Node | None": ...

    @property
    def start_point(self) -> tuple[int, int]: ...

    @property
    def end_point(self) -> tuple[int, int]: ...


PARSERS = {
    "rust": tree_sitter.Parser(tree_sitter.Language(tree_sitter_rust.language())),
    "cpp": tree_sitter.Parser(tree_sitter.Language(tree_sitter_cpp.language())),
}


@dataclass(frozen=True)
class Remark:
    """A whole comment: a block, or a line comment and those directly below it that
    stand alone on their lines."""

    words: str  # Lower case, without comment markers, so a rewrapped one is equal.
    lines: int  # Those with content, as comment_lines counts them.


@dataclass
class Function:
    path: str
    name: str
    line: int
    body_line: int
    end: int
    comments: int
    doc: str
    calls: list[str] = field(default_factory=list)
    scope: str = ""
    remarks: list["Remark"] = field(default_factory=list)

    @property
    def size(self) -> int:
        return self.end - self.line


Result = TypeVar("Result")


SCRIPTS = ("code-standards-inventory.py", "generate-abi.py")
PARSER_PACKAGES = ("tree-sitter", "tree-sitter-rust", "tree-sitter-cpp")


def kept(revision: str, name: str, compute: Callable[[str], Result]) -> Result:
    """compute(revision), stored under its commit where main() enables that: what
    this script reads from a whole tree, whichever files are measured (#1371)."""
    return commit_cache.result(
        revision,
        SCRIPTS,
        PARSER_PACKAGES,
        compute,
        name,
    )


# What this script and its parsers read from one file, for every commit that holds it.
FILES: result_store.Store[Any] | None = None


def keep_file_results() -> None:
    """Keep per-file results from this call until exit. A new commit changes few
    files, and a commit's own results (kept) are read from all of them."""
    global FILES
    commit_cache.enable()
    if commit_cache.FOLDER is None or FILES is not None:
        return
    # The name covers the scripts and parsers, as a commit result's does.
    name = f"files-{commit_cache.tool_key(SCRIPTS, PARSER_PACKAGES)}.sqlite"
    FILES = result_store.Store(commit_cache.FOLDER / name, anything)
    atexit.register(FILES.close)


def anything(value: object) -> TypeGuard[Any]:
    return value is not None


def per_file(
    kind: str, path: str, data: bytes, compute: Callable[[], Result]
) -> Result:
    """compute(), which reads only the path and data, as JSON gives it back."""
    if FILES is None:
        return json.loads(json.dumps(compute()))
    key = hashlib.sha256(json.dumps([kind, path]).encode() + data).hexdigest()
    if (value := FILES.get(key)) is None:
        value = json.loads(json.dumps(compute()))
        FILES.put(key, value)
    return value


def archive(revision: str, *paths: str) -> dict[str, bytes]:
    """Tracked files of paths at revision, read from `git archive`."""
    data = subprocess.check_output(["git", "archive", revision, "--", *paths], cwd=ROOT)
    files = {}
    with tarfile.open(fileobj=io.BytesIO(data)) as tar:
        for member in tar.getmembers():
            if member.isfile() and (handle := tar.extractfile(member)):
                files[member.name] = handle.read()
    return files


def walk(node: Node) -> Iterator[Node]:
    """Every node, each before its children. A stack, since a generator a level
    passed each node up through all of them."""
    waiting = [node]
    while waiting:
        node = waiting.pop()
        yield node
        waiting += reversed(node.children)


def text(node: Node | None, data: bytes) -> str:
    return (
        data[node.start_byte : node.end_byte].decode(errors="replace") if node else ""
    )


def leading(node: Node, data: bytes) -> str:
    """Comments and attributes directly before an item."""
    found = []
    previous = node.prev_named_sibling
    while previous and previous.type in (*COMMENTS, "attribute_item"):
        found.append(text(previous, data))
        previous = previous.prev_named_sibling
    return "\n".join(reversed(found))


# `#[test]`, `#[cfg(test)]` and `#[cfg(all(test, ...))]`; `cfg(any(test, ...))`
# also builds production code, but for the feature `test-kit`, which only the tests
# of openttd-gui turn on.
TEST_ATTRIBUTE = re.compile(
    r"#\[\s*(?:test\s*\]|cfg\s*\(\s*(?:(?:all\s*\(\s*)?test\b"
    r'|any\s*\(\s*test\s*,\s*feature\s*=\s*"test-kit"\s*\)))'
)
TEST_FILE_ATTRIBUTE = re.compile(r"#!\[\s*cfg\s*\(\s*test\s*\)\s*\]")


def attributes(node: Node, data: bytes) -> list[str]:
    """The attribute items directly before an item, past the comments among them."""
    found = []
    previous = node.prev_named_sibling
    while previous and previous.type in (*COMMENTS, "attribute_item"):
        if previous.type == "attribute_item":
            found.append(text(previous, data))
        previous = previous.prev_named_sibling
    return found


def test_path(path: str) -> bool:
    return "/tests/" in path or path.endswith("/tests.rs")


def test_item(node: Node, data: bytes) -> bool:
    """A `mod tests` or `mod test`, or an item a test attribute marks."""
    name = node.child_by_field_name("name")
    if node.type == "mod_item" and text(name, data) in ("tests", "test"):
        return True
    return any(TEST_ATTRIBUTE.match(item) for item in attributes(node, data))


def in_test(node: Node, data: bytes, path: str) -> bool:
    if test_path(path):
        return True
    current: Node | None = node
    while current:
        if test_item(current, data):
            return True
        current = current.parent
    return False


def scope(node: Node, data: bytes) -> str:
    """A function's name inside its inline modules, functions and `impl` block,
    such as `signal::impl Update for Train::update`."""
    parts = [text(node.child_by_field_name("name"), data)]
    current = node.parent
    while current:
        name = current.child_by_field_name("name")
        if current.type == "impl_item":
            kind = " ".join(text(current.child_by_field_name("type"), data).split())
            trait = current.child_by_field_name("trait")
            parts.append(
                f"impl {text(trait, data)} for {kind}" if trait else f"impl {kind}"
            )
        elif current.type in ("mod_item", "function_item", "trait_item"):
            parts.append(text(name, data))
        current = current.parent
    return "::".join(reversed(parts))


COMMENT_MARKER = re.compile(r"^\s*(?://[/!]?|/\*[*!]?|\*)\s?")


def comment_contents(node: Node, data: bytes) -> dict[int, str]:
    """A comment's content by row; rows that hold only delimiters are left out."""
    contents = {}
    for offset, line in enumerate(text(node, data).splitlines()):
        content = COMMENT_MARKER.sub("", re.sub(r"\*/\s*$", "", line)).strip()
        if content:
            contents[node.start_point[0] + offset] = content
    return contents


def comment_lines(body: Node, data: bytes) -> int:
    """Lines with comment content inside a body; delimiters alone do not count."""
    lines: set[int] = set()
    for node in walk(body):
        if node.type in COMMENTS:
            lines.update(comment_contents(node, data))
    return len(lines)


ENDIF_LINE = re.compile(rb"^\s*#\s*endif\b")


def remarks(root: Node, data: bytes) -> list[Remark]:
    """The whole comments under a node, in source order."""
    groups: list[list[str]] = []
    below: tuple[int, int] | None = None  # Where the group's next line starts.
    for node in walk(root):
        if node.type not in COMMENTS:
            continue
        before = data[data.rfind(b"\n", 0, node.start_byte) + 1 : node.start_byte]
        if ENDIF_LINE.match(before):
            below = None
            continue
        contents = list(comment_contents(node, data).values())
        row, column = node.start_point[0], node.start_point[1]
        line_comment = text(node, data).startswith("//")
        if line_comment and below == (row, column) and not before.strip():
            groups[-1] += contents
        else:
            groups.append(contents)
        below = (row + 1, column) if line_comment else None
    found = []
    for group in groups:
        words = " ".join(re.findall(r"\w+", " ".join(group).lower()))
        if words:
            found.append(Remark(words, len(group)))
    return found


def signature(node: Node, data: bytes, language: str) -> str | None:
    """A defined function's name, or None for declarations and non-functions."""
    if language == "rust":
        return text(node.child_by_field_name("name"), data)
    declarator = node.child_by_field_name("declarator")
    if declarator is None:
        return None
    functions = [n for n in walk(declarator) if n.type == "function_declarator"]
    if not functions:
        return None
    return text(functions[0].child_by_field_name("declarator"), data)


def functions(
    path: str, data: bytes, language: str, tests: bool = True
) -> list[Function]:
    """Every function with a body; Rust test functions are left out unless asked."""
    found = []
    for node in walk(PARSERS[language].parse(data).root_node):
        body = node.child_by_field_name("body")
        if node.type not in ("function_item", "function_definition") or body is None:
            continue
        name = signature(node, data, language)
        if name is None or (not tests and in_test(node, data, path)):
            continue
        calls = [
            text(call.child_by_field_name("function"), data)
            for call in walk(body)
            if call.type == "call_expression"
        ]
        found.append(
            Function(
                path,
                name,
                node.start_point[0] + 1,
                body.start_point[0] + 1,
                node.end_point[0] + 1,
                comment_lines(body, data),
                leading(node, data),
                calls,
                scope(node, data) if language == "rust" else name,
                remarks(body, data) if language == "cpp" else [],
            )
        )
    return found


def normalized(name: str) -> str:
    return re.sub("[^a-z0-9]", "", name.lower().removeprefix("cmd"))


# Rust module families whose original file has another stem.
ALIASES = {
    "road_stop": "roadstop",
    "orders": "order_cmd",
    "trees": "tree_cmd",
    "water": "water_cmd",
    "objects": "object_cmd",
    "disaster": "disaster_vehicle",
    "ground": "ground_vehicle",
    "ship_control": "ship_cmd",
    "effect": "effectvehicle",
    "town": "town_cmd",
    "train": "train_cmd",
    "aircraft": "aircraft_cmd",
}
# Branch-correspondence mappings the overhaul confirmed by hand (SIGNAL_* witnesses,
# shared removal exports): Rust (file suffix, name) to original (path, name).
MANUAL = {
    # The order half of `Vehicle::BeginLoading`; `vehicle/visits.rs` holds its tail.
    ("/orders.rs", "begin_loading_orders"): (
        "src/vehicle.cpp",
        "Vehicle::BeginLoading",
    ),
    ("/signal.rs", "explore"): ("src/signal.cpp", "ExploreSegment"),
    ("/station_cmd.rs", "remove_rail_command"): (
        "src/station_cmd.cpp",
        "CmdRemoveFromRailStation",
    ),
    ("/station_cmd.rs", "remove_road_command"): (
        "src/station_cmd.cpp",
        "CmdRemoveRoadStop",
    ),
}
GENERIC = ("new", "from", "default", "get", "set")


class Matcher:
    """Pairs non-test Rust functions with original functions, each original once."""

    def __init__(
        self, rust: list[Function], original: list[Function], facades: list[Function]
    ) -> None:
        self.rust, self.original = rust, original
        self.by_name: dict[str, list[int]] = defaultdict(list)
        self.by_path: dict[str, list[int]] = defaultdict(list)
        for index, function in enumerate(rust):
            self.by_name[function.name].append(index)
            self.by_path[function.path].append(index)
        self.original_by_name: dict[str, list[int]] = defaultdict(list)
        self.original_by_path_name: dict[tuple[str, str], list[int]] = defaultdict(list)
        self.original_normalized: dict[str, list[int]] = defaultdict(list)
        for index, function in enumerate(original):
            self.original_by_name[function.name].append(index)
            self.original_by_path_name[function.path, function.name].append(index)
            self.original_normalized[normalized(function.name)].append(index)
        self.mapped: dict[int, int] = {}
        self.through_facades(facades)
        self.through_names()
        self.by_hand()

    def put(self, rust: int, original: int) -> None:
        self.mapped.setdefault(rust, original)

    def facade_original(self, facade: Function) -> int | None:
        """A thin candidate facade's unique original function of the same name."""
        found = self.original_by_path_name.get((facade.path, facade.name), [])
        return (
            found[0]
            if len(found) == 1 and facade.end - facade.body_line <= 30
            else None
        )

    def through_facades(self, facades: list[Function]) -> None:
        """Facade, then its unique export, then the largest same-file callee."""
        origins: dict[str, set[int]] = defaultdict(set)
        for facade in facades:
            if (original := self.facade_original(facade)) is not None:
                for call in facade.calls:
                    if call.startswith("openttd_rust_"):
                        origins[call].add(original)
        for facade in facades:
            if (original := self.facade_original(facade)) is None:
                continue
            for call in facade.calls:
                if call.startswith("openttd_rust_") and len(origins[call]) == 1:
                    for export in self.by_name.get(call, []):
                        self.put(self.forwarded(export), original)

    def forwarded(self, export: int) -> int:
        """The export, or its largest same-file callee when that is larger."""
        function = self.rust[export]
        candidates = [
            other
            for call in function.calls
            for other in self.by_path[function.path]
            if self.rust[other].name == re.split(r"\.|::", call)[-1]
            and other != export
            and self.rust[other].name not in GENERIC
        ]
        largest = max(candidates, key=lambda i: self.rust[i].size, default=export)
        return largest if self.rust[largest].size > function.size else export

    def through_names(self) -> None:
        """Normalized name or documented original name in the matching module."""
        for index, function in enumerate(self.rust):
            if index in self.mapped or function.name.startswith("openttd_rust_"):
                continue
            family = crate_relative(function.path).parts[0].removesuffix(".rs")
            stems = (family, ALIASES.get(family))
            candidates = self.original_normalized.get(normalized(function.name), [])
            local = [
                i
                for i in candidates
                if PurePosixPath(self.original[i].path).stem in stems
            ]
            documented = {
                i
                for word in re.findall(r"\b[A-Z][A-Za-z0-9_:]+\b", function.doc)
                for i in self.original_by_name.get(word, [])
                if PurePosixPath(self.original[i].path).stem in stems
            }
            if len(local) == 1:
                self.put(index, local[0])
            elif len(documented) == 1:
                self.put(index, next(iter(documented)))
            elif len(candidates) == 1 and len(normalized(function.name)) >= 12:
                self.put(index, candidates[0])

    def by_hand(self) -> None:
        for index, function in enumerate(self.rust):
            for (suffix, name), key in MANUAL.items():
                found = self.original_by_path_name.get(key, [])
                if (
                    function.path.endswith(suffix)
                    and function.name == name
                    and len(found) == 1
                ):
                    self.put(index, found[0])

    def pairs(self) -> list[tuple[Function, Function]]:
        """One pair per original, through its largest mapped Rust body."""
        reverse: dict[int, list[int]] = defaultdict(list)
        for rust, original in self.mapped.items():
            reverse[original].append(rust)
        return [
            (
                self.rust[max(rust, key=lambda i: self.rust[i].size)],
                self.original[original],
            )
            for original, rust in reverse.items()
        ]


def comment_pairs(
    head: str, tests: set[str] | None = None
) -> list[tuple[Function, Function]]:
    """Rust bodies paired with original ones; test files pair with nothing."""
    baseline = baseline_commit(head)
    candidate = archive(head, RUST_ROOT, "src")
    rust = [
        function
        for path, data in sorted(candidate.items())
        if is_crate_source(path) and path not in (tests or ())
        for function in file_functions(path, data, "rust")
    ]
    facades = [
        function
        for path, data in sorted(candidate.items())
        if cpp_source(path) and b"openttd_rust_" in data
        for function in file_functions(path, data, "cpp")
    ]
    return Matcher(rust, original_functions(baseline), facades).pairs()


def file_functions(path: str, data: bytes, language: str) -> list[Function]:
    """functions() of one file without its Rust test functions."""
    return restored(
        per_file(
            f"{language} functions",
            path,
            data,
            lambda: [
                asdict(function)
                for function in functions(path, data, language, language == "cpp")
            ],
        )
    )


def restored(rows: list[dict[str, Any]]) -> list[Function]:
    """Functions from their stored form."""
    found = []
    for row in rows:
        values: dict[str, Any] = {**row}
        values["remarks"] = [Remark(**remark) for remark in row["remarks"]]
        found.append(Function(**values))
    return found


def original_functions(baseline: str) -> list[Function]:
    """Every function of the original, in path order."""
    rows = kept(
        baseline,
        "original functions",
        lambda commit: [
            asdict(function)
            for path, data in sorted(archive(commit, "src").items())
            if cpp_source(path)
            for function in functions(path, data, "cpp")
        ],
    )
    return restored(rows)


def baseline_commit(revision: str) -> str:
    """The original commit pinned by the revision's own baseline manifest."""
    manifest = subprocess.check_output(
        ["git", "show", f"{revision}:migration/baseline.json"], cwd=ROOT
    )
    return json.loads(manifest)["commit"]


def cpp_source(path: str) -> bool:
    return (
        path.startswith("src/")
        and "/3rdparty/" not in path
        and path.endswith((".cpp", ".h", ".hpp"))
    )


# Parameter and field names whose concept has a named type in the original.
CONCEPTS = {
    "TileIndex": "tile tile_index start_tile end_tile dest_tile target_tile source_tile from_tile to_tile new_tile old_tile next_tile cur_tile current_tile depot_tile station_tile tunnel_tile bridge_tile tile_from tile_to end_tile_index base_tile ref_tile reference_tile",
    "CompanyID/Owner": "owner new_owner old_owner company company_id current_company local_company company_owner previous_owner owner_id",
    "StationID": "station station_id source_station dest_station target_station last_station next_station from_station to_station via_station load_station unload_station station1 station2",
    "TownID": "town town_id closest_town nearest_town target_town",
    "VehicleID": "vehicle vehicle_id front_id last_vehicle_id first_vehicle_id next_vehicle_id",
    "EngineID": "engine engine_id first_engine engine_type_id",
    "IndustryID": "industry industry_id source_industry dest_industry target_industry",
    "GroupID": "group group_id parent_group parent_group_id",
    "OrderListID/VehicleOrderID": "order_id order_list_id order_index vehicle_order_id from_order to_order",
    "Other pool IDs": "depot_id object_id sign_id subsidy_id road_stop_id goal_id story_page_id story_page_element_id league_table_id league_table_element_id link_graph_id link_graph_job_id cargo_packet_id cargo_payment_id",
    "CargoID/Types/Label": "cargo cargo_id cargo_type cargo_types cargo_mask cargo_label cargo_type_mask",
    "Direction family": "dir direction diagdir diag_dir diag_direction exitdir enterdir exit_dir enter_dir exit_direction enter_direction reverse_direction reverse_dir",
    "Track": "track track_index origin_track",
    "TrackBits": "tracks trackbits track_bits reserved_tracks blocked_tracks reachable_tracks available_tracks",
    "Trackdir": "trackdir td track_dir new_td old_td origin_td",
    "TrackdirBits": "trackdirs trackdirbits trackdir_bits td_bits",
    "RoadType/RailType": "road_type roadtype rail_type railtype old_road_type new_road_type old_rail_type new_rail_type",
    "RoadTypes/RailTypes": "road_types rail_types compatible_roadtypes compatible_railtypes powered_roadtypes powered_railtypes",
    "RoadBits": "road_bits roadbits rb",
    "RoadTramType": "rtt road_tram_type",
    "Axis": "axis",
    "Slope/Foundation": "slope tile_slope old_slope new_slope foundation",
    "TileType": "tile_type tiletype",
    "StationType/RoadStopType/Facilities": "station_type stationtype stop_type road_stop_type facilities facility",
    "VehicleType": "vehicle_type veh_type vtype",
    "Price/Expenses": "price_index price_category expenses_type expense_type expenses",
    "StringID": "string_id strid error_id error_message_id text_id",
    "Command/flag domains": "command command_id cmd command_flags cmd_flags do_command_flags",
    "TransportType": "transport_type transport",
    "SignalType/Variant/State": "signal_type sigtype signal_variant signal_state",
    "Order/Load/Unload enums": "order_type non_stop_flags load_flags unload_flags depot_action depot_type",
    "Other domain masks": "animation_trigger random_trigger callback_id grf_id sprite_id sprite pal palette water_class landscape_type climate tree_ground roadside rail_ground rail_ground_type rail_tile_type",
}
CONCEPT = {
    name: concept for concept, names in CONCEPTS.items() for name in names.split()
}
INTEGER = re.compile(
    r"\b([a-z_][a-z_0-9]*)\s*:\s*((?:u|i)(?:8|16|32|64|128)|usize|isize)(?![\w:])"
)
WRAPPER = re.compile(
    r"#\[repr\(transparent\)\][^;{]*?\bstruct\s+(\w+)\s*\(\s*(?:pub(?:\([^)]*\))?\s+)?([^)]*)\)"
)
CONSTANT = re.compile(r"\bconst\s+([A-Z][A-Z_0-9]*)\s*:\s*([^=;\n]+)")
LITERALS = {
    "StringID CMD_ERROR literal": r"\.error\(\s*(?:0[xX][fF]{4}|65535)\s*\)",
    "Price immediate argument": r"\b(?:company::price|economy_func::get_price)\(\s*(?:0[xX][0-9a-fA-F_]+|[0-9_]+)\s*[,)]",
    "RoadStopType comparison literal": r"\bstop_type\s*(?:==|!=|>=|<=|>|<)\s*\d+\b",
    "TrackBits 0x0c/0x30 comparison": r"\btracks\s*==\s*0x(?:0[cC]|30)\b",
}


def homonym(name: str, kind: str) -> bool:
    """Reviewed names whose integer type shows another concept."""
    return (
        (name in ("tile", "vehicle", "station", "industry", "engine") and kind == "u8")
        or (name == "cargo" and kind != "u8")
        or (name == "sprite" and kind == "usize")
        or name == "expenses"
    )


@dataclass
class Site:
    """One row; `key` names its occurrence for `--compare` where the detail
    does not (a function in its scope), and `amount` is what can grow."""

    path: str
    line: int
    kind: str
    detail: str
    key: str = ""
    amount: int = 0

    @property
    def identity(self) -> str:
        return self.key or self.detail


def type_sites(path: str, source: str) -> list[Site]:
    """Bare-integer concept sites, wrappers, constants and literal sites outside tests.
    A parameter of an export shim is an `export integer`: the porting standards have
    exports pass base integers (#1411)."""
    if test_path(path):
        return []
    data = source.encode()
    root = PARSERS["rust"].parse(data).root_node
    code = production_code(data, root)
    shims = [
        range(parameters.start_byte, parameters.end_byte)
        for node in walk(root)
        if node.type == "function_item" and export_shim(node, data)
        if (parameters := node.child_by_field_name("parameters"))
    ]

    def line(match: re.Match[str]) -> int:
        return code.count("\n", 0, match.start()) + 1

    def integer(match: re.Match[str]) -> str:
        shim = any(match.start() in parameters for parameters in shims)
        return "export integer" if shim else "bare integer"

    sites = [
        Site(path, line(m), integer(m), f"{m[1]}: {m[2]} ({CONCEPT[m[1]]})")
        for m in INTEGER.finditer(code)
        if m[1] in CONCEPT and not homonym(m[1], m[2])
    ]
    sites += [
        Site(path, line(m), "wrapper", f"{m[1]}({m[2].strip()})")
        for m in WRAPPER.finditer(code)
    ]
    sites += [Site(path, line(m), "constant", m[1]) for m in CONSTANT.finditer(code)]
    for concept, pattern in LITERALS.items():
        sites += [
            Site(path, line(m), "literal", f"{concept}: {m[0]}")
            for m in re.finditer(pattern, code)
        ]
    return sites


LONG_PARAMETERS = 7


PATH_ATTRIBUTE = re.compile(r'#\[\s*path\s*=\s*"([^"]+)"\s*\]')


def module_files(path: str, node: Node, data: bytes) -> set[str]:
    """The files a `mod name;` item names: inside the inline modules around it,
    or where its `#[path]` attribute points."""
    file = PurePosixPath(path)
    inline = []
    current = node.parent
    while current:
        if current.type == "mod_item":
            inline.append(text(current.child_by_field_name("name"), data))
        current = current.parent
    stem = [] if file.name in ("lib.rs", "mod.rs", "main.rs") else [file.stem]
    directory = file.parent.joinpath(*stem, *reversed(inline))
    name = text(node.child_by_field_name("name"), data)
    for attribute in attributes(node, data):
        if found := PATH_ATTRIBUTE.match(attribute):
            # Outside inline modules a path is relative to the file's own folder.
            base = directory if inline else file.parent
            return {posixpath.normpath(PurePosixPath(base, found[1]))}
    return {str(directory / f"{name}.rs"), str(directory / name / "mod.rs")}


def declared_modules(path: str, source: str) -> tuple[bool, set[str], set[str]]:
    """Whether a file is test code by its path or inner attribute, and the module
    files its `mod name;` items declare, as (file, test modules, other modules)."""
    data = source.encode()
    root = PARSERS["rust"].parse(data).root_node
    whole = test_path(path) or any(
        child.type == "inner_attribute_item"
        and TEST_FILE_ATTRIBUTE.fullmatch(text(child, data))
        for child in root.children
    )
    tests: set[str] = set()
    others: set[str] = set()
    for node in walk(root):
        if node.type != "mod_item" or node.child_by_field_name("body") is not None:
            continue
        files = module_files(path, node, data)
        (tests if in_test(node, data, path) else others).update(files)
    return whole, tests, others


@cache  # The gate reads two trees that share most files.
def module_lists(path: str, source: str) -> tuple[bool, list[str], list[str]]:
    """declared_modules() in a form that JSON keeps."""
    whole, tests, others = declared_modules(path, source)
    return whole, sorted(tests), sorted(others)


def test_modules(rust: dict[str, str]) -> set[str]:
    """Paths of the test files: those a test `mod name;` declares (`#[cfg(test)]`
    or `in_test`'s other rules, read from the syntax tree), those `in_test`'s path
    rule names, those opening with `#![cfg(test)]`, and the modules they declare."""
    found: set[str] = set()
    children: dict[str, set[str]] = {}
    for path, source in rust.items():
        whole, tests, others = per_file(
            "modules", path, source.encode(), partial(module_lists, path, source)
        )
        found |= {*tests, *([path] if whole else [])}
        children[path] = set(others)
    pending = list(found)
    while pending:
        for child in children.get(pending.pop(), set()) - found:
            found.add(child)
            pending.append(child)
    return found


def long_functions(path: str, source: str) -> list[Site]:
    """Non-test Rust functions with more than LONG_PARAMETERS parameters, `self` included."""
    data = source.encode()
    found = []
    for node in walk(PARSERS["rust"].parse(data).root_node):
        parameters = node.child_by_field_name("parameters")
        if node.type != "function_item" or parameters is None:
            continue
        count = sum(
            p.type in ("parameter", "self_parameter", "variadic_parameter")
            for p in parameters.named_children
        )
        if count <= LONG_PARAMETERS or in_test(node, data, path):
            continue
        name = text(node.child_by_field_name("name"), data)
        head = text(node, data).split("fn ", 1)[0]
        if "no_mangle" in leading(node, data) or 'extern "C"' in head:
            kind = "ffi export"
        elif any(
            p.type == "parameter"
            and text(p.child_by_field_name("pattern"), data) == "flags"
            and re.fullmatch(
                r"u16|(?:[\w:]+::)?DoCommandFlags",
                text(p.child_by_field_name("type"), data),
            )
            for p in parameters.named_children
        ):
            kind = "command"
        else:
            kind = "helper"
        found.append(
            Site(
                path,
                node.start_point[0] + 1,
                kind,
                f"{name}: {count} parameters",
                scope(node, data),
                count,
            )
        )
    return found


LITERAL_NODES = ("string_literal", "raw_string_literal", "char_literal")


def production_code(data: bytes, root: Node) -> str:
    """The file's text with comments, literals and test items blanked, decoded
    byte for byte so that string offsets are the parser's byte offsets."""
    code = bytearray(data)

    def visit(node: Node) -> None:
        if node.type in (*COMMENTS, *LITERAL_NODES) or test_item(node, data):
            code[node.start_byte : node.end_byte] = re.sub(
                rb"[^\n]", b" ", code[node.start_byte : node.end_byte]
            )
            return
        for child in node.children:
            visit(child)

    visit(root)
    return code.decode("latin-1")


def test_marker(node: Node, data: bytes) -> bool:
    """Whether node is the `[cfg(test)]` or `[test]` of an attribute in a macro."""
    return node.type == "token_tree" and bool(
        TEST_ATTRIBUTE.match(f"#{text(node, data)}")
    )


def with_leading(node: Node) -> Node:
    """The first of the comments and attributes directly before node, or node."""
    leading_types = (*COMMENTS, "attribute_item")
    while (before := node.prev_sibling) and before.type in leading_types:
        node = before
    return node


def macro_tests(node: Node, data: bytes) -> Iterator[tuple[Node, Node]]:
    """The first and last token of each test item among the tokens of a `macro_rules!`
    body, which are no items: from its attribute to its first `;`, `,` or closing
    brace. One that reaches none of them stays."""
    children = iter(node.children)
    for child in children:
        mark = child.prev_sibling
        if not mark or mark.type != "#" or not test_marker(child, data):
            continue
        for last in children:
            if last.type in (";", ",") or text(last, data).startswith("{"):
                yield with_leading(mark), last
                break


def without_tests(source: str) -> list[str]:
    """The file's lines, blank ones left out, with each test item, the attributes
    and comments directly before it, removed."""
    data = source.encode()
    code = bytearray(data)
    tests: list[tuple[Node, Node]] = []
    waiting = [(PARSERS["rust"].parse(data).root_node, False)]
    while waiting:
        node, in_macro = waiting.pop()
        if test_item(node, data):
            tests.append((with_leading(node), node))
            continue
        if in_macro:
            tests += macro_tests(node, data)
        # A macro call's tokens are arguments, whose meaning the macro gives.
        in_macro |= node.type == "macro_definition"
        waiting += [(child, in_macro) for child in node.children]
    for first, last in tests:
        span = slice(first.start_byte, last.end_byte)
        code[span] = re.sub(rb"[^\n]", b" ", code[span])
    return [line.rstrip() for line in code.decode().splitlines() if line.strip()]


def game_code(base_ref: str, head: str) -> list[str]:
    """The files under rust/ that changed since the merge base in more than tests."""
    base = vcs.merge_base(base_ref, head, run=partial(vcs.git, cwd=ROOT))
    changed = vcs.git(
        *("diff", "--name-only", "--no-renames", "-z", base, head, "--", RUST_ROOT),
        cwd=ROOT,
    ).split("\0")[:-1]

    def game_lines(revision: str) -> dict[str, list[str]]:
        blobs = show_many(revision, {*crate_files(revision), *changed})
        sources = {path: text for path, text in blobs.items() if path.endswith(".rs")}
        tests = test_modules(sources)
        return {
            path: without_tests(blobs[path]) if path in sources else [blobs[path]]
            for path in changed
            if path in blobs and path not in tests
        }

    before, after = game_lines(base), game_lines(head)
    return [path for path in changed if before.get(path, []) != after.get(path, [])]


# Residue classes the gate checks in every Rust file of the crate (#901, #1221), keyed by identifier, never by line.
RESIDUE = (
    "raw adapter call",
    "export call",
    "execute flag",
    "scratch pool",
    "long command",
)
# Where the kept-fixture entries live, which their problems name.
KEPT = "tools/code-standards-inventory.py"


@dataclass(frozen=True)
class KeptFixtureCall:
    """An export call a crate file keeps because a kept native fixture observes the
    callee only through the export's symbol."""

    path: str
    callee: str
    fixture: str
    owner: str


# docs/porting.md#design-faults: where a kept native fixture supplies a callee only through
# a duplicate, the call stays on it and is residue for the pass that owns the fixture. Each
# entry is keyed by file and callee, never by line. The gate fails on an entry that matches
# no call or whose fixture is gone, so the fixture's owner deletes it with the fixture.
KEPT_FIXTURE_CALLS: tuple[KeptFixtureCall, ...] = ()


@dataclass(frozen=True)
class OriginalStatic:
    """A `GameState<Vec<...>>` static that is the original's own process-wide
    `std::vector` or `ReusableBuffer`, not a scratch pool the port added."""

    path: str
    static: str
    original: str


# Keyed by file and static. The gate fails on an entry that matches no such static,
# so whoever renames, moves or retires the static edits the entry (#1411).
ORIGINAL_STATICS = (
    OriginalStatic(
        "rust/openttd-gui/src/build_vehicle_gui.rs",
        "LAST_NAME",
        "src/build_vehicle_gui.cpp: last_name",
    ),
    OriginalStatic(
        "rust/openttd-gui/src/depot_gui.rs",
        "DETAILS",
        "src/depot_gui.cpp: details",
    ),
    OriginalStatic(
        "rust/openttd-gui/src/fios_gui.rs",
        "BACKGROUND_PATH",
        "src/fios_gui.cpp: path",
    ),
    OriginalStatic(
        "rust/openttd-gui/src/network_content_gui.rs",
        "CONTENT_TYPE_STRS",
        "src/network/network_content_gui.cpp: content_type_strs",
    ),
    OriginalStatic(
        "rust/openttd-gui/src/station_gui/join.rs",
        "DELETED_STATIONS_NEARBY",
        "src/station_gui.cpp: _deleted_stations_nearby",
    ),
    OriginalStatic(
        "rust/openttd-gui/src/station_gui/join.rs",
        "STATIONS_NEARBY_LIST",
        "src/station_gui.cpp: _stations_nearby_list",
    ),
    OriginalStatic(
        "rust/openttd-gui/src/vehicle_gui_base.rs",
        "LAST_NAME",
        "src/vehicle_gui.cpp: last_name",
    ),
    OriginalStatic(
        f"{RUST}/base_media_func.rs",
        "available_sets",
        "src/base_media_base.h: available_sets",
    ),
    OriginalStatic(
        f"{RUST}/base_media_func.rs",
        "duplicate_sets",
        "src/base_media_base.h: duplicate_sets",
    ),
    OriginalStatic(
        f"{RUST}/blitter/bpp8_optimized.rs",
        "TEMP_BUFFER",
        "src/blitter/8bpp_optimized.cpp: temp_buffer",
    ),
    OriginalStatic(
        f"{RUST}/linkgraph/overlay.rs",
        "TOOLTIP_EXTENSION",
        "src/linkgraph/linkgraph_gui.cpp: tooltip_extension",
    ),
    OriginalStatic(
        f"{RUST}/dedicated.rs",
        "LOG_FILE",
        "src/dedicated.cpp: _log_file",
    ),
    OriginalStatic(
        f"{RUST}/dedicated_v.rs",
        "WIN_CONSOLE_THREAD_BUFFER",
        "src/video/dedicated_v.cpp: _win_console_thread_buffer",
    ),
    OriginalStatic(
        f"{RUST}/driver.rs",
        "RESOLUTIONS",
        "src/driver.cpp: _resolutions",
    ),
    OriginalStatic(
        f"{RUST}/extmidi.rs",
        "COMMAND_TOKENS",
        "src/music/extmidi.h: command_tokens",
    ),
    OriginalStatic(
        f"{RUST}/highscore.rs",
        "HIGHSCORE_FILE",
        "src/highscore.cpp: _highscore_file",
    ),
    OriginalStatic(
        f"{RUST}/host.rs",
        "BROADCAST_LIST",
        "src/network/network.cpp: _broadcast_list",
    ),
    OriginalStatic(
        f"{RUST}/crashlog.rs",
        "MESSAGE",
        "src/crashlog.h: message",
    ),
    OriginalStatic(
        f"{RUST}/network_command.rs",
        "EXECUTION",
        "src/network/network_command.cpp: _local_execution_queue",
    ),
    OriginalStatic(
        f"{RUST}/network_command.rs",
        "WAIT",
        "src/network/network_command.cpp: _local_wait_queue",
    ),
    OriginalStatic(
        f"{RUST}/network_query.rs",
        "QUERIES",
        "src/network/network_query.h: queries",
    ),
    OriginalStatic(
        f"{RUST}/newgrf_badge_config.rs",
        "BADGE_CONFIG",
        "src/newgrf_badge_config.cpp: features",
    ),
    OriginalStatic(
        "rust/openttd-gui/src/signs_gui.rs",
        "DEFAULT_NAME",
        "src/signs_gui.cpp: default_name",
    ),
    OriginalStatic(
        f"{RUST}/social_integration.rs",
        "PLUGINS",
        "src/social_integration.cpp: _plugins",
    ),
    OriginalStatic(
        f"{RUST}/saveload/company_sl.rs",
        "LOAD_CHECK_COMPANIES",
        "src/fios.h: companies",
    ),
    OriginalStatic(
        f"{RUST}/saveload/waypoint_sl.rs",
        "OLD_WAYPOINTS",
        "src/saveload/waypoint_sl.cpp: _old_waypoints",
    ),
    OriginalStatic(
        f"{RUST}/newgrf_profiling.rs",
        "NEWGRF_PROFILERS",
        "src/newgrf_profiling.cpp: _newgrf_profilers",
    ),
    OriginalStatic(
        f"{RUST}/settings.rs",
        "SETTINGS_ERROR_LIST",
        "src/settings.cpp: _settings_error_list",
    ),
    OriginalStatic(
        f"{RUST}/console_cmds/scripts.rs",
        "SCHEDULED_MONTHLY_SCRIPT",
        "src/console_cmds.cpp: _scheduled_monthly_script",
    ),
    OriginalStatic(
        f"{RUST}/hotkeys.rs",
        "HOTKEYS_FILE",
        "src/hotkeys.cpp: _hotkeys_file",
    ),
    OriginalStatic(
        f"{RUST}/window/desc.rs",
        "WINDOWS_FILE",
        "src/window.cpp: _windows_file",
    ),
    OriginalStatic(
        f"{RUST}/window/list.rs",
        "CLOSED_WINDOWS",
        "src/window_gui.h: closed_windows",
    ),
    OriginalStatic(
        f"{RUST}/vehicle_gui.rs",
        "SUBTYPES",
        "src/vehicle_gui.cpp: subtypes",
    ),
    OriginalStatic(
        f"{RUST}/opengl.rs",
        "SHADER_LOG_BUF",
        "src/video/opengl.cpp: log_buf",
    ),
    OriginalStatic(
        f"{RUST}/opengl.rs",
        "PROGRAM_LOG_BUF",
        "src/video/opengl.cpp: log_buf",
    ),
    OriginalStatic(
        f"{RUST}/opengl.rs",
        "BUF_RGBA",
        "src/video/opengl.cpp: buf_rgba",
    ),
    OriginalStatic(
        f"{RUST}/opengl.rs",
        "BUF_PAL",
        "src/video/opengl.cpp: buf_pal",
    ),
    OriginalStatic(
        "rust/openttd-gui/src/train_gui.rs",
        "OVERLAYS",
        "src/train_gui.cpp: overlays",
    ),
    OriginalStatic(
        "rust/openttd-gui/src/train_gui.rs",
        "CARGO_SUMMARY",
        "src/train_gui.cpp: _cargo_summary",
    ),
    OriginalStatic(
        "rust/openttd-gui/src/roadveh_gui.rs",
        "OVERLAYS",
        "src/roadveh_gui.cpp: overlays",
    ),
)
# A file's own name for a `Vec` type.
VEC_ALIAS = re.compile(r"^\s*(?:pub(?:\([^)]*\))? )?type (\w+) = Vec<", re.M)
# Standard-library calls named like raw adapters, which no pass can retire.
STD_RAW = re.compile(
    r"(?:(?:std::boxed::)?Box|(?:std::rc::)?Rc|(?:std::sync::)?Arc)::(?:into|from)_raw"
)


def export_shim(node: Node, data: bytes) -> bool:
    """Whether the innermost function around node is an FFI export."""
    current: Node | None = node
    while current and current.type != "function_item":
        current = current.parent
    if current is None:
        return False
    head = text(current, data).split("fn ", 1)[0]
    return "no_mangle" in leading(current, data) or 'extern "C"' in head


def callee(call: Node, data: bytes) -> str:
    function = call.child_by_field_name("function")
    if function is not None and function.type == "field_expression":
        function = function.child_by_field_name("field")
    elif function is not None and function.type == "generic_function":
        function = function.child_by_field_name("function")
    return re.split(r"::|\.", text(function, data))[-1]


def residue(path: str, source: str) -> list[Site]:
    """Residue of one non-test Rust file, outside test code.

    Calls to a `*_raw` adapter (not the standard library's `into_raw` and
    `from_raw` of `Box`, `Rc` and `Arc`) or an `openttd_rust_*` export outside export shims,
    Rust-internal functions taking `execute: bool`, `GameState<Vec<...>>` scratch
    pools and commands over LONG_PARAMETERS parameters.
    """
    data = source.encode()
    found = [s for s in long_functions(path, source) if s.kind == "command"]
    found = [
        Site(s.path, s.line, "long command", s.detail.split(":")[0]) for s in found
    ]
    # Neither a path nor a name the file gives to a `Vec` type hides a pool (#1411), nor does an
    # array of them.
    vectors = "|".join(
        [
            "Vec\\s*<",
            "ReusableBuffer\\s*<",
            *(rf"{n}\s*>" for n in VEC_ALIAS.findall(source)),
        ]
    )
    pool = re.compile(rf"(?:\w+::)*GameState\s*<\s*\[?\s*(?:\w+::)*(?:{vectors})")
    for node in walk(PARSERS["rust"].parse(data).root_node):
        line = node.start_point[0] + 1
        if node.type == "call_expression":
            name = callee(node, data)
            kind = (
                "raw adapter call"
                if name.endswith("_raw")
                and not STD_RAW.fullmatch(
                    text(node.child_by_field_name("function"), data)
                )
                else "export call"
                if name.startswith("openttd_rust_")
                else None
            )
            if kind and not in_test(node, data, path) and not export_shim(node, data):
                found.append(Site(path, line, kind, name))
        elif node.type == "function_item":
            parameters = node.child_by_field_name("parameters")
            if parameters is None or in_test(node, data, path):
                continue
            if export_shim(node, data):
                continue
            if any(
                p.type == "parameter"
                and text(p.child_by_field_name("pattern"), data) == "execute"
                and text(p.child_by_field_name("type"), data) == "bool"
                for p in parameters.named_children
            ):
                name = text(node.child_by_field_name("name"), data)
                found.append(Site(path, line, "execute flag", name))
        elif node.type == "generic_type" and pool.match(text(node, data)):
            if not in_test(node, data, path):
                found.append(Site(path, line, "scratch pool", pool_name(node, data)))
    return sorted(found, key=lambda s: (s.line, s.kind))


def pool_name(node: Node, data: bytes) -> str:
    """The static, field or binding a `GameState<Vec<...>>` type declares."""
    item = node.parent
    while item and item.type not in (
        "static_item",
        "const_item",
        "field_declaration",
        "let_declaration",
    ):
        item = item.parent
    if item is None:
        return text(node, data)
    named = item.child_by_field_name("name") or item.child_by_field_name("pattern")
    return text(named, data)


def crate_files(revision: str) -> list[str]:
    """Every tracked Rust game-crate source at revision: the files the gate reads."""
    listed = subprocess.check_output(
        ["git", "ls-tree", "-r", "-z", "--name-only", revision, "--", RUST_ROOT],
        cwd=ROOT,
        text=True,
    )
    return [path for path in listed.split("\0") if is_crate_source(path)]


def show_many(revision: str, paths: Iterable[str]) -> dict[str, str]:
    return vcs.blobs(revision, paths, cwd=ROOT)


def show(revision: str, path: str) -> str | None:
    """A file's text at revision, or None where it does not exist."""
    return show_many(revision, (path,)).get(path)


def renamed_from(base: str, head: str, scope: str = RUST_ROOT) -> dict[str, str]:
    """Head path to base path for files under scope that Git sees as renamed."""
    # NUL-delimited, so Git quotes no path: status, then one path or, for a
    # rename or copy, the old path and the new one.
    fields = subprocess.check_output(
        ["git", "diff", "--name-status", "-z", "-M", base, head, "--", scope],
        cwd=ROOT,
        text=True,
    ).split("\0")
    renames, index = {}, 0
    while index < len(fields) and fields[index]:
        status = fields[index]
        if status[0] in "RC":
            if status[0] == "R":
                renames[fields[index + 2]] = fields[index + 1]
            index += 3
        else:
            index += 2
    return renames


def growth(path: str, before: str, after: str) -> list[Site]:
    """Residue sites a file gained, per class; a renamed occurrence is not growth."""
    old, new = residue(path, before), residue(path, after)
    found = []
    for kind in RESIDUE:
        was = [s.detail for s in old if s.kind == kind]
        now = [s for s in new if s.kind == kind]
        if len(now) <= len(was):
            continue
        added = []
        for site in now:
            if site.detail in was:
                was.remove(site.detail)
            else:
                added.append(site)
        found += added or now
    return found


def gate(base_ref: str, head: str) -> int:
    """Fail when a Rust file of the crate gains residue of a RESIDUE class (#901).

    A file's existing occurrences, read at the merge base, are its baseline; per
    class only growth fails, so renaming or moving an occurrence passes, and a
    file new since the base is compared with empty text (#1221). A test file, by its
    parent's declaration too, has no residue; one that becomes production code is
    compared with empty text (#1449).
    """
    base = stacked_base.gate_base(base_ref, head, run=partial(vcs.git, cwd=ROOT))
    files = crate_files(head)
    renames = renamed_from(base, head)
    head_paths = set(files) | {
        path for call in KEPT_FIXTURE_CALLS for path in (call.fixture, call.path)
    }
    head_blobs = show_many(head, head_paths)
    base_blobs = show_many(
        base, {renames.get(path, path) for path in files} | set(crate_files(base))
    )
    tests, base_tests = set[str](), set[str]()
    sources, base_sources = (
        {path: text for path, text in blobs.items() if is_crate_source(path)}
        for blobs in (head_blobs, base_blobs)
    )
    if sources != base_sources:
        tests, base_tests = test_modules(sources), test_modules(base_sources)
    # Each entry keeps one call: a second call of the same callee is new residue.
    kept = Counter((call.path, call.callee) for call in KEPT_FIXTURE_CALLS)
    failures = []
    for path in files:
        if (after := head_blobs.get(path)) is None or path in tests:
            continue
        was = renames.get(path, path)
        before = "" if was in base_tests else base_blobs.get(was, "")
        if before == after:
            continue
        for site in growth(path, before, after):
            key = (site.path, site.detail)
            if site.kind == "export call" and kept[key] > 0:
                kept[key] -= 1
            elif not original_static(site):
                failures.append(site)
    for site in failures:
        print(f"{site.path}:{site.line}: new {site.kind}: {site.detail}")
    expired = [
        *kept_fixture_problems(head, head_blobs),
        *original_static_problems(head_blobs),
    ]
    for problem in expired:
        print(problem)
    print(
        f"Residue gate: {len(files)} Rust crate files under {RUST_ROOT}/, "
        f"{len(failures)} new residue sites, {len(expired)} expired entries"
    )
    return int(bool(failures or expired))


def original_static(site: Site) -> bool:
    """Whether a scratch pool is one of the original's own statics."""
    return site.kind == "scratch pool" and any(
        (site.path, site.detail) == (e.path, e.static) for e in ORIGINAL_STATICS
    )


def original_static_problems(head_blobs: dict[str, str]) -> list[str]:
    """Each original-static entry that names no `GameState<Vec<...>>` at head."""
    return [
        f"{KEPT}: original static {entry.path} -> {entry.static} "
        f"({entry.original}): matches no static; delete the entry"
        for entry in ORIGINAL_STATICS
        if not any(
            site.kind == "scratch pool" and site.detail == entry.static
            for site in residue(entry.path, head_blobs.get(entry.path, ""))
        )
    ]


def kept_fixture_problems(
    head: str, head_blobs: dict[str, str] | None = None
) -> list[str]:
    """Each kept-fixture entry whose fixture or calling file is gone at head, or whose file
    there does not hold exactly one call of its callee."""
    if head_blobs is None:
        head_blobs = show_many(
            head,
            {path for call in KEPT_FIXTURE_CALLS for path in (call.fixture, call.path)},
        )
    problems = []
    for call in KEPT_FIXTURE_CALLS:
        where = f"{KEPT}: kept-fixture call {call.path} -> {call.callee} ({call.owner})"
        if call.fixture not in head_blobs:
            problems.append(
                f"{where}: fixture {call.fixture} is gone; delete the entry"
            )
            continue
        source = head_blobs.get(call.path)
        calls = (
            0
            if source is None
            else sum(
                site.kind == "export call" and site.detail == call.callee
                for site in residue(call.path, source)
            )
        )
        if calls == 0:
            problems.append(f"{where}: matches no call; delete the entry")
        elif calls > 1:
            problems.append(f"{where}: {calls} calls; the entry keeps one")
    return problems


SERVICE = re.compile(r'\bextern\s*"C"\s*fn\b')
PRIMITIVE = re.compile(r"[iu](?:8|16|32|64|128|size)")
QUERIES = {
    "service call": (
        "(call_expression function: (parenthesized_expression"
        " (field_expression field: (field_identifier) @field)))"
    ),
    "service field": "(field_declaration name: (field_identifier) @name) @field",
}


def captures(query: str, node: Node) -> dict[str, list[Node]]:
    compiled = tree_sitter.Query(PARSERS["rust"].language, query)
    return tree_sitter.QueryCursor(compiled).captures(node)


@dataclass
class Services:
    """The crate's `extern "C" fn` fields and the non-test sites that call them."""

    signatures: dict[str, set[str]] = field(default_factory=lambda: defaultdict(set))
    tables: dict[str, int] = field(default_factory=lambda: defaultdict(int))
    calls: dict[str, list[tuple[str, int]]] = field(
        default_factory=lambda: defaultdict(list)
    )

    def stored(self) -> dict[str, Any]:
        signatures = {name: sorted(kinds) for name, kinds in self.signatures.items()}
        return {"signatures": signatures, "tables": self.tables, "calls": self.calls}

    @classmethod
    def read(cls, value: dict[str, Any]) -> "Services":
        signatures = {name: set(kinds) for name, kinds in value["signatures"].items()}
        calls = {
            name: [(path, line) for path, line in sites]
            for name, sites in value["calls"].items()
        }
        return cls(signatures, value["tables"], calls)


_ABI_GENERATOR: ModuleType | None = None


def _abi_generator() -> ModuleType:
    """Load `tools/generate-abi.py` once so `service_table!` field parsing stays single-source."""
    global _ABI_GENERATOR
    if _ABI_GENERATOR is None:
        spec = importlib.util.spec_from_file_location(
            "generate_abi", Path(__file__).with_name("generate-abi.py")
        )
        if spec is None or spec.loader is None:
            raise RuntimeError("failed to load tools/generate-abi.py")
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        _ABI_GENERATOR = module
    return _ABI_GENERATOR


def service_table_fields(
    root: Node, data: bytes
) -> Iterator[tuple[str, str, int, Node]]:
    """Yield `(field_name, field_type, line, macro_node)` for fields in `service_table!`."""
    abi = _abi_generator()
    for node in walk(root):
        if node.type != "macro_invocation":
            continue
        macro = text(node.child_by_field_name("macro"), data)
        if macro != "service_table" and not macro.endswith("::service_table"):
            continue
        tree = next((c for c in node.children if c.type == "token_tree"), None)
        if tree is None:
            continue
        raw = text(tree, data)
        if len(raw) < 2:
            continue
        inner = raw[1:-1]
        uncommented, code = abi.mask_source(inner)
        base_line = tree.start_point[0] + 1
        for name, kind, offset in abi.service_table_fields_in_block(uncommented, code):
            line = base_line + inner.count("\n", 0, offset)
            yield name, kind, line, node


def services(rust: dict[str, str], tests: set[str]) -> Services:
    found = Services()
    for path, source in sorted(rust.items()):
        data = source.encode()
        fields, calls = per_file(
            "services", path, data, partial(file_services, path, data)
        )
        for name, kind in fields:
            found.signatures[name].add(kind)
            found.tables[name] += 1
        for name, line in calls if path not in tests else []:
            found.calls[name].append((path, line))
    return found


def file_services(
    path: str, data: bytes
) -> tuple[list[tuple[str, str]], list[tuple[str, int]]]:
    """One file's service fields with their types, and the calls of any field
    outside its test code with their lines."""
    root = PARSERS["rust"].parse(data).root_node
    declared = [
        (
            text(node.child_by_field_name("name"), data),
            text(node.child_by_field_name("type"), data),
        )
        for node in captures(QUERIES["service field"], root).get("field", [])
    ]
    declared += [(name, kind) for name, kind, _, _ in service_table_fields(root, data)]
    fields = [
        (name, " ".join(kind.split()))
        for name, kind in declared
        if SERVICE.search(kind)
    ]
    calls = [
        (text(node, data), node.start_point[0] + 1)
        for node in captures(QUERIES["service call"], root).get("field", [])
        if not in_test(node, data, path)
    ]
    return fields, calls


def one_call_services(found: Services, paths: set[str]) -> list[Site]:
    """Service fields that the given files call from the crate's only call site."""
    rows = []
    for name, sites in found.calls.items():
        if name not in found.signatures or len(sites) != 1 or sites[0][0] not in paths:
            continue
        path, line = sites[0]
        signature = " | ".join(sorted(found.signatures[name]))
        tables = found.tables[name]
        also = f"; declared in {tables} tables" if tables > 1 else ""
        rows.append(Site(path, line, "one-call service", f"{name} ({signature}{also})"))
    return sorted(rows, key=lambda s: (s.detail.split(" ", 1)[1], s.path, s.line))


def parameter_names(node: Node, data: bytes) -> set[str]:
    parameters = node.child_by_field_name("parameters")
    names = {"self"}
    for parameter in parameters.named_children if parameters else []:
        pattern = parameter.child_by_field_name("pattern")
        if pattern is not None:
            names.add(text(pattern, data).removeprefix("mut "))
    return names


# A wrapper's constructor: `TileIndex(raw)`, `TileIndex::from_base(raw)` or
# `Trackdir::from_underlying(raw)`.
CONSTRUCTOR = re.compile(r"(?:\w+::)*[A-Z]\w*(?:::from_(?:base|underlying))?")
# A wrapper's accessor: `.0`, `.base()` or `.to_underlying()`.
ACCESSORS = ("base", "to_underlying")


def unwrapped(node: Node, data: bytes) -> Node | None:
    """The wrapper an accessor reads (`x.0`, `x.base()`, `x.to_underlying()`), or None."""
    if node.type == "field_expression":
        if text(node.child_by_field_name("field"), data) == "0":
            return node.child_by_field_name("value")
        return None
    if node.type != "call_expression":
        return None
    function = node.child_by_field_name("function")
    arguments = node.child_by_field_name("arguments")
    if (
        function is None
        or function.type != "field_expression"
        or arguments is None
        or arguments.named_children
        or text(function.child_by_field_name("field"), data) not in ACCESSORS
    ):
        return None
    return function.child_by_field_name("value")


def forwarded_argument(node: Node, data: bytes, names: set[str]) -> bool:
    """A parameter, or a wrapper constructor of one such as `TileIndex(tile)` or
    `TileIndex::from_base(tile)`."""
    if node.type in ("identifier", "self"):
        return text(node, data) in names
    if node.type != "call_expression":
        return False
    function = node.child_by_field_name("function")
    arguments = node.child_by_field_name("arguments")
    inner = arguments.named_children if arguments else []
    return (
        function is not None
        and CONSTRUCTOR.fullmatch(text(function, data)) is not None
        and len(inner) == 1
        and forwarded_argument(inner[0], data, names)
    )


def adapter_callee(only: Node, data: bytes, names: set[str]) -> str | None:
    """The callee a one-expression body forwards its parameters to, as written
    (`other::foo`, `self.foo`), or None."""
    node: Node | None = unwrapped(only, data) or only
    if node is None or node.type != "call_expression":
        return None
    function = node.child_by_field_name("function")
    arguments = node.child_by_field_name("arguments")
    if function is None or arguments is None:
        return None
    if function.type == "field_expression":
        receiver = function.child_by_field_name("value")
        if receiver is None or text(receiver, data) not in names:
            return None
    elif function.type not in ("identifier", "scoped_identifier"):
        return None
    if all(forwarded_argument(a, data, names) for a in arguments.named_children):
        return text(function, data)
    return None


def unsuffixed_adapter(node: Node, data: bytes) -> str | None:
    """A function that only forwards to another, under a name without `_raw`."""
    name = text(node.child_by_field_name("name"), data)
    body = node.child_by_field_name("body")
    head = text(node, data).split("fn ", 1)[0]
    if name.endswith("_raw") or body is None or 'extern "C"' in head:
        return None
    holder = node.parent and node.parent.parent
    trait = holder.child_by_field_name("trait") if holder else None
    if (name, text(trait, data)) in (
        ("default", "Default"),
        ("default", "std::default::Default"),
        ("drop", "Drop"),
        ("drop", "std::ops::Drop"),
    ):
        return None  # The language's name for it.
    statements = [c for c in body.named_children if c.type not in COMMENTS]
    if len(statements) != 1:
        return None
    (only,) = statements
    if only.type == "expression_statement" and only.named_children:
        only = only.named_children[0]
    callee = adapter_callee(only, data, parameter_names(node, data))
    # Only the function itself is not another: `other::foo` and `w.foo` are.
    recursion = (name, f"self.{name}", f"Self::{name}")
    return name if callee is not None and callee not in recursion else None


def function_rows(path: str, node: Node, data: bytes) -> list[Site]:
    """An unsuffixed adapter or an integer flag set that a function item is."""
    line = node.start_point[0] + 1
    rows = []
    if name := unsuffixed_adapter(node, data):
        rows.append(Site(path, line, "unsuffixed adapter", name))
    head = text(node, data).split("fn ", 1)[0]
    name = text(node.child_by_field_name("name"), data)
    returned = text(node.child_by_field_name("return_type"), data)
    if "flags" in name and PRIMITIVE.fullmatch(returned) and 'extern "C"' not in head:
        rows.append(Site(path, line, "integer flag set", name))
    return rows


def hand_built_bit(node: Node, data: bytes) -> bool:
    """`1 << X.0`, `1 << X.base()` or `1 << X.to_underlying()`, including inside a
    bitset's own `Self(1 << ...)` constructor (raw shifts abort on out-of-width values in
    release builds; use `impl_enum_bitset!` or `base_bitset_type` instead)."""
    return bool(
        re.fullmatch(
            r"1\w*\s*<<\s*\(?[\w.:]+\.(?:0|base\(\)|to_underlying\(\))\)?"
            r"(?:\s+as\s+\w+)?",
            text(node, data),
        )
    )


def _macro_flag_rows(path: str, root: Node, data: bytes) -> list[Site]:
    return [
        Site(path, line, "integer flag set", name)
        for name, kind, line, macro_node in service_table_fields(root, data)
        if "flags" in name
        and PRIMITIVE.fullmatch(kind)
        and not in_test(macro_node, data, path)
    ]


def flag_rows(path: str, source: str) -> list[Site]:
    """Unsuffixed adapters, hand-built flag bits and integer flag sets of one file."""
    data = source.encode()
    root = PARSERS["rust"].parse(data).root_node
    rows = []
    for node in walk(root):
        line = node.start_point[0] + 1
        if node.type == "function_item":
            if not in_test(node, data, path):
                rows += function_rows(path, node, data)
        elif node.type == "field_declaration":
            name = text(node.child_by_field_name("name"), data)
            kind = text(node.child_by_field_name("type"), data)
            if "flags" in name and PRIMITIVE.fullmatch(kind):
                if not in_test(node, data, path):
                    rows.append(Site(path, line, "integer flag set", name))
        elif node.type == "binary_expression" and hand_built_bit(node, data):
            if not in_test(node, data, path):
                rows.append(Site(path, line, "hand-built flag bit", text(node, data)))
    rows += _macro_flag_rows(path, root, data)
    return rows


def candidate_rows(
    revision: str, rust: dict[str, str], paths: set[str], tests: set[str]
) -> Iterator[Site]:
    """Each candidate row of the given files, as it is found."""
    for path in sorted(paths):
        yield from flag_rows(path, rust[path])
    found = kept(revision, "services", lambda _: services(rust, tests).stored())
    yield from one_call_services(Services.read(found), paths)


def show_row(site: Site, prefix: str = "") -> None:
    print(f"{site.path}:{site.line}: {prefix}{site.kind}: {site.detail}", flush=True)


def listed_rows(
    revision: str,
    rust: dict[str, str],
    paths: set[str],
    tests: set[str],
    shown: bool,
) -> list[Site]:
    """The residue classes of paths, except long commands, then the candidates."""
    rows = []
    for path in sorted(paths):
        for site in residue(path, rust[path]):
            if site.kind != "long command" and not original_static(site):
                rows.append(site)
                if shown:
                    show_row(site)
    for site in candidate_rows(revision, rust, paths, tests):
        rows.append(site)
        if shown:
            show_row(site)
    return rows


def file_rows(
    rust: dict[str, str], paths: list[str], tests: set[str], shown: bool
) -> tuple[list[Site], list[Site]]:
    """The type sites and long functions of paths, printing every row when shown.

    Each row prints as soon as it is found, cheapest first and before the slow
    comment pairing: a run a harness yields to the background has shown its rows.
    """
    sites, long = [], []
    for path in paths:
        if path in tests:
            continue
        found = sorted(type_sites(path, rust[path]), key=lambda s: s.line)
        sites += found
        for site in found if shown else []:
            if site.kind in ("bare integer", "export integer", "literal"):
                show_row(site)
    for path in paths:
        if path in tests:
            continue
        found = long_functions(path, rust[path])
        long += found
        for site in found if shown else []:
            show_row(site, "long ")
    return sites, long


@dataclass
class Measure:
    """One revision's rows for the measured files; `listed` (residue and
    candidates) is filled only when files were named."""

    revision: str
    pairs: int
    sites: list[Site]
    long: list[Site]
    listed: list[Site]
    missing: list[Site]

    def rows(self) -> list[Site]:
        """Every row under the name --compare counts it by."""
        long = [
            Site(s.path, s.line, f"long {s.kind}", s.detail, s.key, s.amount)
            for s in self.long
        ]
        return [*self.missing, *self.sites, *long, *self.listed]


def rust_sources(revision: str) -> dict[str, str]:
    """Every tracked Rust file under rust/ at revision."""
    return {
        path: data.decode()
        for path, data in archive(revision, "rust").items()
        if path.endswith(".rs")
    }


# The words a comment needs to be found in another Rust file (#1340).
DISTINCT_WORDS = 4


def missing_lines(
    rust: Function,
    original: Function,
    held: Callable[[str], list[Remark]],
    crate_words: Callable[[], str],
) -> int:
    """The original body's comment lines that its Rust body lacks and that
    neither the Rust file nor the candidate's copy of the C++ file holds, nor,
    for a comment of DISTINCT_WORDS or more, the rest of the crate."""
    difference = original.comments - rust.comments
    if difference <= 0:
        return 0
    kept = [
        f" {remark.words} "
        for path in (rust.path, original.path)
        for remark in held(path)
    ]
    absent = sum(
        remark.lines
        for remark in original.remarks
        if not any(f" {remark.words} " in words for words in kept)
        and not (
            len(remark.words.split()) >= DISTINCT_WORDS
            and f" {remark.words} " in crate_words()
        )
    )
    return min(difference, absent)


def missing_rows(
    revision: str, selected: set[str] | None, tests: set[str]
) -> tuple[int, list[Site]]:
    """The selected files' matched bodies' count and those of them that lack
    original comment lines."""
    found = kept(revision, "comments", lambda commit: tree_comments(commit, tests))
    return (
        sum(selected is None or path in selected for path in found["matched"]),
        [
            Site(**row)
            for row in found["missing"]
            if selected is None or row["path"] in selected
        ],
    )


def tree_comments(revision: str, tests: set[str]) -> dict[str, Any]:
    """The Rust path of each matched body, and the whole tree's rows of those that
    lack original comment lines."""
    pairs = comment_pairs(revision, tests)
    files = archive(revision, RUST_ROOT, "src")

    @cache
    def held(path: str) -> list[Remark]:
        """The comments of a candidate file; none where the file is retired."""
        data = files.get(path, b"")
        language = "rust" if path.endswith(".rs") else "cpp"
        rows = per_file(
            "remarks",
            path,
            data,
            lambda: [
                asdict(remark)
                for remark in remarks(PARSERS[language].parse(data).root_node, data)
            ],
        )
        return [Remark(**row) for row in rows]

    @cache
    def crate_words() -> str:
        """Every comment of the game's crates outside test files, one a line."""
        return "\n".join(
            f" {remark.words} "
            for path in sorted(files)
            if is_crate_source(path)
            if path not in tests
            for remark in held(path)
        )

    rows = [
        Site(
            r.path,
            r.line,
            "missing comment lines",
            f"{lines} ({r.name}; original {o.path}:{o.line} {o.name})",
            r.scope,
            lines,
        )
        for r, o in pairs
        if (lines := missing_lines(r, o, held, crate_words))
    ]
    rows.sort(key=lambda s: (s.path, s.line))
    return {
        "matched": [r.path for r, _ in pairs],
        "missing": [asdict(row) for row in rows],
    }


def measure(
    revision: str, tree: dict[str, str], selected: set[str] | None, shown: bool
) -> Measure:
    """The inventory of selected files (None for the whole tree) at revision.

    Shown, it prints each named file's rows as they are found, before the slow
    comment pairing.
    """
    rust = {path: source for path, source in tree.items() if is_crate_source(path)}
    measured = [path for path in sorted(rust) if selected is None or path in selected]
    tests = set(kept(revision, "tests", lambda _: sorted(test_modules(tree))))
    rows = shown and selected is not None
    sites, long = file_rows(rust, measured, tests, rows)
    listed = (
        listed_rows(revision, rust, set(measured) - tests, tests, rows)
        if selected is not None
        else []
    )
    # Test modules included: an allow in one is as wide as anywhere.
    macros: frozenset[str] = (
        frozenset(kept(revision, "macros", lambda _: sorted(unsafe_macros(rust))))
        if selected is not None
        else frozenset()
    )
    for path in measured if selected is not None else []:
        for site in unsafe_allow_rows(path, rust[path], macros):
            listed.append(site)
            if rows:
                show_row(site)
    pairs, missing = missing_rows(revision, selected, tests)
    if rows:
        for site in missing:
            show_row(site)
    return Measure(revision, pairs, sites, long, listed, missing)


def totals_line(found: Measure) -> str:
    counts = {
        kind: sum(s.kind == kind for s in found.sites)
        for kind in ("bare integer", "export integer", "wrapper", "constant", "literal")
    }
    long = found.long
    return (
        f"Code-standards inventory at {found.revision}: {found.pairs} matched bodies, "
        f"{sum(s.amount for s in found.missing)} missing comment lines, "
        f"{counts['bare integer']} bare-integer sites outside export shims, "
        f"{counts['export integer']} in them, {counts['wrapper']} wrappers, "
        f"{counts['constant']} named constants, {counts['literal']} literal sites, "
        f"{len(long)} functions over {LONG_PARAMETERS} parameters "
        f"({sum(s.kind == 'ffi export' for s in long)} FFI exports, "
        f"{sum(s.kind == 'helper' for s in long)} helpers, "
        f"{sum(s.kind == 'command' for s in long)} commands)"
    )


# --compare's rows, in table order; missing comment lines count their lines.
COMPARED = (
    "missing comment lines",
    "bare integer",
    "export integer",
    "wrapper",
    "constant",
    "literal",
    "long ffi export",
    "long helper",
    "long command",
    "raw adapter call",
    "export call",
    "execute flag",
    "scratch pool",
    "one-call service",
    "unsuffixed adapter",
    "hand-built flag bit",
    "integer flag set",
    "unsafe_code allow over safe items",
    "unsafe_code allow on a safe item",
)


def allowed_lints(attribute: Node, data: bytes) -> set[str]:
    """The lints an `allow(...)` or `expect(...)` attribute names: its argument
    list's own identifiers, not those inside comments, strings or a `reason`,
    and not the second half of a tool path such as `clippy::x`."""
    kinds = [child for child in attribute.named_children if child.type not in COMMENTS]
    if len(kinds) != 2 or text(kinds[0], data) not in ("allow", "expect"):
        return set()
    names = set()
    for child in kinds[1].children:
        before = child.prev_sibling
        if child.type == "identifier" and (before is None or before.type != "::"):
            names.add(text(child, data))
    return names


def module_unsafe_allows(path: str, source: str) -> list[Site]:
    """Each `#![allow(...)]` at the top level of a file that names `unsafe_code`.

    The parser reads the attributes, so comments and the inner attributes of
    an inline `mod` do not count, and spacing such as `# ! [allow(...)]` does.
    """
    data = source.encode()
    rows = []
    for node in PARSERS["rust"].parse(data).root_node.named_children:
        if node.type != "inner_attribute_item":
            continue
        attributes = [c for c in node.named_children if c.type == "attribute"]
        if attributes and "unsafe_code" in allowed_lints(attributes[0], data):
            rows.append(
                Site(path, node.start_point[0] + 1, "module unsafe_code allow", "")
            )
    return rows


# Attribute names that need `unsafe_code`: `#[unsafe(...)]` and the three it wraps.
UNSAFE_ATTRIBUTES = frozenset({"unsafe", "no_mangle", "export_name", "link_section"})
ALLOWED_ITEMS = ("function_item", "const_item", "static_item")
ALLOWED_PARENTS = ("impl_item", "trait_item", "mod_item")


def outer_attributes(node: Node) -> list[Node]:
    """The `attribute` nodes of the attribute items directly before an item."""
    found = []
    previous = node.prev_named_sibling
    while previous and previous.type in (*COMMENTS, "attribute_item"):
        found += [c for c in previous.named_children if c.type == "attribute"]
        previous = previous.prev_named_sibling
    return found


def macro_name(node: Node, data: bytes) -> str:
    """A macro invocation's name, the last segment of a path such as `crate::m`."""
    return text(node.child_by_field_name("macro"), data).rsplit("::", 1)[-1]


def unsafe_macros(rust: dict[str, str]) -> frozenset[str]:
    """The crate's `macro_rules!` names whose every definition holds an `unsafe`
    token. A name that also has a definition without one, or that a `use ... as
    NAME` gives another item, is left out: a call is not resolved to its
    definition, so where another callee is possible it keeps its candidate row."""
    unsafe: set[str] = set()
    other: set[str] = set()
    for path, source in rust.items():
        data = source.encode()
        named = per_file("macros", path, data, partial(file_macros, data))
        unsafe.update(named[0])
        other.update(named[1])
    return frozenset(unsafe - other)


def file_macros(data: bytes) -> tuple[list[str], list[str]]:
    """One file's macro names whose definition holds an `unsafe` token, and its
    other macros' names with the aliases its `use` items give."""
    unsafe: list[str] = []
    other: list[str] = []
    for node in walk(PARSERS["rust"].parse(data).root_node):
        if node.type == "macro_definition":
            found = any(inner.type == "unsafe" for inner in walk(node))
            (unsafe if found else other).append(
                text(node.child_by_field_name("name"), data)
            )
        elif node.type == "use_as_clause":
            other.append(text(node.child_by_field_name("alias"), data))
    return unsafe, other


def needs_unsafe(node: Node, data: bytes, macros: frozenset[str]) -> bool:
    """Whether an item needs `unsafe_code`: an `unsafe` token in its syntax tree,
    which comments and strings never hold (blocks, `unsafe fn`, `unsafe impl`,
    `unsafe extern`, macro arguments), a call of one of the crate's macros
    whose definition holds one, or an attribute in UNSAFE_ATTRIBUTES on it or
    inside it. Any other macro that expands to `unsafe` is not seen."""
    attributes = outer_attributes(node)
    for inner in walk(node):
        if inner.type == "unsafe" or (
            inner.type == "macro_invocation" and macro_name(inner, data) in macros
        ):
            return True
        if inner.type == "attribute":
            attributes.append(inner)
    return any(
        text(attribute.named_children[0], data) in UNSAFE_ATTRIBUTES
        for attribute in attributes
        if attribute.named_children
    )


def unsafe_allow_rows(
    path: str, source: str, macros: frozenset[str] = frozenset()
) -> list[Site]:
    """Candidate rows for outer `unsafe_code` allows wider than what needs them.

    An allow on an `impl`, `trait` or inline `mod` where some member item needs
    none, unless the parent is itself an `unsafe impl` or `unsafe trait`, which
    cannot carry it more narrowly; and one on a function, constant or static
    that needs none. A row's identity is its item, never its line, so an allow
    that only moved is not new. Candidates, not residue: needs_unsafe sees only
    the macros `macros` names (unsafe_macros) expand to `unsafe`.
    """
    data = source.encode()
    rows = []
    for node in walk(PARSERS["rust"].parse(data).root_node):
        allows = [
            attribute
            for attribute in outer_attributes(node)
            if "unsafe_code" in allowed_lints(attribute, data)
        ]
        if node.type not in (*ALLOWED_PARENTS, *ALLOWED_ITEMS) or not allows:
            continue
        name = scope(node, data)
        if node.type == "impl_item":
            kind = " ".join(text(node.child_by_field_name("type"), data).split())
            trait = node.child_by_field_name("trait")
            name += f"impl {text(trait, data)} for {kind}" if trait else f"impl {kind}"
        line = allows[0].start_point[0] + 1
        if node.type in ALLOWED_ITEMS:
            if not needs_unsafe(node, data, macros):
                rows.append(Site(path, line, "unsafe_code allow on a safe item", name))
            continue
        body = node.child_by_field_name("body")
        if body is None or any(child.type == "unsafe" for child in node.children):
            continue
        members = [
            child
            for child in body.named_children
            if child.type not in (*COMMENTS, "attribute_item", "inner_attribute_item")
        ]
        needing = sum(needs_unsafe(member, data, macros) for member in members)
        if needing < len(members):
            rows.append(
                Site(
                    path,
                    line,
                    "unsafe_code allow over safe items",
                    f"{name}: {needing} of {len(members)} items need it",
                    name,
                    len(members) - needing,
                )
            )
    return rows


def count(rows: list[Site], kind: str) -> int:
    chosen = [row for row in rows if row.kind == kind]
    return (
        sum(row.amount for row in chosen)
        if kind == "missing comment lines"
        else len(chosen)
    )


def changed_rows(
    before: list[Site], after: list[Site]
) -> list[tuple[Site, Site | None]]:
    """Head rows of one file with no base row of the same kind and identity, and
    those whose amount grew, paired with the base row they grew from.

    Lines never pair rows, so an occurrence that only moved is not new, and one
    replaced by another of a new name is new however the counts compare.
    """
    unpaired: dict[tuple[str, str], list[Site]] = defaultdict(list)
    for row in before:
        unpaired[row.kind, row.identity].append(row)
    found: list[tuple[Site, Site | None]] = []
    for row in after:
        same = unpaired[row.kind, row.identity]
        if not same:
            found.append((row, None))
            continue
        base = same.pop(0)
        if row.amount > base.amount:
            found.append((row, base))
    return found


def compared_files(
    before: dict[str, str], after: dict[str, str], renames: dict[str, str]
) -> list[str]:
    """Rust game-crate files at head that the base lacks or whose text changed."""
    return sorted(
        path
        for path, source in after.items()
        if is_crate_source(path) and before.get(renames.get(path, path)) != source
    )


def show_unmeasured(files: list[str]) -> None:
    """Name each file asked for that measure() leaves out, so that its zeros do
    not read as a clean result."""
    for path in files:
        if not is_crate_source(path):
            print(f"{path}: not measured: outside the game crates")


def compare(base_ref: str, head: str, files: list[str]) -> int:
    """Print the inventory of a pass's files at the merge base and at head, and
    the rows new or grown at head. It reports and gates nothing."""
    commit = commit_cache.resolved(head)
    base = subprocess.check_output(
        ["git", "merge-base", base_ref, commit], cwd=ROOT, text=True
    ).strip()
    renames = renamed_from(base, commit, "rust")
    show_unmeasured(files)
    after_tree = rust_sources(commit)
    before_tree = rust_sources(base)
    selected = files or compared_files(before_tree, after_tree, renames)
    if unknown := set(selected) - set(after_tree):
        sys.exit(f"not a Rust source at {head}: {', '.join(sorted(unknown))}")
    if not selected:
        print(f"No Rust file under {GAME_CRATES} changed between {base} and {head}.")
        return 0
    paths = {path: renames.get(path, path) for path in selected}
    before = measure(
        base, before_tree, set(paths.values()) & set(before_tree), False
    ).rows()
    after = measure(commit, after_tree, set(selected), False).rows()
    print(f"Inventory at the merge base {base} and at {head} of:")
    for path in sorted(paths):
        renamed = f" (at the base {paths[path]})" if paths[path] != path else ""
        print(f"- {path}{renamed}")
    print("\n| Row | Base | Head |\n| --- | ---: | ---: |")
    for kind in COMPARED:
        old, new = count(before, kind), count(after, kind)
        if old or new:
            print(f"| {kind} | {old} | {new} |")
    added = {path for path in selected if paths[path] not in before_tree}
    allows = [
        row
        for path in sorted(added)
        for row in module_unsafe_allows(path, after_tree[path])
    ]
    if allows:
        print(
            f"\n{len(allows)} module-scope `unsafe_code` allows in files this branch adds:"
        )
        for row in allows:
            print(f"{row.path}:{row.line}: {row.kind}")
    changed = [
        pair
        for path in sorted(paths)
        for pair in sorted(
            changed_rows(
                [row for row in before if row.path == paths[path]],
                [row for row in after if row.path == path],
            ),
            key=lambda pair: pair[0].line,
        )
    ]
    print(f"\n{len(changed)} rows new or grown at the head:")
    for row, grown in changed:
        was = f" (grown from {grown.amount})" if grown else ""
        print(f"{row.path}:{row.line}: {row.kind}: {row.detail}{was}")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument(
        "--head", default="HEAD", help="revision to measure (default HEAD)"
    )
    parser.add_argument(
        "files", nargs="*", help="print these Rust files' residue instead of totals"
    )
    parser.add_argument(
        "--gate",
        metavar="BASE_REF",
        help=f"fail on new residue in any Rust file under {GAME_CRATES}, against the merge base with BASE_REF",
    )
    parser.add_argument(
        "--compare",
        metavar="BASE_REF",
        help=f"compare the files given, or else the changed Rust files under {GAME_CRATES}, at the merge base with BASE_REF and at the head",
    )
    parser.add_argument(
        "--game-code",
        metavar="BASE_REF",
        help="print the files under rust/ that changed in more than test code",
    )
    args = parser.parse_args()
    files = [str(PurePosixPath(path)) for path in args.files]
    if args.gate:
        return gate(args.gate, args.head)
    if args.game_code:
        keep_file_results()
        print(json.dumps(game_code(args.game_code, args.head)))
        return 0
    if args.compare:
        keep_file_results()
        return compare(args.compare, args.head, files)
    keep_file_results()
    tree = rust_sources(args.head)
    if unknown := set(files) - set(tree):
        sys.exit(f"not a Rust source at {args.head}: {', '.join(sorted(unknown))}")
    show_unmeasured(files)
    found = measure(args.head, tree, set(files) or None, True)
    print(totals_line(found))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
