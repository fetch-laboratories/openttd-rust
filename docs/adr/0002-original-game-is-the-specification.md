---
status: accepted
may change: user
---
# The original game (OpenTTD 15.3) defines correct behaviour; improvements wait

A rewrite can drift from the original in thousands of small ways. In multiplayer, a single changed random-number draw makes two computers disagree about the game and drop the connection (a desync). Players also expect their saved games and mods to keep working. The fork needs one stable answer to "what is correct?" that no agent can argue with.

- **Pinned baseline:** The original is pinned at OpenTTD 15.3 (`migration/baseline.json`). Upstream releases are not merged; moving the pin would be a separate, deliberate task.
- **Behavioural fidelity:** The pinned original defines correct behaviour, quirks included — multiplayer, saved games, mods, the interface and the exact order of random-number draws. Improvements are filed as issues labelled `deferred-improvement` and wait until the rewrite is nearly complete. Do not change candidate code and expected results together to make a check pass. The original's function boundaries are not part of the specification, so code may be restructured where behaviour stays the same ([porting](../porting.md#boundary)).
- **Platform stdlib differences:** Where the pinned original's own result differs across platforms only because of the platform C++ standard library (such as `std::unordered_set` iteration order when flattening a sea during map generation) and the difference cannot reach multiplayer, saved games or mods, Linux's result is the specification on every platform. A platform difference that can reach multiplayer, saved games or mods goes to the user.
- **Exception, totals of delivered cargo:** they are correct on every platform, for the company's performance score and for scripts. The original on Linux adds neighbouring amounts in 32 bits, so a quarter with more than about 4.29 billion units can lose count; on Windows its score does not. The user preferred correct sums to copying Linux, as long as they cause no problem; if one appears, Linux's result applies ([#1613](https://github.com/fetch-laboratories/openttd-rust/pull/1613)).
- **Exception, pre-15.x legacy saves out of scope:** only modern OpenTTD 15.x saved games are supported and tested. Backward compatibility with pre-15.x saves (Transport Tycoon Original, Transport Tycoon Deluxe, TTDPatch, and OpenTTD 0.6 through 14.x) is out of scope (user decision, 2026-12-27).
