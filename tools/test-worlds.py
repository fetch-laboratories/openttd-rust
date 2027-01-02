#!/usr/bin/env python3
"""Exercise community inputs, world ledgers, and grown-world checks."""

import dataclasses
import datetime
import gzip
import hashlib
import io
import json
import shutil
import sys
import tarfile
import tempfile
import unittest
import unittest.mock
from dataclasses import replace
from pathlib import Path
from types import SimpleNamespace
from typing import Any, cast
from unittest.mock import patch

from simulation import (
    community_ai,
    downloads,
    ledger,
    newgrf_drawing,
    newgrf_loading,
    savegame,
    world_specs,
    worlds,
)
from simulation import core as simulate

import migration

simulate.scenario_modules()


def community_package(archive: bytes, name: str = "fixture") -> community_ai.Package:
    return community_ai.Package(
        name=name,
        version="1",
        kind="newgrf",
        uid="12345678",
        md5="1" * 32,
        sha256=hashlib.sha256(archive).hexdigest(),
        license="test",
        file=f"12345678-{name}-1.tar.gz",
    )


class CommunityInputTests(unittest.TestCase):
    def test_download_and_cached_archive_hashes_are_required(self) -> None:
        payload = gzip.compress(b"pinned package bytes")
        package = community_package(payload)
        self.assertEqual(
            package.url,
            f"https://bananas-cdn.openttd.org/newgrf/12345678/{'1' * 32}/{package.file}",
        )
        with tempfile.TemporaryDirectory() as directory:
            cache = Path(directory) / "community"
            archive = cache / "newgrf" / package.file
            with patch.object(community_ai, "CACHE", cache):
                with (
                    patch.object(
                        downloads, "download", lambda _, path: path.write_bytes(b"bad")
                    ),
                    self.assertRaisesRegex(RuntimeError, "download hash mismatch"),
                ):
                    community_ai.fetch([package])
                self.assertFalse(archive.exists())
                with patch.object(
                    downloads,
                    "download",
                    side_effect=lambda _, path: path.write_bytes(payload),
                ) as curl:
                    for _ in range(2):
                        (tar,) = community_ai.fetch([package]).values()
                    self.assertEqual(tar.read_bytes(), b"pinned package bytes")
                    self.assertEqual(curl.call_count, 1)
                    archive.write_bytes(b"corrupt")
                    with self.assertRaisesRegex(
                        RuntimeError, "cached input hash mismatch"
                    ):
                        community_ai.fetch([package])

    def test_installed_archives_stay_out_of_the_evidence(self) -> None:
        import ci_native

        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            tar = root / "fixture.tar"
            tar.write_bytes(b"third-party input")
            package = community_package(b"")
            run = root / ".local/simulation/run/world/plain/reference"
            run.mkdir(parents=True)
            with (
                patch.object(community_ai, "fetch", return_value={package: tar}),
                patch.object(community_ai, "packages", return_value=(package,)),
            ):
                community_ai.install([package.name], run)
            self.assertEqual(len(list(run.rglob("*.tar"))), 4)
            (run / "stderr.log").write_text("scenario failed")
            (run / "exit.sav").write_bytes(b"save metadata")
            (run / "step-3.png").write_bytes(b"both games' screens")
            evidence = root / "evidence"
            with patch.object(ci_native, "ROOT", root):
                ci_native.collect_evidence(evidence)
            self.assertEqual(
                sorted(p.name for p in evidence.rglob("*") if p.is_file()),
                ["exit.sav", "stderr.log", "step-3.png"],
            )

    def test_game_library_folder_and_duplicate_non_library_rejection(self) -> None:
        self.assertEqual(community_ai.SCRIPT_FOLDERS["game-library"], "game/library")
        lib_v1 = replace(
            community_package(b"v1", "SharedLib"),
            kind="game-library",
            version="1",
            file="1-v1.tar.gz",
        )
        lib_v2 = replace(
            community_package(b"v2", "SharedLib"),
            kind="game-library",
            version="2",
            file="1-v2.tar.gz",
        )
        ai_a = replace(
            community_package(b"a", "Bot"), kind="ai", version="1", file="2-a.tar.gz"
        )
        ai_dup = replace(
            community_package(b"b", "Bot"), kind="ai", version="2", file="2-b.tar.gz"
        )
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            tars = {}
            for pkg in (lib_v1, lib_v2, ai_a):
                t = root / pkg.tar
                t.write_bytes(b"tar")
                tars[pkg] = t
            run = root / "run"
            run.mkdir()
            with (
                patch.object(
                    community_ai, "packages", return_value=(lib_v1, lib_v2, ai_a)
                ),
                patch.object(community_ai, "fetch", return_value=tars),
            ):
                self.assertEqual(community_ai.named(["Bot"]), [ai_a, lib_v1, lib_v2])
                community_ai.install(["Bot"], run)
            self.assertTrue((run / "ai" / ai_a.tar).is_file())
            self.assertTrue((run / "game/library" / lib_v1.tar).is_file())
            self.assertTrue((run / "game/library" / lib_v2.tar).is_file())
        with (
            patch.object(community_ai, "packages", return_value=(ai_a, ai_dup)),
            self.assertRaisesRegex(
                ValueError, "duplicate non-library package name: Bot"
            ),
        ):
            community_ai.named(["Bot"])


SAVES = simulate.ROOT / "migration/saves"


class LedgerTests(unittest.TestCase):
    """The owner's save of 2000 holds income, deliveries, moving vehicles and a won
    subsidy; the one of 2006 continues the same game."""

    SAVES = tuple(
        simulate.ROOT / f"migration/saves/padhattan-ridge-{year}.sav"
        for year in (2000, 2006)
    )

    def test_what_the_input_already_holds_is_no_event(self) -> None:
        self.assertEqual(ledger.ledger([self.SAVES[0]] * 3, [], []), {})

    def test_what_happens_between_two_saves_is_counted(self) -> None:
        happened = ledger.ledger(
            self.SAVES,
            [
                "cmd: 000b1d9c; 00; 02; 00000001; 00000000; AABB (CmdBuildVehicle)",
                "cmd: 000b1d9c; 00; 02; 00000001; 00000000; AABB (CmdPlaceSign)",
                "cmdf: 000b1d9c; 00; 02; 00000001; 00000000; AABB (CmdBuildVehicle)",
            ],
            ["dbg: [script:2] [0] [P] WORLD road ok", "[P] WORLD rail failed: no site"],
        )
        self.assertEqual(happened["command/2/BuildVehicle"], 1)
        self.assertEqual(happened["action_command/2/BuildVehicle"], 1)
        self.assertEqual(happened["command/2/PlaceSign"], 1)
        self.assertNotIn("action_command/2/PlaceSign", happened)
        self.assertEqual(happened["work/road"], 1)
        self.assertNotIn("work/rail", happened)
        for event in ("moved/0/ship", "moved/helicopter", "called/roadveh"):
            self.assertGreater(happened[event], 0, event)
        self.assertGreater(happened["days"], 5 * 365)

    def test_a_moved_tram_is_told_from_a_moved_road_vehicle(self) -> None:
        """Between the two saves a van and an articulated truck go round a road, one tram
        round a tram track, and another tram round a ring that has both on every tile."""
        saves = [
            SAVES / f"road-and-tram-{month}.sav" for month in ("february", "march")
        ]
        happened = ledger.ledger(saves, [], [])
        self.assertEqual(happened["moved/0/roadveh"], 4)
        self.assertEqual(happened["moved/road/ROAD"], 2)
        self.assertEqual(happened["moved/tram/ELRL"], 1)
        self.assertEqual(happened["moved/articulated_roadveh"], 3)
        self.assertEqual(happened["moved/articulated_road"], 1)
        self.assertEqual(happened["moved/articulated_tram"], 1)
        # A tile without road has no road type, whatever its bits say.
        state = ledger.State(saves[1])
        self.assertEqual(state.map["MAPT"][0] >> 4, 7)  # MP_VOID
        self.assertIsNone(state.roadtype(0))

    def test_a_custom_station_counts_once_it_is_built(self) -> None:
        saves = [
            SAVES / f"road-and-tram-{month}.sav" for month in ("february", "march")
        ]
        happened = ledger.ledger(saves, [], [])
        # Industrial Stations Renewal, as its documents write the ID.
        self.assertEqual(happened["custom_station/4A430002"], 1)
        self.assertEqual(happened["custom_station_kind/4A430002"], 1)
        self.assertEqual(happened["station_built"], 1)
        # Station 6 of the game has station 3 of the set.
        self.assertEqual(
            ledger.custom_stations(ledger.State(saves[1]).stations),
            {(6, "4A430002", 3)},
        )
        # A second station like it is another station, but no other kind.
        old, new = (ledger.State(save) for save in saves)
        new.stations[7] = new.stations[6]
        seen = ledger.defaultdict(set)
        ledger.step(ledger.Counter(), seen, old, new)
        self.assertEqual(len(seen["custom_station/4A430002"]), 2)
        self.assertEqual(seen["custom_station_kind/4A430002"], {3})
        # One that the first save already holds is no event.
        self.assertEqual(ledger.ledger([saves[1]] * 2, [], []), {})

    # What the original logged around the load of `own-scripts-march.sav`, shortened.
    TRACE = (
        "cmd: 000b65d6; 1f; 00; 00000078; 00000000; 3200000000 (CmdStartStopVehicle)",
        "save: 000b65e4; 49; autosave/dmp_cmds_month_003.sav",
        "load: dmp_cmds_month_003.sav",
        "cmd: 000b65e4; 49; ff; 00000047; 00000000; 0100 (CmdPause)",
        "cmd: 000b65e5; 02; 12; 00000039; 00000000; 0180F0FA0200000000 (CmdSetCompanyMaxLoan)",
        "cmd: 000b65e6; 00; 00; 0000000f; 00000000; 2D140000C91500000100 (CmdConvertRail)",
    )
    LOG = (
        "dbg: [script:2] [0] [P] WORLD event-19 ok",
        "dbg: [script:2] [0] [P] WORLD loaded ok",
        "dbg: [script:2] [18] [P] WORLD loaded ok",
        "dbg: [script:2] [18] [P] WORLD page ok",
        "dbg: [script:2] [0] [P] WORLD convert ok",
    )

    def test_what_comes_after_the_load_of_a_save_is_told_apart(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            saves = [
                Path(directory) / f"dmp_cmds_month_{month}.sav"
                for month in ("003", "004")
            ]
            for save, month in zip(saves, ("march", "april"), strict=True):
                shutil.copy(SAVES / f"own-scripts-{month}.sav", save)
            happened = ledger.ledger(saves, self.TRACE, self.LOG)
            unloaded = ledger.ledger(saves, self.TRACE[:2], self.LOG)
        self.assertEqual(
            {
                name: count
                for name, count in happened.items()
                if name.startswith("after_load/")
            },
            {
                "after_load/action_command/0/ConvertRail": 1,
                "after_load/action_command/18/SetCompanyMaxLoan": 1,
                "after_load/command/0/ConvertRail": 1,
                "after_load/command/18/SetCompanyMaxLoan": 1,
                "after_load/command/255/Pause": 1,
                "after_load/interrupted_turn/ai0": 5,
                "after_load/turns/ai0": 3,
                "after_load/turns/game0": 2,
                "after_load/work/convert": 1,
                "after_load/work/loaded": 2,
                "after_load/work/page": 1,
            },
        )
        self.assertEqual(happened["work/event-19"], 1)
        self.assertFalse([n for n in unloaded if n.startswith("after_load/")])

    def test_a_script_that_begins_again_or_dies_does_not_go_on(self) -> None:
        def turns(*later: dict[str, int]) -> dict[str, int]:
            loaded = ("dmp_cmds_month_003.sav", {"ai0": 5})
            saves = [(f"{number}.sav", found) for number, found in enumerate(later)]
            return ledger.after_load(self.TRACE[2:3], (), [loaded, *saves], {})

        self.assertEqual(turns({"ai0": 5}, {"ai0": 8}), {"after_load/turns/ai0": 3})
        # It may have caught up by the end, and a script that died saves nothing.
        for later in ([{"ai0": 2}, {"ai0": 99}], [{"ai0": 8}, {}], []):
            with self.subTest(later=later):
                self.assertEqual(turns(*later), {})

    def test_new_waterways_and_tunnels_are_counted_by_tile(self) -> None:
        for before, after, built in (
            ("padhattan-ridge-1996", "padhattan-ridge-2000", {"ship_depot": 6}),
            (
                "padhattan-ridge-2000",
                "padhattan-ridge-2006",
                {"canal": 1, "lock": 6, "rail_tunnel": 4},
            ),
            (
                "water-ferry",
                "water-structures",
                {"aqueduct": 2, "canal": 25, "lock": 3, "ship_depot": 2},
            ),
            # Another map: the grown world has one road tunnel and nine for rail.
            ("water-ferry", "world-busy-grown", {"rail_tunnel": 18, "road_tunnel": 2}),
        ):
            with self.subTest(after=after):
                happened = ledger.ledger(
                    [SAVES / f"{before}.sav", SAVES / f"{after}.sav"], [], []
                )
                self.assertEqual(
                    {
                        k: n
                        for k, n in happened.items()
                        if k.startswith("built/") and "/signal_" not in k
                    },
                    {f"built/{name}": tiles for name, tiles in built.items()},
                )

    def test_a_canal_that_a_structure_leaves_is_not_built(self) -> None:
        """`RemoveShipDepot` keeps the water class: a depot on a canal leaves a canal, and so
        do the ends of a lock. `RemoveLock` clears its middle: a canal there is built."""
        old, new = (ledger.State(SAVES / "water-structures.sav") for _ in range(2))
        depot = {48794, 48795}  # The save's other ship depot is on the sea.
        self.assertLess(depot, new.structures["ship_depot"])
        new.structures["ship_depot"] -= depot
        lock = {48799, 48800, 48801}
        self.assertEqual(new.structures.pop("lock"), lock)
        new.structures["canal"] |= depot | lock
        seen: dict[str, set[Any]] = ledger.defaultdict(set)
        ledger.step(ledger.Counter(), seen, old, new)
        self.assertEqual(seen["built/canal"], {48800})
        # The other way round: what is built on a canal does not take it away.
        ledger.step(ledger.Counter(), seen, new, old)
        self.assertEqual(seen["removed/canal"], set())

    def test_signals_are_told_by_type_and_a_change_of_their_state(self) -> None:
        january, april, may = (
            SAVES / f"rail-and-water-{month}.sav"
            for month in ("january", "april", "may")
        )

        def of_signals(*saves: Path) -> dict[str, int]:
            happened = ledger.ledger(saves, [], [])
            return {name: n for name, n in happened.items() if "/signal_" in name}

        self.assertEqual(
            of_signals(january, april),
            {
                "built/signal_combo": 1,
                "built/signal_entry": 1,
                "built/signal_exit": 1,
                "built/signal_one_way_path": 4,
            },
        )
        # Only a train changes a signal; none is built.
        self.assertEqual(
            of_signals(april, may),
            {f"changed/signal_{kind}": 1 for kind in ("combo", "entry", "exit")},
        )
        grown = of_signals(SAVES / "water-ferry.sav", SAVES / "world-busy-grown.sav")
        self.assertEqual(
            grown,
            {
                "built/signal_block": 7,
                "built/signal_path": 17,
                "built/signal_one_way_path": 54,
            },
        )

    def test_a_waterway_is_taken_away_and_built_again(self) -> None:
        january, april, may = (
            SAVES / f"rail-and-water-{month}.sav"
            for month in ("january", "april", "may")
        )
        happened = ledger.ledger([april, may], [], [])
        gone = {"canal": 1, "lock": 3, "ship_depot": 2}
        for name, tiles in gone.items():
            self.assertEqual(happened[f"removed/{name}"], tiles)
            self.assertNotIn(f"built/{name}", happened)
            self.assertNotIn(f"rebuilt/{name}", happened)
        # What stands for the first time is not built once more.
        built = ledger.ledger([january, april], [], [])
        self.assertEqual(built["built/lock"], 6)
        self.assertEqual([name for name in built if name.startswith("rebuilt/")], [])
        # May, then April again: what April has back was built once more.
        before, old, new = map(ledger.State, (january, april, may))
        seen: dict[str, set[Any]] = ledger.defaultdict(set)
        ledger.step(ledger.Counter(), seen, old, new)
        ledger.step(ledger.Counter(), seen, new, old)
        for name, tiles in gone.items():
            self.assertEqual(len(seen[f"rebuilt/{name}"]), tiles)
        # Drained to the last tile: the 7 canals that show, and those under two depots,
        # two docks and the ends of two locks.
        seen.clear()
        ledger.step(ledger.Counter(), seen, old, before)
        self.assertEqual(len(seen["removed/canal"]), 7 + 4 + 2 + 4)
        # The same where no canal shows in either save.
        old.canals -= old.structures.pop("canal")
        seen.clear()
        ledger.step(ledger.Counter(), seen, old, before)
        self.assertEqual(len(seen["removed/canal"]), 4 + 2 + 4)

    def test_only_what_is_inside_uses_a_tunnel_or_an_aqueduct(self) -> None:
        saves = [SAVES / f"rail-and-water-{month}.sav" for month in ("april", "may")]
        old, new = map(ledger.State, saves)

        def used() -> dict[str, int]:
            seen: dict[str, set[Any]] = ledger.defaultdict(set)
            ledger.travel(seen, old, new)
            return {k: len(v) for k, v in seen.items() if k.startswith("used/")}

        self.assertEqual(used(), {"used/road_tunnel": 1, "used/ship_depot": 1})
        # The bus on the same tile, still on the road before the portal.
        (bus,) = (
            row
            for _, row in new.vehicles
            if row.get("roadveh[0]/state") == 0xFF
            and row["roadveh[0]/common[0]/tile"] in new.structures["road_tunnel"]
        )
        bus["roadveh[0]/state"] = 8
        self.assertEqual(used(), {"used/ship_depot": 1})
        # The ship on the aqueduct, and on the slope before it.
        ((_, row, prefix),) = (
            head for head in ledger.heads(new).values() if head[0] == "ship"
        )
        ship = cast(dict[str, Any], row)
        ship[prefix + "tile"] = min(new.structures["aqueduct"])
        self.assertEqual(used(), {})
        ship["ship[0]/state"] = 0x40
        self.assertEqual(used(), {"used/aqueduct": 1})
        # A ship in a lock, and one that only stands there.
        ferry = [SAVES / f"water-{name}.sav" for name in ("ferry", "structures")]
        self.assertEqual(ledger.ledger(ferry, [], [])["used/lock"], 1)
        self.assertEqual(ledger.ledger([ferry[1]] * 2, [], []), {})

    def test_an_industry_that_takes_cargo_need_not_make_anything_of_it(self) -> None:
        happened = ledger.ledger(self.SAVES, [], [])
        # The takers of 3 and 8 had their last cargo long before the second save, which
        # holds no output of theirs in its last two months.
        self.assertEqual(
            {name: n for name, n in happened.items() if name.startswith("processed/")},
            {"processed/4": 1, "processed/6": 1, "processed/7": 1},
        )
        for cargo in (3, 4, 6, 7, 8):
            self.assertEqual(happened[f"fed/{cargo}"], 1)

        def of_ore(*months: str) -> dict[str, int]:
            saves = [SAVES / f"rail-and-water-{month}.sav" for month in months]
            happened = ledger.ledger(saves, [], [])
            return {k: n for k, n in happened.items() if k.endswith("/8")}

        # A mill that has its first ore, and a month later its first steel, which the month
        # before the last does not know yet.
        ore = of_ore("january", "april")
        self.assertEqual(ore["fed/8"], 1)
        self.assertNotIn("processed/8", ore)
        steel = of_ore("april", "may")
        self.assertEqual((steel["fed/8"], steel["processed/8"]), (1, 1))

    def test_a_town_grows_when_houses_cover_more_of_it(self) -> None:
        happened = ledger.ledger(self.SAVES, [], [])
        self.assertEqual(happened["town_grown"], 6)
        towns, houses = (
            getattr(ledger.State(self.SAVES[1]), name) for name in ("towns", "houses")
        )
        self.assertLessEqual(houses.keys(), towns.keys())

    def test_the_moment_of_a_save_needs_only_its_date(self) -> None:
        for path in (*self.SAVES, SAVES / "road-and-tram-march.sav"):
            self.assertEqual(ledger.moment(path), simulate.save_moment(path))

    def test_ledger_delta_accounting(self) -> None:
        def make_state(**overrides: object) -> ledger.State:
            base: dict[str, object] = {
                "vehicles": [],
                "companies": {},
                "towns": {},
                "industries": {},
                "stations": {},
                "subsidies": {},
                "jobs": set(),
                "shares": {},
                "day": 730485,
                "quarter": (2000, 0),
                "railtypes": ["RAIL"],
                "structures": {},
                "signals": {},
                "canals": set(),
                "houses": ledger.Counter(),
                "scripts": {},
                "turns": {},
                "custom_airport_tile_frames": {},
            }
            state = SimpleNamespace(**(base | overrides))
            state.railtype = lambda _tile: "RAIL"
            state.roadtype = lambda _tile: None
            return cast(ledger.State, state)

        def truck(x: int, bd: int, serviced: int) -> dict[str, int]:
            return {
                "type": 1,
                "roadveh[0]/common[0]/subtype": ledger.FRONT,
                "roadveh[0]/common[0]/vehstatus": 0,
                "roadveh[0]/common[0]/owner": 0,
                "roadveh[0]/common[0]/x_pos": x,
                "roadveh[0]/common[0]/y_pos": 0,
                "roadveh[0]/common[0]/tile": 0,
                "roadveh[0]/common[0]/breakdowns_since_last_service": bd,
                "roadveh[0]/common[0]/date_of_last_service": serviced,
                "roadveh[0]/common[0]/last_station_visited": 0,
            }

        # StationFacility bitmask constants from src/station_type.h.
        train_bit, bus_stop, ghost_bit, waypoint_bit = 1 << 0, 1 << 2, 1 << 6, 1 << 7
        old = make_state(
            vehicles=[
                (1, truck(10, bd=2, serviced=100)),
                (2, truck(20, bd=1, serviced=100)),
                (3, truck(30, bd=3, serviced=100)),
            ],
            shares={1: -50, 2: 0, 3: 10},
            stations={1: {"facilities": bus_stop}},
            subsidies={
                0: {
                    "cargo_type": 0,
                    "src_type": 0,
                    "src": 1,
                    "dst_type": 0,
                    "dst": 2,
                    "awarded": ledger.NOBODY,
                }
            },
            companies={
                0: {
                    "cur_economy[0]/delivered_cargo": (100,),
                    "cur_economy[0]/income": 1000,
                    "old_economy[0]/delivered_cargo": (100,),
                    "old_economy[0]/income": 1000,
                }
            },
            quarter=(2000, 0),
            custom_airport_tile_frames={100: 0, 101: 2},
        )
        new = make_state(
            vehicles=[
                (1, truck(11, bd=2, serviced=100)),  # pre-existing unchanged
                (2, truck(21, bd=2, serviced=100)),  # new breakdown
                (3, truck(31, bd=1, serviced=120)),  # serviced, then broke down
            ],
            shares={1: 0, 2: 25, 3: 10},  # -50->0 ignored, 0->25 counted
            stations={
                1: {"facilities": bus_stop},
                2: {"facilities": 0},  # demolished empty ghost station ignored
                3: {"facilities": ghost_bit},  # STATION_FACILITY_GHOST ignored
                4: {"facilities": waypoint_bit | train_bit},  # rail waypoint ignored
                5: {"facilities": bus_stop},  # real new station counted
            },
            subsidies={
                0: {
                    "cargo_type": 0,
                    "src_type": 0,
                    "src": 1,
                    "dst_type": 0,
                    "dst": 2,
                    "awarded": 0,
                },
                # Newer unawarded duplicate on the same route must not hide slot 0.
                1: {
                    "cargo_type": 0,
                    "src_type": 0,
                    "src": 1,
                    "dst_type": 0,
                    "dst": 2,
                    "awarded": ledger.NOBODY,
                },
            },
            companies={
                0: {
                    "cur_economy[0]/delivered_cargo": (50,),
                    "cur_economy[0]/income": 500,
                    # Identical to old.old_economy[0]; quarter change still detected,
                    # and closed < cur clamps at 0 instead of going negative.
                    "old_economy[0]/delivered_cargo": (100,),
                    "old_economy[0]/income": 1000,
                }
            },
            quarter=(2000, 1),
            custom_airport_tile_frames={100: 3, 101: 2, 102: 1},
        )
        events: ledger.Counter[str] = ledger.Counter()
        seen: dict[str, set[Any]] = ledger.defaultdict(set)
        ledger.step(events, seen, old, new)
        self.assertEqual(seen["broken_down/roadveh"], {2, 3})
        self.assertEqual(seen["animated/custom_airport_tile"], {100})
        self.assertEqual(events["transferred"], 1)
        self.assertEqual(events["station_built"], 1)
        self.assertEqual(len(seen["subsidy_won"]), 1)
        self.assertEqual(len(seen["subsidy_offered"]), 1)
        self.assertEqual(events["delivered/0/0"], 50)
        self.assertEqual(events["income/0"], 500)
        # Quarter-close clamp: old cur_economy > closed old_economy must not subtract.
        clamped_cargo, clamped_income = ledger.delivered(
            {"cur_economy[0]/delivered_cargo": (80,), "cur_economy[0]/income": 400},
            {
                "cur_economy[0]/delivered_cargo": (10,),
                "cur_economy[0]/income": 50,
                "old_economy[0]/delivered_cargo": (60,),
                "old_economy[0]/income": 300,
            },
            turned=True,
        )
        self.assertEqual(dict(clamped_cargo), {0: 10})
        self.assertEqual(clamped_income, 50)
        self.assertEqual(ledger.economy_quarter(360 * 10 + 89, wallclock=True), (10, 0))
        self.assertEqual(ledger.economy_quarter(360 * 10 + 90, wallclock=True), (10, 1))
        self.assertEqual(
            ledger.economy_quarter(datetime.date(2000, 3, 31).toordinal() + 365, False),
            (2000, 0),
        )
        self.assertEqual(
            ledger.economy_quarter(datetime.date(2000, 4, 1).toordinal() + 365, False),
            (2000, 1),
        )

    def test_action_commands_allowlist_on_captured_traces(self) -> None:
        """Verbatim OpenTTD 15.3 `commands-out.log` lines from `world-everything` and
        `world-busy-grown`: gameplay-mutating commands count in `action_command/*`,
        while cosmetic/bookkeeping/UI commands remain in `command/*` only."""
        cosmetic = [
            "cmd: 000b383e; 14; 00; 0000003c; 00000000; 840500002336352055686C20436F616C20547275636B00 (CmdRenameVehicle)",
            "cmd: 000b65aa; 02; 00; 0000003e; 00000000; 4F6E65206F662045766572797468696E6700 (CmdRenameCompany)",
            "cmd: 000b65aa; 03; 00; 0000003f; 00000000; 412E2054657374657200 (CmdRenamePresident)",
            "cmd: 000b3838; 44; 03; 00000038; 00000000; 02204E000000000000 (CmdDecreaseLoan)",
            "cmd: 000b383e; 03; 12; 0000004f; 00000000; 1500EE808033351EEE8080311EEE8080371EEE8082311EEE8080361EEE8082341EEE808033611EEE80831EEE808033631EEE808031391EEE808261313500 (CmdTownSetText)",
            "cmd: 000b383e; 2f; 12; 00000061; 00000000; 0500EE808031641EEE80823500 (CmdSetGoalProgress)",
            "cmd: 000b3838; 06; 12; 0000008f; 00000000; 0000A907000000000000EE808032381EEE808237613900 (CmdUpdateLeagueTableElementScore)",
        ]
        gameplay = [
            "cmd: 000b3839; 22; 03; 00000018; 00000000; 4A5000004A510000000100000101 (CmdBuildLongRoad)",
            "cmd: 000b65ad; 34; 00; 00000022; 00000000; 642D00006A010100FFFFFFFF (CmdBuildVehicle)",
            "cmd: 000b65ad; 35; 00; 0000002e; 00000000; 080000000021000C00FE00000000FFFF (CmdInsertOrder)",
            "cmd: 000b3838; 20; 03; 00000025; 00000000; 2A0400000000000000000000 (CmdSendVehicleToDepot)",
            "cmd: 000b3838; 18; 03; 00000023; 00000000; C10400000000FFFFFFFF (CmdSellVehicle)",
            "cmd: 000b383e; 0c; 00; 00000077; 00000000; BE0400003806000001 (CmdCloneVehicle)",
            "cmd: 000b383e; 02; 12; 0000004d; 00000000; 1500FFFF (CmdTownGrowthRate)",
            "cmd: 000b383e; 15; 12; 00000050; 00000000; 0C000100000003 (CmdExpandTown)",
            "cmd: 000b65e7; 36; 12; 00000031; 00000000; 330005 (CmdIndustrySetFlags)",
        ]
        failed = [
            "cmdf: 000b65ac; 17; 00; 00000018; 00000000; 481E0000481C0000000100010001 (CmdBuildLongRoad)",
            "cmdf: 000b65bf; 12; 00; 00000076; 00000000; FDFF1900FFFF00 (CmdSetAutoReplace)",
        ]
        found = ledger.commands([*cosmetic, *gameplay, *failed])
        for key in (
            "command/0/RenameVehicle",
            "command/0/RenameCompany",
            "command/0/RenamePresident",
            "command/3/DecreaseLoan",
            "command/18/TownSetText",
            "command/18/SetGoalProgress",
            "command/18/UpdateLeagueTableElementScore",
        ):
            self.assertEqual(found[key], 1, key)
        actions = {k: v for k, v in found.items() if k.startswith("action_command/")}
        self.assertEqual(
            actions,
            {
                "action_command/3/BuildLongRoad": 1,
                "action_command/0/BuildVehicle": 1,
                "action_command/0/InsertOrder": 1,
                "action_command/3/SendVehicleToDepot": 1,
                "action_command/3/SellVehicle": 1,
                "action_command/0/CloneVehicle": 1,
                "action_command/18/TownGrowthRate": 1,
                "action_command/18/ExpandTown": 1,
                "action_command/18/IndustrySetFlags": 1,
            },
        )
        self.assertNotIn("command/0/BuildLongRoad", found)
        self.assertNotIn("command/0/SetAutoReplace", found)

    def test_ledger_orders_periodic_and_monthly_snapshots_chronologically(self) -> None:
        """Periodic desync dumps (`dmp_cmds_<hex>_<hex>.sav`) sort before monthly saves
        (`dmp_cmds_month_<NNN>.sav`) by filename; ledger must order by saved game moment."""
        chronological = [
            simulate.ROOT / f"migration/saves/padhattan-ridge-{year}.sav"
            for year in (2000, 2006, 2016)
        ]
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            periodic_later = root / "dmp_cmds_000b3158_000005c8.sav"
            monthly_earlier = root / "dmp_cmds_month_002.sav"
            exit_last = root / "exit.sav"
            shutil.copy(chronological[1], periodic_later)
            shutil.copy(chronological[0], monthly_earlier)
            shutil.copy(chronological[2], exit_last)
            by_filename = [*sorted(root.glob("dmp_cmds_*.sav")), exit_last]
            self.assertEqual(
                [p.name for p in by_filename],
                [
                    "dmp_cmds_000b3158_000005c8.sav",
                    "dmp_cmds_month_002.sav",
                    "exit.sav",
                ],
            )
            self.assertEqual(
                ledger.ledger(by_filename, [], []),
                ledger.ledger(chronological, [], []),
            )

    def test_a_broken_promise_is_named(self) -> None:
        promises = {"moved/*/train": 3, "subsidy_won": 1}
        happened = {"moved/0/train": 1, "moved/1/train": 2, "moved/1/ship": 9}
        self.assertEqual(
            worlds.broken(promises, happened), ["promised 1 subsidy_won, had 0"]
        )


class WorldTests(unittest.TestCase):
    """What `worlds.check` asks of the original besides its promises."""

    SAVE = worlds.grown_save("busy-grown")

    def test_the_last_save_is_the_latest_in_the_game_not_in_the_list(self) -> None:
        saves = [SAVES / f"padhattan-ridge-{year}.sav" for year in (2006, 2016, 2000)]
        self.assertEqual(worlds.last_save(saves), saves[1])
        # A game of 2013 without add-ons, listed before one of 1987 with ten.
        run = cast(
            Any,
            {"log": [], "snapshots": [self.SAVE, worlds.grown_save("modern-grown")]},
        )
        self.assertEqual(worlds.newgrf_problems(worlds.WORLDS["busy-grown"], run), [])

    def test_grow_keeps_the_latest_save_wherever_the_list_has_it(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            saves = [Path(directory) / f"{year}.sav" for year in (2016, 2000)]
            for save in saves:  # The game writes them uncompressed.
                packed = SAVES / f"padhattan-ridge-{save.name}"
                save.write_bytes(savegame.uncompressed(packed.read_bytes()))
            run = {"exit": 0, "log": [], "seconds": 1, "snapshots": saves}
            grown = Path(directory) / "world-busy-grown.sav"
            with (
                patch.object(worlds, "twice", return_value=(run, {})),
                patch.object(worlds, "unsaved", return_value=[]),
                patch.object(worlds, "broken", return_value=[]),
                patch.object(worlds, "grown_save", return_value=grown),
                patch("builtins.print"),
            ):
                worlds.grow("busy-grown")
            self.assertEqual(ledger.moment(grown), ledger.moment(saves[0]))

    def test_every_month_up_to_the_exit_save_needs_its_save(self) -> None:
        date = worlds.calendar(simulate.save_moment(self.SAVE)[0])
        start = datetime.date(date.year - 1, 12, 31)
        names = [f"dmp_cmds_month_{month:03}.sav" for month in range(2, date.month + 2)]
        with tempfile.TemporaryDirectory() as directory:
            exit_save = Path(directory) / "exit.sav"
            shutil.copy(self.SAVE, exit_save)
            saves = [Path(directory) / name for name in names]
            for save in saves:
                shutil.copy(self.SAVE, save)
            self.assertEqual(worlds.unsaved(start, [*saves, exit_save]), [])
            self.assertEqual(
                worlds.unsaved(start, [*saves[:-1], exit_save]),
                [f"no monthly save {names[-1]}"],
            )
            self.assertTrue(worlds.unsaved(start, [exit_save]))
            # The exit save counts as the last wherever the list has it.
            self.assertTrue(
                worlds.unsaved(start, [exit_save, worlds.grown_save("modern-grown")])
            )
        self.assertEqual(worlds.unsaved(start, []), ["no snapshots saved"])

    def test_install_generates_autoexec_game_start_and_soak_month_scripts(
        self,
    ) -> None:
        soak = worlds.scenarios(soak=True)
        self.assertEqual(len(soak), len(worlds.WORLDS))
        for item in soak:
            name = item["world"]
            world = worlds.WORLDS[name]
            start = (
                worlds.calendar(simulate.save_moment(Path(item["save"]))[0])
                if "save" in item
                else datetime.date(world.start, 1, 1)
            )
            end = start + datetime.timedelta(
                days=item["ticks"] // simulate.TICKS_PER_DAY
            )
            months = 12 * (end.year - start.year) + end.month - start.month
            with (
                self.subTest(world=name),
                tempfile.TemporaryDirectory() as directory,
                patch.object(worlds, "install_content"),
            ):
                run_dir = Path(directory)
                worlds.install(item, run_dir)
                self.assertIn(
                    "console.log", (run_dir / "scripts/autoexec.scr").read_text()
                )
                # What the game plays after each load must not start a world again.
                started = (run_dir / "scripts/game_start.scr").read_text()
                if world.load_month:
                    self.assertEqual(started, "on-start\n")
                    started = (run_dir / "new-game.scr").read_text()
                self.assertIn("exec month-001.scr", started)
                loading = [
                    path.name
                    for path in sorted(run_dir.glob("month-*.scr"))
                    if "\nload " in path.read_text()
                ]
                self.assertEqual(
                    loading,
                    [f"month-{world.load_month:03}.scr"] if world.load_month else [],
                )
                scripts = {p.name for p in run_dir.glob("month-*.scr")}
                for month in range(1, months + 2):
                    self.assertIn(f"month-{month:03}.scr", scripts)
                saves = [
                    run_dir / f"dmp_cmds_month_{month:03}.sav"
                    for month in range(2, months + 2)
                ]
                exit_save = run_dir / "exit.sav"
                with patch.object(
                    worlds,
                    "moment",
                    return_value=(end.toordinal() + 365, 0, 0),
                ):
                    self.assertEqual(worlds.unsaved(start, [*saves, exit_save]), [])

    def test_a_world_without_its_command_log_fails_in_both_modes(self) -> None:
        scenario = {"world": "busy-grown", "save": str(self.SAVE)}
        with tempfile.TemporaryDirectory() as directory:
            exit_save = Path(directory) / "exit.sav"
            shutil.copy(self.SAVE, exit_save)
            for mode in ("snapshots", "plain"):
                run = cast(Any, {"snapshots": [exit_save], "trace": [], "log": []})
                result = cast(Any, {"problems": [], "findings": {}})
                worlds.check(scenario, run, mode, "reference", result)
                self.assertIn(f"{mode}: no command log", result["problems"])

    def test_snapshots_mode_enforces_checked_promises(self) -> None:
        scenario = {"world": "everything-modern"}
        for happened, expect_missing in (
            ({"work/crossing": 1}, True),
            (dict(worlds.WORLDS["everything-modern"].checked_promises), False),
        ):
            with (
                self.subTest(expect_missing=expect_missing),
                tempfile.TemporaryDirectory() as directory,
                patch.object(worlds, "newgrf_problems", return_value=[]),
                patch.object(worlds, "unsaved", return_value=[]),
                patch.object(worlds, "ledger", return_value=happened),
            ):
                run = cast(
                    Any,
                    {
                        "dir": Path(directory),
                        "snapshots": [self.SAVE],
                        "trace": ["cmd: 0"],
                        "log": [],
                    },
                )
                result = cast(Any, {"problems": [], "stats": simulate.empty_stats()})
                worlds.check(scenario, run, "snapshots", "reference", result)
                if expect_missing:
                    self.assertIn("promised 1 work/convert, had 0", result["problems"])
                    self.assertIn("promised 1 work/replace, had 0", result["problems"])
                    self.assertIn("promised 1 work/restart, had 0", result["problems"])
                else:
                    self.assertEqual(result["problems"], [])

    def test_candidate_role_checks_console_and_newgrf_health_without_promises(
        self,
    ) -> None:
        """Candidate-only console/script/NewGRF errors must fail `worlds.check`, while
        ledger promises and trace presence stay on the reference role."""
        scenario = {"world": "busy-grown", "save": str(self.SAVE)}
        for mode in ("snapshots", "plain"):
            with (
                self.subTest(mode=mode),
                tempfile.TemporaryDirectory() as directory,
            ):
                run_dir = Path(directory)
                (run_dir / "scripts").mkdir()
                (run_dir / "scripts/autoexec.scr").write_text('script "console.log"\n')
                run = cast(
                    Any,
                    {"dir": run_dir, "snapshots": [self.SAVE], "trace": [], "log": []},
                )
                # Missing console.log fails candidate.
                missing = cast(Any, {"problems": [], "stats": simulate.empty_stats()})
                worlds.check(scenario, run, mode, "candidate", missing)
                self.assertEqual(
                    missing["problems"],
                    [f"{mode}: candidate: no console log written by autoexec.scr"],
                )
                # Clean console.log passes candidate even with empty trace/no ledger promises.
                (run_dir / "console.log").write_text(
                    "Console log output started to '<run>/console.log'.\n"
                    "Console log file closed.\n"
                )
                clean = cast(Any, {"problems": [], "stats": simulate.empty_stats()})
                worlds.check(scenario, run, mode, "candidate", clean)
                self.assertEqual(clean["problems"], [])
                # Candidate-only console AI + fatal NewGRF errors are both caught.
                (run_dir / "console.log").write_text(
                    "Console log output started to '<run>/console.log'.\n"
                    "Failed to load the specified AI.\n"
                    'The NewGRF "Interpreter fixture" has returned a fatal error: '
                    "fatal-fixture.tar/fatal-fixture/error-fatal-valid.grf is designed to be used with TestSwitch\n"
                    "Console log file closed.\n"
                )
                bad = cast(Any, {"problems": [], "stats": simulate.empty_stats()})
                worlds.check(scenario, run, mode, "candidate", bad)
                self.assertEqual(
                    bad["problems"][0],
                    f"{mode}: candidate: script failed: Failed to load the specified AI.",
                )
                self.assertIn(
                    f"{mode}: candidate: newgrf error: ",
                    bad["problems"][1],
                )

    def test_a_replaced_script_or_work_failure_is_a_death(self) -> None:
        # Real OpenTTD 15.3 log lines: `world-busy-grown` without its scripts, and a
        # `WorldTycoon` work failure line.
        for bad in (
            "dbg: [script:0] The savegame has an AI by the name 'SqualoAI', version 15 which is no longer available.",
            "dbg: [script:2] [0] [P] WORLD advertise failed: advertise (ERR_PRECONDITION_FAILED)",
        ):
            with self.subTest(line=bad):
                run = cast(Any, {"log": ["dbg: [script:4] [0] [I] going on", bad]})
                self.assertEqual(worlds.deaths(run), [f"script failed: {bad}"])
        ok = cast(Any, {"log": ["dbg: [script:2] [0] [P] WORLD advertise ok"]})
        self.assertEqual(worlds.deaths(ok), [])

    def test_ngrf_health_check_and_captured_console_errors(self) -> None:
        """Committed saves and verbatim OpenTTD 15.3 (14ec60f248) console.log from a
        1-tick run with an Action B fatal GRF and `start_ai "MissingTestAI"`."""
        captured_console = (
            "Console log output started to '<run>/console.log'.\n"
            "Failed to load the specified AI.\n"
            'The NewGRF "Interpreter fixture" has returned a fatal error: '
            "fatal-fixture.tar/fatal-fixture/error-fatal-valid.grf is designed to be used with TestSwitch\n"
            "Console log file closed.\n"
        )
        busy = worlds.WORLDS["busy-grown"]
        modern = worlds.WORLDS["modern-grown"]
        self.assertEqual(
            worlds.newgrf_problems(
                busy, cast(Any, {"log": [], "snapshots": [self.SAVE]})
            ),
            [],
        )
        self.assertEqual(
            worlds.newgrf_problems(
                modern,
                cast(
                    Any, {"log": [], "snapshots": [worlds.grown_save("modern-grown")]}
                ),
            ),
            [],
        )
        # busy-grown has zero NGRF entries, so it must fail modern-grown's 10-GRF check.
        wrong = worlds.newgrf_problems(
            modern, cast(Any, {"log": [], "snapshots": [self.SAVE]})
        )
        self.assertEqual(len(wrong), 1)
        self.assertIn("differ from expected", wrong[0])
        with tempfile.TemporaryDirectory() as directory:
            run_dir = Path(directory)
            (run_dir / "scripts").mkdir()
            (run_dir / "scripts/autoexec.scr").write_text('script "console.log"\n')
            run = cast(Any, {"dir": run_dir, "log": [], "snapshots": [self.SAVE]})
            self.assertEqual(
                worlds.console_problems(run),
                ["no console log written by autoexec.scr"],
            )
            self.assertEqual(worlds.deaths(run), [])
            self.assertEqual(worlds.newgrf_problems(busy, run), [])
            (run_dir / "console.log").write_text(captured_console)
            self.assertEqual(worlds.console_problems(run), [])
            self.assertEqual(
                worlds.deaths(run),
                ["script failed: Failed to load the specified AI."],
            )
            (grf_err,) = worlds.newgrf_problems(busy, run)
            self.assertIn("has returned a fatal error:", grf_err)

    def test_live_openttd_console_capture_detects_fatal_grf_and_missing_ai(
        self,
    ) -> None:
        """Run the pinned OpenTTD 15.3 binary in a temp dir (no committed synthetic
        save) and verify autoexec.scr console capture catches console-only errors."""
        binary = migration.REFERENCE_BUILD.resolve() / "openttd"
        if not binary.is_file():
            self.skipTest("the reference build is absent")
        grf_bytes = newgrf_loading.grf(
            [
                newgrf_loading.info(b"FT01"),
                bytes((0x0B, 0x03, 0x7F, 0x02)) + b"TestSwitch\x00",
            ],
            2,
        )
        pinned = community_ai.Package(
            name="Fatal Fixture",
            version="1",
            kind="newgrf",
            uid="46543031",
            md5=newgrf_drawing.md5sum(grf_bytes).hex(),
            sha256="0" * 64,
            license="GPL v2",
            file="fatal-fixture.tar.gz",
            grf="fatal-fixture/error-fatal-valid.grf",
        )
        fixture_world = worlds.World(
            climate="temperate",
            start=1950,
            seed=1,
            months=1,
            ai={"MissingTestAI": ""},
            newgrf={"Fatal Fixture": ""},
        )
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            tar_path = root / "fatal-fixture.tar"
            with tarfile.open(tar_path, "w") as tf:
                info = tarfile.TarInfo("fatal-fixture/error-fatal-valid.grf")
                info.size = len(grf_bytes)
                tf.addfile(info, io.BytesIO(grf_bytes))
            with (
                patch.object(
                    community_ai,
                    "packages",
                    return_value=(*community_ai.packages(), pinned),
                ),
                patch.object(community_ai, "named", return_value=[pinned]),
                patch.object(community_ai, "fetch", return_value={pinned: tar_path}),
            ):
                sc = worlds.scenario("fatal-test", fixture_world, 1)
                sc["ticks"] = 1
                sc["content"] = ["Fatal Fixture"]
                run_dir = root / "run"
                plan = simulate.prepare_game(
                    sc,
                    binary,
                    binary.parent,
                    run_dir,
                    60,
                    migration.environment(),
                    False,
                )
                worlds.install(sc, plan["dir"])
                live = simulate.read_game(simulate.execute_game(plan))
                self.assertEqual(live["exit"], 0)
                self.assertEqual(live["log"], [])
                self.assertEqual(worlds.console_problems(live), [])
                self.assertEqual(
                    worlds.deaths(live),
                    ["script failed: Failed to load the specified AI."],
                )
                (live_grf,) = worlds.newgrf_problems(fixture_world, live)
                self.assertIn("has returned a fatal error:", live_grf)
                self.assertIn("error-fatal-valid.grf", live_grf)
                # Removing console.log proves NGRF + stderr alone missed both errors.
                (run_dir / "console.log").unlink()
                self.assertEqual(
                    worlds.console_problems(live),
                    ["no console log written by autoexec.scr"],
                )
                self.assertEqual(worlds.deaths(live), [])
                self.assertEqual(worlds.newgrf_problems(fixture_world, live), [])

    def test_ingredients_include_order_grf_member_and_own_scripts(self) -> None:
        world = worlds.WORLDS["modern-grown"]
        same = worlds.ingredients("modern-grown", world)
        for ordered in ("ai", "newgrf"):
            turned = dict(reversed(getattr(world, ordered).items()))
            other = dataclasses.replace(world, **{ordered: turned})
            self.assertNotEqual(worlds.ingredients("modern-grown", other), same)
        loaded = dataclasses.replace(world, load_month=3)
        self.assertNotEqual(worlds.ingredients("modern-grown", loaded), same)
        longer = dataclasses.replace(world, months=world.months + 1)
        self.assertEqual(worlds.ingredients("modern-grown", longer), same)
        changed_pkgs = tuple(
            replace(p, grf="alt.grf") if p.name == "FIRS Industries 5" else p
            for p in community_ai.packages()
        )
        with patch.object(community_ai, "packages", return_value=changed_pkgs):
            self.assertNotEqual(worlds.ingredients("modern-grown", world), same)
        ev = worlds.WORLDS["everything"]
        ev_same = worlds.ingredients("everything", ev)
        with patch.object(
            world_specs,
            "own_script_hashes",
            return_value={"WorldTycoon": [["main.nut", "0" * 64]]},
        ):
            self.assertNotEqual(worlds.ingredients("everything", ev), ev_same)

    def test_draw_world_modern_and_audition_verify_grown_save_records(self) -> None:
        drawn = next(
            s
            for s in newgrf_drawing.scenarios(False)
            if s["name"] == newgrf_drawing.WORLD
        )
        # Changing modern-grown's seed/settings/NewGRFs fails draw-world-modern via ingredients().
        mutated = dataclasses.replace(
            world_specs.WORLDS[newgrf_drawing.GROWN],
            seed=world_specs.WORLDS[newgrf_drawing.GROWN].seed + 1,
        )
        with (
            patch.dict(world_specs.WORLDS, {newgrf_drawing.GROWN: mutated}),
            self.assertRaisesRegex(RuntimeError, "changed since its save was grown"),
        ):
            newgrf_drawing.prepare(drawn, cast(Any, None), {})
        with (
            patch.object(world_specs, "ingredients", return_value="stale-digest"),
            self.assertRaisesRegex(RuntimeError, "changed since its save was grown"),
        ):
            newgrf_drawing.prepare(drawn, cast(Any, None), {})
        with (
            patch.object(
                world_specs.hashlib,
                "sha256",
                return_value=SimpleNamespace(hexdigest=lambda: "0" * 64),
            ),
            patch.object(
                world_specs,
                "ingredients",
                return_value=json.loads(
                    worlds.grown_save(newgrf_drawing.GROWN)
                    .with_suffix(".json")
                    .read_text()
                )["ingredients"],
            ),
            self.assertRaisesRegex(RuntimeError, "differs from its record"),
        ):
            newgrf_drawing.prepare(drawn, cast(Any, None), {})
        reloaded = worlds.reload_scenario("busy-grown", worlds.WORLDS["busy-grown"], 6)
        self.assertEqual(reloaded["kind"], "save")
        self.assertEqual(reloaded["save"], str(worlds.grown_save("busy-grown")))
        self.assertEqual(reloaded["settings"], {})
        self.assertEqual(reloaded["start_scripts"], ["exec month-001.scr"])
        fresh = worlds.reload_scenario("temperate", worlds.WORLDS["temperate"], 6)
        self.assertEqual(fresh["kind"], "generate")
        with (
            patch.object(sys, "argv", ["worlds.py", "audition", "busy-grown"]),
            patch.object(world_specs, "ingredients", return_value="stale-digest"),
            self.assertRaisesRegex(RuntimeError, "changed since its save was grown"),
        ):
            worlds.main()


if __name__ == "__main__":
    unittest.main()
