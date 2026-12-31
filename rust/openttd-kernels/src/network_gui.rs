/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `network/network_gui.h`: what the network code shares with the windows of `network_gui.cpp`,
//! which are C++ (#1519).

/// `NetworkRelayWindowCloseData`: values used for the data to the window that asks for the relay
/// when it closes.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NetworkRelayWindowCloseData(u8);
crate::enum_type::impl_underlying!(NetworkRelayWindowCloseData, u8; to_underlying);

impl NetworkRelayWindowCloseData {
    /// Relay request is handled, either by user or by timeout.
    pub(crate) const NRWCD_HANDLED: Self = Self(1);
}
