/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Absent-NewGRF industry tile triggers, rare builtin animation states and tile acceptance.
//!
//! `lifecycle-oracle.txt` holds the pinned original's trigger, randomisation,
//! `AnimateTile_Industry` and `AddAcceptedCargo_Industry` bodies run in the stub world of the
//! probe `tools/migration/industry-lifecycle-gap.cpp`, which `python3 tools/oracle-capture.py
//! industry_lifecycle` builds at its pinned commit and runs; these tests rebuild the same stub
//! world around the production entries. Each stub records its call as `kind:a:b:c` in call order, with the kinds the
//! oracle header lists, and a draw as its kind alone: the draws are the fixture's linear
//! congruential generator, so a draw's value follows from the seed and the draw count.
//! The resolver, cargo translation and map leaves stand in for the native ones as the probe's
//! do, and the probe's animation callback is recorded at the resolver; the tests prove the
//! Rust decisions, the order
//! of their leaf calls and draws, and the values they write.
#![deny(unsafe_code)]
use super::lifecycle::{LifecycleServices, RandomisationSpec};
use super::*;
use crate::animated_tile_map::AnimatedTileState;
use crate::cargo_type::{CargoArray, CargoTypes};
use crate::industry_type::{IndustryAnimationTrigger, IndustryGfx, IndustryRandomTrigger};
use crate::industrytype::get_industry_tile_spec;
use crate::newgrf_animation_type::AnimationStatus;
use crate::newgrf_callbacks::CallbackID;
use crate::newgrf_commons::StandardSpriteGroup;
use crate::newgrf_spritegroup::{ResolverObject, ResolverResult, ResultValue, SpriteGroup};
use crate::oracle;
use crate::test_tables::{
    ANIMATION, CATCHMENT, INDUSTRIES, INDUSTRY_CONSTRUCTION, INDUSTRY_LIFECYCLE, INDUSTRY_RESOLVER,
    INDUSTRY_TILES, SHARED,
};
use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
use std::sync::{LazyLock, Mutex, PoisonError};

const ORACLE: &str = include_str!("lifecycle-oracle.txt");

/// One tile of the fixture's 3x2 industry.
#[derive(Clone, Copy, Default)]
struct Tile {
    triggers: u8,
    bits: u8,
}

/// The fixture's map, resolver and animation state.
#[derive(Default)]
struct World {
    /// A 3x2 industry with a 4-wide row stride; tile 3 lies outside the industry.
    tiles: [Tile; 7],
    enabled: [bool; 7],
    trace: Vec<[u32; 4]>,
    rng: u32,
    mask: u32,
    /// Builtin animation tile 2: whether it is animating, and its gfx, loop and construction
    /// stage; its frame and animated-tile state are the map's.
    builtin: bool,
    gfx: u16,
    animation_loop: u8,
    stage: u8,
    tick: u64,
    toffee: Vec<u8>,
    /// Acceptance: the callback results, whether the amount callback rewrites the industry's
    /// first accepted cargo, and the owner it rewrites: the address of the test's `Industry`
    /// allocation, held as an integer since the world's `Mutex` static needs a `Send` value.
    accept_result: u16,
    amount_result: u16,
    mutate_accepted: bool,
    owner: usize,
}

/// Process-wide, as the probe's globals are; each test holds `GLOBAL_LOCK`.
static WORLD: LazyLock<Mutex<World>> = LazyLock::new(|| Mutex::new(World::default()));
/// `_settings_client.sound.ambient`.
static AMBIENT: AtomicBool = AtomicBool::new(false);

/// No stub calls another while the world is borrowed.
fn with<R>(f: impl FnOnce(&mut World) -> R) -> R {
    f(&mut WORLD.lock().unwrap_or_else(PoisonError::into_inner))
}
fn record(entry: [u32; 4]) {
    with(|w| w.trace.push(entry));
}

/// The native `Industry` shell the probe's stubs pass through.
static SHELL: u8 = 0;

fn shell() -> *mut c_void {
    (&raw const SHELL).cast_mut().cast()
}

extern "C" fn random(_: *mut c_void) -> u32 {
    let value = with(|w| {
        w.rng = w.rng.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        w.rng
    });
    record([0, value, 0, 0]);
    value
}
extern "C" fn mark_dirty(tile: u32) {
    record([3, tile, 0, 0]);
}
extern "C" fn tick_counter() -> u64 {
    with(|w| w.tick)
}
/// The fixture's shared table, which `tables` leaks; the sound stub reads the map through it.
static SHARED_TABLE: AtomicPtr<crate::services::Services> = AtomicPtr::new(ptr::null_mut());
/// A sound records the frame its tile shows when it plays.
#[allow(unsafe_code, reason = "the fixture's leaked shared table")]
extern "C" fn play_sound(tile: u32, sound: u16) {
    // SAFETY: `tables` stored a leaked table before any sound can play.
    let shared = unsafe { &*SHARED_TABLE.load(Ordering::SeqCst) };
    let frame = crate::map_func::World::new(shared).get_animation_frame(TileIndex::from_base(tile));
    record([11, tile, sound.into(), frame.into()]);
}
extern "C" fn set_construction_stage(tile: u32, stage: u8) {
    with(|w| w.stage = stage);
    record([10, tile, stage.into(), 0]);
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "the fixture's gfx is its tile index"
)]
extern "C" fn randomisation_spec(tile: u32) -> RandomisationSpec {
    RandomisationSpec {
        gfx: tile as u16,
        enabled: with(|w| w.enabled[tile as usize]),
    }
}
extern "C" fn random_triggers(tile: u32) -> u8 {
    with(|w| w.tiles[tile as usize].triggers)
}
extern "C" fn set_random_triggers(tile: u32, bits: u8) {
    with(|w| w.tiles[tile as usize].triggers = bits);
    record([1, tile, bits.into(), 0]);
}
extern "C" fn random_bits(tile: u32) -> u8 {
    with(|w| w.tiles[tile as usize].bits)
}
extern "C" fn set_random_bits(tile: u32, bits: u8) {
    with(|w| w.tiles[tile as usize].bits = bits);
    record([2, tile, bits.into(), 0]);
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "the fixture's gfx is its tile index"
)]
extern "C" fn gfx(tile: u32) -> u16 {
    // The builtin cases animate one gfx; elsewhere the gfx is the tile index.
    with(|w| if w.builtin { w.gfx } else { tile as u16 })
}
extern "C" fn set_gfx(tile: u32, gfx: u16) {
    with(|w| w.gfx = gfx);
    record([9, tile, gfx.into(), 0]);
}
extern "C" fn animation_loop(_: u32) -> u8 {
    with(|w| w.animation_loop)
}
extern "C" fn set_animation_loop(tile: u32, count: u8) {
    with(|w| w.animation_loop = count);
    record([7, tile, count.into(), 0]);
}
extern "C" fn toffee_offset(frame: u8) -> u8 {
    with(|w| w.toffee[usize::from(frame)])
}
extern "C" fn tile_industry(_: u32) -> TileIndustry {
    TileIndustry {
        shell: shell().cast(),
        owner: with(|w| w.owner) as *mut Industry,
    }
}
/// `Industry::Get(index)` of the fixture's one industry. In the builtin cases it is the first
/// stub `AnimateNewIndustryTile` reaches, through `Industry::GetByTile`, and records the
/// custom animation there.
extern "C" fn industry_by_id(index: IndustryID) -> *mut ShellHandle {
    assert_eq!(index, IndustryID::from_base(0));
    if with(|w| w.builtin) {
        record([12, 2, 0, 0]);
    }
    shell().cast()
}
/// `assert(condition)`: the fixture's lookups hold.
extern "C" fn native_assert(condition: bool) {
    assert!(condition);
}
/// The fixture's industry `Industry::index`.
extern "C" fn industry_id(_: *mut ShellHandle) -> IndustryID {
    IndustryID::from_base(0)
}
/// The fixture's industry's canonical owner.
extern "C" fn industry_owner(_: *mut ShellHandle) -> *mut Industry {
    with(|w| w.owner) as *mut Industry
}
/// `Industry::town`: the fixture's industry has none.
extern "C" fn industry_town(_: *mut ShellHandle) -> *const crate::town_type::TownHandle {
    ptr::null()
}
/// The root groups of the tile specs the fixture uses, one per gfx: any distinct non-null
/// addresses, since every group of its sprite-group table is a native one answered by
/// `resolver_group`, which tells the specs apart by them.
static ROOTS: [u8; 7] = [0; 7];
/// The probe's resolver, as the root group of a Rust-built industry tile object: for the
/// rerandomisation, reseed masks from the case mask and a live tile write before the
/// caller reads the bits back; for a tile callback, the case's results and the acceptance
/// mutation.
#[allow(
    unsafe_code,
    clippy::cast_possible_truncation,
    reason = "the record being resolved; the used triggers are the waiting byte's masked bits"
)]
unsafe extern "C" fn resolver_group(
    group: *const SpriteGroup,
    ro: *mut ResolverObject,
) -> ResultValue {
    // SAFETY: The record being resolved, whose self scope is the tile's.
    let (tile, industry, callback, waiting) = unsafe {
        let scope = (*ro).scopes.self_scope.data.industry;
        (
            (*scope).tile,
            (*scope).industry,
            (*ro).callback,
            (*ro).waiting_random_triggers,
        )
    };
    assert_eq!(
        industry,
        shell(),
        "the resolver receives the industry shell"
    );
    if callback == CallbackID::CBID_INDTILE_ANIMATION_TRIGGER {
        // The animation trigger callback: recorded, and it fails as no `NewGRF` answers it.
        // SAFETY: The record being resolved.
        let (random, parameter) = unsafe { ((*ro).callback_param1, (*ro).callback_param2) };
        // The callback resolves the root of the spec the trigger passed: the tile spec of the
        // gfx the fixture's gfx leaf answers for the tile.
        assert_eq!(group.cast(), root(tile as u16), "the tile's own spec");
        record([5, tile, random, parameter]);
        return ResolverResult::Monostate.into();
    }
    if callback == CallbackID::CBID_RANDOM_TRIGGER {
        let (triggers, mask) = with(|w| (w.tiles[tile as usize].triggers, w.mask));
        record([4, tile, waiting, triggers.into()]);
        // Resolver may affect live tile state before the source reads it.
        with(|w| w.tiles[tile as usize].bits ^= 0x35);
        // SAFETY: As above; `DoResolve` reset these before the resolution.
        unsafe {
            (*ro).reseed[0] = mask ^ tile.wrapping_mul(0x0101);
            (*ro).reseed[1] = mask;
            (*ro).used_random_triggers = u32::from((waiting & (1 << (tile % 3))) as u8);
        }
        return ResolverResult::Monostate.into();
    }
    record([14, tile, callback.to_underlying().into(), 0]);
    let (accept, amount, mutate, owner) = with(|w| {
        (
            w.accept_result,
            w.amount_result,
            w.mutate_accepted,
            w.owner as *mut Industry,
        )
    });
    if callback == CallbackID::CBID_INDTILE_CARGO_ACCEPTANCE && mutate {
        // SAFETY: The test's live owner; no view of its accepted list is held.
        unsafe { (*accepted(owner, 0)).cargo = 63 };
    }
    ResolverResult::CallbackResult(if callback == CallbackID::CBID_INDTILE_ACCEPT_CARGO {
        accept
    } else {
        amount
    })
    .into()
}
const RESOLVER_TABLE: crate::newgrf_spritegroup::Services =
    crate::newgrf_spritegroup::native_table(resolver_group);
/// The root group of tile spec `gfx`, distinct for each spec `install_roots` binds.
fn root(gfx: u16) -> *const c_void {
    (&raw const ROOTS[usize::from(gfx)]).cast()
}
extern "C" fn resolver_table() -> *const crate::newgrf_spritegroup::Services {
    &RESOLVER_TABLE
}
/// The fixture's resolver table, which `tables` leaks.
static RESOLVER: AtomicPtr<crate::industry::resolver::ResolverServices> =
    AtomicPtr::new(ptr::null_mut());
extern "C" fn resolver() -> *const crate::industry::resolver::ResolverServices {
    RESOLVER.load(Ordering::SeqCst)
}
/// Make the tile specs `gfx` resolve through `resolver_group`, returning their default
/// groups to restore.
#[allow(
    unsafe_code,
    reason = "the process-wide spec table, serialized by the test lock"
)]
fn install_roots(gfx: std::ops::Range<u16>) -> Vec<*const c_void> {
    let default = StandardSpriteGroup::Default.to_underlying().cast_unsigned() as usize;
    gfx.map(|gfx| {
        let spec = get_industry_tile_spec(IndustryGfx::from_base(gfx));
        // SAFETY: Serialized by the lock; restored by `restore_roots`.
        unsafe { std::mem::replace(&mut (*spec).grf_prop.spritegroups[default], root(gfx)) }
    })
    .collect()
}
/// Restore the default groups `install_roots(first..)` replaced.
#[allow(
    unsafe_code,
    reason = "the process-wide spec table, serialized by the test lock"
)]
fn restore_roots(first: u16, saved: Vec<*const c_void>) {
    let default = StandardSpriteGroup::Default.to_underlying().cast_unsigned() as usize;
    for (gfx, group) in (first..).zip(saved) {
        // SAFETY: Serialized by the lock.
        unsafe {
            (*get_industry_tile_spec(IndustryGfx::from_base(gfx)))
                .grf_prop
                .spritegroups[default] = group;
        }
    }
}

/// `LifecycleServices` with the fixture's trigger and randomisation leaves.
const LIFECYCLE: LifecycleServices = LifecycleServices {
    randomisation_spec,
    random_triggers,
    set_random_triggers,
    random_bits,
    set_random_bits,
    ..INDUSTRY_LIFECYCLE
};

/// The fixture's station-catchment table, which `tables` leaks.
static CATCHMENT_TABLE: AtomicPtr<crate::station::CatchmentServices> =
    AtomicPtr::new(ptr::null_mut());
extern "C" fn catchment() -> *const crate::station::CatchmentServices {
    CATCHMENT_TABLE.load(Ordering::SeqCst)
}

/// The fixture's tables, leaked so the installed animation table outlives the test.
struct Tables {
    industries: &'static Services,
    tiles: &'static TileServices,
    animation: &'static crate::animated_tile::Services,
}
fn leak<T>(value: T) -> &'static T {
    Box::leak(Box::new(value))
}
fn tables() -> Tables {
    let mut settings = crate::settings_type::SettingAddresses::NULL;
    settings.ambient = AMBIENT.as_ptr();
    let mut shared = SHARED;
    shared.random = random;
    shared.mark_dirty = mark_dirty;
    shared.tick_counter = tick_counter;
    shared.play_sound = play_sound;
    shared.industry_gfx = gfx;
    shared.sprite_groups = resolver_table;
    crate::cargo_registry::stub_test_label_file(&mut shared);
    shared.settings = leak(settings);
    shared.map = crate::map_func::fixture::statics();
    shared.station_catchment = catchment;
    shared.movement = leak(crate::movement::MovementServices {
        native_assert,
        ..crate::test_tables::MOVEMENT
    });
    let shared = leak(shared);
    SHARED_TABLE.store(ptr::from_ref(shared).cast_mut(), Ordering::SeqCst);
    CATCHMENT_TABLE.store(
        Box::into_raw(Box::new(crate::station::CatchmentServices {
            shared,
            industry_by_id,
            industry_id,
            industry_owner,
            ..CATCHMENT
        })),
        Ordering::SeqCst,
    );
    let resolver_services = leak(crate::industry::resolver::ResolverServices {
        shared,
        town: industry_town,
        ..INDUSTRY_RESOLVER
    });
    RESOLVER.store(
        ptr::from_ref(resolver_services).cast_mut(),
        Ordering::SeqCst,
    );
    let mut industries = INDUSTRIES;
    industries.shared = shared;
    industries.resolver = resolver_services;
    let industries = leak(industries);
    let mut tiles = INDUSTRY_TILES;
    tiles.shared = shared;
    tiles.set_gfx = set_gfx;
    tiles.animation_loop = animation_loop;
    tiles.set_animation_loop = set_animation_loop;
    tiles.toffee_offset = toffee_offset;
    tiles.industry = tile_industry;
    tiles.resolver = resolver;
    let tiles = leak(tiles);
    let mut animation = ANIMATION;
    animation.shared = shared;
    animation.industries = industries;
    animation.construction = leak(ConstructionServices {
        set_construction_stage,
        ..INDUSTRY_CONSTRUCTION
    });
    animation.industry_tiles = tiles;
    Tables {
        industries,
        tiles,
        animation: leak(animation),
    }
}

/// The trace as the oracle stores it.
fn trace() -> String {
    with(|w| {
        let mut out = String::new();
        for entry in &w.trace {
            if entry[0] == 0 {
                out.push_str(" 0");
            } else {
                let _ = write!(out, " {}:{}:{}:{}", entry[0], entry[1], entry[2], entry[3]);
            }
        }
        out
    })
}
fn draws() -> usize {
    with(|w| w.trace.iter().filter(|entry| entry[0] == 0).count())
}

/// Swap the fixture's animation table in, and its queue holding only tile 2, for one test.
struct AnimationScope {
    previous: *const crate::animated_tile::Services,
    queue: Vec<u32>,
}
impl AnimationScope {
    fn new(table: &'static crate::animated_tile::Services) -> Self {
        let queue = (0..crate::animated_tile::openttd_rust_animation_count())
            .map(|i| crate::animated_tile::openttd_rust_animation_at(i))
            .collect();
        // The table is leaked; the caller holds the test lock.
        let previous = crate::animated_tile::exchange(table);
        Self { previous, queue }
    }
}
impl Drop for AnimationScope {
    fn drop(&mut self) {
        crate::animated_tile::initialize_animated_tiles();
        for &tile in &self.queue {
            crate::animated_tile::openttd_rust_animation_append(tile);
        }
        // Restores the table that was installed before this scope.
        crate::animated_tile::exchange(self.previous);
    }
}

const SEEDS: [u32; 4] = [0, 1, 0x1234_5678, u32::MAX];
const MASKS: [u32; 7] = [0, 1, 0x55, 0xFFFF, 0x10000, 0x1234_5678, u32::MAX];

/// A 4x4 map, installed for this thread, whose tiles `belongs` accepts are tiles of
/// industry 0 and whose others are clear. The returned layouts back the map.
fn install_map(
    belongs: impl Fn(u32) -> bool,
) -> (
    Vec<crate::map_func::BaseTileLayout>,
    Vec<crate::map_func::ExtendedTileLayout>,
) {
    let mut base: Vec<_> = (0..16_u32)
        .map(|tile| crate::map_func::BaseTileLayout {
            kind: if belongs(tile) {
                crate::tile_type::TileType::MP_INDUSTRY.to_underlying()
            } else {
                crate::tile_type::TileType::MP_CLEAR.to_underlying()
            } << 4,
            height: 0,
            m2: 0,
            m1: 0,
            m3: 0,
            m4: 0,
            m5: 0,
        })
        .collect();
    let mut extended: Vec<_> = (0..16)
        .map(|_| crate::map_func::ExtendedTileLayout {
            m6: 0,
            m7: 0,
            m8: 0,
        })
        .collect();
    crate::map_func::fixture::set(
        crate::map_func::TileTypeAllocation {
            // Write-capable: production stores through the descriptor.
            base: base.as_mut_ptr().cast_const(),
            extended: extended.as_mut_ptr().cast_const(),
            count: 16,
            assertions: true,
        },
        2,
    );
    (base, extended)
}

/// One lifecycle case on the fixture's industry: `[seed, mask, variant]`, the trigger and
/// the operation (tile and industry randomisation, industry and tile animation).
#[allow(
    clippy::cast_possible_truncation,
    reason = "the fixture's per-tile bytes and the industry's random word wrap as its uint8_t and uint16_t fields do"
)]
#[allow(
    unsafe_code,
    reason = "writes and reads the industry owner's random word and runs the production entries"
)]
fn lifecycle_case(
    industries: &Services,
    owner: *mut Industry,
    [seed, mask, variant]: [u32; 3],
    trigger: u8,
    operation: u8,
) -> String {
    with(|w| {
        (w.rng, w.mask) = (seed, mask);
        w.trace.clear();
        for tile in 0..7_u32 {
            w.tiles[tile as usize] = Tile {
                triggers: (tile * 7 + variant) as u8,
                bits: (tile * 23 + variant) as u8,
            };
            w.enabled[tile as usize] = (variant >> (tile % 3)) & 1 != 0;
        }
    });
    // The animation triggers of the tile specs the fixture's gfx leaf answers: gfx `tile`
    // for each tile.
    for tile in 0..7_u32 {
        // SAFETY: Serialized by the lock; the caller restores the specs' triggers.
        unsafe {
            (*get_industry_tile_spec(IndustryGfx::from_base(tile as u16)))
                .animation
                .triggers = (tile * 13 + variant) as u8;
        }
    }
    // The map: the industry's tiles are industry 0's, except tile 1 and, in variant 7,
    // tile 4, which `TileBelongsToIndustry` rejects.
    let _map = install_map(|tile| tile != 1 && (variant != 7 || tile != 4));
    // Production writes the random word through `owner`, so no reference to the owner's
    // metadata lives across the call.
    // SAFETY: The caller's live owner; a field-sized write with no live reference.
    let random = unsafe {
        let metadata = &raw mut (*owner).metadata;
        ptr::addr_of_mut!((*metadata).random).write(seed as u16);
        metadata
    };
    let mut result = true;
    // SAFETY: The live owner and the fixture's tables; serialized by the lock.
    unsafe {
        match operation {
            0 => trigger_industry_randomisation(
                shell(),
                owner,
                IndustryID::from_base(0),
                IndustryRandomTrigger::from_underlying(trigger),
                4,
                industries,
                &LIFECYCLE,
            ),
            1 => trigger_industry_tile_randomisation(
                TileIndex::from_base(2),
                IndustryRandomTrigger::from_underlying(trigger),
                shell(),
                owner,
                industries,
                &LIFECYCLE,
            ),
            // `TriggerIndustryTileAnimation_ConstructionStageChanged`
            // passes 0x100 for a first shape.
            3 => {
                let extra = if trigger == 0 && variant & 1 != 0 {
                    0x100
                } else {
                    0
                };
                result = trigger_industry_tile_animation(
                    TileIndex::from_base(2),
                    IndustryAnimationTrigger::from_underlying(trigger),
                    extra,
                    industries,
                );
            }
            _ => {
                result = trigger_industry_animation(
                    owner,
                    IndustryID::from_base(0),
                    IndustryAnimationTrigger::from_underlying(trigger),
                    4,
                    industries,
                );
            }
        }
    }
    // Tiles the call changed, as index:triggers:bits.
    // SAFETY: The caller's live owner; a field-sized read after the call returned.
    let random = unsafe { ptr::addr_of!((*random).random).read() };
    let mut out = format!("{} {} {random}", u8::from(result), draws());
    with(|w| {
        for tile in 0..7_u32 {
            let now = w.tiles[tile as usize];
            if now.triggers != (tile * 7 + variant) as u8 || now.bits != (tile * 23 + variant) as u8
            {
                let _ = write!(out, " {tile}:{}:{}", now.triggers, now.bits);
            }
        }
    });
    out.push_str(" |");
    out.push_str(&trace());
    out
}

#[test]
#[allow(
    unsafe_code,
    reason = "writes the industry owner's layout and destroys the owner"
)]
fn lifecycle_triggers_match_original() {
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let _temp_store = crate::newgrf_spritegroup::temp_store_lock();
    let t = tables();
    let _scope = AnimationScope::new(t.animation);
    let sections = oracle::parse(ORACLE);
    let owner = openttd_rust_industry_new();
    with(|w| w.owner = owner as usize);
    let roots = install_roots(0..7);
    // SAFETY: Serialized by the lock; restored below.
    let saved_triggers: Vec<u8> = (0..7_u16)
        .map(|gfx| unsafe {
            (*get_industry_tile_spec(IndustryGfx::from_base(gfx)))
                .animation
                .triggers
        })
        .collect();
    // SAFETY: The live owner allocated above.
    unsafe {
        let metadata = &mut (*owner).metadata;
        (metadata.tile, metadata.width, metadata.height) = (0, 3, 2);
    }
    let mut cases = Vec::new();
    for seed in SEEDS {
        for mask in MASKS {
            for variant in 0..8_u32 {
                for trigger in 0..5_u8 {
                    for operation in 0..4 {
                        if operation != 2 && trigger >= 3 {
                            continue;
                        }
                        let output = lifecycle_case(
                            t.industries,
                            owner,
                            [seed, mask, variant],
                            trigger,
                            operation,
                        );
                        cases.push((
                            format!(
                                "seed {seed} mask {mask} variant {variant} trigger {trigger} operation {operation}"
                            ),
                            output,
                        ));
                    }
                }
            }
        }
    }
    restore_roots(0, roots);
    for (gfx, triggers) in (0..7_u16).zip(saved_triggers) {
        // SAFETY: Serialized by the lock.
        unsafe {
            (*get_industry_tile_spec(IndustryGfx::from_base(gfx)))
                .animation
                .triggers = triggers;
        };
    }
    // SAFETY: The owner allocated above; no view of it remains.
    unsafe { openttd_rust_industry_destroy(owner) };
    with(|w| w.owner = 0);
    assert_eq!(oracle::check(&sections, "lifecycle", cases), 3136);
}

/// The inputs of one builtin animation case.
struct BuiltinCase {
    custom: bool,
    gfx: u16,
    tick: u64,
    frame: u8,
    animation_loop: u8,
    ambient: bool,
    seed: u32,
}

/// One builtin animation case on tile 2 of the installed map, whose frame and animated-tile
/// state are seeded and read back through the map's own accessors. A custom case's tile spec
/// stops `AnimateTile` at the speed gate on the odd tick it is given.
fn builtin_case(
    BuiltinCase {
        custom,
        gfx,
        tick,
        frame,
        animation_loop,
        ambient,
        seed,
    }: BuiltinCase,
) -> String {
    crate::animated_tile::initialize_animated_tiles();
    crate::animated_tile::openttd_rust_animation_append(2);
    let animation = crate::animated_tile::services();
    let map = crate::map_func::World::new(animation.shared());
    let tile = crate::tile_type::TileIndex::from_base(2);
    map.set_animated_tile_state(tile, AnimatedTileState::Animated);
    map.set_animation_frame(tile, frame);
    with(|w| {
        w.rng = seed;
        w.trace.clear();
        (w.gfx, w.animation_loop, w.stage) = (gfx, animation_loop, 0);
        w.tick = if custom { 1 } else { tick };
    });
    AMBIENT.store(ambient, Ordering::SeqCst);
    crate::animated_tile::animate_tile(animation, &map, tile);
    assert!(
        crate::animated_tile::openttd_rust_animation_count() == 1
            && crate::animated_tile::openttd_rust_animation_at(0) == 2,
        "the queue keeps its one tile"
    );
    let now = map.get_animation_frame(tile);
    let mut fields: Vec<String> = with(|w| {
        [
            (w.gfx != gfx).then(|| format!("g={}", w.gfx)),
            (now != frame).then(|| format!("f={now}")),
            (w.animation_loop != animation_loop).then(|| format!("l={}", w.animation_loop)),
            (w.stage != 0).then(|| format!("s={}", w.stage)),
        ]
        .into_iter()
        .flatten()
        .collect()
    });
    fields.push(draws().to_string());
    fields.push(
        map.get_animated_tile_state(tile)
            .to_underlying()
            .to_string(),
    );
    format!("{} |{}", fields.join(" "), trace())
}

/// Make tile spec `gfx` animate through its custom path or its builtin one. A custom tile's
/// spec stops `AnimateTile` at the speed gate: speed 1, odd tick.
#[allow(
    unsafe_code,
    reason = "the process-wide spec table, serialized by the test lock"
)]
fn set_builtin_spec(gfx: u16, custom: bool) {
    let status = if custom {
        AnimationStatus::Looping
    } else {
        AnimationStatus::NoAnimation
    };
    let spec = get_industry_tile_spec(IndustryGfx::from_base(gfx));
    // SAFETY: Serialized by the lock; the test restores the spec.
    unsafe { ((*spec).animation.status, (*spec).animation.speed) = (status.to_underlying(), 1) };
}

#[test]
#[allow(unsafe_code, reason = "reads and restores the process-wide tile specs")]
fn builtin_animation_matches_original() {
    const GFXS: [u16; 15] = [
        1, 10, 30, 31, 32, 48, 88, 143, 148, 151, 155, 162, 165, 174, 175,
    ];
    const FRAMES: [u8; 26] = [
        0, 1, 3, 4, 5, 6, 7, 14, 23, 28, 39, 49, 50, 56, 69, 70, 96, 127, 128, 130, 191, 192, 194,
        195, 254, 255,
    ];
    const TICKS: [u64; 22] = [
        0,
        1,
        2,
        3,
        7,
        8,
        1023,
        1024,
        1025,
        1056,
        1407,
        1408,
        1439,
        1440,
        1536,
        1568,
        1919,
        1920,
        1951,
        1952,
        2047,
        u64::MAX,
    ];
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let t = tables();
    let _scope = AnimationScope::new(t.animation);
    // Tile 2 is industry 0's.
    let _map = install_map(|tile| tile == 2);
    let sections = oracle::parse(ORACLE);
    let toffee_section = &sections["toffee"];
    let toffee: Vec<u8> = (0..toffee_section.len())
        .map(|n| toffee_section.case(n).unwrap().parse().unwrap())
        .collect();
    let saved: Vec<(u8, u8)> = GFXS
        .iter()
        .map(|&gfx| {
            let spec = get_industry_tile_spec(IndustryGfx::from_base(gfx));
            // SAFETY: Serialized by the lock; each spec is restored below.
            unsafe { ((*spec).animation.status, (*spec).animation.speed) }
        })
        .collect();
    with(|w| (w.builtin, w.toffee) = (true, toffee.clone()));
    let mut cases = Vec::new();
    // Stored custom, gfx, tick, frame, loop, ambient, seed outermost-first.
    for custom in [false, true] {
        for gfx in GFXS {
            set_builtin_spec(gfx, custom);
            for tick in TICKS {
                for frame in FRAMES {
                    // The original has no defined read outside its rendering table.
                    if IndustryGfx::from_base(gfx) == IndustryGfx::GFX_TOFFEE_QUARRY
                        && usize::from(frame) >= toffee.len()
                    {
                        continue;
                    }
                    for animation_loop in [0, 7, 255] {
                        for ambient in [false, true] {
                            for seed in SEEDS {
                                let output = builtin_case(BuiltinCase {
                                    custom,
                                    gfx,
                                    tick,
                                    frame,
                                    animation_loop,
                                    ambient,
                                    seed,
                                });
                                cases.push((
                                    format!(
                                        "custom {custom} gfx {gfx} tick {tick} frame {frame} loop {animation_loop} ambient {ambient} seed {seed}"
                                    ),
                                    output,
                                ));
                            }
                        }
                    }
                }
            }
        }
    }
    for (&gfx, &(status, speed)) in GFXS.iter().zip(&saved) {
        let spec = get_industry_tile_spec(IndustryGfx::from_base(gfx));
        // SAFETY: Serialized by the lock.
        unsafe { ((*spec).animation.status, (*spec).animation.speed) = (status, speed) };
    }
    with(|w| w.builtin = false);
    assert_eq!(oracle::check(&sections, "builtin", cases), 400_224);
}

/// A stand-in `GRFFile` for the tile spec, which the label fixture's `GRFFile` stubs answer
/// for without reading it (`GRFFileRef::of`'s stand-in case).
static STAND_IN_FILE: u8 = 0;

/// One acceptance case on tile 2, spec 2: `[flags, pattern]` select the spec's flags,
/// masks and accepted cargoes, `[accept, amounts]` the two callback results.
#[allow(
    unsafe_code,
    reason = "fills the industry owner's accepted list and the tile spec and runs the acceptance entry"
)]
fn acceptance_case(
    tiles: &TileServices,
    owner: *mut Industry,
    [flags, pattern]: [u8; 2],
    [accept, amounts]: [u16; 2],
    amount: i8,
    mutation: bool,
) -> String {
    let spec = get_industry_tile_spec(IndustryGfx::from_base(2));
    with(|w| {
        w.trace.clear();
        (w.accept_result, w.amount_result, w.mutate_accepted) = (accept, amounts, mutation);
    });
    // SAFETY: The live owner and spec; serialized by the lock.
    unsafe {
        openttd_rust_industry_accepted_resize(owner, 4);
        for (slot, cargo) in [2, 5, CargoType::INVALID_CARGO.base(), 2]
            .into_iter()
            .enumerate()
        {
            (*accepted(owner, slot)).cargo = cargo;
        }
        // Case bit 0 sets `AcceptsAllCargo`, bit 1 the `AcceptCargo` callback and bit 2 the
        // `CargoAcceptance` callback.
        (*spec).special_flags = (flags & 1)
            << crate::industrytype::IndustryTileSpecialFlag::AcceptsAllCargo.to_underlying();
        (*spec).callback_mask = (((flags >> 1) & 1)
            << crate::newgrf_callbacks::IndustryTileCallbackMask::AcceptCargo.to_underlying())
            | (((flags >> 2) & 1)
                << crate::newgrf_callbacks::IndustryTileCallbackMask::CargoAcceptance
                    .to_underlying());
        for n in 0..16_u8 {
            (*spec).accepts_cargo[usize::from(n)] = match pattern {
                0 => CargoType::INVALID_CARGO.base(),
                1 => n,
                2 => 2,
                _ if n % 3 == 0 => CargoType::INVALID_CARGO.base(),
                _ => n,
            };
            (*spec).acceptance[usize::from(n)] = amount;
        }
        (*spec).grf_prop.grffile = (&raw const STAND_IN_FILE).cast();
    }
    let initial = u32::MAX - 4;
    let mut acceptance: CargoArray = [initial; 64];
    let mut always = CargoTypes::from_base(4);
    // SAFETY: The fixture's tile, owner and tables.
    unsafe {
        add_accepted_cargo_industry(TileIndex::from_base(2), &mut acceptance, &mut always, tiles);
    }
    // The always-accepted mask, then the cargoes the call changed as cargo=amount.
    let mut out = always.base().to_string();
    for (cargo, value) in acceptance.iter().enumerate() {
        if *value != initial {
            let _ = write!(out, " {cargo}={value}");
        }
    }
    out.push_str(" |");
    out.push_str(&trace());
    out
}

/// The acceptance fixture writes its cargo sentinel and its three flags by name; the original's
/// encodings are pinned here, independently of the constants the acceptance body tests.
#[test]
fn acceptance_fixture_encodings_are_the_originals() {
    assert_eq!(CargoType::INVALID_CARGO.base(), 0xFF);
    assert_eq!(
        crate::industrytype::IndustryTileSpecialFlag::AcceptsAllCargo.to_underlying(),
        1
    );
    assert_eq!(
        crate::newgrf_callbacks::IndustryTileCallbackMask::CargoAcceptance.to_underlying(),
        2
    );
    assert_eq!(
        crate::newgrf_callbacks::IndustryTileCallbackMask::AcceptCargo.to_underlying(),
        3
    );
}

#[test]
#[allow(
    unsafe_code,
    reason = "saves and restores the tile spec and destroys the industry owner"
)]
fn tile_acceptance_matches_original() {
    /// The fixture's cargo translation: slot `n` is label `(n * 3 + 2) % 64 + 1`, which
    /// is cargo `(n * 3 + 2) % 64`; slot 31 is the invalid label.
    static LABELS: [u32; 32] = {
        let mut labels = [u32::MAX; 32];
        let mut slot = 0_u32;
        while slot < 31 {
            labels[slot as usize] = (slot * 3 + 2) % 64 + 1;
            slot += 1;
        }
        labels
    };
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let _temp_store = crate::newgrf_spritegroup::temp_store_lock();
    let t = tables();
    // `GetIndustryTileCallback` asserts that the tile is a valid industry tile.
    let _map = install_map(|_| true);
    let roots = install_roots(2..3);
    let sections = oracle::parse(ORACLE);
    let cargos: Vec<u8> = LABELS[..31]
        .iter()
        .map(|&label| u8::try_from(label - 1).unwrap())
        .collect();
    crate::cargo_registry::install_test_labels(&LABELS, &cargos);
    let owner = openttd_rust_industry_new();
    with(|w| w.owner = owner as usize);
    let spec = get_industry_tile_spec(IndustryGfx::from_base(2));
    // SAFETY: Serialized by the lock; restored below.
    let saved = unsafe {
        (
            (*spec).accepts_cargo,
            (*spec).acceptance,
            (*spec).special_flags,
            (*spec).callback_mask,
            (*spec).grf_prop.grffile,
        )
    };
    let mut cases = Vec::new();
    for flags in 0..8_u8 {
        for pattern in 0..4_u8 {
            for accept in [0, 0x7FFF, 0x0401, 0xFFFF] {
                for amounts in [0, 0x0FFF, 0x0312, 0xFFFF] {
                    for amount in [-128, -9, -8, -1, 0, 1, 119, 120, 127_i8] {
                        for mutation in [false, true] {
                            let output = acceptance_case(
                                t.tiles,
                                owner,
                                [flags, pattern],
                                [accept, amounts],
                                amount,
                                mutation,
                            );
                            cases.push((
                                format!(
                                    "flags {flags} pattern {pattern} result {accept}/{amounts} amount {amount} mutation {mutation}"
                                ),
                                output,
                            ));
                        }
                    }
                }
            }
        }
    }
    // SAFETY: Serialized by the lock; no view of the owner or spec remains.
    unsafe {
        (
            (*spec).accepts_cargo,
            (*spec).acceptance,
            (*spec).special_flags,
            (*spec).callback_mask,
            (*spec).grf_prop.grffile,
        ) = saved;
        openttd_rust_industry_destroy(owner);
    }
    with(|w| w.owner = 0);
    restore_roots(2, roots);
    crate::cargo_registry::clear_test_labels();
    assert_eq!(oracle::check(&sections, "acceptance", cases), 9216);
}
