# CI

Requesting and reading CI runs, and what costs money. Local builds and checks are in [migration tools](rust-migration.md); the cadence and bootstrap procedure are in [CI administration](root-workflow.md#ci-administration).

## Workflows

| File | Role |
| --- | --- |
| `ci-quick.yml` | Quick: three parallel jobs, `Rust checks` (the Cargo checks, Clippy ratchet, additive feature check, third-party notices and Cargo-gated dependency audit), `Python checks` (Ruff, ty and the `tools/test-*.py` regression checks) and `Cleanup gates` (the other [cleanup gates](rust-migration.md#quick-cleanup-checks), workspace hygiene and the commit checker), then `Quick validation`, which needs the three and fails unless each succeeded. Until it reports, `ci.py` reads the head's unfinished Quick run as running. |
| `ci-request.yml` | Requested runs and the merge queue; publishes `Full validation` and `Validated tree`. |
| `rust-migration.yml` | Native build, component comparisons and simulation shards. |
| `ci-build.yml` | Platform builds, `Rust tests (32-bit)`, annotation checks and the platform comparison. |
| `ci-policy.yml`, `ci-invalidate.yml` | Whether a push needs heavy jobs; setting or carrying `Full validation` on PR pushes. `ci-invalidate.yml` starts when a PR push requests a Quick run (`workflow_run`), or by dispatch; GitHub blocks `pull_request_target` on public repositories (#1117). |

## Jobs and profiles

Full is the merge gate; its builds are set by [ADR 0018](adr/0018-builds-before-every-merge.md). The job conditions in `ci-build.yml` and `ci-request.yml` are the source for this table.

| Job | `rust` | `native` | `platform` | `full` and merge queue | Cadence dispatch |
| --- | --- | --- | --- | --- | --- |
| Quick | yes | yes | yes | yes | no |
| Cargo checks job | yes | no | no | no | no |
| Native comparisons and simulation | no | yes | no | yes | no |
| Linux GCC SDL2 | no | yes | yes | yes | no |
| Linux Clang | no | yes | yes | yes | yes |
| Linux GCC Dedicated | no | no | yes | yes | yes |
| `Rust tests (32-bit)` | no | yes | yes | yes | yes |
| Emscripten | no | no | yes | yes | no |
| Windows x64 | no | no | yes | yes | yes |
| macOS arm64 Debug and Release | no | no | yes | no | yes |
| Platform comparison | no | no | no | no | yes |
| Annotation checks | no | yes | yes | yes | yes |

- No job builds or tests 32-bit Windows ([ADR 0044](adr/0044-supported-targets-no-releases.md)). `Rust tests (32-bit)` runs the workspace tests for `i686-unknown-linux-gnu`; it builds no game. macOS is deferred until after the rewrite ([ADR 0044](adr/0044-supported-targets-no-releases.md)); retiring its remaining workflow jobs and catch-up script is tracked for the follow-up CI cleanup PR.
- The cadence dispatch is `gh workflow run ci-build.yml --ref rust-migration`.
- `ci-macos-catchup.yml` runs at 22:17, 02:17 and 06:17 UTC, outside the hours when GitHub's free macOS arm64 runners take few jobs ([#1134](https://github.com/fetch-laboratories/openttd-rust/issues/1134)). When `ci.py cadence` reads the newest cadence as `unbuilt`, a job holding only `actions: write` reruns those macOS jobs, with the annotation checks and completion that depend on them, on the same free runners, provided the run is still at the attempt that was judged. One job is rerun by its ID; two or more in one request for the run's failed jobs, which at that attempt are those jobs and their dependents, since GitHub refuses a second rerun while the first runs.
- The annotation checks run `tools/annotation_check.py` from the workflow's own commit. It counts every annotation in the run except `.github` warnings and notices, skips the annotation checks' own jobs, and tries a failed GitHub read again; `--run RUN` reads any run from a checkout.
- `Full validation` is published only after every selected job succeeds.
- Keep a warm-cache Full within about 15 minutes, because every merge waits on it: add parallel jobs or shards, not steps on one job's critical path.
- A draft PR runs no Quick until it is marked ready or a profile is requested.
- A PR whose merge commit changes only Quick's checker scripts, the Clippy and Ruff debt files, `migration/lints/clippy.toml` and [docs-only](workflow.md#change-types) files runs Quick alone in Full.

## Requesting CI

| Command | Purpose |
| --- | --- |
| `python3 tools/ci.py request PR --profile native --wait` | Request a run for the PR's current head and wait for it, started as one background job; also `rust`, `platform` or `full`. `--head SHA` refuses another head, after waiting up to 300 seconds for a push to show. Without `--head`, in the PR's own checkout (`origin` is the PR's head repository and the branch, or its upstream, is the PR's head branch) the head is that checkout's `HEAD`, taken the same way, and a checkout whose `origin/BRANCH` is not at `HEAD` is refused at once; elsewhere it is the head GitHub shows. The request waits up to 300 seconds for GitHub's mergeability. Once a `native` run has passed on the PR's commits, another is refused unless `--diagnose RUN` names the failed Full it diagnoses ([checks](workflow.md#checks)); the request is logged. |
| `python3 tools/ci.py wait PR` | Resume waiting on the newest request at the PR's head (or a request file); with requests for several profiles it follows the newest and prints `--profile` for the others. Exit 2 means still running at the timeout (default 5,400 seconds), not failed; it prints the command to resume. |
| `python3 tools/ci.py wait --run RUN [--complete]` | Wait on any run with no request record, such as a cadence run or a rerun. An `/attempts/N` URL pins that attempt; otherwise the latest attempt at the start is pinned. A bare number after `wait` is still a PR. |
| `--complete` (with `wait` or `request --wait`) | Report failed jobs as they appear and exit only when the run completes, 1 with every failed job and the `gh run rerun --failed` command. Without it a wait exits on the first failed job. |
| `python3 tools/ci.py ready PR --wait` | Mark a draft PR ready, then wait for `Quick validation` at its head: exit 0 passed, 1 failed with the log summary, 2 at the timeout. `wait PR --quick` resumes it, or waits for an already ready PR's Quick; a skipped Quick alone is no verdict. With no Quick run or only a skipped one, a PR that conflicts with `rust-migration` exits 1 at once naming the base update, since GitHub starts no Quick run for it. |
| `python3 tools/ci.py log RUN` | Read a failed run: each failed job's failing step, error lines and tail, while other jobs still run. Takes a run or job URL, a request file or `--pr N`; `--grep RE`, `--job NAME`, `--full`. Logs are cached under `.local/ci-logs/`; `wait` and `queue-wait` print the same summary on failure. |
| `python3 tools/ci.py state PR` | Read a PR's state in one call: head, mergeability, Quick and the newest requested run per profile at head, the run `enqueue` reads when it is on an earlier commit (with how many commits the head is past it), queue position, review reports (agent, disposition, reviewed SHA) and what `enqueue`'s current checks say; `--json` for scripts. `status PR` is the same; `status REQUEST.json` prints a request's state once. |
| `python3 tools/ci.py ready PR` | Mark a draft PR ready once a preflight stamp covers its head. A head with no `Full validation` status gets one first, as `enqueue` gets it; when none comes, `ready` says why and marks the PR anyway. |
| `python3 tools/ci.py report PR --agent PATH --body-file FILE` | Post a review report from a file, or replace the one this agent posted, after reading it again; `--issue N` for a plan review, `--show` prints it. It refuses, before writing, a body without its opening header, with other than one attribution line for `--agent` outside fenced blocks and quotations, or without a closing disposition, and a report signed with, or run under Claude Code on, a model or effort off the review row of the [role table](team.md#roles-and-models) (ADR 0011). |
| `python3 tools/ci.py reviewer PR KIND` | Print the `delegate_task` call for a PR's next reviewer: the review row's model, provider and effort, worktree isolation and the fixed message ([starting reviewers](implementer-brief.md#starting-reviewers)). It counts the PR's reports and the starts it printed in this checkout, under a lock; a report off the review row or with no disposition counts for nothing. It refuses a second whole-PR review of a kind, a re-check beyond the closure check that follows one with findings ([ADR 0056](adr/0056-a-re-check-with-findings-gets-one-closure-check.md)), a re-check before every first-stage report the PR's shape needs (porting too when it changes `src/` or `rust/`), a closure check before its re-check's report, and a `records` review, new or printed again, while a re-check it printed has no report, since the re-check or closure check accepts the pending records. For a third scoped review that is not a base update's it prints the line to send root, and `--root approve --root-answer TEXT` passes root's approval. `--again [NAME]` prints a start's call again after a failed dispatch, `--release NAME` frees a start that ended with no report, and `--check` prints the counts and the reviews started past the limits, and starts nothing. |
| `python3 tools/ci.py acceptances PR [--head SHA]` | Print every cleanup record (growth, lint or suppression, including changed `unsafe_code` items) at the PR's head that still lacks a reviewer's acceptance, using the same check as `enqueue`; `--head` refuses when GitHub's head differs, and exits 0 whether empty or not. |
| `python3 tools/ci.py enqueue PR` | Queue a PR ([integration](workflow.md#integration)). It needs `Quick validation` green at the head and the PR's newest requested or bootstrap run, on any of its own commits, green; a `platform` run that failed only for want of a macOS runner is passed over ([CI administration](root-workflow.md#ci-administration)); a PR that changes `.github/workflows/` needs that run, and a green bootstrap Full, at the head. It refuses, naming each one, while a cleanup record lacks its acceptance, and refuses a PR that conflicts with `rust-migration` before any write. A head with no `Full validation` status gets one before the PR queues: `enqueue` dispatches `ci-invalidate.yml` and waits up to 300 seconds for it, and refuses with the reason when none comes. |
| `python3 tools/ci.py queue-wait PR` | Wait, as a background job, until a queued PR merges or leaves the queue. A PR armed for auto-merge, out of the queue and conflicting with `rust-migration` exits 1 on the first read with auto-merge disarmed, naming the base update and `enqueue` as the next actions; if the disarm fails, it prints the `gh pr merge PR --disable-auto` command to run, and if the PR has entered the queue meanwhile it waits on. |
| `python3 tools/ci.py failures --since DATE` | Count failed runs. |
| `python3 tools/ci.py cadence` | Read each platform cadence back to the newest that passed, at its latest attempt: `running`, `passed`, `unbuilt` (it failed only because macOS jobs got no hosted runner: no merge stop, and `ci-macos-catchup.yml` reruns the newest), `stale` (unbuilt and older than six days, past the platform reference's retention) or `red`, with the failed jobs. A macOS job a partial rerun carried into the attempt without running it reads as the job of its name in the attempt before. It then names the newest completed push run of `Quick validation` on `rust-migration` when that did not pass; exit 1 when a cadence is `red` or that Quick failed. `--json` prints the cadences alone and exits 0; `--output FILE` appends the run, attempt and job IDs the catch-up reruns. |

- Reads through `ci.py` (REST GETs, variable lists, the queue-state query) are tried three times on HTTP 502, 503 or 504, and on the `Bad credentials (HTTP 401)` GitHub sometimes gives a healthy login. A dispatch, rerun, variable change or comment is not repeated; `enqueue` reads the queue after a failed merge call and tries once more only when the PR is not queued.

- Which profile to request, and when, is in [checks](workflow.md#checks).
- `request --profile full` is an optional pre-check; the queue's Full is the merge gate. A failing pre-check holds the PR out of the queue until a newer requested run on its commits passes.

## Merge queue

Every merge goes through GitHub's merge queue ([ADR 0019](adr/0019-merge-queue.md)).

| Setting | Value |
| --- | --- |
| Required checks on `rust-migration` | `Commit checker`, `Script missing mode enforcement`, `Unused strings`, `Quick validation`, `Full validation` |
| Queue ruleset | `rust-migration merge queue`: merge method `MERGE`, check timeout 90 minutes, at most 5 entries, grouping `ALLGREEN` |

- A pushed PR head's `Full validation` is set successful with the description `Full runs in the merge queue`, a placeholder so the PR can enter the queue; it is not a run.
- A PR that adds, changes, renames or deletes a file under `.github/workflows/` stays pending: it needs a reviewed bootstrap Full first ([CI administration](root-workflow.md#ci-administration)).
- The queue runs Full on the group commit (base, the PRs ahead and this PR) and merges it.
- A head that already has a `Full validation` status keeps it; only a request's `PR head changed` failure and the invalidator's own pending placeholder (`Request full CI for this PR head before merge`) are replaced. A head that started no Quick run gets no status by itself: one pushed before #1117 merged, one pushed while the PR had a merge conflict, one whose commit says `[skip ci]`, or one pushed while `CI_ON_DEMAND` was unset. Rerunning Quick does not help. `ready` and `enqueue` dispatch the status themselves and wait for it; elsewhere, and inside a bootstrap window once it ends, dispatch it by hand: `gh workflow run ci-invalidate.yml --ref rust-migration -f pr=N`.

### Carried validation

When a new commit's tree, outside docs-only files, matches one that already passed Full, the result is copied instead of run again: on a PR push within seconds, provided the new head contains the current base, and in a rebuilt merge group from the earlier group run of the same PR head. On a PR push the earlier head is the branch's newest other head that ran Quick. In merge-queue mode a PR that changes workflow definitions does not carry: it stays pending for its bootstrap Full. A carry waits up to 45 minutes for that earlier run, so the queue's check timeout must exceed 45 minutes plus a Full.

## Protected pushes

- A [docs-only](workflow.md#change-types) push starts no build; Quick still runs.
- A push whose tree outside docs-only files already passed Full only refreshes compiler caches; any other push runs the heavy jobs.
- With `CI_QUEUE_SAVES_CACHES`, the queue's run saves the native build's and Windows x64's compiler caches under the group commit it tests, which is the commit the queue then pushes. With the variable set, that push refreshes neither once it finds the entry itself: the native build's own restore must hit this commit's key for its compilers, and a lookup job must find the key `ci-windows.yml` saves for its runner image before the Windows job starts. When an entry is not there, a failed or evicted save included, the push refreshes it as before. The free-runner builds refresh their caches on every such push.

## Runners and variables

Paid Blacksmith runner ownership and spend approval are in [ADR 0008](adr/0008-paid-ci-cost-needs-approval.md). The repository is public, so GitHub-hosted minutes are free and Blacksmith buys speed only.

| Variable | Selects | Current value | When unset |
| --- | --- | --- | --- |
| `CI_LINUX_HEAVY` | Native build and platform-reference runner | `blacksmith-8vcpu-ubuntu-2404` | `ubuntu-24.04` |
| `CI_LINUX_SIMULATION` | Simulation shard runner | `blacksmith-4vcpu-ubuntu-2404` | `ubuntu-24.04` |
| `CI_LINUX_COMPARISONS` | Component comparison runner | unset | `ubuntu-24.04` |
| `CI_LINUX_PLATFORM` | Linux Clang runner | unset | `ubuntu-24.04` |
| `CI_WINDOWS_HEAVY` | Windows runner | `blacksmith-4vcpu-windows-2025` | `windows-2022` |
| `CI_MACOS_HEAVY` | macOS runner | unset, and stays unset: no macOS job runs on a paid runner ([ADR 0008](adr/0008-paid-ci-cost-needs-approval.md)) | `macos-latest` |
| `CI_MERGE_QUEUE` | [Merge-queue](#merge-queue) behaviour; set it together with the ruleset | `true` | queue behaviour off |
| `CI_QUEUE_SAVES_CACHES` | Whether the queue's run saves the paid jobs' compiler caches, so the push of its commit rebuilds nothing ([protected pushes](#protected-pushes)) | `true`; it needs Blacksmith's cache shared across branches ([caches](#caches)) | every such push rebuilds on the paid runners to save them |
| `CI_ON_DEMAND` | Requested CI: PR pushes skip automatic heavy jobs and `ci:full` label requests are refused | `true` | every PR push runs the heavy jobs |
| `MIGRATION_CCACHE` | Nothing: no workflow or tool reads it | `true` | no effect |

- Values read from `gh variable list`; check it before relying on a value.
- Read spend with `blacksmith usage` and profile runner sizes with `blacksmith jobs list|steps|stats`, `jobs aggregate` and `jobs diagnose rightsize`. On this host the CLI is logged in as the user: use it as it is, for reads only, and ask the user for nothing. Never copy `~/.blacksmith/credentials` to another machine; an agent that runs elsewhere needs an org token, which only an org admin can mint (`blacksmith org-token create`).

## Caches

- `ci-cache.yml` bounds total cache use to 8 GiB under GitHub's 10 GiB limit. That is the free runners' cache. A Blacksmith runner's cache actions read and write Blacksmith's own cache instead: 25 GB a repository, least recently used entries evicted after seven days, at no charge. `blacksmith cache list` shows its entries and their scope.
- Blacksmith scopes each cache entry to the branch that saved it, as GitHub does, so a queue run's entry is invisible to the push that follows it. `CI_QUEUE_SAVES_CACHES` works only with that scoping turned off, in the settings page of Blacksmith's dashboard, which only the user can change; it is off. While an entry is not found, the covered push pays for the Windows lookup and then refreshes as before.
- The paid native jobs keep the packages `apt-get` downloads in that cache (`package-cache` of the `native-environment` action). apt itself uses a kept archive of the expected name and size without reading its hash, so the cache is restored beside apt's directory, and `tools/apt_archives.py`, which apt runs after every `apt-get update`, moves in only the archives whose SHA-256 the authenticated index lists.
- Requested dispatches share the `rust-migration` ref's cache-write scope with protected pushes. That is accepted only while every PR comes from the fork's own agents; before the fork accepts outside PRs, enforce candidate cache-write separation by ref or service policy.

## Native validation

`rust-migration.yml` builds once, then runs the component comparisons and three simulation shards in parallel. Reports and failing saves are artifacts.

## Platform comparison

The cadence dispatch compares Windows x64 and macOS arm64 Release against Linux for a subset of saves (`tools/simulate.py platform`).
