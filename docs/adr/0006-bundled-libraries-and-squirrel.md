---
status: accepted
may change: user
---
# Bundled libraries are replaced by Rust libraries where they match; Squirrel is dropped

OpenTTD bundles third-party libraries in `src/3rdparty`. Porting each line by line is slow, and maintained Rust libraries already do much of the same work. Squirrel is a special case: it is a whole programming language, and porting it would be one of the largest jobs left.

A third-party library bundled with the game is replaced by a maintained Rust library when that library reproduces what the game observes. Otherwise it is ported.

Squirrel, the scripting engine that runs AIs and game scripts, is not ported (user decision on [#1726](https://github.com/fetch-laboratories/openttd-rust/issues/1726), 2026-12-31):

- Phase 6 removes Squirrel and the script C++ last, because the `world-*` scenarios run the same Squirrel scripts in both games until then. After that they become Rust-only regression tests.
- Existing Squirrel AIs and game scripts stop working at that point. This is an exception to [ADR 0002](0002-original-game-is-the-specification.md).
- The replacement, one control interface that any programming language can use, is a project of its own after the C++ build is gone. Its [direction](https://github.com/fetch-laboratories/openttd-rust/issues/1578#issuecomment-8128555297) is recorded, not planned.
