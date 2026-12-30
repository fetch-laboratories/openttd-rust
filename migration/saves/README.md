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

## Road and tram rings with a custom station (#1644)

`road-and-tram-february.sav` and `road-and-tram-march.sav` are one game of the unchanged
original (64x64, temperate, 1 February and 1 March 2045), recompressed and otherwise as it
wrote them. `tools/test-worlds.py` reads what `ledger.py` counts between the two, which no
other save here has: a van and an articulated truck on a road, an articulated tram on a tram
track, another tram on tiles that have both, and, in March only, a rail station drawn by
Industrial Stations Renewal. No scenario loads them. They name two add-ons (Road Hog and
Industrial Stations Renewal, as in [`packages.json`](../community-ai/packages.json)) and hold no
data of either.

SHA-256: `b8a50f01fa3cab51659f7cab5c4d4e59eecf36954efe7eea6fdad930337e338e` (February),
`d8830bbe791a40af7aba17ed33e9d77e4c12e97cdadbddbb9a50c5f18ff166e4` (March).

They are the saves of months 2 and 3 of this `World`, played by `worlds.alone`, with the
script below under the name of `WorldTycoon`: `climate="temperate"`, `start=2045`, `seed=2`, `months=3`, `map_log2=6`, Road Hog
before the station set, and the settings `difficulty` (`terrain_type` 0, `quantity_sea_lakes` 0,
`max_loan` 2000000, `town_council_tolerance` 3, `number_towns` 1, `industry_density` 0) and
`vehicle.never_expire_vehicles`.

<details><summary>The script (GPLv2)</summary>

```squirrel
class Rings extends AIController {
	at = null;
	function At(x, y) { return this.at + AIMap.GetTileIndex(x, y); }
	function Must(what, ok) { if (!ok) throw what + " " + AIError.GetLastErrorString(); return ok; }
	function Lay(y, type) {
		AIRoad.SetCurrentRoadType(type);
		foreach (leg in [[0, y, 7, y], [7, y, 7, y + 3], [7, y + 3, 0, y + 3], [0, y + 3, 0, y]]) this.Must("leg", AIRoad.BuildRoadFull(this.At(leg[0], leg[1]), this.At(leg[2], leg[3])));
	}
	function Stops(y, kind) {
		foreach (stop in [y, y + 3]) this.Must("stop", AIRoad.BuildDriveThroughRoadStation(this.At(3, stop), this.At(4, stop), kind, AIStation.STATION_NEW));
	}
	function Run(y, x, engine, cargo) {
		local depot = this.At(x, y + 1);
		this.Must("depot", AIRoad.BuildRoadDepot(depot, this.At(x, y)) && AIRoad.BuildRoad(depot, this.At(x, y)));
		local v = AIVehicle.BuildVehicleWithRefit(depot, engine, cargo);
		this.Must("vehicle " + engine, AIVehicle.IsValidVehicle(v));
		this.Must("orders", AIOrder.AppendOrder(v, this.At(3, y), AIOrder.OF_NONE) && AIOrder.AppendOrder(v, this.At(3, y + 3), AIOrder.OF_NONE));
		this.Must("start", AIVehicle.StartStopVehicle(v));
	}
	function Pick(cargo, tram, articulated) {
		foreach (e, unused in AIEngineList(AIVehicle.VT_ROAD)) {
			if (AIEngine.IsBuildable(e) && AIEngine.CanRefitCargo(e, cargo) && AIEngine.IsArticulated(e) == articulated && AIRoad.GetRoadTramType(AIEngine.GetRoadType(e)) == (tram ? AIRoad.ROADTRAMTYPES_TRAM : AIRoad.ROADTRAMTYPES_ROAD)) return e;
		}
		throw "no engine";
	}
	function Save() { return {}; }
	function Start() {
		AIController.SetCommandDelay(1);
		AICompany.SetLoanAmount(AICompany.GetMaxLoanAmount());
		for (local t = 0; this.at == null; t++) {
			local tile = AIMap.GetTileIndex(2 + t % 48, 2 + t / 48);
			if (t > 48 * 44) throw "no site";
			if (AITile.GetMinHeight(tile) < 1 || !AITile.IsBuildableRectangle(tile, 12, 16)) continue;
			AITile.LevelTiles(tile, tile + AIMap.GetTileIndex(12, 16));
			this.at = tile + AIMap.GetTileIndex(1, 1);
		}
		local pass = 0, mail = 2;
		local road = AIRoadTypeList(AIRoad.ROADTRAMTYPES_ROAD).Begin(), tram = AIRoadTypeList(AIRoad.ROADTRAMTYPES_TRAM).Begin();
		this.Lay(0, road); this.Stops(0, AIRoad.ROADVEHTYPE_TRUCK);
		this.Run(0, 5, this.Pick(mail, false, false), mail);
		this.Run(0, 2, this.Pick(mail, false, true), mail);
		this.Lay(5, tram); this.Stops(5, AIRoad.ROADVEHTYPE_BUS);
		this.Run(5, 5, this.Pick(pass, true, true), pass);
		this.Lay(10, road); this.Lay(10, tram); this.Stops(10, AIRoad.ROADVEHTYPE_BUS);
		this.Run(10, 5, this.Pick(pass, true, true), pass);
		print("WORLD rings ok");
		while (AIDate.GetMonth(AIDate.GetCurrentDate()) == 1) this.Sleep(20);
		this.Sleep(200);
		AIRail.SetCurrentRailType(AIRailTypeList().Begin());
		this.Must("station", AIRail.BuildNewGRFRailStation(this.At(9, 0), AIRail.RAILTRACK_NW_SE, 1, 3, AIStation.STATION_NEW, 1, AIIndustryType.INDUSTRYTYPE_UNKNOWN, AIIndustryType.INDUSTRYTYPE_UNKNOWN, 50, true));
		print("WORLD station ok");
		while (true) this.Sleep(1000);
	}
}
```

</details>

## A line with pre-signals, a waterway, a road tunnel and a new steel mill (#1644)

`rail-and-water-january.sav`, `rail-and-water-april.sav` and `rail-and-water-may.sav` are one
game of the unchanged original (64x64, temperate, 2045), recompressed and otherwise as it wrote
them: before the script starts, on 1 April and on 1 May. `tools/test-worlds.py` reads what
`ledger.py` counts between them, which no other save here has: entry, exit and combo signals
that change, a waterway that loses a lock, a canal and a ship depot in April, a bus inside a
tunnel, and a mill that makes its first steel in April. No scenario loads them, and they name
no add-on.

SHA-256: `ae9565ff75af2f24cebefec59f391a4174bf606fbf8adef30b4b5fd18eeeb7bc` (January),
`40bab437daa4188e43e0283d463943610094f193b34e605f86b2ed17f68306a8` (April),
`0c96ad1613db1111b7d9267a1ed319d9998d730d78dff47c2058885e0ad1d2a1` (May).

They are the saves `dmp_cmds_00000000_00000000` and of months 4 and 5 of this `World`, played by
`worlds.alone`: `climate="temperate"`, `start=2045`, `seed=2`, `months=5`, `map_log2=6`,
`ai={"WorldTycoon": "landscape=1"}` and the settings `EVERYTHING` with `max_loan` 100000000,
`number_towns` 1, `industry_density` 0 and `construction.raw_industry_construction` 1. The script
is `WorldTycoon` as the second pull request of #1644 left it, with a member `mine = -1` and these
functions in place of `Start`:

<details><summary>The functions (GPLv2)</summary>

```squirrel
	function Start() {
		this.passengers = this.TownCargo(AICargo.TE_PASSENGERS);
		this.mail = this.TownCargo(AICargo.TE_MAIL);
		this.Work("company", this.Company);
		for (local y = 2; this.origin == null && y < 56; y++) for (local x = 2; this.origin == null && x < 30; x++) {
			local tile = AIMap.GetTileIndex(x, y);
			if (AITile.GetMinHeight(tile) > 0 && AITile.IsBuildableRectangle(tile, 31, 7) && this.Level(tile, 31, 7)) this.origin = tile + AIMap.GetTileIndex(1, 1);
		}
		local type = AIRailTypeList().Begin();
		this.special = 0;
		this.Work("rail", function() : (type) { this.Rail(0, type); });
		this.Work("trains", function() : (type) { this.Trains(0, type); });
		this.Work("full-load", this.FullLoad);
		this.Work("yard", this.Yard);
		this.Work("waterway", this.Waterway);
		this.Work("ship", this.Ship);
		this.road_route = { type = AIRoadTypeList(AIRoad.ROADTRAMTYPES_ROAD).Begin() };
		this.Sleep(74 * 3);
		this.Work("road-tunnel", this.RoadTunnel);
		this.Work("mine", this.Mine);
		while (AIDate.GetMonth(AIDate.GetCurrentDate()) < 3) this.Sleep(1);
		this.Sleep(74 * 2);
		this.Work("freight", function() { this.Freight(AIIndustryType.GetProducedCargo(this.mine).Begin()); });
		while (AIDate.GetMonth(AIDate.GetCurrentDate()) < 4) this.Sleep(1);
		this.Work("close-waterway", this.CloseWaterway);
		while (true) this.Sleep(1000);
	}

	/* Fund an iron ore mine with room beside it. */
	function Mine() {
		foreach (type, unused in AIIndustryTypeList()) if (AIIndustryType.GetName(type) == "Iron Ore Mine") this.mine = type;
		for (local tile = 0; tile < AIMap.GetMapSize(); tile++) if (AITile.IsBuildableRectangle(tile, 23, 10) && AIIndustryType.BuildIndustry(this.mine, tile)) return;
		throw "no place";
	}
```

</details>

## A game that loaded its own save (#1644)

`own-scripts-march.sav` and `own-scripts-april.sav` are one game of the unchanged original
(128x128, temperate, 1 March and 1 April 2045), recompressed and otherwise as it wrote them.
The game loaded the first of them as soon as it had written it. `tools/test-worlds.py` reads
from them the numbers of turns and months that `WorldTycoon` and `WorldDirector` save, which no
other save here has. No scenario loads them, and they name no add-on.

SHA-256: `edac95c1d5036a6bfc03c1be46c0c8f3dd748af9bb33450ca7a6b8e838d31c6d` (March),
`4baa0c6a8ade6354301e6fd9cf2f303b525817164cdc8d82d4307e22efdceb9f` (April).

They are the saves of months 3 and 4 of the world `everything`, played by `worlds.alone` with the
scripts as the third pull request of #1644 left them and with `seed=3`, `months=4`, `map_log2=7`,
no add-ons, `number_towns` 1 and `industry_density` 0.
