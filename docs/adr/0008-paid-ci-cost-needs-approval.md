---
status: accepted
may change: user
---
# Paid CI spend and runner ownership require the user's approval

The user pays for faster CI runners through Blacksmith, while GitHub's own runners are free for this public repo. On 2026-11-10 an agent re-enabled dropped pre-merge builds without stating it reversed an earlier cost cut, contributing to a 4.4-fold jump in paid minutes.

- **Raising spend:** Any change expected to raise what the user pays for CI requires the user's approval first, stating the estimated cost and whether it reverses an earlier decision. This applies to every change. Lowering paid CI cost needs no approval.
- **Paid runner ownership:** The user decides which CI jobs run on paid Blacksmith runners versus free GitHub runners ([docs/ci.md](../ci.md#runners-and-variables) holds the live variables).
- **Standing priorities:** The full Windows x64 build stays in pre-merge CI (the user considers Windows the most important target). No macOS job runs on a paid runner (Blacksmith macOS runners cost ~20x Linux, and macOS is deferred during the rewrite under [ADR 0044](0044-supported-targets-no-releases.md)).

The user set the spend rule on 2026-11-12 ("If a change to one of those costs me less money they do not need approval") and confirmed the Windows priority and end of paid macOS on 2026-11-26 (#896).
