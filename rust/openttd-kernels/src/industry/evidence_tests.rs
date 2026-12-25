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
//! The resolver and cargo translation leaves stand in for the native ones as the probe's do,
//! and the probe's animation callback is recorded at the resolver. The probe's map leaves
//! logged each write; here the map itself is compared at each remaining call. The tests prove
//! the Rust decisions, the order of their leaf calls and draws, and the values they write.
#![deny(unsafe_code)]
use super::*;
use crate::animated_tile_map::AnimatedTileState;
use crate::cargo_type::{CargoArray, CargoTypes};
use crate::industry::tile::add_accepted_cargo_industry;
use crate::industry_type::IndustryGfx;
use crate::industrytype::get_industry_tile_spec;
use crate::newgrf_animation_type::AnimationStatus;
use crate::newgrf_commons::StandardSpriteGroup;
use crate::newgrf_spritegroup::{ResolverObject, ResolverResult, ResultValue, SpriteGroup};
use crate::oracle;
use crate::test_tables::{ANIMATION, CATCHMENT, INDUSTRY_RESOLVER, INDUSTRY_TILES, SHARED};
use std::ffi::c_void;
use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
use std::sync::{LazyLock, Mutex, PoisonError};

const ORACLE: &str = include_str!("lifecycle-oracle.txt");

/// The random fields of one tile of the fixture's 3x2 industry.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Tile {
    triggers: u8,
    bits: u8,
}

/// The fields the bodies write, as the map holds them: the random fields of the tiles of a
/// 3x2 industry with a 4-wide row stride (tile 3 lies outside it), and the gfx, loop and
/// construction stage of the builtin animation's tile 2.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Fields {
    tiles: [Tile; 7],
    gfx: u16,
    animation_loop: u8,
    stage: u8,
}
/// One observed call and the map's fields when it was made.
type Observation = ([u32; 4], Fields);

/// The fixture's map, resolver and animation state.
#[derive(Default)]
struct World {
    trace: Vec<Observation>,
    rng: u32,
    mask: u32,
    tick: u64,
    toffee: Vec<u8>,
    /// Acceptance: the callback results, and whether the amount callback rewrites the industry's
    /// first accepted cargo.
    accept_result: u16,
    amount_result: u16,
    mutate_accepted: bool,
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
    let fields = map_fields();
    with(|w| w.trace.push((entry, fields)));
}
/// Run `f` on the installed map.
#[expect(unsafe_code, reason = "the fixture's leaked shared table")]
fn with_map<R>(f: impl FnOnce(&crate::map_func::World<'_>) -> R) -> R {
    // SAFETY: `tables` stored a leaked table before any case runs.
    f(&crate::map_func::World::new(unsafe {
        &*SHARED_TABLE.load(Ordering::SeqCst)
    }))
}
/// The fields of the installed map, read from its bytes: some tiles are not the industry's.
fn map_fields() -> Fields {
    use crate::bitmath_func::gb_u8;
    with_map(|map| {
        let m = &map.types;
        let byte = crate::map_func::World::byte;
        let two = TileIndex::from_base(2);
        Fields {
            tiles: std::array::from_fn(|tile| {
                let tile = TileIndex::from_base(u32::try_from(tile).unwrap());
                Tile {
                    triggers: gb_u8(byte(m.m6(tile)), 3, 3),
                    bits: byte(m.m3(tile)),
                }
            }),
            gfx: u16::from(byte(m.m5(two))) | u16::from(gb_u8(byte(m.m6(two)), 2, 1)) << 8,
            animation_loop: byte(m.m4(two)),
            stage: gb_u8(byte(m.m1(two)), 0, 2),
        }
    })
}
/// Store the random bits of a tile of the installed map.
fn set_bits(tile: u32, bits: u8) {
    with_map(|map| map.types.set_m3(TileIndex::from_base(tile), bits)).expect("a tile of the map");
}

/// The fixture's one industry, index 0 of the pool.
fn industry() -> *mut Industry {
    INDUSTRY_POOL.get(IndustryID::from_base(0))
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
extern "C" fn play_sound(tile: u32, sound: u16) {
    let frame = with_map(|map| map.get_animation_frame(TileIndex::from_base(tile)));
    record([11, tile, sound.into(), frame.into()]);
}
extern "C" fn toffee_offset(frame: u8) -> u8 {
    with(|w| w.toffee[usize::from(frame)])
}
/// What the resolver flips in the tile's random bits.
const RESOLVER_BITS: u8 = 0x35;
/// The root groups of the tile specs the fixture uses, one native header per gfx, which
/// `resolver_group`, the answer of every native group, tells apart by their addresses.
static ROOTS: [crate::newgrf_spritegroup::SpriteGroup; 7] =
    [crate::newgrf_spritegroup::NATIVE_GROUP; 7];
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
        self::industry(),
        "the resolver receives the tile's industry"
    );
    if callback == CallbackID::CBID_INDTILE_ANIMATION_SPEED {
        // The builtin cases' custom animation: it fails, so the spec's speed decides.
        record([12, tile, 0, 0]);
        return ResolverResult::Monostate.into();
    }
    if callback == CallbackID::CBID_INDTILE_ANIMATION_TRIGGER {
        // The animation trigger callback: recorded, and it fails as no `NewGRF` answers it.
        // SAFETY: The record being resolved.
        let (random, parameter) = unsafe { ((*ro).callback_param1, (*ro).callback_param2) };
        // The callback resolves the root of the spec the trigger passed: the tile spec of the
        // tile's gfx.
        assert_eq!(group, root(tile as u16), "the tile's own spec");
        record([5, tile, random, parameter]);
        return ResolverResult::Monostate.into();
    }
    if callback == CallbackID::CBID_RANDOM_TRIGGER {
        let mask = with(|w| w.mask);
        let live = map_fields().tiles[tile as usize];
        record([4, tile, waiting, live.triggers.into()]);
        // Resolver may affect live tile state before the source reads it.
        set_bits(tile, live.bits ^ RESOLVER_BITS);
        // SAFETY: As above; `DoResolve` reset these before the resolution.
        unsafe {
            (*ro).reseed[0] = mask ^ tile.wrapping_mul(0x0101);
            (*ro).reseed[1] = mask;
            (*ro).used_random_triggers = u32::from((waiting & (1 << (tile % 3))) as u8);
        }
        return ResolverResult::Monostate.into();
    }
    record([14, tile, callback.to_underlying().into(), 0]);
    let (accept, amount, mutate) = with(|w| (w.accept_result, w.amount_result, w.mutate_accepted));
    if callback == CallbackID::CBID_INDTILE_CARGO_ACCEPTANCE && mutate {
        // SAFETY: The test's live industry; no view of its accepted list is held.
        unsafe { (*accepted(industry, 0)).cargo = CargoType::from_base(63) };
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
fn root(gfx: u16) -> *const crate::newgrf_spritegroup::SpriteGroup {
    &raw const ROOTS[usize::from(gfx)]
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
fn install_roots(gfx: std::ops::Range<u16>) -> Vec<*const crate::newgrf_spritegroup::SpriteGroup> {
    let default = StandardSpriteGroup::Default.to_underlying().cast_unsigned() as usize;
    gfx.map(|gfx| {
        let spec = get_industry_tile_spec(IndustryGfx::from_base(gfx));
        // SAFETY: Serialized by the lock; restored by `restore_roots`.
        unsafe { std::mem::replace(&mut (*spec).grf_prop.props.spritegroups[default], root(gfx)) }
    })
    .collect()
}
/// Restore the default groups `install_roots(first..)` replaced.
#[allow(
    unsafe_code,
    reason = "the process-wide spec table, serialized by the test lock"
)]
fn restore_roots(first: u16, saved: Vec<*const crate::newgrf_spritegroup::SpriteGroup>) {
    let default = StandardSpriteGroup::Default.to_underlying().cast_unsigned() as usize;
    for (gfx, group) in (first..).zip(saved) {
        // SAFETY: Serialized by the lock.
        unsafe {
            (*get_industry_tile_spec(IndustryGfx::from_base(gfx)))
                .grf_prop
                .props
                .spritegroups[default] = group;
        }
    }
}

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
use crate::test_kit::leak;
fn tables() -> Tables {
    crate::industrytype::clear_test_overrides();
    let mut settings = crate::settings_type::SettingAddresses::NULL;
    settings.ambient = AMBIENT.as_ptr();
    let mut shared = SHARED;
    shared.random = random;
    shared.mark_dirty = mark_dirty;
    shared.tick_counter = tick_counter;
    shared.play_sound = play_sound;
    shared.sprite_groups = resolver_table;
    shared.settings = leak(settings);
    shared.map = crate::map_func::fixture::statics();
    shared.station_catchment = catchment;
    shared.movement = leak(crate::movement::MovementServices {
        ..crate::test_tables::MOVEMENT
    });
    let shared = leak(shared);
    SHARED_TABLE.store(ptr::from_ref(shared).cast_mut(), Ordering::SeqCst);
    CATCHMENT_TABLE.store(
        Box::into_raw(Box::new(crate::station::CatchmentServices {
            shared,
            ..CATCHMENT
        })),
        Ordering::SeqCst,
    );
    let resolver_services = leak(crate::industry::resolver::ResolverServices {
        shared,
        ..INDUSTRY_RESOLVER
    });
    RESOLVER.store(
        ptr::from_ref(resolver_services).cast_mut(),
        Ordering::SeqCst,
    );
    let mut industries = crate::industry::Services::TEST_TABLE;
    industries.shared = shared;
    industries.resolver = resolver_services;
    let industries = leak(industries);
    let mut tiles = INDUSTRY_TILES;
    tiles.shared = shared;
    tiles.toffee_offset = toffee_offset;
    tiles.resolver = resolver;
    let tiles = leak(tiles);
    let mut animation = ANIMATION;
    animation.shared = shared;
    animation.industries = industries;
    animation.industry_tiles = tiles;
    Tables {
        industries,
        tiles,
        animation: leak(animation),
    }
}

/// The observed calls as the oracle stores them.
fn trace() -> String {
    with(|w| {
        let mut out = String::new();
        for (entry, _) in &w.trace {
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
    with(|w| w.trace.iter().filter(|(entry, _)| entry[0] == 0).count())
}

/// Check one case against its frozen row's trace, `kind:a:b:c` entries with a draw as `0`.
///
/// The original's trace also holds its map writes (kinds 1 triggers, 2 random bits, 7 loop,
/// 9 gfx, 10 stage), which are stores to the map here. They are applied to `shadow`, the map's
/// fields before the case, and the shadow must equal the map at every other entry and at the
/// end: a write that is missing, wrong or on the other side of a call differs at that call. The
/// probe's trigger field was a byte and the map's is three bits wide; the bodies only combine
/// it bitwise, so the low three bits are compared.
fn check_trace(inputs: &dyn Fn() -> String, row: &str, mut shadow: Fields) {
    let now = map_fields();
    let calls = with(|w| std::mem::take(&mut w.trace));
    let mut calls = calls.into_iter();
    for entry in row.split_whitespace() {
        let mut fields = entry
            .split(':')
            .map(|field| field.parse::<u32>().expect("an oracle trace field"));
        let mut original: [u32; 4] = std::array::from_fn(|_| fields.next().unwrap_or(0));
        let [kind, tile, value, _] = original;
        let byte = || u8::try_from(value).expect("a byte field");
        match kind {
            1 => shadow.tiles[tile as usize].triggers = byte() & 7,
            2 => shadow.tiles[tile as usize].bits = byte(),
            7 => shadow.animation_loop = byte(),
            9 => shadow.gfx = u16::try_from(value).expect("a gfx"),
            10 => shadow.stage = byte(),
            _ => {
                let (mut call, fields) = calls
                    .next()
                    .unwrap_or_else(|| panic!("{}: no call for the original's {entry}", inputs()));
                if kind == 0 {
                    call[1] = 0; // The value follows from the seed and the draw count.
                }
                if kind == 4 {
                    original[2] &= 7;
                    original[3] &= 7;
                }
                assert_eq!(call, original, "{}: the call at {entry} of {row}", inputs());
                assert_eq!(fields, shadow, "{}: the map at {entry} of {row}", inputs());
                if kind == 4 {
                    shadow.tiles[tile as usize].bits ^= RESOLVER_BITS;
                }
            }
        }
    }
    assert_eq!(calls.next(), None, "{}: a call after {row}", inputs());
    assert_eq!(now, shadow, "{}: the map after {row}", inputs());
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
            r#type: if belongs(tile) {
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
    reason = "writes and reads the industry's random word and runs the production entries"
)]
fn lifecycle_case(
    industries: &Services,
    [seed, mask, variant]: [u32; 3],
    trigger: u8,
    operation: u8,
    row: &str,
) {
    with(|w| {
        (w.rng, w.mask) = (seed, mask);
        w.trace.clear();
    });
    // The animation triggers of the tiles' specs, gfx `tile` for each tile, and whether each
    // has a sprite group.
    for tile in 0..7_u32 {
        let enabled = (variant >> (tile % 3)) & 1 != 0;
        let default = StandardSpriteGroup::Default.to_underlying().cast_unsigned() as usize;
        // SAFETY: Serialized by the lock; the caller restores the specs' triggers and groups.
        unsafe {
            let spec = get_industry_tile_spec(IndustryGfx::from_base(tile as u16));
            (*spec).animation.triggers = (tile * 13 + variant) as u8;
            // The groups gate the randomisations alone; every tile's animation callback resolves.
            (*spec).grf_prop.props.spritegroups[default] = if enabled || operation >= 2 {
                root(tile as u16)
            } else {
                ptr::null()
            };
        }
    }
    // The map: the industry's tiles are industry 0's, except tile 1 and, in variant 7,
    // tile 4, which `TileBelongsToIndustry` rejects.
    let _map = install_map(|tile| tile != 1 && (variant != 7 || tile != 4));
    with_map(|map| {
        for number in 0..7_u32 {
            let (tile, m) = (TileIndex::from_base(number), &map.types);
            let _ = (
                m.set_m5(tile, number as u8),
                m.set_m6(tile, (((number * 7 + variant) & 7) << 3) as u8),
                m.set_m3(tile, (number * 23 + variant) as u8),
            );
        }
    });
    let before = map_fields();
    let i = industry();
    // SAFETY: The live industry; a field-sized write with no live reference.
    unsafe { (*i).random = seed as u16 };
    let mut result = true;
    // SAFETY: The live industry and the fixture's tables; serialized by the lock.
    unsafe {
        match operation {
            0 => trigger_industry_randomisation(
                i,
                IndustryRandomTrigger::from_underlying(trigger),
                4,
                industries,
            ),
            1 => trigger_industry_tile_randomisation(
                TileIndex::from_base(2),
                IndustryRandomTrigger::from_underlying(trigger),
                i,
                industries,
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
                    i,
                    IndustryAnimationTrigger::from_underlying(trigger),
                    4,
                    industries,
                );
            }
        }
    }
    // SAFETY: The live industry; a field-sized read after the call returned.
    let random = unsafe { (*i).random };
    let inputs = format!(
        "seed {seed} mask {mask} variant {variant} trigger {trigger} operation {operation}"
    );
    // `result draws random`, then the tiles the call changed as index:triggers:bits.
    let (head, calls) = row.split_once('|').expect("an oracle row");
    let mut head = head.split_whitespace();
    let results: Vec<&str> = head.by_ref().take(3).collect();
    assert_eq!(
        results.join(" "),
        format!("{} {} {random}", u8::from(result), draws()),
        "{inputs}"
    );
    let mut changed = before.tiles;
    for tile in head {
        let fields: Vec<usize> = tile.split(':').map(|f| f.parse().unwrap()).collect();
        changed[fields[0]] = Tile {
            triggers: (fields[1] & 7) as u8,
            bits: fields[2] as u8,
        };
    }
    assert_eq!(map_fields().tiles, changed, "{inputs}: the changed tiles");
    check_trace(&|| inputs.clone(), calls, before);
}

#[test]
#[allow(unsafe_code, reason = "saves and restores the process-wide tile specs")]
fn lifecycle_triggers_match_original() {
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let _temp_store = crate::newgrf_spritegroup::temp_store_lock();
    let t = tables();
    let _scope = AnimationScope::new(t.animation);
    let sections = oracle::parse(ORACLE);
    let industries = record::fixture::TestIndustries::new();
    industries.add_at(0, |i| {
        i.location = TileArea {
            tile: TileIndex::from_base(0),
            w: 3,
            h: 2,
        };
    });
    let roots = install_roots(0..7);
    // SAFETY: Serialized by the lock; restored below.
    let saved_triggers: Vec<u8> = (0..7_u16)
        .map(|gfx| unsafe {
            (*get_industry_tile_spec(IndustryGfx::from_base(gfx)))
                .animation
                .triggers
        })
        .collect();
    let lifecycle = &sections["lifecycle"];
    let mut cases = 0;
    for seed in SEEDS {
        for mask in MASKS {
            for variant in 0..8_u32 {
                for trigger in 0..5_u8 {
                    for operation in 0..4 {
                        if operation != 2 && trigger >= 3 {
                            continue;
                        }
                        lifecycle_case(
                            t.industries,
                            [seed, mask, variant],
                            trigger,
                            operation,
                            lifecycle.case(cases).expect("a frozen row"),
                        );
                        cases += 1;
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
    assert_eq!((cases, lifecycle.len()), (3136, 3136));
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
    row: &str,
) {
    let inputs = || {
        format!(
            "custom {custom} gfx {gfx} tick {tick} frame {frame} loop {animation_loop} ambient {ambient} seed {seed}"
        )
    };
    crate::animated_tile::initialize_animated_tiles();
    crate::animated_tile::openttd_rust_animation_append(2);
    let animation = crate::animated_tile::services();
    let map = crate::map_func::World::new(animation.shared());
    let tile = crate::tile_type::TileIndex::from_base(2);
    map.set_animated_tile_state(tile, AnimatedTileState::Animated);
    map.set_animation_frame(tile, frame);
    map.set_industry_gfx(tile, IndustryGfx::from_base(gfx));
    map.set_industry_animation_loop(tile, animation_loop);
    map.set_industry_construction_stage(tile, 0);
    let before = map_fields();
    with(|w| {
        w.rng = seed;
        w.trace.clear();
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
    let after = map_fields();
    let mut fields: Vec<String> = [
        (after.gfx != gfx).then(|| format!("g={}", after.gfx)),
        (now != frame).then(|| format!("f={now}")),
        (after.animation_loop != animation_loop).then(|| format!("l={}", after.animation_loop)),
        (after.stage != 0).then(|| format!("s={}", after.stage)),
    ]
    .into_iter()
    .flatten()
    .collect();
    fields.push(draws().to_string());
    fields.push(
        map.get_animated_tile_state(tile)
            .to_underlying()
            .to_string(),
    );
    let (head, calls) = row.split_once('|').expect("an oracle row");
    assert_eq!(fields.join(" "), head.trim_end(), "{}", inputs());
    check_trace(&inputs, calls, before);
}

/// Make tile spec `gfx` animate through its custom path or its builtin one. A custom tile's
/// spec stops `AnimateTile` at the speed gate: speed 1, odd tick, after its speed callback, which
/// records the custom animation.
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
    unsafe {
        ((*spec).animation.status, (*spec).animation.speed) = (status.to_underlying(), 1);
        (*spec).callback_mask =
            1 << crate::newgrf_callbacks::IndustryTileCallbackMask::AnimationSpeed.to_underlying();
        let default = StandardSpriteGroup::Default.to_underlying().cast_unsigned() as usize;
        (*spec).grf_prop.props.spritegroups[default] = root(0);
    };
}

/// The ticks of the built-in animation corpus.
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
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let _temp_store = crate::newgrf_spritegroup::temp_store_lock();
    let industries = record::fixture::TestIndustries::new();
    industries.add_at(0, |_| ());
    let t = tables();
    let _scope = AnimationScope::new(t.animation);
    // Tile 2 is industry 0's.
    let _map = install_map(|tile| tile == 2);
    let sections = oracle::parse(ORACLE);
    let toffee_section = &sections["toffee"];
    let toffee: Vec<u8> = (0..toffee_section.len())
        .map(|n| toffee_section.case(n).unwrap().parse().unwrap())
        .collect();
    let default = StandardSpriteGroup::Default.to_underlying().cast_unsigned() as usize;
    let saved: Vec<_> = GFXS
        .iter()
        .map(|&gfx| {
            let spec = get_industry_tile_spec(IndustryGfx::from_base(gfx));
            // SAFETY: Serialized by the lock; each spec is restored below.
            unsafe {
                (
                    (*spec).animation.status,
                    (*spec).animation.speed,
                    (*spec).callback_mask,
                    (*spec).grf_prop.props.spritegroups[default],
                )
            }
        })
        .collect();
    with(|w| w.toffee.clone_from(&toffee));
    let builtin = &sections["builtin"];
    let mut cases = 0;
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
                                builtin_case(
                                    BuiltinCase {
                                        custom,
                                        gfx,
                                        tick,
                                        frame,
                                        animation_loop,
                                        ambient,
                                        seed,
                                    },
                                    builtin.case(cases).expect("a frozen row"),
                                );
                                cases += 1;
                            }
                        }
                    }
                }
            }
        }
    }
    for (&gfx, &(status, speed, mask, group)) in GFXS.iter().zip(&saved) {
        let spec = get_industry_tile_spec(IndustryGfx::from_base(gfx));
        // SAFETY: Serialized by the lock.
        unsafe {
            ((*spec).animation.status, (*spec).animation.speed) = (status, speed);
            (*spec).callback_mask = mask;
            (*spec).grf_prop.props.spritegroups[default] = group;
        };
    }
    assert_eq!((cases, builtin.len()), (400_224, 400_224));
}

/// One acceptance case on tile 2, spec 2, whose file is `file`: `[flags, pattern]` select the
/// spec's flags, masks and accepted cargoes, `[accept, amounts]` the two callback results.
#[allow(
    unsafe_code,
    reason = "fills the industry's accepted list and the tile spec and runs the acceptance entry"
)]
fn acceptance_case(
    tiles: &TileServices,
    file: *const crate::newgrf::GRFFile,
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
    // SAFETY: The live industry and spec; serialized by the lock.
    unsafe {
        let i = industry();
        (*i).accepted.clear();
        for cargo in [2, 5, CargoType::INVALID_CARGO.base(), 2] {
            (*i).accepted
                .push(AcceptedCargo::new(CargoType::from_base(cargo)));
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
        (*spec).grf_prop.props.grffile = file.cast();
    }
    let initial = u32::MAX - 4;
    let mut acceptance: CargoArray = [initial; 64];
    let mut always = CargoTypes::from_base(4);
    // SAFETY: The fixture's tile, industry and tables.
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
#[allow(unsafe_code, reason = "saves and restores the tile spec")]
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
    with_map(|map| map.set_industry_gfx(TileIndex::from_base(2), IndustryGfx::from_base(2)));
    let roots = install_roots(2..3);
    let sections = oracle::parse(ORACLE);
    let cargos: Vec<u8> = LABELS[..31]
        .iter()
        .map(|&label| u8::try_from(label - 1).unwrap())
        .collect();
    let _registry = crate::cargo_registry::TestCargoRegistry::new()
        .labels(&LABELS, &cargos)
        .shared(&crate::test_tables::SHARED);
    // The tile spec's file: the fixture's cargo list at version 8.
    let file = crate::cargo_registry::test_label_file(&LABELS);
    let industries = record::fixture::TestIndustries::new();
    industries.add_at(0, |_| ());
    let spec = get_industry_tile_spec(IndustryGfx::from_base(2));
    // SAFETY: Serialized by the lock; restored below.
    let saved = unsafe {
        (
            (*spec).accepts_cargo,
            (*spec).acceptance,
            (*spec).special_flags,
            (*spec).callback_mask,
            (*spec).grf_prop.props.grffile,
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
                                &raw const file,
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
    // SAFETY: Serialized by the lock; no view of the spec remains.
    unsafe {
        (
            (*spec).accepts_cargo,
            (*spec).acceptance,
            (*spec).special_flags,
            (*spec).callback_mask,
            (*spec).grf_prop.props.grffile,
        ) = saved;
    }
    restore_roots(2, roots);
    assert_eq!(oracle::check(&sections, "acceptance", cases), 9216);
}
