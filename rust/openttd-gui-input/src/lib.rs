/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The preloaded library of the `gui-*` scenarios (`tools/simulation/gui.py`).
//!
//! It stands between a game and the system's libraries: it answers the calls for input
//! from a script, keeps a clock that moves only when the game sleeps, and records the
//! pixels of every update of the window. No connection leaves the machine: the game reaches the
//! servers of its script and is refused anywhere else. Both games run with the same library and script,
//! so equal records mean equal frames in every round.
//!
//! - [`script`] reads the script and gives each round its events.
//! - [`clock`] is the clock.
//! - [`peer`] plays the servers that a script has the game connect to.
//! - [`screen`] finds the pixels that changed.
//! - `exports` holds the replaced functions. They are absent from the test program, which
//!   would otherwise run on this clock.
//!
//! Nothing but Linux x86-64 runs these scenarios, so the crate is empty elsewhere. The
//! harness compiles it with `rustc` alone; it can have no dependencies.

#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

mod clock;
#[cfg(not(test))]
mod exports;
mod peer;
mod screen;
mod script;
