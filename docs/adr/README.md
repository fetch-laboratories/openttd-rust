# Decision records

`docs/adr/` holds only the user's standing project-level decisions: goal, scope, platforms, spend/usage limits, legal boundaries and explicit user guardrails (`may change: user`).

Everything about how agents execute the work — porting rules, tooling, CI matrix, review workflow, model tables, cadences and coding standards — belongs in the mutable docs under `docs/`, not in ADRs. Agents may evolve those working docs without writing an ADR.

## Changing a decision

- To reverse or change any ADR here, ask the user first: say plainly that you are reversing a recorded decision, name the ADR in plain language (with its link), and give the reason and cost.
- A change that raises paid CI cost needs the user's approval under [ADR 0008](0008-paid-ci-cost-needs-approval.md). Lowering paid CI cost needs no approval.
- Update an ADR in place when refining it, or delete it when it becomes obsolete (Git history preserves earlier versions). Do not keep superseded ADR files on disk.

## The records

| ADR | Decision |
| --- | --- |
| [0001](0001-full-rust-rewrite.md) | The whole game is rewritten in Rust, and the Rust build is the only build |
| [0002](0002-original-game-is-the-specification.md) | The original game (OpenTTD 15.3) defines correct behaviour; improvements wait |
| [0006](0006-bundled-libraries-and-squirrel.md) | Bundled libraries are replaced by Rust libraries where they match; Squirrel is decided later |
| [0008](0008-paid-ci-cost-needs-approval.md) | Paid CI spend and runner ownership require the user's approval |
| [0015](0015-third-party-test-content.md) | Other people's test content is not committed or uploaded |
| [0044](0044-supported-targets-no-releases.md) | Supported build targets during the rewrite (Linux x64 and Windows x64) and no releases |
| [0048](0048-agents-md-and-routing-table.md) | `AGENTS.md` holds only what every agent needs; everything else is reached through a routing table |
| [0049](0049-two-implementers-waiting-keeps-slot.md) | At most two implementers exist at once, and a waiting one keeps its slot |
| [0057](0057-networking-moves-to-phase-5.md) | Networking waits until Phase 5 |
| [0059](0059-at-most-three-review-rounds.md) | A pull request gets two review rounds, three at most |
