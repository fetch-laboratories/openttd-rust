/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `townname_type.h`: shared town-name generator parameters.
//!
//! The constructors read the `NewGRF` town-name list and a live town's fields, which the
//! game-state mutex serializes; the exports' `out` is a writable native `TownNameParams` and
//! `town` a live town.
use crate::strings_type::{BUILTIN_TOWNNAME_GENERATOR_COUNT, SPECSTR_TOWNNAME_START};

/// `TownNames`: the set of town names already in use, as `std::set<std::string>`.
pub type TownNames = std::collections::BTreeSet<Vec<u8>>;

/// Struct holding parameters used to generate town name.
/// Speeds things up a bit because these values are computed only once per name generation.
#[repr(C)]
pub struct TownNameParams {
    /// newgrf ID (0 if not used)
    pub grfid: u32,
    /// town name style
    pub r#type: u16,
}

impl TownNameParams {
    /// Initializes this struct from language ID
    /// @param `town_name` town name 'language' ID
    #[allow(
        unsafe_code,
        reason = "Reads the NewGRF town-name list, which the game-state mutex serializes"
    )]
    #[allow(
        clippy::cast_possible_truncation,
        reason = "TownNameParams(uint8_t) stores the uint16_t type (townname_type.h)"
    )]
    pub(crate) unsafe fn new(town_name: u8) -> Self {
        if u32::from(town_name) >= BUILTIN_TOWNNAME_GENERATOR_COUNT {
            let gen_ = u16::from(town_name) - BUILTIN_TOWNNAME_GENERATOR_COUNT as u16;
            Self {
                // SAFETY: the module contract; the caller holds the game-state mutex.
                grfid: unsafe { crate::newgrf_townname::get_grf_town_name_id(gen_) },
                // SAFETY: as for `grfid`.
                r#type: unsafe { crate::newgrf_townname::get_grf_town_name_type(gen_) },
            }
        } else {
            Self {
                grfid: 0,
                r#type: SPECSTR_TOWNNAME_START.base() as u16 + u16::from(town_name),
            }
        }
    }

    /// Initializes this struct from town data
    /// @param t town for which we will be printing name later
    #[allow(
        unsafe_code,
        reason = "Reads the NewGRF town-name list, which the game-state mutex serializes"
    )]
    #[allow(
        clippy::cast_possible_truncation,
        reason = "TownNameParams(const Town *) stores SPECSTR_TOWNNAME_START to the uint16_t type (townname.cpp)"
    )]
    pub(crate) unsafe fn from_town(t: &crate::town::State) -> Self {
        let simulation = &t.simulation;
        // by default, use supplied data
        let mut params = Self {
            grfid: simulation.townnamegrfid,
            r#type: simulation.townnametype,
        };
        if params.grfid != 0
            // SAFETY: the module contract; the caller holds the game-state mutex.
            && unsafe { crate::newgrf_townname::get_grf_town_name(params.grfid) }.is_null()
        {
            // Fallback to the first built in town name (English).
            params.grfid = 0;
            params.r#type = SPECSTR_TOWNNAME_START.base() as u16;
        }
        params
    }
}

/// # Safety
/// `out` is writable, `town` is live, and the caller holds the game-state mutex.
#[allow(
    unsafe_code,
    reason = "Native export writing a TownNameParams for a live town"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_name_params_for_town(
    out: *mut TownNameParams,
    town: *const crate::town::State,
) {
    // SAFETY: the module contract: `out` is writable and `town` is live.
    unsafe {
        out.write(TownNameParams::from_town(&*town));
    }
}

/// # Safety
/// `out` is writable, and the native caller holds the game-state mutex.
#[allow(
    unsafe_code,
    reason = "Native export writing a TownNameParams for a town-name style"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_name_params(out: *mut TownNameParams, style: u8) {
    // SAFETY: the module contract: `out` is writable.
    unsafe {
        out.write(TownNameParams::new(style));
    }
}

crate::abi::layouts! {
    fn abi_layout;
    "TownNameParams" ["probe"] => TownNameParams { grfid, r#type => type };
}
