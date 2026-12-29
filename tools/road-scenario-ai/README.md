# Road crash fixtures (#156)

Agent: /root/coverage_gaps_156_resume | Model: gpt-6.1-sol | Reasoning effort: high
Flooding: /root/road_flooding_coverage_156 | Model: gpt-6.1-sol | Reasoning effort: high

`setup.nut` builds two committed saves, `road-crossing.sav` and
`road-flooding.sav`, that other scenarios load. It loads the committed
`water-ferry.sav` in an isolated pinned-reference runtime. The scripts retain the
source AI name `WaterScenes`, so the existing company runs them without an AIPL
edit. Each save retains the existing map, vehicles and company; only optional
input GLOG history is removed. Its JSON record lists the source, scripts,
construction marker and raw/normalized hashes. No map bytes are patched.

`road-crossing.sav` has one crossing built through `AIRoad.BuildRoad`. The first
legal owned, flat, straight rail tile is 10005.

`road-flooding.sav` has a road below twelve canals. Typed preparation stops bus 21
to retain its 18 passengers and postpones loaded link jobs by 32 days. Fifteen
`BuildCanal` commands cover a 5x3 sea rectangle; three `RemoveCanal` commands
clear its interior before `BuildRoadFull` creates road tiles 1200--1202. The
twelve remaining passive canals prevent flooding.

Reproduction (retain or move any previous preparation directory first):

```sh
python3 tools/migration.py build --jobs 2
PYTHONPATH=tools python3 -m simulation.roads --prepare-crossing
PYTHONPATH=tools python3 -m simulation.roads --prepare-flooding
```
