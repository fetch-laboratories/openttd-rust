"""Tracked cleanup records, attributed review acceptances and declared carries.

A change's carries and exception proposals live in its branch's file under
`migration/cleanup-records/`, so the same tree gives the same result locally
and in CI. Only records the change adds against the merge base count: a merged
PR's file is inert at every later base. `--write` touches only the branch's own
file, so a file pass carries no other PR's records; each interval's tools batch
deletes the merged files with `lint-policy.py --retire-records`. A reviewer's
acceptance stays an attributed PR comment in a fenced cleanup-acceptance JSON
block. Shared GitHub credentials are deliberate: independence is the Agent
path, not the login.
"""

import json
import os
import re
import subprocess
import sys
from collections.abc import Callable, Iterable, Mapping
from dataclasses import asdict, dataclass
from typing import Any, NamedTuple, TypedDict

import stacked_base
import vcs
from vcs import ROOT, gh, git

ATTRIBUTION = re.compile(r"Agent: (\S+) \| Model: (\S+) \| Reasoning effort: (\S+)")
BLOCK = re.compile(r"```cleanup-acceptance\s*\n(.*?)\n```", re.S)
RECORDS = "migration/cleanup-records"
REASONS = ("reason", "retiring_owner", "retirement_condition")
# Why and until when: a change to these words keeps an acceptance, since the
# fields left say what is excepted and the re-check reads the changed words.
WORDING = (*REASONS, "existing_alternatives", "source_contract")
CONTRACT = dict.fromkeys(
    ("tool", "site", "operation", "source_contract", *REASONS), "text"
)
# Each kind's fields: "text" is a nonempty string, "ints" a list of integers
# and "counts" a nonempty mapping to integers.
FIELDS: dict[str, dict[str, str]] = {
    "carry": dict.fromkeys(("tool", "from", "to"), "text"),
    "lint": {**CONTRACT, "before": "ints", "after": "ints"},
    "suppression": {**CONTRACT, "before": "int", "after": "int"},
    "growth": {
        "counter": "text",
        "added": "counts",
        **dict.fromkeys(("existing_alternatives", *REASONS), "text"),
    },
}


class ContractError(ValueError):
    """A malformed record or contract, reported in one line."""


def is_int(value: object) -> bool:
    return type(value) is int


SHAPES: dict[str, Callable[[Any], bool]] = {
    "text": lambda value: isinstance(value, str) and bool(value.strip()),
    "int": is_int,
    "ints": lambda value: isinstance(value, list) and all(map(is_int, value)),
    "counts": lambda value: (
        isinstance(value, dict) and bool(value) and all(map(is_int, value.values()))
    ),
}


def proposal(record: object, where: str) -> dict[str, Any]:
    """Check one record's kind and fields, naming the first bad one."""
    if not isinstance(record, dict):
        raise ContractError(f"{where}: a record must be a JSON object")
    kind = record.get("kind")
    fields = FIELDS.get(kind) if isinstance(kind, str) else None
    if fields is None:
        raise ContractError(f"{where}: field kind must be one of {', '.join(FIELDS)}")
    for name, shape in fields.items():
        if not SHAPES[shape](record.get(name)):
            raise ContractError(f"{where}: field {name} must be {shape}")
    return record


def parsed(text: str, where: str) -> object:
    try:
        return json.loads(text)
    except json.JSONDecodeError as error:
        raise ContractError(
            f"{where}: invalid JSON at line {error.lineno}: {error.msg}"
        ) from None


def file_records(text: str, where: str) -> list[dict[str, Any]]:
    data = parsed(text, where)
    if not isinstance(data, list):
        raise ContractError(f"{where}: the file must hold a JSON list of records")
    return [proposal(record, f"{where} record {n}") for n, record in enumerate(data, 1)]


def merge_base(base_ref: str) -> str:
    return stacked_base.gate_base(base_ref, run=git)


def at_base(base: str, path: str) -> str | None:
    """A record file's text at the merge base, or None where it is absent."""
    if not git("ls-tree", "--name-only", base, "--", path).strip():
        return None
    return git("show", f"{base}:{path}")


def has_commit(revision: str) -> bool:
    """Whether this clone holds the commit; a shallow or stale one may not."""
    try:
        git("rev-parse", "-q", "--verify", f"{revision}^{{commit}}")
    except subprocess.CalledProcessError:
        return False
    return True


def tracked(base_ref: str) -> list[dict[str, Any]]:
    """The records this change adds, from the working tree."""
    return records_between(merge_base(base_ref))


def record_files(revision: str | None) -> dict[str, str]:
    """Each record file's text at a revision, or in the working tree for None."""
    if revision is None:
        return {
            str(path.relative_to(ROOT)): path.read_text()
            for path in sorted((ROOT / RECORDS).glob("*.json"))
        }
    # NUL-delimited: Git quotes a path with non-ASCII bytes otherwise.
    listed = git("ls-tree", "-z", "--name-only", revision, "--", RECORDS + "/")
    paths = [path for path in listed.split("\0") if path]
    return {
        path: git("show", f"{revision}:{path}")
        for path in sorted(paths)
        if path.endswith(".json")
    }


def records_between(base: str, revision: str | None = None) -> list[dict[str, Any]]:
    """The records a revision, or the working tree, adds against `base`.

    A file unchanged since the merge base is a merged PR's and inert. A new or
    changed file counts each record that file lacked at the merge base, so a
    later branch may repeat a merged record, such as a carry.
    """
    found = []
    for relative, text in record_files(revision).items():
        old = at_base(base, relative)
        if text == old:
            continue
        try:
            before = file_records(old, relative) if old is not None else []
        except ContractError:
            before = []
        found += [r for r in file_records(text, relative) if r not in before]
    return found


def write(added: Iterable[dict[str, Any]]) -> None:
    """Add records to this branch's file, leaving every other file in place."""
    branch = git("rev-parse", "--abbrev-ref", "HEAD").strip()
    if branch == "HEAD":
        raise ContractError("check out the change's branch to write cleanup records")
    own = ROOT / RECORDS / (branch.replace("/", "-") + ".json")
    name = str(own.relative_to(ROOT))
    records = file_records(own.read_text(), name) if own.is_file() else []
    records += [record for record in added if record not in records]
    own.parent.mkdir(parents=True, exist_ok=True)
    own.write_text(json.dumps(records, indent=2, sort_keys=True) + "\n")
    print(f"recorded {len(records)} records in {name}")


def retire(base_ref: str) -> list[str]:
    """Delete each record file unchanged since the merge base: a merged PR's,
    inert at every later base. The tools batch runs it, so the deletion inflates
    no file pass."""
    # The real merge base: a queued lower PR's file is not a merged PR's.
    base = vcs.merge_base(base_ref, run=git)
    retired = []
    for path in sorted((ROOT / RECORDS).glob("*.json")):
        relative = str(path.relative_to(ROOT))
        if path.read_text() == at_base(base, relative):
            path.unlink()
            retired.append(relative)
    return retired


SHA = re.compile(r"[0-9a-f]{40}")
UNSAFE = "unsafe_code"
# The review states of a growth, suppression or lint exception that needs one.
ACCEPTED, PENDING, MISSING = "accepted", "pending", "missing"
NEEDS_REVIEW = ("growth", "suppression", "lint")


class Acceptance(TypedDict):
    """A validated cleanup-acceptance block: the commit read and its entries."""

    head: str
    accept: list[object]


@dataclass(frozen=True)
class Excepted:
    """A suppression or lint exception a gate observed, as its record states it."""

    kind: str
    tool: str
    site: str
    before: object
    after: object

    def proposals(self, records: Iterable[dict[str, Any]]) -> list[dict[str, Any]]:
        """The records that propose exactly this exception."""
        return [
            record
            for record in records
            if all(record.get(key) == value for key, value in asdict(self).items())
        ]


class Review(NamedTuple):
    """A record's review state, with the proposal it concerns (None if MISSING)."""

    state: str
    proposal: dict[str, Any] | None


def acceptances(body: str, where: str) -> list[Acceptance]:
    """A comment's acceptance blocks: objects with `head` and `accept`.

    `head` names the commit the reviewer read. It is not compared with the
    checked head, but it must be a full SHA whatever the payload.
    """
    found = []
    for n, text in enumerate(BLOCK.findall(body), 1):
        block = parsed(text, f"{where} block {n}")
        if not isinstance(block, dict) or "accept" not in block:
            continue
        head = block.get("head")
        if not isinstance(block["accept"], list) or not (
            isinstance(head, str) and SHA.fullmatch(head)
        ):
            raise ContractError(
                f"{where} block {n}: field accept must be a list"
                " and head a full 40-digit SHA"
            )
        found.append(Acceptance(head=head, accept=block["accept"]))
    return found


def bound(record: dict[str, Any]) -> dict[str, Any]:
    """The fields that say what a record excepts, without its WORDING.

    A suppression's site is folded to `allow`, so an acceptance given under
    either keyword holds for the record spelled with the other.
    """
    fields = {key: value for key, value in record.items() if key not in WORDING}
    if fields.get("kind") == "suppression" and isinstance(fields.get("site"), str):
        fields["site"] = folded_site(fields["site"])
    return fields


# The site fields of each Rust record kind lint policy folds.
FOLDED = {"suppression": ("site",), "carry": ("from", "to")}


def folded_site(site: str) -> str:
    """A Rust suppression site with `expect` spelled `allow`.

    Lint policy counts suppressions; the Clippy ratchet holds the keyword, so a
    site and its records mean the same item and lint under either spelling.
    """
    head, separator, last = site.rpartition(" | ")
    if separator and last.startswith("expect "):
        return f"{head} | allow {last.removeprefix('expect ')}"
    return site


def folded_records(records: Iterable[dict[str, Any]]) -> list[dict[str, Any]]:
    """Rust suppression and carry records with their sites folded to `allow`."""
    found = []
    for record in records:
        if record.get("tool") == "rust" and record.get("kind") in FOLDED:
            record = dict(record)
            for key in FOLDED[record["kind"]]:
                if isinstance(record.get(key), str):
                    record[key] = folded_site(record[key])
        found.append(record)
    return found


def rule_name(site: str) -> str:
    """The lint a suppression site names, without spacing or raw-identifier marks."""
    return re.sub(r"\s+|r#", "", site.rsplit(" | ", 1)[1].split(" ", 1)[1])


def covers(entry: dict[str, Any], proposal: dict[str, Any]) -> bool:
    """Whether an accepted entry excepts at least what the proposal does.

    It matches on every field but the WORDING ones, or it is a growth record
    of the same counter whose files and counts include the proposal's: growth
    that only shrank, as after a base update moved lines into the base, needs
    no new acceptance (#1574). The counter's totals, which other merges move,
    are not compared then.
    """
    if bound(entry) == bound(proposal):
        return True
    if proposal.get("kind") != "growth":
        return False
    totals = ("added", "old", "new")
    same = {k: v for k, v in bound(entry).items() if k not in totals}
    if same != {k: v for k, v in bound(proposal).items() if k not in totals}:
        return False
    accepted, added = entry.get("added"), proposal.get("added")
    if not isinstance(accepted, dict) or not isinstance(added, dict):
        return False
    return all(
        is_int(count) and is_int(accepted.get(path)) and count <= accepted[path]
        for path, count in added.items()
    )


def reviewed(proposal: dict[str, Any], comments: list[str], author: str) -> bool:
    """Require another attributed agent to accept the record's bound fields.

    An accepted entry matches the proposal on every field but the WORDING ones,
    so rewording a reason keeps the acceptance, and an edit elsewhere in the
    excepted file or item keeps it too, at every later head. A growth record
    that only shrank keeps it as well (`covers`).
    """
    if not author:
        return False
    for n, body in enumerate(comments, 1):
        attribution = ATTRIBUTION.search(body)
        if not attribution or attribution[1] == author:
            continue
        for record in acceptances(body, f"comment {n} by {attribution[1]}"):
            if any(
                isinstance(entry, dict) and covers(entry, proposal)
                for entry in record["accept"]
            ):
                return True
    return False


def review_state(
    proposals: Iterable[dict[str, Any]], comments: list[str], author: str
) -> Review:
    """ACCEPTED with the accepted proposal, PENDING with the first matching
    proposal awaiting it, or MISSING when no proposal matches."""
    matching = list(proposals)
    if not matching:
        return Review(MISSING, None)
    for proposal in matching:
        if reviewed(proposal, comments, author):
            return Review(ACCEPTED, proposal)
    return Review(PENDING, matching[0])


def pending_fails(event: str) -> bool:
    """A record awaiting its acceptance fails only in the merge group."""
    return event == "merge_group"


def default_event() -> str:
    """The CI event a gate checks for: the runner's, or a pull request's."""
    return os.getenv("GITHUB_EVENT_NAME") or "pull_request"


def record_name(record: dict[str, Any]) -> str:
    """A record's kind and site or counter, for a message."""
    if record["kind"] == "growth":
        return f"growth {record['counter']} {json.dumps(record['added'])}"
    return (
        f"{record['kind']} {record['site']} ({record['before']} -> {record['after']})"
    )


class Ledger(NamedTuple):
    """One tool's keyed debt at base and head, and how carries compare it."""

    tool: str
    before: Mapping[str, Any]
    after: Mapping[str, Any]
    rule: Callable[[str], object]
    fits: Callable[[Any, Any], bool]


def carry_problem(carry: dict[str, Any], ledger: Ledger, valid: dict[str, str]) -> str:
    old, new = carry["from"], carry["to"]
    before, after = ledger.before, ledger.after
    checks = (
        ("from does not exist at base", lambda: old not in before),
        ("from still exists at head", lambda: old in after),
        ("to existed at base", lambda: new in before),
        ("to does not exist at head", lambda: new not in after),
        ("lint or scope differs", lambda: ledger.rule(old) != ledger.rule(new)),
        ("head exceeds from", lambda: not ledger.fits(after[new], before[old])),
        ("key carried twice", lambda: new in valid or old in valid.values()),
    )
    return next((problem for problem, failed in checks if failed()), "")


def checked_carries(proposals: list[dict[str, Any]], ledger: Ledger) -> dict[str, str]:
    """Return valid `to -> from` rekeys; print why each other carry fails."""
    valid: dict[str, str] = {}
    for carry in proposals:
        if carry["kind"] != "carry" or carry["tool"] != ledger.tool:
            continue
        if problem := carry_problem(carry, ledger, valid):
            print(f"invalid carry ({problem}): {json.dumps(carry, sort_keys=True)}")
        else:
            valid[carry["to"]] = carry["from"]
    return valid


def carry_hints(
    ledger: Ledger, retired: Iterable[str], added: Iterable[str]
) -> list[dict[str, str]]:
    """Print and return ready records for one-to-one same-lint pairs.

    Print candidates for the other added keys.
    """
    retired, added = sorted(retired), sorted(added)
    ready = []
    rule = ledger.rule
    for new in added:
        olds = [old for old in retired if rule(old) == rule(new)]
        news = [other for other in added if rule(other) == rule(new)]
        if len(olds) == len(news) == 1 and ledger.fits(
            ledger.after[new], ledger.before[olds[0]]
        ):
            carry = {"kind": "carry", "tool": ledger.tool, "from": olds[0], "to": new}
            print("ready carry: " + json.dumps(carry))
            ready.append(carry)
        elif olds:
            print(f"carry candidates for {new}: " + "; ".join(olds))
    return ready


def associated_pull(pulls: list[dict[str, Any]], head: str) -> dict[str, Any] | None:
    return next(
        (
            pull
            for pull in pulls
            if pull["head"]["sha"] == head
            and (pull["state"] == "open" or pull.get("merged_at"))
        ),
        None,
    )


def commit_pulls(repository: str, sha: str) -> list[dict[str, Any]]:
    """PRs GitHub associates with a commit; none for a commit it does not know,
    such as an unpushed local merge."""
    try:
        return json.loads(
            gh("api", f"repos/{repository}/commits/{sha}/pulls", capture_stderr=True)
        )
    except subprocess.CalledProcessError as error:
        if re.search(r"\bHTTP (?:404|422)\b", error.stderr or ""):
            return []
        raise


def context(
    base_ref: str, revision: str | None = None
) -> tuple[str, list[dict[str, Any]], list[str], str]:
    """Tracked proposals, with the PR's author, discussion and head.

    Without `revision`, the records the working tree adds and the PR of HEAD.
    With one, the records that commit adds against `base_ref` itself, such as
    its first parent, and the PR that commit merged: a push of several merges
    judges each with its own records and discussion.

    Carries need no review, so a change with only carries reads no GitHub
    state. An unreadable discussion leaves every acceptance unchecked.
    """
    if revision is None:
        proposals = tracked(base_ref)
    else:
        proposals = records_between(base_ref, revision)
    head = git("rev-parse", revision or "HEAD").strip()
    if all(record["kind"] == "carry" for record in proposals):
        return "", proposals, [], head
    try:
        author, comments, head = pull_discussion(head)
    except (subprocess.CalledProcessError, OSError) as error:
        print(f"review comments unreadable ({error}); acceptances unchecked")
        return "", proposals, [], head
    return author, proposals, comments, head


def pull_discussion(head: str) -> tuple[str, list[str], str]:
    """The PR author's attribution, its comments and review bodies, and its
    head, for the PR of commit `head`: HEAD's SHA, or a merge a push carried."""
    event = (
        json.loads(open(path).read())
        if (path := os.getenv("GITHUB_EVENT_PATH"))
        else {}
    )
    pull = event.get("pull_request", {})
    # Without an event payload, HEAD is normally the PR head itself, including a
    # pushed local base-update merge. A two-parent HEAD without its own PR is
    # either CI's synthetic merge checkout, whose second parent is the PR head
    # (open, or merged by this very merge commit), or an unpushed local
    # base-update merge, whose first parent is the open PR's head. A merged PR
    # reached through a base parent never matches.
    candidates: list[tuple[str, Callable[[dict[str, Any]], bool]]] = [
        (head, lambda _: True)
    ]
    if pull:
        head = pull["head"]["sha"]
    elif len(git("rev-list", "--parents", "-n", "1", head).split()) == 3:
        merge = head
        second = git("rev-parse", f"{merge}^2").strip()
        candidates += [
            (
                second,
                lambda found: (
                    found["state"] == "open" or found.get("merge_commit_sha") == merge
                ),
            ),
            (
                git("rev-parse", f"{merge}^1").strip(),
                lambda found: found["state"] == "open",
            ),
        ]
        head = second
    repository = os.getenv("GITHUB_REPOSITORY")
    if not repository:
        repository = json.loads(gh("repo", "view", "--json", "nameWithOwner"))[
            "nameWithOwner"
        ]
    # A requested run is a workflow_dispatch whose `pr` input names the PR, and
    # the Quick it calls reads the caller's event. The commit lookup below finds
    # a PR only while its head is still the checkout's, so a push during the run
    # would leave the run with no PR and every acceptance unread.
    number = pull.get("number") or (event.get("inputs") or {}).get("pr")
    if not number:
        for sha, accepts in candidates:
            pulls = [found for found in commit_pulls(repository, sha) if accepts(found)]
            candidate = associated_pull(pulls, sha)
            if candidate:
                number = candidate["number"]
                head = candidate["head"]["sha"]
                break
    if not number:
        print(
            f"no pull request found for {head}; acceptances unchecked", file=sys.stderr
        )
        return "", [], head
    prefix = f"repos/{repository}"
    current = json.loads(gh("api", f"{prefix}/pulls/{number}"))
    if current["head"]["sha"] != head:
        raise ContractError("PR head changed since the captured checkout")
    author = ATTRIBUTION.search(current["body"] or "")
    return author[1] if author else "", discussion(prefix, number), head


class Below(NamedTuple):
    """The growth records of the open PRs a change stacks on: those accepted in the
    discussion of a PR that holds them, and those not."""

    accepted: list[dict[str, Any]]
    pending: list[dict[str, Any]]


def records_below(base: str, pulls: Mapping[int, str]) -> Below:
    """The growth records that the PRs `pulls`, given with their heads, add against
    `base`."""
    accepted: list[dict[str, Any]] = []
    held: list[dict[str, Any]] = []
    for number, head in pulls.items():
        # Only CI's checks name PRs below, so a run by hand reads no variable of it.
        prefix = f"repos/{os.environ['GITHUB_REPOSITORY']}"
        body = json.loads(gh("api", f"{prefix}/pulls/{number}"))["body"]
        author = ATTRIBUTION.search(body or "")
        comments = discussion(prefix, number)
        for record in records_between(base, head):
            if record["kind"] != "growth":
                continue
            if record not in held:
                held.append(record)
            if record not in accepted and reviewed(
                record, comments, author[1] if author else ""
            ):
                accepted.append(record)
    return Below(accepted, [record for record in held if record not in accepted])


def discussion(prefix: str, number: int, run: Callable[..., str] = gh) -> list[str]:
    """Ordinary comments and submitted review bodies of one PR; `run` is the
    caller's gh, such as ci.py's, which retries a read."""
    comments: list[str] = []
    for endpoint in (f"issues/{number}/comments", f"pulls/{number}/reviews"):
        pages = json.loads(run("api", "--paginate", "--slurp", f"{prefix}/{endpoint}"))
        comments.extend(row.get("body") or "" for page in pages for row in page)
    return comments


def run(main: Callable[[], int]) -> None:
    """Exit with `main`'s status; a contract error is one line, not a traceback."""
    try:
        status = main()
    except ContractError as error:
        print(f"cleanup records: {error}")
        status = 1
    raise SystemExit(status)
