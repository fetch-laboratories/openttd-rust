/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `newgrf_generic.cpp`: handling of generic feature callbacks, with `newgrf_generic.h`'s
//! `AmbientSoundEffect`.
//!
//! The registry `_gcl` is written only by `NewGRF` loading (`ResetGenericCallbacks` and Action
//! 3's `AddGenericCallback`), which runs outside every callback evaluation, so its files and
//! sprite groups stay live while one is resolved. No borrow of the registry is held across a
//! callback. A `GenericResolverObject` lives on its caller's stack and is reached through a
//! pointer while it resolves (`newgrf_spritegroup.rs`'s contract).
use crate::bitmath_func::gb;
use crate::cargo_type::CargoType;
use crate::cargotype::cargo_spec_get;
use crate::debug::{debug, grf_msg};
use crate::game_state::GameState;
use crate::industry_type::IndustryType;
use crate::industrytype::get_industry_spec;
use crate::map_func::World;
use crate::math::clamp;
use crate::newgrf::{GRFFile, GRFFileRef, GrfSpecFeature};
use crate::newgrf_callbacks::{CALLBACK_FAILED, CallbackID};
use crate::newgrf_spritegroup::{
    RegisterSpan, ResolverClass, ResolverObject, ResolverScopes, ScopeClass, ScopeData,
    ScopeResolver, VarSpriteGroupScope,
};
use crate::random_func::chance16r;
use crate::services::Services as Shared;
use crate::services_assert::native_assert;
use crate::tile_type::{TileIndex, TileType};
use std::ptr;

/// The AI has no specific industry in mind.
pub const IT_AI_UNKNOWN: IndustryType = IndustryType::from_base(0xFE);
/// The AI actually wants to transport to/from a town, not an industry.
pub const IT_AI_TOWN: IndustryType = IndustryType::from_base(0xFF);

/// `AIConstructionEvent`: AI events for asking the `NewGRF` for information.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AIConstructionEvent(u8);
impl AIConstructionEvent {
    /// Get a station ID to build.
    pub const AICE_STATION_GET_STATION_ID: Self = Self(0x00);
}

/// `GenericScopeResolver`: scope resolver for generic objects and properties.
pub struct GenericScopeResolver {
    cargo_type: CargoType,
    default_selection: u8,
    /// Source industry substitute type. 0xFF for "town", 0xFE for "unknown".
    src_industry: IndustryType,
    /// Destination industry substitute type. 0xFF for "town", 0xFE for "unknown".
    dst_industry: IndustryType,
    distance: u8,
    event: AIConstructionEvent,
    count: u8,
    station_size: u8,

    feature: GrfSpecFeature,

    /// Callback comes from the AI.
    ai_callback: bool,
}

impl GenericScopeResolver {
    /// Generic scope resolver; `ai_callback`: callback comes from the AI.
    const fn new(ai_callback: bool) -> Self {
        Self {
            cargo_type: CargoType::from_base(0),
            default_selection: 0,
            src_industry: IndustryType::from_base(0),
            dst_industry: IndustryType::from_base(0),
            distance: 0,
            event: AIConstructionEvent(0),
            count: 0,
            station_size: 0,
            feature: GrfSpecFeature::GSF_INVALID,
            ai_callback,
        }
    }

    /// The feature of the callback, which `GenericResolverObject::GetFeature` returns.
    pub(crate) const fn feature(&self) -> GrfSpecFeature {
        self.feature
    }

    /// `GenericScopeResolver::GetVariable`, for the scope `scope` of the resolver `ro`.
    ///
    /// # Safety
    /// `scope` and `ro` are the live scope and record of the evaluating object.
    #[allow(unsafe_code, reason = "the evaluating object's scope and file")]
    pub(crate) unsafe fn get_variable(
        scope: *const Self,
        ro: *const ResolverObject,
        variable: u8,
        available: &mut bool,
    ) -> u32 {
        // SAFETY: The caller's contract; nothing writes the scope while it resolves.
        let this = unsafe { &*scope };
        if this.ai_callback {
            match variable {
                0x40 => {
                    // SAFETY: An AI callback's resolver has the answering file of its
                    // attempt, live for the evaluation (the module's contract).
                    let grffile = unsafe { GRFFileRef::of(services().shared(), (*ro).grffile) };
                    return u32::from(grffile.cargo_map(this.cargo_type));
                }

                0x80 => return u32::from(this.cargo_type.base()),
                0x81 => {
                    return u32::from(
                        cargo_spec_get(crate::cargo_registry::services(), this.cargo_type).bitnum(),
                    );
                }
                0x82 => return u32::from(this.default_selection),
                0x83 => return u32::from(this.src_industry.base()),
                0x84 => return u32::from(this.dst_industry.base()),
                0x85 => return u32::from(this.distance),
                0x86 => return u32::from(this.event.0),
                0x87 => return u32::from(this.count),
                0x88 => return u32::from(this.station_size),

                _ => (),
            }
        }

        debug!(
            grf,
            1, "Unhandled generic feature variable 0x{:02X}", variable
        );

        *available = false;
        u32::MAX
    }
}

/// `GenericResolverObject`: resolver object for generic objects/properties.
pub struct GenericResolverObject {
    /// The base resolver.
    base: ResolverObject,
    /// The generic scope.
    generic_scope: GenericScopeResolver,
}

impl GenericResolverObject {
    /// Generic resolver; `ai_callback`: callback comes from the AI, `callback`: callback ID.
    const fn new(ai_callback: bool, callback: CallbackID) -> Self {
        Self {
            base: ResolverObject::new(ptr::null(), callback, 0, 0),
            generic_scope: GenericScopeResolver::new(ai_callback),
        }
    }

    /// `GenericResolverObject::GetScope`: `generic_scope` for `VSG_SCOPE_SELF`, else
    /// `ResolverObject::GetScope`'s `default_scope`.
    pub(crate) fn get_scope<T>(
        scope: VarSpriteGroupScope,
        generic_scope: T,
        default_scope: T,
    ) -> T {
        match scope {
            VarSpriteGroupScope::VSG_SCOPE_SELF => generic_scope,
            _ => default_scope,
        }
    }

    /// `ResolverObject::ResolveCallback` of `object`, which binds its scopes from where the
    /// object is now.
    ///
    /// # Safety
    /// `object` is live and reached only through this pointer until the call returns, and its
    /// file and root group are live.
    #[allow(unsafe_code, reason = "the caller's live object")]
    unsafe fn resolve_callback(object: *mut Self, regs100: RegisterSpan) -> u16 {
        // SAFETY: The caller's contract.
        unsafe {
            (*object).base.scopes = ResolverScopes {
                self_scope: ScopeResolver::new(
                    ScopeClass::GENERIC,
                    ScopeData {
                        generic: &raw const (*object).generic_scope,
                    },
                ),
                ..ResolverScopes::of(ResolverClass::GENERIC, ptr::null_mut())
            };
            ResolverObject::resolve_callback(
                services().shared().sprite_groups(),
                &raw mut (*object).base,
                regs100,
            )
        }
    }
}

/// The answer of a generic callback for C++: the answering file, or null, and the result.
#[repr(C)]
pub struct Result {
    file: *const GRFFile,
    result: u16,
}

/// The generic callback table.
#[repr(C)]
pub struct Services {
    /// The global-variable table.
    global: *const crate::newgrf::Services,
    /// The shared table.
    shared: *const Shared,
}
impl Services {
    #[allow(unsafe_code, reason = "one borrow of the process-lifetime table")]
    fn shared(&self) -> &Shared {
        // SAFETY: Both tables are process-lifetime.
        unsafe { &*self.shared }
    }
    /// The global-variable table.
    #[allow(unsafe_code, reason = "one borrow of the process-lifetime table")]
    pub(crate) fn global(&self) -> &crate::newgrf::Services {
        // SAFETY: Both tables are process-lifetime.
        unsafe { &*self.global }
    }
}

/// `GenericCallback`.
#[derive(Clone, Copy)]
struct GenericCallback {
    file: *const GRFFile,
    group: *const crate::newgrf_spritegroup::SpriteGroup,
}

/// `_gcl`, one list for each feature below `GSF_END`.
static GCL: GameState<[Vec<GenericCallback>; GrfSpecFeature::GSF_END.to_underlying() as usize]> =
    GameState::new([const { Vec::new() }; GrfSpecFeature::GSF_END.to_underlying() as usize]);
/// The generic callback table, installed by `reset_generic_callbacks`.
static SERVICES: crate::game_state::ServiceSlot<Services> = crate::game_state::ServiceSlot::null();

/// The generic callback table.
#[allow(unsafe_code, reason = "the installed process-lifetime table")]
pub(crate) fn services() -> &'static Services {
    // SAFETY: `reset_generic_callbacks` installs the process-lifetime table before loading
    // registers any callback, and nothing evaluates one before that.
    unsafe { &**SERVICES.get() }
}

/// `ResetGenericCallbacks`: reset all generic feature callback sprite groups. The registry
/// also takes the table its evaluations use.
///
/// # Safety
/// `native` is the process-lifetime table, and no evaluation is running (the module's
/// contract).
#[allow(unsafe_code, reason = "the loader's exclusive registry writes")]
pub(crate) unsafe fn reset_generic_callbacks(native: *const Services) {
    // SAFETY: Loading is outside every evaluation, so nothing borrows the registry.
    unsafe {
        SERVICES.get().write(native);
        for gcl in &mut *GCL.get() {
            gcl.clear();
        }
    }
}

/// `ResetGenericCallbacks` for the native landscape fixture.
///
/// # Safety
/// As [`reset_generic_callbacks`].
#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_generic_reset(native: *const Services) {
    unsafe { reset_generic_callbacks(native) };
}

/// `AddGenericCallback`: add a generic feature callback sprite group to the appropriate feature
/// list.
#[allow(unsafe_code, reason = "the loader's exclusive registry write")]
pub(crate) fn add_generic_callback(
    feature: GrfSpecFeature,
    file: *const GRFFile,
    group: *const crate::newgrf_spritegroup::SpriteGroup,
) {
    if feature >= GrfSpecFeature::GSF_END {
        grf_msg!(
            5,
            "AddGenericCallback: Unsupported feature 0x{:02X}",
            feature.to_underlying()
        );
        return;
    }

    // Generic feature callbacks are evaluated in reverse (i.e. the last group to be added is
    // evaluated first, etc), so the group is pushed to the end of the list and the list is
    // evaluated from the back.
    // SAFETY: Loading is outside every evaluation, so nothing borrows the registry.
    unsafe {
        (&mut *GCL.get())[usize::from(feature.to_underlying())]
            .push(GenericCallback { file, group });
    }
}

/// `AddGenericCallback` for the native landscape fixture's facade.
#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_generic_add(
    feature: u8,
    file: *const GRFFile,
    group: *const crate::newgrf_spritegroup::SpriteGroup,
) {
    add_generic_callback(GrfSpecFeature::from_underlying(feature), file, group);
}

/// `GetGenericCallbackResult`: follow a generic feature callback list and return the first
/// successful answer: the answering file and callback value, or `None` and `CALLBACK_FAILED`.
/// `object` is the pre-populated resolver object, `param1_grfv7` and `param1_grfv8` the
/// `callback_param1` for GRFs up to version 7 and from version 8 on, and `regs100` receives
/// the additional result values from registers 100+.
///
/// # Safety
/// `object` is the caller's live object, reached only through this pointer during the call.
#[allow(unsafe_code, reason = "registry reads between the loader's writes")]
unsafe fn get_generic_callback_result(
    feature: GrfSpecFeature,
    object: *mut GenericResolverObject,
    param1_grfv7: u32,
    param1_grfv8: u32,
    regs100: RegisterSpan,
) -> (Option<GRFFileRef<'static>>, u16) {
    native_assert!(feature < GrfSpecFeature::GSF_END);
    let s = services();

    // Test each feature callback sprite group.
    // SAFETY: Only loading writes the registry; each entry is copied out, so no borrow of the
    // list is held across the callback.
    let count = unsafe { (&*GCL.get())[usize::from(feature.to_underlying())].len() };
    for index in (0..count).rev() {
        // SAFETY: As above.
        let it = unsafe { (&*GCL.get())[usize::from(feature.to_underlying())][index] };
        // SAFETY: Registered files are live until the loader's next reset.
        let file = unsafe { GRFFileRef::of(s.shared(), it.file) };
        // SAFETY: The caller's contract.
        let result = unsafe {
            (*object).base.grffile = it.file;
            (*object).base.root_spritegroup = it.group;
            // Set callback param based on GRF version.
            (*object).base.callback_param1 = if file.grf_version() >= 8 {
                param1_grfv8
            } else {
                param1_grfv7
            };
            GenericResolverObject::resolve_callback(object, regs100)
        };
        if result == CALLBACK_FAILED {
            continue;
        }

        return (Some(file), result);
    }

    // No callback returned a valid result, so we've failed.
    (None, CALLBACK_FAILED)
}

/// The arguments of `GetAiPurchaseCallbackResult`, in its order.
pub(crate) struct AiPurchaseCallback {
    /// GRF Feature to call callback for.
    pub(crate) feature: GrfSpecFeature,
    /// Cargotype to pass to callback. (Variable 80)
    pub(crate) cargo_type: CargoType,
    /// 'Default selection' to pass to callback. (Variable 82)
    pub(crate) default_selection: u8,
    /// 'Source industry type' to pass to callback. (Variable 83)
    pub(crate) src_industry: IndustryType,
    /// 'Destination industry type' to pass to callback. (Variable 84)
    pub(crate) dst_industry: IndustryType,
    /// 'Distance between source and destination' to pass to callback. (Variable 85)
    pub(crate) distance: u8,
    /// 'AI construction event' to pass to callback. (Variable 86)
    pub(crate) event: AIConstructionEvent,
    /// 'Construction number' to pass to callback. (Variable 87)
    pub(crate) count: u8,
    /// 'Station size' to pass to callback. (Variable 88)
    pub(crate) station_size: u8,
}

/// `GetAiPurchaseCallbackResult`: 'execute' an AI purchase selection callback. Returns the
/// answering file and callback value if successful, or `CALLBACK_FAILED`.
///
/// # Safety
/// The returned handle is a call-time value: the caller uses it only before the loader's next
/// reset, which destroys the file (`GRFFileRef`'s contract).
#[allow(unsafe_code, reason = "the live industry specs")]
#[allow(
    clippy::cast_possible_truncation,
    reason = "the uint16_t subst_id stored to an IndustryType (newgrf_generic.cpp)"
)]
pub(crate) unsafe fn get_ai_purchase_callback_result(
    args: &AiPurchaseCallback,
) -> (Option<GRFFileRef<'static>>, u16) {
    let mut object =
        GenericResolverObject::new(true, CallbackID::CBID_GENERIC_AI_PURCHASE_SELECTION);

    let mut src_industry = args.src_industry;
    let mut dst_industry = args.dst_industry;

    if src_industry != IT_AI_UNKNOWN && src_industry != IT_AI_TOWN {
        let is = get_industry_spec(src_industry);
        // If this is no original industry, use the substitute type
        // SAFETY: `GetIndustrySpec` returns a live spec of the table.
        let subst_id = unsafe { (*is).grf_prop.subst_id };
        if subst_id != u16::from(IndustryType::IT_INVALID.base()) {
            src_industry = IndustryType::from_base(subst_id as u8);
        }
    }

    if dst_industry != IT_AI_UNKNOWN && dst_industry != IT_AI_TOWN {
        let is = get_industry_spec(dst_industry);
        // If this is no original industry, use the substitute type
        // SAFETY: `GetIndustrySpec` returns a live spec of the table.
        let subst_id = unsafe { (*is).grf_prop.subst_id };
        if subst_id != u16::from(IndustryType::IT_INVALID.base()) {
            dst_industry = IndustryType::from_base(subst_id as u8);
        }
    }

    object.generic_scope.cargo_type = args.cargo_type;
    object.generic_scope.default_selection = args.default_selection;
    object.generic_scope.src_industry = src_industry;
    object.generic_scope.dst_industry = dst_industry;
    object.generic_scope.distance = args.distance;
    object.generic_scope.event = args.event;
    object.generic_scope.count = args.count;
    object.generic_scope.station_size = args.station_size;
    object.generic_scope.feature = args.feature;

    // SAFETY: The object is this frame's local.
    let mut callback = unsafe {
        get_generic_callback_result(args.feature, &raw mut object, 0, 0, RegisterSpan::EMPTY)
    };
    if callback.1 != CALLBACK_FAILED {
        let file = callback
            .0
            .expect("successful generic callback returns answering GRFFile");
        if file.grf_version() < 8 {
            #[allow(
                clippy::cast_possible_truncation,
                reason = "GB(callback.second, 0, 8) stored to the uint16_t result (newgrf_generic.cpp)"
            )]
            {
                callback.1 = gb(u32::from(callback.1), 0, 8) as u16;
            }
        }
    }
    callback
}

/// `GetAiPurchaseCallbackResult` for C++.
#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_generic_ai(
    feature: u8,
    cargo_type: u8,
    default_selection: u8,
    src_industry: u8,
    dst_industry: u8,
    distance: u8,
    event: u8,
    count: u8,
    station_size: u8,
) -> Result {
    // SAFETY: Only the answering file's pointer leaves this call.
    let (file, result) = unsafe {
        get_ai_purchase_callback_result(&AiPurchaseCallback {
            feature: GrfSpecFeature::from_underlying(feature),
            cargo_type: CargoType::from_base(cargo_type),
            default_selection,
            src_industry: IndustryType::from_base(src_industry),
            dst_industry: IndustryType::from_base(dst_industry),
            distance,
            event: AIConstructionEvent(event),
            count,
            station_size,
        })
    };
    Result {
        file: file.map_or(ptr::null(), GRFFileRef::as_ptr),
        result,
    }
}

/// `AmbientSoundEffectCallback`: 'execute' the ambient sound effect callback for the tile the
/// sound effect should be generated for.
#[inline(never)]
#[allow(unsafe_code, reason = "the frame's own resolver object")]
#[allow(
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    reason = "Clamp's int overload over TileHeight's uint, and GetTileZ's int, shifted into the uint32_t param1_v7 and param1_v8 (newgrf_generic.cpp)"
)]
fn ambient_sound_effect_callback(tile: TileIndex) {
    let s = services();
    let shared = s.shared();
    let map = World::new(shared);
    native_assert!(
        map.is_tile_type(tile, TileType::MP_CLEAR)
            || map.is_tile_type(tile, TileType::MP_TREES)
            || map.is_tile_type(tile, TileType::MP_WATER)
    );

    // Only run every 1/200-th time.
    let mut r = 0; // Save for later
    if !chance16r(shared, 1, 200, &mut r) || !shared.settings().ambient() {
        return;
    }

    // Prepare resolver object.
    let mut object = GenericResolverObject::new(false, CallbackID::CBID_SOUNDS_AMBIENT_EFFECT);
    object.generic_scope.feature = GrfSpecFeature::GSF_SOUNDFX;

    let tile_type = || {
        u32::from(
            map.asserted(move |m| crate::tile_map::get_tile_type(m, tile))
                .to_underlying(),
        )
    };
    let param1_v7 = tile_type() << 28
        | (clamp(crate::tile_map::tile_height_in(&map, tile) as i32, 0, 15) as u32) << 24
        | gb(r, 16, 8) << 16
        | (shared.terrain_type)(tile.base());
    let param1_v8 = tile_type() << 24
        | (map.tile_z(tile) as u32) << 16
        | gb(r, 16, 8) << 8
        | (if map.has_tile_water_class(tile) {
            u32::from(map.get_water_class(tile).to_underlying())
        } else {
            0
        }) << 3
        | (shared.terrain_type)(tile.base());

    // Run callback.
    // SAFETY: The object is this frame's local.
    let callback = unsafe {
        get_generic_callback_result(
            GrfSpecFeature::GSF_SOUNDFX,
            &raw mut object,
            param1_v7,
            param1_v8,
            RegisterSpan::EMPTY,
        )
    };

    if let (Some(file), result) = callback {
        (s.shared().play_tile_sound)(file.as_ptr(), result, tile.base());
    }
}

/// `AmbientSoundEffect`: play an ambient sound effect for an empty tile. `enabled` is the
/// caller's observation of `HasGrfMiscBit(GrfMiscBit::AmbientSoundCallback)`, which the tile
/// loops read once for a batch.
#[inline(always)]
#[allow(clippy::inline_always, reason = "the tile loops' per-tile gate")]
pub(crate) fn ambient_sound_effect(enabled: bool, tile: TileIndex) {
    // Only run callback if enabled.
    if !enabled {
        return;
    }

    ambient_sound_effect_callback(tile);
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDGenericResult" ["probe"] => Result { file, result };
    "OpenTTDGenericServices" ["probe"] => Services {
        global,
        shared,
    };
}
