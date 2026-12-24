---
status: accepted
may change: user
---
# At most four implementers are active at once

At most four implementers are active at once, unless the user sets another number or lifts the limit for a session. An implementer that only waits, on a job, a review, CI or the merge queue, does not count. Several may wake together and pass four for a while; root starts no other until fewer than four are active.

The limit protects the user's usage allowance, so machine speed is no reason to ask for more. How many ports are open at once is a separate limit for the machine, which root sets ([docs/team.md](../team.md#slots)).
