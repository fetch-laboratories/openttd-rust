---
name: review-evidence-contract
description: Assess OpenTTD-Rust port evidence when a fidelity or completion claim depends on production-path coverage, or a port changes a fixture or oracle; distinguish blockers from existing coverage gaps. Excludes unrelated reviews and routine checks with no such claim or evidence change.
---

# Review a port's evidence contract

Apply [review](../../workflow.md#review), [fidelity](../../porting.md#fidelity), [evidence](../../porting.md#evidence) and [tests](../../porting.md#tests) to the claim under review.

- Identify claimed behavior and changed production entries; compare replaced bodies callee-by-callee against the pinned original. Trace how each fixture reaches the production path with an independent expectation (self-comparisons, synthetic substitutes and green builds prove nothing).
- For changed fixtures/expectations, state why the original observation still holds and what the new check distinguishes. Move observations from removed candidate C++ fixtures into Rust tests or the harness ([tests in Rust and C++](../../porting.md#tests-in-rust-and-c)).
- Verify cited witnesses/probes run in default CI and fail when missing. Note what saves or synthetic tests cannot observe.

Report only findings in [review report](../../review-brief.md#report) form. Separate regressions, invalid oracles and missing required evidence (fix or narrow claim) from pre-existing coverage gaps (list on the sub-issue of #156 that fits). Decide scope under [policy questions](../../review-brief.md#policy-questions).
