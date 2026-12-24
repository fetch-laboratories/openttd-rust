/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! PBS support routines (`pbs.cpp`, `pbs.h`). The map is read and
//! written in place; [`PbsServices`] reaches the train table and the operations still
//! in C++. No world reference survives a call.
// The `switch` cases keep the original's `if` inside each `case`.
#![allow(unsafe_code, clippy::collapsible_match)]
use crate::base_station_base::BaseStation;
use crate::bitmath_func::{has_bit, kill_first_bit_u16};
use crate::cargo_type::CargoType;
use crate::company_type::Owner;
use crate::direction_func::diag_dir_to_axis;
use crate::direction_type::DiagDirection;
use crate::follow_track::CFollowTrackT;
use crate::map_func::World;
use crate::rail_type::RailTypes;
use crate::services::Services;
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
    pub train: *const crate::train::Leaves,
    pub show_reservation: extern "C" fn() -> bool,
    pub assertions: bool,
    pub rail90: extern "C" fn(u8, u8, bool) -> bool,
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
    pub(crate) fn shared(self) -> &'a Services {
        // SAFETY: tables have process lifetime; they contain operations, no world borrows.
        unsafe { &*self.0.shared }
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
                    return w.get_depot_reservation_track_bits(t);
                }
                if w.is_plain_rail(t) {
                    return w.get_rail_reservation_track_bits(t);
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
                    return w.try_reserve_track(tile, t);
                }
                if w.is_rail_depot(tile) && !w.has_depot_reservation(tile) {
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
                        let st = BaseStation::get_by_tile(&w, tile);
                        crate::newgrf_station::trigger_station_randomisation(
                            st,
                            tile,
                            StationRandomTrigger::PathReservation,
                            CargoType::INVALID_CARGO,
                        );
                        crate::newgrf_station::trigger_station_animation(
                            st,
                            tile,
                            StationAnimationTrigger::PathReservation,
                            CargoType::INVALID_CARGO,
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
                    w.unreserve_track(tile, t);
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
            if !ignore_oneway && w.has_oneway_signal_blocking_trackdir(ft.new_tile, new_trackdir) {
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
                if info.best.record.is_null() || t.vehicle().index() < info.best.vehicle().index() {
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
            && w.get_depot_reservation_track_bits(tile) == TrackBits::TRACK_BIT_NONE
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
            if w.has_oneway_signal_blocking_trackdir(tile, reverse_trackdir(trackdir))
                && !w.has_pbs_signal_on_trackdir(tile, trackdir)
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
            if w.has_pbs_signal_on_trackdir(ft.new_tile, td) {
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
crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDPbsServices" ["probe"] => PbsServices {
        shared,
        train,
        show_reservation,
        assertions,
        rail90,
    };
}

#[cfg(test)]
mod tests {
    use super::{PBSTileInfo, Pbs, PbsServices, TrainOnRes};
    use crate::company_type::{CompanyID, Owner};
    use crate::depot_type::DepotID;
    use crate::direction_type::{Axis, DiagDirection};
    use crate::map_func::World;
    use crate::map_func::fixture::TestMap;
    use crate::rail_type::{RailType, RailTypes};
    use crate::signal_func::{signal_along_trackdir, signal_on_track};
    use crate::signal_type::SignalType;
    use crate::station_type::StationID;
    use crate::test_kit::{TestStations, leak};
    use crate::tile_type::{TileIndex, TileType};
    use crate::track_func::track_to_track_bits;
    use crate::track_type::{Track, TrackBits, Trackdir};
    use crate::train::Handle;
    use crate::vehicle::occupancy::fixture::TestTrains;
    use std::cell::Cell;

    const OWNER: Owner = CompanyID::from_base(0);
    const RAIL: RailType = RailType::RAILTYPE_RAIL;
    const NE: Trackdir = Trackdir::TRACKDIR_X_NE;
    const SW: Trackdir = Trackdir::TRACKDIR_X_SW;

    /// The tile at `x`, `y` of the 64 by 64 test map.
    const fn at(x: u32, y: u32) -> TileIndex {
        TileIndex::from_base(y * 64 + x)
    }
    /// A tile of the line along the X axis, on which north-east is a smaller `x`.
    const fn line(x: u32) -> TileIndex {
        at(x, 10)
    }

    thread_local! {
        /// The table of this thread's last [`Rails`].
        static INSTALLED: Cell<*const PbsServices> = const { Cell::new(std::ptr::null()) };
    }

    /// A map of clear land with trains; every rail type is compatible with plain rail.
    struct Rails {
        map: TestMap,
        pbs: &'static PbsServices,
        trains: TestTrains,
        _stations: TestStations,
        _lock: std::sync::MutexGuard<'static, ()>,
    }
    impl Rails {
        fn new() -> Self {
            extern "C" fn rail_type_info(_: RailType) -> *const crate::rail::RailTypeInfo {
                std::ptr::dangling()
            }
            extern "C" fn one_rail_type(_: *const crate::rail::RailTypeInfo) -> u64 {
                1
            }
            /// `Rail90DegTurnDisallowed` of two types without a rule of their own.
            extern "C" fn rail90(_: u8, _: u8, def: bool) -> bool {
                def
            }
            extern "C" fn pbs_services(_: *const crate::services::Services) -> *const PbsServices {
                INSTALLED.get()
            }
            static FORBID_90_DEG: bool = false;
            let lock = crate::town::tests::GLOBAL_LOCK
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let mut stations = TestStations::new();
            stations.add(StationID::from_base(1), |_| {});
            let map = TestMap::new(6, 6).with_shared(|s| {
                s.station_pool = stations.slot();
                s.movement = leak(crate::test_tables::MOVEMENT);
                s.pbs_services = pbs_services;
                s.mark_dirty = crate::test_tables::noop1;
                s.rail_type_info = rail_type_info;
                s.rail_type_compatible_railtypes = one_rail_type;
                s.settings = leak(crate::settings_type::SettingAddresses {
                    forbid_90_deg: &raw const FORBID_90_DEG,
                    ..crate::settings_type::SettingAddresses::NULL
                });
            });
            let pbs: &'static PbsServices = leak(PbsServices {
                shared: leak(*map.shared()),
                train: &crate::test_tables::TRAIN_LEAVES,
                show_reservation: crate::test_tables::const_false0,
                assertions: true,
                rail90,
            });
            INSTALLED.set(pbs);
            let trains = TestTrains::new(map.shared().map());
            Self {
                map,
                pbs,
                trains,
                _stations: stations,
                _lock: lock,
            }
        }
        fn pbs(&self) -> Pbs<'static> {
            Pbs(self.pbs)
        }
        fn world<R>(&self, f: impl FnOnce(&World<'_>) -> R) -> R {
            self.map.with_world(f)
        }
        /// Plain rail with `tracks` on `tile`, of which `reserved` is reserved.
        fn rail(&self, tile: TileIndex, tracks: TrackBits, reserved: TrackBits) {
            self.world(|w| {
                w.make_rail_normal(tile, OWNER, tracks, RAIL);
                w.set_track_reservation(tile, reserved);
            });
        }
        /// Reserved plain rail on the line from `from` to `to`.
        fn reserved_line(&self, from: u32, to: u32) {
            for x in from..=to {
                self.rail(line(x), TrackBits::TRACK_BIT_X, TrackBits::TRACK_BIT_X);
            }
        }
        /// Signals of `kind` on `track`, present for the trackdirs of `present`.
        fn signals(&self, tile: TileIndex, track: Track, kind: SignalType, present: u8) {
            self.world(|w| {
                w.set_has_signals(tile, true);
                w.set_signal_type(tile, track, kind);
                w.set_present_signals(tile, u32::from(present));
            });
        }
        /// Station `id`'s platform along the line from `from` to `to`, with the tiles of
        /// `reserved` reserved.
        fn platform(&self, id: u16, from: u32, to: u32, reserved: &[u32]) {
            self.world(|w| {
                for x in from..=to {
                    let id = StationID::from_base(id);
                    w.make_rail_station(line(x), OWNER, id, Axis::AXIS_X, 0, RAIL);
                    w.set_rail_station_reservation(line(x), reserved.contains(&x));
                }
            });
        }
        /// `FollowReservation` for company 0 and plain rail: the end's tile and trackdir.
        fn follow(
            &self,
            tile: TileIndex,
            td: Trackdir,
            ignore_oneway: bool,
        ) -> (TileIndex, Trackdir) {
            let types = RailTypes::from_base(1);
            let end = self
                .pbs()
                .follow_reservation(OWNER, types, tile, td, ignore_oneway);
            assert!(!end.okay);
            (end.tile, end.trackdir)
        }
        /// `GetTrainForReservation` on the line: the train's index.
        fn holder(&self, x: u32) -> Option<u32> {
            let v = self
                .pbs()
                .get_train_for_reservation(line(x), Track::TRACK_X);
            (!v.record.is_null()).then(|| v.vehicle().index().base())
        }
    }

    /// `FollowTrainReservation` returns at a rail depot with no reserved depot
    /// bits before it reads or writes `*train_on_res`; the result is the train's own tile and
    /// trackdir, not okay.
    #[test]
    fn depot_early_return_does_not_read_or_write_train_on_res() {
        struct Unreachable;
        impl TrainOnRes for Unreachable {
            fn read(&self) -> Handle {
                unreachable!("read *train_on_res")
            }
            fn write(&mut self, _: Handle) {
                unreachable!("wrote *train_on_res")
            }
        }
        let mut rails = Rails::new();
        let depot = TileIndex::from_base(23);
        rails.map.set_tile_type(depot, TileType::MP_RAILWAY);
        rails.map.set_m5(depot, 3 << 6);
        let train = rails.trains.add(1, depot, TrackBits::TRACK_BIT_X);
        let end = rails
            .pbs()
            .follow_train_reservation(train, Some(&mut Unreachable));
        assert_eq!((end.tile, end.trackdir, end.okay), (depot, NE, false));
    }

    /// A reservation ends on its last reserved tile, or where it starts when that is not
    /// reserved. A platform's reservation may end inside it; the middle of a bridge or tunnel
    /// is skipped; a depot, a block signal and the start of a loop end it.
    #[test]
    fn a_reservation_is_followed_to_its_end() {
        let rails = Rails::new();
        rails.reserved_line(17, 30);
        rails.rail(line(16), TrackBits::TRACK_BIT_X, TrackBits::TRACK_BIT_NONE);
        assert_eq!(rails.follow(line(30), NE, false), (line(17), NE));
        assert_eq!(rails.follow(line(17), SW, false), (line(30), SW));
        assert_eq!(rails.follow(line(16), SW, false), (line(16), SW));

        // Three platform tiles, of which the first two, all, or only the last are reserved.
        rails.platform(1, 22, 24, &[23, 24]);
        assert_eq!(rails.follow(line(30), NE, false), (line(23), NE));
        rails.platform(1, 22, 24, &[22, 23, 24]);
        assert_eq!(rails.follow(line(30), NE, false), (line(17), NE));
        rails.platform(1, 22, 24, &[]);
        assert_eq!(rails.follow(line(30), NE, false), (line(25), NE));

        for bridge in [false, true] {
            rails.world(|w| {
                for (x, dir) in [
                    (24, DiagDirection::DIAGDIR_NE),
                    (22, DiagDirection::DIAGDIR_SW),
                ] {
                    if bridge {
                        w.make_rail_bridge_ramp(line(x), OWNER, 0, dir, RAIL);
                    } else {
                        w.make_rail_tunnel(line(x), OWNER, dir, RAIL);
                    }
                    w.set_tunnel_bridge_reservation(line(x), true);
                }
            });
            // The rail between the ends is not theirs: it plays no part.
            rails.rail(line(23), TrackBits::TRACK_BIT_X, TrackBits::TRACK_BIT_NONE);
            assert_eq!(
                rails.follow(line(30), NE, false),
                (line(17), NE),
                "{bridge}"
            );
            rails.world(|w| w.set_tunnel_bridge_reservation(line(22), false));
            assert_eq!(
                rails.follow(line(30), NE, false),
                (line(24), NE),
                "{bridge}"
            );
        }

        rails.reserved_line(17, 30);
        rails.world(|w| {
            w.make_rail_depot(
                line(20),
                OWNER,
                DepotID::from_base(0),
                DiagDirection::DIAGDIR_SW,
                RAIL,
            );
            w.set_depot_reservation(line(20), true);
        });
        assert_eq!(rails.follow(line(30), NE, false), (line(20), NE));

        // Four corners: the first step sets the start, so the loop ends on the second tile.
        for (tile, track) in [
            (at(20, 20), Track::TRACK_LOWER),
            (at(21, 20), Track::TRACK_RIGHT),
            (at(21, 21), Track::TRACK_UPPER),
            (at(20, 21), Track::TRACK_LEFT),
        ] {
            let bits = track_to_track_bits(track);
            rails.rail(tile, bits, bits);
        }
        assert_eq!(
            rails.follow(at(20, 20), Trackdir::TRACKDIR_LOWER_W, false),
            (at(21, 20), Trackdir::TRACKDIR_RIGHT_S)
        );
    }

    /// A signal only against the path ends the reservation before it, whatever its type but
    /// the two-way path signal, unless one-way signals are ignored. A block signal along the
    /// path ends it on the signal; a path signal does not.
    #[test]
    fn signals_end_a_reservation() {
        let along = signal_along_trackdir(NE);
        let against = signal_along_trackdir(SW);
        for (kind, present, end, ignoring) in [
            (SignalType::SIGTYPE_BLOCK, against, 21, 17),
            (SignalType::SIGTYPE_PBS_ONEWAY, against, 21, 17),
            (SignalType::SIGTYPE_PBS, against, 17, 17),
            (SignalType::SIGTYPE_BLOCK, along, 20, 20),
            (SignalType::SIGTYPE_COMBO, along | against, 20, 20),
            (SignalType::SIGTYPE_PBS, along, 17, 17),
            (SignalType::SIGTYPE_PBS_ONEWAY, along, 17, 17),
        ] {
            let rails = Rails::new();
            rails.reserved_line(17, 30);
            rails.signals(line(20), Track::TRACK_X, kind, present);
            let ends = [false, true].map(|ignore| rails.follow(line(30), NE, ignore).0);
            assert_eq!(ends, [line(end), line(ignoring)], "{kind:?} {present:#x}");
        }
    }

    /// The train that holds a reservation stands on either end of it: the lowest index of
    /// several, anywhere on a platform, or at the other end of a bridge or tunnel. A crashed
    /// train and a train on another track hold none.
    #[test]
    fn the_train_of_a_reservation_is_found_at_either_end() {
        let mut rails = Rails::new();
        let x = TrackBits::TRACK_BIT_X;
        rails.reserved_line(17, 30);
        assert_eq!(rails.holder(20), None);
        for index in [5, 3, 9] {
            rails
                .trains
                .add(index, line(17), TrackBits::TRACK_BIT_WORMHOLE);
        }
        assert_eq!(rails.holder(20), Some(3));
        rails.trains.clear();
        rails.trains.add(8, line(30), x);
        assert_eq!(rails.holder(20), Some(8));
        rails.trains.add(9, line(17), TrackBits::TRACK_BIT_Y);
        assert_eq!(rails.holder(20), Some(8));
        // `TrackToTrackdir` leads north-east, which is searched first.
        let ahead = rails.trains.add(9, line(17), x);
        assert_eq!(rails.holder(20), Some(9));
        ahead
            .vehicle()
            .set_vehstatus(crate::vehicle_base::VehStates::from_element(
                crate::vehicle_base::VehState::Crashed,
            ));
        assert_eq!(rails.holder(20), Some(8));
        rails.trains.clear();

        rails.platform(1, 17, 19, &[19]);
        rails.trains.add(4, line(18), x);
        assert_eq!(rails.holder(25), None);
        rails.platform(1, 17, 19, &[17, 18, 19]);
        assert_eq!(rails.holder(25), Some(4));
        rails.trains.clear();

        for bridge in [false, true] {
            rails.world(|w| {
                for (x, dir) in [
                    (19, DiagDirection::DIAGDIR_NE),
                    (17, DiagDirection::DIAGDIR_SW),
                ] {
                    if bridge {
                        w.make_rail_bridge_ramp(line(x), OWNER, 0, dir, RAIL);
                    } else {
                        w.make_rail_tunnel(line(x), OWNER, dir, RAIL);
                    }
                }
                w.set_tunnel_bridge_reservation(line(19), true);
            });
            rails.trains.add(6, line(17), TrackBits::TRACK_BIT_WORMHOLE);
            assert_eq!(rails.holder(25), Some(6), "{bridge}");
            assert_eq!(rails.holder(19), Some(6), "{bridge}");
            rails.trains.clear();
        }
    }

    /// The path cannot come from beyond a one-way block signal, so that side is not searched;
    /// a path signal does not hide it.
    #[test]
    fn a_blocking_signal_hides_the_train_beyond_it() {
        for (kind, present, train) in [
            (SignalType::SIGTYPE_BLOCK, signal_along_trackdir(NE), 7),
            (SignalType::SIGTYPE_BLOCK, signal_along_trackdir(SW), 2),
            (SignalType::SIGTYPE_PBS_ONEWAY, signal_along_trackdir(NE), 2),
        ] {
            let mut rails = Rails::new();
            rails.reserved_line(17, 30);
            rails.signals(line(20), Track::TRACK_X, kind, present);
            rails.trains.add(2, line(17), TrackBits::TRACK_BIT_X);
            rails.trains.add(7, line(30), TrackBits::TRACK_BIT_X);
            assert_eq!(rails.holder(20), Some(train), "{kind:?} {present:#x}");
        }
    }

    /// `FollowTrainReservation` returns the end of the train's own path and whether it may wait
    /// there, and the other train that already stands on it.
    #[test]
    fn a_train_follows_its_own_reservation_to_another_train() {
        let mut rails = Rails::new();
        let train = rails.trains.add(5, line(30), TrackBits::TRACK_BIT_X);
        let follow = |rails: &Rails| {
            let mut other = Handle::NONE;
            let PBSTileInfo {
                tile,
                trackdir,
                okay,
            } = rails
                .pbs()
                .follow_train_reservation(train, Some(&mut other));
            let other = (!other.record.is_null()).then(|| other.vehicle().index().base());
            (tile, trackdir, okay, other)
        };
        rails.reserved_line(17, 30);
        // Nothing follows tile 17: the end of the line is safe.
        assert_eq!(follow(&rails), (line(17), NE, true, None));
        rails.rail(line(16), TrackBits::TRACK_BIT_X, TrackBits::TRACK_BIT_NONE);
        assert_eq!(follow(&rails), (line(17), NE, false, None));
        rails.trains.add(2, line(17), TrackBits::TRACK_BIT_X);
        assert_eq!(follow(&rails), (line(17), NE, false, Some(2)));

        // The far end of the platform or bridge that the path ends on is searched too.
        rails.rail(line(20), TrackBits::TRACK_BIT_X, TrackBits::TRACK_BIT_NONE);
        rails.platform(1, 21, 23, &[21, 22, 23]);
        rails.trains.add(3, line(23), TrackBits::TRACK_BIT_X);
        assert_eq!(follow(&rails), (line(21), NE, false, Some(3)));
        rails.reserved_line(24, 26);
        rails.world(|w| {
            w.make_rail_bridge_ramp(line(25), OWNER, 0, DiagDirection::DIAGDIR_NE, RAIL);
            w.make_rail_bridge_ramp(line(23), OWNER, 0, DiagDirection::DIAGDIR_SW, RAIL);
            w.set_tunnel_bridge_reservation(line(25), true);
        });
        assert_eq!(follow(&rails).0, line(25));
        assert_eq!(follow(&rails).3, Some(3));
    }

    /// A safe waiting position: a depot, a block signal, or a tile before a path signal; before
    /// a one-way path signal against the train and at the end of the line only where line ends
    /// count. Forbidding 90 degree turns turns a corner into a line end.
    #[test]
    fn a_position_is_safe_before_a_path_signal_or_at_a_line_end() {
        let mut rails = Rails::new();
        let train = rails.trains.add(1, line(30), TrackBits::TRACK_BIT_X);
        let safe = |rails: &Rails, tile, td| {
            [(false, false), (true, false), (false, true), (true, true)].map(|(end, no90)| {
                rails
                    .pbs()
                    .is_safe_waiting_position(train, tile, td, end, no90)
            })
        };
        let line_end = [false, true, false, true];
        rails.reserved_line(17, 30);
        assert_eq!(safe(&rails, line(20), NE), [false; 4]);
        assert_eq!(safe(&rails, line(17), NE), line_end);

        let along = signal_along_trackdir(NE);
        let against = signal_along_trackdir(SW);
        for (kind, present, on, before) in [
            (SignalType::SIGTYPE_BLOCK, along, [true; 4], [false; 4]),
            (SignalType::SIGTYPE_PBS, along, [false; 4], [true; 4]),
            (SignalType::SIGTYPE_PBS, against, [false; 4], [false; 4]),
            (SignalType::SIGTYPE_PBS_ONEWAY, along, [false; 4], [true; 4]),
            // The follower cannot pass it, yet the tile before it is a line end.
            (
                SignalType::SIGTYPE_PBS_ONEWAY,
                against,
                [false; 4],
                line_end,
            ),
        ] {
            rails.reserved_line(17, 30);
            rails.signals(line(20), Track::TRACK_X, kind, present);
            assert_eq!(safe(&rails, line(20), NE), on, "on {kind:?} {present:#x}");
            assert_eq!(
                safe(&rails, line(21), NE),
                before,
                "before {kind:?} {present:#x}"
            );
        }

        rails.world(|w| {
            let id = DepotID::from_base(0);
            w.make_rail_depot(line(20), OWNER, id, DiagDirection::DIAGDIR_SW, RAIL);
        });
        assert_eq!(safe(&rails, line(20), NE), [true; 4]);

        let td = Trackdir::TRACKDIR_LOWER_W;
        let lower = TrackBits::TRACK_BIT_LOWER;
        rails.rail(at(20, 20), lower, lower);
        rails.rail(
            at(21, 20),
            TrackBits::TRACK_BIT_RIGHT,
            TrackBits::TRACK_BIT_NONE,
        );
        assert_eq!(safe(&rails, at(20, 20), td), [false, false, false, true]);
        let right = Trackdir::TRACKDIR_RIGHT_S;
        rails.signals(
            at(21, 20),
            Track::TRACK_RIGHT,
            SignalType::SIGTYPE_PBS,
            signal_along_trackdir(right),
        );
        assert_eq!(safe(&rails, at(20, 20), td), [true, true, false, true]);
    }

    /// A free waiting position is not reserved itself, nor is any track the train could take
    /// from it, unless a depot or a block signal holds it there. A 90 degree turn that is
    /// forbidden is no such track.
    #[test]
    fn a_position_is_free_unless_it_or_the_next_track_is_reserved() {
        let mut rails = Rails::new();
        let train = rails.trains.add(1, line(30), TrackBits::TRACK_BIT_X);
        let free = |rails: &Rails, tile, td| {
            [false, true].map(|no90| rails.pbs().is_waiting_position_free(train, tile, td, no90))
        };
        let (x, none) = (TrackBits::TRACK_BIT_X, TrackBits::TRACK_BIT_NONE);
        for (own, next, expected) in [
            (none, none, true),
            (x, none, false),
            (none, x, false),
            (x, x, false),
        ] {
            rails.rail(line(20), x, own);
            rails.rail(line(19), x, next);
            assert_eq!(free(&rails, line(20), NE), [expected; 2]);
        }
        // The end of the line, on clear land.
        rails.rail(line(20), x, none);
        rails.world(|w| w.make_clear(line(19), crate::clear_map::ClearGround::CLEAR_GRASS, 3));
        assert_eq!(free(&rails, line(20), NE), [true; 2]);

        rails.rail(line(19), x, x);
        let both = signal_on_track(Track::TRACK_X);
        rails.signals(line(20), Track::TRACK_X, SignalType::SIGTYPE_BLOCK, both);
        assert_eq!(free(&rails, line(20), NE), [true; 2]);
        rails.signals(line(20), Track::TRACK_X, SignalType::SIGTYPE_PBS, both);
        assert_eq!(free(&rails, line(20), NE), [false; 2]);
        rails.world(|w| {
            let id = DepotID::from_base(0);
            w.make_rail_depot(line(20), OWNER, id, DiagDirection::DIAGDIR_NE, RAIL);
        });
        assert_eq!(free(&rails, line(20), NE), [true; 2]);

        rails.rail(at(20, 20), TrackBits::TRACK_BIT_LOWER, none);
        let right = TrackBits::TRACK_BIT_RIGHT;
        rails.rail(at(21, 20), right, right);
        let td = Trackdir::TRACKDIR_LOWER_W;
        assert_eq!(free(&rails, at(20, 20), td), [false, true]);
    }

    /// A platform is reserved and released whole from its first tile in the given direction,
    /// each tile marked after its write; the next station's tiles are not touched.
    #[test]
    fn a_platform_is_reserved_from_either_end() {
        thread_local! {
            static MARKED: Cell<[u32; 3]> = const { Cell::new([0; 3]) };
        }
        extern "C" fn mark(tile: u32) {
            let [_, a, b] = MARKED.get();
            MARKED.set([a, b, tile]);
        }
        let mut rails = Rails::new();
        rails.platform(1, 20, 22, &[]);
        rails.platform(2, 23, 24, &[]);
        rails.pbs = leak(PbsServices {
            shared: leak(crate::services::Services {
                mark_dirty: mark,
                ..*rails.map.shared()
            }),
            ..*rails.pbs
        });
        let reserved = |rails: &Rails| {
            rails.world(|w| [20, 21, 22, 23, 24].map(|x| w.has_station_reservation(line(x))))
        };
        for reserve in [true, false] {
            for (start, td, marked) in [(22, NE, [22, 21, 20]), (20, SW, [20, 21, 22])] {
                rails.platform(1, 20, 22, if reserve { &[] } else { &[20, 21, 22] });
                let dir = crate::track_func::trackdir_to_exitdir(td);
                rails
                    .pbs()
                    .set_rail_station_platform_reservation(line(start), dir, reserve);
                assert_eq!(MARKED.get(), marked.map(|x| line(x).base()));
                assert_eq!(reserved(&rails), [reserve, reserve, reserve, false, false]);
            }
        }
        // From the middle tile only the tiles ahead follow.
        rails.platform(1, 20, 22, &[]);
        rails.pbs().set_rail_station_platform_reservation(
            line(21),
            DiagDirection::DIAGDIR_NE,
            true,
        );
        assert_eq!(reserved(&rails), [true, true, false, false, false]);
    }
}
