---
status: accepted
may change: user
---
# The whole game is rewritten in Rust, and the Rust build is the only build

The fork starts from OpenTTD and replaces its C++ parts in place with Rust while keeping the game playable throughout.

- Every line of C++ in the repo is eventually deleted: the original game code, the glue between C++ and Rust, the C++ tools and the C++ tests. There is no C++-only build, so the Rust build is the only build, and a quick CI check rejects any new `WITH_RUST` switch in `src/`.
- New tests are written in Rust or as comparison-harness scenarios ([porting](../porting.md#tests-in-rust-and-c)), not in C++. Existing C++ tests stay until the C++ code they test is ported.
- Python development and verification tooling under `tools/` stays after the rewrite, because development continues after it. Only C++ tools and tests retire.
