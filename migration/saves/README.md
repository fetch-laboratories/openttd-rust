# Simulation harness saves

Fixed inputs for `tools/simulate.py`. They are not expected results. The first group
below supplies the `play-*` scenarios: each is the final game of one episode in the
sibling play-openttd project: an LLM player built a road network on the same 128x128
map through an MCP server, using OpenTTD 15.1. The player's company in these episode
saves is an AI company driven by a bridge AI that is missing from the harness
runtime, so on load the idle dummy AI replaces it; AI-company rather than human-
company logic is exercised. No save has a GameScript or NewGRFs. Every episode save
was written paused; the scenario's `console` lines unpause it, and the harness checks
that their settings appear in the first snapshot.

| Save | Episode |
| --- | --- |
| `opus-55-167-002.sav` | 167-game-time-variance-opus-55-xhigh-episode-002 |
| `grok-159-001.sav` | 159-game-time-variance-grok-episode-001 |

These are road vehicles only.

## Hand-built multimodal save (#86)

`padhattan-ridge-1996.sav` was built by hand by the repository owner in
OpenTTD 15.3 (savegame version 362) on a 128x128 temperate map: one human
company (no AI, no GameScript, no NewGRFs), started 1990 and saved paused in
August 1996 with breakdowns on. It runs a two-train rail network with signals,
one ship route and road vehicles. The separate supplemental aircraft fixture below covers the
aircraft slice of #86. The `play-padhattan-ridge-1996-manual` scenario loads it with manual
distribution. The fixture is distributed under the fork's
GPLv2 license. Original SHA-256:
`539c68014ba7d6ea65f21a474bfe934d82a2662d8da87c7a16271e57ab487a0a`.
The harness decompresses a temporary input and removes only optional GLOG
history, checking every other chunk remains byte-identical; output GLOG entries
and all other saved fields still compare. The committed original is unchanged.
Both trains and the existing ship must move, carry cargo and earn delivery
revenue between snapshots. This does not establish aircraft, level-crossing
or industry cargo-chain coverage.

## Later owner-built multimodal save (#179)

`padhattan-ridge-2000.sav` continues the same owner-built game, supplied as
`Padhattan Ridge Transport, Dec 27th, 2000.sav`. Its GLOG identifies OpenTTD
15.3 / save version 362. The paused 128x128 temperate game has one human
company, no AI, GameScript or NewGRFs, and breakdowns enabled. Its 19 road
vehicles, three trains (11 parts), three ships and four aircraft (11 parts;
three helicopters and one plane) include passenger/mail and industry cargo.
The four buoys, four PBS signals and two level crossings are saved inputs,
not evidence of every associated branch. SUBS contains an unawarded valuables
offer and a mail subsidy already awarded to company 0.

The original bytes are distributed under the fork's GPLv2 license, with the
same owner's permission as the earlier fixture. SHA-256:
`f7ccdf6b1a6d85e732d0b2d5c954f5eedea4c20ace1da6036e5c4698e230b3e0`.
Temporary normalization uses the same byte-checked decompression/GLOG removal
as 1996; the committed original and earlier fixture remain unchanged.
`play-padhattan-ridge-2000-manual` runs for two years by default, six with
`--soak`, requiring all train/ship/aircraft heads to move, carry cargo and earn
delivery revenue; aircraft must also reach flying state. Crossing states and
subsidy offers/awards are recorded, without proving live crossing audio, every
PBS route, buoy traversal or a particular subsidy multiplier.
Remaining branch gaps are tracked in [#156](https://github.com/fetch-laboratories/openttd-rust/issues/156).

## Later owner-built structures save (#183)

`padhattan-ridge-2006.sav` continues the owner's game, supplied as
`Padhattan Ridge Transport, Sep 21st, 2006.sav`. GLOG identifies OpenTTD 15.3 /
save version 362. The paused 128x128 temperate game has one human company,
no AI, GameScript or NewGRFs, and breakdowns enabled. The original 47,940 bytes
are distributed under the fork's GPLv2 license with the owner's permission.
SHA-256: `603ce345ef3e50a3e49ef747dc811c2956dcfd34619db4acb10c2b67d2773067`.
Normalization decompresses OTTX to OTTN and removes only GLOG, byte-checking
all 61 remaining chunks; this original and both earlier owner saves stay unchanged.

Inventory is separate from use: 27 road vehicles, four trains (14 parts), four
ships, seven aircraft (19 parts), 42 monorail railway tiles (41 plain, one depot),
two monorail tunnels, five road bridges, one clear canal tile and two locks (six parts). There is no
rail bridge or aqueduct. The two older passenger trains remain stationary in the
reference run; the default movement/cargo/delivery checks select active trains
37/43, road vehicle 45, all four ships and all seven aircraft instead.

## Later owner-built electrified save (#221)

`padhattan-ridge-2016.sav` continues the same game, supplied as
`Padhattan Ridge Transport, May 26th, 2016.sav` (53,108 bytes; GLOG: OpenTTD
15.3 / save version 362; same company, settings and license terms as #183).
SHA-256: `16d78671c5665e7d59cb2ac0edbf8698cf2ff03c5a50ebd4c5b1c9b32a1a19c9`.
Normalization removes only GLOG (61 chunks byte-checked); older saves are unchanged.

Inventory: 24 road vehicles, three trains (16 parts), five ships, 13 aircraft
(34 parts); 126 rail (eight signal, two depot), 42 monorail (one depot) and,
new since 2006, 41 electrified tiles (one depot); two monorail tunnels, six road
bridges, two crossings, one canal tile, two locks and six ship depots. There is
no rail bridge, road tunnel or aqueduct. The two older passenger trains are gone.
In the reference, aircraft 26, 48 and 57 crash and are deleted; every other head
moves, carries cargo and earns delivery revenue, including the nine-part electric
train 5 and new ship 70. `HEADS_2016` requires these in
`play-padhattan-ridge-2016-manual` (two years, six with `--soak`), with the #183
monorail/tunnel/road-bridge/lock occupancy checks and the `TRAIN_BRANCHES`
witnesses. Occupancy is sampled every 32 days, so the new road bridge (heads
15037/15041) and tunnel entry at tile 1217 are not required; branch gaps stay in
[#156](https://github.com/fetch-laboratories/openttd-rust/issues/156).

```sh
python3 tools/migration.py simulate play-padhattan-ridge-2016-manual --self --jobs 2
python3 tools/migration.py simulate play-padhattan-ridge-2016-manual --jobs 2
python3 tools/migration.py simulate play-padhattan-ridge-2016-manual --soak --jobs 2
```

## Reference-built supplemental aircraft save (#86)

`aircraft-route.sav` is a separate 128x128 temperate save generated by the
pinned original with the GPLv2 committed deterministic setup AI in
[`tools/aircraft-scenario-ai`](../../tools/aircraft-scenario-ai/README.md).
It runs a small plane and helicopter between a city and metropolitan airport,
with passengers and mail, no GameScript or NewGRFs. Comparison loads omit
the setup AI and require the idle dummy AI replacement. The JSON manifest
records input/script hashes and generation settings; the linked README
gives exact reproduction and comparison commands and coverage limits.
Only optional input GLOG history is removed; every other chunk is unchanged.
The original owner-built saves retain their original bytes; the five converted
road, water and aircraft fixtures are stored as OTTX with their uncompressed
OTTN payload bytes preserved and checked via `uncompressed_sha256`.

## Reference-built road crossing (#156)

`road-crossing.sav` adds one level crossing to the existing water-ferry fixture
through unchanged reference game commands. Its JSON record and
[`tools/road-scenario-ai`](../../tools/road-scenario-ai/README.md) record preparation
and reproduction. Comparison uses typed vehicle-position inputs and a read-only
AI crash-event observer; it changes no map bytes and compares every saved chunk.

`road-flooding.sav` uses the same constructor to enclose three sea-level road tiles
with twelve canals. Its record lists the source, typed stopped-bus/link-job
preparation and unchanged-reference commands. During comparison a single legal
canal removal lets ordinary sea flooding crash the bus; position edits preserve
its existing 18 passengers. The road scenario README records the fixed event,
counter/RNG checkpoint and negative probe. No map bytes are patched.

## Backdrop of the land information windows (#507)

`community-arctic-1970.sav` is a 256x256 arctic map after twenty years of play by four AIs
of 2008 to 2014, in the unchanged original (SHA-256
`b3714b1ce9a7a78f5c87a734bf41e9ddd71448efbbceddcf965ca55349ccb9be`). `gui-land-info` and
`gui-errors` click on its rivers, tunnels, lighthouse and stations while it is paused; its
AIs are not installed, and no scenario plays it on.

## Grown worlds (#1624)

`world-modern-grown.sav` and `world-busy-grown.sav` are games that the unchanged original
played for years with the scripts, add-ons and settings of their entry in
[`worlds.py`](../../tools/simulation/worlds.py), which goes on from them. The JSON beside
each records the command, the digest of everything the growing depended on, the save's
SHA-256 and what happened in those years. A changed entry or package fails the scenario
until the save is grown again:

```sh
python3 -m tools.simulation.worlds grow modern-grown busy-grown
```

They hold script state and add-on identities, no script source or add-on data.

## Captured world load-error fixture (#1632)

`world-load-errors.sav` and `world-load-errors.json` hold a 64×64 exit save, empty stderr,
and verbatim `console.log` output from a real run of the pinned OpenTTD 15.3 reference
loading the fork-generated `error-fatal-valid.grf` fixture (packed in `fatal-fixture.tar`)
and executing `start_ai "NoSuchAI"`. `tools/test-simulation.py` uses this captured original
output to verify that `worlds.deaths()` and `worlds.newgrf_problems()` catch console-only
AI load failures and disabled NewGRFs whose `NGRF` chunk still matches the expected pin.
