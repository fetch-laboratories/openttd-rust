# Water fixtures (#104 / ship slice of #86)

Agent: /root/water_regions_104 | Model: gpt-6.1-sol | Reasoning effort: high
Original fixture preparation: /root | Model: gpt-6-astra | Reasoning effort: xhigh

`setup.nut` (GPLv2) builds two committed saves, `water-ferry.sav` and
`water-structures.sav`, through unchanged game APIs. It replaces StationList only
in an isolated reference runtime. The JSON manifest beside each save records
script/input hashes, optional funding and normalization. Only setup-AI identity is
renamed and input GLOG removed; other bytes remain unchanged. Scenarios that load
the saves run the idle dummy AI. The structures are a lock, canals, two isolated
water patches and a cross-region aqueduct.

```sh
python3 tools/migration.py build --jobs 2
python3 tools/simulate.py --prepare-water-save ferry
python3 tools/simulate.py --prepare-water-save structures
```
