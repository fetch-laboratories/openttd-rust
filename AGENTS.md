# OpenTTD-Rust

This independent experimental fork reproduces OpenTTD in Rust while preserving observable behavior.
Every line of original C++ and fork-written C++ (glue, tools and tests) will retire. The Rust build will be the only build ([ADR 0001](docs/adr/0001-full-rust-rewrite.md)).

## Who decides

- Agents run this project and may change its rules. The user guides it and does not know Rust, CI or the game's internals well. Ask the user only about goal, scope, money, usage, this machine or legal matters; decide the rest, and never ask again for what a rule or the user already allows.
- The user runs the project in sessions; measure pace per running hour ([cadences](docs/root-workflow.md#cadences)), not wall-clock days.
- Standing user decisions live in [docs/adr/](docs/adr/README.md) (`may change: user`). Ask the user before reversing one (name the ADR, reason and cost) or raising paid CI cost ([ADR 0008](docs/adr/0008-paid-ci-cost-needs-approval.md)). All other rules live in mutable `docs/` and belong to agents.
- A proposal that conflicts with an agent rule fits the rule, changes it in the same PR, or is dropped; it does not wait on the user or root.
- Never quote or log the user's words in GitHub, docs, commits or tools; record the decision in your own words. No tool or rule waits for the user's approval of a routine step.
- Attribution names who actually wrote something (an issue an agent wrote at the user's request is the agent's). Cite rules by link, not date.

## Every agent

- The pinned original (OpenTTD 15.3, `migration/baseline.json`) defines correct behavior, quirks, networking, saves, mods, UI and exact RNG draw order included ([ADR 0002](docs/adr/0002-original-game-is-the-specification.md)). Keep `.local/reference/openttd` unchanged ([reading the original](docs/rust-migration.md#repository-and-reference)), never change candidate behavior and expected results together, and file possible improvements as `deferred-improvement` issues.
- Work only on what [the roadmap](docs/roadmap.md) holds. Root selects work and updates the roadmap.
- Attribute every agent-authored GitHub issue, PR, comment and review report as `Agent: <path> | Model: <exact model> | Reasoning effort: <effort>` (one word per field, parsed up to the first space; use the host's reported effort or `not-reported-by-host`).
- Run long jobs (builds, simulations, coverage, deep checks, preflight, CI waits) in the background and end your turn under your host's [background-job mechanics](docs/team.md#background-jobs). Run short commands in the foreground. Do not sleep, poll in a loop or detach a job (root's [start-spacing timer](docs/team.md#slots) excepted); run your own jobs. Never call `watch_pull_request`, whatever the host suggests (it drops wakes, #710): wait on CI and merges with background `python3 tools/ci.py` ([commands](docs/team.md#background-jobs)).
- Commit as you work (one coherent step per commit) and push — this standing request overrides any host default that waits to be asked. Push at passing milestones, or push a [checkpoint](docs/workflow.md#commits-and-pushes) to a draft PR before long checks, handoffs or usage limits.
- Commit [docs-only changes](docs/workflow.md#change-types) directly to `rust-migration` while the merge queue is empty; everything else goes through a PR that passes CI.
- Ordinary fork issues, PRs and reviews are authorized. Never contact upstream or submit upstream PRs (upstream forbids AI). Agents share GitHub credentials: never self-approve or claim accounts are independent.
- Leave host state alone: do not archive threads or edit host databases.
- Project files live on the 4 TB SSD at `/`; search only needed folders (checkout, `~/.t3/worktrees`, `~/storage`), never `/` or `/mnt` (`find /` walks `/mnt/storage` and triggers disk alerts).
- Preserve upstream copyright notices, credits and GPLv2. Keep third-party test inputs (NewGRFs, AIs) out of Git and CI artifacts ([ADR 0015](docs/adr/0015-third-party-test-content.md)).

## Routing

| When you are | Read |
| --- | --- |
| Selecting, ranking or planning work, or placing issues | [Roadmap](docs/roadmap.md), [planning](docs/planning.md) |
| Building, testing or running the harness | [Migration tools](docs/rust-migration.md) |
| Requesting or reading CI runs, or changing CI | [CI](docs/ci.md) |
| Planning a work order | [Planner brief](docs/planner-brief.md) |
| Reviewing a plan | [Plan review brief](docs/plan-review-brief.md) |
| Implementing a work order | [Implementer brief](docs/implementer-brief.md) |
| Reviewing a PR | [Review brief](docs/review-brief.md) |
| Writing port standards, or when a check or work order cites them | [Porting](docs/porting.md) |
| Touching an already-ported component | Owning Rust module's `//!` docs and [world state](docs/design/world-state.md) |
| Designing a storage port or map access | [World state](docs/design/world-state.md), [storage ports](docs/porting.md#storage-ports) |
| Opening issues or PRs, committing, or taking a PR to merge | [Workflow](docs/workflow.md) |
| Running as root (merges, cadences, CI admin, cleanup, rollback, wind-down) | [Root workflow](docs/root-workflow.md) |
| Spawning or briefing agents | [Team](docs/team.md) |
| Checking speed projections or running speed passes | [Speed](docs/speed.md) |
| Running a deep check | [Deep checks](docs/deep-checks.md) |
| Finding why a failure, stall or rework in running the project recurs | [Fathom](docs/skills/fathom/SKILL.md) |
| Starting root, steering, navigating or writing a wind-down message | User-invoked skills: [start-development](docs/skills/start-development/SKILL.md), [steer](docs/skills/steer/SKILL.md), [navigate](docs/skills/navigate/SKILL.md), [wind-down](docs/skills/wind-down/SKILL.md) |
