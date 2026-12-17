/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `airport_sl.cpp`: code handling saving and loading airport ids.

use super::newgrf_sl::NewGRFMappingChunkHandler;
use crate::override_manager::{airport_mngr, airporttile_mngr};

/// The airport mapping chunk.
pub(super) static APID: NewGRFMappingChunkHandler = NewGRFMappingChunkHandler {
    id: b"APID",
    mapping: airport_mngr,
};

/// The airport tile mapping chunk.
pub(super) static ATID: NewGRFMappingChunkHandler = NewGRFMappingChunkHandler {
    id: b"ATID",
    mapping: airporttile_mngr,
};
