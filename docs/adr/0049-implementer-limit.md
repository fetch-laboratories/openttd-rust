---
status: accepted
may change: user
---
# At most four implementers exist at once, and a waiting one keeps its slot

At most four implementers exist at once, unless the user sets another number for a session. An implementer holds its slot from dispatch until its pull request merges or root stops it, including while it waits on CI, review or the merge queue ([docs/team.md](../team.md#slots) holds the working rules).

The limit protects the user's usage allowance, so machine speed is no reason to ask for more.
