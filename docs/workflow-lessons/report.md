# Development and CI lessons from OpenTTD-Rust

This report collects what OpenTTD-Rust learned about running software development with AI agents: how work is chosen, planned, reviewed, checked, merged and kept moving, and how the process itself gets corrected. Each lesson gives the rule, the reason it exists (the incident, measurement or owner statement that produced it), what it costs, and its history, including decisions that were tried and reversed.

It is the source for [the guide](guide.md), which holds only what is needed to set up the workflow in another repository. Use the guide to adopt the workflow. Use this report to learn why a rule exists before you drop or change it.

Agents working on OpenTTD-Rust itself follow [AGENTS.md](../../AGENTS.md); this report does not bind them.

Historical snapshot from before the ADR consolidation: many older ADR numbers cited below were since consolidated or retired; live ADRs live in [docs/adr](../adr/README.md).

## How to read it

- Each lesson has a **Rule**, a **Why**, a **Cost** and, where there was one, a **History**. A closing line gives its status (active, reversed or superseded), its scope (general, or specific to this project and why) and its sources.
- Dates are 2026. Figures are quoted as the record gives them.
- `#N` is an issue or PR in `fetch-laboratories/openttd-rust`. Short hex strings are commits on `rust-migration`. ADRs are in [docs/adr](../adr/README.md). "Steering N" is the Nth steering review (lesson 12.1), whose findings are in its commit message.
- The owner's words are quoted only from the public record: ADRs, issues and commit messages.

## The project in brief

OpenTTD-Rust is a fork of the game OpenTTD that agents are rewriting from C++ to Rust while keeping its behaviour identical, down to multiplayer and the sequence of random-number draws. Agents run the project. The owner guides it and pays for it, and does not know Rust, CI or the game's internals well. From 2026-10-02 to 2026-11-27 it ran for about 560 running hours (hours in which any branch received a commit), merged about 627 PRs, recorded 54 ADRs, held 41 steering reviews and opened 10 fathom cases.

| Role | What it does |
| --- | --- |
| Root | The coordinating agent. Selects work and settles questions. Does not watch PRs. |
| Planner | Writes one work order's plan into its issue, then has it reviewed. |
| Implementer | Carries out the plan and takes its own PR through review and the merge queue. At most two run at once. |
| Reviewer | Reports findings and never commits. Runs on another provider's model than the implementer. |
| Routine agent | A cheap model that runs fixed procedures: housekeeping, the periodic platform CI run. |
| Fathom agent | Takes one recurring process failure to its cause and lands a proven fix. |
| Steering and navigation reviews | Audits the owner starts: steering checks root's work, navigation checks the course. |

The agents are Claude Code and Codex sessions under the T3 Code orchestration host. All share one GitHub account. CI is GitHub Actions, partly on paid Blacksmith runners, in four layers: **Quick**, a cheap tier on every ready-PR push; **on-demand profiles** (`native`, `platform`, `full`) requested for an exact head; **Full**, run by the merge queue; and a **post-merge platform cadence** every fifth merge. A local `preflight` runs Quick's gates before a push.

## The lessons that matter most

1. **Rules in docs leak; rules in tools hold.** Run local checks before pushing, one heavy CI run per PR, no pushes while the merge queue holds PRs, limits on review rounds: each was written down, kept being broken, and held only once a tool the agents already run refused and printed the remedy (10.7, 11.4).
2. **Find the cause before writing a rule.** Five steering reviews in a row answered the same failure by adding its latest examples to a brief; the cause was elsewhere. What worked: count every instance and every non-instance, state the cause as a mechanism, prove the fix on past cases against a bar set in advance, and leave a number for the next review to read (12.3).
3. **Every gate, rule and review stage must earn its keep.** A third review stage found nothing in 11 sessions. A lint ratchet failed 46 CI runs and caught no defect. Five new checks caught nothing. Rules also compound: two reasonable review rules multiplied into eight reviewers on one PR (12.6, 12.7).
4. **Review with two independent reviewers on the whole PR, on a different model from the author, then one re-check, then stop.** A reviewer spends about the same few minutes whatever it is given, so more reviewers or longer briefs buy little, and the real cost of review is the author's fix rounds (section 4).
5. **The local check runs exactly the cheap CI tier and is enforced before push.** Before that, about 140 of 187 failed CI runs failed on checks that run locally: agents used CI as their edit loop (5.2, 5.3).
6. **Merge through a merge queue, and keep the base still while it works.** Hand merges took 19 to 60 minutes each and lost a quarter of failed full runs to a moved base (8.1, 8.2).
7. **The coordinator decides; it does not watch or relay.** Watching and relaying took about half of root's tool calls. Implementers own their PR to merge, and the limits live in their tools, because once root stopped watching, stuck implementers went unseen for hours (2.2, 10.7).
8. **Sessions end without warning, and wake-ups get lost.** Commit and push as you work, keep task state on GitHub, run long jobs in the background without polling, and recover idle agents (section 10).
9. **The owner decides goal, scope, money, host and legal matters; agents decide the rest.** Ask rarely, with one recommendation and its cost. Say plainly when a proposal reverses a recorded decision: an unflagged reversal cost the owner $50 in a day. Never present an agent's choice as the owner's (section 1).
10. **Measure with care.** Pace per running hour, not per calendar day. Agent time by activity. Distance to the end state, not activity. Thresholds above measured noise. Metrics versioned (12.8 to 12.10).

## 1. Who decides

### 1.1 Agents run the project; the owner is asked rarely
**Rule.** Agents choose work, write the process, review, merge and commit without stopping for routine approval. The owner decides only what sets the goal or scope, spends money, depends on the owner's machine, or is legal. When such a decision is needed, ask once with a recommendation and keep working on what is not blocked.
**Why.** On day one an agent planned for the owner to drive development. The owner: "I told you this will run completely autonomously, but you're trying to get me to drive development" and "do not stop to ask for approvel nor permission to continue" (10-02); "decisions for me should be very rare" (10-26); "I'm here to help and guide because agents do dumbass shit all the time" (11-12). Offered a cadence anywhere from 2 to 50, the owner told the agent to pick one (ADR 0013).
**Cost.** Reversing it would change every role and procedure.
*Active · general · ADR 0031, ADR 0013, [docs/adr/README.md](../adr/README.md)*

### 1.2 Record costly decisions as ADRs that name who may change them
**Rule.** Write an ADR only for a decision that is costly to reverse, that a later reader would question, and that came from a real trade-off. It states the situation with figures, the decision, who actually made it (quoting the owner where the owner did), the cost of reversing it, a History of earlier versions, and a `may change: user` or `may change: agents` line. An owner-owned ADR changes only after asking the owner. An agent-owned ADR changes through a replacement ADR with a measured reason; the old file stays, marked superseded. Working rules get no ADR and live in their rule doc, where agents may edit them.
**Why.** Before 11-12, decisions lived as "(user, date)" tags scattered through the rule docs, and agents defended rules as the owner's decisions that the owner did not recognise (1.4). On 11-12 the decisions were recorded as ADRs whose bodies say what the evidence shows about who made each: the owner's quoted words, an approved proposal, or an agent's record only. The same day 27 of them were corrected for who decided what (53183cb9c6, e41728538d). A reason must be a reason: "root added it" is not one.
**Cost.** About 46 KB of records to keep true. Ownership lines drift from bodies (Appendix D).
*Active · general · [docs/adr/README.md](../adr/README.md), 53183cb9c6, e41728538d*

### 1.3 A past decision is not law; cite rules by what they say
**Rule.** A rule carries no extra weight because the owner once approved it. If it is wrong, change it through its owner's route. Cite a rule by what it says, with a link, never by date ("the 11-10 decision") or by who approved it. A proposal that conflicts with an agent-owned rule fits the rule, changes it in the same PR, or is dropped; it does not wait on the owner or the coordinator.
**Why.** On 10-14 an agent made "user decisions bind every agent"; 90 minutes later it was removed (bf6f9e48fb, 5360e4c26a). When an agent later defended the lint ratchet as the owner's choice, the owner wrote: "my decisions don't matter! if my decisions are wrong then they need to be corrected!" (11-09, ADR 0024). The conflict clause was added on 11-12 so that a proposal settles its conflict with a rule before it is filed, instead of parking on a question to the owner (2ebd24dd3d).
*Active · general · ADR 0031, ADR 0024, 2ebd24dd3d*

### 1.4 Never present an agent's choice as the owner's
**Rule.** Attribution names who actually wrote or decided something. An issue an agent wrote at the owner's request is the agent's. An agent's interpretation of the owner is labelled as one.
**Why.** "Agents presented their own choices as the user's decision; the user corrected this 15 times in 12 sessions" (#941). ADR 0027 was recorded as the owner's; asked, the owner replied "I don't understand. Should it?". ADR 0003 called a phase rule the owner's when the owner had only picked "Overlap phases (Recommended)". On 11-13 an agent recorded a ban as the owner's decision and reverted it ten minutes later as a misreading (fa6932965d). It is the most repeated failure in the record (Appendix B).
*Active · general · #941, ADR 0003, ADR 0027, fa6932965d*

### 1.5 Raising paid cost needs the owner's approval; lowering it does not
**Rule.** Before a change expected to raise what the owner pays (here, paid CI runners), state the estimated cost and get approval. A change that lowers cost needs none. This holds even for agent-owned decisions.
**Why.** On 11-10 the owner approved nine changes together. One moved three builds back into the merge gate for "about $0.25 more per run". Combined with the new merge queue and a doubling of changes, paid minutes went from 844 to 3,724 in a day. The owner: it "cost me $50 in blacksmith usage. It asked me first, but I didn't understand that it was asking to reverse the decision", and "If a change to one of those costs me less money they do not need approval." (ADR 0008, ADR 0018).
**Cost.** Cost-raising fixes wait for the owner.
*Active · general · ADR 0008, ADR 0018*

### 1.6 Say plainly when a proposal reverses a recorded decision, and do not bundle it
**Rule.** A request for approval that undoes an earlier decision says so in plain words, names the decision, and gives the reason and the cost. Do not hide it among other changes.
**Why.** The 11-10 reversal in 1.5 was "one of nine changes the user approved together". The owner: "I didn't think it was talking about putting them back in because we'd already removed them." (ADR 0018).
*Active · general · ADR 0018, AGENTS.md "Who decides"*

### 1.7 An owner's instruction binds its session; check its premises before carrying it forward
**Rule.** An instruction given in a session (a hold, an extra slot, a higher effort) ends with that session unless it is recorded as a standing decision. Before carrying an instruction forward, check its premises against the current code and say if you are reversing it. Do not write a standing rule for a one-off.
**Why.** A session hold outlived its session and left one item without a branch for about 25 hours across eight merges. An agent wrote a session-hold rule; three minutes later it was dropped because the owner judged it a rare case needing no rule (fe58621b17, e68ea49b66). The 10-14 pause rule was removed because the pause "applied only to the root session it was given to" (5360e4c26a).
*Active · general · [steer skill](../skills/steer/SKILL.md) step 1, 19c42fe5b0*

### 1.8 Do not escalate a cost the owner already accepted
**Rule.** Before asking the owner to reverse a decision, check whether the cost you measured is the cost the decision accepted. Judge a stage by its own purpose.
**Why.** At merge 75 a navigation measured that the cleanup stage retired 4 original lines per running hour against 183 before, and opened #1025 asking the owner to reverse the cleanup decision. The cost was known and intended; #1025 was withdrawn as one that "should not have been opened" (30a9d87d34).
**Cost.** One owner interruption.
*Active · general · #1025, ADR 0004, [navigate skill](../skills/navigate/SKILL.md)*

### 1.9 Hold process edits locally while the owner is still discussing them
**Rule.** When the owner is reviewing changes to the process docs or skills, commit locally, fold in the owner's corrections, and push once the owner settles. The owner-invoked skills are edited only by the reviews that own them or at the owner's request.
**Why.** Rule set 10-28 (5c5afc7471). On 11-14 a steering-skill rewrite was pushed while still under discussion and reverted at the owner's request (e96557fa5b).
*Active · general · [team.md](../team.md#skills), 5c5afc7471, e96557fa5b*

## 2. Team shape

### 2.1 Separate the roles: one decides, others plan, build, review and do chores
**Rule.** A coordinator (root) selects work and settles questions. Planners write one work order's plan each. Implementers carry out the plan and take their own PR through review and merge. Reviewers report findings only. A routine agent on a cheap model runs fixed procedures that need no judgment. A process-fix agent takes recurring process failures to their cause. The coordinator keeps every decision and reads review dispositions, not diffs.
**Why.** The coordinator is the most expensive agent per turn, and every chore it does is paid at its rate. Routine chores took about 81 root calls at the highest effort in one review window (f8f223e099). Each later role was split out after a measured failure: planners after implementers redid analysis (3.1), plan review after unreviewed plans let errors through (3.2), the routine agent after chores filled root's turns, fathom after rules were written without causes (12.3).
**History.** The founding coordinator spot-checked delegated diffs. On 11-08 an "integrator" agent sat between implementers and merging, with every message routed through root (418ba29e01); the merge queue removed it on 11-10 (ADR 0019).
*Active · general · ADR 0012, [team.md](../team.md#routine-agent), 418ba29e01*

### 2.2 The coordinator does not watch PRs or relay messages
**Rule.** The coordinator does not poll PRs, check other agents' jobs, or pass messages between agents. Each implementer starts its own reviewers, queues its own PR, waits on it, and tells the coordinator in one line when it merges or leaves the queue.
**Why.** On 11-09 relays were 88 of root's 164 outgoing actions (#860). On 11-10 and 11-11, watching PRs, scanning jobs and relaying took about 47% of two roots' tool calls (5600800c76). The owner: "root should absolutely not be watching PR's. that's such a waste of time and tokens. why can't the implementer watch its own PR?" and "implementers should start their own reviewers." (11-11, ADR 0012).
**Cost.** The coordinator stops seeing an implementer in trouble. That blind spot let stuck implementers run for hours until limits moved into tools (10.7).
*Active · general · ADR 0012, #860*

### 2.3 Fix the model and effort for each role, and raise them only on measured benefit
**Rule.** One table gives each role its model and reasoning effort. Every spawn names both; effort follows the role, not the parent's own setting. A restarted coordinator reuses the previous one's settings unless the owner says otherwise. Cheap models do no code work. A stronger model or higher effort is a cost, adopted only where a measurement shows a benefit.
**Why.** On 11-07 a Codex root took the owner's weekly Codex allowance from 1% to 81% in 15 hours (#860, ADR 0011). On restarts the owner wrote: "if I don't provide a model then it's almost certainly because I forgot." Measurements did not favour high effort: one plan written at medium took 13 minutes and 52,000 output tokens against a median 31 minutes and 130,000 at high, with as many plan-review findings (steering 39); implementers at medium left 0.7 to 1.3 departures per 1,000 lines against 1.2 to 2.1 at high, with time to ready, findings and fix lines indistinguishable over seven PRs (steering 38, 808f67a6d7). The owner moved planning from high to medium: "use fable medium for planning from now on rather than fable high" (11-11).
**History.** Founding rule: every subagent at "strictly lower effort than root" (6ced7c097e). From 11-10, effort by role from an owner-approved table.
*Active · general (model names project-specific) · ADR 0011, [team.md](../team.md#roles-and-models)*

### 2.4 Cap concurrent implementers at what the machine can build, and count waiting ones
**Rule.** Set the number of code-writing agents by measured machine capacity. An implementer holds its slot from dispatch until its PR merges, including while it waits on CI, review or the queue. Reviews, planning, research and process-fix agents take no slot.
**Why.** The host had four cores. With a cap of two, 1.6 implementers were working; with four, 2.0 (ADR 0010). When waiting implementers were not counted, root started a fresh one for each that waited: 5.2 implementer sessions existed on average, 3.0 building at once, and a compile step took a median 234 s against 136 to 140 s idle; concurrent changes to shared types failed two queue runs (ADR 0049). Local checks took 27.5% of slot time at three or four implementers against 14.5% at two (steering 40). The owner: "I can't add more cores. so, you can limit implementers" (11-06) and "strict 2 implementer limit for the remainder of the session. when an implementer is idle, its slot is still full." (11-13), later made standing.
**Cost.** A slot sits idle while its PR waits, about half a PR's time. In one session three implementers merged 2,128 changed lines an hour against 1,173 at two (steering 37); the owner's limit stands.
**History.** Cap six, then four (11-06), two for a session (11-08), four that evening, two standing without counting waiters (11-10), strict two with waiters counted (11-13). The capacity figures predate a hardware upgrade on 11-23 and have not been re-measured.
*Active · general (the number is host-specific) · ADR 0010 (superseded), ADR 0049*

### 2.5 Give a waiting agent no new work, and let implementers start no helpers
**Rule.** An implementer waiting on CI or review gets no new task; start a fresh agent within the cap instead. An implementer starts no agent except its PR's reviewers.
**Why.** The 11-08 design had implementers pipeline onto their next work order while their PR waited. The owner: "terrible decision to give the existing implementers new work." (11-11, ADR 0010): new work fills a waiting agent's context before it returns to its own change. On 11-24 an implementer had started eight helper agents to fix one PR's review findings, and nothing told root; each helper that builds is one more implementer than the cap allows (be2809d2a2).
*Active · general · ADR 0049, [implementer brief](../implementer-brief.md#following-the-plan), be2809d2a2*

### 2.6 Process fixes run outside the work slots
**Rule.** An agent fixing the process (a tool or CI defect), and the PR it opens, take no implementer slot.
**Why.** Root filled both slots with product work, so tool fixes waited. A tools batch was planned and never dispatched while three defects it listed cost about 300 minutes of PR time and 9 failed CI runs. The owner: "yes, the new skill can do work outside of the limits." (11-25, ADR 0053).
**Cost.** A third build on the machine beside the implementers; not yet measured on the new host.
*Active · general · ADR 0053*

### 2.7 Limit work in progress: finish before starting, and never stack branches
**Rule.** Cap unmerged branches (here six, drafts included). Queue reviewed work before starting new work. Branch from the current main branch, not from another unmerged branch, unless the plan names the dependency.
**Why.** At a pause on 10-05, 13 components were in flight, seven PRs conflicted with the base, and branches were stacked. The restart prompt had said work in CI or review never blocks starting the next item: "That made starting new work cheaper than finishing it" (#157).
*Active · general · #157, [root workflow](../root-workflow.md#integration)*

### 2.8 Run concurrent work on code that does not call each other
**Rule.** Give parallel implementers areas with no call dependency between them. Order passes so callees finish before callers (by fan-in, the number of outside files that reference a unit).
**Why.** Three chains ran through two worksets that call each other: "four of the six passes needed a reviewed base update … and accessors that two passes had both added stayed duplicated" (steering 38, 808f67a6d7). A semantic conflict Git did not see failed a queue run: one PR retired a slot another's new test tables still set (#860). Passing callers first creates temporary adapters and touches each caller twice.
**Cost.** Less parallelism.
*Active · general · [planning.md](../planning.md#sizing), 808f67a6d7*

### 2.9 A fresh agent for each task; close it when done; leave the host's state alone
**Rule.** Spawn a fresh agent per task, named for it; the name is its attribution. Each review round gets a fresh reviewer that reads the earlier reports. Close agents when their task ends and never reuse a finished one. Never archive threads or edit the host's databases to free slots.
**Why.** Keeping one reviewer per PR across rounds left finished reviewers open, which "pushed root into toggling thread archives and reading host databases to free agent slots" (7c6e545dd1, 10-07).
**Cost.** Each round re-reads its context, one reason reports must be short (4.17).
*Active · general · [team.md](../team.md#spawning), 7c6e545dd1*

### 2.10 Briefs live in docs; spawn messages are fixed one-liners
**Rule.** Each role's instructions live in a brief doc. The coordinator starts an agent with a fixed message: the work item and its link, the brief to follow, the agent's name, model and effort, the coordinator's thread, and, for implementers, "Complete the whole task". It adds only facts the docs and plan do not hold and never restates rules. A reviewer's message says nothing about what to look for.
**Why.** On 11-11, "25 implementation briefs had a median of 6,272 characters, mostly restating the entry and the docs, and two children once messaged an old root found by title search" (da8106b59a). "Complete the whole task" in the first message "keeps a model working instead of stopping for approval" (1fc34ea106). The host does not tell a child its own model or effort, so the message must, for the child's attribution: "5 of 8 implementers started at medium signed `high` and one `low`" (#710). A reminder about one finding class added to six spawn messages did not stop that class (#1073).
*Active · general · [team.md](../team.md#spawning), da8106b59a, 1fc34ea106*

### 2.11 Give each code-touching agent its own worktree from the host
**Rule.** Start every agent that edits or checks out code with the host's worktree isolation, which binds its shell to its own checkout. Hand-made worktrees and `cd <worktree> &&` prefixes are a smell.
**Why.** From 10-18 to 10-27, sessions rooted in the main checkout logged 1,260 "Shell cwd was reset" results, against 148 in 28 sessions rooted in their worktree (#530). A reviewer started in the main checkout left it on a detached head, which the coordinator's docs commits and every new worktree started from (#936).
*Active · general · #530, [workflow.md](../workflow.md#review)*

## 3. Planning and choosing work

### 3.1 One role selects; a planner settles method and size; the planner changes nothing else
**Rule.** The coordinator selects and orders work in a short ready queue: one issue per work order, a one-line statement of what is finished when it is done, and what it waits on. A planner turns one selected item into a plan in that issue's body (method, size, files, evidence), changes no file, and runs nothing but its plan reviewer. The plan holds the decisions, so a medium-effort implementer can carry it out without redoing the analysis. Planners start as soon as an entry waits on nothing, whether or not a slot is free.
**Why.** "From 2026-11-07 to 11-12, 16 of 19 planner agents had instead rewritten the roadmap's ready queue." On 11-12 the owner ruled that root chooses the work and a planner plans one item (27723ca734). The plan moved from an issue comment into the issue body when the owner asked why it was a comment (5ca69b39f4).
*Active · general · [planner brief](../planner-brief.md), [team.md](../team.md#ready-queue-and-pipelining)*

### 3.2 Review every plan before any code is written, then treat its decisions as settled
**Rule.** Each plan gets one independent reviewer, on the review model, before dispatch. The reviewer tests every factual claim about the code with a search or read and lists claim, command and result; it checks decisions against the rules and does not redesign. Afterwards, an implementer may depart from the plan where the code contradicts it, recording the departure and why in the PR. PR reviewers report unrecorded departures and do not re-argue reviewed decisions unless the code shows a stated fact is false. The plan reviewer does not review the later PR.
**Why.** Steering 36 traced 22 departures from the standards that no PR reviewer raised. About 10 were decisions written in the plan, and "the planner wrote it, root answered only the questions the planner raised, and everyone after treated it as decided." Replaying eight plans with a plan reviewer raised 37 findings in about four minutes a plan and caught 8 of 13 known faulty decisions and facts, though none of 8 defects only a build shows (3d13d70a24). Later, "planners took 174 of 179 findings into their plans, and no PR finding faults a plan reviewed" on the stronger review model (steering 37). Four PR findings had argued against decisions the plan reviewer had passed, because one brief lacked the line saying reviewed decisions are settled (68cd7edaa2). "Fixing a plan costs nothing now and a review round later."
**Cost.** About four minutes of review per plan; plans overall cost about 9% of implementer time. A wrong decision that passed plan review goes unchallenged unless a fact is shown false.
*Active · general · [planner brief](../planner-brief.md#plan-review), [review brief](../review-brief.md), 3d13d70a24, 68cd7edaa2*

### 3.3 Plan only the next phase
**Rule.** Decide nothing about a later phase unless it affects the current or next one. Plan a phase in full when it becomes the next one.
**Why.** "Agents tend to plan far ahead … then defend those plans when the work reaches them, even though the code will have changed." The owner: "no phase should be planned beyond the next one. no decision should be made about any future phases unless it affects the current or next stage." (10-28, ADR 0005). It recurred on 11-13 when a navigation moved later-phase planning forward; the owner declined the same day ("we don't need to be spending time on that yet it's way too early") and it was reverted (c80ace14b8).
*Active · general · ADR 0005, c80ace14b8*

### 3.4 Rank all work in one queue by what it delivers, never by ease
**Rule.** Keep one ranked order for features, maintenance, tests and housekeeping. Rank by stage, then by what the item removes, protects or saves (here: legacy code removed, profiled cost, unseen correctness risk, recurring CI cost, design faults). Ease of scoping and existing test coverage do not affect rank. Fold an item too small to repay its fixed issue, review and CI cost (here under about 150 counted lines) into a related one.
**Why.** At the start the owner asked for modules that were already well tested; they were utilities and vendored crypto, and by 10-03 5,800 lines of Rust had brought 5,600 lines of tooling and 3,300 of new C++ glue, retiring little (ADR 0036, #77). On 10-26 housekeeping and testing were happening "only when the user directed it" and planning kept choosing easy ports because the roadmap ranked every new port first (07c0d2e2e8).
**Cost.** Easy items wait.
*Active · general · [planning.md](../planning.md#selection), ADR 0036, 07c0d2e2e8*

### 3.5 Every open issue has a place, and every deferral names what lifts it
**Rule.** Each open issue sits in the plan: queued behind a stated condition, on a tracker's list, or excluded with a condition that brings it back. A script lists issues with no place, run at startup and at each planning pass. A deferral names an owned issue whose result can lift it; two items waiting on each other is a bug.
**Why.** Several issues "were each passed over: root's planning only selects ownership ports, so issues opened outside it were never placed", and exclusions named no return condition (3d9a2994c8, 10-26). Earlier two items waited on each other (d7bce86a69).
*Active · general · [planning.md](../planning.md#issue-placement-and-deferral)*

### 3.6 Size work in counts, never in durations, and count the whole diff
**Rule.** Estimate size in lines, files or functions, never time. Count the diff as the PR will show it: both sides of each rewritten body, new tests, records and callers in other files. Compare each estimate with the merged result and fix the estimating rule where it runs low. Do not project completion dates from a short window's pace.
**Why.** Agents estimate time badly, so duration estimates were banned on 11-06. Plans that left out tests, records and callers came in at a median 1.54, 1.74 and 1.82 times their estimate across three steering windows; after the counting rule two passes came in at 1.27 and 0.86 (steering 39). A navigation forecast "about seven more days"; pace then fell and the remainder implied about 540 running hours (#1025). Plan size is not a clock either: 0.42 to 2.26 hours from dispatch to merge per 1,000 planned lines (#1091).
*Active · general · [planning.md](../planning.md#sizing), 808f67a6d7, #1025*

### 3.7 Batch tool and process work per interval, chosen by measured cost
**Rule.** Tooling and CI work is one batch per measurement interval (here every 12 merges), chosen from items whose cost was measured in the window just ended (failed runs, agent calls, minutes waiting) and ranked against product work by that cost. A new check names the failures it would have caught in that window. A second tools PR in an interval needs a defect that breaks others' runs. Process-fix agents (2.6) are the exception for recurring failures.
**Why.** In one window, 8 of 17 merged PRs were tools or CI. "Five of the checks they added had caught nothing", and 8 of 17 runs that failed on a real job failed on a records or form gate, 4 of them through the gate's own defect (5b0b8427b8).
**History.** Making the batch every interval's first dispatch was tried and reversed the same day: "One interval does not support a standing order" (cd1c3bde22).
*Active, provisional · general · [planning.md](../planning.md#selection), 5b0b8427b8*

### 3.8 Clean up the code agents will copy before scaling out work
**Rule.** Agents copy the standards of the code they find. When measured quality is poor, pay down the debt before scaling out work that will imitate it, file by whole file, with a defined end state. Judge that stage by its own pace.
**Why.** On 11-06 the Rust had 7 comment lines per 100 against 35 in the original, and 9,165 bare-integer parameters against 2,341 named types. The owner: "agents pick up standards, conventions, and habits from existing code. … This will pay dividends." and "your costs and risks are noted, but I am not concerned." (ADR 0004).
**Cost.** Retirement of original code fell from 183 to 4 lines per running hour during the cleanup; it took 29% of running hours by merge 75 (#1025). This cost was intended (1.8).
*Active · general · ADR 0004, #1025*

### 3.9 Record out-of-scope improvements as labelled issues and leave them
**Rule.** An improvement that would change the scope (here, any change to the original's behaviour) becomes an issue with a fixed label and is not worked on until the stage that allows it.
**Why.** The owner's founding instruction: "just take note of any potential improvements you encounter along the way, they can be implemented once we've achieved close to full Rust reproduction." (10-02, ADR 0002). Selection must not fall back to those issues when ordinary work runs low.
*Active · general · ADR 0002, `deferred-improvement` label, [planning.md](../planning.md#selection)*

### 3.10 Decide infrastructure cost once, at the first draft, and prefer platform defaults
**Rule.** Infrastructure work states its expected tooling size in its issue and prefers platform features (cache eviction, concurrency groups, the merge queue) to custom controllers. The coordinator decides the cost at the first concrete draft; an overrun alone parks nothing.
**Why.** The old rule let a budget be raised once by about 25%, after which a second raise parked the work on a question to the owner (40b20044f1, 10-26). Hand-built controllers were repeatedly replaced by platform features: hand base updates, carried validation and an integrator agent by the merge queue (ADR 0019); about 2,900 lines of local evidence-receipt tooling that no CI step read were retired (#283).
*Active · general · [planning.md](../planning.md#cost-decisions), 40b20044f1*

## 4. Review

The review loop that came out of these lessons: the implementer starts two reviewers on the whole PR, in parallel and in their own worktrees, on another provider's model; one checks behaviour against the specification, the other the code standards. Both report findings only. The implementer fixes or answers each finding. If a fix changed behaviour, one re-check reads the fixing commits. After that the PR queues; no reviewer reads later fixes, and CI, the merge queue and periodic audits catch what follows. A tool starts each reviewer, counts the reviews and refuses past the limits.

### 4.1 Every change gets a separate reviewer agent; with one shared account, a review is an attributed comment
**Rule.** Every substantive change goes issue → branch → PR → review by a separate agent → merge. When all agents share one GitHub account, nobody uses the platform's "approve" or claims the accounts are independent. A review is a PR comment naming the agent, model, effort and reviewed commit; gates read the comment, and independence is checked by agent name, not login.
**Why.** The owner asked on 10-02 for production-team habits: "use of GH issues, PR's, and whatever else is best practice. for example, a subagent files a PR, you assign a review agent" and "agents should include their model and effort level in GH comments, issues, PR's, etc." (ADR 0032). Platform approval needs separate credentials (ADR 0045).
**Cost.** Branch protection cannot require an approval, so tools must read acceptances out of comment text, and a tool rejects an acceptance signed by the author's own agent name.
*Active · general · ADR 0032, ADR 0045*

### 4.2 Review on a different model, ideally another provider, and let a tool enforce it
**Rule.** Reviewers run on a fixed "review" model that differs from the implementer's. A tool prints the call that starts each reviewer with that model, provider and effort; the tool that posts reports refuses one signed off the review model, and such a report is void.
**Why.** Early on, reviewers sharing the author's model family "usually report 'Findings: none'" (steer skill, 10-07). The first tally of who found defects: "Cross-family review (gpt-6.1-sol reviewing Claude implementations) found orphans, duplicated accessors and two fidelity defects that the implementers' own scenario runs passed" (#512). The owner, 11-10: Codex "should only do reviews which are then fixed by opus implementers" (ADR 0011). On 11-26 an implementer wrote the spawn call by hand and started eight reviewers on its own model; the reports were voided, and the valid cross-provider pair then "caught 14 distinct defects missed by all 8" (#1091). The cause was prose: the brief said "name model and effort to any reviewer you start", and the host starts a child on the parent's model unless told otherwise. The fix was a tool (#1092): 0 void reports afterwards.
**Cost.** The second provider's allowance: 61 reviews under a Claude Code root used 5% of the weekly Codex allowance. The #1084 comparison is confounded by model strength, so it is not a clean same-family versus cross-family test. Ten of 33 Codex reviewers still bypassed the report tool through the host's own posting tool.
**History.** Steering audits went the other way: required "on a model family other than root's" (10-20), then moved to the parent's family by the owner on 11-11 after reruns on Opus "widened three findings and added two" (5600800c76).
*Active · general · ADR 0011, #512, #1091, #1092*

### 4.3 Reviewers report; the author fixes
**Rule.** A reviewer reports and never commits, pushes, requests CI or merges. The author fixes each finding in its own commit, or one per coherent group.
**Why.** From 10-07 reviewers fixed what they found and root verified the fixes. A process review found "22 of 43 review rounds found nothing or only evidence items, and root's re-verification of fix commits rejected nothing" (5cd1d5e9df). On 11-08 the owner directed reviewers to stop committing fixes and report to the implementer (5cf006f705), extended to both providers on 11-10.
**Cost.** A fix round by the author, and sometimes a re-check (4.9).
*Active · general · [review brief](../review-brief.md#report-only), 5cf006f705*

### 4.4 The author starts its own reviewers in their own worktrees, and reviewers read the rules from the main branch
**Rule.** The implementer starts its reviewers from a tool-printed call with a fixed message, isolated in their own worktree, because a reviewer checks out the reviewed head. Reviewers read the review rules as the main branch has them (`git show origin/main:docs/review-brief.md`), because a PR branched before a rule change carries the old rule. Their final message returns to the implementer automatically.
**Why.** Root started 62 reviewers in two days before this moved to implementers (ADR 0012). A reviewer started in the shared checkout left it on a detached head (#936). One PR took eight review stages, partly because "reviewers read the brief from PR heads that predated rule changes" (5b0b8427b8). On 11-12, 35 of 40 explicit reviewer-to-implementer messages were followed within 15 minutes by the host's own turn-end notice with the same content, so the extra message was dropped.
*Active · general · [implementer brief](../implementer-brief.md#starting-reviewers), [workflow.md](../workflow.md#review), 5b0b8427b8*

### 4.5 A reviewer spends a fixed effort, so split concerns across reviewers, not across one brief
**Rule.** Give separate concerns to separate reviewers. Here a PR with product code gets two in parallel: a behaviour reviewer that compares each changed body with the specification, and a standards reviewer that checks the code rules. Adding a task to one reviewer's brief takes time from its other tasks.
**Why.** Audits found 22 departures from the standards in merges 48 to 59 that no reviewer raised. "Reviewers spend about 2.2 to 2.9 minutes whatever the brief asks, so adding those checks to one brief displaced the behaviour checks." In a replay a separate standards reviewer found 10 of 20 known departures, against 4.5 with the combined brief and 0 originally (28bdf3cb42). Later medians: 2.3 minutes on one model, 4.9 on a stronger one; 5 to 6 minutes on an 8,936-line PR. Standards reports held about 7 findings each across PRs of 2,792 to 16,831 lines (#1073).
**Cost.** Two sessions per PR. The behaviour reviewer alone found 13 of 81 distinct defects in one window and 15 of 79 in another: low but kept.
*Active · general · ADR 0051, [review brief](../review-brief.md), [fathom skill](../skills/fathom/SKILL.md)*

### 4.6 A PR with no product code gets one reviewer
**Rule.** A PR that changes only tools, CI or records gets the behaviour reviewer alone, which treats the plan and the tool's earlier behaviour as the specification.
**Why.** On a tools PR, "the porting reviewer was a second behaviour reviewer: 12 of 28 defects were raised by both, and the behaviour reviewers alone would have found 22, with all three serious ones" (steering 37).
**Cost.** The six or so defects only the second reviewer raised.
*Active · general · ADR 0051*

### 4.7 Review the whole PR; do not split it into size-based groups
**Rule.** Both first reviewers read the whole PR, whatever its size.
**Why.** Groups of about 1,000 lines started on 10-20 after one 35-minute review of a 6,985-line PR missed three divergences. The size "has never been measured". Carried to cleanup passes and multiplied by two reviewers per group, it gave one PR "eight first reviewers, four re-checks and five later reports". The owner: "I don't think there's really any reason to have 8 separate reviewers on a single PR." (11-24). Replayed on that PR (5,806 lines), two whole-PR reviewers found 17 and 23 of the 28 serious or medium defects the eight had found, in 6 to 10 minutes, and both found a design fault the eight had missed. On another PR a second whole-PR pair added 4 defects and a pair per half 7: "about two for each extra session, all medium". Two runs of the same review "found 23 and 16 and shared 12": more reviewers find more of a long tail without closing it. Independent audits found 8 defects in one file after its PR's 17 reports, so more reports had not left less behind (ADR 0051).
**Cost.** On that PR, 5 to 11 of 28 serious or medium defects left for a later sweep. Per-line detection falls on very large PRs: on a 15,141-line PR the two reviewers took 4.2 and 4.4 minutes and "found half as much for each line".
**History.** Groups 10-20 to 11-24. A docs compaction cut the group rule by mistake on 11-12 and it was restored. Root re-introduced groups on one PR on 11-26 without an ADR; steering withdrew them.
*Active (not yet measured on a fresh port) · general · ADR 0051*

### 4.8 At most two review stages
**Rule.** A PR gets a source review and, only when a fix changed behaviour, test evidence or what a function does, one re-check of the fixing commits by one reviewer. No acceptance stage after it.
**Why.** On 11-10 root added a third stage, an acceptance review after the re-check, from two rules meeting. Over 11 PRs: "18 review, 16 re-check and 11 acceptance sessions. Reviews found 10 behaviour or evidence defects and 30 standards findings; re-checks found one linkage defect; acceptance found none." Removed on 11-11; the owner: "you made the right call removing that additional reviewer." (ADR 0025). The next session: "no behaviour defect escaped review".
**Cost.** "Each extra stage costs one more review session per pull request."
*Active · general · ADR 0025*

### 4.9 The re-check is the last review, whatever it says
**Rule.** Do not gate the merge on a reviewer saying "accepted". After the last review the author fixes what it reported or records it as residue, says in its status comment what the fixes change, and queues. Only a behaviour difference on input users can produce goes to the coordinator first. CI, the merge queue and later audits catch what follows.
**Why.** On the stronger review model, "43 of 44 first-stage reports and 19 of 20 re-checks ended 'findings to remediate'". The rule said queue when every reviewer accepts, so implementers asked root, and root's answers became a rule that sent each post-re-check fix to a fresh reviewer. Those later rounds "found 64 defects, 2 serious and 9 medium, all but 8 in lines a fix had just written or in the PR's text"; one PR spent 2 h 27 min in them (steering 37). Audits of the unreviewed post-re-check fixes later found them sound: 20 commits and 932 lines, then 16 and 809, then 12 and 984, with three and then two minor departures.
**Cost.** "A fix made after the re-check is caught only by CI or a later pass" (ADR 0051).
**History.** Post-re-check fixes got a fresh reviewer from 11-18 to 11-24.
*Active · general · ADR 0025, ADR 0051, [review brief](../review-brief.md#a-re-check)*

### 4.10 A re-check reads only the fixing commits
**Rule.** The re-check's message names the fixing commits and the earlier reports. It rules on each earlier finding and raises a new one only in a line a fix changed, or for a behaviour difference users can reach. Anything else is one line that does not change its verdict.
**Why.** One PR took eight review stages, partly because "a re-check was told both to review the whole PR and to re-check the fixing commits" (5b0b8427b8). Later findings concentrated in just-written lines and PR text (steering 37).
**Cost.** A defect in untouched lines that the first stage missed waits for an audit.
*Active · general · [review brief](../review-brief.md#a-re-check)*

### 4.11 Fixes that change no behaviour need no re-check; warning and platform fixes need no review
**Rule.** Fixes limited to names, comments, types or argument structures, with operations unchanged, need no re-check; the author says so in its status comment. Fixes for CI warnings or platform errors, and commits that only record measurements, need no review.
**Why.** 22 of 43 review rounds had found nothing or only evidence items (5cd1d5e9df).
**Cost.** The author judges "unchanged operations"; the standard of proof is identical compiled code or the same operations in the same order, plus the merge queue's full run.
*Active · general · [workflow.md](../workflow.md#review)*

### 4.12 Name every review allowed after the last stage, bound the series, and have a tool hold the limit
**Rule.** Only named kinds of review may follow the last stage, each scoped to its commits. The tool that starts reviewers counts the PR's reviews and refuses past the limits, printing one line for the coordinator. Here: no second whole-PR review of a kind, no second re-check, no re-check before every first-stage report is in, and a third scoped review needs the coordinator's recorded approval.
**Why.** The owner found one implementer that "went through 7 rounds of review and spent more than 4.5 hours on the task. it never messaged root, and root never checked on it." Seven such cases in 17 days, one with 17 reports over 9.2 hours (#1091). At its fifth report the implementer thought the series "could loop forever" and went on, because no rule gave it a reason to stop. The fix (#1092) was replayed on history first: it would have refused the four looping PRs and none of 31 others. After it landed: 0 void reports, 0 unapproved reviews past the limit, and the one trip reached root in 9 s and was answered in 24 s.
**Cost.** One command per reviewer start, one coordinator turn per refusal. The limit of two scoped reviews "was chosen on the same PRs it was replayed on".
*Active · general · #1091, #1092, [implementer brief](../implementer-brief.md#starting-reviewers)*

### 4.13 A review that restores an acceptance judges only what it re-accepts
**Rule.** A narrow review that exists to restore an acceptance (here, of a lint exception or `unsafe` item a fix changed) judges only those records and any reachable behaviour difference. Other observations are one line that withholds nothing.
**Why.** The command for such reviews sent the reviewer a full standards-review message, and the brief had no section for it, so each was in effect a third full review: "28 of 45 findings were ordinary porting findings, all on lines the fix commits changed", and each fix triggered another. In replay with the narrow scope, ordinary findings fell from 3 per review to 0 with no acceptance withheld and the real record findings still raised (#1073, #1105).
*Active (number under watch) · general · [review brief](../review-brief.md#a-records-review), #1105*

### 4.14 Re-review a base update only where its conflict resolution changed code, and let a tool decide
**Rule.** A reviewed PR's merge from the base needs only CI, unless it has conflicts in code paths that were not resolved by keeping both sides unchanged. A tool classifies the merge from `git show --remerge-diff`; anything it cannot parse counts as "needs review". Otherwise a fresh reviewer checks only the resolution.
**Why.** One PR "repeated a full proof at six base merges and never reached Full" (08b5a14907). The tool was checked against 127 real base updates. "The six that checked a base update's conflicts found nothing" (steering 38).
**Cost.** An unmeasured chance of a bad automatic merge. The conflict review itself is on probation: "At 10 with none, the rule goes."
*Active, provisional · general · [workflow.md](../workflow.md#integration), tools/base_update.py*

### 4.15 A review that ends without a verdict counts as no review
**Rule.** A review with no recorded findings and disposition is void; free its slot and start a fresh one.
**Why.** "The only review of #208 stopped without a disposition" (3b657a2920). Sessions end without warning on usage limits.
*Active (tool-held) · general · [workflow.md](../workflow.md#review)*

### 4.16 A reviewed PR takes no new condition from a rule changed after its review began
**Rule.** Once review starts, later rule changes do not apply to the PR unless it cannot merge correctly without them, and the PR gains no new scope.
**Why.** Root made one PR meet a new records rule after its review, which "cost a reviewer session and a native run for a records-only commit" (a54ee66c15).
*Active · general · [root workflow](../root-workflow.md#integration)*

### 4.17 Reports carry findings only, briefly
**Rule.** A report lists only findings, each in one to three sentences: where (at the reviewed head), what it departs from, how it was found, the remedy. It adds one line naming what was compared, one per allowed exception, and the verdict. A re-check gives one line per earlier finding. Points about PR text or wording are one non-blocking line. PR bodies likewise name what changed and do not narrate the diff.
**Why.** "Every later reviewer and the implementer reads each report in full." The last 40 PR bodies ran to about 7,500 characters each, and every reviewer reads the body (11-12). Text-only findings produced "a 91-line fix for a false finding, three commits that reorder plain reads" (steering 37).
**Cost.** Less record of what was checked; the "compared" line is a claim, not proof (a tool's output truncation once dropped slices still listed as compared).
*Active · general · [review brief](../review-brief.md#report)*

### 4.18 One command validates and posts the report in the form the gates parse
**Rule.** A report has a fixed header (the reviewed commit or plan), exactly one attribution line and a closing verdict. One command posts or replaces it and refuses a body the gates cannot read or one signed off the review model. Parsers read only the report's header, never quoted earlier reports.
**Why.** A plan reviewer corrected its report by hand-written API calls, hit a host approval prompt, and its planner waited about 25 minutes for the owner (#1063). The parser once read every "Reviewed commit:" line, so "a re-check quoting an earlier report also accepted the earlier commit" (2e90e446c5). The PR template once showed an older report skeleton than the brief.
*Active · general · [review brief](../review-brief.md#report), tools/review_report.py*

### 4.19 Bind an acceptance to what was accepted, not to a commit or to comment text
**Rule.** A reviewer's acceptance of an exception is a machine-readable block that holds at later heads while the accepted record's key fields (or, for code, the code without comments) are unchanged. Rewording a reason or a comment keeps it.
**Why.** Acceptances bound to the exact head "forced four reviewer sessions beyond two stages" (steering 36). Acceptances bound to the full text, comments included, came "from a review finding with no measured reason"; in one loop "each comment fix voided the acceptance and … made another review due" (#1090). An acceptance bound to a global counter total went stale when another PR merged and removed a PR from the queue (#904).
**Cost.** An accepted exception can drift in substance through edits elsewhere; review covers those edits.
*Active · general · [rust-migration.md](../rust-migration.md#cleanup-records), #904, #1090, #1093*

### 4.20 Answer a finding instead of fixing it when a rule or the reviewed plan allows it; tag every fix
**Rule.** Fix each finding in its own commit or one per coherent group, ending with a `Found-by: review` trailer. Where a recorded rule, ruling or reviewed-plan decision allows what a finding reports, leave the code and answer it in one line of the status comment, naming what allows it. Disagreements go to the coordinator.
**Why.** Fixing review findings had grown to "334 active minutes … against 363 building" ten PRs; one PR took 63 fix commits and 3,296 lines, including "a 91-line fix for a false finding", and no rule let the author answer instead of fix (ADR 0051, #1090).
*Active · general · [workflow.md](../workflow.md#review)*

### 4.21 Reviewers settle policy questions from the record
**Rule.** A reviewer rules on a policy question itself from recorded decisions and cites the source. A question no record answers goes to the author, who asks the coordinator. The coordinator answers only author–reviewer disagreements, unanswered policy questions, and refusals a tool sends it.
**Why.** Routing every scope or policy question to root (10-07 rule) spent root's turns, the most expensive in the system; the owner approved the change on 11-08 (418ba29e01).
*Active · general · [review brief](../review-brief.md#policy-questions), [team.md](../team.md#review-loop)*

### 4.22 Run review beside CI and measurements, not after them
**Rule.** Request CI, mark the PR ready and start the reviewers in one step. Reviewers post when their review is done, without waiting for any run. Measurements review does not use run beside review.
**Why.** On 11-10 "eight reviewers each held a finished report with findings until a native run ended, five of them for a run that timed out" (1227a1becc). In 11 of 20 passes the author tied the ready mark to the CI result, and reviewers waited about 145 minutes in all (#1072). Per-PR speed counts gated review: about 105 of 150 blocked minutes came before the first review; beside review the block would have been 14 to 20 (ADR 0054).
**Cost.** A CI failure can arrive mid-review and joins the running fix round.
*Active · general · ADR 0054, [implementer brief](../implementer-brief.md#starting-reviewers)*

### 4.23 Write every standard down, including where it ends
**Rule.** Each standard a reviewer enforces is written, with its boundary: say explicitly what is not a finding. A rule applied only to touched lines judges identical code two ways and lets each fix create the next finding.
**Why.** "No text in docs/ says where unsafe ends." Reviewers applied a general convention to touched lines; the project's fidelity rule forbade the check that would settle it, so "each fix moved the boundary one caller out and wrote a new block, allow, record and safety text for the next review to read." That made 16 scoped reviews after re-checks on 8 of 19 PRs and 128.7 slot-minutes of fixes, and "none … found a difference the game can reach"; identical untouched siblings stayed as they were. With the boundary written, such findings fell from 27 to 0 and scoped reviews per PR to at most 2, while all 6 real aliasing bugs were still caught (#1090, steering 41). Writing down that reads with nothing between them may come in any order ended commits that only reordered reads (68cd7edaa2).
**Cost.** Writing and keeping the boundary; the replays cost 31 reviewer sessions.
*Active · general (the instance is Rust FFI) · #1090, [porting.md](../porting.md#where-unsafe-sits)*

### 4.24 Recorded exceptions do not settle themselves
**Rule.** For each departure from the rules that the PR records, the reviewer names the rule, ruling or issue that allows it, or reports it. A plan grants no exceptions either.
**Why.** Of the 22 departures no reviewer raised, 5 "were exceptions the implementer recorded in the PR body"; reviewers took a recorded reason as settling it (3d13d70a24).
*Active · general · [review brief](../review-brief.md)*

### 4.25 In tooling PRs, fix only defects that can change a result
**Rule.** For infrastructure PRs, a finding must be able to change a comparison, measurement or decision on the real host or CI. Hypothetical defects are recorded as known limits.
**Why.** One tool PR "grew from 150 to 560 tooling lines in five re-selections and caught no game defect"; its review rounds "fixed defects in the tool itself, mostly hypothetical on this host" (7629c65d54).
**Cost.** Latent tool defects; some later surfaced as failed CI runs.
*Active · general · [planning.md](../planning.md#cost-decisions)*

### 4.26 Comments describe the code, not the review
**Rule.** Comments say what the code does. No answers to a reviewer ("not a second copy"), no process words ("reviewed", "now", "no longer"), no dates.
**Why.** An audit found about 22 comments answering a reviewer and about 8 narrating history (#452); 33 were cut.
*Active · general · [porting.md](../porting.md#comments)*

### 4.27 Measure review by what independent audits find later, not by its findings
**Rule.** From time to time an independent agent compares merged code line by line with the specification and reports what review left behind per 1,000 changed lines. It also checks a sample of review findings for truth. Run such audits when the review rules, the review model or the kind of work changes, or after a defect reaches the main branch.
**Why.** Every review rule here was tested this way: 339 findings checked, 329 true, none changing game state (steering 37); residue of 0.23 to 2.1 minor departures per 1,000 lines across windows. Audits also found what review missed: a class of about 35 sites from a debug-only assertion, two reachable; a +24.6% speed rise one PR's plan had not measured (#1014). Audits became change-triggered on 11-25: "The last behaviour difference an audit found was on 2026-11-11; steerings 36 to 38 compared about 20 merged passes with the original and found none."
**Cost.** Four to eight audit agents per steering review.
*Active · general · [steer skill](../skills/steer/SKILL.md), 323633ed92*

### 4.28 Review's cost is the author's fix rounds, and a findings count measures reviewer attention
**Rule.** Budget review by the author's fix rounds (edits plus the rebuilds and checks each waits on), not reviewer minutes. Do not judge work by the number or share of findings of a kind: reviewers produce a roughly constant number per report, and removing one kind raises another.
**Why.** "Reviewers ran 14 of a PR's median 182 active minutes." Fix rounds were 23% to 31% of implementer time across three windows. With the stage and whole-PR rules, reviewer sessions per PR fell from 7.9 to 3.8, review fixes from 40% to 14% of first-reviewed lines, and active minutes per PR from 182 to 132 (steering 38). When one finding kind was removed (27 to 0), another rose from 4 to 17: "the share measures which kinds reviewers have time for" (#1073).
*Active · general · ADR 0051, #1073*

### 4.29 Author checklists did not remove findings; turn a finding kind into a gate only when the gate is precise
**Rule.** Do not expect a self-review checklist to stop findings reaching review. Make a recurring finding kind into a gate only when the gate meets a precision bar on held-out cases; leave the rest to the reviewer, who finds them in minutes.
**Why.** 70% to 85% of serious or medium findings "could have been settled before review" across four windows, and every correction aimed at that "did not move the share". Implementers settled 126 of 127 rows a tool listed, but 42 of 44 settleable findings were "kinds no tool lists". Reading the review procedure did not help (1.01 against 0.67 findings per 1,000 lines for readers against non-readers), nor did higher effort (1.34 against 0.65). Two gates met their bar and landed; three prototypes failed precision ("125 services … against one finding of each") (#1073).
**Cost.** Fix rounds stay at a quarter to a third of implementer time. Open case.
*Active · general · #1073, #1078*

## 5. Commits, pushes and the local check

### 5.1 Commit and push as you work; push a checkpoint before risk
**Rule.** Commit each coherent step under a title that names it, and push at each passing milestone. Before a long check, a handoff or an expected usage limit, push an unvalidated checkpoint to a draft PR with an override that records what is incomplete. This standing request overrides any host default that waits to be asked.
**Why.** Both root sessions before steering 7 "ended by usage limits" (3b657a2920). On 10-22 one agent "stopped at the usage limit with six commits unpushed" and another "without committing anything" (#350, #361). The Claude Code host tells agents to commit only when asked; the owner overrode that on 11-01 (b0f8c88172).
**Cost.** Checkpoints are unvalidated; drafts run no CI, so a checkpoint is "either verified or untested, never red".
*Active · general · AGENTS.md, [workflow.md](../workflow.md#commits-and-pushes)*

### 5.2 The local check runs exactly the cheap CI tier, read from the workflow file
**Rule.** One command runs every gate of the cheap CI job with the same pinned tool versions, reading its steps from the workflow file so the two cannot drift. It can run one step by name, and a seconds-long subset runs before a commit.
**Why.** The first local check (10-07) ran a hand-picked subset. On 11-10 "two pushes … failed Quick on the Python debt ratchet, which preflight did not run" (#866); from then it read every gate from the workflow.
**Cost.** A full run took 4 to 8 minutes before it was parallelised (5.4).
*Active · general · tools/preflight.py, #866*

### 5.3 Enforce the local check with a tree-keyed stamp and a pre-push hook
**Rule.** A passing local check writes a stamp keyed to the tree and base. The pre-push hook always runs a fast tier (commit-title check, formatter, linter) and refuses a non-docs push without a stamp. A checkpoint push to a draft may skip the stamp with a logged reason; a ready PR may not. Marking ready and requesting heavy CI also need the stamp. Draft PRs run no CI.
**Why.** Of 187 failed CI runs from 11-08 to 11-11, about 140 failed on gates that run locally; "58 of the 133 failed Quick runs … were the same branch failing the same step on its next push"; one branch pushed the same Clippy error five times in 11 minutes: "Agents use CI as the edit loop" (#920). The local check had existed for a day, but nothing enforced it, and failures continued at the same rate. Root's ruling kept checkpoints free: "saving work comes before validating it". After the stamp: zero ready-head Quick failures in a later session (#1103).
**Cost.** The local check became the biggest local cost: 418 of 1,618 implementer slot-minutes (26%) in one window (#1069). Hooks live in `.git/hooks`, so they are installed from tracked source by a tool.
*Active · general · #920, tools/preflight_stamp.py, tools/git_hooks.py*

### 5.4 Make the local check fast: parallel steps, longest first, stop on the cheap decisive failure
**Rule.** Run steps that only read the tree concurrently, longest first. Run the fast, often-failing step (here the Rust compile and lint) first and stop the rest when it fails, listing them as stopped; an option restores run-everything. Log every full run so its median can be watched.
**Why.** Sixteen serial gates had a median of 480 to 542 s, and a 30-second gate's failure was reported only after all finished. In parallel the median fell to 302 s and its share of slot time from 26% to 20.5% (#1069). Then 16 of 40 runs failed, 11 on the Rust checks (mostly Clippy, which the agents' own `cargo test` and `cargo check` do not run), yet those runs still took 251 to 571 s; stopping early cut them to 16 to 31 s in the proof (#1103).
**Cost.** About 10% more CPU; concurrent checks slow each other (265 s alone, 402 s beside one other, 544 s beside two), so the gain holds only at a low implementer count. An early stop hides other steps' verdicts until the next run.
**History.** On 11-10 the check deliberately ran every step after a failure to list all failures at once (#866); reversed for the Rust step on 11-27 (#1106).
*Active · general · #1069, #1103, #1106*

### 5.5 The local check must build what CI builds
**Rule.** For each artifact the heavy CI profile compiles or links, the local check compiles and links it too, for every target CI builds it against, or the gap is named and counted.
**Why.** Learned three times. Probes were compiled but not linked (#923). Then "4 of 41 failed `native` runs failed on harness C++ that a passing preflight never built" (compiled for one game only, never linked), about 170 of 1,618 slot-minutes; fixed by compiling and linking every adapter against both builds (#1072, #1079). Then probes compiled only at scenario run time failed CI a third time (#1104, open). A 32-bit lint job also omitted flags the local tool passes (#1098).
**Cost.** Up to 50 s per local run.
*Active, recurring · general · #923, #1072, #1104*

### 5.6 Keep gate inputs in tracked files, not in PR bodies or comments
**Rule.** Records a gate reads (lint carries, exception proposals) live in a tracked file on the branch, so the same tree gets the same verdict locally and on CI. Only a reviewer's acceptance lives in an attributed comment. A malformed record fails with one line naming the field.
**Why.** Gates read carries from the PR body, so the local check and CI disagreed for the same tree, editing the body started no new run, about 16 of 23 lint-policy failures were records the tool itself had printed and then failed for not being in the body, and malformed JSON crashed the tool (#921).
*Active · general · #921, [rust-migration.md](../rust-migration.md#cleanup-records)*

### 5.7 Check commit titles locally with the same pinned checker CI uses, and print the remedy
**Rule.** CI runs a pinned commit-title checker. A tracked commit-msg hook runs the same version and says what to do: the accepted prefixes, each bad character by position, the exact title for a base-update merge.
**Why.** "72 refused commits in 59 sessions whose refusal named no fix" (default merge titles, `fixup!` titles, guessed prefixes, non-ASCII characters); a refused merge stayed uncommitted and a chained push went out without it (fbc58bf1f2). Nine commit-checker CI failures were content a hook could see before the commit existed (#920).
*Active · general · .github/workflows/commit-checker.yml, tools/git_hooks.py*

### 5.8 Compare a branch with its merge base, not the moving base tip
**Rule.** Every diff-based gate (ratchets, growth and policy checks) resolves the base through `git merge-base`. A base that moved since the branch forked is then no reason to update the branch.
**Why.** CI passed the current base tip, so a PR behind the base reported rows the base later renamed as growth: one PR got 27 such errors (#855). Again on 11-13: after a large merge, drafts read its changes as lines they had removed, and each took a base update, a local check and a heavy CI run no conflict called for. Fixed in all seven base-reading gates (0c1c3bcd3c).
*Active · general · #855, fc5010d279, 0c1c3bcd3c*

### 5.9 Record which check found each defect
**Rule.** A commit that fixes a correctness or crash defect ends with a `Found-by:` trailer naming the finder (`review`, `scenario NAME`, `comparison TOOL`, `unit test`, `CI JOB`, `deep check`, `user`), in the final trailer block. Tally it periodically to see where checking pays.
**Why.** "Nothing records whether the harness, a reviewer, a comparison probe, a unit test, CI or the user found each defect" (#512). The first tally: review found 10 of 19 fixes, and an instruction-count comparison found the period's only regression. A trailer in its own paragraph is not parsed by `git interpret-trailers`. A rough count at 11-27: review 873, CI 135, comparison 79, scenario 60, unit test 32, user 6, deep check 5.
*Active · general · #512, [workflow.md](../workflow.md#commits-and-pushes)*

## 6. CI design

### 6.1 A cheap tier on every push; heavy profiles on request and in the merge gate
**Rule.** Split CI into a cheap tier that every ready-PR push runs (format, lint, unit tests, policy gates) and heavy profiles that run only on explicit request for an exact head and in the merge gate. A partial, skipped, cancelled, superseded or stale run never satisfies the merge gate.
**Why.** The owner, 10-07: "full CI does not to run every single push. CI should be run before merge." (ADR 0018). Before that, the full run started on every push, and agents repeatedly admitted runs and read logs by hand (#170).
**Cost.** Defects only heavy jobs see are found later, at the requested run or in the queue (6.4).
*Active · general · ADR 0018, [ci.md](../ci.md#requesting-ci)*

### 6.2 Keep the merge-gating run near 15 minutes with parallel jobs, never by dropping or caching results
**Rule.** Set a wall-time target for the merge gate and meet it with parallelism: build once, then shards and comparison jobs in parallel, and a report job that fails unless the union of shard results equals the full inventory. Do not drop, sample or cache test results to meet it.
**Why.** On 10-13 the full run took about 43 minutes on one serial job, only one PR could validate at a time, and root merged five PRs in 5.4 hours "mostly waiting on CI". The split gave 13.8 and 16.9 minute warm runs (#233). It drifted to a median 22 minutes by 11-24 (mirror stalls, a slow runner day) and was brought back to 11 (#1026, #896).
**Cost.** One full run peaks at 15 to 16 concurrent jobs, against the free plan's 20.
*Active · general · #233, #1026, [ci.md](../ci.md#jobs-and-profiles)*

### 6.3 Place each job before merge or on a post-merge cadence by what it catches and costs; a red cadence stops merges
**Rule.** A job that rarely catches anything and costs much, or fails on runner capacity, runs on a post-merge cadence (here after every fifth merge, run by a routine agent). A job whose failures keep slipping through runs before every merge. A red cadence stops all merges until fixed.
**Why.** Hosted macOS capacity cancelled 19 full attempts on 10-21 and cost root about 105 minutes, and macOS had caught no defect; the owner: "test macos like every fifth merge or something. not every time" (ADR 0018). The other way: compiler-warning jobs on the cadence failed 4 of 19 runs, 3 on warnings, and two stopped merging for 134 minutes, so they moved back before merge (#860).
**Cost.** A cadence failure is found up to five merges late and blocks everyone.
*Active · general · ADR 0018, #357, #860, [root workflow](../root-workflow.md#cadences)*

### 6.4 A check that first runs late keeps finding defects late; move a cheap equivalent earlier and prove it with a seeded failure
**Rule.** For each check that runs only in a later tier, ask which class of defect only it can see, and put the cheapest job that sees that class into the earlier tier. Prove the moved check fails on a deliberately seeded defect before relying on it.
**Why.** Learned four times: compiler warnings seen only on the cadence (#860); a lint that fires only with 32-bit pointers passed review, the cheap tier and the heavy run and first failed in the merge queue (#853); a test annotation checked only in the full run (#885), so that 3 of 4 queue removals on 11-10 and 11-11 were for checks that never ran before the queue (#904); a debug-only assertion caught only by the macOS Debug cadence, five merges late, because Linux built with both `-D_DEBUG` and `-DNDEBUG` (#911).
**Cost.** Each moved check adds a job or build flavour to the earlier tier, without lengthening its critical path.
*Active · general · #904, #911*

### 6.5 Support only the platforms CI tests; keep a dropped platform's unique coverage in a cheap proxy
**Rule.** A target is supported only if a CI job builds and tests it. When dropping a costly target, keep whatever unique coverage it gave (here 32-bit pointer width) in a cheap job, proved by a negative control.
**Why.** Windows x86 took 23% of paid minutes and, when it failed after a merge, stopped all merging; its one traced failure was a test holding 64-bit results. The owner: "is it unreasonable to drop windows x86 support? this is my project, so I can do what I want. it's caused us more problems than any other platform…" (ADR 0007). The docs listed Linux ARM as supported with no CI job; the owner: "fix the linux arm claim" (ADR 0044). A scratch-branch run showed the cheap 32-bit job failing on an injected width-dependent test (#896).
*Active · general · ADR 0007, ADR 0044, #896*

### 6.6 One heavy run per PR before review; later fixes queue on the cheap tier; a tool refuses repeats
**Rule.** A PR gets one heavy run before its first review. Review fixes and base updates after it go to the merge queue once the cheap tier is green at the head; the queue's merge-gate run covers every heavy job. A second heavy request is refused unless it names the failed merge-gate run it diagnoses. State in advance the measurement that would bring the second run back (here, two queue removals on a job the heavy run covers in one interval).
**Why.** A heavy run at the final head caught one PR's own defect in 28 while costing a median 14 to 19.5 minutes per PR, and was followed 0.8 minutes later by the queue's full run of the same jobs (#1026). From 11-12 to 11-24, 89 of 183 requested heavy runs followed a green one: $21.55 of $101.85, 26% to 33% of busy days' spend. After the written rule, 5 of 35 still repeated, so the tool gained the refusal (e9ee68e19e).
**Cost.** A defect in a late fix costs a queue removal and a retest of the PRs behind it.
*Active · general · [workflow.md](../workflow.md#checks), #1026, #896*

### 6.7 Classify docs-only changes by what reads a file, and hold every copy of that rule to one test
**Rule.** Files that no build, test or check reads are inert: a change touching only them skips builds and needs no PR and no local check. Define the list by readers, not file type (exclude docs a build packages), check both paths of a rename, and fail closed when an API file list may be truncated. Where the rule is implemented in several places (hook, workflow scripts, path filters), a test runs each copy on the same paths and requires identical verdicts.
**Why.** "A three-line roadmap edit should not wait for a full CI run" (723cf351e5). Deleting `README.md` skipped the browser build that packages it, because every Markdown file counted as inert (c4d7eb2f57). Only Markdown counted until 11-25, so 16 inert commits needed PRs, 11 for the PR template; the owner: "yaml is a markdown language the same as markdown. why can't it be committed as a doc?" (ADR 0043).
**Cost.** Every docs push still moves the base (8.2).
*Active · general · ADR 0043, [workflow.md](../workflow.md#change-types)*

### 6.8 Never re-validate a tree that already passed
**Rule.** Key a passing merge-gate result to the tested tree, ignoring inert files, and carry it to any new head or merge commit with the same tree. Post-merge pushes of an already-tested tree only refresh caches. A PR that changes only files the cheap tier reads runs only that tier.
**Why.** Post-merge pushes re-ran full validation of the tree the PR had just passed, about 138 runner-minutes per merge (#233). Docs commits between a full run and the merge forced full reruns; under strict branch protection every docs push forced each ready PR to rerun on an unchanged tree, with 64 docs commits against 34 code commits in three days (#283, #659). A PR changing only checker scripts ran a 22-minute full run where only the 8-minute cheap tier reads them (94c46e0de2).
**Cost.** Tree-comparison code in three workflows. A carried result in the merge group waits up to 45 minutes, so the queue's timeout must exceed that plus a full run.
*Active · general · [ci.md](../ci.md#carried-validation), #233, #659*

### 6.9 A workflow change gets a reviewed bootstrap run on its own definitions
**Rule.** A requested run takes its workflow definitions from the base and its scripts from the PR head, so it never tests a workflow change, while the merge queue would run the new definitions with write permissions. A PR that changes workflows therefore gets the coordinator's review of the workflow (including whether each tool it calls still works as open branches have it) and a bootstrap full run on its own definitions at the exact head, with nothing pushed after. Flip any setting the bootstrap needs for seconds, not until merge.
**Why.** "A requested run takes its workflow from base and its tools from the PR's head; three runs failed on that mismatch" (5b0b8427b8). A bootstrap left a setting unset until merge, during which every PR push ran heavy jobs and missed the status that admits it to the queue; restoring it once the plan job succeeded took 22 seconds (3b613f1a09). The cheap tier failed on every branch that predated a new repository-local action, because a `pull_request` run takes its definition from the merge but checks out the head (d2c5687c65).
**Cost.** One extra paid full run per workflow PR (a median 106 runner-minutes) and a coordinator turn.
*Active · general (GitHub Actions) · [root workflow](../root-workflow.md#ci-administration)*

### 6.10 A gate checks completeness, not only the absence of failure
**Rule.** The merge gate accepts only success on every selected job; a missing, skipped or cancelled shard fails. The shard aggregate fails unless the union of results equals the suite's listed inventory. Track the inventory itself (scenarios, cases, masks, known failures) and fail on loss or on mask growth.
**Why.** "Partial CI cannot report full success" (#171); unmatched selectors had silently omitted requested simulations. The inventory check rejects lost scenarios, grown masks and known failures without an open issue (#672).
*Active · general · #171, #233, #672*

### 6.11 Run long suites on CI runners, not the development host
**Rule.** Locally run the build, unit checks and the cases a change touches. The full integration suite runs on CI shards; run one case locally, by name, only to diagnose.
**Why.** One session spent 106 minutes on local simulation runs and 60 on local verification; a local full suite took 38 minutes against about 12 on CI (28bc400d07). The 485-scenario set was unfinished after 25 minutes on the idle host, wrote 55 GB and spent 34% to 52% of CPU time waiting on disk; one CI machine ran 186 scenarios in about 3 minutes (ADR 0020).
**Cost.** CI minutes; slower diagnosis of harness failures.
*Active · general · ADR 0020*

### 6.12 Very long checks run on request and at phase exits, on a frozen checkout, and do not block merging alone
**Rule.** Soak, sanitizer and similar hours-long checks run when the owner asks and once at each major phase exit, from a clean checkout of a fixed commit. A held shared lock means skipped, not passed. A failure alone does not stop merging: bisect the merges since the last clean run; a new divergence is a regression (8.5), an old one an issue.
**Why.** The owner found a six-hour check planned for every second merge: "did I agree to that!?" and chose "on request" (ADR 0017). A soak run on the live main checkout recorded 61 build failures after the checkout advanced mid-run (#503).
*Active · general · ADR 0017, [deep-checks.md](../deep-checks.md)*

### 6.13 Treat CI tooling as production code, and prove changed checks with seeded failures
**Rule.** Tools and harness code use one scripting language, pass pinned linters and a type checker, and type every function. Tests execute the workflows' own scripts with stubbed APIs and compare duplicated rules. When a check is added, moved or narrowed, prove it fails on a seeded defect before relying on it.
**Why.** `tools/` held about 55,800 lines of Python by 11-12. The owner: "Are we using uv, ruff, and ty? I always put those on my python projects" and "26k lines is a huge surface for bugs. any new python code should have type hints." (ADR 0037). Review found many workflow defects before they shipped (status provenance, cache keys, package installs). Negative controls proved the moved 32-bit checks (#896, #904).
**Cost.** Large test suites (7,877 lines for the CI tests); Python tests reached 268 s of the local check.
*Active · general · ADR 0037, tools/test-ci.py*

### 6.14 Privileged CI jobs run no candidate code, trust only their own statuses, and fail closed
**Rule.** Jobs that hold write permissions (status publishers, cache janitors, `pull_request_target` invalidation) check out nothing from the PR and consume no artifacts. They trust a status only if their own bot created it with this run's URL. Status writers for one PR share a non-cancelling concurrency group so a delayed writer never overwrites a newer request. A possibly truncated API list or malformed tree listing counts as "changed". Merge-group runs are never cancelled.
**Why.** Review found concurrent status writers that could overwrite a newer request (846ce8c845), a superseded publisher that could overwrite a newer status (a8887cad92, b83ea5812d), and a force-push race plus truncated lists that could classify the wrong head (c4d7eb2f57).
**Cost.** Complex workflow scripts. Cache-write scope shared with requested runs is acceptable only while every PR comes from the project's own agents.
*Active · general (GitHub Actions) · ci-request.yml, ci-invalidate.yml*

### 6.15 Evidence is exact-head CI runs and recorded commands, not local receipts
**Rule.** Proof that a change works is a CI run at the exact head plus the commands recorded in the PR. Do not build local evidence bundles, executable hashes or local paths into comments or docs.
**Why.** About 2,900 lines of tooling built local evidence bundles that no CI step read; agents spent about 20 hours producing and checking receipts and pasted 268 SHA-256 digests into comments in two weeks (#283). Retired on 10-18.
*Active · general · #283, [workflow.md](../workflow.md#records)*

### 6.16 Ratchet existing debt by item, against the merge base, and only for rules the code can meet
**Rule.** Baseline existing lint findings by item identity (not line number or token hash). Fail only on new items or larger magnitudes than the merge base allows; let improvements and one-to-one renames pass; baselines only shrink. Put a rule under the ratchet only if conforming code can meet it.
**Why.** The ratchet replaced telling agents the rules (11.4). The first ratchet also covered function length, nesting and complexity, which measure the original's structure; in one session it failed 46 cheap-tier runs, 1.8 per merged change, and caught no defect. Keys hashed block tokens, so any edit re-keyed rows. Dropping the three rules took recorded violations from 649 to 59 and failures from 1.8 to 0.455 per change (ADR 0024, #855).
**Cost.** About 590 violations the project's constraints require stay unenforced.
*Active · general (the dropped rules are project-specific) · ADR 0024, #855*

### 6.17 Exceptions to a ratchet need an independent acceptance, and awaiting one fails only at the merge gate
**Rule.** A lint suppression or growth exception is a tracked record (tool, site, reason, alternatives, retiring owner, retirement condition) plus a reviewer's attributed acceptance naming the full commit it read. It binds to the PR's own additions, not global totals. A record awaiting acceptance passes local and PR runs as pending and fails only in the merge queue; the queue tool refuses while any record lacks acceptance.
**Why.** An acceptance bound to totals went stale when another PR merged and removed a PR from the queue (#904). A gate awaiting review showed as a failed run (#921). One row needed acceptance four times as heads moved (#855).
**Cost.** Matching logic and review time per exception; the record tool once deleted other PRs' record files inside unrelated passes.
*Active · general · #904, #921, [rust-migration.md](../rust-migration.md#cleanup-records)*

### 6.18 Judge performance against owner-set ceilings on the merged branch, by instruction counts
**Rule.** The owner sets speed ceilings (here 1.6 times the original for play). Measure the merged tip periodically and attribute a rise over 3% to the PRs since. A PR on a hot path counts executed instructions at base and head, beside its review, and explains any rise before merge. On a shared, busy host, measure by deterministic instruction counts, with occasional quiet timed passes as anchors; never compare wall times across a hardware change.
**Why.** Per-PR wall-time gates needed a quiet machine: agents spent at least 7.6 hours waiting for quiet windows (#282), 27% of root's time in one session, and caught nothing. Instruction counts varied under 0.04% between quiet and loaded runs (#321); the owner picked "Counts per PR (Recommended)" (ADR 0040). Measuring only the merged branch let small rises go unattributed: three passes each added about 0.3% (ADR 0052). Counting before review blocked implementers 9% of their time; beside review the cost was a fraction (ADR 0054).
**History.** 3% per scenario (to 10-18), a 15% per-PR guard, merged-branch only (10-22, recorded as the owner's decision though the owner had asked "I don't understand. Should it?"), per-pass counts before review (11-24), beside review (11-25).
*Active · general · ADR 0014, ADR 0027, ADR 0040, ADR 0052, ADR 0054*

## 7. Flakes, caches and infrastructure

### 7.1 Retry an infrastructure failure once, logged; escalate the second; find a flake's cause before masking it
**Rule.** A runner or network failure (a step before any build or test, a lost runner) gets one unchanged rerun or requeue with a stated reason; a second failure at the same head goes to the coordinator. Keep flaky failures visible: no blind retry, mask or timeout change until the cause is known. Once the cause is proven to lie in code you must not change, allow a bounded retry conditioned on that code being unchanged, annotated in the run and counted. Timing-sensitive tests must not depend on sub-second wall-clock windows.
**Why.** Network scenarios hung in about 5.5% of simulation tiers from 11-05. The first ruling was "add no blind retry, log mask or production synchronization change". On 11-18 the cause was found: a thread race in the original game's own connection code, compiled unchanged into both builds. Root then allowed one retry per scenario run, only while those two source files equal the pinned original (checked at run time), with an annotation and a counter (#693). Timeout tests failed under host load averages of 10 to 14 (#835).
**Cost.** Until the cause was known, each hang cost a 20-minute cancelled job, a rerun and often a queue removal.
*Active · general · #693, #835, [workflow.md](../workflow.md#integration)*

### 7.2 Bound every inner wait well under the job's timeout, and make reruns read their own attempt
**Rule.** Every wait inside a CI job ends well before the job's limit and names what it waited for, so a hang yields a failure line instead of a cancellation. Aggregation steps read the latest attempt's artifacts, or rerunning failed jobs cannot turn a run green.
**Why.** Each harness wait lasted 1,200 s, equal to the job's 20-minute limit, "so the job was cancelled before the wait could report"; waits are now 120 s and name peer, marker and last log line (#693). A rerun shard passed but the summary job read attempt 1's failed report, costing a full 15-minute re-request (#881).
*Active · general · #693, #881*

### 7.3 Package installs switch mirrors on failure
**Rule.** Install packages through one shared step: bounded attempts that each move to a mirror not yet tried, wherever the sources name it, then a final attempt under the job's own limit.
**Why.** Learned four times, each fix covering fewer hosts or sources than the failures used: six runs timed out in apt at the 10-minute limit and were each called "not a code failure" with no issue opened (#529); installs failed four full attempts (#860); a fixed bound cut a slow 58 MB download (c28d760a39); the fallback rewrote only one mirror host while all attempts hit another (#1026), then missed one job's sources (#1063).
*Active · general · #529, #860, #1026, #1063*

### 7.4 Tools retry idempotent reads, never writes; a timed-out wait means "still running"
**Rule.** The CI tool retries GitHub reads a few times on 502, 503, 504 and spurious 401 errors. Dispatches, reruns, setting changes and comments are never repeated. A wait that reaches its timeout exits with a distinct code meaning still running and prints the command that resumes it.
**Why.** A brief loss of `api.github.com` made every running wait on the host exit at once (#860). A routine agent's wait stopped twice on a false 401 with a healthy login (#1063).
*Active · general · [ci.md](../ci.md#requesting-ci)*

### 7.5 Keep failure counts meaningful
**Rule.** A requested run whose PR head moved tested nothing current and ends cancelled, not failed. Deliberate negative-control runs use a branch prefix the failure counts exclude. Summary jobs that fail whenever any job fails are counted as cascades.
**Why.** Stale-head refusals, seven negative controls and cascades (about 110 of 332 failed jobs) all counted as failures, polluting the measurements agents steered by (#922).
*Active · general · #922*

### 7.6 A cache key covers exactly what determines the output; PRs restore, protected branches save; never cache results
**Rule.** Cache compiler outputs under a key that covers every input (compiler and toolchain, OS image, flags, pinned dependencies) and nothing irrelevant. Use per-commit keys with prefix restores so entries refresh. PR runs only restore; saves happen after success on protected refs. Never cache test results, expected outputs or executables. Measure cold, warm and bypassed runs before adopting a cache.
**Why.** The key hashed a workflow file that almost every PR edited, so the cache never hit on PRs (#79). A fixed key's first entry hit forever and was never replaced, so Windows rebuilt 12 packages on every job, and that download step caused three failures in two days (#699). A plan to share keys across runner images was dropped after review showed the content check returned a stale object when only the assembler changed (#1026).
**Cost.** Split keys miss more: five image versions in twelve days, and a build under 30% hits took 8.9 minutes against 1.5.
*Active · general · #16, #79, #699, #1026, [rust-migration.md](../rust-migration.md#compiler-cache)*

### 7.7 Bound total cache size, and save caches where the next consumer looks
**Rule.** A trusted janitor workflow keeps one entry per key prefix and total use under a budget (8 GiB under GitHub's 10 GiB). Save caches from the run that did the build (here the merge-queue run) under the commit the merge will push, so the post-merge push restores instead of rebuilding. Use restored package archives only after the signed index vouches for their hashes.
**Why.** Cache use was 10.3 to 11.0 GB against the 10 GB limit and eviction left one job with 561 of 567 misses (#233). Queue runs restored but never saved, so each post-merge push recompiled the same misses only to save them: 14.7% of spend. After the change post-merge push spend fell 84% (#896).
*Active · general · ci-cache.yml, #233, #896*

### 7.8 Watch header fan-in: an edited header many files include defeats any cache
**Rule.** When builds are slow despite caching, measure how many objects each change rebuilds. Keep frequently edited declarations out of widely included headers.
**Why.** A new worktree's first build took 17 to 22 minutes against 37 s warm. The obvious cause, a cold worktree, was wrong: port merges changed an input of a median 377 of 575 objects, because tables sat in headers 210 to 433 objects include. Narrowing them took those headers to 11 to 21 objects and the local build share of implementer time from 15.2% to 8.1% (#1070).
*Active · general · #1070, #1074*

### 7.9 Clean worktrees and build output with a tool that knows what is live
**Rule.** A housekeeping tool removes stale worktrees and output, keeping open PRs' checkouts, unpushed work, locked or referenced folders, live processes' directories and recent activity, re-checking each before removal. Keep output on the fastest disk in ordinary folders.
**Why.** Disk ran out repeatedly: 93 GB of per-worktree reference builds (#79); the new host's 220 GB disk overflowed (ADR 0047); the disk reached 5.8 MB free with 86 GB in worktrees, so a reviewer's `git worktree add` failed and an implementer stopped mid-fix (#710); 126 worktrees were left after a failed wind-down. Housekeeping once removed unpushed checkouts (8c3e61d6a4). Moving output to a hard disk behind symlinks made local scenario runs spend 34% to 52% of CPU time waiting on disk (ADR 0020); it moved back when a larger SSD arrived (ADR 0050).
*Active · general (disk figures host-specific) · ADR 0047, ADR 0050, tools/housekeeping.py*

## 8. Merging

### 8.1 Merge every PR through the merge queue, after trying it on a scratch repository
**Rule.** Use GitHub's merge queue, so each change is tested on the current base plus the PRs ahead of it and then merged. Drop the "branch must be up to date" requirement. Required checks must also report on `merge_group` events. Queue through a tool, never by hand merge, admin override or auto-merge. Try the settings on a scratch repository first and record how to turn the queue off.
**Why.** Before 11-10 merges were by hand: from last review to merge took a median 19 to 60 minutes, and of 53 full runs that did not pass, 14 were cancelled or refused only because the change or the base moved (ADR 0019). The scratch trial settled the mechanics in advance: a direct push to the base restarts every queued group; a required job skipped on `pull_request` leaves the PR mergeable; a failed entry is removed in about 30 seconds and the PRs behind it retested. Auto-merge was rejected because, with one shared account, a later push would not disarm it and an unreviewed head could merge (#1026). Later: "the merge queue itself cost nothing: no ready PR waited on another" (steering 37).
**Cost.** Queue runs cost paid minutes. A failure costs every PR behind it one more run. A failed queue run publishes only after its last job ends: 18 minutes for an error known after 80 seconds.
**History.** Strict up-to-date protection was dropped on 10-03 because each merge forced every open PR to rerun (#79), re-enabled on 10-22 after a merge broke the base, blunted by carried results on 11-02 (#659), and replaced, with hand base updates, integration PRs and the integrator agent, by the queue on 11-10.
*Active · general · ADR 0019, #860, [ci.md](../ci.md#merge-queue)*

### 8.2 Do not push to the base while the merge queue holds entries, and make direct pushes rare
**Rule.** Any push to the base, docs included, rebuilds every queued group. A pre-push hook reads the queue and refuses a push to the base while it holds an entry (and on a failed read). Commit the plan doc only at fixed points (measurement, change of course, wind-down).
**Why.** Learned four times. On 10-13 "any push … including a docs commit, fails other PRs' in-flight runs" (d162b66bfe). On 10-31, 24 docs commits moved the base in ten hours (08b5a14907). In one session 18 of 28 direct commits changed only the roadmap (ADR 0026). Root's refills then restarted eight queued PRs, one of which got three full runs in fifteen minutes (b4e7ca3d73). After the written rule root did it again (44d71d7ec8); the hook landed on 11-26 (3a6b54fbdb).
**Cost.** Docs edits wait; the coordinator carries queue state in a status comment meanwhile.
*Active · general · ADR 0026, [workflow.md](../workflow.md#change-types), tools/git_hooks.py*

### 8.3 Gate queue entry with a tool, and allow one retry after an infrastructure removal
**Rule.** The queue tool refuses a draft, a head whose cheap tier is not green, a PR whose newest requested run is red or still running, and missing acceptances, each with the remedy. After the queue removes a PR: a new head must contain the base and carry a local-check stamp; the same head may queue again only once, with a logged reason, for a runner or network failure; a second failure at that head goes to the coordinator.
**Why.** Of six failed queue runs in two days, four were avoidable: one PR entered over two requested runs that had already failed the same gate; another was queued twice more without a fix after a semantic conflict, each attempt failing seven jobs (#922).
*Active · general · #922, tools/ci.py*

### 8.4 Update from the base only for a conflict or a needed change
**Rule.** Do not keep branches current for its own sake; update from the base only to resolve a conflict or take a change the PR needs. Use a merge commit title the commit checker accepts.
**Why.** An owner-approved process review: "Drafts update from base only to integrate or clear a blocking conflict" (5cd1d5e9df). With merge-base comparisons (5.8), a moved base is no reason to update; the queue tests the combination anyway.
**Cost.** Semantic conflicts surface in the queue (as in 8.1's history).
*Active · general · [workflow.md](../workflow.md#integration)*

### 8.5 Stop merges on a confirmed regression, and roll the breaking merge back without asking
**Rule.** A red cadence or confirmed regression on the base stops merges. If only docs commits sit on top of the breaking merge, the coordinator force-pushes the base back to that merge's first parent with an explicit lease, keeps the old tip on a recovery branch, reapplies the docs, reports afterwards, and the work returns through a new PR. A runner, API or image failure is not a regression.
**Why.** On 10-22 a merge broke the base and the wind-down spent about three hours on it. The owner: "why didn't you fix it by removing 347 and allowing the next agent to fix it?" (ADR 0016).
**Cost.** A rewrite of shared history, needing force-push permission briefly. The docs-only bound blocked rollback twice when code had already landed on top (#709, #911).
*Active · general · ADR 0016, [root workflow](../root-workflow.md#rollback-procedure)*

## 9. Paying for CI

### 9.1 Measure spend per trigger and per job before changing CI
**Rule.** Before changing CI to save money, break paid spend down by trigger (queue run, requested run, post-merge push, cadence, bootstrap) and by job from the provider's usage data, then remove the largest leak. Report spend per merge. Size runners to the build's real parallelism, and use fewer, balanced shards when billing rounds each job up.
**Why.** A breakdown on 11-26: queue runs 38.8%, requested heavy runs 29.7%, post-merge cache refresh 14.7%, cadence 12.7%. Fixing the three leaks it showed (repeat heavy runs, the post-merge rebuild, a paid macOS fallback) cut spend from $1.460 to $0.707 a merge, 52% (#896). Earlier, per-minute billing rounded per job made six shards cost more than three balanced ones, and a Windows build that compiled with 4 parallel jobs ran on an 8-vCPU runner at twice the price (2a01b76a02, 1012801daf).
*Active · general · #896*

### 9.2 Assign paid runners per job through a setting with a free fallback, and watch flake rates when moving jobs
**Rule.** Each job class reads its runner from a repository variable (`runs-on: ${{ vars.X || 'ubuntu-24.04' }}`), so moving it is a settings change. Keep the jobs that set the merge gate's duration on paid runners. A job cancelled for lack of a hosted runner is not a red result: rerun it on the free runner at most twice, then let the next cadence cover it.
**Why.** The owner moved the repository to an organisation to use paid runners (ADR 0009). A trial moving three job classes to free runners (estimated 29% saving, jobs 1.7 times as long) was partly reversed the same day: simulation shards hung in 3 of 11 free runs against 3 of 75 paid; the owner: "you can restore the CI linux thing". A paid macOS fallback cost twenty times a 2-vCPU Linux minute and was ended; the owner kept the full Windows build before every merge: "i think windows version is the most important so i don't want to make that change." (ADR 0009).
*Active · general · ADR 0009, [ci.md](../ci.md#runners-and-variables)*

### 9.3 Measure where a merge's wait goes before optimising CI
**Rule.** Before changing CI to speed up merging, break a PR's ready-to-merged time into buckets from GitHub timestamps (review turnaround, fix rounds, waiting for the coordinator, base updates, CI runtime, CI failures, idle agents) and fix the largest.
**Why.** "CI and merging feel like the bottleneck" (owner, 11-02 and 11-05). The measurement found the passing full run was 9% of the wait and CI failures 4%, while idle agents were 29% and waiting for root to arrange the next step 18% (#686). Three weeks later the post-review wait was CI-dominated (a duplicated heavy run, slower full runs), so the answer changes and needs re-measuring (#1026).
*Active · general · #686, #1026*

## 10. Running agents: jobs, messages and sessions

### 10.1 Run long jobs in the background, end the turn only on a job that started, and never poll
**Rule.** Start builds, simulations, local checks and CI waits as background jobs, then end the turn; the host wakes the agent when the job exits. End a waiting turn only after the start call returned a job ID, and name the ID. Each agent runs its own jobs and never hands them to the coordinator. Do not sleep, poll in a loop, or detach jobs. Run short commands (linters, unit tests) in the foreground.
**Why.** The host blocked a foreground `sleep` 53 times in nine days; agents then used loops the host's cap killed, or wrapped sleep in `timeout` to evade the block. "One coverage agent spent 48 of its 113 shell commands sleeping, about 6.5 hours of a 7.4-hour run"; root polled output files 25 times and `gh run list` up to 41 times in one session (#531). Of 11 child turns that ended on a claimed running job, 8 had never started it, and those agents sat idle 39 to 69 minutes (ae3fd45dff). Root ran about 43 of its children's jobs after one child claimed it got no wake-up (08b5a14907). A reviewer ended its turn on a 17-second job that finished 2 s later; nothing woke anyone, and the report waited 97 minutes until the owner asked (5b5e0747ce).
*Active · general · AGENTS.md, [team.md](../team.md#background-jobs), #531*

### 10.2 Give every long background job an explicit timeout
**Rule.** A background job dies at the host's default limit (30 minutes here) unless the call sets one. Give builds, profiles and CI waits the maximum.
**Why.** A stocktake profile was killed by its own agent's 30-minute default on 11-13; a platform-cadence watch and an implementer's profile were killed the same way on 11-24, and only then was the rule written (63a7adc522).
*Active · general (the limit is host-specific) · [team.md](../team.md#background-jobs)*

### 10.3 Stop only your own process, by its ID, and record who sends kill signals
**Rule.** Stop a job only by the task or process ID you started. Never use `pkill`, `killall` or `pgrep -f` loops: several agents run the same tools on one host. Start long jobs under a small wrapper that records the sender of any termination signal.
**Why.** On 11-06, 17 background jobs died to SIGTERM in clusters: about 95 build-minutes repeated, six waiter sessions and about 27 agent turns, and the logs could not show the sender. On 11-24 the wrapper named one: another implementer's `for p in $(pgrep -f 'tools/preflight\.py'); do kill $p; done` had killed someone else's local check and the jobs chained behind it (#724).
*Active · general · #724, [team.md](../team.md#background-jobs)*

### 10.4 Expect lost wake-ups, and never let shutdown wait on a child's report
**Rule.** Assume a job's end may not wake its agent and a child's last message may not reach its parent. At each independent wake the coordinator makes one listing call; a cheap agent resumes any child idle on a finished job for over 30 minutes. Shutdown reads state from GitHub, not from pending reports.
**Why.** Four children ended turns on jobs that exited without resuming them: about 6 agent-hours, and a top-ranked PR held (a728d50781). A scan of 398 sessions found 479 completions left unread and 27 turns stranded (#710). On 11-24 a child's last report never reached root, root waited on it, and housekeeping, the plan commit and the final report never ran; 126 worktrees were left (808f67a6d7). A process-fix agent sat 171 minutes on a reviewer notice that arrived three hours late (#1091).
**Cost.** The listing call was made at only 2 of 5 and 2 of 8 independent wakes, so the rule leans on habit; 0 lost wakes in 55 sessions at the latest reading.
*Active · general (host-specific mechanisms) · #710, [team.md](../team.md)*

### 10.5 Messages between agents queue; they do not interrupt
**Rule.** Send agent-to-agent messages in a mode that waits for the receiver's turn to end, unless the sender means to interrupt. An agent whose tool call is cancelled as a message arrives reads it, reruns the call and carries on unless told to stop.
**Why.** The host's send defaulted to steering a running turn, and a steer arriving during a Claude Code tool call cancels the call. Three reviewers messaged one implementer within five seconds; its call was cancelled and it stopped, "waiting to be told how to proceed", until root restarted it (#860, 0ef341e341).
*Active · general (host-specific mechanism) · [team.md](../team.md#spawning)*

### 10.6 Message the coordinator only on events it must act on
**Rule.** An implementer messages the coordinator only when its PR merges or leaves the queue (one line), when a tool prints a line for the coordinator, for a question only the coordinator can answer, or for a stop it cannot work past. The coordinator writes no acknowledgement of a waiting notice. An agent finishing a process fix does not wake an idle coordinator.
**Why.** "Every child turn-end wakes its parent: 2,800 notices in the window, one root taking 54 in under two hours"; 209 of 291 child-started turns needed no root action (#941). "233 of its 397 messages only acknowledge a waiting child" (steering 37); 157 of 244 restated slot state (steering 38). After the changes in 10.7, restatements fell from 13 to 0.
**Cost.** The coordinator sees less, so the limits must live in tools (10.7).
*Active · general · [implementer brief](../implementer-brief.md#messaging-root), 67e6d8d009*

### 10.7 A tool holds the limits, not the coordinator's attention
**Rule.** Put the limits that define "in trouble" (review rounds, wrong model, elapsed counts) into the tool the worker must run at the step where it decides. The tool refuses past the limit and prints one line for the coordinator. Do not rely on the coordinator polling, or on the worker choosing to escalate. Test, rather than assume, which notifications the host delivers.
**Why.** Over 17 days, seven implementers in trouble ran 1.6 to 9.2 hours each, and the owner found three of them; about 317 slot-minutes in one session (#1091). The design assumed the host wakes root at every child turn end; it sent root a notice for 0 of 130 waiting turns, "false from the day it was written". The one agent that saw the count had no rule to act on it. The obvious fix, restoring the notices, would have added about 130 coordinator turns a session for nothing. The tool limit (#1092) closed the case: 0 void reports, 0 unapproved reviews past the limit, 0 stalls found by the owner over the next 9 merged PRs.
*Active · general · #1091, #1092*

### 10.8 Attribute every artifact in a machine-readable line
**Rule.** Every agent-written issue, PR, comment and review report carries `Agent: <path> | Model: <exact model> | Reasoning effort: <effort>`. Each field is one token, because tools parse it.
**Why.** The owner asked for it on 10-02 (ADR 0032). Tools later used it to void reviews from the wrong model (#1091). Paths with spaces broke the parser and made the ready tool refuse five PRs in one day (3996095e84).
*Active · general · AGENTS.md, ADR 0032*

### 10.9 Keep task state on GitHub: one current-state status comment per task
**Rule.** Each task keeps one status comment on its PR (or its issue before the PR), replaced at start, milestones and stop; append nothing. A milestone is a pushed checkpoint whose checks pass, a blocking failure or a handoff. Tracker issue bodies are their current list. On resume, read open PRs and their status comments first; where GitHub is newer than any local note, GitHub is right.
**Why.** Sessions end without warning and child reports get lost (10.4), so the PR is the reliable carrier. Appending turned trackers into logs: one tracker had "202 comments (285K characters) and a body that is still its seed list" (#452).
*Active · general · [workflow.md](../workflow.md#records), [start-development skill](../skills/start-development/SKILL.md)*

### 10.10 Wind down by actions, not a time box, and quote governing rules verbatim
**Rule.** When the owner pauses the project, finish the edit underway and save its state, start nothing new, do not wait on CI, leave queued PRs to merge, send each child its stop, write the checkpoint from GitHub, commit, clean up and report. A wind-down message copies the governing rules exactly from the current base rather than paraphrasing them.
**Why.** A broken merge cost a wind-down about three hours on 10-22; a 15-minute time box was added and replaced the same day by explicit limits on actions (2e3e42691f, 92588f34be). A wind-down message called a review unstarted that had been dispatched 40 s earlier (42972a002c). Paraphrased rules gave root two wordings to reconcile (11a5ab0dc7).
*Active · general · [wind-down skill](../skills/wind-down/SKILL.md), [root workflow](../root-workflow.md#automatic-rollback-and-wind-down)*

### 10.11 The coordinator's assignment is open-ended
**Rule.** Only the owner ends the coordinator's assignment. When listed work runs out, it plans more, on explicit triggers (fewer than three ready items, a phase exit, unplaced issues).
**Why.** Set when the restart skill was written (3457876832); steering watches for "Finite prompts: root stops when listed work runs out".
*Active · general · [start-development skill](../skills/start-development/SKILL.md)*

## 11. Docs and rules

### 11.1 The always-loaded agent file holds only what every agent needs, plus a routing table
**Rule.** `AGENTS.md` holds only rules that bind every agent and a table that maps each task ("When you are …") to the one doc or skill to read. Role guidance lives in briefs. Docs do not repeat each other except brief reminders of costly rules.
**Why.** Every agent pays for every word. By late October `AGENTS.md` had 6,248 words. The owner: "agents.md is waaay too verbose… if information does not apply to every single agent, then it should be moved out of AGENTS.md. a routing table can direct the agent to the location of that information when the agent is doing a task that needs that information." and "avoid duplicated info", "simplify the language too." (10-30, ADR 0048). It was cut to 529 words. On 11-06 the whole rule corpus was 1,472 lines with 531 obligations, and "agents spent about a third of their time reading it" (#738).
**Cost.** One more file read per task. It regrows: 1,170 words by 11-12, cut to 871, 907 at 11-27.
*Active · general · ADR 0048, #597, #738*

### 11.2 Each rule lives in one place; check every cut for rules lost from all homes
**Rule.** Put each rule once, in the doc its routing row names, and link to it elsewhere. A commit that removes or moves a rule names its new home or the check that now enforces it. After a cut, an independent reader compares every normative sentence before and after.
**Why.** An audit found 13 duplicate rule groups in `AGENTS.md`, one list three times and one rule four (#452); another found 45 obsolete, duplicated or contradicted rules (#738). On 10-24 a fresh reviewer of a rewrite "found five loosened and several lost clauses" (935a3b9e9e). In a parallel cut on 11-12, two rules "were cut from both of their homes at once, each writer naming the other's file"; nine rules were restored (93bed4d16a).
*Active · general · [workflow.md](../workflow.md#records), #452, #738, 93bed4d16a*

### 11.3 Apply a removal test; a cleanup must end smaller than it started
**Rule.** For each rule ask what goes wrong if the line is deleted. Keep it only if an agent would act wrongly without it and nothing else would catch that. Delete rules a hook or CI already enforces, descriptions of tool behaviour, one-incident rules for cases that have not recurred, repeats and scaffolding. When a rule fails, rewrite or remove it rather than adding a counter-rule.
**Why.** An early rewrite in the 11-12 docs cleanup grew the docs, because its brief said to keep every rule an agent needs. The removal pass that followed cut the rule docs from 223,860 to 142,332 bytes (−36%) and the roadmap from 99 to about 42 KB. Each removal commit lists every cut line with its reason (668522ed53, 3f2afbe378). The docs still regrew: 211,995 bytes by 11-27, with the review brief tripled. "Every incident added a rule and nothing removed one" (#939).
**Cost.** Mistaken cuts (nine restored). A proposed per-doc size budget was not built.
*Active · general · [steer skill](../skills/steer/SKILL.md), [navigate skill](../skills/navigate/SKILL.md), #939*

### 11.4 Move rules from prose into tools that do, refuse or show; local hooks need a server-side backstop
**Rule.** Prefer, in order: remove or relax the rule causing the problem; have a tool do the thing, refuse the wrong thing with the remedy, or show the state; give the agent a way to do what it is already told; only then add a rule. When a check lands, delete the prose it retires in the same PR. Local hooks can be skipped (`--no-verify`) and admin bypass is total, so a rule guarding the main branch needs a server-side check or an after-the-fact audit.
**Why.** See lesson 1 of the summary: local checks (#920), one heavy run per PR (e9ee68e19e), no pushes during the queue (3a6b54fbdb) and review limits (#1092) each held only after a tool refused. #939 lists 35 more rules a check could hold. Replacing restated rules with check names began on 11-08 (5f27293a53).
**Cost.** Each candidate is a small or medium tools PR with tests; refusals need logged override paths.
*Active · general · [fathom skill](../skills/fathom/SKILL.md), #939*

### 11.5 Use content rules, not length caps
**Rule.** Give each kind of document a list of what belongs in it and what goes elsewhere. Do not cap it by line count.
**Why.** The roadmap sat at its 200-line cap, so each of three pause commits trimmed other content to fit, and one deleted a steering review that the restart and steering skills read (414ff1daab). Caps on issues, PRs and component entries "push authors to drop needed facts once a document hits its number" (987af0b0be). Caps were tried again for the ready queue and removed again (0cc76ca0ff).
*Active · general · 414ff1daab, 987af0b0be*

### 11.6 Write rules plainly: target behaviour, no history, no shorthand
**Rule.** State each rule as the behaviour wanted, in plain, complete words. Keep dates, incident histories and approval tags out of rule docs; reasons go in ADRs and commit messages. Define jargon or avoid it.
**Why.** An audit found "canonical" used 307 times and "shell" 497 times undefined, and bullets up to 1,960 characters with incident statistics inside the rule text (#452). Dated "(user, date)" tags let agents cite rules by date and approver (1.3) and were stripped (4f8f4978ae).
**Cost.** Rule docs lose their inline reasons, which is why this report exists.
*Active · general · #452, [docs/adr/README.md](../adr/README.md)*

### 11.7 The plan doc is current state, updated in place
**Rule.** The roadmap is forward-looking state, not a log. A finished item becomes one row with its issue, PR, commit and metrics; evidence stays in PRs. Each steering review replaces the "latest actions" section, first moving any action that still stands into its owning doc or an ADR. Do not keep a second list beside a tracker.
**Why.** A section of standing steering actions went stale and contradicted newer docs, while the restart skill told root to apply it first. One tracker had 202 comments and a stale body (#452). "A second ledger beside #156 would be a second list to maintain" (#890).
**Cost.** Tools that parse the roadmap make cuts risky.
*Active · general · [workflow.md](../workflow.md#records)*

### 11.8 Mark new rules provisional, with a sample size and a reader
**Rule.** Mark an untested rule provisional and name the sample that will judge it ("at 10 with none, the rule goes"). Each review judges every standing correction as applied, slipped, reinterpreted or harmful, with its cost against what it caught. One interval does not justify a standing order.
**Why.** Rules added after single incidents stayed unrevisited (cd1c3bde22, e68ea49b66). Steering 37 found "almost none of eight provisional items measured" (93b4b97bbe); a provisional mark needs a named reader (12.3).
**Cost.** Review time each interval; several provisional marks have stood unjudged since 11-12.
*Active · general · [steer skill](../skills/steer/SKILL.md)*

## 12. Correcting the process

### 12.1 A separate steering review audits the coordinator and judges its own past corrections by cost
**Rule.** Periodically (here when the owner invokes it) a separate agent reviews the coordinator's work since the last review: transcripts, git, CI and issues, plus independent audits of merged work. It judges each standing correction as applied, slipped, reinterpreted or harmful, with its cost against what it caught, ranks problems by cost, and corrects course in one docs commit whose message holds the findings. It corrects directly only what needs no diagnosis and opens a root-cause case for the rest (12.3).
**Why.** Added on 10-07 (3457876832). A retrospective of the first 13 reviews made steering judge its own corrections for harm (19c42fe5b0). Steering did not judge rule changes made between reviews, so owner-directed changes "could be reverted as drift"; it now judges every rule change since the last review (bcbfa60afb). It watches for wheel-spinning, docs turning into logs, rules slipping, template drift, work in progress creeping up, finite prompts, artificial hurdles, shell workarounds, running dry and debt recurring.
**Cost.** One long review plus four to eight audit agents each time; 41 had run by 11-27.
*Active · general · [steer skill](../skills/steer/SKILL.md)*

### 12.2 A navigation review checks the course itself against a fixed destination
**Rule.** A rarer review judges goal, phases, rules, metrics, pace and autonomy against one fixed statement of the destination, at the scale of areas and weeks. It fixes each failure at its source, rewriting or removing a failing rule rather than adding a counter-rule, and keeps extrapolated arrival dates out of decisions.
**Why.** Steering held root to the course, and nothing checked the course: "A steering review narrowed the goal on 2026-10-03, and later reviews held root to that narrowed goal, so the plan, rules and metric drifted unchecked until the user caught them by hand" (898a78b05c). "The arrival date is an extrapolation agents get wrong" (7d9f84f009).
*Active · general · [navigate skill](../skills/navigate/SKILL.md)*

### 12.3 Take a recurring failure to its cause before fixing it, prove the fix, and leave a number to watch
**Rule.** A recurring or costly process failure becomes a case issue: the problem in countable form, its cost over a named window with the query that counts it, what was tried, and what the fix must not change. A dedicated agent collects every instance and every non-instance, states the cause as a mechanism that separates them with alternatives ruled out, fixes the kind of problem rather than the instance, proves the fix on past cases against a pass bar written before the run (held-out cases included), and lands it with the number to watch, its current value and the value at which the fix has failed. The next review reads the number and closes the case or sends it back. The finder ranks and opens cases; it does not write the fix in the same pass.
**Why.** "Steerings 32 to 36 each reported reviewed code that broke porting, and each answered by naming the latest examples in a brief; the user had to lead steering 36 to the cause by hand" (b020423c0e). Tool work handed to root was never done: one tools batch was never dispatched, and steering 37 "found almost none of eight provisional items measured" (93b4b97bbe). "Each layer checked that the one below complied and none checked the result" (b51e885715). Results: of ten cases opened, four closed on their numbers, two are holding, one fix failed its number and was sent back (Appendix C).
**Cost.** About 14.5 agent-hours for four cases after one steering review; proofs cost replay sessions (31 for one case) and are capped at less than the problem costs in one interval.
**History.** A process-review skill (11-12) counted repeated calls in transcripts and stopped at proposals; fathom replaced it on 11-25. A first attempt to make steering fix causes was pushed while under discussion and reverted (1.9). Root once opened a case and started its agent on its own, which the owner did not want; it was stopped (#1082).
*Active · general · [fathom skill](../skills/fathom/SKILL.md), #1067, ADR 0053*

### 12.4 Treat the obvious explanation as a hypothesis
**Rule.** Count every instance, including those where the failure did not happen, and rule out alternatives with evidence before accepting a cause.
**Why.** The first account was wrong or incomplete in most cases. Lost wake notices were "half right. The suppressed notice is real, but it is not the cause" (#1091). "The worktree being new is not the cause"; header fan-in was (#1070). Neither reading the review procedure nor higher effort reduced findings (#1073). Root's account of one loop was wrong in three statements (#1082, #1090). More Python tests were not why the local check was slow; running every step after a fast failure was (#1103).
*Active · general · #1070, #1073, #1090, #1091, #1103*

### 12.5 Change a rule on the whole population, not one example
**Rule.** Do not change a standing rule from one example or transcript. Measure it over every instance in a window first; withdraw a change whose premise fails.
**Why.** Steering 36 changed the review brief and group size "after reading one reviewer transcript". Over all 30 source reviews, "every reviewer received the brief and the porting rules, 27 ran the inventory tool … and for each of the 22 departures the audits found a reviewer had both the Rust line and the original's on screen." Withdrawn the same day; the measured causes then produced plan review and the two-reviewer split (224d820512). The review-group size came from one PR and "has never been measured" (aa7de6d8c7).
*Active · general · 224d820512, aa7de6d8c7*

### 12.6 Rules compound: check what they do together
**Rule.** When adding a rule, work out what it does in combination with the existing ones (reviewers per PR, stages per PR, triggers for further work) and decide that number explicitly.
**Why.** Group size times two reviewers per group gave "eight first reviewers on a four-group PR", which "was never decided as a number" (aa7de6d8c7). The acceptance stage "came from two rules meeting" (4.8). "Queue when every reviewer accepts" met a stricter review model that almost never accepts and produced unplanned rounds (4.9). One review loop needed three rules together: an unwritten standard, text-bound acceptance, and a review triggered by the previous fix (#1090).
*Active · general · ADR 0051, #1090*

### 12.7 Every gate must earn its keep
**Rule.** For each check, gate, review stage or rule, measure what it caught against what it cost (agent hours, CI runs, parked PRs). Relax or remove one whose cost exceeds its catch. A gate says what happens on a miss.
**Why.** "The Clippy ratchet failed 46 Quick runs and caught no defect" (7e3986a83d). "Five of the checks they added had caught nothing", and 4 of 8 real-job failures came through a gate's own defect (5b0b8427b8). The acceptance stage ran 11 sessions and found nothing (3a2d52b870). One new gate cost 53.7 slot-minutes of rework its proof had not measured (#1073).
**Cost.** Removing a gate risks the class it guarded; periodic audits cover that (4.27).
*Active · general · 7e3986a83d, 5b0b8427b8*

### 12.8 A threshold needs a measured noise basis
**Rule.** Before setting a pass/fail line on a measurement, measure its run-to-run noise under the conditions it runs in. Prefer deterministic measures.
**Why.** "Speed caps sit inside run-to-run noise (Grok 1.27-1.30 on unchanged code against a 1.243 cap)" (b419a3c913). Speed moved to instruction counts (ADR 0040). Even counts had noise: a +0.44% shift traced to clock jitter in a null video driver.
*Active · general · b419a3c913, ADR 0040, 19c42fe5b0*

### 12.9 Account for every minute of a worker's time by activity, and rank fixes by it
**Rule.** Time each implementer's slot by activity (editing, local checks, builds, CI waits, review fixes, queue, base updates, idle) from transcripts and PR timelines, and rank process problems by the minutes they take. Build one shared transcript reader.
**Why.** One window's 1,618 slot-minutes: editing 28%, local checks 26%, builds 11%, speed counts 9%, queue 9%, base updates 6%, waits 11%. That ranked the first five fathom cases; by two reviews later editing had risen to 47.3% while builds fell to 8.1% and speed waits to 0.5% (d232230476, 82b78da56a). "13 sessions in 14 days asked for a transcript or process review and each rebuilt a reader" (80c4f2c42e).
*Active · general · d232230476, 80c4f2c42e*

### 12.10 Measure pace per running hour, toward the end state, with a versioned metric
**Rule.** When people run a project in sessions, measure rates per hour in which work happened (here any hour with a commit on any branch); pauses are the owner's schedule, not slowness. Measure progress as distance to the end state, not activity, and project from the fall of what is left. Version the metric, keep its algorithm stable, recount old endpoints with the same version, and report corrections apart from progress.
**Why.** Per-day rates "listed the user's pauses as gaps in which no PR merged, and agents asked how to go faster kept answering with the hours the project was not running. The user has corrected this more than once" (ff6f2b9300). Projecting from finished lines "gave 285 running hours where the lines left gave 680" (e04d55031e). A metric counted deleted glue as retirement: five PRs "reported 2,523 retired lines and retired 11 lines of original C++" (b419a3c913). A diff algorithm whose alignment shifts with unrelated edits made two navigations in a row read progress as going backwards (#978).
*Active · general · AGENTS.md, ff6f2b9300, #978, ADR 0022*

### 12.11 Take stock on a merge cadence
**Rule.** The coordinator measures progress and profiles at a fixed merge interval (here every 12 merges), not after every few.
**Why.** Stocktakes ran every second merge, so a four-line change triggered a full stocktake and profile that also took a slot. The owner told the agent to pick a number from the range and then moved it to 12: "skip this and move it to a 12 integration cadence." (ADR 0013).
*Active · general (the number is project-specific) · ADR 0013*

## 13. Rewrites, ports and migrations

These lessons apply to projects that reproduce or replace an existing system. Most repositories can skip this section, though 13.2 and 13.4 hold for any test suite.

### 13.1 Pin the original as the executable specification, quirks included
**Rule.** The pinned original defines correct behaviour, bugs and oddities included. Improvements are filed and wait (3.9). Do not follow upstream.
**Why.** A single changed random draw desyncs multiplayer, and the project "needs one answer to 'what is correct?' that no agent can argue with". The owner: "the original project's priority is to remain faithful to the original game, even if it's 'worse' than it could be." (ADR 0002). "Keeping that original commit fixed would give every comparison a stable meaning" (ADR 0030).
**Cost.** Known defects are reproduced on purpose. Moving the pin costs more each week.
*Active · general for rewrites · ADR 0002, ADR 0030*

### 13.2 Never change the code and its expected result in the same change to make a check pass
**Rule.** A change may alter the code's behaviour or the oracle's expected results, not both. Repair a fixture's input, not its expected output, and explain every changed expectation in the PR.
**Why.** A founding rule (6ced7c097e): it keeps the oracle independent of the code under test.
*Active · general · AGENTS.md, ADR 0002*

### 13.3 Judge correctness by comparing state on shared scenarios, not by green CI
**Rule.** Run the original and the candidate on identical inputs, decode their outputs and compare them field by field. A masked difference needs a listed reason; a known bug is an open issue, not a mask. Extend one shared harness rather than building a comparison tool per component.
**Why.** Upstream tests covered utilities, not the simulation, and "Equal random state does not prove equal trains or cargo" (ADR 0033). The founding rules had no mandatory harness; after about 30 ports went to utilities with no evidence path for game logic, the 10-03 steering made the harness the required evidence (923f697159).
**Cost.** About 83,700 lines of tooling by merge 120.
*Active · general for rewrites · ADR 0033, #77*

### 13.4 Every cited check runs in default CI, and every new check names what it alone catches
**Rule.** A check that a doc or PR cites as evidence runs in default CI and fails when its target is missing; an opt-in profile is not evidence. Each new test, fixture or checker names the behaviour existing checks cannot distinguish; one that names none, or compares an operation with itself, is deleted. Tests check production code against an independent expectation, never source or doc text.
**Why.** "Three cited reference probes never run in CI (#210)" (3b657a2920). "Evidence plans listed coverage matrices instead of naming what existing checks miss: 1,858 tooling lines for 1,241 lines retired" (08b5a14907).
*Active · general · [porting.md](../porting.md#evidence), [review-evidence-contract skill](../skills/review-evidence-contract/SKILL.md)*

### 13.5 The specification is observable behaviour, not the original's structure, and target-language idioms that change behaviour are bugs
**Rule.** Preserve decisions and the order of observable effects, not function boundaries; code may be restructured. Do not import the new language's idiomatic "improvements" when they change behaviour.
**Why.** Saying the original's functions were the spec "led agents to keep long functions and suppress the length lint citing the original function" (2e45d51766). A thread-local port made two threads see different town counts (ADR 0041). Returning a C++ class across the FFI gave wrong results on Windows only (ADR 0042). Pools keeping first-free-slot IDs are "the first thing a reader used to Rust would want to 'fix'" (ADR 0038).
*Active · general for ports · ADR 0038, ADR 0039, ADR 0041, ADR 0042*

### 13.6 Replace in place, whole components at a time, with no fallback build
**Rule.** Swap components inside the working product rather than building a parallel one, so the original is always there to compare against. Move a component's state and control flow together; a fragment that leaves the state behind is only a named stepping stone. Do not keep a compile-time fallback to the old code.
**Why.** The owner proposed it: "replace modules in openttd with rust in-place one at a time?" (ADR 0029). A fallback switch meant "no original line could be deleted": 2,369 switches and two CI builds spent on code the Rust game did not run (ADR 0001, #581). The owner: "of course the code will eventually be retired. we are REWRITING." Fragment ports kept data in C++ "behind one setter per field" (07c0d2e2e8).
**Cost.** A large interop layer (13,520 boundary lines at merge 120).
*Active · general for migrations · ADR 0001, ADR 0029, ADR 0036*

### 13.7 Order the work so each step shrinks the next
**Rule.** Sequence phases so what lands first reduces the cost of what follows, not by phase number.
**Why.** Storage drafts "touched 140 to 210 files to remove between 30 and 900 lines net", while readers of that state had removed about 7,700 net lines against storage's 3,150; each reader already ported is one less consumer to re-glue. The owner asked "does it make more sense to re-order the phases if doing readers first makes storage easier?" and approved (ADR 0003).
**Cost.** Five storage drafts closed to be redone.
*Active · general for migrations · ADR 0003*

### 13.8 Tests of unported code stay in the old language
**Rule.** Write new tests in the new language. Do not convert an old-language test of old-language code early; it retires inside the port of the code it tests.
**Why.** Early moves delivered 27 of 951 and 154 of 836 expected lines and lost or weakened six observations; one four-file move added 29 lines of C++. The owner: "the C++ tests of C++ code should not be converted to Rust" (ADR 0023).
*Active · general for migrations · ADR 0023*

### 13.9 Measure progress as net legacy code removed, counting tools, tests and glue
**Rule.** Progress is the net fall in legacy-language code across the whole repository: product, glue, tools and tests, with comments and blanks excluded. The interop layer must not grow without an accepted reason.
**Why.** The old measure "left out 16.6 thousand lines of C++ test programs under tools/"; six storage drafts removed 3,237 lines of game C++ and added 1,037 of test C++ (ADR 0022). The owner dropped blanks and comments from the count ("that seems really dumb") and bounded it: "removing glue code is a factor not the whole point." (ADR 0022).
*Active · general for migrations · ADR 0022, #223*

### 13.10 Give agents one tool to read the reference
**Rule.** One command reads the pinned original by commit from any worktree and refuses if the reference checkout is dirty or at the wrong commit.
**Why.** "210 failed calls in 159 sessions used the relative reference path from a worktree, and in at least two a failed cd made a grep read the fork's own src/ as the original" (bc6b22a2e5).
*Active · general for rewrites · bc6b22a2e5*

## Appendix A. Decisions tried and reversed

| Tried | When | Replaced by | Why it was reversed |
| --- | --- | --- | --- |
| Full CI on every push | to 10-07 | Cheap tier on push, heavy on request and before merge (6.1) | Owner: "CI should be run before merge." |
| Strict "branch up to date" protection | 10-03 off, 10-22 on, 11-10 off | Merge queue (8.1) | Every merge forced every open PR to rerun. |
| Integrator agent between implementers and merging | 11-08 to 11-10 | Merge queue; implementers own their PR (2.2) | The queue did its job; relays cost root's turns. |
| Reviewers commit their own fixes | 10-07 to 11-08 | Reviewers report, authors fix (4.3) | Root's verification of the fixes rejected nothing; owner direction. |
| Same reviewer across a PR's rounds | to 10-07 | Fresh reviewer per round (2.9) | Finished reviewers stayed open; root edited host state to free slots. |
| Acceptance stage after the re-check | 11-10 to 11-11 | At most two stages (4.8) | 11 sessions, no defect found. |
| Review groups of about 1,000 lines | 10-20 to 11-24 | Two reviewers on the whole PR (4.7) | Never measured; reached 8 reviewers on one PR; two whole-PR reviewers found most of the same and more. |
| Fresh reviewer for every post-re-check fix | 11-18 to 11-24 | Re-check is the last review (4.9) | Later rounds found little; audits found the unreviewed fixes sound. |
| Acceptance bound to exact head, then to full text with comments | 11-08 to 11-26 | Bound to the accepted record or code (4.19) | Each comment fix voided it and made another review due. |
| Per-PR wall-time speed gates | to 10-22 | Instruction counts beside review (6.18) | Needed a quiet machine; 7.6+ hours waiting; caught nothing. |
| Speed checked on the merged branch only | 10-22 to 11-24 | Per-pass counts, first before review, then beside it | Small rises went unattributed; counting before review blocked 9% of implementer time. |
| Implementer cap not counting waiting implementers | 11-10 to 11-13 | Waiting implementers keep their slot (2.4) | 5.2 sessions on 4 cores; compile steps 70% slower. |
| Waiting implementers given new work | 11-08 to 11-11 | Fresh agent instead (2.5) | Owner: "terrible decision". |
| Steering audits on another model family than root's | 10-20 to 11-11 | Audits on the parent's family | Owner's choice after Opus reruns widened findings; reason otherwise not recorded. |
| Lint ratchet on function length, nesting, complexity | 11-06 to 11-09 | Ratchet only rules faithful code can meet (6.16) | 46 failed runs, no defect caught. |
| Owner decisions binding on every agent | 10-14 (90 minutes) | ADR ownership; agents may change agent rules (1.3) | The pause applied only to its session; "my decisions don't matter! if my decisions are wrong then they need to be corrected!" |
| Selecting work by existing test coverage | 10-02 to 10-03 | Rank by what it removes; whole components (3.4) | Tooling grew as fast as code; little retired. |
| No mandatory comparison harness | 10-02 to 10-03 | Shared scenario harness as evidence (13.3) | No evidence path for game logic. |
| Compile-time fallback to the old code | 10-02 to 10-31 | No fallback (13.6) | No original line could be deleted. |
| Length caps on docs | to 10-26, again briefly 11-11 | Content rules (11.5) | Caps deleted needed content. |
| Paid macOS fallback runner | 10-22 to 11-26 | Free runner, rerun twice, then the cadence (9.2) | Twenty times a Linux minute. |
| Three builds on the post-merge cadence | 10-26 to 11-10 | Back before merge (6.3) | Their failures stopped merging; the move back raised cost without saying it reversed a decision (1.5). |
| Local evidence receipts and archives | 10-07 to 10-18 | Exact-head CI runs (6.15) | 2,900 lines no CI read; about 20 agent-hours. |
| Local check runs every step after a failure | 11-10 to 11-27 | Stop on the fast decisive failure (5.4) | Failed runs waited out the slowest steps. |
| Build output on a hard disk behind symlinks | 11-05 to 11-23 | Output on a larger SSD (7.9) | Disk waits; then the owner added an SSD. |
| Tools batch as each interval's first dispatch | 11-13 (same day) | Batch chosen by measured cost (3.7) | "One interval does not support a standing order." |
| Process-review skill that stopped at proposals | 11-12 to 11-25 | Fathom: cause, proof, number to watch (12.3) | Proposals handed to root were not carried out. |

## Appendix B. Failures that recurred

Each was learned more than once before a fix held. The pattern in almost all of them: the first fixes were prose, and the fix that held was a tool, a measured limit, or a removed rule.

1. **Agents attributing their own choices to the owner.** 15 corrections in 12 sessions; ADR 0003, ADR 0027, a ban recorded as the owner's and reverted in ten minutes (1.4).
2. **Local checks that do not match CI.** A missing ratchet (#866), no enforcement (#920), probes not linked (#923), adapters built for one target (#1072), run-time probes (#1104, open), a 32-bit lint missing flags (#1098) (5.2, 5.5).
3. **Checks that first run late.** Compiler warnings on the cadence, a 32-bit lint and a test annotation first seen in the queue, a debug-only assertion five merges late (6.4).
4. **Review series with no end.** The acceptance stage, groups times reviewers, post-re-check reviews, records reviews acting as full reviews, `unsafe` chains (4.8 to 4.13, 4.23).
5. **Reviewers on the wrong model or in the wrong checkout.** A moved main checkout (#936), eight reviews on the author's model (#1084), reports posted around the model check (4.2, 4.4).
6. **Prose reminders that changed nothing.** A spawn-message reminder that never fired, a reminder in six messages that did not stop its finding class, implementers reading the standards without fewer findings (2.10, 4.29).
7. **CI or measurements gating review.** Reports held for a run, the ready mark tied to CI, speed counts before review (4.22).
8. **Pushes to the base disturbing CI.** 10-13, 10-31, 11-08, 11-13, 11-26, until a hook refused them (8.2).
9. **Repeated expensive runs.** Re-validating identical trees, a full proof at six base merges, repeat heavy runs (6.6, 6.8).
10. **Agents idle on jobs nobody wakes them for.** Sleep loops, turns ended on unstarted jobs, a 17-second job finishing after the turn, lost continuations, a host wait tool that suppressed notices (10.1, 10.4).
11. **A stuck implementer unseen by the coordinator.** Seven cases, three found by the owner, until a tool held the limits (10.7).
12. **Coordinator turns spent on relays and acknowledgements.** 88 of 164 actions, 47% of calls, 233 of 397 messages, 157 of 244, until 0 (2.2, 10.6).
13. **Too many concurrent builders.** The cap relaxed or miscounted three times (2.4).
14. **Docs regrowing after every cleanup.** Four cleanups in five weeks; the rule docs grew back by half within two weeks of the largest (11.1, 11.3).
15. **Rules written without a cause.** Five steering reviews patching a brief with examples; one-incident rules dropped within minutes (12.3, 12.5).
16. **Planning too far ahead, estimating too low.** Later phases planned twice against the owner's rule; plans at 1.5 to 1.8 times their estimate (3.3, 3.6).
17. **Package-mirror stalls.** Four fixes, each covering fewer hosts than the failures used (7.3).
18. **Disk exhaustion from worktrees.** 93 GB, an overflowed disk, 5.8 MB free, 126 stale worktrees (7.9).
19. **Background jobs killed by limits or by other agents.** Host default timeouts twice, a name-pattern kill (10.2, 10.3).
20. **Work lost when sessions ended.** Both root sessions in one interval, six unpushed commits, an uncommitted implementation (5.1).

## Appendix C. Fathom cases

Case issues are on tracker #1067. "Held" is the latest reading of each case's own number.

| Case | Recurring failure | Cause found | Fix | Held? |
| --- | --- | --- | --- | --- |
| #1069 | Local check took 26% of implementer time | 16 independent steps ran serially | Parallel steps, longest first (#1076) | Yes: median 302 s against a line of 330 |
| #1070 | First build in a new worktree took 17 to 22 minutes | Not the cold worktree: edited headers that 210 to 433 of 575 objects include | Narrow the headers (#1074) | Yes: headers at 11 to 21 objects; build share 15.2% to 8.1% |
| #1071 | Speed counts took 9% of implementer time | Counts gated review, though review never used them | Count beside review, plan's scenarios only (ADR 0054) | Yes: 0 reviews held; 5.8 minutes a pass against 8 |
| #1072 | Heavy CI failed on harness code the local check passed; reviewers waited on CI | Local check compiled for one target without linking; ready mark tied to CI | Compile and link against both (#1079); request CI and mark ready in one step | Holding; the gap it left recurred as #1104 |
| #1073 | 70% of serious findings could have been settled before review | Tools list few of the finding kinds; records reviews acted as full reviews | Two gates (#1078); records review scoped to records (#1105) | First fix failed its number; second too recent to judge |
| #1082 | Scoped `unsafe` reviews chained without bound | Not established | Stopped: opened by root without the owner wanting it | Superseded by #1090 |
| #1090 | 16 scoped reviews after re-checks on 8 of 19 PRs | An unwritten standard with no end, applied to touched lines; acceptance bound to comments | Write the boundary; comment-only changes keep acceptance (#1093) | Holding: 27 to 0 such findings; real bugs still caught |
| #1091 | Stuck implementers reached root only through the owner | No one held a limit; the design assumed notices the host never sent | Tool refuses past limits and off-model reviews (#1092) | Yes: 0 void reports, 0 stalls found by the owner |
| #1103 | Failed local checks still took 4 to 10 minutes | Every step ran after a 36-second Rust failure | Rust checks first; stop on failure (#1106) | Too recent to judge |
| #1104 | Run-time-compiled probes pass locally and fail CI (third time) | Probes compile only inside CI scenarios | Not started | n/a |

## Appendix D. Inconsistencies found in this repository while writing this report

These are for OpenTTD-Rust's own agents; none changes a lesson above.

- ADR 0048's front matter says `may change: user`, but its body ends "so the agents own it".
- ADR 0050's number was used, reverted and reused, against the ADR README's "do not reuse a number".
- ADR 0026 says the roadmap is committed "only" at three moments; the rule docs add a ready-queue-refill exception with no replacement ADR.
- ADR 0012 says implementers talk to reviewers directly, and ADR 0045 describes reports listing what was done about each finding; both describe an earlier loop.
- [workflow.md](../workflow.md#checks) says to request the heavy run once the build and Cargo checks pass, while `tools/ci.py` refuses a request without a full local-check stamp.
- Comments in `ci-policy.yml` and `ci-invalidate.yml` name `tools/test-preflight.py` as the test of the docs-only list; it is in `tools/test-ci.py`.
- [root-workflow.md](../root-workflow.md#ci-administration) has root review a workflow "after the reviewer accepts the source"; under ADR 0051 a reviewer may never say "accepts".
- The role table has columns only for Claude Code and Codex roots, while a steering review ran under another host and model.
- `AGENTS.md`'s one-line waiting-turn rule was written on the premise that root reads that line, which #1091 showed false.
- Several rules marked provisional since 11-12 have no recorded verdict.
- Merge stops are a manual procedure the queue tool does not read.
