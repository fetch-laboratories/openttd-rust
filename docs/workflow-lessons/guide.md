# Development and CI workflow guide

How to set up and run development and CI with AI coding agents on GitHub and GitHub Actions. The reasons are in [the report](https://github.com/fetch-laboratories/openttd-rust/blob/rust-migration/docs/workflow-lessons/report.md): read a rule's lesson there, cited like (4.9), before you drop or change it.

- The **owner** guides and pays for the project.
- The **host** is the program that runs the agents. It must give an agent its own Git worktree (an isolated checkout) and wake it when its background job ends.
- A **brief** is one role's instructions doc.
- An **inert** file is one that no build, test or check reads, whatever its type.
- **(tool)** marks a rule that a committed command or hook must enforce by refusing the wrong action and printing the remedy (11.4).
- Untagged rules apply from the start. **[team]** rules apply once two or more implementers work at once, **[paid]** once CI costs money, **[later]** once there are merged PRs to measure.

## New repository

Set up in this order, then start a coordinator:

1. `AGENTS.md`, a brief for each role, the code standards, a decision-record folder and a roadmap.
2. The CI tiers.
3. The local check, which reads the CI workflow, and the hook installer.
4. The merge queue, and a CI tool that marks PRs ready, requests heavy runs and queues PRs.
5. The two review tools.

## Existing repository

Each step works beside what exists; replace a practice only where a step says so.

1. **Measure.** Split PRs' ready-to-merged time into review, fix rounds, waits, CI runtime and CI failures, and count failed CI runs a local command would have caught. After steps 2 and 3, take the rest largest cost first.
2. **Route.** Make `AGENTS.md` every-agent rules plus a routing table to the existing docs, without copying their rules. Add the missing briefs.
3. **Local check and hooks.** Build the local check from the existing workflow's format, lint and test steps, and add the hooks. An existing hook manager serves as the installer.
4. **Lint debt.** Baseline existing lint findings ([CI](#ci)). If code quality measures poorly, clean it up before adding agents, who copy what they find.
5. **Tiers.** Sort the existing workflow's jobs into the tiers, leaving deploy and release jobs alone, and add the CI tool.
6. **Merge queue.** It replaces "branch must be up to date", hand merges and auto-merge.
7. **Review loop.** Add its two tools. It runs beside existing human review. Remove GitHub's required-approval rule if no separate account approves agent PRs.
8. **Existing gates and rules.** Keep those that earn their cost ([Correcting the process](#correcting-the-process)).

## Who decides

- Agents choose work, write the process, review, merge and commit without asking. The owner decides only goal and scope, spending, anything on the owner's machine, and legal matters.
- For an owner decision, ask once with one recommendation and its cost, and keep working on what is not blocked.
- Get the owner's approval, with a cost estimate, before raising what the owner pays. Lowering it needs none.
- Put a decision that is costly to reverse in a decision record naming who actually made it and who may change it: the owner or agents. Agents replace their own records with a measured reason and edit everyday rules directly. Changing the owner's takes a standalone request that names the decision, says plainly that it reverses it, and gives the reason and cost.
- Never present an agent's choice or interpretation as the owner's.

## Roles and agents

| Role | Does | Does not |
| --- | --- | --- |
| Coordinator | Selects and ranks work and settles questions, until the owner ends its assignment. | Watch PRs or relay messages. |
| Planner | Writes one work item's plan into its issue. | Change files. |
| Implementer | Carries out the plan, starts its own reviewers and takes its PR to merge. | Start any other agent. |
| Reviewer | Reports findings on a plan or PR. | Commit, push, request CI or merge. |

- One table sets each role's model and reasoning effort. Raise either only on a measured benefit.
- The message that starts an agent is one fixed line naming the work item, the brief and the agent's name, model and effort. It restates no rules.
- Start a fresh agent for each task and each review round, and give a waiting agent no new work. One that edits or checks out code gets its own worktree from the host.
- **[team]** Cap implementers at what the machine can build, by measurement. An implementer counts from dispatch until its PR merges, waiting included. Other roles do not count.

## Planning

- The coordinator keeps one ranked queue of all work in the roadmap, one issue per item, each stating in one line what done means and what it waits on. Rank by what an item delivers, never by ease.
- A plan settles method, size, files and proving checks, so the implementer need not redo the analysis.
- One reviewer checks each plan before code is written, testing every factual claim about the code with a search or read.
- The implementer departs from a reviewed plan only where the code contradicts it, and records why in the PR. PR reviewers report unrecorded departures, and reopen a plan decision only where the code shows a stated fact is false.
- Plan only the next phase. Size work in lines or files, never time, counting tests and callers.

## Review

1. In one step the implementer requests the heavy run, marks the PR ready and starts its reviewers, who do not wait for it.
2. Two reviewers read the whole PR in parallel, whatever its size. One compares behaviour with the specification or plan; one checks the written code standards. A PR with no product code gets the first only.
3. The implementer fixes each finding, or answers it in one line of its status comment where a recorded rule or the reviewed plan allows what it reports.
4. If a fix changed behaviour or test evidence, one fresh reviewer re-checks the fixing commits only. It raises new findings only in lines a fix changed, or for a defect users can reach.
5. The re-check is the last review, whatever its verdict: no merge waits for "accepted" (4.9). The implementer fixes what it reported, or lists it in its status comment as left unfixed, and queues the PR. A defect users can reach goes to the coordinator first.

- Reviewers run on one fixed review model that differs from the implementer's, ideally another provider's. They read the review brief from main, not the PR branch.
- The tool that starts reviewers sets that model and counts the PR's reviews. It refuses a second whole-PR review of either kind, a second re-check, and a re-check before every first report is in. On a refusal it prints one line for the coordinator (tool).
- The tool that posts reports refuses one that lacks the reviewed commit or plan, an attribution line or a verdict, or comes from another model (tool). An off-model or verdictless review is void however posted: start a fresh reviewer.
- If agents share one GitHub account, a review is an attributed comment, not the platform's "approve", and gates read the comment.
- Write down every standard reviewers enforce, including what is not a finding.
- Do not add reviewers, stages or brief text to catch more (4.5, 4.7, 4.8).

## Commits and the local check

- Commit each coherent step and push at every passing milestone, without waiting to be asked. Before a long check, a handoff or an expected usage limit, push an unvalidated checkpoint to a draft PR.
- The local check is one command that runs every gate of the cheap CI tier with the same pinned tool versions, reading its steps from the workflow file. It also builds what the heavy run builds, or names the gap.
- A pass writes a stamp for the exact file contents and merge base. Without one, the pre-push hook refuses a push that touches a non-inert file, except a checkpoint push to a draft with a logged reason, and the CI tool refuses to mark a PR ready or request a heavy run (tool).
- A tool installs the hooks from committed source.

## CI

| Tier | Runs | Holds |
| --- | --- | --- |
| Cheap tier | Every push to a ready PR, and when a draft is marked ready (`ready_for_review`); drafts run nothing | Format, lint, unit tests, policy gates |
| Heavy run | On request for an exact commit, once per PR, when review starts | Full builds and integration suites |
| Merge gate | In the merge queue | Both tiers |
| Cadence **[later]** | After every Nth merge | Costly jobs that rarely catch anything; a failing run stops all merges |

- With no heavy jobs, the cheap tier is the merge gate.
- In the merge queue, the gate accepts only success on every required job: a missing, skipped, cancelled or stale run fails.
- Set a duration target for the merge gate and meet it with parallel jobs, never by dropping, sampling or caching test results.
- After the heavy run, fixes go to the merge queue once the cheap tier passes. The CI tool refuses a second heavy run unless the request names the failed merge-gate run it diagnoses (tool).
- When a check first fails in a late tier, add the cheapest job that sees the same kind of defect to an earlier tier. Prove an added or moved check by making it fail on a seeded defect.
- A change that touches only inert files skips builds and goes straight to main without a PR, if the branch rules let agents push there.
- A PR that changes workflows gets the coordinator's review and one heavy run on its own workflow definitions; requested runs otherwise use main's.
- Baseline existing lint findings by item, not line number, and fail only on new items compared with the merge base. Apply this baseline only to lint rules that correct code can satisfy.
- A runner or network failure gets one unchanged rerun or requeue; a second at the same commit goes to the coordinator. Do not retry or mask a flaky test until its cause is known.
- **[paid]** Before changing CI to save money, split spend by trigger and job from the provider's usage data and fix the largest leak.

## Merging

- Use GitHub's merge queue (organisation-owned repositories only), with "branch must be up to date" off. Required checks must also run on `merge_group` events. Skip required heavy jobs on `pull_request` with a job-level `if:`: a skipped job counts as passed, so the PR can queue. Try the settings on a scratch repository first and record how to turn the queue off.
- PRs enter the queue through the CI tool, never by hand merge, admin override or auto-merge. It refuses a draft, a PR without its review reports, a commit whose cheap tier has not passed, and a PR whose latest heavy run failed or is running (tool).
- The pre-push hook refuses a push to main while the queue holds a PR (tool).
- A confirmed regression on main stops merges. If only inert-file commits sit on top of the breaking merge and agents may force-push main, the coordinator, without asking, resets main to just before it, keeps the old tip on a recovery branch, reapplies those commits and reports afterwards.
- Hooks can be skipped: back each one that guards main with a server-side check or a later audit.

## Running agents

- Run builds, local checks and CI waits as background jobs with an explicit timeout, then end the turn. End a turn to wait on a job only after its start call returned an ID. Do not sleep, poll or detach.
- Each agent stops only its own jobs, by ID, never by name pattern.
- At each wake the coordinator lists its agents and has a cheap model resume any left idle past a set time on a finished job.
- An implementer messages the coordinator only when its PR merges or leaves the queue, when a tool prints a line for the coordinator, or when it cannot continue. The coordinator sends no acknowledgements.
- Put each limit that shows an implementer is stuck, such as review rounds, in the tool it runs at that step. Past the limit the tool refuses and prints one line for the coordinator (tool, 10.7).
- Every agent-written issue, PR, comment and report carries `Agent: <name> | Model: <exact model> | Reasoning effort: <effort>`.
- Each task keeps one status comment on its PR or issue, replaced, never appended to. On resume or shutdown, read state from GitHub, which outranks local notes and pending reports.
- **[later]** A cleanup tool removes stale worktrees and build output, keeping open PRs' checkouts and unpushed work.

## Docs and rules

- `AGENTS.md` holds only rules that bind every agent, plus a routing table from each task to the one doc to read.
- Each rule lives in one place. A commit that removes or moves a rule names its new home or the check that now enforces it.
- Keep a rule only if an agent would act wrongly without it and nothing else would catch that.
- To fix a process problem, prefer in order: remove or relax the rule causing it; make a tool do the step, refuse the mistake or show the state; only then add a rule. When a check lands, delete the prose it replaces.

## Correcting the process

All **[later]**.

- Periodically, a separate agent audits the coordinator's work and has merged code checked independently for what review missed. It judges each rule change since the last audit by its cost against what it caught and corrects course in one commit.
- A recurring process failure becomes a case issue stating its count and cost. A separate agent counts where it happened and where it did not, names the mechanism that separates them, proves the fix on past cases against a pass mark set beforehand, lands it, and records a number, with its failing value, for the next audit to read.
- Before changing a rule, measure every instance in a window, not one example. Before adding one, work out the total it produces with existing rules, such as reviewers per PR, and decide that number on purpose.
- Measure what each check, gate, review stage and rule catches against what it costs. Remove one that costs more.
- Time implementers by activity and rank process problems by the minutes they take.
- Measure pace per hour the project ran, not per calendar day, and progress as distance to the end state under a versioned metric.

For a rewrite or port, read the report's section 13.
