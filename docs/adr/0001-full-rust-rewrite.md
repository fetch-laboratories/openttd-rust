---
status: accepted
may change: user
---
# The whole game is rewritten in Rust, and the Rust build is the only build

The fork starts from OpenTTD and replaces its C++ parts in place with Rust while keeping the game playable throughout. Every port used to keep the original C++ body behind a compile switch (`WITH_RUST`), so no original line could be deleted; #581 removed that fallback build.

- Every line of C++ in the repo is eventually deleted: the original game code, the glue between C++ and Rust, the C++ tools and the C++ tests. There is no C++-only build, so the Rust build is the only build, and a quick CI check rejects any new `WITH_RUST` switch in `src/`.
- New tests are written in Rust or as comparison-harness scenarios ([porting](../porting.md#tests-in-rust-and-cpp)), not in C++. Existing C++ tests stay until the C++ code they test is ported.
- Python development and verification tooling under `tools/` stays after the rewrite (user decision on 2026-11-12: "development will continue after rewrite into improvement, so anything supporting development should be kept"). Only C++ tools and tests retire.

The goal is the user's from the first day (2026-10-02: "your goal is to continue until all modules are replaced with rust"; 2026-10-28: "of course the code will eventually be retired. we are REWRITING"). Every port since #581 assumes there is no fallback build.
