/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `newgrf_spritegroup.h` and `newgrf_spritegroup.cpp`: handling of primarily `NewGRF` Action 2.
//!
//! # The sprite groups and their pool
//!
//! Each group kind is a record that starts with the [`SpriteGroup`] header, defined here once
//! with generated C++ declarations; the header's `kind` stands for the original's virtual
//! table, and a pointer to a kind is the address of its header. The sprite-group pool is a
//! process-wide [`PoolCore`] owner whose items are these records: [`allocate_group`] is the
//! original's `new T(...)`, [`destroy_group`] its `delete`, and [`clean_pool`] its `CleanPool`,
//! which C++'s `PoolBase` facade reaches for `PoolBase::Clean`. Action 2 builds the groups in
//! place, and the resolver and the drawing read their fields in place.
//!
//! # The resolver record
//!
//! [`ResolverObject`] is the original's `ResolverObject` as one record that both languages use
//! in place. A Rust caller builds it on its own stack through a feature's resolver type; the
//! C++ `ResolverObject` embeds it and reaches it through its active-record pointer. Its
//! [`ResolverScopes`] stand for the original's virtual `GetScope` and `ResolveReal`: the
//! object's class and its scopes as [`ScopeResolver`] values, which a feature's method binds
//! when it starts an evaluation, and `resolver_binding` binds for a C++-built object at each
//! C++ entry.
//!
//! Each feature's function takes the record and its own Rust state. The same body serves a
//! Rust-built and a C++-built object. An airport, industries, object, station or road stop
//! resolver's town scope is built on first use: a Rust-built object holds it in its own
//! member, which `scopes.state` reaches; a C++-built one in its
//! `std::optional<TownScopeResolver>`, through `existing_town` and `make_town`.
//!
//! The `native` slot, the nested export `openttd_rust_spritegroup_resolve` and the C++ view
//! of a Rust-built record serve the fixtures' own C++ groups (`NativeSpriteGroup`, of kind
//! `NATIVE`, unpooled, which retire with the last fixture that derives from it, #736), which
//! take a C++ `ResolverObject`; `resolver_binding` and `scope_binding` serve the C++-built
//! objects.
//!
//! # Contract
//!
//! Every entry holds the game-state mutex. A record, its scopes' state and its groups are
//! live for the evaluation; groups are built by Action 2 during loading and live until the
//! pool is cleaned, so no call inside an evaluation grows a group's vectors or frees a group,
//! and each group member is read by a field-sized load through the group's pointer. A scope, procedure, storage or profiler call may
//! reenter the evaluator with the same record, so every access to the record is a
//! field-sized load or store through its pointer and no Rust reference to it lives across
//! such a call.
use crate::bitmath_func::gb;
use crate::cargo_type::CargoType;
use crate::debug::debug;
use crate::game_state::GameState;
use crate::industry_type::{INDUSTRY_NUM_INPUTS, INDUSTRY_NUM_OUTPUTS};
use crate::industrytype::NativeVec;
use crate::newgrf::{GRFFile, GRFFileRef, GrfSpecFeature};
use crate::newgrf_callbacks::{CALLBACK_FAILED, CallbackID};
use crate::newgrf_commons::{
    NewGRFSpriteLayout, SpriteLayoutOffsets, SpriteLayoutProcessor, get_construction_stage_offset,
    needs_preprocessing,
};
use crate::newgrf_profiling;
use crate::newgrf_storage::TemporaryStorageArray;
use crate::pool::{NativeOps, PoolConfig, PoolCore, TypedPool};
use crate::services_assert;
use crate::services_assert::native_assert;
use crate::town::resolver::RustTownHolder;
use crate::witness;
use std::ffi::c_void;
use std::marker::PhantomData;
use std::ptr;

/// `ResolverObject::temp_store`.
static TEMP_STORE: GameState<TemporaryStorageArray<0x110>> =
    GameState::new(TemporaryStorageArray::new());

/// `ResolverObject::GetRegister`: gets the value of a so-called newgrf "register".
/// @param i index of the register
/// @return the value of the register
/// @pre i < 0x110
#[expect(unsafe_code, reason = "a load from the process-wide temporary storage")]
pub(crate) fn get_register(i: u32) -> i32 {
    // SAFETY: game state, under the mutex; the borrow ends with the load.
    unsafe { (*TEMP_STORE.get()).get_value(i) }
}

/// `ResolverObject::SetRegister`: sets the value of a so-called newgrf "register".
/// @param i index of the register
/// @param value the value of the register
/// @pre i < 0x110
#[expect(unsafe_code, reason = "a store to the process-wide temporary storage")]
pub(crate) fn set_register(i: u32, value: i32) {
    // SAFETY: game state, under the mutex; the borrow ends with the store.
    unsafe { (*TEMP_STORE.get()).store_value(i, value) };
}

/// `ResolverObject::GetRegister`, for C++ resolvers.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_storage_temp_get(i: u32) -> i32 {
    get_register(i)
}

/// `ResolverObject::SetRegister`, for C++ resolvers.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_storage_temp_store(i: u32, value: i32) {
    set_register(i, value);
}

/// The C++ `ResolverObject` that embeds a record.
#[repr(C)]
#[derive(Debug)]
pub struct NativeResolverObject {
    _private: [u8; 0],
}

/// A C++ `ScopeResolver`.
#[repr(C)]
#[derive(Debug)]
pub struct NativeScopeResolver {
    _private: [u8; 0],
}

/// `SpriteGroupID`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SpriteGroupID(u32);
crate::strong_typedef_type::impl_base!(SpriteGroupID, u32);

impl SpriteGroupID {
    /// `PoolID::Begin()`.
    pub const Begin: Self = Self(0);
    /// `PoolID::End()`: 2^30 sprite groups. `SPRITE_WIDTH` is 24. ECS has roughly 30 sprite
    /// groups per real sprite. Adding an 'extra' margin would be assuming 64 sprite groups per
    /// real sprite. 64 = 2^6, so 2^30 should be enough (for now).
    pub const End: Self = Self(1 << 30);
    /// `PoolID::Invalid()`.
    pub const Invalid: Self = Self(0xFFFF_FFFF);
}

crate::pool::pool_id!(SpriteGroupID);

/// `CallbackResult`.
pub type CallbackResult = u16;

/// `SpriteGroup::Kind`: the kind of a group's record.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpriteGroupKind(pub u8);

impl SpriteGroupKind {
    /// `RealSpriteGroup`.
    pub const REAL: Self = Self(0);
    /// `DeterministicSpriteGroup`.
    pub const DETERMINISTIC: Self = Self(1);
    /// `RandomizedSpriteGroup`.
    pub const RANDOMIZED: Self = Self(2);
    /// `CallbackResultSpriteGroup`.
    pub const CALLBACK: Self = Self(3);
    /// `ResultSpriteGroup`.
    pub const RESULT: Self = Self(4);
    /// `TileLayoutSpriteGroup`.
    pub const LAYOUT: Self = Self(5);
    /// `IndustryProductionSpriteGroup`.
    pub const PRODUCTION: Self = Self(6);
    /// A fixture's `NativeSpriteGroup`, which resolves through its own virtual `Resolve`.
    pub const NATIVE: Self = Self(7);
}

/// Shared by deterministic and random groups.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VarSpriteGroupScope(u8);
crate::enum_type::impl_underlying!(VarSpriteGroupScope, u8);

impl VarSpriteGroupScope {
    /// The first scope.
    pub const VSG_BEGIN: Self = Self(0);
    /// Resolved object itself
    pub const VSG_SCOPE_SELF: Self = Self::VSG_BEGIN;
    /// Related object of the resolved one
    pub const VSG_SCOPE_PARENT: Self = Self(1);
    /// Relative position (vehicles only)
    pub const VSG_SCOPE_RELATIVE: Self = Self(2);
    /// One past the last scope.
    pub const VSG_END: Self = Self(3);
}

/// `DeterministicSpriteGroupSize`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeterministicSpriteGroupSize(u8);
crate::enum_type::impl_underlying!(DeterministicSpriteGroupSize, u8; to_underlying, #[cfg(test)] from_underlying);

impl DeterministicSpriteGroupSize {
    /// A byte.
    pub const DSG_SIZE_BYTE: Self = Self(0);
    /// A word.
    pub const DSG_SIZE_WORD: Self = Self(1);
    /// A double word.
    pub const DSG_SIZE_DWORD: Self = Self(2);
}

/// `DeterministicSpriteGroupAdjustType`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeterministicSpriteGroupAdjustType(u8);
crate::enum_type::impl_underlying!(DeterministicSpriteGroupAdjustType, u8; from_underlying);

impl DeterministicSpriteGroupAdjustType {
    /// No division or modulo.
    pub const DSGA_TYPE_NONE: Self = Self(0);
    /// Division.
    pub const DSGA_TYPE_DIV: Self = Self(1);
    /// Modulo.
    pub const DSGA_TYPE_MOD: Self = Self(2);
}

/// `DeterministicSpriteGroupAdjustOperation`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeterministicSpriteGroupAdjustOperation(u8);
crate::enum_type::impl_underlying!(DeterministicSpriteGroupAdjustOperation, u8; from_underlying);

impl DeterministicSpriteGroupAdjustOperation {
    /// a + b
    pub const DSGA_OP_ADD: Self = Self(0);
    /// a - b
    pub const DSGA_OP_SUB: Self = Self(1);
    /// (signed) min(a, b)
    pub const DSGA_OP_SMIN: Self = Self(2);
    /// (signed) max(a, b)
    pub const DSGA_OP_SMAX: Self = Self(3);
    /// (unsigned) min(a, b)
    pub const DSGA_OP_UMIN: Self = Self(4);
    /// (unsigned) max(a, b)
    pub const DSGA_OP_UMAX: Self = Self(5);
    /// (signed) a / b
    pub const DSGA_OP_SDIV: Self = Self(6);
    /// (signed) a % b
    pub const DSGA_OP_SMOD: Self = Self(7);
    /// (unsigned) a / b
    pub const DSGA_OP_UDIV: Self = Self(8);
    /// (unsigned) a & b
    pub const DSGA_OP_UMOD: Self = Self(9);
    /// a * b
    pub const DSGA_OP_MUL: Self = Self(10);
    /// a & b
    pub const DSGA_OP_AND: Self = Self(11);
    /// a | b
    pub const DSGA_OP_OR: Self = Self(12);
    /// a ^ b
    pub const DSGA_OP_XOR: Self = Self(13);
    /// store a into temporary storage, indexed by b. return a
    pub const DSGA_OP_STO: Self = Self(14);
    /// return b
    pub const DSGA_OP_RST: Self = Self(15);
    /// store a into persistent storage, indexed by b, return a
    pub const DSGA_OP_STOP: Self = Self(16);
    /// rotate a b positions to the right
    pub const DSGA_OP_ROR: Self = Self(17);
    /// (signed) comparison (a < b -> 0, a == b = 1, a > b = 2)
    pub const DSGA_OP_SCMP: Self = Self(18);
    /// (unsigned) comparison (a < b -> 0, a == b = 1, a > b = 2)
    pub const DSGA_OP_UCMP: Self = Self(19);
    /// a << b
    pub const DSGA_OP_SHL: Self = Self(20);
    /// (unsigned) a >> b
    pub const DSGA_OP_SHR: Self = Self(21);
    /// (signed) a >> b
    pub const DSGA_OP_SAR: Self = Self(22);
}

/// `RandomizedSpriteGroupCompareMode`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RandomizedSpriteGroupCompareMode(u8);
crate::enum_type::impl_underlying!(RandomizedSpriteGroupCompareMode, u8; to_underlying);

impl RandomizedSpriteGroupCompareMode {
    /// Any of the triggers.
    pub const RSG_CMP_ANY: Self = Self(0);
    /// All of the triggers.
    pub const RSG_CMP_ALL: Self = Self(1);
}

/// `ResolverResult`: the result of resolving sprite groups.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResolverResult {
    /// `std::monostate`: failure.
    Monostate,
    /// A callback result.
    CallbackResult(CallbackResult),
    /// A `ResultSpriteGroup`.
    ResultSpriteGroup(*const SpriteGroup),
    /// A `TileLayoutSpriteGroup`.
    TileLayoutSpriteGroup(*const SpriteGroup),
    /// An `IndustryProductionSpriteGroup`.
    IndustryProductionSpriteGroup(*const SpriteGroup),
}

/// The alternative of a [`ResultValue`].
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResultKind(pub u8);

impl ResultKind {
    /// `std::monostate`.
    pub const MONOSTATE: Self = Self(0);
    /// `CallbackResult`.
    pub const CALLBACK_RESULT: Self = Self(1);
    /// `const ResultSpriteGroup *`.
    pub const RESULT_SPRITE_GROUP: Self = Self(2);
    /// `const TileLayoutSpriteGroup *`.
    pub const TILE_LAYOUT_SPRITE_GROUP: Self = Self(3);
    /// `const IndustryProductionSpriteGroup *`.
    pub const INDUSTRY_PRODUCTION_SPRITE_GROUP: Self = Self(4);
}

/// [`ResolverResult`] at the exports and slots: the variant's index and its value.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ResultValue {
    /// The group of a group alternative.
    pub(crate) group: *const SpriteGroup,
    /// The value of a callback result.
    callback: CallbackResult,
    /// The alternative.
    pub(crate) kind: ResultKind,
}

impl From<ResolverResult> for ResultValue {
    fn from(result: ResolverResult) -> Self {
        let (kind, group, callback) = match result {
            ResolverResult::Monostate => (ResultKind::MONOSTATE, ptr::null(), 0),
            ResolverResult::CallbackResult(value) => {
                (ResultKind::CALLBACK_RESULT, ptr::null(), value)
            }
            ResolverResult::ResultSpriteGroup(group) => (ResultKind::RESULT_SPRITE_GROUP, group, 0),
            ResolverResult::TileLayoutSpriteGroup(group) => {
                (ResultKind::TILE_LAYOUT_SPRITE_GROUP, group, 0)
            }
            ResolverResult::IndustryProductionSpriteGroup(group) => {
                (ResultKind::INDUSTRY_PRODUCTION_SPRITE_GROUP, group, 0)
            }
        };
        Self {
            group,
            callback,
            kind,
        }
    }
}

impl From<ResultValue> for ResolverResult {
    fn from(value: ResultValue) -> Self {
        match value.kind {
            ResultKind::CALLBACK_RESULT => Self::CallbackResult(value.callback),
            ResultKind::RESULT_SPRITE_GROUP => Self::ResultSpriteGroup(value.group),
            ResultKind::TILE_LAYOUT_SPRITE_GROUP => Self::TileLayoutSpriteGroup(value.group),
            ResultKind::INDUSTRY_PRODUCTION_SPRITE_GROUP => {
                Self::IndustryProductionSpriteGroup(value.group)
            }
            _ => Self::Monostate,
        }
    }
}

/// The class of a [`ScopeResolver`]: which original subclass of `ScopeResolver` it is.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScopeClass(pub u8);

impl ScopeClass {
    /// `ScopeResolver` itself.
    pub const BASE: Self = Self(0);
    /// `VehicleScopeResolver`.
    pub const VEHICLE: Self = Self(1);
    /// `StationScopeResolver`.
    pub const STATION: Self = Self(2);
    /// `IndustriesScopeResolver`.
    pub const INDUSTRIES: Self = Self(3);
    /// `IndustryTileScopeResolver`.
    pub const INDUSTRY_TILE: Self = Self(4);
    /// `ObjectScopeResolver`.
    pub const OBJECT: Self = Self(5);
    /// `TownScopeResolver`.
    pub const TOWN: Self = Self(6);
    /// `AirportScopeResolver`.
    pub const AIRPORT: Self = Self(7);
    /// `CanalScopeResolver`.
    pub const CANAL: Self = Self(8);
    /// `RoadStopScopeResolver`.
    pub const ROAD_STOP: Self = Self(9);
    /// `HouseScopeResolver`.
    pub const HOUSE: Self = Self(10);
    /// `AirportTileScopeResolver`.
    pub const AIRPORT_TILE: Self = Self(11);
    /// `GenericScopeResolver`.
    pub const GENERIC: Self = Self(12);
    /// `BadgeScopeResolver`.
    pub const BADGE: Self = Self(13);
    /// `RailTypeScopeResolver`.
    pub const RAIL_TYPE: Self = Self(14);
    /// `RoadTypeScopeResolver`.
    pub const ROAD_TYPE: Self = Self(15);
}

/// The class of a [`ResolverObject`]: which original subclass of `ResolverObject` it is.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResolverClass(pub u8);

impl ResolverClass {
    /// `ResolverObject` itself.
    pub const BASE: Self = Self(0);
    /// `VehicleResolverObject`.
    pub const VEHICLE: Self = Self(1);
    /// `StationResolverObject`.
    pub const STATION: Self = Self(2);
    /// `IndustriesResolverObject`.
    pub const INDUSTRIES: Self = Self(3);
    /// `IndustryTileResolverObject`.
    pub const INDUSTRY_TILE: Self = Self(4);
    /// `CanalResolverObject`.
    pub const CANAL: Self = Self(5);
    /// `RoadStopResolverObject`.
    pub const ROAD_STOP: Self = Self(6);
    /// `HouseResolverObject`.
    pub const HOUSE: Self = Self(7);
    /// `TownResolverObject`.
    pub const TOWN: Self = Self(8);
    /// `AirportResolverObject`.
    pub const AIRPORT: Self = Self(9);
    /// `AirportTileResolverObject`.
    pub const AIRPORT_TILE: Self = Self(10);
    /// `GenericResolverObject`.
    pub const GENERIC: Self = Self(11);
    /// `ObjectResolverObject`.
    pub const OBJECT: Self = Self(12);
    /// `CargoResolverObject`.
    pub const CARGO: Self = Self(13);
    /// `BadgeResolverObject`.
    pub const BADGE: Self = Self(14);
    /// `RailTypeResolverObject`.
    pub const RAIL_TYPE: Self = Self(15);
    /// `RoadTypeResolverObject`.
    pub const ROAD_TYPE: Self = Self(16);
}

/// The Rust state of a scope, by its class.
#[repr(C)]
#[derive(Clone, Copy)]
pub union ScopeData {
    /// No state: the base class.
    pub none: *const c_void,
    /// `VehicleScopeResolver`.
    pub vehicle: *mut crate::newgrf_vehicle::VehicleScopeResolver,
    /// `IndustriesScopeResolver` and `IndustryTileScopeResolver`.
    pub industry: *const crate::industry::resolver::ResolverContext,
    /// `StationScopeResolver`.
    pub station: *mut crate::newgrf_station::StationScopeResolver,
    /// `ObjectScopeResolver`.
    pub object: *const crate::objects::ObjectScope,
    /// `TownScopeResolver`.
    pub town: *const crate::town::resolver::TownScope,
    /// `AirportScopeResolver`.
    pub airport: *const crate::newgrf_airport::AirportScopeResolver,
    /// `AirportTileScopeResolver`.
    pub airport_tile: *const crate::newgrf_airport::AirportTileScopeResolver,
    /// `HouseScopeResolver`.
    pub house: *const crate::town::resolver::HouseScope,
    /// `RoadStopScopeResolver`.
    pub roadstop: *mut crate::newgrf_roadstop::RoadStopScopeResolver,
    /// `GenericScopeResolver`.
    pub generic: *const crate::newgrf_generic::GenericScopeResolver,
    /// `BadgeScopeResolver`.
    pub badge: *const crate::newgrf_badge::BadgeScopeResolver,
    /// `CanalScopeResolver`.
    pub canal: *const crate::newgrf_canal::CanalScopeResolver<'static>,
    /// `RailTypeScopeResolver`.
    pub rail_type: *const crate::newgrf_railtype::RailTypeScopeResolver,
    /// `RoadTypeScopeResolver`.
    pub road_type: *const crate::newgrf_roadtype::RoadTypeScopeResolver,
}

crate::abi::shared_records! {
    fn abi_record;
    /// `ScopeResolver`: interface to query and set values specific to a single
    /// [`VarSpriteGroupScope`] (action 2 scope). Multiple of these are combined into a
    /// [`ResolverObject`] to allow access to different game entities from a `SpriteGroup`-chain
    /// (action 1-2-3 chain).
    #[derive(Clone, Copy)]
    "OpenTTDScopeResolver" ["spritegroup"] => pub struct ScopeResolver {
        /// The original subclass.
        pub scope_class: ScopeClass => "OpenTTDScopeClass",
        /// The subclass's Rust state.
        pub data: ScopeData => "const void *",
        /// The C++ `ScopeResolver` this value stands for, or null for a Rust-built object's
        /// scope.
        pub native: *mut NativeScopeResolver => "ScopeResolver *",
    }
    /// The object's class and its scopes: what the original's `GetScope`, `ResolveReal`,
    /// `GetFeature` and `GetDebugID` overrides reach.
    #[derive(Clone, Copy)]
    "OpenTTDResolverScopes" ["spritegroup"] => pub struct ResolverScopes {
        /// The original subclass of the object.
        pub resolver_class: ResolverClass => "OpenTTDResolverClass",
        /// The scope of `VSG_SCOPE_SELF`, or `default_scope` where the class has none.
        pub self_scope: ScopeResolver,
        /// The scope of `VSG_SCOPE_PARENT`, or `default_scope` where the class has none.
        pub parent_scope: ScopeResolver,
        /// The scope of `VSG_SCOPE_RELATIVE`, or `default_scope` where the class has none.
        pub relative_scope: ScopeResolver,
        /// `ResolverObject::default_scope`: the base class's scope, whose C++ address is the
        /// C++ object's member, or null in a Rust-built object.
        pub default_scope: ScopeResolver,
        /// A pointer the feature owns: the vehicle's, station's, industry's, road stop's,
        /// airport's or object's state, the industry tile's graphics, or the cargo's spec.
        pub state: *mut c_void,
    }
    /// `ResolverObject`: interface for `SpriteGroup`s to access the gamestate. Using this
    /// interface `SpriteGroup`-chains (action 1-2-3 chains) can be resolved, to get the
    /// results of callbacks, rerandomisations or normal sprite lookups. The C++ object embeds
    /// it and reaches it through its active-record pointer.
    "OpenTTDResolverObject" ["spritegroup"] => pub struct ResolverObject {
        /// Callback being resolved.
        pub callback: CallbackID => "CallbackID",
        /// First parameter (var 10) of the callback.
        pub callback_param1: u32,
        /// Second parameter (var 18) of the callback.
        pub callback_param2: u32,
        /// Result of most recent `DeterministicSpriteGroup` (including procedure calls)
        pub last_value: u32,
        /// Waiting triggers to be used by any rerandomisation. (scope independent)
        pub waiting_random_triggers: u32,
        /// Subset of `cur_triggers`, which actually triggered some rerandomisation. (scope
        /// independent)
        pub used_random_triggers: u32,
        /// Collects bits to rerandomise while triggering triggers.
        pub reseed: [u32; VarSpriteGroupScope::VSG_END.0 as usize] => "std::array<uint32_t, 3>",
        /// `GRFFile` the resolved `SpriteGroup` belongs to
        pub grffile: *const GRFFile => "const GRFFile *",
        /// Root `SpriteGroup` to use for resolving
        pub root_spritegroup: *const SpriteGroup => "const SpriteGroup *",
        /// The C++ object that embeds this record, or null for a record a Rust caller built.
        pub native: *mut NativeResolverObject => "ResolverObject *",
        /// The object's class and scopes, bound when an evaluation starts.
        pub scopes: ResolverScopes,
    }

    /// `SpriteGroup`: the common header of every sprite group, the first field of each kind's
    /// record, so that a pointer to a kind and a pointer to its header are the same address.
    /// `kind` stands for the original's virtual table.
    #[derive(Clone, Copy)]
    "SpriteGroup" ["sprite_group_header"] => pub struct SpriteGroup {
        /// `PoolItem::index`: the group's index in the sprite-group pool.
        pub index: SpriteGroupID => "uint32_t",
        /// The kind of the record this header starts.
        pub kind: SpriteGroupKind => "SpriteGroupKind",
        /// The line of the `NFO` file that defined the group.
        pub nfo_line: u32,
    }
    /// `RealSpriteGroup`: 'Real' sprite groups contain a list of other result or callback
    /// sprite groups.
    "RealSpriteGroup" ["sprite_group"] => pub struct RealSpriteGroup {
        /// The common header.
        pub base: SpriteGroup => "SpriteGroup",
        /// List of loaded groups (can be `SpriteID`s or Callback results). Loaded = in motion.
        /// For stations the meaning is different - loaded is for stations with small amount
        /// of cargo.
        pub loaded: NativeVec<*const SpriteGroup> => "RustVector<const SpriteGroup *>",
        /// List of loading groups (can be `SpriteID`s or Callback results). Loading = not
        /// moving. For stations the meaning is different - loading is for stations with a lot
        /// of cargo.
        pub loading: NativeVec<*const SpriteGroup> => "RustVector<const SpriteGroup *>",
    }
    /// `DeterministicSpriteGroupAdjust`.
    #[derive(Clone, Copy)]
    "DeterministicSpriteGroupAdjust" ["sprite_group"] => pub struct DeterministicSpriteGroupAdjust {
        /// The operation.
        pub operation: DeterministicSpriteGroupAdjustOperation => "DeterministicSpriteGroupAdjustOperation",
        /// The division or modulo applied first.
        pub r#type: DeterministicSpriteGroupAdjustType => "DeterministicSpriteGroupAdjustType",
        /// The variable.
        pub variable: u8,
        /// Used for variables between 0x60 and 0x7F inclusive.
        pub parameter: u8,
        /// The shift applied to the variable's value.
        pub shift_num: u8,
        /// The mask applied after the shift.
        pub and_mask: u32,
        /// Added before a division or modulo.
        pub add_val: u32,
        /// The divisor of a division or modulo.
        pub divmod_val: u32,
        /// The procedure of variable 0x7E.
        pub subroutine: *const SpriteGroup,
    }
    /// `DeterministicSpriteGroupResult`.
    #[derive(Clone, Copy, PartialEq, Eq)]
    "DeterministicSpriteGroupResult" ["sprite_group"] => pub struct DeterministicSpriteGroupResult {
        /// The result is the value itself, as a callback result.
        pub calculated_result: bool,
        /// The group otherwise.
        pub group: *const SpriteGroup,
    }
    /// `DeterministicSpriteGroupRange`.
    #[derive(Clone, Copy)]
    "DeterministicSpriteGroupRange" ["sprite_group"] => pub struct DeterministicSpriteGroupRange {
        /// The result of a value in the range.
        pub result: DeterministicSpriteGroupResult,
        /// The lowest value of the range.
        pub low: u32,
        /// The highest value of the range.
        pub high: u32,
    }
    /// `DeterministicSpriteGroup`.
    "DeterministicSpriteGroup" ["sprite_group"] => pub struct DeterministicSpriteGroup {
        /// The common header.
        pub base: SpriteGroup => "SpriteGroup",
        /// The scope of the variables.
        pub var_scope: VarSpriteGroupScope => "VarSpriteGroupScope",
        /// The width of the evaluation.
        pub size: DeterministicSpriteGroupSize => "DeterministicSpriteGroupSize",
        /// The adjusts, evaluated in order.
        pub adjusts: NativeVec<DeterministicSpriteGroupAdjust> => "RustVector<DeterministicSpriteGroupAdjust>",
        /// The ranges, sorted ascending.
        pub ranges: NativeVec<DeterministicSpriteGroupRange> => "RustVector<DeterministicSpriteGroupRange>",
        /// The result of a value in no range.
        pub default_result: DeterministicSpriteGroupResult,
        /// The result of an unavailable variable: was first range, before sorting ranges.
        pub error_group: *const SpriteGroup,
    }
    /// `RandomizedSpriteGroup`.
    "RandomizedSpriteGroup" ["sprite_group"] => pub struct RandomizedSpriteGroup {
        /// The common header.
        pub base: SpriteGroup => "SpriteGroup",
        /// Take this object:
        pub var_scope: VarSpriteGroupScope => "VarSpriteGroupScope",
        /// Check for these triggers:
        pub cmp_mode: RandomizedSpriteGroupCompareMode => "RandomizedSpriteGroupCompareMode",
        /// The triggers.
        pub triggers: u8,
        /// The relative position of a relative scope.
        pub count: u8,
        /// Look for this in the per-object randomized bitmask:
        pub lowest_randbit: u8,
        /// Take the group with appropriate index:
        pub groups: NativeVec<*const SpriteGroup> => "RustVector<const SpriteGroup *>",
    }
    /// `CallbackResultSpriteGroup`: this contains a callback result. A failed callback has a
    /// value of `CALLBACK_FAILED`.
    "CallbackResultSpriteGroup" ["sprite_group"] => pub struct CallbackResultSpriteGroup {
        /// The common header.
        pub base: SpriteGroup => "SpriteGroup",
        /// The value that was used to represent this callback result.
        pub result: CallbackResult => "CallbackResult",
    }
    /// `ResultSpriteGroup`: a result sprite group returns the first `SpriteID` and the number
    /// of sprites in the set.
    "ResultSpriteGroup" ["sprite_group"] => pub struct ResultSpriteGroup {
        /// The common header.
        pub base: SpriteGroup => "SpriteGroup",
        /// The number of sprites per set.
        pub num_sprites: u8,
        /// The sprite number.
        pub sprite: crate::gfx_type::SpriteID => "SpriteID",
    }
    /// `TileLayoutSpriteGroup`: Action 2 sprite layout for houses, industry tiles, objects and
    /// airport tiles.
    "TileLayoutSpriteGroup" ["sprite_group"] => pub struct TileLayoutSpriteGroup {
        /// The common header.
        pub base: SpriteGroup => "SpriteGroup",
        /// The layout.
        pub dts: NewGRFSpriteLayout => "NewGRFSpriteLayout",
    }
    /// `IndustryProductionSpriteGroup`.
    "IndustryProductionSpriteGroup" ["sprite_group"] => pub struct IndustryProductionSpriteGroup {
        /// The common header.
        pub base: SpriteGroup => "SpriteGroup",
        /// Production callback version used, or 0xFF if marked invalid
        pub version: u8,
        /// How many `subtract_input` values are valid
        pub num_input: u8,
        /// Take this much of the input cargo (can be negative, is indirect in cb version 1+)
        pub subtract_input: [i16; INDUSTRY_NUM_INPUTS] => "std::array<int16_t, INDUSTRY_NUM_INPUTS>",
        /// Which input cargoes to take from (only cb version 2)
        pub cargo_input: [CargoType; INDUSTRY_NUM_INPUTS] => "std::array<CargoType, INDUSTRY_NUM_INPUTS>",
        /// How many `add_output` values are valid
        pub num_output: u8,
        /// Add this much output cargo when successful (unsigned, is indirect in cb version 1+)
        pub add_output: [u16; INDUSTRY_NUM_OUTPUTS] => "std::array<uint16_t, INDUSTRY_NUM_OUTPUTS>",
        /// Which output cargoes to add to (only cb version 2)
        pub cargo_output: [CargoType; INDUSTRY_NUM_OUTPUTS] => "std::array<CargoType, INDUSTRY_NUM_OUTPUTS>",
        /// Whether the callback is called again.
        pub again: u8,
    }
}

/// `ProcessRegisters`: process registers and the construction stage into the sprite layout. The
/// passed construction stage might get reset to zero, if it gets incorporated into the layout
/// during the preprocessing.
///
/// `group` is the layout group and `stage` the construction stage (0-3), or `None` if not
/// applicable. The registers are those that the resolve of `group` left. Returns the sprite layout
/// to draw.
pub(crate) fn process_registers<'a>(
    group: &'a TileLayoutSpriteGroup,
    stage: Option<&mut u32>,
) -> SpriteLayoutProcessor<'a> {
    let dts = &group.dts;
    if !needs_preprocessing(dts) {
        if let Some(stage) = stage
            && dts.consistent_max_offset > 0
        {
            *stage = get_construction_stage_offset(*stage, dts.consistent_max_offset);
        }
        return SpriteLayoutProcessor::new(dts);
    }

    let actual_stage = stage.as_deref().copied().unwrap_or(0);
    let offsets = SpriteLayoutOffsets::default();
    let mut result = SpriteLayoutProcessor::preprocess(dts, offsets, actual_stage, false);
    result.process_registers(0, 0);

    // Stage has been processed by `preprocess`, set it to zero.
    if let Some(stage) = stage {
        *stage = 0;
    }

    result
}

impl ScopeResolver {
    /// A scope of `class` over `data`, with no C++ scope.
    pub(crate) const fn new(class: ScopeClass, data: ScopeData) -> Self {
        Self {
            scope_class: class,
            data,
            native: ptr::null_mut(),
        }
    }

    /// The base class's scope, with no state.
    const fn base(native: *mut NativeScopeResolver) -> Self {
        Self {
            scope_class: ScopeClass::BASE,
            data: ScopeData { none: ptr::null() },
            native,
        }
    }

    /// `ScopeResolver::GetRandomBits`.
    ///
    /// # Safety
    /// The module's contract, for the record this scope belongs to.
    #[expect(
        unsafe_code,
        reason = "the scope's live state under the module's contract"
    )]
    unsafe fn get_random_bits(self, s: &Services) -> u32 {
        // SAFETY: The module's contract: the scope's state, the record and the tables are live.
        unsafe {
            match self.scope_class {
                ScopeClass::VEHICLE => crate::newgrf_vehicle::get_random_bits(self.data.vehicle),
                ScopeClass::STATION => crate::newgrf_station::get_random_bits(self.data.station),
                ScopeClass::INDUSTRIES => (*self.data.industry).random_bits(),
                ScopeClass::INDUSTRY_TILE => (*self.data.industry).tile_random_bits(&*s.industry),
                ScopeClass::OBJECT => {
                    crate::objects::get_random_bits(&*s.object, &*self.data.object)
                }
                ScopeClass::ROAD_STOP => {
                    crate::newgrf_roadstop::get_random_bits(self.data.roadstop)
                }
                ScopeClass::HOUSE => {
                    crate::town::resolver::house_get_random_bits(&*s.house, self.data.house)
                }
                ScopeClass::AIRPORT => {
                    crate::newgrf_airport::AirportScopeResolver::get_random_bits(self.data.airport)
                }
                ScopeClass::AIRPORT_TILE => {
                    crate::newgrf_airport::AirportTileScopeResolver::get_random_bits(
                        self.data.airport_tile,
                    )
                }
                ScopeClass::CANAL => (*self.data.canal).get_random_bits(),
                ScopeClass::RAIL_TYPE => (*self.data.rail_type).get_random_bits(),
                ScopeClass::ROAD_TYPE => (*self.data.road_type).get_random_bits(),
                // Get a few random bits. Default implementation has no random bits.
                _ => 0,
            }
        }
    }

    /// `ScopeResolver::GetRandomTriggers`.
    ///
    /// # Safety
    /// As [`Self::get_random_bits`].
    #[expect(
        unsafe_code,
        reason = "the scope's live state under the module's contract"
    )]
    unsafe fn get_random_triggers(self, s: &Services) -> u32 {
        // SAFETY: The module's contract.
        unsafe {
            match self.scope_class {
                ScopeClass::VEHICLE => {
                    crate::newgrf_vehicle::get_random_triggers(self.data.vehicle)
                }
                ScopeClass::STATION => {
                    crate::newgrf_station::get_random_triggers(self.data.station)
                }
                ScopeClass::INDUSTRY_TILE => {
                    (*self.data.industry).tile_random_triggers(&*s.industry)
                }
                ScopeClass::ROAD_STOP => {
                    crate::newgrf_roadstop::get_random_triggers(self.data.roadstop)
                }
                ScopeClass::HOUSE => {
                    crate::town::resolver::house_get_random_triggers(&*s.house, self.data.house)
                }
                // Get the triggers. Base class returns 0 to prevent trouble.
                _ => 0,
            }
        }
    }

    /// [`Self::get_variable`] of a rail or road type, which reads the object's file.
    ///
    /// # Safety
    /// As [`Self::get_variable`].
    #[expect(
        unsafe_code,
        reason = "the scope's live state under the module's contract"
    )]
    unsafe fn track_type_get_variable(
        self,
        s: &Services,
        ro: *mut ResolverObject,
        variable: u8,
        available: *mut bool,
    ) -> u32 {
        // SAFETY: The module's contract.
        unsafe {
            let grffile = GRFFileRef::new(s.shared(), (*ro).grffile);
            if self.scope_class == ScopeClass::RAIL_TYPE {
                (*self.data.rail_type).get_variable(grffile, variable, &mut *available)
            } else {
                (*self.data.road_type).get_variable(grffile, variable, &mut *available)
            }
        }
    }

    /// `ScopeResolver::GetVariable`: get a variable value. `parameter` is the parameter for
    /// 60+x variables, and `available` is set to false in case the variable does not exist.
    ///
    /// # Safety
    /// As [`Self::get_random_bits`], and `available` is writable.
    #[expect(
        unsafe_code,
        reason = "the scope's live state under the module's contract"
    )]
    pub(crate) unsafe fn get_variable(
        self,
        s: &Services,
        ro: *mut ResolverObject,
        variable: u8,
        parameter: u32,
        available: *mut bool,
    ) -> u32 {
        // SAFETY: The module's contract.
        unsafe {
            match self.scope_class {
                ScopeClass::VEHICLE => crate::newgrf_vehicle::get_variable(
                    &*s.vehicle,
                    self.data.vehicle,
                    ro,
                    variable,
                    parameter,
                    available,
                ),
                ScopeClass::STATION => crate::newgrf_station::get_variable(
                    self.data.station,
                    ro,
                    variable,
                    parameter,
                    available,
                ),
                ScopeClass::INDUSTRIES => crate::industry::resolver::industries_get_variable(
                    &*self.data.industry,
                    ro,
                    variable,
                    parameter,
                    available,
                    &*s.industry,
                ),
                ScopeClass::INDUSTRY_TILE => crate::industry::resolver::industry_tile_get_variable(
                    &*self.data.industry,
                    ro,
                    variable,
                    parameter,
                    available,
                    &*s.industry,
                ),
                ScopeClass::OBJECT => crate::objects::get_variable(
                    &*s.object,
                    ro,
                    &*self.data.object,
                    variable,
                    parameter,
                    available,
                ),
                ScopeClass::TOWN => crate::town::resolver::town_get_variable(
                    &*s.house,
                    self.data.town,
                    ro,
                    variable,
                    parameter,
                    available,
                ),
                ScopeClass::HOUSE => crate::town::resolver::house_get_variable(
                    &*s.house,
                    self.data.house,
                    ro,
                    variable,
                    parameter,
                    available,
                ),
                ScopeClass::ROAD_STOP => crate::newgrf_roadstop::get_variable(
                    self.data.roadstop,
                    ro,
                    variable,
                    parameter,
                    available,
                ),
                ScopeClass::AIRPORT => crate::newgrf_airport::AirportScopeResolver::get_variable(
                    &*s.airport,
                    self.data.airport,
                    ro,
                    variable,
                    parameter,
                    available,
                ),
                ScopeClass::AIRPORT_TILE => {
                    crate::newgrf_airport::AirportTileScopeResolver::get_variable(
                        &*s.airport,
                        self.data.airport_tile,
                        ro,
                        variable,
                        parameter,
                        available,
                    )
                }
                ScopeClass::GENERIC => crate::newgrf_generic::GenericScopeResolver::get_variable(
                    self.data.generic,
                    ro,
                    variable,
                    &mut *available,
                ),
                ScopeClass::BADGE => {
                    crate::newgrf_badge::get_variable(self.data.badge, variable, available)
                }
                ScopeClass::CANAL => (*self.data.canal).get_variable(variable, &mut *available),
                ScopeClass::RAIL_TYPE | ScopeClass::ROAD_TYPE => {
                    self.track_type_get_variable(s, ro, variable, available)
                }
                // Default implementation has no available variables.
                _ => scope_default_variable(variable, available),
            }
        }
    }

    /// `ScopeResolver::StorePSA`: store a value into the persistent storage area (PSA).
    ///
    /// # Safety
    /// As [`Self::get_random_bits`].
    #[expect(
        unsafe_code,
        reason = "the scope's live state under the module's contract"
    )]
    unsafe fn store_psa(self, s: &Services, ro: *mut ResolverObject, reg: u32, value: i32) {
        // SAFETY: The module's contract.
        unsafe {
            match self.scope_class {
                ScopeClass::INDUSTRIES => {
                    crate::industry::resolver::store_psa(*self.data.industry, reg, value);
                }
                ScopeClass::TOWN => {
                    crate::town::resolver::town_store_psa(
                        &*s.house,
                        self.data.town,
                        ro,
                        reg,
                        value,
                    );
                }
                ScopeClass::AIRPORT => crate::newgrf_airport::AirportScopeResolver::store_psa(
                    &*s.airport,
                    self.data.airport,
                    ro,
                    reg,
                    value,
                ),
                // Default implementation does nothing (for newgrf classes without storage).
                _ => {}
            }
        }
    }
}

/// The default body of `ScopeResolver::GetVariable`.
#[expect(unsafe_code, reason = "a store through the caller's availability flag")]
fn scope_default_variable(variable: u8, available: *mut bool) -> u32 {
    debug!(grf, 1, "Unhandled scope variable 0x{:X}", variable);
    // SAFETY: Every caller passes its own writable flag.
    unsafe { available.write(false) };
    u32::MAX
}

impl ResolverScopes {
    /// The scopes of an object of `class` with no named scope of its own.
    pub(crate) const fn of(class: ResolverClass, state: *mut c_void) -> Self {
        let default_scope = ScopeResolver::base(ptr::null_mut());
        Self {
            resolver_class: class,
            self_scope: default_scope,
            parent_scope: default_scope,
            relative_scope: default_scope,
            default_scope,
            state,
        }
    }
}

impl ResolverObject {
    /// Resolver constructor. `grffile` is the `NewGRF` file associated with the object (or null
    /// if none), `callback` the callback code being resolved, `callback_param1` the first
    /// parameter (var 10) of the callback and `callback_param2` the second parameter (var 18)
    /// (only used when `callback` is also set). The caller writes the original's defaults,
    /// `CBID_NO_CALLBACK`, `0` and `0`.
    pub(crate) const fn new(
        grffile: *const GRFFile,
        callback: CallbackID,
        callback_param1: u32,
        callback_param2: u32,
    ) -> Self {
        Self {
            callback,
            callback_param1,
            callback_param2,
            last_value: 0,
            waiting_random_triggers: 0,
            used_random_triggers: 0,
            reseed: [0; VarSpriteGroupScope::VSG_END.0 as usize],
            grffile,
            root_spritegroup: ptr::null(),
            native: ptr::null_mut(),
            scopes: ResolverScopes::of(ResolverClass::BASE, ptr::null_mut()),
        }
    }

    /// `ResolverObject::DoResolve`.
    ///
    /// # Safety
    /// The module's contract, for the record `ro`, whose scopes are bound.
    #[expect(
        unsafe_code,
        reason = "the record's fields, under the module's contract"
    )]
    pub(crate) unsafe fn do_resolve(s: &Services, ro: *mut Self) -> ResolverResult {
        // SAFETY: The module's contract.
        unsafe {
            (*TEMP_STORE.get()).clear_changes();
            (*ro).last_value = 0;
            (*ro).used_random_triggers = 0;
            (*ro).reseed = [0; VarSpriteGroupScope::VSG_END.0 as usize];
            let root_spritegroup = (*ro).root_spritegroup;
            if !root_spritegroup.is_null() {
                Self::bind_native(s, ro);
            }
            SpriteGroup::resolve(s, root_spritegroup, ro, true)
        }
    }

    /// Bind the scopes of a C++-built object, which its C++ entry passed; a Rust-built
    /// record's method bound its own before the evaluation started.
    ///
    /// # Safety
    /// The module's contract.
    #[expect(
        unsafe_code,
        reason = "the record's fields, under the module's contract"
    )]
    unsafe fn bind_native(s: &Services, ro: *mut Self) {
        // SAFETY: The module's contract.
        unsafe {
            let native = (*ro).native;
            if !native.is_null() {
                (s.resolver_binding)(native, &raw mut (*ro).scopes);
            }
        }
    }

    /// `ResolverObject::Resolve<ResultSpriteGroup>`: the result sprite group, or null.
    ///
    /// # Safety
    /// As [`Self::do_resolve`].
    #[expect(unsafe_code, reason = "the module's contract")]
    pub(crate) unsafe fn resolve_result_sprite_group(
        s: &Services,
        ro: *mut Self,
    ) -> *const SpriteGroup {
        // SAFETY: The caller's contract.
        let result = unsafe { Self::do_resolve(s, ro) };
        match result {
            ResolverResult::ResultSpriteGroup(group) => group,
            _ => ptr::null(),
        }
    }

    /// `ResolverObject::Resolve<IndustryProductionSpriteGroup>`: the industry production
    /// group, or null.
    ///
    /// # Safety
    /// As [`Self::do_resolve`].
    #[expect(unsafe_code, reason = "the module's contract")]
    pub(crate) unsafe fn resolve_industry_production_sprite_group(
        s: &Services,
        ro: *mut Self,
    ) -> *const SpriteGroup {
        // SAFETY: The caller's contract.
        let result = unsafe { Self::do_resolve(s, ro) };
        match result {
            ResolverResult::IndustryProductionSpriteGroup(group) => group,
            _ => ptr::null(),
        }
    }

    /// `ResolverObject::Resolve<TileLayoutSpriteGroup>`: the tile layout group, or null.
    ///
    /// # Safety
    /// As [`Self::do_resolve`].
    #[expect(unsafe_code, reason = "the module's contract")]
    pub(crate) unsafe fn resolve_tile_layout_sprite_group(
        s: &Services,
        ro: *mut Self,
    ) -> *const TileLayoutSpriteGroup {
        // SAFETY: The caller's contract.
        let result = unsafe { Self::do_resolve(s, ro) };
        match result {
            ResolverResult::TileLayoutSpriteGroup(group) => group.cast(),
            _ => ptr::null(),
        }
    }

    /// `ResolverObject::ResolveRerandomisation`: resolve bits to be rerandomised. Access
    /// results via:
    /// - reseed: Bits to rerandomise per scope, for features with proper PARENT
    ///   rerandomisation. (only industry tiles)
    /// - `GetReseedSum`: Bits to rerandomise for SELF scope, for features with broken-by-design
    ///   PARENT randomisation. (all but industry tiles)
    /// - `GetUsedRandomTriggers`: Consumed random triggers to be reset.
    ///
    /// # Safety
    /// As [`Self::do_resolve`].
    #[expect(unsafe_code, reason = "the module's contract")]
    pub(crate) unsafe fn resolve_rerandomisation(s: &Services, ro: *mut Self) {
        // The Resolve result has no meaning.
        // It can be a SpriteSet, a callback result, or even an invalid SpriteGroup reference
        // (nullptr).
        // SAFETY: The caller's contract.
        let _ = unsafe { Self::do_resolve(s, ro) };
    }

    /// `ResolverObject::ResolveCallback`: resolve callback, writing the additional result
    /// values from registers 100+ to `regs100`.
    ///
    /// # Safety
    /// As [`Self::do_resolve`], and `regs100` is the caller's live span.
    #[expect(unsafe_code, reason = "the module's contract and the caller's span")]
    pub(crate) unsafe fn resolve_callback(
        s: &Services,
        ro: *mut Self,
        regs100: RegisterSpan,
    ) -> CallbackResult {
        // SAFETY: The caller's contract.
        let result = unsafe { Self::do_resolve(s, ro) };
        let ResolverResult::CallbackResult(value) = result else {
            return CALLBACK_FAILED;
        };
        let mut i: u32 = 0;
        while (i as usize) < regs100.len {
            // SAFETY: `i` is below the span's length.
            unsafe { regs100.data.add(i as usize).write(get_register(0x100 + i)) };
            i += 1;
        }
        value
    }

    /// `ResolverObject::ResolveReal`: get the real sprites of the grf.
    ///
    /// # Safety
    /// The module's contract, and `group` is a `RealSpriteGroup`.
    #[expect(unsafe_code, reason = "the module's contract")]
    unsafe fn resolve_real(ro: *mut Self, group: *const SpriteGroup) -> *const SpriteGroup {
        // SAFETY: The module's contract.
        unsafe {
            match (*ro).scopes.resolver_class {
                ResolverClass::VEHICLE => {
                    crate::newgrf_vehicle::resolve_real((*ro).scopes.self_scope.data.vehicle, group)
                }
                ResolverClass::STATION => {
                    crate::newgrf_station::StationResolverObject::resolve_real(
                        (*ro).scopes.self_scope.data.station,
                        group,
                    )
                }
                _ => {
                    let loaded = loaded(group);
                    if loaded.len != 0 {
                        return *loaded.data;
                    }
                    let loading = loading(group);
                    if loading.len != 0 {
                        return *loading.data;
                    }
                    ptr::null()
                }
            }
        }
    }

    /// `ResolverObject::GetScope`: get a resolver for the `scope`.
    ///
    /// # Safety
    /// The module's contract.
    #[expect(unsafe_code, reason = "the module's contract")]
    unsafe fn get_scope(
        s: &Services,
        ro: *mut Self,
        scope: VarSpriteGroupScope,
        relative: u8,
    ) -> ScopeResolver {
        use crate::industry::resolver as industry;
        // SAFETY: The module's contract.
        unsafe {
            let scopes = &raw const (*ro).scopes;
            match (*scopes).resolver_class {
                ResolverClass::OBJECT => Self::object_scope(s, ro, scope),
                ResolverClass::INDUSTRIES => {
                    let context = (*scopes).self_scope.data.industry;
                    industry::industries_get_scope(
                        scope,
                        (*scopes).self_scope,
                        || Self::industries_town(s, ro, context),
                        (*scopes).default_scope,
                    )
                }
                ResolverClass::STATION => {
                    let station_scope = (*scopes).self_scope.data.station;
                    crate::newgrf_station::station_get_scope(
                        scope,
                        (*scopes).self_scope,
                        || Self::station_town(s, ro, station_scope),
                        (*scopes).default_scope,
                    )
                }
                ResolverClass::INDUSTRY_TILE => industry::industry_tile_get_scope(
                    scope,
                    (*scopes).self_scope,
                    (*scopes).parent_scope,
                    (*scopes).default_scope,
                ),
                ResolverClass::GENERIC => *crate::newgrf_generic::GenericResolverObject::get_scope(
                    scope,
                    &raw const (*scopes).self_scope,
                    &raw const (*scopes).default_scope,
                ),
                ResolverClass::HOUSE => *crate::town::resolver::house_get_scope(
                    scope,
                    &raw const (*scopes).self_scope,
                    &raw const (*scopes).parent_scope,
                    &raw const (*scopes).default_scope,
                ),
                ResolverClass::TOWN => *crate::town::resolver::town_get_scope(
                    scope,
                    &raw const (*scopes).self_scope,
                    &raw const (*scopes).default_scope,
                ),
                ResolverClass::VEHICLE => {
                    match crate::newgrf_vehicle::vehicle_get_scope(
                        scope,
                        relative,
                        (*scopes).self_scope.data.vehicle,
                        (*scopes).parent_scope.data.vehicle,
                        (*scopes).relative_scope.data.vehicle,
                        (*scopes).state.cast(),
                    ) {
                        VarSpriteGroupScope::VSG_SCOPE_SELF => (*scopes).self_scope,
                        VarSpriteGroupScope::VSG_SCOPE_PARENT => (*scopes).parent_scope,
                        VarSpriteGroupScope::VSG_SCOPE_RELATIVE => (*scopes).relative_scope,
                        _ => (*scopes).default_scope,
                    }
                }
                ResolverClass::ROAD_STOP => {
                    let roadstop_scope = (*scopes).self_scope.data.roadstop;
                    crate::newgrf_roadstop::road_stop_get_scope(
                        scope,
                        (*scopes).self_scope,
                        || Self::roadstop_town(s, ro, roadstop_scope),
                        (*scopes).default_scope,
                    )
                }
                ResolverClass::AIRPORT => {
                    let airport_scope = (*scopes).self_scope.data.airport;
                    crate::newgrf_airport::airport_get_scope(
                        scope,
                        (*scopes).self_scope,
                        || Self::airport_town(s, ro, airport_scope),
                        (*scopes).default_scope,
                    )
                }
                ResolverClass::AIRPORT_TILE => crate::newgrf_airport::airport_tile_get_scope(
                    scope,
                    (*scopes).self_scope,
                    (*scopes).parent_scope,
                    (*scopes).default_scope,
                ),
                ResolverClass::BADGE => crate::newgrf_badge::get_scope(
                    scope,
                    (*scopes).self_scope,
                    (*scopes).default_scope,
                ),
                ResolverClass::CANAL | ResolverClass::RAIL_TYPE | ResolverClass::ROAD_TYPE => {
                    match scope {
                        VarSpriteGroupScope::VSG_SCOPE_SELF => (*scopes).self_scope,
                        _ => (*scopes).default_scope,
                    }
                }
                _ => (*scopes).default_scope,
            }
        }
    }

    /// `ObjectResolverObject::GetScope` of the evaluating object `ro`.
    ///
    /// # Safety
    /// The module's contract.
    #[expect(unsafe_code, reason = "the module's contract")]
    unsafe fn object_scope(
        s: &Services,
        ro: *mut Self,
        scope: VarSpriteGroupScope,
    ) -> ScopeResolver {
        // SAFETY: The module's contract.
        unsafe {
            let scopes = &raw const (*ro).scopes;
            let object_scope = &*(*scopes).self_scope.data.object;
            crate::objects::object_get_scope(
                scope,
                (*scopes).self_scope,
                || {
                    crate::objects::evaluating_town(&*s.object, ro, object_scope, |town| {
                        let mut value = ScopeResolver::base(ptr::null_mut());
                        (s.scope_binding)(town, &raw mut value);
                        value
                    })
                },
                (*scopes).default_scope,
            )
        }
    }

    /// `IndustriesResolverObject::GetTown` of the evaluating object, whose industries scope is
    /// `industries_scope`: the town scope held by a Rust-built object, or the C++ object's,
    /// as a value.
    ///
    /// # Safety
    /// The module's contract.
    #[expect(unsafe_code, reason = "the module's contract")]
    unsafe fn industries_town(
        s: &Services,
        ro: *mut Self,
        industries_scope: *const crate::industry::resolver::ResolverContext,
    ) -> Option<ScopeResolver> {
        use crate::industry::resolver as industry;
        // SAFETY: The module's contract.
        unsafe {
            let native = (*ro).native;
            if native.is_null() {
                let object = (*ro)
                    .scopes
                    .state
                    .cast::<industry::IndustriesResolverObject<'_>>();
                let holder = RustTownHolder::new(&raw mut (*object).town_scope);
                industry::get_town(industries_scope, holder, &*s.industry)
            } else {
                let holder = crate::town::resolver::NativeTownHolder::new(
                    native.cast(),
                    (*s.industry).existing_town,
                    (*s.industry).make_town,
                );
                industry::get_town(industries_scope, holder, &*s.industry).map(|town| {
                    let mut value = ScopeResolver::base(ptr::null_mut());
                    (s.scope_binding)(town.cast(), &raw mut value);
                    value
                })
            }
        }
    }

    /// `StationResolverObject::GetTown` of the evaluating object, whose station scope is
    /// `station_scope`: the town scope held by a Rust-built object, or the C++ object's, as a
    /// value.
    ///
    /// # Safety
    /// The module's contract.
    #[expect(unsafe_code, reason = "the module's contract")]
    unsafe fn station_town(
        s: &Services,
        ro: *mut Self,
        station_scope: *const crate::newgrf_station::StationScopeResolver,
    ) -> Option<ScopeResolver> {
        use crate::newgrf_station as station;
        // SAFETY: The module's contract.
        unsafe {
            let native = (*ro).native;
            if native.is_null() {
                let object = (*ro).scopes.state.cast::<station::StationResolverObject>();
                let holder = RustTownHolder::new(&raw mut (*object).town_scope);
                station::get_town(station_scope, holder)
            } else {
                let holder = station::native_town_holder(native.cast());
                station::get_town(station_scope, holder).map(|town| {
                    let mut value = ScopeResolver::base(ptr::null_mut());
                    (s.scope_binding)(town.cast(), &raw mut value);
                    value
                })
            }
        }
    }

    /// `RoadStopResolverObject::GetTown` of the evaluating object, whose road stop scope is
    /// `roadstop_scope`: the town scope held by a Rust-built object, or the C++ object's, as a
    /// value.
    ///
    /// # Safety
    /// The module's contract.
    #[expect(unsafe_code, reason = "the module's contract")]
    unsafe fn roadstop_town(
        s: &Services,
        ro: *mut Self,
        roadstop_scope: *const crate::newgrf_roadstop::RoadStopScopeResolver,
    ) -> Option<ScopeResolver> {
        use crate::newgrf_roadstop as roadstop;
        // SAFETY: The module's contract.
        unsafe {
            let native = (*ro).native;
            if native.is_null() {
                let object = (*ro)
                    .scopes
                    .state
                    .cast::<roadstop::RoadStopResolverObject>();
                let holder = RustTownHolder::new(&raw mut (*object).town_scope);
                roadstop::get_town(roadstop_scope, holder)
            } else {
                let holder = roadstop::native_town_holder(native.cast());
                roadstop::get_town(roadstop_scope, holder).map(|town| {
                    let mut value = ScopeResolver::base(ptr::null_mut());
                    (s.scope_binding)(town.cast(), &raw mut value);
                    value
                })
            }
        }
    }

    /// `AirportResolverObject::GetTown` of the evaluating object, whose airport scope is
    /// `airport_scope`: the town scope held by a Rust-built object, or the C++ object's, as a
    /// value.
    ///
    /// # Safety
    /// The module's contract.
    #[expect(unsafe_code, reason = "the module's contract")]
    unsafe fn airport_town(
        s: &Services,
        ro: *mut Self,
        airport_scope: *const crate::newgrf_airport::AirportScopeResolver,
    ) -> Option<ScopeResolver> {
        use crate::newgrf_airport as airport;
        // SAFETY: The module's contract.
        unsafe {
            let airports = &*s.airport;
            let native = (*ro).native;
            if native.is_null() {
                let object = (*ro).scopes.state.cast::<airport::AirportResolverObject>();
                let holder = RustTownHolder::new(&raw mut (*object).town_scope);
                airport::get_town(airports, airport_scope, holder)
            } else {
                let holder = airport::native_town_holder(airports, native.cast());
                airport::get_town(airports, airport_scope, holder).map(|town| {
                    let mut value = ScopeResolver::base(ptr::null_mut());
                    (s.scope_binding)(town.cast(), &raw mut value);
                    value
                })
            }
        }
    }

    /// `ResolverObject::GetWaitingRandomTriggers`: used by `RandomizedSpriteGroup`: triggers
    /// for rerandomisation.
    ///
    /// # Safety
    /// `ro` is a live record.
    #[expect(unsafe_code, reason = "a field-sized load from the live record")]
    pub(crate) unsafe fn get_waiting_random_triggers(ro: *const Self) -> u32 {
        // SAFETY: The caller's contract.
        unsafe { (*ro).waiting_random_triggers }
    }

    /// `ResolverObject::AddUsedRandomTriggers`: used by `RandomizedSpriteGroup`: consume
    /// triggers.
    ///
    /// # Safety
    /// `ro` is a live record.
    #[expect(unsafe_code, reason = "a field-sized store to the live record")]
    pub(crate) unsafe fn add_used_random_triggers(ro: *mut Self, triggers: u32) {
        // SAFETY: The caller's contract.
        unsafe { (*ro).used_random_triggers |= triggers };
    }

    /// `ResolverObject::GetReseedSum`: returns the OR-sum of all bits that need reseeding
    /// independent of the scope they were accessed with.
    ///
    /// # Safety
    /// `ro` is a live record.
    #[expect(unsafe_code, reason = "field-sized loads from the live record")]
    pub(crate) unsafe fn get_reseed_sum(ro: *const Self) -> u32 {
        let mut sum = 0;
        let mut vsg = VarSpriteGroupScope::VSG_BEGIN;
        while vsg.0 < VarSpriteGroupScope::VSG_END.0 {
            // SAFETY: The caller's contract.
            sum |= unsafe { (*ro).reseed[usize::from(vsg.0)] };
            vsg = VarSpriteGroupScope(vsg.0 + 1);
        }
        sum
    }

    /// `ResolverObject::GetFeature`: get the feature number being resolved for. This function
    /// is mainly intended for the callback profiling feature.
    ///
    /// # Safety
    /// `ro` is a live record whose scopes are bound.
    #[expect(unsafe_code, reason = "the module's contract")]
    pub(crate) unsafe fn get_feature(s: &Services, ro: *const Self) -> GrfSpecFeature {
        // SAFETY: The caller's contract.
        unsafe {
            let scopes = &raw const (*ro).scopes;
            match (*scopes).resolver_class {
                ResolverClass::VEHICLE => crate::newgrf_vehicle::get_feature(
                    &*s.vehicle,
                    (*scopes).self_scope.data.vehicle,
                ),
                ResolverClass::GENERIC => (*(*scopes).self_scope.data.generic).feature(),
                ResolverClass::CARGO => GrfSpecFeature::GSF_CARGOES,
                ResolverClass::HOUSE => GrfSpecFeature::GSF_HOUSES,
                ResolverClass::OBJECT => GrfSpecFeature::GSF_OBJECTS,
                ResolverClass::INDUSTRIES => GrfSpecFeature::GSF_INDUSTRIES,
                ResolverClass::INDUSTRY_TILE => GrfSpecFeature::GSF_INDUSTRYTILES,
                ResolverClass::STATION => GrfSpecFeature::GSF_STATIONS,
                ResolverClass::AIRPORT => GrfSpecFeature::GSF_AIRPORTS,
                ResolverClass::AIRPORT_TILE => GrfSpecFeature::GSF_AIRPORTTILES,
                ResolverClass::BADGE => GrfSpecFeature::GSF_BADGES,
                ResolverClass::CANAL => GrfSpecFeature::GSF_CANALS,
                ResolverClass::RAIL_TYPE => GrfSpecFeature::GSF_RAILTYPES,
                ResolverClass::ROAD_TYPE => (*(*scopes).self_scope.data.road_type).get_feature(),
                _ => GrfSpecFeature::GSF_INVALID,
            }
        }
    }

    /// `ResolverObject::GetDebugID`: get an identifier for the item being resolved. This
    /// function is mainly intended for the callback profiling feature, and should return an
    /// identifier recognisable by the `NewGRF` developer.
    ///
    /// # Safety
    /// As [`Self::get_feature`].
    #[expect(unsafe_code, reason = "the module's contract")]
    pub(crate) unsafe fn get_debug_id(s: &Services, ro: *const Self) -> u32 {
        // SAFETY: The caller's contract.
        unsafe {
            let scopes = &raw const (*ro).scopes;
            match (*scopes).resolver_class {
                ResolverClass::VEHICLE => crate::newgrf_vehicle::get_debug_id(
                    &*s.vehicle,
                    (*scopes).self_scope.data.vehicle,
                ),
                ResolverClass::CARGO => crate::cargo_registry::get_debug_id((*scopes).state.cast()),
                ResolverClass::HOUSE => {
                    crate::town::resolver::house_get_debug_id((*scopes).self_scope.data.house)
                }
                ResolverClass::OBJECT => {
                    crate::objects::get_debug_id(&*(*scopes).self_scope.data.object)
                }
                ResolverClass::INDUSTRIES => crate::industry::resolver::industries_get_debug_id(
                    (*scopes).self_scope.data.industry,
                ),
                ResolverClass::INDUSTRY_TILE => {
                    crate::industry::resolver::industry_tile_get_debug_id((*scopes).state)
                }
                ResolverClass::STATION => {
                    crate::newgrf_station::get_debug_id((*scopes).self_scope.data.station)
                }
                ResolverClass::AIRPORT => {
                    crate::newgrf_airport::airport_get_debug_id((*scopes).self_scope.data.airport)
                }
                ResolverClass::AIRPORT_TILE => crate::newgrf_airport::airport_tile_get_debug_id(
                    (*scopes).self_scope.data.airport_tile,
                ),
                ResolverClass::BADGE => {
                    crate::newgrf_badge::get_debug_id((*scopes).self_scope.data.badge)
                }
                ResolverClass::CANAL => crate::newgrf_canal::get_debug_id((*scopes).state.cast()),
                ResolverClass::RAIL_TYPE => (*(*scopes).self_scope.data.rail_type).get_debug_id(),
                ResolverClass::ROAD_TYPE => (*(*scopes).self_scope.data.road_type).get_debug_id(),
                _ => 0,
            }
        }
    }
}

/// The methods every resolver object inherits from `ResolverObject`, for a Rust-built object
/// that names its sprite-group table. `'t` is the table's lifetime, which outlives the
/// object's borrow so that a method can take the table before binding the object.
pub(crate) trait ResolverObjectMethods<'t> {
    /// The sprite-group table the object resolves through.
    fn sprite_groups(&self) -> &'t Services;
    /// The object's record, with its scopes bound where the object is now.
    fn bind(&mut self) -> *mut ResolverObject;
    /// The object's `ResolverObject`.
    fn resolver_object(&self) -> &ResolverObject;

    /// `ResolverObject::ResolveCallback`.
    #[expect(unsafe_code, reason = "the object's own record and the caller's span")]
    fn resolve_callback(&mut self, regs100: RegisterSpan) -> CallbackResult {
        let common = self.sprite_groups();
        let ro = self.bind();
        // SAFETY: The object is this caller's, its spec's file and groups are live, and the
        // span is the caller's.
        unsafe { ResolverObject::resolve_callback(common, ro, regs100) }
    }

    /// `ResolverObject::Resolve<ResultSpriteGroup>`: the result sprite group, or null.
    #[expect(unsafe_code, reason = "the object's own record")]
    fn resolve_result_sprite_group(&mut self) -> *const SpriteGroup {
        let common = self.sprite_groups();
        let ro = self.bind();
        // SAFETY: The object is this caller's, and its spec's file and groups are live.
        unsafe { ResolverObject::resolve_result_sprite_group(common, ro) }
    }

    /// `ResolverObject::Resolve<TileLayoutSpriteGroup>`: the tile layout group, or `None`.
    #[expect(
        unsafe_code,
        reason = "the object's own record, and a group that nothing changes"
    )]
    fn resolve_tile_layout_sprite_group(&mut self) -> Option<&TileLayoutSpriteGroup> {
        let common = self.sprite_groups();
        let ro = self.bind();
        // SAFETY: The object is this caller's, and its spec's file and groups are live. A result of
        // this kind addresses a whole `TileLayoutSpriteGroup`, which only loading `NewGRF`s changes
        // or frees; that does not happen while a resolver object lives.
        unsafe { ResolverObject::resolve_tile_layout_sprite_group(common, ro).as_ref() }
    }

    /// `ResolverObject::ResolveRerandomisation`.
    #[expect(unsafe_code, reason = "the object's own record")]
    fn resolve_rerandomisation(&mut self) {
        let common = self.sprite_groups();
        let ro = self.bind();
        // SAFETY: The object is this caller's, and its spec's file and groups are live.
        unsafe { ResolverObject::resolve_rerandomisation(common, ro) };
    }

    /// `ResolverObject::GetReseedSum`.
    #[expect(unsafe_code, reason = "the object's own record")]
    fn get_reseed_sum(&self) -> u32 {
        // SAFETY: The object's own record.
        unsafe { ResolverObject::get_reseed_sum(self.resolver_object()) }
    }

    /// `ResolverObject::GetScope(VSG_SCOPE_SELF)->GetVariable(variable, parameter, available)`.
    #[expect(unsafe_code, reason = "the object's own record")]
    fn resolve_self_variable(&mut self, variable: u8, parameter: u32, available: &mut bool) -> u32 {
        let common = self.sprite_groups();
        let ro = self.bind();
        // SAFETY: The object is this caller's, its spec's file and groups are live, and its
        // self scope was just bound above.
        unsafe {
            (*ro)
                .scopes
                .self_scope
                .get_variable(common, ro, variable, parameter, available)
        }
    }
}

/// `SpecializedResolverObject<RandomTriggers>`: specialization of [`ResolverObject`] with
/// type-safe access to `RandomTriggers`.
#[repr(C)]
pub struct SpecializedResolverObject<RandomTriggers> {
    /// The base record.
    pub(crate) base: ResolverObject,
    /// The triggers' type.
    triggers: PhantomData<RandomTriggers>,
}

/// The conversions of a trigger set to and from its base integer, which
/// `SpecializedResolverObject` uses.
pub(crate) trait RandomTriggersBase: Copy {
    /// `base()`.
    fn base(self) -> u32;
    /// `static_cast<RandomTriggers>(value)`.
    fn from_base(value: u32) -> Self;
}

impl<RandomTriggers: RandomTriggersBase> SpecializedResolverObject<RandomTriggers> {
    /// The base constructor.
    pub(crate) const fn new(base: ResolverObject) -> Self {
        Self {
            base,
            triggers: PhantomData,
        }
    }

    /// `SpecializedResolverObject::SetWaitingRandomTriggers`: set waiting triggers for
    /// rerandomisation. This is scope independent, even though this is broken-by-design in
    /// most cases.
    ///
    /// # Safety
    /// `ro` is a live record.
    #[expect(unsafe_code, reason = "a field-sized store to the live record")]
    pub(crate) unsafe fn set_waiting_random_triggers(ro: *mut Self, triggers: RandomTriggers) {
        // SAFETY: The caller's contract.
        unsafe {
            (*ro).base.waiting_random_triggers = triggers.base();
        }
    }

    /// `SpecializedResolverObject::GetUsedRandomTriggers`: get the triggers, which were
    /// "consumed" by some rerandomisation. This is scope independent, even though this is
    /// broken-by-design in most cases.
    ///
    /// # Safety
    /// `ro` is a live record.
    #[expect(unsafe_code, reason = "a field-sized load from the live record")]
    pub(crate) unsafe fn get_used_random_triggers(ro: *const Self) -> RandomTriggers {
        // SAFETY: The caller's contract.
        RandomTriggers::from_base(unsafe { (*ro).base.used_random_triggers })
    }
}

/// `std::span<int32_t>` of `ResolveCallback`'s registers: an address and a length. A C++
/// caller's buffer may be uninitialised, so the span is written through its address and never
/// made a Rust slice.
#[derive(Clone, Copy, Debug)]
pub struct RegisterSpan<'a> {
    /// `data()`, or null for an empty span.
    data: *mut i32,
    /// `size()`.
    len: usize,
    /// The caller's buffer, borrowed mutably for as long as the span is used.
    buffer: core::marker::PhantomData<&'a mut [i32]>,
}

impl RegisterSpan<'_> {
    /// The empty span `{}`.
    pub(crate) const EMPTY: RegisterSpan<'static> = RegisterSpan {
        data: ptr::null_mut(),
        len: 0,
        buffer: core::marker::PhantomData,
    };

    /// The span over a C++ caller's `data()` and `size()`.
    ///
    /// # Safety
    /// `data` is null with `len` 0, or addresses `len` writable `int32_t`s that stay valid and
    /// unaliased for the span's lifetime.
    #[expect(unsafe_code, reason = "the caller's contract on the native buffer")]
    pub(crate) const unsafe fn from_raw(data: *mut i32, len: usize) -> Self {
        Self {
            data,
            len,
            buffer: core::marker::PhantomData,
        }
    }
}

impl<'a> From<&'a mut [i32]> for RegisterSpan<'a> {
    fn from(registers: &'a mut [i32]) -> Self {
        Self {
            data: registers.as_mut_ptr(),
            len: registers.len(),
            buffer: core::marker::PhantomData,
        }
    }
}

/// The span over a caller's uninitialised `std::array<int32_t, N>`: the span is written through
/// its address and never read as a Rust slice.
impl<'a> From<&'a mut [core::mem::MaybeUninit<i32>]> for RegisterSpan<'a> {
    fn from(registers: &'a mut [core::mem::MaybeUninit<i32>]) -> Self {
        Self {
            data: registers.as_mut_ptr().cast(),
            len: registers.len(),
            buffer: core::marker::PhantomData,
        }
    }
}

/// A kind of sprite group: a record whose first field is the [`SpriteGroup`] header, whose
/// `kind` is this kind's.
pub(crate) trait SpriteGroupRecord {
    /// The header's `kind`.
    const KIND: SpriteGroupKind;
}

impl SpriteGroupRecord for RealSpriteGroup {
    const KIND: SpriteGroupKind = SpriteGroupKind::REAL;
}
impl SpriteGroupRecord for DeterministicSpriteGroup {
    const KIND: SpriteGroupKind = SpriteGroupKind::DETERMINISTIC;
}
impl SpriteGroupRecord for RandomizedSpriteGroup {
    const KIND: SpriteGroupKind = SpriteGroupKind::RANDOMIZED;
}
impl SpriteGroupRecord for CallbackResultSpriteGroup {
    const KIND: SpriteGroupKind = SpriteGroupKind::CALLBACK;
}
impl SpriteGroupRecord for ResultSpriteGroup {
    const KIND: SpriteGroupKind = SpriteGroupKind::RESULT;
}
impl SpriteGroupRecord for TileLayoutSpriteGroup {
    const KIND: SpriteGroupKind = SpriteGroupKind::LAYOUT;
}
impl SpriteGroupRecord for IndustryProductionSpriteGroup {
    const KIND: SpriteGroupKind = SpriteGroupKind::PRODUCTION;
}

impl SpriteGroup {
    /// The record of kind `T` that the header `group` starts: the same address. The caller has
    /// read the header's `kind`.
    pub(crate) const fn record<T: SpriteGroupRecord>(group: *const Self) -> *const T {
        group.cast()
    }

    /// The header of a new group of kind `T` at pool index `index`, whose `nfo_line` is the
    /// original's default.
    pub(crate) const fn of<T: SpriteGroupRecord>(index: SpriteGroupID) -> Self {
        Self {
            index,
            kind: T::KIND,
            nfo_line: 0,
        }
    }
}

impl RealSpriteGroup {
    /// `RealSpriteGroup()`.
    pub(crate) const fn new(base: SpriteGroup) -> Self {
        Self {
            base,
            loaded: NativeVec::new(),
            loading: NativeVec::new(),
        }
    }
}

/// `DeterministicSpriteGroupResult`'s default: not calculated, no group.
const NO_RESULT: DeterministicSpriteGroupResult = DeterministicSpriteGroupResult {
    calculated_result: false,
    group: ptr::null(),
};

impl DeterministicSpriteGroup {
    /// `DeterministicSpriteGroup()`.
    pub(crate) const fn new(base: SpriteGroup) -> Self {
        Self {
            base,
            var_scope: VarSpriteGroupScope::VSG_BEGIN,
            size: DeterministicSpriteGroupSize::DSG_SIZE_BYTE,
            adjusts: NativeVec::new(),
            ranges: NativeVec::new(),
            default_result: NO_RESULT,
            error_group: ptr::null(),
        }
    }
}

impl DeterministicSpriteGroupAdjust {
    /// The value-initialised adjust, which `adjusts.emplace_back()` appends.
    pub(crate) const DEFAULT: Self = Self {
        operation: DeterministicSpriteGroupAdjustOperation::DSGA_OP_ADD,
        r#type: DeterministicSpriteGroupAdjustType::DSGA_TYPE_NONE,
        variable: 0,
        parameter: 0,
        shift_num: 0,
        and_mask: 0,
        add_val: 0,
        divmod_val: 0,
        subroutine: ptr::null(),
    };
}

impl DeterministicSpriteGroupRange {
    /// The value-initialised range, which `ranges.emplace_back()` appends.
    pub(crate) const DEFAULT: Self = Self {
        result: NO_RESULT,
        low: 0,
        high: 0,
    };
}

impl RandomizedSpriteGroup {
    /// `RandomizedSpriteGroup()`.
    pub(crate) const fn new(base: SpriteGroup) -> Self {
        Self {
            base,
            var_scope: VarSpriteGroupScope::VSG_BEGIN,
            cmp_mode: RandomizedSpriteGroupCompareMode::RSG_CMP_ANY,
            triggers: 0,
            count: 0,
            lowest_randbit: 0,
            groups: NativeVec::new(),
        }
    }
}

impl TileLayoutSpriteGroup {
    /// `TileLayoutSpriteGroup()`.
    pub(crate) fn new(base: SpriteGroup) -> Self {
        Self {
            base,
            dts: NewGRFSpriteLayout::default(),
        }
    }
}

impl IndustryProductionSpriteGroup {
    /// `IndustryProductionSpriteGroup()`.
    pub(crate) const fn new(base: SpriteGroup) -> Self {
        Self {
            base,
            version: 0,
            num_input: 0,
            subtract_input: [0; INDUSTRY_NUM_INPUTS],
            cargo_input: [CargoType::from_base(0); INDUSTRY_NUM_INPUTS],
            num_output: 0,
            add_output: [0; INDUSTRY_NUM_OUTPUTS],
            cargo_output: [CargoType::from_base(0); INDUSTRY_NUM_OUTPUTS],
            again: 0,
        }
    }
}

/// `SpriteGroupPool`'s `Tgrowth_step`.
const SPRITE_GROUP_GROWTH_STEP: usize = 1024;

/// The alignment of every group's allocation, the largest of the kinds': the pool frees a
/// group by its size alone.
const SPRITE_GROUP_ALIGN: usize = {
    let mut align = align_of::<SpriteGroup>();
    let kinds = [
        align_of::<RealSpriteGroup>(),
        align_of::<DeterministicSpriteGroup>(),
        align_of::<RandomizedSpriteGroup>(),
        align_of::<CallbackResultSpriteGroup>(),
        align_of::<ResultSpriteGroup>(),
        align_of::<TileLayoutSpriteGroup>(),
        align_of::<IndustryProductionSpriteGroup>(),
    ];
    let mut i = 0;
    while i < kinds.len() {
        if kinds[i] > align {
            align = kinds[i];
        }
        i += 1;
    }
    align
};

/// `_spritegroup_pool`: the pool of every sprite group, made at its first use and never
/// freed, as the original's static.
static SPRITE_GROUP_POOL: GameState<*mut PoolCore> = GameState::new(ptr::null_mut());

/// The allocation layout of a group of `size` bytes.
fn group_layout(size: usize) -> std::alloc::Layout {
    std::alloc::Layout::from_size_align(size, SPRITE_GROUP_ALIGN)
        .expect("a group's size is a multiple of its power-of-two alignment")
}

/// The pool's `allocate`: `std::allocator<uint8_t>::allocate(size)`, whose bytes are not
/// zeroed.
#[expect(unsafe_code, reason = "the pool's allocation leaf")]
unsafe extern "C" fn allocate_group_bytes(_: *mut c_void, size: usize) -> *mut c_void {
    let layout = group_layout(size);
    // SAFETY: Every kind's size is nonzero.
    let bytes = unsafe { std::alloc::alloc(layout) };
    if bytes.is_null() {
        std::alloc::handle_alloc_error(layout);
    }
    bytes.cast()
}

/// The pool's `deallocate`, with the size the group was allocated with.
#[expect(unsafe_code, reason = "the pool's deallocation leaf")]
unsafe extern "C" fn deallocate_group_bytes(_: *mut c_void, group: *mut c_void, size: usize) {
    // SAFETY: The pool frees a group it allocated, with its size.
    unsafe { std::alloc::dealloc(group.cast(), group_layout(size)) };
}

/// The pool's `set_index`: a store to the new group's header, whose other bytes are not yet
/// written.
#[expect(unsafe_code, reason = "a field-sized store to the new group's header")]
#[expect(
    clippy::cast_possible_truncation,
    reason = "Tindex{static_cast<Tindex::BaseType>(index)} of the pool's set_index"
)]
unsafe extern "C" fn set_group_index(_: *mut c_void, group: *mut c_void, index: usize) {
    // SAFETY: `group` is the pool's new allocation, large enough for the header.
    unsafe { (&raw mut (*group.cast::<SpriteGroup>()).index).write(SpriteGroupID(index as u32)) };
}

/// The pool's `destroy`: `delete group`.
#[expect(unsafe_code, reason = "the pool's destruction leaf")]
unsafe extern "C" fn destroy_group_leaf(_: *mut c_void, group: *mut c_void) {
    // SAFETY: The pool destroys a live group of its own.
    unsafe { destroy_group(group.cast()) };
}

/// The pool's `post_destructor`: `SpriteGroup` has none.
extern "C" fn group_post_destructor(_: *mut c_void, _: usize) {}

/// The sprite-group pool, made at its first use.
#[expect(unsafe_code, reason = "the process-wide pool's slot")]
fn sprite_group_pool() -> *mut PoolCore {
    // SAFETY: The module's contract: the game-state mutex serializes the slot.
    unsafe {
        let slot = SPRITE_GROUP_POOL.get();
        if (*slot).is_null() {
            let config = PoolConfig {
                max_size: SpriteGroupID::End.0 as usize,
                growth_step: SPRITE_GROUP_GROWTH_STEP,
                cache: false,
                item_size: size_of::<SpriteGroup>(),
                assertions: services_assert::asserting(),
            };
            let ops = NativeOps {
                context: ptr::null_mut(),
                allocate: allocate_group_bytes,
                deallocate: deallocate_group_bytes,
                set_index: set_group_index,
                destroy: destroy_group_leaf,
                post_destructor: group_post_destructor,
            };
            *slot = Box::into_raw(PoolCore::new(config, ops));
        }
        *slot
    }
}

/// The typed view of the sprite-group pool.
#[expect(unsafe_code, reason = "a view of the process-wide pool")]
pub(crate) fn sprite_groups() -> TypedPool<SpriteGroupID, SpriteGroup, SpriteGroup> {
    // SAFETY: The pool is never freed.
    unsafe { TypedPool::from_descriptor(PoolCore::descriptor(sprite_group_pool())) }
}

/// The sprite-group pool's descriptor, which the fixtures' inline pool readers view.
#[cfg(feature = "native-test-support")]
#[expect(unsafe_code, reason = "the process-wide pool")]
pub(crate) fn pool_descriptor() -> *const crate::pool::PoolDescriptor {
    // SAFETY: The pool is never freed.
    unsafe { PoolCore::descriptor(sprite_group_pool()) }
}

/// `SpriteGroup::CanAllocateItem(n)`: whether `n` more groups fit, which the next `n`
/// allocations' assertion credit records.
#[expect(unsafe_code, reason = "the process-wide pool")]
pub(crate) fn can_allocate_item(n: usize) -> bool {
    // SAFETY: The module's contract: the game-state mutex serializes the pool.
    unsafe { PoolCore::can_allocate(sprite_group_pool(), n) }
}

/// `SpriteGroup::Get(index)`.
#[expect(unsafe_code, reason = "the process-wide pool")]
pub(crate) fn get(index: SpriteGroupID) -> *const SpriteGroup {
    // SAFETY: As above.
    unsafe { sprite_groups().get(index) }
}

/// `new T(...)`: `Pool::GetNew` of a group of kind `T`, whose value `init` builds from its
/// header, keeping the index the pool stored. `FatalError` when the pool is full.
///
/// # Safety
/// The module's contract: the game-state mutex serializes the pool.
#[expect(unsafe_code, reason = "allocates and initialises a pool item")]
pub(crate) unsafe fn allocate_group<T: SpriteGroupRecord>(
    init: impl FnOnce(SpriteGroup) -> T,
) -> *mut T {
    let pool = sprite_group_pool();
    // SAFETY: The caller's contract; the allocation is the pool's, of `T`'s size, and its
    // header's index is the one `set_index` stored. The record is written before it is bound.
    unsafe {
        let Ok(group) = PoolCore::allocate(pool, size_of::<T>()) else {
            crate::error_func::fatal_error("SpriteGroup: no more free items");
        };
        let index = (*group.cast::<SpriteGroup>()).index;
        group.cast::<T>().write(init(SpriteGroup::of::<T>(index)));
        PoolCore::bind_record(pool, index.0 as usize, group);
        group.cast()
    }
}

/// Drop the record of kind `T` that `group` starts, and return its size.
///
/// # Safety
/// `group` is a live group of kind `T`, not read after.
#[expect(unsafe_code, reason = "drops a record in place")]
unsafe fn drop_group<T: SpriteGroupRecord>(group: *mut SpriteGroup) -> usize {
    // SAFETY: The caller's contract.
    unsafe { ptr::drop_in_place(group.cast::<T>()) };
    size_of::<T>()
}

/// The destructor of the record `group` starts (its vectors, or its layout), by its kind; the
/// record's size.
///
/// # Safety
/// `group` is a live group, not read after.
#[expect(unsafe_code, reason = "drops a record in place")]
pub(crate) unsafe fn drop_group_in_place(group: *mut SpriteGroup) -> usize {
    // SAFETY: The caller's contract; the header's kind is its record's.
    unsafe {
        match (*group).kind {
            SpriteGroupKind::REAL => drop_group::<RealSpriteGroup>(group),
            SpriteGroupKind::DETERMINISTIC => drop_group::<DeterministicSpriteGroup>(group),
            SpriteGroupKind::RANDOMIZED => drop_group::<RandomizedSpriteGroup>(group),
            SpriteGroupKind::CALLBACK => drop_group::<CallbackResultSpriteGroup>(group),
            SpriteGroupKind::RESULT => drop_group::<ResultSpriteGroup>(group),
            SpriteGroupKind::LAYOUT => drop_group::<TileLayoutSpriteGroup>(group),
            SpriteGroupKind::PRODUCTION => drop_group::<IndustryProductionSpriteGroup>(group),
            _ => services_assert::not_reached(),
        }
    }
}

/// `delete group`: the kind's destructor (its vectors, or its layout), then `FreeItem`.
///
/// # Safety
/// `group` is a live group of the pool, not read after.
#[expect(unsafe_code, reason = "destroys a pool item")]
pub(crate) unsafe fn destroy_group(group: *mut SpriteGroup) {
    let pool = sprite_group_pool();
    // SAFETY: The caller's contract; the record is retired before it is dropped, and freed
    // with its kind's size.
    unsafe {
        let index = (*group).index.0 as usize;
        PoolCore::retire_record(pool, index);
        let size = drop_group_in_place(group);
        PoolCore::free_item(pool, size, index);
    }
}

/// `SpriteGroupPool::CleanPool`: destroy every group in ascending index order and reset the
/// pool, so that the next group's index is 0.
#[expect(unsafe_code, reason = "the process-wide pool")]
pub(crate) fn clean_pool() {
    // SAFETY: The module's contract: the game-state mutex serializes the pool.
    unsafe { PoolCore::clean(sprite_group_pool()) };
}

/// `_spritegroup_pool.CleanPool()`, for the C++ pool facade that `PoolBase::Clean` reaches.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_spritegroup_pool_clean() {
    clean_pool();
}

/// `RealSpriteGroup::loaded`: loaded = in motion. For stations the meaning is different -
/// loaded is for stations with small amount of cargo.
/// `group` is a `RealSpriteGroup`.
#[expect(unsafe_code, reason = "a read of the live group's vector")]
pub(crate) fn loaded(group: *const SpriteGroup) -> RealGroups {
    // SAFETY: The module's contract: the group is live; field-sized loads.
    unsafe { RealGroups::of(&raw const (*SpriteGroup::record::<RealSpriteGroup>(group)).loaded) }
}

/// `RealSpriteGroup::loading`: loading = not moving. For stations the meaning is different -
/// loading is for stations with a lot of cargo.
/// `group` is a `RealSpriteGroup`.
#[expect(unsafe_code, reason = "a read of the live group's vector")]
pub(crate) fn loading(group: *const SpriteGroup) -> RealGroups {
    // SAFETY: The module's contract: the group is live; field-sized loads.
    unsafe { RealGroups::of(&raw const (*SpriteGroup::record::<RealSpriteGroup>(group)).loading) }
}

/// A group vector's `data()` and `size()`, read in place.
#[derive(Clone, Copy)]
struct Vector<T> {
    /// `data()`.
    data: *const T,
    /// `size()`.
    len: usize,
}

/// Read the vector member `vector` of a live group: two field-sized loads.
///
/// # Safety
/// `vector` is a live group's member.
#[expect(unsafe_code, reason = "a read of a live group's vector")]
unsafe fn vector<T>(vector: *const NativeVec<T>) -> Vector<T> {
    // SAFETY: The caller's contract.
    let (data, len) = unsafe { NativeVec::raw_parts(vector) };
    Vector { data, len }
}

/// A `RealSpriteGroup`'s list of groups (can be `SpriteID`s or Callback results), read in place.
#[derive(Clone, Copy)]
pub(crate) struct RealGroups {
    /// `data()`.
    pub(crate) data: *const *const SpriteGroup,
    /// `size()`.
    pub(crate) len: usize,
}

impl RealGroups {
    /// The data and size of the live vector `vector`.
    ///
    /// # Safety
    /// `vector` is live.
    #[expect(unsafe_code, reason = "a read of the live vector")]
    unsafe fn of(groups: *const NativeVec<*const SpriteGroup>) -> Self {
        // SAFETY: The caller's contract.
        let Vector { data, len } = unsafe { vector(groups) };
        Self { data, len }
    }
}

impl SpriteGroup {
    /// `SpriteGroup::Resolve`: `ResolverObject` (re)entry point. This cannot be made a call
    /// to a virtual function because virtual functions do not like nullptr and checking for
    /// nullptr *everywhere* is more cumbersome than this little helper function. `group` is
    /// the group to resolve for, `ro` the information needed to resolve the group, and
    /// `top_level` true if this is a top-level `SpriteGroup`, false if used nested in another
    /// `SpriteGroup`.
    ///
    /// # Safety
    /// The module's contract.
    #[expect(unsafe_code, reason = "the module's contract")]
    unsafe fn resolve(
        s: &Services,
        group: *const Self,
        ro: *mut ResolverObject,
        top_level: bool,
    ) -> ResolverResult {
        if group.is_null() {
            return ResolverResult::Monostate;
        }

        // SAFETY: The module's contract.
        unsafe {
            let grf = (*ro).grffile;
            let Some(profiler) = newgrf_profiling::active_profiler(grf) else {
                return Self::resolve_virtual(s, group, ro);
            };

            if top_level {
                newgrf_profiling::begin_resolve(profiler, s, ro);
                let result = Self::resolve_virtual(s, group, ro);
                newgrf_profiling::end_resolve(profiler, result);
                result
            } else {
                newgrf_profiling::recursive_resolve(profiler);
                Self::resolve_virtual(s, group, ro)
            }
        }
    }

    /// The virtual `SpriteGroup::Resolve(ResolverObject &)`, dispatched on the group's kind.
    ///
    /// # Safety
    /// The module's contract.
    #[expect(unsafe_code, reason = "the module's contract")]
    unsafe fn resolve_virtual(
        s: &Services,
        group: *const Self,
        ro: *mut ResolverObject,
    ) -> ResolverResult {
        // SAFETY: The module's contract.
        unsafe {
            match (*group).kind {
                SpriteGroupKind::REAL => resolve_real_sprite_group(s, group, ro),
                SpriteGroupKind::DETERMINISTIC => resolve_deterministic(s, group, ro),
                SpriteGroupKind::RANDOMIZED => resolve_randomized(s, group, ro),
                SpriteGroupKind::CALLBACK => ResolverResult::CallbackResult(
                    (*group.cast::<CallbackResultSpriteGroup>()).result,
                ),
                SpriteGroupKind::RESULT => ResolverResult::ResultSpriteGroup(group),
                SpriteGroupKind::LAYOUT => ResolverResult::TileLayoutSpriteGroup(group),
                SpriteGroupKind::PRODUCTION => ResolverResult::IndustryProductionSpriteGroup(group),
                SpriteGroupKind::NATIVE => (s.native)(group, ro).into(),
                _ => services_assert::not_reached(),
            }
        }
    }
}

/// The static `GetVariable`: the variables common to every scope, else the scope's own.
///
/// # Safety
/// The module's contract, and `available` is writable.
#[expect(unsafe_code, reason = "the module's contract")]
#[expect(
    clippy::cast_sign_loss,
    reason = "the original returns the int register as uint32_t"
)]
unsafe fn get_variable(
    s: &Services,
    ro: *mut ResolverObject,
    scope: ScopeResolver,
    variable: u8,
    parameter: u32,
    available: *mut bool,
) -> u32 {
    // SAFETY: The module's contract.
    unsafe {
        match variable {
            0x0C => u32::from((*ro).callback.to_underlying()),
            0x10 => (*ro).callback_param1,
            0x18 => (*ro).callback_param2,
            0x1C => (*ro).last_value,

            0x5F => (scope.get_random_bits(s) << 8) | scope.get_random_triggers(s),

            0x7D => get_register(parameter) as u32,

            0x7F => {
                let grffile = (*ro).grffile;
                if grffile.is_null() {
                    return 0;
                }
                GRFFileRef::of(s.shared(), grffile).get_param(parameter)
            }

            _ => {
                // First handle variables common with Action7/9/D
                if variable < 0x40 {
                    let shared = s.shared();
                    if let Some(value) = crate::newgrf::get_global_variable(
                        shared,
                        variable,
                        GRFFileRef::new(shared, (*ro).grffile),
                    ) {
                        return value;
                    }
                }
                // Not a common variable, so evaluate the feature specific variables
                scope.get_variable(s, ro, variable, parameter, available)
            }
        }
    }
}

/// The unsigned type `U` and signed type `S` of an adjustment size, as `EvalAdjustT`'s
/// template parameters: each converts a `uint32_t` to the type, and the type back to the
/// `uint32_t` or `int` that C++'s promotion gives.
trait AdjustSize {
    /// `(U)v`, promoted.
    fn unsigned(v: u32) -> u32;
    /// `(S)v`, promoted.
    fn signed(v: u32) -> i32;
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's (U) and (S) narrowing casts"
)]
impl AdjustSize for (u8, i8) {
    fn unsigned(v: u32) -> u32 {
        u32::from(v as u8)
    }
    fn signed(v: u32) -> i32 {
        i32::from(v as i8)
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's (U) and (S) narrowing casts"
)]
impl AdjustSize for (u16, i16) {
    fn unsigned(v: u32) -> u32 {
        u32::from(v as u16)
    }
    fn signed(v: u32) -> i32 {
        i32::from(v as i16)
    }
}

#[expect(clippy::cast_possible_wrap, reason = "the original's (S) cast")]
impl AdjustSize for (u32, i32) {
    fn unsigned(v: u32) -> u32 {
        v
    }
    fn signed(v: u32) -> i32 {
        v as i32
    }
}

/// `EvalAdjustT`: evaluate an adjustment for a variable of the given size. `T` is the pair of
/// the unsigned type and the signed type to use. Byte and word operands promote to `int`
/// before the arithmetic, so only dword arithmetic wraps at 32 bits; the result is truncated
/// to the unsigned type, as the original's return type `U` truncates it.
///
/// # Safety
/// The module's contract, and `adjust` is the group's live element.
#[expect(unsafe_code, reason = "the module's contract")]
#[expect(
    clippy::match_same_arms,
    reason = "DSGA_OP_RST and the original's default both return value"
)]
#[expect(
    clippy::cast_sign_loss,
    reason = "the original's int results stored to uint32_t value and returned as U"
)]
#[expect(
    clippy::cast_possible_wrap,
    reason = "the original's promotion of a byte or word (U)last_value to int"
)]
unsafe fn eval_adjust_t<T: AdjustSize>(
    adjust: *const DeterministicSpriteGroupAdjust,
    s: &Services,
    ro: *mut ResolverObject,
    scope: ScopeResolver,
    last_value: u32,
    mut value: u32,
) -> u32 {
    type Op = DeterministicSpriteGroupAdjustOperation;
    let unsigned = T::unsigned;
    let signed = T::signed;
    let last_value = unsigned(last_value);
    // SAFETY (each field load): the caller's contract.
    value >>= unsafe { (*adjust).shift_num };
    value &= unsafe { (*adjust).and_mask };

    match unsafe { (*adjust).r#type } {
        DeterministicSpriteGroupAdjustType::DSGA_TYPE_DIV => {
            value = int_divide(
                || s,
                signed(value).wrapping_add(signed(unsafe { (*adjust).add_val })),
                signed(unsafe { (*adjust).divmod_val }),
            ) as u32;
        }
        DeterministicSpriteGroupAdjustType::DSGA_TYPE_MOD => {
            value = int_remainder(
                || s,
                signed(value).wrapping_add(signed(unsafe { (*adjust).add_val })),
                signed(unsafe { (*adjust).divmod_val }),
            ) as u32;
        }
        _ => {}
    }

    let result = match unsafe { (*adjust).operation } {
        Op::DSGA_OP_ADD => last_value.wrapping_add(value),
        Op::DSGA_OP_SUB => last_value.wrapping_sub(value),
        Op::DSGA_OP_SMIN => signed(last_value).min(signed(value)) as u32,
        Op::DSGA_OP_SMAX => signed(last_value).max(signed(value)) as u32,
        Op::DSGA_OP_UMIN => last_value.min(unsigned(value)),
        Op::DSGA_OP_UMAX => last_value.max(unsigned(value)),
        // `value` is tested whole and narrowed after: a value whose low byte or word is zero
        // divides by zero, and a dword `INT32_MIN / -1` overflows; both reach the native
        // division.
        Op::DSGA_OP_SDIV => {
            (if value == 0 {
                signed(last_value)
            } else {
                int_divide(|| s, signed(last_value), signed(value))
            }) as u32
        }
        Op::DSGA_OP_SMOD => {
            (if value == 0 {
                signed(last_value)
            } else {
                int_remainder(|| s, signed(last_value), signed(value))
            }) as u32
        }
        // A byte or word `(U)` operand promotes to `int`; a dword's divisor is `value` itself,
        // which is not zero here.
        Op::DSGA_OP_UDIV => {
            if value == 0 {
                last_value
            } else if unsigned(value) == 0 {
                int_divide(|| s, last_value as i32, 0) as u32
            } else {
                last_value / unsigned(value)
            }
        }
        Op::DSGA_OP_UMOD => {
            if value == 0 {
                last_value
            } else if unsigned(value) == 0 {
                int_remainder(|| s, last_value as i32, 0) as u32
            } else {
                last_value % unsigned(value)
            }
        }
        Op::DSGA_OP_MUL => last_value.wrapping_mul(value),
        Op::DSGA_OP_AND => last_value & value,
        Op::DSGA_OP_OR => last_value | value,
        Op::DSGA_OP_XOR => last_value ^ value,
        Op::DSGA_OP_STO => {
            set_register(unsigned(value), signed(last_value));
            last_value
        }
        Op::DSGA_OP_RST => value,
        Op::DSGA_OP_STOP => {
            witness::hit(witness::ACTION2_STORAGE);
            // SAFETY: The caller's contract.
            unsafe { scope.store_psa(s, ro, unsigned(value), signed(last_value)) };
            last_value
        }
        // mask 'value' to 5 bits, which should behave the same on all architectures.
        Op::DSGA_OP_ROR => last_value.rotate_right(unsigned(value) & 0x1F),
        Op::DSGA_OP_SCMP => match signed(last_value).cmp(&signed(value)) {
            std::cmp::Ordering::Equal => 1,
            std::cmp::Ordering::Less => 0,
            std::cmp::Ordering::Greater => 2,
        },
        Op::DSGA_OP_UCMP => match last_value.cmp(&unsigned(value)) {
            std::cmp::Ordering::Equal => 1,
            std::cmp::Ordering::Less => 0,
            std::cmp::Ordering::Greater => 2,
        },
        // Same behaviour as in ParamSet, mask 'value' to 5 bits, which should behave the same
        // on all architectures.
        Op::DSGA_OP_SHL => last_value << (unsigned(value) & 0x1F),
        Op::DSGA_OP_SHR => last_value >> (unsigned(value) & 0x1F),
        Op::DSGA_OP_SAR => (signed(last_value) >> (unsigned(value) & 0x1F)) as u32,
        _ => value,
    };
    unsigned(result)
}

/// Whether the original's `int` division `a / b` or `a % b` is undefined: a zero divisor, or
/// `INT32_MIN` by `-1`. On x86-64 either traps with `SIGFPE`.
const fn traps(a: i32, b: i32) -> bool {
    b == 0 || (a == i32::MIN && b == -1)
}

/// `a / b` on `int` operands. Where the original's division traps, the native division of the
/// sprite-group table `sprite_groups` returns performs it, so the processor's trap, the signal
/// and the crash log are the original's; the table is resolved only then.
pub(crate) fn int_divide<'s>(sprite_groups: impl FnOnce() -> &'s Services, a: i32, b: i32) -> i32 {
    if traps(a, b) {
        return (sprite_groups().divide)(a, b);
    }
    a / b
}

/// `a % b` on `int` operands, as [`int_divide`].
pub(crate) fn int_remainder<'s>(
    sprite_groups: impl FnOnce() -> &'s Services,
    a: i32,
    b: i32,
) -> i32 {
    if traps(a, b) {
        return (sprite_groups().remainder)(a, b);
    }
    a % b
}

/// `RangeHighComparator`.
///
/// # Safety
/// `range` is a live element of a group's ranges.
#[expect(unsafe_code, reason = "a field-sized load from the group's live range")]
unsafe fn range_high_comparator(range: *const DeterministicSpriteGroupRange, value: u32) -> bool {
    // SAFETY: The caller's contract.
    unsafe { (*range).high < value }
}

/// `DeterministicSpriteGroup::Resolve`.
///
/// # Safety
/// The module's contract, and `group` is a `DeterministicSpriteGroup`.
#[expect(unsafe_code, reason = "the module's contract")]
#[expect(
    clippy::cast_possible_truncation,
    reason = "GB(value, 0, 15) returned as the uint16_t CallbackResult"
)]
unsafe fn resolve_deterministic(
    s: &Services,
    group: *const SpriteGroup,
    ro: *mut ResolverObject,
) -> ResolverResult {
    let mut last_value: u32 = 0;
    let mut value: u32 = 0;

    let group = SpriteGroup::record::<DeterministicSpriteGroup>(group);
    // SAFETY: The module's contract.
    unsafe {
        let scope = ResolverObject::get_scope(s, ro, (*group).var_scope, 0);

        let adjusts = vector(&raw const (*group).adjusts);
        for index in 0..adjusts.len {
            let adjust = adjusts.data.add(index);
            // Try to get the variable. We shall assume it is available, unless told
            // otherwise.
            let mut available = true;
            let variable = (*adjust).variable;
            if variable == 0x7E {
                witness::hit(witness::ACTION2_PROCEDURE);
                let subgroup = SpriteGroup::resolve(s, (*adjust).subroutine, ro, false);
                value = match subgroup {
                    ResolverResult::CallbackResult(subvalue) => u32::from(subvalue),
                    _ => u32::from(u16::MAX),
                };

                // Note: 'last_value' and 'reseed' are shared between the main chain and the
                // procedure
            } else if variable == 0x7B {
                witness::hit(witness::ACTION2_INDIRECT);
                value = get_variable(
                    s,
                    ro,
                    scope,
                    (*adjust).parameter,
                    last_value,
                    &raw mut available,
                );
            } else {
                value = get_variable(
                    s,
                    ro,
                    scope,
                    variable,
                    u32::from((*adjust).parameter),
                    &raw mut available,
                );
            }

            if !available {
                // Unsupported variable: skip further processing and return either the group
                // from the first range or the default group.
                witness::hit(witness::ACTION2_ERROR);
                return SpriteGroup::resolve(s, (*group).error_group, ro, false);
            }

            value = match (*group).size {
                DeterministicSpriteGroupSize::DSG_SIZE_BYTE => {
                    eval_adjust_t::<(u8, i8)>(adjust, s, ro, scope, last_value, value)
                }
                DeterministicSpriteGroupSize::DSG_SIZE_WORD => {
                    eval_adjust_t::<(u16, i16)>(adjust, s, ro, scope, last_value, value)
                }
                DeterministicSpriteGroupSize::DSG_SIZE_DWORD => {
                    eval_adjust_t::<(u32, i32)>(adjust, s, ro, scope, last_value, value)
                }
                _ => services_assert::not_reached(),
            };
            last_value = value;
        }

        (*ro).last_value = last_value;

        let mut result = (*group).default_result;

        let ranges = vector(&raw const (*group).ranges);
        if ranges.len > 4 {
            witness::hit(witness::ACTION2_BINARY);
            // std::lower_bound over the ranges, comparing each probed range's `high`.
            let mut lower = 0;
            let mut count = ranges.len;
            while count > 0 {
                let step = count / 2;
                let middle = lower + step;
                if range_high_comparator(ranges.data.add(middle), value) {
                    lower = middle + 1;
                    count -= step + 1;
                } else {
                    count = step;
                }
            }
            if lower != ranges.len {
                let lower = ranges.data.add(lower);
                let low = (*lower).low;
                if low <= value {
                    native_assert!(low <= value && value <= (*lower).high);
                    result = (*lower).result;
                }
            }
        } else {
            witness::hit(witness::ACTION2_LINEAR);
            for index in 0..ranges.len {
                let range = ranges.data.add(index);
                if (*range).low <= value && value <= (*range).high {
                    result = (*range).result;
                    break;
                }
            }
        }

        if result.calculated_result {
            return ResolverResult::CallbackResult(gb(value, 0, 15) as CallbackResult);
        }
        SpriteGroup::resolve(s, result.group, ro, false)
    }
}

/// `RandomizedSpriteGroup::Resolve`.
///
/// # Safety
/// The module's contract, and `group` is a `RandomizedSpriteGroup`.
#[expect(unsafe_code, reason = "the module's contract")]
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's uint8_t match and index, and (uint)groups.size() and the size_t reseed stored to uint32_t"
)]
unsafe fn resolve_randomized(
    s: &Services,
    group: *const SpriteGroup,
    ro: *mut ResolverObject,
) -> ResolverResult {
    let group = SpriteGroup::record::<RandomizedSpriteGroup>(group);
    // SAFETY: The module's contract.
    unsafe {
        let var_scope = (*group).var_scope;
        let scope = ResolverObject::get_scope(s, ro, var_scope, (*group).count);
        let groups = vector(&raw const (*group).groups);
        // An unchecked NewGRF byte: the original's shifts wrap a count past the operand's width.
        let lowest_randbit = u32::from((*group).lowest_randbit);
        if (*ro).callback == CallbackID::CBID_RANDOM_TRIGGER {
            // Handle triggers
            let triggers = (*group).triggers;
            let r#match = triggers & ResolverObject::get_waiting_random_triggers(ro) as u8;
            let res = if (*group).cmp_mode == RandomizedSpriteGroupCompareMode::RSG_CMP_ANY {
                r#match != 0
            } else {
                r#match == triggers
            };

            if res {
                witness::hit(witness::ACTION2_RESEED);
                ResolverObject::add_used_random_triggers(ro, u32::from(r#match));
                // The original indexes `reseed` by `var_scope` unchecked.
                let reseed = (&raw mut (*ro).reseed)
                    .cast::<u32>()
                    .add(usize::from(var_scope.0));
                // `size_t` has 64 bits in the pinned build, so the count wraps at 64 on every target.
                *reseed |= (groups.len as u64)
                    .wrapping_sub(1)
                    .wrapping_shl(lowest_randbit) as u32;
            }
        }

        let mask = (groups.len as u32)
            .wrapping_sub(1)
            .wrapping_shl(lowest_randbit);
        let index = (scope.get_random_bits(s) & mask).wrapping_shr(lowest_randbit) as u8;

        // The original indexes `groups` unchecked.
        SpriteGroup::resolve(s, *groups.data.add(usize::from(index)), ro, false)
    }
}

/// `RealSpriteGroup::Resolve`: call the feature specific evaluation via
/// `ResolverObject::ResolveReal`. The result is either `ResultSpriteGroup`,
/// `CallbackResultSpriteGroup`, or nullptr.
///
/// # Safety
/// The module's contract, and `group` is a `RealSpriteGroup`.
#[expect(unsafe_code, reason = "the module's contract")]
unsafe fn resolve_real_sprite_group(
    s: &Services,
    group: *const SpriteGroup,
    ro: *mut ResolverObject,
) -> ResolverResult {
    // SAFETY: The module's contract.
    unsafe { SpriteGroup::resolve(s, ResolverObject::resolve_real(ro, group), ro, false) }
}

crate::abi::service_table! {
    fn abi_service_table;
    /// The sprite-group table: the bindings of a C++-built object,
    /// the native groups' `Resolve`, the native divisions, and the features' tables.
    "OpenTTDSpriteGroupServices" ["sprite_group_services"] => pub struct Services {
        /// The airport resolver table.
        pub airport: *const crate::newgrf_airport::Services,
        /// `a / b` on `int` operands, performed by the native processor's division.
        pub divide: extern "C" fn(i32, i32) -> i32,
        /// The house resolver table.
        pub house: *const crate::town::resolver::ResolverServices,
        /// The industry resolver table.
        pub industry: *const crate::industry::resolver::ResolverServices,
        /// The virtual `Resolve` of a native group, with the record's C++ object or its view.
        pub native: unsafe extern "C" fn(*const SpriteGroup, *mut ResolverObject) -> ResultValue,
        /// The object table.
        pub object: *const crate::objects::ObjectServices,
        /// `a % b` on `int` operands, performed by the native processor's division.
        pub remainder: extern "C" fn(i32, i32) -> i32,
        /// The class and scopes of a C++-built object.
        pub resolver_binding: unsafe extern "C" fn(*mut NativeResolverObject, *mut ResolverScopes),
        /// The class and state of a C++ scope that a C++ `GetScope` returned.
        pub scope_binding: unsafe extern "C" fn(*mut NativeScopeResolver, *mut ScopeResolver),
        /// The shared table.
        pub shared: *const crate::services::Services,
        /// The vehicle resolver table.
        pub vehicle: *const crate::newgrf_vehicle::Services,
    }
}

/// `ResultSpriteGroup::num_sprites` of the result group `group`.
#[expect(unsafe_code, reason = "a field-sized load from the live group")]
pub(crate) fn result_num_sprites(group: *const SpriteGroup) -> u8 {
    // SAFETY: The module's contract: a resolved result group is live.
    unsafe { (*group.cast::<ResultSpriteGroup>()).num_sprites }
}

/// `ResultSpriteGroup::sprite` of the result group `group`.
#[expect(unsafe_code, reason = "a field-sized load from the live group")]
pub(crate) fn result_sprite(group: *const SpriteGroup) -> crate::gfx_type::SpriteID {
    // SAFETY: The module's contract: a resolved result group is live.
    unsafe { (*group.cast::<ResultSpriteGroup>()).sprite }
}

/// An `IndustryProductionSpriteGroup`, whose members are read and written in place by
/// field-sized loads and stores.
#[derive(Clone, Copy)]
pub(crate) struct ProductionGroup {
    /// The group.
    group: *mut IndustryProductionSpriteGroup,
}

#[expect(
    unsafe_code,
    reason = "unchecked constructor plus raw-pointer reads and non-aliased writes of a live mutable IndustryProductionSpriteGroup's members"
)]
impl ProductionGroup {
    /// The production group `group`.
    ///
    /// # Safety
    /// `group` is an `IndustryProductionSpriteGroup` that outlives the value.
    pub(crate) const unsafe fn new(group: *const SpriteGroup) -> Self {
        Self {
            group: group.cast_mut().cast(),
        }
    }

    /// `version`: production callback version used, or 0xFF if marked invalid.
    pub(crate) fn version(self) -> u8 {
        // SAFETY: `new`'s contract, as for every reader below.
        unsafe { (*self.group).version }
    }

    /// `num_input`: how many `subtract_input` values are valid.
    pub(crate) fn num_input(self) -> usize {
        // SAFETY: As above.
        usize::from(unsafe { (*self.group).num_input })
    }

    /// `subtract_input[i]`: take this much of the input cargo (can be negative, is indirect in
    /// cb version 1+).
    pub(crate) fn subtract_input(self, i: usize) -> i16 {
        // SAFETY: As above; `i` is below `INDUSTRY_NUM_INPUTS`.
        unsafe {
            *(&raw const (*self.group).subtract_input)
                .cast::<i16>()
                .add(i)
        }
    }

    /// `cargo_input[i]`: which input cargoes to take from (only cb version 2).
    pub(crate) fn cargo_input(self, i: usize) -> CargoType {
        // SAFETY: As above; `i` is below `INDUSTRY_NUM_INPUTS`.
        unsafe {
            *(&raw const (*self.group).cargo_input)
                .cast::<CargoType>()
                .add(i)
        }
    }

    /// `num_output`: how many `add_output` values are valid.
    pub(crate) fn num_output(self) -> usize {
        // SAFETY: As above.
        usize::from(unsafe { (*self.group).num_output })
    }

    /// `add_output[i]`: add this much output cargo when successful (unsigned, is indirect in
    /// cb version 1+).
    pub(crate) fn add_output(self, i: usize) -> u16 {
        // SAFETY: As above; `i` is below `INDUSTRY_NUM_OUTPUTS`.
        unsafe { *(&raw const (*self.group).add_output).cast::<u16>().add(i) }
    }

    /// `cargo_output[i]`: which output cargoes to add to (only cb version 2).
    pub(crate) fn cargo_output(self, i: usize) -> CargoType {
        // SAFETY: As above; `i` is below `INDUSTRY_NUM_OUTPUTS`.
        unsafe {
            *(&raw const (*self.group).cargo_output)
                .cast::<CargoType>()
                .add(i)
        }
    }

    /// `again`.
    pub(crate) fn again(self) -> u8 {
        // SAFETY: As above.
        unsafe { (*self.group).again }
    }

    // The writers below are Action 2's, which builds the group.

    /// Store `version`.
    pub(crate) fn set_version(self, version: u8) {
        // SAFETY: `new`'s contract, as for every writer below; no reference to the member is
        // live.
        unsafe { (*self.group).version = version };
    }

    /// Store `num_input`.
    pub(crate) fn set_num_input(self, num_input: u8) {
        // SAFETY: As above.
        unsafe { (*self.group).num_input = num_input };
    }

    /// Store `subtract_input[i]`.
    pub(crate) fn set_subtract_input(self, i: usize, value: i16) {
        // SAFETY: As above; `i` is below `INDUSTRY_NUM_INPUTS`.
        unsafe {
            (&raw mut (*self.group).subtract_input)
                .cast::<i16>()
                .add(i)
                .write(value);
        };
    }

    /// Store `cargo_input[i]`.
    pub(crate) fn set_cargo_input(self, i: usize, cargo: CargoType) {
        // SAFETY: As above; `i` is below `INDUSTRY_NUM_INPUTS`.
        unsafe {
            (&raw mut (*self.group).cargo_input)
                .cast::<CargoType>()
                .add(i)
                .write(cargo);
        };
    }

    /// Store `num_output`.
    pub(crate) fn set_num_output(self, num_output: u8) {
        // SAFETY: As above.
        unsafe { (*self.group).num_output = num_output };
    }

    /// Store `add_output[i]`.
    pub(crate) fn set_add_output(self, i: usize, value: u16) {
        // SAFETY: As above; `i` is below `INDUSTRY_NUM_OUTPUTS`.
        unsafe {
            (&raw mut (*self.group).add_output)
                .cast::<u16>()
                .add(i)
                .write(value);
        };
    }

    /// Store `cargo_output[i]`.
    pub(crate) fn set_cargo_output(self, i: usize, cargo: CargoType) {
        // SAFETY: As above; `i` is below `INDUSTRY_NUM_OUTPUTS`.
        unsafe {
            (&raw mut (*self.group).cargo_output)
                .cast::<CargoType>()
                .add(i)
                .write(cargo);
        };
    }

    /// Store `again`.
    pub(crate) fn set_again(self, again: u8) {
        // SAFETY: As above.
        unsafe { (*self.group).again = again };
    }
}

/// `ScopeResolver::GetVariable` of the C++ base class.
///
/// # Safety
/// `available` is writable.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_scope_default_variable(
    variable: u8,
    available: *mut bool,
) -> u32 {
    scope_default_variable(variable, available)
}

/// `ResolverObject::GetReseedSum` of the C++ object.
///
/// # Safety
/// `ro` is a live record.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_resolver_reseed_sum(ro: *const ResolverObject) -> u32 {
    // SAFETY: The caller's contract.
    unsafe { ResolverObject::get_reseed_sum(ro) }
}

/// The C++ `ResolverObject` constructor's initialisation of its embedded record.
///
/// # Safety
/// `ro` is the C++ object `native`'s embedded record, writable.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_resolver_init(
    ro: *mut ResolverObject,
    native: *mut NativeResolverObject,
    grffile: *const GRFFile,
    callback: u16,
    callback_param1: u32,
    callback_param2: u32,
) {
    let mut record = ResolverObject::new(
        grffile,
        CallbackID::from_underlying(callback),
        callback_param1,
        callback_param2,
    );
    record.native = native;
    // SAFETY: The caller's contract.
    unsafe { ro.write(record) };
}

/// `SpriteGroup::Resolve` for C++ callers: a native fixture group's nested resolution.
///
/// # Safety
/// The module's contract, for the active record `ro`.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_spritegroup_resolve(
    s: &Services,
    group: *const SpriteGroup,
    ro: *mut ResolverObject,
    top_level: bool,
) -> ResultValue {
    if group.is_null() {
        return ResultValue::from(ResolverResult::Monostate);
    }
    // SAFETY: The caller's contract.
    unsafe {
        ResolverObject::bind_native(s, ro);
        SpriteGroup::resolve(s, group, ro, top_level).into()
    }
}

/// `ResolverObject::DoResolve` of the C++ object.
///
/// # Safety
/// The module's contract, for the active record `ro`.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_resolver_resolve(
    s: &Services,
    ro: *mut ResolverObject,
) -> ResultValue {
    // SAFETY: The caller's contract.
    unsafe { ResolverObject::do_resolve(s, ro).into() }
}

/// `ResolverObject::ResolveCallback` of the C++ object, with `regs100`'s `data()` and `size()`.
///
/// # Safety
/// The module's contract, for the active record `ro`, and `registers` holds `count`
/// writable values or is null with `count` zero.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_resolver_callback(
    s: &Services,
    ro: *mut ResolverObject,
    registers: *mut i32,
    count: usize,
) -> u16 {
    // SAFETY: The caller's contract.
    unsafe { ResolverObject::resolve_callback(s, ro, RegisterSpan::from_raw(registers, count)) }
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDResolverResult" ["storage"] => ResultValue { group, callback, kind };
}

/// The table's test defaults, whose slots are unreachable, for tests and [`native_table`].
#[cfg(test)]
pub(crate) const TEST_TABLE: Services = Services::TEST_TABLE;

impl Services {
    /// The shared table.
    #[expect(unsafe_code, reason = "the process-lifetime shared table")]
    pub(crate) fn shared(&self) -> &crate::services::Services {
        // SAFETY: The table binds the process-lifetime shared table.
        unsafe { &*self.shared }
    }
}

#[cfg(test)]
impl Services {
    /// This table over the shared table `shared`, for tests outside this module.
    pub(crate) const fn with_shared(self, shared: *const crate::services::Services) -> Self {
        Self { shared, ..self }
    }

    /// This table over the vehicle resolver table `vehicle`, for tests outside this module.
    pub(crate) const fn with_vehicle(
        self,
        vehicle: *const crate::newgrf_vehicle::Services,
    ) -> Self {
        Self { vehicle, ..self }
    }

    /// This table with the division slots `divide` and `remainder`, for tests outside this
    /// module, which cannot name its private fields.
    pub(crate) const fn with_divisions(
        self,
        divide: extern "C" fn(i32, i32) -> i32,
        remainder: extern "C" fn(i32, i32) -> i32,
    ) -> Self {
        Self {
            divide,
            remainder,
            ..self
        }
    }

    /// This table over the house resolver table `house`, for tests outside this module.
    pub(crate) const fn with_house(
        self,
        house: *const crate::town::resolver::ResolverServices,
    ) -> Self {
        Self { house, ..self }
    }

    /// This table over the industry resolver table `industry`, for tests outside this
    /// module.
    pub(crate) const fn with_industry(
        self,
        industry: *const crate::industry::resolver::ResolverServices,
    ) -> Self {
        Self { industry, ..self }
    }
}

/// A test's native group: a header of kind `NATIVE`, which a [`native_table`]'s `native`
/// resolves. A test that tells groups apart gives each its own `static`.
#[cfg(test)]
pub(crate) const NATIVE_GROUP: SpriteGroup = SpriteGroup {
    index: SpriteGroupID::Invalid,
    kind: SpriteGroupKind::NATIVE,
    nfo_line: 0,
};

/// The address of a process-wide [`NATIVE_GROUP`], for tests whose groups need not be told
/// apart.
#[cfg(test)]
pub(crate) fn native_group() -> *const SpriteGroup {
    static GROUP: SpriteGroup = NATIVE_GROUP;
    &raw const GROUP
}

/// A test table whose native groups are answered by `native`, which receives the group and
/// the record being resolved: a stand-in for a feature's sprite groups in the tests of its
/// callers.
#[cfg(test)]
pub(crate) const fn native_table(
    native: unsafe extern "C" fn(*const SpriteGroup, *mut ResolverObject) -> ResultValue,
) -> Services {
    Services {
        native,
        ..TEST_TABLE
    }
}

/// A test's unpooled deterministic group of `VSG_SCOPE_PARENT` with no adjusts, no ranges and
/// a calculated default result: each resolution asks the object's `GetScope` for its parent
/// scope once.
#[cfg(test)]
pub(crate) const fn parent_scope_group() -> DeterministicSpriteGroup {
    DeterministicSpriteGroup {
        base: SpriteGroup::of::<DeterministicSpriteGroup>(SpriteGroupID::Invalid),
        var_scope: VarSpriteGroupScope::VSG_SCOPE_PARENT,
        size: DeterministicSpriteGroupSize::DSG_SIZE_DWORD,
        adjusts: NativeVec::new(),
        ranges: NativeVec::new(),
        default_result: DeterministicSpriteGroupResult {
            calculated_result: true,
            group: ptr::null(),
        },
        error_group: ptr::null(),
    }
}

/// Unpooled, leaked groups for tests that run the production evaluator over them.
#[cfg(test)]
pub(crate) mod test_groups {
    use super::*;

    const fn header<T: SpriteGroupRecord>() -> SpriteGroup {
        SpriteGroup::of::<T>(SpriteGroupID::Invalid)
    }
    fn leak<T: SpriteGroupRecord + 'static>(group: T) -> *const SpriteGroup {
        std::ptr::from_ref(crate::test_kit::leak(group)).cast()
    }
    /// A group that answers a callback with `result`.
    pub(crate) fn callback(result: u16) -> *const SpriteGroup {
        leak(CallbackResultSpriteGroup {
            base: header::<CallbackResultSpriteGroup>(),
            result,
        })
    }
    /// A result of `num_sprites` sprites from `sprite` on.
    pub(crate) fn result(sprite: crate::gfx_type::SpriteID, num_sprites: u8) -> *const SpriteGroup {
        leak(ResultSpriteGroup {
            base: header::<ResultSpriteGroup>(),
            num_sprites,
            sprite,
        })
    }
    /// A real group of the sets `loaded` and `loading`.
    pub(crate) fn real(
        loaded: &[*const SpriteGroup],
        loading: &[*const SpriteGroup],
    ) -> *const SpriteGroup {
        leak(RealSpriteGroup {
            loaded: NativeVec::from_vec(loaded.to_vec()),
            loading: NativeVec::from_vec(loading.to_vec()),
            ..RealSpriteGroup::new(header::<RealSpriteGroup>())
        })
    }
    /// A randomised group of the self scope that any of `triggers` reseeds, whose outcome
    /// `groups` is chosen from bit `lowest_randbit` on.
    pub(crate) fn randomized(
        triggers: u8,
        lowest_randbit: u8,
        groups: &[*const SpriteGroup],
    ) -> *const SpriteGroup {
        let any = RandomizedSpriteGroupCompareMode::RSG_CMP_ANY;
        randomized_by(any, triggers, lowest_randbit, groups)
    }
    /// [`randomized`], which `triggers` reseed as `cmp_mode` says.
    pub(crate) fn randomized_by(
        cmp_mode: RandomizedSpriteGroupCompareMode,
        triggers: u8,
        lowest_randbit: u8,
        groups: &[*const SpriteGroup],
    ) -> *const SpriteGroup {
        leak(RandomizedSpriteGroup {
            var_scope: VarSpriteGroupScope::VSG_SCOPE_SELF,
            cmp_mode,
            triggers,
            lowest_randbit,
            groups: NativeVec::from_vec(groups.to_vec()),
            ..RandomizedSpriteGroup::new(header::<RandomizedSpriteGroup>())
        })
    }
    /// `operation` with `variable`, whose parameter is `parameter`, under `and_mask`.
    pub(crate) const fn adjust(
        operation: DeterministicSpriteGroupAdjustOperation,
        variable: u8,
        parameter: u8,
        and_mask: u32,
    ) -> DeterministicSpriteGroupAdjust {
        DeterministicSpriteGroupAdjust {
            operation,
            r#type: DeterministicSpriteGroupAdjustType::DSGA_TYPE_NONE,
            variable,
            parameter,
            shift_num: 0,
            and_mask,
            add_val: 0,
            divmod_val: 0,
            subroutine: ptr::null(),
        }
    }
    /// The variable `variable` alone.
    pub(crate) const fn read(variable: u8, parameter: u8) -> DeterministicSpriteGroupAdjust {
        adjust(
            DeterministicSpriteGroupAdjustOperation::DSGA_OP_RST,
            variable,
            parameter,
            u32::MAX,
        )
    }
    /// The number `value`, which variable 1A masks out.
    pub(crate) const fn number(value: u32) -> DeterministicSpriteGroupAdjust {
        adjust(
            DeterministicSpriteGroupAdjustOperation::DSGA_OP_RST,
            0x1A,
            0,
            value,
        )
    }
    /// Store the last value in register `register`.
    pub(crate) const fn store(register: u32) -> DeterministicSpriteGroupAdjust {
        adjust(
            DeterministicSpriteGroupAdjustOperation::DSGA_OP_STO,
            0x1A,
            0,
            register,
        )
    }
    /// The result of the procedure `subroutine`.
    pub(crate) const fn call(subroutine: *const SpriteGroup) -> DeterministicSpriteGroupAdjust {
        DeterministicSpriteGroupAdjust {
            subroutine,
            ..read(0x7E, 0)
        }
    }
    /// A dword group of `var_scope` that answers with the value of `adjusts`, or resolves
    /// `error_group` where a variable is unavailable.
    pub(crate) fn calculated(
        var_scope: VarSpriteGroupScope,
        adjusts: Vec<DeterministicSpriteGroupAdjust>,
        error_group: *const SpriteGroup,
    ) -> *const SpriteGroup {
        leak(DeterministicSpriteGroup {
            var_scope,
            adjusts: NativeVec::from_vec(adjusts),
            error_group,
            ..parent_scope_group()
        })
    }
    /// A dword group of `var_scope` that evaluates `adjusts`, then resolves `group`.
    pub(crate) fn resolved(
        var_scope: VarSpriteGroupScope,
        adjusts: Vec<DeterministicSpriteGroupAdjust>,
        group: *const SpriteGroup,
    ) -> *const SpriteGroup {
        leak(DeterministicSpriteGroup {
            var_scope,
            adjusts: NativeVec::from_vec(adjusts),
            default_result: DeterministicSpriteGroupResult {
                calculated_result: false,
                group,
            },
            ..parent_scope_group()
        })
    }
}

/// A test's unpooled production group with the original's default members.
#[cfg(test)]
pub(crate) const fn production_group() -> IndustryProductionSpriteGroup {
    IndustryProductionSpriteGroup::new(SpriteGroup::of::<IndustryProductionSpriteGroup>(
        SpriteGroupID::Invalid,
    ))
}

#[cfg(test)]
pub(crate) mod fixture;
#[cfg(test)]
mod tests;
