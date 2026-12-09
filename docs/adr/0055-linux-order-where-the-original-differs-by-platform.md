---
status: accepted
may change: user
---
# Where the original's map generation differs by platform, Linux's result is the specification

[ADR 0002](0002-original-game-is-the-specification.md), "The original game defines correct behaviour; improvements wait", does not say which platform's original is meant where the original itself differs between platforms. This record answers that for map generation.

When the original flattens a small sea during map generation, it lowers the sea's tiles in the order a C++ standard-library container (`std::unordered_set`, `landscape.cpp`) gives them. That order is not the game's: Linux, Windows and macOS each ship a different library, so the original can generate a slightly different map from the same seed on each. The Rust port of that code uses the order of Linux's library on every platform.

A later case of the same kind follows this record without a new question: the original's result depends on the platform's C++ library, and the difference cannot reach multiplayer, saved games or mods. A platform difference that can reach any of those goes to the user.

## Why

- The pinned original is built on Linux and every map-generation comparison runs there, so Linux's order is the only one a check can verify. The user: "being able to check it is important, so that's a plus".
- The effect is small. The user: "Windows is the most important build, but 'the sea is slightly different on this seed' doesn't sound like a big deal."
- Multiplayer is not affected: only the server or a single player generates a map, and clients receive it.

## Cost

The Rust game on Windows or macOS may generate a map that differs from the one the original generates on that platform, in maps where a sea is flattened and the order changes the outcome. Windows is the build the user names as most important, and it is one of the two that can differ. The same seed gives the same map on all three platforms, which the original does not promise.

The alternatives were a model of each platform's order, about three times the code with the Windows and macOS models checkable only through platform CI, and leaving the container in fork C++ until C++ is removed. Either can still replace this: the port keeps its order rule in one place.

The user decided this on 2026-12-09, answering root's question #1137, which gave the three options with root's recommendation of this one. Root wrote the paragraph that extends it to later cases of the same kind; the user's answer was about the sea.
