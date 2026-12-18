/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Defines all the types of the game, like IDs of various objects (`script_types.hpp`).

/// `ScriptErrorType`: the type of the error codes a script reads (`using ScriptErrorType =
/// uint32_t`). Its values are `ScriptError::ErrorMessages` (`script_error.rs`).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ScriptErrorType(u32);
crate::strong_typedef_type::impl_base!(ScriptErrorType, u32; from_base, base);
