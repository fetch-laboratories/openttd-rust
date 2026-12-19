---
status: accepted
may change: user
---
# Networking waits until Phase 5

Networking is deferred to Phase 5 (with the GUI, drawing and platform backends), leaving only the vendored libraries of Phase 6 after it. Until Phase 5, multiplayer keeps running on the existing C++ networking code, its tests stay green, and other work must not break it.

The user decided this on 2026-12-17: "can we save all of the networking until the end? is that an option? i think it's the most complicated/hardest to test and least important to me" -> "yes, move networking to phase 5".

The cost is keeping temporary C++ access from the networking code to Rust-owned records (roughly 30 lookup sites, mostly companies, plus NewGRF mod lists) until Phase 5 retires them. The three reviewed network plans (#730, #1199, #668) stay parked until Phase 5 is planned.
