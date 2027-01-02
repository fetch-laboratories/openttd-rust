"""Compare the semantic simulation state of the reference and candidate games."""

import argparse
import concurrent.futures
import os
import shutil
import sys
import time
from collections.abc import Callable, Mapping, Sequence
from datetime import datetime, timezone
from functools import partial
from pathlib import Path
from types import ModuleType
from typing import Any

from validation_execution import file_lock

from . import (
    candidate_alone,
    configuration,
    continuation,
    memcheck,
    reference_stops,
)
from .game import HANG_STOP, copy_runtime, link_or_copy
from .instructions import Profiling, digest
from .models import ROOT, Result, Scenario
from .registry import (
    adapter_modules,
    scenario_list,
    scenario_modules,
)
from .savegame import MASKS
from .scenario_runner import run_scenario


def prune_simulation_runs(root: Path) -> None:
    """Keep the newest ten completed runs; unpublished reports are still active.
    A `--run-dir` run belongs to its deep run, whose housekeeping removes it."""
    completed = sorted(
        (
            run
            for run in root.iterdir()
            if (run / "report.json").is_file()
            and not (run / continuation.RECORD).is_file()
        ),
        key=lambda run: run.name,
        reverse=True,
    )
    for run in completed[10:]:
        shutil.rmtree(run, ignore_errors=True)


def argument_parser(prog: str | None = None) -> argparse.ArgumentParser:
    """The child's options; `migration.py simulate` reads them with it to
    validate scenario selection and profiling options."""
    parser = argparse.ArgumentParser(prog=prog, description=__doc__.split("\n\n")[0])
    parser.add_argument(
        "names", nargs="*", help="run only scenarios whose name contains one of these"
    )
    parser.add_argument(
        "--soak", action="store_true", help="larger set: more seeds, sizes and years"
    )
    parser.add_argument(
        "--self", action="store_true", help="compare the reference with itself"
    )
    parser.add_argument(
        "--candidate",
        type=Path,
        help="candidate binary (default: openttd-rust in migration.CANDIDATE_BUILD)",
    )
    parser.add_argument(
        "--candidate-alone",
        action="store_true",
        help=(
            "with --sanitize: run the candidate only and compare nothing; a "
            "scenario whose candidate reports something then runs both games"
        ),
    )
    parser.add_argument(
        "--memcheck",
        action="store_true",
        help=(
            "run the ordinary candidate only, under Valgrind's memcheck; every "
            "report fails its scenario, and nothing is compared"
        ),
    )
    parser.add_argument(
        "--jobs", type=int, default=max(1, min(4, (os.cpu_count() or 2) // 2))
    )
    parser.add_argument(
        "--limit", type=int, default=20, help="differences reported per snapshot"
    )
    parser.add_argument(
        "--timeout",
        type=int,
        help=f"seconds per game run (default {GAME_SECONDS}; {SLOW_GAME_SECONDS} for "
        "sanitized, profiled, benchmarked, memcheck and --soak runs)",
    )
    parser.add_argument("--list", action="store_true")
    parser.add_argument("--frozen-runtimes", type=Path, help="CI runtime bundle")
    parser.add_argument(
        "--instructions",
        action="store_true",
        help="profile the speed scenarios; no wall-speed samples",
    )
    parser.add_argument(
        "--stale-anchor",
        action="store_true",
        help=(
            "with --instructions: count although the anchors' host or inputs "
            "changed, with no projection for those scenarios"
        ),
    )
    parser.add_argument(
        "--pass-count",
        action="store_true",
        help=(
            "count the candidate's loop instructions in the named scenarios, "
            "for a pass's base and head (docs/speed.md, Instruction projections); "
            "no anchor"
        ),
    )
    parser.add_argument(
        "--candidate-sha256",
        help=(
            "with --pass-count, set by tools/migration.py: the candidate its "
            "build recorded, which the run refuses to replace"
        ),
    )
    parser.add_argument(
        "--benchmark",
        type=int,
        metavar="REPETITIONS",
        help="repeat only plain pairs in isolation; retain final scenario outputs",
    )
    parser.add_argument(
        "--prepare-water-save",
        choices=("ferry", "structures"),
        help="build a committed ship fixture using only the pinned reference",
    )
    parser.add_argument(
        "--prepare-aircraft-save",
        action="store_true",
        help="build the supplemental aircraft fixture with the pinned reference",
    )
    parser.add_argument(
        "--run-dir",
        type=Path,
        metavar="DIR",
        help=(
            "deep's whole-set members: keep one result per scenario in DIR and, "
            "called again, run only the scenarios without one"
        ),
    )
    parser.add_argument(
        "--deadline",
        type=float,
        metavar="TIME",
        help=(
            "with --run-dir, seconds since the epoch: start no scenario after it, "
            "end the games in flight and print Unfinished:"
        ),
    )
    return parser


# No game of an ordinary run came near this on a busy host; a hung one held a build
# slot for two hours at the slow limit (#1604).
GAME_SECONDS = 600
SLOW_GAME_SECONDS = 1200


def game_seconds(args: argparse.Namespace, sanitize: bool) -> int:
    """The limit of one game run: --timeout, or the default of its kind of run."""
    slow = (
        sanitize
        or args.soak
        or args.memcheck
        or args.instructions
        or args.pass_count
        or args.benchmark
    )
    return args.timeout or (SLOW_GAME_SECONDS if slow else GAME_SECONDS)


def check_instructions(
    parser: argparse.ArgumentParser, args: argparse.Namespace
) -> None:
    if args.stale_anchor and not args.instructions:
        parser.error("--stale-anchor requires --instructions")
    if args.instructions and (args.benchmark or args.soak):
        parser.error("--instructions conflicts with --benchmark/--soak")


def check_sanitized(
    parser: argparse.ArgumentParser, args: argparse.Namespace, sanitize: bool
) -> None:
    if sanitize and (args.instructions or args.benchmark or args.frozen_runtimes):
        parser.error(
            "sanitized games take no --instructions, --benchmark or --frozen-runtimes"
        )
    if args.candidate_alone and (not sanitize or args.self):
        parser.error("--candidate-alone requires --sanitize, without --self")
    if args.memcheck and (
        sanitize
        or args.self
        or args.instructions
        or args.pass_count
        or args.benchmark
        or args.frozen_runtimes
        or args.prepare_water_save
        or args.prepare_aircraft_save
    ):
        parser.error(
            "--memcheck runs the ordinary candidate alone, without profiling or "
            "fixture preparation"
        )
    if args.memcheck and not memcheck.installed():
        parser.error("--memcheck needs valgrind on PATH")


def check_run_dir(parser: argparse.ArgumentParser, args: argparse.Namespace) -> None:
    """A continued run compares plain games; profiles and fixtures are one call's."""
    if args.deadline is not None and args.run_dir is None:
        parser.error("--deadline applies only with --run-dir")
    if args.run_dir is not None and (
        args.instructions
        or args.pass_count
        or args.benchmark
        or args.prepare_water_save
        or args.prepare_aircraft_save
    ):
        parser.error(
            "--run-dir takes no --instructions, --pass-count, --benchmark or "
            "fixture preparation"
        )


def select_scenarios(every: list[Scenario], names: Sequence[str]) -> list[Scenario]:
    """Select scenarios matching `names`, preserving selector argument order."""
    if not names:
        return list(every)
    exact = {s["name"] for s in every}
    selected: list[Scenario] = []
    seen: set[str] = set()
    for selector in names:
        matches = (
            [s for s in every if s["name"] == selector]
            if selector in exact
            else [s for s in every if selector in s["name"]]
        )
        for match in matches:
            if match["name"] not in seen:
                seen.add(match["name"])
                selected.append(match)
    return selected


def main(driver: ModuleType | None = None) -> int:
    if driver is None:
        import migration as driver

    migration = driver
    parser = argument_parser()
    args = parser.parse_args()
    configuration.configure(
        configuration.Configuration(
            common_local=migration.COMMON_LOCAL,
            reference=migration.REFERENCE,
            reference_build=migration.REFERENCE_BUILD,
            candidate_build=migration.CANDIDATE_BUILD,
            sanitize=migration.SANITIZE,
            memcheck=args.memcheck,
        )
    )

    args.timeout = game_seconds(args, migration.SANITIZE)
    if args.jobs < 1:
        parser.error("--jobs must be positive")
    if args.benchmark is not None and args.benchmark < 1:
        parser.error("--benchmark repetitions must be positive")
    if args.benchmark and args.jobs != 1:
        parser.error("--benchmark requires --jobs 1")

    check_instructions(parser, args)
    check_sanitized(parser, args, migration.SANITIZE)
    check_pass_count(parser, args)
    check_run_dir(parser, args)
    every = scenario_list(args.soak)
    if args.instructions:
        from .instructions import PROFILED

        every = [s for s in every if s["name"] in PROFILED]
    # An exact scenario name selects only that scenario; anything else is a substring filter.
    unmatched = [
        name for name in args.names if not any(name in s["name"] for s in every)
    ]
    if unmatched:
        parser.error(f"no scenario matches selectors {unmatched}; see --list")
    scenarios = select_scenarios(every, args.names)
    if not scenarios:
        parser.error(f"no scenario matches {args.names}; see --list")
    if args.list:
        print("\n".join(s["name"] for s in scenarios))
        return 0
    stamp = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%SZ")
    simulation = migration.LOCAL / "simulation"
    simulation.mkdir(parents=True, exist_ok=True)
    prune_simulation_runs(simulation)
    runner = one_run if args.run_dir is None else continued_run
    return runner(args, scenarios, migration, parser, stamp)


class ProfileRefused(Exception):
    """A profile stopped before its games, with the report to print."""


def one_run(
    args: argparse.Namespace,
    scenarios: list[Scenario],
    migration: ModuleType,
    parser: argparse.ArgumentParser,
    stamp: str,
) -> int:
    """An ordinary run, or a fixture preparation, in its own new directory."""
    simulation = migration.LOCAL / "simulation"
    out = simulation / f"{stamp}-{os.getpid()}"  # concurrent runs never share
    out.mkdir()
    migration.COMMON_LOCAL.mkdir(parents=True, exist_ok=True)
    report: dict[str, Any] | None = None
    try:
        if args.prepare_water_save:
            from .ships import prepare_water_save

            prepare_water_save(args.prepare_water_save, migration, out, args.timeout)
            return 0
        if args.prepare_aircraft_save:
            from .aircraft import prepare_aircraft_save

            prepare_aircraft_save(migration, out, args.timeout)
            return 0
        report = run_simulation(args, scenarios, migration, out, parser, stamp)
    except ProfileRefused as refused:
        # Pruning would take a directory without a report for an active run.
        shutil.rmtree(out)
        sys.exit(str(refused))
    finally:
        for role in ("reference", "candidate"):
            shutil.rmtree(out / f"{role}-runtime", ignore_errors=True)
        shutil.rmtree(out / "gui-input", ignore_errors=True)
        shutil.rmtree(out / "net-preload", ignore_errors=True)
        if report is not None and report["passed"]:
            shutil.rmtree(out / "_warmups", ignore_errors=True)
    return publish(report, out)


def publish(report: Mapping[str, Any], out: Path) -> int:
    """Publish completion only after workers and runtime cleanup finish. Atomic
    replacement keeps concurrent startup pruning away from active runs."""
    continuation.write_json(out / "report.json", report)
    return summary(report, out)


def summary(report: Mapping[str, Any], out: Path) -> int:
    results = report["results"]
    # A reference stop passed against the candidate itself, not the original.
    stops = sum(r["passed"] and "reference_stop" in r for r in results)
    # Nor were the ones whose candidate alone was clean compared.
    alone = sum(clean_alone(r) for r in results)
    passed = sum(r["passed"] for r in results) - stops - alone
    shown = f", {stops} reference stops" if stops else ""
    shown += f", {alone} clean with the candidate alone" if alone else ""
    print(
        f"Simulation: {passed}/{len(results)} scenarios equal{shown}, "
        f"{sum(r['snapshots'] for r in results)} snapshots in {report['seconds']} s. Report: {out / 'report.json'}"
    )
    return 0 if report["passed"] else 1


def clean_alone(result: Mapping[str, Any]) -> bool:
    """Whether the scenario ended with its candidate alone, uncompared."""
    record = result.get("candidate_alone")
    return record is not None and not any(record.values())


def continued_run(
    args: argparse.Namespace,
    scenarios: list[Scenario],
    migration: ModuleType,
    parser: argparse.ArgumentParser,
    stamp: str,
) -> int:
    """One call of a run kept in `--run-dir`: a run whose report is published
    replays its summary; otherwise the scenarios without a result run."""
    out = args.run_dir.resolve()
    run = continuation.RunDirectory(out)
    migration.COMMON_LOCAL.mkdir(parents=True, exist_ok=True)
    continuation.own_group()
    try:
        with run.held():
            if (published := run.published()) is not None:
                return summary(published, out)
            run.watch(args.deadline)
            report: dict[str, Any] | None = None
            try:
                report = run_simulation(args, scenarios, migration, out, parser, stamp)
            finally:
                # A refused call leaves the run's files as it found them.
                for role in ("reference", "candidate") if run.begun else ():
                    shutil.rmtree(out / f"{role}-runtime", ignore_errors=True)
                if run.begun and report is not None and report["passed"]:
                    shutil.rmtree(out / "_warmups", ignore_errors=True)
            code = publish(report, out)
            run.remove_results()
            return code
    except continuation.Refused as refusal:
        print(f"{continuation.REFUSED} {refusal}", flush=True)
        return 2


def sanitizer_summary(
    results: Sequence[Mapping[str, Any]],
) -> dict[str, dict[str, list[str]]]:
    """Each sanitizer report key with the scenarios that raised it, by category."""
    summary: dict[str, dict[str, list[str]]] = {
        "original": {},
        "candidate_only": {},
        "reference_only": {},
        # Scenarios the original's own memory error stops, by site (#1241).
        "reference_stops": {},
    }
    for result in results:
        for category, keys in summary.items():
            if category == "reference_stops":
                continue
            for key in result.get("sanitizer", {}).get(category, []):
                keys.setdefault(key, []).append(result["scenario"])
        if stop := result.get("reference_stop"):
            summary["reference_stops"].setdefault(stop["site"], []).append(
                result["scenario"]
            )
    return summary


def speed_summary(result: Mapping[str, Any], pass_count: bool) -> str:
    """A scenario line's speed: its plain ratio and record, or its pass count."""
    ratio = result["plain_speed"]["median_candidate_reference_ratio"]
    speed = f", plain {ratio:.3f}x" if ratio is not None else ""
    counted = result.get("instruction_speed", {}).get("candidate", {})
    if pass_count and "Ir" in counted:
        speed += f", candidate {counted['Ir']} Ir"
    reference = result.get("instruction_speed", {}).get("reference", {})
    if reference.get("reference_measurements") == 1:
        speed += ", reference Ir unconfirmed"
    budget = result["plain_speed"].get("budget")
    if budget is not None:
        speed += f", record {budget['record']:.3f}x ({budget['change_percent']:+.1f}%)"
    return speed


def check_pass_count(parser: argparse.ArgumentParser, args: argparse.Namespace) -> None:
    """A pass count counts this checkout's candidate build in named games."""
    if args.pass_count and (
        args.instructions
        or args.benchmark
        or args.soak
        or args.self
        or args.candidate
        or args.frozen_runtimes
        or args.prepare_water_save
        or args.prepare_aircraft_save
    ):
        parser.error(
            "--pass-count counts this checkout's candidate build; it takes no "
            "--instructions, --benchmark, --soak, --self, --candidate, "
            "--frozen-runtimes or fixture preparation"
        )
    if bool(args.pass_count) != bool(args.candidate_sha256):
        parser.error(
            "run --pass-count through python3 tools/migration.py simulate, "
            "which binds the count to its own candidate build"
        )


def check_counted_build(
    args: argparse.Namespace, candidate: Path, parser: argparse.ArgumentParser
) -> None:
    """A pass count counts the candidate its driver built, not a later build's."""
    if args.pass_count and digest(candidate.read_bytes()) != args.candidate_sha256:
        parser.error(
            f"{candidate} is not the candidate this pass count built; "
            "another build replaced it, so run the count again"
        )


def profiling(args: argparse.Namespace) -> Profiling:
    if args.pass_count:
        return Profiling.PASS_COUNT
    if args.stale_anchor:
        return Profiling.STALE_ANCHOR
    return Profiling.STOCKTAKE if args.instructions else Profiling.OFF


def check_anchors(
    args: argparse.Namespace,
    scenarios: list[Scenario],
    out: Path,
    frozen: tuple[dict[str, Path], dict[str, Path], dict[str, str]],
) -> None:
    """Stop a profile whose anchors its frozen games, builds and environment no
    longer match, or whose scenarios they cannot prepare, unless
    `--stale-anchor` asks for the counts alone."""
    if not args.instructions or args.stale_anchor:
        return
    from . import speed  # It imports core, which imports this module.

    common_local = configuration.configuration().common_local
    report = speed.profile_refusal(
        scenarios, out, speed.Runtimes(*frozen), common_local
    )
    if report:
        raise ProfileRefused(report)


def _link_prebuilt_gui_input(bundle: Path | None, out: Path) -> None:
    if bundle is None:
        return
    prebuilt = bundle.resolve() / "gui-input/libopenttd_gui_input.so"
    if prebuilt.is_file():
        target = out / "gui-input/libopenttd_gui_input.so"
        target.parent.mkdir(parents=True, exist_ok=True)
        link_or_copy(prebuilt, target)


def _link_prebuilt_net_preload(bundle: Path | None, out: Path) -> None:
    if bundle is None:
        return
    prebuilt = bundle.resolve() / "net-preload/libopenttd_net_preload.so"
    if prebuilt.is_file():
        target = out / "net-preload/libopenttd_net_preload.so"
        target.parent.mkdir(parents=True, exist_ok=True)
        link_or_copy(prebuilt, target)


def run_simulation(
    args: argparse.Namespace,
    scenarios: list[Scenario],
    migration: ModuleType,
    out: Path,
    parser: argparse.ArgumentParser,
    stamp: str,
) -> dict[str, Any]:
    # A continued run is the run directory this process holds (`--run-dir`).
    run = continuation.active
    candidate_commit = migration.git("rev-parse", "HEAD")
    candidate_status = migration.git("status", "--short")
    # A continued run makes its copies aside and compares them with its record
    # before it touches any file of the run directory.
    staging = out / f".staging-{os.getpid()}" if run else out
    staging.mkdir(exist_ok=True)
    try:
        builds, binaries, links = runtime_copies(args, migration, parser, staging)
        if run:
            selected = run.begin(
                {
                    "commit": candidate_commit,
                    "status": candidate_status,
                    "options": run_options(args, migration),
                },
                [s["name"] for s in scenarios],
                {
                    role: continuation.tree_digests(build)
                    for role, build in builds.items()
                },
                links,
            )
            moved = {
                build: out / build.name for build in dict.fromkeys(builds.values())
            }
            for source, target in moved.items():
                source.replace(target)
            binaries = {
                role: moved[builds[role]] / binary.name
                for role, binary in binaries.items()
            }
            builds = {role: moved[build] for role, build in builds.items()}
            order = {name: index for index, name in enumerate(selected)}
            scenarios = sorted(
                (s for s in scenarios if s["name"] in order),
                key=lambda s: order[s["name"]],
            )
    finally:
        if run:
            shutil.rmtree(staging, ignore_errors=True)
    _link_prebuilt_gui_input(args.frozen_runtimes, out)
    _link_prebuilt_net_preload(args.frozen_runtimes, out)
    # Freeze the two scenario AIs before workers launch; both roles install the
    # same immutable script bytes while command parameters remain per-run.
    for module in scenario_modules():
        if not hasattr(module, "AI_FOLDER"):
            continue
        folder = module.AI_FOLDER
        selected_ai = [s for s in scenarios if module.uses_ai(s)]
        if not selected_ai:
            continue
        frozen = out / "scenario-ai" / folder
        shutil.copytree(ROOT / "tools" / folder, frozen)
        for scenario in selected_ai:
            scenario["scenario_ai"] = str(frozen)

    # The driver's environment supplies bootstrapped runtime libraries locally.
    env = migration.environment()
    check_anchors(args, scenarios, out, (binaries, builds, env))

    started = time.monotonic()
    # A local run holds a build slot, so it starts no game after its first hung one;
    # CI's shards and deep's continued runs go on.
    HANG_STOP.reset(run is None and args.frozen_runtimes is None)
    runner = unless_hung(scenario_runner(args))
    with concurrent.futures.ThreadPoolExecutor(args.jobs) as pool:
        futures = {
            pool.submit(
                runner,
                s,
                binaries,
                builds,
                out,
                args.limit,
                args.timeout,
                env,
                args.benchmark or 0,
                profiling(args),
            ): s
            for s in scenarios
        }
        results, unrun = collect(futures, args, run)
    if run:
        run.close()
        results = run.load()
    results.sort(key=lambda r: r["scenario"])
    report = {
        "schema_version": 1,
        "mode": report_mode(args),
        "execution": "Linux child RLIMIT_NPROC=0; original synchronous thread-failure fallback",
        "started_at": stamp,
        "benchmark_repetitions": args.benchmark or 0,
        "jobs": args.jobs,
        "candidate_commit": candidate_commit,
        "candidate_status": candidate_status,
        "masks": {":".join(key): reason for key, reason in MASKS.items()},
        "sanitizers": sanitizer_summary(results) if migration.SANITIZE else None,
        "masked_differences": {
            key: sum(r["stats"]["masked"].get(key, 0) for r in results)
            for key in sorted({k for r in results for k in r["stats"]["masked"]})
        },
        "seconds": round(time.monotonic() - started, 1),
        "results": results,
        "not_run": sorted(unrun),
        "passed": not HANG_STOP.hung and all(r["passed"] for r in results),
    }
    if run and run.record:
        report["calls"] = run.record["calls"]
    return report


def unless_hung(runner: Callable[..., Result]) -> Callable[..., Result | None]:
    """`runner`, or None for a scenario that would start after a hung game."""

    def start(*job: object) -> Result | None:
        return None if HANG_STOP.hung else runner(*job)

    return start


def collect(
    futures: Mapping[concurrent.futures.Future[Result | None], Scenario],
    args: argparse.Namespace,
    run: continuation.RunDirectory | None,
) -> tuple[list[Result], list[str]]:
    """Print and return each result as it ends, and the scenarios that never ran."""
    results: list[Result] = []
    unrun: list[str] = []
    for future in concurrent.futures.as_completed(futures):
        result = future.result()
        if result is None:
            unrun.append(futures[future]["name"])
            continue
        results.append(result)
        if run:
            run.save(result)
        print_result(result, args)
    if HANG_STOP.hung:
        print(
            f"{HANG_STOP.hung} ran into its limit of {args.timeout} s; scenarios not "
            f"run after it: {', '.join(sorted(unrun)) or 'none'}",
            flush=True,
        )
    return results, unrun


def scenario_runner(args: argparse.Namespace) -> Callable[..., Result]:
    if args.memcheck:
        return partial(candidate_alone.run, None)
    pair = partial(reference_stops.run, run_scenario)
    return partial(candidate_alone.run, pair) if args.candidate_alone else pair


def report_mode(args: argparse.Namespace) -> str:
    if args.memcheck:
        return "memcheck"
    if args.candidate_alone:
        return "candidate-alone"
    return "reference-vs-reference" if args.self else "reference-vs-candidate"


def run_options(
    args: argparse.Namespace, migration: ModuleType
) -> continuation.RunOptions:
    """What a continuing call must repeat: the options that shape a result."""
    return continuation.RunOptions(
        soak=args.soak,
        self=args.self,
        candidate=str(args.candidate) if args.candidate else None,
        frozen_runtimes=str(args.frozen_runtimes) if args.frozen_runtimes else None,
        jobs=args.jobs,
        limit=args.limit,
        timeout=args.timeout,
        names=list(args.names),
        sanitize=bool(migration.SANITIZE),
        candidate_alone=args.candidate_alone,
        memcheck=args.memcheck,
    )


def print_result(result: Mapping[str, Any], args: argparse.Namespace) -> None:
    status = "ok  " if result["passed"] else "FAIL"
    speed = speed_summary(result, args.pass_count)
    print(
        f"{status} {result['scenario']}: {result['snapshots']} snapshots, "
        f"{result['stats']['chunks']} chunks, {result['stats']['elements']} elements{speed}",
        flush=True,
    )
    if clean_alone(result):
        print("     the candidate alone; not compared with the original", flush=True)
    if stop := result.get("reference_stop"):
        print(
            f"     reference stop at {stop['site']}: not compared with the original;"
            " the candidate ran in both roles",
            flush=True,
        )
    for note in result.get("notes", ()):
        print(f"     note: {note}", flush=True)
    for problem in result["problems"]:
        print(f"     {problem}", flush=True)
    for diff in result["differences"][: args.limit]:
        print(
            f"     {diff['snapshot']} {diff['chunk']}/{diff['element']}/{diff['field']}: "
            f"{diff['reference']} -> {diff['candidate']}",
            flush=True,
        )


def runtime_copies(
    args: argparse.Namespace,
    migration: ModuleType,
    parser: argparse.ArgumentParser,
    out: Path,
) -> tuple[dict[str, Path], dict[str, Path], dict[str, str]]:
    """Freeze both games and their data in `out`, with every adapter of a bundle.
    A continued run also captures, under each live tree's lock, the inputs its
    scenarios link from that tree later (#1213): a sanitized run's include the
    ordinary candidate tree's, which the probes link, when that tree exists."""
    links: dict[str, str] = {}
    capture = continuation.captured if continuation.active else lambda build: {}
    builds = {role: out / f"{role}-runtime" for role in ("reference", "candidate")}
    if args.frozen_runtimes:
        if args.self or args.candidate:
            parser.error("--frozen-runtimes conflicts with --self/--candidate")
        bundle = args.frozen_runtimes.resolve()
        binaries: dict[str, Path] = {}
        for role in ("reference", "candidate"):
            source = (
                bundle
                / f"{role}-runtime"
                / ("openttd" if role == "reference" else "openttd-rust")
            )
            binaries[role] = copy_runtime(
                source.parent, source, builds[role], hardlink=True
            )
            for module in adapter_modules():
                name = module.__name__.rsplit(".", 1)[1]
                shutil.copytree(
                    source.parent / name,
                    builds[role] / name,
                    copy_function=link_or_copy,
                )
    else:
        # The game finds its data next to the executable, so copy the shared
        # reference's runtime while no other worktree can rebuild it,
        # then run without holding the lock.
        with migration.reference_lock(shared=True):
            shared = migration.REFERENCE_BUILD.resolve()
            reference = copy_runtime(shared, shared / "openttd", builds["reference"])
            links.update(capture(shared))
        binaries = {"reference": reference}
        if args.self:
            builds["candidate"], binaries["candidate"] = builds["reference"], reference
        else:
            candidate = (
                args.candidate or migration.CANDIDATE_BUILD / "openttd-rust"
            ).resolve()
            if not candidate.is_file():
                parser.error(
                    f"candidate binary {candidate} is missing; run python3 tools/migration.py build"
                )
            with file_lock(
                candidate.parent / ".migration.lock",
                shared=True,
                label="candidate capture",
            ):
                binaries["candidate"] = copy_runtime(
                    candidate.parent, candidate, builds["candidate"], candidate=True
                )
                links.update(capture(candidate.parent))
            check_counted_build(args, binaries["candidate"], parser)
    ordinary = migration.ROOT / "build-rust"  # The tree tools/probe.py's BUILD names.
    if continuation.active and migration.SANITIZE and ordinary.is_dir():
        # A sanitized run's probes still link the ordinary tree (#1241).
        with migration.candidate_lock(ordinary, shared=True):
            links.update(capture(ordinary))
    return builds, binaries, links
