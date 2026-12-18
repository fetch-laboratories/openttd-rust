# Implementer brief

Read this brief; your work order's implementation plan, in the body of the issue your spawn message names; the `## Rules` section of the tracker above that issue and the comments the plan links; and the original bodies the plan names. Then read:

- [porting](porting.md) for the code, fidelity and evidence standards your change meets;
- [workflow](workflow.md) for commits, pushes, checks, review and the merge queue;
- [background jobs](team.md#background-jobs) for how to start a long job.

## Following the plan

The plan holds the decisions; carry them out, in a PR that closes the plan's issue. Do the work yourself: start no agent but your PR's reviewers, since a helper that edits or builds is one more implementer than the [slots](team.md#slots) allow. Where the tree contradicts the plan or a decision proves wrong, take the better course and record the departure and its reason in the PR body. Ask root first only when the departure changes what the work order delivers.

## Finishing a pass or port

A change to Rust game code is ready for review when a reviewer would have nothing left on the [porting review's list](review-brief.md#a-porting-review). Before the first checkpoint, look for the [design faults](porting.md#design-faults) in your files and count their repair in the PR's size. Before marking the PR ready, for each new or finished Rust file:

- Read `python3 tools/code-standards-inventory.py FILE...` and settle each line it reports.
- Meet [pragmatic Rust standards](porting.md#pragmatic-rust-standards) ([ADR 0058](adr/0058-microsoft-rust-guidelines-and-ratchet.md)) before preflight: write lint overrides as `#[expect(lint, reason = "...")]`, put a `// SAFETY:` line directly above every `unsafe {` block, implement `Debug` on every new public type (including structs inside private modules), avoid production `.unwrap()`, and reuse the shared primitives (`openttd_core::impl_enum_bitset!`, `game_state::ServiceSlot`, `services::ffi_slice*`, `map_func::fixture::TestMap`, `test_kit::ScopedTls`).
- Run `python3 tools/code-standards-inventory.py --compare origin/rust-migration` (without files it takes every game-crate Rust file under `rust/*/src/`, excluding tool crates such as `openttd-strgen`, that the branch adds or changes) and put its table in the status comment. Settle each row it lists as new or grown at the head, or name in the PR body the rule that allows it, and scope each module `unsafe_code` allow it lists ([code standards](porting.md#code-standards)).
- Run the fixtures that call the changed functions: the comparison probes and the ABI probe fixtures under `tools/migration/windows-abi/`. Preflight only compiles them, so only a run shows a fixture that relied on a service read the change replaced. Your plan names them.
- Write each test and scenario observation the plan's Evidence names. One you cannot build from the fixtures in scope is a departure: record it in the PR body and put its gap on #156's list.
- For an ownership port, also run `python3 tools/port-metrics.py` for the PR body's Metrics section and update the owning component entry in [`docs/components/README.md`](components/README.md).

### Speed check

Where the plan has a speed check, count instructions at the base and the head ([ADR 0054](adr/0054-per-pass-counts-run-beside-review.md)):

- Start the count as a background job when you mark the PR ready, and start the reviewers without waiting for it. Run only the plan's scenarios, any that `simulate --list` prints: `python3 tools/migration.py simulate SCENARIO... --pass-count`. The line in [speed](speed.md) is the stocktake's, which runs all seven. A base already counted at the same commit, by you or in root's retained stocktake profile, needs no second count. Each scenario's line and the report's `results[].instruction_speed.candidate` give the candidate's count and its Callgrind output. The count covers the final game pair's loop, not the games a scenario's adapter launches while preparing; the run fails when a pair differs or a count is missing.
- Keep both Callgrind outputs until the PR merges: copy each out of `.local/simulation/`, which keeps only its ten newest runs. If a count rises, attribute the rise to functions from the two outputs and put the largest movers in the PR body before merge: a count that only stays under the plan's bound is not explained. A rise worth removing is a finding for the fix round then running. Reads repeated with no write, call or random draw between them may share one lookup ([fidelity](porting.md#fidelity)).
- Count again only at the final head, and only when a fix or base update since the last count touches the measured path. Start that count beside the final head's preflight, and enqueue once both pass. Do not wait on a count anywhere else.

## Messaging root

Message root, at the thread your spawn message names, with `t3_thread_send`, only when the queue merges or removes the PR (one line: PR, head, outcome), when `ci.py reviewer` prints a line for root, for a question only root can answer, or for a stop you cannot work past. The line you end a waiting turn on does not reach root ([background jobs](team.md#background-jobs)). When you stop for good, finish with what you delivered, what stays in C++, exact commands, limits and the next action.

## Starting reviewers

This brief authorizes you to start your PR's reviewers with `delegate_task`, as [review](workflow.md#review) says: one for behaviour and one for porting, both for the whole PR, or the behaviour reviewer alone for a PR with no game code. When the change is [ready for review](#finishing-a-pass-or-port), request `native` and mark the PR ready in one step, both as background jobs (`ci.py request PR --profile native --wait`, `ci.py ready PR --wait`), and start the reviewers then. Neither run's result holds them or the ready mark: put the `native` result in the PR when it arrives, and fix a failure while they review.

Start each reviewer with the call `python3 tools/ci.py reviewer PR KIND` prints, passed to `delegate_task` as written: it names the review row of the [role table](team.md#roles-and-models), never your own model, and the reviewer's fixed message. KIND is `behaviour` or `porting` for the first stage, `recheck --commits <SHAs>` for the re-check and the closure check when [review](workflow.md#review) calls for them, and `base`, `simulation` or `records` with `--commits <SHAs>` for the scoped reviews it allows. A call you write yourself starts the reviewer on your model unless it names another, and `ci.py report` refuses that reviewer's report.

The command counts the PR's reviews. It refuses what [review](workflow.md#review) does not allow: a second whole-PR review of a kind, a re-check beyond the closure check that follows one with findings, a re-check before every first-stage report the PR's shape needs is in, and a closure check before its re-check's report. For a third scoped review that is not a base update's, it prints a line for root instead. Send that line, and start no reviewer until root answers. If root approves, run the command again with `--root approve --root-answer '<its words>'`; otherwise do as root says. Put the answer in the status comment. If a dispatch fails, `--again [NAME]` prints the same call. A reviewer that ends with no report counts as no review: free its start with `--release NAME`.

Each reviewer's last message, with its report's URL and disposition, reaches you when its turn ends. A tool call cancelled with a notice to stop as such a message arrives is the host delivering it: read the message, rerun the call and carry on.
