# Porting

## Terms

| Term | Meaning |
| --- | --- |
| Owner | Rust state that holds a component's data and runs its control flow (per-entity allocation or process-wide static). |
| Shell | A C++ object (typically a pool item like `Vehicle`, `Station`, `Town`) holding a Rust owner, pool identity, unmoved C++ fields and save aliases. |
| Leaf | A typed `noexcept` C++ service Rust calls for a shared operation (sound, viewport) or an unmoved C++ field. |

## Ownership ports

- Port so Rust owns state and control flow and C++ keeps a thin facade.
- Do not extract an algorithmic fragment while C++ keeps its state and loop unless the roadmap names it as a stepping stone.

## Storage ports

- A pool's storage moves when Rust owns its slot array, occupancy/allocation bookkeeping, allocation/free/iteration/reset policy and lifetime ordering, and no Rust code reaches a record field through a C++ service.
- Move every field Rust reads or writes. A field stays in its C++ shell only while no Rust code touches it, and moves with its last C++ consumer's owner. The map owner likewise takes array allocation/reset and remaining map bodies; a shared-record checkpoint alone completes neither pool nor map ownership.
- Define each moved record once in Rust with a C-compatible layout (`layouts!`), generate its C++ declaration and pin its layout at build. Both languages read/write fields in place.
- Unported C++ uses inline accessors over the shared layout, not a call per field; only operations (allocation, deletion, hooked iteration, virtual dispatch) cross as calls.
- Move a field and delete its Rust-called services in the same change. Pool adoption follows the last field, except where the C++ shells stay and adopting later would change, a second time, the record identity that every service table passes (as with `VehiclePool`, `CompanyPool` and `StationPool`). That PR may adopt the pool first: it leaves no moved field behind a service, names the PR that moves each remaining field, and does not count the pool as moved.

## Fidelity

- The pinned original defines correct behavior over its whole reachable input domain, quirks included ([ADR 0002](adr/0002-original-game-is-the-specification.md)). Track known existing divergences as issues.
- Add no guards, assertions, rejections or fatal paths absent from the original, and drop none it has (`tile + offset` is not `TileAdd`). Sole exception: an assertion about a borrow that only Rust has, in builds that assert (`assert_none_borrowed` in `window/rust_window.rs`).
- Keep native error boxes and crash reasons on native fatal paths (do not use `panic!`/`unreachable!`/`assert!` in production; use `.expect("reason")` only for unreachable invariants the original cannot violate). A `switch` with `NOT_REACHED` stays a `match` taking the native unreachable path.
- Match original operators and control flow: use `wrapping_*` or `as` casts where C++ wraps or truncates. Release builds keep `overflow-checks = true` and `panic = "abort"` to catch missing explicit wraps and may only back up operations that cannot overflow in the original.
- Keep the exact RNG draw sequence (and widths) and every state write at its original observation point. Reads with no write, call or random draw between them may be reordered or shared.
- A C++ global or static becomes a process-wide Rust static, never `thread_local!` (GUI runs on main thread, game loop on `ottd:game`; single-threaded `-vnull` misses the difference).
- Preserve lifetimes (allocation, ID reuse, publication, destruction order). End every Rust borrow before any callback, mutation, container growth, throw or deletion that can invalidate it.

## Boundary

- Call shared services and unmoved C++ field accessors directly through typed `noexcept` wrappers with designated initializers; an escaping exception terminates. Preserve original decisions and observable effect order (including partial effects on early return); original function boundaries are not part of the spec.
- Do not batch RNG, defer writes across callbacks, or put source computation in callback bodies. Allocation failures, debug/log I/O errors and developer-only defines (`RANDOM_DEBUG`) are environmental, not simulation behavior.
- Use an action protocol only where C++ exceptions can unwind in ordinary play (script VMs, save/load errors). Reentry alone is not a reason: end Rust borrows before the callback and call directly.
- Entries are synchronous calls (no async/futures/tasks/mailboxes) and allocate nothing per call.
- Put C++ function/address tables that Rust reads in `src/rust/*_table.h` (or a dedicated generated record group) included only by C++ that fills or calls them; wide headers keep forward declarations only (enforced by `tools/table-headers.py`).
- Access map and shared-layout fields via field-sized raw load/store at the observation point. For unmoved C++ records, resolve the owner once per entry and use shared typed field accessors.
- Internal signatures use original wrapper types. FFI exports, `repr(C)` records, service tables and generated declarations pass C++ class types (`PoolID`, `StrongType`) as base integers (MSVC returns class types via a hidden pointer).
- Rust `extern "C"` functions and callbacks return `0`/`1` `u8`, never `bool` (enforced by `tools/ffi-bool-returns.py`); C++ compares `!= 0`.

### Where `unsafe` sits

While C++ stores a record, Rust reaches it by raw pointer or pool ID under the original's preconditions (live record, game-state mutex held, map or service table installed) that [fidelity](#fidelity) forbids re-checking.

- State those game preconditions once on the module or type ([comments](#comments)), and cite that contract in each `unsafe` block's `// SAFETY:` line. Tests/fixtures/probes satisfy it by construction; a contract describing the game does not misstate code for omitting fixture stand-ins.
- Choosing safe `fn` vs `unsafe fn` for a function relying only on that contract (or changing between them) is not a finding; moving `unsafe` out to callers is not a remedy.
- Review what Rust adds beyond the original: `&`/`&mut` borrows aliasing C++/raw-pointer memory or surviving a callback, references/slices over uninitialized memory, or unchecked nulls the original checks. Breaking those (or leaving them to a safe function's callers) is a finding.
- Passing a pointer/ID where the original could not pass a dead one is a [fidelity](#fidelity) finding.

### Design faults

Fix these before integration in all new files and changed lines; root grants no exceptions. Sole exception: a carrier whose shared replacement lives in another work order ([integration](root-workflow.md#integration)) or owning issue — keep it until that work order merges and name the issue in the PR body. Pre-existing faults in untouched code are residue (name the owning issue in the PR body).

Changed bodies call each callee through its single shared binding, even while a duplicate remains for other files (unless a kept native fixture supplies it only via the duplicate, left as residue for that fixture's owner).

- **One-call-site reader or carrier** (including per-message `Debug`/`GrfMsg` services).
  - *Allowed in ownership ports:* a service executing original C++ statements over unported state/operations (file I/O, script VM, later-moved container) with no shared equivalent and a growth record naming the original op and retiring owner. Formatting messages or making decisions Rust already has data for is still a fault.
  - *Allowed:* the single shared typed field accessor of an unmoved C++ record (with a growth record naming the retiring owner), regardless of caller count. Multi-field or caller-shaped readers remain a fault.
- **Rust→C++→Rust bounce:** a C++ forwarding body or virtual whose overrides only call Rust exports (dispatch on type in Rust and drop overrides once C++ callers retire). Calling unported original C++ that later reaches Rust storage is not a bounce.
- **Moved field behind a service**, or a Rust-called service routed through `Record()`.
- **Hot-path or per-call allocation** absent in the original, including a process-wide scratch pool (`GameState<Vec<...>>`) replacing a local container. The original's own static vector or string gets an `ORIGINAL_STATICS` entry in `code-standards-inventory.py`.
  - *Allowed* where the original allocates per call (e.g., YAPF node list / open-list heap): clear scratch on entry and comment the original container + measured allocation cost.
- **Opcode dispatch** (`mode` parameter switching between operations) or whole-record copies.
- **Resolving an owner per field** instead of once per entry.

## Callees and shared accessors

- Call original helpers, virtual methods and named constants via their shared accessor or Rust port, never hand-written equivalents or raw literals.
- Port each helper/constant once into the Rust module named after its original `.h`/`.cpp` and import it there (adding a missing helper does not confer file ownership). Build tools like `openttd-strgen` import shared pure-Rust code from `openttd-core`.
- Search `src/` (including macros and compound callbacks like `CheckOwnership`, `GetRoadOwner`) before adding a binding. Each shared accessor has one typed definition; delete integrated duplicates when adding one.
- Delete replaced C++ exports, declarations and service fields in the same change (`tools/orphan-exports.py` rejects newly uncalled C++ free functions). Exports consumed only by kept `#736` native fixtures are not orphans and retire with those fixtures.
- Call the typed accessor, never a raw adapter or `openttd_rust_*` export where a typed form exists.

## Map access

- Simulation Rust accesses map arrays in place through `map_func::World` ([world state](design/world-state.md)).
- Prove descriptor validity once per interval (not per entry): `Map::Allocate` and mutex yields (generation progress, GRF scanning) run outside the game loop and commands; re-prove if a change adds a reset or yield there. Raw field loads take no Rust references and end before any callback that can load, reset or yield.
- Preserve native assertions on shared header helpers without calling the C++ accessor: use `native_assert!` where C++ evaluates the predicate only in asserting builds, `native_check!` where Rust evaluates it in every build (reporting the call site's file/line/predicate; never pass the assertion as a parameter). Every map helper has an in-place `World` method; add no service that reads or writes the map.
- Repeated tile reads under one precondition may check it once (without asserting) and do field-sized loads from that proof until any write to what the precondition reads or any unproven call (list calls in the window in a comment). A failed check proves nothing: fall back to the asserting accessor.

## Evidence

The original is the test: given the same input, both games must do the same. A check is worth the wrong port it would notice, not the lines it runs, and it costs CI time on every PR.

- **Where a behaviour is observed.** Take the first that can reach and see it:
  1. A [world](rust-migration.md#worlds) that plays it already.
  2. A world that could: a work of `WorldTycoon` or `WorldDirector`, a setting, script or add-on, with a promise that says it happened. This is the place for anything that a player, a script or an add-on can do.
  3. A Rust test: arithmetic, boundaries, codecs, error codes, a branch that needs a rare number.
  4. A scenario of its own, only for what none of these can reach or see: windows, drawing, sound, devices, protocols, damaged input, start and exit, a rare accident. Extend the component's scenario before adding one.
- **One in, one out.** `migration/ci-scenario-seconds.json` holds each default scenario's seconds, and `tools/harness_inventory.py` fails when they add up to more than its budget or one has none. To add a scenario, take out what it replaces; new Phase 5 `gui-*`, driver and network scenarios that observe windows or devices headless worlds cannot see are added under [window ports](window-ports.md) (with root updating the budget when needed) rather than forcing unrelated deletions. Root alone raises the budget, naming what the time buys in a `"budget_raise": {"from", "to", "reason"}` entry verified in CI against a trusted project identity (`OWNER`/`MEMBER`/`COLLABORATOR`) attributed solely to `/root` on the PR or a fenced `budget-approval` comment matching `{"from", "to", "reason"}`.
- **Delete freely.** A scenario that notices nothing the others miss goes, with its fixtures and console adapter, in any PR, without a record or a replacement; delete now-unread witness counters in the same PR when trivial, or track them on the witness-cleanup issue when removing them would touch many port bodies.
- **Nothing passes idle.** A world or script scenario names what must happen while it runs, counted by `ledger.py` on the original; what an input save already holds does not count. A script that starts, or a fixture that loads, is no evidence. Do not add duplicate mode variants or idle sleeping tick loops; share cached warmups (`Job.cached_reference`) and fixtures.
- **A check of the harness** is tested against what the game really writes (a run, a real log, a committed save), never against an invented line: one such test hid that no cache warning was ever read (#1624).
- **No new witness counter** (`witness.rs`). A counter says that a branch ran, not that a wrong one would be noticed. Delete existing counters once no scenario reads them — in the deleting PR when trivial, or in a dedicated follow-up issue/PR when they sit across many port bodies.
- Cited checks and probes must run in default CI and fail when missing (no opt-in, `--soak`-only or `__main__`-only evidence).
- Extend component scenario modules using `tools/probe.py`, `tools/simulation/core.py` and `runtime.py` instead of writing per-component comparison tools; keep tooling proportionate to retired C++.
- Game-logic ports require CI's `native` run for the whole inventory, and locally only the scenarios [checks](workflow.md#checks) allows. A port whose behaviour nothing observes gets its evidence first (fidelity fixes to existing ports do not wait).
- Repair a fixture's input, not its expected result; explain any fixture or expectation change in the PR.
- Compare semantic state, not screenshots or compressed-save bytes, except where the pixels are the behaviour (`draw-*`, `gui-*`).
- Record a branch that nothing can reach on the sub-issue of #156 that fits.
- OpenTTD 15.x is the save-compatibility scope ([ADR 0002](adr/0002-original-game-is-the-specification.md)).
- Keep third-party test content out of Git and CI artifacts ([ADR 0015](adr/0015-third-party-test-content.md)); pin it in [community content](../migration/community-ai/README.md).

### Tests in Rust and C++

- Write new tests in Rust or the harness, not C++ ([ADR 0001](adr/0001-full-rust-rewrite.md)). Sole exception: observations of the C++ calling boundary unreachable from Rust/harness may extend a kept native test or add a dual-role console fixture header if named in the PR, its growth record and #736 with its retiring owner — retire them inside that owner's port instead of layering shims.
- Keep existing C++ tests of still-C++ code until that code ports, then retire them inside the port.
- Migrate a C++ test to Rust/harness only when it observes the same behavior and net C++ deleted clearly exceeds added oracle-recipe C++ (report both at first checkpoint), carrying expectations from the original.
- PRs touching an oracle, capture recipe or pin rerun `tools/oracle-capture.py` on touched oracles and report the result; the reviewer repeats it.

## Code standards

- Every new file under `rust/` meets these standards on every line; other PRs apply them to changed/added lines (`code-standards-inventory.py` gates all game crates). Scope `unsafe_code` to the items that need it (never file- or module-level): item-scoped `#[expect(unsafe_code, reason = "...")]` is the standard form and needs no JSON suppression record; no record admits another form, and any other non-exempt suppression requires one ([cleanup records](rust-migration.md#cleanup-records)), and porting/records reviewers judge unsafe scope and safety arguments directly.
- Group shared append lists by component and sort entries alphabetically (blank/comment line separates groups; `tools/table-headers.py` enforces service tables).
- **External crates:** Prefer maintained, exact-pinned (`=x.y.z`, `default-features = false`) crates in `[workspace.dependencies]` over hand-rolling general-purpose codecs/parsers/hashers ([ADR 0006](adr/0006-bundled-libraries-and-squirrel.md); `tools/check-rust-workspace.py` and CI enforce workspace hygiene, `cargo-audit` and `THIRD_PARTY_NOTICES.txt` sync). **License rule (not automated):** every crate and transitive dependency must be compatible with `GPL-2.0-only` (MIT, dual `MIT OR Apache-2.0` selecting MIT, BSD-2/3-Clause, ISC, Zlib, Unicode-3.0; **never Apache-2.0-only or GPL-3.0-only**) and build across supported targets ([ADR 0044](adr/0044-supported-targets-no-releases.md)) or be target-gated.
- **Shared primitives:** Use the one shared form; write no second copy or per-module macro of it. A body that differs stays a function beside the macro.
  - `raw_field::record_accessors!` for every plain field reader and store of a record; `openttd_core::impl_enum_bitset!` for a flag set's methods (never raw `1 << x.0` shifts).
  - `pool::pool_record!` for a record in a `RecordPool` and its ID, `pool::pool_id!` for an ID alone.
  - `saveload::chunks::chunk!` for a chunk handler's ID and type, `saveload::descriptor::tables!` for a struct handler's tables, `saveload::next_row` for a chunk's rows.
  - `abi::service_table!` for every service table.
  - `game_state::ServiceSlot` and `services::{ByteSpan, ffi_slice, ffi_slice_mut}`.
- **Test kit:** Reuse `map_func::fixture::{TestMap, install, without_tiles}` for a test's map, `services_assert::isolate_test!` for a test that needs its own process, `test_kit::{FakeCost, FAKE_COMMAND_COSTS, ScopedTls}` and `test_tables::{noop*, const_*}`. Cargo runs each Rust test in its own process (`tools/test_processes.py`), so new tests need no cross-test mutex.
- **Style overrides:** Generic Rust style guidelines yield to [original vocabulary](#original-vocabulary), [fidelity](#fidelity), [where `unsafe` sits](#where-unsafe-sits) and [storage ports](#storage-ports).

### Original vocabulary

- Define each original enum, flag set, ID and named constant once in the module named after its original header (`track_type.rs` for `track_type.h`) as a `#[repr(transparent)]` wrapper over the original integer with associated constants and only the original's operators — never a Rust `enum` (unlisted C++ values are UB in Rust `enum`). Widget IDs are the exception: plain `WidgetID` constants that the build writes from `src/widgets/*.h` (`widgets.rs`), as the original's callbacks take a `WidgetID` and several windows add an index to one.
- Use named constants where the original does; keep literals the original writes as literals. Import `table::strings` constants by name (never raw string IDs).
- Access the raw integer through wrapper accessors only at ABI, save, bitfield or integer-arithmetic boundaries.
- Name record field accessors after the original member (`cur_speed()` / `set_cur_speed()` for `cur_speed`, not `speed()`).
- Keep element and flag-set types distinct (`DoCommandFlag` vs `DoCommandFlags`); do not project flag sets into `bool` parameters where the original passes the set.

### Comments

- Carry the original body's explanatory comments at the corresponding branch/operation, adapted to Rust names.
- Comment external constraints (MSVC ABI, RNG draw order); cite an issue only for an open gap.
- Describe the code as it is — no review defense, history or dates. State safety/lifetime contracts once per module or type.

### Argument structs

- Ported commands take one argument struct matching original parameter names and order (execution flags and cost/scratch slots stay in the call context). Define FFI-crossing argument structs once in Rust with generated C++ declarations (`const Args*`).
- Helpers sharing state take a context struct; non-command helpers over 7 parameters are a finding.
- Put FFI export bodies in a Rust-internal function using original types and argument/context structs (which Rust callers call); keep positional base-integer export shims only where an FFI struct would add disallowed C++.

## Tests

- Tests must fail when their named behavior breaks: run production code against an independent expectation (original, fixture or table), never source/doc substring matching or historical-commit checks.
- `cfg(test)` must not alter production layout or behavior; observe production paths via recording service mocks. Build-time flag queries (`_DEBUG` / `asserting`) may return test-bound values under `cfg(test)` if restricted to compiled build values and covered by a native test.
- Tests of serialized-thread state must distinguish process-wide statics from `thread_local!`.
- A Rust test runs once per CI job, through `cargo test --workspace`. Do not register it with CTest or call Cargo from a scenario or comparison.
- Write no test that cannot fail, that repeats what the types prove, that tests a framework, or that checks that something removed is still gone.
