"""Pure-Python fleet renewal, percentage servicing, and NewGRF vehicle resolver scenarios."""

from collections.abc import Mapping, Sequence
from pathlib import Path
from typing import Any, NotRequired

from . import core, newgrf_drawing, newgrf_sets, savegame
from .core import ROOT
from .newgrf_drawing import (
    ADD,
    AIRCRAFT,
    CONSTANT,
    FAILED,
    GLOBAL,
    MUL,
    RESULT,
    ROADVEHICLES,
    SHIPS,
    SPRITE_PROPERTY,
    STORE,
    TRAINS,
    UMOD,
    adjusts,
    md5sum,
)
from .newgrf_loading import (
    Real,
    Sprite,
    change,
    dword,
    grf,
    grf_property,
    info,
    sprite_binding,
    word,
)

GRFID = b"FR75"
GRF_NAME = "fleet-resolver.grf"
NUM_SETS = 61  # Prime sprite-set count for Action 2 hash buckets.
CUSTOM_VEHICLE_SPRITENUM = 0xFD
# Vehicles of padhattan-ridge-2000.sav patched to CUSTOM_VEHICLE_SPRITENUM for resolver profiling.
RESOLVER_VEHICLES: dict[int, str] = {
    2: "ship",
    3: "roadveh",
    8: "train",
    9: "train",
    10: "train",
    30: "aircraft",
}
# Expected (Feature, Item) pairs profiled during AfterLoadVehiclesPhase2 on reload_newgrfs.
EXPECTED_ITEMS = (
    ("0x0", "15"),  # VEHS[8] train head
    ("0x0", "30"),  # VEHS[9, 10] train wagons
    ("0x1", "2"),  # VEHS[3] road vehicle
    ("0x2", "4"),  # VEHS[2] ship
    ("0x3", "38"),  # VEHS[30] helicopter (+ rotor WO_SELF override)
)
# Signed bounds swept in register 0x100 (relative scope) and register 0x10F (var 0x61).
RELATIVE_OFFSETS = (0x80000000, 0xFFFFFFFF, 0, 1, 0x7FFFFFFF)
VAR61_OFFSETS = (0x80000000, 0xFFFFFFFF, 0, 1, 99, 0x7FFFFFFF)
RELATIVE_SELECTORS = (0x00, 0x01, 0x40, 0x41, 0x80, 0x81, 0xC0, 0xC1)
# All implemented live common vehicle variables (0x25, 0x40..0x4D, 0x60/0x62..0x65/0x7A, 0x80..0xFF).
COMMON_VARS: tuple[tuple[int, int | None], ...] = (
    (0x25, None),
    *((var, None) for var in range(0x40, 0x4E)),
    (0x60, 0),
    (0x62, 0),
    (0x63, 0),
    (0x64, 0),
    (0x65, 0),
    (0x7A, 0),
    *(
        (var, None)
        for var in (
            0x80,
            0x81,
            0x84,
            0x85,
            0x8A,
            0x8B,
            0x8C,
            0x8D,
            *range(0x90, 0xA0),
            0xA8,
            0xA9,
            *range(0xB2, 0xB8),
            *range(0xB9, 0xC0),
            *range(0xC0, 0xD0),
            *range(0xD0, 0xDB),
            *range(0xDC, 0xE0),
            0xF2,
            0xFA,
            0xFB,
            0xFE,
            0xFF,
        )
    ),
)
TYPE_VARS: dict[int, tuple[int, ...]] = {
    TRAINS: (0xE2, 0xE6, 0xF3, 0xF4, 0xF5, 0xF6, 0xF7, 0xFC, 0xFD),
    ROADVEHICLES: (0xE2, 0xE4, 0xE5, 0xE6, 0xE7, 0xE8, 0xE9),
    SHIPS: (0xE2,),
    AIRCRAFT: (0xE2, 0xE3, 0xE6),
}
PARENT_VARS: tuple[tuple[int, int | None], ...] = (
    (0x40, None),
    (0x41, None),
    (0x42, None),
    (0x43, None),
    (0x45, None),
    (0x80, None),
    (0x81, None),
    (0x84, None),
    (0xC6, None),
    (0xFA, None),
    (0xFB, None),
)
PROFILE_CONSOLE = [
    "newgrf_profile select 3",
    "newgrf_profile start",
    "reload_newgrfs",
    "newgrf_profile stop",
    "unpause",
]

# Reference profile calls from the reload phase, compared against candidate.
_reference_calls: dict[str, list[dict[str, str]]] = {}


class Scenario(core.Scenario):
    fleet: NotRequired[str]


Term = tuple[int, int, int, int] | tuple[int, int, int, int, int]


def _term(
    operation: int, variable: int, shift: int, mask: int, param: int | None = None
) -> Term:
    if param is not None:
        return (operation, variable, shift, mask, param)
    return (operation, variable, shift, mask)


def _fold_15bit(reg: int) -> list[Term]:
    """Mix all 32 bits of temp register `reg` into the 15-bit Action 2 calculated callback
    result (`newgrf_spritegroup.cpp:242-244` masks calculated results to `0x7FFF`)."""
    return [
        (RESULT, 0x7D, 30, 0x0003, reg),
        (MUL, CONSTANT, 0, 31337),
        (ADD, 0x7D, 15, 0x7FFF, reg),
        (MUL, CONSTANT, 0, 31337),
        (ADD, 0x7D, 0, 0x7FFF, reg),
    ]


def _dsg(
    feature: int,
    setid: int,
    terms: bytes,
    ranges: Mapping[int, int],
    default: int,
) -> bytes:
    """Action 2 dword deterministic sprite group (0x89 self scope)."""
    return (
        bytes((2, feature, setid, 0x89))
        + terms
        + bytes((len(ranges),))
        + b"".join(word(g) + dword(v) + dword(v) for v, g in ranges.items())
        + word(default)
    )


def _parent_dsg(feature: int, setid: int, terms: bytes, default: int) -> bytes:
    """Action 2 dword deterministic sprite group in VSG_SCOPE_PARENT (0x8A)."""
    return bytes((2, feature, setid, 0x8A)) + terms + bytes((0,)) + word(default)


def _relative_random(feature: int, setid: int, selector: int) -> bytes:
    """Action 2 type 0x84 RandomizedSpriteGroup with VSG_SCOPE_RELATIVE and 16 CallbackResult
    leaves 0x8000..0x800F reading the low nibble of GetRandomBits()."""
    return bytes((2, feature, setid, 0x84, selector, 0, 0, 16)) + b"".join(
        word(0x8000 | k) for k in range(16)
    )


def _hash_terms(items: Sequence[tuple[int, int | None]]) -> list[Term]:
    """Rolling polynomial hash over `(variable, param)` pairs."""
    first_var, first_param = items[0]
    terms: list[Term] = [_term(ADD, first_var, 0, 0xFFFFFFFF, first_param)]
    for variable, param in items[1:]:
        terms += [
            (MUL, CONSTANT, 0, 31337),
            _term(ADD, variable, 0, 0xFFFFFFFF, param),
        ]
    return terms


def _reg_sweep_sub(
    feature: int,
    setid: int,
    sweep: tuple[int, Sequence[int]],
    queries: Sequence[tuple[int, int | None]],
    init_regs: Sequence[tuple[int, int]] = (),
) -> bytes:
    """Deterministic subroutine (nvar == 0 -> CallbackResult) that sweeps `reg` across
    `values` and folds all 32 bits of the rolling hash into the 15-bit CallbackResult."""
    reg, values = sweep
    terms: list[Term] = [
        (ADD, CONSTANT, 0, 0),
        (STORE, CONSTANT, 0, 0x00),
    ]
    for init_reg, init_val in init_regs:
        terms += [
            (RESULT, CONSTANT, 0, init_val & 0xFFFFFFFF),
            (STORE, CONSTANT, 0, init_reg),
        ]
    for value in values:
        terms += [
            (RESULT, CONSTANT, 0, value & 0xFFFFFFFF),
            (STORE, CONSTANT, 0, reg),
        ]
        for variable, param in queries:
            terms += [
                (RESULT, 0x7D, 0, 0xFFFFFFFF, 0x00),
                (MUL, CONSTANT, 0, 31337),
                _term(ADD, variable, 0, 0xFFFFFFFF, param),
                (STORE, CONSTANT, 0, 0x00),
            ]
    terms.extend(_fold_15bit(0x00))
    return _dsg(feature, setid, adjusts(*terms), {}, 0x8000)


def _feature_groups(
    feature: int, locals_: Sequence[int], *, rotor_override: bool = False
) -> list[Sprite]:
    """Emit Action 0/1/2/3 for one vehicle feature covering all live variables, parent/relative
    scopes, 0x61 bounds, and unimplemented-variable short-circuiting."""
    actions: list[Sprite] = [
        grf_property(
            feature, local, SPRITE_PROPERTY[feature], bytes((CUSTOM_VEHICLE_SPRITENUM,))
        )
        for local in locals_
    ]
    # NUM_SETS distinct 1-sprite sets give NUM_SETS distinct ResultSpriteGroup local sprite IDs.
    actions.append(bytes((1, feature, NUM_SETS, 1)))
    actions.extend(Real(0) for _ in range(NUM_SETS))
    actions.extend(bytes((2, feature, i, 1, 0)) + word(i) for i in range(NUM_SETS))

    # Subroutines returning CallbackResult via 0x7E:
    # 70: unimplemented var 0x82 -> available == false -> error_group CallbackResult(0x5A).
    actions.append(_dsg(feature, 70, adjusts((ADD, 0x82, 0, 0xFFFFFFFF)), {}, 0x805A))
    # 71: var 0x61 with param 0x61 -> available == false -> error_group CallbackResult(0x6B).
    actions.append(
        _dsg(feature, 71, adjusts((ADD, 0x61, 0, 0xFFFFFFFF, 0x61)), {}, 0x806B)
    )
    # 72: VSG_SCOPE_PARENT (0x8A) variable hash folded into all 15 callback bits.
    parent_terms = [
        *_hash_terms(PARENT_VARS),
        (STORE, CONSTANT, 0, 0x00),
        *_fold_15bit(0x00),
    ]
    actions.append(_parent_dsg(feature, 72, adjusts(*parent_terms), 0x8000))

    subroutines: list[tuple[int, int | None]] = [(0x7E, 70), (0x7E, 71), (0x7E, 72)]
    if feature == TRAINS:
        # 80..87: 8 VSG_SCOPE_RELATIVE RandomizedSpriteGroups for all 8 selector bytes.
        for offset, selector in enumerate(RELATIVE_SELECTORS):
            actions.append(_relative_random(feature, 80 + offset, selector))
        # 90: exact 40-case matrix (5 signed values in reg 0x100 x 8 relative selectors).
        actions.append(
            _reg_sweep_sub(
                feature,
                90,
                (0x100, RELATIVE_OFFSETS),
                [(0x7E, 80 + offset) for offset in range(len(RELATIVE_SELECTORS))],
            )
        )
        subroutines.append((0x7E, 90))
    if feature in (TRAINS, ROADVEHICLES):
        # 91: ground-only var 0x61 bounds sweep in reg 0x10F (params 0x5F and 0x40).
        actions.append(
            _reg_sweep_sub(
                feature,
                91,
                (0x10F, VAR61_OFFSETS),
                [(0x61, 0x5F), (0x61, 0x40)],
                ((0x10E, 0),),
            )
        )
        subroutines.append((0x7E, 91))

    all_items = (
        *COMMON_VARS,
        *((var, None) for var in TYPE_VARS[feature]),
        *subroutines,
    )
    main_terms = [*_hash_terms(all_items), (UMOD, CONSTANT, 0, NUM_SETS)]
    # First range 0xFFFFFFFF -> FAILED makes error_group distinct from all 0..NUM_SETS-1 outputs.
    main_ranges = {0xFFFFFFFF: FAILED, **dict(enumerate(range(NUM_SETS)))}
    actions.append(_dsg(feature, 100, adjusts(*main_terms), main_ranges, FAILED))
    actions.append(sprite_binding(feature, list(locals_), [], 100))
    if rotor_override:
        actions.append(_dsg(feature, 101, adjusts(*main_terms), main_ranges, FAILED))
        actions.append(sprite_binding(feature, list(locals_), [], 101, override=True))
    return actions


def resolver_grf() -> bytes:
    """First-party v8 NewGRF profiling live vehicle variables and relative/parent scopes."""
    actions: list[Sprite] = [
        info(GRFID),
        change(GLOBAL, 0, 6, [(0x09, b"PASSCOALMAILGOODSTELVALU")]),
        change(GLOBAL, 0, 1, [(0x18, b"resolver/test\0")]),
    ]
    actions += _feature_groups(TRAINS, (15, 30))
    actions += _feature_groups(ROADVEHICLES, (2,))
    actions += _feature_groups(SHIPS, (4,))
    actions += _feature_groups(AIRCRAFT, (38,), rotor_override=True)
    return grf(actions, 2)


def scenarios(soak: bool) -> list[Scenario]:
    save_2000 = str(ROOT / "migration/saves/padhattan-ridge-2000.sav")
    return [
        {
            "name": "fleet-drain",
            "kind": "save",
            "save": save_2000,
            "fleet": "drain",
            "short_checkpoint": True,
            "ticks": 400,
            "console": ["unpause"],
        },
        {
            "name": "fleet-drain-cash",
            "kind": "save",
            "save": save_2000,
            "fleet": "drain-cash",
            "short_checkpoint": True,
            "ticks": 400,
            "console": ["unpause"],
        },
        {
            "name": "fleet-resolver-reload",
            "kind": "save",
            "save": save_2000,
            "fleet": "resolver-reload",
            "short_checkpoint": True,
            "ticks": 74 if soak else 1,
            "console": list(PROFILE_CONSOLE),
            "settings": {"gui": {"newgrf_developer_tools": "true"}},
        },
    ]


def install(scenario: Scenario, run_dir: Path) -> None:
    if scenario.get("fleet") == "resolver-reload":
        newgrf_drawing.install_file(run_dir, GRF_NAME, resolver_grf())


def _train_random_state(save: Path) -> dict[int, list[int]]:
    vehs = core.rows(save, "VEHS")
    return {
        vid: [
            vehs[vid]["train[0]/common[0]/random_bits"],
            vehs[vid]["train[0]/common[0]/waiting_triggers"],
        ]
        for vid in (8, 9, 10)
    }


def _resolver_profile_calls(run_dir: Path, label: str) -> list[dict[str, str]]:
    files = newgrf_sets.profile_files(run_dir)
    if len(files) != 1:
        raise RuntimeError(
            f"{label}: expected 1 NewGRF profile CSV, got {sorted(files)}"
        )
    rows = next(iter(files.values()))
    calls = newgrf_sets.profile_calls(rows)
    seen = {(row["Feature"], row["Item"]) for row in calls if int(row["Result"]) > 0}
    missing = [pair for pair in EXPECTED_ITEMS if pair not in seen]
    if missing:
        raise RuntimeError(
            f"{label}: profile missing resolved items {missing}; got {sorted(seen)}"
        )
    heli_sprites = {
        row["Sprite"]
        for row in calls
        if (row["Feature"], row["Item"]) == ("0x3", "38") and int(row["Result"]) > 0
    }
    if len(heli_sprites) < 2:
        raise RuntimeError(
            f"{label}: helicopter (0x3, 38) missing rotor WO_SELF override lookup ({heli_sprites})"
        )
    if not any(int(row["Depth"]) > 0 for row in calls):
        raise RuntimeError(f"{label}: profile recorded no nested 0x7E subroutine calls")
    return calls


def _prepare_drain(scenario: Scenario, folder: Path, result: core.Result) -> Scenario:
    source, record = core.normalize(Path(scenario["save"]), folder / "normalized")
    prepared = folder / "fleet-input.sav"
    mode = scenario["fleet"]
    company: dict[str, Any] = {"settings[0]/settings.engine_renew": 1}
    vehicles: dict[int, dict[str, Any]] = {
        12: {"roadveh[0]/common[0]/age": 5856},  # max_age (5490) + 366.
    }
    if mode == "drain":
        # Preserve existing bits (0x109), set ServiceIntervalIsCustom | ServiceIntervalIsPercent,
        # and lower starting reliability below 50% of max so percentage servicing advances
        # date_of_last_service while calendar servicing (50 days) would leave it unchanged.
        vehicles[3] = {
            "roadveh[0]/common[0]/service_interval": 50,
            "roadveh[0]/common[0]/vehicle_flags": 265 | 0x300,
            "roadveh[0]/common[0]/reliability": 26000,
        }
    else:
        company["money"] = 100_000
    record["patch"] = core.patch(
        source, prepared, {"PLYR": {0: company}, "VEHS": vehicles}
    )
    if mode == "drain":
        named = savegame.set_texts(
            prepared.read_bytes(), "VEHS", "/common[0]/name", {12: "Fleet Drain"}
        )
        prepared.write_bytes(named)
        core.findings(result)["veh3_initial_service_date"] = core.rows(
            prepared, "VEHS"
        )[3]["roadveh[0]/common[0]/date_of_last_service"]
    core.findings(result)["fleet_input"] = record
    return {**scenario, "save": str(prepared)}


def _prepare_resolver(
    scenario: Scenario, job: core.Job, folder: Path, result: core.Result
) -> Scenario:
    source, record = core.normalize(Path(scenario["save"]), folder / "normalized")
    patched = folder / "resolver-patched.sav"
    vehs_patch = {
        vid: {f"{kind}[0]/common[0]/spritenum": CUSTOM_VEHICLE_SPRITENUM}
        for vid, kind in RESOLVER_VEHICLES.items()
    }
    record["spritenum_patch"] = core.patch(source, patched, {"VEHS": vehs_patch})
    grf_bytes = resolver_grf()
    grf_row = savegame.NewGRFRow(GRF_NAME, GRFID, md5sum(grf_bytes))
    prepared = folder / "resolver-input.sav"
    prepared.write_bytes(savegame.set_newgrfs(patched.read_bytes(), [grf_row]))
    initial = _train_random_state(prepared)
    if not all(bits and trig for bits, trig in initial.values()):
        raise RuntimeError(f"resolver input has empty random/trigger state: {initial}")
    core.findings(result)["fleet_input"] = record

    capture: Scenario = {**scenario, "save": str(prepared), "ticks": 1}
    runs = job.capture_pair(capture, job.binaries, folder / "capture")
    saves: dict[str, Path] = {}
    calls: dict[str, list[dict[str, str]]] = {}
    for role, run in runs.items():
        if run["exit"] or not run["snapshots"]:
            raise RuntimeError(f"resolver reload capture failed ({role})")
        saves[role] = run["snapshots"][-1]
        if _train_random_state(saves[role]) != initial:
            raise RuntimeError(
                f"capture/{role}: reload_newgrfs altered random_bits/waiting_triggers"
            )
        calls[role] = _resolver_profile_calls(Path(run["dir"]), f"capture/{role}")
    differences = core.compare_pair(saves, limit=20, stats=result["stats"])
    if differences or calls["reference"] != calls["candidate"]:
        result["differences"].extend(differences)
        raise RuntimeError(
            "resolver reload capture differs"
            + (
                ""
                if calls["reference"] == calls["candidate"]
                else f": {core.first_difference(calls['reference'], calls['candidate'])}"
            )
        )
    core.findings(result)["resolver_saved"] = initial
    core.findings(result)["resolver_capture_calls"] = len(calls["reference"])
    return {
        **scenario,
        "save": str(saves["reference"]),
        "role_inputs": {role: {"save": str(save)} for role, save in saves.items()},
    }


def prepare(scenario: Scenario, job: core.Job, result: core.Result) -> Scenario:
    if "fleet" not in scenario:
        return scenario
    folder = job.out / scenario["name"] / "input"
    if scenario["fleet"] == "resolver-reload":
        return _prepare_resolver(scenario, job, folder, result)
    return _prepare_drain(scenario, folder, result)


def _check_drain(
    final: Path, mode: core.Mode, role: core.Role, result: core.Result
) -> None:
    vehs = core.rows(final, "VEHS")
    renewed_matches = [
        (vid, row)
        for vid, row in vehs.items()
        if row["type"] == 1 and row.get("roadveh[0]/common[0]/name") == "Fleet Drain"
    ]
    if 12 in vehs or len(renewed_matches) != 1:
        result["problems"].append(
            f"{mode}/{role}: VEHS[12] did not autorenew with copied name 'Fleet Drain' "
            f"(12_present={12 in vehs}, matches={[vid for vid, _ in renewed_matches]})"
        )
        return
    _, renewed = renewed_matches[0]
    if (
        renewed["roadveh[0]/common[0]/cargo_type"] != 5
        or sum(renewed["roadveh[0]/common[0]/cargo.action_counts"]) != 16
    ):
        result["problems"].append(
            f"{mode}/{role}: renewed 'Fleet Drain' did not inherit 16 cargo units of type 5"
        )
    serviced = vehs[3]
    initial_service_date = core.findings(result)["veh3_initial_service_date"]
    if (
        serviced["roadveh[0]/common[0]/service_interval"] != 50
        or (serviced["roadveh[0]/common[0]/vehicle_flags"] & 0x300) != 0x300
        or serviced["roadveh[0]/common[0]/date_of_last_service"] <= initial_service_date
    ):
        result["problems"].append(
            f"{mode}/{role}: VEHS[3] did not trigger percentage servicing "
            f"(date_of_last_service={serviced['roadveh[0]/common[0]/date_of_last_service']}, "
            f"initial={initial_service_date})"
        )


def _check_resolver(
    run: core.Run, final: Path, mode: core.Mode, role: core.Role, result: core.Result
) -> None:
    initial = core.findings(result)["resolver_saved"]
    if _train_random_state(final) != initial:
        result["problems"].append(
            f"{mode}/{role}: resolver saved random_bits/waiting_triggers changed"
        )
    calls = _resolver_profile_calls(Path(run["dir"]), f"{mode}/{role}")
    core.findings(result)[f"{mode}_{role}_resolver_calls"] = len(calls)
    if role == "reference":
        _reference_calls[mode] = calls
        return
    expected = _reference_calls.pop(mode)
    if calls != expected:
        result["problems"].append(
            f"{mode}: resolver profile calls differ: {core.first_difference(expected, calls)}"
        )


def check(
    scenario: Scenario,
    run: core.Run,
    mode: core.Mode,
    role: core.Role,
    result: core.Result,
) -> None:
    if "fleet" not in scenario or run["exit"] or not run["snapshots"]:
        return
    final = run["snapshots"][-1]
    fleet_mode = scenario["fleet"]
    if fleet_mode == "drain":
        _check_drain(final, mode, role, result)
    elif fleet_mode == "drain-cash":
        vehs = core.rows(final, "VEHS")
        if 12 not in vehs or 53 in vehs:
            result["problems"].append(
                f"{mode}/{role}: VEHS[12] renewed despite engine_renew_money reserve"
            )
    else:
        _check_resolver(run, final, mode, role, result)
