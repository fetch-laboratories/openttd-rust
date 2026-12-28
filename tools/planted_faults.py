#!/usr/bin/env python3
"""Measure what the simulation suite notices, by planting faults in the Rust code.

A scenario is worth the wrong ports it would notice. `plant` rewrites a sample of
expressions of a scratch checkout so that each can go wrong in one way a port does:
a negated condition, a boundary off by one, a dropped operand, a constant off by one,
a statement left out. All sit in one build, and `OPENTTD_FAULT=<number>` switches one
on. `build` builds that tree. `reach` plays the healthy build and records which scenario runs which site. `run`
switches faults on, one per game, and records which scenarios fail. `report` counts.

A fault that no scenario runs is a gap in what the suite plays; one that runs and is
not noticed is a gap in what it compares, or changes nothing (docs/rust-migration.md).
"""

import argparse
import concurrent.futures
import hashlib
import json
import os
import random
import re
import shutil
import subprocess
import sys
import tempfile
import time
from collections import Counter, defaultdict
from collections.abc import Collection, Iterator
from dataclasses import asdict, dataclass
from pathlib import Path
from typing import TYPE_CHECKING, TypedDict
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))

if TYPE_CHECKING:
    from collections.abc import Mapping

    from rust_syntax import Node
    from simulation.game import Job
    from simulation.models import Executed, Plan, Run


class Verdict(TypedDict):
    """What the harness said of one scenario."""

    scenario: str
    passed: bool
    seconds: float
    differences: list[str]
    problems: list[str]


class Judged(Verdict):
    """A verdict on the game with one fault on."""

    fault: int


ROOT = Path(__file__).resolve().parents[1]
CRATES = {"openttd-kernels": "crate", "openttd-gui": "openttd_kernels"}
MODULE = "rust/openttd-kernels/src/planted.rs"
MANIFEST = "planted.json"
# Code that no Linux game runs, that only tests run, or whose only effect is a check.
SKIPPED_FILES = re.compile(
    r"(^|/)(tests?|test_\w+|\w+_tests?|oracle|witness|services_assert|planted|"
    r"native_test_support|cachecheck|dbg_helpers|\w*win32\w*|\w*winhttp|xaudio2_s|"
    r"allegro_s|string_uniscribe|crashlog|abi|table|townname_data)(/|\.rs$)"
)
# Nodes whose expressions are constants, patterns, types or unparsed macro text.
CLOSED = {
    "const_item", "static_item", "macro_definition", "macro_invocation", "attribute_item",
    "inner_attribute_item", "foreign_mod_item", "enum_item", "struct_item", "union_item",
    "type_item", "array_type", "const_block", "match_pattern", "type_arguments",
    "where_clause", "token_tree", "use_declaration", "trait_item",
}  # fmt: skip
BOUNDS = {b"<": "<=", b"<=": "<", b">": ">=", b">=": ">"}
LITERAL = re.compile(r"(\d[\d_]*|0x[0-9a-fA-F_]+)([iu](?:8|16|32|64|size))?$")

# The statements that a fault leaves out.
LEFT_OUT = ("call_expression", "assignment_expression", "compound_assignment_expr")

RUNTIME = '''//! Written by `tools/planted_faults.py`: which planted fault is on, and which sites ran.
#![allow(unsafe_code, missing_docs, clippy::all, clippy::pedantic)]
use std::sync::atomic::{AtomicPtr, AtomicU32, Ordering::Relaxed};
const UNREAD: u32 = u32::MAX;
const RECORDING: u32 = u32::MAX - 1;
static STATE: AtomicU32 = AtomicU32::new(UNREAD);
static REACHED: AtomicPtr<u8> = AtomicPtr::new(std::ptr::null_mut());
/// Whether fault `id` is on.
#[inline]
pub fn on(id: u32) -> bool {
    let state = STATE.load(Relaxed);
    state != 0 && slow(id, state)
}
#[cold]
#[inline(never)]
fn slow(id: u32, mut state: u32) -> bool {
    if state == UNREAD {
        // What `read` calls may hold sites too, which must not read again.
        STATE.store(0, Relaxed);
        state = read();
        STATE.store(state, Relaxed);
    }
    if state == RECORDING {
        let map = REACHED.load(Relaxed);
        unsafe { map.add(id as usize).write_volatile(1) };
        return false;
    }
    state == id
}
fn read() -> u32 {
    if let Ok(path) = std::env::var("OPENTTD_FAULT_SITES") {
        use std::os::fd::AsRawFd;
        let file = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(path).unwrap();
        file.set_len(COUNT).unwrap();
        let map = unsafe {
            libc::mmap(std::ptr::null_mut(), COUNT as usize, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, file.as_raw_fd(), 0)
        };
        assert!(map != libc::MAP_FAILED);
        REACHED.store(map.cast(), Relaxed);
        return RECORDING;
    }
    std::env::var("OPENTTD_FAULT").ok().and_then(|id| id.parse().ok()).unwrap_or(0)
}
'''  # fmt: skip


@dataclass(frozen=True)
class Site:
    """One expression that can go wrong: bytes start..end of file become `text`."""

    file: str
    line: int
    function: str
    kind: str
    start: int
    end: int
    original: str
    text: str  # With @ON@ for the switch.


def raised(literal: str) -> str | None:
    """The literal one higher, or one lower where that would overflow its likely type."""
    match = LITERAL.match(literal)
    if match is None:
        return None
    value = int(match[1].replace("_", ""), 0)
    if value.bit_count() > 1 and (value + 1).bit_count() == 1 and value > 8:
        return f"{value - 1}{match[2] or ''}"
    return f"{value + 1}{match[2] or ''}"


def operator_site(a: str, operator: bytes, b: str) -> tuple[str, str] | None:
    """(kind, replacement) for `a operator b`."""
    if operator in BOUNDS:
        return "bound", (
            f"(if @ON@ {{ ({a}) {BOUNDS[operator]} ({b}) }}"
            f" else {{ ({a}) {operator.decode()} ({b}) }})"
        )
    if operator == b"&&":
        return "operand", f"(({a}) && (@ON@ || ({b})))"
    if operator == b"||":
        return "operand", f"(({a}) || (!@ON@ && ({b})))"
    return None


def constant_site(node: "Node", literal: str) -> tuple[str, str] | None:
    """A constant behind a reference lives as long as the program; a chosen one does not."""
    if not node.parent or node.parent.type not in ("binary_expression", "arguments"):
        return None
    if (wrong := raised(literal)) is None:
        return None
    return "constant", f"(if @ON@ {{ {wrong} }} else {{ {literal} }})"


def statement_site(node: "Node", statement: str) -> tuple[str, str] | None:
    if (
        node.named_children
        and statement.endswith(";")
        and node.named_children[0].type in LEFT_OUT
    ):
        return "statement", f"if !@ON@ {{ {statement} }}"
    return None


def expression_site(node: "Node", source: bytes) -> tuple[str, "Node", str] | None:
    """(kind, node, replacement) for the way this one node can go wrong."""

    def text(part: "Node") -> str:
        return source[part.start_byte : part.end_byte].decode()

    found = None
    if node.type == "if_expression":
        node = node.child_by_field_name("condition")
        if node.type not in ("let_condition", "let_chain"):
            found = "condition", f"(({text(node)}) != @ON@)"
    elif node.type == "binary_expression":
        left, right = (node.child_by_field_name(side) for side in ("left", "right"))
        operator = node.child_by_field_name("operator").text
        found = operator_site(text(left), operator, text(right))
    elif node.type == "integer_literal":
        found = constant_site(node, text(node))
    elif node.type == "expression_statement":
        found = statement_site(node, text(node))
    return found and (found[0], node, found[1])


def referenced(node: "Node") -> bool:
    """Whether a reference is taken to a value that this node is part of."""
    parent = node.parent
    while (
        parent is not None and "statement" not in parent.type and parent.type != "block"
    ):
        if parent.type == "reference_expression":
            return True
        parent = parent.parent
    return False


def attributes(node: "Node") -> str:
    """The outer attributes written before an item."""
    found = []
    previous = node.prev_named_sibling
    while previous is not None and previous.type in ("attribute_item", "line_comment"):
        found.append(previous.text.decode())
        previous = previous.prev_named_sibling
    return "\n".join(found)


def closed(node: "Node") -> bool:
    if node.type in CLOSED:
        return True
    if node.type == "function_item":
        head = node.text.decode(errors="replace").split("{", 1)[0]
        return bool(re.search(r"\bconst\s+(unsafe\s+)?fn\b", head)) or bool(
            re.search(r"#\[(cfg\(|test\b)", attributes(node))
        )
    return node.type in ("mod_item", "impl_item") and "#[cfg(" in attributes(node)


def replaceable(kind: str, target: "Node", source: bytes) -> bool:
    """Whether the program still compiles with that node replaced."""
    if kind == "constant":
        return not referenced(target)
    if kind == "statement":
        # A variable declared without a value needs each of its assignments.
        statement = source[target.start_byte : target.end_byte]
        first = re.match(rb"(\w+) = ", statement)
        return not first or not re.search(
            rb"\blet " + first[1] + rb"(: [^=;]+)?;", source
        )
    return True


def file_sites(path: str, source: bytes, root: "Node") -> Iterator[Site]:
    stack = [(root, "")]
    while stack:
        node, function = stack.pop()
        if closed(node):
            continue
        if node.type == "function_item":
            function = node.child_by_field_name("name").text.decode()
        found = expression_site(node, source) if function else None
        if found and replaceable(found[0], found[1], source):
            kind, target, text = found
            yield Site(
                path,
                target.start_point[0] + 1,
                function,
                kind,
                target.start_byte,
                target.end_byte,
                source[target.start_byte : target.end_byte].decode(),
                text,
            )
        # An array's length is a constant; its elements are not reached by calls.
        children = node.named_children
        if node.type == "array_expression" and node.child_by_field_name("length"):
            children = children[:-1]
        stack += [(child, function) for child in children]


def all_sites(tree: Path) -> list[Site]:
    from rust_syntax import PARSER, parser_input

    found: list[Site] = []
    for crate in CRATES:
        base = tree / "rust" / crate / "src"
        for path in sorted(base.rglob("*.rs")):
            name = str(path.relative_to(tree))
            if name == MODULE:
                continue
            if SKIPPED_FILES.search(name.split("/src/", 1)[1]):
                continue
            source = git_text(tree, name)
            data = parser_input(source.decode())
            if len(data) != len(source):
                raise ValueError(f"{name}: the parser input moved")
            found += file_sites(name, source, PARSER.parse(data).root_node)
    return found


def disjoint(sites: list[Site], count: int, seed: int) -> list[Site]:
    """A uniform sample of sites, none inside another."""
    order = sites[:]
    random.Random(seed).shuffle(order)
    taken: dict[str, list[tuple[int, int]]] = defaultdict(list)
    chosen = []
    for site in order:
        if len(chosen) == count:
            break
        if all(site.end <= a or site.start >= b for a, b in taken[site.file]):
            taken[site.file].append((site.start, site.end))
            chosen.append(site)
    return chosen


def write(tree: Path, sites: list[Site], dropped: set[int]) -> None:
    """Rewrite each chosen file from its committed text; site N keeps the number N."""
    by_file: dict[str, list[tuple[int, Site]]] = defaultdict(list)
    for number, site in enumerate(sites, 1):
        if number not in dropped:
            by_file[site.file].append((number, site))
    for name in {site.file for site in sites}:
        source = git_text(tree, name)
        krate = CRATES[name.split("/")[1]]
        for number, site in sorted(by_file[name], key=lambda row: -row[1].start):
            text = site.text.replace("@ON@", f"{krate}::planted::on({number})")
            # The compiler names lines, so no replacement may move the ones after it.
            text += "\n" * (site.original.count("\n") - text.count("\n"))
            source = source[: site.start] + text.encode() + source[site.end :]
        path = tree / name
        if path.read_bytes() != source:
            path.write_bytes(source)
    (tree / MODULE).write_text(RUNTIME + f"const COUNT: u64 = {len(sites) + 1};\n")
    lib = "rust/openttd-kernels/src/lib.rs"
    text = git_text(tree, lib).decode()
    (tree / lib).write_text(
        text.replace("mod abi;\n", "mod abi;\npub mod planted;\n", 1)
    )


def git_text(tree: Path, name: str) -> bytes:
    return subprocess.run(
        ["git", "show", f"HEAD:{name}"], cwd=tree, capture_output=True, check=True
    ).stdout


def refused(tree: Path) -> list[tuple[str, int, int]]:
    """(file, first line, last line) of each compile error of the rewritten crates."""
    done = subprocess.run(
        [sys.executable, "tools/migration.py", "exec", "--", "cargo", "check", "--release",
         "-p", "openttd-kernels", "-p", "openttd-gui", "--message-format=json"],
        cwd=tree, capture_output=True, text=True, check=False,
    )  # fmt: skip
    found = []
    for line in done.stdout.splitlines():
        if not line.startswith("{"):
            continue
        message = json.loads(line).get("message") or {}
        if isinstance(message, dict) and message.get("level") == "error":
            spans = message.get("spans", [])
            for child in message.get("children", []):
                spans = spans + child.get("spans", [])
            found += [(s["file_name"], s["line_start"], s["line_end"]) for s in spans]
    if done.returncode and not found:
        raise RuntimeError(done.stderr[-3000:])
    return found if done.returncode else []


def plant(args: argparse.Namespace) -> None:
    tree = args.tree.resolve()
    if subprocess.run(
        ["git", "diff", "--quiet", "HEAD", "--", "tools"], cwd=tree
    ).returncode:
        sys.exit(f"{tree} has changed tools; plant faults in a scratch checkout")
    # A file that an earlier planting changed and this one leaves alone must go back too.
    subprocess.run(
        ["git", "checkout", "-q", "HEAD", "--", "rust"], cwd=tree, check=True
    )
    every = all_sites(tree)
    sites = disjoint(every, args.count, args.seed)
    print(
        f"{len(every)} sites, {len(sites)} chosen:",
        dict(Counter(s.kind for s in sites)),
    )
    dropped: set[int] = set()
    while True:
        write(tree, sites, dropped)
        errors = refused(tree)
        if not errors:
            break
        before = len(dropped)
        for number, site in enumerate(sites, 1):
            last = site.line + site.original.count("\n")
            if any(
                f == site.file and a <= last and b >= site.line for f, a, b in errors
            ):
                dropped.add(number)
        if len(dropped) == before:
            # An error can name a use far from its cause, such as a value never assigned.
            dropped |= {
                number
                for number, site in enumerate(sites, 1)
                if any(f == site.file and abs(a - site.line) < 80 for f, a, _ in errors)
            }
        print(f"{len(dropped)} sites do not compile", flush=True)
        if len(dropped) == before:
            sys.exit(f"compile errors outside every site: {errors[:5]}")
    record = {
        "commit": subprocess.run(["git", "rev-parse", "HEAD"], cwd=tree, capture_output=True,
                                 text=True, check=True).stdout.strip(),
        "seed": args.seed,
        "candidates": len(every),
        "sites": {n: asdict(s) for n, s in enumerate(sites, 1) if n not in dropped},
    }  # fmt: skip
    (tree / MANIFEST).write_text(json.dumps(record, indent=1) + "\n")
    print(f"{len(record['sites'])} faults planted; build the tree next")


EXPORT = """
import sys
from pathlib import Path
sys.path.insert(0, "tools")
import migration
from simulation import configuration, runtime
configuration.configure(configuration.Configuration(
    common_local=migration.COMMON_LOCAL, reference=migration.REFERENCE,
    reference_build=migration.REFERENCE_BUILD, candidate_build=migration.CANDIDATE_BUILD,
    sanitize=False, memcheck=False))
runtime.export(Path(sys.argv[1]), migration)
"""


def build(args: argparse.Namespace) -> None:
    """Build the planted tree and freeze both games with every console adapter."""
    tree = args.tree.resolve()
    bundle = tree / ".local/bundle"
    shutil.rmtree(bundle, ignore_errors=True)
    for command in (["tools/migration.py", "build"], ["-c", EXPORT, str(bundle)]):
        subprocess.run([sys.executable, *command], cwd=tree, check=True)
    # What each number means goes with the build, whatever is planted in the tree next.
    shutil.copy2(tree / MANIFEST, bundle / MANIFEST)
    # A planted build must still be the game while every fault is off.
    runtime = bundle / "candidate-runtime"
    with tempfile.TemporaryDirectory() as home:
        command = [str(runtime / "openttd-rust"), "-x", "-c", f"{home}/openttd.cfg", "-g",
                   "-G", "1", "-snull", "-mnull", "-vnull:ticks=9000"]  # fmt: skip
        for extra in ({}, {"OPENTTD_FAULT_SITES": f"{home}/sites"}):
            env = {**os.environ, "HOME": home, **extra}
            subprocess.run(command, cwd=runtime, env=env, check=True)
    print(f"Bundle: {bundle}")


class Suite:
    """The healthy original beside the planted candidate, in worker processes."""

    def __init__(self, bundle: Path, out: Path) -> None:
        from simulation import configuration, core

        import migration

        configuration.configure(
            configuration.Configuration(
                common_local=migration.COMMON_LOCAL,
                reference=migration.REFERENCE,
                reference_build=migration.REFERENCE_BUILD,
                candidate_build=migration.CANDIDATE_BUILD,
                sanitize=False,
                memcheck=False,
            )
        )
        self.core = core
        self.out = out
        self.environment = migration.environment()
        self.builds: dict[str, Path] = {
            role: bundle / f"{role}-runtime" for role in core.ROLES
        }
        self.binaries = {
            "reference": self.builds["reference"] / "openttd",
            "candidate": self.builds["candidate"] / "openttd-rust",
        }
        self.scenarios = {s["name"]: s for s in core.scenario_list(False)}
        self.shared = out / "shared"
        for module in core.scenario_modules():
            if hasattr(module, "AI_FOLDER"):
                for scenario in self.scenarios.values():
                    if module.uses_ai(scenario):
                        scenario["scenario_ai"] = str(ROOT / "tools" / module.AI_FOLDER)
        keep_originals(self.shared / "originals", self.builds["reference"])
        share_warmups(self.shared)

    def play(self, name: str, label: str, extra: dict[str, str], limit: int) -> Verdict:
        """The harness's verdict on one scenario, with `extra` in the environment."""
        from simulation import scenario_runner

        out = self.out / "games" / label / name
        shutil.rmtree(out, ignore_errors=True)
        out.mkdir(parents=True)
        (out / "gui-input").symlink_to(self.shared / "gui-input")
        result = scenario_runner.run_scenario(
            self.scenarios[name], self.binaries, self.builds, out, 3, limit,
            {**self.environment, **extra},
        )  # fmt: skip
        shutil.rmtree(out, ignore_errors=True)
        differences = [
            f"{d['chunk'] or d['snapshot']}/{d['field']}"
            for d in result["differences"][:3]
        ]
        return {
            "scenario": name,
            "passed": result["passed"],
            "seconds": result["seconds"],
            "differences": differences,
            "problems": [p[:200] for p in result["problems"][:3]],
        }


def share_warmups(shared: Path) -> None:
    """One folder of warm-up games for every scenario and process."""
    import dataclasses

    from simulation import core, game

    warm = game.Job.cached_reference

    def once(
        job: "Job",
        key: str,
        scenario: "Mapping[str, object]",
        *,
        desync: bool = True,
        executable: Path | None = None,
    ) -> "Run":
        with core.file_lock(shared / f"{key}.lock", label="warm-up game"):
            return warm(
                dataclasses.replace(job, out=shared),
                key,
                scenario,
                desync=desync,
                executable=executable,
            )

    mock.patch.object(game.Job, "cached_reference", once).start()


def original_key(plan: "Plan", games: bytes) -> str | None:
    """A digest of all that a game reads, or None where it may write outside its folder,
    into another of the folder `games`."""
    folder: Path = plan["dir"]
    here = str(folder).encode()
    digest = hashlib.sha256()
    for word in plan["command"]:
        digest.update(word.encode().replace(here, b"@") + b"\0")
        path = Path(word)
        if path.is_file() and folder not in path.parents:
            digest.update(path.read_bytes())
    for path in sorted(p for p in folder.rglob("*") if p.is_file()):
        digest.update(str(path.relative_to(folder)).encode())
        data = path.read_bytes().replace(here, b"@")
        if games in data:
            return None
        digest.update(data)
    return digest.hexdigest()


def recall(entry: Path, plan: "Plan") -> "Executed":
    """Put a kept game in the folder of `plan`, as if it had run there."""
    folder = plan["dir"]
    record = json.loads((entry / "run.json").read_text())
    then, now = record["dir"].encode(), str(folder).encode()
    shutil.rmtree(folder)
    shutil.copytree(entry / "files", folder, copy_function=os.link, symlinks=True)
    for path in folder.rglob("*"):
        if path.is_file() and path.suffix not in (".sav", ".tar", ".png", ".bmp"):
            data = path.read_bytes()
            if then in data:
                path.unlink()
                path.write_bytes(data.replace(then, now))
    return {**record, "dir": folder, "command": plan["command"], "instructions": None}


def keep(entry: Path, done: "Executed") -> None:
    staged = entry.with_name(f"{entry.name}.{os.getpid()}")
    shutil.rmtree(staged, ignore_errors=True)
    shutil.copytree(done["dir"], staged / "files", symlinks=True)
    record = {"exit": 0, "seconds": done["seconds"], "dir": str(done["dir"])}
    (staged / "run.json").write_text(json.dumps(record))
    try:
        staged.rename(entry)
    except OSError:  # Another process kept the same game first.
        shutil.rmtree(staged)


def keep_originals(cache: Path, reference: Path) -> None:
    """Play each distinct game of the original once: no fault changes it."""
    from simulation import game

    execute = game.execute_game
    cache.mkdir(parents=True, exist_ok=True)
    games = str(cache.parents[1] / "games").encode()

    def kept(plan: "Plan") -> "Executed":
        if plan["build"] != reference or plan["native_threads"] or plan["isolate"]:
            return execute(plan)
        if (key := original_key(plan, games)) is None:
            return execute(plan)
        entry = cache / key
        if (entry / "run.json").is_file():
            return recall(entry, plan)
        done = execute(plan)
        if done["exit"] == 0:
            keep(entry, done)
        return done

    mock.patch.object(game, "execute_game", kept).start()


SUITE: Suite | None = None


def begin(bundle: Path, out: Path) -> None:
    global SUITE
    SUITE = Suite(bundle, out)


def play(name: str, label: str, extra: dict[str, str], limit: int) -> Verdict:
    assert SUITE is not None
    return SUITE.play(name, label, extra, limit)


def workers(args: argparse.Namespace) -> concurrent.futures.ProcessPoolExecutor:
    shared = args.out.resolve() / "shared"
    shared.mkdir(parents=True, exist_ok=True)
    if not (shared / "gui-input").is_dir():
        shutil.copytree(args.bundle / "gui-input", shared / "gui-input")
    return concurrent.futures.ProcessPoolExecutor(
        args.jobs,
        initializer=begin,
        initargs=(args.bundle.resolve(), args.out.resolve()),
    )


def names(selectors: list[str]) -> list[str]:
    from simulation import core

    every = [s["name"] for s in core.scenario_list(False)]
    return [
        n for n in every if not selectors or any(re.fullmatch(p, n) for p in selectors)
    ]


def comparison() -> str:
    """A digest of the checkout whose scenarios play, but for its prose. A scenario may read
    any file of it, such as a port's own table of test cases."""
    listed = subprocess.run(
        [
            "git",
            "ls-files",
            "-coz",
            "--exclude-standard",
            "--",
            ".",
            ":!docs",
            ":!*.md",
        ],
        cwd=ROOT,
        capture_output=True,
        check=True,
    ).stdout
    digest = hashlib.sha256()
    for name in sorted(set(listed.split(b"\0")) - {b""}):
        path = ROOT / os.fsdecode(name)
        if path.is_file():
            digest.update(name + b"\0" + hashlib.sha256(path.read_bytes()).digest())
    return digest.hexdigest()


def results(args: argparse.Namespace) -> Path:
    """The folder of results, which belongs to one planting and one state of the suite.
    Another planting gives the same numbers to other faults, and a changed scenario may
    notice what it passed before."""
    out = args.out.resolve()
    planting = hashlib.sha256((args.bundle / MANIFEST).read_bytes()).hexdigest()
    inputs = f"planting {planting}\nsuite {comparison()}\n"
    stamp = out / "inputs"
    if not stamp.is_file() and not any(out.glob("*.json*")):
        out.mkdir(parents=True, exist_ok=True)
        stamp.write_text(inputs)
    if not stamp.is_file() or stamp.read_text() != inputs:
        sys.exit(
            f"{out} holds the results of another planting or suite; choose another folder"
        )
    return out


def reach(args: argparse.Namespace) -> None:
    """Play the healthy build once and write which scenario runs which site."""
    out = results(args)
    (out / "sites").mkdir(parents=True, exist_ok=True)
    known = (
        json.loads((out / "reach.json").read_text())
        if (out / "reach.json").is_file()
        else {}
    )
    with workers(args) as pool:
        futures = {}
        for name in names(args.scenarios):
            path = out / "sites" / name
            path.unlink(missing_ok=True)
            futures[
                pool.submit(
                    play, name, "reach", {"OPENTTD_FAULT_SITES": str(path)}, 1200
                )
            ] = path
        for future in concurrent.futures.as_completed(futures):
            result, path = future.result(), futures[future]
            data = path.read_bytes() if path.is_file() else b""
            sites = [n for n, flag in enumerate(data) if flag]
            known[result["scenario"]] = {**result, "sites": sites}
            print(
                result["scenario"],
                "ok" if result["passed"] else "FAIL",
                result["seconds"],
                len(sites),
                *result["problems"],
                *result["differences"],
                flush=True,
            )
    (out / "reach.json").write_text(json.dumps(known) + "\n")


def verdicts_in(log: Path) -> dict[int, dict[str, bool]]:
    """Fault -> scenario -> whether it passed all the same."""
    done: dict[int, dict[str, bool]] = defaultdict(dict)
    if log.is_file():
        for line in log.read_text().splitlines():
            row = json.loads(line)
            done[row["fault"]][row["scenario"]] = row["passed"]
    return done


class Hunt:
    """Which scenario to play next for each fault."""

    def __init__(self, out: Path, scenarios: list[str], every: bool) -> None:
        self.reached = json.loads((out / "reach.json").read_text())
        self.every = every
        self.done = verdicts_in(out / "verdicts.jsonl")
        self.noticing = Counter(
            n for rows in self.done.values() for n, ok in rows.items() if not ok
        )
        self.runners: dict[int, list[str]] = defaultdict(list)
        for name in scenarios:
            if name in self.reached and self.reached[name]["passed"]:
                for site in self.reached[name]["sites"]:
                    self.runners[site].append(name)

    def worth(self, name: str) -> float:
        """How often a scenario noticed a fault, per second."""
        return (self.noticing[name] + 0.2) / (self.reached[name]["seconds"] + 1)

    def claim(self, fault: int) -> str | None:
        """The cheapest likely notice, unless the fault is noticed or none is left."""
        rows = self.done[fault]
        left = [n for n in self.runners[fault] if n not in rows]
        if not left or (not self.every and not all(rows.values())):
            return None
        name = max(left, key=self.worth)
        rows[name] = True  # Until its verdict comes.
        return name

    def limit(self, name: str) -> int:
        return max(60, int(6 * self.reached[name]["seconds"]))

    def add(self, row: Judged) -> None:
        self.done[row["fault"]][row["scenario"]] = row["passed"]
        self.noticing[row["scenario"]] += not row["passed"]


def switch(args: argparse.Namespace) -> None:
    """Switch faults on one at a time and record what each scenario that runs one says."""
    out = results(args)
    hunt = Hunt(out, names(args.scenarios), args.all)
    faults = args.faults or random.Random(args.seed).sample(
        sorted(hunt.runners), min(args.count, len(hunt.runners))
    )
    started = time.monotonic()
    with workers(args) as pool, (out / "verdicts.jsonl").open("a") as stream:
        running: dict[concurrent.futures.Future[Verdict], int] = {}
        queue = list(faults)[::-1]
        while queue or running:
            while queue and len(running) < args.jobs + 2:
                fault = queue.pop()
                if (name := hunt.claim(fault)) is None:
                    continue
                switched = {"OPENTTD_FAULT": str(fault)}
                future = pool.submit(play, name, str(fault), switched, hunt.limit(name))
                running[future] = fault
                if args.all:
                    queue.append(fault)
            finished, _ = concurrent.futures.wait(
                running, return_when=concurrent.futures.FIRST_COMPLETED
            )
            for future in finished:
                row: Judged = {"fault": running.pop(future), **future.result()}
                stream.write(json.dumps(row) + "\n")
                stream.flush()
                hunt.add(row)
                if not args.all:
                    queue.append(row["fault"])
    seen = sum(not all(hunt.done[f].values()) for f in faults)
    print(
        f"{seen} of {len(faults)} faults noticed in {time.monotonic() - started:.0f} s"
    )


# The first pattern that matches a file's path under `src/` names its area.
AREAS = (
    ("windows", r"openttd-gui/|\w*_gui\b|window|widget|dropdown|hotkeys|textbuf|querystring|autocompletion"),
    ("add-ons", r"newgrf|override_manager"),
    ("scripts", r"script|squirrel|\bai\b|ai_|\bgame(_config|_info|_scanner|_text)?\b"),
    ("network", r"network|tcp|udp|packet|admin|http|auth|crypto|survey|social"),
    ("saves", r"saveload|afterload|gamelog|\bsession\b"),
    ("drawing", r"blitter|gfx|font|sprite|bmp|png|screenshot|palette|viewport|ground\b|freetype|harfbuzz|icu|"
                r"texteff|landscape/|elrail"),
    ("files and devices", r"file|fio|ini|driver|sound|music|mixer|std|unix|thread|base_media|highscore|settings|"
                          r"console|strings|language|openttd\b|host|debug|currency|rev|tar_|json|heightmap|os_"),
)  # fmt: skip


def area(path: str) -> str:
    crate, name = path.removeprefix("rust/").split("/src/", 1)
    name = f"{crate}/{name}" if crate == "openttd-gui" else name
    return next(
        (title for title, pattern in AREAS if re.search(pattern, name)), "simulation"
    )


def report(args: argparse.Namespace) -> None:
    """Print what the suite reaches and notices, by area, and what each scenario adds."""
    out = results(args)
    sites = {
        int(n): Site(**row)
        for n, row in json.loads((args.bundle / MANIFEST).read_text())["sites"].items()
    }
    plays = json.loads((out / "reach.json").read_text())
    reached: dict[int, set[str]] = defaultdict(set)
    for name, row in plays.items():
        for site in row["sites"]:
            reached[site].add(name)
    verdicts = verdicts_in(out / "verdicts.jsonl")
    noticed = {f for f, rows in verdicts.items() if not all(rows.values())}
    # A fault is judged once noticed, or once every scenario that runs it has passed.
    healthy = {n for n, row in plays.items() if row["passed"]}
    judged = {
        f
        for f in verdicts
        if f in noticed or reached[f] & healthy <= verdicts[f].keys()
    }
    print_areas(sites, reached.keys(), judged, noticed)
    print_scenarios(plays, reached, args.top)
    if args.missed:
        for number in sorted(judged - noticed):
            site = sites[number]
            print(
                f"{number} {site.file}:{site.line} {site.function} {site.kind}: {' '.join(site.original.split())[:110]}"
            )


def print_areas(
    sites: dict[int, Site],
    reached: Collection[int],
    judged: set[int],
    noticed: set[int],
) -> None:
    table = defaultdict(Counter)
    for number, site in sites.items():
        for title in (area(site.file), "all"):
            row = table[title]
            row["sites"] += 1
            row["reached"] += number in reached
            row["judged"] += number in judged
            row["noticed"] += number in noticed
    print(f"{'area':<20}{'sites':>7}{'reached':>9}{'judged':>8}{'noticed':>9}")
    for title, row in sorted(table.items(), key=lambda item: -item[1]["sites"]):
        share = f"{100 * row['noticed'] / row['judged']:.0f}%" if row["judged"] else "-"
        print(
            f"{title:<20}{row['sites']:>7}{100 * row['reached'] / row['sites']:>8.0f}%{row['judged']:>8}{share:>9}"
        )


def print_scenarios(
    plays: dict[str, Verdict], reached: dict[int, set[str]], top: int
) -> None:
    only = Counter(next(iter(names)) for names in reached.values() if len(names) == 1)
    print(
        f"\n{sum(p['seconds'] for p in plays.values()):.0f} s in {len(plays)} scenarios; sites that one alone reaches:"
    )
    for name, count in only.most_common(top):
        print(f"{count:>5}  {plays[name]['seconds']:>6.1f} s  {name}")
    idle = [n for n in plays if n not in only]
    print(
        f"{len(idle)} scenarios reach no site alone ({sum(plays[n]['seconds'] for n in idle):.0f} s)"
    )


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    planting = commands.add_parser("plant")
    planting.add_argument("tree", type=Path, help="scratch checkout to rewrite")
    planting.add_argument("--count", type=int, default=3000)
    planting.add_argument("--seed", type=int, default=1)
    planting.set_defaults(run=plant)
    building = commands.add_parser("build")
    building.add_argument("tree", type=Path)
    building.set_defaults(run=build)
    for name, action in (("reach", reach), ("run", switch)):
        command = commands.add_parser(name)
        command.add_argument(
            "scenarios", nargs="*", help="names, as whole regular expressions"
        )
        command.add_argument(
            "--bundle",
            type=Path,
            required=True,
            help="the planted build's runtime bundle",
        )
        command.add_argument("--out", type=Path, required=True)
        command.add_argument("--jobs", type=int, default=os.cpu_count() or 1)
        if name == "run":
            command.add_argument("--count", type=int, default=400)
            command.add_argument("--seed", type=int, default=1)
            command.add_argument("--faults", type=int, nargs="*")
            command.add_argument(
                "--all",
                action="store_true",
                help="play every scenario that runs a fault, noticed or not",
            )
        command.set_defaults(run=action)
    reporting = commands.add_parser("report")
    reporting.add_argument("--bundle", type=Path, required=True)
    reporting.add_argument("--out", type=Path, required=True)
    reporting.add_argument("--top", type=int, default=40)
    reporting.add_argument(
        "--missed", action="store_true", help="list the faults that nothing noticed"
    )
    reporting.set_defaults(run=report)
    args = parser.parse_args()
    args.run(args)


if __name__ == "__main__":
    main()
