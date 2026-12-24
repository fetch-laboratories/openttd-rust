# Root change workflow

Implementers run their PRs through review and the merge queue under [PR lifecycle](workflow.md#pr-lifecycle).

## Integration

A merge is one merged PR on first-parent `origin/rust-migration` since adopting the merge queue.

- Queue an owner's porting checkpoint (then continue in a fresh PR on the same issue) only when it removes ≥100 fork C++ lines net (including `tools/`, `src/tests`; provisional)—or is a planned zero-C++-delta harness/Rust evidence PR—leaves no moved field behind a service, has no boundary design fault, and passes review. A checkpoint increasing fork C++ takes the [cost decision](planning.md#cost-decisions) first.
- Claim only delivered scope. Small maintenance items may batch in one PR.
- Open as many component branches as the [slots](team.md#slots) carry; queue reviewed work first; branch from `rust-migration` unless a roadmap dependency exists.
- Shared accessors/services are not dependencies: first PR adds typed form, others adopt on base update. Root lands shared multi-draft fixes once from `rust-migration`.
- A `src/`-wide sweep merges before other `src/` changes. Reviewed PRs gain no new scope or post-review conditions unless needed to merge correctly.

### Keeping work flowing

The slowest step moves: writing, then builds, then the queue. Look for it each time an agent reports, and remove the cause, not the single case.

- **Look at** the merge queue, the PRs that are green but not in it, `python3 tools/migration.py slots`, and any job far over its usual time. These are faults to trace at once: an empty queue beside finished PRs, a held slot that compiles nothing, a job with no output. Examples of 2026-12-24: a build held its slot for 602 s waiting for a lock it did not need (#1427); one waiting preflight kept both slots empty (#1423); a reviewer's test of deliberately broken code looped for an hour.
- **Merge order.** A PR that deletes functions others call goes first: each PR that gets ahead of it can break it again (#1388 was refused twice). Name the order to every open port, and let each later one take the base once, after the PRs ahead have landed.
- **Start early.** A port that depends on another starts on that PR's reviewed head, not after its merge ([stacking](workflow.md#integration)).
- **Brief** each port with who owns the shared files, the merge order, and the faults that broke PRs that day, so that it neither asks nor repeats them.
- **Plans.** Keep two or more reviewed plans that wait on nothing.
- **Tools.** A fault that holds merges or leaves a slot idle is fixed at once, ahead of the [batch](planning.md#selection). Other tools changes go into one PR, whose preflight runs when no port waits for a slot.
- `ci.py comment` keeps one comment for each agent and issue and replaces it. Post a ruling with `gh issue comment`.

### Merge stops

A red [platform cadence](#cadences) or confirmed code regression on `rust-migration` stops merges. Root decides and dequeues each queued PR:

```sh
gh api graphql -f query='mutation($id:ID!){dequeuePullRequest(input:{id:$id}){mergeQueueEntry{id}}}' -f id="$(gh pr view N --json id --jq .id)"
```

Queue nothing until lifted. Confirmed regressions also trigger [automatic rollback](#automatic-rollback-and-wind-down).

## Cadences

| When | Who | What |
| --- | --- | --- |
| Session start | [Routine agent](team.md#routine-agent) | [Housekeeping](#housekeeping) |
| Every 5th merge | Routine agent; root decides | Report `python3 tools/ci.py cadence` and run housekeeping. A failed push `Quick validation` [stops merges](#merge-stops). |
| Every 10th merge | Routine agent; root decides | `gh workflow run ci-build.yml --ref rust-migration`; `red` [stops merges](#merge-stops). Every 5th until merge 265; halved to cut paid minutes, since all 12 failures in December were macOS jobs that no longer run (#896). |
| Every 12th merge | Root | Stocktake ([`/start-development` step 4](skills/start-development/SKILL.md)): `retrospective.py stocktake START END`, `found-by PR...`, pace/running hr (`git log --all --format=%at`), background tip profile ([speed](speed.md#instruction-projections); half the scenarios per job, since the whole set passes the 2-hour job limit on a busy host), `docs/skills/steer/issues.py` last line verbatim (claim exclusions re-checked only if read), `code-standards-inventory.py` totals, next [tools batch](planning.md#selection). |
| Phase-2 exit | Root | All-member deep check ([deep checks](deep-checks.md#policy)) |

## CI administration

- PRs changing `.github/workflows/` need a reviewed **bootstrap Full** at head, which `ci.py` dispatches only once the head has its preflight stamp. After source acceptance and that preflight, root reviews the workflow and checks tool-call compatibility with open branches (runs take workflows from base, tools from head). The [routine agent](team.md#routine-agent) then:
  1. unsets `CI_ON_DEMAND`;
  2. runs `python3 tools/ci.py request PR --profile full --bootstrap`;
  3. restores `CI_ON_DEMAND=true` once `plan` succeeds;
  4. runs `gh workflow run ci-invalidate.yml --ref rust-migration -f pr=N` for each PR pushed in that window.

  Record both variable changes on the PR. Root clears queueing; implementer pushes nothing in between.
- Paid runners / macOS deferral: [ADR 0008](adr/0008-paid-ci-cost-needs-approval.md), [ADR 0044](adr/0044-supported-targets-no-releases.md) ([jobs and profiles](ci.md#jobs-and-profiles)).

## Cleanup

- Keep worktrees/local branches only while their PR is open or the roadmap holds the issue; root removes pushed review/update worktrees.
- On permanent stop: close draft PR, keep origin branch, record head on issue, remove worktree and local branch. Any PR stacked on it can then no longer merge until the PR is reopened or its change squashed into a commit of the upper PR ([stacking](workflow.md#integration)): tell their implementers.
- Delete recorded ad hoc `.local/` output (untracked files may be other agents'). Keep speed anchors, raw traces, frozen runtimes, failed outputs and active-evidence assets until replaced.

### Housekeeping

`python3 tools/housekeeping.py` lists stale worktrees and `.local` output; `--apply` removes listed `remove` entries. The routine agent runs dry run then `--apply` unasked (no extra conditions). The user approved this for every session and every list on 2026-12-22, agents' scratch files in merged worktrees included ("yes! i already approved it once!"), so do not narrow the run to a report or ask again. It reports removed items, `kept:` lines and free space.

- Protect an entry by full folder name in the roadmap (or open issue/PR body) or a lock note naming its issue/PR; removing the name or closing/merging releases it.

## Automatic rollback and wind-down

A confirmed code regression on `rust-migration` [stops merges](#merge-stops). If only docs commits (or none) follow the breaking merge, root rolls it back without asking (procedure below) and reports afterwards—even during wind-down, without a fix PR or CI wait. Runner/API failures alone are not regressions. If later code blocks bounded rollback, preserve state and recover first (during wind-down, hand off).

Wind-down (user pause) is bounded by actions, not time:

- Finish edits underway and save state even if incomplete; finish active reviews by recording findings.
- Start no new implementation, review, repair, build, simulation, CI request, retry or wait. Queue no PR; queued PRs stay, removed/conflicting ones wait.
- Run eligible rollback, record next actions and running jobs, report and stop; later CI results do not restart wind-down.
- Do not wait on children: send stops, checkpoint from GitHub (`ci.py state PR` and open PR status comments), commit, report, run housekeeping (a child's last message may drop, #710).
- Keep each open PR's checkout and dirty/unpushed worktrees; remove pushed review/update checkouts and verified merged work.
- Explicit user scope overrides these defaults.

### Rollback procedure

Identify the code cause first; never roll back an arbitrary red tip.

1. Fetch remote tip; find breaking merge and first parent (confirm later commits are docs-only). Save old tip on an origin recovery branch; record PR head on its issue; keep dirty checkouts.
2. Build replacement from first parent in a clean checkout; reapply later docs with corrected claims.
3. Push with explicit lease: `git push --force-with-lease=refs/heads/rust-migration:OLD_REMOTE_SHA origin REPLACEMENT_SHA:refs/heads/rust-migration` (never `--force`). If temporarily enabling force-push in protection, preserve all other settings (update replaces whole config), restore even on failure, and read back force-push and required checks.
4. Reopen tracking issue if closed; record recovery branch, head and next step. Resume via replacement PR linked to the old one; keep recovery ref until retained.

Report failed recovery as failed, not as a reset.
