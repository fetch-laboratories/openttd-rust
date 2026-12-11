/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Functions related to text effects (`texteff.hpp`).

/// `TextEffectID`: the identifier of a text effect, a plain `uint16_t` in the original.
pub(crate) type TextEffectID = u16;

/// `INVALID_TE_ID`: no text effect.
pub(crate) const INVALID_TE_ID: TextEffectID = u16::MAX;
