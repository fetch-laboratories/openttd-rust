# Development and CI workflow guide

This guide says what to set up, and what agents must do, to run development and CI with AI coding agents on GitHub and GitHub Actions. The reasons are in [the report](https://github.com/fetch-laboratories/openttd-rust/blob/rust-migration/docs/workflow-lessons/report.md): read the matching lesson, cited like (4.7), before you drop or change a rule.

- The **owner** guides and pays for the project. The **host** is the program that starts and wakes agents.
- **(tool)** marks a rule that a tracked command or hook must enforce by refusing the wrong action and printing the remedy. Written rules alone get broken (11.4).
- Untagged rules apply from the start. **[team]** rules apply once two or more implementers work at once, **[paid]** once CI costs money, **[later]** once there are merged PRs to measure.

## New repository

Set up in this order, then start a coordinator:

1. `AGENTS.md`, a brief (instructions doc) for each role, a decision-record folder and a roadmap.
2. The local check, and a tool that installs the pre-push and commit-msg hooks from tracked source.
3. The CI tiers, and a CI tool that requests heavy runs and queues PRs.
4. The merge queue.
5. The two review tools: one starts reviewers, one posts reports.

## Existing repository

Each step works beside what exists; replace a practice only where a step says so.

1. **Measure.** Split PRs' ready-to-merged time into review, fix rounds, waiting for decisions, CI runtime, CI failures and idle time. Count failed CI runs a local command would have caught. Take later steps largest cost first.
2. **Route.** Add `AGENTS.md` as a routing table to the existing docs, without copying their rules.
3. **Local check and hooks.** Build them from the existing workflow's format, lint and test steps. This changes no CI.
4. **Lint debt.** Baseline existing findings with a ratchet. If code quality measures poorly, clean it up before adding agents: they copy what they find.
5. **Tiers.** Sort the existing workflow's jobs into the tiers.
6. **Merge queue.** It replaces "branch must be up to date", hand merges and auto-merge.
7. **Review loop.** Add it beside any human review, which step 8 judges like any other gate. Remove a required approval if agents share one GitHub account.
8. **Existing gates and rules.** Keep those that earn their cost ([Correcting the process](#correcting-the-process)).

## Who decides

- Agents choose work, write the process, review, merge and commit without asking. The owner decides only goal and scope, spending, anything on the owner's machine, and legal matters.
- For an owner decision, ask once with one recommendation and its cost, and keep working on what is not blocked.
- Get the owner's approval, with an estimate, before a change expected to raise cost. Lowering cost needs none.
- A request that reverses a recorded decision says so plainly, names the decision and the cost, and is not bundled with other changes.
- Record a decision that is costly to reverse in a decision record that says who actually made it and whether the owner or agents may change it. Owner-owned records change only after asking the owner. Agents replace their own with a measured reason and edit everyday rules directly.
- Never present an agent's choice or interpretation as the owner's.

## Roles and agents

| Role | Does | Does not |
| --- | --- | --- |
| Coordinator | Selects and ranks work and settles questions, until the owner ends its assignment. | Watch PRs, relay messages or read diffs. |
| Planner | Writes one work item's plan into its issue. | Change files. |
| Implementer | Carries out the plan, starts its own reviewers and takes its PR to merge. | Start other agents. |
| Reviewer | Reports findings on a plan or PR. | Commit, push, request CI or merge. |
| Routine agent **[later]** | Runs fixed chores on a cheap model. | Touch code. |
| Process-fix agent **[later]** | Takes a recurring process failure to its cause. | Count against the implementer cap. |

- One table sets each role's model and reasoning effort. Raise either only on a measured benefit.
- A start message is one fixed line naming the work item, the brief and the agent's name, model and effort. It restates no rules.
- Start a fresh agent, in its own host-made worktree, for each task and each review round.
- **[team]** Cap implementers at what the machine can build, by measurement. One counts from dispatch until its PR merges, and gets no new work while it waits.
- **[team]** Cap unmerged branches, and branch only from main unless the plan names a dependency.
- **[team]** Give concurrent implementers code areas that do not call each other.

## Planning

- The coordinator keeps one ranked queue of all work, one issue per item, each stating in one line what done means and what it waits on. Rank by what an item delivers, never by ease.
- A plan gives method, size, files and evidence, complete enough that the implementer need not redo the analysis.
- One reviewer checks each plan before code is written, testing every factual claim about the code with a search or read.
- A reviewed plan is settled. The implementer departs only where the code contradicts it and records why in the PR. PR reviewers do not re-argue it.
- Plan only the next phase. Size work in lines or files, never time, counting tests and callers.

## Review

1. In one step the implementer requests CI, marks the PR ready and starts its reviewers, who do not wait for CI.
2. Two reviewers read the whole PR in parallel, whatever its size. One compares behaviour with the specification or plan; one checks the written code standards. A PR with no product code gets the first only.
3. The implementer fixes each finding, or answers it in one line where a recorded rule or the reviewed plan allows what it reports.
4. If a fix changed behaviour or test evidence, one fresh reviewer re-checks the fixing commits only, raising new findings only in lines a fix changed.
5. The re-check is the last review, whatever it says. The implementer fixes or records what it reported and queues the PR, unless it found a behaviour difference users can reach, which goes to the coordinator. No merge waits for a reviewer to say "accepted" (4.9).

- Reviewers run on one fixed review model from a different provider than the implementer's, and read the review brief from main, not the PR branch.
- The tool that starts reviewers sets that model and counts the PR's reviews. It refuses a second whole-PR review of either kind, a second re-check, a re-check before both first reports are in, and a third review of named commits without the coordinator's recorded approval. A refusal prints one line for the coordinator (tool).
- The tool that posts reports refuses one that lacks the reviewed commit, an attribution line or a verdict, or comes from another model (tool). A review with no verdict is void: start a fresh one.
- A report lists findings only, each in one to three sentences.
- If agents share one GitHub account, a review is an attributed comment, not the platform's "approve", and gates read the comment.
- Write down every standard reviewers enforce, including what is not a finding.
- Do not add reviewers, stages or brief text to catch more (4.5, 4.8).

## Commits and the local check

- Commit each coherent step and push at every passing milestone, without waiting to be asked. Before a long check, a handoff or an expected usage limit, push an unvalidated checkpoint to a draft PR.
- The local check is one command that runs every gate of the cheap CI tier with the same pinned tool versions, reading its steps from the workflow file. It also builds what the heavy run builds, or names the gap.
- A pass writes a stamp keyed to the tree. The pre-push hook refuses a non-docs push without one, except a checkpoint push to a draft with a logged reason. Marking a PR ready and requesting a heavy run need the stamp too (tool).
- If CI checks commit titles, a commit-msg hook runs the same checker and prints the fix (tool).
- Diff-based gates compare with `git merge-base`, not the tip of main, and read their inputs from tracked files, not PR text.

## CI

| Tier | Runs | Holds |
| --- | --- | --- |
| Cheap tier | Every push to a ready PR; drafts run nothing | Format, lint, unit tests, policy gates |
| Heavy run | On request for an exact commit, once per PR, when review starts | Full builds and integration suites |
| Merge gate | In the merge queue | Every heavy job |
| Cadence **[later]** | After every Nth merge | Costly jobs that rarely catch anything; a red run stops all merges |

- The merge gate accepts only success on every selected job: a missing, skipped, cancelled or stale run fails.
- Set a duration target for the merge gate and meet it with parallel jobs, never by dropping or caching test results.
- After the heavy run, fixes go to the merge queue once the cheap tier passes. The CI tool refuses a second heavy run unless it names the failed merge-gate run it diagnoses (tool).
- When a check first fails in a late tier, add the cheapest job that sees the same kind of defect to an earlier tier. Prove an added or moved check by making it fail on a seeded defect.
- A file that no build, test or check reads is inert, whatever its type. A change to inert files only skips builds and needs no PR.
- Never re-test a tree that passed: key the merge-gate result to the tree, ignoring inert files.
- A PR that changes workflows gets the coordinator's review and one full run on its own definitions, because requested runs use main's.
- Baseline existing lint findings by item, not line number, and fail only on new items compared with the merge base. Ratchet only rules that correct code can meet.
- A runner or network failure gets one unchanged rerun or requeue; a second at the same commit goes to the coordinator. Do not retry or mask a flaky test until its cause is known.
- **[paid]** Before changing CI to save money, split spend by trigger and job from the provider's usage data and fix the largest leak.

## Merging

- Use GitHub's merge queue, with required checks also reporting on `merge_group` events and "branch must be up to date" off. Try the settings on a scratch repository first and record how to turn the queue off.
- PRs enter the queue through a tool, never by hand merge, admin override or auto-merge. It refuses a draft, a head whose cheap tier has not passed, and a PR whose latest heavy run failed or is running (tool).
- The pre-push hook refuses a push to main while the queue holds a PR (tool).
- Update a branch from main only to resolve a conflict or take a change it needs.
- A confirmed regression on main stops merges. If only docs commits sit on top of the breaking merge, the coordinator rolls main back past it without asking and reports afterwards.
- Local hooks can be skipped, so a rule guarding main also needs a server-side check or a later audit.

## Running agents

- Run builds, local checks and CI waits as background jobs with an explicit timeout, then end the turn; the host wakes the agent. End a turn only on a job whose start call returned an ID. Do not sleep, poll or detach.
- Each agent runs its own jobs and stops only those, by ID, never by name pattern.
- Wake-ups and final messages get lost. At each wake the coordinator lists its agents and has any that sit idle on a finished job resumed.
- An implementer messages the coordinator only when its PR merges or leaves the queue, when a tool prints a line for the coordinator, or when it cannot continue. The coordinator sends no acknowledgements.
- The coordinator does not watch, so limits that mark an agent as stuck live in the tool it runs at that step (10.7).
- Every agent-written issue, PR, comment and report carries `Agent: <name> | Model: <exact model> | Reasoning effort: <effort>`.
- Each task keeps one status comment on its PR or issue, replaced, never appended to. On resume or shutdown, read state from open PRs and status comments: GitHub outranks local notes and pending reports.
- **[team]** A cleanup tool removes stale worktrees and build output, keeping open PRs' checkouts and unpushed work.

## Docs and rules

- `AGENTS.md` holds only rules that bind every agent, plus a routing table from each task to the one doc to read.
- Each rule lives in one place. A commit that removes or moves a rule names its new home or the check that now enforces it.
- Keep a rule only if an agent would act wrongly without it and nothing else would catch that.
- To fix a process problem, prefer in order: remove or relax the rule causing it; make a tool do, refuse or show; only then add a rule. When a check lands, delete the prose it replaces.
- State each rule as the behaviour wanted, in plain words, without dates, history or approvers.
- The roadmap is current state, updated in place, not a log.

## Correcting the process

All **[later]**.

- Periodically, a separate agent audits the coordinator's work since the last audit. It judges each earlier correction by its cost against what it caught and corrects course in one docs commit.
- When the review rules, the review model or the kind of work change, an independent agent audits merged code for what review left behind.
- A recurring process failure becomes a case issue that states the problem in countable form and its cost. A process-fix agent counts every instance and non-instance, states the cause as a mechanism, proves the fix on past cases against a bar set beforehand, and lands it with a number for the next audit to read.
- Do not change a rule from one example. Measure every instance in a window.
- Before adding a rule, work out what it does combined with existing rules, and decide the result, such as reviewers per PR, as a number.
- Measure what each check, gate, review stage and rule catches against what it costs. Remove one that costs more.
- Measure pace per hour in which work happened, not per calendar day.

For a rewrite or port, read the report's section 13.
