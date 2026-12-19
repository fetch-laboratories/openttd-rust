---
status: accepted
may change: agents
---
# Adopt the compatible subset of Microsoft's Pragmatic Rust Guidelines and expand the lint ratchet

This replaces [ADR 0024](0024-lint-ratchet-scope.md), "The lint check enforces only parameter count, safety documentation and production assertions".

Microsoft's [Pragmatic Rust Guidelines](https://github.com/microsoft/rust-guidelines) codify practical compiler lints, safety-comment hygiene, explicit lint expectations, workspace hygiene, and multi-crate boundaries that help agents produce consistent Rust across the remaining ~80% of the rewrite. Many of those guidelines conflict with the in-place C++ port (such as avoiding globals under [ADR 0041](0041-globals-are-process-wide-statics.md), rejecting unvalidated enum bits under [ADR 0021](0021-integer-wrappers-not-rust-enums.md), or rewriting C++ semantics under [ADR 0002](0002-original-game-is-the-specification.md)) or assume async cloud libraries that this fork does not have.

The fork adopts the compatible subset in [docs/porting.md](../porting.md#pragmatic-rust-standards):

- Zero- and low-count compiler and Clippy lints from `M-STATIC-VERIFICATION` are enabled directly in root `Cargo.toml` under `-D warnings`.
- Production `.unwrap()` (`clippy::unwrap_used`) is ratcheted on the non-test build at zero debt; tests may still unwrap freely.
- High-debt compatible lints (`missing_debug_implementations`, `clippy::allow_attributes_without_reason`, `clippy::undocumented_unsafe_blocks`, and `clippy::allow_attributes`) join `too_many_arguments`, `missing_safety_doc`, and `disallowed_macros` in the Clippy ratchet (`migration/clippy-debt.json`) so new and edited code meets them without pausing porting to retrofit 308,000 existing lines. `clippy::semicolon_outside_block` was dropped after the 2026-12-18 sprint: it directly contradicts `clippy::pedantic`'s `semicolon_if_nothing_returned` (already enforced at zero debt under `-D warnings`) on multi-line unit `unsafe` blocks.
- Function length, nesting, and cognitive complexity remain outside the ratchet for the measured reason recorded in ADR 0024: a faithful port preserves the original's control-flow structure.

The user asked to adopt these standards on 2026-12-17 so agents working on the remaining ~80% of the port inherit strong, automatically enforced Rust conventions rather than copying inconsistent patterns. Measured on the 469-file, 308,429-line Rust tree, the strict lints required only ~190 small fixes plus 102 production `.unwrap()` replacements, while the five ratcheted lints prevented ~7,600 pre-existing sites from growing without delaying Phase 3.

Reversing this requires removing the new lints from `Cargo.toml` and `tools/migration.py` and dropping their rows from `migration/clippy-debt.json`.
