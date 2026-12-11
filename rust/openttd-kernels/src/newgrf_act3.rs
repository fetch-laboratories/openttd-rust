/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `newgrf/newgrf_act3.cpp`: `NewGRF` Action 0x03 handler. Its `TranslateCargo` is here, which
//! the station handlers of `station_definitions.rs` call too; the action's reader is in
//! [`loading`].
pub(crate) mod loading;
use crate::bitmath_func::gb;
use crate::cargo_registry::{get_cargo_translation_table, get_cargo_type_by_label};
use crate::cargo_type::{CargoLabel, CargoType, is_valid_cargo_type};
use crate::debug::{Char, grf_msg};
use crate::newgrf::{GRFFileRef, GrfSpecFeature};
use crate::newgrf_commons::CargoGRFFileProps;

/// `GB(cl.base(), start, 8)`: one character of a cargo label, as `{:c}` prints it.
#[allow(
    clippy::cast_possible_truncation,
    reason = "GB(cl.base(), start, 8) fits the char that fmt's {:c} formats"
)]
fn label_char(cl: CargoLabel, start: u8) -> Char {
    Char(gb(cl.base(), start, 8) as u8)
}

/// `TranslateCargo`. `grffile` is `_cur_gps.grffile`, which the station handlers pass from
/// the file they already hold.
pub(crate) fn translate_cargo(
    feature: GrfSpecFeature,
    ctype: u8,
    grffile: GRFFileRef<'_>,
) -> CargoType {
    // Special cargo types for purchase list and stations
    if (feature == GrfSpecFeature::GSF_STATIONS || feature == GrfSpecFeature::GSF_ROADSTOPS)
        && ctype == 0xFE
    {
        return CargoGRFFileProps::SG_DEFAULT_NA;
    }
    if ctype == 0xFF {
        return CargoGRFFileProps::SG_PURCHASE;
    }

    let cargo_list = get_cargo_translation_table(grffile);

    // Check if the cargo type is out of bounds of the cargo translation table
    if usize::from(ctype) >= cargo_list.size {
        // The maximum is the file's own list, which is not the table tested when the file
        // installed none; with an empty list it wraps.
        #[allow(
            clippy::cast_possible_truncation,
            reason = "(unsigned int)_cur_gps.grffile->cargo_list.size() - 1"
        )]
        let max = (grffile.cargo_list().size as u32).wrapping_sub(1);
        grf_msg!(
            1,
            "TranslateCargo: Cargo type {} out of range (max {}), skipping.",
            ctype,
            max
        );
        return CargoType::INVALID_CARGO;
    }

    // Look up the cargo label from the translation table
    let cl = cargo_list.as_slice()[usize::from(ctype)];
    if cl == CargoLabel::CT_INVALID {
        grf_msg!(
            5,
            "TranslateCargo: Cargo type {} not available in this climate, skipping.",
            ctype
        );
        return CargoType::INVALID_CARGO;
    }

    let cargo_type = get_cargo_type_by_label(cl);
    if !is_valid_cargo_type(cargo_type) {
        grf_msg!(
            5,
            "TranslateCargo: Cargo '{}{}{}{}' unsupported, skipping.",
            label_char(cl, 24),
            label_char(cl, 16),
            label_char(cl, 8),
            label_char(cl, 0)
        );
        return CargoType::INVALID_CARGO;
    }

    grf_msg!(
        6,
        "TranslateCargo: Cargo '{}{}{}{}' mapped to cargo type {}.",
        label_char(cl, 24),
        label_char(cl, 16),
        label_char(cl, 8),
        label_char(cl, 0),
        cargo_type.base()
    );
    cargo_type
}
