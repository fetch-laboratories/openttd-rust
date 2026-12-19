# Decision records

An ADR (architecture decision record) is a short file that says what was decided, why, and who may change it. The rule docs hold the working detail: commands, thresholds and procedures. An ADR holds the reason, so that a later reader can judge a change without digging through history.

## When to write one

Write an ADR for a decision that meets all three tests:
- it is hard or costly to reverse, in money, agent-hours or disk;
- a later reader would question it without the context;
- it came from a real trade-off, with a cost on each side.

An ordinary working rule does not get one. It lives in its rule doc, and agents may change it there.

## Who may change one

Each ADR's front matter has a `may change:` line.

- **`user`**: the agent asks the user first. It says plainly that it is reversing a recorded decision, names the ADR by number and header, and gives the reason and the cost.
- **`agents`**: an agent may change it by writing a replacement ADR with a measured reason.

A change that raises paid CI cost needs the user's approval under [ADR 0008](0008-paid-ci-cost-needs-approval.md), whoever owns the ADR. A change that lowers it does not.

`may change:` records who owns a decision from now on. It does not claim who made it; each ADR's body says what the record shows.

## How the user sorts ownership

A decision is the user's if it sets the goal or scope, spends money, depends on this host, or is legal. Everything else belongs to the agents. Agents run the project; the user guides it.

## How to change one

1. Update the ADR in place when refining or consolidating it, or delete it when it is obsolete or superseded (Git history preserves earlier versions).
2. Update the rule docs that link to it.

## How to refer to one

By number and header, with a link to the file, for example [ADR 0049](0049-two-implementers-waiting-keeps-slot.md), "At most two implementers exist at once, and a waiting one keeps its slot". Do not refer to a decision by its date, such as "the 11-10 decision".

## The records

### The user's

| ADR | Header |
| --- | --- |
| [0001](0001-full-rust-rewrite.md) | The whole game is rewritten in Rust, and the Rust build is the only build |
| [0002](0002-original-game-is-the-specification.md) | The original game (OpenTTD 15.3) defines correct behaviour; improvements wait |
| [0006](0006-bundled-libraries-and-squirrel.md) | Bundled libraries are replaced by Rust libraries where they match; Squirrel is decided later |
| [0008](0008-paid-ci-cost-needs-approval.md) | Paid CI spend and runner ownership require the user's approval |
| [0015](0015-third-party-test-content.md) | Other people's test content is not committed or uploaded |
| [0028](0028-rust-not-go.md) | The game is ported to Rust, not Go |
| [0029](0029-replace-in-place.md) | The port replaces the original game's parts in place, one at a time, inside the working game |
| [0044](0044-supported-targets-no-releases.md) | Supported build targets during the rewrite (Linux x64, Windows x64, Emscripten TBD) and no releases |
| [0048](0048-agents-md-and-routing-table.md) | `AGENTS.md` holds only what every agent needs; everything else is reached through a routing table |
| [0049](0049-two-implementers-waiting-keeps-slot.md) | At most two implementers exist at once, and a waiting one keeps its slot |
| [0057](0057-networking-moves-to-phase-5.md) | Networking waits until Phase 5 |

### The agents'

| ADR | Header |
| --- | --- |
| [0021](0021-integer-wrappers-not-rust-enums.md) | Rust wraps the original's integer types instead of using Rust enums |
| [0022](0022-progress-is-net-cpp-removed.md) | Progress is measured by net lines of C++ removed |
| [0023](0023-cpp-tests-stay-until-code-is-ported.md) | C++ tests of C++ code stay in C++ until that code is ported |
| [0024](0024-lint-ratchet-scope.md) | The lint check enforces only parameter count, safety documentation and production assertions (superseded by 0058) |
| [0033](0033-correctness-is-compared-game-state.md) | Correctness is judged by running both games on the same scenarios and comparing their saved game state |
| [0034](0034-one-copy-of-game-data.md) | Every piece of game data has one copy, read in place from either language |
| [0035](0035-direct-synchronous-calls.md) | Rust calls C++ directly and waits for the answer |
| [0036](0036-whole-components.md) | Rust takes over whole components, state and control flow together |
| [0037](0037-tools-in-python.md) | The fork's tools and harness are written in Python and checked with pinned lint and type checkers |
| [0038](0038-pools-keep-original-behaviour.md) | Game object pools and IDs keep the original's behaviour |
| [0039](0039-overflow-checks-and-abort-on-panic.md) | Release builds keep Rust's integer overflow checks on and abort on panic |
| [0041](0041-globals-are-process-wide-statics.md) | A C++ global or static becomes a process-wide Rust static, not thread-local storage |
| [0042](0042-ids-cross-as-plain-integers.md) | Typed C++ IDs cross the calling layer as their plain integer types |
| [0058](0058-microsoft-rust-guidelines-and-ratchet.md) | Adopt the compatible subset of Microsoft's Pragmatic Rust Guidelines and expand the lint ratchet |
