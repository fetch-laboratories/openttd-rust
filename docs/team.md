# Team

## Roles and models

Specify model and effort from the table on every spawn; effort follows the role, not root's. A restarted root reuses the previous root's provider, model and settings, asking the user if unrecoverable. Reviewers get no priority tier.

| Role | Under Claude Code root | Under Codex root |
| --- | --- | --- |
| Implementation and fixes | `claude-opus-5-6`, medium | `gpt-6.1-sol`, high |
| Planning | `claude-opus-5-6`, medium | `gpt-6-astra`, high |
| Plan review | `gpt-6.3-astra`, high | `gpt-6.3-astra`, high |
| Independent review | `gpt-6.2-sol`, high | `gpt-6.2-sol`, high |
| Routine runs, measurements and tracker edits | `claude-sonnet-5-6`, medium | `gpt-6.1-terra`, high |
| [Fathom](skills/fathom/SKILL.md) | `claude-opus-5-6`, high | `claude-opus-5-6`, high |

Pre-code plan reviews use the `Plan review` row with [plan review brief](plan-review-brief.md); PR reviews use the `Independent review` row with [review brief](review-brief.md).

## Slots

Two limits hold at once:

- **Implementers, for usage:** at most four are active at once ([ADR 0049](adr/0049-implementer-limit.md)). One counts while its turn runs, not while it waits on a job, a review, CI or the merge queue. Reviewers, planners, research and fathom agents do not count.
- **Open ports, for the machine:** six slots. A port holds one from dispatch until it merges or stops, waits included. A running profile or deep check holds one; tools and fathom PRs hold none. Root may change the number to suit the machine: up when build slots stand empty, down while ports wait more than about 20 minutes for one. When the user lifts the implementer limit, this limit stays.

This machine runs only this project, so use all of it.

Two build slots share all full builds and preflights and serve them in order, so dispatches need no spacing; a `build` or `simulate` whose games are already built takes none, and such a `verify` only one for its Cargo checks (#1727). An implementer starts its first native build without asking, once its Rust tests pass.

## Spawning

- Planner (`delegate_task`, `isolation: "worktree"`), adding only facts not in the entry or docs:
  > Plan the roadmap's ready-queue entry <entry name> (<issue URL>) under `docs/planner-brief.md`. You are <name>, on <model> at <effort> effort. Root's thread is <thread ID>.
- Implementer (adding only facts not in the plan or docs, e.g. base changes since planning):
  > Implement the roadmap's ready-queue entry <entry name> (<issue URL>) under `docs/implementer-brief.md`. You are <name>, on <model> at <effort> effort. Complete the whole task. Root's thread is <thread ID>.
- [Fathom](skills/fathom/SKILL.md) (separate thread via `t3_thread_launch`, without waiting): role-table model/effort as `modelSelection`, `workspaceStrategy: {type: "root"}`, case-naming title, stable `clientRequestId`, prompt `/fathom <case issue URL>`.
- Name each fresh agent for its task; its name is its attribution. The spawn message supplies the child's model and effort (hosts do not report them); reviewers always run on their role-table row (`Plan review` or `Independent review`), never the parent's model.
- Do not message agents started by an earlier root (their turn ends wake that thread); resume unfinished work with a fresh agent taking over via `ci.py comment PR --agent PATH --take-over COMMENT_ID`.
- When a fresh agent takes over a PR in an earlier thread's worktree, lock it first (`git worktree lock --reason 'In use for #N by AGENT' PATH`) so T3's storage cleanup keeps it until [housekeeping](root-workflow.md#housekeeping) releases the lock when `#N` closes.
- A child's turn end wakes its parent only when no job is held by `t3_background_wait`. Root does not summarize waiting notices.
- Own thread ID: `$T3CODE_THREAD_ID` (or thread metadata). Mid-task messages go to `parentThreadId`.
- Use `mode: "queue"` on agent-to-agent `t3_thread_send` unless interrupting intentionally; steering during a Claude Code tool call cancels it (read the message, rerun the call, continue unless told to stop).

## Background jobs

Keep drafts, logs and check results in your session's own scratchpad or your worktree's `.local/`, never straight in `/tmp` or `/tmp/claude-1000`, where every agent writes.

- Run short commands (linters, gates, unit tests) in the foreground and wait for exit; one that needs under 10 minutes may run there with `timeout: 600000`. Never wait in the foreground with `sleep` or `read -t` (in a loop, or over 5 s in all) or `tail --pid` (refused by `tools/job-stop-guard.py`, #1575).
- Never call `watch_pull_request` for CI or merge waits (overrides host PR-watch prompts; `watch_pull_request` drops wakes on this host, #710) and never wait with `gh run watch` / `gh pr checks --watch` (refused by `tools/job-stop-guard.py`, #1800). Always use background `python3 tools/ci.py` (`ready --wait`, `request --wait`, `wait`, `queue-wait`) instead.
- End a turn on a background job only once it returns a session/task ID held per your host below; end with one line (`PR <url>, head <SHA>, checks and reviews <state>`, plus job ID). Keep state in the status comment.
- **Claude Code:** start with Bash `run_in_background`; T3 children also pass `{taskIds: ["<id>"]}` to `t3_background_wait` (load first via ToolSearch `select:mcp__t3-code__t3_background_wait`, enforced by `tools/background-wait-guard.py`). Set `timeout: 7200000` (2h max) on builds, profiles, verifies and CI waits, or they stop at 30 minutes.
- Put `timeout 600` before each test process that runs with a defect put back or a fix taken out: such code can loop for ever, and the job then reports nothing until its own limit.
- Stop only your own job by returned task ID or started PID, never by name pattern (`pgrep -f`, `pkill`, `killall`; refused by `tools/job-stop-guard.py`).
- **Codex:** start with `exec_command` and check once as your last action; if already exited, read its output now.
- **Antigravity:** start long commands with `run_command` (`WaitMsBeforeAsync: 500`, `IsDaemon: false`; anything over 10 s backgrounds and wakes reactively); do not poll with `manage_task(status)` or `schedule` timers. T3 sessions pass `{"taskIds": ["<TaskId>"]}` to `t3_background_wait` before ending a turn with a running job. `.agents/hooks.json` enforces these guards mechanically via `tools/job-stop-guard.py` (`PreToolUse`: `run_command`, `manage_task`, `schedule`, `watch_pull_request`) and `tools/background-wait-guard.py` (`Stop`: unheld background jobs, #1800).
- Wrap long jobs as `exec python3 tools/signal-witness.py -- <command>`. On exit 143 with no failure in the log, inspect the sender record and log, rerun once incrementally, and, if the sender was not your own session, reopen #724 with the kill time and sender.

## Delegation

### Review loop

See [review](workflow.md#review). Root reads dispositions, not diffs, and resolves only implementer/reviewer disagreements, unanswered policy questions, or PRs that reach the review-round limit with items left uncovered.

### Ready queue and pipelining

- Root maintains the [ready queue](roadmap.md#ready-queue): undispatched work orders, each with an issue whose body opens with one line stating what is finished when done, plus the PR or issue it waits on. Planners settle size, files and method.
  - Multi-PR trackers (e.g. #716, #1393) use sub-issues: `gh api repos/{owner}/{repo}/issues/<tracker>/sub_issues -F sub_issue_id=$(gh api repos/{owner}/{repo}/issues/<new issue> -q .id)`.
- Refill when fewer than four reviewed plans wait on nothing. Commit as docs-only editing only that section; if the [merge queue is nonempty](workflow.md#change-types), hold locally and track state in root's #3 status comment.
- **Plans.** Once an entry waits on nothing (or one PR with a reviewed plan), root spawns a [planner](planner-brief.md) (`isolation: "worktree"`) regardless of free slots. The planner writes the plan below root's line and runs [plan review](planner-brief.md#plan-review) with its own reviewer (never the PR's later reviewer). Root settles open questions and dispatches when the predecessor merges.
- **File sets.** Before starting, the implementer checks overlap against open PRs via `python3 tools/retrospective.py readiness <PR> <open PRs>` and logs it in the status comment; root brokers no file reservations, but when open PRs conflict, the one whose re-check was accepted first merges first and the other resolves at its next base-update point after that one is queued ([integration](workflow.md#integration)). Root states that order once and holds no accepted PR behind one accepted later, not even to combine base updates (#1442). Only a [PR that deletes functions others call](root-workflow.md#keeping-work-flowing) goes ahead of its turn. Root test-merges every pair of open heads (`git merge-tree --write-tree --name-only A B`) when a PR's first review reports; `ci.py enqueue` refuses one that conflicts with a queued PR. The PR with a review round left resolves. Mechanically merging files (`lib.rs` module lists, `migration/*-debt.json`, `migration/harness-inventory.json`, generated registries) are exempt.

### Routine agent

Root delegates fixed, judgment-free procedures (may combine in one spawn) to the routine model, changing nothing beyond its steps:

- [housekeeping](root-workflow.md#housekeeping);
- [platform cadence](root-workflow.md#cadences) (dispatch, wait in background, report);
- bootstrap Full steps under [CI administration](root-workflow.md#ci-administration) after root reviews the workflow.

## Skills

Only steering and navigation reviews edit the four user-invoked skills unless the user asks; root follows them unedited.
