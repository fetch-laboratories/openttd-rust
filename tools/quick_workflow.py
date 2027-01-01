"""Commands read from Quick's workflow, so local tools run Quick's pinned versions.

This module imports no other tool module, so preflight, git_hooks and
migration can all use it without an import cycle.
"""

from pathlib import Path
from typing import Any, NotRequired, TypedDict

import yaml

WORKFLOW = Path(__file__).resolve().parents[1] / ".github/workflows/ci-quick.yml"


# A step's fields the tools read; `if` and `with` are keywords, hence this form.
Step = TypedDict(
    "Step",
    {
        "name": str,
        "run": str,
        "uses": str,
        "env": dict[str, str],
        "with": dict[str, Any],
        "if": str,
    },
    total=False,
)


class Job(TypedDict):
    """A job as the tools read it: its steps, and the jobs it needs."""

    steps: list[Step]
    needs: NotRequired[list[str]]


class Workflow(TypedDict):
    """A workflow file as the tools read it: its jobs, in file order."""

    jobs: dict[str, Job]


def steps(workflow: Workflow) -> list[Step]:
    """Quick's steps across its jobs, in file order (#1063)."""
    return [step for job in workflow["jobs"].values() for step in job["steps"]]


def run_lines(prefix: str, workflow: Path = WORKFLOW) -> list[str]:
    """Each line of a Quick `run:` step that starts with prefix, in order."""
    quick = yaml.safe_load(workflow.read_text())
    lines = [
        line.strip()
        for step in steps(quick)
        for line in step.get("run", "").splitlines()
        if line.strip().startswith(prefix)
    ]
    if not lines:
        raise ValueError(f"Quick runs no {prefix!r} command; read {workflow}")
    return lines


def ruff_lines(workflow: Path = WORKFLOW) -> list[str]:
    """Quick's own Ruff commands, so local checks cannot drift from it."""
    return run_lines("uvx --from ruff", workflow)


def ty_line(workflow: Path = WORKFLOW) -> str:
    """Quick's own pinned ty command."""
    return run_lines("uvx ty@", workflow)[0]


# Quick's step that runs every tools/test-*.py in parallel (largest files first)
# and exits non-zero if any fails. It stays inline: a requested run takes the
# workflow from the merge and the tools from the PR head (#863). Preflight runs
# each file of the step whose run is exactly this as a step of its own (#1170).
TOOL_TESTS = """python3 - <<'PY'
from concurrent.futures import ThreadPoolExecutor, as_completed
import os
from pathlib import Path
import re
import subprocess
import sys
import time

tests = sorted(
    Path('tools').glob('test-*.py'),
    key=lambda p: (-p.stat().st_size, p.name),
)
workers = max(1, os.cpu_count() or 4)
print(f'Running {len(tests)} test scripts with {workers} workers', flush=True)

def run_test(test: Path) -> tuple[Path, int, float, str, str]:
    start = time.monotonic()
    result = subprocess.run(
        ['python3', str(test)], capture_output=True, text=True
    )
    return (
        test,
        result.returncode,
        time.monotonic() - start,
        result.stdout,
        result.stderr,
    )

failed: list[tuple[Path, int, float, str, str]] = []
with ThreadPoolExecutor(max_workers=workers) as pool:
    futures = [pool.submit(run_test, test) for test in tests]
    for future in as_completed(futures):
        test, code, elapsed, stdout, stderr = future.result()
        status = 'PASS' if code == 0 else f'FAIL (exit {code})'
        # unittest's last line, which a passing file's log would otherwise hide.
        skips = re.findall(r'^OK \\(.*\\bskipped=(\\d+)', stderr, re.MULTILINE)
        skipped = f' ({skips[-1]} skipped)' if skips else ''
        print(f'{status} {elapsed:5.1f}s {test}{skipped}', flush=True)
        if code != 0:
            failed.append((test, code, elapsed, stdout, stderr))

if failed:
    for test, code, _elapsed, stdout, stderr in sorted(failed):
        print(f'\\n=== {test} (exit {code}) ===', flush=True)
        if stdout:
            print(stdout, end='', flush=True)
        if stderr:
            print(stderr, end='', file=sys.stderr, flush=True)
    raise SystemExit(1)
PY
"""


def tool_tests() -> list[Path]:
    """The maintenance regression tests Quick runs: tools/test-*.py by name."""
    return sorted(WORKFLOW.parents[2].joinpath("tools").glob("test-*.py"))
