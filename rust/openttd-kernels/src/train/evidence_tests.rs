/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Variable-length curve limits and reversal swaps the stock-engine scenarios cannot reach.
//!
//! `edge-oracle.txt` holds the pinned original's `Train::GetCurveSpeedLimit` and
//! `ReverseTrainSwapVeh` over the random consists of the probe
//! `tools/migration/train-edge-comparison.cpp`, which `python3 tools/oracle-capture.py
//! train_edge` builds at its pinned commit and runs; its header gives the line format. This test regenerates the
//! probe's 20,000 trials from its generator, builds the 16 vehicle records the probe links,
//! and calls:
//!
//! - `get_curve_speed_limit`, the crate function `settings_table.rs` calls, for the curve
//!   limit.
//! - The export `openttd_rust_train_reverse_swap`, which the native caller links, for the
//!   reversal.
//!
//! The live services are the probe's and no more: the curve advantage, the viewport, the
//! virtual tile, the vehicle records' tile links and map width, the acceleration model, a 256
//! by 256 map and the movement table. Every other entry is an `unreachable` stub, so a call to
//! any other service fails the test. The counters of `VehicleEnter_Track` show each tile
//! entry, whether the vehicle's position update preceded it and whether the vehicle was on the
//! tile. They are process-wide, so every test that enters a rail tile holds `GLOBAL_LOCK`, as
//! this one does.
//!
//! Each tile entry the original made was asserted to be on the entering vehicle's tile, so
//! the expected entry tiles are decoded from the expected line. As in the probe, the map is
//! plain rail on the next expected entry tile only and clear elsewhere: an entry on any other
//! tile reaches no counter and changes the recorded events.
#![deny(unsafe_code)]
use super::{Handle, Leaves, get_curve_speed_limit, openttd_rust_train_reverse_swap};
use crate::game_state::GameState;
use crate::map_func::{BaseTileLayout, ExtendedTileLayout, TileTypeAllocation};
use crate::movement::MovementServices;
use crate::oracle;
use crate::services::Services;
use crate::settings_type::SettingAddresses;
use crate::test_tables::{MOVEMENT, SHARED, TRAIN_LEAVES, VEHICLE};
use crate::tile_type::TileIndex;
use crate::track_type::TrackBits;
use crate::vehicle::occupancy::update_vehicle_tile_hash;
use crate::vehicle::{VehicleRef, VehicleServices};
use crate::vehicle_base::{GroundVehicleSubtypeFlags, VehicleRecord};
use crate::vehicle_type::VehicleType;
use crate::witness;
use std::fmt::Write as _;
use std::ptr::{self, null_mut};

const ORACLE: &str = include_str!("edge-oracle.txt");
const TRIALS: usize = 20_000;
const VEHICLES: usize = 16;
/// `MP_RAILWAY` in the tile type bits.
const RAILWAY: u8 = crate::tile_type::TileType::MP_RAILWAY.to_underlying() << 4;
const MAP_LOG_X: u32 = 8;
const MAP_SIZE: usize = 1 << (2 * MAP_LOG_X);

/// The compared fields of one vehicle, in the probe's order: track, direction, x, y, z,
/// tile, `gv_flags` and `vehstatus`.
type Fields = [u32; 8];

/// One trial's inputs.
struct Trial {
    count: usize,
    model: u8,
    curve_speed: u8,
    before: [Fields; VEHICLES],
    lengths: [u16; VEHICLES],
    tilts: [bool; VEHICLES],
    curve_mods: [i16; VEHICLES],
    l: usize,
    r: usize,
}

/// The probe's generator.
struct Draws(u32);
impl Draws {
    fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        self.0
    }
    /// One trial, with the draws in the probe's order; `l` and `r` follow the curve check.
    fn trial(&mut self, trial: usize) -> Trial {
        let count = 1 + (self.next() % 16) as usize;
        let model = (trial % 2) as u8;
        let curve_speed = self.next() as u8;
        let mut t = Trial {
            count,
            model,
            curve_speed,
            before: [[0; 8]; VEHICLES],
            lengths: [0; VEHICLES],
            tilts: [false; VEHICLES],
            curve_mods: [0; VEHICLES],
            l: 0,
            r: 0,
        };
        for i in 0..VEHICLES {
            let direction = self.next() % 8;
            t.lengths[i] = (1 + self.next() % 8) as u16;
            t.tilts[i] = self.next() & 1 != 0;
            t.curve_mods[i] = self.next() as i16;
            let track = 1_u32 << (self.next() % 8);
            let flags = u32::from(self.next() as u16);
            let status = u32::from(self.next() as u8);
            let x = self.next() % 4000;
            let y = self.next() % 4000;
            let z = self.next() % 256;
            let tile = self.next() % 65536;
            t.before[i] = [track, direction, x, y, z, tile, flags, status];
        }
        t
    }
}

/// The probe's world: the recorded events, the live inputs of its leaves and the map.
struct World {
    records: [*mut VehicleRecord; VEHICLES],
    /// Whether each vehicle was in the tile index at the last observation.
    indexed: [bool; VEHICLES],
    /// `(kind, vehicle)`: 1 `UpdatePosition`, 2 `UpdateViewport`, 3 `VehicleEnterTile`.
    events: Vec<(u8, usize)>,
    curve_speed: u8,
    base: *mut BaseTileLayout,
    /// The original's entry tiles for this trial, and the next one the candidate uses.
    entries: Vec<TileIndex>,
    next_entry: usize,
    /// [`entry_counts`] at the last observation.
    counts: [u64; 3],
}
/// Process-wide, as the probe's globals are; the test holds `GLOBAL_LOCK`.
static WORLD: GameState<World> = GameState::new(World {
    records: [null_mut(); VEHICLES],
    indexed: [false; VEHICLES],
    events: Vec::new(),
    curve_speed: 0,
    base: null_mut(),
    entries: Vec::new(),
    next_entry: 0,
    counts: [0; 3],
});
/// `_settings_game.vehicle.train_acceleration_model`, read through the settings catalog.
static MODEL: GameState<u8> = GameState::new(0);
/// No production entry is called while the world is borrowed.
#[allow(
    unsafe_code,
    reason = "borrows the process-wide world under the test lock"
)]
fn with<R>(f: impl FnOnce(&mut World) -> R) -> R {
    // SAFETY: Serialized by the test lock; the borrow ends with `f`.
    f(unsafe { &mut *WORLD.get() })
}

fn index(v: *const VehicleRecord) -> usize {
    with(|w| w.records.iter().position(|&r| ptr::eq(r, v))).expect("a fixture vehicle")
}
/// Record `UpdatePosition` for each vehicle that entered the tile index since the last
/// observation. Every trial starts with all vehicles outside the index, and the original
/// updates a swapped vehicle's position once, between its tile entry and its viewport update,
/// so each insertion is seen at the viewport callback or the return that follows it.
fn observe_positions(w: &mut World) {
    for i in 0..VEHICLES {
        let indexed = !VehicleRef::of(w.records[i]).hash_tile_current().is_null();
        if indexed && !w.indexed[i] {
            w.events.push((1, i));
        }
        w.indexed[i] = indexed;
    }
}
#[allow(unsafe_code, reason = "stores a tile type to the fixture's map")]
fn set_kind(tile: TileIndex, kind: u8) {
    with(|w| {
        // SAFETY: The map allocation holds MAP_SIZE tiles; one field-sized store.
        unsafe { (&raw mut (*w.base.add(tile.base() as usize)).r#type).write(kind) };
    });
}

/// `GetRailTypeInfo`: any rail type resolves to one stand-in record.
extern "C" fn rail_type_info(_: crate::rail_type::RailType) -> *const crate::rail::RailTypeInfo {
    std::ptr::NonNull::dangling().as_ptr()
}
extern "C" fn curve_speed(_: *const crate::rail::RailTypeInfo) -> u8 {
    with(|w| w.curve_speed)
}
extern "C" fn viewport(v: VehicleRef, force_update: bool, update_delta: bool) {
    assert!(force_update && update_delta, "UpdateViewport(true, true)");
    let i = index(v.0.as_ptr());
    let (entered, next) = with(|w| {
        let entered = observe_entry(w, i);
        w.events.push((2, i));
        entered
    });
    if let Some(tile) = entered {
        set_kind(tile, 0);
    }
    if let Some(tile) = next {
        set_kind(tile, RAILWAY);
    }
}
/// Record the tile entries and the position update of vehicle `i` since the last observation,
/// in their order: `VehicleEnter_Track`'s witnesses count its entries, and those that found
/// the vehicle in the tile index, which `UpdatePosition` puts it in. The third witness
/// identifies the vehicle that entered: the only rail tile is the expected one, so an entry
/// by a vehicle on its tile, where `i` is too, is `i`'s. Returns the rail tile entered and the
/// next one, or `None` twice where the vehicle entered none.
fn observe_entry(w: &mut World, i: usize) -> (Option<TileIndex>, Option<TileIndex>) {
    let counts = entry_counts();
    let [entries, indexed, on_tile] = [0, 1, 2].map(|c| counts[c] - w.counts[c]);
    w.counts = counts;
    if indexed != 0 {
        observe_positions(w);
    }
    for _ in 0..entries {
        w.events.push((3, i));
    }
    observe_positions(w);
    if entries == 0 {
        return (None, None);
    }
    let entered = w.entries.get(w.next_entry).copied();
    assert_eq!(on_tile, entries, "a vehicle entered another vehicle's tile");
    assert_eq!(
        Some(VehicleRef::of(w.records[i]).tile()),
        entered,
        "the entry was another vehicle's"
    );
    w.next_entry += 1;
    (entered, w.entries.get(w.next_entry).copied())
}
/// The counts of rail tile entries, of those by a vehicle in the tile index and of those by a
/// vehicle on the tile.
fn entry_counts() -> [u64; 3] {
    [
        witness::MOVE_RAIL_ENTER,
        witness::MOVE_RAIL_ENTER_INDEXED,
        witness::MOVE_RAIL_ENTER_ON_TILE,
    ]
    .map(|counter| witness::openttd_rust_witness_count(counter))
}
/// The 16 vehicle records and the service tables.
struct Fixture {
    records: [*mut VehicleRecord; VEHICLES],
    base: *mut [BaseTileLayout],
    extended: *mut [ExtendedTileLayout],
    vehicle: *mut VehicleServices,
    leaves: *mut Leaves,
    shared: *mut Services,
    movement: *mut MovementServices,
    settings: *mut SettingAddresses,
}
impl Fixture {
    #[allow(unsafe_code, reason = "links the fixture's movement and shared tables")]
    fn new() -> Self {
        let records =
            std::array::from_fn(|_| VehicleRecord::new(null_mut(), VehicleType::VEH_TRAIN));
        let base: Box<[BaseTileLayout]> = (0..MAP_SIZE)
            .map(|_| BaseTileLayout {
                r#type: 0,
                height: 0,
                m2: 0,
                m1: 0,
                m3: 0,
                m4: 0,
                m5: 0,
            })
            .collect();
        let extended: Box<[ExtendedTileLayout]> = (0..MAP_SIZE)
            .map(|_| ExtendedTileLayout {
                m6: 0,
                m7: 0,
                m8: 0,
            })
            .collect();
        let (base, extended) = (Box::into_raw(base), Box::into_raw(extended));
        crate::map_func::fixture::set(
            TileTypeAllocation {
                base: base.cast::<BaseTileLayout>(),
                extended: extended.cast::<ExtendedTileLayout>(),
                count: MAP_SIZE as u32,
                assertions: true,
            },
            MAP_LOG_X,
        );
        let vehicle = Box::into_raw(Box::new(VEHICLE));
        let physics = Box::leak(Box::new(crate::ground_vehicle::Services {
            viewport,
            ..crate::test_tables::GROUND_VEHICLE
        }));
        let leaves = Box::into_raw(Box::new(Leaves {
            physics,
            vehicle,
            ..TRAIN_LEAVES
        }));
        let settings = Box::into_raw(Box::new(SettingAddresses {
            train_acceleration_model: MODEL.get().cast_const(),
            ..SettingAddresses::NULL
        }));
        let movement = Box::into_raw(Box::new(MOVEMENT));
        let shared = Box::into_raw(Box::new(Services {
            movement,
            map: crate::map_func::fixture::statics(),
            settings,
            rail_type_curve_speed: curve_speed,
            rail_type_info,
            ..SHARED
        }));
        // SAFETY: Both tables were just allocated and nothing else refers to them yet.
        unsafe { (*movement).shared = shared };
        with(|w| {
            w.records = records;
            w.base = base.cast::<BaseTileLayout>();
        });
        Self {
            records,
            base,
            extended,
            vehicle,
            leaves,
            shared,
            movement,
            settings,
        }
    }

    /// Write the trial's vehicles into the records, linked as the probe's `Sync` links them.
    #[allow(
        unsafe_code,
        reason = "writes the trial's vehicles into the fixture's records"
    )]
    fn sync(&self, t: &Trial) {
        for i in 0..VEHICLES {
            let [track, direction, x_pos, y_pos, z_pos, tile, flags, status] = t.before[i];
            // SAFETY: The fixture owns these allocations; no reference to them is live.
            unsafe {
                let v = &mut *self.records[i];
                v.next = if i + 1 < t.count {
                    self.records[i + 1]
                } else {
                    null_mut()
                };
                v.first = self.records[0];
                v.tile = TileIndex::from_base(tile);
                v.x_pos = x_pos as i32;
                v.y_pos = y_pos as i32;
                v.z_pos = z_pos as i32;
                v.direction = crate::direction_type::Direction::from_underlying(direction as u8);
                v.vehstatus = crate::vehicle_base::VehStates::from_base(status as u8);
                // Every second vehicle is a wagon.
                v.subtype =
                    ((i % 2) << GroundVehicleSubtypeFlags::GVSF_WAGON.to_underlying()) as u8;
                let ground = &mut *v.ground;
                ground.cache.cached_veh_length = t.lengths[i] as u8;
                ground.flags = flags as u16;
                let state = &mut *v.train;
                state.track = TrackBits::from_underlying(track as u8);
                state.cached_tilt = t.tilts[i];
                state.cached_curve_speed_mod = t.curve_mods[i];
            }
        }
    }

    /// The candidate's fields of every vehicle after the call.
    #[allow(unsafe_code, reason = "reads the fixture's records")]
    fn fields(&self) -> [Fields; VEHICLES] {
        std::array::from_fn(|i| {
            // SAFETY: The fixture owns these allocations; no reference to them is live.
            unsafe {
                let v = &*self.records[i];
                [
                    u32::from((*v.train).track.to_underlying()),
                    u32::from(v.direction.to_underlying()),
                    v.x_pos as u32,
                    v.y_pos as u32,
                    v.z_pos as u32,
                    v.tile.base(),
                    u32::from((*v.ground).flags),
                    u32::from(v.vehstatus.base()),
                ]
            }
        })
    }

    fn head(&self) -> Handle {
        Handle::from_record(self.records[0])
    }
}
impl Drop for Fixture {
    #[allow(unsafe_code, reason = "releases the fixture's allocations")]
    fn drop(&mut self) {
        with(|w| {
            w.records = [null_mut(); VEHICLES];
            w.base = null_mut();
        });
        // SAFETY: Each allocation was made by `Fixture::new` and is released once; the
        // vehicles left the tile index after the last trial.
        unsafe {
            for record in self.records {
                VehicleRecord::delete(record);
            }
            drop(Box::from_raw(self.base));
            drop(Box::from_raw(self.extended));
            drop(Box::from_raw(self.vehicle));
            drop(Box::from_raw(self.leaves));
            drop(Box::from_raw(self.shared));
            drop(Box::from_raw(self.movement));
            drop(Box::from_raw(self.settings));
        }
    }
}

/// The original's entry tiles in order, decoded from the expected swap line: the tile of
/// the vehicle at `l` (side 0) or `r` (side 1) after the swap, its XOR difference applied
/// to the other index's tile before it.
fn expected_entries(line: &str, t: &Trial) -> Vec<TileIndex> {
    let tokens: Vec<&str> = line.split(' ').collect();
    let tile = |side: usize| {
        let stored: u32 = tokens[2 + side * 8 + 5].parse().expect("oracle tile field");
        let other = if side == 0 { t.r } else { t.l };
        TileIndex::from_base(stored ^ t.before[other][5])
    };
    tokens[0]
        .as_bytes()
        .chunks(2)
        .filter(|pair| pair[0] == b'3')
        .map(|pair| tile(usize::from(pair[1] - b'0')))
        .collect()
}

/// The swap line in the oracle's format.
fn swap_line(events: &[(u8, usize)], after: &[Fields; VEHICLES], t: &Trial) -> String {
    let mut line = String::new();
    for &(kind, i) in events {
        // The original sent each callback to the vehicle at `l` (side 0) or `r` (side 1);
        // a callback to any other vehicle is written with its index, which no stored line holds.
        if i == t.l {
            let _ = write!(line, "{kind}0");
        } else if i == t.r {
            let _ = write!(line, "{kind}1");
        } else {
            let _ = write!(line, "{kind}v{i}");
        }
    }
    let others = (0..VEHICLES)
        .filter(|&i| i != t.l && i != t.r && after[i] != t.before[i])
        .count();
    let _ = write!(line, " {others}");
    for (side, other) in [(t.l, t.r), (t.r, t.l)] {
        for (f, value) in after[side].iter().enumerate() {
            let reference = if f < 6 {
                t.before[other][f]
            } else {
                t.before[side][f]
            };
            let _ = write!(line, " {}", value ^ reference);
        }
        if t.l == t.r {
            break;
        }
    }
    line
}

/// `(inputs, output)` of each trial, in trial order.
type Cases = Vec<(String, String)>;

/// Run every trial in order: the curve limits and the swap lines.
#[allow(
    unsafe_code,
    reason = "writes the process-wide model setting and runs the entries over the fixture"
)]
fn run() -> (Cases, Cases) {
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let sections = oracle::parse(ORACLE);
    let swaps = &sections["swap"];
    assert_eq!(swaps.len(), TRIALS, "the oracle holds every swap trial");
    let fixture = Fixture::new();
    witness::openttd_rust_witness_enable();
    let mut draws = Draws(130);
    let (mut curves, mut lines) = (Vec::new(), Vec::new());
    for trial in 0..TRIALS {
        let mut t = draws.trial(trial);
        // SAFETY: Serialized by the test lock; nothing reads the setting during the store.
        unsafe { MODEL.get().write(t.model) };
        with(|w| w.curve_speed = t.curve_speed);
        fixture.sync(&t);
        let inputs = format!("trial {trial} count {} model {}", t.count, t.model);
        // SAFETY: The fixture's tables and records are live for the call.
        let limit =
            unsafe { get_curve_speed_limit(&*fixture.leaves, &*fixture.shared, fixture.head()) };
        curves.push((inputs.clone(), limit.to_string()));

        t.l = (draws.next() as usize) % t.count;
        t.r = (draws.next() as usize) % t.count;
        let entries = expected_entries(swaps.case(trial).expect("swap case"), &t);
        if let Some(&first) = entries.first() {
            set_kind(first, RAILWAY);
        }
        with(|w| {
            w.events.clear();
            w.indexed = [false; VEHICLES];
            w.entries.clone_from(&entries);
            w.next_entry = 0;
            w.counts = entry_counts();
        });
        // SAFETY: The fixture's tables and records are live for the call.
        unsafe {
            openttd_rust_train_reverse_swap(
                fixture.head(),
                t.l as i32,
                t.r as i32,
                fixture.leaves,
                fixture.shared,
            );
        }
        for &tile in &entries {
            set_kind(tile, 0);
        }
        let events = with(|w| {
            observe_positions(w);
            std::mem::take(&mut w.events)
        });
        let line = swap_line(&events, &fixture.fields(), &t);
        lines.push((format!("{inputs} l {} r {}", t.l, t.r), line));
        for &record in &fixture.records {
            update_vehicle_tile_hash(VehicleRef::of(record), std::ptr::null_mut());
        }
    }
    with(|w| w.events.clear());
    (curves, lines)
}

/// 20,000 curve limits equal the original's, under both acceleration models.
#[test]
fn curve_limits_match_original() {
    let sections = oracle::parse(ORACLE);
    let (curves, _) = run();
    // The oracle stores the even trials first, then the odd ones.
    let ordered = curves
        .iter()
        .step_by(2)
        .chain(curves.iter().skip(1).step_by(2))
        .cloned();
    assert_eq!(oracle::check(&sections, "curve", ordered), TRIALS);
}

/// For 20,000 reversals, the event order, the state of all 16 vehicles and the entry tiles
/// equal the original's, and no other service is called.
#[test]
fn reversals_match_original() {
    let sections = oracle::parse(ORACLE);
    let (_, lines) = run();
    assert_eq!(oracle::check(&sections, "swap", lines), TRIALS);
}
