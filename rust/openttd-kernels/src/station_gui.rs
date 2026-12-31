/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Station GUI (`station_gui.h`): what the construction toolbars call of the coverage texts and of
//! the window that asks what to join, which are still C++ (#1516).
//!
//! # Safety
//! Every call is synchronous, on the thread that holds the game state.

use crate::geometry_type::Rect;
use crate::station_type::StationID;
use crate::tilearea::TileArea;
use crate::window_gui::WindowRef;
use crate::window_openers::openers;
use std::mem::MaybeUninit;

/// `StationCoverageType`: types of cargo to display for station coverage.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StationCoverageType(u8);
impl StationCoverageType {
    /// Draw only passenger class cargoes.
    pub const SCT_PASSENGERS_ONLY: Self = Self(0);
    /// Draw all non-passenger class cargoes.
    pub const SCT_NON_PASSENGERS_ONLY: Self = Self(1);
    /// Draw all cargoes.
    pub const SCT_ALL: Self = Self(2);
}

/// `StationPickerCmdProc`: a command that builds a station or a waypoint. Its members are what the
/// original's lambda captures.
///
/// The window that asks what to join keeps a copy until a click.
pub trait StationPickerCmd: Copy + 'static {
    /// The original's call of the function: with `test`, whether the command would succeed;
    /// otherwise post it, to join the station `to_join`.
    fn call(self, test: bool, to_join: StationID) -> bool;
}

crate::abi::shared_records! {
    fn abi_record;
    /// The bytes of a [`StationPickerCmd`], which C++ copies into its `std::function`. Only as bytes
    /// may it copy the ones that the command leaves unset. The size is that of the captures of a road
    /// stop, the largest.
    #[derive(Clone, Copy, Debug)]
    "StationPickerCaptures" ["station_gui"] => pub struct StationPickerCaptures {
        /// The members of the command, at no alignment.
        pub bytes: [MaybeUninit<u8>; 32] => "std::array<std::byte, 32>",
    }
}

impl StationPickerCaptures {
    /// The captures of `cmd`.
    #[expect(unsafe_code, reason = "writes a plain value into its storage")]
    fn of<C: StationPickerCmd>(cmd: C) -> Self {
        const {
            assert!(
                size_of::<C>() <= size_of::<Self>(),
                "the captures of the command fit"
            );
        };
        let mut captures = Self {
            bytes: [MaybeUninit::uninit(); 32],
        };
        // SAFETY: The assertion above: the local storage is large enough, and the write needs no alignment.
        unsafe { (&raw mut captures).cast::<C>().write_unaligned(cmd) };
        captures
    }
}

/// Call the command whose captures C++ holds.
///
/// # Safety
/// `captures` is a copy of what [`StationPickerCaptures::of`] made of a `C`.
#[expect(unsafe_code, reason = "reads the captures back")]
unsafe extern "C" fn call_captured<C: StationPickerCmd>(
    captures: *const StationPickerCaptures,
    test: bool,
    to_join: StationID,
) -> u8 {
    // SAFETY: The function's contract; a `C` is `Copy`, and the read needs no alignment.
    let cmd = unsafe { captures.cast::<C>().read_unaligned() };
    cmd.call(test, to_join).into()
}

/// `DrawStationCoverageAreaText`: calculates and draws the accepted or supplied cargo around the
/// selected tile(s).
///
/// `r` is where the string is to be drawn, `sct` which type of cargo is to be displayed
/// (passengers/non-passengers), and `rad` the radius around selected tile(s) to be searched. If
/// supplied cargoes should be drawn, `supplies` is set, else accepted cargoes are. Returns the y
/// value below the string that was drawn.
#[must_use]
pub fn draw_station_coverage_area_text(
    r: Rect,
    sct: StationCoverageType,
    rad: i32,
    supplies: bool,
) -> i32 {
    (openers().draw_station_coverage_area_text)(&raw const r, sct, rad, supplies)
}

/// `CheckRedrawStationCoverage`: check whether we need to redraw the station coverage text. If it
/// is needed actually make the window `w` for redrawing.
pub fn check_redraw_station_coverage(w: WindowRef) {
    (openers().check_redraw_station_coverage)(w.as_ptr());
}

/// `ShowSelectStationIfNeeded`: show the station selection window when needed. If not, build the
/// station. `ta` is the area to build the station in, and `proc` the function called to execute the
/// build command.
///
/// The call can reset the tool, which enters the toolbar, and open and close windows.
pub fn show_select_station_if_needed<C: StationPickerCmd>(ta: TileArea, proc: C) {
    let captures = StationPickerCaptures::of(proc);
    let show = openers().show_select_station_if_needed;
    show(ta.tile, ta.w, ta.h, &raw const captures, call_captured::<C>);
}

/// `CheckRedrawRailWaypointCoverage`: check whether we need to redraw the waypoint coverage of the
/// toolbar `w`.
pub fn check_redraw_rail_waypoint_coverage(w: WindowRef) {
    (openers().check_redraw_rail_waypoint_coverage)(w.as_ptr());
}

/// `ShowSelectRailWaypointIfNeeded`: show the rail waypoint selection window when needed. If not,
/// build the waypoint. The arguments are those of [`show_select_station_if_needed`].
pub fn show_select_rail_waypoint_if_needed<C: StationPickerCmd>(ta: TileArea, proc: C) {
    let captures = StationPickerCaptures::of(proc);
    let show = openers().show_select_rail_waypoint_if_needed;
    show(ta.tile, ta.w, ta.h, &raw const captures, call_captured::<C>);
}

/// `CheckRedrawRoadWaypointCoverage`: check whether we need to redraw the waypoint coverage of the
/// toolbar `w`.
pub fn check_redraw_road_waypoint_coverage(w: WindowRef) {
    (openers().check_redraw_road_waypoint_coverage)(w.as_ptr());
}

/// `ShowSelectRoadWaypointIfNeeded`: show the road waypoint selection window when needed. If not,
/// build the waypoint. The arguments are those of [`show_select_station_if_needed`].
pub fn show_select_road_waypoint_if_needed<C: StationPickerCmd>(ta: TileArea, proc: C) {
    let captures = StationPickerCaptures::of(proc);
    let show = openers().show_select_road_waypoint_if_needed;
    show(ta.tile, ta.w, ta.h, &raw const captures, call_captured::<C>);
}
