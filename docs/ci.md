# CI

Requesting, reading, and funding CI. Local checks: [rust-migration.md](rust-migration.md); cadence/bootstrap: [root-workflow.md](root-workflow.md#ci-administration).

## Jobs and profiles

Full is the merge gate (`ci-build.yml` and `ci-request.yml` are authoritative).

| Job | `rust` | `native` | `platform` | `full`/queue | Cadence |
| --- | --- | --- | --- | --- | --- |
| Quick (`ci-quick.yml`) | yes | yes | yes | yes | no |
| Cargo checks | yes | no | no | no | no |
| Native comparisons & sim | no | yes | no | yes | no |
| Linux GCC SDL2 | no | yes | yes | yes | no |
| Linux Clang | no | yes | yes | yes | no |
| Linux GCC Dedicated | no | no | yes | yes | no |
| `Rust tests (32-bit)` | no | yes | yes | yes | no |
| Windows x64 | no | no | yes | yes | yes |
| Platform comparison | no | no | no | no | yes |
| Annotation checks | no | yes | yes | yes | yes |

- Quick runs `Rust checks`, `Python checks`, `Cleanup gates`, then `Quick validation`. `rust-migration.yml` builds once, then runs comparisons and 3 sim shards.
- Cadence (`gh workflow run ci-build.yml --ref rust-migration`) also runs `tools/simulate.py platform` (Windows x64 Release vs Linux).
- No 32-bit Windows; `Rust tests (32-bit)` runs `i686-unknown-linux-gnu` only; macOS is deferred ([ADR 0044](adr/0044-supported-targets-no-releases.md)).
- Keep warm-cache Full within ~15 min (parallelize, don't serialize).
- Drafts skip Quick until ready/requested. Quick-checker, debt, `clippy.toml`, and [docs-only](workflow.md#change-types) PRs run Quick alone in Full. `Full validation` publishes only when every selected job succeeds.

## Requesting CI

Flags: `python3 tools/ci.py <cmd> --help`. Profile rules: [checks](workflow.md#checks).

- `request` — dispatch `rust`, `native`, `platform`, `full`, or `--bootstrap` (`--wait` in background).
- `wait` — wait on PR's newest request, file, or `--run RUN` (`--complete` for all jobs); exit 2 = still running at timeout.
- `ready` — mark draft ready once preflight stamps head (`--wait` waits on Quick; exit 2 = timeout).
- `comment` — create, replace, or show the task's status comment (PR or `--issue`).
- `log` — read failed run steps/tails (cached in `.local/ci-logs/`).
- `state` — show PR head, mergeability, runs, queue, reviews, and `enqueue` readiness (`status` alias).
- `report` — post/replace/show a validated review report (header, attribution, disposition).
- `reviewer` — print `delegate_task` for next reviewer; enforces the 3-round and stage limits under a lock (`--override REASON`, logged, passes any limit).
- `acceptances` — list unaccepted cleanup records and post-review changed exempt `unsafe_code` items at head that no accepted [base review](review-brief.md#a-base-review) judged.
- `enqueue` — queue PR once Quick, requested runs, required independent reviews (`--no-recheck REASON` for rule-exempt fixes; `--override REASON`, logged, passes all review checks while keeping CI mandatory), base-update coverage, acceptances, changed `unsafe_code` coverage, and mergeability pass (dispatches missing `Full validation`) and the head merges behind the PRs already queued, which `state` does not test.
- `queue-wait` — wait for queued PR merge/exit; disarms auto-merge if conflicted out of queue, and takes a PR that GitHub cannot merge behind the queue out of it.
- `failures` — count failed runs since `--since DATE`.
- `cadence` — summarize platform cadences and latest `rust-migration` Quick push.

`ci.py` tries a read 3x (8x in a command that waits) on HTTP 502/503/504, a transient 401 or a dropped connection; writes never auto-retry. Routine PRs do not request `--profile full` (use `Full` only for workflow bootstrap or diagnosing a failed Full); if a `full` request exists and fails, it blocks `enqueue`.

## Merge queue

`rust-migration merge queue`: `MERGE`, 90-min timeout, max 5 entries, `ALLGREEN`. Required checks: `Commit checker`, `Script missing mode enforcement`, `Unused strings`, `Quick validation`, `Full validation`.

- PR heads get placeholder `Full validation` (`Full runs in the merge queue`) unless touching `.github/workflows/` (stays pending for bootstrap Full; [CI admin](root-workflow.md#ci-administration)).
- `ci-invalidate.yml` runs on `workflow_run` or dispatch (`pull_request_target` blocked on public repos, #1117). Manual dispatch: `gh workflow run ci-invalidate.yml --ref rust-migration -f pr=N`.

### Carried validation

If a commit's non-docs tree matches one that passed Full (and contains base; workflow PRs never carry in queue mode), the result carries. Carries wait up to 45 min, so queue timeout must exceed 45 min plus Full.

### Stacked PRs

A group whose PR contains commits of another unmerged PR waits, in the growth step of `Cleanup gates` on a free runner, until the group it was built on is on `rust-migration`, and fails if the queue drops that group ([stacking](workflow.md#integration), `tools/stacked_base.py`). `ALLGREEN` does not ensure this: without the lower PR the upper one's rebuilt group has the same tree, and would carry the earlier result.

- The two groups cannot block each other: GitHub merges a green lower entry while the one behind it is still pending. #1360 merged at 00:51:58 on 2026-12-24 while the run of #1343, built on it, went on until 01:04:36; #1328 and #1330, #1331 and #1334, #1334 and #1335, and #1317 and #1318 show the same.
- A GitHub read that fails is retried and then fails the step. The wait ends after 75 minutes, inside the queue's 90, naming the PR it waited for.
- The wait lasts until the lower PR lands, which the queue makes the upper one wait for anyway. Two PRs queued together hold the free runner for about 13 minutes.

## Protected pushes

- [Docs-only](workflow.md#change-types) pushes skip builds; Quick runs.
- Pushes whose non-docs tree passed Full only refresh caches. With `CI_QUEUE_SAVES_CACHES`, the queue saves native/Windows caches under the group commit and confirms each save with a named step that `ci-policy.yml` reads, so a push of that commit starts no paid runner. A save it did not confirm is looked up on the paid runner and rebuilt if absent. Free runners always refresh.

## Runners and variables

Paid Blacksmith ownership/spend: [ADR 0008](adr/0008-paid-ci-cost-needs-approval.md). Live values: `gh variable list`.

| Variable | Selects | Unset fallback |
| --- | --- | --- |
| `CI_LINUX_HEAVY` | Native build / platform ref | `ubuntu-24.04` |
| `CI_LINUX_SIMULATION` | Simulation shards. Free since merge 265 to cut spend (#896). A trial on 2026-11-11 was undone the same day after network hangs in 3 of 11 free runs against 3 of 75 paid; since merge 265 `content-protocol` has missed in 2 of 28 inventories (#693, prevented in the fixture by #1340). If it still misses, tell the user and offer the paid runner | `ubuntu-24.04` |
| `CI_LINUX_COMPARISONS` | Component comparisons | `ubuntu-24.04` |
| `CI_LINUX_PLATFORM` | Linux Clang | `ubuntu-24.04` |
| `CI_WINDOWS_HEAVY` | Windows | `windows-2022` |
| `CI_MERGE_QUEUE` | [Merge queue](#merge-queue) (with ruleset) | off |
| `CI_QUEUE_SAVES_CACHES` | Queue saves paid caches (needs unscoped cache) | rebuild on push |
| `CI_ON_DEMAND` | Skip heavy jobs on PR push / `ci:full` | heavy jobs on push |

Spend/profiles: `blacksmith usage`, `blacksmith jobs ...`. Host CLI is read-only; ask the user for nothing, never copy `~/.blacksmith/credentials`.

## Caches

- `ci-cache.yml` caps free GitHub cache at 8 GiB (of 10 GiB). Blacksmith uses a separate 25 GB LRU cache (7-day eviction, free; `blacksmith cache list`).
- `CI_QUEUE_SAVES_CACHES` requires Blacksmith branch-scoping disabled in the dashboard (user-only; currently off).
- Paid native jobs cache `apt-get` downloads beside apt; `tools/apt_archives.py` admits only archives matching index SHA-256.
- Requested dispatches share `rust-migration`'s cache-write scope with pushes; isolate candidate writes before accepting outside PRs.
