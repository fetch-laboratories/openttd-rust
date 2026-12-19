---
status: accepted
may change: user
---
# At most two implementers exist at once, and a waiting one keeps its slot

At most two implementers exist at once. An implementer holds its slot from dispatch until its pull request merges or root stops it, including while it waits on CI, review or the merge queue, and root gives a waiting implementer no new work ([docs/team.md](../team.md#slots) holds the working slot rules).

The limit stands for the user's usage allowance, not for pace or machine speed alone. On 2026-12-10, after a review showed more implementers merged work faster, the user answered: "the implementer limit is dictated by how much usage i have, not by speed. i know more implementers is faster, i cannot afford to run it all the time". The user lifts the limit for a session when usage allows. Do not ask the user to raise the standing cap merely because more implementers would be faster.
