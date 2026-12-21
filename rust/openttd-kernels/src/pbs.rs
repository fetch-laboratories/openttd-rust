/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! PBS support routines (`pbs.cpp`, `pbs.h`). Map arrays and native shells stay
//! canonical; the native leaves in [`PbsServices`] reach the fields still stored
//! in C++. No world reference survives a call.
// The `switch` cases keep the original's `if` inside each `case`.
#![allow(unsafe_code, clippy::collapsible_match)]
use crate::bitmath_func::{has_bit, kill_first_bit_u16};
use crate::cargo_type::CargoType;
use crate::company_type::Owner;
use crate::direction_func::diag_dir_to_axis;
use crate::direction_type::DiagDirection;
use crate::follow_track::CFollowTrackT;
use crate::map_func::World;
use crate::rail_type::RailTypes;
use crate::services::{RailMapServices, Services};
use crate::services_assert::native_assert;
use crate::signal_type::SignalType;
use crate::station_type::StationAnimationTrigger;
use crate::station_type::StationRandomTrigger;
use crate::tile_map::is_tile_type;
use crate::tile_type::{TileIndex, TileType};
use crate::track_func::{
    diag_dir_to_diag_trackdir, diagdir_reaches_trackdirs, find_first_trackdir, has_track,
    reverse_trackdir, track_bits_to_trackdir_bits, track_overlaps_tracks,
    track_status_to_track_bits, track_to_track_bits, track_to_trackdir,
    trackdir_bits_to_track_bits, trackdir_crosses_trackdirs, trackdir_to_exitdir,
    trackdir_to_track,
};
use crate::track_type::{Track, TrackBits, Trackdir, TrackdirBits};
use crate::train::Handle;
use crate::transport_type::TransportType;
use crate::vehicle_base::VehState;

#[repr(C)]
pub struct PbsServices {
    pub shared: *const Services,
    pub rail: *const RailMapServices,
    pub train: *const crate::train::Leaves,
    pub depot_bits: extern "C" fn(u32) -> TrackBits,
    pub try_track: extern "C" fn(u32, u8) -> bool,
    pub unreserve_track: extern "C" fn(u32, u8) -> (),
    pub show_reservation: extern "C" fn() -> bool,
    pub station: extern "C" fn(u32) -> *mut crate::station::BaseStation,

    pub read_train_on_res: extern "C" fn(*const TrainOutput) -> Handle,
    pub write_train_on_res: extern "C" fn(*mut TrainOutput, Handle),
    pub assertions: bool,
    pub handle: extern "C" fn(*const crate::services::Train) -> crate::train::Handle,
    pub rail90: extern "C" fn(u8, u8, bool) -> bool,
    pub blocking: extern "C" fn(u32, u8) -> bool,
    pub has_pbs: extern "C" fn(u32, u8) -> bool,
    pub index: extern "C" fn(*const crate::vehicle_base::OpenTTDVehicleShell) -> u32,
}

/// The end of a followed reservation (`pbs.h`).
#[derive(Clone, Copy)]
pub(crate) struct PBSTileInfo {
    /// Tile the path ends, `INVALID_TILE` if no valid path was found.
    pub tile: TileIndex,
    /// The reserved trackdir on the tile.
    pub trackdir: Trackdir,
    /// True if tile is a safe waiting position, false otherwise.
    pub okay: bool,
}

impl Default for PBSTileInfo {
    /// `PBSTileInfo()`: an invalid path.
    fn default() -> Self {
        Self {
            tile: TileIndex::INVALID_TILE,
            trackdir: Trackdir::INVALID_TRACKDIR,
            okay: false,
        }
    }
}

impl PBSTileInfo {
    /// The FFI record of this result, carrying `other` beside it.
    fn to_ffi(self, other: Handle) -> PBSTileInfoRecord {
        PBSTileInfoRecord {
            tile: self.tile.base(),
            other,
            td: self.trackdir.to_underlying(),
            okay: u8::from(self.okay),
        }
    }
}

/// `PBSTileInfo` as the exports return it to C++, with a train beside it.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct PBSTileInfoRecord {
    /// `PBSTileInfo::tile`.
    pub tile: u32,
    /// A train the follower met, or [`Handle::NONE`].
    pub other: Handle,
    /// `PBSTileInfo::trackdir`.
    pub td: u8,
    /// `PBSTileInfo::okay`.
    pub okay: u8,
}

/// Helper struct for finding the best matching vehicle on a specific track.
struct FindTrainOnTrackInfo {
    /// Information about the track.
    res: PBSTileInfo,
    /// The currently "best" vehicle we have found.
    best: Handle,
}

/// Context of the PBS routines: the service table of one synchronous native
/// entry. The tables it names have process lifetime and hold operations, no
/// world borrows.
#[derive(Clone, Copy)]
pub(crate) struct Pbs<'a>(pub &'a PbsServices);

impl<'a> Pbs<'a> {
    pub(crate) fn acquire(shared: &'a Services) -> Self {
        // SAFETY: accessor returns the immutable services for this synchronous native entry.
        Self(unsafe { &*(shared.pbs_services)(shared) })
    }
    pub(crate) fn handle(self, v: *const crate::services::Train) -> Handle {
        (self.0.handle)(v)
    }
    pub(crate) fn shared(self) -> &'a Services {
        // SAFETY: tables have process lifetime; they contain operations, no world borrows.
        unsafe { &*self.0.shared }
    }
    fn rail(self) -> &'a RailMapServices {
        // SAFETY: same table contract.
        unsafe { &*self.0.rail }
    }
    fn train(self) -> &'a crate::train::Leaves {
        // SAFETY: same table contract.
        unsafe { &*self.0.train }
    }
    pub(crate) fn map(self) -> crate::map_func::Map {
        self.shared().map()
    }
    /// Whether the native build asserts: the policy of `native_assert!(pbs.assertions() => …)`.
    fn assertions(self) -> bool {
        self.0.assertions
    }

    /// Get the reserved trackbits for any tile, regardless of type.
    /// Returns `TRACK_BIT_NONE` on nothing reserved or a tile without rail.
    pub(crate) fn get_reserved_trackbits(self, t: TileIndex) -> TrackBits {
        let w = World::new(self.shared());
        match w.kind(t) {
            TileType::MP_RAILWAY => {
                if w.is_rail_depot(t) {
                    return (self.0.depot_bits)(t.base());
                }
                if w.is_plain_rail(t) {
                    return (self.rail().rail_reservation)(t.base());
                }
            }
            TileType::MP_ROAD => {
                if w.is_level_crossing(t) {
                    return w.get_crossing_reservation_track_bits(t);
                }
            }
            TileType::MP_STATION => {
                if w.has_station_rail(t) {
                    return w.get_station_reservation_track_bits(t);
                }
            }
            TileType::MP_TUNNELBRIDGE => {
                if w.get_tunnel_bridge_transport_type(t) == TransportType::TRANSPORT_RAIL {
                    return w.get_tunnel_bridge_reservation_track_bits(t);
                }
            }
            _ => {}
        }
        TrackBits::TRACK_BIT_NONE
    }

    /// `HasReservedTracks`: check whether some of tracks is reserved on a tile.
    pub(crate) fn has_reserved_tracks(self, tile: TileIndex, tracks: TrackBits) -> bool {
        self.get_reserved_trackbits(tile) & tracks != TrackBits::TRACK_BIT_NONE
    }

    /// Set the reservation for a complete station platform, starting at `start`
    /// (a rail station tile) and following `dir`.
    pub(crate) fn set_rail_station_platform_reservation(
        self,
        start: TileIndex,
        dir: DiagDirection,
        b: bool,
    ) {
        let s = self.shared();
        let w = World::new(s);
        let mut tile = start;
        let diff = self.map().tile_offs_by_diag_dir(dir);

        native_assert!(self.assertions() => w.is_rail_station_tile(start));
        native_assert!(self.assertions() => w.get_rail_station_axis(start) == diag_dir_to_axis(dir));

        loop {
            w.set_rail_station_reservation(tile, b);
            (s.mark_dirty)(tile.base());
            tile = self.map().tile_add(tile, diff);
            if !w.is_compatible_train_station_tile(tile, start) {
                break;
            }
        }
    }

    /// `assert(HasTrack(TrackStatusToTrackBits(GetTileTrackStatus(tile, TRANSPORT_RAIL, 0)), t))`,
    /// which opens `TryReserveRailTrack` and `UnreserveRailTrack`.
    fn assert_has_track(self, tile: TileIndex, t: Track) {
        native_assert!(self.assertions() => {
            let bits = track_status_to_track_bits(crate::movement::get_tile_track_status(
                self.shared(),
                tile,
                TransportType::TRANSPORT_RAIL,
                0,
                DiagDirection::INVALID_DIAGDIR,
            ));
            has_track(bits, t)
        });
    }

    /// `if (_settings_client.gui.show_track_reservation)`: the redraw that
    /// `TryReserveRailTrack` and `UnreserveRailTrack` make before changing a reservation.
    fn mark_reservation_dirty(self, tile: TileIndex) {
        if (self.0.show_reservation)() {
            if World::new(self.shared()).is_bridge_tile(tile) {
                crate::tunnelbridge::mark_bridge_dirty(self.shared(), tile);
            } else {
                (self.shared().mark_dirty)(tile.base());
            }
        }
    }

    /// Try to reserve a specific track on a tile; `trigger_stations` says whether
    /// to call the station randomisation trigger. Returns true if reservation was
    /// successful, i.e. the track was free and didn't cross any other reserved tracks.
    pub(crate) fn try_reserve_rail_track(
        self,
        tile: TileIndex,
        t: Track,
        trigger_stations: bool,
    ) -> bool {
        self.assert_has_track(tile, t);

        /* show the reserved rail if needed */
        self.mark_reservation_dirty(tile);

        let s = self.shared();
        let w = World::new(s);
        match w.kind(tile) {
            TileType::MP_RAILWAY => {
                if w.is_plain_rail(tile) {
                    return (self.0.try_track)(tile.base(), t.to_underlying());
                }
                if w.is_rail_depot(tile) && !(self.rail().depot_reserved)(tile.base()) {
                    w.set_depot_reservation(tile, true);
                    (s.mark_dirty)(tile.base()); // some GRFs change their appearance when tile is reserved
                    return true;
                }
            }
            TileType::MP_ROAD => {
                if w.is_level_crossing(tile) && !w.has_crossing_reservation(tile) {
                    w.set_crossing_reservation(tile, true);
                    crate::train::update_level_crossing(self.train(), s, tile, false, false);
                    return true;
                }
            }
            TileType::MP_STATION => {
                if w.has_station_rail(tile) && !w.has_station_reservation(tile) {
                    w.set_rail_station_reservation(tile, true);
                    if trigger_stations {
                        let st = (self.0.station)(tile.base());
                        // The PBS comparison probe interposes these two exports
                        // (`tools/simulation/rails.py`'s `pbs_interpose`); the probe
                        // leaves with `tools/simulation/pbs-console.cpp` (#656).
                        crate::newgrf_station::openttd_rust_station_randomisation(
                            st,
                            tile.base(),
                            StationRandomTrigger::PathReservation.to_underlying(),
                            CargoType::INVALID_CARGO.base(),
                        );
                        crate::newgrf_station::openttd_rust_trigger_station(
                            st,
                            tile.base(),
                            StationAnimationTrigger::PathReservation.to_underlying(),
                            CargoType::INVALID_CARGO.base(),
                        );
                    }
                    (s.mark_dirty)(tile.base()); // some GRFs need redraw after reserving track
                    return true;
                }
            }
            TileType::MP_TUNNELBRIDGE => {
                if w.get_tunnel_bridge_transport_type(tile) == TransportType::TRANSPORT_RAIL
                    && w.get_tunnel_bridge_reservation_track_bits(tile) == TrackBits::TRACK_BIT_NONE
                {
                    w.set_tunnel_bridge_reservation(tile, true);
                    return true;
                }
            }
            _ => {}
        }
        false
    }

    /// Lift the reservation of a specific track on a tile.
    pub(crate) fn unreserve_rail_track(self, tile: TileIndex, t: Track) {
        self.assert_has_track(tile, t);
        self.mark_reservation_dirty(tile);

        let s = self.shared();
        let w = World::new(s);
        match w.kind(tile) {
            TileType::MP_RAILWAY => {
                if w.is_rail_depot(tile) {
                    w.set_depot_reservation(tile, false);
                    (s.mark_dirty)(tile.base());
                } else if w.is_plain_rail(tile) {
                    (self.0.unreserve_track)(tile.base(), t.to_underlying());
                }
            }
            TileType::MP_ROAD => {
                if w.is_level_crossing(tile) {
                    w.set_crossing_reservation(tile, false);
                    crate::train::update_level_crossing(self.train(), s, tile, true, false);
                }
            }
            TileType::MP_STATION => {
                if w.has_station_rail(tile) {
                    w.set_rail_station_reservation(tile, false);
                    (s.mark_dirty)(tile.base());
                }
            }
            TileType::MP_TUNNELBRIDGE => {
                if w.get_tunnel_bridge_transport_type(tile) == TransportType::TRANSPORT_RAIL {
                    w.set_tunnel_bridge_reservation(tile, false);
                }
            }
            _ => {}
        }
    }

    /// `IsTileType(tile, MP_RAILWAY) && HasSignalOnTrackdir(tile, trackdir) &&
    /// !IsPbsSignal(GetSignalType(tile, TrackdirToTrack(trackdir)))`: a non-PBS
    /// signal on the trackdir.
    fn has_non_pbs_signal(w: &World<'_>, tile: TileIndex, trackdir: Trackdir) -> bool {
        w.is_tile_type(tile, TileType::MP_RAILWAY)
            && w.has_signal_on_trackdir(tile, trackdir)
            && !crate::rail_map::is_pbs_signal(w.get_signal_type(tile, trackdir_to_track(trackdir)))
    }

    /// Follow a reservation starting from a specific tile to the end.
    fn follow_reservation(
        self,
        o: Owner,
        rts: RailTypes,
        mut tile: TileIndex,
        mut trackdir: Trackdir,
        ignore_oneway: bool,
    ) -> PBSTileInfo {
        let s = self.shared();
        let w = World::new(s);
        let mut start_tile = tile;
        let mut start_trackdir = trackdir;
        let mut first_loop = true;

        /* Start track not reserved? This can happen if two trains
         * are on the same tile. The reservation on the next tile
         * is not ours in this case, so exit. */
        if !self.has_reserved_tracks(tile, track_to_track_bits(trackdir_to_track(trackdir))) {
            crate::witness::hit(crate::witness::PBS_START_UNRESERVED);
            return PBSTileInfo {
                tile,
                trackdir,
                okay: false,
            };
        }

        /* Do not disallow 90 deg turns as the setting might have changed between reserving and now. */
        let mut ft = CFollowTrackT::rail(Handle::NONE, o, rts);
        while ft.follow(s, tile, trackdir) {
            let reserved = ft.new_td_bits
                & track_bits_to_trackdir_bits(self.get_reserved_trackbits(ft.new_tile));

            /* No reservation --> path end found */
            if reserved == TrackdirBits::TRACKDIR_BIT_NONE {
                if ft.is_station {
                    /* Check skipped station tiles as well, maybe our reservation ends inside the station. */
                    let diff = self.map().tile_offs_by_diag_dir(ft.exitdir);
                    while {
                        let skipped = ft.tiles_skipped;
                        ft.tiles_skipped = ft.tiles_skipped.wrapping_sub(1);
                        skipped > 0
                    } {
                        ft.new_tile = ft.new_tile - diff;
                        if w.has_station_reservation(ft.new_tile) {
                            tile = ft.new_tile;
                            trackdir = diag_dir_to_diag_trackdir(ft.exitdir);
                            crate::witness::hit(crate::witness::PBS_PLATFORM_INTERIOR);
                            break;
                        }
                    }
                }
                break;
            }

            /* Can't have more than one reserved trackdir */
            let new_trackdir = find_first_trackdir(reserved);

            /* One-way signal against us. The reservation can't be ours as it is not
             * a safe position from our direction and we can never pass the signal. */
            if !ignore_oneway && (self.0.blocking)(ft.new_tile.base(), new_trackdir.to_underlying())
            {
                crate::witness::hit(crate::witness::PBS_ONEWAY_STOP);
                break;
            }

            tile = ft.new_tile;
            trackdir = new_trackdir;

            if first_loop {
                /* Update the start tile after we followed the track the first
                 * time. This is necessary because the track follower can skip
                 * tiles (in stations for example) which means that we might
                 * never visit our original starting tile again. */
                start_tile = tile;
                start_trackdir = trackdir;
                first_loop = false;
            } else if tile == start_tile && trackdir == start_trackdir {
                /* Loop encountered? */
                crate::witness::hit(crate::witness::PBS_LOOP);
                break;
            }
            /* Depot tile? Can't continue. */
            if w.is_rail_depot_tile(tile) {
                break;
            }
            /* Non-pbs signal? Reservation can't continue. */
            if Self::has_non_pbs_signal(&w, tile, trackdir) {
                break;
            }
        }

        crate::witness::hit(crate::witness::PBS_FOLLOW);
        PBSTileInfo {
            tile,
            trackdir,
            okay: false,
        }
    }

    /// Find the best matching vehicle on a tile.
    fn check_trains_on_track(self, info: &mut FindTrainOnTrackInfo, tile: TileIndex) {
        crate::vehicle_func::has_vehicle_on_tile(self.map(), tile, |v| {
            if v.r#type() != crate::vehicle_type::VehicleType::VEH_TRAIN
                || v.vehstatus().test(VehState::Crashed)
            {
                return false;
            }

            let t = crate::train::Handle::from_vehicle(v);
            if t.track() == TrackBits::TRACK_BIT_WORMHOLE
                || has_bit(
                    t.track().to_underlying(),
                    trackdir_to_track(info.res.trackdir).to_underlying(),
                )
            {
                let t = t.first();

                /* ALWAYS return the lowest ID (anti-desync!) */
                if info.best.record.is_null()
                    || (self.0.index)(t.vehicle().shell())
                        < (self.0.index)(info.best.vehicle().shell())
                {
                    if !info.best.record.is_null() {
                        crate::witness::hit(crate::witness::PBS_LOWER_ID);
                    }
                    info.best = t;
                }
            }
            false
        });
    }

    /// Follow a train reservation to the last tile. `train_on_res` is set to a
    /// train we might encounter. Returns the last tile of the reservation or the
    /// current train tile if no reservation present.
    pub(crate) fn follow_train_reservation(
        self,
        v: Handle,
        train_on_res: Option<&mut impl TrainOnRes>,
    ) -> PBSTileInfo {
        let s = self.shared();
        let w = World::new(s);
        native_assert!(self.assertions() => v.vehicle().r#type() == crate::vehicle_type::VehicleType::VEH_TRAIN);

        let tile = v.vehicle().tile();
        let trackdir = crate::train::get_vehicle_trackdir(self.train(), s, v);

        if w.is_rail_depot_tile(tile)
            && (self.0.depot_bits)(tile.base()) == TrackBits::TRACK_BIT_NONE
        {
            return PBSTileInfo {
                tile,
                trackdir,
                okay: false,
            };
        }

        let mut ftoti = FindTrainOnTrackInfo {
            res: self.follow_reservation(
                v.vehicle().owner(),
                crate::rail::get_all_compatible_rail_types(s, v.railtypes()),
                tile,
                trackdir,
                false,
            ),
            best: Handle::NONE,
        };
        ftoti.res.okay = self.is_safe_waiting_position(
            v,
            ftoti.res.tile,
            ftoti.res.trackdir,
            true,
            s.settings().forbid_90_deg(),
        );
        if let Some(train_on_res) = train_on_res {
            let res_tile = ftoti.res.tile;
            self.check_trains_on_track(&mut ftoti, res_tile);
            if !ftoti.best.record.is_null() {
                train_on_res.write(ftoti.best.first());
            }
            if train_on_res.read().record.is_null() && w.is_rail_station_tile(res_tile) {
                /* The target tile is a rail station. The track follower
                 * has stopped on the last platform tile where we haven't
                 * found a train. Also check all previous platform tiles
                 * for a possible train. */
                let diff = self
                    .map()
                    .tile_offs_by_diag_dir(trackdir_to_exitdir(reverse_trackdir(
                        ftoti.res.trackdir,
                    )));
                let mut st_tile = res_tile + diff;
                while train_on_res.read().record.is_null()
                    && w.is_compatible_train_station_tile(st_tile, res_tile)
                {
                    self.check_trains_on_track(&mut ftoti, st_tile);
                    if !ftoti.best.record.is_null() {
                        train_on_res.write(ftoti.best.first());
                    }
                    st_tile += diff;
                }
            }
            if train_on_res.read().record.is_null()
                && is_tile_type(s, res_tile, TileType::MP_TUNNELBRIDGE)
            {
                /* The target tile is a bridge/tunnel, also check the other end tile. */
                self.check_trains_on_track(&mut ftoti, w.get_other_tunnel_bridge_end(res_tile));
                if !ftoti.best.record.is_null() {
                    train_on_res.write(ftoti.best.first());
                    crate::witness::hit(crate::witness::PBS_OTHER_END_TRAIN);
                }
            }
        }
        ftoti.res
    }

    /// Find the train which has reserved a specific path: `tile` is a tile on the
    /// path and `track` a reserved track on it. Returns the vehicle holding the
    /// reservation or no vehicle if the path is stray.
    pub(crate) fn get_train_for_reservation(self, tile: TileIndex, track: Track) -> Handle {
        let s = self.shared();
        let w = World::new(s);
        native_assert!(self.assertions() => self.has_reserved_tracks(tile, track_to_track_bits(track)));
        let mut trackdir = track_to_trackdir(track);

        let rts =
            crate::rail::get_rail_type_info(s, w.get_tile_rail_type(tile)).compatible_railtypes();

        /* Follow the path from tile to both ends, one of the end tiles should
         * have a train on it. We need FollowReservation to ignore one-way signals
         * here, as one of the two search directions will be the "wrong" way. */
        for i in 0..2 {
            // The original's loop increment, `trackdir = ReverseTrackdir(trackdir)`,
            // which also runs after the `continue` below.
            if i == 1 {
                trackdir = reverse_trackdir(trackdir);
                crate::witness::hit(crate::witness::PBS_SECOND_DIRECTION);
            }
            /* If the tile has a one-way block signal in the current trackdir, skip the
             * search in this direction as the reservation can't come from this side.*/
            if (self.0.blocking)(tile.base(), reverse_trackdir(trackdir).to_underlying())
                && !(self.0.has_pbs)(tile.base(), trackdir.to_underlying())
            {
                crate::witness::hit(crate::witness::PBS_SEARCH_ONEWAY_SKIP);
                continue;
            }

            let mut ftoti = FindTrainOnTrackInfo {
                res: self.follow_reservation(w.owner(tile), rts, tile, trackdir, true),
                best: Handle::NONE,
            };
            let res_tile = ftoti.res.tile;

            self.check_trains_on_track(&mut ftoti, res_tile);
            if !ftoti.best.record.is_null() {
                return ftoti.best;
            }

            /* Special case for stations: check the whole platform for a vehicle. */
            if w.is_rail_station_tile(res_tile) {
                let diff = self
                    .map()
                    .tile_offs_by_diag_dir(trackdir_to_exitdir(reverse_trackdir(
                        ftoti.res.trackdir,
                    )));
                let mut st_tile = res_tile + diff;
                while w.is_compatible_train_station_tile(st_tile, res_tile) {
                    self.check_trains_on_track(&mut ftoti, st_tile);
                    if !ftoti.best.record.is_null() {
                        crate::witness::hit(crate::witness::PBS_PLATFORM_TRAIN);
                        return ftoti.best;
                    }
                    st_tile += diff;
                }
            }

            /* Special case for bridges/tunnels: check the other end as well. */
            if is_tile_type(s, res_tile, TileType::MP_TUNNELBRIDGE) {
                self.check_trains_on_track(&mut ftoti, w.get_other_tunnel_bridge_end(res_tile));
                if !ftoti.best.record.is_null() {
                    crate::witness::hit(crate::witness::PBS_OTHER_END_TRAIN);
                    return ftoti.best;
                }
            }
        }

        crate::witness::hit(crate::witness::PBS_STRAY);
        Handle::NONE
    }

    /// `ft.new_td_bits &= DiagdirReachesTrackdirs(ft.exitdir)`, then
    /// `if (Rail90DegTurnDisallowed(..)) ft.new_td_bits &= ~TrackdirCrossesTrackdirs(trackdir)`:
    /// the reachable tracks of `IsSafeWaitingPosition` and `IsWaitingPositionFree`.
    fn mask_reachable_tracks(self, ft: &mut CFollowTrackT, trackdir: Trackdir, forbid_90deg: bool) {
        ft.new_td_bits &= diagdir_reaches_trackdirs(ft.exitdir);
        let w = World::new(self.shared());
        if (self.0.rail90)(
            w.get_tile_rail_type(ft.old_tile).to_underlying(),
            w.get_tile_rail_type(ft.new_tile).to_underlying(),
            forbid_90deg,
        ) {
            ft.new_td_bits &= !trackdir_crosses_trackdirs(trackdir);
        }
    }

    /// Determine whether a certain track on a tile is a safe position to end a path.
    /// `include_line_end` says whether end-of-line tiles are considered safe, and
    /// `forbid_90deg` forbids trains to make 90 degree turns.
    pub(crate) fn is_safe_waiting_position(
        self,
        v: Handle,
        tile: TileIndex,
        trackdir: Trackdir,
        include_line_end: bool,
        forbid_90deg: bool,
    ) -> bool {
        let s = self.shared();
        let w = World::new(s);
        if w.is_rail_depot_tile(tile) {
            return true;
        }

        /* For non-pbs signals, stop on the signal tile. */
        if Self::has_non_pbs_signal(&w, tile, trackdir) {
            return true;
        }

        /* Check next tile. For performance reasons, we check for 90 degree turns ourself. */
        let mut ft = CFollowTrackT::vehicle(
            TransportType::TRANSPORT_RAIL,
            Some(v.vehicle()),
            crate::rail::get_all_compatible_rail_types(s, v.railtypes()),
            true,
        );

        /* End of track? */
        if !ft.follow(s, tile, trackdir) {
            /* Last tile of a terminus station is a safe position. */
            if include_line_end {
                crate::witness::hit(crate::witness::PBS_SAFE_LINE_END);
                return true;
            }
        }

        /* Check for reachable tracks. */
        self.mask_reachable_tracks(&mut ft, trackdir, forbid_90deg);
        if ft.new_td_bits == TrackdirBits::TRACKDIR_BIT_NONE {
            return include_line_end;
        }

        if ft.new_td_bits != TrackdirBits::TRACKDIR_BIT_NONE
            && TrackdirBits::from_underlying(kill_first_bit_u16(ft.new_td_bits.to_underlying()))
                == TrackdirBits::TRACKDIR_BIT_NONE
        {
            let td = find_first_trackdir(ft.new_td_bits);
            /* PBS signal on next trackdir? Safe position. */
            if (self.0.has_pbs)(ft.new_tile.base(), td.to_underlying()) {
                crate::witness::hit(crate::witness::PBS_SAFE_PBS);
                return true;
            }
            /* One-way PBS signal against us? Safe if end-of-line is allowed. */
            if is_tile_type(s, ft.new_tile, TileType::MP_RAILWAY)
                && w.has_signal_on_trackdir(ft.new_tile, reverse_trackdir(td))
                && w.get_signal_type(ft.new_tile, trackdir_to_track(td))
                    == SignalType::SIGTYPE_PBS_ONEWAY
            {
                crate::witness::hit(crate::witness::PBS_SAFE_OPPOSING_PBS);
                return include_line_end;
            }
        }

        false
    }

    /// Check if a safe position is free; `forbid_90deg` forbids trains to make
    /// 90 degree turns.
    pub(crate) fn is_waiting_position_free(
        self,
        v: Handle,
        tile: TileIndex,
        trackdir: Trackdir,
        forbid_90deg: bool,
    ) -> bool {
        let s = self.shared();
        let track = trackdir_to_track(trackdir);
        let reserved = self.get_reserved_trackbits(tile);

        /* Tile reserved? Can never be a free waiting position. */
        if track_overlaps_tracks(reserved, track) {
            crate::witness::hit(crate::witness::PBS_OVERLAP);
            return false;
        }

        /* Not reserved and depot or not a pbs signal -> free. */
        let w = World::new(s);
        if w.is_rail_depot_tile(tile) {
            return true;
        }
        if w.is_tile_type(tile, TileType::MP_RAILWAY)
            && w.has_signal_on_trackdir(tile, trackdir)
            && !crate::rail_map::is_pbs_signal(w.get_signal_type(tile, track))
        {
            return true;
        }

        /* Check the next tile, it has to be free as well. Do not filter for compatible railtypes
         * to make sure we never accidentally join up reservations. */
        let mut ft = CFollowTrackT::vehicle(
            TransportType::TRANSPORT_RAIL,
            Some(v.vehicle()),
            RailTypes::EMPTY,
            true,
        );

        if !ft.follow(s, tile, trackdir) {
            return true;
        }

        /* Check for reachable tracks. */
        self.mask_reachable_tracks(&mut ft, trackdir, forbid_90deg);

        !self.has_reserved_tracks(ft.new_tile, trackdir_bits_to_track_bits(ft.new_td_bits))
    }
}

/// # Safety
/// The service tables and native world remain live for this synchronous call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_pbs_reserved(s: *const PbsServices, tile: u32) -> u8 {
    Pbs(unsafe { &*s })
        .get_reserved_trackbits(TileIndex::from_base(tile))
        .to_underlying()
}
/// # Safety
/// Same synchronous service/world contract; platform has the source preconditions.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_pbs_platform(
    s: *const PbsServices,
    tile: u32,
    dir: u8,
    b: bool,
) {
    Pbs(unsafe { &*s }).set_rail_station_platform_reservation(
        TileIndex::from_base(tile),
        DiagDirection::from_underlying(dir),
        b,
    );
}
/// # Safety
/// Same synchronous service/world contract; track has the source preconditions.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_pbs_try_reserve_abi(
    s: *const PbsServices,
    tile: u32,
    track: u8,
    trigger: bool,
) -> u8 {
    u8::from(Pbs(unsafe { &*s }).try_reserve_rail_track(
        TileIndex::from_base(tile),
        Track::from_underlying(track),
        trigger,
    ))
}
/// # Safety
/// Same synchronous service/world contract; track has the source preconditions.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_pbs_unreserve(s: *const PbsServices, tile: u32, track: u8) {
    Pbs(unsafe { &*s })
        .unreserve_rail_track(TileIndex::from_base(tile), Track::from_underlying(track));
}
/// # Safety
/// Live serialized train and service tables outlive the synchronous call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_pbs_follow_train(
    s: *const PbsServices,
    v: Handle,
    output: *mut TrainOutput,
) -> PBSTileInfoRecord {
    let pbs = Pbs(unsafe { &*s });
    let mut train_on_res = NativeTrainOnRes { pbs, output };
    let res = pbs.follow_train_reservation(v, (!output.is_null()).then_some(&mut train_on_res));
    res.to_ffi(Handle::NONE)
}
/// # Safety
/// Live world and tables; source requires a reserved track on this tile.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_pbs_train_for(
    s: *const PbsServices,
    tile: u32,
    track: u8,
) -> Handle {
    Pbs(unsafe { &*s })
        .get_train_for_reservation(TileIndex::from_base(tile), Track::from_underlying(track))
}
/// # Safety
/// Live train and tables; original tile and trackdir preconditions apply.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_pbs_safe_abi(
    s: *const PbsServices,
    v: Handle,
    tile: u32,
    td: u8,
    end: bool,
    no90: bool,
) -> u8 {
    u8::from(Pbs(unsafe { &*s }).is_safe_waiting_position(
        v,
        TileIndex::from_base(tile),
        Trackdir::from_underlying(td),
        end,
        no90,
    ))
}
/// # Safety
/// Live train and tables; original tile and trackdir preconditions apply.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_pbs_free_abi(
    s: *const PbsServices,
    v: Handle,
    tile: u32,
    td: u8,
    no90: bool,
) -> u8 {
    u8::from(Pbs(unsafe { &*s }).is_waiting_position_free(
        v,
        TileIndex::from_base(tile),
        Trackdir::from_underlying(td),
        no90,
    ))
}

/// Transient endpoint observation for the default unchanged-body gap check.
/// # Safety
/// Live serialized world/tables and original track follower preconditions.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_pbs_follow(
    s: *const PbsServices,
    owner: u8,
    types: u64,
    tile: u32,
    td: u8,
) -> PBSTileInfoRecord {
    Pbs(unsafe { &*s })
        .follow_reservation(
            crate::company_type::CompanyID::from_base(owner),
            RailTypes::from_base(types),
            TileIndex::from_base(tile),
            Trackdir::from_underlying(td),
            false,
        )
        .to_ffi(Handle::NONE)
}

/// Opaque native output slot, never dereferenced or borrowed by Rust.
#[repr(C)]
pub struct TrainOutput {
    _private: [u8; 0],
}
/// The `train_on_res` slot of `FollowTrainReservation`, read and written only
/// where the original reads and writes `*train_on_res`.
pub(crate) trait TrainOnRes {
    fn read(&self) -> Handle;
    fn write(&mut self, value: Handle);
}
impl TrainOnRes for Handle {
    fn read(&self) -> Handle {
        *self
    }
    fn write(&mut self, value: Handle) {
        *self = value;
    }
}
/// The native caller's `Vehicle **` slot, through the facade's two leaves.
struct NativeTrainOnRes<'a> {
    pbs: Pbs<'a>,
    output: *mut TrainOutput,
}
impl TrainOnRes for NativeTrainOnRes<'_> {
    fn read(&self) -> Handle {
        (self.pbs.0.read_train_on_res)(self.output)
    }
    fn write(&mut self, value: Handle) {
        (self.pbs.0.write_train_on_res)(self.output, value);
    }
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDPbsTileInfo" ["probe"] => PBSTileInfoRecord {
        tile,
        other,
        td,
        okay,
    };
    "OpenTTDPbsServices" ["probe"] => PbsServices {
        shared,
        rail,
        train,
        depot_bits,
        try_track,
        unreserve_track,
        show_reservation,
        station,

        read_train_on_res,
        write_train_on_res,
        assertions,
        handle,
        rail90,
        blocking,
        has_pbs,
        index,
    };
}

#[cfg(test)]
mod tests {
    use super::{PbsServices, TrainOutput, openttd_rust_pbs_follow_train};
    use crate::map_func::fixture::TestMap;
    use crate::tile_type::{TileIndex, TileType};
    use crate::track_type::{TrackBits, Trackdir};
    use crate::train::Handle;
    use std::ffi::c_void;
    use std::ptr;

    extern "C" fn no_depot_bits(_: u32) -> TrackBits {
        TrackBits::TRACK_BIT_NONE
    }

    /// `FollowTrainReservation` returns at a rail depot with no reserved depot
    /// bits before it reads or writes `*train_on_res`: the slot's bytes stay
    /// null, and the result is the train's own tile and trackdir, not okay.
    /// The table's slot services are unreachable, so a read or write fails here.
    #[test]
    #[expect(
        unsafe_code,
        reason = "calls the export over the test's own tables and slot"
    )]
    fn depot_early_return_does_not_read_or_write_train_on_res() {
        let mut map = TestMap::new(6, 6);
        let depot = TileIndex::from_base(23);
        map.set_tile_type(depot, TileType::MP_RAILWAY);
        map.set_m5(depot, 3 << 6);
        let pbs = PbsServices {
            shared: map.shared(),
            train: &crate::test_tables::TRAIN_LEAVES,
            depot_bits: no_depot_bits,
            ..crate::test_tables::PBS
        };
        let mut state = crate::train_state::State {
            track: TrackBits::TRACK_BIT_X,
            ..Default::default()
        };
        let record = crate::vehicle_base::VehicleRecord::new(
            ptr::null_mut(),
            crate::vehicle_type::VehicleType::VEH_TRAIN,
        );
        // SAFETY: The fresh record is exclusive to this test.
        unsafe {
            (*record).tile = depot;
            (*record).direction = crate::direction_type::Direction::DIR_NE;
            (*record).train = &raw mut state;
        }
        let mut other: *mut c_void = ptr::null_mut();
        // SAFETY: The tables, the record and the slot outlive the call.
        let result = unsafe {
            openttd_rust_pbs_follow_train(
                &raw const pbs,
                Handle {
                    record,
                    owner: &raw mut state,
                },
                (&raw mut other).cast::<TrainOutput>(),
            )
        };
        // SAFETY: The record came from `VehicleRecord::new` and is released once.
        unsafe { crate::vehicle_base::VehicleRecord::delete(record) };
        assert_eq!(result.tile, 23);
        assert_eq!(result.td, Trackdir::TRACKDIR_X_NE.to_underlying());
        assert_eq!(result.okay, 0);
        assert!(other.is_null());
    }
}
