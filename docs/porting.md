# Porting

## Terms

| Term | Meaning |
| --- | --- |
| Owner | Rust state that holds a component's data and runs its control flow. It may be one allocation per vehicle or a process-wide static. |
| Shell | A C++ object that holds a Rust owner and keeps its pool identity, fields not yet moved to Rust and save aliases. It is usually a pool item such as `Vehicle`, `Station` or `Town`. |
| Leaf | A typed `noexcept` C++ service that Rust calls for a shared operation (`Random`, sound, viewport) or a field of a record still stored in C++. A leaf returns without reentering its calling owner. |

## Ownership ports

- Prefer ports where Rust owns state and control flow, and C++ keeps a thin facade.
- Do not extract an algorithmic fragment while C++ keeps its state and loop unless the roadmap names it as a stepping stone.

## Storage ports

- A pool's storage is moved when Rust owns its slot array, occupancy and allocation bookkeeping, allocation/free/iteration/reset policy and lifetime ordering, and no Rust code reaches a record field through a C++ service.
- Move every field Rust reads or writes, across one or more owners. A field stays in its C++ shell only while no Rust code touches it, and moves with the owner of its last C++ consumer. The map owner likewise takes array allocation/reset and the remaining map bodies. A shared-record checkpoint alone completes neither pool nor map ownership.
- Define each moved record once in Rust with a C-compatible layout; generate its C++ declaration and check the layout at build. Both languages access fields in place.
- Unported C++ uses inline accessors over the shared layout, not a call per field. Only operations such as allocation, deletion, iteration with hooks and virtual behavior cross as calls.
- Move a field and delete its Rust-called services in the same change, before pool adoption.

## Fidelity

- The pinned original is the specification, quirks included ([ADR 0002](adr/0002-original-game-is-the-specification.md)). Reproduce it over its whole reachable input domain, beyond the paths scenarios exercise. Track known existing divergences as issues.
- Add no guards, assertions, rejections or fatal paths absent from the original, and drop none it has: `tile + offset` is not `TileAdd`.
- Native fatal paths keep the native error box and crash reason, which a Rust `panic!` or `unreachable!` loses. A `switch` with `NOT_REACHED` stays a match whose default arm takes the native unreachable path.
- Operators and control flow follow the original's. Where C++ wraps or truncates, use `wrapping_*` operations or `as` casts. Release overflow checks and `panic = "abort"` may only back up operations that cannot overflow in the original.
- Keep the exact sequence of random draws, with their width, and every state write at its original point. A read is at its observation point when no write, call or random draw that could change what it reads lies between it and the original's position; reads with nothing of that kind between them may come in any order.
- A C++ global or static becomes a process-wide Rust static, not `thread_local!`: GUI input runs on the main thread and the game loop on `ottd:game`, and the single-threaded `-vnull` harness cannot show the difference.
- Preserve lifetimes: allocation and ID reuse, publication and destruction order. End each borrow before a callback, mutation, container growth, throw or deletion that can invalidate it.

## Boundary

- Call shared services and field accessors for records still stored in C++ directly through `noexcept` C++ wrappers. Preserve the original's decisions and the order of its observable effects, including partial effects on early return; its function boundaries are not part of that. An escaping exception terminates.
- Do not batch RNG or defer writes across callbacks. Keep source computation out of callback bodies.
- Allocation failure, debug or log I/O errors, and paths needing developer-only defines such as `RANDOM_DEBUG` are environmental failures, not simulation behavior.
- Use an action protocol to return control to C++ only where an exception can unwind through the call in ordinary play (script VMs, save/load errors). Reentry alone is not a reason: end every Rust borrow before the callback, then call directly.
- Entries are synchronous calls, without async, futures, tasks or mailboxes, and allocate nothing per call.
- Give each service its own typed `noexcept` function with real types on both sides. Use designated initializers for service tables.
- A table of C++ functions or addresses that Rust reads lives in a `src/rust/*_table.h` header, or a generated record group of its own, that only the C++ that fills or calls it includes; `tools/table-headers.py` refuses one that a core header reaches. A pass that adds a table, or a member to one, puts it in such a header, and a wide header keeps only a forward declaration of it.
- Access map and shared-layout record fields by field-sized raw load or store at the original observation point. For a record still stored in C++, resolve its owner once per entry and use its shared typed field accessors.
- Internal signatures use the original's wrapper types. FFI exports, `repr(C)` records, service tables and generated declarations pass C++ class types such as `PoolID` and `StrongType` as their base integers, because MSVC returns class types through a hidden pointer.
- A Rust-defined `extern "C"` function or callback returns a 0-or-1 `u8`, not `bool`, and C++ compares it `!= 0`.

### Where `unsafe` sits

While C++ stores a record, Rust reaches it through a raw pointer or a pool ID, and what makes the access valid is the original's own precondition: the pointer or ID names a live record, the game-state mutex is held, the map or a service table is in place. Rust cannot check it without a check [fidelity](#fidelity) forbids, and the original's callers meet it as they always have.

- A module or type states those preconditions once ([comments](#comments)), and each `unsafe` block's `SAFETY` line cites that contract. It describes the game. Tests, fixtures and ABI probes meet it by building what they pass, and a contract that does not describe a fixture's stand-ins does not misstate the code.
- Whether a function that relies only on that contract is a safe `fn` or an `unsafe fn` is not a finding, in either direction, and neither is a change between the two. That other safe code could breach the contract is not a finding, and moving `unsafe` out to callers is not a remedy.
- What Rust adds beyond the original is reviewed: a reference or `&mut` borrow that aliases memory C++ or a raw pointer also reaches, or that lives across a callback; a reference or slice over memory that may be uninitialised; a null the original checks for. A call site in the game that breaks such an obligation, or a safe function that leaves one to its callers, is a finding.
- A call that passes a pointer or ID where the original's call could not pass a dead one is a [fidelity](#fidelity) finding.

### Design faults

Fix these before integration; root grants no exceptions. A file pass fixes every one in the files it finishes and cannot leave one as residue. The rule's one exception is a carrier whose replacement several files need and another work order builds: a shared service with its own work order ([integration](root-workflow.md#integration)), or shared accessors that belong in a file whose own pass has an issue that lists the carrier. Until that work order merges, a pass keeps the carrier and names the work order in its PR body.

A pass owns the faults in the files it finishes, and every call those files make: a finished file calls each callee through its one shared binding, even while a duplicate binding stays for other files. Where a kept native fixture supplies a callee only through the duplicate, the call stays on it and is residue for the pass that owns the duplicate, which changes the fixture, moves the call and deletes the slot. A fault in a file the pass does not finish, at operations the pass left as they were, is residue: that file's own pass fixes it, or #734's closure sweep where the file is already finished. The pass records it on #734 and in its PR body, and it needs no work order.

- A reader or carrier written for one call site, including a service per `Debug` or `GrfMsg` message.
  - In an ownership port, a service that runs original code C++ still owns is not this fault, even with one caller, when all three hold: its body is the original's own statements, over operations or state no Rust port has (file access, the script VM, a container whose record moves later); no shared service or binding does the same; and its growth record names the original operation and the owner that retires it. A service that formats a message, or holds a decision Rust could make from what it already has, is still the fault.
  - The shared typed field accessor of a record C++ still stores ([boundary](#boundary)) is not this fault either, whatever its number of callers: it is the field's one typed definition, and its growth record names the owner that moves the record. A reader that fetches several fields, or reshapes one, to suit one caller is the fault.
- A Rust-to-C++-to-Rust bounce into code Rust owns: a C++ body that only forwards to Rust, where Rust could call its own code directly. A call to an unported original body that reaches Rust-owned storage further down is a call to that body's C++ owner, and stays until its port. A virtual whose every override only builds arguments and calls a Rust export is such a bounce: Rust dispatches on the type and calls the bodies, and the overrides go once no C++ caller is left.
- A moved field behind a service, or a Rust-called service routed through `Record()`.
- Allocation on a hot path or per call where the original has none, including a process-wide scratch pool (`GameState<Vec<...>>`) where the original builds a local container.
  - Capacity kept between calls is not this fault where the original allocates its container on every call, as YAPF's node list and open-list heap do. The scratch is emptied on entry so that nothing carries from one call to the next, and its comment names the original's container and the measured cost of allocating per call.
- Opcode dispatch, such as a `mode` parameter choosing among operations, or whole-record copies.
- An owner resolved once per field instead of once per entry.

## Callees and shared accessors

- Call the original helper, virtual method or named constant via its shared accessor or Rust port, not a hand-written equivalent: a raw store for a setter, a hand-written bound for `TileAddWrap` or a literal for `INVALID_RAILTYPE` diverges when the callee changes.
- Port each helper or constant once into the shared Rust module named after its original file, header or `.cpp`, and import it from there. A pass adds a missing port there; that does not make the pass own that file.
- Build-time crates such as `openttd-strgen` import shared pure-Rust ports from `openttd-core` rather than duplicating `openttd-kernels` code.
- Before adding a binding, search `src/` for its callee, including macros and compound callbacks such as `CheckOwnership` and `GetRoadOwner`.
- Each shared accessor (vehicle field, map predicate, setting or constant) has one typed definition; command ports share one set of command-check services. A PR adding one deletes the integrated copies.
- Delete the C++ a change replaces in the same change, with its exports, declarations and service fields. An orphan export, declaration or callback field in the lines a PR has in scope is a finding, baselined or not, and `orphan-exports.py` refuses a C++ free function the change leaves uncalled. An export whose only consumer is a native fixture that [#736's classification](https://github.com/fetch-laboratories/openttd-rust/issues/736#issuecomment-6804817013) keeps is not an orphan; it leaves with that fixture.
- A typed accessor replaces its raw form. A raw `_raw` adapter delegates to the typed definition and serves only callers in files no pass has finished, until its last caller goes or #734 closes. A pass converts callers in already-finished files itself. Rust code calls the typed form, not a raw adapter or an `openttd_rust_*` export, where a typed form exists.

## Map access

- Simulation Rust reads and writes map arrays in place through the [shared map descriptor](design/world-state.md); `map_func::World` is its single type.
- Prove the descriptor's interval once, not per entry: `Map::Allocate` in new games and loaders, and game-state mutex yields for generation progress and GRF scanning, run outside the game loop and command execution. Re-prove it if a change adds a reset or yield there. Raw field loads use no Rust references and end before a callback that can load, reset or yield.
- Shared header helpers preserve native assertions: on a failed precondition call the native assertion as the original accessor does, not the C++ accessor. A Rust site asserts with `native_assert!` where the original evaluates its predicate only in an asserting build, and with `native_check!` where the Rust evaluates it in every build; both report the site's own file, line and predicate, and no helper takes the assertion as a parameter. Retire existing typed map services hottest first (#565), otherwise when an ownership port touches them. A file pass calls the in-place Rust accessor wherever one exists, and leaves a map service that has no Rust port to #565.
- Where one body reads a tile several times under one precondition, it may check the precondition once without the native assertion and take the later reads from that proof, each still a field-sized load at its observation point. The proof ends at any write to what the precondition reads (the tile's type; the ground bits for a field) and at any call not shown to leave them, and its comment names the calls in its window. A failed check proves nothing: every read then goes through the asserting accessor.

## Evidence

- Game-logic ports require the semantic simulation harness (`python3 tools/migration.py simulate`) and existing tests. Integrate a new port only after harness scenarios exercise its component; scenarios arrive with the port that needs them. Fidelity fixes to existing ports do not wait for that.
- Repair a fixture's input, not its expected result, and explain every changed fixture or expectation in the PR.
- Each new scenario, fixture, test or checker names the behavior existing checks cannot distinguish; one that names none, or compares an operation with itself, is deleted (provisional). Do not trace pure helpers solely to reproduce the source call sequence.
- Any check cited by a doc or PR, such as a branch witness or reference probe, runs in default CI and fails when missing; an opt-in profile or `__main__`-only probe is not evidence.
- Compare semantic state: screenshots and compressed-save byte equality cannot establish equivalent simulation, though screenshots and recordings can evidence graphical work.
- When a PR introduces or uncovers a branch no scenario reaches, edit #156's current list.
- Extend harness scenarios instead of writing a comparison tool per component, in the component's scenario module, using `tools/probe.py` for native gap probes and `tools/simulation/core.py` and `runtime.py` for games and builds. Keep tooling proportionate to the C++ the port retires.
- Third-party test content such as BaNaNaS AIs and NewGRF sets stays out of Git and every CI artifact ([ADR 0015](adr/0015-third-party-test-content.md)): pin each package by name, version and SHA-256 in a manifest and fetch it from the BaNaNaS CDN into ignored `.local/` storage, as [community AI inputs](../migration/community-ai/README.md) do.

### Tests in Rust and C++

- New tests are Rust tests or harness scenarios, not C++ ([ADR 0001](adr/0001-full-rust-rewrite.md)). The one exception: an observation of the C++ calling boundary itself that Rust tests and the harness cannot make may extend a kept native test, named in the PR with the boundary whose retirement removes it.
- A C++ test of code still written in C++, including a live native binding, pool or production caller, stays in C++ until that code is ported ([ADR 0023](adr/0023-cpp-tests-stay-until-code-is-ported.md)), and retires inside that port.
- Move a C++ test to Rust or the harness only where they reach what it observed, and only where the counted C++ it deletes clearly exceeds the counted C++ its oracle recipe adds ([ADR 0004](adr/0004-cleanup-before-porting.md)); its first checkpoint reports both. Carry each observation with expectations taken from the original.
- A PR that changes an oracle, its capture recipe or the pin reruns `tools/oracle-capture.py` for the oracles it touches and reports the result; its reviewer repeats the run.

### Cleanup proof

- A type, name or comment change proves it changes no behavior: identical compiled Rust code, or a source review showing each changed function performs the same operations in the same order, plus the merge queue's Full. Per-PR Callgrind profiles and disassembly accounting are not required.
- Skip the archive-equivalence attempt for a pass that changes signatures or adds argument structs: it cannot pass.

## Code standards

- A file pass applies these standards to every line left in its files; every other PR to every line it changes or adds. Every new Rust file added under `rust/` meets these standards on every line, and scopes `unsafe_code` to the items that need it; the residue gate reads every Rust source file under `rust/`, so no list names it. Later PRs touch a finished file only for a mechanical shared-file edit, for a caller adopting a changed signature, or for a repair the roadmap selects, which applies these standards to every line it changes.
- In the files it finishes, a pass allows `unsafe_code` only on the items that need it, each with its suppression record, as [lint policy](rust-migration.md#quick-cleanup-checks) requires of a new suppression; a file-level `#![allow(unsafe_code)]` does not stay. The module still states its safety contract once ([comments](#comments)).
- Python tools use typed records (`dataclass`, `TypedDict`) for fixed-shape data, not bare dicts.
- Group shared append lists by component and sort entries by name: includes after stdafx and before safeguards, ABI probe calls, and shared table fields, mirrors, initializers and layouts (one field per line). A blank or comment-only line separates groups. `tools/table-headers.py` refuses a service table that a change leaves less sorted than its merge base, a new unsorted one, and an unsorted one laid out in a Rust file the change adds under `rust/`. Alphabetize witness blocks.

### Pragmatic Rust standards

The fork follows the compatible subset of Microsoft's [Pragmatic Rust Guidelines](https://github.com/microsoft/rust-guidelines) ([ADR 0058](adr/0058-microsoft-rust-guidelines-and-ratchet.md)), enforced by root `Cargo.toml`, the Clippy ratchet and `tools/check-rust-workspace.py`:

- **Lint overrides (`M-LINT-OVERRIDE-EXPECT`):** Use `#[expect(lint, reason = "...")]`, never `#[allow]` without a reason; reserve `#[allow]` for generated code, macros or target/feature-conditional sites where `#[expect]` cannot stay fulfilled across all four targets.
- **Public types (`M-PUBLIC-DEBUG`, `M-PUBLIC-DISPLAY`, `M-ERRORS-CANONICAL-STRUCTS`):** Every new public type implements `Debug` (with a custom redacting impl + unit test for secrets); types meant for human reading and error types implement `Display`, and Rust error types implement `std::error::Error`.
- **Production panics (`M-PANIC-MESSAGE`):** Never call `.unwrap()` in production code. Use `.expect("reason")` only for unreachable invariants the original cannot violate; remember `assert!`/`panic!`/`unreachable!` remain disallowed in production ([fidelity](#fidelity)). Tests may use `.unwrap()` and `assert!` freely.
- **Safety comments (`M-UNSAFE`):** Put a `// SAFETY: ...` comment directly above each `unsafe { ... }` block citing the module's contract, and never put `// SAFETY:` comments on safe items.
- **Exports & docs (`M-NO-GLOB-REEXPORTS`, `M-SINGLE-ITEM-PATH`, `M-FIRST-DOC-SENTENCE`, `M-MODULE-DOCS`):** Do not write `pub use foo::*` glob re-exports; keep each public item visible at one path; give every module `//!` documentation and keep the first doc paragraph to a single concise sentence (~15 words).
- **Workspace hygiene (`M-CARGO-WORKSPACE`, `M-CRATES-IN-WORKSPACE`, `M-FEATURES-ADDITIVE`):** Every crate under `rust/` is a workspace member with `publish = false`, `[lints] workspace = true`, and workspace-inherited package metadata and `[workspace.dependencies]` (with `default-features = false` on external crates). Features must be additive so every feature combination compiles.
- **Workspace crates (`M-SMALLER-CRATES`):** Keep `openttd-kernels` as the staticlib umbrella linked into C++ and place decoupled Phase 3–6 subsystems in their own workspace crates under `rust/` per the [workspace crate boundaries](design/reader-pool-placement.md#workspace-crate-boundaries) map and creation criteria.
- **External crates:** Prefer a maintained, GPL-2.0-only-compatible, exact-pinned (`=x.y.z`, `default-features = false`) crate in root `[workspace.dependencies]` over hand-rolling general-purpose codecs, parsers, hashers, or vendored libraries unless an OpenTTD quirk prevents a crate from matching original behavior ([ADR 0006](adr/0006-bundled-libraries-and-squirrel.md)). Every crate and its transitive dependencies must be compatible with OpenTTD's `GPL-2.0-only` license (MIT, dual `MIT OR Apache-2.0` selecting MIT, BSD-2/3-Clause, ISC, Zlib, Unicode-3.0; **never Apache-2.0-only or GPL-3.0-only**), build across all four supported targets ([ADR 0044](adr/0044-four-build-targets-no-releases.md)) or be target-gated, pass `rustsec/audit-check`, and stay out of third-party test content rules ([ADR 0015](adr/0015-third-party-test-content.md)). Regenerate `rust/THIRD_PARTY_NOTICES.txt` with `python3 tools/update-third-party-notices.py --write` whenever `Cargo.lock` changes.

  | OpenTTD dependency / area | Preferred Rust replacement (GPL-2.0-compatible) | Notes / OpenTTD quirks |
  | --- | --- | --- |
  | Network crypto (adopted) | `blake2`, `chacha20`, `curve25519-dalek`, `poly1305`, `sha2`, `subtle`, `zeroize` | Already pinned in root `Cargo.toml`. |
  | `ZLIB` (`saveload.cpp`, `network_content.cpp`) | `flate2` (`MIT OR Apache-2.0`, `features = ["rust_backend"]` via `miniz_oxide`) | Pure Rust works identically across Linux, macOS, Windows MSVC, and `wasm32-unknown-emscripten`. |
  | `LibLZMA` (`saveload.cpp`) | `lzma-rs` (`MIT`, pure Rust) or `xz2` (`MIT OR Apache-2.0`) | Verify LZMA1/XZ header and stream compatibility with OpenTTD's `lzma_easy_encoder`/`lzma_auto_decoder` saves; avoid Apache-2.0-only crates (e.g. `lzma-rust2`). |
  | `LZO` (`saveload.cpp`, legacy saves) | Evaluate maintained GPL-2.0-compatible `lzo1x` crate, or keep a small pure-Rust `lzo1x` codec | Only legacy LZO1X savegames use LZO; exact `lzo1x_decompress_safe` framing takes precedence over an unmaintained crate. |
  | `src/3rdparty/md5` (`newgrf_config.cpp`, `base_media_base.h`, `network_content.cpp`) | `md-5` (`MIT OR Apache-2.0`, RustCrypto) | Same RustCrypto family as `sha2` and `blake2`. |
  | `src/3rdparty/nlohmann` (`survey.cpp`, `crashlog.cpp`, `script/admin_conversion.cpp`) | `serde` + `serde_json` (`MIT OR Apache-2.0`) | Use `preserve_order` (`indexmap`, `MIT OR Apache-2.0`) only where serialized key order is observed. |
  | `PNG` / `libpng` (`screenshot_png.cpp`, `heightmap.cpp`) | `png` (`MIT OR Apache-2.0`, pure Rust) | Supports 8bpp indexed/paletted screenshots, 32bpp RGBA, and grayscale/RGB heightmaps, including Emscripten. |
  | `CURL` / WinHttp (`network/core/http_curl.cpp`, phase 5) | Synchronous crate such as `ureq` (`MIT OR Apache-2.0`) on native targets | Fits [boundary](#boundary)'s synchronous calls without an async runtime; verify TLS transitive licenses and keep browser fetch on Emscripten. |
  | `Freetype`, `Fontconfig`, `Harfbuzz`, `ICU`, `src/3rdparty/icu` (phases 4–5) | Evaluate pure-Rust MIT/dual-MIT/Unicode-3.0 crates (`ttf-parser`, `swash`/`ab_glyph`, `rustybuzz`, `fontdb`, `unicode-bidi`, `icu_*`) | Verify exact script-run/bidi and glyph-metric behavior against original before replacing `src/3rdparty/icu/scriptrun.cpp`. |
  | `OpusFile` (`soundloader_opus.cpp`), `SDL2`/`OpenGL`/`Fluidsynth` (phase 5) | Evaluate maintained MIT/BSD/Zlib crates during phase-5 planning | Must satisfy all four targets ([ADR 0044](adr/0044-four-build-targets-no-releases.md)); `src/3rdparty/openttd_social_integration_api` is OpenTTD's own thin C plugin ABI header. |
  | `src/3rdparty/fmt`, `src/3rdparty/catch2` | Rust `std::fmt` and built-in `#[test]` + harness scenarios | No external crate needed; Catch2 retires with the last C++ test ([ADR 0023](adr/0023-cpp-tests-stay-until-code-is-ported.md)). |
  | `src/3rdparty/squirrel` | **Do not port or replace now** | Deferred to the end per [ADR 0006](adr/0006-bundled-libraries-and-squirrel.md). |
  | OpenTTD-specific formats (PRNG, NewGRF sprite LZ77, savegame gamma/varint, YAPF) | **Port directly in Rust** | Small, quirk-sensitive formats governed by [ADR 0002](adr/0002-original-game-is-the-specification.md); do not force an ill-fitting crate. |
- **Shared primitives & test kit:** Implement `EnumBitSet` methods through `openttd_core::impl_enum_bitset!` (or `openttd_core::base_bitset_type` helpers) rather than raw `1 << x.0` shifts, which abort on out-of-width values in release builds. Reuse `game_state::ServiceSlot` for process-wide service tables, `services::{ByteSpan::EMPTY, ByteSpan::of, ffi_slice, ffi_slice_mut}` at FFI slice boundaries, `map_func::fixture::TestMap` for in-memory test maps, `test_kit::{FakeCost, FAKE_COMMAND_COSTS, ScopedTls}` for command-cost mocks and thread-local RAII guards, and `test_tables::{noop*, const_false*, const_true*, const_default*}` for stateless stubs.
- **Explicit ADR exceptions (do not enforce against project rules):** `M-RUST-SHAPED` / `M-WEASEL-WORDS` / `M-SHORT-NAMES` yield to [original vocabulary](#original-vocabulary) and [ADR 0002](adr/0002-original-game-is-the-specification.md); `M-STRONG-TYPES-GUARD` yields to [ADR 0021](adr/0021-integer-wrappers-not-rust-enums.md); `M-PANIC-ON-BUG` yields to [fidelity](#fidelity); `M-AVOID-STATICS` yields to [ADR 0041](adr/0041-globals-are-process-wide-statics.md); `M-UNSOUND` yields to [where `unsafe` sits](#where-unsafe-sits) while C++ owns records; `M-FFI-TRANSLATES` / `M-FFI-NAMING` yield to [ADR 0029](adr/0029-replace-in-place.md) and [ADR 0034](adr/0034-one-copy-of-game-data.md); `M-MIMALLOC-APPS` and `M-TARGET-CPU` wait until `main()` moves to Rust; async/cloud/published-crate/proc-macro guidelines do not apply.

### Original vocabulary

- Each original enum, flag set, ID and named constant has one Rust definition in the module named after its original header (`track_type.rs` for `track_type.h`): a `#[repr(transparent)]` wrapper over the original's underlying integer with associated constants and only the operators the original uses, not a Rust `enum` ([ADR 0021](adr/0021-integer-wrappers-not-rust-enums.md)).
- Use the named constant wherever the original names the value. Literals the original writes as literals stay.
- Name a string ID by its `table::strings` constant, imported by name. No record, service table or call carries a string ID the original writes as a constant.
- Reach the raw integer through the wrapper's accessors, only at ABI, save and bitfield boundaries and where the original uses the value as an integer.
- A reader or writer of a record field takes the member's name: `cur_speed()` and `set_cur_speed()` for `cur_speed`, not `speed()`. A search for the original's member then finds its Rust accesses, and the name cannot be taken for another member or method of the record.
- Keep element and set types distinct (`DoCommandFlag` versus `DoCommandFlags`). An internal signature takes `DoCommandFlags` where the original does, not a projected flag such as `execute: bool`.

### Comments

- Carry the original body's explanatory comments with every ported or rewritten body, at the corresponding branch or operation, adapted to Rust names.
- Comment outside constraints such as MSVC ABI or random-draw order. Cite an issue only for an open gap.
- Comments describe the code as it is, without review defence, history or dates. State a safety or lifetime contract once per module or type.

### Argument structs

- A ported command takes one argument struct whose fields follow the original command's parameters in name and order; execution flags and cost or scratch slots travel separately in its call context. Define FFI-crossing argument structs once in Rust with generated declarations; the C++ facade passes `const Args*`.
- Helpers that share state take a context struct. A non-command helper over seven parameters is a finding.
- A body behind an FFI export lives in a Rust-internal function with the original's types and its argument or context struct, which Rust callers call. Where an FFI argument struct would add C++ a change may not add, the export keeps its positional base-integer list as a shim that builds the struct.

## Tests

- A test fails when its named behavior breaks: run production code against an independent expectation (original, fixture or table). Do not match substrings of source, workflow or documentation text, count incidental structure or check results at fixed historical commits.
- `cfg(test)` does not change a production layout or body. A test observes the production path through a recording mock of its service, not a trap compiled into the body. A function that only reports a build-time choice of the original, such as `_DEBUG` (`map_func::native_debug`) or whether `assert` is compiled (`services_assert::asserting`), may under `cfg(test)` return the value the test binds, if it can return nothing but the values the builds compile and a native test runs the production form: one test binary then covers each build.
- A test of serialized-thread state distinguishes process-wide from thread-local storage.
