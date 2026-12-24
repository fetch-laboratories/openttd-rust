/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Rail signal-block traversal and process-wide fixed work sets (`src/signal.cpp`).
//!
//! Process-wide `STATE: GameState<State>` owns the three fixed-capacity `SmallSet` work sets
//! mirroring `signal.cpp` file statics — `tbuset` (`_tbuset`, `SIG_TBU_SIZE = 64`, `Trackdir`),
//! `tbdset` (`_tbdset`, `SIG_TBD_SIZE = 256`, `DiagDirection`), and `globset` (`_globset`,
//! `SIG_GLOB_SIZE = 128`, `DiagDirection`, flushed at `SIG_GLOB_UPDATE = 64`) — plus
//! `last_owner: Owner` (`_last_owner`). Core types include `SetDir`, `SSdata`, `SigFlag` and
//! `SigFlags`, `SignalServices`, `Context`, `Snapshot`, `SignalItem`, and `SetTrace`, backing
//! `update_signals_in_buffer`, `add_track_to_signal_buffer`, `add_side_to_signal_buffer`,
//! `update_signals_on_segment`, and `set_signals_on_both_dir`.
//!
//! `SignalServices` supplies the native assertion policy (`assertions`), and `Signals<'_>` pairs
//! `Services`, `RailMapServices`, `SignalServices`, and an entry-local
//! `OnceCell<crate::map_func::World<'_>>`. The `extern "C"` exports are
//! `openttd_rust_signal_flush`, `openttd_rust_signal_add_track`, `openttd_rust_signal_add_side`,
//! `openttd_rust_signal_segment`, `openttd_rust_signal_both`, `openttd_rust_signal_inspect`, and
//! `openttd_rust_signal_workset_probe`. Canonical rail map storage (accessed via `World` and
//! `RailMapServices`), train occupancy/command callbacks, and tile dirtying stay native.
//!
//! `STATE` is accessed only through `access(...)` under the game-state mutex. Occupancy queries
//! and tile dirtying callbacks can reenter signal updates, so every work-set borrow ends before
//! any callback, debug log, or `witness::SIGNAL_*_OVERFLOW` hit.
#![allow(unsafe_code, clippy::cast_possible_truncation, clippy::collapsible_if)]
use crate::bitmath_func::{find_first_bit, has_at_most_one_bit};
use crate::company_type::{CompanyID, Owner};
use crate::debug::debug;
use crate::direction_func::{diag_dir_to_axis, is_valid_diag_direction, reverse_diag_dir};
use crate::direction_type::DiagDirection;
use crate::game_state::GameState;
use crate::map_type::TileIndexDiff;
use crate::rail_map::is_pbs_signal;
use crate::services::{RailMapServices, Services};
use crate::services_assert::native_assert;
use crate::signal_func::SigSegState;
use crate::signal_type::{SignalState, SignalType};
use crate::tile_type::{TileIndex, TileType};
use crate::track_func::{
    reverse_trackdir, track_bits_to_track, track_status_to_track_bits, track_to_track_bits,
    trackdir_to_exitdir, trackdir_to_track,
};
use crate::track_type::{Track, TrackBits, Trackdir, TrackdirBits};
use crate::transport_type::TransportType;
use crate::vehicle::VehicleRef;
use crate::vehicle_type::VehicleType;
use std::{cell::OnceCell, ffi::c_uint};

/* These are the maximums used for updating signal blocks. */
const SIG_TBU_SIZE: usize = 64; // number of signals entering to block
const SIG_TBD_SIZE: usize = 256; // number of intersections - open nodes in current block
const SIG_GLOB_SIZE: usize = 128; // number of open blocks (block can be opened more times until detected)
const SIG_GLOB_UPDATE: usize = 64; // how many items need to be in _globset to force update

const _: () = assert!(SIG_GLOB_UPDATE <= SIG_GLOB_SIZE);

/// Incidating trackbits with given enterdir.
const ENTERDIR_TO_TRACKBITS: [TrackBits; DiagDirection::DIAGDIR_END.to_underlying() as usize] = [
    TrackBits::TRACK_BIT_3WAY_NE,
    TrackBits::TRACK_BIT_3WAY_SE,
    TrackBits::TRACK_BIT_3WAY_SW,
    TrackBits::TRACK_BIT_3WAY_NW,
];

/// Incidating trackdirbits with given enterdir.
const ENTERDIR_TO_TRACKDIRBITS: [TrackdirBits;
    DiagDirection::DIAGDIR_END.to_underlying() as usize] = [
    TrackdirBits::TRACKDIR_BIT_X_SW
        .union(TrackdirBits::TRACKDIR_BIT_UPPER_W)
        .union(TrackdirBits::TRACKDIR_BIT_RIGHT_S),
    TrackdirBits::TRACKDIR_BIT_Y_NW
        .union(TrackdirBits::TRACKDIR_BIT_LOWER_W)
        .union(TrackdirBits::TRACKDIR_BIT_RIGHT_N),
    TrackdirBits::TRACKDIR_BIT_X_NE
        .union(TrackdirBits::TRACKDIR_BIT_LOWER_E)
        .union(TrackdirBits::TRACKDIR_BIT_LEFT_N),
    TrackdirBits::TRACKDIR_BIT_Y_SE
        .union(TrackdirBits::TRACKDIR_BIT_UPPER_E)
        .union(TrackdirBits::TRACKDIR_BIT_LEFT_S),
];

/// The `Tdir` of a `SmallSet`: `Trackdir` or `DiagDirection`. Its base integer crosses only
/// the diagnostic boundary.
trait SetDir: Copy + PartialEq {
    /// The base integer of the direction.
    fn base(self) -> u8;
    /// The direction with this base integer.
    fn from_base(value: u8) -> Self;
}
impl SetDir for Trackdir {
    fn base(self) -> u8 {
        self.to_underlying()
    }
    fn from_base(value: u8) -> Self {
        Self::from_underlying(value)
    }
}
impl SetDir for DiagDirection {
    fn base(self) -> u8 {
        self.to_underlying()
    }
    fn from_base(value: u8) -> Self {
        Self::from_underlying(value)
    }
}

/// Element of set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SSdata<Tdir> {
    tile: TileIndex,
    dir: Tdir,
}

/// Set containing 'items' items of 'tile and Tdir'.
/// No tree structure is used because it would cause slowdowns in most usual cases.
struct SmallSet<Tdir, const ITEMS: usize> {
    n: usize,           // actual number of units
    overflowed: bool,   // did we try to overflow the set?
    name: &'static str, // name, used for debugging purposes...
    /// Branch witness hit when an add to the process-wide set fails.
    full_witness: usize,
    data: [SSdata<Tdir>; ITEMS],
}

impl<Tdir: SetDir, const ITEMS: usize> SmallSet<Tdir, ITEMS> {
    /// Constructor - just set default values and 'name'. `dir` fills the unused elements.
    const fn new(name: &'static str, full_witness: usize, dir: Tdir) -> Self {
        Self {
            n: 0,
            overflowed: false,
            name,
            full_witness,
            data: [SSdata {
                tile: TileIndex::from_base(0),
                dir,
            }; ITEMS],
        }
    }

    /// Reset variables to default values.
    fn reset(&mut self) {
        self.n = 0;
        self.overflowed = false;
    }

    /// Returns value of 'overflowed': did we try to overflow the set?
    fn overflowed(&self) -> bool {
        self.overflowed
    }

    /// Checks for empty set: is the set empty?
    fn is_empty(&self) -> bool {
        self.n == 0
    }

    /// Checks for full set: is the set full?
    fn is_full(&self) -> bool {
        self.n == ITEMS
    }

    /// Reads the number of items: current number of items.
    fn items(&self) -> usize {
        self.n
    }

    /// Tries to remove first instance of given tile and dir.
    /// Returns whether the element was found and removed.
    fn remove(&mut self, tile: TileIndex, dir: Tdir) -> bool {
        for i in 0..self.n {
            if self.data[i].tile == tile && self.data[i].dir == dir {
                self.n -= 1;
                self.data[i] = self.data[self.n];
                return true;
            }
        }

        false
    }

    /// Tries to find given tile and dir in the set.
    /// Returns true iff the tile & dir element was found.
    fn is_in(&self, tile: TileIndex, dir: Tdir) -> bool {
        for i in 0..self.n {
            if self.data[i].tile == tile && self.data[i].dir == dir {
                return true;
            }
        }

        false
    }

    /// Adds tile & dir into the set, checks for full set.
    /// Sets the 'overflowed' flag if the set was full.
    /// Returns true iff the item could be added (set wasn't full). On a full set the caller
    /// issues [`Self::debug_full`] once its work-set borrow has ended.
    fn add(&mut self, tile: TileIndex, dir: Tdir) -> bool {
        if self.is_full() {
            self.overflowed = true;
            return false; // set is full
        }

        self.data[self.n].tile = tile;
        self.data[self.n].dir = dir;
        self.n += 1;

        true
    }

    /// The `Debug` message of `Add` on a full set named `name`.
    fn debug_full(name: &str) {
        debug!(
            misc,
            0, "SignalSegment too complex. Set {} is full (maximum {})", name, ITEMS
        );
    }

    /// Reads the last added element into the set.
    /// Returns `None` iff the set was empty.
    fn get(&mut self) -> Option<SSdata<Tdir>> {
        if self.n == 0 {
            return None;
        }

        self.n -= 1;
        Some(self.data[self.n])
    }
}

/// The work sets and owner of `signal.cpp`'s file statics.
struct State {
    /// `_tbuset`: set of signals that will be updated.
    tbuset: SmallSet<Trackdir, SIG_TBU_SIZE>,
    /// `_tbdset`: set of open nodes in current signal block.
    tbdset: SmallSet<DiagDirection, SIG_TBD_SIZE>,
    /// `_globset`: set of places to be updated in following runs.
    globset: SmallSet<DiagDirection, SIG_GLOB_SIZE>,
    /// `_last_owner`: last owner whose track was put into _globset.
    last_owner: Owner,
}
static STATE: GameState<State> = GameState::new(State {
    tbuset: SmallSet::new(
        "_tbuset",
        crate::witness::SIGNAL_TBU_OVERFLOW,
        Trackdir::INVALID_TRACKDIR,
    ),
    tbdset: SmallSet::new(
        "_tbdset",
        crate::witness::SIGNAL_TBD_OVERFLOW,
        DiagDirection::INVALID_DIAGDIR,
    ),
    globset: SmallSet::new(
        "_globset",
        crate::witness::SIGNAL_GLOBAL_OVERFLOW,
        DiagDirection::INVALID_DIAGDIR,
    ),
    last_owner: Owner::INVALID_OWNER,
});
fn access<T>(f: impl FnOnce(&mut State) -> T) -> T {
    // SAFETY: caller holds the native game-state mutex; closure never reenters.
    unsafe { f(&mut *STATE.get()) }
}
/// `SmallSet::Add` on a process-wide set, with its full-set `Debug` after the borrow ends.
fn add_to_set<Tdir: SetDir, const ITEMS: usize>(
    set: impl FnOnce(&mut State) -> &mut SmallSet<Tdir, ITEMS>,
    tile: TileIndex,
    dir: Tdir,
) -> bool {
    let (added, name, full_witness) = access(|s| {
        let set = set(s);
        (set.add(tile, dir), set.name, set.full_witness)
    });
    if !added {
        SmallSet::<Tdir, ITEMS>::debug_full(name);
        crate::witness::hit(full_witness);
    }
    added
}

/// Current signal block state flags.
#[repr(transparent)]
#[derive(Clone, Copy)]
struct SigFlag(u8);
#[allow(
    non_upper_case_globals,
    reason = "the enumerators of `enum class SigFlag` (signal.cpp)"
)]
impl SigFlag {
    /// Train found in segment.
    const Train: Self = Self(0);
    /// Exitsignal found.
    const Exit: Self = Self(1);
    /// Two or more exits found.
    const MultiExit: Self = Self(2);
    /// Green exitsignal found.
    const Green: Self = Self(3);
    /// Two or more green exits found.
    const MultiGreen: Self = Self(4);
    /// Some of buffers was full, do not continue.
    const Full: Self = Self(5);
    /// PBS signal found.
    const Pbs: Self = Self(6);
    /// Track merge/split found.
    const Split: Self = Self(7);
    /// Signal entering the block found.
    const Enter: Self = Self(8);
    /// Two or more signals entering the block found.
    const MultiEnter: Self = Self(9);
}
/// Original `EnumBitSet<SigFlag, uint16_t>`, including unnamed bits.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq)]
struct SigFlags(u16);
impl SigFlags {
    const NONE: Self = Self(0);
    const FULL: Self = Self::from_flag(SigFlag::Full);
    const SPLIT: Self = Self::from_flag(SigFlag::Split);
    const MULTI_ENTER: Self = Self::from_flag(SigFlag::MultiEnter);

    /// The set holding one element.
    const fn from_flag(flag: SigFlag) -> Self {
        Self(crate::base_bitset_type::set_u16(0, flag.0))
    }
    /// `EnumBitSet::Test`.
    const fn test(self, flag: SigFlag) -> bool {
        crate::base_bitset_type::test(self.0 as u64, flag.0)
    }
    /// `EnumBitSet::Set`.
    fn set(&mut self, flag: SigFlag) {
        self.0 = crate::base_bitset_type::set_u16(self.0, flag.0);
    }
    /// `EnumBitSet::Any`.
    const fn any(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }
}
crate::base_bitset_type::impl_bitset_ops!(SigFlags);

/// Spatial occupancy and the original assertion policy.
#[repr(C)]
pub struct SignalServices {
    /// Native assertion build policy, independent of Cargo optimization.
    pub assertions: bool,
}

/// One entry's service tables and its map view.
struct Signals<'a> {
    shared: &'a Services,
    rail: &'a RailMapServices,
    native: &'a SignalServices,
    /// The entry's map view, created at its first map read.
    map: OnceCell<crate::map_func::World<'a>>,
}
macro_rules! read {
    ($w:expr, $group:ident, $field:ident $(, $arg:expr)*) => {
        crate::witness::counted!(before SIGNAL_SERVICES, SIGNAL_BYTES, ($w.$group.$field)($($arg),*))
    };
}
impl<'a> Signals<'a> {
    /// The entry's map view. Queue-only entries read no map and never create it.
    fn map(&self) -> &crate::map_func::World<'a> {
        self.map
            .get_or_init(|| crate::map_func::World::new(self.shared))
    }
    /// `TileOffsByDiagDir`.
    fn tile_offs_by_diag_dir(&self, dir: DiagDirection) -> TileIndexDiff {
        self.map().dimensions.tile_offs_by_diag_dir(dir)
    }
    /// `if (!flags.Test(SigFlag::Train) && HasVehicleOnTile(tile, IsTrainAndNotInDepot)) flags.Set(SigFlag::Train);`
    fn train_on_tile(&self, tile: TileIndex, flags: &mut SigFlags) {
        if !flags.test(SigFlag::Train)
            && crate::vehicle_func::has_vehicle_on_tile(
                self.shared.map(),
                tile,
                is_train_and_not_in_depot,
            )
        {
            flags.set(SigFlag::Train);
            crate::witness::hit(crate::witness::SIGNAL_TRAIN);
        }
    }

    /// Perform some operations before adding data into Todo set.
    /// The new and reverse direction is removed from _globset, because we are sure
    /// it doesn't need to be checked again.
    /// Also, remove reverse direction from _tbdset.
    /// This is the 'core' part so the graph searching won't enter any tile twice.
    ///
    /// `t1` and `d1` are the tile and side we are entering, `t2` and `d2` the tile and side
    /// we are leaving. Returns false iff reverse direction was in Todo set.
    fn check_add_to_todo_set(
        &self,
        t1: TileIndex,
        d1: DiagDirection,
        t2: TileIndex,
        d2: DiagDirection,
    ) -> bool {
        access(|s| {
            s.globset.remove(t1, d1); // it can be in Global but not in Todo
            s.globset.remove(t2, d2); // remove in all cases
        });

        native_assert!(self.native.assertions => access(|s| !s.tbdset.is_in(t1, d1))); // it really shouldn't be there already

        access(|s| !s.tbdset.remove(t2, d2))
    }

    /// Perform some operations before adding data into Todo set.
    /// The new and reverse direction is removed from Global set, because we are sure
    /// it doesn't need to be checked again.
    /// Also, remove reverse direction from Todo set.
    /// This is the 'core' part so the graph searching won't enter any tile twice.
    ///
    /// `t1` and `d1` are the tile and side we are entering, `t2` and `d2` the tile and side
    /// we are leaving. Returns false iff the Todo buffer would be overrun.
    fn maybe_add_to_todo_set(
        &self,
        t1: TileIndex,
        d1: DiagDirection,
        t2: TileIndex,
        d2: DiagDirection,
    ) -> bool {
        if !self.check_add_to_todo_set(t1, d1, t2, d2) {
            return true;
        }

        add_to_set(|s| &mut s.tbdset, t1, d1)
    }

    /// Search signal block of the `owner` whose signals we are updating.
    #[allow(clippy::too_many_lines)]
    fn explore_segment(&self, owner: Owner) -> SigFlags {
        let mut flags = SigFlags::NONE;

        while let Some(SSdata {
            mut tile,
            dir: mut enterdir,
        }) = access(|s| s.tbdset.get())
        {
            crate::witness::hit(crate::witness::SIGNAL_TILES);
            let oldtile = tile; // tile we are leaving
            let mut exitdir = if enterdir == DiagDirection::INVALID_DIAGDIR {
                DiagDirection::INVALID_DIAGDIR
            } else {
                reverse_diag_dir(enterdir)
            }; // expected new exit direction (for straight line)

            let map = self.map();
            match map.kind(tile) {
                TileType::MP_RAILWAY => {
                    if map.owner(tile) != owner {
                        crate::witness::hit(crate::witness::SIGNAL_OWNER_BARRIER);
                        continue; // do not propagate signals on others' tiles (remove for tracksharing)
                    }

                    if map.is_rail_depot(tile) {
                        if enterdir == DiagDirection::INVALID_DIAGDIR {
                            // from 'inside' - train just entered or left the depot
                            crate::witness::hit(crate::witness::SIGNAL_DEPOT);
                            self.train_on_tile(tile, &mut flags);
                            exitdir = map.get_rail_depot_direction(tile);
                            tile += self.tile_offs_by_diag_dir(exitdir);
                            enterdir = reverse_diag_dir(exitdir);
                        } else if enterdir == map.get_rail_depot_direction(tile) {
                            // entered a depot
                            self.train_on_tile(tile, &mut flags);
                            continue;
                        } else {
                            continue;
                        }
                    } else {
                        native_assert!(self.native.assertions => is_valid_diag_direction(enterdir));
                        let mut tracks = map.get_track_bits(tile); // trackbits of tile
                        let tracks_masked =
                            tracks & ENTERDIR_TO_TRACKBITS[usize::from(enterdir.to_underlying())]; // only incidating trackbits

                        if tracks == TrackBits::TRACK_BIT_HORZ
                            || tracks == TrackBits::TRACK_BIT_VERT
                        {
                            // there is exactly one incidating track, no need to check
                            tracks = tracks_masked;
                            // If no train detected yet, and there is not no train -> there is a train -> set the flag
                            if !flags.test(SigFlag::Train)
                                && crate::vehicle::occupancy::ensure_no_train_on_track_bits(
                                    self.shared.map(),
                                    tile,
                                    tracks,
                                )
                                .is_some()
                            {
                                flags.set(SigFlag::Train);
                                crate::witness::hit(crate::witness::SIGNAL_TRAIN);
                            }
                        } else {
                            if tracks_masked == TrackBits::TRACK_BIT_NONE {
                                continue; // no incidating track
                            }
                            self.train_on_tile(tile, &mut flags);
                        }

                        // Is this a track merge or split?
                        if !has_at_most_one_bit(u64::from(tracks.to_underlying())) {
                            flags.set(SigFlag::Split);
                            crate::witness::hit(crate::witness::SIGNAL_SPLIT);
                        }

                        if map.has_signals(tile) {
                            // there is exactly one track - not zero, because there is exit from this tile
                            let track = track_bits_to_track(tracks_masked); // mask TRACK_BIT_X and Y too
                            if map.has_signal_on_track(tile, track) {
                                // now check whole track, not trackdir
                                let sig = map.get_signal_type(tile, track);
                                let trackdir =
                                    Trackdir::from_underlying(find_first_bit(u64::from(
                                        (u32::from(tracks.to_underlying()) * 0x101)
                                            & u32::from(
                                                ENTERDIR_TO_TRACKDIRBITS
                                                    [usize::from(enterdir.to_underlying())]
                                                .to_underlying(),
                                            ),
                                    )));
                                let reversedir = reverse_trackdir(trackdir);
                                // add (tile, reversetrackdir) to 'to-be-updated' set when there is
                                // ANY conventional signal in REVERSE direction
                                // (if it is a presignal EXIT and it changes, it will be added to 'to-be-done' set later)
                                if map.has_signal_on_trackdir(tile, reversedir) {
                                    if is_pbs_signal(sig) {
                                        flags.set(SigFlag::Pbs);
                                        crate::witness::hit(crate::witness::SIGNAL_PBS);
                                    }
                                    if flags.test(SigFlag::Enter) {
                                        flags.set(SigFlag::MultiEnter);
                                        crate::witness::hit(crate::witness::SIGNAL_MULTI_ENTER);
                                    }
                                    flags.set(SigFlag::Enter);

                                    if !add_to_set(|s| &mut s.tbuset, tile, reversedir) {
                                        return flags | SigFlags::FULL;
                                    }
                                }
                                if map.has_signal_on_trackdir(tile, trackdir)
                                    && !map.is_oneway_signal(tile, track)
                                {
                                    flags.set(SigFlag::Pbs);
                                }

                                // if it is a presignal EXIT in OUR direction and we haven't found 2 green exits yes, do special check
                                if !flags.test(SigFlag::MultiGreen)
                                    && map.is_presignal_exit(tile, track)
                                    && map.has_signal_on_trackdir(tile, trackdir)
                                {
                                    // found presignal exit
                                    if flags.test(SigFlag::Exit) {
                                        flags.set(SigFlag::MultiExit); // found two (or more) exits
                                        crate::witness::hit(crate::witness::SIGNAL_MULTI_EXIT);
                                    }
                                    flags.set(SigFlag::Exit); // found at least one exit - allow for compiler optimizations
                                    crate::witness::hit(crate::witness::SIGNAL_EXIT);
                                    if map.get_signal_state_by_trackdir(tile, trackdir)
                                        == SignalState::SIGNAL_STATE_GREEN
                                    {
                                        // found green presignal exit
                                        if flags.test(SigFlag::Green) {
                                            flags.set(SigFlag::MultiGreen);
                                            crate::witness::hit(crate::witness::SIGNAL_MULTI_GREEN);
                                        }
                                        flags.set(SigFlag::Green);
                                        crate::witness::hit(crate::witness::SIGNAL_GREEN_EXIT);
                                    }
                                }

                                continue;
                            }
                        }

                        for dir in DiagDirection::range(
                            DiagDirection::DIAGDIR_BEGIN,
                            DiagDirection::DIAGDIR_END,
                        ) {
                            // test all possible exit directions
                            if dir != enterdir
                                && (tracks
                                    & ENTERDIR_TO_TRACKBITS[usize::from(dir.to_underlying())])
                                    != TrackBits::TRACK_BIT_NONE
                            {
                                // any track incidating?
                                let newtile = tile + self.tile_offs_by_diag_dir(dir); // new tile to check
                                let newdir = reverse_diag_dir(dir); // direction we are entering from
                                if !self.maybe_add_to_todo_set(newtile, newdir, tile, dir) {
                                    return flags | SigFlags::FULL;
                                }
                            }
                        }

                        continue; // continue the while() loop
                    }
                }

                TileType::MP_STATION => {
                    if !map.has_station_rail(tile) {
                        continue;
                    }
                    if map.owner(tile) != owner {
                        continue;
                    }
                    if diag_dir_to_axis(enterdir) != map.get_rail_station_axis(tile) {
                        continue; // different axis
                    }
                    if map.is_station_tile_blocked(tile) {
                        continue; // 'eye-candy' station tile
                    }

                    crate::witness::hit(crate::witness::SIGNAL_STATION);
                    self.train_on_tile(tile, &mut flags);
                    tile += self.tile_offs_by_diag_dir(exitdir);
                }

                TileType::MP_ROAD => {
                    if !map.is_level_crossing(tile) {
                        continue;
                    }
                    if map.owner(tile) != owner {
                        continue;
                    }
                    if diag_dir_to_axis(enterdir) == map.get_crossing_road_axis(tile) {
                        continue; // different axis
                    }

                    crate::witness::hit(crate::witness::SIGNAL_CROSSING);
                    self.train_on_tile(tile, &mut flags);
                    tile += self.tile_offs_by_diag_dir(exitdir);
                }

                TileType::MP_TUNNELBRIDGE => {
                    if map.owner(tile) != owner {
                        continue;
                    }
                    if map.get_tunnel_bridge_transport_type(tile) != TransportType::TRANSPORT_RAIL {
                        continue;
                    }
                    let dir = map.get_tunnel_bridge_direction(tile);
                    crate::witness::hit(crate::witness::SIGNAL_WORMHOLE);

                    if enterdir == DiagDirection::INVALID_DIAGDIR {
                        // incoming from the wormhole
                        self.train_on_tile(tile, &mut flags);
                        enterdir = dir;
                        exitdir = reverse_diag_dir(dir);
                        tile += self.tile_offs_by_diag_dir(exitdir); // just skip to next tile
                    } else {
                        // NOT incoming from the wormhole!
                        if reverse_diag_dir(enterdir) != dir {
                            continue;
                        }
                        self.train_on_tile(tile, &mut flags);
                        tile = self.map().get_other_tunnel_bridge_end(tile); // just skip to exit tile
                        enterdir = DiagDirection::INVALID_DIAGDIR;
                        exitdir = DiagDirection::INVALID_DIAGDIR;
                    }
                }

                _ => continue, // continue the while() loop
            }

            if !self.maybe_add_to_todo_set(tile, enterdir, oldtile, exitdir) {
                return flags | SigFlags::FULL;
            }
        }

        flags
    }

    /// Update signals around segment in _tbuset, with the `flags` info about the segment.
    fn update_signals_around_segment(&self, flags: SigFlags) {
        while let Some(SSdata {
            tile,
            dir: trackdir,
        }) = access(|s| s.tbuset.get())
        {
            let map = self.map();
            native_assert!(self.native.assertions => map.has_signal_on_trackdir(tile, trackdir));

            let track = trackdir_to_track(trackdir);
            let sig = map.get_signal_type(tile, track);
            let mut newstate = SignalState::SIGNAL_STATE_GREEN;

            // Signal state of reserved path signals is handled by the reserve/unreserve process.
            if is_pbs_signal(sig)
                && (read!(self, rail, rail_reservation, tile.base()) & track_to_track_bits(track))
                    != TrackBits::TRACK_BIT_NONE
            {
                crate::witness::hit(crate::witness::SIGNAL_RESERVED_SKIP);
                continue;
            }

            // determine whether the new state is red
            if flags.test(SigFlag::Train) {
                // train in the segment
                newstate = SignalState::SIGNAL_STATE_RED;
            } else if is_pbs_signal(sig) && flags.any(SigFlags::SPLIT | SigFlags::MULTI_ENTER) {
                // Turn path signals red if the segment has a junction or more than one way in.
                newstate = SignalState::SIGNAL_STATE_RED;
            } else if sig == SignalType::SIGTYPE_COMBO
                && map.has_signal_on_trackdir(tile, reverse_trackdir(trackdir))
            {
                // is it a bidir combo? - then do not count its other signal direction as exit
                crate::witness::hit(crate::witness::SIGNAL_COMBO);
                // at least one more exit
                if flags.test(SigFlag::MultiExit)
                    // no green exit
                    && (!flags.test(SigFlag::Green)
                        // only one green exit, and it is this one - so all other exits are red
                        || (!flags.test(SigFlag::MultiGreen)
                            && map.get_signal_state_by_trackdir(tile, reverse_trackdir(trackdir)) == SignalState::SIGNAL_STATE_GREEN))
                {
                    newstate = SignalState::SIGNAL_STATE_RED;
                    crate::witness::hit(crate::witness::SIGNAL_COMBO_RED);
                }
            } else if map.is_presignal_entry(tile, trackdir_to_track(trackdir))
                && flags.test(SigFlag::Exit)
                && !flags.test(SigFlag::Green)
            {
                // entry, at least one exit, no green exit
                newstate = SignalState::SIGNAL_STATE_RED;
            }

            // only when the state changes
            if newstate != map.get_signal_state_by_trackdir(tile, trackdir) {
                if map.is_presignal_exit(tile, trackdir_to_track(trackdir)) {
                    // for pre-signal exits, add block to the global set
                    let exitdir = trackdir_to_exitdir(reverse_trackdir(trackdir));
                    add_to_set(|s| &mut s.globset, tile, exitdir); // do not check for full global set, first update all signals
                    crate::witness::hit(crate::witness::SIGNAL_PROPAGATE);
                }
                read!(
                    self,
                    rail,
                    set_signal_state,
                    tile.base(),
                    trackdir.to_underlying(),
                    newstate.to_underlying()
                );
                read!(self, shared, mark_dirty, tile.base());
                crate::witness::hit(crate::witness::SIGNAL_CHANGED);
            }
        }
    }

    /// `GetTileTrackStatus(tile, TRANSPORT_RAIL, 0)` has track bits incidating with `dir`.
    fn has_incidating_track(&self, tile: TileIndex, dir: DiagDirection) -> bool {
        let status = crate::movement::table(self.shared).get_tile_track_status_in_world(
            self.map(),
            tile,
            TransportType::TRANSPORT_RAIL,
            0,
            DiagDirection::INVALID_DIAGDIR,
        );
        (track_status_to_track_bits(status)
            & ENTERDIR_TO_TRACKBITS[usize::from(dir.to_underlying())])
            != TrackBits::TRACK_BIT_NONE
    }

    /// Updates blocks in _globset buffer for the company `owner` whose signals we are updating
    /// (`UpdateSignalsInBuffer(Owner)`). Returns the state of the first block from _globset.
    /// Precondition: `Company::IsValidID(owner)`.
    fn update_signals_in_buffer_owner(&self, owner: Owner) -> SigSegState {
        native_assert!(self.native.assertions => crate::company_base::is_valid_id(self.shared, owner));
        crate::witness::hit(crate::witness::SIGNAL_UPDATES);

        let mut first = true; // first block?
        let mut state = SigSegState::SIGSEG_FREE; // value to return

        while let Some(SSdata { mut tile, mut dir }) = access(|s| s.globset.get()) {
            native_assert!(self.native.assertions => access(|s| s.tbuset.is_empty()));
            native_assert!(self.native.assertions => access(|s| s.tbdset.is_empty()));

            // After updating signal, data stored are always MP_RAILWAY with signals.
            // Other situations happen when data are from outside functions -
            // modification of railbits (including both rail building and removal),
            // train entering/leaving block, train leaving depot...
            let map = self.map();
            let kind = map.kind(tile);
            if kind == TileType::MP_TUNNELBRIDGE {
                // 'optimization assert' - do not try to update signals when it is not needed
                native_assert!(self.native.assertions => map.get_tunnel_bridge_transport_type(tile) == TransportType::TRANSPORT_RAIL);
                native_assert!(self.native.assertions => dir == DiagDirection::INVALID_DIAGDIR
                        || dir == reverse_diag_dir(map.get_tunnel_bridge_direction(tile)));
                add_to_set(|s| &mut s.tbdset, tile, DiagDirection::INVALID_DIAGDIR); // we can safely start from wormhole centre
                let other = self.map().get_other_tunnel_bridge_end(tile);
                add_to_set(|s| &mut s.tbdset, other, DiagDirection::INVALID_DIAGDIR);
            } else if kind == TileType::MP_RAILWAY && map.is_rail_depot(tile) {
                // 'optimization assert' do not try to update signals in other cases
                native_assert!(self.native.assertions => dir == DiagDirection::INVALID_DIAGDIR
                        || dir == map.get_rail_depot_direction(tile));
                add_to_set(|s| &mut s.tbdset, tile, DiagDirection::INVALID_DIAGDIR); // start from depot inside
            } else if (kind == TileType::MP_RAILWAY
                || kind == TileType::MP_STATION
                || kind == TileType::MP_ROAD)
                && self.has_incidating_track(tile, dir)
            {
                // only add to set when there is some 'interesting' track
                add_to_set(|s| &mut s.tbdset, tile, dir);
                let next = tile + self.tile_offs_by_diag_dir(dir);
                add_to_set(|s| &mut s.tbdset, next, reverse_diag_dir(dir));
            } else {
                // jump to next tile
                tile += self.tile_offs_by_diag_dir(dir);
                dir = reverse_diag_dir(dir);
                if !self.has_incidating_track(tile, dir) {
                    // happens when removing a rail that wasn't connected at one or both sides
                    crate::witness::hit(crate::witness::SIGNAL_NEIGHBOUR_CONTINUE);
                    continue; // continue the while() loop
                }
                add_to_set(|s| &mut s.tbdset, tile, dir);
            }

            native_assert!(self.native.assertions => access(|s| !s.tbdset.overflowed())); // it really shouldn't overflow by these one or two items
            native_assert!(self.native.assertions => access(|s| !s.tbdset.is_empty())); // it wouldn't hurt anyone, but shouldn't happen too

            let flags = self.explore_segment(owner);

            if first {
                first = false;
                // SIGSEG_FREE is set by default
                if flags.test(SigFlag::Pbs) {
                    state = SigSegState::SIGSEG_PBS;
                } else if flags.test(SigFlag::Train)
                    || (flags.test(SigFlag::Exit) && !flags.test(SigFlag::Green))
                    || flags.test(SigFlag::Full)
                {
                    state = SigSegState::SIGSEG_FULL;
                }
            }

            // do not do anything when some buffer was full
            if flags.test(SigFlag::Full) {
                reset_sets(); // free all sets
                crate::witness::hit(crate::witness::SIGNAL_RESET);
                break;
            }

            self.update_signals_around_segment(flags);
        }

        state
    }

    /// Update signals in buffer. Called from 'outside' (`UpdateSignalsInBuffer()`).
    fn update_signals_in_buffer(&self) {
        if access(|s| !s.globset.is_empty()) {
            self.update_signals_in_buffer_owner(access(|s| s.last_owner));
            access(|s| s.last_owner = Owner::INVALID_OWNER); // invalidate
        }
    }

    /// Add `track` of `tile` to signal update buffer, to update signals at its ends for `owner`.
    fn add_track_to_signal_buffer(&self, tile: TileIndex, track: Track, owner: Owner) {
        const SEARCH_DIR_1: [DiagDirection; 6] = [
            DiagDirection::DIAGDIR_NE,
            DiagDirection::DIAGDIR_SE,
            DiagDirection::DIAGDIR_NE,
            DiagDirection::DIAGDIR_SE,
            DiagDirection::DIAGDIR_SW,
            DiagDirection::DIAGDIR_SE,
        ];
        const SEARCH_DIR_2: [DiagDirection; 6] = [
            DiagDirection::DIAGDIR_SW,
            DiagDirection::DIAGDIR_NW,
            DiagDirection::DIAGDIR_NW,
            DiagDirection::DIAGDIR_SW,
            DiagDirection::DIAGDIR_NW,
            DiagDirection::DIAGDIR_NE,
        ];

        // do not allow signal updates for two companies in one run
        native_assert!(self.native.assertions => access(|s| s.globset.is_empty() || owner == s.last_owner));

        access(|s| s.last_owner = owner);

        add_to_set(
            |s| &mut s.globset,
            tile,
            SEARCH_DIR_1[usize::from(track.to_underlying())],
        );
        add_to_set(
            |s| &mut s.globset,
            tile,
            SEARCH_DIR_2[usize::from(track.to_underlying())],
        );

        if access(|s| s.globset.items() >= SIG_GLOB_UPDATE) {
            // too many items, force update
            crate::witness::hit(crate::witness::SIGNAL_FORCED_FLUSH);
            self.update_signals_in_buffer_owner(access(|s| s.last_owner));
            access(|s| s.last_owner = Owner::INVALID_OWNER);
        }
    }

    /// Add `side` of `tile` to signal update buffer, to update signals of `owner`.
    fn add_side_to_signal_buffer(&self, tile: TileIndex, side: DiagDirection, owner: Owner) {
        // do not allow signal updates for two companies in one run
        native_assert!(self.native.assertions => access(|s| s.globset.is_empty() || owner == s.last_owner));

        access(|s| s.last_owner = owner);

        add_to_set(|s| &mut s.globset, tile, side);

        if access(|s| s.globset.items() >= SIG_GLOB_UPDATE) {
            // too many items, force update
            crate::witness::hit(crate::witness::SIGNAL_FORCED_FLUSH);
            self.update_signals_in_buffer_owner(access(|s| s.last_owner));
            access(|s| s.last_owner = Owner::INVALID_OWNER);
        }
    }

    /// Update signals of `owner`, starting at `side` of `tile`.
    /// Will check tile next to this at opposite side too.
    /// Returns the state of the signal segment.
    fn update_signals_on_segment(
        &self,
        tile: TileIndex,
        side: DiagDirection,
        owner: Owner,
    ) -> SigSegState {
        native_assert!(self.native.assertions => access(|s| s.globset.is_empty()));
        add_to_set(|s| &mut s.globset, tile, side);

        self.update_signals_in_buffer_owner(owner)
    }

    /// Update signals of `owner` at segments that are at both ends of
    /// given (existent or non-existent) `track` of `tile`.
    fn set_signals_on_both_dir(&self, tile: TileIndex, track: Track, owner: Owner) {
        native_assert!(self.native.assertions => access(|s| s.globset.is_empty()));

        self.add_track_to_signal_buffer(tile, track, owner);
        self.update_signals_in_buffer_owner(owner);
    }
}

/// Check whether there is a train on rail, not in a depot.
fn is_train_and_not_in_depot(v: VehicleRef) -> bool {
    v.r#type() == VehicleType::VEH_TRAIN && {
        crate::witness::hit(crate::witness::SIGNAL_OCCUPANCY_ACCESSORS);
        crate::train::Handle::from_vehicle(v).track() != TrackBits::TRACK_BIT_DEPOT
    }
}

/// Reset all sets after one set overflowed.
fn reset_sets() {
    access(|s| {
        s.tbuset.reset();
        s.tbdset.reset();
        s.globset.reset();
    });
}

// SAFETY for every exported entry: immutable tables outlive the synchronous
// invocation. Game-state mutex is held; callbacks do not retain any Rust owner
// borrow and cannot throw ordinary-play exceptions. No entry draws Random.
/// `UpdateSignalsInBuffer()`: flush queued blocks and invalidate the last owner only when
/// nonempty.
/// # Safety
/// Immutable tables are valid for the call; caller holds the game-state mutex.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_signal_flush(
    shared: *const Services,
    rail: *const RailMapServices,
    native: *const SignalServices,
) {
    crate::witness::hit(crate::witness::SIGNAL_ENTRIES);
    Context {
        shared,
        rail,
        native,
    }
    .update_signals_in_buffer();
}
/// `AddTrackToSignalBuffer`: queue both ends of a track and preserve the 64-entry forced flush.
/// # Safety
/// Immutable tables are valid for the call; caller holds the game-state mutex.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_signal_add_track(
    shared: *const Services,
    rail: *const RailMapServices,
    native: *const SignalServices,
    tile: u32,
    track: u8,
    owner: u8,
) {
    crate::witness::hit(crate::witness::SIGNAL_ENTRIES);
    Context {
        shared,
        rail,
        native,
    }
    .add_track_to_signal_buffer(
        TileIndex::from_base(tile),
        Track::from_underlying(track),
        CompanyID::from_base(owner),
    );
}
/// `AddSideToSignalBuffer`: queue one side with the original owner lifetime and forced flush.
/// # Safety
/// Immutable tables are valid for the call; caller holds the game-state mutex.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_signal_add_side(
    shared: *const Services,
    rail: *const RailMapServices,
    native: *const SignalServices,
    tile: u32,
    side: u8,
    owner: u8,
) {
    crate::witness::hit(crate::witness::SIGNAL_ENTRIES);
    Context {
        shared,
        rail,
        native,
    }
    .add_side_to_signal_buffer(
        TileIndex::from_base(tile),
        DiagDirection::from_underlying(side),
        CompanyID::from_base(owner),
    );
}
/// `UpdateSignalsOnSegment`: update a segment, returning the classification of the first
/// explored block.
/// # Safety
/// Immutable tables are valid for the call; caller holds the game-state mutex.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_signal_segment(
    shared: *const Services,
    rail: *const RailMapServices,
    native: *const SignalServices,
    tile: u32,
    side: u8,
    owner: u8,
) -> u8 {
    crate::witness::hit(crate::witness::SIGNAL_ENTRIES);
    let state = Context {
        shared,
        rail,
        native,
    }
    .update_signals_on_segment(
        TileIndex::from_base(tile),
        DiagDirection::from_underlying(side),
        CompanyID::from_base(owner),
    );
    crate::witness::hit(crate::witness::SIGNAL_CLASSIFICATION_BYTES);
    state.to_underlying()
}
/// `SetSignalsOnBothDir`: update both track ends with the original private flush owner
/// lifetime.
/// # Safety
/// Immutable tables are valid for the call; caller holds the game-state mutex.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_signal_both(
    shared: *const Services,
    rail: *const RailMapServices,
    native: *const SignalServices,
    tile: u32,
    track: u8,
    owner: u8,
) {
    crate::witness::hit(crate::witness::SIGNAL_ENTRIES);
    Context {
        shared,
        rail,
        native,
    }
    .set_signals_on_both_dir(
        TileIndex::from_base(tile),
        Track::from_underlying(track),
        CompanyID::from_base(owner),
    );
}

/// Call-scoped diagnostic image of the private signal work sets. No live map or
/// pool state is included; only the ordered active prefixes are meaningful.
#[repr(C)]
pub struct Snapshot {
    /// Active to-be-updated signal count.
    pub tbu_count: c_uint,
    /// Active traversal frontier count.
    pub tbd_count: c_uint,
    /// Active global block frontier count.
    pub global_count: c_uint,
    /// Original overflow flags in tbu/tbd/global order.
    pub overflow: [bool; 3],
    /// Canonical last owner, including its original stale-owner cases.
    pub last_owner: u8,
    /// Ordered active signal prefix; tail is zero-filled diagnostic output.
    pub tbu: [SignalItem; 64],
    /// Ordered active traversal prefix; tail is zero-filled diagnostic output.
    pub tbd: [SignalItem; 256],
    /// Ordered active global prefix; tail is zero-filled diagnostic output.
    pub global: [SignalItem; 128],
}
/// Tile/direction diagnostic element.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SignalItem {
    /// Original `TileIndex`.
    pub tile: u32,
    /// Original `Trackdir` or `DiagDirection`, including sentinel 255.
    pub dir: u8,
}
impl<Tdir: SetDir> From<SSdata<Tdir>> for SignalItem {
    fn from(item: SSdata<Tdir>) -> Self {
        Self {
            tile: item.tile.base(),
            dir: item.dir.base(),
        }
    }
}
/// The ordered active prefix of `set`, then zero-filled diagnostic output.
fn inspect_set<Tdir: SetDir, const ITEMS: usize>(
    dest: &mut [SignalItem],
    set: &SmallSet<Tdir, ITEMS>,
) {
    dest.fill(SignalItem::default());
    for (dest, source) in dest.iter_mut().zip(&set.data[..set.n]) {
        *dest = SignalItem::from(*source);
    }
}
/// Inspect pending sets without altering their ordering, counts or lifetime.
/// # Safety
/// `output` is writable for one Snapshot; caller holds the game-state mutex.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_signal_inspect(output: *mut Snapshot) {
    // SAFETY: caller owns this output, which does not alias STATE.
    let out = unsafe { &mut *output };
    access(|s| {
        out.tbu_count = s.tbuset.items() as c_uint;
        out.tbd_count = s.tbdset.items() as c_uint;
        out.global_count = s.globset.items() as c_uint;
        out.overflow = [
            s.tbuset.overflowed(),
            s.tbdset.overflowed(),
            s.globset.overflowed(),
        ];
        out.last_owner = s.last_owner.base();
        inspect_set(&mut out.tbu, &s.tbuset);
        inspect_set(&mut out.tbd, &s.tbdset);
        inspect_set(&mut out.global, &s.globset);
    });
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDSignalSetTrace" ["probe"] => SetTrace {
        duplicate_count,
        duplicate_pop,
        full_failed,
        overflow_full,
        first_after_remove,
        refill_succeeded,
        refill_pop,
        drained_count,
        overflow_drained,
        overflow_reset,
    };
    "OpenTTDSignalSnapshot" ["probe"] => Snapshot {
        tbu_count,
        tbd_count,
        global_count,
        overflow,
        last_owner,
        tbu,
        tbd,
        global,
    };
    "OpenTTDSignalItem" ["probe"] => SignalItem {
        tile,
        dir,
    };
    "OpenTTDSignalServices" ["probe"] => SignalServices {
        assertions,
    };
    "OpenTTDSignalContext" ["probe"] => Context {
        shared,
        rail,
        native,
    };
}

/// Call-scoped bridge to the signal entries from other Rust owners. All pointers address
/// immutable process-lifetime native service tables.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Context {
    /// Existing canonical shared map operations.
    pub shared: *const Services,
    /// Canonical rail-map observations.
    pub rail: *const RailMapServices,
    /// Occupancy and source assertions.
    pub native: *const SignalServices,
}
impl Context {
    fn signals(&self) -> Signals<'_> {
        // SAFETY: native acquisition supplied immutable process-lifetime tables;
        // the caller holds the game-state mutex throughout this synchronous call.
        unsafe {
            Signals {
                shared: &*self.shared,
                rail: &*self.rail,
                native: &*self.native,
                map: OnceCell::new(),
            }
        }
    }
    /// `UpdateSignalsInBuffer()`.
    pub(crate) fn update_signals_in_buffer(self) {
        self.signals().update_signals_in_buffer();
    }
    /// `AddTrackToSignalBuffer`.
    pub(crate) fn add_track_to_signal_buffer(self, tile: TileIndex, track: Track, owner: Owner) {
        self.signals()
            .add_track_to_signal_buffer(tile, track, owner);
    }
    /// `AddSideToSignalBuffer`.
    pub(crate) fn add_side_to_signal_buffer(
        self,
        tile: TileIndex,
        side: DiagDirection,
        owner: Owner,
    ) {
        self.signals().add_side_to_signal_buffer(tile, side, owner);
    }
    /// `UpdateSignalsOnSegment`.
    pub(crate) fn update_signals_on_segment(
        self,
        tile: TileIndex,
        side: DiagDirection,
        owner: Owner,
    ) -> SigSegState {
        self.signals().update_signals_on_segment(tile, side, owner)
    }
    /// `SetSignalsOnBothDir`.
    pub(crate) fn set_signals_on_both_dir(self, tile: TileIndex, track: Track, owner: Owner) {
        self.signals().set_signals_on_both_dir(tile, track, owner);
    }
}
/// The signal update context of the shared table: the rail map and signal tables the
/// command services name, as `GetRustSignalContext` assembles them.
pub(crate) fn context(shared: &Services) -> Context {
    let command = ((shared.command_post)().command)();
    Context {
        shared,
        rail: command.rail_map,
        native: command.signals,
    }
}
/// Acquire call-scoped context while counting its real Rust-to-native crossing.
pub(crate) fn acquire_context(get: extern "C" fn() -> Context) -> Context {
    let context = get();
    crate::witness::hit(crate::witness::SIGNAL_CONTEXT_ACQUISITIONS);
    crate::witness::add(
        crate::witness::SIGNAL_CONTEXT_BYTES,
        std::mem::size_of::<Context>() as u64,
    );
    context
}
/// Narrow unchanged-body probe trace for `SmallSet` operations not reachable from
/// the stock rail layouts (not a production signal entry or second authority).
#[repr(C)]
pub struct SetTrace {
    /// Duplicates remain after one first-match/swap-last removal.
    pub duplicate_count: c_uint,
    /// LIFO drain after the duplicate/reverse removal sequence.
    pub duplicate_pop: [SignalItem; 3],
    /// Add on a full fixed array failed.
    pub full_failed: bool,
    /// Failure set the sticky overflow flag.
    pub overflow_full: bool,
    /// Swap-last preserved the last element at the removed first position.
    pub first_after_remove: SignalItem,
    /// Refill succeeds after removal/drain with sticky overflow; Reset empties it.
    pub refill_succeeded: bool,
    /// First LIFO item after refill.
    pub refill_pop: SignalItem,
    /// Drained set is empty.
    pub drained_count: c_uint,
    /// Drain keeps the overflow flag.
    pub overflow_drained: bool,
    /// Reset clears the overflow flag.
    pub overflow_reset: bool,
}
/// The probe's next popped item; an empty set yields the zero item, which the native
/// comparison rejects.
fn pop_item<Tdir: SetDir, const N: usize>(set: &mut SmallSet<Tdir, N>) -> SignalItem {
    set.get().map_or_else(SignalItem::default, SignalItem::from)
}
fn probe_set<Tdir: SetDir, const N: usize>(name: &'static str, full_witness: usize) -> SetTrace {
    let mut set = SmallSet::<Tdir, N>::new(name, full_witness, Tdir::from_base(0));
    let tile = |t: u32| TileIndex::from_base(t);
    let a = (tile(1), Tdir::from_base(0));
    for (t, d) in [
        a,
        (
            tile(2),
            Tdir::from_base(DiagDirection::INVALID_DIAGDIR.to_underlying()),
        ),
        a,
        (tile(1), Tdir::from_base(2)),
    ] {
        set.add(t, d);
    }
    set.remove(a.0, a.1);
    let duplicate_count = set.items() as c_uint;
    let duplicate_pop = std::array::from_fn(|_| pop_item(&mut set));
    set.reset();
    for t in 0..N {
        set.add(tile(t as u32), Tdir::from_base((t & 3) as u8));
    }
    let full_failed = !set.add(
        tile(u32::MAX),
        Tdir::from_base(DiagDirection::INVALID_DIAGDIR.to_underlying()),
    );
    if full_failed {
        SmallSet::<Tdir, N>::debug_full(set.name);
    }
    let overflow_full = set.overflowed();
    set.remove(tile(0), Tdir::from_base(0));
    let first_after_remove = set.data[0].into();
    let mut refill_succeeded = set.add(
        tile(u32::MAX),
        Tdir::from_base(DiagDirection::INVALID_DIAGDIR.to_underlying()),
    );
    let refill_pop = pop_item(&mut set);
    while set.get().is_some() {}
    let drained_count = set.items() as c_uint;
    let overflow_drained = set.overflowed();
    refill_succeeded &= set.add(
        tile(u32::MAX),
        Tdir::from_base(DiagDirection::INVALID_DIAGDIR.to_underlying()),
    );
    set.reset();
    refill_succeeded &= set.is_empty();
    SetTrace {
        duplicate_count,
        duplicate_pop,
        full_failed,
        overflow_full,
        first_after_remove,
        refill_succeeded,
        refill_pop,
        drained_count,
        overflow_drained,
        overflow_reset: set.overflowed(),
    }
}
/// Compare all three fixed capacities against the unchanged source `SmallSet`
/// body. Ordinary saves cannot expose its sticky overflow bookkeeping.
/// # Safety
/// Native services are immutable and output holds three writable `SetTrace` values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_signal_workset_probe(output: *mut SetTrace) {
    // SAFETY: caller supplies live immutable callbacks and three output records.
    unsafe {
        output.write(probe_set::<Trackdir, SIG_TBU_SIZE>(
            "_tbuset",
            crate::witness::SIGNAL_TBU_OVERFLOW,
        ));
        output
            .add(1)
            .write(probe_set::<DiagDirection, SIG_TBD_SIZE>(
                "_tbdset",
                crate::witness::SIGNAL_TBD_OVERFLOW,
            ));
        output
            .add(2)
            .write(probe_set::<DiagDirection, SIG_GLOB_SIZE>(
                "_globset",
                crate::witness::SIGNAL_GLOBAL_OVERFLOW,
            ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// `GetRustSignalContext` is `{&GetRustSharedServices(), &GetRustRailMapServices(),
    /// &GetRustSignalServices()}`; the Rust context takes the caller's shared table and the
    /// rail map and signal tables the command services name, each from its own source.
    #[test]
    fn context_takes_each_table_from_its_source() {
        thread_local! {
            static RAIL_MAP: &'static RailMapServices =
                Box::leak(Box::new(crate::test_tables::RAIL_MAP));
            static SIGNALS: &'static SignalServices =
                Box::leak(Box::new(crate::test_tables::SIGNALS));
            static POST: &'static crate::command_post::Services =
                Box::leak(Box::new(crate::command_post::Services {
                    command,
                    ..crate::test_tables::COMMAND_POST
                }));
            static COMMANDS: &'static crate::services::CommandServices =
                Box::leak(Box::new(crate::services::CommandServices {
                    rail_map: RAIL_MAP.with(|t| *t),
                    signals: SIGNALS.with(|t| *t),
                    ..crate::test_tables::COMMANDS
                }));
        }
        extern "C" fn command() -> &'static crate::services::CommandServices {
            COMMANDS.with(|t| *t)
        }
        extern "C" fn command_post() -> &'static crate::command_post::Services {
            POST.with(|t| *t)
        }
        let shared = Services {
            command_post,
            ..crate::test_tables::SHARED
        };
        let context = context(&shared);
        assert_eq!(context.shared, &raw const shared);
        assert_eq!(context.rail, std::ptr::from_ref(RAIL_MAP.with(|t| *t)));
        assert_eq!(context.native, std::ptr::from_ref(SIGNALS.with(|t| *t)));
    }

    thread_local! {
        static COMPANY_READS: Cell<u32> = const { Cell::new(0) };
    }
    /// The company pool, empty, counting each read through the shared table.
    extern "C" fn invalid_company() -> *const crate::company_identity::Services {
        COMPANY_READS.set(COMPANY_READS.get() + 1);
        crate::test_kit::no_companies()
    }
    fn item<Tdir>(tile: TileIndex, dir: Tdir) -> SSdata<Tdir> {
        SSdata { tile, dir }
    }

    #[test]
    fn empty_flush_and_queue_only_entries_leave_map_metadata_unused() {
        let _lock = LOCK.lock().unwrap();
        let mut shared = crate::test_tables::SHARED;
        shared.map = std::ptr::null_mut();
        let mut native = crate::test_tables::SIGNALS;
        native.assertions = true;
        let context = Context {
            shared: &raw const shared,
            rail: &crate::test_tables::RAIL_MAP,
            native: &raw const native,
        };
        access(|s| {
            s.globset.reset();
            s.last_owner = Owner::INVALID_OWNER;
        });
        context.update_signals_in_buffer();
        access(|s| {
            assert!(s.globset.is_empty());
            assert_eq!(s.last_owner, Owner::INVALID_OWNER);
        });
        context.add_track_to_signal_buffer(
            TileIndex::from_base(1234),
            Track::TRACK_X,
            CompanyID::from_base(7),
        );
        context.add_side_to_signal_buffer(
            TileIndex::from_base(4321),
            DiagDirection::DIAGDIR_NE,
            CompanyID::from_base(7),
        );
        access(|s| {
            assert_eq!(s.globset.items(), 3);
            assert_eq!(s.last_owner, CompanyID::from_base(7));
            assert_eq!(
                s.globset.get(),
                Some(item(TileIndex::from_base(4321), DiagDirection::DIAGDIR_NE))
            );
            assert_eq!(
                s.globset.get(),
                Some(item(TileIndex::from_base(1234), DiagDirection::DIAGDIR_SW))
            );
            assert_eq!(
                s.globset.get(),
                Some(item(TileIndex::from_base(1234), DiagDirection::DIAGDIR_NE))
            );
            assert!(s.globset.is_empty());
            s.last_owner = Owner::INVALID_OWNER;
        });
    }

    #[test]
    fn process_owner_is_shared_across_serialized_game_threads() {
        let _lock = LOCK.lock().unwrap();
        access(|s| {
            s.globset.reset();
            s.last_owner = CompanyID::from_base(7);
            s.globset
                .add(TileIndex::from_base(1234), DiagDirection::DIAGDIR_SW);
        });
        std::thread::spawn(|| {
            access(|s| {
                assert_eq!(s.last_owner, CompanyID::from_base(7));
                assert_eq!(
                    s.globset.get(),
                    Some(item(TileIndex::from_base(1234), DiagDirection::DIAGDIR_SW))
                );
            });
        })
        .join()
        .unwrap();
        access(|s| s.last_owner = Owner::INVALID_OWNER);
    }

    /// `_enterdir_to_trackdirbits` as `signal.cpp` writes it, with the `TrackdirBits` values of
    /// `track_type.h`: `TRACKDIR_BIT_X_NE` 0x1, `Y_SE` 0x2, `UPPER_E` 0x4, `LOWER_E` 0x8,
    /// `LEFT_S` 0x10, `RIGHT_S` 0x20, `X_SW` 0x100, `Y_NW` 0x200, `UPPER_W` 0x400,
    /// `LOWER_W` 0x800, `LEFT_N` 0x1000 and `RIGHT_N` 0x2000.
    #[test]
    fn enterdir_to_trackdirbits_matches_original_table() {
        let expected = [
            0x100 | 0x400 | 0x20,   // X_SW | UPPER_W | RIGHT_S
            0x200 | 0x800 | 0x2000, // Y_NW | LOWER_W | RIGHT_N
            0x1 | 0x8 | 0x1000,     // X_NE | LOWER_E | LEFT_N
            0x2 | 0x4 | 0x10,       // Y_SE | UPPER_E | LEFT_S
        ];
        assert_eq!(
            ENTERDIR_TO_TRACKDIRBITS.map(TrackdirBits::to_underlying),
            expected
        );
    }

    /// `SmallSet::Add` on a full set prints `Debug(misc, 0, "SignalSegment too complex. Set {}
    /// is full (maximum {})", name, items)` once, with that set's name and capacity.
    #[test]
    fn full_set_add_prints_name_and_capacity() {
        let _lock = LOCK.lock().unwrap();
        crate::debug::tests::take();
        reset_sets();
        access(|s| {
            for t in 0..SIG_TBU_SIZE {
                s.tbuset
                    .add(TileIndex::from_base(t as u32), Trackdir::TRACKDIR_X_NE);
            }
            for t in 0..SIG_TBD_SIZE {
                s.tbdset
                    .add(TileIndex::from_base(t as u32), DiagDirection::DIAGDIR_NE);
            }
            for t in 0..SIG_GLOB_SIZE {
                s.globset
                    .add(TileIndex::from_base(t as u32), DiagDirection::DIAGDIR_NE);
            }
        });
        assert!(!add_to_set(
            |s| &mut s.tbuset,
            TileIndex::from_base(0),
            Trackdir::TRACKDIR_X_NE
        ));
        assert!(!add_to_set(
            |s| &mut s.tbdset,
            TileIndex::from_base(0),
            DiagDirection::DIAGDIR_NE
        ));
        assert!(!add_to_set(
            |s| &mut s.globset,
            TileIndex::from_base(0),
            DiagDirection::DIAGDIR_NE
        ));
        access(|s| {
            assert!(s.tbuset.overflowed() && s.tbdset.overflowed() && s.globset.overflowed());
        });
        reset_sets();
        let line = |text: &str| ("misc".to_owned(), 0, text.as_bytes().to_vec());
        assert_eq!(
            crate::debug::tests::take(),
            [
                line("SignalSegment too complex. Set _tbuset is full (maximum 64)"),
                line("SignalSegment too complex. Set _tbdset is full (maximum 256)"),
                line("SignalSegment too complex. Set _globset is full (maximum 128)"),
            ]
        );
    }

    /// `assert(Company::IsValidID(owner))` reaches the native assertion once, and reads the
    /// company only where the native build asserts.
    #[test]
    fn company_assertion_is_evaluated_only_with_assertions() {
        if crate::services_assert::isolate_test_record(
            "signal::tests::company_assertion_is_evaluated_only_with_assertions",
        ) {
            return;
        }
        let _lock = LOCK.lock().unwrap();
        let mut shared = crate::test_tables::SHARED;
        shared.map = std::ptr::null_mut();
        shared.company_identity = invalid_company;
        let mut native = crate::test_tables::SIGNALS;
        reset_sets();
        for assertions in [true, false] {
            native.assertions = assertions;
            crate::services_assert::clear_failures();
            COMPANY_READS.set(0);
            let signals = Context {
                shared: &raw const shared,
                rail: &crate::test_tables::RAIL_MAP,
                native: &raw const native,
            }
            .signals()
            .update_signals_in_buffer_owner(CompanyID::from_base(3));
            assert_eq!(signals, SigSegState::SIGSEG_FREE);
            assert_eq!(
                crate::services_assert::failure_count(),
                usize::from(assertions)
            );
            assert_eq!(COMPANY_READS.get(), u32::from(assertions));
        }
    }
}
