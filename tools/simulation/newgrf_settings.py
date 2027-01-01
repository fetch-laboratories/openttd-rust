"""First-party NewGRFs for the `gui-newgrf-*` scenarios (`gui.py`, #1518)."""

from collections.abc import Callable, Mapping, Sequence
from dataclasses import dataclass, field
from pathlib import Path

from . import core, savegame
from .newgrf_drawing import md5sum
from .newgrf_loading import action14, dword, grf, node_b, node_c, node_t


@dataclass(frozen=True)
class Param:
    """Action 14 `PARA` specification for one parameter slot."""

    index: int
    name: bytes
    desc: bytes
    param_type: int = 0
    limits: tuple[int, int] | None = None
    default: int | None = None
    values: Mapping[int, bytes] = field(default_factory=dict)

    def encode(self) -> bytes:
        children: list[bytes] = [
            node_t(b"NAME", 0x7F, self.name),
            node_t(b"DESC", 0x7F, self.desc),
            node_b(b"TYPE", bytes((self.param_type,))),
        ]
        if self.limits is not None:
            children.append(
                node_b(b"LIMI", dword(self.limits[0]) + dword(self.limits[1]))
            )
        if self.default is not None:
            children.append(node_b(b"DFLT", dword(self.default)))
        if self.values:
            children.append(
                node_c(
                    b"VALU",
                    *(
                        node_t(dword(value), 0x7F, label)
                        for value, label in sorted(self.values.items())
                    ),
                )
            )
        return node_c(dword(self.index), *children)


def make_grf(
    identifier: bytes,
    name: bytes,
    description: bytes = b"Made up",
    *,
    info_nodes: Sequence[bytes] = (),
    after: Sequence[bytes] = (),
) -> bytes:
    """A container-v2 GRF (version 8) with optional Action 14 info and post-Action-8 sprites."""
    actions: list[bytes] = []
    if info_nodes:
        actions.append(action14(node_c(b"INFO", *info_nodes)))
    actions.append(b"\x08\x08" + identifier + name + b"\0" + description + b"\0")
    actions.extend(after)
    return grf(actions, 2)


def make_invalid_grf(identifier: bytes, name: bytes, description: bytes) -> bytes:
    """A GRF with unsupported version 9 (`GRFConfigFlag::Invalid`)."""
    return grf([b"\x08\x09" + identifier + name + b"\0" + description + b"\0"], 2)


def action_b(severity: int, message: bytes, data: bytes = b"detail") -> bytes:
    """An Action 0x0B custom message emitted during activation."""
    return bytes((0x0B, severity, 0x7F, 0xFF)) + message + b"\0" + data + b"\0"


def save_with_newgrfs(rows: Sequence[savegame.NewGRFRow]) -> Callable[[Path], Path]:
    """Pause the save and populate its `NGRF` chunk with `rows`."""

    def change(save: Path) -> Path:
        paused = save.with_name("paused.sav")
        core.patch(save, paused, {"DATE": {0: {"pause_mode": 1}}})
        target = save.with_name("newgrfs.sav")
        target.write_bytes(savegame.set_newgrfs(paused.read_bytes(), rows))
        return target

    return change


# --- gui-newgrf-settings ---

SETTINGS_FILES: dict[str, str | bytes] = {
    "newgrf/alpha/alpha.grf": make_grf(
        b"NS01",
        b"Alpha Trains",
        b"Steam and diesel locomotives",
        info_nodes=(
            node_t(b"URL_", 0x7F, b"https://example.invalid/alpha"),
            node_b(b"VRSN", dword(10)),
            node_b(b"MINV", dword(5)),
            node_b(b"NPAR", b"\x02"),
            node_c(
                b"PARA",
                Param(0, b"Power", b"Locomotive power.", default=7).encode(),
                Param(1, b"Cost", b"Running cost.", default=13).encode(),
            ),
        ),
    ),
    "newgrf/alpha/readme.txt": "Alpha Trains readme\n\nNotes for Alpha Trains.\n",
    # Empty description exercises STR_NEWGRF_SETTINGS_NO_INFO.
    "newgrf/bravo.grf": make_grf(b"NS02", b"Bravo Wagons", b""),
    "newgrf/charlie.grf": make_grf(b"NS03", b"Charlie Roads", b"Buses and lorries"),
    "newgrf/delta.grf": make_grf(b"NS04", b"Delta Ships", b"Cargo vessels"),
    # Same GRF ID with version 0: both appear in available list, adding the second fails.
    "newgrf/dup-a.grf": make_grf(
        b"NSDU", b"Duplicate Alpha", b"First file with shared GRF ID"
    ),
    "newgrf/dup-b.grf": make_grf(
        b"NSDU", b"Duplicate Beta", b"Second file with shared GRF ID"
    ),
    "newgrf/echo.grf": make_grf(b"NS05", b"Echo Planes", b"Regional aircraft"),
    "newgrf/foxtrot.grf": make_grf(b"NS06", b"Foxtrot Stations", b"Brick platforms"),
    "newgrf/golf.grf": make_grf(b"NS07", b"Golf Bridges", b"Steel arches"),
    "newgrf/hotel.grf": make_grf(b"NS08", b"Hotel Towns", b"Brick houses"),
    "newgrf/india.grf": make_grf(b"NS09", b"India Industries", b"Foundries and mills"),
    "newgrf/invalid.grf": make_invalid_grf(
        b"NSIN", b"Invalid Version", b"Version nine GRF"
    ),
    # Same name, versions 1 and 0xFFFFFFFF: original NameSorter takes signed wrapped diff
    # `(int)(a->version - b->version) < 0`, placing 0xFFFFFFFF before 1.
    "newgrf/version-one.grf": make_grf(
        b"NSV1",
        b"Versioned",
        b"Version one",
        info_nodes=(node_b(b"VRSN", dword(1)),),
    ),
    "newgrf/version-max.grf": make_grf(
        b"NSV2",
        b"Versioned",
        b"Version max",
        info_nodes=(node_b(b"VRSN", dword(0xFFFFFFFF)),),
    ),
    "newgrf/zulu.grf": make_grf(b"NS10", b"Zulu Signals", b"Semaphore signals"),
}


# --- gui-newgrf-parameters ---

PARAMS_A14 = make_grf(
    b"NP14",
    b"Action 14 Params",
    b"Parameter controls with Action 14",
    info_nodes=(
        node_b(b"NPAR", b"\x06"),
        node_c(
            b"PARA",
            Param(
                0,
                b"Bool switch",
                b"Enable or disable the boolean switch.",
                param_type=1,
                default=0,
            ).encode(),
            Param(
                1,
                b"Full choice",
                b"Dropdown with every value named.",
                limits=(0, 2),
                default=1,
                values={0: b"Slow", 1: b"Medium", 2: b"Fast"},
            ).encode(),
            Param(
                2,
                b"Partial range",
                b"Range with some named values and arrow controls.",
                limits=(0, 100),
                default=10,
                values={0: b"Lowest", 10: b"Standard", 100: b"Highest"},
            ).encode(),
            # Index 3 intentionally omitted to exercise dummy parameter info.
            Param(
                4,
                b"Fifth setting",
                b"A short numeric range.",
                limits=(0, 5),
                default=2,
            ).encode(),
            Param(
                5,
                b"Sixth setting",
                b"Reached by scrolling the parameter list.",
                limits=(0, 5),
                default=4,
            ).encode(),
        ),
    ),
)
PARAMS_PLAIN = make_grf(b"NP00", b"Plain Params", b"No Action 14 parameter definitions")
PARAM_FILES: dict[str, str | bytes] = {
    "newgrf/params-a14.grf": PARAMS_A14,
    "newgrf/params-plain.grf": PARAMS_PLAIN,
}
PARAM_ROWS = (
    savegame.NewGRFRow(
        "params-a14.grf", b"NP14", md5sum(PARAMS_A14), params=(0, 1, 10, 0, 2, 4)
    ),
    savegame.NewGRFRow("params-plain.grf", b"NP00", md5sum(PARAMS_PLAIN)),
)

# Action 0, feature 0x03 (aircraft), 1 prop, 1 engine, local ID 0x18 (24 -> AirTaxi A34-1000,
# engine 239), prop 0x06 (climates available) = 0x00 (disabled).
DISABLE_AIRTAXI_GRF = make_grf(
    b"NENG",
    b"Disable AirTaxi",
    b"Disables AirTaxi A34-1000",
    after=(b"\x00\x03\x01\x01\x18\x06\x00",),
)


# --- gui-newgrf-apply ---

APPLY_ERROR = make_grf(
    b"NAER",
    b"Error Report",
    b"Reports a fatal load error",
    after=(action_b(3, b"Reported test error"),),
)
APPLY_UPG_COMPAT_V1 = make_grf(
    b"NAU1",
    b"Upgradeable",
    b"Version one",
    info_nodes=(
        node_b(b"VRSN", dword(1)),
        node_b(b"MINV", dword(1)),
        node_b(b"BLTR", b"3"),
        node_b(b"NPAR", b"\x01"),
        node_c(
            b"PARA",
            Param(0, b"Keep me", b"Preserved on upgrade.", default=5).encode(),
        ),
    ),
)
APPLY_UPG_COMPAT_V2 = make_grf(
    b"NAU1",
    b"Upgradeable",
    b"Version two",
    info_nodes=(
        node_b(b"VRSN", dword(2)),
        node_b(b"MINV", dword(1)),
        node_b(b"BLTR", b"3"),
        node_b(b"NPAR", b"\x01"),
        node_c(
            b"PARA",
            Param(0, b"Keep me", b"Preserved on upgrade.", default=9).encode(),
        ),
    ),
)
APPLY_UPG_RESET_V1 = make_grf(
    b"NAU2",
    b"Breaking Upgrade",
    b"Old version",
    info_nodes=(
        node_b(b"VRSN", dword(1)),
        node_b(b"MINV", dword(1)),
        node_b(b"NPAR", b"\x01"),
        node_c(
            b"PARA",
            Param(0, b"Reset me", b"Reset on breaking upgrade.", default=3).encode(),
        ),
    ),
)
APPLY_UPG_RESET_V2 = make_grf(
    b"NAU2",
    b"Breaking Upgrade",
    b"New incompatible version",
    info_nodes=(
        node_b(b"VRSN", dword(2)),
        node_b(b"MINV", dword(2)),
        node_b(b"NPAR", b"\x01"),
        node_c(
            b"PARA",
            Param(0, b"Reset me", b"Reset on breaking upgrade.", default=7).encode(),
        ),
    ),
)
APPLY_COMPAT_V2 = make_grf(
    b"NACP",
    b"Compatible Match",
    b"Loaded in compatibility mode",
    info_nodes=(node_b(b"VRSN", dword(2)), node_b(b"MINV", dword(1))),
)
APPLY_EXTRA = make_grf(b"NAEX", b"Added Later", b"Added before applying changes")
APPLY_FILES: dict[str, str | bytes] = {
    "newgrf/err-grf.grf": APPLY_ERROR,
    "newgrf/upg-compat-v1.grf": APPLY_UPG_COMPAT_V1,
    "newgrf/upg-compat-v2.grf": APPLY_UPG_COMPAT_V2,
    "newgrf/upg-reset-v1.grf": APPLY_UPG_RESET_V1,
    "newgrf/upg-reset-v2.grf": APPLY_UPG_RESET_V2,
    "newgrf/compat-v2.grf": APPLY_COMPAT_V2,
    "newgrf/extra-add.grf": APPLY_EXTRA,
}
APPLY_ROWS = (
    savegame.NewGRFRow("err-grf.grf", b"NAER", md5sum(APPLY_ERROR)),
    savegame.NewGRFRow(
        "upg-compat-v1.grf",
        b"NAU1",
        md5sum(APPLY_UPG_COMPAT_V1),
        version=1,
        params=(42,),
        palette=0x10,  # GRFP_BLT_32BPP
    ),
    savegame.NewGRFRow(
        "upg-reset-v1.grf",
        b"NAU2",
        md5sum(APPLY_UPG_RESET_V1),
        version=1,
        params=(33,),
    ),
    savegame.NewGRFRow("compat-v1.grf", b"NACP", b"\x11" * 16, version=1),
)


# --- gui-newgrf-rescan ---

RESCAN_ALPHA = make_grf(b"NR01", b"Found Alpha", b"Found after the first scan")
RESCAN_BETA = make_grf(b"NR02", b"Found Beta", b"Also found after the first scan")
RESCAN_TAIL = make_grf(b"NRZZ", b"Zebra Tail", b"One extra file beyond 255")
RESCAN_PRESET_GRFS = {
    f"p{i:03}.grf": make_grf(b"P%03d" % i, b"Preset %03d" % i) for i in range(254)
}
RESCAN_FILES: dict[str, str | bytes] = {
    "newgrf/found-a/found-a.grf": RESCAN_ALPHA,
    "newgrf/found-a/readme.txt": (
        "Found Alpha readme\n\nStays open until the scan callback closes it.\n"
    ),
    "newgrf/found-b.grf": RESCAN_BETA,
    "newgrf/z-tail.grf": RESCAN_TAIL,
    "windows.cfg": "[textfile]\npref_width = 240\npref_height = 120\n",
    **{f"newgrf/{name}": data for name, data in RESCAN_PRESET_GRFS.items()},
}
RESCAN_ROWS = (
    savegame.NewGRFRow("found-a/found-a.grf", b"NR01", md5sum(RESCAN_ALPHA)),
    savegame.NewGRFRow("found-b.grf", b"NR02", md5sum(RESCAN_BETA)),
)
RESCAN_PRESET: dict[str, str] = {name: "" for name in RESCAN_PRESET_GRFS}


# --- gui-newgrf-right-to-left ---

RTL_WARN = make_grf(
    b"RLWN",
    b"Warning GRF",
    b"Shows a warning sign in the active list",
    after=(action_b(2, b"Reported RTL error"),),
)
RTL_PARAMS = make_grf(
    b"RLPR",
    b"RTL Parameters",
    b"Parameters from right to left",
    info_nodes=(
        node_b(b"NPAR", b"\x03"),
        node_c(
            b"PARA",
            Param(
                0,
                b"Switch",
                b"Boolean control in RTL.",
                param_type=1,
                default=0,
            ).encode(),
            Param(
                1,
                b"Choice",
                b"Dropdown control in RTL.",
                limits=(0, 2),
                default=1,
                values={0: b"First", 1: b"Second", 2: b"Third"},
            ).encode(),
            Param(
                2,
                b"Arrows",
                b"Arrow controls with min and max limits in RTL.",
                limits=(0, 3),
                default=2,
                values={0: b"Min", 3: b"Max"},
            ).encode(),
        ),
    ),
)
RTL_EXTRA = make_grf(b"RLEX", b"Available RTL", b"Stays in the available list")
RTL_FILES: dict[str, str | bytes] = {
    "newgrf/rtl-warn.grf": RTL_WARN,
    "newgrf/rtl-params.grf": RTL_PARAMS,
    "newgrf/rtl-extra.grf": RTL_EXTRA,
}
