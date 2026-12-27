/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `company_func.h`: `_current_company`, the company that the running command, script or loop
//! acts for.
//!
//! C++ reads and writes the static in place. The game-state mutex serializes every access, and
//! no reference to the static is formed: each access is one load or store of its byte.
#![deny(unsafe_code)]

use crate::company_identity::company_colour;
use crate::company_type::{CompanyID, MAX_COMPANIES};
use crate::game_state::GameState;
use crate::gfx_type::{Colours, PaletteID};
use crate::industrytype::NativeVec;
use crate::services::Services;
use crate::sprite::get_colour_palette;

/// `_current_company`: company currently doing an action.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(export_name = "_current_company")]
static CURRENT_COMPANY: GameState<CompanyID> = GameState::new(CompanyID::from_base(0));

/// `_company_manager_face`: for company manager face storage in openttd.cfg. C++ reads and writes
/// it in place.
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_company_manager_face")]
pub(crate) static COMPANY_MANAGER_FACE: GameState<NativeVec<u8>> = GameState::new(NativeVec::new());

/// `_current_company`, read at the original's observation point.
#[expect(unsafe_code, reason = "a field-sized load of the process-wide static")]
pub(crate) fn current_company() -> CompanyID {
    // SAFETY: The module's contract.
    unsafe { CURRENT_COMPANY.get().read() }
}

/// `_current_company = company`.
#[expect(unsafe_code, reason = "a field-sized store of the process-wide static")]
pub(crate) fn set_current_company(company: CompanyID) {
    // SAFETY: The module's contract.
    unsafe { CURRENT_COMPANY.get().write(company) };
}

/// `_local_company`: company controlled by the human player at this client. Can also be
/// `COMPANY_SPECTATOR`.
#[must_use]
pub fn local_company(s: &Services) -> CompanyID {
    CompanyID::from_base((s.local_company)())
}

/// `GetCompanyPalette` (`company_cmd.cpp`): get the palette for recolouring with the colour of a
/// company.
///
/// The sign list of the scenario editor asks for that of `OWNER_DEITY`. The original then reads
/// behind its array of colours, where its Linux build has a zero, which is dark blue.
pub(crate) fn get_company_palette(company: CompanyID) -> PaletteID {
    let colour = if company.base() < MAX_COMPANIES {
        company_colour(company)
    } else {
        Colours::COLOUR_DARK_BLUE
    };
    get_colour_palette(colour)
}

/// `GetCompanyPalette`, for the C++ drawing and windows.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_get_company_palette(company: u8) -> PaletteID {
    get_company_palette(CompanyID::from_base(company))
}

/// `_company_manager_face = value`.
#[cfg(test)]
#[expect(unsafe_code, reason = "assigns a string that C++ shares")]
pub(crate) fn set_company_manager_face(value: &[u8]) {
    // SAFETY: The module's contract, and `value` is live for the call.
    unsafe { NativeVec::assign(COMPANY_MANAGER_FACE.get(), value.as_ptr(), value.len()) };
}

/// `_company_manager_face`: a copy of the setting's bytes.
#[expect(unsafe_code, reason = "reads a string that C++ shares")]
pub(crate) fn company_manager_face() -> Vec<u8> {
    // SAFETY: The module's contract; the borrow ends with the copy.
    unsafe { &*COMPANY_MANAGER_FACE.get() }.to_vec()
}
