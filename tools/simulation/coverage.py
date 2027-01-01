"""Measure what the default scenarios execute of the pinned original; this is guidance, not evidence.

`coverage.py --show FILE:LINES...` lists the scenarios of the newest run that reach lines of the
original, such as `station_cmd.cpp:5040` or `economy.cpp:550-640`."""

import argparse
import concurrent.futures
import json
import multiprocessing
import shutil
import subprocess
import sys
from collections.abc import Iterable, Iterator, Mapping
from dataclasses import dataclass
from datetime import datetime, timezone
from itertools import zip_longest
from pathlib import Path
from typing import Any, NotRequired, TypedDict, cast

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import migration  # noqa: E402
from simulation import core, reference_stops  # noqa: E402
from simulation.sanitizers import REFERENCE_STOPS  # noqa: E402


class Line(TypedDict):
    line_number: int
    function_name: str
    count: int
    branches: list[int]


class Function(TypedDict):
    name: str
    demangled_name: str
    start_line: int
    execution_count: int


class Source(TypedDict):
    lines: list[Line]
    functions: list[Function]


# The sources of the original, by path below `src/`.
Trace = dict[str, Source]
# Each source's executable lines, with the scenarios that reach one and how often.
Hits = dict[str, dict[int, dict[str, int]]]


class Counts(TypedDict):
    lines: int
    lines_covered: int
    branches: int
    branches_covered: int


class FunctionSummary(Function, Counts):
    pass


class FileSummary(Counts):
    file: str
    functions: list[FunctionSummary]


class Report(TypedDict):
    totals: Counts
    files: list[FileSummary]
    unique_lines: dict[str, list[tuple[str, int]]]
    baseline: NotRequired[dict[str, Any]]
    failed: NotRequired[dict[str, str]]
    silent: NotRequired[dict[str, int]]
    stopped: NotRequired[list[str]]


def counts(lines: list[Line]) -> Counts:
    return Counts(
        lines=len({line["line_number"] for line in lines}),
        lines_covered=len({line["line_number"] for line in lines if line["count"]}),
        branches=sum(len(line["branches"]) for line in lines),
        branches_covered=sum(bool(b) for line in lines for b in line["branches"]),
    )


def merge(traces: Iterable[Trace]) -> Trace:
    """Add counts up by line and function: a header's line has one entry in each object
    that includes it, and a template's line one for each instance."""
    lines: dict[str, dict[tuple[int, str], Line]] = {}
    functions: dict[str, dict[str, Function]] = {}
    for trace in traces:
        for file, source in trace.items():
            known_lines = lines.setdefault(file, {})
            for line in source["lines"]:
                key = (line["line_number"], line["function_name"])
                if (old := known_lines.get(key)) is None:
                    known_lines[key] = Line(**line)
                else:
                    old["count"] += line["count"]
                    old["branches"] = [
                        x + y
                        for x, y in zip_longest(
                            old["branches"], line["branches"], fillvalue=0
                        )
                    ]
            known_functions = functions.setdefault(file, {})
            for function in source["functions"]:
                if (seen := known_functions.get(function["name"])) is None:
                    known_functions[function["name"]] = Function(**function)
                else:
                    seen["execution_count"] += function["execution_count"]
    return {
        file: Source(
            lines=[lines[file][key] for key in sorted(lines[file])],
            functions=sorted(
                functions[file].values(), key=lambda f: (f["start_line"], f["name"])
            ),
        )
        for file in sorted(lines)
    }


def indexed(traces: Iterable[tuple[str, Trace]], hits: Hits) -> Iterator[Trace]:
    """Pass traces on, entering in `hits` which scenario reaches which line."""
    for name, trace in traces:
        for file, source in trace.items():
            known = hits.setdefault(file, {})
            for line in source["lines"]:
                found = known.setdefault(line["line_number"], {})
                if line["count"]:
                    found[name] = found.get(name, 0) + line["count"]
        yield trace


def summarize(merged: Trace, hits: Hits, scenarios: Iterable[str]) -> Report:
    """Keep physical lines unique across template instances; retain compiler branches."""
    files: list[FileSummary] = []
    for file, source in merged.items():
        by_function: dict[str, list[Line]] = {}
        for line in source["lines"]:
            by_function.setdefault(line["function_name"], []).append(line)
        files.append(
            FileSummary(
                file=file,
                **counts(source["lines"]),
                functions=[
                    FunctionSummary(
                        **function, **counts(by_function.get(function["name"], []))
                    )
                    for function in source["functions"]
                ],
            )
        )
    unique: dict[str, list[tuple[str, int]]] = {name: [] for name in scenarios}
    for file in sorted(hits):
        for number, found in sorted(hits[file].items()):
            if len(found) == 1:
                unique[next(iter(found))].append((file, number))
    return {
        "totals": Counts(
            lines=sum(file["lines"] for file in files),
            lines_covered=sum(file["lines_covered"] for file in files),
            branches=sum(file["branches"] for file in files),
            branches_covered=sum(file["branches_covered"] for file in files),
        ),
        "files": files,
        "unique_lines": unique,
    }


def fraction(covered: int, total: int) -> str:
    return (
        f"{covered} of {total} ({100 * covered / total:.2f}%)"
        if total
        else "0 of 0 (no emitted code)"
    )


def markdown(report: Report) -> str:
    totals = report["totals"]
    text = [
        "# Original simulation coverage",
        "",
        "Guidance only. Linux GCC, -O0, all compiler branches (including exception edges).",
        f"Lines: {fraction(totals['lines_covered'], totals['lines'])}. Branches: {fraction(totals['branches_covered'], totals['branches'])}.",
        "",
        "## Twenty least-covered files",
        "",
        "| Original file | Lines | Branches |",
        "| --- | --- | --- |",
    ]
    files = sorted(
        (file for file in report["files"] if file["lines"]),
        key=lambda f: (f["lines_covered"] / f["lines"], f["file"]),
    )
    text += [
        f"| `{f['file']}` | {fraction(f['lines_covered'], f['lines'])} | {fraction(f['branches_covered'], f['branches'])} |"
        for f in files[:20]
    ]
    zero = [name for name, lines in report["unique_lines"].items() if not lines]
    if failed := report.get("failed"):
        text += [
            "",
            f"## Scenarios left out, which failed ({len(failed)})",
            "",
            *[f"- `{name}`: {reason}" for name, reason in failed.items()],
        ]
    if stopped := report.get("stopped"):
        text += [
            "",
            "Measured up to where the original stops by its own fault: "
            + ", ".join(f"`{name}`" for name in stopped),
        ]
    if silent := report.get("silent"):
        text += [
            "",
            f"## Scenarios measured in part ({len(silent)})",
            "",
            "Games of theirs wrote no counters, as one that is killed does: a line that only",
            "those games reach counts as not reached.",
            "",
            *[f"- `{name}`: {games} games" for name, games in silent.items()],
        ]
    text += [
        "",
        f"## Scenarios with no unique original line ({len(zero)} of {len(report['unique_lines'])})",
        "",
        *[f"- `{name}`" for name in zero],
        "",
    ]
    return "\n".join(text)


def original_path(name: str, folder: Path) -> str | None:
    """The path below the original's `src/` of a source as gcov names it, or None: from the
    compile's folder, or from the original's own folder, which `gcov -s` cuts off."""
    sources = (migration.REFERENCE / "src").resolve()
    for start in (folder, migration.REFERENCE):
        path = (start / name).resolve()
        if path.is_relative_to(sources) and path.is_file():
            return str(path.relative_to(sources))
    return None


def read_counters(tree: Path) -> Trace:
    """Read a tree of `.gcda` files with gcov itself. It prints to a pipe, so runs side by
    side share no file, as gcovr's did in the one object directory (#1719)."""
    # gcov looks for an object's notes beside its counters.
    for data in (objects := sorted(tree.rglob("*.gcda"))):
        notes = (Path("/") / data.relative_to(tree)).with_suffix(".gcno")
        if not notes.is_file():
            raise RuntimeError(f"Missing instrumentation notes: {notes}")
        data.with_suffix(".gcno").symlink_to(notes)
    command = ["gcov", "--json-format", "--stdout", "--branch-probabilities"]
    # Only the original's sources: the system headers are four fifths of the output.
    command += ["--relative-only", "--source-prefix", str(migration.REFERENCE)]
    output = gcov([*command, *map(str, objects)], tree)
    paths: dict[tuple[str, str], str | None] = {}

    def traces() -> Iterable[Trace]:
        for document in filter(None, output.splitlines()):
            compiled = json.loads(document)
            folder = compiled["current_working_directory"]
            for source in compiled["files"]:
                key = (folder, source["file"])
                if key not in paths:
                    paths[key] = original_path(source["file"], Path(folder))
                if (path := paths[key]) is None or path.startswith("3rdparty/"):
                    continue
                yield {
                    path: Source(
                        lines=[
                            Line(
                                line_number=line["line_number"],
                                function_name=line.get("function_name", ""),
                                count=line["count"],
                                branches=[b["count"] for b in line["branches"]],
                            )
                            for line in source["lines"]
                        ],
                        functions=[
                            Function(
                                name=function["name"],
                                demangled_name=function["demangled_name"],
                                start_line=function["start_line"],
                                execution_count=function["execution_count"],
                            )
                            for function in source["functions"]
                        ],
                    )
                }

    return merge(traces())


def gcov(command: list[str], folder: Path) -> bytes:
    done = subprocess.run(command, cwd=folder, capture_output=True, check=False)
    if done.returncode:
        reason = done.stderr.decode(errors="replace").strip()[-500:]
        raise RuntimeError(f"{command[0]} exited with {done.returncode}: {reason}")
    return done.stdout


def collect(prefix: Path, output: Path) -> int:
    """Merge the counters of a scenario's games, read them and drop them. Returns how many
    games wrote none."""
    games = sorted(prefix.iterdir())
    processes = [game for game in games if any(game.rglob("*.gcda"))]
    if not processes:
        raise RuntimeError(f"Missing process coverage in {prefix}")
    merged = processes[0]
    for number, process in enumerate(processes[1:]):
        target = prefix / f"merged-{number}"
        gcov(
            ["gcov-tool", "merge", str(merged), str(process), "-o", str(target)], prefix
        )
        shutil.rmtree(merged)
        shutil.rmtree(process)
        merged = target
    trace = read_counters(merged)
    if not any(line["count"] for source in trace.values() for line in source["lines"]):
        raise RuntimeError(f"Empty original coverage: {output}")
    output.write_text(json.dumps(trace))
    shutil.rmtree(prefix)
    return len(games) - len(processes)


@dataclass(frozen=True)
class Original:
    """The instrumented original of a run, and the run's folder."""

    binary: Path
    runtime: Path
    out: Path
    timeout: int


def own_stop(name: str, folder: Path, build: Path) -> bool:
    """Whether a scenario failed only where the original stops by its own fault."""
    if (stop := REFERENCE_STOPS.get(name)) is None:
        return False
    ended = [
        (code, code == stop.exit and stop.proven(game))
        for _, game, code in reference_stops.games(folder, {"reference": build})
    ]
    return any(proven for _, proven in ended) and all(
        code == 0 or proven for code, proven in ended
    )


def measure(scenario: Mapping[str, Any], original: Original) -> bool:
    """Run a scenario on the instrumented original and leave its counters in `profiles/`.
    Returns whether the original stopped by its own fault, as it may in REFERENCE_STOPS."""
    name = scenario["name"]
    folder = original.out / "runs" / name
    folder.mkdir(parents=True)
    prefix = original.out / "profiles" / name
    prefix.mkdir(parents=True)
    env = dict(migration.environment(), OPENTTD_COVERAGE_PREFIX=str(prefix))
    binaries = dict(reference=original.binary, candidate=original.binary)
    builds = dict(reference=original.runtime, candidate=original.runtime)
    last = cast(core.Run, {})

    def reference_game(
        s: core.Scenario,
        executable: Path,
        data: Path,
        run_dir: Path,
        seconds: int,
        base_env: dict[str, str],
        desync: bool,
        *,
        isolate: bool = False,
    ) -> core.Run:
        # Self-mode's candidate checks inspect the same original run. Preparation
        # hooks still run their original reference-only captures in this workspace.
        nonlocal last
        if run_dir.name == "reference":
            last = core.run_game(
                s, executable, data, run_dir, seconds, base_env, desync, isolate=isolate
            )
        return last

    token = migration.SCENARIO_COVERAGE_PREFIX.set(str(prefix))
    try:
        result = core.run_scenario(
            cast(core.Scenario, scenario),
            binaries,
            builds,
            folder,
            20,
            original.timeout,
            env,
            game_runner=reference_game,
        )
    finally:
        migration.SCENARIO_COVERAGE_PREFIX.reset(token)
    (folder / "result.json").write_text(json.dumps(result, indent=2) + "\n")
    stopped = not result["passed"] and own_stop(name, folder, original.runtime)
    outcome = "ok" if result["passed"] else "original stopped" if stopped else "FAIL"
    print(f"coverage {name}: {outcome}", flush=True)
    if not result["passed"] and not stopped:
        raise RuntimeError(
            f"Reference scenario failed: {name}; see {folder / 'result.json'}"
        )
    shutil.rmtree(folder)
    return stopped


class Left(TypedDict):
    """What a run did not measure."""

    # Why each scenario that failed did.
    failed: dict[str, str]
    # How many games of a scenario wrote no counters.
    silent: dict[str, int]
    # The scenarios that end early, where the original stops by its own fault.
    stopped: list[str]


def measure_all(scenarios: list[core.Scenario], original: Original, jobs: int) -> Left:
    """Measure every scenario; one failure ends no other."""
    left = Left(failed={}, silent={}, stopped=[])
    out = original.out

    def one(scenario: core.Scenario) -> None:
        name = scenario["name"]
        try:
            stopped = measure(scenario, original)
            # A process of its own: reading the counters is Python work.
            silent = reader.submit(
                collect, out / "profiles" / name, out / "traces" / f"{name}.json"
            ).result()
        except (OSError, RuntimeError, ValueError) as error:
            left["failed"][name] = f"{type(error).__name__}: {error}"
            print(f"coverage {name}: left out, {left['failed'][name]}", flush=True)
            return
        if stopped:
            left["stopped"].append(name)
        if silent:
            left["silent"][name] = silent

    with (
        concurrent.futures.ProcessPoolExecutor(
            jobs, mp_context=multiprocessing.get_context("spawn")
        ) as reader,
        concurrent.futures.ThreadPoolExecutor(jobs) as pool,
    ):
        list(pool.map(one, scenarios))
    return Left(
        failed=dict(sorted(left["failed"].items())),
        silent=dict(sorted(left["silent"].items())),
        stopped=sorted(left["stopped"]),
    )


def read_traces(folder: Path) -> Iterator[tuple[str, Trace]]:
    """Each scenario's trace in turn, dropped once it is read: they take gigabytes."""
    for path in sorted(folder.glob("*.json")):
        yield path.stem, json.loads(path.read_text())
        path.unlink()


def write_hits(hits: Hits, folder: Path) -> None:
    """A file for each source, so that `show` reads only those it is asked for."""
    for file, lines in hits.items():
        path = folder / f"{file}.json"
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(json.dumps(lines))


def show(run: Path, places: list[str]) -> list[str]:
    """Each executable line of `FILE:LINE` or `FILE:FIRST-LAST`, with the scenarios that reach it."""
    wanted: dict[str, set[int]] = {}
    for place in places:
        file, _, numbers = place.removeprefix("src/").rpartition(":")
        first, _, last = numbers.partition("-")
        wanted.setdefault(file, set()).update(range(int(first), int(last or first) + 1))
    text = []
    for file, numbers in sorted(wanted.items()):
        if not (index := run / "hits" / f"{file}.json").is_file():
            raise SystemExit(f"{file} is no measured source of the original")
        lines: dict[str, dict[str, int]] = json.loads(index.read_text())
        source = (migration.REFERENCE / "src" / file).read_text().splitlines()
        for number in sorted(numbers & {int(line) for line in lines}):
            found = lines[str(number)]
            most = sorted(found, key=lambda name: (-found[name], name))
            text += [
                f"{file}:{number}: {source[number - 1].strip()}",
                f"    {len(found)} scenarios"
                + "".join(f", {name} {found[name]}" for name in most),
            ]
    return text + left_out(run)


def left_out(run: Path) -> list[str]:
    """What the run did not measure, which `show` must not pass off as not reached."""
    report = json.loads((run / "report.json").read_text())
    return [
        f"{limit}: {', '.join(names)}"
        for limit, names in (
            ("Failed and not counted", report["failed"]),
            ("Counted up to the original's own stop", report["stopped"]),
            ("Counted without the games that wrote no counters", report["silent"]),
        )
        if names
    ]


def newest_run() -> Path:
    reports = sorted((migration.LOCAL / "coverage").glob("*/report.json"))
    if not reports:
        raise SystemExit(
            "No finished run: start one with `python3 tools/migration.py coverage`."
        )
    return reports[-1].parent


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--build", type=Path)
    parser.add_argument("--jobs", type=int, default=1)
    parser.add_argument("--timeout", type=int, default=1800)
    parser.add_argument("--show", nargs="+", metavar="FILE:LINES")
    args = parser.parse_args()
    if args.show:
        run = newest_run()
        print(f"{run.name}:", *show(run, args.show), sep="\n")
        return 0
    if args.build is None:
        parser.error("--build is required to measure")
    stamp = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%S.%fZ")
    out = migration.LOCAL / "coverage" / stamp
    (out / "traces").mkdir(parents=True)
    env = migration.environment()
    runtime = out / "reference-runtime"
    with migration.candidate_lock(args.build, shared=True):
        migration.ensure_reference()
        binary = core.copy_runtime(args.build, args.build / "openttd", runtime)
        for module in core.adapter_modules():
            kind = module.__name__.rsplit(".", 1)[1]
            module.adapter(args.build, runtime / kind, env)
        scenarios = core.scenario_list(False)
        for module in core.scenario_modules():
            if hasattr(module, "AI_FOLDER"):
                frozen = out / "scenario-ai" / module.AI_FOLDER
                shutil.copytree(core.ROOT / "tools" / module.AI_FOLDER, frozen)
                for scenario in scenarios:
                    if module.uses_ai(scenario):
                        scenario["scenario_ai"] = str(frozen)
        left = measure_all(
            scenarios, Original(binary, runtime, out, args.timeout), args.jobs
        )
        names = [path.stem for path in (out / "traces").glob("*.json")]
        hits: Hits = {}
        merged = merge(indexed(read_traces(out / "traces"), hits))
        report = summarize(merged, hits, sorted(names))
        report.update(baseline=migration.BASELINE, **left)
        write_hits(hits, out / "hits")
        (out / "report.json").write_text(json.dumps(report, indent=2) + "\n")
        (out / "summary.md").write_text(markdown(report))
        migration.ensure_reference()
        # The adapters are games of half a gigabyte each.
        shutil.rmtree(runtime)
        for name in ("profiles", "scenario-ai", "traces"):
            shutil.rmtree(out / name, ignore_errors=True)
    print(f"Coverage report: {out / 'summary.md'}", flush=True)
    return int(bool(left["failed"]))


if __name__ == "__main__":
    raise SystemExit(main())
