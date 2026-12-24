# Change workflow

## Change types

- **Docs-only** (inert paths): `AGENTS.md`, `docs/` excluding `.py`/`.sh` and `builtDocs` (`.github/workflows/ci-policy.yml`), `.github/PULL_REQUEST_TEMPLATE.md`, `.github/ISSUE_TEMPLATE/`, `.codex/`. Check both rename paths; all else needs a PR passing CI. Canonical `inert` list: `tools/preflight_stamp.py` (enforced by `tools/test-ci-*.py`).
- Commit docs-only changes directly to `rust-migration` (one commit each, pushed via admin bypass) only while the merge queue is empty (pre-push hook enforces this); hold locally otherwise so queued groups are not rebuilt.

## Records

- PRs record changes, exact-head CI runs, commands, checks and residue ([PR template](../.github/PULL_REQUEST_TEMPLATE.md)). Put lint carries and non-exempt growth/suppression proposals in the branch's [cleanup records](rust-migration.md#cleanup-records) file. Omit receipt bundles, executable hashes, probe values and `.local/` paths from comments and docs.
- Migration docs hold design decisions and open limits; the roadmap stays forward-looking (root commits it only at stocktake, course change, wind-down, or [ready-queue](team.md#ready-queue-and-pipelining) refill). Logs go in [history/navigation.md](history/navigation.md) and [history/steering.md](history/steering.md).
- Maintain one status comment per task (replace, never append) at start, milestones (passed checkpoint, blocking failure, handoff) and stop via `python3 tools/ci.py comment PR --agent PATH --body-file FILE` (`--show`, `--issue N`, `--take-over COMMENT_ID` to resume a stopped agent). Tracker bodies hold the current item list.
- Universal rules live in [AGENTS.md](../AGENTS.md); other rules live once where its routing table points.

## Branches and worktrees

A substantive change gets a fork issue, a branch/worktree from `rust-migration`, and a draft PR linking the issue.

## Commits and pushes

- Before non-docs pushes, run `python3 tools/preflight.py` in the background (compares against merge base, like Quick). When a step fails for a reason outside the commit, rerun it with `--step NAME` at the same head and merge base with a clean tree: once every step's latest result is a pass, the head gets its stamp (#1383). Draft checkpoint without stamp: `PREFLIGHT_CHECKPOINT='what is incomplete' git push` (`gh pr ready PR --undo` first if ready).
- Use a commit title prefix accepted by `commit-msg`. End every fidelity/crash fix with `Found-by:` (`review`, `scenario NAME`, `comparison TOOL`, `unit test`, `CI JOB`, `deep check`, `user`) in the last paragraph with `Co-Authored-By:` (no blank line between).

## PR lifecycle

The implementer takes its own PR through review and the merge queue; root watches no PR.

### Checks

- **Local simulations** (`python3 tools/migration.py simulate SCENARIO...`): run only the scenarios that directly exercise the changed bodies, at most ten, each named in full (no prefix such as `engines-`, and never the whole inventory). `native` runs the full inventory on free runners in 5 to 10 minutes; a partial set here takes far longer and starves the other agents' builds (#1170, the user's decision). Name in the status comment what ran here. Not limited: reproducing a scenario CI reported as failed and scenarios outside CI's inventory that the plan names.
- Every PR needs one passing CI `native` run for `enqueue`: `python3 tools/ci.py request PR --profile native --wait` in background (exit 2 = still running; resume with `ci.py wait PR`). Record passing run and head in the status comment.
- Do not request a second `native` after one passes; later fixes/base updates queue on `Quick validation` (queue Full runs every `native` job; [jobs and profiles](ci.md#jobs-and-profiles)). Use `--diagnose RUN` only for a failed Full.
- On a failed newest run, `enqueue`/`state` prints failed jobs/steps and `gh run rerun RUN --failed`. It is a setup failure if every non-completion failed job (ignore `Require every native job`, `complete`, `Publish validation result`) failed before build/test (for `Run ./.github/actions/native-environment`, verify install/download failure via `gh run view --job JOB --log-failed`). Rerun once, wait via `ci.py wait --run RUN --complete`, and queue; a second setup failure or any build/test failure needs diagnosis.
- Mark ready with `python3 tools/ci.py ready PR --wait` (background; resume with `wait PR --quick`). Use `wait --complete` before reruns and `wait --run RUN` for unrecorded runs.

### Review

- Start reviewers with T3 `delegate_task`, `isolation: "worktree"`, using `python3 tools/ci.py reviewer` verbatim ([starting reviewers](implementer-brief.md#starting-reviewers)) so reviewers use the [role table](team.md#roles-and-models)'s `Independent review` model and do not move a shared checkout. Root starts no reviewers.
- First stage: two parallel whole-PR reviewers whatever the size—behaviour and porting ([review brief](review-brief.md)). Non-game-code PRs (tools, CI, records) get behaviour alone. Never split into review groups.
- Fix each Major finding in its own commit (or coherent group) ending `Found-by: review` (cite or extend an existing test rather than defaulting to a new test per review finding, and never dump `roundN_regressions_*` buckets). Where a rule, ruling, reviewed plan decision, or [what is not a finding](review-brief.md#what-is-not-a-finding) allows it, keep the code and answer in one status-comment line citing the source. Non-blocking `Minor` notes do not withhold acceptance or trigger a re-check.
- One whole-PR re-check of fixing commits runs only if a fix changed behaviour, test evidence or a body's operations (name/comment/type/arg-struct/Minor-only fixes need none; note why in the status comment). If it returns Major findings, one closure check runs under the same test beside preflight.
- A re-check or closure check also judges all pending JSON cleanup records and post-review changed exempt `#[expect(unsafe_code)]` items (`python3 tools/ci.py acceptances PR --head <reviewed SHA>`; comment-only edits outside macro inputs need no new review). An accepted re-check, or any closure check, is the last review: fix findings (or record allowed [design-fault](porting.md#design-faults) residue in the PR body), note changes in the status comment, and queue without further review. Escalate input-producible behaviour differences to root first.
- Post-review scoped exceptions (one reviewer each, scoped to those commits): CI-found simulation behaviour fix (behaviour); conflicting base update ([integration](#integration), a [base review](review-brief.md#a-base-review)); pending cleanup record or post-review changed `unsafe_code` item body after the last unsafe-reviewing report ([records review](review-brief.md#a-records-review) at head via `ci.py reviewer PR records --commits ...`; comment-only edits outside macro inputs need none). CI warnings, platform errors and speed medians need no new review. A review stopping without findings and disposition counts as no review.
- **Two rounds, three at most** ([ADR 0059](adr/0059-at-most-three-review-rounds.md)), whatever asks for the next one. This limit overrides every other line here:
  1. The first stage; its parallel reviewers are one round.
  2. The re-check. Before starting it, take any base update the PR needs and finish its cleanup records, so that this one reviewer also covers conflict resolutions, records and changed `unsafe_code` items.
  3. Only if something still needs review: one reviewer, at the final head, for everything outstanding together (closure check, conflicts, records, late fixes).

  After the third round no review of any kind starts by default (`ci.py reviewer` refuses a fourth unless passed `--override REASON`). Fix its findings; root reads what is left itself and queues with `ci.py enqueue PR --override 'REASON'` (or stops the PR). `enqueue` never demands a review that `reviewer` refuses.

### Integration

Queue every merge with `python3 tools/ci.py enqueue PR` (never `gh pr merge`, `--admin` or hand merges). Respect [root's integration rules](root-workflow.md#integration) and [merge stops](root-workflow.md#merge-stops).

1. **Base update.** Update only for conflicts or needed base changes, merging `origin/rust-migration` as `Update: Merge rust-migration into BRANCH` (never `gh pr update-branch`). Search `rust/` and `src/rust/` for each added accessor/binding/helper and adopt the base's where duplicated.
   - **Stacking** (provisional): instead of waiting for a reviewed or queued PR ahead of you, merge its head into your branch; that is your base update, and your re-check covers it. The PR ahead then adds commits and rewrites none.
     - Queue behind it once it is in the queue: merge the head it queued with, then run preflight, push and `enqueue` as usual. While it is queued, preflight and Quick compare with that head (`tools/stacked_base.py`), so they count only your change. Before it is queued they count its records as yours.
    - GitHub finds conflicts from one merge base only, and `enqueue` believes it. A branch that holds a lower PR's head and also takes `rust-migration`, or a second lower PR, by itself gets two merge bases once they merge, and GitHub then reports a conflict that `git merge-tree` does not find (#1386). So take `rust-migration` through the PR ahead where you can. Otherwise merge `rust-migration` once more after the PRs ahead have merged, and run the full preflight only then; earlier build, test and `native` results stay valid if that merge changes only docs and tools.
    - The queue's group commit (`gh-readonly-queue/rust-migration/pr-N-…`) is the commit `rust-migration` moves to when the group passes. Merge it only once it has landed: before that the commit checker refuses its title, and preflight's results count for the old merge base (#1379).
     - `enqueue` refuses a PR that contains commits of another unmerged PR which the queue is not testing. Your merge group passes only after the PR ahead has merged. If that PR leaves the queue, yours fails or `queue-wait` takes it out; requeue behind it, with `--retry` naming that PR's removal if your head is unchanged.
     - Commits of a PR closed unmerged cannot merge either: reopen it, or squash its change into a commit of your own.
2. **Review after a base update.** Run `python3 tools/retrospective.py base-update [MERGE_SHA | --since REVIEWED_SHA]` and log its last line on the PR. If it passes (no conflicts in `src/`, `rust/`, `tools/`, `.github/`, or both sides kept unchanged), CI alone suffices; otherwise a fresh [base reviewer](review-brief.md#a-base-review) checks those conflict resolutions, the commits that adopt what the merge brought (name them all to `ci.py reviewer PR base --commits`), and the `unsafe_code` items they changed.
3. **Workflow changes.** PRs changing `.github/workflows/` queue only after root's reviewed bootstrap Full at head ([CI administration](root-workflow.md#ci-administration)).
4. **Queue.** `enqueue` test-merges onto `rust-migration` behind the PRs queued ahead and, unless the queue or your Quick already compiled the same Rust, runs `cargo check` on the joined tree (about a minute); it refuses with the first errors. Once due reviews have reported and findings are fixed, answered or recorded as residue, run `enqueue` (wait on Quick with `wait PR --quick` if needed). `enqueue` enforces required independent review presence, valid disposition, per-stage Stage-1 commit coverage, post-review coverage (`--no-recheck REASON` for rule-exempt fixes; docs-only commits need none, and an accepted base review covers the adoption commits it names), base-update coverage (from a `base` review or a re-check naming the merge on its closing line), pending JSON cleanup acceptances, and post-review exempt `#[expect(unsafe_code)]` body edits (an accepted base review clears those it lists). `enqueue --override REASON` (logged; for root or an agent root authorizes) passes all review checks at head while keeping CI checks mandatory (note: the merge group itself still requires an independent `cleanup-acceptance` comment for any non-exempt JSON cleanup record). Queue one PR at a time; request no Full or extra `native`.
5. **Wait.** Run `python3 tools/ci.py queue-wait PR` in the background and take next work. On conflict exit 1, update from base (step 1) and requeue. Tell root in one line (PR, head, outcome) when merged or removed.
6. **Removal.** Read the failed run to its last job before recording a cause, fix under [review](#review), and merge base before requeueing. After a runner/network failure before build/test (or lost runner with no test output), requeue once with `enqueue --retry REASON`. A `network-protocol-loopback` stall already retried once (warning names #693) must be read, not retried; a `content-protocol` miss is read too, not retried: its log's `RESOLVE` lines say whether the resolver ran in order (#693). A commitless fix (e.g. posted cleanup acceptance) also uses `--retry` once naming run and acceptance. PR runs report unaccepted records pending; `enqueue` refuses those and uncovered post-review exempt `#[expect(unsafe_code)]` edits.
