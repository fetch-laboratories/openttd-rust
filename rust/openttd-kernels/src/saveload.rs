/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Save/load codec owner from `saveload.cpp`: codec state, read buffer and memory dumper
//! cursors, gamma/array-length encoding, member conversion and the traversals over
//! objects ([`object`]), list-like members ([`containers`]), table headers ([`header`])
//! and chunks ([`chunks`]), plus native save/load completion results.
//!
//! One process-wide [`Codec`] holds the state the original keeps in `_sl`, `_next_offs`,
//! `ReadBuffer` and `MemoryDumper`. Its [`OpenTTDRustSaveLoadCodec`] head has a C layout
//! that the native facade and chunk handlers access in place.
//! Saving to memory and loading run under the game-state mutex; the `ottd:savegame`
//! thread flushes and closes the dumper while the main thread holds `saveinprogress`
//! and touches no codec state, as in the original.
//!
//! Errors never unwind Rust frames. A Rust-detected corruption stores its message and
//! returns [`SL_STATUS_CORRUPT`]; the native facade then calls `SlErrorCorrupt`. An
//! exception of a native filter, chunk or object handler, or container or table
//! operation is caught by its named native frame, which keeps the exception and returns
//! failure; Rust returns [`SL_STATUS_NATIVE`] and the facade rethrows it.
//! `SlError` may reenter the codec through `SlNullPointers` from either point, so no
//! borrow of the codec is held across a native call.

#![allow(unsafe_code)]
// Casts reproduce the narrowing and sign conversions of `saveload.cpp`.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss
)]

use crate::base_station_base::{self, BaseStation, Station};
use crate::bitmath_func::{gb, has_bit};
use crate::debug::debug;
use crate::game_state::GameState;
use crate::services_assert::{native_assert, native_check};
use crate::string_type::{StringValidationSetting, StringValidationSettings};
use crate::strings_type::StringID;
use crate::town::record::TOWN_POOL;
use std::ffi::c_void;

pub(crate) mod ai_sl;
pub(crate) mod airport_sl;
pub(crate) mod animated_tile_sl;
pub(crate) mod autoreplace_sl;
pub(crate) mod cargomonitor_sl;
pub(crate) mod cargopacket_sl;
pub(crate) mod cheat_sl;
pub(crate) mod chunks;
pub(crate) mod company_sl;
pub(crate) mod containers;
pub(crate) mod depot_sl;
pub(crate) mod descriptor;
pub(crate) mod economy_sl;
pub(crate) mod engine_sl;
pub(crate) mod game_sl;
pub(crate) mod gamelog_sl;
pub(crate) mod goal_sl;
pub(crate) mod group_sl;
pub(crate) mod header;
pub(crate) mod industry_sl;
pub(crate) mod labelmaps_sl;
pub(crate) mod league_sl;
pub(crate) mod linkgraph_sl;
pub(crate) mod map_sl;
pub(crate) mod misc_sl;
pub(crate) mod newgrf_sl;
pub(crate) mod object;
pub(crate) mod object_sl;
pub(crate) mod oldloader;
pub(crate) mod oldloader_sl;
pub(crate) mod order_sl;
pub(crate) mod randomizer_sl;
pub(crate) mod signs_sl;
mod staged_texts;
pub(crate) mod station_sl;
pub(crate) mod storage_sl;
pub(crate) mod story_sl;
pub(crate) mod strings_sl;
mod struct_vector;
pub(crate) mod subsidy_sl;
#[cfg(test)]
pub(crate) mod test_codec;
pub(crate) mod town_sl;
pub(crate) mod vehicle_sl;
pub(crate) mod water_regions_sl;
pub(crate) mod waypoint_sl;

use chunks::{Chunk, ChunkHandler};
use descriptor::{CompatDescriptor, CompatTable, CompatView, Descriptor, Table, View};

/// `SaveOrLoadResult` in `saveload.h`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SaveOrLoadResult(u8);
impl SaveOrLoadResult {
    /// Completed successfully.
    pub(crate) const SL_OK: Self = Self(0);
    /// Error that was caught before internal structures were modified. Only tests name it:
    /// the native load leaves return it.
    #[cfg(test)]
    pub(crate) const SL_ERROR: Self = Self(1);
    /// Error that was caught in the middle of updating game state, need to clear it. (can
    /// only happen during load)
    pub(crate) const SL_REINIT: Self = Self(2);
}

/// `SavegameType` in `saveload.h`: types of save games.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SavegameType(u8);
crate::enum_type::impl_underlying!(SavegameType, u8);
impl SavegameType {
    /// TTD  savegame (can be detected incorrectly)
    pub(crate) const SGT_TTD: Self = Self(0);
    /// TTDP savegame ( -//- ) (data at NW border)
    pub(crate) const SGT_TTDP1: Self = Self(1);
    /// TTDP savegame in new format (data at SE border)
    pub(crate) const SGT_TTDP2: Self = Self(2);
    /// OTTD savegame
    pub(crate) const SGT_OTTD: Self = Self(3);
    /// TTO savegame
    pub(crate) const SGT_TTO: Self = Self(4);
    /// broken savegame (used internally)
    pub(crate) const SGT_INVALID: Self = Self(0xFF);
}

/// Save in chunks of 128 KiB (`MEMORY_CHUNK_SIZE` in `saveload.cpp`).
const MEMORY_CHUNK_SIZE: usize = 128 * 1024;

/// `SaveLoadAction` in `saveload.cpp`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SaveLoadAction(u8);
impl SaveLoadAction {
    /// Loading.
    const SLA_LOAD: Self = Self(0);
    /// Saving.
    const SLA_SAVE: Self = Self(1);
    /// Fixing pointers.
    const SLA_PTRS: Self = Self(2);
    /// Null all pointers (on loading error).
    const SLA_NULL: Self = Self(3);
    /// Partial loading into `_load_check_data`.
    const SLA_LOAD_CHECK: Self = Self(4);
}

/// `NeedLength` in `saveload.cpp`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct NeedLength(u8);
impl NeedLength {
    /// Not working in `NeedLength` mode.
    const NL_NONE: Self = Self(0);
    /// Writing length and data.
    const NL_WANTLENGTH: Self = Self(1);
    /// Need to calculate the length.
    const NL_CALCLENGTH: Self = Self(2);
}

/// `ChunkType` in `saveload.h`: the type of a chunk. `SaveLoadParams::block_mode` holds one
/// as a `uint8_t`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChunkType(u8);
impl ChunkType {
    const CH_RIFF: Self = Self(0);
    const CH_ARRAY: Self = Self(1);
    const CH_SPARSE_ARRAY: Self = Self(2);
    const CH_TABLE: Self = Self(3);
    const CH_SPARSE_TABLE: Self = Self(4);
    /// All `ChunkType` values have to be within this mask.
    const CH_TYPE_MASK: u8 = 0xf;
    /// Chunk is never saved.
    const CH_READONLY: Self = Self(0x10);

    /// `CH_TABLE` or `CH_SPARSE_TABLE`: a chunk whose data starts with a table header.
    fn is_table(self) -> bool {
        self == Self::CH_TABLE || self == Self::CH_SPARSE_TABLE
    }
}

/// `SaveLoadType` in `saveload.h`: type of data saved.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SaveLoadType(u8);
impl SaveLoadType {
    /// Save/load a variable.
    const SL_VAR: Self = Self(0);
    /// Save/load a reference.
    const SL_REF: Self = Self(1);
    /// Save/load a struct.
    const SL_STRUCT: Self = Self(2);
    /// Save/load a `std::string`.
    const SL_STDSTR: Self = Self(4);
    /// Save/load a fixed-size array of `SL_VAR` elements.
    const SL_ARR: Self = Self(5);
    /// Save/load a deque of `SL_VAR` elements.
    const SL_DEQUE: Self = Self(6);
    /// Save/load a vector of `SL_VAR` elements.
    const SL_VECTOR: Self = Self(7);
    /// Save/load a list of `SL_REF` elements.
    const SL_REFLIST: Self = Self(8);
    /// Save/load a list of structs.
    const SL_STRUCTLIST: Self = Self(9);
    /// Save (but not load) a byte.
    const SL_SAVEBYTE: Self = Self(10);
    /// Save null-bytes and load to nowhere.
    const SL_NULL: Self = Self(11);
    /// Save/load a vector of `SL_REF` elements.
    const SL_REFVECTOR: Self = Self(12);

    /// `SL_STRUCT` or `SL_STRUCTLIST`: an entry with a handler and a sub-table.
    fn is_struct(self) -> bool {
        self == Self::SL_STRUCT || self == Self::SL_STRUCTLIST
    }
}

/// `SaveLoadVersion` in `saveload.h`, with the versions the codec and `AfterLoadGame` test.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct SaveLoadVersion(u16);
crate::enum_type::impl_underlying!(SaveLoadVersion, u16; to_underlying);
impl SaveLoadVersion {
    /// First savegame version.
    const SL_MIN_VERSION: Self = Self(0);
    /// 1.0 0.1.x, 0.2.x
    pub(crate) const SLV_1: Self = Self(1);
    /// 2.0         0.3.0
    pub(crate) const SLV_2: Self = Self(2);
    /// 3.x         lost
    pub(crate) const SLV_3: Self = Self(3);
    /// 4.0     1
    /// 4.1   122 0.3.3, 0.3.4
    /// 4.2  1222 0.3.5
    /// 4.3  1417
    /// 4.4  1426
    pub(crate) const SLV_4: Self = Self(4);
    /// 5.0  1429
    /// 5.1  1440
    /// 5.2  1525 0.3.6
    const SLV_5: Self = Self(5);
    /// 6.0  1721
    /// 6.1  1768
    pub(crate) const SLV_6: Self = Self(6);
    /// 7.0  1770
    const SLV_7: Self = Self(7);
    /// 8.0  1786
    const SLV_8: Self = Self(8);
    /// 9.0  1909
    pub(crate) const SLV_9: Self = Self(9);
    /// 10.0  2030
    const SLV_10: Self = Self(10);
    /// 11.0  2033
    /// 11.1  2041
    pub(crate) const SLV_11: Self = Self(11);
    /// 12.1  2046
    const SLV_12: Self = Self(12);
    /// 13.1 2080 0.4.0, 0.4.0.1
    const SLV_13: Self = Self(13);
    /// 14.0  2441
    const SLV_14: Self = Self(14);
    /// 15.0 2499
    pub(crate) const SLV_15: Self = Self(15);
    /// 16.0 2817
    /// 16.1 3155
    pub(crate) const SLV_16: Self = Self(16);
    /// 17.0  3212
    /// 17.1  3218
    pub(crate) const SLV_17: Self = Self(17);
    /// 19 3396
    const SLV_19: Self = Self(19);
    /// 20    3403
    const SLV_20: Self = Self(20);
    /// 21 3472 0.4.x
    pub(crate) const SLV_21: Self = Self(21);
    /// 22    3726
    pub(crate) const SLV_22: Self = Self(22);
    /// 24 4150
    pub(crate) const SLV_24: Self = Self(24);
    /// 25    4259
    pub(crate) const SLV_25: Self = Self(25);
    /// 26    4466
    pub(crate) const SLV_26: Self = Self(26);
    /// 27    4757
    const SLV_27: Self = Self(27);
    /// 31    5999
    pub(crate) const SLV_31: Self = Self(31);
    /// 32 6001
    pub(crate) const SLV_32: Self = Self(32);
    /// 34 6455
    pub(crate) const SLV_34: Self = Self(34);
    /// 35    6602
    const SLV_35: Self = Self(35);
    /// 36    6624
    pub(crate) const SLV_36: Self = Self(36);
    /// 37    7182
    const SLV_37: Self = Self(37);
    /// 38 7195
    pub(crate) const SLV_38: Self = Self(38);
    /// 40    7326
    const SLV_40: Self = Self(40);
    /// 42    7573
    pub(crate) const SLV_42: Self = Self(42);
    /// 43 7642
    pub(crate) const SLV_43: Self = Self(43);
    /// 44    8144
    const SLV_44: Self = Self(44);
    /// 45    8501
    pub(crate) const SLV_45: Self = Self(45);
    /// 46    8705
    pub(crate) const SLV_46: Self = Self(46);
    /// 48 8935
    pub(crate) const SLV_48: Self = Self(48);
    /// 49 8969
    pub(crate) const SLV_49: Self = Self(49);
    /// 50 8973
    pub(crate) const SLV_50: Self = Self(50);
    /// 51    8978
    const SLV_51: Self = Self(51);
    /// 52 9066
    pub(crate) const SLV_52: Self = Self(52);
    /// 53 9316
    pub(crate) const SLV_53: Self = Self(53);
    /// 54   9613
    const SLV_54: Self = Self(54);
    /// 55    9638
    const SLV_55: Self = Self(55);
    /// 56   9667
    pub(crate) const SLV_56: Self = Self(56);
    /// 57    9691
    pub(crate) const SLV_57: Self = Self(57);
    /// 58    9762
    pub(crate) const SLV_58: Self = Self(58);
    /// 59    9779
    pub(crate) const SLV_59: Self = Self(59);
    /// 60    9874
    const SLV_60: Self = Self(60);
    /// 61    9892
    pub(crate) const SLV_61: Self = Self(61);
    /// 62 9905
    pub(crate) const SLV_62: Self = Self(62);
    /// 63 9956
    const SLV_63: Self = Self(63);
    /// 64 10006
    pub(crate) const SLV_64: Self = Self(64);
    /// 65   10210
    const SLV_65: Self = Self(65);
    /// 66   10211
    const SLV_66: Self = Self(66);
    /// 67   10236
    const SLV_67: Self = Self(67);
    /// 68   10266
    const SLV_68: Self = Self(68);
    /// 69   10319
    pub(crate) const SLV_69: Self = Self(69);
    /// 70   10541
    pub(crate) const SLV_70: Self = Self(70);
    /// 71   10567
    const SLV_71: Self = Self(71);
    /// 72 10601
    pub(crate) const SLV_72: Self = Self(72);
    /// 73   10903
    const SLV_73: Self = Self(73);
    /// 74 11030
    pub(crate) const SLV_74: Self = Self(74);
    /// 76   11139
    pub(crate) const SLV_76: Self = Self(76);
    /// 78   11176
    pub(crate) const SLV_78: Self = Self(78);
    /// 80   11228
    const SLV_80: Self = Self(80);
    /// 81 11244
    pub(crate) const SLV_81: Self = Self(81);
    /// 82   11410
    pub(crate) const SLV_82: Self = Self(82);
    /// 83   11589
    pub(crate) const SLV_83: Self = Self(83);
    /// 84   11822
    pub(crate) const SLV_84: Self = Self(84);
    /// 85 11874
    const SLV_85: Self = Self(85);
    /// 86 12042
    pub(crate) const SLV_86: Self = Self(86);
    /// 87 12129
    pub(crate) const SLV_87: Self = Self(87);
    /// 88   12134
    pub(crate) const SLV_88: Self = Self(88);
    /// 89   12160
    const SLV_89: Self = Self(89);
    /// 90 12293
    pub(crate) const SLV_90: Self = Self(90);
    /// 91 12347
    pub(crate) const SLV_91: Self = Self(91);
    /// 92   12381   0.6.x
    const SLV_92: Self = Self(92);
    /// 93 12648
    pub(crate) const SLV_93: Self = Self(93);
    /// 94 12816
    pub(crate) const SLV_94: Self = Self(94);
    /// 95 12924
    pub(crate) const SLV_95: Self = Self(95);
    /// 96 13226
    pub(crate) const SLV_96: Self = Self(96);
    /// 98 13375
    pub(crate) const SLV_98: Self = Self(98);
    /// 99 13838
    pub(crate) const SLV_99: Self = Self(99);
    /// 100   13952
    pub(crate) const SLV_100: Self = Self(100);
    /// 101   14233
    pub(crate) const SLV_101: Self = Self(101);
    /// 102   14332
    const SLV_102: Self = Self(102);
    /// 103   14598
    pub(crate) const SLV_103: Self = Self(103);
    /// 104   14735
    pub(crate) const SLV_104: Self = Self(104);
    /// 105   14803
    const SLV_105: Self = Self(105);
    /// 106 14919
    pub(crate) const SLV_106: Self = Self(106);
    /// 107 15027
    const SLV_107: Self = Self(107);
    /// 108   15045
    const SLV_108: Self = Self(108);
    /// 109   15075
    const SLV_109: Self = Self(109);
    /// 111 15190
    pub(crate) const SLV_111: Self = Self(111);
    /// 112 15290
    pub(crate) const SLV_112: Self = Self(112);
    /// 113   15340
    pub(crate) const SLV_113: Self = Self(113);
    /// 114 15601
    pub(crate) const SLV_114: Self = Self(114);
    /// 117 16037
    pub(crate) const SLV_117: Self = Self(117);
    /// 119 16242
    pub(crate) const SLV_119: Self = Self(119);
    /// 120   16439
    pub(crate) const SLV_120: Self = Self(120);
    /// 121   16694
    pub(crate) const SLV_121: Self = Self(121);
    /// 122   16855
    pub(crate) const SLV_122: Self = Self(122);
    /// 123   16909
    pub(crate) const SLV_123: Self = Self(123);
    /// 124   16993
    pub(crate) const SLV_124: Self = Self(124);
    /// 125   17113
    pub(crate) const SLV_125: Self = Self(125);
    /// 126   17433
    pub(crate) const SLV_126: Self = Self(126);
    /// 127   17439
    pub(crate) const SLV_127: Self = Self(127);
    /// 128 18281
    pub(crate) const SLV_128: Self = Self(128);
    /// 129   18292
    const SLV_129: Self = Self(129);
    /// 131   18481
    pub(crate) const SLV_131: Self = Self(131);
    /// 133 18674
    pub(crate) const SLV_133: Self = Self(133);
    /// 134 18703
    pub(crate) const SLV_134: Self = Self(134);
    /// 135 18719
    pub(crate) const SLV_135: Self = Self(135);
    /// 136   18764
    pub(crate) const SLV_136: Self = Self(136);
    /// 137 18912
    pub(crate) const SLV_137: Self = Self(137);
    /// 138 18942 1.0.x
    pub(crate) const SLV_138: Self = Self(138);
    /// 139   19346
    pub(crate) const SLV_139: Self = Self(139);
    /// 140   19382
    pub(crate) const SLV_140: Self = Self(140);
    /// 141   19799
    pub(crate) const SLV_141: Self = Self(141);
    /// 142   20003
    pub(crate) const SLV_142: Self = Self(142);
    /// 143 20048
    pub(crate) const SLV_143: Self = Self(143);
    /// 144   20334
    pub(crate) const SLV_144: Self = Self(144);
    /// 145   20376
    pub(crate) const SLV_145: Self = Self(145);
    /// 146 20446
    pub(crate) const SLV_146: Self = Self(146);
    /// 147 20621
    pub(crate) const SLV_147: Self = Self(147);
    /// 148   20659
    pub(crate) const SLV_148: Self = Self(148);
    /// 149 20832
    pub(crate) const SLV_149: Self = Self(149);
    /// 150   20857
    const SLV_150: Self = Self(150);
    /// 151   20918
    const SLV_151: Self = Self(151);
    /// 152   21171
    pub(crate) const SLV_152: Self = Self(152);
    /// 153 21263
    pub(crate) const SLV_153: Self = Self(153);
    /// 155   21453
    const SLV_155: Self = Self(155);
    /// 156 21728
    pub(crate) const SLV_156: Self = Self(156);
    /// 157   21862
    const SLV_157: Self = Self(157);
    /// 158   21933
    pub(crate) const SLV_158: Self = Self(158);
    /// 159 21962
    pub(crate) const SLV_159: Self = Self(159);
    /// 160   21974   1.1.x
    pub(crate) const SLV_160: Self = Self(160);
    /// 161   22567
    pub(crate) const SLV_161: Self = Self(161);
    /// 162   22713
    const SLV_162: Self = Self(162);
    /// 164   23290
    pub(crate) const SLV_164: Self = Self(164);
    /// 165   23304
    pub(crate) const SLV_165: Self = Self(165);
    /// 166   23415
    pub(crate) const SLV_166: Self = Self(166);
    /// 167   23504
    const SLV_167: Self = Self(167);
    /// 168   23637
    const SLV_168: Self = Self(168);
    /// 169  23816
    const SLV_169: Self = Self(169);
    /// 170 23826
    const SLV_170: Self = Self(170);
    /// 171   23835
    const SLV_171: Self = Self(171);
    /// 172   23947
    pub(crate) const SLV_172: Self = Self(172);
    /// 174   23973   1.2.x
    const SLV_174: Self = Self(174);
    /// 175   24136
    pub(crate) const SLV_175: Self = Self(175);
    /// 176   24446
    const SLV_176: Self = Self(176);
    /// 177 24619
    pub(crate) const SLV_177: Self = Self(177);
    /// 179   24810
    const SLV_179: Self = Self(179);
    /// 180   24998   1.3.x
    const SLV_180: Self = Self(180);
    /// 181   25012
    const SLV_181: Self = Self(181);
    /// 182   25115 FS#5492, r25259, r25296 Goal status
    pub(crate) const SLV_182: Self = Self(182);
    /// 183   25363 Cargodist
    pub(crate) const SLV_183: Self = Self(183);
    /// 184 25508 Unit localisation split
    pub(crate) const SLV_184: Self = Self(184);
    /// 185   25620 Storybooks
    pub(crate) const SLV_185: Self = Self(185);
    /// 186   25833 Objects storage
    pub(crate) const SLV_186: Self = Self(186);
    /// 187   25899 Linkgraph - restricted flows
    const SLV_187: Self = Self(187);
    /// 188 26169 v1.4 FS#5831 Unify RV travel time
    pub(crate) const SLV_188: Self = Self(188);
    /// 189   26450 Hierarchical vehicle subgroups
    const SLV_189: Self = Self(189);
    /// 190 26547 Separate order travel and wait times
    pub(crate) const SLV_190: Self = Self(190);
    /// 191   26636 FS#6026 Fix disaster vehicle storage (No bump)
    const SLV_191: Self = Self(191);
    /// 192   26700 FS#6066 Fix saving of order backups
    pub(crate) const SLV_192: Self = Self(192);
    /// 193   26802
    const SLV_193: Self = Self(193);
    /// 194   26881 v1.5
    pub(crate) const SLV_194: Self = Self(194);
    /// 197   27978 v1.8
    const SLV_197: Self = Self(197);
    /// 198 PR#6763 Switch town growth rate and counter to actual game ticks
    pub(crate) const SLV_198: Self = Self(198);
    /// 199  PR#6802 Extend cargotypes to 64
    const SLV_EXTEND_CARGOTYPES: Self = Self(199);
    /// 200 PR#6805 Extend railtypes to 64, adding `uint16_t` to map array.
    pub(crate) const SLV_EXTEND_RAILTYPES: Self = Self(200);
    /// 201  PR#6885 Extend `NewGRF` persistent storages.
    const SLV_EXTEND_PERSISTENT_STORAGE: Self = Self(201);
    /// 202  PR#6867 Increase industry cargo slots to 16 in, 16 out
    pub(crate) const SLV_EXTEND_INDUSTRY_CARGO_SLOTS: Self = Self(202);
    /// 203  PR#7072 Add path cache for ships
    const SLV_SHIP_PATH_CACHE: Self = Self(203);
    /// 204  PR#7065 Add extra rotation stages for ships.
    const SLV_SHIP_ROTATION: Self = Self(204);
    /// 205  PR#7108 Livery storage change and group liveries.
    const SLV_GROUP_LIVERIES: Self = Self(205);
    /// 206 PR#7150 Ship/lock movement changes.
    pub(crate) const SLV_SHIPS_STOP_IN_LOCKS: Self = Self(206);
    /// 207  PR#7175 v1.9  Cargo monitor data packing fix to support 64 cargotypes.
    const SLV_FIX_CARGO_MONITOR: Self = Self(207);
    /// 208 PR#6965 New algorithms for town building cargo generation.
    pub(crate) const SLV_TOWN_CARGOGEN: Self = Self(208);
    /// 210  PR#7234 Company stations can serve industries with attached neutral stations.
    pub(crate) const SLV_SERVE_NEUTRAL_INDUSTRIES: Self = Self(210);
    /// 211  PR#7261 Add path cache for road vehicles.
    const SLV_ROADVEH_PATH_CACHE: Self = Self(211);
    /// 213 PR#7405 `WaterClass` update for tree tiles.
    pub(crate) const SLV_TREES_WATER_CLASS: Self = Self(213);
    /// 214 PR#6811 `NewGRF` road types.
    pub(crate) const SLV_ROAD_TYPES: Self = Self(214);
    /// 216  PR#7380 Multiple docks per station.
    pub(crate) const SLV_MULTITILE_DOCKS: Self = Self(216);
    /// 218 PR#7747 v1.10 Configurable ending year.
    pub(crate) const SLV_ENDING_YEAR: Self = Self(218);
    /// 219  PR#8258 Remove town cargo acceptance and production caches.
    const SLV_REMOVE_TOWN_CARGO_CACHE: Self = Self(219);
    /// 287  PR#7912 and PR#8115 GS industry control.
    pub(crate) const SLV_GS_INDUSTRY_CONTROL: Self = Self(287);
    /// 288  PR#8591 Desync safe motion counter
    const SLV_VEH_MOTION_COUNTER: Self = Self(288);
    /// 289  PR#8576 v1.11.0-RC1  Additional GS text for industries.
    const SLV_INDUSTRY_TEXT: Self = Self(289);
    /// 291 PR#7441 Per-group wagon removal flag.
    pub(crate) const SLV_GROUP_REPLACE_WAGON_REMOVAL: Self = Self(291);
    /// 292  PR#9081 Configurable subsidy duration.
    const SLV_CUSTOM_SUBSIDY_DURATION: Self = Self(292);
    /// 293  PR#9374 Consistency in list length with `SL_STRUCT` / `SL_STRUCTLIST` /
    /// `SL_DEQUE` / `SL_REFLIST`.
    const SLV_SAVELOAD_LIST_LENGTH: Self = Self(293);
    /// 294  PR#9375 Changed many `CH_RIFF` chunks to `CH_ARRAY` chunks.
    const SLV_RIFF_TO_ARRAY: Self = Self(294);
    /// 295  PR#9322 Introduction of `CH_TABLE` and `CH_SPARSE_TABLE`.
    pub(crate) const SLV_TABLE_CHUNKS: Self = Self(295);
    /// 296  PR#9415 `SQInteger` is 64bit but was saved as 32bit.
    pub(crate) const SLV_SCRIPT_INT64: Self = Self(296);
    /// 297  PR#9457 v12.0-RC1  Store travel time in the linkgraph.
    const SLV_LINKGRAPH_TRAVEL_TIME: Self = Self(297);
    /// 299 PR#9594 v12.0 Fixing issue with docking tiles overlapping objects.
    pub(crate) const SLV_REPAIR_OBJECT_DOCKING_TILES: Self = Self(299);
    /// 300  PR#10035 Make tick counter 64bit to avoid wrapping.
    const SLV_U64_TICK_COUNTER: Self = Self(300);
    /// 301  PR#9693 Store tick of last loading for vehicles.
    pub(crate) const SLV_LAST_LOADING_TICK: Self = Self(301);
    /// 302 PR#9931 v13.0 Multi-track level crossings.
    pub(crate) const SLV_MULTITRACK_LEVEL_CROSSINGS: Self = Self(302);
    /// 303  PR#10144 `NewGRF` road stops.
    const SLV_NEWGRF_ROAD_STOPS: Self = Self(303);
    /// 304  PR#10314 Explicitly store link graph edges destination, PR#10471 `int64_t` instead
    /// of `uint64_t` league rating
    const SLV_LINKGRAPH_EDGES: Self = Self(304);
    /// 305 PR#10594 Separation of land and nautical velocity (knots!)
    pub(crate) const SLV_VELOCITY_NAUTICAL: Self = Self(305);
    /// 306 PR#10570 Conversion from an inconsistent partial Z calculation for slopes, to one that is (more) consistent.
    pub(crate) const SLV_CONSISTENT_PARTIAL_Z: Self = Self(306);
    /// 307  PR#10596 Track cargo age for a longer period.
    const SLV_MORE_CARGO_AGE: Self = Self(307);
    /// 308 PR#10610 Store linkgraph update intervals in seconds instead of days.
    pub(crate) const SLV_LINKGRAPH_SECONDS: Self = Self(308);
    /// 309  PR#10653 Removal of individual AI start dates and added a generic one.
    pub(crate) const SLV_AI_START_DATE: Self = Self(309);
    /// 310  PR#10701 Extend vehicle random bits.
    const SLV_EXTEND_VEHICLE_RANDOM: Self = Self(310);
    /// 311  PR#10672 Extend entity mapping range.
    const SLV_EXTEND_ENTITY_MAPPING: Self = Self(311);
    /// 312  PR#10798 Explicit storage of disaster vehicle state.
    const SLV_DISASTER_VEH_STATE: Self = Self(312);
    /// 313  PR#10719 Add an unique ID to every savegame (used to deduplicate surveys).
    pub(crate) const SLV_SAVEGAME_ID: Self = Self(313);
    /// 314  PR#10801 Use `std::string` in gamelog.
    const SLV_STRING_GAMELOG: Self = Self(314);
    /// 315  PR#10853 Industry accepts/produced data reorganised.
    const SLV_INDUSTRY_CARGO_REORGANISE: Self = Self(315);
    /// 316  PR#11112 Rename days in transit to (cargo) periods in transit.
    const SLV_PERIODS_IN_TRANSIT_RENAME: Self = Self(316);
    /// 317  PR#11124 Added stable `date_of_last_service` to avoid `NewGRF` trouble.
    pub(crate) const SLV_NEWGRF_LAST_SERVICE: Self = Self(317);
    /// 318  PR#11276 Remove `loaded_at_xy` variable from `CargoPacket`.
    const SLV_REMOVE_LOADED_AT_XY: Self = Self(318);
    /// 319  PR#11283 `CargoPacket` now tracks how far it travelled inside a vehicle.
    const SLV_CARGO_TRAVELLED: Self = Self(319);
    /// 320  PR#11346 Add cheat to fix station ratings at 100%.
    const SLV_STATION_RATING_CHEAT: Self = Self(320);
    /// 321  PR#11468 Convert timetable start from a date to ticks.
    const SLV_TIMETABLE_START_TICKS: Self = Self(321);
    /// 322  PR#11557 Fix for missing convert timetable start from a date to ticks.
    const SLV_TIMETABLE_START_TICKS_FIX: Self = Self(322);
    /// 323  PR#11435 Convert timetable current order time to ticks.
    const SLV_TIMETABLE_TICKS_TYPE: Self = Self(323);
    /// 326  PR#10700 Split calendar and economy timers and dates.
    pub(crate) const SLV_ECONOMY_DATE: Self = Self(326);
    /// 327 PR#11341 Mode to display economy measurements in wallclock units.
    pub(crate) const SLV_ECONOMY_MODE_TIMEKEEPING_UNITS: Self = Self(327);
    /// 328  PR#11428 Add `sub_date_fract` to measure calendar days.
    pub(crate) const SLV_CALENDAR_SUB_DATE_FRACT: Self = Self(328);
    /// 329 PR#10734 Start using Vehicle's acceleration field for ships too.
    pub(crate) const SLV_SHIP_ACCELERATION: Self = Self(329);
    /// 330 PR#11224 Separate max loan for each company.
    pub(crate) const SLV_MAX_LOAN_FOR_COMPANY: Self = Self(330);
    /// 331  PR#11945 Allow unbunching shared order vehicles at a depot.
    pub(crate) const SLV_DEPOT_UNBUNCHING: Self = Self(331);
    /// 332  PR#12003 Config of running AI is stored inside Company.
    const SLV_AI_LOCAL_CONFIG: Self = Self(332);
    /// 333 PR#12063 v14.0-RC1 Save script randomizers.
    pub(crate) const SLV_SCRIPT_RANDOMIZER: Self = Self(333);
    /// 334  PR#12141 v14.0 Add vehicle age in economy year, for profit stats minimum age
    pub(crate) const SLV_VEHICLE_ECONOMY_AGE: Self = Self(334);
    /// 335 PR#12337 Saving of list of client keys that are allowed to join this company.
    const SLV_COMPANY_ALLOW_LIST: Self = Self(335);
    /// 336  PR#12297 Add per-company group numbers.
    pub(crate) const SLV_GROUP_NUMBERS: Self = Self(336);
    /// 337 PR#12572 Increase size of `StationType` field in map array
    pub(crate) const SLV_INCREASE_STATION_TYPE_FIELD_SIZE: Self = Self(337);
    /// 338  PR#12572 Road waypoints
    const SLV_ROAD_WAYPOINTS: Self = Self(338);
    /// 340  PR#12883 Move storage of road stop tile data, also save for road waypoints.
    const SLV_ROAD_STOP_TILE_DATA: Self = Self(340);
    /// 341 PR#12908 Fixed savegame format for saving of list of client keys that are allowed to join this company.
    const SLV_COMPANY_ALLOW_LIST_V2: Self = Self(341);
    /// 342 PR#13030 Simplify water tile type.
    pub(crate) const SLV_WATER_TILE_TYPE: Self = Self(342);
    /// 343  PR#10541 Industry production history.
    const SLV_PRODUCTION_HISTORY: Self = Self(343);
    /// 345 PR#13013 Store water tile non-flooding state.
    pub(crate) const SLV_NONFLOODING_WATER_TILES: Self = Self(345);
    /// 346  PR#12345 Vehicle path cache format changed.
    const SLV_PATH_CACHE_FORMAT: Self = Self(346);
    /// 347 PR#13082 Animated tile state saved for improved performance.
    pub(crate) const SLV_ANIMATED_TILE_STATE_IN_MAP: Self = Self(347);
    /// 348 PR#12288 Increase house limit to 4096.
    pub(crate) const SLV_INCREASE_HOUSE_LIMIT: Self = Self(348);
    /// 349 PR#13448 Fix savegame storage for company inaugurated year in wallclock mode.
    pub(crate) const SLV_COMPANY_INAUGURATED_PERIOD_V2: Self = Self(349);
    /// 350  PR#13499 Encoded String format changed.
    const SLV_ENCODED_STRING_FORMAT: Self = Self(350);
    /// 351 PR#13270 Houses individually placed by players can be protected from town/AI removal.
    pub(crate) const SLV_PROTECT_PLACED_HOUSES: Self = Self(351);
    /// 352 PR#13556 Scripts are allowed to save instances.
    pub(crate) const SLV_SCRIPT_SAVE_INSTANCES: Self = Self(352);
    /// 353  PR#14049 Fix encoding of negative parameters.
    const SLV_FIX_SCC_ENCODED_NEGATIVE: Self = Self(353);
    /// 354  PR#13948 Orders stored in `OrderList`, pool removed.
    const SLV_ORDERS_OWNED_BY_ORDERLIST: Self = Self(354);
    /// 355 PR#14319 Addition of face styles, replacing gender and ethnicity.
    pub(crate) const SLV_FACE_STYLES: Self = Self(355);
    /// 356  PR#14416 Store number of valid history records for industries.
    const SLV_INDUSTRY_NUM_VALID_HISTORY: Self = Self(356);
    /// 357  PR#14321 Add per-industry history of cargo delivered and waiting.
    const SLV_INDUSTRY_ACCEPTED_HISTORY: Self = Self(357);
    /// 358  PR#14461 Town supply history.
    const SLV_TOWN_SUPPLY_HISTORY: Self = Self(358);
    /// 362  PR#14357 Train engines can have multiple railtypes.
    const SLV_ENGINE_MULTI_RAILTYPE: Self = Self(362);
    /// Current savegame version of `OpenTTD`: `SAVEGAME_VERSION` in `saveload.cpp`, one below
    /// `SL_MAX_VERSION` (363).
    pub(crate) const SAVEGAME_VERSION: Self = Self(362);
    /// Highest possible saveload version.
    const SL_MAX_VERSION: Self = Self(363);
}

/// `SLRefType` in `saveload.h`. `SlSaveLoadRef` narrows its `VarType` to this byte.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SLRefType(u8);
impl SLRefType {
    /// Load/save a reference to a vehicle.
    const REF_VEHICLE: Self = Self(1);
    /// Load/save a reference to a station.
    const REF_STATION: Self = Self(2);
    /// Load/save a reference to a town.
    const REF_TOWN: Self = Self(3);
    /// Load/save an old-style reference to a vehicle (for pre-4.4 savegames).
    const REF_VEHICLE_OLD: Self = Self(4);
    /// Load/save a reference to a bus/truck stop.
    const REF_ROADSTOPS: Self = Self(5);
    /// Load/save a reference to an engine renewal (autoreplace).
    const REF_ENGINE_RENEWS: Self = Self(6);
    /// Load/save a reference to a cargo packet.
    const REF_CARGO_PACKET: Self = Self(7);
    /// Load/save a reference to an orderlist.
    const REF_ORDERLIST: Self = Self(8);
    /// Load/save a reference to a persistent storage.
    const REF_STORAGE: Self = Self(9);
    /// Load/save a reference to a link graph.
    const REF_LINK_GRAPH: Self = Self(10);
    /// Load/save a reference to a link graph job.
    const REF_LINK_GRAPH_JOB: Self = Self(11);
}

/// `VarTypes` in `saveload.h`: the general bitmasked magic type that tells us certain
/// characteristics about the variable it refers to. `SLE_FILE_*` gives the size (type) as
/// it would be in the savegame and `SLE_VAR_*` the size (type) as it is in memory during
/// runtime. These are the first 8 bits (0-3 `SLE_FILE`, 4-7 `SLE_VAR`). Bits 8-15 are
/// reserved for various flags.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct VarTypes(u16);
impl VarTypes {
    /* 4 bits allocated a maximum of 16 types for NumberType.
     * NOTE: the SLE_FILE_NNN values are stored in the savegame! */
    /// Used to mark end-of-header in tables.
    const SLE_FILE_END: Self = Self(0);
    const SLE_FILE_I8: Self = Self(1);
    const SLE_FILE_U8: Self = Self(2);
    const SLE_FILE_I16: Self = Self(3);
    const SLE_FILE_U16: Self = Self(4);
    pub(crate) const SLE_FILE_I32: Self = Self(5);
    const SLE_FILE_U32: Self = Self(6);
    const SLE_FILE_I64: Self = Self(7);
    const SLE_FILE_U64: Self = Self(8);
    /// `StringID` offset into strings-array.
    const SLE_FILE_STRINGID: Self = Self(9);
    const SLE_FILE_STRING: Self = Self(10);
    const SLE_FILE_STRUCT: Self = Self(11);
    /* 4 more possible file-primitives */

    /// Mask to get the file-type (and not any flags).
    const SLE_FILE_TYPE_MASK: Self = Self(0xf);
    /// Bit stored in savegame to indicate field has a length field for each entry.
    const SLE_FILE_HAS_LENGTH_FIELD: Self = Self(1 << 4);

    /* 4 bits allocated a maximum of 16 types for NumberType */
    const SLE_VAR_BL: Self = Self(0 << 4);
    const SLE_VAR_I8: Self = Self(1 << 4);
    const SLE_VAR_U8: Self = Self(2 << 4);
    const SLE_VAR_I16: Self = Self(3 << 4);
    const SLE_VAR_U16: Self = Self(4 << 4);
    const SLE_VAR_I32: Self = Self(5 << 4);
    const SLE_VAR_U32: Self = Self(6 << 4);
    pub(crate) const SLE_VAR_I64: Self = Self(7 << 4);
    const SLE_VAR_U64: Self = Self(8 << 4);
    /// Useful to write zeros in savegame.
    const SLE_VAR_NULL: Self = Self(9 << 4);
    /// String pointer.
    const SLE_VAR_STR: Self = Self(12 << 4);
    /// String pointer enclosed in quotes.
    const SLE_VAR_STRQ: Self = Self(13 << 4);
    /// Old custom name to be converted to a string pointer.
    const SLE_VAR_NAME: Self = Self(14 << 4);

    /* Default combinations of variables. As savegames change, so can variables and thus
     * it is possible that the saved value and internal size do not match and you need to
     * specify custom combo. The defaults are listed here. */
    const SLE_BOOL: Self = Self::SLE_FILE_I8.or(Self::SLE_VAR_BL);
    /// `SLE_VAR_CHAR`: a `char`, `SLE_VAR_I8`.
    const SLE_VAR_CHAR: Self = Self::SLE_VAR_I8;
    /// `SLE_CHAR`.
    pub(crate) const SLE_CHAR: Self = Self::SLE_FILE_I8.or(Self::SLE_VAR_CHAR);
    const SLE_INT8: Self = Self::SLE_FILE_I8.or(Self::SLE_VAR_I8);
    pub(crate) const SLE_UINT8: Self = Self::SLE_FILE_U8.or(Self::SLE_VAR_U8);
    const SLE_INT16: Self = Self::SLE_FILE_I16.or(Self::SLE_VAR_I16);
    const SLE_UINT16: Self = Self::SLE_FILE_U16.or(Self::SLE_VAR_U16);
    const SLE_INT32: Self = Self::SLE_FILE_I32.or(Self::SLE_VAR_I32);
    const SLE_UINT32: Self = Self::SLE_FILE_U32.or(Self::SLE_VAR_U32);
    pub(crate) const SLE_INT64: Self = Self::SLE_FILE_I64.or(Self::SLE_VAR_I64);
    const SLE_UINT64: Self = Self::SLE_FILE_U64.or(Self::SLE_VAR_U64);
    const SLE_STRINGID: Self = Self::SLE_FILE_STRINGID.or(Self::SLE_VAR_U32);
    const SLE_STRING: Self = Self::SLE_FILE_STRING.or(Self::SLE_VAR_STR);

    /* Shortcut values */
    const SLE_STR: Self = Self::SLE_STRING;

    /* 8 bits allocated for a maximum of 8 flags.
     * Flags directing saving/loading of a variable */
    /// Allow control codes in the strings.
    const SLF_ALLOW_CONTROL: Self = Self(1 << 8);
    /// Allow new lines in the strings.
    const SLF_ALLOW_NEWLINE: Self = Self(1 << 9);
    /// Replace tabs, cr and lf in the string with spaces.
    const SLF_REPLACE_TABCRLF: Self = Self(1 << 10);

    /// The enum's `|`, as the original's combinations and `conv` comparisons use it.
    pub(crate) const fn or(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

/// `VarType` in `saveload.h`: a `VarTypes` combination widened to `uint32_t`.
pub(crate) type VarType = u32;

impl From<VarTypes> for VarType {
    /// The enum's implicit conversion where the original compares or masks a `VarType`.
    fn from(value: VarTypes) -> Self {
        Self::from(value.0)
    }
}

/// `GetVarMemType`: the `SLE_VAR_*` part of a variable-type description.
const fn mem_type(conv: VarType) -> VarTypes {
    // The result fits the enum's `uint16_t`.
    VarTypes((gb(conv, 4, 4) << 4) as u16)
}

/// `GetVarFileType`: the `SLE_FILE_*` part of a variable-type description.
const fn file_type(conv: VarType) -> VarTypes {
    // The result fits the enum's `uint16_t`.
    VarTypes(gb(conv, 0, 4) as u16)
}

/// Result of a codec entry that can fail.
pub type OpenTTDRustSaveLoadStatus = u8;
pub(crate) const SL_STATUS_OK: OpenTTDRustSaveLoadStatus = 0;
/// The codec found a corrupt savegame; the message is in the codec's error slot.
pub(crate) const SL_STATUS_CORRUPT: OpenTTDRustSaveLoadStatus = 1;
/// A native frame caught an exception and keeps it for the facade to rethrow.
pub(crate) const SL_STATUS_NATIVE: OpenTTDRustSaveLoadStatus = 2;

pub(crate) type Status = Result<(), OpenTTDRustSaveLoadStatus>;

/// Codec state shared in place with native code.
#[repr(C)]
pub struct OpenTTDRustSaveLoadCodec {
    /// `ReadBuffer::bufp`.
    pub read_cursor: *mut u8,
    /// `ReadBuffer::bufe`.
    pub read_end: *mut u8,
    /// `MemoryDumper::buf`.
    pub write_cursor: *mut u8,
    /// `MemoryDumper::bufe`.
    pub write_end: *mut u8,
    /// `_sl.obj_len`: the length of the current object we are busy with.
    pub obj_len: usize,
    /// `_next_offs`.
    pub next_offs: usize,
    /// `_sl.array_index`: in the case of an array, the current position.
    pub array_index: i32,
    /// `_sl.last_array_index`: in the case of an array, the last position.
    pub last_array_index: i32,
    /// `&_sl_version`, set once by native code; `SlNullPointers` writes it.
    pub version: *mut u16,
    /// `&_sl_minor_version`, set once by native code.
    pub minor_version: *const u8,
    /// `_sl.action`: are we doing a save or a load atm.
    pub action: u8,
    /// `_sl.need_length`: working in `NeedLength` (Autolength) mode?
    pub need_length: u8,
    /// `_sl.block_mode`.
    pub block_mode: u8,
    /// `_sl.expect_table_header`: in the case of a table, if the header is saved/loaded.
    pub expect_table_header: bool,
}

/// Native `NOT_REACHED`: prints the native fatal-error message, naming the caller's site,
/// and exits.
#[track_caller]
fn not_reached(services: &OpenTTDSaveLoadServices) -> ! {
    let location = std::panic::Location::caller();
    // SAFETY: `shared` is the process-wide shared table, live for the whole program.
    unsafe {
        ((*services.shared).not_reached)(
            location.file().as_ptr(),
            location.file().len(),
            location.line(),
        );
    };
    std::process::abort()
}

/// Native leaves the codec calls; each is a typed `noexcept` C++ function.
#[repr(C)]
pub struct OpenTTDSaveLoadServices {
    /// Shared native services; `not_reached` is the native `NOT_REACHED`.
    pub shared: *const crate::services::Services,
    /// `LoadFilter::Read` on the reader's filter; false when it threw.
    pub read:
        extern "C" fn(filter: *mut c_void, buf: *mut u8, len: usize, read: *mut usize) -> bool,
    /// `SaveFilter::Write`; false when it threw.
    pub write: extern "C" fn(filter: *mut c_void, buf: *const u8, len: usize) -> bool,
    /// `SaveFilter::Finish`; false when it threw.
    pub finish: extern "C" fn(filter: *mut c_void) -> bool,
    /// Pool references: `index` returns `obj->index`; `get` returns `T::Get(index)` when
    /// `T::IsValidID(index)`, otherwise null.
    /// The orders table, whose pool resolves `REF_ORDERLIST` and whose leaf saves it, and whose
    /// scheduler's vehicle pool resolves `REF_VEHICLE`.
    pub orders: *const crate::orders::Leaves,
    pub persistent_storage_get: extern "C" fn(index: usize) -> *mut c_void,
    pub persistent_storage_index: extern "C" fn(obj: *const c_void) -> u32,
    /// The link graph schedule table, whose pools resolve `REF_LINK_GRAPH` and
    /// `REF_LINK_GRAPH_JOB` and whose leaves the link graph chunks call.
    pub schedule: *const crate::linkgraph_schedule::Services,
    /// `std::string` at `ptr`: `resize(length)`, then `data()`.
    pub string_resize: extern "C" fn(ptr: *mut c_void, length: usize, data: *mut *mut u8) -> bool,
    /// Replay the native diagnostic logs and assertions of an encoded fix against the
    /// `length` bytes of its input at `input`.
    pub replay_encoded: extern "C" fn(
        input: *const u8,
        length: usize,
        view: *const crate::encoded::View,
        diagnostics: *const crate::encoded::Diagnostic,
    ) -> bool,
    /// `std::string::resize(length)`'s `std::length_error` when `length` exceeds `max_size()`;
    /// false when it threw.
    pub string_length_check: extern "C" fn(length: usize) -> bool,
    /// `std::vector<T>::reserve(length)`'s `std::length_error` when `length` exceeds
    /// `max_size()`, for the integer `T` of `element_size` bytes; false when it threw.
    pub vector_length_check: extern "C" fn(element_size: usize, length: usize) -> bool,

    /* Chunk frames: each calls the `ChunkHandler` virtual; false when it threw. */
    pub chunk_fix_pointers: extern "C" fn(ch: *const ChunkHandler) -> bool,
    pub chunk_load: extern "C" fn(ch: *const ChunkHandler) -> bool,
    pub chunk_load_check: extern "C" fn(ch: *const ChunkHandler, len: usize) -> bool,
    pub chunk_save: extern "C" fn(ch: *const ChunkHandler) -> bool,

    /* The containers `SlStorageHelper` reaches, and the strides of the descriptor tables
     * with the offsets of their `name` members. */
    pub compat_name: usize,
    pub compat_stride: usize,
    pub containers: *const containers::Containers,
    /// The addresses of the `DATE` chunk's globals that C++ still stores.
    pub date_addresses: *const misc_sl::DateAddresses,
    pub descriptor_name: usize,
    pub descriptor_stride: usize,
    /// `&_load_check_data.grfconfig`, the preview's `NewGRF` list, which C++ still stores.
    pub load_check_grfconfig: *mut crate::newgrf_config::GRFConfigList,
    /// `&_load_check_data.map_size_x`, the preview's map size, which C++ still stores.
    pub load_check_map_size_x: *mut u32,
    /// `&_load_check_data.map_size_y`.
    pub load_check_map_size_y: *mut u32,
    /// `&_sl_native_exception`, the slot of a native frame's exception until the facade
    /// rethrows it; a script's `Save` frame catches into it.
    pub native_exception: *mut crate::script_instance::ScriptUnwind,

    /* `SaveLoadHandler` frames on `sld->handler`; false when the virtual threw. */
    pub handler_compat_description:
        extern "C" fn(sld: *const Descriptor, table: *mut CompatTable) -> bool,
    pub handler_description: extern "C" fn(sld: *const Descriptor, table: *mut Table) -> bool,
    pub handler_fix_pointers: extern "C" fn(sld: *const Descriptor, object: *mut c_void) -> bool,
    pub handler_load: extern "C" fn(sld: *const Descriptor, object: *mut c_void) -> bool,
    pub handler_load_check: extern "C" fn(sld: *const Descriptor, object: *mut c_void) -> bool,
    /// `sld->handler->GetLoadDescription()`, which asserts that the header stored one.
    pub handler_load_description: extern "C" fn(sld: *const Descriptor, table: *mut Table),
    pub handler_save: extern "C" fn(sld: *const Descriptor, object: *mut c_void) -> bool,

    /* A table header's result, a native `std::vector<SaveLoad>`: an append is false when it
     * threw. */
    /// `push_back(*sld)`.
    pub header_append: extern "C" fn(saveloads: *mut c_void, sld: *const Descriptor) -> bool,
    /// `emplace_back("", SL_NULL, conv, length, version_from, version_to, nullptr, 0,
    /// nullptr)`.
    pub header_append_null: extern "C" fn(
        saveloads: *mut c_void,
        conv: VarType,
        length: u16,
        version_from: SaveLoadVersion,
        version_to: SaveLoadVersion,
    ) -> bool,
    /// `emplace_back(std::move(*key), cmd, conv, 1, SL_MIN_VERSION, SL_MAX_VERSION, nullptr,
    /// 0, handler)`, where `handler` is a new `SlSkipHandler` when `skip_handler` is 1 and
    /// null otherwise.
    pub header_append_unknown: extern "C" fn(
        saveloads: *mut c_void,
        key: *mut c_void,
        cmd: SaveLoadType,
        conv: VarType,
        skip_handler: u8,
    ) -> bool,
    /// The span of the vector's elements.
    pub header_items: extern "C" fn(saveloads: *mut c_void, table: *mut Table),
    /// A local empty vector, which `build(context, &vector)` fills and, when it returns
    /// `SL_STATUS_OK`, is moved into `sld->handler->load_description`; returns its status.
    pub header_sub_table: extern "C" fn(
        sld: *const Descriptor,
        build: extern "C" fn(
            context: *mut c_void,
            saveloads: *mut c_void,
        ) -> OpenTTDRustSaveLoadStatus,
        context: *mut c_void,
    ) -> OpenTTDRustSaveLoadStatus,
}

struct Codec {
    shared: OpenTTDRustSaveLoadCodec,
    /// `ReadBuffer::buf`, present while a reader is open.
    read_buffer: Option<Box<[u8]>>,
    /// `ReadBuffer::reader`: the native `LoadFilter`, kept alive by native code.
    read_filter: *mut c_void,
    /// `ReadBuffer::read`.
    read: usize,
    /// `MemoryDumper::blocks`.
    blocks: Vec<Box<[u8]>>,
    /// Message of the last corruption the codec detected.
    error: Vec<u8>,
}

static CODEC: GameState<Codec> = GameState::new(Codec {
    shared: OpenTTDRustSaveLoadCodec {
        read_cursor: std::ptr::null_mut(),
        read_end: std::ptr::null_mut(),
        write_cursor: std::ptr::null_mut(),
        write_end: std::ptr::null_mut(),
        obj_len: 0,
        next_offs: 0,
        array_index: 0,
        last_array_index: 0,
        version: std::ptr::null_mut(),
        minor_version: std::ptr::null(),
        action: 0,
        need_length: NeedLength::NL_NONE.0,
        block_mode: 0,
        expect_table_header: false,
    },
    read_buffer: None,
    read_filter: std::ptr::null_mut(),
    read: 0,
    blocks: Vec::new(),
    error: Vec::new(),
});

/// Run `f` on the codec. The borrow ends before `f` returns; never call native code in `f`.
fn codec<R>(f: impl FnOnce(&mut Codec) -> R) -> R {
    // SAFETY: Serialized as described in the module documentation; the borrow is local to
    // `f`, which calls no native code that could reenter the codec.
    f(unsafe { &mut *CODEC.get() })
}

fn shared<R>(f: impl FnOnce(&mut OpenTTDRustSaveLoadCodec) -> R) -> R {
    codec(|c| f(&mut c.shared))
}

/// `_sl.action`.
fn action() -> SaveLoadAction {
    SaveLoadAction(shared(|s| s.action))
}

/// `_sl.need_length`.
fn need_length() -> NeedLength {
    NeedLength(shared(|s| s.need_length))
}

/// `_sl.block_mode`.
fn block_mode() -> ChunkType {
    ChunkType(shared(|s| s.block_mode))
}

/// A native frame's result: false when the native operation threw and its frame kept the
/// exception.
fn native(completed: bool) -> Status {
    if completed {
        Ok(())
    } else {
        Err(SL_STATUS_NATIVE)
    }
}

pub(crate) fn corrupt(message: impl Into<Vec<u8>>) -> OpenTTDRustSaveLoadStatus {
    let message = message.into();
    codec(|c| c.error = message);
    SL_STATUS_CORRUPT
}

/// `ReadBuffer::ReadByte`'s refill: read the next chunk from the native filter.
fn fill(services: &OpenTTDSaveLoadServices) -> Status {
    let (filter, buf) = codec(|c| {
        let buf = c
            .read_buffer
            .as_mut()
            .map_or(std::ptr::null_mut(), |b| b.as_mut_ptr());
        (c.read_filter, buf)
    });
    let mut len = 0;
    if !(services.read)(filter, buf, MEMORY_CHUNK_SIZE, &raw mut len) {
        return Err(SL_STATUS_NATIVE);
    }
    if len == 0 {
        return Err(corrupt("Unexpected end of chunk".to_owned()));
    }
    codec(|c| {
        c.read = c.read.wrapping_add(len);
        c.shared.read_cursor = buf;
        // SAFETY: The filter filled `len <= MEMORY_CHUNK_SIZE` bytes of the buffer.
        c.shared.read_end = unsafe { buf.add(len) };
    });
    Ok(())
}

/// `ReadBuffer::ReadByte`.
fn read_byte(services: &OpenTTDSaveLoadServices) -> Result<u8, OpenTTDRustSaveLoadStatus> {
    if shared(|s| s.read_cursor == s.read_end) {
        fill(services)?;
    }
    Ok(shared(|s| {
        // SAFETY: The cursor is inside the filled part of the read buffer.
        unsafe {
            let b = *s.read_cursor;
            s.read_cursor = s.read_cursor.add(1);
            b
        }
    }))
}

/// `ReadBuffer::GetSize`.
fn read_size() -> usize {
    codec(|c| {
        c.read
            .wrapping_sub(c.shared.read_end as usize - c.shared.read_cursor as usize)
    })
}

/// `MemoryDumper::WriteByte`'s new block.
fn grow() {
    codec(|c| {
        let mut block = vec![0u8; MEMORY_CHUNK_SIZE].into_boxed_slice();
        let buf = block.as_mut_ptr();
        c.blocks.push(block);
        c.shared.write_cursor = buf;
        // SAFETY: One past the end of the new block.
        c.shared.write_end = unsafe { buf.add(MEMORY_CHUNK_SIZE) };
    });
}

/// `MemoryDumper::WriteByte`: write a single byte into the dumper.
fn write_byte(b: u8) {
    // Are we at the end of this chunk?
    if shared(|s| s.write_cursor == s.write_end) {
        grow();
    }
    shared(|s| {
        // SAFETY: The cursor is inside the current block.
        unsafe {
            *s.write_cursor = b;
            s.write_cursor = s.write_cursor.add(1);
        }
    });
}

/// `MemoryDumper::GetSize`.
fn dumper_size() -> usize {
    codec(|c| {
        c.blocks.len() * MEMORY_CHUNK_SIZE
            - (c.shared.write_end as usize - c.shared.write_cursor as usize)
    })
}

fn read_uint16(services: &OpenTTDSaveLoadServices) -> Result<u16, OpenTTDRustSaveLoadStatus> {
    let x = u16::from(read_byte(services)?) << 8;
    Ok(x | u16::from(read_byte(services)?))
}

fn read_uint32(services: &OpenTTDSaveLoadServices) -> Result<u32, OpenTTDRustSaveLoadStatus> {
    let x = u32::from(read_uint16(services)?) << 16;
    Ok(x | u32::from(read_uint16(services)?))
}

fn read_uint64(services: &OpenTTDSaveLoadServices) -> Result<u64, OpenTTDRustSaveLoadStatus> {
    let x = read_uint32(services)?;
    let y = read_uint32(services)?;
    Ok(u64::from(x) << 32 | u64::from(y))
}

fn write_uint16(v: u16) {
    write_byte(gb(u32::from(v), 8, 8) as u8);
    write_byte(gb(u32::from(v), 0, 8) as u8);
}

fn write_uint32(v: u32) {
    write_uint16(gb(v, 16, 16) as u16);
    write_uint16(gb(v, 0, 16) as u16);
}

fn write_uint64(x: u64) {
    write_uint32((x >> 32) as u32);
    write_uint32(x as u32);
}

/// `IsSavegameVersionBefore(major)`.
pub(crate) fn version_before(major: SaveLoadVersion) -> bool {
    version() < major
}

/// `IsSavegameVersionBefore(major, minor)`: whether the savegame is below `major.minor`.
/// If `minor` is 0, only the major number is checked.
pub(crate) fn version_before_minor(major: SaveLoadVersion, minor: u8) -> bool {
    let (version, minor_version) = shared(|s| (s.version, s.minor_version));
    // SAFETY: Native code points the codec at `_sl_version` and `_sl_minor_version` before
    // any save or load.
    unsafe {
        let version = SaveLoadVersion(*version);
        version < major || (minor > 0 && version == major && *minor_version < minor)
    }
}

/// `IsSavegameVersionBeforeOrAt(major)`: checks whether the savegame is below or at `major`.
/// This should be used to repair data from existing savegames which is no longer corrupted in
/// new savegames, but for which otherwise no savegame bump is required.
pub(crate) fn version_before_or_at(major: SaveLoadVersion) -> bool {
    version() <= major
}

/// `_sl_version = version`.
fn set_version(version: SaveLoadVersion) {
    let pointer = shared(|s| s.version);
    // SAFETY: Native code points the codec at `_sl_version` before any save or load.
    unsafe { *pointer = version.0 };
}

/// `_sl_version`.
fn version() -> SaveLoadVersion {
    // SAFETY: Native code points the codec at `_sl_version` before any save or load.
    SaveLoadVersion(unsafe { *shared(|s| s.version) })
}

/// `(uint32_t)_sl_version << 8 | _sl_minor_version`.
pub(crate) fn version_with_minor() -> u32 {
    // SAFETY: As `version`, also for `_sl_minor_version`.
    let minor_version = unsafe { *shared(|s| s.minor_version) };
    u32::from(version().0) << 8 | u32::from(minor_version)
}

/// `std::make_unique<ReadBuffer>(filter)`.
fn reader_open(filter: *mut c_void) {
    codec(|c| {
        c.read_buffer = Some(vec![0u8; MEMORY_CHUNK_SIZE].into_boxed_slice());
        c.read_filter = filter;
        c.read = 0;
        c.shared.read_cursor = std::ptr::null_mut();
        c.shared.read_end = std::ptr::null_mut();
    });
}

/// `_sl.reader = nullptr`.
fn reader_close() {
    codec(|c| {
        c.read_buffer = None;
        c.read_filter = std::ptr::null_mut();
        c.read = 0;
        c.shared.read_cursor = std::ptr::null_mut();
        c.shared.read_end = std::ptr::null_mut();
    });
}

/// `std::make_unique<MemoryDumper>()`: an empty dumper replaces the previous one.
fn dumper_open() {
    dumper_close();
}

/// `_sl.dumper = nullptr`.
fn dumper_close() {
    codec(|c| {
        c.blocks = Vec::new();
        c.shared.write_cursor = std::ptr::null_mut();
        c.shared.write_end = std::ptr::null_mut();
    });
}

/// `SlCalcRefLen`: return the size in bytes of a reference (pointer).
fn calc_ref_len() -> usize {
    if version_before(SaveLoadVersion::SLV_69) {
        2
    } else {
        4
    }
}

/// `SlGetFieldLength`: the length of the current object.
fn get_field_length() -> usize {
    shared(|s| s.obj_len)
}

/// The shared native services of `services`.
fn shared_services(services: &OpenTTDSaveLoadServices) -> &crate::services::Services {
    // SAFETY: `shared` is the process-wide shared table, live for the whole program.
    unsafe { &*services.shared }
}

/// `SlCopy(values, values.size(), conv)` over `uint8_t` values; the callers' `conv` has the
/// memory type `SLE_VAR_U8`.
fn copy_u8(services: &OpenTTDSaveLoadServices, values: &mut [u8], conv: VarType) -> Status {
    // SAFETY: `values` holds `values.len()` values of the memory type of `conv`.
    unsafe { copy(services, values.as_mut_ptr().cast(), values.len(), conv) }
}

/// `SlCopy(values, values.size(), conv)` over `uint16_t` values; the callers' `conv` has the
/// memory type `SLE_VAR_U16`.
fn copy_u16(services: &OpenTTDSaveLoadServices, values: &mut [u16], conv: VarType) -> Status {
    // SAFETY: `values` holds `values.len()` values of the memory type of `conv`.
    unsafe { copy(services, values.as_mut_ptr().cast(), values.len(), conv) }
}

/// `SlCopy(values, values.size(), conv)` over `uint32_t` values; the callers' `conv` has the
/// memory type `SLE_VAR_U32`.
fn copy_u32(services: &OpenTTDSaveLoadServices, values: &mut [u32], conv: VarType) -> Status {
    // SAFETY: `values` holds `values.len()` values of the memory type of `conv`.
    unsafe { copy(services, values.as_mut_ptr().cast(), values.len(), conv) }
}

/// `SlCopy(nullptr, length, conv)` of a null variable, whose `conv` has the memory type
/// `SLE_VAR_NULL`: skip `length` values of `conv`'s file type.
fn copy_null(services: &OpenTTDSaveLoadServices, length: usize, conv: VarType) -> Status {
    // SAFETY: A null-variable copy writes nothing.
    unsafe { copy(services, std::ptr::null_mut(), length, conv) }
}

/// `SlSetArrayIndex`.
fn set_array_index(index: u32) {
    shared(|s| {
        s.need_length = NeedLength::NL_WANTLENGTH.0;
        s.array_index = index as i32;
    });
}

/// `SlReadSimpleGamma`: read in the header descriptor of an object or an array. If the
/// highest bit is set (7), then the index is bigger than 127 elements, so use the next byte
/// to read in the real value. The actual value is then both bytes added with the first
/// shifted 8 bits to the left, and dropping the highest bit (which only indicated a big
/// index): `x = ((x & 0x7F) << 8) + SlReadByte();`.
fn read_simple_gamma(services: &OpenTTDSaveLoadServices) -> Result<u32, OpenTTDRustSaveLoadStatus> {
    let mut i = u32::from(read_byte(services)?);
    if has_bit(i, 7) {
        i &= !0x80;
        if has_bit(i, 6) {
            i &= !0x40;
            if has_bit(i, 5) {
                i &= !0x20;
                if has_bit(i, 4) {
                    i &= !0x10;
                    if has_bit(i, 3) {
                        return Err(corrupt("Unsupported gamma".to_owned()));
                    }
                    i = u32::from(read_byte(services)?); // 32 bits only.
                }
                i = (i << 8) | u32::from(read_byte(services)?);
            }
            i = (i << 8) | u32::from(read_byte(services)?);
        }
        i = (i << 8) | u32::from(read_byte(services)?);
    }
    Ok(i)
}

/// `SlWriteSimpleGamma`: write the header descriptor of an object or an array. If the
/// element is bigger than 127, use 2 bytes for saving and use the highest byte of the first
/// written one as a notice that the length consists of 2 bytes, etc.. like this:
///
/// ```text
/// 0xxxxxxx
/// 10xxxxxx xxxxxxxx
/// 110xxxxx xxxxxxxx xxxxxxxx
/// 1110xxxx xxxxxxxx xxxxxxxx xxxxxxxx
/// 11110--- xxxxxxxx xxxxxxxx xxxxxxxx xxxxxxxx
/// ```
///
/// We could extend the scheme ad infinum to support arbitrarily large chunks, but as
/// `sizeof(size_t) == 4` is still very common we don't support anything above 32 bits.
/// That's why in the last case the 3 most significant bits are unused.
fn write_simple_gamma(i: usize) {
    if i >= 1 << 7 {
        if i >= 1 << 14 {
            if i >= 1 << 21 {
                if i >= 1 << 28 {
                    // We can only support 32 bits for now.
                    native_assert!(u32::try_from(i).is_ok());
                    write_byte(0xF0);
                    write_byte((i >> 24) as u8);
                } else {
                    write_byte((0xE0 | (i >> 24)) as u8);
                }
                write_byte((i >> 16) as u8);
            } else {
                write_byte((0xC0 | (i >> 16)) as u8);
            }
            write_byte((i >> 8) as u8);
        } else {
            write_byte((0x80 | (i >> 8)) as u8);
        }
    }
    write_byte(i as u8);
}

/// `SlGetGammaLength`: how many bytes are used to encode a gamma value.
fn gamma_length(i: usize) -> u32 {
    1 + u32::from(i >= 1 << 7)
        + u32::from(i >= 1 << 14)
        + u32::from(i >= 1 << 21)
        + u32::from(i >= 1 << 28)
}

/// `SlIterateArray`: iterate through the elements of an array and read the whole thing.
/// Returns the index of the object, or -1 if we have reached the end of current block.
fn iterate_array(services: &OpenTTDSaveLoadServices) -> Result<i32, OpenTTDRustSaveLoadStatus> {
    // After reading in the whole array inside the loop we must have read in all the data,
    // so we must be at end of current block.
    let next_offs = shared(|s| s.next_offs);
    if next_offs != 0 && read_size() != next_offs {
        return Err(corrupt(format!(
            "Invalid chunk size iterating array - expected to be at position {}, actually at {}",
            next_offs,
            read_size()
        )));
    }

    loop {
        let mut length = read_simple_gamma(services)?;
        if length == 0 {
            native_assert!(!shared(|s| s.expect_table_header));
            shared(|s| s.next_offs = 0);
            return Ok(-1);
        }

        length -= 1;
        let size = read_size();
        let header = shared(|s| {
            s.obj_len = length as usize;
            s.next_offs = size.wrapping_add(length as usize);
            std::mem::replace(&mut s.expect_table_header, false)
        });
        if header {
            return Ok(i32::MAX);
        }

        let index = match block_mode() {
            ChunkType::CH_SPARSE_TABLE | ChunkType::CH_SPARSE_ARRAY => {
                read_simple_gamma(services)? as i32
            }
            ChunkType::CH_TABLE | ChunkType::CH_ARRAY => shared(|s| {
                let index = s.array_index;
                s.array_index = index.wrapping_add(1);
                index
            }),
            _ => {
                debug!(sl, 0, "SlIterateArray error");
                return Ok(-1); // error
            }
        };

        if length != 0 {
            return Ok(index);
        }
    }
}

/// `while ((index = SlIterateArray()) != -1)`: the index of the block's next row, `None` at
/// its end.
fn next_row(services: &OpenTTDSaveLoadServices) -> Result<Option<i32>, OpenTTDRustSaveLoadStatus> {
    let index = iterate_array(services)?;
    Ok((index != -1).then_some(index))
}

/// `SlSkipBytes`, reading whole buffered runs at a time with the original refills.
fn skip_bytes(services: &OpenTTDSaveLoadServices, mut length: usize) -> Status {
    while length != 0 {
        if shared(|s| s.read_cursor == s.read_end) {
            fill(services)?;
        }
        shared(|s| {
            let run = (s.read_end as usize - s.read_cursor as usize).min(length);
            // SAFETY: `run` bytes remain in the filled part of the read buffer.
            s.read_cursor = unsafe { s.read_cursor.add(run) };
            length -= run;
        });
    }
    Ok(())
}

/// `SlSkipArray`: skip an array or sparse array.
fn skip_array(services: &OpenTTDSaveLoadServices) -> Status {
    while iterate_array(services)? != -1 {
        let skip = shared(|s| s.next_offs).wrapping_sub(read_size());
        skip_bytes(services, skip)?;
    }
    Ok(())
}

/// `SlSetLength`: sets the length of either a RIFF object or the number of items in an
/// array. This lets us load an object or an array of arbitrary size.
fn set_length(services: &OpenTTDSaveLoadServices, length: usize) {
    let (action, need_length) = shared(|s| (s.action, s.need_length));
    native_assert!(SaveLoadAction(action) == SaveLoadAction::SLA_SAVE);

    match NeedLength(need_length) {
        NeedLength::NL_WANTLENGTH => {
            let (block_mode, header) = shared(|s| {
                s.need_length = NeedLength::NL_NONE.0;
                (ChunkType(s.block_mode), s.expect_table_header)
            });
            if (block_mode == ChunkType::CH_TABLE || block_mode == ChunkType::CH_SPARSE_TABLE)
                && header
            {
                shared(|s| s.expect_table_header = false);
                write_simple_gamma(length.wrapping_add(1));
                return;
            }

            match block_mode {
                ChunkType::CH_RIFF => {
                    // Ugly encoding of >16M RIFF chunks.
                    // The lower 24 bits are normal.
                    // The uppermost 4 bits are bits 24:27.
                    native_check!(length < 1 << 28);
                    write_uint32(((length & 0xFF_FFFF) | ((length >> 24) << 28)) as u32);
                }
                ChunkType::CH_TABLE | ChunkType::CH_ARRAY => {
                    let (last, index) = shared(|s| (s.last_array_index, s.array_index));
                    native_check!(last <= index);
                    loop {
                        let last = shared(|s| {
                            s.last_array_index = s.last_array_index.wrapping_add(1);
                            s.last_array_index
                        });
                        if last > index {
                            break;
                        }
                        write_simple_gamma(1);
                    }
                    write_simple_gamma(length.wrapping_add(1));
                }
                ChunkType::CH_SPARSE_TABLE | ChunkType::CH_SPARSE_ARRAY => {
                    let index = shared(|s| s.array_index);
                    // Also include length of sparse index. `SlGetArrayLength` takes `size_t`
                    // from `int`; `SlWriteSparseIndex` takes `uint`.
                    let sparse = gamma_length(index as isize as usize) as usize;
                    write_simple_gamma(length.wrapping_add(1).wrapping_add(sparse));
                    write_simple_gamma(index as u32 as usize);
                }
                _ => not_reached(services),
            }
        }
        // `_sl.obj_len += (int)length`.
        NeedLength::NL_CALCLENGTH => {
            shared(|s| s.obj_len = s.obj_len.wrapping_add(length as i32 as isize as usize));
        }
        _ => not_reached(services),
    }
}

/// `SlCopyBytes` when loading, copying whole buffered runs with the original refills.
fn read_bytes(services: &OpenTTDSaveLoadServices, ptr: *mut u8, mut length: usize) -> Status {
    let mut p = ptr;
    while length != 0 {
        if shared(|s| s.read_cursor == s.read_end) {
            fill(services)?;
        }
        shared(|s| {
            let run = (s.read_end as usize - s.read_cursor as usize).min(length);
            // SAFETY: `run` bytes remain in the read buffer; the caller provides `length`
            // writable bytes at `ptr`, which never alias the codec's buffer.
            unsafe {
                std::ptr::copy_nonoverlapping(s.read_cursor, p, run);
                s.read_cursor = s.read_cursor.add(run);
                p = p.add(run);
            }
            length -= run;
        });
    }
    Ok(())
}

/// `SlCopyBytes` when saving.
fn write_bytes(ptr: *const u8, length: usize) {
    for i in 0..length {
        // SAFETY: The caller provides `length` readable bytes at `ptr`.
        write_byte(unsafe { *ptr.add(i) });
    }
}

/// `MemoryDumper::Flush`.
fn flush(services: &OpenTTDSaveLoadServices, writer: *mut c_void) -> Status {
    let mut t = dumper_size();
    let mut i = 0;
    while t > 0 {
        let to_write = MEMORY_CHUNK_SIZE.min(t);
        let block = codec(|c| c.blocks[i].as_ptr());
        i += 1;
        if !(services.write)(writer, block, to_write) {
            return Err(SL_STATUS_NATIVE);
        }
        t -= to_write;
    }
    if !(services.finish)(writer) {
        return Err(SL_STATUS_NATIVE);
    }
    Ok(())
}

/// `SlCopyBytes`: save/load bytes. These do not need to be converted to Little/Big Endian
/// so directly write them or read them to/from file.
fn copy_bytes(services: &OpenTTDSaveLoadServices, ptr: *mut u8, length: usize) -> Status {
    match action() {
        SaveLoadAction::SLA_LOAD_CHECK | SaveLoadAction::SLA_LOAD => {
            read_bytes(services, ptr, length)
        }
        SaveLoadAction::SLA_SAVE => {
            write_bytes(ptr, length);
            Ok(())
        }
        _ => not_reached(services),
    }
}

/// `ReadValue`: a signed-long version of the value of a setting. `conv` can be a non-clean
/// type, e.g. one with other flags, because it is parsed.
///
/// The game passes a `ptr` that points to a value of the memory type of `conv`.
fn read_value(services: &OpenTTDSaveLoadServices, ptr: *const c_void, conv: VarType) -> i64 {
    // SAFETY: The pointer the game passes, as documented above.
    unsafe {
        match mem_type(conv) {
            VarTypes::SLE_VAR_BL => i64::from(ptr.cast::<u8>().read_unaligned() != 0),
            VarTypes::SLE_VAR_I8 => i64::from(ptr.cast::<i8>().read_unaligned()),
            VarTypes::SLE_VAR_U8 => i64::from(ptr.cast::<u8>().read_unaligned()),
            VarTypes::SLE_VAR_I16 => i64::from(ptr.cast::<i16>().read_unaligned()),
            VarTypes::SLE_VAR_U16 => i64::from(ptr.cast::<u16>().read_unaligned()),
            VarTypes::SLE_VAR_I32 => i64::from(ptr.cast::<i32>().read_unaligned()),
            VarTypes::SLE_VAR_U32 => i64::from(ptr.cast::<u32>().read_unaligned()),
            VarTypes::SLE_VAR_I64 => ptr.cast::<i64>().read_unaligned(),
            VarTypes::SLE_VAR_U64 => ptr.cast::<u64>().read_unaligned() as i64,
            VarTypes::SLE_VAR_NULL => 0,
            _ => not_reached(services),
        }
    }
}

/// `WriteValue`: write the value of a setting. `conv` can be a non-clean type, e.g. with
/// other flags; it is parsed upon read.
///
/// The game passes a `ptr` that points to a value of the memory type of `conv`.
fn write_value(
    services: &OpenTTDSaveLoadServices,
    ptr: *mut c_void,
    conv: VarType,
    val: i64,
) -> Status {
    // SAFETY: The pointer the game passes, as documented above.
    unsafe {
        match mem_type(conv) {
            VarTypes::SLE_VAR_BL => ptr.cast::<bool>().write_unaligned(val != 0),
            VarTypes::SLE_VAR_I8 => ptr.cast::<i8>().write_unaligned(val as i8),
            VarTypes::SLE_VAR_U8 => ptr.cast::<u8>().write_unaligned(val as u8),
            VarTypes::SLE_VAR_I16 => ptr.cast::<i16>().write_unaligned(val as i16),
            VarTypes::SLE_VAR_U16 => ptr.cast::<u16>().write_unaligned(val as u16),
            VarTypes::SLE_VAR_I32 => ptr.cast::<i32>().write_unaligned(val as i32),
            VarTypes::SLE_VAR_U32 => ptr.cast::<u32>().write_unaligned(val as u32),
            VarTypes::SLE_VAR_I64 => ptr.cast::<i64>().write_unaligned(val),
            VarTypes::SLE_VAR_U64 => ptr.cast::<u64>().write_unaligned(val as u64),
            VarTypes::SLE_VAR_NAME => {
                let name = strings_sl::copy_from_old_name(StringID::from_base(val as u32));
                let mut data = std::ptr::null_mut();
                if !(services.string_resize)(ptr, name.len(), &raw mut data) {
                    return Err(SL_STATUS_NATIVE);
                }
                std::ptr::copy_nonoverlapping(name.as_ptr(), data, name.len());
            }
            VarTypes::SLE_VAR_NULL => {}
            _ => not_reached(services),
        }
    }
    Ok(())
}

/// `SlSaveLoadConv`: handle all conversion and typechecking of variables here. In the case
/// of saving, read in the actual value from the struct and then write them to file, endian
/// safely. Loading a value goes exactly the opposite way.
///
/// The game passes a `ptr` that points to a value of the memory type of `conv`.
fn save_load_conv(services: &OpenTTDSaveLoadServices, ptr: *mut c_void, conv: VarType) -> Status {
    match action() {
        SaveLoadAction::SLA_SAVE => {
            let x = read_value(services, ptr, conv);
            // Write the value to the file and check if its value is in the desired range.
            match file_type(conv) {
                VarTypes::SLE_FILE_I8 => {
                    native_assert!((-128..=127).contains(&x));
                    write_byte(x as u8);
                }
                VarTypes::SLE_FILE_U8 => {
                    native_assert!((0..=255).contains(&x));
                    write_byte(x as u8);
                }
                VarTypes::SLE_FILE_I16 => {
                    native_assert!((-32768..=32767).contains(&x));
                    write_uint16(x as u16);
                }
                VarTypes::SLE_FILE_STRINGID | VarTypes::SLE_FILE_U16 => {
                    native_assert!((0..=65535).contains(&x));
                    write_uint16(x as u16);
                }
                VarTypes::SLE_FILE_I32 | VarTypes::SLE_FILE_U32 => write_uint32(x as u32),
                VarTypes::SLE_FILE_I64 | VarTypes::SLE_FILE_U64 => write_uint64(x as u64),
                _ => not_reached(services),
            }
        }
        SaveLoadAction::SLA_LOAD_CHECK | SaveLoadAction::SLA_LOAD => {
            // Read a value from the file.
            let x = match file_type(conv) {
                VarTypes::SLE_FILE_I8 => i64::from(read_byte(services)? as i8),
                VarTypes::SLE_FILE_U8 => i64::from(read_byte(services)?),
                VarTypes::SLE_FILE_I16 => i64::from(read_uint16(services)? as i16),
                VarTypes::SLE_FILE_U16 => i64::from(read_uint16(services)?),
                VarTypes::SLE_FILE_I32 => i64::from(read_uint32(services)? as i32),
                VarTypes::SLE_FILE_U32 => i64::from(read_uint32(services)?),
                VarTypes::SLE_FILE_I64 | VarTypes::SLE_FILE_U64 => read_uint64(services)? as i64,
                VarTypes::SLE_FILE_STRINGID => i64::from(
                    strings_sl::remap_old_string_id(StringID::from_base(u32::from(read_uint16(
                        services,
                    )?)))
                    .base(),
                ),
                _ => not_reached(services),
            };
            // Write the value to the struct. These ARE endian safe.
            write_value(services, ptr, conv, x)?;
        }
        SaveLoadAction::SLA_PTRS | SaveLoadAction::SLA_NULL => {}
        _ => not_reached(services),
    }
    Ok(())
}

/// `SlCalcConvMemLen`: the size in bytes of a type as it appears in memory. String types
/// read their length from the savegame.
fn calc_conv_mem_len(
    services: &OpenTTDSaveLoadServices,
    conv: VarType,
) -> Result<u32, OpenTTDRustSaveLoadStatus> {
    Ok(match mem_type(conv) {
        VarTypes::SLE_VAR_BL | VarTypes::SLE_VAR_I8 | VarTypes::SLE_VAR_U8 => 1,
        VarTypes::SLE_VAR_I16 | VarTypes::SLE_VAR_U16 => 2,
        VarTypes::SLE_VAR_I32 | VarTypes::SLE_VAR_U32 => 4,
        VarTypes::SLE_VAR_I64 | VarTypes::SLE_VAR_U64 => 8,
        VarTypes::SLE_VAR_NULL => 0,
        VarTypes::SLE_VAR_STR | VarTypes::SLE_VAR_STRQ => read_simple_gamma(services)?,
        _ => not_reached(services),
    })
}

/// `SlCalcConvFileLen`: the size in bytes of a type as it appears in a saved game.
/// `SLE_FILE_STRING` reads its length, narrowed to `uint8_t`.
fn calc_conv_file_len(
    services: &OpenTTDSaveLoadServices,
    conv: VarType,
) -> Result<u8, OpenTTDRustSaveLoadStatus> {
    Ok(match file_type(conv) {
        VarTypes::SLE_FILE_END => 0,
        VarTypes::SLE_FILE_I8 | VarTypes::SLE_FILE_U8 => 1,
        VarTypes::SLE_FILE_I16 | VarTypes::SLE_FILE_U16 | VarTypes::SLE_FILE_STRINGID => 2,
        VarTypes::SLE_FILE_I32 | VarTypes::SLE_FILE_U32 => 4,
        VarTypes::SLE_FILE_I64 | VarTypes::SLE_FILE_U64 => 8,
        VarTypes::SLE_FILE_STRING => read_simple_gamma(services)? as u8,
        _ => not_reached(services),
    })
}

/// `SlCopyInternal`: save/load a list of `SL_VAR`s. `SlCopy` and `SlArray` are very
/// similar, with the exception of the header; this function represents the common part.
///
/// # Safety
/// `object` holds `length` values of the memory type of `conv`.
unsafe fn copy_internal(
    services: &OpenTTDSaveLoadServices,
    object: *mut c_void,
    length: usize,
    conv: VarType,
) -> Status {
    let action = action();
    if mem_type(conv) == VarTypes::SLE_VAR_NULL {
        // Use SL_NULL if you want to write null-bytes.
        native_check!(action != SaveLoadAction::SLA_SAVE);
        let size = length.wrapping_mul(usize::from(calc_conv_file_len(services, conv)?));
        return skip_bytes(services, size);
    }

    // NOTICE - handle some buggy stuff, in really old versions everything was saved as a
    // byte-type. So detect this, and adjust object size accordingly.
    if action != SaveLoadAction::SLA_SAVE && version() == SaveLoadVersion(0) {
        // All objects except difficulty settings.
        if conv == VarType::from(VarTypes::SLE_INT16)
            || conv == VarType::from(VarTypes::SLE_UINT16)
            || conv == VarType::from(VarTypes::SLE_STRINGID)
            || conv == VarType::from(VarTypes::SLE_INT32)
            || conv == VarType::from(VarTypes::SLE_UINT32)
        {
            let size = length.wrapping_mul(usize::from(calc_conv_file_len(services, conv)?));
            return copy_bytes(services, object.cast(), size);
        }
        // Used for conversion of Money 32bit->64bit.
        if conv == VarType::from(VarTypes::SLE_FILE_I32.or(VarTypes::SLE_VAR_I64)) {
            for i in 0..length {
                let x = i64::from(read_uint32(services)?.swap_bytes() as i32);
                // SAFETY: The caller's contract.
                unsafe { object.cast::<i64>().add(i).write_unaligned(x) };
            }
            return Ok(());
        }
    }

    // If the size of elements is 1 byte both in file and memory, no special conversion is
    // needed, use specialized copy-copy function to speed up things.
    if conv == VarType::from(VarTypes::SLE_INT8) || conv == VarType::from(VarTypes::SLE_UINT8) {
        copy_bytes(services, object.cast(), length)
    } else {
        let mut a = object.cast::<u8>();
        let mem_size = calc_conv_mem_len(services, conv)? as u8;
        for _ in 0..length {
            // SAFETY: The caller's contract.
            unsafe {
                save_load_conv(services, a.cast(), conv)?;
                a = a.add(usize::from(mem_size)); // get size
            }
        }
        Ok(())
    }
}

/// `SlCopy`: copy a list of `SL_VAR`s to/from a savegame. These entries are copied as-is,
/// and you as caller have to make sure things like length-fields are calculated correctly.
///
/// # Safety
/// As [`copy_internal`].
pub(crate) unsafe fn copy(
    services: &OpenTTDSaveLoadServices,
    object: *mut c_void,
    length: usize,
    conv: VarType,
) -> Status {
    if matches!(
        action(),
        SaveLoadAction::SLA_PTRS | SaveLoadAction::SLA_NULL
    ) {
        return Ok(());
    }

    // Automatically calculate the length?
    if need_length() != NeedLength::NL_NONE {
        let size = length.wrapping_mul(usize::from(calc_conv_file_len(services, conv)?));
        set_length(services, size);
        // Determine length only?
        if need_length() == NeedLength::NL_CALCLENGTH {
            return Ok(());
        }
    }

    // SAFETY: The caller's contract.
    unsafe { copy_internal(services, object, length, conv) }
}

/// `SlCalcArrayLen`: the size in bytes of a certain type of atomic array.
fn calc_array_len(
    services: &OpenTTDSaveLoadServices,
    length: usize,
    conv: VarType,
) -> Result<usize, OpenTTDRustSaveLoadStatus> {
    let file = usize::from(calc_conv_file_len(services, conv)?);
    Ok(file
        .wrapping_mul(length)
        .wrapping_add(gamma_length(length) as usize))
}

/// `SlArray`: save/load the length of the array followed by the array of `SL_VAR` elements.
///
/// The game passes an `object` that holds `length` values of the memory type of `conv`.
fn array(
    services: &OpenTTDSaveLoadServices,
    object: *mut c_void,
    mut length: usize,
    conv: VarType,
) -> Status {
    match action() {
        SaveLoadAction::SLA_SAVE => {
            write_simple_gamma(length);
            // SAFETY: The pointer the game passes, as documented above.
            unsafe { copy_internal(services, object, length, conv) }
        }
        SaveLoadAction::SLA_LOAD_CHECK | SaveLoadAction::SLA_LOAD => {
            if !version_before(SaveLoadVersion::SLV_SAVELOAD_LIST_LENGTH) {
                let sv_length = read_simple_gamma(services)? as usize;
                if mem_type(conv) == VarTypes::SLE_VAR_NULL {
                    // We don't know this field, so we assume the length in the savegame is
                    // correct.
                    length = sv_length;
                } else if sv_length != length {
                    return Err(corrupt("Fixed-length array is of wrong length".to_owned()));
                }
            }
            // SAFETY: The pointer the game passes, as documented above.
            unsafe { copy_internal(services, object, length, conv) }
        }
        SaveLoadAction::SLA_PTRS | SaveLoadAction::SLA_NULL => Ok(()),
        _ => not_reached(services),
    }
}

/// `ReferenceToInt`: pointers cannot be saved to a savegame, so this function gets the
/// index of the item. Remember that a nullptr item has value 0, and all indices have +1, so
/// vehicle 0 is saved as index 1.
fn reference_to_int(
    services: &OpenTTDSaveLoadServices,
    obj: *const c_void,
    rt: SLRefType,
) -> usize {
    native_assert!(action() == SaveLoadAction::SLA_SAVE);

    if obj.is_null() {
        return 0;
    }

    let index = match rt {
        // Old vehicles we save as new ones.
        SLRefType::REF_VEHICLE_OLD | SLRefType::REF_VEHICLE => {
            let v = crate::vehicle::VehicleRef::of(obj.cast_mut().cast());
            return v.index().base() as usize + 1;
        }
        SLRefType::REF_ORDERLIST => {
            return usize::from(
                crate::orders::OrderListRef::of(obj.cast_mut().cast())
                    .index(order_sl::orders(services))
                    .base(),
            ) + 1;
        }
        SLRefType::REF_STATION => {
            return usize::from(base_station_base::index(obj.cast()).base()) + 1;
        }
        SLRefType::REF_TOWN => {
            return usize::from(crate::town::index(obj.cast()).base()) + 1;
        }
        SLRefType::REF_ROADSTOPS => {
            // SAFETY: A non-null road stop reference is a live record.
            let index = unsafe { (*obj.cast::<crate::roadstop_base::RoadStop>()).index };
            return usize::from(index.base()) + 1;
        }
        SLRefType::REF_ENGINE_RENEWS => {
            return crate::fleet::EngineRenewRef::of(obj.cast_mut().cast())
                .map_or(0, |er| usize::from(er.index().base()) + 1);
        }
        SLRefType::REF_CARGO_PACKET => {
            // SAFETY: A non-null packet reference is a live record.
            let index = unsafe { (*obj.cast::<crate::cargopacket::CargoPacket>()).index };
            return index.base() as usize + 1;
        }
        SLRefType::REF_STORAGE => services.persistent_storage_index,
        SLRefType::REF_LINK_GRAPH => {
            // SAFETY: A non-null graph reference is a live record.
            let index = unsafe { (*obj.cast::<crate::linkgraph::live::LinkGraph>()).index };
            return usize::from(index.base()) + 1;
        }
        SLRefType::REF_LINK_GRAPH_JOB => {
            // SAFETY: A non-null job reference is a live record.
            let index = unsafe { (*obj.cast::<crate::linkgraph::job::LinkGraphJob>()).index };
            return usize::from(index.base()) + 1;
        }
        _ => not_reached(services),
    };
    index(obj) as usize + 1
}

/// `T::IsValidID(index) ? T::Get(index) : nullptr` on the full-width `index`, for a pool whose
/// items are Rust records, with `IntToReference`'s error for a null result.
fn record_reference<T: crate::pool::PoolRecord>(
    pool: &crate::pool::RecordPool<T>,
    index: usize,
) -> Result<*mut c_void, OpenTTDRustSaveLoadStatus> {
    // SAFETY: The pool is never freed, and nothing mutates it while the pointers are fixed.
    let record = unsafe { pool.view().resolve_saveload_record(index.wrapping_add(1)) };
    record
        .map(<*mut T>::cast)
        .map_err(|_index| corrupt(format!("Referencing invalid {}", T::NAME)))
}

/// `IntToReference`: pointers cannot be loaded from a savegame, so this function gets the
/// index from the savegame and returns the appropriate pointer from the already loaded
/// base. Remember that an index of 0 is a nullptr pointer so all indices are +1 so vehicle 0
/// is saved as 1.
fn int_to_reference(
    services: &OpenTTDSaveLoadServices,
    mut index: usize,
    mut rt: SLRefType,
) -> Result<*mut c_void, OpenTTDRustSaveLoadStatus> {
    native_assert!(action() == SaveLoadAction::SLA_PTRS);

    // After version 4.3 REF_VEHICLE_OLD is saved as REF_VEHICLE, and should be loaded like
    // that.
    if rt == SLRefType::REF_VEHICLE_OLD && !version_before_minor(SaveLoadVersion::SLV_4, 4) {
        rt = SLRefType::REF_VEHICLE;
    }

    // No need to look up nullptr pointers, just return immediately.
    let null_index = if rt == SLRefType::REF_VEHICLE_OLD {
        0xFFFF
    } else {
        0
    };
    if index == null_index {
        return Ok(std::ptr::null_mut());
    }

    // Correct index. Old vehicles were saved differently: invalid vehicle was 0xFFFF, now we
    // use 0x0000 for everything invalid.
    if rt != SLRefType::REF_VEHICLE_OLD {
        index = index.wrapping_sub(1);
    }

    if rt == SLRefType::REF_VEHICLE || rt == SLRefType::REF_VEHICLE_OLD {
        // `Vehicle::IsValidID(index) ? Vehicle::Get(index) : nullptr` on the full-width index,
        // resolved to the vehicle's record.
        // SAFETY: The scheduler table's process-lifetime pool descriptor; nothing mutates the
        // pool while the pointers are fixed.
        let record = unsafe {
            order_sl::orders(services)
                .scheduler()
                .pool()
                .resolve_saveload_record(index.wrapping_add(1))
        };
        return match record {
            Ok(record) => Ok(record.cast()),
            Err(_) => Err(corrupt("Referencing invalid Vehicle")),
        };
    }
    if rt == SLRefType::REF_ORDERLIST {
        // `OrderList::IsValidID(index) ? OrderList::Get(index) : nullptr` on the full-width
        // index, resolved to the list's record.
        // SAFETY: The orders table's process-lifetime pool descriptor; nothing mutates the
        // pool while the pointers are fixed.
        let record = unsafe {
            order_sl::orders(services)
                .pool()
                .resolve_saveload_record(index.wrapping_add(1))
        };
        return match record {
            Ok(record) => Ok(record.cast()),
            Err(_) => Err(corrupt("Referencing invalid OrderList")),
        };
    }
    if rt == SLRefType::REF_ENGINE_RENEWS {
        // `EngineRenew::IsValidID(index) ? EngineRenew::Get(index) : nullptr` on the
        // full-width index, resolved to the renewal's record.
        // SAFETY: The group table's process-lifetime pool descriptor; nothing mutates the
        // pool while the pointers are fixed.
        let record = unsafe {
            crate::autoreplace_base::pool(autoreplace_sl::groups(services))
                .resolve_saveload_record(index.wrapping_add(1))
        };
        return match record {
            Ok(record) => Ok(record.cast()),
            Err(_) => Err(corrupt("Referencing invalid EngineRenew")),
        };
    }
    if rt == SLRefType::REF_ROADSTOPS {
        return record_reference(&crate::roadstop_base::ROADSTOP_POOL, index);
    }
    if rt == SLRefType::REF_CARGO_PACKET {
        return record_reference(&crate::cargopacket::CARGOPACKET_POOL, index);
    }
    if rt == SLRefType::REF_LINK_GRAPH || rt == SLRefType::REF_LINK_GRAPH_JOB {
        // `T::IsValidID(index) ? T::Get(index) : nullptr` on the full-width index, resolved
        // to the record.
        let schedule = linkgraph_sl::schedule(services);
        // SAFETY: The schedule table's process-lifetime pool descriptors; nothing mutates the
        // pools while the pointers are fixed.
        let (record, kind) = unsafe {
            if rt == SLRefType::REF_LINK_GRAPH {
                (
                    schedule
                        .graphs()
                        .pool()
                        .resolve_saveload_record(index.wrapping_add(1))
                        .map(<*mut crate::linkgraph::live::LinkGraph>::cast::<c_void>),
                    "LinkGraph",
                )
            } else {
                (
                    schedule
                        .job_pool()
                        .resolve_saveload_record(index.wrapping_add(1))
                        .map(<*mut crate::linkgraph::job::LinkGraphJob>::cast::<c_void>),
                    "LinkGraphJob",
                )
            }
        };
        return record.map_err(|_index| corrupt(format!("Referencing invalid {kind}")));
    }
    if rt == SLRefType::REF_STATION {
        // The whole index is tested before it narrows to a `StationID`.
        return Station::resolve_saveload_ref(shared_services(services), index.wrapping_add(1))
            .map(<*mut BaseStation>::cast::<c_void>)
            .map_err(|_index| corrupt("Referencing invalid Station".to_owned()));
    }
    if rt == SLRefType::REF_TOWN {
        return record_reference(&TOWN_POOL, index);
    }
    let (get, kind) = match rt {
        SLRefType::REF_STORAGE => (services.persistent_storage_get, "PersistentStorage"),
        _ => not_reached(services),
    };
    let obj = get(index);
    if obj.is_null() {
        return Err(corrupt(format!("Referencing invalid {kind}")));
    }
    Ok(obj)
}

/// `SlSaveLoadRef`: handle conversion for references.
///
/// The game passes a `ptr` that points to a pointer field, which holds an index between load
/// and pointer fixing.
fn save_load_ref(services: &OpenTTDSaveLoadServices, ptr: *mut c_void, conv: VarType) -> Status {
    let ptr = ptr.cast::<*mut c_void>();
    // `(SLRefType)conv` narrows to the enum's byte.
    let rt = SLRefType(conv as u8);
    match action() {
        SaveLoadAction::SLA_SAVE => {
            // SAFETY: The pointer the game passes, as documented above.
            let obj = unsafe { ptr.read_unaligned() };
            write_uint32(reference_to_int(services, obj, rt) as u32);
        }
        SaveLoadAction::SLA_LOAD_CHECK | SaveLoadAction::SLA_LOAD => {
            let index = if version_before(SaveLoadVersion::SLV_69) {
                usize::from(read_uint16(services)?)
            } else {
                read_uint32(services)? as usize
            };
            // SAFETY: The pointer the game passes, as documented above; size_t and pointers have the same size.
            unsafe { ptr.cast::<usize>().write_unaligned(index) };
        }
        SaveLoadAction::SLA_PTRS => {
            // SAFETY: The pointer the game passes, as documented above.
            let index = unsafe { ptr.cast::<usize>().read_unaligned() };
            let obj = int_to_reference(services, index, rt)?;
            // SAFETY: The pointer the game passes, as documented above.
            unsafe { ptr.write_unaligned(obj) };
        }
        // SAFETY: The pointer the game passes, as documented above.
        SaveLoadAction::SLA_NULL => unsafe { ptr.write_unaligned(std::ptr::null_mut()) },
        _ => not_reached(services),
    }
    Ok(())
}

/// `SlCalcStdStringLen`: the gross length of the string that it will occupy in the
/// savegame, including the length that the index will occupy.
fn calc_std_string_len(services: &OpenTTDSaveLoadServices, ptr: *const c_void) -> usize {
    let mut len = 0;
    (unsafe { &*services.shared }.string_data)(ptr, &raw mut len);
    len + gamma_length(len) as usize
}

/// The bytes of the `std::string` at `ptr`, live until a native call changes the string.
///
/// # Safety
/// The caller ends the borrow before any native call.
unsafe fn string_view(services: &OpenTTDSaveLoadServices, ptr: *const c_void) -> &[u8] {
    let mut len = 0;
    // SAFETY: `services.shared` is the process-wide shared table, live for the whole program.
    let data = (unsafe { &*services.shared }.string_data)(ptr, &raw mut len);
    // SAFETY: `string_data` returns the string's live bytes; the caller's contract.
    unsafe { crate::utf8::borrow(data, len) }
}

/// A copy of the bytes of the `std::string` at `ptr`, as a `std::map` key copies them.
fn string_bytes(services: &OpenTTDSaveLoadServices, ptr: *const c_void) -> Vec<u8> {
    // SAFETY: The bytes are copied before any native call.
    unsafe { string_view(services, ptr) }.to_vec()
}

/// `size()` of the `std::string` at `ptr`.
fn string_len(services: &OpenTTDSaveLoadServices, ptr: *const c_void) -> usize {
    // SAFETY: Only the length is read.
    unsafe { string_view(services, ptr) }.len()
}

/// `map.find(*ptr)`: the entry `map` keys by the bytes of the `std::string` at `ptr`.
fn find_string<'m, V>(
    services: &OpenTTDSaveLoadServices,
    map: &'m std::collections::BTreeMap<Vec<u8>, V>,
    ptr: *const c_void,
) -> Option<&'m V> {
    // SAFETY: The bytes are only compared with the map's keys, before any native call.
    map.get(unsafe { string_view(services, ptr) })
}

/// `SlReadString`: read the given amount of bytes from the buffer into the string.
/// Does not perform any validation on validity of the string.
fn read_string(services: &OpenTTDSaveLoadServices, ptr: *mut c_void, length: usize) -> Status {
    let mut data = std::ptr::null_mut();
    if !(services.string_resize)(ptr, length, &raw mut data) {
        return Err(SL_STATUS_NATIVE);
    }
    copy_bytes(services, data, length)
}

/// The native diagnostic logs and assertions of `output`, an encoded fix of the `length`
/// bytes at `input`.
fn replay_encoded(
    services: &OpenTTDSaveLoadServices,
    input: *const u8,
    length: usize,
    output: &crate::encoded::Output,
) -> Status {
    let view = output.view();
    native((services.replay_encoded)(
        input,
        length,
        &raw const view,
        output.diagnostics().as_ptr(),
    ))
}

/// `FixSCCEncoded` and `FixSCCEncodedNegative` on the `std::string` at `ptr`: the string is
/// replaced, after the native diagnostic logs and assertions, only when the fix applies.
fn fix_encoded(
    services: &OpenTTDSaveLoadServices,
    ptr: *mut c_void,
    fix: impl FnOnce(&[u8]) -> crate::encoded::Output,
) -> Status {
    let mut len = 0;
    let data = (unsafe { &*services.shared }.string_data)(ptr, &raw mut len);
    // SAFETY: `string_data` returns the string's live bytes, unchanged until the resize.
    let output = fix(unsafe { crate::utf8::borrow(data, len) });
    if output.view().apply == 0 {
        return Ok(());
    }
    replay_encoded(services, data, len, &output)?;
    let bytes = output.into_bytes();
    let mut data = std::ptr::null_mut();
    if !(services.string_resize)(ptr, bytes.as_slice().len(), &raw mut data) {
        return Err(SL_STATUS_NATIVE);
    }
    let output = bytes.as_slice();
    // SAFETY: The resized string holds the output's length; the output is Rust-owned.
    unsafe { std::ptr::copy_nonoverlapping(output.as_ptr(), data, output.len()) };
    Ok(())
}

/// `FixSCCEncoded` and `FixSCCEncodedNegative` on the Rust string at `ptr`: the bytes are
/// replaced, after the native diagnostic logs and assertions, only when the fix applies.
///
/// # Safety
/// As [`rust_string`]. Each borrow of the string ends before the native replay.
unsafe fn fix_encoded_rust(
    services: &OpenTTDSaveLoadServices,
    ptr: *mut Vec<u8>,
    fix: impl FnOnce(&[u8]) -> crate::encoded::Output,
) -> Status {
    // SAFETY: The caller's contract; the borrow ends with the fix, which calls no native code.
    let output = fix(unsafe { (*ptr).as_slice() });
    if output.view().apply == 0 {
        return Ok(());
    }
    // SAFETY: As above; only the address and length are taken.
    let (data, len) = unsafe { ((*ptr).as_ptr(), (*ptr).len()) };
    replay_encoded(services, data, len, &output)?;
    // SAFETY: As above; the borrow starts after the native replay returned.
    let string = unsafe { &mut *ptr };
    string.clear();
    string.extend_from_slice(output.into_bytes().as_slice());
    Ok(())
}

/// `SlStdString`'s validation settings for `conv`.
fn validation_settings(conv: VarType) -> StringValidationSettings {
    let mut settings =
        StringValidationSettings::from_element(StringValidationSetting::ReplaceWithQuestionMark);
    if conv & VarType::from(VarTypes::SLF_ALLOW_CONTROL) != 0 {
        settings |=
            StringValidationSettings::from_element(StringValidationSetting::AllowControlCode);
    }
    if conv & VarType::from(VarTypes::SLF_ALLOW_NEWLINE) != 0 {
        settings |= StringValidationSettings::from_element(StringValidationSetting::AllowNewline);
    }
    if conv & VarType::from(VarTypes::SLF_REPLACE_TABCRLF) != 0 {
        settings |= StringValidationSettings::from_element(
            StringValidationSetting::ReplaceTabCrNlWithSpace,
        );
    }
    settings
}

/// `StrMakeValidInPlace(std::string &)` with `SlStdString`'s settings for `conv`: compact
/// the existing allocation in place.
fn make_valid(services: &OpenTTDSaveLoadServices, ptr: *mut c_void, conv: VarType) -> Status {
    let mut length = 0;
    let data = (unsafe { &*services.shared }.string_data)(ptr, &raw mut length).cast_mut();
    if length == 0 {
        return Ok(());
    }
    let written = make_valid_in(services, data, length, conv);
    // Every string borrow has ended before the native resize.
    let mut data = std::ptr::null_mut();
    if !(services.string_resize)(ptr, written, &raw mut data) {
        return Err(SL_STATUS_NATIVE);
    }
    Ok(())
}

/// The compaction of `StrMakeValidInPlace` with `SlStdString`'s settings for `conv`, over the
/// `length` bytes at `data`: returns the length of the valid string at its start.
fn make_valid_in(
    services: &OpenTTDSaveLoadServices,
    data: *mut u8,
    length: usize,
    conv: VarType,
) -> usize {
    let settings = validation_settings(conv);
    let mut consumed = 0;
    let mut written = 0;
    while consumed < length {
        // SAFETY: Each decision borrows the unread suffix only until the in-place write.
        let step = crate::string_validation::step(
            unsafe { crate::utf8::borrow(data.add(consumed), length - consumed) },
            settings,
        );
        consumed += step.consumed;
        if step.stopped != 0 {
            break;
        }
        if step.output.length != 0 {
            let write = crate::string_validation::write_plan(written, consumed, step.output.length);
            if write.accepted == 0 {
                not_reached(services);
            }
            // SAFETY: The original InPlaceBuilder capacity check accepted the write;
            // the output array is independent of the string.
            unsafe {
                std::ptr::copy_nonoverlapping(
                    step.output.bytes.as_ptr(),
                    data.add(written),
                    step.output.length,
                );
            }
            written = write.position;
        }
    }
    written
}

/// `SlStdString`: save/load a `std::string`; `conv` must be `SLE_FILE_STRING`.
fn std_string(services: &OpenTTDSaveLoadServices, ptr: *mut c_void, conv: VarType) -> Status {
    match action() {
        SaveLoadAction::SLA_SAVE => {
            let mut len = 0;
            let data = (unsafe { &*services.shared }.string_data)(ptr, &raw mut len);
            write_simple_gamma(len);
            copy_bytes(services, data.cast_mut(), len)?;
        }
        SaveLoadAction::SLA_LOAD_CHECK | SaveLoadAction::SLA_LOAD => {
            let len = read_simple_gamma(services)? as usize;
            if mem_type(conv) == VarTypes::SLE_VAR_NULL {
                return skip_bytes(services, len);
            }

            read_string(services, ptr, len)?;

            if conv & VarType::from(VarTypes::SLF_ALLOW_CONTROL) != 0 {
                if version_before(SaveLoadVersion::SLV_ENCODED_STRING_FORMAT) {
                    let fix_code = version_before(SaveLoadVersion::SLV_169);
                    fix_encoded(services, ptr, |src| {
                        crate::encoded::fix_scc_encoded(src, fix_code)
                    })?;
                }
                if version_before(SaveLoadVersion::SLV_FIX_SCC_ENCODED_NEGATIVE) {
                    fix_encoded(services, ptr, crate::encoded::fix_scc_encoded_negative)?;
                }
            }
            make_valid(services, ptr, conv)?;
        }
        SaveLoadAction::SLA_PTRS | SaveLoadAction::SLA_NULL => {}
        _ => not_reached(services),
    }
    Ok(())
}

/// `SlCalcStdStringLen` of a Rust table's string: the gross length of the string that it
/// will occupy in the savegame, including the length that the index will occupy.
///
/// # Safety
/// `ptr` addresses a live `Vec<u8>` that nothing else borrows for the call.
unsafe fn calc_rust_string_len(ptr: *const Vec<u8>) -> usize {
    // SAFETY: The caller's contract.
    let len = unsafe { (*ptr).len() };
    len + gamma_length(len) as usize
}

/// `SlStdString` of a Rust table's string, a `Vec<u8>`: save/load it; `conv` must be
/// `SLE_FILE_STRING`.
///
/// # Safety
/// `ptr` addresses a live `Vec<u8>` that nothing else borrows for the call, or is null for
/// a null-variable that is skipped.
unsafe fn rust_string(
    services: &OpenTTDSaveLoadServices,
    ptr: *mut Vec<u8>,
    conv: VarType,
) -> Status {
    // Each borrow of the string ends before the next call that can reach native code (the
    // filter's refill, the length check, the encoded replay or the native unreachable path),
    // which can unwind into crash reporting and reenter the codec.
    match action() {
        SaveLoadAction::SLA_SAVE => {
            // SAFETY: The caller's contract; only the address and length are taken.
            let (data, len) = unsafe { ((*ptr).as_mut_ptr(), (*ptr).len()) };
            write_simple_gamma(len);
            copy_bytes(services, data, len)?;
        }
        SaveLoadAction::SLA_LOAD_CHECK | SaveLoadAction::SLA_LOAD => {
            let len = read_simple_gamma(services)? as usize;
            if mem_type(conv) == VarTypes::SLE_VAR_NULL {
                return skip_bytes(services, len);
            }

            // `SlReadString`: the capacity check of `std::string::resize`, then the resize
            // before the read. Where the `Vec` cannot hold a length the native check allows,
            // the resize fails through the same native throw, as the original's allocation
            // throws.
            native((services.string_length_check)(len))?;
            // SAFETY: The caller's contract; the borrow ends with the reservation.
            let reserved = unsafe {
                let string = &mut *ptr;
                len <= string.len() || string.try_reserve(len - string.len()).is_ok()
            };
            if !reserved {
                native((services.string_length_check)(usize::MAX))?;
            }
            // SAFETY: As above; the borrow ends with the resize, before the read.
            let data = unsafe {
                let string = &mut *ptr;
                string.resize(len, 0);
                string.as_mut_ptr()
            };
            copy_bytes(services, data, len)?;

            if conv & VarType::from(VarTypes::SLF_ALLOW_CONTROL) != 0 {
                if version_before(SaveLoadVersion::SLV_ENCODED_STRING_FORMAT) {
                    let fix_code = version_before(SaveLoadVersion::SLV_169);
                    let fix = |src: &[u8]| crate::encoded::fix_scc_encoded(src, fix_code);
                    // SAFETY: The caller's contract.
                    unsafe { fix_encoded_rust(services, ptr, fix)? };
                }
                if version_before(SaveLoadVersion::SLV_FIX_SCC_ENCODED_NEGATIVE) {
                    let fix = crate::encoded::fix_scc_encoded_negative;
                    // SAFETY: The caller's contract.
                    unsafe { fix_encoded_rust(services, ptr, fix)? };
                }
            }
            // `StrMakeValidInPlace`, which compacts the string in place.
            // SAFETY: The caller's contract; only the address and length are taken.
            let (data, len) = unsafe { ((*ptr).as_mut_ptr(), (*ptr).len()) };
            let written = make_valid_in(services, data, len, conv);
            // SAFETY: As above; the borrow starts after the compaction returned.
            unsafe { (*ptr).truncate(written) };
        }
        SaveLoadAction::SLA_PTRS | SaveLoadAction::SLA_NULL => {}
        _ => not_reached(services),
    }
    Ok(())
}

/// `SlSetStructListLength`: set the length of this list.
fn set_struct_list_length(services: &OpenTTDSaveLoadServices, length: usize) {
    // Automatically calculate the length?
    if need_length() != NeedLength::NL_NONE {
        set_length(services, gamma_length(length) as usize);
        if need_length() == NeedLength::NL_CALCLENGTH {
            return;
        }
    }
    write_simple_gamma(length);
}

/// `SlGetStructListLength`: get the length of this list; if it exceeds the limit, error out.
fn get_struct_list_length(
    services: &OpenTTDSaveLoadServices,
    limit: usize,
) -> Result<usize, OpenTTDRustSaveLoadStatus> {
    let length = read_simple_gamma(services)? as usize;
    if length > limit {
        return Err(corrupt("List exceeds storage size".to_owned()));
    }
    Ok(length)
}

/// `SlAutolength`: run `proc_` twice, first to calculate the length of what it writes, then
/// to write it after that length.
pub(crate) fn autolength(
    services: &OpenTTDSaveLoadServices,
    mut proc_: impl FnMut() -> Status,
) -> Status {
    native_assert!(action() == SaveLoadAction::SLA_SAVE);

    // Tell it to calculate the length.
    shared(|s| {
        s.need_length = NeedLength::NL_CALCLENGTH.0;
        s.obj_len = 0;
    });
    proc_()?;

    // Setup length.
    let obj_len = shared(|s| {
        s.need_length = NeedLength::NL_WANTLENGTH.0;
        s.obj_len
    });
    set_length(services, obj_len);

    let start_pos = dumper_size();
    let expected_offs = start_pos.wrapping_add(shared(|s| s.obj_len));

    // And write the stuff.
    proc_()?;

    if expected_offs != dumper_size() {
        return Err(corrupt(format!(
            "Invalid chunk size when writing autolength block, expected {}, got {}",
            shared(|s| s.obj_len),
            dumper_size().wrapping_sub(start_pos)
        )));
    }
    Ok(())
}

pub(crate) fn status(result: Status) -> OpenTTDRustSaveLoadStatus {
    result.err().unwrap_or(SL_STATUS_OK)
}

/// Address of the shared codec state; it lives for the whole process.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_saveload_codec() -> *mut OpenTTDRustSaveLoadCodec {
    // SAFETY: Only the address of the static's field is taken; no borrow is created.
    unsafe { &raw mut (*CODEC.get()).shared }
}

/// Message of the last corruption the codec detected, valid until the next one.
///
/// # Safety
/// `length` is writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_saveload_error_message(length: *mut usize) -> *const u8 {
    codec(|c| {
        // SAFETY: The caller's contract.
        unsafe { *length = c.error.len() };
        c.error.as_ptr()
    })
}

/// `std::make_unique<ReadBuffer>(filter)`; native code keeps `filter` alive until
/// [`openttd_rust_saveload_reader_close`].
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_saveload_reader_open(filter: *mut c_void) {
    reader_open(filter);
}

/// `_sl.reader = nullptr`.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_saveload_reader_close() {
    reader_close();
}

/// `std::make_unique<MemoryDumper>()`.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_saveload_dumper_open() {
    dumper_open();
}

/// `_sl.dumper = nullptr`.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_saveload_dumper_close() {
    dumper_close();
}

/// `MemoryDumper::Flush` into the native `SaveFilter` `writer`.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_saveload_flush(
    services: &OpenTTDSaveLoadServices,
    writer: *mut c_void,
) -> OpenTTDRustSaveLoadStatus {
    status(flush(services, writer))
}

/// `SlIterateArray`.
///
/// # Safety
/// `index` is writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_saveload_iterate_array(
    services: &OpenTTDSaveLoadServices,
    index: *mut i32,
) -> OpenTTDRustSaveLoadStatus {
    status(iterate_array(services).map(|v| {
        // SAFETY: The caller's contract.
        unsafe { *index = v }
    }))
}

/// `ReadValue`.
///
/// # Safety
/// `ptr` points to a value of the memory type of `conv`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_saveload_read_value(
    services: &OpenTTDSaveLoadServices,
    ptr: *const c_void,
    conv: u32,
) -> i64 {
    read_value(services, ptr, conv)
}

/// `WriteValue`.
///
/// # Safety
/// `ptr` points to a value of the memory type of `conv`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_saveload_write_value(
    services: &OpenTTDSaveLoadServices,
    ptr: *mut c_void,
    conv: u32,
    val: i64,
) -> OpenTTDRustSaveLoadStatus {
    status(write_value(services, ptr, conv, val))
}

/// `SlCopy`.
///
/// # Safety
/// `object` holds `length` values of the memory type of `conv`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_saveload_copy(
    services: &OpenTTDSaveLoadServices,
    object: *mut c_void,
    length: usize,
    conv: u32,
) -> OpenTTDRustSaveLoadStatus {
    // SAFETY: The caller's contract.
    status(unsafe { copy(services, object, length, conv) })
}

/// `SlSetStructListLength`.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_saveload_set_struct_list_length(
    services: &OpenTTDSaveLoadServices,
    length: usize,
) {
    set_struct_list_length(services, length);
}

/// `SlGetStructListLength`.
///
/// # Safety
/// `length` is writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_saveload_get_struct_list_length(
    services: &OpenTTDSaveLoadServices,
    limit: usize,
    length: *mut usize,
) -> OpenTTDRustSaveLoadStatus {
    status(get_struct_list_length(services, limit).map(|v| {
        // SAFETY: The caller's contract.
        unsafe { *length = v }
    }))
}

/// `SlSetArrayIndex`.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_saveload_set_array_index(index: u32) {
    set_array_index(index);
}

/// `SlObject`: save, load or fix `object` with its table.
///
/// # Safety
/// `data` holds `count` live descriptors at the published stride, and `object` is the object
/// they describe (null for globals).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_saveload_object(
    services: &OpenTTDSaveLoadServices,
    object: *mut c_void,
    data: *const Descriptor,
    count: usize,
) -> OpenTTDRustSaveLoadStatus {
    status(object::object(
        services,
        object,
        View::Native(Table { data, count }),
    ))
}

/// `SlTableHeader`: when loading, `saveloads` (a `std::vector<SaveLoad>`) receives the table
/// to load with; `key` is a `std::string` the field names are read into.
///
/// # Safety
/// `data` holds `count` live descriptors at the published stride; `saveloads` and `key` are
/// live native objects of those types.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_saveload_table_header(
    services: &OpenTTDSaveLoadServices,
    data: *const Descriptor,
    count: usize,
    saveloads: *mut c_void,
    key: *mut c_void,
) -> OpenTTDRustSaveLoadStatus {
    status(header::table_header(
        services,
        View::Native(Table { data, count }),
        &mut header::Out::Native { saveloads, key },
    ))
}

/// `SlCompatTableHeader`, with the results of [`openttd_rust_saveload_table_header`].
///
/// # Safety
/// As [`openttd_rust_saveload_table_header`]; `compat` holds `compat_count` live compat
/// descriptors at the published stride.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_saveload_compat_table_header(
    services: &OpenTTDSaveLoadServices,
    data: *const Descriptor,
    count: usize,
    compat: *const CompatDescriptor,
    compat_count: usize,
    saveloads: *mut c_void,
    key: *mut c_void,
) -> OpenTTDRustSaveLoadStatus {
    status(header::compat_table_header(
        services,
        View::Native(Table { data, count }),
        CompatView::Native(CompatTable {
            data: compat,
            count: compat_count,
        }),
        &mut header::Out::Native { saveloads, key },
    ))
}

/// The registry of `count` chunk records at `chunks`.
///
/// # Safety
/// `chunks` holds `count` records that live, unchanged, for the process (`ChunkHandlers()`).
unsafe fn registry<'a>(chunks: *const Chunk, count: usize) -> &'a [Chunk] {
    // SAFETY: The caller's contract.
    unsafe { std::slice::from_raw_parts(chunks, count) }
}

/// `SlSaveChunks`.
///
/// # Safety
/// `chunks` holds the `count` records of the registry.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_saveload_save_chunks(
    services: &OpenTTDSaveLoadServices,
    chunks: *const Chunk,
    count: usize,
) -> OpenTTDRustSaveLoadStatus {
    // SAFETY: The caller's contract.
    status(chunks::save_chunks(services, unsafe {
        registry(chunks, count)
    }))
}

/// `SlLoadChunks`.
///
/// # Safety
/// `chunks` holds the `count` records of the registry.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_saveload_load_chunks(
    services: &OpenTTDSaveLoadServices,
    chunks: *const Chunk,
    count: usize,
) -> OpenTTDRustSaveLoadStatus {
    // SAFETY: The caller's contract.
    status(chunks::load_chunks(services, unsafe {
        registry(chunks, count)
    }))
}

/// `SlLoadCheckChunks`.
///
/// # Safety
/// `chunks` holds the `count` records of the registry.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_saveload_load_check_chunks(
    services: &OpenTTDSaveLoadServices,
    chunks: *const Chunk,
    count: usize,
) -> OpenTTDRustSaveLoadStatus {
    // SAFETY: The caller's contract.
    status(chunks::load_check_chunks(services, unsafe {
        registry(chunks, count)
    }))
}

/// `SlFixPointers`.
///
/// # Safety
/// `chunks` holds the `count` records of the registry.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_saveload_fix_pointers(
    services: &OpenTTDSaveLoadServices,
    chunks: *const Chunk,
    count: usize,
) -> OpenTTDRustSaveLoadStatus {
    // SAFETY: The caller's contract.
    status(chunks::fix_pointers(services, unsafe {
        registry(chunks, count)
    }))
}

/// `SlNullPointers`.
///
/// # Safety
/// `chunks` holds the `count` records of the registry.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_saveload_null_pointers(
    services: &OpenTTDSaveLoadServices,
    chunks: *const Chunk,
    count: usize,
) -> OpenTTDRustSaveLoadStatus {
    // SAFETY: The caller's contract.
    status(chunks::null_pointers(services, unsafe {
        registry(chunks, count)
    }))
}

/// The chunk `id` of the registry over the `count` native records at `chunks`. A probe names
/// only a registered chunk.
///
/// # Safety
/// As [`registry`].
unsafe fn registered<'a>(
    services: &OpenTTDSaveLoadServices,
    chunks: *const Chunk,
    count: usize,
    id: u32,
) -> chunks::Registered<'a> {
    // SAFETY: The caller's contract.
    chunks::find_chunk_handler(unsafe { registry(chunks, count) }, id)
        .unwrap_or_else(|| not_reached(services))
}

/// `SlLoadChunk` on the registered chunk `id`, for the native chunk probes alone.
///
/// # Safety
/// `chunks` holds the `count` records of the registry.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_saveload_load_chunk(
    services: &OpenTTDSaveLoadServices,
    chunks: *const Chunk,
    count: usize,
    id: u32,
) -> OpenTTDRustSaveLoadStatus {
    // SAFETY: The caller's contract.
    status(chunks::load_chunk(services, unsafe {
        registered(services, chunks, count, id)
    }))
}

/// `SlSaveChunk` on the registered chunk `id`, for the native chunk probes alone.
///
/// # Safety
/// `chunks` holds the `count` records of the registry.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_saveload_save_chunk(
    services: &OpenTTDSaveLoadServices,
    chunks: *const Chunk,
    count: usize,
    id: u32,
) -> OpenTTDRustSaveLoadStatus {
    // SAFETY: The caller's contract.
    status(chunks::save_chunk(services, unsafe {
        registered(services, chunks, count, id)
    }))
}

/// The ID of the registry's entry `index`, 0 past its end, and in `*native` whether the
/// entry names a native handler; for the native test that holds the registry to the records
/// of `ChunkHandlers()`.
///
/// # Safety
/// `native` addresses a writable byte.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_saveload_chunk_entry(index: usize, native: *mut u8) -> u32 {
    let (id, is_native) = chunks::entry(index);
    // SAFETY: The caller's contract.
    unsafe { native.write(u8::from(is_native)) };
    id
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDRustSaveLoadCodec" ["probe"] => OpenTTDRustSaveLoadCodec {
        read_cursor,
        read_end,
        write_cursor,
        write_end,
        obj_len,
        next_offs,
        array_index,
        last_array_index,
        version,
        minor_version,
        action,
        need_length,
        block_mode,
        expect_table_header,
    };
    "OpenTTDSaveLoadServices" ["probe"] => OpenTTDSaveLoadServices {
        shared,
        read,
        write,
        finish,
        orders,
        persistent_storage_get,
        persistent_storage_index,
        schedule,
        string_resize,
        replay_encoded,
        string_length_check,
        vector_length_check,
        chunk_fix_pointers,
        chunk_load,
        chunk_load_check,
        chunk_save,
        compat_name,
        compat_stride,
        containers,
        date_addresses,
        descriptor_name,
        descriptor_stride,
        load_check_grfconfig,
        load_check_map_size_x,
        load_check_map_size_y,
        native_exception,
        handler_compat_description,
        handler_description,
        handler_fix_pointers,
        handler_load,
        handler_load_check,
        handler_load_description,
        handler_save,
        header_append,
        header_append_null,
        header_append_unknown,
        header_items,
        header_sub_table,
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) static CODEC_TEST: crate::test_kit::FixtureLock =
        crate::test_kit::FixtureLock::new();

    extern "C" fn unused_read(_: *mut c_void, _: *mut u8, _: usize, _: *mut usize) -> bool {
        unreachable!("the test buffer holds every byte");
    }
    extern "C" fn unused_write(_: *mut c_void, _: *const u8, _: usize) -> bool {
        unreachable!("unused service")
    }
    extern "C" fn unused_filter(_: *mut c_void) -> bool {
        unreachable!("unused service")
    }
    extern "C" fn within_length(_: usize) -> bool {
        true
    }
    extern "C" fn within_vector_length(_: usize, _: usize) -> bool {
        true
    }
    extern "C" fn unused_load_description(_: *const Descriptor, _: *mut Table) {
        unreachable!("unused service")
    }
    extern "C" fn unused_get(_: usize) -> *mut c_void {
        unreachable!("unused service")
    }
    extern "C" fn unused_index(_: *const c_void) -> u32 {
        unreachable!("unused service")
    }
    extern "C" fn unused_resize(_: *mut c_void, _: usize, _: *mut *mut u8) -> bool {
        unreachable!("unused service")
    }
    extern "C" fn unused_replay(
        _: *const u8,
        _: usize,
        _: *const crate::encoded::View,
        _: *const crate::encoded::Diagnostic,
    ) -> bool {
        unreachable!("unused service")
    }
    extern "C" fn unused_chunk(_: *const ChunkHandler) -> bool {
        unreachable!("unused service")
    }
    extern "C" fn unused_chunk_len(_: *const ChunkHandler, _: usize) -> bool {
        unreachable!("unused service")
    }
    extern "C" fn unused_compat(_: *const Descriptor, _: *mut CompatTable) -> bool {
        unreachable!("unused service")
    }
    extern "C" fn unused_description(_: *const Descriptor, _: *mut Table) -> bool {
        unreachable!("unused service")
    }
    extern "C" fn unused_handler(_: *const Descriptor, _: *mut c_void) -> bool {
        unreachable!("unused service")
    }
    extern "C" fn unused_append(_: *mut c_void, _: *const Descriptor) -> bool {
        unreachable!("unused service")
    }
    extern "C" fn unused_append_null(
        _: *mut c_void,
        _: VarType,
        _: u16,
        _: SaveLoadVersion,
        _: SaveLoadVersion,
    ) -> bool {
        unreachable!("unused service")
    }
    extern "C" fn unused_append_unknown(
        _: *mut c_void,
        _: *mut c_void,
        _: SaveLoadType,
        _: VarType,
        _: u8,
    ) -> bool {
        unreachable!("unused service")
    }
    extern "C" fn unused_items(_: *mut c_void, _: *mut Table) {
        unreachable!("unused service")
    }
    extern "C" fn unused_sub_table(
        _: *const Descriptor,
        _: extern "C" fn(*mut c_void, *mut c_void) -> OpenTTDRustSaveLoadStatus,
        _: *mut c_void,
    ) -> OpenTTDRustSaveLoadStatus {
        unreachable!("unused service")
    }

    pub(super) const SERVICES: OpenTTDSaveLoadServices = OpenTTDSaveLoadServices {
        shared: std::ptr::null(),
        read: unused_read,
        write: unused_write,
        finish: unused_filter,
        orders: std::ptr::null(),
        persistent_storage_get: unused_get,
        persistent_storage_index: unused_index,
        schedule: std::ptr::null(),
        string_resize: unused_resize,
        replay_encoded: unused_replay,
        string_length_check: within_length,
        vector_length_check: within_vector_length,
        chunk_fix_pointers: unused_chunk,
        chunk_load: unused_chunk,
        chunk_load_check: unused_chunk_len,
        chunk_save: unused_chunk,
        compat_name: 0,
        compat_stride: 0,
        containers: std::ptr::null(),
        date_addresses: std::ptr::null(),
        descriptor_name: 0,
        descriptor_stride: 0,
        load_check_grfconfig: std::ptr::null_mut(),
        load_check_map_size_x: std::ptr::null_mut(),
        load_check_map_size_y: std::ptr::null_mut(),
        native_exception: std::ptr::null_mut(),
        handler_compat_description: unused_compat,
        handler_description: unused_description,
        handler_fix_pointers: unused_handler,
        handler_load: unused_handler,
        handler_load_check: unused_handler,
        handler_load_description: unused_load_description,
        handler_save: unused_handler,
        header_append: unused_append,
        header_append_null: unused_append_null,
        header_append_unknown: unused_append_unknown,
        header_items: unused_items,
        header_sub_table: unused_sub_table,
    };

    /// Decode `bytes` from an in-place read buffer; returns the value and the bytes read.
    fn read_gamma(bytes: &mut [u8]) -> (Result<u32, OpenTTDRustSaveLoadStatus>, usize) {
        let start = bytes.as_mut_ptr();
        shared(|s| {
            s.read_cursor = start;
            // SAFETY: One past the end of `bytes`.
            s.read_end = unsafe { start.add(bytes.len()) };
        });
        let value = read_simple_gamma(&SERVICES);
        let used = shared(|s| s.read_cursor as usize - start as usize);
        shared(|s| {
            (s.read_cursor, s.read_end) = (std::ptr::null_mut(), std::ptr::null_mut());
        });
        (value, used)
    }

    /// `SlAutolength`: the length the first pass counts is written before what the second
    /// pass writes, and `SaveEmpty` counts its byte on the first pass and writes it on the
    /// second; a second pass that writes another length fails, naming both lengths.
    #[test]
    fn autolength_writes_the_counted_length_and_checks_it() {
        let codec = test_codec::TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
        let riff = || shared(|s| s.block_mode = ChunkType::CH_RIFF.0);
        let (status, bytes) = codec.write(|services| {
            riff();
            autolength(services, || crate::script_instance::save_empty(services))
        });
        assert_eq!(status, Ok(()));
        assert_eq!(bytes, [0, 0, 0, 1, 0]);

        let mut pass = 0;
        let (status, bytes) = codec.write(|services| {
            riff();
            autolength(services, || {
                pass += 1;
                for _ in 0..pass {
                    crate::script_instance::save_empty(services)?;
                }
                Ok(())
            })
        });
        assert_eq!(status, Err(SL_STATUS_CORRUPT));
        assert_eq!(bytes, [0, 0, 0, 1, 0, 0]);
        assert_eq!(
            super::codec(|c| std::mem::take(&mut c.error)),
            b"Invalid chunk size when writing autolength block, expected 1, got 2"
        );
    }

    /// The gamma encoding of `saveload.cpp`, including the 4- and 5-byte forms that need a
    /// length of 2 MiB or more and that no regression save reaches.
    #[test]
    fn gamma_follows_the_documented_encoding() {
        let _lock = CODEC_TEST.lock();
        let table: &[(usize, &[u8])] = &[
            (0, &[0x00]),
            (0x7F, &[0x7F]),
            (0x80, &[0x80, 0x80]),
            (0x3FFF, &[0xBF, 0xFF]),
            (0x4000, &[0xC0, 0x40, 0x00]),
            (0x1F_FFFF, &[0xDF, 0xFF, 0xFF]),
            (0x20_0000, &[0xE0, 0x20, 0x00, 0x00]),
            (0x0FFF_FFFF, &[0xEF, 0xFF, 0xFF, 0xFF]),
            (0x1000_0000, &[0xF0, 0x10, 0x00, 0x00, 0x00]),
            (0x1234_5678, &[0xF0, 0x12, 0x34, 0x56, 0x78]),
            (0xFFFF_FFFF, &[0xF0, 0xFF, 0xFF, 0xFF, 0xFF]),
        ];
        for &(value, bytes) in table {
            assert_eq!(
                gamma_length(value) as usize,
                bytes.len(),
                "length of {value:#x}"
            );

            let mut out = [0u8; 8];
            let start = out.as_mut_ptr();
            shared(|s| {
                s.write_cursor = start;
                // SAFETY: One past the end of `out`.
                s.write_end = unsafe { start.add(out.len()) };
            });
            write_simple_gamma(value);
            let written = shared(|s| s.write_cursor as usize - start as usize);
            shared(|s| {
                (s.write_cursor, s.write_end) = (std::ptr::null_mut(), std::ptr::null_mut());
            });
            assert_eq!(&out[..written], bytes, "encoding of {value:#x}");

            let mut input = bytes.to_vec();
            let (decoded, used) = read_gamma(&mut input);
            assert_eq!(decoded.ok(), Some(value as u32), "decoding of {value:#x}");
            assert_eq!(used, bytes.len(), "bytes read for {value:#x}");
        }

        // The reader accepts non-minimal forms and ignores the 5-byte prefix's low bits.
        for (mut bytes, value) in [
            (vec![0x80, 0x05], 5),
            (vec![0xE0, 0x00, 0x00, 0x7F], 0x7F),
            (vec![0xF7, 0x12, 0x34, 0x56, 0x78], 0x1234_5678),
        ] {
            let len = bytes.len();
            assert_eq!(read_gamma(&mut bytes), (Ok(value), len));
        }

        // A sixth form is corrupt after reading only its prefix.
        for prefix in [0xF8, 0xFF] {
            let (decoded, used) = read_gamma(&mut [prefix, 0, 0, 0, 0]);
            assert_eq!((decoded, used), (Err(SL_STATUS_CORRUPT), 1));
            assert_eq!(
                super::codec(|c| std::mem::take(&mut c.error)),
                b"Unsupported gamma"
            );
        }
    }

    /// Native failures return to the facade before any read or further string operation.
    #[test]
    fn native_string_failures_return_to_the_facade() {
        extern "C" fn fail_resize(_: *mut c_void, _: usize, _: *mut *mut u8) -> bool {
            false
        }
        extern "C" fn encoded_data(_: *const c_void, length: *mut usize) -> *const u8 {
            const INPUT: &[u8] = b"\xee\x80\x80";
            // SAFETY: The codec supplies its writable length output.
            unsafe { *length = INPUT.len() };
            INPUT.as_ptr()
        }
        extern "C" fn fail_replay(
            _: *const u8,
            _: usize,
            _: *const crate::encoded::View,
            _: *const crate::encoded::Diagnostic,
        ) -> bool {
            false
        }
        extern "C" fn mutable_data(ptr: *const c_void, length: *mut usize) -> *const u8 {
            // SAFETY: This case supplies a live one-byte array and the codec supplies length.
            unsafe { *length = 1 };
            ptr.cast()
        }
        extern "C" fn unused_random(_: *mut c_void) -> u32 {
            unreachable!()
        }
        let _lock = CODEC_TEST.lock();
        let mut shared_services = crate::services::fixture(std::ptr::null_mut(), unused_random);
        shared_services.string_data = encoded_data;
        let services = OpenTTDSaveLoadServices {
            shared: &raw const shared_services,
            string_resize: fail_resize,
            replay_encoded: fail_replay,
            ..SERVICES
        };
        assert_eq!(
            read_string(&services, std::ptr::null_mut(), 10),
            Err(SL_STATUS_NATIVE)
        );
        // SAFETY: SLE_VAR_NAME delegates to the failing native resize without dereferencing
        // ptr.
        assert_eq!(
            write_value(
                &services,
                std::ptr::null_mut(),
                VarType::from(VarTypes::SLE_VAR_NAME),
                0,
            ),
            Err(SL_STATUS_NATIVE)
        );
        assert_eq!(
            fix_encoded(&services, std::ptr::null_mut(), |src| {
                crate::encoded::fix_scc_encoded(src, false)
            }),
            Err(SL_STATUS_NATIVE)
        );
        shared_services.string_data = mutable_data;
        let services = OpenTTDSaveLoadServices {
            shared: &raw const shared_services,
            ..services
        };
        let mut text = *b"x";
        assert_eq!(
            make_valid(&services, text.as_mut_ptr().cast(), 0),
            Err(SL_STATUS_NATIVE)
        );
        assert_eq!(&text, b"x");
    }

    /// `SlLoadChunk` on a table chunk whose data starts with the array terminator, read
    /// from an in-place buffer: its status and the corruption message.
    fn load_table_without_header() -> (Status, Vec<u8>) {
        let mut bytes = [ChunkType::CH_TABLE.0, 0];
        let start = bytes.as_mut_ptr();
        shared(|s| {
            s.read_cursor = start;
            // SAFETY: One past the end of `bytes`.
            s.read_end = unsafe { start.add(bytes.len()) };
            s.next_offs = 0;
        });
        let chunk = Chunk {
            id: u32::from_be_bytes(*b"SIGN"),
            r#type: ChunkType::CH_TABLE,
            load_check: false,
            handler: std::ptr::null(),
        };
        let result = chunks::load_chunk(&SERVICES, chunks::Registered::Native(&chunk));
        shared(|s| (s.read_cursor, s.read_end) = (std::ptr::null_mut(), std::ptr::null_mut()));
        (result, codec(|c| std::mem::take(&mut c.error)))
    }

    /// Where the native build does not assert, `SlIterateArray` returns the terminator and
    /// `SlLoadChunk` rejects the chunk, as the original does with `NDEBUG`.
    #[test]
    fn table_chunk_without_header_is_corrupt_without_assertions() {
        extern "C" fn fails(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
            panic!("an assertion was evaluated and failed");
        }
        if crate::services_assert::isolate_test_check(
            "saveload::tests::table_chunk_without_header_is_corrupt_without_assertions",
            fails,
        ) {
            return;
        }
        crate::services_assert::bind_test_table(crate::test_tables::SHARED.not_reached, false);
        assert_eq!(
            load_table_without_header(),
            (
                Err(SL_STATUS_CORRUPT),
                b"Table chunk without header".to_vec()
            )
        );
    }

    /// Where the native build asserts, the same chunk fails `SlIterateArray`'s assertion on
    /// the expected table header; a policy that continues then rejects the chunk.
    #[test]
    fn table_chunk_without_header_fails_the_header_assertion() {
        if crate::services_assert::isolate_test_record(
            "saveload::tests::table_chunk_without_header_fails_the_header_assertion",
        ) {
            return;
        }
        assert_eq!(
            load_table_without_header(),
            (
                Err(SL_STATUS_CORRUPT),
                b"Table chunk without header".to_vec()
            )
        );
        let failures = crate::services_assert::failures();
        assert_eq!(failures.len(), 1);
        assert_eq!(failures[0].expression, "!shared(|s| s.expect_table_header)");
    }
}
