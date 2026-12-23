---
status: accepted
may change: user
---
# A pull request gets two review rounds, three at most

A pull request normally gets two review rounds and never more than three, whatever the reason for the next one: findings, a base update, cleanup records or a late fix. The first round's two parallel reviewers count as one round ([docs/workflow.md](../workflow.md#review) says what each round covers).

The user set this on 2026-12-22 ("it should be 2, maybe 3 max") after a review proposed seven. On 2026-12-19 the user had written: "if there's no cap they'll review forever. i've had 8-10 review rounds it sucks". The cap built then exempted reviews after a base update, and 8 of the 20 ports of merges 256 to 277 went past three rounds, #1328 taking eight. None of the 10 base-update reviews found a major defect.
