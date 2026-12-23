---
status: accepted
may change: user
---
# Supported build targets during the rewrite (Linux x64 and Windows x64) and no releases

Each active build target requires its own Rust/C++ build path, ABI checks and CI maintenance.

- **Supported during the rewrite:** 64-bit GNU/Linux on x86-64 and 64-bit Windows with MSVC (x64). The fork publishes no release binaries.
- **Browser build (Emscripten) dropped until after the rewrite:** The user decided this on 2026-12-22 ("yes, we can drop", #1344), as an agent recommended because keeping it would limit the windowing, sound, font and network libraries phases 4 and 5 can choose. #1346 removes its CI job, build files and special cases. Adding it back in Rust is decided after the rewrite.
- **32-bit Windows dropped:** No CI job builds or tests 32-bit Windows, and CMake refuses it (user decision on 2026-11-11, #899). A free Linux job runs 32-bit Rust workspace tests (`i686-unknown-linux-gnu`) to cover 32-bit assumptions.
- **macOS deferred until after the rewrite:** No CI job blocks merges on macOS, and agents do not maintain macOS catch-up workflows during the rewrite (user decision on 2026-12-19). `rust/` has no macOS-specific code, and all macOS platform backends live in Phase 5; adding macOS back in pure Rust once C++ retires avoids carrying Objective-C++/Cocoa FFI glue and dealing with GitHub's unreliable free macOS runners or 20x Blacksmith macOS pricing.
- **Unsupported:** Intel/universal macOS, Windows ARM, Windows MinGW, Linux ARM (untested in CI) and cross-compilation ([docs/rust-migration.md](../rust-migration.md#platform-linkage)).
