/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The readers and setters of `rail_map.h`, as `World` methods over the shared map descriptor.
//!
//! Each reads its field in place at the original's observation point and keeps the
//! original's assertions: one on a value is `World::check`, one whose condition reads the
//! map is `World::assert_with`, so that the read runs only where the native build asserts.
//! Each setter writes its field in place, with the original's assertions.
use crate::bitmath_func::{assign_bit8, assign_bit16, gb, has_bit, sb, sb_u8, sb_u16};
use crate::company_type::Owner;
use crate::depot_type::DepotID;
use crate::direction_type::DiagDirection;
use crate::map_func::{TileTypeAccess, World};
use crate::rail_type::RailType;
use crate::services_assert::native_assert;
use crate::signal_func::{signal_along_trackdir, signal_on_track};
use crate::signal_type::{SignalState, SignalType, SignalVariant};
use crate::tile_type::{TileIndex, TileType};
use crate::track_func::{
    diag_dir_to_diag_track, is_valid_track, is_valid_trackdir, remove_first_track,
    reverse_trackdir, track_to_opposite_track, track_to_track_bits, trackdir_to_track,
    tracks_overlap,
};
use crate::track_type::{Track, TrackBits, Trackdir};

/// Native `RailTileType` with its unchanged uint8 representation.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RailTileType(u8);
crate::enum_type::impl_underlying!(RailTileType, u8; #[cfg(test)] to_underlying, from_underlying);

#[allow(non_upper_case_globals)]
impl RailTileType {
    /// Normal rail tile without signals
    pub const Normal: Self = Self(0);
    /// Normal rail tile with signals
    pub const Signals: Self = Self(1);
    /// Depot (one entrance)
    pub const Depot: Self = Self(3);
}

/// Native `RailGroundType` with its unchanged uint8 representation.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RailGroundType(u8);
crate::enum_type::impl_underlying!(RailGroundType, u8; #[cfg(test)] to_underlying, #[cfg(feature = "native-test-support")] from_underlying);

#[allow(non_upper_case_globals)]
impl RailGroundType {
    /// Nothing (dirt)
    pub const Barren: Self = Self(0);
    /// Grassy
    pub const Grass: Self = Self(1);
    /// Grass with a fence at the NW edge
    pub const FenceNW: Self = Self(2);
    /// Grass with a fence at the SE edge
    pub const FenceSE: Self = Self(3);
    /// Grass with a fence at the NW and SE edges
    pub const FenceSENW: Self = Self(4);
    /// Grass with a fence at the NE edge
    pub const FenceNE: Self = Self(5);
    /// Grass with a fence at the SW edge
    pub const FenceSW: Self = Self(6);
    /// Grass with a fence at the NE and SW edges
    pub const FenceNESW: Self = Self(7);
    /// Grass with a fence at the eastern side
    pub const FenceVert1: Self = Self(8);
    /// Grass with a fence at the western side
    pub const FenceVert2: Self = Self(9);
    /// Grass with a fence at the southern side
    pub const FenceHoriz1: Self = Self(10);
    /// Grass with a fence at the northern side
    pub const FenceHoriz2: Self = Self(11);
    /// Icy or sandy
    pub const SnowOrDesert: Self = Self(12);
    /// Grass with a fence and shore or water on the free halftile
    pub const HalfTileWater: Self = Self(13);
    /// Snow only on higher part of slope (steep or one corner raised)
    pub const HalfTileSnow: Self = Self(14);
}

/// `GetRailGroundType`: get the ground type for rail tiles. It has no tile-type
/// precondition in the original; `None` routes to the native accessor.
#[inline]
#[allow(
    clippy::cast_possible_truncation,
    reason = "GetRailGroundType's cast of the four-bit field"
)]
pub(crate) fn get_rail_ground_type(m: &TileTypeAccess, t: TileIndex) -> Option<RailGroundType> {
    Some(RailGroundType(gb(u32::from(m.m4(t)?), 0, 4) as u8))
}

/// `IsPbsSignal`: is the signal a path based signal?
#[inline]
pub fn is_pbs_signal(s: SignalType) -> bool {
    s == SignalType::SIGTYPE_PBS || s == SignalType::SIGTYPE_PBS_ONEWAY
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "each reader casts its GB field to the original's field type"
)]
impl World<'_> {
    /// `GetRailTileType`: returns the `RailTileType` (normal with or without signals,
    /// waypoint or depot).
    #[inline]
    pub(crate) fn get_rail_tile_type(&self, t: TileIndex) -> RailTileType {
        self.asserted(move |m| {
            Some(RailTileType(gb(
                u32::from(m.require_type(t, TileType::MP_RAILWAY)?.m5()),
                6,
                2,
            ) as u8))
        })
    }

    /// `IsPlainRail`: returns whether this is plain rails, with or without signals.
    #[inline]
    pub(crate) fn is_plain_rail(&self, t: TileIndex) -> bool {
        let rtt = self.get_rail_tile_type(t);
        rtt == RailTileType::Normal || rtt == RailTileType::Signals
    }

    /// `IsPlainRailTile`: checks whether the tile is a rail tile or rail tile with signals.
    #[inline]
    pub(crate) fn is_plain_rail_tile(&self, t: TileIndex) -> bool {
        self.is_tile_type(t, TileType::MP_RAILWAY) && self.is_plain_rail(t)
    }

    /// `HasSignals`: checks if a rail tile has signals.
    #[inline]
    pub(crate) fn has_signals(&self, t: TileIndex) -> bool {
        self.get_rail_tile_type(t) == RailTileType::Signals
    }

    /// `IsRailDepot`: is this rail tile a rail depot?
    #[inline]
    pub(crate) fn is_rail_depot(&self, t: TileIndex) -> bool {
        self.get_rail_tile_type(t) == RailTileType::Depot
    }

    /// `IsRailDepotTile`: is this tile rail tile and a rail depot?
    #[inline]
    pub(crate) fn is_rail_depot_tile(&self, t: TileIndex) -> bool {
        self.is_tile_type(t, TileType::MP_RAILWAY) && self.is_rail_depot(t)
    }

    /// `GetRailType`: gets the rail type of the given tile.
    #[inline]
    pub(crate) fn get_rail_type(&self, t: TileIndex) -> RailType {
        RailType::from_underlying(gb(u32::from(Self::word(self.types.m8(t))), 0, 6) as u8)
    }

    /// `SetRailType`: sets the rail type of the given tile.
    #[inline]
    pub(crate) fn set_rail_type(&self, t: TileIndex, r: RailType) {
        let mut m8 = Self::word(self.types.m8(t));
        sb_u16(&mut m8, 0, 6, u16::from(r.to_underlying()));
        let _ = self.types.set_m8(t, m8);
    }

    /// `SetTrackReservation`: sets the reserved track bits of the tile.
    #[inline]
    pub(crate) fn set_track_reservation(&self, t: TileIndex, mut b: TrackBits) {
        native_assert!(self.assertions() => self.is_plain_rail_tile(t));
        native_assert!(self.assertions() => !tracks_overlap(b));
        let track = remove_first_track(&mut b);
        let mut m2 = Self::word(self.types.m2(t));
        sb_u16(
            &mut m2,
            8,
            3,
            if track == Track::INVALID_TRACK {
                0
            } else {
                u16::from(track.to_underlying()) + 1
            },
        );
        let _ = self.types.set_m2(t, m2);
        let mut m2 = Self::word(self.types.m2(t));
        assign_bit16(&mut m2, 11, b != TrackBits::TRACK_BIT_NONE);
        let _ = self.types.set_m2(t, m2);
    }

    /// `SetDepotReservation`: set the reservation state of the depot.
    #[inline]
    pub(crate) fn set_depot_reservation(&self, t: TileIndex, b: bool) {
        native_assert!(self.assertions() => self.is_rail_depot(t));
        let mut m5 = Self::byte(self.types.m5(t));
        assign_bit8(&mut m5, 4, b);
        let _ = self.types.set_m5(t, m5);
    }

    /// `SetSignalVariant`: set the signal variant of a track on a tile; `INVALID_TRACK` sets
    /// both.
    #[inline]
    pub(crate) fn set_signal_variant(&self, t: TileIndex, track: Track, v: SignalVariant) {
        let pos = if track == Track::TRACK_LOWER || track == Track::TRACK_RIGHT {
            7
        } else {
            3
        };
        let mut m2 = Self::word(self.types.m2(t));
        sb_u16(&mut m2, pos, 1, u16::from(v.to_underlying()));
        let _ = self.types.set_m2(t, m2);
        if track == Track::INVALID_TRACK {
            let mut m2 = Self::word(self.types.m2(t));
            sb_u16(&mut m2, 7, 1, u16::from(v.to_underlying()));
            let _ = self.types.set_m2(t, m2);
        }
    }

    /// `SetSignalStates`: set the states of the signals (along/against the track direction).
    #[allow(
        clippy::cast_possible_truncation,
        reason = "SB<uint8_t> stores the promoted result of SetSignalStates' uint state"
    )]
    #[inline]
    pub(crate) fn set_signal_states(&self, tile: TileIndex, state: u32) {
        let mut m4 = u32::from(Self::byte(self.types.m4(tile)));
        sb(&mut m4, 4, 4, state);
        let _ = self.types.set_m4(tile, m4 as u8);
    }

    /// `GetTrackBits`: gets the track bits of the given tile.
    #[inline]
    pub(crate) fn get_track_bits(&self, tile: TileIndex) -> TrackBits {
        native_assert!(self.assertions() => self.is_plain_rail_tile(tile));
        TrackBits::from_underlying(gb(u32::from(Self::byte(self.types.m5(tile))), 0, 6) as u8)
    }

    /// `HasTrack`: returns whether the given track is present on the given tile.
    #[inline]
    pub(crate) fn has_track(&self, tile: TileIndex, track: Track) -> bool {
        crate::bitmath_func::has_bit(
            self.get_track_bits(tile).to_underlying(),
            track.to_underlying(),
        )
    }

    /// `GetRailDepotDirection`: returns the direction the depot is facing to.
    #[inline]
    pub(crate) fn get_rail_depot_direction(&self, t: TileIndex) -> DiagDirection {
        DiagDirection::from_underlying(gb(u32::from(Self::byte(self.types.m5(t))), 0, 2) as u8)
    }

    /// `GetRailDepotTrack`: returns the track of a depot, ignoring direction.
    #[inline]
    pub(crate) fn get_rail_depot_track(&self, t: TileIndex) -> Track {
        diag_dir_to_diag_track(self.get_rail_depot_direction(t))
    }

    /// `GetSignalType`: get the signal type for a track on a tile.
    #[inline]
    pub(crate) fn get_signal_type(&self, t: TileIndex, track: Track) -> SignalType {
        native_assert!(self.assertions() => self.get_rail_tile_type(t) == RailTileType::Signals);
        let pos = if track == Track::TRACK_LOWER || track == Track::TRACK_RIGHT {
            4
        } else {
            0
        };
        SignalType::from_underlying(gb(u32::from(Self::word(self.types.m2(t))), pos, 3) as u8)
    }

    /// `IsPresignalEntry`: checks whether the given signals is a presignal entry (starts
    /// a presignal block).
    #[inline]
    pub(crate) fn is_presignal_entry(&self, t: TileIndex, track: Track) -> bool {
        self.get_signal_type(t, track) == SignalType::SIGTYPE_ENTRY
            || self.get_signal_type(t, track) == SignalType::SIGTYPE_COMBO
    }

    /// `IsPresignalExit`: checks whether the given signals is a presignal exit (ends a
    /// presignal block).
    #[inline]
    pub(crate) fn is_presignal_exit(&self, t: TileIndex, track: Track) -> bool {
        self.get_signal_type(t, track) == SignalType::SIGTYPE_EXIT
            || self.get_signal_type(t, track) == SignalType::SIGTYPE_COMBO
    }

    /// `IsOnewaySignal`: one-way signals can't be passed the 'wrong' way.
    #[inline]
    pub(crate) fn is_oneway_signal(&self, t: TileIndex, track: Track) -> bool {
        self.get_signal_type(t, track) != SignalType::SIGTYPE_PBS
    }

    /// `GetSignalStates`: get the states of the signals of a tile.
    #[inline]
    pub(crate) fn get_signal_states(&self, tile: TileIndex) -> u32 {
        gb(u32::from(Self::byte(self.types.m4(tile))), 4, 4)
    }

    /// `GetPresentSignals`: get whether the given signals are present (along/against the
    /// track).
    #[inline]
    pub(crate) fn get_present_signals(&self, tile: TileIndex) -> u32 {
        gb(u32::from(Self::byte(self.types.m3(tile))), 4, 4)
    }

    /// `HasSignalOnTrack`: checks for the presence of signals (either way) on the given
    /// track on the given rail tile.
    #[inline]
    pub(crate) fn has_signal_on_track(&self, tile: TileIndex, track: Track) -> bool {
        native_assert!(is_valid_track(track));
        self.get_rail_tile_type(tile) == RailTileType::Signals
            && (self.get_present_signals(tile) & u32::from(signal_on_track(track))) != 0
    }

    /// `HasSignalOnTrackdir`: checks for the presence of signals along the given trackdir
    /// on the given rail tile.
    ///
    /// Along meaning if you are currently driving on the given trackdir, this is the
    /// signal that is facing us (for which we stop when it's red).
    #[inline]
    pub(crate) fn has_signal_on_trackdir(&self, tile: TileIndex, trackdir: Trackdir) -> bool {
        native_assert!(is_valid_trackdir(trackdir));
        self.get_rail_tile_type(tile) == RailTileType::Signals
            && self.get_present_signals(tile) & u32::from(signal_along_trackdir(trackdir)) != 0
    }

    /// `GetSignalStateByTrackdir`: gets the state of the signal along the given trackdir.
    ///
    /// Along meaning if you are currently driving on the given trackdir, this is the
    /// signal that is facing us (for which we stop when it's red).
    #[inline]
    pub(crate) fn get_signal_state_by_trackdir(
        &self,
        tile: TileIndex,
        trackdir: Trackdir,
    ) -> SignalState {
        native_assert!(is_valid_trackdir(trackdir));
        native_assert!(self.assertions() => self.has_signal_on_track(tile, trackdir_to_track(trackdir)));
        if self.get_signal_states(tile) & u32::from(signal_along_trackdir(trackdir)) != 0 {
            SignalState::SIGNAL_STATE_GREEN
        } else {
            SignalState::SIGNAL_STATE_RED
        }
    }

    /// `SetTrackBits`: sets the track bits of the given tile.
    #[inline]
    pub(crate) fn set_track_bits(&self, t: TileIndex, b: TrackBits) {
        native_assert!(self.assertions() => self.is_plain_rail_tile(t));
        let mut m5 = Self::byte(self.types.m5(t));
        sb_u8(&mut m5, 0, 6, b.to_underlying());
        let _ = self.types.set_m5(t, m5);
    }

    /// `GetRailReservationTrackBits`: returns the reserved track bits of the tile. Requires
    /// `IsPlainRailTile(t)`.
    #[inline]
    pub(crate) fn get_rail_reservation_track_bits(&self, t: TileIndex) -> TrackBits {
        native_assert!(self.assertions() => self.is_plain_rail_tile(t));
        let track_b = gb(u32::from(Self::word(self.types.m2(t))), 8, 3) as u8;
        // map array saves Track+1
        let track = Track::from_underlying(track_b.wrapping_sub(1));
        if track_b == 0 {
            return TrackBits::TRACK_BIT_NONE;
        }
        track_to_track_bits(track)
            | if has_bit(Self::word(self.types.m2(t)), 11) {
                track_to_track_bits(track_to_opposite_track(track))
            } else {
                TrackBits::TRACK_BIT_NONE
            }
    }

    /// `TryReserveTrack`: try to reserve a specific track on a tile; true if successful.
    /// Requires `IsPlainRailTile(tile) && HasTrack(tile, t)`.
    pub(crate) fn try_reserve_track(&self, tile: TileIndex, t: Track) -> bool {
        native_assert!(self.assertions() => self.has_track(tile, t));
        let bits = track_to_track_bits(t);
        let mut res = self.get_rail_reservation_track_bits(tile);
        if res.to_underlying() & bits.to_underlying() != 0 {
            return false; // already reserved
        }
        res |= bits;
        if tracks_overlap(res) {
            return false; // crossing reservation present
        }
        self.set_track_reservation(tile, res);
        true
    }

    /// `UnreserveTrack`: lift the reservation of a specific track on a tile. Requires
    /// `IsPlainRailTile(tile) && HasTrack(tile, t)`.
    pub(crate) fn unreserve_track(&self, tile: TileIndex, t: Track) {
        native_assert!(self.assertions() => self.has_track(tile, t));
        let res = self.get_rail_reservation_track_bits(tile);
        let res = res.to_underlying() & !track_to_track_bits(t).to_underlying();
        self.set_track_reservation(tile, TrackBits::from_underlying(res));
    }

    /// `HasDepotReservation`: get the reservation state of the depot. Requires
    /// `IsRailDepot(t)`.
    #[inline]
    pub(crate) fn has_depot_reservation(&self, t: TileIndex) -> bool {
        native_assert!(self.assertions() => self.is_rail_depot(t));
        has_bit(Self::byte(self.types.m5(t)), 4)
    }

    /// `GetDepotReservationTrackBits`: get the reserved track bits for a depot. Requires
    /// `IsRailDepot(t)`.
    #[inline]
    pub(crate) fn get_depot_reservation_track_bits(&self, t: TileIndex) -> TrackBits {
        if self.has_depot_reservation(t) {
            track_to_track_bits(self.get_rail_depot_track(t))
        } else {
            TrackBits::TRACK_BIT_NONE
        }
    }

    /// `SetSignalType`: set the signal type of a track on a tile; `INVALID_TRACK` sets both.
    #[inline]
    pub(crate) fn set_signal_type(&self, t: TileIndex, track: Track, s: SignalType) {
        native_assert!(self.assertions() => self.get_rail_tile_type(t) == RailTileType::Signals);
        let pos = if track == Track::TRACK_LOWER || track == Track::TRACK_RIGHT {
            4
        } else {
            0
        };
        let mut m2 = Self::word(self.types.m2(t));
        sb_u16(&mut m2, pos, 3, u16::from(s.to_underlying()));
        let _ = self.types.set_m2(t, m2);
        if track == Track::INVALID_TRACK {
            let mut m2 = Self::word(self.types.m2(t));
            sb_u16(&mut m2, 4, 3, u16::from(s.to_underlying()));
            let _ = self.types.set_m2(t, m2);
        }
    }

    /// `CycleSignalSide`: cycle the sides a track's signals stand on.
    pub(crate) fn cycle_signal_side(&self, t: TileIndex, track: Track) {
        let pos = if track == Track::TRACK_LOWER || track == Track::TRACK_RIGHT {
            4
        } else {
            6
        };
        let mut sig = gb(u32::from(Self::byte(self.types.m3(t))), pos, 2) as u8;
        sig = sig.wrapping_sub(1);
        if sig == 0 {
            sig = if is_pbs_signal(self.get_signal_type(t, track)) {
                2
            } else {
                3
            };
        }
        let mut m3 = u32::from(Self::byte(self.types.m3(t)));
        sb(&mut m3, pos, 2, u32::from(sig));
        let _ = self.types.set_m3(t, m3 as u8);
    }

    /// `GetSignalVariant`: get the signal variant of a track on a tile.
    #[inline]
    pub(crate) fn get_signal_variant(&self, t: TileIndex, track: Track) -> SignalVariant {
        let pos = if track == Track::TRACK_LOWER || track == Track::TRACK_RIGHT {
            7
        } else {
            3
        };
        SignalVariant::from_underlying(gb(u32::from(Self::word(self.types.m2(t))), pos, 1) as u8)
    }

    /// `SetPresentSignals`: set whether the given signals are present (along/against the
    /// track direction).
    #[inline]
    pub(crate) fn set_present_signals(&self, tile: TileIndex, signals: u32) {
        let mut m3 = u32::from(Self::byte(self.types.m3(tile)));
        sb(&mut m3, 4, 4, signals);
        let _ = self.types.set_m3(tile, m3 as u8);
    }

    /// `SetHasSignals`: add/remove the 'has signal' bit from the `RailTileType`.
    #[inline]
    pub(crate) fn set_has_signals(&self, tile: TileIndex, signals: bool) {
        native_assert!(self.assertions() => self.is_plain_rail_tile(tile));
        let mut m5 = Self::byte(self.types.m5(tile));
        sb_u8(
            &mut m5,
            6,
            2,
            if signals {
                RailTileType::Signals.0
            } else {
                RailTileType::Normal.0
            },
        );
        let _ = self.types.set_m5(tile, m5);
    }

    /// `SetSignalStateByTrackdir`: sets the state of the signal along the given trackdir.
    #[inline]
    pub(crate) fn set_signal_state_by_trackdir(
        &self,
        tile: TileIndex,
        trackdir: Trackdir,
        state: SignalState,
    ) {
        if state == SignalState::SIGNAL_STATE_GREEN {
            // set 1
            self.set_signal_states(
                tile,
                self.get_signal_states(tile) | u32::from(signal_along_trackdir(trackdir)),
            );
        } else {
            self.set_signal_states(
                tile,
                self.get_signal_states(tile) & !u32::from(signal_along_trackdir(trackdir)),
            );
        }
    }

    /// `HasPbsSignalOnTrackdir`: is a pbs signal present along the trackdir?
    #[inline]
    pub(crate) fn has_pbs_signal_on_trackdir(&self, tile: TileIndex, td: Trackdir) -> bool {
        self.is_tile_type(tile, TileType::MP_RAILWAY)
            && self.has_signal_on_trackdir(tile, td)
            && is_pbs_signal(self.get_signal_type(tile, trackdir_to_track(td)))
    }

    /// `HasOnewaySignalBlockingTrackdir`: is a one-way signal blocking the trackdir? A one-way
    /// signal on the trackdir against will block, but signals on both trackdirs won't.
    #[inline]
    pub(crate) fn has_oneway_signal_blocking_trackdir(
        &self,
        tile: TileIndex,
        td: Trackdir,
    ) -> bool {
        self.is_tile_type(tile, TileType::MP_RAILWAY)
            && self.has_signal_on_trackdir(tile, reverse_trackdir(td))
            && !self.has_signal_on_trackdir(tile, td)
            && self.is_oneway_signal(tile, trackdir_to_track(td))
    }

    /// `SetRailGroundType`: set the ground type for rail tiles.
    #[inline]
    pub(crate) fn set_rail_ground_type(&self, t: TileIndex, rgt: RailGroundType) {
        let mut m4 = Self::byte(self.types.m4(t));
        sb_u8(&mut m4, 0, 4, rgt.0);
        let _ = self.types.set_m4(t, m4);
    }

    /// `MakeRailNormal`: make a normal rail tile.
    pub(crate) fn make_rail_normal(&self, t: TileIndex, o: Owner, b: TrackBits, r: RailType) {
        self.set_tile_type(t, TileType::MP_RAILWAY);
        self.set_tile_owner(t, o);
        self.set_docking_tile(t, false);
        let types = &self.types;
        let _ = (
            types.set_m2(t, 0),
            types.set_m3(t, 0),
            types.set_m4(t, 0),
            types.set_m5(t, RailTileType::Normal.0 << 6 | b.to_underlying()),
        );
        let mut m6 = Self::byte(types.m6(t));
        sb_u8(&mut m6, 2, 6, 0);
        let _ = (
            types.set_m6(t, m6),
            types.set_m7(t, 0),
            types.set_m8(t, u16::from(r.to_underlying())),
        );
    }

    /// `SetRailDepotExitDirection`: sets the exit direction of a rail depot.
    #[inline]
    pub(crate) fn set_rail_depot_exit_direction(&self, tile: TileIndex, dir: DiagDirection) {
        native_assert!(self.assertions() => self.is_rail_depot_tile(tile));
        let mut m5 = Self::byte(self.types.m5(tile));
        sb_u8(&mut m5, 0, 2, dir.to_underlying());
        let _ = self.types.set_m5(tile, m5);
    }

    /// `MakeRailDepot`: make a rail depot of the given owner, depot ID, exit direction and
    /// rail type.
    pub(crate) fn make_rail_depot(
        &self,
        tile: TileIndex,
        owner: Owner,
        depot_id: DepotID,
        dir: DiagDirection,
        rail_type: RailType,
    ) {
        self.set_tile_type(tile, TileType::MP_RAILWAY);
        self.set_tile_owner(tile, owner);
        self.set_docking_tile(tile, false);
        let m = &self.types;
        let _ = (
            m.set_m2(tile, depot_id.base()),
            m.set_m3(tile, 0),
            m.set_m4(tile, 0),
            m.set_m5(tile, RailTileType::Depot.0 << 6 | dir.to_underlying()),
        );
        let mut m6 = Self::byte(m.m6(tile));
        sb_u8(&mut m6, 2, 6, 0);
        let _ = (
            m.set_m6(tile, m6),
            m.set_m7(tile, 0),
            m.set_m8(tile, u16::from(rail_type.to_underlying())),
        );
    }

    /// `GetRailGroundType`: get the ground type for rail tiles.
    #[inline]
    pub(crate) fn get_rail_ground_type(&self, t: TileIndex) -> RailGroundType {
        self.asserted(move |m| get_rail_ground_type(m, t))
    }
}

#[cfg(test)]
mod tests {
    use crate::map_func::{BaseTileLayout, ExtendedTileLayout, TileTypeAllocation, World};
    use crate::signal_type::{SignalState, SignalType};
    use crate::tile_type::{TileIndex, TileType};
    use crate::track_type::{Track, TrackBits, Trackdir};

    /// The number of failed native assertions since the last call.
    fn failed_checks() -> usize {
        crate::services_assert::take_failure_count()
    }

    /// A four-tile rail map whose native assertion records: tile 0 a depot (`RailTileType::Depot`
    /// in m5 bits 6..7), tile 1 plain rail with `TRACK_BIT_X`, tiles 2 and 3 `TRACK_BIT_X` with
    /// signals, a PBS signal on `TRACK_X` (m2 bits 0..2) and the signal along `TRACKDIR_X_NE`
    /// present (m3 bit 7), green on tile 2 and red on tile 3 (m4 bit 7).
    fn map() -> World<'static> {
        let rail = TileType::MP_RAILWAY.to_underlying() << 4;
        let tiles = [
            (0xC0, 0, 0, 0),
            (0x01, 0, 0, 0),
            (0x41, 4, 0x80, 0x80),
            (0x41, 4, 0x80, 0),
        ];
        let base: Box<[BaseTileLayout]> = tiles
            .iter()
            .map(|&(m5, m2, m3, m4)| BaseTileLayout {
                r#type: rail,
                height: 0,
                m2,
                m1: 0,
                m3,
                m4,
                m5,
            })
            .collect();
        let extended: Box<[ExtendedTileLayout]> = (0..4)
            .map(|_| ExtendedTileLayout {
                m6: 0,
                m7: 0,
                m8: 0,
            })
            .collect();
        crate::map_func::fixture::set(
            TileTypeAllocation {
                base: Box::into_raw(base).cast::<BaseTileLayout>(),
                extended: Box::into_raw(extended).cast::<ExtendedTileLayout>(),
                count: 4,
                assertions: true,
            },
            1,
        );
        World::new(Box::leak(Box::new(crate::services::Services {
            map: crate::map_func::fixture::statics(),
            movement: Box::leak(Box::new(crate::movement::MovementServices {
                ..crate::test_tables::MOVEMENT
            })),
            ..crate::test_tables::SHARED
        })))
    }

    /// `GetTrackBits` asserts `IsPlainRailTile` and `GetSignalType` asserts a signal tile:
    /// each records one failed assertion on a tile that fails it, none on a valid tile, and
    /// reads the field in place either way.
    #[test]
    fn readers_assert_the_tile_they_read() {
        if crate::services_assert::isolate_test_record(
            "rail_map::tests::readers_assert_the_tile_they_read",
        ) {
            return;
        }
        let w = map();
        failed_checks();
        assert_eq!(
            w.get_track_bits(TileIndex::from_base(1)),
            TrackBits::TRACK_BIT_X
        );
        assert_eq!(failed_checks(), 0);
        assert_eq!(
            w.get_track_bits(TileIndex::from_base(0)),
            TrackBits::TRACK_BIT_NONE
        );
        assert_eq!(failed_checks(), 1);
        assert_eq!(
            w.get_signal_type(TileIndex::from_base(2), Track::TRACK_X),
            SignalType::SIGTYPE_PBS
        );
        assert_eq!(failed_checks(), 0);
        assert_eq!(
            w.get_signal_type(TileIndex::from_base(1), Track::TRACK_X),
            SignalType::SIGTYPE_BLOCK
        );
        assert_eq!(failed_checks(), 1);
    }

    /// `GetSignalStateByTrackdir` is `SIGNAL_STATE_GREEN` for a set state bit along the
    /// trackdir and `SIGNAL_STATE_RED` for a clear one, after asserting a signal on its track.
    #[test]
    fn signal_state_by_trackdir_follows_the_state_bit() {
        if crate::services_assert::isolate_test_record(
            "rail_map::tests::signal_state_by_trackdir_follows_the_state_bit",
        ) {
            return;
        }
        let w = map();
        failed_checks();
        assert_eq!(
            w.get_signal_state_by_trackdir(TileIndex::from_base(2), Trackdir::TRACKDIR_X_NE),
            SignalState::SIGNAL_STATE_GREEN
        );
        assert_eq!(
            w.get_signal_state_by_trackdir(TileIndex::from_base(3), Trackdir::TRACKDIR_X_NE),
            SignalState::SIGNAL_STATE_RED
        );
        assert_eq!(failed_checks(), 0);
        // Tile 1 has no signal on `TRACK_X`.
        assert_eq!(
            w.get_signal_state_by_trackdir(TileIndex::from_base(1), Trackdir::TRACKDIR_X_NE),
            SignalState::SIGNAL_STATE_RED
        );
        assert_eq!(failed_checks(), 1);
    }
}
