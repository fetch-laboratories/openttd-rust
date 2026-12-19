---
status: accepted
may change: user
---
# The original game (OpenTTD 15.3) defines correct behaviour; improvements wait

A rewrite can drift from the original in thousands of small ways. In multiplayer, a single changed random-number draw makes two computers disagree about the game and drop the connection (a desync). Players also expect their saved games and mods to keep working. The fork needs one stable answer to "what is correct?" that no agent can argue with.

- **Pinned baseline:** The original is pinned at OpenTTD 15.3 (`migration/baseline.json`). Upstream releases are not merged; moving the pin would be a separate, deliberate task.
- **Behavioural fidelity:** The pinned original defines correct behaviour, quirks included — multiplayer, saved games, mods, the interface and the exact order of random-number draws. Improvements are filed as issues labelled `deferred-improvement` and wait until the rewrite is nearly complete. Do not change candidate code and expected results together to make a check pass. The original's function boundaries are not part of the specification, so code may be restructured where behaviour stays the same ([porting](../porting.md#boundary)).
- **Platform stdlib differences:** Where the pinned original's own result differs across platforms only because of the platform C++ standard library (such as `std::unordered_set` iteration order when flattening a sea during map generation) and the difference cannot reach multiplayer, saved games or mods, Linux's result is the specification on every platform. A platform difference that can reach multiplayer, saved games or mods goes to the user.

The user set the faithfulness priority on 2026-10-02 ("remain faithful to the original game, even if it's 'worse' than it could be… take note of any potential improvements… once we've achieved close to full Rust reproduction") and chose Linux's order for platform-dependent map generation on 2026-12-09 (#1137). Every port, expected result and comparison scenario rests on this.
