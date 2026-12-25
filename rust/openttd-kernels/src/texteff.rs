/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Functions related to text effects (`texteff.hpp`).

use crate::vehicle::VehicleRef;

/// `TextEffectID`: the identifier of a text effect, a plain `uint16_t` in the original.
pub(crate) type TextEffectID = u16;

/// `INVALID_TE_ID`: no text effect.
pub(crate) const INVALID_TE_ID: TextEffectID = u16::MAX;

/// `HideFillingPercent(&v->fill_percent_te_id)`: hide vehicle loading indicators.
/// `remove_text_effect` is `RemoveTextEffect`.
#[expect(
    unsafe_code,
    reason = "a field-sized load and store of the live vehicle"
)]
pub(crate) fn hide_filling_percent(remove_text_effect: extern "C" fn(TextEffectID), v: VehicleRef) {
    let te_id = v.fill_percent_te_id_address();
    // SAFETY: The live vehicle's field; the removal between the accesses reaches no vehicle.
    unsafe {
        if te_id.read() == INVALID_TE_ID {
            return;
        }

        remove_text_effect(te_id.read());
        te_id.write(INVALID_TE_ID);
    }
}
