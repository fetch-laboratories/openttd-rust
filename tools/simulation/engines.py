"""Engine lifecycle commands, preview, reliability and canonical modern reload."""

import struct
from collections.abc import Mapping
from pathlib import Path
from typing import NotRequired, cast

from . import core, economy
from .console_adapter import console_adapter, prepared_console
from .core import (
    ROOT,
    WITNESS_ENVIRONMENT,
    branch_witnesses,
    compare_saves,
    witness_counts,
)


class Scenario(economy.Scenario):
    engine_loading_dir: NotRequired[str]


def runtime_fatal_probes(
    scenario: Scenario,
    executables: dict[str, Path],
    builds: dict[str, Path],
    folder: Path,
    timeout: int,
    env: dict[str, str],
    result: core.Result,
) -> None:
    exits: dict[str, dict[str, int]] = {}
    for operation in ("cost", "running", "range"):
        command = "runtime-invalid-" + operation
        probe: Scenario = {
            **scenario,
            "console": ["engines_scenario " + command],
            "ticks": 1,
        }
        runs = core.capture_pair(
            probe,
            executables,
            builds,
            folder,
            timeout,
            env,
            name="runtime-fatal-" + operation,
        )
        for run in runs.values():
            if (
                not isinstance(run["exit"], int)
                or not run["exit"]
                or "ENGINE runtime-fatal " + command not in run["log"]
                or b"NOT_REACHED triggered" not in run["stdout"]
            ):
                raise RuntimeError(
                    "engine invalid-kind fatal path missing: " + operation
                )
        exits[operation] = {role: cast(int, run["exit"]) for role, run in runs.items()}
    core.findings(result)["engine_runtime_fatal"] = exits


def runtime_markers(lines: list[str]) -> list[str]:
    from collections import Counter

    records = [line for line in lines if line.startswith("ENGINE properties-runtime ")]
    observed = []
    for line in records:
        fields = line.split()
        if len(fields) != 8 or fields[4] not in ("false", "true"):
            raise RuntimeError("engine runtime price record malformed")
        try:
            kind, price = int(fields[2]), int(fields[3])
            base, cost, running = map(int, fields[5:])
        except ValueError as error:
            raise RuntimeError("engine runtime price record malformed") from error
        if any(not -(1 << 63) <= value < 1 << 63 for value in (base, cost, running)):
            raise RuntimeError("engine runtime price outside Money range")
        observed.append((kind, price, fields[4], base))
    expected = Counter(
        (kind, price, dynamic, base)
        for kind, price in ((0, 15), (0, 16), (1, 18), (2, 19), (3, 17))
        for dynamic in ("false", "true")
        for base in (2560, (1 << 63) - 1, -(1 << 63))
    )
    if Counter(observed) != expected:
        raise RuntimeError("engine runtime kinds, wagon, factors or saturation missing")
    required = {
        "runtime-null-grf": 4,
        "runtime-action3-grf": 4,
        "runtime-climate": 4,
        "runtime-invalid-engine": 4,
        "runtime-enabled": 4,
        "runtime-build": 30,
        "runtime-running": 30,
        "runtime-invalid-price": 3,
        "runtime-range-default": 1,
        "runtime-range-dynamic": 1,
        "runtime-life": 8,
        "runtime-rng": 1,
        "runtime-built-life": 4,
    }
    for label, count in required.items():
        if lines.count("ENGINE loading-case " + label + " true") != count:
            raise RuntimeError("engine runtime observation missing: " + label)
    rng = [line for line in lines if line.startswith("ENGINE properties-runtime-rng ")]
    if len(rng) != 1:
        raise RuntimeError("engine runtime random streams missing")
    try:
        words = [int(word) for word in rng[0].split()[2:]]
    except ValueError as error:
        raise RuntimeError("engine runtime random streams malformed") from error
    if len(words) != 4 or any(not 0 <= word < 1 << 32 for word in words):
        raise RuntimeError("engine runtime random streams malformed")
    return records + rng


ADAPTER = ROOT / "tools/simulation/engines-console.cpp"
REQUIRED = {
    "properties": (),
    "properties-reload": (),
    "loading": (),
    "loading-shared": (),
    "loading-reload": (),
    "cargo-registry": (),
    "cargo-profit": (),
    "cargo-profit-reload": (),
    "cargo-rating-reload": (),
    "types": (),
    "types-definitions": (),
    "types-reload": (),
    "monitors": (),
    "commands": ("rename", "visibility", "control"),
    "preview": ("offer", "accept", "join", "penalty"),
    "reliability": ("retire", "never_expire", "sync", "cutoff"),
    "reload": (),
    "subsidies": ("create", "award", "expire"),
    "subsidies-reload": (),
}
EXPECTED = {
    "properties": ("properties-complete true",),
    "properties-reload": ("properties-complete true",),
    "loading": ("loading-complete true",),
    "loading-shared": ("loading-complete true",),
    "loading-reload": ("loading-complete true",),
    "cargo-registry": ("registry-controls true",),
    "cargo-profit": ("profit-controls true",),
    "cargo-profit-reload": ("profit-controls true",),
    "cargo-rating-reload": ("rating-controls true",),
    "types-definitions": (
        "types-case definitions-first-last-missing-labels true",
        "types-case definitions-live-label-mutation true",
        "types-case definitions-exact-before-alternate true",
        "types-case definitions-first-match-alternate-order true",
        "types-case definitions-file-loaded-save true",
        "types-case definitions-movement true",
        "types-case definitions-conversion-categories true",
        "types-case definitions-allocation-order true",
        "types-case definitions-reordered-tiles true",
        "types-case definitions-missing-fallbacks true",
        "types-case definitions-reordered true",
        "types-case definitions-missing true",
    ),
    "types": (
        "types-case afterload-masks true",
        "types-case fixedpoint true",
        "types-case excluded-50 true",
        "types-case excluded-52 true",
        "types-case excluded-53 true",
        "types-case excluded-54 true",
        "types-case excluded-55 true",
        "types-case excluded-56 true",
        "types-case excluded-57 true",
        "types-case date-zero true",
        "types-case seeded-cycle true",
        "types-case inclusive-day true",
        "types-case max-date true",
        "types-case before-release true",
        "types-case company-bits true",
        "types-case all-multirail true",
        "types-case preview-owner true",
        "types-case one-year true",
        "types-case wagon-only true",
        "types-case climate true",
        "types-case lifecycle-enable true",
        "types-case lifecycle-disable true",
        "types-case monthly-publication true",
        "types-case daily-publication true",
        "types-case hidden-and-masks true",
        "types-case hidden-only-rail true",
        "types-case tram-only-mask true",
        "types-case road-only-mask true",
        "types-case company-hidden true",
        "types-case town true",
        "types-case deity true",
        "types-case editor true",
        "types-case generation true",
        "types-case restoration true",
    ),
    "types-reload": ("types-case afterload-masks true", "types-case restoration true"),
    "monitors": ("controls true",),
    "commands": (
        "company-bits true",
        "clear-special true",
        "hidden true",
        "disabled true",
    ),
    "preview": ("offered true true", "joined true true", "penalty true true"),
    "reliability": (
        "startup-life true",
        "retired true true true",
        "never-expire true true",
        "synced true",
        "cutoff true",
    ),
    "reload": ("reloaded true",),
    "subsidies": (
        "nearby true",
        "commands true true",
        "classes true true",
        "multipliers true",
        "wrap true",
        "disabled true true",
        "retries true",
        "routes true true true",
        "transfer true true",
    ),
    "subsidies-reload": ("loaded true",),
}


def scenarios(soak: bool) -> list[Scenario]:
    return [
        {
            "name": "engines-" + mode,
            "kind": "save",
            "save": str(ROOT / "migration/saves/padhattan-ridge-2000.sav"),
            "engines": mode,
            "short_checkpoint": True,
            "ticks": 74 if soak or mode.startswith("properties") else 1,
        }
        for mode in (
            "properties",
            "properties-reload",
            "loading-shared",
            "loading-reload",
            "commands",
            "preview",
            "reliability",
            "reload",
            "monitors",
            "cargo-registry",
            "cargo-profit",
            "types",
            "types-reload",
            "types-definitions",
        )
    ]


def game_environment(scenario: Scenario) -> Mapping[str, str]:
    env = (
        dict(WITNESS_ENVIRONMENT)
        if scenario.get("engines") and scenario.get("witnesses")
        else {}
    )
    if (
        scenario.get("engines", "").startswith("types")
        and scenario["engines"] != "types-definitions"
    ):
        env["OPENTTD_ENGINE_TYPES"] = "1"
    if scenario.get("engines", "").startswith("properties"):
        env["OPENTTD_ENGINE_PROPERTIES"] = "1"
    if folder := scenario.get("engine_loading_dir"):
        env["OPENTTD_ENGINE_LOADING"] = folder
    return env


def type_load_wraps(build: Path) -> tuple[str, ...]:
    # Rust owns town-name and vehicle-order finalization; its pre-sort is the first native call.
    if (build / "openttd-rust").exists():
        return ("_Z20RustVehicleOrderSortPtm",)
    return ("_Z29CommitVehicleListOrderChangesv",)


def adapter(build: Path, folder: Path, env: dict[str, str]) -> Path:
    economy.subsidy_reference(folder)
    return console_adapter(
        build,
        folder,
        env,
        ADAPTER,
        "engines",
        native_test_support=True,
        wraps=type_load_wraps(build),
        replace_objects=("saveload.cpp.o", "/newgrf.cpp.o", "/newgrf_act0_cargo.cpp.o"),
    )


def prepare(
    scenario: Scenario,
    binaries: dict[str, Path],
    builds: dict[str, Path],
    out: Path,
    timeout: int,
    env: dict[str, str],
    result: core.Result,
) -> Scenario:
    if "engines" not in scenario:
        return scenario
    folder = out / scenario["name"] / "input"
    normalized, record = core.normalize(Path(scenario["save"]), folder / "source")
    core.findings(result)["engines_input"] = record
    scenario = {**scenario, "save": str(normalized)}
    if scenario["engines"].startswith(("loading", "properties")):
        loading_grfs(
            folder / "loading-grfs",
            properties=scenario["engines"].startswith("properties"),
        )
        scenario["engine_loading_dir"] = str((folder / "loading-grfs").resolve())
    executables = prepared_console("engines", adapter, binaries, builds, folder, env)
    if scenario["engines"] == "types-definitions":
        for executable in executables.values():
            write_type_grfs(executable.parent / "newgrf")
        return definition_reload(
            scenario, executables, builds, folder, timeout, env, result
        )
    if scenario["engines"].startswith(("loading", "properties")):
        return prepare_loading(
            scenario, executables, builds, folder, timeout, env, result
        )
    if scenario["engines"] not in (
        "types-reload",
        "reload",
        "subsidies-reload",
        "cargo-profit-reload",
        "cargo-rating-reload",
    ):
        return {
            **scenario,
            "executables": executables,
            "console": ["engines_scenario " + scenario["engines"], "unpause"],
        }
    types = scenario["engines"] == "types-reload"
    subsidy = scenario["engines"] == "subsidies-reload"
    cargo = scenario["engines"].startswith("cargo-")
    variant, prefix = (
        (scenario["engines"].removesuffix("-reload"), "CARGO ")
        if cargo
        else ("subsidies", "SUBSIDY ")
        if subsidy
        else ("commands", "ENGINE ")
    )
    if types:
        variant, prefix = "types", "ENGINE "
    saves = {role: folder / role / "engines.sav" for role in executables}

    def capture(role: str) -> Scenario:
        return {
            **scenario,
            "console": [f'engines_scenario {variant} "{saves[role]}"', "unpause"],
            "ticks": 1,
        }

    runs = core.capture_pair(
        capture,
        executables,
        builds,
        folder,
        timeout,
        env,
    )
    captures: dict[str, list[str]] = {}
    required = (
        EXPECTED[scenario["engines"]]
        if cargo
        else EXPECTED["types"]
        if types
        else ("transfer true true",)
        if subsidy
        else ("hidden true",)
    )
    for role, run in runs.items():
        if (
            run["exit"]
            or not saves[role].is_file()
            or any(prefix + marker not in run["log"] for marker in required)
            or (types and not type_markers(run["log"], capture=True))
        ):
            raise RuntimeError("engine reload capture failed")
        captures[role] = [line for line in run["log"] if line.startswith(prefix)]
    differences = compare_saves(
        saves["reference"],
        saves["candidate"],
        scenario["name"],
        10,
        core.empty_stats(),
    )
    if differences or captures["reference"] != captures["candidate"]:
        result["differences"].extend(differences)
        raise RuntimeError("engine reload capture differs")
    core.findings(result)["engines_capture"] = captures
    return {
        **scenario,
        "executables": executables,
        "role_inputs": {role: {"save": str(save)} for role, save in saves.items()},
        "console": [
            "engines_scenario "
            + (
                variant
                if cargo
                else "types-inspect"
                if types
                else "subsidies-inspect"
                if subsidy
                else "inspect"
            ),
            "unpause",
        ],
    }


def check(
    scenario: Scenario,
    run: core.Run,
    mode: core.Mode,
    role: core.Role,
    result: core.Result,
) -> None:
    if role == "candidate" and scenario.get("witnesses"):
        counts = witness_counts(run, "engine")
        if counts is not None:
            core.findings(result)[mode + "_engine_crossings"] = {
                key: counts[key] for key in ("entries", "services", "bytes")
            }
    if "engines" not in scenario or run["exit"] or not run["snapshots"]:
        return
    variant = scenario["engines"]
    if variant.startswith(("loading", "properties")):
        loading_markers(
            run["log"],
            setup=not variant.endswith("-reload"),
            properties=variant.startswith("properties"),
        )
        if variant.startswith("properties"):
            runtime_markers(run["log"])
        trace = [line for line in run["log"] if line.startswith("ENGINE properties-")]
        core.findings(result).setdefault(mode + "_properties_trace", {})[role] = trace
        pair = core.findings(result)[mode + "_properties_trace"]
        if len(pair) == 2 and pair["reference"] != pair["candidate"]:
            raise RuntimeError("unsaved engine property state differs")
    if variant == "types-definitions":
        trace = [line for line in run["log"] if line.startswith("ENGINE definitions-")]
        core.findings(result).setdefault(mode + "_definitions_trace", {})[role] = trace
        pair = core.findings(result)[mode + "_definitions_trace"]
        if len(pair) == 2 and pair["reference"] != pair["candidate"]:
            raise RuntimeError("unsaved type registry/translation state differs")
    if (
        variant.startswith("types")
        and variant != "types-definitions"
        and not type_markers(run["log"], capture=variant == "types")
    ):
        raise RuntimeError("type loadphase/mask/command/restoration markers missing")
    component = (
        "cargo"
        if variant.startswith("cargo-")
        else "monitor"
        if variant == "monitors"
        else ("subsidy" if variant.startswith("subsidies") else "engine")
    )
    prefix = component.upper() + " "
    if variant == "subsidies" and not any(
        line.startswith(prefix + "retry-rng ") for line in run["log"]
    ):
        raise RuntimeError("subsidy retry RNG result missing")
    if variant == "subsidies":
        routes = [
            line.split()
            for line in run["log"]
            if line.startswith("SUBSIDY random-route ")
        ]
        offers = [
            line.split()
            for line in run["log"]
            if line.startswith("SUBSIDY random-offer ")
        ]
        if (
            len(routes) != 3
            or {int(row[2]) for row in routes} != {0, 2, 3}
            or {int(row[2]) for row in offers} != {0, 2, 3}
        ):
            raise RuntimeError(
                "subsidy random-town routes, offers or RNG streams missing"
            )
    for expected in EXPECTED[variant]:
        if prefix + expected not in run["log"]:
            raise RuntimeError("engine branch result missing: " + expected)
    if counts := branch_witnesses(scenario, run, role, component, REQUIRED[variant]):
        core.findings(result)[mode + "_" + component + "_branches"] = counts


def type_markers(lines: list[str], capture: bool) -> bool:
    required = ["ENGINE types-loadphase true", "ENGINE types-complete true"]
    if not all(marker in lines for marker in required):
        return False
    if not any(line.startswith("ENGINE types-masks loaded ") for line in lines):
        return False
    if capture:
        for label in (
            "rail-before",
            "road-before",
            "tram-before",
            "rail-after",
            "road-after",
            "tram-after",
            "hidden-company",
            "hidden-town",
        ):
            for execute in ("false", "true"):
                if not any(
                    line.startswith(f"ENGINE types-command {label} {execute} ")
                    for line in lines
                ):
                    return False
    return True


def loading_grfs(folder: Path, *, properties: bool = False) -> None:
    """Small v1 containers exercise the real FILE/Action0/2/3/4 loading path."""
    import struct

    folder.mkdir(parents=True, exist_ok=True)

    def word(value: int) -> bytes:
        return struct.pack("<H", value)

    def dword(value: int) -> bytes:
        return struct.pack("<I", value)

    def extended(value: int) -> bytes:
        return bytes([value]) if value < 255 else b"\xff" + word(value)

    def properties_record(
        feature: int, first: int, items: list[tuple[int, bytes]], count: int = 1
    ) -> bytes:
        return (
            bytes([0, feature, len(items), count])
            + extended(first)
            + b"".join(bytes([prop]) + data for prop, data in items)
        )

    def table(prop: int, labels: list[bytes]) -> bytes:
        return properties_record(8, 0, [(prop, b"".join(labels))], len(labels))

    def engine(feature: int, local: int, custom: bool = True) -> list[bytes]:
        common = [(0, word(10000)), (3, b"\xff"), (4, b"\xff"), (6, b"\x0f")]
        specific = (
            [
                (5, b"\0"),
                (9, word(80)),
                (0x0B, word(600)),
                (0x14, b"\x20"),
                (0x15, b"\xff"),
                (0x28, word(2)),
            ],
            [
                (5, b"\0"),
                (0x0F, b"\x20"),
                (0x10, b"\xff"),
                (0x15, b"\x49"),
                (0x1D, word(2)),
            ],
            [
                (9, b"\1"),
                (0x23, word(160)),
                (0x0C, b"\xff"),
                (0x0D, word(32)),
                (0x18, word(2)),
            ],
            [
                (9, b"\1"),
                (0x0C, b"\x64"),
                (0x0D, b"\x0a"),
                (0x0F, word(32)),
                (0x11, b"\x08"),
                (0x18, word(2)),
            ],
        )[feature]
        if feature == 0 and local in (301, 312):
            specific = [
                (prop, data)
                for prop, data in specific
                if prop != 0x28 and (local != 312 or prop != 0x15)
            ]
            if local == 301:
                specific = [
                    (prop, b"\1" if prop == 0x15 else data) for prop, data in specific
                ]
        result = [properties_record(feature, local, common + specific)]
        if custom:
            result.append(
                properties_record(
                    feature, local, [((0x31, 0x28, 0x22, 0x22)[feature], b"\2")]
                )
            )
            # Local CTT slots: include GOODS, exclude PASS, leave MAIL, fail others.
            group = bytes([2, feature, 0, 0x81, 0x18, 0, 0xFF, 3])
            group += b"".join(
                word(0x8000 | value) + bytes([slot, slot])
                for slot, value in enumerate((1, 2, 0))
            )
            dispatch = bytes([2, feature, 1, 0x85, 0x0C, 0]) + word(0xFFFF)
            dispatch += b"\1" + word(0) + word(0x163) + word(0x163) + word(0x7FFF)
            result += [
                group + word(0x7FFF),
                dispatch,
                bytes([3, feature, 1]) + extended(local) + b"\0" + word(1),
            ]
        result.append(
            bytes([4, feature, 0x7F, 1])
            + extended(local)
            + f"Loading {feature}:{local}".encode()
            + b"\0"
        )
        return result

    files = [(1, 8), (2, 7), (3, 8), (4, 8), (5, 8)]
    if properties:
        files.append((6, 8))
    for which, version in files:
        sprites = [
            b"\x08"
            + bytes([version])
            + dword(0x4700A000 + which)
            + b"Engine loading fixture\0GPLv2\0"
        ]
        if which == 6:
            sprites += engine(0, 500, custom=False)
            sprites += [
                properties_record(
                    0,
                    500,
                    [(5, b"\0"), (0x19, b"\x28"), (0x19, b"\x08"), (0x19, b"\x28")],
                )
            ]
        elif which == 5:
            sprites += engine(0, 450, custom=False)
        elif which == 4:
            for local in (1, 65000):
                sprites.append(
                    b"\x04\x00\x7f\x01" + extended(local) + b"Static loading name\0"
                )
        else:
            if which == 3:
                for target in (0x4700A002, 0, 0x4700A001):
                    sprites.append(
                        properties_record(
                            8, 0, [(0x11, dword(0x4700A003) + dword(target))]
                        )
                    )
            sprites += [
                table(9, [b"GOOD", b"PASS", b"MAIL", b"MISS"]),
                table(0x12, [b"RAIL", b"FAIL", b"ELRL"]),
                table(0x16, [b"ROAD", b"FAIL", b"ELRL"]),
                table(0x17, [b"ELRL", b"FAIL", b"ROAD"]),
            ]
            for feature in range(4):
                sprites += engine(feature, 300)
                if which < 3:
                    sprites += engine(feature, 0, custom=False)
            if which == 1:
                sprites.append(properties_record(0, 350, [(6, bytes(70))], 70))
                for local in range(301, 316):
                    sprites += engine(0, local, custom=False)
                sprites += [
                    properties_record(0, 301, [(0x28, word(0))]),
                    properties_record(0, 302, [(0x28, word(256))]),
                    properties_record(0, 303, [(0x34, b"\2\0\2")]),
                    properties_record(0, 304, [(5, b"\1")]),
                ]
                sprites += [
                    properties_record(
                        0, 313, [(0x28, word(6)), (0x29, word(64)), (0x32, word(2))]
                    ),
                    properties_record(0, 314, [(0x28, word(16)), (0x29, word(16))]),
                    properties_record(0, 315, [(0x15, b"\3")]),
                ]
                for local, parent in (
                    (305, 310),
                    (306, 306),
                    (307, 308),
                    (310, 311),
                    (311, 310),
                ):
                    sprites.append(properties_record(0, local, [(0x2F, word(parent))]))
                sprites += [
                    properties_record(
                        0, 309, [(0x28, word(0)), (0x2C, b"\1\0"), (0x2D, b"\1\0")]
                    )
                ]
                for local in (301, 302, 303, 304):
                    sprites += engine(1, local, custom=False)
                sprites += [
                    properties_record(1, 301, [(5, b"\xff")]),
                    properties_record(1, 302, [(5, b"\1")]),
                    properties_record(1, 303, [(0x1C, b"\1"), (5, b"\2")]),
                    properties_record(1, 304, [(0x1C, b"\1"), (5, b"\0")]),
                ]
                if properties:
                    for feature in range(4):
                        for local in (500, 501, 502):
                            sprites += engine(feature, local, custom=local == 500)
                        low, high = (
                            (0x1E, 0x31),
                            (0x17, 0x28),
                            (0x12, 0x22),
                            (0x14, 0x22),
                        )[feature]
                        include, exclude = (
                            (0x2C, 0x2D),
                            (0x24, 0x25),
                            (0x1E, 0x1F),
                            (0x1D, 0x1E),
                        )[feature]
                        order = (0x1A, 0x20, 0x1B, 0x1B)[feature]
                        misc = (0x27, 0x1C, 0x17, 0x17)[feature]
                        extra = (0x30, 0x27, 0x21, 0x21)[feature]
                        specific = (
                            [
                                (0x0B, word(0)),
                                (0x13, b"\1"),
                                (0x0B, word(600)),
                                (0x13, b"\0"),
                                (0x13, b"\1"),
                                (0x0B, word(700)),
                                (9, word(65535)),
                                (9, word(80)),
                                (0x24, b"\3"),
                                (0x16, b"\x34"),
                                (0x24, b"\x09"),
                                (0x24, b"\0"),
                                (0x16, b"\x56"),
                                (0x0E, dword(0x4B34 + 6 * 42)),
                                (0x0E, dword(0x4B35)),
                                (0x22, b"\xff"),
                                (0x2E, word(0xFE80)),
                                (0x17, b"\x35"),
                                (0x0D, b"\x1d"),
                            ],
                            [
                                (5, b"\xff"),
                                (5, b"\0"),
                                (0x08, b"\x80"),
                                (0x15, b"\x7b"),
                                (0x13, b"\x7f"),
                                (0x14, b"\x40"),
                                (0x0A, dword(0)),
                                (0x0A, dword(0x4B34 + 6 * 45)),
                                (0x0A, dword(0xFFFFFFFF)),
                                (0x21, b"\xff"),
                                (0x11, b"\x35"),
                                (0x09, b"\x1d"),
                            ],
                            [
                                (0x0B, b"\xc8"),
                                (0x23, word(300)),
                                (0x24, b"\0"),
                                (0x14, b"\7"),
                                (0x15, b"\x09"),
                                (0x0D, word(200)),
                                (0x1C, b"\xff"),
                                (0x0A, b"\x35"),
                                (0x0F, b"\x1d"),
                            ],
                            [
                                (9, b"\1"),
                                (0x0A, b"\1"),
                                (9, b"\0"),
                                (0x0A, b"\1"),
                                (9, b"\1"),
                                (0x0A, b"\0"),
                                (0x0C, b"\x50"),
                                (0x0F, word(96)),
                                (0x11, b"\x14"),
                                (0x0B, b"\x35"),
                                (0x0E, b"\x1d"),
                            ],
                        )[feature]
                        sprites += [
                            properties_record(
                                feature,
                                500,
                                [
                                    (2, b"\x11"),
                                    (3, b"\x3c"),
                                    (4, b"\x5a"),
                                    (7, b"\7"),
                                    (low, b"\x05"),
                                    (high, b"\0"),
                                    (low, b"\x20"),
                                    (high, b"\2"),
                                    (misc, b"\2"),
                                    (extra, dword(0x12340000)),
                                    (include, b"\2\0\2"),
                                    (include, b"\1\0"),
                                    (exclude, b"\1\1"),
                                ]
                                + specific,
                            )
                        ]
                        for local, target in (
                            (500, 502),
                            (502, 501),
                            (501, 500),
                            (500, 500),
                            (500, 65001),
                        ):
                            sprites.append(
                                properties_record(
                                    feature, local, [(order, extended(target))]
                                )
                            )
        records = [dword(len(sprites))] + sprites
        data = (
            b"".join(word(len(sprite)) + b"\xff" + sprite for sprite in records)
            + b"\0\0"
        )
        (folder / f"owner470-{which}.grf").write_bytes(data)


def prepare_loading(
    scenario: Scenario,
    executables: dict[str, Path],
    builds: dict[str, Path],
    folder: Path,
    timeout: int,
    env: dict[str, str],
    result: core.Result,
) -> Scenario:
    variant = scenario["engines"]
    property_mode = variant.startswith("properties")
    command = "properties" if property_mode else "loading"
    if variant == "properties":
        runtime_fatal_probes(
            scenario, executables, builds, folder, timeout, env, result
        )
    if not variant.endswith("-reload"):
        return {
            **scenario,
            "executables": executables,
            "console": ["engines_scenario " + scenario["engines"], "unpause"],
        }
    saves = {role: folder / role / "loading.sav" for role in executables}

    def capture(role: str) -> Scenario:
        return {
            **scenario,
            "console": [f'engines_scenario {command} "{saves[role]}"', "unpause"],
            "ticks": 74 if property_mode else 1,
        }

    runs = core.capture_pair(
        capture,
        executables,
        builds,
        folder,
        timeout,
        env,
    )
    captures: dict[str, list[str]] = {}
    for role, run in runs.items():
        if (
            run["exit"]
            or not saves[role].is_file()
            or "ENGINE loading-complete true" not in run["log"]
        ):
            raise RuntimeError("file-loaded engine capture failed")
        loading_markers(run["log"], setup=True, saving=True, properties=property_mode)
        if property_mode:
            runtime_markers(run["log"])
        captures[role] = [
            line
            for line in run["log"]
            if line.startswith(("ENGINE loading-", "ENGINE properties-"))
        ]
    if property_mode:
        if any(not run["snapshots"] for run in runs.values()):
            raise RuntimeError("file-loaded property movement save missing")
        saves = {role: run["snapshots"][-1] for role, run in runs.items()}
    differences = compare_saves(
        saves["reference"],
        saves["candidate"],
        scenario["name"],
        10,
        core.empty_stats(),
    )
    if differences or captures["reference"] != captures["candidate"]:
        result["differences"].extend(differences)
        raise RuntimeError("file-loaded engine capture differs")
    core.findings(result)["engine_loading_capture"] = captures
    return {
        **scenario,
        "executables": executables,
        "role_inputs": {role: {"save": str(save)} for role, save in saves.items()},
        "console": [f"engines_scenario {command}-inspect", "unpause"],
    }


def loading_markers(
    lines: list[str], *, setup: bool, saving: bool = False, properties: bool = False
) -> None:
    from collections import Counter

    counts = Counter(
        line.removeprefix("ENGINE loading-case ").removesuffix(" true")
        for line in lines
        if line.startswith("ENGINE loading-case ") and line.endswith(" true")
    )
    expected = {
        "file-scan": 6 if properties else 5,
        "file-identity": 6 if properties else 5,
        "cargo-inputs": 1,
        "scopes-overrides": 4,
        "custom-refit-v8": 4,
        "local-slot-version": 4,
        "reservation": 4,
        "mapping-order": 4,
        "file-callback": 16,
        "disabled-cargo-or-label": 4,
        "empty-refit": 1,
        "unset-refit": 1,
        "rail-label-list": 1,
        "required-classes": 1,
        "missing-cargo-label": 1,
        "persistent-mapping": 1,
        "variant-cycle": 3,
        "variant-parent": 1,
        "road-label-class": 2,
        "road-tram-labels": 1,
        "road-speed": 1,
        "static-no-allocation": 1,
        "static-no-reservation": 1,
        "static-lookup": 1,
        "depot": 4,
        "build-test": 4,
        "build-execute": 4,
        "refit-tests": 4,
        "refit-execute": 4,
    }
    expected.update(
        {"loading-rng": 1, "pool-growth": 1}
        if setup
        else {"reloaded-vehicle": 4, "reloaded-count": 4}
    )
    if properties:
        expected.update(
            {
                "properties-common": 4,
                "properties-masks": 4,
                "properties-order": 4,
                "properties-train": 1,
                "properties-road": 1,
                "properties-ship": 1,
                "properties-aircraft": 1,
                "properties-traction": 1,
                "properties-2cc": 1,
            }
        )
        expected["properties-start"] = 4
        expected["properties-orders"] = 4
        if not setup:
            expected["properties-movement"] = 1
        if setup:
            expected.update(
                {
                    "properties-partial-range": 4,
                    "properties-partial-badges": 4,
                    "properties-partial-order": 4,
                    "properties-train-speed-sentinel": 1,
                }
            )
        if "ENGINE properties-complete true" not in lines:
            raise RuntimeError("engine property completion missing")
        for category in ("state", "built") + (() if setup else ("movement",)):
            observed = [
                line.split()[2]
                for line in lines
                if line.startswith(f"ENGINE properties-{category} ")
            ]
            if sorted(observed) != ["0", "1", "2", "3"]:
                raise RuntimeError(
                    "engine property four-type records missing: " + category
                )
        if sum(line.startswith("ENGINE properties-rng ") for line in lines) != 1:
            raise RuntimeError("engine property RNG record missing")
    if saving:
        expected["save-eids"] = 1
    for label, count in expected.items():
        if counts[label] != count:
            raise RuntimeError(
                f"engine loading marker {label}: {counts[label]} of {count}"
            )
    for category in ("engine", "mapping", "build", "refit") + (
        () if setup else ("vehicle",)
    ):
        observed = [
            line.split()[2]
            for line in lines
            if line.startswith(f"ENGINE loading-{category} ")
        ]
        if sorted(observed) != ["0", "1", "2", "3"]:
            raise RuntimeError("engine loading four-type records missing: " + category)
    for category in ("stale", "liveries"):
        if sum(line.startswith(f"ENGINE loading-{category} ") for line in lines) != 1:
            raise RuntimeError("engine loading state record missing: " + category)
    if "ENGINE loading-complete true" not in lines:
        raise RuntimeError("engine loading completion missing")


def write_type_grfs(folder: Path) -> None:
    """Real version-1 containers exercise the production reserve/activate reader."""
    folder.mkdir(parents=True, exist_ok=True)

    def prop(feature: int, first: int, number: int, key: int, value: bytes) -> bytes:
        return bytes((0, feature, 1, number, first, key)) + value

    def labels(feature: int, names: list[bytes]) -> bytes:
        return prop(feature, 0, len(names), 8, b"".join(names))

    def table(key: int, names: list[bytes]) -> bytes:
        return prop(8, 0, len(names), key, b"".join(names))

    def listing(feature: int, first: int, key: int, names: list[bytes]) -> bytes:
        return prop(feature, first, 1, key, bytes((len(names),)) + b"".join(names))

    def write(name: str, grfid: bytes, actions: list[bytes]) -> None:
        actions = [
            bytes((8, 8)) + grfid + name.encode() + b"\0Type registry fixture\0",
            *actions,
        ]
        sprites = [struct.pack("<HB", len(action), 255) + action for action in actions]
        (folder / name).write_bytes(
            struct.pack("<HBI", 4, 255, len(actions)) + b"".join(sprites) + b"\0\0"
        )

    a = [
        labels(16, [b"\0" * 4, b"R4AA", b"R4BB", b"R4DD"]),
        labels(18, [b"D4AA", b"D4DD"]),
        labels(19, [b"T4AA", b"T4DD"]),
    ]
    a += [
        table(0x12, [b"R4AA", b"R4BB", b"R4AA", b"A4AA"]),
        table(0x16, [b"D4AA", b"D4AA", b"T4AA"]),
        table(0x17, [b"T4AA", b"D4AA"]),
    ]
    a += [
        listing(16, 1, 0x1D, [b"A4AA", b"Z4AA"]),
        listing(16, 1, 0x0F, [b"R4BB", b"R4CC"]),
        listing(18, 0, 0x0F, [b"D4BB", b"T4AA"]),
        listing(19, 0, 0x0F, [b"T4BB"]),
        listing(16, 1, 0x18, [b"R4BB"]),
        listing(16, 2, 0x19, [b"R4AA"]),
        listing(18, 0, 0x18, [b"T4AA"]),
        listing(19, 0, 0x19, [b"D4AA"]),
    ]
    for feature, first in [(16, 1), (18, 0), (19, 0)]:
        a += [
            prop(feature, first, 1, 0x13, struct.pack("<H", 13)),
            prop(feature, first, 1, 0x14, struct.pack("<H", 177)),
            prop(feature, first, 1, 0x16, b"\x55"),
            prop(feature, first, 1, 0x17, struct.pack("<I", 1)),
            prop(feature, first, 1, 0x1A, b"\x33"),
            prop(feature, first, 1, 0x1C, struct.pack("<H", 19)),
            prop(feature, first, 1, 0x1E, b"\0\0"),
        ]
    a += [
        prop(16, 1, 1, 0x11, b"\x09"),
        prop(16, 1, 1, 0x12, b"\xff"),
        prop(16, 1, 1, 0x15, b"\xff"),
        prop(16, 3, 1, 0x17, struct.pack("<I", 1)),
        prop(16, 2, 1, 0x10, b"\x04"),
        prop(18, 1, 1, 0x10, b"\x08"),
        prop(0, 0, 1, 5, b"\0"),
        prop(1, 0, 1, 5, b"\0"),
        prop(1, 1, 1, 5, b"\0"),
        prop(1, 1, 1, 0x1C, b"\x01"),
    ]
    write("types-a.grf", b"T47A", a)
    b = [
        labels(16, [b"R4CC", b"R4BB", b"A4AA"]),
        labels(18, [b"D4BB"]),
        labels(19, [b"T4BB"]),
        listing(16, 0, 0x1D, [b"R4AA"]),
        listing(16, 1, 0x0F, [b"R4AA"]),
        listing(18, 0, 0x0F, [b"D4AA"]),
    ]
    write("types-b.grf", b"T47B", b)
    write(
        "types-full.grf",
        b"T47F",
        [
            labels(feature, [f"{prefix}{i:03}".encode() for i in range(count)])
            for feature, prefix, count in [(16, "X", 64), (18, "Y", 63)]
        ],
    )
    write("types-mismatch.grf", b"T47X", [labels(18, [b"T4AA"])])
    write(
        "types-missing.grf",
        b"T47A",
        [
            labels(16, [b"R4CC"]),
            listing(16, 0, 0x1D, [b"R4AA"]),
            labels(18, [b"T4AA"]),
            table(0x12, [b"R4CC"]),
            table(0x16, [b"ROAD"]),
            table(0x17, [b"ELRL"]),
            prop(0, 0, 1, 5, b"\0"),
            prop(1, 0, 1, 5, b"\0"),
            prop(1, 1, 1, 5, b"\0"),
            prop(1, 1, 1, 0x1C, b"\x01"),
        ],
    )


DEFINITION_CAPTURE = (
    "reserved",
    "exact-alternate-zero",
    "cross-file",
    "road-tram",
    "introduction-lists",
    "clamps",
    "properties",
    "hidden-introduction",
    "maps-first-match",
    "forward-subtype",
    "partial-rail-label",
    "partial-road-label",
    "partial-alternate",
    "partial-compatible",
    "partial-powered",
    "partial-rail-badges",
    "partial-road-badges",
    "partial-table",
    "override-partial",
    "override-table",
    "reverse-narrowing",
    "no-table",
    "reserve-mismatch",
    "exhaustion",
    "reset",
    "usable-engine",
    "built",
)


def definition_reload(
    scenario: Scenario,
    executables: dict[str, Path],
    builds: dict[str, Path],
    folder: Path,
    timeout: int,
    env: dict[str, str],
    result: core.Result,
) -> Scenario:
    # The main viewport's smooth scroll steps by real time (#880), so a save
    # taken mid-scroll differs between runs; without it a scroll lands at once.
    # No save holds the setting, so `openttd.cfg` sets it before the save loads.
    settings = scenario.get("settings", {})
    steady = {**settings, "gui": {**settings.get("gui", {}), "smooth_scroll": "false"}}

    def build(role: str) -> Scenario:
        return {
            **scenario,
            "settings": steady,
            "console": ["engines_scenario types-definitions-build", "unpause"],
            "ticks": 74,
        }

    runs = core.capture_pair(
        build,
        executables,
        builds,
        folder / "definitions",
        timeout,
        env,
    )
    for run in runs.values():
        if (
            run["exit"]
            or any(
                f"ENGINE types-case definitions-{label} true" not in run["log"]
                for label in DEFINITION_CAPTURE
            )
            or not run["snapshots"]
        ):
            raise RuntimeError("real-file type construction capture failed")
    traces = {
        role: [line for line in run["log"] if line.startswith("ENGINE definitions-")]
        for role, run in runs.items()
    }
    if traces["reference"] != traces["candidate"]:
        raise RuntimeError("loaded unsaved type registry state differs")
    saves = {role: run["snapshots"][-1] for role, run in runs.items()}
    differences = compare_saves(
        saves["reference"],
        saves["candidate"],
        scenario["name"],
        10,
        core.empty_stats(),
    )
    if differences:
        result["differences"].extend(differences)
        raise RuntimeError("real-file type construction differs")
    return {
        **scenario,
        "executables": executables,
        "role_inputs": {role: {"save": str(save)} for role, save in saves.items()},
        "settings": steady,
        "console": ["engines_scenario types-definitions-reload", "unpause"],
    }
