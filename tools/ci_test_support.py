"""Shared workflow, Node.js, and GitHub test harnesses for tools/test-ci-*.py."""

import argparse
import contextlib
import itertools
import json
import re
import subprocess
import tempfile
from collections.abc import Callable, Iterable, Iterator, Mapping
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, TypedDict, cast
from unittest import mock
from unittest.mock import patch

import ci
import ci_log
import review_report
import status_comment
import yaml

ROOT = Path(__file__).resolve().parents[1]


WORKFLOWS = ROOT / ".github/workflows"


HEAD = "a" * 40


BASE = "b" * 40


MERGE = "d" * 40


TREE = "f" * 40


PREVIOUS = "9" * 40


PARENT = "8" * 40  # The captured merge's first parent, deliberately not PULL's base.


RUN = "https://github.com/example/fork/actions/runs/123"


ACTIONS = {"login": "github-actions[bot]", "type": "Bot"}


PULL = {
    "state": "open",
    "head": {"sha": HEAD, "ref": "t3/branch"},
    "base": {"sha": BASE, "ref": "rust-migration"},
    "labels": [],
    "mergeable": True,
    "merge_commit_sha": MERGE,
    "body": "Agent: /implementation | Model: m | Reasoning effort: high",
    "created_at": "2026-11-11T00:00:00Z",
}


# The Full validation status ci-invalidate.yml gives a head in merge-queue mode.
GATE_STATUS: ci.CommitStatus = {
    "context": "Full validation",
    "state": "success",
    "description": "Full runs in the merge queue",
    "target_url": "https://github.com/example/fork/actions/runs/30",
    "creator": {"login": "github-actions[bot]", "type": "Bot"},
}


# Its placeholder on a head that needs a Full of its own, or whose lookup failed.
PLACEHOLDER_STATUS: ci.CommitStatus = {
    **GATE_STATUS,
    "state": "pending",
    "description": ci.PLACEHOLDER,
    "target_url": None,
}


class Variable(TypedDict):
    """A repository variable as gh variable list --json name,value gives it."""

    name: str
    value: str


def statuses_answer(*args: str) -> str | None:
    """gh's answer to a read of a head's statuses: the gate's own; None for
    any other call."""
    return json.dumps([[GATE_STATUS]]) if "/statuses" in args[-1] else None


# Paths the docs-only rule must judge so, beside every tracked path near them.
DOCS_ONLY_CASES = {
    "AGENTS.md": True,
    "docs/roadmap.md": True,
    "docs/skills/x/SKILL.md": True,
    "docs/skills/x/agents/openai.yaml": True,
    "docs/elrail.svg": True,
    "docs/landscape.html": True,
    "docs/x/data.json": True,
    "docs/fonts.md.txt": True,
    ".github/PULL_REQUEST_TEMPLATE.md": True,
    ".github/ISSUE_TEMPLATE/bug.yaml": True,
    ".codex/config.toml": True,
    "docs/fonts.md": False,
    "docs/obg_format.txt": False,
    "docs/openttd.6": False,
    "docs/skills/steer/issues.py": False,
    "docs/skills/x/run.sh": False,
    "docs.md": False,
    "docsx/a.md": False,
    "README.md": False,
    "tools/ci.py": False,
    "migration/baseline.json": False,
    ".github/workflows/ci-quick.yml": False,
    ".github/dependabot.yml": False,
    ".github/PULL_REQUEST_TEMPLATE.md.py": False,
    ".codexx/config.toml": False,
    "docs/elrail_tile.png": False,
    "docs/x/caf\u00e9.yaml": True,
}


def near_docs_only_paths() -> set[str]:
    """Tracked root-level files and every tracked file under the docs-only trees."""
    tracked = subprocess.check_output(["git", "ls-files", "-z"], cwd=ROOT, text=True)
    return {
        path
        for path in tracked.split("\0")
        if path
        and ("/" not in path or path.startswith(("docs/", ".github/", ".codex/")))
    }


def starts_workflow(patterns: list[str], path: str) -> bool:
    """GitHub's `paths` filter for one path: the last pattern that matches decides."""
    started = False
    for pattern in patterns:
        glob = "".join(
            ".*" if part == "**" else "[^/]*" if part == "*" else re.escape(part)
            for part in re.split(r"(\*\*|\*)", pattern.removeprefix("!"))
        )
        if re.fullmatch(glob, path):
            started = not pattern.startswith("!")
    return started


def workflow(filename: str) -> dict[str, Any]:
    return yaml.safe_load((WORKFLOWS / filename).read_text())


def job(filename: str, name: str) -> dict[str, Any]:
    return workflow(filename)["jobs"][name]


def script_for(filename: str, name: str) -> str:
    (step,) = [s for s in job(filename, name)["steps"] if "script" in s.get("with", {})]
    return step["with"]["script"]


def node(harness: str) -> object:
    return json.loads(subprocess.check_output(["node", "-e", harness], text=True))


def javascript(expression: str | bool) -> str:
    """Translate one GitHub expression; hyphenated properties become subscripts.

    A property of a missing value is missing, as in GitHub, and interpolates as ''.
    """
    if isinstance(expression, bool):
        return json.dumps(expression)
    expression = expression.strip().removeprefix("${{").removesuffix("}}")
    expression = expression.replace("fromJSON(", "JSON.parse(")
    parts = re.split(r"('[^']*')", expression)
    parts[::2] = [
        re.sub(r"\.([\w-]+)", lambda match: f"?.[{json.dumps(match[1])}]", part)
        for part in parts[::2]
    ]
    return "".join(parts)


def evaluate(
    expression: str | bool,
    *,
    cancelled: bool = False,
    interpolate: bool = False,
    **contexts: dict[str, Any],
) -> object:
    """Evaluate an `if:` expression, or interpolate `${{ }}` into a string."""
    if interpolate:
        parts = re.split(r"\$\{\{(.*?)\}\}", cast(str, expression))
        parts[::2] = map(json.dumps, parts[::2])
        parts[1::2] = [f"String(({javascript(part)}) ?? '')" for part in parts[1::2]]
        expression = " + ".join(parts)
    else:
        expression = javascript(expression)
    declarations = "".join(
        f"const {key} = {json.dumps(value)};\n" for key, value in contexts.items()
    )
    results = [
        dependency.get("result", "success")
        for dependency in contexts.get("needs", {}).values()
    ]
    succeeded = not cancelled and all(result == "success" for result in results)
    failed = "failure" in results
    return node(
        f"const cancelled = () => {json.dumps(cancelled)}, always = () => true;\n"
        "const format = (text, ...args) => text.replace(/\\{(\\d+)\\}/g, (_, i) => String(args[i]));\n"
        f"const success = () => {json.dumps(succeeded)}, failure = () => {json.dumps(failed)};\n"
        + declarations
        + f"console.log(JSON.stringify({expression}));"
    )


def good_needs() -> dict[str, dict[str, Any]]:
    needs: dict[str, dict[str, Any]] = {
        name: {"result": "success", "outputs": {}}
        for name in ("plan", "quick", "native", "platform")
    }
    needs["plan"]["outputs"] = {
        "head": HEAD,
        "base": BASE,
        "merge": MERGE,
        "pr": "170",
        "tree": TREE,
    }
    for name in ("native", "platform"):
        needs[name]["outputs"]["validated"] = "true"
    return needs


WORLD = {
    "event_name",
    "latest",
    "commits",
    "runs",
    "progress",
    "statuses",
    "files",
    "tick",
    "rejected",
}


def split_world(options: Mapping[str, Any]) -> dict[str, Any]:
    """Pass `options` to execute_script, moving its WORLD keys into `world`."""
    rest = {key: value for key, value in options.items() if key not in WORLD}
    world = {key: value for key, value in options.items() if key in WORLD}
    return {**rest, "world": {**rest.get("world", {}), **world}}


SCRIPT_OPTIONS = {
    "env",
    "event",
    "payload",
    "previous",
    "trees",
    "compare",
    "world",
}


def execute_script(
    filename: str,
    name: str,
    pull: object,
    **options: object,
) -> dict[str, Any]:
    """Run a status writer; `previous` holds the statuses of the PREVIOUS head.

    `world` holds the rest of GitHub's answers, each optional (see WORLD):
    `event_name`; `latest`, the combined Full validation status of other refs;
    `commits`, getCommit by ref; `runs`, the workflow run listing; `progress`,
    the successive getWorkflowRun answers by run ID; `statuses`, the listed
    statuses of other refs; `files`, the PR file list (None fails the lookup);
    `tick`, the milliseconds each Date.now() call advances the clock; and
    `rejected`, the indices of the createCommitStatus calls that fail.
    """
    if unknown := set(options) - SCRIPT_OPTIONS:
        raise TypeError(f"Unknown execute_script options: {sorted(unknown)}")
    env = cast(Mapping[str, str] | None, options.get("env"))
    event = options.get("event")
    payload = cast(Mapping[str, object] | None, options.get("payload"))
    previous = cast(Iterable[object], options.get("previous", ()))
    trees = options.get("trees")
    compare = cast(str | None, options.get("compare"))
    world = dict(cast(Mapping[str, Any] | None, options.get("world")) or {})
    if unknown := set(world) - WORLD:
        raise TypeError(f"Unknown world keys: {sorted(unknown)}")
    event_name = world.get("event_name", "workflow_dispatch")
    latest, commits = world.get("latest"), world.get("commits")
    runs = world.get("runs", "async () => ({data: {workflow_runs: []}})")
    progress, statuses = world.get("progress"), world.get("statuses")
    files, tick = world.get("files"), world.get("tick", 0)
    rejected = world.get("rejected", [])
    script = script_for(filename, name)
    payload = {"pull_request": event, **(payload or {})}
    compare = compare or "async () => ({data: {behind_by: 0}})"
    listed = {PREVIOUS: list(previous)}
    listed |= {ref: list(rows) for ref, rows in (statuses or {}).items()}
    tested = {"parents": [{"sha": PARENT}], "commit": {"tree": {"sha": TREE}}}
    return cast(
        dict[str, Any],
        node(f"""
const statuses = [], failures = [], outputs = {{}}, delays = [], cancels = [], calls = [], trees = {json.dumps(trees or {})};
const commits = {json.dumps(commits or {})}, progress = {json.dumps(progress or {})};
let now = 0, writes = 0;
Date.now = () => (now += {tick});
const setTimeout = (resolve, delay) => {{ delays.push(delay); resolve(); }};
const context = {{repo: {{owner: 'example', repo: 'fork'}}, actor: 'root', eventName: {json.dumps(event_name)},
  serverUrl: 'https://github.com', runId: 123, payload: {json.dumps(payload)}}};
const core = {{setFailed: value => failures.push(value), setOutput: (k,v) => outputs[k] = v,
  info: () => {{}}, notice: () => {{}}}};
const github = {{paginate: async (method, args) => {{
  if (method === github.rest.pulls.listFiles) {{
    const files = {json.dumps(files)};
    if (files === null) throw new Error('Not Found');
    return files;
  }}
  const listed = {json.dumps(listed)};
  if (!(args.ref in listed)) throw new Error('Unexpected status ref');
  return listed[args.ref];
}}, rest: {{pulls: {{get: async args => (calls.push(['pull', args.pull_number]), {{data: {json.dumps(pull)}}}),
  listFiles: () => {{}}}},
  git: {{getTree: async args => ({{data: {{sha: args.tree_sha, ...trees[args.tree_sha]}}}})}},
  actions: {{listWorkflowRuns: async args => (calls.push(['runs', args]), ({runs})(args)), cancelWorkflowRun: async args => cancels.push(args.run_id),
    getWorkflowRun: async args => ({{data: progress[args.run_id].shift()}})}},
  repos: {{
  getCommit: async args => ({{data: commits[args.ref] ?? {json.dumps(tested)}}}),
  getCollaboratorPermissionLevel: async () => ({{data: {{permission: 'write'}}}}),
  getCombinedStatusForRef: async args => ({{data: {{statuses: args.ref === {json.dumps(PREVIOUS)} ?
    {json.dumps(list(previous))}.map(({{creator, ...status}}) => status) : {json.dumps([latest] if latest else [])}}}}}),
  compareCommitsWithBasehead: {compare},
  listCommitStatusesForRef: () => {{}},
  createCommitStatus: async value => {{
    if ({json.dumps(rejected)}.includes(writes++)) throw new Error('Service Unavailable');
    statuses.push(value);
  }}
}}}}}};
Object.assign(process.env, {json.dumps(env or {})});
(async () => {{{script}}})().then(() => console.log(JSON.stringify({{statuses, failures, outputs, delays, cancels, calls}})))
  .catch(error => console.log(JSON.stringify({{error: error.message, statuses, delays, calls}})));
"""),
    )


def execute_publisher(
    needs: object,
    pull: object,
    superseded: bool = False,
    queue: bool = False,
    latest: object = True,
) -> dict[str, Any]:
    """Publish with `latest` the newest Full validation status on the target:
    by default the plan's pending status, or a newer request's if superseded."""
    if latest is True:
        latest = pending(RUN.replace("123", "999") if superseded else RUN)
    target = MERGE if queue else HEAD
    return execute_script(
        "ci-request.yml",
        "publish",
        pull,
        env={"RESULTS": json.dumps(needs)},
        **split_world(
            {
                "statuses": {target: [latest] if latest else []},
                **(QUEUE if queue else {}),
            }
        ),
    )


def pending(url: str = RUN, creator: object = ACTIONS) -> dict[str, object]:
    """A Full validation status a request's plan wrote."""
    return {"context": ci.CONTEXT, "target_url": url, "creator": creator}


class PullNumber(TypedDict):
    number: int


class QuickPush(TypedDict):
    """The fields of a workflow_run payload the invalidator reads."""

    event: str
    head_sha: str
    pull_requests: list[PullNumber]


class DispatchInputs(TypedDict):
    pr: str


class TriggerPayload(TypedDict, total=False):
    """The payload of the event: a Quick run's, or a dispatch's inputs."""

    workflow_run: QuickPush
    inputs: DispatchInputs


class Trigger(TypedDict):
    """An event that starts the invalidator: GitHub's event name and its payload."""

    event_name: str
    payload: TriggerPayload


def quick_push(
    pr: int | None = 170, head_sha: str = HEAD, event: str = "pull_request"
) -> Trigger:
    """The workflow_run event of a Quick run for a PR push: `pr` None lists no PR."""
    pulls = [] if pr is None else [PullNumber(number=pr)]
    run = QuickPush(event=event, head_sha=head_sha, pull_requests=pulls)
    payload = TriggerPayload(workflow_run=run)
    return Trigger(event_name="workflow_run", payload=payload)


def dispatched(pr: str = "170") -> Trigger:
    """A workflow_dispatch of the invalidator for PR `pr`."""
    inputs = DispatchInputs(pr=pr)
    payload = TriggerPayload(inputs=inputs)
    return Trigger(event_name="workflow_dispatch", payload=payload)


TRIGGERS = {"workflow_run": quick_push(), "workflow_dispatch": dispatched()}


def quick_runs(*heads: tuple[int, str]) -> str:
    """A Quick run listing of (run ID, head SHA) pairs, for the `runs` world key."""
    listed = [{"id": run, "head_sha": sha} for run, sha in heads]
    return f"async () => ({{data: {{workflow_runs: {json.dumps(listed)}}}}})"


EARLIER_HEAD = quick_runs((41, PREVIOUS), (42, HEAD))


def execute_invalidator(
    pull: Mapping[str, Any],
    latest: object = None,
    *,
    trigger: Trigger | None = None,
    env: Mapping[str, str] | None = None,
    **carry: object,
) -> list[dict[str, Any]]:
    """Run the invalidator on `trigger` (by default PR 170's Quick run at HEAD).

    The step's own PR binding is evaluated against the event, so a broken
    expression fails here rather than only in GitHub. The PR the script reads
    and its Quick run listing are checked against the event and `pull`.
    """
    trigger = trigger or quick_push()
    event = trigger["payload"]
    (step,) = job("ci-invalidate.yml", "invalidate")["steps"]
    number = cast(
        str,
        evaluate(
            step["env"]["PR"],
            interpolate=True,
            inputs=dict(event.get("inputs", {})),
            github={"event_name": trigger["event_name"], "event": dict(event)},
        ),
    )
    result = execute_script(
        "ci-invalidate.yml",
        "invalidate",
        pull,
        env={**(env or {}), "PR": number},
        **split_world({"latest": latest, **trigger, **carry}),
    )
    # The PR the fixture's event names, apart from the binding under test.
    if "inputs" in event:
        named = event["inputs"]["pr"]
    else:
        pulls = event["workflow_run"]["pull_requests"]
        named = str(pulls[0]["number"]) if pulls else ""
    calls = result["calls"]
    read = [value for kind, value in calls if kind == "pull"]
    if read != ([int(named)] if re.fullmatch(r"[1-9][0-9]*", named) else []):
        raise AssertionError(f"PR {named} read as {read}")
    listing = {
        "owner": "example",
        "repo": "fork",
        "workflow_id": "ci-quick.yml",
        "event": "pull_request",
        "branch": pull["head"]["ref"],
        "per_page": 100,
    }
    for kind, value in calls:
        if kind == "runs" and value != listing:
            raise AssertionError(f"Quick runs listed with {value}")
    return result["statuses"]


QUEUE_REF = f"refs/heads/gh-readonly-queue/rust-migration/pr-170-{BASE}"


# A merge group for PR 170: its commit MERGE merges HEAD into PARENT, the base
# with any PRs queued ahead.
QUEUE: dict[str, Any] = {
    "event_name": "merge_group",
    "payload": {
        "merge_group": {
            "head_sha": MERGE,
            "head_ref": QUEUE_REF,
            "base_sha": BASE,
            "base_ref": "refs/heads/rust-migration",
        }
    },
}


GROUP = {"parents": [{"sha": PARENT}, {"sha": HEAD}], "commit": {"tree": {"sha": TREE}}}


PUSHED = "head"  # The commit a protected push moved the base to.


ON_DEMAND = {"CI_ON_DEMAND": "true"}


QUEUE_MODE = {**ON_DEMAND, "CI_MERGE_QUEUE": "true"}


POLICY_OPTIONS = {
    "event",
    "variables",
    "files",
    "trees",
    "pulls",
    "statuses",
    "compare",
    "jobs",
}


def run_policy(**options: object) -> dict[str, Any]:
    """Run the actual policy script; `trees` maps the base and pushed tree SHAs.

    `variables` are the repository variables; `statuses` maps HEAD, the merged
    PR's head, and PUSHED, the pushed commit, to their statuses; `jobs` are the
    jobs of the run those statuses name (None fails their lookup).
    """
    if unknown := set(options) - POLICY_OPTIONS:
        raise TypeError(f"Unknown run_policy options: {sorted(unknown)}")
    event = cast(str, options.get("event", "push"))
    variables = cast(Mapping[str, str], options.get("variables", ON_DEMAND))
    files = options.get("files", ())
    trees = options.get("trees")
    pulls = cast(Iterable[object], options.get("pulls", ()))
    statuses = cast(Mapping[str, Iterable[object]] | None, options.get("statuses"))
    compare = cast(str | None, options.get("compare"))
    listed = {HEAD: [], PUSHED: []}
    listed |= {ref: list(rows) for ref, rows in (statuses or {}).items()}
    jobs = options.get("jobs", ())
    script = script_for("ci-policy.yml", "policy")
    compare = compare or f"async () => ({{data: {{files: {json.dumps(files)}}}}})"
    return cast(
        dict[str, Any],
        node(f"""
Object.assign(process.env, {{CI_ON_DEMAND: '', CI_MERGE_QUEUE: '', CI_QUEUE_SAVES_CACHES: ''}}, {json.dumps(dict(variables))});
const outputs = {{}}, delays = [], trees = {json.dumps(trees or {})};
let calls = 0;
const setTimeout = (resolve, delay) => {{ delays.push(delay); resolve(); }};
const context = {{eventName: {json.dumps(event)}, repo: {{owner: 'example', repo: 'fork'}},
  serverUrl: 'https://github.com', sha: {json.dumps(PUSHED)},
  payload: {{before: 'base', pull_request: {{base: {{ref: 'rust-migration'}}}}}}}};
const core = {{setOutput: (k, v) => outputs[k] = v, info: () => {{}}, warning: () => {{}}}};
const listed = {json.dumps(listed)};
const jobs = {json.dumps(jobs)};
const github = {{paginate: async (method, args) => {{
  if (method === github.rest.actions.listJobsForWorkflowRun) {{
    if (jobs === null || args.run_id !== {RUN.rsplit("/", 1)[1]}) throw new Error('Not Found');
    return jobs;
  }}
  return method === github.rest.repos.listPullRequestsAssociatedWithCommit ? {json.dumps(list(pulls))} : listed[args.ref];
}},
  rest: {{
  actions: {{listJobsForWorkflowRun: () => {{}}}},
  git: {{getTree: async args => ({{data: {{sha: args.tree_sha, ...trees[args.tree_sha]}}}})}},
  repos: {{
    getCommit: async args => ({{data: {{commit: {{tree: {{sha: args.ref === 'base' ? '{BASE}' : '{TREE}'}}}}}}}}),
    listPullRequestsAssociatedWithCommit: () => {{}}, listCommitStatusesForRef: () => {{}},
    getCombinedStatusForRef: async args => ({{data: {{statuses: listed[args.ref].map(({{creator, ...status}}) => status)}}}}),
    compareCommitsWithBasehead: {compare}
  }}
}}}};
(async () => {{{script}}})().then(() => console.log(JSON.stringify({{outputs, calls, delays}})))
  .catch(error => console.log(JSON.stringify({{outputs, calls, delays, error: error.message}})));
"""),
    )


def entry(
    path: str, sha: str = HEAD, mode: str = "100644", kind: str = "blob"
) -> dict[str, str]:
    return {"path": path, "type": kind, "mode": mode, "sha": sha}


def tree(*entries: dict[str, str], **fields: object) -> dict[str, object]:
    return {"truncated": False, "tree": list(entries), **fields}


def validation(
    full: str = "success",
    marker: str = "success",
    run: str | None = RUN,
    marker_run: str | None = RUN,
    tree: str = TREE,
) -> list[dict[str, object]]:
    """Full validation status and its Validated tree marker on a merged head."""
    return [
        {
            "context": "Full validation",
            "state": full,
            "target_url": run,
            "creator": ACTIONS,
        },
        {
            "context": "Validated tree",
            "state": marker,
            "target_url": marker_run,
            "description": tree,
            "creator": ACTIONS,
        },
    ]


CODE, DOC = entry("src/game.cpp"), entry("docs/a.md", BASE)


INVENTORY = tree(CODE, DOC)


def inventory_cases() -> list[tuple[dict[str, object], str]]:
    """Trees compared with INVENTORY; "false" means the same non-Markdown inventory."""
    moved_doc = entry("docs/new.md", MERGE)
    return [
        (tree(moved_doc, CODE), "false"),
        (tree(CODE), "false"),
        (tree(dict(CODE, sha=MERGE)), "true"),
        (tree(dict(CODE, mode="100755")), "true"),
        (tree(dict(CODE, path="src/other.cpp")), "true"),
        (tree(dict(CODE, type="commit", mode="160000")), "true"),
        (tree(moved_doc), "true"),
        (tree(CODE, truncated=True), "true"),
        ({"tree": [CODE]}, "true"),
        ({"truncated": False}, "true"),
        (tree(), "true"),
        (tree({}), "true"),
        (tree(CODE, dict(DOC, sha="bad")), "true"),
        (tree(CODE, dict(DOC, mode="bad")), "true"),
        (tree(CODE, DOC, DOC), "true"),
        (tree(CODE, dict(DOC, type="commit", mode="160000")), "true"),
        (tree(CODE, dict(DOC, path="../a.md")), "true"),
        # Packaged or root-level Markdown is a build input.
        (tree(CODE, DOC, entry("README.md", MERGE)), "true"),
        (tree(CODE, DOC, entry("docs/fonts.md", MERGE)), "true"),
        (tree(CODE, dict(DOC, path="docs/fonts.md")), "true"),
        (tree(CODE, sha=None), "true"),
    ]


def runs(
    step: dict[str, Any],
    cache_only: bool,
    steps: dict[str, Any],
) -> object:
    """Evaluate a ci-linux or ci-windows step condition on a protected push."""
    return evaluate(
        step.get("if", True),
        inputs={
            "cache-only": cache_only,
            "rust": True,
            "compiler": "gcc",
            "semantic-subset": False,
        },
        github={"event_name": "push", "ref": "refs/heads/rust-migration"},
        steps=steps,
    )


# An unfinished pull_request run of ci-quick.yml at the head: the Quick
# validation check reports the other jobs and appears only when they end (#1063).
QUICK_RUNNING: ci_log.Run = {
    "id": 77,
    "status": "in_progress",
    "conclusion": None,
    "run_started_at": "2026-11-12T01:00:00Z",
    "html_url": "https://github.com/example/fork/actions/runs/77",
}


def pull_and_statuses(
    statuses: object,
) -> Callable[[str, str], object]:
    """Answer `ci.api` with the PR for pull paths and `statuses` for commit paths."""
    return lambda _repository, path: (
        PULL if path.startswith("pulls/") else {"statuses": statuses}
    )


def requested(
    profile: str, request: str, created: str, conclusion: str | None = None
) -> ci_log.Run:
    """A dispatched ci-request.yml run as GitHub lists it, still queued without a
    conclusion; its ID is the hour it was created."""
    return {
        "id": int(created[11:13]),
        "run_attempt": 1,
        "status": "queued" if conclusion is None else "completed",
        "conclusion": conclusion,
        "display_title": f"CI {profile} PR 170 {request}-{HEAD}",
        "event": "workflow_dispatch",
        "head_branch": "rust-migration",
        "created_at": created,
        "html_url": f"https://github.com/example/fork/actions/runs/{created[11:13]}",
    }


def gateway_error(*args: str) -> subprocess.CalledProcessError:
    return subprocess.CalledProcessError(
        1, ["gh", *args], stderr="gh: HTTP 502: Bad Gateway (https://api.github.com/)"
    )


def job_row(job_id: int, name: str, conclusion: str | None) -> ci_log.Job:
    return {
        "id": job_id,
        "run_id": 123,
        "name": name,
        "status": "completed" if conclusion else "in_progress",
        "conclusion": conclusion,
        "html_url": f"https://github.com/example/fork/actions/runs/123/job/{job_id}",
    }


ENQUEUE_QUICK: ci.CheckRun = {
    "status": "completed",
    "conclusion": "success",
    "started_at": "2026-11-12T01:00:00Z",
    "html_url": "https://github.com/example/fork/runs/1",
}
ENQUEUE_REQUESTED: ci_log.Run = {
    "id": 2,
    "display_title": f"CI native PR 170 {'c' * 32}-{HEAD}",
    "head_branch": "rust-migration",
    "status": "completed",
    "conclusion": "success",
    "created_at": "2026-11-12T02:00:00Z",
    "html_url": "https://github.com/example/fork/actions/runs/2",
}
ENQUEUE_EJECTED: dict[str, Any] = {
    "head_branch": f"gh-readonly-queue/rust-migration/pr-170-{BASE}",
    "head_sha": MERGE,
    "created_at": "2026-11-12T03:00:00Z",
    "status": "completed",
    "conclusion": "failure",
    "html_url": "https://github.com/example/fork/actions/runs/3",
}


@dataclass
class EnqueueWorld:
    """Recorded answers for enqueue on PR 170: quick (its Quick check run),
    requested (its one dispatched run) or dispatched (several) or pages (pages of
    them), labeled (label runs), queue (merge-group runs), ejected (the head they
    tested), behind and base_files (the base's lead), commits and total (the
    comparison), files (the PR's), recorded and recorded_jobs (the run a request
    record names), retry, entry and armed (the queue's answer), records and
    comments (cleanup records and the discussion)."""

    quick: ci.CheckRun | None = field(default_factory=lambda: ENQUEUE_QUICK)
    # The head's pull_request runs of ci-quick.yml.
    quick_runs: list[ci_log.Run] = field(default_factory=list)
    requested: ci_log.Run | None = field(default_factory=lambda: ENQUEUE_REQUESTED)
    dispatched: list[ci_log.Run] | None = None
    pages: list[list[ci_log.Run]] | None = None
    labeled: list[ci_log.Run] = field(default_factory=list)
    queue: list[ci.QueueRun] = field(default_factory=list)
    ejected: str = HEAD
    behind: int = 0
    base_files: list[dict[str, str]] = field(default_factory=list)
    commits: list[str] = field(default_factory=lambda: [HEAD])
    total: int | None = None
    files: list[dict[str, str]] = field(
        default_factory=lambda: [{"filename": "tools/ci.py"}]
    )
    recorded: ci_log.Run | None = None
    recorded_jobs: list[dict[str, str]] = field(default_factory=list)
    # The run `request --diagnose 3` names.
    named: ci_log.Run | None = None
    # The jobs of run 8, or the error GitHub answers for them.
    jobs: list[ci_log.Job] | subprocess.CalledProcessError = field(default_factory=list)
    retry: str | None = None
    no_recheck: str | None = None
    override: str | None = None
    starts: list[Mapping[str, Any]] = field(default_factory=list)
    entry: dict[str, object] | None = None
    armed: dict[str, object] | None = None
    records: list[dict[str, Any]] = field(default_factory=list)
    comments: list[dict[str, str]] = field(default_factory=list)
    # The PR's comments and submitted reviews as `enqueue` lists them for
    # review reports, and the comparison's commit rows in place of bare `commits`.
    reports: list[Mapping[str, Any]] = field(
        default_factory=lambda: [
            comment(
                1,
                review(HEAD, "/root/review-170-behaviour", "Disposition: accepted"),
                "2026-11-12T03:00:00Z",
            )
        ]
    )
    reviews: list[Mapping[str, Any]] = field(default_factory=list)
    rows: list[ci.CommitRow] | None = None
    # Successive reads of the head's statuses, the last repeating; the
    # repository's variables; and the error a dispatch of ci-invalidate.yml meets.
    # A read given as an error fails with it.
    statuses: list[list[ci.CommitStatus] | subprocess.CalledProcessError] = field(
        default_factory=lambda: [[GATE_STATUS]]
    )
    variables: list[Variable] | subprocess.CalledProcessError = field(
        default_factory=lambda: [{"name": "CI_ON_DEMAND", "value": "true"}]
    )
    dispatch_error: subprocess.CalledProcessError | None = None
    # Successive heads and mergeabilities the PR reads with, the last repeating;
    # a head given as an error fails that read.
    heads: list[str | subprocess.CalledProcessError] = field(
        default_factory=lambda: [HEAD]
    )
    mergeables: list[bool | None] = field(default_factory=lambda: [True])
    # A push to PREVIOUS lands as the head's Quick check is read.
    push_at_quick: bool = False


class EnqueueHarness:
    """Recorded gh answers for ci.py enqueue's gates (#922)."""

    QUICK: ci.CheckRun = ENQUEUE_QUICK
    REQUESTED: ci_log.Run = ENQUEUE_REQUESTED
    EJECTED: dict[str, Any] = ENQUEUE_EJECTED
    calls: list[tuple[str, ...]]
    status_reads: int
    pushed: bool
    printed: mock.MagicMock
    stamp: mock.MagicMock
    overrides: Path

    def enqueue(self, **options: object) -> tuple[str, list[tuple[str, ...]]]:
        """Run enqueue against an EnqueueWorld of `options`."""
        world = EnqueueWorld(**cast(dict[str, Any], options))
        args = argparse.Namespace(
            repo="example/fork",
            pr=170,
            retry=world.retry,
            no_recheck=world.no_recheck,
            override=world.override,
        )
        return self.within(world, lambda: ci.enqueue(args)), self.calls

    def pull(
        self,
        world: EnqueueWorld,
        heads: Iterator[str | subprocess.CalledProcessError],
        mergeables: Iterator[bool | None],
    ) -> dict[str, Any]:
        """The PR at its next head and mergeability."""
        sha = PREVIOUS if self.pushed else next(heads, world.heads[-1])
        if isinstance(sha, subprocess.CalledProcessError):
            raise sha
        head = {**cast(dict[str, Any], PULL["head"]), "sha": sha}
        mergeable = next(mergeables, world.mergeables[-1])
        return dict(
            PULL, created_at="2026-11-11T00:00:00Z", head=head, mergeable=mergeable
        )

    def push_at(self, world: EnqueueWorld, path: str) -> None:
        """Land the world's push when the head's Quick check is read."""
        self.pushed = self.pushed or (world.push_at_quick and "check-runs" in path)

    def status_call(
        self,
        world: EnqueueWorld,
        statuses: Iterator[list[ci.CommitStatus] | subprocess.CalledProcessError],
        args: tuple[str, ...],
    ) -> str | None:
        """gh's answer to a status read, variable list or dispatch; None for
        any other call."""
        if "/statuses" in args[-1]:
            self.status_reads += 1
            read = next(statuses, world.statuses[-1])
            if isinstance(read, subprocess.CalledProcessError):
                raise read
            return json.dumps([read])
        if args[:2] == ("variable", "list"):
            if isinstance(world.variables, subprocess.CalledProcessError):
                raise world.variables
            return json.dumps(world.variables)
        if args[:2] != ("workflow", "run"):
            return None
        self.calls.append(args)
        if world.dispatch_error:
            raise world.dispatch_error
        return ""

    def within(self, world: EnqueueWorld, command: Callable[[], str]) -> str:
        """Run `command` against `world`'s recorded answers."""
        requested = world.requested
        dispatched = world.dispatched
        if dispatched is None:
            dispatched = [requested] if requested else []
        compare = {
            "behind_by": world.behind,
            "commits": world.rows
            if world.rows is not None
            else [{"sha": sha} for sha in world.commits],
            "total_commits": len(world.commits) if world.total is None else world.total,
        }
        answers: dict[str, object] = {
            "pulls/170": dict(PULL, created_at="2026-11-11T00:00:00Z"),
            "check-runs?check_name=Quick%20validation": {
                "check_runs": [world.quick] if world.quick else []
            },
            "actions/workflows/ci-quick.yml/runs": {"workflow_runs": world.quick_runs},
            "actions/runs/4/jobs": {
                "jobs": [{"name": "plan", "conclusion": "skipped"}]
            },
            "actions/runs/5/jobs": {
                "jobs": [{"name": "plan", "conclusion": "success"}]
            },
            "actions/runs/6/jobs": {"jobs": []},
            "actions/runs/9/jobs": {"jobs": world.recorded_jobs},
            "event=merge_group": {"workflow_runs": world.queue},
            f"commits/{MERGE}": {"parents": [{"sha": PARENT}, {"sha": world.ejected}]},
            f"compare/rust-migration...{HEAD}": compare,
            f"compare/{HEAD}...rust-migration": {"files": world.base_files},
            "actions/runs/9": world.recorded,
            "actions/runs/3": world.named,
        }
        listings: dict[str, object] = {
            "event=workflow_dispatch": [
                {"workflow_runs": page}
                for page in (world.pages if world.pages is not None else [dispatched])
            ],
            "event=pull_request": [{"workflow_runs": world.labeled}],
            "pulls/170/files": [world.files],
            "issues/170/comments": [world.reports],
            "pulls/170/reviews": [world.reviews],
            "actions/runs/8/jobs": world.jobs
            if isinstance(world.jobs, subprocess.CalledProcessError)
            else [{"jobs": world.jobs}],
        }
        calls: list[tuple[str, ...]] = []
        self.calls = calls
        statuses = iter(world.statuses)
        heads = iter(world.heads)
        mergeables = iter(world.mergeables)
        self.status_reads = 0
        self.pushed = False

        def api(repository: str, path: str) -> dict:
            if path == "pulls/170":
                return self.pull(world, heads, mergeables)
            self.push_at(world, path)
            # The longest key a path contains answers it: runs/9/jobs, not runs/9.
            key = max((key for key in answers if key in path), key=len)
            return cast(dict, answers[key])

        def gh(*args: str) -> str:
            if (answer := self.status_call(world, statuses, args)) is not None:
                return answer
            if args[:2] == ("api", "--paginate"):
                # The longest key a path contains answers it, as for `api`.
                found = [
                    listings[key]
                    for key in sorted(listings, key=len, reverse=True)
                    if key in args[-1]
                ][:1]
                # A listing the world does not hold is one GitHub does not return.
                (pages,) = found or [
                    subprocess.CalledProcessError(1, args, "", "Not Found (HTTP 404)")
                ]
                if isinstance(pages, subprocess.CalledProcessError):
                    raise pages
                return json.dumps(pages)
            calls.append(args)
            state = {
                "mergeQueueEntry": world.entry,
                "autoMergeRequest": world.armed,
            }
            return json.dumps({"data": {"repository": {"pullRequest": state}}})

        with (
            contextlib.ExitStack() as stack,
            tempfile.TemporaryDirectory() as directory,
            patch.object(ci, "api", side_effect=api),
            patch.object(ci, "gh", side_effect=gh),
            patch.object(ci, "added_records", return_value=world.records),
            patch.object(
                ci.cleanup_contract,
                "discussion",
                return_value=[row["body"] for row in world.comments],
            ),
            patch.object(ci, "require_stamp") as stamp,
            patch.object(
                ci.preflight_stamp, "common_local", return_value=Path(directory)
            ),
            patch("builtins.print") as printed,
            patch.object(ci, "REQUESTS", Path(directory)),
            patch.object(ci, "clone_local", return_value=Path(directory)),
            patch.object(ci.review_start, "LEDGER", Path(directory) / "reviewers"),
            patch.object(ci.time, "sleep"),
            patch.object(ci.time, "monotonic", side_effect=itertools.count(0, 10)),
        ):
            self.seed_directory(Path(directory), world)
            self.stub_git_reads(stack)
            self.printed = printed
            self.stamp = stamp
            self.overrides = Path(directory) / "overrides.log"
            return command()

    @staticmethod
    def stub_git_reads(stack: contextlib.ExitStack) -> None:
        """Answer what enqueue reads from Git, but for what a test patches."""
        alone: tuple[list[int], set[str]] = ([], set())
        for name, options in (
            ("stacked_on", {"return_value": alone}),
            ("queue_clash", {"return_value": None}),
            ("build_clash", {"return_value": None}),
            ("unreviewed_base_updates", {}),
        ):
            if not hasattr(getattr(ci, name), "assert_called"):
                mocked = mock.MagicMock(**options)
                stack.enter_context(patch.object(ci, name, mocked))

    def seed_directory(self, directory: Path, world: EnqueueWorld) -> None:
        if world.starts:
            ledger_dir = directory / "reviewers"
            ledger_dir.mkdir(parents=True, exist_ok=True)
            (ledger_dir / "170.json").write_text(json.dumps(world.starts))
        if world.recorded:
            record = {"pr": 170, "head": HEAD, "run_id": 9}
            (directory / "old.json").write_text(json.dumps(record))


def comment(number: int, body: str, at: str) -> review_report.Comment:
    return {
        "id": number,
        "html_url": f"https://github.com/example/fork/pull/170#issuecomment-{number}",
        "created_at": at,
        "updated_at": at,
        "body": body,
    }


def review(sha: str, agent: str, closing: str) -> str:
    attribution = f"Agent: {agent} | Model: m-1 | Reasoning effort: high"
    return f"Reviewed commit: {sha}\n{attribution}\n{closing}"


def row(sha: str, message: str, parents: int = 1) -> ci.CommitRow:
    """A commit row of GitHub's comparison."""
    return {
        "sha": sha,
        "commit": {"message": message},
        "parents": [{"sha": f"{n}" * 40} for n in range(parents)],
    }


class CheckRun(TypedDict):
    """A Quick validation check run as the check-runs API lists it."""

    status: str
    conclusion: str | None
    started_at: str | None
    html_url: str


def quick_run(conclusion: str = "success") -> CheckRun:
    return {
        "status": "completed",
        "conclusion": conclusion,
        "started_at": "2026-11-12T01:00:00Z",
        "html_url": "https://github.com/example/fork/runs/1",
    }


def queue_state(
    state: str = "OPEN", entry: ci.QueueEntry | None = None
) -> ci.QueueState:
    """The GraphQL pull request: merged at MERGE, or open with an optional entry."""
    return {
        "state": state,
        "mergeCommit": {"oid": MERGE} if state == "MERGED" else None,
        "mergeQueueEntry": entry,
        "autoMergeRequest": None,
    }


@dataclass
class World:
    """Recorded answers for one PR: quick (its Quick check run), runs (pages of
    dispatched runs), queue (the GraphQL pull request), heads (successive reads
    of the PR's head), comments (pages of comments), group (merge-group runs),
    commits (the PR's own, oldest first), labeled (its bootstrap runs),
    later_runs (the dispatched runs any later listing sees) and requests (this
    checkout's request records, whose runs GitHub no longer has)."""

    quick: CheckRun | None = field(default_factory=quick_run)
    runs: list[list[ci_log.Run]] = field(default_factory=list)
    queue: ci.QueueState = field(default_factory=queue_state)
    heads: list[str] = field(default_factory=lambda: [HEAD, HEAD])
    comments: list[list[review_report.Comment]] = field(
        default_factory=lambda: [
            [
                comment(
                    1,
                    review(HEAD, "/root/review-170-behaviour", "Disposition: accepted"),
                    "2026-11-12T03:00:00Z",
                )
            ]
        ]
    )
    group: list[ci.QueueRun] = field(default_factory=list)
    records: list[dict[str, Any]] = field(default_factory=list)
    commits: list[str] = field(default_factory=lambda: [HEAD])
    labeled: list[ci_log.Run] = field(default_factory=list)
    later_runs: list[list[ci_log.Run]] | None = None
    requests: list[dict[str, object]] = field(default_factory=list)
    quick_runs: list[ci_log.Run] = field(default_factory=list)


class FakeGitHub:
    """A World as the API and gh answer for it, recording gh's calls."""

    def __init__(self, world: World) -> None:
        self.world = world
        self.heads = iter(world.heads)
        self.calls: list[tuple[str, ...]] = []
        self.listed = 0

    def api(self, _repository: str, path: str) -> object:
        answers = {
            "check-runs": {
                "check_runs": [self.world.quick] if self.world.quick else []
            },
            "actions/workflows/ci-quick.yml/runs": {
                "workflow_runs": self.world.quick_runs
            },
            "event=merge_group": {"workflow_runs": self.world.group},
            "compare/rust-migration...": {
                "commits": [{"sha": sha} for sha in self.world.commits],
                "total_commits": len(self.world.commits),
            },
            "/jobs": {"jobs": [{"name": "plan", "conclusion": "success"}]},
            f"commits/{MERGE}": {"parents": [{"sha": PARENT}, {"sha": HEAD}]},
        }
        if path == "pulls/170":
            return dict(
                PULL,
                title="Port the thing",
                created_at="2026-11-11T00:00:00Z",
                mergeable_state="clean",
                head={"sha": next(self.heads)},
            )
        if path.startswith("actions/runs/") and not path.endswith("/jobs"):
            raise subprocess.CalledProcessError(1, ["gh", "api", path], "HTTP 404")
        (answer,) = [value for key, value in answers.items() if key in path]
        return answer

    def gh(self, *args: str) -> str:
        self.calls.append(args)
        if args[:2] == ("api", "graphql"):
            pull = self.world.queue
            return json.dumps({"data": {"repository": {"pullRequest": pull}}})
        runs = self.world.runs
        if "event=workflow_dispatch" in args[-1]:
            self.listed += 1
            if self.listed > 1 and self.world.later_runs is not None:
                runs = self.world.later_runs
        answers = {
            "/comments": self.world.comments,
            "/reviews": [[]],
            "event=workflow_dispatch": [{"workflow_runs": p} for p in runs],
            "event=pull_request": [{"workflow_runs": self.world.labeled}],
            "pulls/170/files": [[{"filename": "tools/ci.py"}]],
            "/jobs": [{"jobs": []}],
        }
        (answer,) = [value for key, value in answers.items() if key in args[-1]]
        return json.dumps(answer)


ACCOUNT = "fork-bot"


ISSUES = "https://api.github.com/repos/example/fork/issues/"


class FakeComments:
    """Comments on example/fork #170 (a PR) as gh answers for them: listed over
    two pages, read by ID, patched and posted. `post` may land and then fail."""

    def __init__(self, bodies: list[tuple[str, str]], post: str = "ok") -> None:
        self.store = [
            self.comment(1000 + i, body, author)
            for i, (body, author) in enumerate(bodies)
        ]
        self.post = post
        self.writes: list[tuple[str, str, dict[str, str]]] = []
        self.reads_by_id: dict[int, status_comment.Comment] = {}

    @staticmethod
    def comment(
        number: int,
        body: str,
        author: str = ACCOUNT,
        issue: int = 170,
        updated: str = "2026-11-12T01:00:00Z",
    ) -> status_comment.Comment:
        return {
            "id": number,
            "body": body,
            "user": {"login": author},
            "issue_url": f"{ISSUES}{issue}",
            "html_url": f"https://github.com/example/fork/pull/{issue}#issuecomment-{number}",
            "updated_at": updated,
        }

    def by_id(self, number: int) -> status_comment.Comment:
        if number in self.reads_by_id:
            return self.reads_by_id[number]
        (found,) = [c for c in self.store if c["id"] == number]
        return found

    def gh(
        self, *args: str, payload: str | None = None, timeout: float | None = None
    ) -> str:
        path = next(a for a in args if a.startswith("repos/") or a == "user")
        if path == "user":
            return ACCOUNT + "\n"
        if "--method" in args:
            return self.write(
                args[args.index("--method") + 1], path, json.loads(payload or "{}")
            )
        if path.endswith("/comments?per_page=100"):
            return json.dumps([self.store[:1], self.store[1:]])
        if match := re.search(r"/issues/comments/(\d+)$", path):
            return json.dumps(self.by_id(int(match[1])))
        if path.endswith("/issues/170"):
            return json.dumps({"number": 170, "pull_request": {}})
        if path.endswith("/issues/171"):
            return json.dumps({"number": 171})
        raise AssertionError(args)

    def write(self, method: str, path: str, data: dict[str, str]) -> str:
        self.writes.append((method, path, data))
        if method == "PATCH":
            comment = self.by_id(int(path.rsplit("/", 1)[1]))
            comment["body"] = data["body"]
            comment["updated_at"] = "2026-11-12T02:00:00Z"
            return json.dumps(comment)
        if self.post == "fails":
            raise subprocess.CalledProcessError(1, ["gh"], "", "HTTP 502")
        comment = self.comment(2000 + len(self.store), data["body"])
        self.store.append(comment)
        if self.post == "times out":
            raise subprocess.TimeoutExpired(["gh"], 60)
        return json.dumps(comment)


class Racing(FakeComments):
    """Comments in which, at the `at`th read, `late` appears as a new comment,
    or replaces comment 1000's body when `edit`; `reads` names each read and
    write in order."""

    def __init__(
        self, bodies: list[tuple[str, str]], late: str, at: int, edit: bool = False
    ) -> None:
        super().__init__(bodies)
        self.late, self.at, self.edit = late, at, edit
        self.reads: list[str] = []

    def gh(
        self, *args: str, payload: str | None = None, timeout: float | None = None
    ) -> str:
        path = args[-1] if "--method" not in args else args[args.index("--method") + 1]
        self.reads.append(path.rsplit("/", 1)[-1])
        if len(self.reads) == self.at:
            if self.edit:
                self.store[0] = self.comment(
                    1000, self.late, updated="2026-11-12T03:00:00Z"
                )
            else:
                self.store.append(self.comment(1001, self.late))
        return super().gh(*args, payload=payload, timeout=timeout)
