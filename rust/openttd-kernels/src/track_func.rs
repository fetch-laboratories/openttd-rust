/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The inline track helpers of `track_func.h`, with their tables from `table/track_data.h`.
//!
//! Each helper takes and returns the original's types. A helper whose original asserts, or
//! calls a helper that asserts, reports each failed `assert` with its own site through the
//! native assertion policy, at the original's position; with assertions off the original's
//! computation follows.
use crate::bitmath_func::{clr_bit8, clr_bit16, find_first_bit, has_bit, kill_first_bit};
use crate::direction_func::{
    change_diag_dir, dir_to_diag_dir, is_valid_axis, is_valid_diag_direction, is_valid_direction,
};
use crate::direction_type::{Axis, DiagDirDiff, DiagDirection, Direction};
use crate::services_assert::{native_assert, native_check};
use crate::slope_func::{is_valid_corner, remove_halftile_slope};
use crate::slope_type::{Corner, Slope};
use crate::track_type::{Track, TrackBits, TrackStatus, Trackdir, TrackdirBits};

/// `SetTrackBitIterator`: each set `Track` of a `TrackBits`, in ascending order.
/// The bits are copied on construction, as the original ensemble does.
pub fn set_track_bit_iterator(bits: TrackBits) -> impl Iterator<Item = Track> {
    crate::bitmath_func::SetBitIterator::new(u64::from(bits.to_underlying()))
        .map(Track::from_underlying)
}

/// `SetTrackdirBitIterator`: each set `Trackdir` of a `TrackdirBits`, in ascending order.
/// The bits are copied on construction, as the original ensemble does.
pub fn set_trackdir_bit_iterator(bits: TrackdirBits) -> impl Iterator<Item = Trackdir> {
    crate::bitmath_func::SetBitIterator::new(u64::from(bits.to_underlying()))
        .map(Trackdir::from_underlying)
}

/// `IsValidTrack`: checks if a Track is valid. Use this in an `assert()`.
pub fn is_valid_track(track: Track) -> bool {
    track < Track::TRACK_END
}

/// `IsValidTrackdirForRoadVehicle`: checks if a Trackdir is valid for road vehicles.
/// Use this in an `assert()`.
pub fn is_valid_trackdir_for_road_vehicle(trackdir: Trackdir) -> bool {
    trackdir < Trackdir::TRACKDIR_END
}

/// `IsValidTrackdir`: checks if a Trackdir is valid for non-road vehicles.
/// Use this in an `assert()`.
pub fn is_valid_trackdir(trackdir: Trackdir) -> bool {
    trackdir != Trackdir::INVALID_TRACKDIR
        && (1_u32.wrapping_shl(u32::from(trackdir.to_underlying()))
            & u32::from(TrackdirBits::TRACKDIR_BIT_MASK.to_underlying()))
            != u32::from(TrackdirBits::TRACKDIR_BIT_NONE.to_underlying())
}

/// `AxisToTrack`: convert an Axis to the corresponding Track. `AXIS_X` -> `TRACK_X`,
/// `AXIS_Y` -> `TRACK_Y`. Uses the fact that they share the same internal encoding.
pub fn axis_to_track(a: Axis) -> Track {
    native_assert!(is_valid_axis(a));
    Track::from_underlying(a.to_underlying())
}

/// `TrackToTrackBits`: maps a Track to the corresponding `TrackBits` value.
#[allow(
    clippy::cast_possible_truncation,
    reason = "TrackToTrackBits' (TrackBits) cast of the promoted shift"
)]
pub fn track_to_track_bits(track: Track) -> TrackBits {
    native_assert!(is_valid_track(track));
    TrackBits::from_underlying(1_u32.wrapping_shl(u32::from(track.to_underlying())) as u8)
}

/// `AxisToTrackBits`: maps an Axis to the corresponding `TrackBits` value.
pub fn axis_to_track_bits(a: Axis) -> TrackBits {
    track_to_track_bits(axis_to_track(a))
}

/// `CornerToTrackBits`: returns a single horizontal/vertical trackbit that is in a specific
/// tile corner.
pub fn corner_to_track_bits(corner: Corner) -> TrackBits {
    /// `_corner_to_trackbits`.
    const CORNER_TO_TRACKBITS: [TrackBits; 4] = [
        TrackBits::TRACK_BIT_LEFT,
        TrackBits::TRACK_BIT_LOWER,
        TrackBits::TRACK_BIT_RIGHT,
        TrackBits::TRACK_BIT_UPPER,
    ];
    native_assert!(is_valid_corner(corner));
    CORNER_TO_TRACKBITS[usize::from(corner.to_underlying())]
}

/// `TrackdirToTrackdirBits`: maps a Trackdir to the corresponding `TrackdirBits` value.
#[allow(
    clippy::cast_possible_truncation,
    reason = "TrackdirToTrackdirBits' (TrackdirBits) cast of the promoted shift"
)]
pub fn trackdir_to_trackdir_bits(trackdir: Trackdir) -> TrackdirBits {
    native_assert!(is_valid_trackdir(trackdir));
    TrackdirBits::from_underlying(1_u32.wrapping_shl(u32::from(trackdir.to_underlying())) as u16)
}

/// `RemoveFirstTrack`: removes the first Track from `TrackBits` and returns it.
///
/// This function searches for the first bit in the `TrackBits`, remove this bit from the
/// parameter and returns the found bit as Track value. It returns `INVALID_TRACK` if the
/// parameter was `TRACK_BIT_NONE`. This is basically used in while-loops to get up to 6
/// possible tracks on a tile until the parameter becomes `TRACK_BIT_NONE`.
pub fn remove_first_track(tracks: &mut TrackBits) -> Track {
    if *tracks != TrackBits::TRACK_BIT_NONE {
        native_assert!(*tracks & !TrackBits::TRACK_BIT_MASK == TrackBits::TRACK_BIT_NONE);
        let first = Track::from_underlying(find_first_bit(u64::from(tracks.to_underlying())));
        let mut remaining = tracks.to_underlying();
        clr_bit8(&mut remaining, first.to_underlying());
        *tracks = TrackBits::from_underlying(remaining);
        return first;
    }
    Track::INVALID_TRACK
}

/// `RemoveFirstTrackdir`: removes the first Trackdir from `TrackdirBits` and returns it.
///
/// This function searches for the first bit in the `TrackdirBits` parameter, remove this
/// bit from the parameter and returns the found bit as Trackdir value. It returns
/// `INVALID_TRACKDIR` if the trackdirs is `TRACKDIR_BIT_NONE` or `INVALID_TRACKDIR_BIT`.
/// This is basically used in a while-loop to get all track-directions step by step until
/// the value reaches `TRACKDIR_BIT_NONE`.
pub fn remove_first_trackdir(trackdirs: &mut TrackdirBits) -> Trackdir {
    if *trackdirs != TrackdirBits::TRACKDIR_BIT_NONE
        && *trackdirs != TrackdirBits::INVALID_TRACKDIR_BIT
    {
        native_assert!(
            *trackdirs & !TrackdirBits::TRACKDIR_BIT_MASK == TrackdirBits::TRACKDIR_BIT_NONE
        );
        let first = Trackdir::from_underlying(find_first_bit(u64::from(trackdirs.to_underlying())));
        let mut remaining = trackdirs.to_underlying();
        clr_bit16(&mut remaining, first.to_underlying());
        *trackdirs = TrackdirBits::from_underlying(remaining);
        return first;
    }
    Trackdir::INVALID_TRACKDIR
}

/// `FindFirstTrack`: returns the first Track from `TrackBits` or `INVALID_TRACK`.
///
/// This function returns the first Track found in the `TrackBits` value as Track-value.
/// It returns `INVALID_TRACK` if the parameter is `TRACK_BIT_NONE`.
pub fn find_first_track(tracks: TrackBits) -> Track {
    if tracks == TrackBits::TRACK_BIT_NONE {
        Track::INVALID_TRACK
    } else {
        Track::from_underlying(find_first_bit(u64::from(tracks.to_underlying())))
    }
}

/// `TrackToOppositeTrack`: find the opposite track to a given track.
///
/// `TRACK_LOWER` -> `TRACK_UPPER` and vice versa, likewise for left/right.
/// `TRACK_X` is mapped to `TRACK_Y` and reversed.
pub fn track_to_opposite_track(t: Track) -> Track {
    native_assert!(is_valid_track(t));
    Track::from_underlying(t.to_underlying() ^ 1)
}

/// `TrackBitsToTrack`: converts `TrackBits` to Track.
///
/// This function converts a `TrackBits` value to a Track value. As it is not possible to
/// convert two or more tracks to one track the parameter must contain only one track.
pub fn track_bits_to_track(tracks: TrackBits) -> Track {
    native_assert!(
        tracks != TrackBits::TRACK_BIT_NONE
            && TrackBits::from_underlying(kill_first_bit(
                (tracks & TrackBits::TRACK_BIT_MASK).to_underlying(),
            )) == TrackBits::TRACK_BIT_NONE
    );
    Track::from_underlying(find_first_bit(u64::from(
        (tracks & TrackBits::TRACK_BIT_MASK).to_underlying(),
    )))
}

/// `FindFirstTrackdir`: returns the first Trackdir from `TrackdirBits` or `INVALID_TRACKDIR`.
///
/// This function returns the first Trackdir in the given `TrackdirBits` value or
/// `INVALID_TRACKDIR` if the value is `TRACKDIR_BIT_NONE`. The `TrackdirBits` must not be
/// `INVALID_TRACKDIR_BIT`.
pub fn find_first_trackdir(trackdirs: TrackdirBits) -> Trackdir {
    native_check!(trackdirs & !TrackdirBits::TRACKDIR_BIT_MASK == TrackdirBits::TRACKDIR_BIT_NONE);
    if trackdirs == TrackdirBits::TRACKDIR_BIT_NONE {
        Trackdir::INVALID_TRACKDIR
    } else {
        Trackdir::from_underlying(find_first_bit(u64::from(trackdirs.to_underlying())))
    }
}

/*
 * Functions describing logical relations between Tracks, TrackBits, Trackdirs
 * TrackdirBits, Direction and DiagDirections.
 */

/// `ReverseTrackdir`: maps a trackdir to the reverse trackdir.
///
/// Returns the reverse trackdir of a Trackdir value. The reverse trackdir is the same track
/// with the other direction on it.
pub fn reverse_trackdir(trackdir: Trackdir) -> Trackdir {
    native_assert!(is_valid_trackdir_for_road_vehicle(trackdir));
    Trackdir::from_underlying(trackdir.to_underlying() ^ 8)
}

/// `TrackdirToTrack`: returns the Track that a given Trackdir represents.
///
/// This function filters the Track which is used in the Trackdir value and returns it as a
/// Track value.
pub fn trackdir_to_track(trackdir: Trackdir) -> Track {
    native_assert!(is_valid_trackdir(trackdir));
    Track::from_underlying(trackdir.to_underlying() & 0x7)
}

/// `TrackToTrackdir`: returns a Trackdir for the given Track.
///
/// Since every Track corresponds to two Trackdirs, we choose the one which points between
/// NE and S. Note that the actual implementation is quite futile, but this might change in
/// the future.
pub fn track_to_trackdir(track: Track) -> Trackdir {
    native_assert!(is_valid_track(track));
    Trackdir::from_underlying(track.to_underlying())
}

/// `TrackToTrackdirBits`: returns a `TrackdirBit` mask from a given Track.
///
/// The `TrackdirBit` mask contains the two `TrackdirBits` that correspond with the given
/// Track (one for each direction).
pub fn track_to_trackdir_bits(track: Track) -> TrackdirBits {
    let td = track_to_trackdir(track);
    trackdir_to_trackdir_bits(td) | trackdir_to_trackdir_bits(reverse_trackdir(td))
}

/// `TrackdirBitsToTrackBits`: discards all directional information from a `TrackdirBits`
/// value. Any Track which is present in either direction will be present in the result.
#[allow(
    clippy::cast_possible_truncation,
    reason = "TrackdirBitsToTrackBits' (TrackBits) cast of the masked bits"
)]
pub const fn trackdir_bits_to_track_bits(bits: TrackdirBits) -> TrackBits {
    TrackBits::from_underlying(
        ((bits.to_underlying() | (bits.to_underlying() >> 8))
            & TrackBits::TRACK_BIT_MASK.to_underlying() as u16) as u8,
    )
}

/// `TrackBitsToTrackdirBits`: converts `TrackBits` to `TrackdirBits` while allowing both
/// directions.
pub const fn track_bits_to_trackdir_bits(bits: TrackBits) -> TrackdirBits {
    TrackdirBits::from_underlying((bits.to_underlying() as u16).wrapping_mul(0x101))
}

/// `HasTrack`: checks whether a `TrackBits` has a given Track.
pub fn has_track(tracks: TrackBits, track: Track) -> bool {
    native_assert!(is_valid_track(track));
    has_bit(tracks.to_underlying(), track.to_underlying())
}

/// `HasTrackdir`: checks whether a `TrackdirBits` has a given Trackdir.
pub fn has_trackdir(trackdirs: TrackdirBits, trackdir: Trackdir) -> bool {
    native_assert!(is_valid_trackdir(trackdir));
    has_bit(trackdirs.to_underlying(), trackdir.to_underlying())
}

/// `TrackStatusToTrackdirBits`: returns the present-trackdir-information of a `TrackStatus`.
#[allow(
    clippy::cast_possible_truncation,
    reason = "TrackStatusToTrackdirBits' (TrackdirBits) cast of the masked status"
)]
pub const fn track_status_to_trackdir_bits(ts: TrackStatus) -> TrackdirBits {
    TrackdirBits::from_underlying(
        (ts & TrackdirBits::TRACKDIR_BIT_MASK.to_underlying() as u32) as u16,
    )
}

/// `TrackStatusToTrackBits`: returns the present-track-information of a `TrackStatus`.
pub const fn track_status_to_track_bits(ts: TrackStatus) -> TrackBits {
    trackdir_bits_to_track_bits(track_status_to_trackdir_bits(ts))
}

/// `TrackStatusToRedSignals`: returns the red-signal-information of a `TrackStatus`.
///
/// Note: The result may contain red signals for non-present tracks.
#[allow(
    clippy::cast_possible_truncation,
    reason = "TrackStatusToRedSignals' (TrackdirBits) cast of the masked status"
)]
pub const fn track_status_to_red_signals(ts: TrackStatus) -> TrackdirBits {
    TrackdirBits::from_underlying(
        ((ts >> 16) & TrackdirBits::TRACKDIR_BIT_MASK.to_underlying() as u32) as u16,
    )
}

/// `CombineTrackStatus`: builds a `TrackStatus` from the present trackdirs and the red
/// signals.
pub const fn combine_track_status(
    trackdirbits: TrackdirBits,
    red_signals: TrackdirBits,
) -> TrackStatus {
    (trackdirbits.to_underlying() as u32) | ((red_signals.to_underlying() as u32) << 16)
}

/// `NextTrackdir`: maps a trackdir to the trackdir that you will end up on if you go
/// straight ahead.
///
/// This will be the same trackdir for diagonal trackdirs, but a different (alternating) one
/// for straight trackdirs.
pub fn next_trackdir(trackdir: Trackdir) -> Trackdir {
    /// `_next_trackdir[TRACKDIR_END]`, whose last two entries the original leaves zero.
    const NEXT_TRACKDIR: [Trackdir; Trackdir::TRACKDIR_END.to_underlying() as usize] = [
        Trackdir::TRACKDIR_X_NE,
        Trackdir::TRACKDIR_Y_SE,
        Trackdir::TRACKDIR_LOWER_E,
        Trackdir::TRACKDIR_UPPER_E,
        Trackdir::TRACKDIR_RIGHT_S,
        Trackdir::TRACKDIR_LEFT_S,
        Trackdir::INVALID_TRACKDIR,
        Trackdir::INVALID_TRACKDIR,
        Trackdir::TRACKDIR_X_SW,
        Trackdir::TRACKDIR_Y_NW,
        Trackdir::TRACKDIR_LOWER_W,
        Trackdir::TRACKDIR_UPPER_W,
        Trackdir::TRACKDIR_RIGHT_N,
        Trackdir::TRACKDIR_LEFT_N,
        Trackdir::from_underlying(0),
        Trackdir::from_underlying(0),
    ];
    native_assert!(is_valid_trackdir(trackdir));
    NEXT_TRACKDIR[usize::from(trackdir.to_underlying())]
}

/// `TrackCrossesTracks`: maps a track to all tracks that make 90 deg turns with it.
///
/// For the diagonal directions these are the complement of the direction, for the straight
/// directions these are the two vertical or horizontal tracks, depend on the given
/// direction.
pub fn track_crosses_tracks(track: Track) -> TrackBits {
    /// `_track_crosses_tracks`: maps a track to all tracks that make 90 deg turns with it.
    const TRACK_CROSSES_TRACKS: [TrackBits; Track::TRACK_END.to_underlying() as usize] = [
        TrackBits::TRACK_BIT_Y,    // TRACK_X
        TrackBits::TRACK_BIT_X,    // TRACK_Y
        TrackBits::TRACK_BIT_VERT, // TRACK_UPPER
        TrackBits::TRACK_BIT_VERT, // TRACK_LOWER
        TrackBits::TRACK_BIT_HORZ, // TRACK_LEFT
        TrackBits::TRACK_BIT_HORZ, // TRACK_RIGHT
    ];
    native_assert!(is_valid_track(track));
    TRACK_CROSSES_TRACKS[usize::from(track.to_underlying())]
}

/// `TrackdirToExitdir`: maps a trackdir to the (4-way) direction the tile is exited when
/// following that trackdir.
///
/// For the diagonal directions these are the same directions. For the straight directions
/// these are the directions from the imagined base-tile to the bordering tile which will be
/// joined if the given straight direction is leaved from the base-tile.
pub fn trackdir_to_exitdir(trackdir: Trackdir) -> DiagDirection {
    /* Maps a trackdir to the (4-way) direction the tile is exited when following
     * that trackdir. `_trackdir_to_exitdir[TRACKDIR_END]`, whose last two entries the
     * original leaves zero. */
    const TRACKDIR_TO_EXITDIR: [DiagDirection; Trackdir::TRACKDIR_END.to_underlying() as usize] = [
        DiagDirection::DIAGDIR_NE,
        DiagDirection::DIAGDIR_SE,
        DiagDirection::DIAGDIR_NE,
        DiagDirection::DIAGDIR_SE,
        DiagDirection::DIAGDIR_SW,
        DiagDirection::DIAGDIR_SE,
        DiagDirection::DIAGDIR_NE,
        DiagDirection::DIAGDIR_NE,
        DiagDirection::DIAGDIR_SW,
        DiagDirection::DIAGDIR_NW,
        DiagDirection::DIAGDIR_NW,
        DiagDirection::DIAGDIR_SW,
        DiagDirection::DIAGDIR_NW,
        DiagDirection::DIAGDIR_NE,
        DiagDirection::from_underlying(0),
        DiagDirection::from_underlying(0),
    ];
    native_assert!(is_valid_trackdir_for_road_vehicle(trackdir));
    TRACKDIR_TO_EXITDIR[usize::from(trackdir.to_underlying())]
}

/// `TrackEnterdirToTrackdir`: maps a track and an (4-way) dir to the trackdir that
/// represents the track with the entry in the given direction.
///
/// For the diagonal tracks the return value is clear, its either the matching track
/// direction or `INVALID_TRACKDIR`. For the straight tracks this returns the track
/// direction which results if you follow the `DiagDirection` and then turn by 45 deg left
/// or right on the next tile. The new direction on the new track will be the returning
/// Trackdir value. If the parameters makes no sense like the track `TRACK_UPPER` and the
/// direction `DIAGDIR_NE` (target track cannot be reached) this function returns
/// `INVALID_TRACKDIR`.
pub fn track_enterdir_to_trackdir(track: Track, diagdir: DiagDirection) -> Trackdir {
    const I: Trackdir = Trackdir::INVALID_TRACKDIR;
    /// `_track_enterdir_to_trackdir`.
    const TRACK_ENTERDIR_TO_TRACKDIR: [[Trackdir;
        DiagDirection::DIAGDIR_END.to_underlying() as usize];
        Track::TRACK_END.to_underlying() as usize] = [
        [Trackdir::TRACKDIR_X_NE, I, Trackdir::TRACKDIR_X_SW, I],
        [I, Trackdir::TRACKDIR_Y_SE, I, Trackdir::TRACKDIR_Y_NW],
        [I, Trackdir::TRACKDIR_UPPER_E, Trackdir::TRACKDIR_UPPER_W, I],
        [Trackdir::TRACKDIR_LOWER_E, I, I, Trackdir::TRACKDIR_LOWER_W],
        [Trackdir::TRACKDIR_LEFT_N, Trackdir::TRACKDIR_LEFT_S, I, I],
        [I, I, Trackdir::TRACKDIR_RIGHT_S, Trackdir::TRACKDIR_RIGHT_N],
    ];
    native_assert!(is_valid_track(track));
    native_assert!(is_valid_diag_direction(diagdir));
    TRACK_ENTERDIR_TO_TRACKDIR[usize::from(track.to_underlying())]
        [usize::from(diagdir.to_underlying())]
}

/// `TrackDirectionToTrackdir`: maps a track and a full (8-way) direction to the trackdir
/// that represents the track running in the given direction.
pub fn track_direction_to_trackdir(track: Track, dir: Direction) -> Trackdir {
    const I: Trackdir = Trackdir::INVALID_TRACKDIR;
    /// `_track_direction_to_trackdir`.
    const TRACK_DIRECTION_TO_TRACKDIR: [[Trackdir; Direction::DIR_END.to_underlying() as usize];
        Track::TRACK_END.to_underlying() as usize] = [
        [
            I,
            Trackdir::TRACKDIR_X_NE,
            I,
            I,
            I,
            Trackdir::TRACKDIR_X_SW,
            I,
            I,
        ],
        [
            I,
            I,
            I,
            Trackdir::TRACKDIR_Y_SE,
            I,
            I,
            I,
            Trackdir::TRACKDIR_Y_NW,
        ],
        [
            I,
            I,
            Trackdir::TRACKDIR_UPPER_E,
            I,
            I,
            I,
            Trackdir::TRACKDIR_UPPER_W,
            I,
        ],
        [
            I,
            I,
            Trackdir::TRACKDIR_LOWER_E,
            I,
            I,
            I,
            Trackdir::TRACKDIR_LOWER_W,
            I,
        ],
        [
            Trackdir::TRACKDIR_LEFT_N,
            I,
            I,
            I,
            Trackdir::TRACKDIR_LEFT_S,
            I,
            I,
            I,
        ],
        [
            Trackdir::TRACKDIR_RIGHT_N,
            I,
            I,
            I,
            Trackdir::TRACKDIR_RIGHT_S,
            I,
            I,
            I,
        ],
    ];
    native_assert!(is_valid_track(track));
    native_assert!(is_valid_direction(dir));
    TRACK_DIRECTION_TO_TRACKDIR[usize::from(track.to_underlying())]
        [usize::from(dir.to_underlying())]
}

/// `DiagDirToDiagTrack`: maps a (4-way) direction to the diagonal track incidating with
/// that diagdir.
pub fn diag_dir_to_diag_track(diagdir: DiagDirection) -> Track {
    native_assert!(is_valid_diag_direction(diagdir));
    Track::from_underlying(diagdir.to_underlying() & 1)
}

/// `DiagDirToDiagTrackBits`: maps a (4-way) direction to the diagonal track bits
/// incidating with that diagdir.
pub fn diag_dir_to_diag_track_bits(diagdir: DiagDirection) -> TrackBits {
    native_assert!(is_valid_diag_direction(diagdir));
    track_to_track_bits(diag_dir_to_diag_track(diagdir))
}

/// `DiagDirToDiagTrackdir`: maps a (4-way) direction to the diagonal trackdir that runs in
/// that direction.
pub fn diag_dir_to_diag_trackdir(diagdir: DiagDirection) -> Trackdir {
    /// `_dir_to_diag_trackdir`.
    const DIR_TO_DIAG_TRACKDIR: [Trackdir; DiagDirection::DIAGDIR_END.to_underlying() as usize] = [
        Trackdir::TRACKDIR_X_NE,
        Trackdir::TRACKDIR_Y_SE,
        Trackdir::TRACKDIR_X_SW,
        Trackdir::TRACKDIR_Y_NW,
    ];
    native_assert!(is_valid_diag_direction(diagdir));
    DIR_TO_DIAG_TRACKDIR[usize::from(diagdir.to_underlying())]
}

/// `_exitdir_reaches_trackdirs`: maps a diagonal direction to the all trackdirs that are
/// connected to any track entering in this direction (including those making 90 degree
/// turns).
const EXITDIR_REACHES_TRACKDIRS: [TrackdirBits;
    DiagDirection::DIAGDIR_END.to_underlying() as usize] = [
    TrackdirBits::TRACKDIR_BIT_X_NE
        .union(TrackdirBits::TRACKDIR_BIT_LOWER_E)
        .union(TrackdirBits::TRACKDIR_BIT_LEFT_N), // DIAGDIR_NE
    TrackdirBits::TRACKDIR_BIT_Y_SE
        .union(TrackdirBits::TRACKDIR_BIT_LEFT_S)
        .union(TrackdirBits::TRACKDIR_BIT_UPPER_E), // DIAGDIR_SE
    TrackdirBits::TRACKDIR_BIT_X_SW
        .union(TrackdirBits::TRACKDIR_BIT_UPPER_W)
        .union(TrackdirBits::TRACKDIR_BIT_RIGHT_S), // DIAGDIR_SW
    TrackdirBits::TRACKDIR_BIT_Y_NW
        .union(TrackdirBits::TRACKDIR_BIT_RIGHT_N)
        .union(TrackdirBits::TRACKDIR_BIT_LOWER_W), // DIAGDIR_NW
];

/// `DiagdirReachesTrackdirs`: returns all trackdirs that can be reached when entering a
/// tile from a given (diagonal) direction.
///
/// This will obviously include 90 degree turns, since no information is available about the
/// exact angle of entering.
pub fn diagdir_reaches_trackdirs(diagdir: DiagDirection) -> TrackdirBits {
    native_assert!(is_valid_diag_direction(diagdir));
    EXITDIR_REACHES_TRACKDIRS[usize::from(diagdir.to_underlying())]
}

/// `DiagdirReachesTracks`: returns all tracks that can be reached when entering a tile from
/// a given (diagonal) direction.
///
/// This will obviously include 90 degree turns, since no information is available about the
/// exact angle of entering.
pub fn diagdir_reaches_tracks(diagdir: DiagDirection) -> TrackBits {
    trackdir_bits_to_track_bits(diagdir_reaches_trackdirs(diagdir))
}

/// `TrackdirReachesTrackdirs`: maps a trackdir to the trackdirs that can be reached from it
/// (ie, when entering the next tile). This will include 90 degree turns!
pub fn trackdir_reaches_trackdirs(trackdir: Trackdir) -> TrackdirBits {
    native_assert!(is_valid_trackdir(trackdir));
    /* Note that there is no direct table for this function (there used to be),
     * but it uses two simpler tables to achieve the result */
    EXITDIR_REACHES_TRACKDIRS[usize::from(trackdir_to_exitdir(trackdir).to_underlying())]
}

/// `TrackdirCrossesTrackdirs`: maps a trackdir to all trackdirs that make 90 deg turns with
/// it.
///
/// For the diagonal tracks this returns the track direction bits of the other axis in both
/// directions, which cannot be joined by the given track direction. For the straight tracks
/// this returns all possible 90 deg turns either on the current tile (which no train can
/// joined) or on the bordering tiles.
pub fn trackdir_crosses_trackdirs(trackdir: Trackdir) -> TrackdirBits {
    use TrackdirBits as B;
    /// `_track_crosses_trackdirs`: maps a trackdir to all trackdirs that make 90 deg turns
    /// with it.
    const TRACK_CROSSES_TRACKDIRS: [TrackdirBits; Track::TRACK_END.to_underlying() as usize] = [
        B::TRACKDIR_BIT_Y_SE.union(B::TRACKDIR_BIT_Y_NW), // TRACK_X
        B::TRACKDIR_BIT_X_NE.union(B::TRACKDIR_BIT_X_SW), // TRACK_Y
        B::TRACKDIR_BIT_RIGHT_N
            .union(B::TRACKDIR_BIT_RIGHT_S)
            .union(B::TRACKDIR_BIT_LEFT_N)
            .union(B::TRACKDIR_BIT_LEFT_S), // TRACK_UPPER
        B::TRACKDIR_BIT_RIGHT_N
            .union(B::TRACKDIR_BIT_RIGHT_S)
            .union(B::TRACKDIR_BIT_LEFT_N)
            .union(B::TRACKDIR_BIT_LEFT_S), // TRACK_LOWER
        B::TRACKDIR_BIT_UPPER_W
            .union(B::TRACKDIR_BIT_UPPER_E)
            .union(B::TRACKDIR_BIT_LOWER_W)
            .union(B::TRACKDIR_BIT_LOWER_E), // TRACK_LEFT
        B::TRACKDIR_BIT_UPPER_W
            .union(B::TRACKDIR_BIT_UPPER_E)
            .union(B::TRACKDIR_BIT_LOWER_W)
            .union(B::TRACKDIR_BIT_LOWER_E), // TRACK_RIGHT
    ];
    native_assert!(is_valid_trackdir(trackdir));
    TRACK_CROSSES_TRACKDIRS[usize::from(trackdir_to_track(trackdir).to_underlying())]
}

/// `IsDiagonalTrack`: checks if a given Track is diagonal.
pub fn is_diagonal_track(track: Track) -> bool {
    native_assert!(is_valid_track(track));
    track == Track::TRACK_X || track == Track::TRACK_Y
}

/// `IsDiagonalTrackdir`: checks if a given Trackdir is diagonal.
pub fn is_diagonal_trackdir(trackdir: Trackdir) -> bool {
    native_assert!(is_valid_trackdir(trackdir));
    is_diagonal_track(trackdir_to_track(trackdir))
}

/// `TracksOverlap`: checks if the given tracks overlap, ie form a crossing. Basically this
/// means when there is more than one track on the tile, except when there are two parallel
/// tracks.
pub fn tracks_overlap(bits: TrackBits) -> bool {
    /* With no, or only one track, there is no overlap */
    if bits == TrackBits::TRACK_BIT_NONE
        || TrackBits::from_underlying(kill_first_bit(bits.to_underlying()))
            == TrackBits::TRACK_BIT_NONE
    {
        return false;
    }
    /* We know that there are at least two tracks present. When there are more
     * than 2 tracks, they will surely overlap. When there are two, they will
     * always overlap unless they are lower & upper or right & left. */
    bits != TrackBits::TRACK_BIT_HORZ && bits != TrackBits::TRACK_BIT_VERT
}

/// `TrackOverlapsTracks`: check if a given track is contained within or overlaps some other
/// tracks.
pub fn track_overlaps_tracks(tracks: TrackBits, track: Track) -> bool {
    if has_bit(tracks.to_underlying(), track.to_underlying()) {
        return true;
    }
    tracks_overlap(tracks | track_to_track_bits(track))
}

/// `IsReversingRoadTrackdir`: checks whether the trackdir means that we are reversing.
pub fn is_reversing_road_trackdir(dir: Trackdir) -> bool {
    native_assert!(is_valid_trackdir_for_road_vehicle(dir));
    (dir.to_underlying() & 0x07) >= 6
}

/// `IsStraightRoadTrackdir`: checks whether the given trackdir is a straight road.
pub fn is_straight_road_trackdir(dir: Trackdir) -> bool {
    native_assert!(is_valid_trackdir_for_road_vehicle(dir));
    (dir.to_underlying() & 0x06) == 0
}

/// `IsUphillTrackdir`: checks whether a trackdir on a specific slope is going uphill.
///
/// Valid for rail and road tracks. Valid for tile-slopes (under foundation) and
/// foundation-slopes (on foundation).
pub fn is_uphill_trackdir(slope: Slope, dir: Trackdir) -> bool {
    use TrackdirBits as B;
    /// `_uphill_trackdirs`, from `table/track_data.h`.
    const UPHILL_TRACKDIRS: [TrackdirBits; 31] = [
        B::TRACKDIR_BIT_NONE,                             //  0 SLOPE_FLAT
        B::TRACKDIR_BIT_X_SW.union(B::TRACKDIR_BIT_Y_NW), //  1 SLOPE_W   -> inclined for diagonal track
        B::TRACKDIR_BIT_X_SW.union(B::TRACKDIR_BIT_Y_SE), //  2 SLOPE_S   -> inclined for diagonal track
        B::TRACKDIR_BIT_X_SW,                             //  3 SLOPE_SW
        B::TRACKDIR_BIT_X_NE.union(B::TRACKDIR_BIT_Y_SE), //  4 SLOPE_E   -> inclined for diagonal track
        B::TRACKDIR_BIT_NONE,                             //  5 SLOPE_EW
        B::TRACKDIR_BIT_Y_SE,                             //  6 SLOPE_SE
        B::TRACKDIR_BIT_NONE,                             //  7 SLOPE_WSE -> leveled
        B::TRACKDIR_BIT_X_NE.union(B::TRACKDIR_BIT_Y_NW), //  8 SLOPE_N   -> inclined for diagonal track
        B::TRACKDIR_BIT_Y_NW,                             //  9 SLOPE_NW
        B::TRACKDIR_BIT_NONE,                             // 10 SLOPE_NS
        B::TRACKDIR_BIT_NONE,                             // 11 SLOPE_NWS -> leveled
        B::TRACKDIR_BIT_X_NE,                             // 12 SLOPE_NE
        B::TRACKDIR_BIT_NONE,                             // 13 SLOPE_ENW -> leveled
        B::TRACKDIR_BIT_NONE,                             // 14 SLOPE_SEN -> leveled
        B::TRACKDIR_BIT_NONE,                             // 15 invalid
        B::TRACKDIR_BIT_NONE,                             // 16 invalid
        B::TRACKDIR_BIT_NONE,                             // 17 invalid
        B::TRACKDIR_BIT_NONE,                             // 18 invalid
        B::TRACKDIR_BIT_NONE,                             // 19 invalid
        B::TRACKDIR_BIT_NONE,                             // 20 invalid
        B::TRACKDIR_BIT_NONE,                             // 21 invalid
        B::TRACKDIR_BIT_NONE,                             // 22 invalid
        B::TRACKDIR_BIT_X_SW.union(B::TRACKDIR_BIT_Y_SE), // 23 SLOPE_STEEP_S -> inclined for diagonal track
        B::TRACKDIR_BIT_NONE,                             // 24 invalid
        B::TRACKDIR_BIT_NONE,                             // 25 invalid
        B::TRACKDIR_BIT_NONE,                             // 26 invalid
        B::TRACKDIR_BIT_X_SW.union(B::TRACKDIR_BIT_Y_NW), // 27 SLOPE_STEEP_W -> inclined for diagonal track
        B::TRACKDIR_BIT_NONE,                             // 28 invalid
        B::TRACKDIR_BIT_X_NE.union(B::TRACKDIR_BIT_Y_NW), // 29 SLOPE_STEEP_N -> inclined for diagonal track
        B::TRACKDIR_BIT_X_NE.union(B::TRACKDIR_BIT_Y_SE), // 30 SLOPE_STEEP_E -> inclined for diagonal track
    ];
    native_assert!(is_valid_trackdir_for_road_vehicle(dir));
    has_bit(
        UPHILL_TRACKDIRS[usize::from(remove_halftile_slope(slope).to_underlying())].to_underlying(),
        dir.to_underlying(),
    )
}

/// `VehicleExitDir`: determine the side in which the vehicle will leave the tile.
pub fn vehicle_exit_dir(direction: Direction, track: TrackBits) -> DiagDirection {
    const STATE_DIR_TABLE: [TrackBits; DiagDirection::DIAGDIR_END.to_underlying() as usize] = [
        TrackBits::TRACK_BIT_RIGHT,
        TrackBits::TRACK_BIT_LOWER,
        TrackBits::TRACK_BIT_LEFT,
        TrackBits::TRACK_BIT_UPPER,
    ];

    let mut diagdir = dir_to_diag_dir(direction);

    /* Determine the diagonal direction in which we will exit this tile */
    if !has_bit(direction.to_underlying(), 0)
        && track != STATE_DIR_TABLE[usize::from(diagdir.to_underlying())]
    {
        diagdir = change_diag_dir(diagdir, DiagDirDiff::DIAGDIRDIFF_90LEFT);
    }

    diagdir
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `INVALID_TRACKDIR` and the reversing road trackdirs fail `IsValidTrackdir`.
    fn valid_trackdirs() -> impl Iterator<Item = Trackdir> {
        [0, 1, 2, 3, 4, 5, 8, 9, 10, 11, 12, 13]
            .into_iter()
            .map(Trackdir::from_underlying)
    }
    /// The failed native assertions the isolated child's recorder has received.
    fn failures() -> u32 {
        u32::try_from(crate::services_assert::failure_count()).unwrap()
    }

    #[test]
    fn native_asserts_off_retains_header_conversions() {
        if crate::services_assert::isolate_test_record(
            "track_func::tests::native_asserts_off_retains_header_conversions",
        ) {
            return;
        }
        crate::services_assert::clear_failures();
        assert_eq!(
            axis_to_track(Axis::from_underlying(2)),
            Track::from_underlying(2)
        );
        assert_eq!(failures(), 1);
        // `AxisToTrackBits` asserts only the axis: the resulting `TRACK_UPPER` is valid.
        assert_eq!(
            axis_to_track_bits(Axis::from_underlying(2)),
            TrackBits::from_underlying(4)
        );
        assert_eq!(failures(), 2);
        assert_eq!(
            track_to_track_bits(Track::from_underlying(8)),
            TrackBits::from_underlying(0)
        );
        assert_eq!(
            diag_dir_to_diag_track(DiagDirection::from_underlying(4)),
            Track::from_underlying(0)
        );
        assert!(is_reversing_road_trackdir(Trackdir::from_underlying(22)));
        assert_eq!(failures(), 5);
    }

    #[test]
    fn track_bits_to_track_masks_and_asserts_a_single_track() {
        if crate::services_assert::isolate_test_record(
            "track_func::tests::track_bits_to_track_masks_and_asserts_a_single_track",
        ) {
            return;
        }
        for (bits, track, failed) in [
            (0, 0, true),
            (255, 0, true),
            (128, 0, false),
            (65, 0, false),
            (2, 1, false),
            (3, 0, true),
        ] {
            crate::services_assert::clear_failures();
            assert_eq!(
                track_bits_to_track(TrackBits::from_underlying(bits)),
                Track::from_underlying(track)
            );
            assert_eq!(failures(), u32::from(failed));
        }
    }

    /// The twelve helpers whose original asserts, against tables written from
    /// `track_func.h` and `table/track_data.h` over their whole valid domain.
    #[test]
    fn trackdir_conversions_follow_the_original_over_their_domain() {
        if crate::services_assert::isolate_test_record(
            "track_func::tests::trackdir_conversions_follow_the_original_over_their_domain",
        ) {
            return;
        }
        crate::services_assert::clear_failures();
        for td in valid_trackdirs() {
            // `(Track)(trackdir & 0x7)`.
            assert_eq!(
                trackdir_to_track(td),
                Track::from_underlying(td.to_underlying() & 7)
            );
            // `(TrackdirBits)(1 << trackdir)`.
            assert_eq!(
                trackdir_to_trackdir_bits(td),
                TrackdirBits::from_underlying(1 << td.to_underlying())
            );
            // `_track_crosses_trackdirs[TrackdirToTrack(trackdir)]`.
            assert_eq!(
                trackdir_crosses_trackdirs(td),
                TrackdirBits::from_underlying(
                    [0x202, 0x101, 0x3030, 0x3030, 0x0c0c, 0x0c0c]
                        [usize::from(td.to_underlying() & 7)]
                )
            );
            // `IsDiagonalTrack(TrackdirToTrack(trackdir))`: `TRACK_X` and `TRACK_Y`.
            assert_eq!(is_diagonal_trackdir(td), td.to_underlying() & 7 < 2);
        }
        // `ReverseTrackdir` and `TrackdirToExitdir` take every trackdir below `TRACKDIR_END`.
        // `_trackdir_to_exitdir`: DIAGDIR_NE, SE, NE, SE, SW, SE, NE, NE, SW, NW, NW, SW, NW,
        // NE, and the two zero-filled entries.
        let exitdirs: [u8; 16] = [0, 1, 0, 1, 2, 1, 0, 0, 2, 3, 3, 2, 3, 0, 0, 0];
        for (td, exitdir) in (0u8..).zip(exitdirs) {
            assert_eq!(
                reverse_trackdir(Trackdir::from_underlying(td)),
                Trackdir::from_underlying(td ^ 8)
            );
            assert_eq!(
                trackdir_to_exitdir(Trackdir::from_underlying(td)),
                DiagDirection::from_underlying(exitdir)
            );
        }
        for track in 0..6 {
            assert_eq!(
                track_to_trackdir(Track::from_underlying(track)),
                Trackdir::from_underlying(track)
            );
            // `TrackdirToTrackdirBits(td) | TrackdirToTrackdirBits(ReverseTrackdir(td))`.
            assert_eq!(
                track_to_trackdir_bits(Track::from_underlying(track)),
                TrackdirBits::from_underlying(0x101 << track)
            );
            assert_eq!(is_diagonal_track(Track::from_underlying(track)), track < 2);
        }
        // Every valid set of trackdir bits, including none.
        for bits in (0..=u16::MAX).filter(|bits| bits & !0x3f3f == 0) {
            let first = (0..16).find(|&td| bits & (1 << td) != 0).unwrap_or(0xff);
            assert_eq!(
                find_first_trackdir(TrackdirBits::from_underlying(bits)),
                Trackdir::from_underlying(first)
            );
        }
        assert_eq!(failures(), 0);
    }

    /// The same twelve helpers on an invalid input: each records one failed assertion
    /// before its lookup.
    #[test]
    fn trackdir_conversions_assert_an_invalid_input_first() {
        if crate::services_assert::isolate_test_record(
            "track_func::tests::trackdir_conversions_assert_an_invalid_input_first",
        ) {
            return;
        }
        // The invalid inputs. Each helper that only computes records one failed check and
        // keeps the original's computation; each that indexes a table, or calls a helper
        // that asserts, stops at its own assertion first.
        let one = |f: &dyn Fn()| {
            crate::services_assert::clear_failures();
            f();
            failures()
        };
        assert_eq!(
            one(&|| assert_eq!(
                trackdir_to_track(Trackdir::TRACKDIR_RVREV_NE),
                Track::from_underlying(6)
            )),
            1
        );
        assert_eq!(
            one(&|| assert_eq!(
                reverse_trackdir(Trackdir::INVALID_TRACKDIR),
                Trackdir::from_underlying(0xf7)
            )),
            1
        );
        assert_eq!(
            one(&|| assert_eq!(
                track_to_trackdir(Track::from_underlying(6)),
                Trackdir::from_underlying(6)
            )),
            1
        );
        assert_eq!(
            one(&|| assert_eq!(
                trackdir_to_trackdir_bits(Trackdir::TRACKDIR_RVREV_NE),
                TrackdirBits::from_underlying(0x40)
            )),
            1
        );
        assert_eq!(
            one(&|| assert!(!is_diagonal_track(Track::from_underlying(6)))),
            1
        );
        assert_eq!(
            one(&|| assert_eq!(
                find_first_trackdir(TrackdirBits::INVALID_TRACKDIR_BIT),
                Trackdir::from_underlying(0)
            )),
            1
        );
        // An isolated road-reversal bit fails the mask assertion and is still found.
        assert_eq!(
            one(&|| assert_eq!(
                find_first_trackdir(TrackdirBits::from_underlying(0x0040)),
                Trackdir::from_underlying(6)
            )),
            1
        );
        // With assertions off, the nested callees assert too: `IsValidTrackdir`, then
        // `TrackdirToTrack` and `IsDiagonalTrack` on its track 6.
        assert_eq!(
            one(&|| assert!(!is_diagonal_trackdir(Trackdir::TRACKDIR_RVREV_NE))),
            3
        );
    }

    /// The first failure each helper with a nested assertion reports is its own: this file,
    /// its own predicate, and not the line the nested helper reports alone on the same input.
    #[test]
    fn a_helper_reports_its_own_assertion_before_its_callee() {
        if crate::services_assert::isolate_test_record(
            "track_func::tests::a_helper_reports_its_own_assertion_before_its_callee",
        ) {
            return;
        }
        let first = |f: &dyn Fn()| {
            crate::services_assert::clear_failures();
            f();
            crate::services_assert::failures().into_iter().next()
        };
        // Trackdir 16 fails `IsValidTrackdir` in `TrackdirCrossesTrackdirs` and again in
        // `TrackdirToTrack`, whose track 0 the table read takes.
        let td16 = Trackdir::from_underlying(16);
        let rvrev = Trackdir::TRACKDIR_RVREV_NE;
        let check = |name: &str, outer: &dyn Fn(), nested: &dyn Fn()| {
            let site = first(outer).unwrap_or_else(|| panic!("{name} reports no failure"));
            assert!(site.file.ends_with("track_func.rs"), "{name}: {site:?}");
            assert_eq!(site.expression, "is_valid_trackdir(trackdir)", "{name}");
            if let Some(inner) = first(nested) {
                assert_ne!(site.line, inner.line, "{name}: the callee's site");
            }
        };
        check(
            "trackdir_crosses_trackdirs",
            &|| {
                let _ = trackdir_crosses_trackdirs(td16);
            },
            &|| {
                let _ = trackdir_to_track(td16);
            },
        );
        check(
            "is_diagonal_trackdir",
            &|| {
                let _ = is_diagonal_trackdir(rvrev);
            },
            &|| {
                let _ = trackdir_to_track(rvrev);
            },
        );
        // `TrackdirToExitdir` takes the road reversal, so only the outer site fails.
        check(
            "trackdir_reaches_trackdirs",
            &|| {
                let _ = trackdir_reaches_trackdirs(rvrev);
            },
            &|| {
                let _ = trackdir_to_exitdir(rvrev);
            },
        );
    }

    #[test]
    fn diagdir_reaches_follow_the_original_table_and_assert_the_direction() {
        if crate::services_assert::isolate_test_record(
            "track_func::tests::diagdir_reaches_follow_the_original_table_and_assert_the_direction",
        ) {
            return;
        }
        // `_exitdir_reaches_trackdirs`, and its tracks.
        let trackdirs = [0x1009_u16, 0x0016, 0x0520, 0x2a00];
        let tracks = [0x19_u8, 0x16, 0x25, 0x2a];
        crate::services_assert::clear_failures();
        for dir in 0..4 {
            assert_eq!(
                diagdir_reaches_trackdirs(DiagDirection::from_underlying(dir)),
                TrackdirBits::from_underlying(trackdirs[usize::from(dir)])
            );
            assert_eq!(
                diagdir_reaches_tracks(DiagDirection::from_underlying(dir)),
                TrackBits::from_underlying(tracks[usize::from(dir)])
            );
        }
        assert_eq!(failures(), 0);
    }

    /// `TrackOverlapsTracks` tests `HasBit(tracks, track)` first, so a set bit answers before
    /// `TrackToTrackBits` can assert on the track.
    #[test]
    fn track_overlaps_tracks_tests_the_bit_before_converting_the_track() {
        if crate::services_assert::isolate_test_record(
            "track_func::tests::track_overlaps_tracks_tests_the_bit_before_converting_the_track",
        ) {
            return;
        }
        crate::services_assert::clear_failures();
        assert!(track_overlaps_tracks(
            TrackBits::from_underlying(1 << 6),
            Track::from_underlying(6)
        ));
        assert_eq!(failures(), 0);
        crate::services_assert::clear_failures();
        assert!(!track_overlaps_tracks(
            TrackBits::TRACK_BIT_NONE,
            Track::from_underlying(6)
        ));
        assert_eq!(failures(), 1);
        // Valid tracks: contained, crossing, and the parallel pairs that do not overlap.
        crate::services_assert::clear_failures();
        assert!(track_overlaps_tracks(
            TrackBits::TRACK_BIT_X,
            Track::TRACK_X
        ));
        assert!(track_overlaps_tracks(
            TrackBits::TRACK_BIT_X,
            Track::TRACK_Y
        ));
        assert!(!track_overlaps_tracks(
            TrackBits::TRACK_BIT_UPPER,
            Track::TRACK_LOWER
        ));
        assert!(!track_overlaps_tracks(
            TrackBits::TRACK_BIT_LEFT,
            Track::TRACK_RIGHT
        ));
        assert_eq!(failures(), 0);
    }

    #[test]
    fn track_crosses_tracks_follows_the_original_table() {
        if crate::services_assert::isolate_test_record(
            "track_func::tests::track_crosses_tracks_follows_the_original_table",
        ) {
            return;
        }
        let expected = [
            TrackBits::from_underlying(2),  // TRACK_X: TRACK_BIT_Y
            TrackBits::from_underlying(1),  // TRACK_Y: TRACK_BIT_X
            TrackBits::from_underlying(48), // TRACK_UPPER: TRACK_BIT_VERT
            TrackBits::from_underlying(48), // TRACK_LOWER: TRACK_BIT_VERT
            TrackBits::from_underlying(12), // TRACK_LEFT: TRACK_BIT_HORZ
            TrackBits::from_underlying(12), // TRACK_RIGHT: TRACK_BIT_HORZ
        ];
        crate::services_assert::clear_failures();
        for (track, bits) in (0u8..).zip(expected) {
            assert_eq!(track_crosses_tracks(Track::from_underlying(track)), bits);
        }
        assert_eq!(failures(), 0);
    }

    #[test]
    fn track_direction_to_trackdir_follows_the_original_table() {
        const I: u8 = 0xFF;
        if crate::services_assert::isolate_test_record(
            "track_func::tests::track_direction_to_trackdir_follows_the_original_table",
        ) {
            return;
        }
        // `_track_direction_to_trackdir[TRACK_END][DIR_END]`, rows by track, columns
        // DIR_N, DIR_NE, DIR_E, DIR_SE, DIR_S, DIR_SW, DIR_W, DIR_NW.
        let expected: [[u8; 8]; 6] = [
            [I, 0, I, I, I, 8, I, I],
            [I, I, I, 1, I, I, I, 9],
            [I, I, 2, I, I, I, 10, I],
            [I, I, 3, I, I, I, 11, I],
            [12, I, I, I, 4, I, I, I],
            [13, I, I, I, 5, I, I, I],
        ];
        crate::services_assert::clear_failures();
        for (track, row) in (0u8..).zip(expected.iter()) {
            for (dir, &td) in (0u8..).zip(row.iter()) {
                assert_eq!(
                    track_direction_to_trackdir(
                        Track::from_underlying(track),
                        Direction::from_underlying(dir)
                    ),
                    Trackdir::from_underlying(td),
                    "track {track}, direction {dir}"
                );
            }
        }
        assert_eq!(failures(), 0);
    }

    #[test]
    fn track_enterdir_to_trackdir_follows_the_original_table() {
        const I: u8 = 0xFF;
        if crate::services_assert::isolate_test_record(
            "track_func::tests::track_enterdir_to_trackdir_follows_the_original_table",
        ) {
            return;
        }
        // `_track_enterdir_to_trackdir[TRACK_END][DIAGDIR_END]`, rows by track, columns
        // DIAGDIR_NE, DIAGDIR_SE, DIAGDIR_SW, DIAGDIR_NW.
        let expected: [[u8; 4]; 6] = [
            [0, I, 8, I],
            [I, 1, I, 9],
            [I, 2, 10, I],
            [3, I, I, 11],
            [12, 4, I, I],
            [I, I, 5, 13],
        ];
        crate::services_assert::clear_failures();
        for (track, row) in (0u8..).zip(expected.iter()) {
            for (dir, &td) in (0u8..).zip(row.iter()) {
                assert_eq!(
                    track_enterdir_to_trackdir(
                        Track::from_underlying(track),
                        DiagDirection::from_underlying(dir)
                    ),
                    Trackdir::from_underlying(td),
                    "track {track}, direction {dir}"
                );
            }
        }
        assert_eq!(failures(), 0);
    }

    #[test]
    fn trackdir_reaches_trackdirs_follows_the_exit_direction_table() {
        if crate::services_assert::isolate_test_record(
            "track_func::tests::trackdir_reaches_trackdirs_follows_the_exit_direction_table",
        ) {
            return;
        }
        // `_exitdir_reaches_trackdirs[_trackdir_to_exitdir[trackdir]]`.
        let reaches = [0x1009_u16, 0x0016, 0x0520, 0x2a00];
        let exitdirs = [0, 1, 0, 1, 2, 1, 2, 3, 3, 2, 3, 0];
        crate::services_assert::clear_failures();
        for (td, exitdir) in valid_trackdirs().zip(exitdirs) {
            assert_eq!(
                trackdir_reaches_trackdirs(td),
                TrackdirBits::from_underlying(reaches[exitdir])
            );
        }
        assert_eq!(failures(), 0);
        // `TRACKDIR_RVREV_NE` fails `IsValidTrackdir` but passes `TrackdirToExitdir`'s road
        // assertion; `INVALID_TRACKDIR` fails both, and the first stops the lookup.
        crate::services_assert::clear_failures();
        trackdir_reaches_trackdirs(Trackdir::TRACKDIR_RVREV_NE);
        assert_eq!(failures(), 1);
    }
    /// Each helper on an invalid input stops at its own assertion, before the table read it
    /// guards: the isolated child's policy ends the process at the first failed assertion.
    macro_rules! stops_at_its_assertion {
        ($($name:ident: $call:expr;)*) => {$(
            #[test]
            fn $name() {
                if crate::services_assert::isolate_test_exit(concat!(
                    "track_func::tests::",
                    stringify!($name)
                )) {
                    return;
                }
                let _ = $call;
            }
        )*};
    }
    stops_at_its_assertion! {
        trackdir_to_exitdir_stops_at_its_assertion: trackdir_to_exitdir(Trackdir::INVALID_TRACKDIR);
        trackdir_crosses_trackdirs_stops_at_its_assertion: trackdir_crosses_trackdirs(Trackdir::INVALID_TRACKDIR);
        track_to_trackdir_bits_stops_at_its_assertion: track_to_trackdir_bits(Track::INVALID_TRACK);
        is_diagonal_trackdir_stops_at_its_assertion: is_diagonal_trackdir(Trackdir::TRACKDIR_RVREV_NE);
        diagdir_reaches_trackdirs_stops_at_its_assertion: diagdir_reaches_trackdirs(DiagDirection::INVALID_DIAGDIR);
        diagdir_reaches_tracks_stops_at_its_assertion: diagdir_reaches_tracks(DiagDirection::INVALID_DIAGDIR);
        track_crosses_tracks_stops_at_its_assertion: track_crosses_tracks(Track::from_underlying(6));
        track_direction_to_trackdir_stops_at_its_direction_assertion: track_direction_to_trackdir(Track::from_underlying(0), Direction::from_underlying(8));
        track_enterdir_to_trackdir_stops_at_its_track_assertion: track_enterdir_to_trackdir(Track::INVALID_TRACK, DiagDirection::from_underlying(0));
        track_enterdir_to_trackdir_stops_at_its_direction_assertion: track_enterdir_to_trackdir(Track::TRACK_X, DiagDirection::INVALID_DIAGDIR);
    }

    /// On `INVALID_TRACKDIR`, which `TrackdirReachesTrackdirs` and `TrackdirToExitdir` both
    /// reject, the first failure is the outer site, before the inner helper or the table
    /// lookup: the line the road reversal, which only the outer guard rejects, reports there.
    #[test]
    fn trackdir_reaches_trackdirs_stops_at_its_own_assertion_first() {
        use std::sync::atomic::{AtomicU32, Ordering};
        const EXIT: i32 = 88;
        const MARKER: &str = "track_func test: the outer site failed first";
        static OUTER: AtomicU32 = AtomicU32::new(0);
        extern "C" fn remember(_: *const u8, _: usize, _: *const u8, _: usize, line: u32) {
            OUTER.store(line, Ordering::SeqCst);
        }
        extern "C" fn stop(_: *const u8, _: usize, _: *const u8, _: usize, line: u32) {
            if line == OUTER.load(Ordering::SeqCst) {
                eprintln!("{MARKER}");
                std::process::exit(EXIT);
            }
            std::process::exit(EXIT + 1);
        }
        if crate::services_assert::isolate_test_ends(
            "track_func::tests::trackdir_reaches_trackdirs_stops_at_its_own_assertion_first",
            EXIT,
            MARKER,
        ) {
            return;
        }
        crate::services_assert::bind_test_check(remember);
        let _ = trackdir_reaches_trackdirs(Trackdir::TRACKDIR_RVREV_NE);
        assert_ne!(
            OUTER.load(Ordering::SeqCst),
            0,
            "the outer guard rejects the reversal"
        );
        crate::services_assert::bind_test_check(stop);
        let _ = trackdir_reaches_trackdirs(Trackdir::INVALID_TRACKDIR);
        unreachable!("an invalid trackdir fails an assertion");
    }
}
