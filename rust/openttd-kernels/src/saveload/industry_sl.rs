/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `industry_sl.cpp`'s `NewGRF` mapping chunks; its pool chunks stay native.

use super::newgrf_sl::NewGRFMappingChunkHandler;
use crate::override_manager::{industile_mngr, industry_mngr};

/// The industry mapping chunk.
pub(super) static IIDS: NewGRFMappingChunkHandler = NewGRFMappingChunkHandler {
    id: b"IIDS",
    mapping: industry_mngr,
};

/// The industry tile mapping chunk.
pub(super) static TIDS: NewGRFMappingChunkHandler = NewGRFMappingChunkHandler {
    id: b"TIDS",
    mapping: industile_mngr,
};
