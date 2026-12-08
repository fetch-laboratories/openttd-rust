#!/usr/bin/env python3
"""Fail when a job of this workflow run left an annotation.

Replaces `OpenTTD/actions/annotation-check@v6` in `ci-build.yml` (#1100). It keeps
that action's rule: every annotation in the run's check suite counts, except a
`warning` or `notice` at path `.github` (runner image notices). It differs in three
ways:

- A read that GitHub answers with HTTP 500, 502, 503 or 504, or that loses its
  connection, is tried again; after the last attempt the check fails, since a
  check that cannot read must not pass.
- Check runs of the annotation checks are skipped. They read the same suite, so
  one check's failure annotation (an API error included) tells the next nothing,
  and `complete` already requires each of them.
- Every page is read; the action read only the first 30 check runs and 30
  annotations of each.

Standard library only, reading through `gh api`: the job checks out this file
alone, at the workflow's own commit.
"""

import argparse
import json
import os
import re
import subprocess
import sys
import time
from collections.abc import Callable
from typing import Any, TypedDict, cast

ATTEMPTS = 4
PAUSE = 5  # seconds; the pause before attempt n is PAUSE * (n - 1)
PAGE = 100
# gh reports a server error as `Server Error (HTTP 500)` or `HTTP 502: Bad Gateway`;
# a lost connection carries no HTTP status.
SERVER_ERROR = re.compile(r"\bHTTP 50[0234]\b")
STATUS = re.compile(r"\bHTTP \d{3}\b")
# The annotation checks' own names, with or without a caller's `platform / ` prefix.
ANNOTATION_CHECK = re.compile(r"(?:^|/ )Check (?:Annotations|[a-z]+ annotations)$")


class ReadError(RuntimeError):
    pass


class WorkflowRun(TypedDict):
    """A workflow run as the runs API gives it, with the field read here."""

    check_suite_id: int


class CheckOutput(TypedDict):
    annotations_count: int


class CheckRun(TypedDict):
    """A check run as the check-suite listing gives it, with the fields read here."""

    id: int
    name: str
    output: CheckOutput


class Annotation(TypedDict):
    """A check run annotation as the annotations listing gives it."""

    path: str
    start_line: int
    annotation_level: str
    message: str


def retried(error: subprocess.CalledProcessError) -> bool:
    """A server error, or a failure with no HTTP status: a lost connection."""
    text = f"{error.stderr or ''} {error.output or ''}"
    return bool(SERVER_ERROR.search(text)) or not STATUS.search(text)


def gh_api(path: str) -> str:
    """One GET through `gh api`, its JSON text; tried again on a server or
    connection error."""
    for attempt in range(1, ATTEMPTS + 1):
        try:
            done = subprocess.run(
                ["gh", "api", path], capture_output=True, text=True, check=True
            )
            return done.stdout
        except subprocess.CalledProcessError as error:
            reason = (
                error.stderr or error.stdout or ""
            ).strip() or f"exit {error.returncode}"
            if attempt == ATTEMPTS or not retried(error):
                raise ReadError(f"could not read {path}: {reason}") from error
            print(
                f"{path}: {reason}; attempt {attempt} of {ATTEMPTS}, trying again",
                file=sys.stderr,
                flush=True,
            )
            time.sleep(PAUSE * attempt)
    raise AssertionError("unreachable")


def pages(read: Callable[[str], str], path: str, key: str | None) -> list[Any]:
    """Every item of a listing: `key` names the list in an object response."""
    items: list[Any] = []
    page = 1
    while True:
        body = json.loads(read(f"{path}?per_page={PAGE}&page={page}"))
        found = body[key] if key else body
        items += found
        if len(found) < PAGE:
            return items
        page += 1


def ignored(annotation: Annotation) -> bool:
    return annotation["path"] == ".github" and annotation["annotation_level"] in (
        "warning",
        "notice",
    )


def count(read: Callable[[str], str], repo: str, run: str) -> int:
    """The counted annotations of the run's other jobs, printed as the action did."""
    workflow_run = cast(
        WorkflowRun, json.loads(read(f"repos/{repo}/actions/runs/{run}"))
    )
    suite = workflow_run["check_suite_id"]
    runs = cast(
        list[CheckRun],
        pages(read, f"repos/{repo}/check-suites/{suite}/check-runs", "check_runs"),
    )
    print("Overview of jobs:")
    found = 0
    for check in runs:
        if ANNOTATION_CHECK.search(check["name"]):
            print(f"{check['name']}: skipped, an annotation check")
            continue
        if check["output"]["annotations_count"] == 0:
            continue
        print(f"::group::{check['name']}")
        annotations = cast(
            list[Annotation],
            pages(read, f"repos/{repo}/check-runs/{check['id']}/annotations", None),
        )
        for annotation in annotations:
            message = (
                f"{annotation['path']}:{annotation['start_line']}"
                f" - {annotation['message']}"
            )
            if ignored(annotation):
                message += " (ignored)"
            else:
                found += 1
            print(message)
        print("::endgroup::")
    return found


def main(argv: list[str] | None = None, read: Callable[[str], str] = gh_api) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument(
        "--run", default=os.environ.get("GITHUB_RUN_ID"), help="default: this run"
    )
    parser.add_argument(
        "--repo",
        default=os.environ.get("GITHUB_REPOSITORY", "fetch-laboratories/openttd-rust"),
    )
    args = parser.parse_args(argv)
    if not args.run:
        parser.error("name the run with --run outside GitHub Actions")
    try:
        found = count(read, args.repo, args.run)
    except ReadError as error:
        print(f"::error::{error}")
        return 1
    if found:
        print(f"::error::{found} annotation(s) found")
        return 1
    print("No annotations found")
    return 0


if __name__ == "__main__":
    sys.exit(main())
