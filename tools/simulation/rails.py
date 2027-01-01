"""Owner-built multimodal fixtures and rail controller evidence."""

import hashlib
import re
import struct
from pathlib import Path
from typing import Any, Literal, NotRequired

from . import aircraft, core, play_saves
from .core import (
    ROOT,
    SNAPSHOT_TICKS,
    TICKS_PER_DAY,
    decode_element,
    normalize,
    read_save,
)
from .play_saves import DISTRIBUTIONS
from .savegame import vehicle_rows

AI_FOLDER = "rail-scenario-ai"


class Scenario(core.Scenario):
    rail_control: NotRequired[Literal["collision", "reservation"]]
    rail_draw: NotRequired[Literal["service-switch", "crash-explosions"]]
    vehicle_heads: NotRequired[tuple[int, ...]]
    crossing_tiles: NotRequired[tuple[int, ...]]
    owner_structures: NotRequired[bool]


def uses_ai(scenario: Scenario) -> bool:
    return "rail_control" in scenario


def install(scenario: Scenario, run_dir: Path) -> None:
    if uses_ai(scenario):
        core.install_ai(
            scenario,
            run_dir,
            "rails",
            f'RAIL_ACTION <- "{scenario["rail_control"]}";\n',
        )


# Trains, road vehicles, ships and aircraft of the 2016 save. Aircraft 26, 48
# and 57 crash in the reference (48 in both distributions) and are left out.
HEADS_2016 = tuple(
    map(
        int,
        """5 37 43
        6 11 12 18 22 41 45 46 47 52 53 54 55 56 59 60 69 71 72 83 85 87 88 90
        2 25 42 65 70
        3 7 10 28 30 44 62 73 75 76""".split(),
    )
)


def scenarios(soak: bool) -> list[Scenario]:
    years = 6 if soak else 2
    ticks = years * 365 * TICKS_PER_DAY + SNAPSHOT_TICKS
    save_1996 = str(ROOT / "migration/saves/padhattan-ridge-1996.sav")
    controller_ticks = (60000 if soak else 18000) + SNAPSHOT_TICKS
    return [
        {
            "name": "play-padhattan-ridge-1996-manual",
            "kind": "save",
            "console": DISTRIBUTIONS["manual"],
            "save": save_1996,
            "ticks": ticks,
        },
        {
            "name": "rail-controller-collision",
            "kind": "save",
            "rail_control": "collision",
            "save": save_1996,
            "ticks": controller_ticks,
            "console": [
                "setting difficulty.disasters 0",
                "setting pf.reserve_paths 1",
                "unpause",
            ],
        },
        # The blocked train waits wait_for_pbs_path days, then reverses (stuck_reverse).
        {
            "name": "rail-controller-reservation-reverse",
            "kind": "save",
            "rail_control": "reservation",
            "save": save_1996,
            "ticks": controller_ticks,
            "console": [
                "setting difficulty.disasters 0",
                "setting pf.reserve_paths 1",
                "setting pf.reverse_at_signals 1",
                "unpause",
            ],
        },
        {
            "name": "play-padhattan-ridge-2000-manual",
            "kind": "save",
            "vehicle_heads": (8, 14, 37, 2, 25, 42, 28, 30, 44, 48),
            "crossing_tiles": (4668, 4671),
            "console": [
                "setting vehicle.train_acceleration_model 1",
                *DISTRIBUTIONS["manual"],
            ],
            "save": str(ROOT / "migration/saves/padhattan-ridge-2000.sav"),
            "ticks": ticks,
        },
        {
            "name": "rail-service-switch",
            "kind": "save",
            "rail_draw": "service-switch",
            "save": str(ROOT / "migration/saves/padhattan-ridge-2000.sav"),
            "ticks": 30,
            "short_checkpoint": True,
            "console": [
                "setting difficulty.disasters 0",
                "unpause",
            ],
        },
        {
            "name": "rail-crash-explosions",
            "kind": "save",
            "rail_draw": "crash-explosions",
            "save": save_1996,
            "ticks": 80,
            "short_checkpoint": True,
            "console": [
                "setting difficulty.disasters 0",
                "unpause",
            ],
        },
        {
            "name": "play-padhattan-ridge-2016-manual",
            "kind": "save",
            "owner_structures": True,
            "vehicle_heads": HEADS_2016,
            "console": DISTRIBUTIONS["manual"],
            "save": str(ROOT / "migration/saves/padhattan-ridge-2016.sav"),
            "ticks": ticks,
        },
    ]


def game_args(scenario: Scenario) -> list[str]:
    del scenario
    return ["-d", "yapf=3"]


# train.* witness branches each candidate run must reach.
TICKS = ("tick_first", "tick_second")
ROUTES = (*TICKS, "first_tile_rail", "controller_extension", "free_path")
ROUTES += ("choose_track", "order_restore", "reversal", "depot_start")
ROUTES += ("red_oneway", "stuck_retry", "order_lookahead")
CROSSINGS = ("cross_bar", "cross_unbar")
TRAIN_BRANCHES = {
    "play-padhattan-ridge-1996-manual": ROUTES,
    "play-padhattan-ridge-2000-manual": (*ROUTES, *CROSSINGS),
    "play-padhattan-ridge-2016-manual": (*TICKS, "first_tile_rail", "free_path")
    + ("choose_track", "order_restore", "reversal", "depot_start", *CROSSINGS)
    + ("wormhole_exit",),
    "rail-controller-collision": (*TICKS, "free_path", "collision", "crash_delete"),
    "rail-controller-reservation-reverse": (*TICKS, "choose_track")
    + ("controller_extension", "stuck_retry", "extension_fail", "extension_rollback")
    + ("stuck_reverse", "reversal"),
}


def prepare(scenario: Scenario, job: core.Job, result: core.Result) -> Scenario:
    directory = job.out / scenario["name"] / "prepare"
    normalized, record = normalize(Path(scenario["save"]), directory)
    core.findings(result)["rail_input"] = record
    if scenario.get("owner_structures"):
        core.findings(result)["owner_structure_inventory"] = structure_inventory(
            normalized
        )
        vehicles = vehicle_rows(normalized)
        followers = {row["next"] - 1 for row in vehicles.values() if row["next"]}
        core.findings(result)["owner_transport_heads"] = {
            kind: sorted(
                index
                for index, row in vehicles.items()
                if row["type"] == kind and index not in followers
            )
            for kind in range(4)
        }
    scenario = {**scenario, "save": str(normalized)}
    if "rail_control" in scenario:
        normalized, record = controller_input(normalized, directory, scenario)
        core.findings(result)["rail_controller_input"] = record
        scenario = {**scenario, "save": str(normalized)}
    if "rail_draw" in scenario:
        normalized, record = _prepare_rail_draw(normalized, directory, scenario)
        core.findings(result)["rail_draw_input"] = record
        scenario = {**scenario, "save": str(normalized)}
    return scenario


# Calibrated DATE.random_state seeds for rail-service-switch and rail-crash-explosions.
# Service switch: draw 3 rolls exact 12288 (fails 3/16 -> keeps dest=6 at train_cmd.cpp:4172,
# passes 4/16 or <=); draw 4 rolls exact 12287 (passes 3/16 -> switches dest to 5 / tile 8280
# at :4176, fails 2/16).
_SERVICE_SWITCH_SEED = (1372295761, 49015847)
# Crash explosions: draw 250 rolls 0x8000199A (0x199A < 9362; 32-bit wrapped (r * 10) >> 16 == 1),
# the sole in-consist draw in the 80-tick run so widened arithmetic misses EV_EXPLOSION_SMALL.
_CRASH_EXPLOSIONS_SEED = (2554887513, 2881525146)


def _prepare_rail_draw(
    source: Path, directory: Path, scenario: Scenario
) -> tuple[Path, dict[str, Any]]:
    from .core import patch, rows

    common = "train[0]/common[0]/"
    if scenario["rail_draw"] == "service-switch":
        # Train 14 is in transit toward signal 8151 and Depot 5 (tile 8280).
        # Give it a stale service date and a Service depot order targeting far
        # Depot 6 (tile 3158) without NearestDepot (flags=1) so TryPathReserve
        # (train_cmd.cpp:2881) does not rewrite dest before CheckIfTrainNeedsService
        # reaches Chance16(3, 16) at train_cmd.cpp:4171.
        changes: dict[str, dict[int, dict[str, Any]]] = {
            "VEHS": {
                14: {
                    common + "date_of_last_service": 730600,
                    common + "current_order.type": 66,
                    common + "current_order.flags": 1,
                    common + "current_order.dest": 6,
                    common + "dest_tile": 3158,
                }
            },
            "DATE": {
                0: {
                    "economy_date_fract": 13,
                    "random_state[0]": _SERVICE_SWITCH_SEED[0],
                    "random_state[1]": _SERVICE_SWITCH_SEED[1],
                }
            },
        }
    else:
        vehicles = rows(source)
        changes = {
            "VEHS": {
                moving: {
                    **{
                        common + key: vehicles[occupied][common + key]
                        for key in ("tile", "x_pos", "y_pos", "z_pos", "direction")
                    },
                    "train[0]/track": vehicles[occupied]["train[0]/track"],
                }
                for moving, occupied in ((14, 8), (15, 9), (16, 10))
            },
            "DATE": {
                0: {
                    "random_state[0]": _CRASH_EXPLOSIONS_SEED[0],
                    "random_state[1]": _CRASH_EXPLOSIONS_SEED[1],
                }
            },
        }
    target = directory / f"{scenario['rail_draw']}-input.sav"
    return target, patch(source, target, changes)


def _check_rail_draw(
    scenario: Scenario,
    run: core.Run,
    mode: core.Mode,
    role: core.Role,
    result: core.Result,
) -> None:
    from .core import rows

    if run["exit"] != 0 or not run["snapshots"]:
        raise RuntimeError(f"{mode}/{role}: rail draw scenario failed or omitted saves")
    common = "train[0]/common[0]/"
    initial = rows(Path(scenario["save"]))
    final = rows(run["snapshots"][-1])
    if scenario["rail_draw"] == "service-switch":
        before, after = initial[14], final[14]
        if (
            before[common + "current_order.type"] != 66
            or before[common + "current_order.flags"] != 1
            or before[common + "current_order.dest"] != 6
            or before[common + "dest_tile"] != 3158
        ):
            raise RuntimeError(f"{mode}/{role}: service-switch input order mismatch")
        if (
            after[common + "current_order.type"] != 66
            or after[common + "current_order.flags"] != 17
            or after[common + "current_order.dest"] != 5
            or after[common + "dest_tile"] != 8280
        ):
            raise RuntimeError(
                f"{mode}/{role}: train 14 did not switch service depot to 5: "
                f"type={after[common + 'current_order.type']} "
                f"dest={after[common + 'current_order.dest']} "
                f"dest_tile={after[common + 'dest_tile']}"
            )
        core.findings(result)[f"{mode}_{role}_service_switch"] = {
            "dest_before": before[common + "current_order.dest"],
            "dest_after": after[common + "current_order.dest"],
            "dest_tile_after": after[common + "dest_tile"],
        }
        return
    for head in (8, 14):
        if head not in final or not (final[head][common + "vehstatus"] & 0x80):
            raise RuntimeError(f"{mode}/{role}: train {head} not crashed in exit save")
    explosions = [
        index
        for index, row in final.items()
        if row["type"] == 4 and row.get("effect[0]/subtype") == 7
    ]
    if not explosions:
        raise RuntimeError(f"{mode}/{role}: no EV_EXPLOSION_SMALL effect vehicle live")
    core.findings(result)[f"{mode}_{role}_crash_explosions"] = {
        "explosions": len(explosions)
    }


def controller_input(
    source: Path, directory: Path, scenario: Scenario
) -> tuple[Path, dict[str, Any]]:
    """Declare company/AI inputs and source-derived placement; no expected edits."""
    from .core import patch, rows

    changes: dict[str, dict[int, dict[str, Any]]] = {"PLYR": {0: {"is_ai": 1}}}
    vehicles = rows(source)
    common = "train[0]/common[0]/"
    changes["VEHS"] = {}
    if scenario["rail_control"] == "collision":
        # Place the opposing source consist on the first consist's occupied
        # track. Coordinates/track are copied from actual reference vehicles;
        # no crash state or expected output is injected.
        for moving, occupied in ((14, 8), (15, 9), (16, 10)):
            changes["VEHS"][moving] = {
                common + key: vehicles[occupied][common + key]
                for key in ("tile", "x_pos", "y_pos", "z_pos", "direction")
            }
            changes["VEHS"][moving]["train[0]/track"] = vehicles[occupied][
                "train[0]/track"
            ]
    else:
        # Translate the real second consist along its existing straight line,
        # then park it. All parts retain their relative geometry and direction.
        for index in (14, 15, 16):
            original = vehicles[index]
            changes["VEHS"][index] = {
                common + "tile": original[common + "tile"] - 29 * 128,
                common + "y_pos": original[common + "y_pos"] - 29 * 16,
            }
        changes["VEHS"][14][common + "vehstatus"] = (
            vehicles[14][common + "vehstatus"] | 2
        )
        # The first consist starts past the depot junction so controller
        # extension itself reaches the parked train, without delegating at the
        # earlier choice to YAPF's distinct reservation search/rollback.
        for index, model in ((8, 14), (9, 15), (10, 16)):
            original = vehicles[model]
            changes["VEHS"][index] = {
                common + "tile": original[common + "tile"] - 44 * 128,
                common + "y_pos": original[common + "y_pos"] - 44 * 16,
                common + "direction": original[common + "direction"],
            }
    target = directory / "controller-input.sav"
    record = patch(source, target, changes)
    if scenario["rail_control"] == "reservation":
        data, chunks = target.read_bytes(), read_save(target)
        work, allowed = bytearray(data), set()
        # rail_map.h reservation bits 8..11; copy TRACK_Y's real reservation
        # from the owner's already reserved approach tile onto occupied tiles.
        reserved = (
            int.from_bytes(chunks["MAP2"]["raw"][2007 * 2 : 2007 * 2 + 2], "big")
            & 0xF00
        )
        begin = chunks["MAP2"]["span"][0] + 8
        for tile in (3415, 3543, 5207, 5335, 5463):
            before = int.from_bytes(
                chunks["MAP2"]["raw"][tile * 2 : tile * 2 + 2], "big"
            )
            struct.pack_into(">H", work, begin + tile * 2, (before & ~0xF00) | reserved)
            allowed.update((begin + tile * 2, begin + tile * 2 + 1))
            record["assignments"].append(
                ["MAP2", tile, "reserved_track", before, (before & ~0xF00) | reserved]
            )
        if any(
            a != b and index not in allowed
            for index, (a, b) in enumerate(zip(data, work, strict=True))
        ):
            raise RuntimeError("rail reservations changed undeclared input bytes")
        target.write_bytes(work)
    if dict(read_save(target)["AIPL"]["elements"])[0] != core.EMPTY_AI:
        raise RuntimeError("rail controller source company already has an AI")
    config = core.ai_config(b"MigrationRails") * 2 + b"\0"
    prepared = core.set_ai_slots(target.read_bytes(), {0: config})
    target.write_bytes(prepared)
    record["assignments"].append(["AIPL", 0, "configuration", "MigrationRails"])
    record["sha256"] = hashlib.sha256(prepared).hexdigest()
    return target, record


def reservation_rows(path: Path) -> dict[str, list[Any]]:
    """Read current-save reservation fields; comparator still checks every byte."""
    chunks = read_save(path)
    tile_types = chunks["MAPT"]["raw"]
    m2 = chunks["MAP2"]["raw"]
    m5, m6 = chunks["MAP5"]["raw"], chunks["MAPE"]["raw"]
    # rail_map.h: plain railway m5 top bits 00/01, m2 bits 8..11.
    # station_map.h: rail station/waypoint subtype 0/7, m6 bit 2.
    rail = [
        (tile, int.from_bytes(m2[tile * 2 : tile * 2 + 2], "big") >> 8 & 15)
        for tile, kind in enumerate(tile_types)
        if kind >> 4 == 1
        and m5[tile] & 0x80 == 0
        and int.from_bytes(m2[tile * 2 : tile * 2 + 2], "big") >> 8 & 7
    ]
    platforms = [
        tile
        for tile, kind in enumerate(tile_types)
        if kind >> 4 == 5 and m6[tile] >> 3 & 15 in (0, 7) and m6[tile] & 4
    ]
    return {"rail": rail, "platforms": platforms}


SEARCH = re.compile(
    r"\[YAPFt\]([!-])\s*(\d+) - (\d+) rounds - (\d+) open - "
    r"(\d+) closed - CHR\s*([\d.]+)% - C (-?\d+) D (-?\d+)"
)


def search_witnesses(scenario: Scenario, run: core.Run) -> dict[str, Any]:
    searches = [match.groups() for line in run["log"] if (match := SEARCH.search(line))]
    if not searches:
        raise RuntimeError("rail fixture lacks native YAPFt search witnesses")
    return {
        "searches": len(searches),
        "cache_hit_searches": sum(float(row[5]) > 0 for row in searches),
        "failed_searches": sum(row[0] == "!" for row in searches),
        "max_closed_nodes": max(int(row[4]) for row in searches),
        "reservations": [
            reservation_rows(p) for p in [Path(scenario["save"]), *run["snapshots"]]
        ],
    }


def structure_inventory(path: Path) -> dict[str, list[int]]:
    """Decode native map accessors; presence is independent of vehicle use."""
    chunks = read_save(path)
    types, m5 = chunks["MAPT"]["raw"], chunks["MAP5"]["raw"]
    m1, m8 = chunks["MAPO"]["raw"], chunks["MAP8"]["raw"]
    # rail_map.h: m8 bits 0..5; tunnelbridge_map.h: m5 bit 7/type bits 2..3.
    # water_map.h: m5 subtype bits 4..7, m1 waterclass bits 5..6.
    return {
        "monorail": [
            tile
            for tile, kind in enumerate(types)
            if kind >> 4 == 1
            and int.from_bytes(m8[2 * tile : 2 * tile + 2], "big") & 63 == 2
        ],
        "bridges": [
            tile for tile, kind in enumerate(types) if kind >> 4 == 9 and m5[tile] & 128
        ],
        "tunnels": [
            tile
            for tile, kind in enumerate(types)
            if kind >> 4 == 9 and not m5[tile] & 128
        ],
        "canals": [
            tile
            for tile, kind in enumerate(types)
            if kind >> 4 == 6 and m5[tile] >> 4 == 0 and m1[tile] >> 5 & 3 == 1
        ],
        "locks": [
            tile
            for tile, kind in enumerate(types)
            if kind >> 4 == 6 and m5[tile] >> 4 == 2
        ],
    }


def structure_witnesses(
    paths: list[Path], observations: list[dict[int, core.Row]], mode: core.Mode
) -> dict[str, list[list[int]]]:
    """Record actual poses on structures, separately from saved inventory."""
    inventory = structure_inventory(paths[0])
    if any(not tiles for tiles in inventory.values()):
        raise RuntimeError("owner save lacks declared structure inventory")
    witnessed: dict[str, list[list[int]]] = {name: [] for name in inventory}
    for checkpoint, (path, vehicles) in enumerate(
        zip(paths, observations, strict=True)
    ):
        chunks = read_save(path)
        for vehicle, row in vehicles.items():
            tile = row["x_pos"] // 16 + 128 * (row["y_pos"] // 16)
            for name in ("monorail", "canals", "locks"):
                if tile in inventory[name] and row["type"] == (
                    0 if name == "monorail" else 2
                ):
                    witnessed[name].append([checkpoint, vehicle, tile, row["z_pos"]])
            # Native train wormhole track0x40 plus a tunnel-entry tile proves
            # tunnel occupancy; coordinates advance while the tile stays at entry.
            if (
                row["type"] == 0
                and row["track"] == 64
                and row["tile"] in inventory["tunnels"]
            ):
                witnessed["tunnels"].append(
                    [checkpoint, vehicle, row["tile"], row["x_pos"], row["y_pos"]]
                )
            # Road bridges use state 255; compare physical position with the
            # saved bridge-above axis bits (tile_map/bridge_map.h).
            if (
                row["type"] == 1
                and row["state"] == 255
                and chunks["MAPT"]["raw"][tile] & 12
            ):
                witnessed["bridges"].append([checkpoint, vehicle, tile, row["z_pos"]])
    if mode == "snapshots" and any(
        not witnessed[name] for name in ("monorail", "bridges", "tunnels", "locks")
    ):
        raise RuntimeError(f"owner save lacks reachable structure poses: {witnessed}")
    return witnessed


def controller_witnesses(
    scenario: Scenario, run: core.Run, mode: core.Mode
) -> dict[str, Any]:
    from .core import rows

    if run["exit"] != 0 or not run["snapshots"]:
        raise RuntimeError("rail controller game failed or omitted checkpoints")
    common = "train[0]/common[0]/"
    observations = [rows(path) for path in [Path(scenario["save"]), *run["snapshots"]]]
    # A deleted head is None; the reservation check indexes it.
    heads: dict[int, list[Any]] = {
        head: [
            {
                key: snapshot[head][common + key]
                for key in ("tile", "direction", "vehstatus")
            }
            if head in snapshot and snapshot[head]["type"] == 0
            else None
            for snapshot in observations
        ]
        for head in (8, 14)
    }
    events = [line for line in run["log"] if "RAIL-" in line]
    if scenario["rail_control"] == "collision":
        for head in (8, 14):
            if (
                not any(f"RAIL-CRASH {head} 0 " in line for line in events)
                or heads[head][-1] is not None
            ):
                raise RuntimeError("rail collision lacks actual crash and deletion")
            if mode == "snapshots" and not any(
                row and row["vehstatus"] & 128 for row in heads[head][1:]
            ):
                raise RuntimeError("rail collision lacks saved crashed train")
    else:
        if not all(
            any(f"RAIL-COMMAND {command}=true" in line for line in events)
            for command in ("skip", "remove-signal", "pbs", "opposing-pbs")
        ):
            raise RuntimeError("rail reservation setup command failed")
        if heads[8][-1]["direction"] == heads[8][0]["direction"]:
            raise RuntimeError("blocked rail controller did not reverse")
        for path in run["snapshots"]:
            reserved = dict(reservation_rows(path)["rail"])
            if any(tile in reserved for tile in range(3671, 5207, 128)):
                raise RuntimeError(
                    "rail controller retained partially extended reservation"
                )
    return {"heads": heads, "events": events}


def _check_crossings(
    scenario: Scenario,
    paths: list[Path],
    mode: core.Mode,
    role: core.Role,
    result: core.Result,
) -> None:
    if "crossing_tiles" not in scenario:
        return
    chunks = [read_save(path) for path in paths]
    crossings = {
        tile: [
            bool(chunk["MAP5"]["raw"][tile] & 32)
            for chunk in chunks
            if chunk["MAPT"]["raw"][tile] >> 4 == 2
            and chunk["MAP5"]["raw"][tile] >> 6 == 1
        ]
        for tile in scenario["crossing_tiles"]
    }
    if any(len(states) != len(paths) for states in crossings.values()):
        raise RuntimeError("owner-built crossing disappeared")
    core.findings(result)[f"{mode}_{role}_crossings"] = crossings
    # Offers/awards and reservations are observations, not witnesses of a
    # particular subsidy multiplier or PBS search/control-flow branch.
    core.findings(result)[f"{mode}_{role}_subsidies"] = [
        {
            index: decode_element(chunk["SUBS"], body)
            for index, body in chunk["SUBS"]["elements"]
        }
        for chunk in chunks
    ]


def _movement_required(scenario: Scenario) -> list[str]:
    required = ["pixel_z", "track_rail"]
    if scenario["name"] == "play-padhattan-ridge-2016-manual":
        required += (
            "coast lock ship_depot train_tunnel_enter train_tunnel_exit "
            "train_tunnel_sound road_bridge_enter road_bridge_exit station_stop "
            "station_slow bridge_up bridge_down"
        ).split()
        required += [
            f"train_depot_{phase}_{direction}"
            for phase in ("enter", "leave")
            for direction in range(3)
        ]
        required += [
            f"train_tunnel_{phase}_{direction}"
            for phase in ("enter", "exit")
            for direction in range(4)
        ]
        required += [f"road_depot_enter_{direction}" for direction in range(4)]
    return required


def check(
    scenario: Scenario,
    run: core.Run,
    mode: core.Mode,
    role: core.Role,
    result: core.Result,
) -> None:
    if "rail_draw" in scenario:
        _check_rail_draw(scenario, run, mode, role, result)
        return
    play_saves.check_road_witnesses(scenario, run, mode, role, result)
    ground = ["rail_power", "rail_weight"]
    if scenario["name"] == "play-padhattan-ridge-2000-manual":
        ground += ["speed", "accelerate", "brake", "depot"]
    if scenario.get("rail_control") == "collision":
        ground += ["crash"]
        core.branch_witnesses(
            scenario,
            run,
            role,
            "occupancy",
            ["insert", "same_bucket", "remove", "reset", "near"],
        )
    core.findings(result)[f"{mode}_{role}_ground"] = core.branch_witnesses(
        scenario, run, role, "ground", ground
    )
    core.findings(result)[f"{mode}_{role}_movement_profile"] = core.branch_witnesses(
        scenario, run, role, "movement", _movement_required(scenario)
    )
    counts = core.branch_witnesses(
        scenario, run, role, "train", TRAIN_BRANCHES[scenario["name"]]
    )
    if counts is not None:
        core.findings(result)[f"{mode}_{role}_train_profile"] = counts
    if "rail_control" in scenario:
        # Controller cases can intentionally stop or delete the original heads.
        core.findings(result)[f"{mode}_{role}_rail_control"] = controller_witnesses(
            scenario, run, mode
        )
        return
    core.findings(result)[f"{mode}_{role}_rail_search"] = search_witnesses(
        scenario, run
    )
    if (profile := core.witness_counts(run, "rail")) is not None:
        core.findings(result)[f"{mode}_{role}_rail_profile"] = profile
    paths = [Path(scenario["save"]), *run["snapshots"]]
    observations = [vehicle_rows(path) for path in paths]
    witnesses = {}
    for head in scenario.get("vehicle_heads", (8, 14, 2)):
        rows = [snapshot[head] for snapshot in observations]
        positions = {(row["tile"], row["x_pos"], row["y_pos"]) for row in rows}
        loaded = []
        for snapshot in observations:
            index, cargo = head, 0
            while index is not None:
                row = snapshot[index]
                cargo += sum(row["cargo.action_counts"])
                if row["cargo.packets"] and not cargo:
                    raise RuntimeError(f"vehicle {index} has packets without cargo")
                index = row["next"] - 1 if row["next"] else None
            loaded.append(cargo)
        paid = [
            b["profit_this_year"] - a["profit_this_year"]
            for a, b in zip(rows, rows[1:], strict=False)
            if a["profit_last_year"] == b["profit_last_year"]
            and b["profit_this_year"] > a["profit_this_year"]
        ]
        stations = sorted({row["last_station_visited"] for row in rows} - {65535})
        # Plain mode has only the exit checkpoint: a cyclic route can return
        # to its exact starting position, while motion_counter records travel.
        # Delivery revenue is witnessed by the
        # intermediate desync snapshots, which the semantic comparator checks.
        moved = (
            len(positions) > 1
            or rows[-1]["motion_counter"] != rows[0]["motion_counter"]
        )
        if not moved or (
            mode == "snapshots" and (not any(loaded) or not paid or len(stations) < 2)
        ):
            raise RuntimeError(
                f"vehicle {head} lacks movement/cargo/delivery witnesses"
            )
        witnesses[head] = {
            "positions": sorted(positions),
            "motion_counter": [rows[0]["motion_counter"], rows[-1]["motion_counter"]],
            "stations": stations,
            "cargo_counts": loaded,
            "positive_profit_deltas": paid,
        }
        if "airport_state" in rows[0]:
            states = sorted({row["airport_state"] for row in rows})
            if mode == "snapshots" and 14 not in states:
                raise RuntimeError(f"aircraft {head} lacks flying-state witness")
            witnesses[head]["airport_states"] = states
    core.findings(result)[f"{mode}_{role}_rail"] = witnesses
    if scenario.get("owner_structures"):
        core.findings(result)[f"{mode}_{role}_owner_structures"] = structure_witnesses(
            paths, observations, mode
        )
    _check_crossings(scenario, paths, mode, role, result)
    aircraft.check_boundary(scenario, run, mode, role, result)
