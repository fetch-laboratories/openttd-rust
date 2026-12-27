"""Load-independent loop work; reuse canonical runs and semantic comparisons."""

import enum
import hashlib
import json
import platform
import re
import shutil
import subprocess
import tempfile
import tomllib
from collections.abc import Mapping
from pathlib import Path
from typing import TYPE_CHECKING, Any, TypedDict, cast

from . import reference_counts

if TYPE_CHECKING:
    from .core import Result, Role, Run, Scenario
    from .models import Executed, Plan

ENTRIES = ("StateGameLoop()", "_GenerateWorld()")
# The Rust entries of `StateGameLoop`, which the native facade's export and Rust's own
# `GameLoop` both call, and of `_GenerateWorld`.
CANDIDATE_ENTRIES = (
    "openttd_kernels::session::state_game_loop",
    "openttd_kernels::genworld::_generate_world",
)
# Candidates built before #1101's fifth part enter the state loop only through its
# export, and those built before #1109's fourth part enter generation through
# `generate`; a frozen runtime or `--candidate` executable may be one of them.
LEGACY_STATE_LOOP = "openttd_rust_session_state_loop_abi"
LEGACY_GENERATE = "openttd_kernels::genworld::generate"
# Both Rust symbol manglings spell the free functions' paths with these lengths; v0
# separates an identifier that starts with `_` from its length with one more `_`.
STATE_LOOP_SYMBOL = b"7session15state_game_loop"
GENERATE_SYMBOLS = (b"8genworld15_generate_world", b"8genworld15__generate_world")
LEGACY_GENERATE_SYMBOL = b"8genworld8generate"


def candidate_entries(binary: Path | None) -> tuple[str, ...]:
    """The candidate's entries, each named as `binary` defines it: the earlier entry
    only where the binary has it and lacks the current one."""
    # An adapter's executable is linked after its plan, and is current by then.
    data = binary.read_bytes() if binary is not None and binary.is_file() else b""
    state_loop, generate = CANDIDATE_ENTRIES
    if STATE_LOOP_SYMBOL not in data and LEGACY_STATE_LOOP.encode() in data:
        state_loop = LEGACY_STATE_LOOP
    if (
        not any(symbol in data for symbol in GENERATE_SYMBOLS)
        and LEGACY_GENERATE_SYMBOL in data
    ):
        generate = LEGACY_GENERATE
    return state_loop, generate


# Drawing workloads count what drawing a view costs (#566).
DRAW_ENTRY = "ViewportDoDraw(Viewport const&, int, int, int, int)"
CANDIDATE_DRAW_ENTRY = "openttd_kernels::viewport::viewport_do_draw"
DRAW_SYMBOL = b"8viewport16viewport_do_draw"


def candidate_draw_entry(binary: Path | None) -> str:
    """The candidate's entry of drawing: the C++ one where `binary` was built before
    #1404 ported it."""
    data = binary.read_bytes() if binary is not None and binary.is_file() else b""
    if DRAW_SYMBOL not in data and b"_Z14ViewportDoDraw" in data:
        return DRAW_ENTRY
    return CANDIDATE_DRAW_ENTRY


# Quiet speed pass at 674fbd1dbc (merge 235's game code, #1266), the fourth
# since the host's hardware change of 2026-11-23 (docs/rust-migration.md#hardware);
# the earlier three were at f80cbafdf4 (merge 75), 764d26e0b9 (merge 179) and
# a9e33ee320 (merge 210). A ratio is the median of four three-pair medians; Ir
# and compatible identity come from profiles of the anchored build. TGP, Opus
# and Grok carry their merge-179, merge-210 and merge-235 ratios; the four
# Padhattan scenarios restarted their three-pass record at merge 210 (#1219)
# and carry their merge-210 and merge-235 ratios. Decisions use the mean of the
# passes a scenario has (docs/speed.md). The drawing workload is anchored for
# projection only; speed_budget applies no ceiling to it.
SPEED_HEAD = "674fbd1dbc"
# fmt: off
SPEED_PASS = (
    ("generate-tgp-256-1", (1.1576073338925625, 1.1590822130959366, 1.1334992386216234), 2636486014, "d15266dbea53ff07a09c9e8bda6963b7d77443631f0b3e263a858bc03e834556"),
    ("play-opus-55-167-002-manual", (1.227653856191206, 1.197792296460199, 1.2033814680987085), 24596402227, "ea82e685835915b6a6140674beb8de555486c4f9fff668a0fc0e626296d5d38a"),
    ("play-grok-159-001-manual", (1.2532485995290026, 1.2048969727555827, 1.2091128747825506), 23562970531, "bb92f92d181a0c8ee9cf29c48e2cbf2a4d5b4f1d82a421e5c2f3cd508e5bff52"),
    ("play-padhattan-ridge-1996-manual", (1.2588193653137973, 1.2585019875396553), 4223936386, "65f212eddda038c2fe3ce7972a0cbce5a8a19e865d1e5087d371aad947da462c"),
    ("play-padhattan-ridge-2000-manual", (1.294672922408002, 1.3021797078178359), 6963032665, "8745d4465488f2269db331239d08f9d7a8560b47376c3a4ab88ac0ae4d402aa1"),
    ("play-padhattan-ridge-2016-manual", (1.2590262602665394, 1.2534362524559568), 12909209661, "f5a64090a5a03e995cfafb4d54f73aec902a76c53ae887c27efc152a933de442"),
    ("draw-padhattan-ridge-1996-giant", (1.0045821960948982, 1.0057603686635943), 2153468583, "b2960c001d7115a990c29335ee4eeed1b317d1a6b61790a228c17ef8ce7238a7"),
)
# Loop Ir at the anchor, in SPEED_PASS order, for projecting instruction-count growth.
SPEED_INTEGRATED = SPEED_HEAD, tuple(ir for _, _, ir, _ in SPEED_PASS)
# fmt: on


class Anchor(TypedDict):
    head: str
    ratio: float
    Ir: int
    identity: dict[str, str]


class Integrated(TypedDict):
    head: str
    Ir: int


class SpeedAnchor(TypedDict):
    anchor: Anchor
    integrated: Integrated


SPEED_ANCHORS: dict[str, SpeedAnchor] = {
    name: {
        "anchor": {
            "head": SPEED_HEAD,
            "ratio": ratios[-1],
            "Ir": ir,
            "identity": {"compatible": c},
        },
        "integrated": {"head": SPEED_INTEGRATED[0], "Ir": integrated},
    }
    for (name, ratios, ir, c), integrated in zip(
        SPEED_PASS, SPEED_INTEGRATED[1], strict=True
    )
}
SPEED_BUDGETS = {name: sum(ratios) / len(ratios) for name, ratios, _, _ in SPEED_PASS}
# Profiled and speed-pass scenarios: the anchored ones, including the drawing workload.
PROFILED = tuple(dict.fromkeys((*SPEED_BUDGETS, "draw-padhattan-ridge-1996-giant")))


class SpeedBudget(TypedDict):
    record: float
    quiet_pass_mean: float
    previous_record: float
    change_percent: float
    ceiling: float
    band: float
    within_ceiling: bool
    near_ceiling: bool


class IdentityDetails(TypedDict):
    executable: tuple[str, str]
    library_digests: dict[str, str]
    configuration: str
    machine: str
    tool: tuple[str, str, str, list[str]]
    tool_files: list[str]
    libraries: str
    inputs: dict[str, Any]
    scenario: dict[str, Any]


def speed_budget(
    name: str,
    ratio: float | None,
    integrated: float | None = None,
    anchor_ratio: float | None = None,
) -> SpeedBudget | None:
    """Report the speed record and ceiling without making timings a CI failure."""
    # docs/speed.md defines ceilings only for play and generation.
    if name.startswith("draw-"):
        return None
    mean = SPEED_BUDGETS.get(name, anchor_ratio)
    if mean is None or ratio is None:
        return None
    record = mean if anchor_ratio is None else mean * (ratio / anchor_ratio)
    previous = (
        mean
        if integrated is None or anchor_ratio is None
        else mean * (integrated / anchor_ratio)
    )
    ceiling = 1.6 if name.startswith("play-") else 1.3
    return {
        "record": record,
        "quiet_pass_mean": mean,
        "previous_record": previous,
        "change_percent": (ratio / (mean if integrated is None else integrated) - 1)
        * 100,
        "ceiling": ceiling,
        "band": 0.95 * ceiling,
        "within_ceiling": record <= ceiling,
        "near_ceiling": record >= 0.95 * ceiling,
    }


def verify_debug(archive: Path) -> None:
    """Inspect our compiled objects, excluding bundled standard-library DWARF."""
    members = subprocess.check_output(["ar", "t", str(archive)], text=True).splitlines()
    crates = (".openttd_kernels.", ".openttd_gui.")
    members = [
        m for m in members if m.endswith(".o") and any(crate in m for crate in crates)
    ]
    if not members:
        raise ValueError("missing compiled Rust objects")
    with tempfile.TemporaryDirectory() as directory:
        obj = Path(directory) / "kernel.o"
        for member in members:
            obj.write_bytes(subprocess.check_output(["ar", "p", str(archive), member]))
            info = subprocess.check_output(
                ["readelf", "--debug-dump=info", str(obj)], text=True
            )
            if "DW_AT_stmt_list" not in info or re.search(
                r"DW_AT_(type|decl_file)\b", info
            ):
                raise ValueError(
                    "compiled Rust requires effective line-tables-only debug"
                )


# #607 removed the always-on OPTION_RUST toggle and added Git discovery for
# native-test oracles. Neither changes the measured game, so restore the
# anchored cache spelling; a quiet pass would otherwise be needed to re-anchor.
RUST_OPTION = (
    "//Use migrated Rust game/tool algorithms (validated native platforms)\n"
    "OPTION_RUST:BOOL=ON\n\n"
)
TEST_GIT_ENTRIES = (
    r"//Git command line client\nGIT_EXECUTABLE:FILEPATH=[^\n]*\n\n",
    r"//Details about finding Git\nFIND_PACKAGE_MESSAGE_DETAILS_Git:INTERNAL=[^\n]*\n",
    r"//ADVANCED property for variable: GIT_EXECUTABLE\nGIT_EXECUTABLE-ADVANCED:INTERNAL=1\n",
)
# An instruction build keeps a separate test archive, so its game is the anchored
# one. A shared archive (ON) is a different game and keeps its entry (#1348).
SEPARATE_TEST_ARCHIVE_ENTRY = (
    r"(?://[^\n]*\n)+OPTION_RUST_SHARED_TEST_ARCHIVE:BOOL=OFF\n\n"
)
# FindPkgConfig's pkg_get_variable overwrites this scratch cache entry on every
# query (features, prefix, etc.). Actual package paths/flags stay in their own
# entries and linked library bytes are hashed separately. Retain the quiet
# anchor's spelling rather than changing existing anchor or reference hashes.
ANCHORED_PREFIX_RESULT = (
    "AsynchDNS;GSS-API;HSTS;HTTP2;HTTPS-proxy;IDN;IPv6;Kerberos;Largefile;"
    "NTLM;PSL;SPNEGO;SSL;TLS-SRP;UnixSockets;alt-svc;brotli;libz;threadsafe;zstd"
)


def anchored_cache(text: str) -> str:
    """Restore only proven non-game discovery bookkeeping to anchor spelling."""
    text = re.sub(
        r"^prefix_result:INTERNAL=[^\n]*$",
        "prefix_result:INTERNAL=" + ANCHORED_PREFIX_RESULT,
        text,
        flags=re.M,
    )
    for entry in (*TEST_GIT_ENTRIES, SEPARATE_TEST_ARCHIVE_ENTRY):
        text = re.sub(entry, "", text)
    if "\nOPTION_RUST:" not in text:
        text = re.sub(
            r"(\nOPTION_PACKAGE_DEPENDENCIES:BOOL=[^\n]*\n\n)",
            rf"\1{RUST_OPTION}",
            text,
        )
    return text


RECORD = "instruction-build.json"


def record_build(build: Path, source: Path, role: str, env: Mapping[str, str]) -> None:
    """Publish only successful builds, bound to the executable being measured."""
    (build / RECORD).write_text(build_record(build, source, role, env))


def build_record(build: Path, source: Path, role: str, env: Mapping[str, str]) -> str:
    import migration

    settings = (build / "CMakeCache.txt").read_text()
    if role == "candidate":
        settings = anchored_cache(settings)
        files = ("rust-build-configuration.txt", "rust-toolchain.txt")
        settings += "".join((build / f).read_text() for f in files)
        verify_debug(migration.rust_archive(build))
    configs = [p / ".cargo" for p in (source, *source.parents)]
    configs.append(Path(env.get("CARGO_HOME", Path.home() / ".cargo")))
    inputs = [p / name for p in configs for name in ("config", "config.toml")]
    settings += json.dumps(
        [(p.name, digest(p.read_bytes())) for p in inputs if p.is_file()]
    )
    manifest = source / "Cargo.toml"
    if manifest.is_file():
        profiles = {
            name: table
            for name, table in tomllib.loads(manifest.read_text())
            .get("profile", {})
            .items()
            if name != "test"
        }
        settings += json.dumps(profiles, sort_keys=True)
    # Longest first: the clone's shared .local stays absolute even under the main
    # checkout's source path, so every worktree records one identity.
    shared = str(migration.COMMON_LOCAL)
    labels = {str(source): "<source>", str(build): "<build>", shared: "\0"}
    for path in sorted(labels, key=len, reverse=True):
        settings = settings.replace(path, labels[path])
    settings = settings.replace("\0", shared)
    binary = build / ("openttd" if role == "reference" else "openttd-rust")
    return json.dumps(dict(settings=settings, executable=digest(binary.read_bytes())))


def flags(
    scenario: "Scenario", reference: bool = True, binary: Path | None = None
) -> list[str]:
    entries = ENTRIES if reference else candidate_entries(binary)
    entries = entries if scenario["kind"] == "generate" else entries[:1]
    if scenario.get("draw"):
        entries = (DRAW_ENTRY if reference else candidate_draw_entry(binary),)
    return [
        "--command-line-only=yes",
        "--tool=callgrind",
        "--collect-atstart=no",
        *[f"--toggle-collect={e}" for e in entries],
    ]


def count(path: Path) -> int:
    text = path.read_text()
    events = re.findall(r"^events: (.+)$", text, re.M)
    totals = re.findall(r"^totals: ([0-9 ]+)$", text, re.M)
    complete = "desc: Trigger: Program termination" in text
    if len(events) != 1 or len(totals) != 1 or not complete:
        raise ValueError("incomplete/malformed callgrind profile")
    values, names = totals[0].split(), events[0].split()
    if len(values) != len(names) or names.count("Ir") != 1:
        raise ValueError("missing/malformed Ir event")
    value = int(values[names.index("Ir")])
    if value <= 0:
        raise ValueError("nonpositive loop Ir")
    return value


def digest(value: object) -> str:
    if not isinstance(value, bytes):
        value = json.dumps(value, sort_keys=True).encode()
    return hashlib.sha256(value).hexdigest()


def identity(
    scenario: "Scenario",
    binary: Path,
    build: Path,
    folder: Path,
    env: Mapping[str, str],
    valgrind: Path,
    reference: bool = True,
    details: IdentityDetails | None = None,
) -> dict[str, Any]:
    """Compatibility excludes candidate code; full measurement identity retains it."""
    from .core import RUNTIME_DIRECTORIES
    from .game import EXIT_STATUS

    inputs: dict[str, Any] = {}
    for base in (build, folder):
        for p in sorted(base.rglob("*")):
            # CMake bookkeeping and harness exit-status records embed worktree or
            # run paths; games never read them.
            if p.is_file() and (
                base == folder
                and p.name != EXIT_STATUS
                or p.parts[len(build.parts)] in RUNTIME_DIRECTORIES
                and p.suffix != ".cmake"
            ):
                inputs[str(p.relative_to(base))] = digest(p.read_bytes())
    resolved: dict[str, Any] = dict(scenario)
    if "save" in resolved:
        resolved["save"] = digest(Path(resolved["save"]).read_bytes())
    linked = subprocess.check_output(["ldd", str(binary)], env=env, text=True)
    linked_digests = {
        p: digest(Path(p).read_bytes()) for p in re.findall(r"(/\S+) \(", linked)
    }
    inputs["libraries"] = list(linked_digests.values())
    metadata = json.loads((build / "instruction-build.json").read_text())
    executable = digest(binary.read_bytes())
    if metadata["executable"] != executable:
        raise ValueError(
            "stale instruction build; rebuild with simulate --instructions"
        )
    settings = metadata["settings"]
    if not reference:
        # Retained, executable-bound captures predate this normalization too.
        settings = anchored_cache(settings)
    version = subprocess.check_output(
        [str(valgrind), "--command-line-only=yes", "--version"], env=env, text=True
    ).strip()
    libraries = Path(env["VALGRIND_LIB"])
    tools = [sorted(libraries.glob(p)) for p in ("callgrind-*", "vgpreload_core-*")]
    if not all(tools):
        raise ValueError("incomplete selected Valgrind tool/core-preload identity")
    tool = (
        str(valgrind),
        version,
        digest(valgrind.read_bytes()),
        [digest(p.read_bytes()) for group in tools for p in group],
    )
    if details is not None:
        # Diagnostics stay outside the opaque identity/cache contract, including
        # reference identities embedded in historical candidate anchor hashes.
        details.update(
            executable=(str(binary), executable),
            library_digests=linked_digests,
            configuration=settings,
            machine=platform.machine(),
            tool=tool,
            tool_files=[str(p) for group in tools for p in group],
            libraries=linked,
            inputs=inputs,
            scenario=resolved,
        )
    policy = "64x64/serial/witness-off/v1"
    # Entry names differ because Rust owns the candidate bodies. Normalize that
    # spelling in compatibility identity so existing quiet-pass anchors and the
    # unchanged reference cache remain valid; full candidate identity records it.
    settings = settings, platform.machine(), tool, flags(scenario), policy
    compatible = digest([resolved, inputs, settings])
    result: dict[str, Any] = {"compatible": compatible, "executable": executable}
    if not reference:
        result["entries"] = flags(scenario, reference=False)
    return result


class StocktakeRecord(TypedDict):
    """A stocktake role's instruction record (prepare), which its Plan and Run carry."""

    identity: dict[str, Any]
    # The reference's count served from the cache, or None when the game is profiled.
    cached: int | None
    cache: Path
    counts: Path
    details: IdentityDetails


def prepare(
    scenario: "Scenario",
    command: list[str],
    binary: Path,
    build: Path,
    folder: Path,
    env: dict[str, str],
    reference: bool,
    details: IdentityDetails | None = None,
) -> tuple[list[str], StocktakeRecord]:
    import migration

    valgrind = select_valgrind(env)
    # Collected always: a profile records them to name what changed an identity.
    details = details if details is not None else cast(IdentityDetails, {})
    measurement = identity(
        scenario, binary, build, folder, env, valgrind, reference, details
    )
    key = digest(measurement)
    cache = migration.COMMON_LOCAL / "instruction-cache" / f"{key}.json"
    entry = migration.COMMON_LOCAL / reference_counts.COUNTS / f"{key}.json"
    cached = reference_counts.served(entry, cache) if reference else None
    if cached is None:
        command = profiled(
            scenario, command, valgrind, folder, None if reference else binary
        )
    return command, StocktakeRecord(
        identity=measurement, cached=cached, cache=cache, counts=entry, details=details
    )


def stocktake_record(launch: "Plan | Executed") -> StocktakeRecord:
    """A stocktake launch's instruction record, which prepare_role always sets."""
    record = launch["instructions"]
    if record is None:
        raise ValueError(f"{launch['dir']} has no stocktake instruction record")
    return record


def finish(runs: Mapping["Role", "Run"], result: "Result") -> dict[str, Any]:
    if result["differences"] or result["problems"]:
        raise ValueError(
            "semantically unequal/unsuccessful profiles are not speed evidence"
        )
    measurements: dict[str, dict[str, Any]] = {}
    for role, run in runs.items():
        info = stocktake_record(run)
        value = info["cached"]
        if value is None:
            value = count(run["dir"] / "callgrind.out")
        measurements[role] = dict(identity=dict(info["identity"]), Ir=value)
    candidate = measurements["candidate"]["identity"]
    candidate["compatible"] = digest(
        [candidate["compatible"], measurements["reference"]["identity"]]
    )
    changed = changed_identity(runs, result, measurements)
    info = stocktake_record(runs["reference"])
    reference = measurements["reference"]
    reference.update(
        reference_counts.confirm(
            info["counts"], info["cache"], info["cached"], reference["Ir"]
        )
    )
    ratio = measurements["candidate"]["Ir"] / reference["Ir"]
    return dict(measurements, Ir_ratio=ratio, **changed)


def changed_identity(
    runs: Mapping["Role", "Run"],
    result: "Result",
    measurements: Mapping[str, Mapping[str, Any]],
) -> dict[str, Any]:
    """Record this profile's components and name what changed a role's digest."""
    import migration

    infos = {role: stocktake_record(run) for role, run in runs.items()}
    if not all(info.get("details") for info in infos.values()):
        return {}
    changed = reference_counts.record(
        reference_counts.history_path(migration.COMMON_LOCAL, result["scenario"]),
        # Each role's own identity: the candidate's compatible digest holds the
        # reference's, and the reference's compatible digest no executable.
        {role: digest(info["identity"]) for role, info in infos.items()},
        measurements["candidate"]["identity"]["compatible"],
        {
            role: reference_counts.components(info["details"])
            for role, info in infos.items()
        },
    )
    return dict(identity_change=changed) if changed else {}


def projection(anchor: Anchor, value: int) -> float:
    return anchor["ratio"] * (1 + 2 * max(0, value / anchor["Ir"] - 1))


def anchor_stale(measurement: Mapping[str, Any], record: SpeedAnchor) -> bool:
    """Whether a candidate's combined identity is not the anchored one."""
    anchored = record["anchor"]["identity"]["compatible"]
    return measurement["identity"]["compatible"] != anchored


def budget(
    name: str, measurement: Mapping[str, Any], record: SpeedAnchor
) -> dict[str, Any]:
    anchor, integrated = record["anchor"], record["integrated"]
    if anchor_stale(measurement, record):
        raise ValueError(
            "instruction anchor identity mismatch; quiet speed pass required"
        )
    ratio = projection(anchor, measurement["Ir"])
    rolling = projection(anchor, integrated["Ir"])
    return dict(
        projected_ratio=ratio,
        **(speed_budget(name, ratio, rolling, anchor["ratio"]) or {}),
    )


class Profiling(enum.IntEnum):
    """How a game pair is profiled; every profiling mode is true.

    STOCKTAKE is `simulate --instructions`: both roles, their identities, the
    reference cache and the anchor guard. PASS_COUNT is `simulate --pass-count`
    (docs/speed.md, Instruction projections): the candidate alone under the same
    options, with no identity, for a pass's count at its base and head. STALE_ANCHOR is `simulate
    --instructions --stale-anchor`: a stocktake that marks a scenario whose anchor
    is stale in place of projecting it. `True` is STOCKTAKE."""

    OFF = 0
    STOCKTAKE = 1
    PASS_COUNT = 2
    STALE_ANCHOR = 3


class PassCount(TypedDict):
    """A pass count's candidate record: its loop Ir and the kept Callgrind output."""

    Ir: int
    profile: str


class PassCountRecord(TypedDict):
    """A pass count as `results[].instruction_speed` stores it."""

    candidate: PassCount


def select_valgrind(env: dict[str, str]) -> Path:
    """The bootstrapped Valgrind, or the host's; sets VALGRIND_LIB and drops the
    witness counters, which no profiled game runs with."""
    import migration

    root = migration.COMMON_LOCAL / "valgrind/usr"
    valgrind = root / "bin/valgrind.bin"
    if valgrind.exists():
        env.update(VALGRIND_LIB=str(root / "libexec/valgrind"))
    else:
        if (host := shutil.which("valgrind")) is None:
            raise RuntimeError("valgrind is not installed; profiles need it")
        valgrind = Path(host)
    if not env.get("VALGRIND_LIB"):
        prefix = valgrind.resolve().parent.parent
        folders = (prefix / "libexec/valgrind", prefix / "lib/valgrind")
        library = next((p for p in folders if list(p.glob("callgrind-*"))), None)
        if library is None:
            raise RuntimeError(f"{valgrind} has no Callgrind tool in {prefix}")
        env["VALGRIND_LIB"] = str(library)
    env.pop("OPENTTD_WITNESS", None)
    return valgrind


def profiled(
    scenario: "Scenario",
    command: list[str],
    valgrind: Path,
    folder: Path,
    candidate: Path | None,
) -> list[str]:
    """A game's command under Callgrind with the stocktake's options. `candidate` is the
    candidate executable whose state-loop symbol the window names, or None for the
    reference."""
    reference = candidate is None
    outputs = [
        f"--callgrind-out-file={folder / 'callgrind.out'}",
        f"--log-file={folder / 'callgrind.log'}",
    ]
    return [str(valgrind), *flags(scenario, reference, candidate), *outputs, *command]


# The screen every profiled game runs at; `prepare_game` puts the input's main
# viewport inside the map for the same size (#1216).
PROFILED_SCREEN = (64, 64)


def prepare_role(
    mode: Profiling, scenario: "Scenario", plan: "Plan", binary: Path
) -> None:
    """Set a prepared role's command and record for the mode, at the profiled
    resolution; the role is the run folder's name."""
    command, folder = plan["command"], plan["dir"]
    reference = folder.name == "reference"
    command += ["-r", "x".join(map(str, PROFILED_SCREEN))]
    if mode != Profiling.PASS_COUNT:
        plan["command"], plan["instructions"] = prepare(
            scenario,
            command,
            binary,
            plan["build"],
            folder,
            plan["env"],
            reference,
        )
        return
    valgrind = select_valgrind(plan["env"])
    if not reference:
        plan["command"] = profiled(scenario, command, valgrind, folder, binary)


def record(
    mode: Profiling, name: str, runs: Mapping["Role", "Run"], result: "Result"
) -> None:
    """Store a finished pair's instruction record for the mode; raises when the
    pair is no evidence, which the runner records as a problem. A stocktake's
    counts are stored before its anchor guard runs."""
    if mode != Profiling.PASS_COUNT:
        measured = result["instruction_speed"] = finish(runs, result)
        anchor = SPEED_ANCHORS.get(name)
        if anchor is None:
            return
        if mode == Profiling.STALE_ANCHOR and anchor_stale(
            measured["candidate"], anchor
        ):
            measured["stale_anchor"] = anchor["anchor"]["identity"]["compatible"]
        else:
            measured["budget"] = budget(name, measured["candidate"], anchor)
        return
    # Known failures are the same at a pass's base and head and fail no run.
    if result["differences"] or result["problems"]:
        raise ValueError("a semantically unequal/unsuccessful pair is not a pass count")
    profile = runs["candidate"]["dir"] / "callgrind.out"
    counted: PassCountRecord = {
        "candidate": {"Ir": count(profile), "profile": str(profile)}
    }
    result["instruction_speed"] = counted
