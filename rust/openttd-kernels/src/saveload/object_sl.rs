/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `object_sl.cpp`'s `NewGRF` mapping chunk; its pool chunk stays native.

use super::newgrf_sl::NewGRFMappingChunkHandler;
use crate::override_manager::object_mngr;

/// The object mapping chunk.
pub(super) static OBID: NewGRFMappingChunkHandler = NewGRFMappingChunkHandler {
    id: b"OBID",
    mapping: object_mngr,
};
