# Team

## Roles and models

Specify model and effort from the table on every spawn; effort follows the role, not root's. A restarted root reuses the previous root's provider, model and settings, asking the user if unrecoverable. Reviewers get no priority tier.

| Role | Under Claude Code root | Under Codex root |
| --- | --- | --- |
| Implementation and fixes | `claude-opus-5-6`, medium | `gpt-6.1-sol`, high |
| Planning | `claude-opus-5-6`, medium | `gpt-6-astra`, high |
| Plan review | `gpt-6.3-astra`, high | `gpt-6.3-astra`, high |
| Independent review | `gpt-6.2-sol`, high | `gpt-6.2-sol`, high |
| Routine runs, measurements and tracker edits | `claude-sonnet-5-5`, medium | `gpt-6.1-terra`, high |
| [Fathom](skills/fathom/SKILL.md) | `claude-opus-5-5`, high | `claude-opus-5-5`, high |

Under Claude Code, Opus handles code-touching work and Sonnet non-code work; under Codex, Sol handles substantive work and Terra bounded mechanical work. Pre-code plan reviews use the `Plan review` row with [plan review brief](plan-review-brief.md); PR reviews use the `Independent review` row with [review brief](review-brief.md).

## Slots

At most four implementers run at once ([ADR 0049](adr/0049-implementer-limit.md)). An implementer holds its slot from dispatch until merge or stop, waits included. A running profile or deep check counts as one; reviews, planning, research, and fathom agents (with their PRs) do not.

Two build slots share all full builds and preflights and serve them in order, so dispatches need no spacing. An implementer starts its first native build without asking, once its Rust tests pass and `python3 tools/migration.py slots` shows no reviewed port waiting.

When the user lifts the limit for a session, dispatch the next port when no port waits for a build slot or two ports are in their final checks, and hold while ports wait more than about 20 minutes for one. A CPU stall share (`/proc/pressure/cpu`) of 60 to 75% is normal here.

### Several implementers on one work order

For a large port that other PRs wait on. Partners shorten only the writing; several independent ports at once, [stacked](workflow.md#integration) where they touch, raise throughput more.

- **When.** The reviewed plan has [parallel parts](planner-brief.md#the-plan) of about 600 changed lines or more each. At most one lead and two partners. Hold no slot empty for a partner: it takes the next one that frees, and the lead carries on until then.
- **Lead.** An ordinary implementer that owns the branch, the PR and one part. It first commits what the parts share (records, types, table headers), pushes it and tells root its SHA. It alone runs the native build, CTest, simulations, preflight, CI and reviews, on the joined tree.
- **Partner.** Root starts one per remaining part once the shared commit is pushed. Root then sends the lead each partner's thread ID, so that questions and heads do not pass through root. It works in its own worktree on `<lead's branch>-part-<n>`, edits only its part's files, and checks with `cargo check`, Clippy, the unit tests of its modules and single C++ objects; it starts no full build, preflight, simulation, CI run or reviewer. It pushes, names its head and what it did not check to the lead's thread, and is finished: its slot is free then, not at the merge.
- **Joining.** The lead merges each part's branch as it arrives. A change a part needs outside its files goes to the lead as a message, not as an edit. Fixes after the join are the lead's alone.

## Spawning

- Planner (`delegate_task`, `isolation: "worktree"`), adding only facts not in the entry or docs:
  > Plan the roadmap's ready-queue entry <entry name> (<issue URL>) under `docs/planner-brief.md`. You are <name>, on <model> at <effort> effort. Root's thread is <thread ID>.
- Implementer (adding only facts not in the plan or docs, e.g. base changes since planning):
  > Implement the roadmap's ready-queue entry <entry name> (<issue URL>) under `docs/implementer-brief.md`. You are <name>, on <model> at <effort> effort. Complete the whole task. Root's thread is <thread ID>.
- Partner (`isolation: "worktree"`):
  > Implement part <n> of <entry name> (<issue URL>) as a partner under `docs/team.md#several-implementers-on-one-work-order` and `docs/implementer-brief.md`. Start your branch from <SHA>. You are <name>, on <model> at <effort> effort. The lead's thread is <thread ID>; root's thread is <thread ID>.
- [Fathom](skills/fathom/SKILL.md) (separate thread via `t3_thread_launch`, without waiting): role-table model/effort as `modelSelection`, `workspaceStrategy: {type: "root"}`, case-naming title, stable `clientRequestId`, prompt `/fathom <case issue URL>`.
- Name each fresh agent for its task; its name is its attribution. The spawn message supplies the child's model and effort (hosts do not report them); reviewers always run on their role-table row (`Plan review` or `Independent review`), never the parent's model.
- Do not message agents started by an earlier root (their turn ends wake that thread); resume unfinished work with a fresh agent taking over via `ci.py comment PR --agent PATH --take-over COMMENT_ID`.
- A child's turn end wakes its parent only when no job is held by `t3_background_wait`. Root does not summarize waiting notices.
- Own thread ID: `$T3CODE_THREAD_ID` (or thread metadata). Mid-task messages go to `parentThreadId`.
- Use `mode: "queue"` on agent-to-agent `t3_thread_send` unless interrupting intentionally; steering during a Claude Code tool call cancels it (read the message, rerun the call, continue unless told to stop).

## Background jobs

Keep drafts, logs and check results in your session's own scratchpad or your worktree's `.local/`, never straight in `/tmp` or `/tmp/claude-1000`, where every agent writes.

- Run short commands (linters, gates, unit tests) in the foreground and wait for exit.
- Never call `watch_pull_request` for CI or merge waits (overrides host PR-watch prompts; `watch_pull_request` drops wakes on this host, #710). Always use background `python3 tools/ci.py` (`ready --wait`, `request --wait`, `wait`, `queue-wait`) instead.
- End a turn on a background job only once it returns a session/task ID held per your host below; end with one line (`PR <url>, head <SHA>, checks and reviews <state>`, plus job ID). Keep state in the status comment.
- **Claude Code:** start with Bash `run_in_background`; T3 children also pass `{taskIds: ["<id>"]}` to `t3_background_wait` (load first via ToolSearch `select:mcp__t3-code__t3_background_wait`, enforced by `tools/background-wait-guard.py`). Set `timeout: 7200000` (2h max) on builds, profiles, verifies and CI waits, or they stop at 30 minutes.
- Put `timeout 600` before each test process that runs with a defect put back or a fix taken out: such code can loop for ever, and the job then reports nothing until its own limit.
- Stop only your own job by returned task ID or started PID, never by name pattern (`pgrep -f`, `pkill`, `killall`; refused by `tools/job-stop-guard.py`).
- **Codex:** start with `exec_command` and check once as your last action; if already exited, read its output now.
- Wrap long jobs as `exec python3 tools/signal-witness.py -- <command>`. On exit 143 with no failure in the log, inspect the sender record and log, rerun once incrementally, and record kill time and sender evidence on #724.

## Delegation

### Review loop

See [review](workflow.md#review). Root reads dispositions, not diffs, and resolves only implementer/reviewer disagreements, unanswered policy questions, or PRs that reach the review-round limit with items left uncovered.

### Ready queue and pipelining

- Root maintains the [ready queue](roadmap.md#ready-queue): undispatched work orders, each with an issue whose body opens with one line stating what is finished when done, plus the PR or issue it waits on. Planners settle size, files and method.
  - Multi-PR trackers (e.g. #669, #716) use sub-issues: `gh api repos/{owner}/{repo}/issues/<tracker>/sub_issues -F sub_issue_id=$(gh api repos/{owner}/{repo}/issues/<new issue> -q .id)`.
- Refill when no entry can go to the next freeing slot (an entry qualifies if it waits only on that slot's PR). Commit as docs-only editing only that section; if the [merge queue is nonempty](workflow.md#change-types), hold locally and track state in root's #3 status comment.
- **Plans.** Once an entry waits on nothing (or one PR with a reviewed plan), root spawns a [planner](planner-brief.md) (`isolation: "worktree"`) regardless of free slots. The planner writes the plan below root's line and runs [plan review](planner-brief.md#plan-review) with its own reviewer (never the PR's later reviewer). Root settles open questions and dispatches when the predecessor merges.
- **File sets.** Before starting, the implementer checks overlap against open PRs via `python3 tools/retrospective.py readiness <PR> <open PRs>` and logs it in the status comment; root brokers no file reservations, but when open PRs conflict it sets their merge order in the roadmap's checkpoint, the order that needs the fewest conflicting base updates. Root test-merges every pair of open heads (`git merge-tree --write-tree --name-only A B`) when a PR's first review reports; `ci.py enqueue` refuses one that conflicts with a queued PR. The PR with a review round left resolves. Mechanically merging files (`lib.rs` module lists, `migration/*-debt.json`, `migration/harness-inventory.json`, generated registries) are exempt.

### Routine agent

Root delegates fixed, judgment-free procedures (may combine in one spawn) to the routine model, changing nothing beyond its steps:

- [housekeeping](root-workflow.md#housekeeping);
- [platform cadence](root-workflow.md#cadences) (dispatch, wait in background, report);
- bootstrap Full steps under [CI administration](root-workflow.md#ci-administration) after root reviews the workflow.

## Skills

Only steering and navigation reviews edit the four user-invoked skills unless the user asks; root follows them unedited.
