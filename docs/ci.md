# CI

Requesting, reading, and funding CI. Local checks: [rust-migration.md](rust-migration.md); cadence/bootstrap: [root-workflow.md](root-workflow.md#ci-administration).

## Jobs and profiles

Full is the merge gate (`ci-build.yml` and `ci-request.yml` are authoritative).

| Job | `rust` | `native` | `platform` | `full`/queue | Cadence |
| --- | --- | --- | --- | --- | --- |
| Quick (`ci-quick.yml`) | yes | yes | yes | yes | no |
| Native comparisons & sim | no | yes | no | yes | no |
| Linux GCC SDL2 | no | yes | yes | yes | no |
| Linux Clang | no | yes | yes | yes | no |
| Linux GCC Dedicated | no | yes | yes | yes | no |
| `Rust tests (32-bit)` | no | yes | yes | yes | no |
| Windows x64 | no | yes (free runner) | yes | yes | yes |
| Platform comparison | no | no | no | no | yes |
| Annotation checks | no | yes | yes | yes | yes |

- Quick runs `Rust checks`, `Rust feature sets` (the powerset, on a free runner of its own, #1661), `Python checks`, `Cleanup gates`, then `Quick validation`. `rust-migration.yml` builds once, then runs comparisons and 7 sim shards; it leaves the Rust checks to Quick, which every profile runs. The `rust` profile is Quick alone.
- Cadence (`gh workflow run ci-build.yml --ref rust-migration`) also runs `tools/simulate.py platform` (Windows x64 Release vs Linux).
- `native` runs Windows x64 on GitHub's free `windows-2022` and saves its compiler cache to GitHub's cache, where `ci-cache.yml` keeps the newest; Full and the cadence run it on `CI_WINDOWS_HEAVY` (#1573). There the Rust checks leave out `openttd-gui`, whose tests compile the core a second time; the build still links it. On the free runner the Rust checks run in a second free job, `Rust checks`, beside the build (#1661); the paid runner keeps one job, which pays its setup once.
- Windows x64 builds the generators alone and tests CMake's refusals only when the merge changes the build rules, and on every cadence run (`Decide whether the build rules changed`, #1452). Adding, removing or moving bare file names in `src/CMakeLists.txt`, and GitHub's forms, change no rule (#1661). It checks the game's own link and console output every time.
- Linux GCC Dedicated also runs the Rust tests that only the `curl` feature builds, the one feature that gates tests no other Linux job runs (#1576).
- No 32-bit Windows; `Rust tests (32-bit)` runs `i686-unknown-linux-gnu` only; macOS is deferred ([ADR 0044](adr/0044-supported-targets-no-releases.md)).
- Keep warm-cache Full within ~15 min (parallelize, don't serialize).
- Drafts skip Quick until ready/requested. Quick-checker, debt, `clippy.toml`, and [docs-only](workflow.md#change-types) PRs run Quick alone in Full. `Full validation` publishes only when every selected job succeeds.

- Each workflow that checks out sets `GIT_HTTP_LOW_SPEED_*` and `RUSTUP_DOWNLOAD_TIMEOUT`, so a transfer that stands still fails after a minute and is retried (`actions/checkout` tries three times) instead of holding its job to the limit (#1528). A new workflow with a checkout needs them too; `tools/test-ci-workflows.py` checks.

## Requesting CI

Flags: `python3 tools/ci.py <cmd> --help`. Profile rules: [checks](workflow.md#checks).

Commands: `python3 tools/ci.py --help`. Exit 2 from a wait means still running.

A requested run takes its workflows from `rust-migration` and everything else, `.github/actions/` included, from GitHub's test merge, which GitHub keeps while the base moves. `request` (but for `rust`, which pays for nothing) refuses a merge whose base has other composite actions than `rust-migration`, or that lacks a Cargo feature its workflows name (#1568).

`ci.py` tries a read 3x (8x in a command that waits) on HTTP 502/503/504, a transient 401 or a dropped connection; writes never auto-retry. Routine PRs do not request `--profile full` (use `Full` only for workflow bootstrap or diagnosing a failed Full); if a `full` request exists and fails, it blocks `enqueue`.

## Merge queue

`rust-migration merge queue`: `MERGE`, 90-min timeout, max 5 entries, `ALLGREEN`. Required checks: `Quick validation`, `Full validation`.

- No setting batches the builds: GitHub starts a `merge_group` run for every queued PR. The merge limits (`min_entries_to_merge` and its wait) only group merges whose builds have passed, and `HEADGREEN` only lets a PR whose own group failed merge with a later one that passed ([GitHub](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/configuring-pull-request-merges/managing-a-merge-queue#managing-a-merge-queue), #1586). To pay for one Full, combine the branches ([batch PR](root-workflow.md#integration)).
- PR heads get placeholder `Full validation` (`Full runs in the merge queue`) unless touching `.github/workflows/` (stays pending for bootstrap Full; [CI admin](root-workflow.md#ci-administration)).
- `ci-invalidate.yml` runs on `workflow_run` or dispatch (`pull_request_target` blocked on public repos, #1117). Manual dispatch: `gh workflow run ci-invalidate.yml --ref rust-migration -f pr=N`.

### Carried validation

If a commit's non-docs tree matches one that passed Full (and contains base; workflow PRs never carry in queue mode), the result carries. Carries wait up to 45 min, so queue timeout must exceed 45 min plus Full.

### Stacked PRs

A group whose PR contains commits of another unmerged PR waits, in the growth step of `Cleanup gates` on a free runner, until the group it was built on is on `rust-migration`, and fails if the queue drops that group ([stacking](workflow.md#integration), `tools/stacked_base.py`). `ALLGREEN` does not ensure this: without the lower PR the upper one's rebuilt group has the same tree, and would carry the earlier result.

- A GitHub read that fails is retried and then fails the step. The wait ends after 75 minutes, inside the queue's 90, naming the PR it waited for.

## Protected pushes

- [Docs-only](workflow.md#change-types) pushes skip builds; Quick runs.
- Pushes whose non-docs tree passed Full only refresh caches. With `CI_QUEUE_SAVES_CACHES`, the queue saves native/Windows caches under the group commit and confirms each save with a named step that `ci-policy.yml` reads, so a push of that commit starts no paid runner. After a save it did not confirm, the paid job runs: native refreshes its caches unless it finds the entry, and Windows runs its cache-only build. Free runners always refresh.

## Runners and variables

Paid Blacksmith ownership/spend: [ADR 0008](adr/0008-paid-ci-cost-needs-approval.md). Live values: `gh variable list`.

| Variable | Selects | Unset fallback |
| --- | --- | --- |
| `CI_LINUX_HEAVY` | Native build / platform ref | `ubuntu-24.04` |
| `CI_LINUX_SIMULATION` | Simulation shards | `ubuntu-24.04` |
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
