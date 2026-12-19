# Reader and pool placement

These are the accepted ownership boundaries between the reader phase (phase 3), the storage phase (phase 2) and later phases.

## Readers

- #669 holds the remaining reader owners and their selection events. It is not an additive retirement promise.
- #653's industry definitions are integrated. Specification files classified under simulation storage or logic add work outside the NewGRF bucket.
- Retain the script VM, registration glue, stack conversions and exception and suspension shims until their phase-6 owner.
- Executable API header methods belong to their API owners. Whole headers and new forwarding methods are not savings.
- Reader evidence compares API return values, errors, command results and enumeration, and protocol packets, ordering, and timeout, error and connection decisions: world-state equality alone misses these observations.
- Reader owners use integrated interfaces only. Root supplies a shared service once under [integration](../root-workflow.md#integration); a service need does not hold the whole owner behind an unrelated draft. Real state and lifetime dependencies keep their selection events.

## Every pool brief

- Pool briefs include allocation bookkeeping (`data`, `used_bitmap`, `first_free`, `first_unused`, `items`, the assertion credit `checked`, `cleaning` and any applicable allocation-cache state), allocation and indexed allocation, reuse, iteration, reset and cleanup, and the construction publication and destruction hooks.
- The generic native pool template earns no repeated deletion credit while any C++ pool instantiates it.
- Every Rust-used name, container or cache field moves in phase 2. Only fields used by original C++ alone may await a named later owner.
- #627's per-container typed leaves for STL containers are a phase-3 necessity; they do not justify per-field leaves in phase-2 records.
- Record lookup, coupled save descriptors and generated declarations follow integrated #570.
- List the [#736](https://github.com/fetch-laboratories/openttd-rust/issues/736) console probes, dual-role `tools/simulation/*-fixture.hpp` headers and Catch2 files reaching this pool, and retire them inside the pool port rather than adding another fixture-shim layer; keep one only where a named unported C++ consumer still requires the shell, and record that consumer's retiring phase on #736.

## Shell dispositions

These exact remaining dispositions constrain briefs.

| Boundary | Phase-2 ownership and exact later-owned remainder |
| --- | --- |
| Vehicle/type shells | Combined #656/#598/#599 takes maintenance, cargo/identity/loading, resolver fields, names and Rust-used sprite/cache fields; existing controller/cargo/order/visual/occupancy owners stay canonical. `coord`, `bounds`, viewport hash links and `fill_percent_te_id` belong to phase-5 drawing/viewport; `old_orders` belongs to #669 legacy conversion. Identity/vtable/owner-pointer scaffolding retires with final callers. |
| Stations/road stops/cargo | #634 takes names and Rust-used caches, spec-reference vectors, custom road-stop data, catchment/loading/nearby-list facades, GoodsEntry cargo/flow attachments and CargoPacket/CargoPayment pool completion. Link-graph owner takes flow/completed-job publication. `sign` belongs to phase 5; spec definitions belong to #669. |
| Town/industry/subsidy | #635 takes town `psa_list`, Rust-used `cached_name`/caches, industry `psa`, town/station links and subsidy flags; existing Rust name/cargo/count/nearby owners stay canonical. Town `cache.sign`/`show_zone` belong to phase 5. Industry `cached_name` may await phase-4 formatting only without a Rust field route; presentation facade storage retires with phase-4 string callers. Persistent-storage payload/pool is #638; industry definitions #653 and HouseSpec #669 after #628. |
| Engine | #637/#497 takes info, vehicle-specific info, original image/type/list position, GRF/override/badge payloads, lifecycle and name access after adopting #655. Only `display_flags`/`display_last_variant` await phase-5 build-list GUI. |
| Orders/lists/backups | All current fields and pool state move in phase 2 (#906). `old_order_index` and `OldOrderSaveLoadItem::{index,next,order}` move with them in #906's first PR: the `ORDL` handler and this pool's own afterload conversions are their only readers, and #669's count gave each pool its conversions. `Vehicle::orders` stays a stored reference alias until #656 replaces the vehicle shell's aliases. |
| Company/group | Phase 2 takes settings, finance/statistics aliases, identity, names/livery and free-unit/free-group state used by Rust. AI instance/info/config payload belongs to #669 script orchestration; authorization-list payload to the network owners of phase 5 ([ADR 0057](../adr/0057-networking-moves-to-phase-5.md)). Rust-used links move with the record. Only `Group::folded` awaits phase-5 GUI. |
| LinkGraph/LinkGraphJob | Graph/settings snapshots, join/abort state, annotations, flows and publication move in phase 2, including #168/#199/#500 completed-job publication. A native thread handle may remain behind a named join/start operation until platform threading moves; no field-callback exception follows. |
| Small pools | #638 includes objects, depots, signs, goals, story pages/elements, league tables/elements and persistent storage, plus #498 payloads and Rust-used strings. Only `Sign::sign` awaits phase-5 drawing/viewport. |

## Workspace crate boundaries

As phases 3 to 6 land, keep `rust/openttd-kernels` as the thin simulation + FFI `staticlib` umbrella linked into C++ and place decoupled subsystems in their own workspace crates under `rust/` rather than growing `openttd-kernels` unboundedly. Multi-crate tooling (`generate-abi.py`, `code-standards-inventory.py`, `ffi-bool-returns.py`, `table-headers.py`, `port-metrics.py`, `.github/unused-strings.py`) already scans `rust/*/src/` automatically (#1256). Rows for phases beyond the next phase are provisional seam notes decided when each phase becomes the next one ([ADR 0005](../adr/0005-plan-only-the-next-phase.md)), not pre-decided commitments.

| Crate | Phase / status | Owns | Dependency direction |
| --- | --- | --- | --- |
| `rust/openttd-core` | Extracted (#1256) | Pure, host-buildable, `#![forbid(unsafe_code)]` primitives shared by game crates and build tools: bitsets, bitmath, integer/strong-typedef wrappers, UTF-8, byte strings, string-ID types, and later pure `src/core/` helpers. | Leaf crate (no workspace deps, no C++ FFI). |
| `rust/openttd-strgen` | Extracted | Build-time language compiler (`english.txt` to string IDs, and `.lng` emission as strgen ports in phase 4). | Depends on `openttd-core` only; host build/tool crate. |
| `rust/openttd-kernels` | Active umbrella (phases 1–6) | `staticlib` linked into C++ (`libopenttd_kernels.a`): simulation logic, phase-2 pool and map storage, `extern "C"` exports, ABI `layouts!`, and C++ service tables. | Depends on `openttd-core` and subsystem crates; links into C++. |
| `rust/openttd-saveload` | Phase 3 seam (S1–S3) | Savegame framing, compression streams (zlib/LZMA/LZO/none), table/chunk codec, and format-level error/validation types decoupled from live pools. Pool-specific chunk handlers stay with their phase-2 pool owners. | Depends on `openttd-core` (and compression crates); no live pool ownership. |
| `rust/openttd-newgrf` | Phase 3 seam (F1–F2) | NewGRF binary stream decoding, GRF config/metadata/MD5 scanning, text decoding, and pure spec/sprite-group evaluation structures decoupled from C++ pools. | Depends on `openttd-core` (and `md-5`); FFI bridges stay in `openttd-kernels`. |
| `rust/openttd-script` | Phase 3–6 seam (A1–A5, VM) | Script scanner/info/config metadata, script text encoding, API value/marshalling types, and (phase 6) the scripting runtime choice ([ADR 0006](../adr/0006-bundled-libraries-and-squirrel.md)). Squirrel VM/stack shims stay in C++/FFI until phase 6. | Depends on `openttd-core`; FFI bridges stay in `openttd-kernels`. |
| `rust/openttd-gfx` | Phase 4 seam | Pure graphics and support code: sprite decoders/caches, blitters, palette/recolour tables, PNG screenshot/heightmap I/O, font/layout shaping, and viewport geometry decoupled from window widgets. | Depends on `openttd-core` (and image/font/shaping crates). |
| `rust/openttd-network` | Phase 5 seam (N1–N3, [ADR 0057](../adr/0057-networking-moves-to-phase-5.md)) | Packet framing, network crypto/auth (currently in `openttd-kernels`), content/coordinator/STUN/TURN/admin/HTTP protocol state machines, and survey JSON serialization. | Depends on `openttd-core` (and crypto/JSON/HTTP crates). |
| `rust/openttd-gui` | Phase 5 seam | Window and widget trees, layout, input dispatch, and non-simulation UI state once drawing/viewport (`openttd-gfx`) and platform backends move to Rust. | Depends on `openttd-core`, `openttd-gfx`, and subsystem query traits/crates. |
| `rust/openttd-platform` | Phase 5–6 seam | OS/platform drivers (video, sound, music, filesystem/paths, crashlog, threads/sockets) and eventually the pure-Rust `main()` binary target once C++ retires ([ADR 0001](../adr/0001-full-rust-rewrite.md)). | Depends on `openttd-core` and subsystem crates; gates OS-specific deps by target `cfg`. |

### When a planner should create vs reuse a crate

- **Create a workspace crate** from the table above when the planned subsystem (1) has an acyclic dependency boundary (depends only on `openttd-core` or lower crates, never back on `openttd-kernels`), (2) owns roughly 1,000+ lines of coherent domain logic or brings subsystem-specific external dependencies (compression, JSON, PNG, HTTP, font shaping) that should not bloat unrelated crates, and (3) is unit-testable in pure Rust (`cargo test -p <crate>`) without linking C++ fixtures or global game-state statics.
- **Reuse an existing crate** (`openttd-core` for zero-`unsafe` shared primitives; `openttd-kernels` for simulation/pool logic, `extern "C"` exports, ABI `layouts!`, and C++ service-table glue; or an already-created subsystem crate) when the change is small, tightly coupled to live C++ service tables or pools, or would require circular dependencies or extra FFI glue to separate.
- New crates follow the workspace hygiene rules in [porting](../porting.md#pragmatic-rust-standards) (`M-CARGO-WORKSPACE`, `M-CRATES-IN-WORKSPACE`, `M-FEATURES-ADDITIVE`).
