"""Quiet speed pass: frozen runtimes, interleaved wall pairs and new anchors (docs/speed.md).

`prepare` freezes both runtimes and proves their instruction identities against
an optional `simulate --instructions` report; it runs no games. `collect` holds
other builds, links, profiles and games stopped only while its 144 timed games
run, then prints the median of four interleaved three-pair medians per speed
scenario as `SPEED_PASS` rows for instructions.py.
"""

import argparse
import json
import os
import re
import shutil
import signal
import statistics
import sys
import threading
import time
from collections.abc import Callable, Generator
from contextlib import AbstractContextManager, contextmanager
from pathlib import Path
from types import ModuleType
from typing import Any, NamedTuple, NoReturn, cast

from deep import LOCK_NAME
from validation_execution import file_lock

from . import core, game, instructions, reference_counts

GROUPS, PAIRS = 4, 3
ROLES = ("reference", "candidate")
NAMES = {"reference": "openttd", "candidate": "openttd-rust"}
# Builds, links and profiles by /proc comm (at most 15 characters).
HEAVY = set(
    "as cargo cc1 cc1plus ccache clang clang++ cmake collect2 g++ gcc gmake ld "
    "ld.bfd ld.gold ld.lld lld lto1 make mold ninja rustc rustfmt valgrind".split()
)
# Signals that end a process at once by default, with no `finally`.
STOPS = (signal.SIGTERM, signal.SIGHUP)


def speed_scenarios() -> list[core.Scenario]:
    return [s for s in core.scenario_list(False) if s["name"] in instructions.PROFILED]


class Runtimes(NamedTuple):
    """Both roles' frozen games and the environment they run in."""

    binaries: dict[str, Path]
    builds: dict[str, Path]
    env: dict[str, str]


class AnchorMismatch(NamedTuple):
    """A scenario whose current identity is not its anchor's, and what changed."""

    name: str
    actual: str
    expected: str | None  # None where the scenario has no anchor.
    lines: list[str]


def anchor_mismatches(
    identities: dict[str, dict[str, Any]],
    details: dict[str, dict[str, instructions.IdentityDetails]],
    common_local: Path,
) -> list[AnchorMismatch]:
    found = []
    for name, identity in identities.items():
        record = instructions.SPEED_ANCHORS.get(name)
        actual = identity["candidate"]["compatible"]
        expected = record["anchor"]["identity"]["compatible"] if record else None
        if actual != expected:
            history = reference_counts.history_path(common_local, name)
            lines = reference_counts.anchor_lines(
                history, expected, details.get(name, {})
            )
            found.append(AnchorMismatch(name, actual, expected, lines))
    return found


def profile_refusal(
    scenarios: list[core.Scenario], out: Path, runtimes: Runtimes, common_local: Path
) -> str | None:
    """Why a profile of these scenarios would fail, from its frozen runtimes before
    any game runs, or None: scenarios whose anchor is stale, those that changed
    alike together, and scenarios that cannot be prepared (#1324)."""
    folder = out / "anchor-check"
    failed: list[str] = []
    alike: dict[tuple[str, ...], list[str]] = {}
    for scenario in scenarios:
        if scenario["name"] not in instructions.SPEED_ANCHORS:
            continue
        details: dict[str, dict[str, instructions.IdentityDetails]] = {}
        try:
            _, identities = prepare_inputs(folder, runtimes, details, [scenario])
        except Exception as error:  # As run_scenario: every scenario is reported.
            failed.append(
                f"{scenario['name']}: harness error: {type(error).__name__}: {error}"
            )
            continue
        finally:
            shutil.rmtree(folder, ignore_errors=True)
        for mismatch in anchor_mismatches(identities, details, common_local):
            alike.setdefault(tuple(mismatch.lines), []).append(mismatch.name)
    lines = ["No game ran: these scenarios cannot be prepared.", *failed]
    lines = lines if failed else []
    if alike:
        lines.append("Instruction anchors are stale; no game ran.")
        for changed, names in alike.items():
            lines += [f"{', '.join(names)}:", *changed]
        lines.append(
            "Pass --stale-anchor to record both roles' counts without projections, "
            "or run a quiet speed pass (docs/speed.md#speed-passes)."
        )
    return "\n".join(lines) or None


def prepare(out: Path, profile: Path | None, migration: ModuleType) -> int:
    """Freeze runtimes and record identities; preparation hooks may run no game."""
    head = migration.git("rev-parse", "HEAD")
    if migration.git("status", "--short"):
        sys.exit("speed prepare requires a clean checkout: anchors name its head")
    bundle, env = out / "frozen", migration.environment()
    bundle.mkdir(parents=True)
    with migration.reference_lock(shared=True):
        reference = migration.REFERENCE_BUILD.resolve()
        core.copy_runtime(
            reference, reference / "openttd", bundle / "reference-runtime"
        )
    candidate = core.ROOT / "build-rust"
    core.copy_runtime(
        candidate,
        candidate / "openttd-rust",
        bundle / "candidate-runtime",
        candidate=True,
    )
    builds = {role: bundle / f"{role}-runtime" for role in ROLES}
    binaries = {role: builds[role] / NAMES[role] for role in ROLES}
    if not all((builds[role] / "instruction-build.json").is_file() for role in ROLES):
        sys.exit("first run: python3 tools/migration.py build --instructions")
    for role in ROLES:
        # --frozen-runtimes copies every adapter folder; speed scenarios use none.
        for module in core.adapter_modules():
            (builds[role] / module.__name__.rsplit(".", 1)[1]).mkdir()
    records: dict[str, Any] = {}
    if profile:
        report = json.loads(profile.read_text())
        if (
            not report["results"]
            or not report["passed"]
            or report["candidate_commit"] != head
        ):
            sys.exit(f"{profile} is not a passing profile of {head}")
        records = {r["scenario"]: r["instruction_speed"] for r in report["results"]}
    manifest = dict(
        head=head,
        ld_library_path=env.get("LD_LIBRARY_PATH", ""),
        profile=str(profile.resolve()) if profile else None,
        profile_sha256=instructions.digest(profile.read_bytes()) if profile else None,
    )
    details: dict[str, dict[str, instructions.IdentityDetails]] = {}
    _, identities = prepare_inputs(out, Runtimes(binaries, builds, env), details)
    if profile and any(
        records[name][role]["identity"] != identity[role]
        for name, identity in identities.items()
        for role in ROLES
    ):
        sys.exit(f"frozen runtimes differ from {profile}")
    manifest["runtime_identities"] = identities
    manifest["identity_details"] = details
    manifest["identities"] = {
        name: identity["candidate"]["compatible"]
        for name, identity in identities.items()
    }
    (out / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
    for mismatch in anchor_mismatches(identities, details, migration.COMMON_LOCAL):
        name, actual, expected, lines = mismatch
        print(
            f"{name}: instruction anchor identity mismatch "
            f"(current {actual}, anchor {expected or 'missing'}). "
            f"Inspect {out / 'manifest.json'} and frozen/*/instruction-build.json: "
            "compare compiler/configuration, linked libraries, selected "
            "Callgrind tool/core and scenario inputs before profiling. "
            "A real input change requires a quiet speed pass."
        )
        print("\n".join(lines))
        for role, fields in details.get(name, {}).items():
            tool, version, dispatcher, hashes = fields["tool"]
            print(
                f"  {role}: tool={tool}, reported version={version}, sha256={dispatcher}"
            )
            for path, sha in zip(fields["tool_files"], hashes, strict=True):
                print(f"    selected {path}: sha256={sha}")
            for line in fields["configuration"].splitlines():
                if re.match(
                    r"(?:CMAKE_.*(?:COMPILER|FLAGS)|CMAKE_BUILD_TYPE|OPTION_|"
                    r"RUST_|CARGO_|compiler=|cargo=|target=)",
                    line,
                ):
                    print(f"    {line}")
    proved = "matching the profile" if profile else "without a profile"
    print(f"Prepared {len(identities)} scenarios {proved}, no games: {out}")
    return 0


def prepare_inputs(
    out: Path,
    runtimes: Runtimes,
    details: dict[str, dict[str, instructions.IdentityDetails]] | None = None,
    scenarios: list[core.Scenario] | None = None,
) -> tuple[list[core.Scenario], dict[str, dict[str, Any]]]:
    """Resolve the exact profiled inputs, of every speed scenario by default,
    without running any preparation game."""
    binaries, builds, env = runtimes
    prepared: list[core.Scenario] = []
    identities: dict[str, dict[str, Any]] = {}

    def no_game(*args: object, **kwargs: object) -> NoReturn:
        raise RuntimeError("speed preparation runs no game")

    # `core.Job` starts its games through the module that defines it.
    modules = (core, game, *core.scenario_modules())
    games = [module for module in modules if hasattr(module, "run_game")]
    saved: list[Callable[..., core.Run]] = [m.run_game for m in games]
    for module in games:
        cast(Any, module).run_game = no_game
    try:
        for scenario in speed_scenarios() if scenarios is None else scenarios:
            name = scenario["name"]
            identity: dict[str, Any] = {}
            if details is not None:
                details[name] = {}
            job = core.Job(binaries, builds, out, 0, env)
            scenario = core.prepare_scenario(scenario, job, cast(core.Result, {}))
            for role in ROLES:
                # The per-role scenario run_scenario passes to run_game.
                setup = cast(
                    core.Scenario,
                    dict(
                        scenario,
                        **scenario.get("role_inputs", {}).get(role, {}),
                        witnesses=False,
                    ),
                )
                # The launch the stocktake profiles: prepare_game decides its
                # inputs, such as a save moved onto its map (#1238).
                plan = core.prepare_game(
                    setup,
                    binaries[role],
                    builds[role],
                    out / name / "plain" / role,
                    0,
                    env,
                    False,
                    instructions=instructions.Profiling.STOCKTAKE,
                )
                record = instructions.stocktake_record(plan)
                if details is not None:
                    details[name][role] = record["details"]
                identity[role] = record["identity"]
            # instructions.finish combines the candidate identity the same way.
            identity["candidate"]["compatible"] = instructions.digest(
                [identity["candidate"]["compatible"], identity["reference"]]
            )
            identities[name] = identity
            prepared.append(scenario)
    finally:
        for module, run_game in zip(games, saved, strict=True):
            cast(Any, module).run_game = run_game
    return prepared, identities


def processes() -> dict[int, dict[str, Any]]:
    """Live processes by pid: comm, state, parent, owner and CPU ticks."""
    found: dict[int, dict[str, Any]] = {}
    for entry in Path("/proc").iterdir():
        try:
            raw = (entry / "stat").read_text()
            fields = raw[raw.rindex(")") + 2 :].split()
            found[int(entry.name)] = dict(
                comm=raw[raw.index("(") + 1 : raw.rindex(")")],
                state=fields[0],
                parent=int(fields[1]),
                ticks=int(fields[11]) + int(fields[12]),
                uid=entry.stat().st_uid,
            )
        except (OSError, ValueError, IndexError):
            continue
    return found


class Hold:
    """Stop other builds, links, profiles and games; resume them on release."""

    def __init__(self, log: Path) -> None:
        self.log, self.done = log, threading.Event()
        self.stopped: set[int] = set()
        self.hz = os.sysconf("SC_CLK_TCK")
        self.thread: threading.Thread | None = None
        self.error: Exception | None = None

    def scan(
        self,
        before: dict[int, dict[str, Any]],
        elapsed: float,
        quiescing: bool = False,
    ) -> dict[int, dict[str, Any]]:
        table = processes()

        def ours(pid: int) -> bool:  # The collector and its timed games.
            while pid > 1 and pid != os.getpid():
                pid = table.get(pid, {}).get("parent", 0)
            return pid == os.getpid()

        observed = {
            pid: row
            for pid, row in table.items()
            if (
                row["comm"] in HEAVY or row["comm"].startswith(("openttd", "callgrind"))
            )
            and not ours(pid)
        }
        other = {p: r for p, r in observed.items() if r["state"] not in "ZXTt"}
        # Stopping a process cannot undo its overlap with the timed games.
        overlap = {
            p: r["comm"]
            for p, r in observed.items()
            if not quiescing
            and (p in other or r["ticks"] > before.get(p, {"ticks": 0})["ticks"])
        }
        for pid, row in other.items():
            if row["uid"] == os.getuid():  # Other users' processes stay recorded.
                self.stopped.add(pid)  # First: a signal may end this scan.
                try:
                    os.kill(pid, signal.SIGSTOP)
                except ProcessLookupError:
                    self.stopped.discard(pid)
        busy = {
            pid: [row["comm"], round(cpu, 3), ours(pid)]
            for pid, row in table.items()
            if (
                cpu := (row["ticks"] - before.get(pid, row)["ticks"])
                / self.hz
                / elapsed
            )
            > 0.02
        }
        unheld = {p: r["comm"] for p, r in other.items() if p not in self.stopped}
        entry = dict(
            time=time.time(),
            load=os.getloadavg(),
            busy=busy,
            unheld=unheld,
            overlap=overlap,
        )
        with self.log.open("a") as log:
            log.write(json.dumps(entry) + "\n")
        return table

    def start(self) -> None:
        before, started = self.scan({}, 1, True), time.monotonic()

        def watch() -> None:
            nonlocal before, started
            try:
                while not self.done.wait(2):
                    now = time.monotonic()
                    before, started = self.scan(before, now - started), now
                self.scan(before, max(time.monotonic() - started, 0.001))
            except Exception as error:
                self.error = error

        # Block stop signals before pthread_create so watch inherits that mask
        # and the kernel always delivers SIGTERM/SIGHUP/SIGINT to the main
        # thread (interrupting blocking syscalls instead of stranding it; #1742).
        thread = threading.Thread(target=watch, daemon=True)
        if hasattr(signal, "pthread_sigmask"):
            previous = signal.pthread_sigmask(signal.SIG_BLOCK, (*STOPS, signal.SIGINT))
            try:
                thread.start()
                self.thread = thread
            finally:
                signal.pthread_sigmask(signal.SIG_SETMASK, previous)
        else:
            thread.start()
            self.thread = thread

    def release(self) -> None:
        if self.done.is_set():
            return
        self.done.set()
        if self.thread is not None:
            self.thread.join()
        for pid in self.stopped:
            try:
                os.kill(pid, signal.SIGCONT)
            except ProcessLookupError:
                pass
        print(f"Released {len(self.stopped)} held processes", flush=True)
        if self.error is not None:
            raise RuntimeError("speed-pass process observation failed") from self.error


@contextmanager
def stops_raise() -> Generator[None, None, None]:
    """Turn a stop from outside into SystemExit, so that a `finally` still
    releases the held processes. Later stops are ignored while it does; one
    this process was started to ignore (`nohup`) stays ignored."""

    def stop(number: int, _frame: object) -> NoReturn:
        for each in previous:
            signal.signal(each, signal.SIG_IGN)
        raise SystemExit(128 + number)

    previous = {
        number: handler
        for number in STOPS
        if (handler := signal.getsignal(number)) != signal.SIG_IGN
    }
    for number in previous:
        signal.signal(number, stop)
    try:
        yield
    finally:
        for number, handler in previous.items():
            signal.signal(number, handler)


def collection_lock(migration: ModuleType) -> AbstractContextManager[None]:
    """Wait for any deep run (tools/deep.py) and keep it out until released."""
    return file_lock(migration.COMMON_LOCAL / LOCK_NAME, label="deep check")


def collect(out: Path, migration: ModuleType) -> int:
    manifest = json.loads((out / "manifest.json").read_text())
    if not manifest["profile"]:
        sys.exit("collect needs a bundle prepared with --profile for anchor Ir")
    if migration.git("rev-parse", "HEAD") != manifest["head"] or migration.git(
        "status", "--short"
    ):
        sys.exit("collect requires the clean checkout used by prepare")
    if (
        instructions.digest(Path(manifest["profile"]).read_bytes())
        != manifest["profile_sha256"]
    ):
        sys.exit("instruction profile changed after preparation")
    if (out / "observations.jsonl").exists():
        # summarize reads every observation in the bundle, so an earlier
        # rejected collection would reject this one too.
        sys.exit("bundle already collected; prepare a fresh one")
    env = migration.environment()
    if env.get("LD_LIBRARY_PATH", "") != manifest["ld_library_path"]:
        sys.exit("LD_LIBRARY_PATH differs from preparation")
    bundle = out / "frozen"
    builds = {role: bundle / f"{role}-runtime" for role in ROLES}
    binaries = {role: builds[role] / NAMES[role] for role in ROLES}
    with collection_lock(migration):
        scenarios, identities = prepare_inputs(out, Runtimes(binaries, builds, env))
        if identities != manifest["runtime_identities"]:
            sys.exit("runtime, libraries or inputs changed after preparation")
        collect_games(out, scenarios, binaries, builds, env)
    return summarize(out, manifest, [s["name"] for s in scenarios], GROUPS)


def collect_games(
    out: Path,
    scenarios: list[core.Scenario],
    binaries: dict[str, Path],
    builds: dict[str, Path],
    env: dict[str, str],
) -> None:
    """Prepare every launch before the hold; compare every pair after release."""
    plans: dict[tuple[int, str, int, str], core.Plan] = {}
    for group in range(GROUPS):
        for scenario in scenarios:
            for pair in range(PAIRS):
                for role in ROLES:
                    setup = cast(
                        core.Scenario,
                        dict(
                            scenario,
                            **scenario.get("role_inputs", {}).get(role, {}),
                            witnesses=False,
                        ),
                    )
                    folder = (
                        out / f"group-{group}" / scenario["name"] / str(pair) / role
                    )
                    plans[group, scenario["name"], pair, role] = core.prepare_game(
                        setup,
                        binaries[role],
                        builds[role],
                        folder,
                        1200,
                        env,
                        False,
                        isolate=True,
                    )
    hold = Hold(out / "observations.jsonl")
    runs: dict[tuple[int, str, int, str], core.Executed] = {}
    with stops_raise():
        try:
            hold.start()
            for group in range(GROUPS):
                for scenario in scenarios:
                    for pair in range(PAIRS):
                        for role in ROLES[:: 1 - 2 * ((group + pair) % 2)]:
                            key = group, scenario["name"], pair, role
                            runs[key] = core.execute_game(plans[key])
        finally:
            # The final timed game exits before any output is decoded.
            hold.release()
    for group in range(GROUPS):
        results = []
        for scenario in scenarios:
            recorded = iter(
                core.read_game(runs[group, scenario["name"], pair, role])
                for pair in range(PAIRS)
                for role in ROLES
            )
            results.append(
                core.run_scenario(
                    scenario,
                    binaries,
                    builds,
                    out,
                    20,
                    1200,
                    env,
                    PAIRS,
                    game_runner=lambda *args, recorded=recorded, **kwargs: next(
                        recorded
                    ),
                    prepared=True,
                )
            )
        (out / f"group-{group}.json").write_text(
            json.dumps({"results": results}, indent=2) + "\n"
        )


def summarize(
    out: Path, manifest: dict[str, Any], names: list[str], groups: int
) -> int:
    """Parse after release; refuse anchors from incomplete or failing groups."""
    profile = json.loads(Path(manifest["profile"]).read_text())
    counts = {r["scenario"]: r["instruction_speed"] for r in profile["results"]}
    medians: dict[str, list[float]] = {name: [] for name in names}
    for group in range(groups):
        for result in json.loads((out / f"group-{group}.json").read_text())["results"]:
            speed = result["plain_speed"]
            if not result["passed"] or len(speed["samples"]) != PAIRS:
                sys.exit(f"group {group} {result['scenario']} failed; no anchors")
            medians[result["scenario"]].append(
                speed["median_candidate_reference_ratio"]
            )
    if any(len(values) != GROUPS for values in medians.values()):
        sys.exit(f"only {groups} of {GROUPS} groups completed; no anchors")
    loads = [
        json.loads(line)
        for line in (out / "observations.jsonl").read_text().splitlines()
    ]
    if any(entry["unheld"] or entry["overlap"] for entry in loads):
        sys.exit("other builds, profiles or games ran during collection; no anchors")
    rows = [
        (
            n,
            statistics.median(medians[n]),
            counts[n]["candidate"]["Ir"],
            manifest["identities"][n],
        )
        for n in names
    ]
    (out / "anchors.json").write_text(
        json.dumps(dict(head=manifest["head"], medians=medians, rows=rows), indent=2)
        + "\n"
    )
    print(
        f"{len(loads)} observations: maximum 1-minute load "
        f"{max(entry['load'][0] for entry in loads):.2f}, "
        f"{sum(bool(entry['unheld']) for entry in loads)} with unheld processes"
    )
    print(f'SPEED_HEAD = "{manifest["head"][:10]}"\nSPEED_PASS = (')
    history = {name: ratios for name, ratios, _, _ in instructions.SPEED_PASS}
    for name, ratio, ir, identity in rows:
        ratios = (*history.get(name, ())[-2:], ratio)
        row = (name, ratios, ir, identity)
        print(f"    {row!r},".replace("'", '"'))
    print(")")
    return 0


def main(argv: list[str]) -> int:
    import migration

    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("action", choices=("prepare", "collect"))
    parser.add_argument("out", type=Path, help="pass directory (prepare creates it)")
    parser.add_argument(
        "--profile", type=Path, help="prepare: simulate --instructions report.json"
    )
    args = parser.parse_args(argv)
    if args.action == "prepare":
        return prepare(args.out.resolve(), args.profile, migration)
    if args.profile:
        parser.error("--profile is recorded by prepare")
    return collect(args.out.resolve(), migration)
