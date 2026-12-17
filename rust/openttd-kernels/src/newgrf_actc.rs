/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `newgrf/newgrf_actc.cpp`: `NewGRF` Action 0x0C handler.
use crate::debug::{Bytes, grf_msg};
use crate::newgrf_bytereader::ByteReader;
use crate::newgrf_loading::str_make_valid;

/// `GRFComment`: Action 0x0C.
pub(crate) fn grf_comment(buf: &mut ByteReader) {
    // <0C> [<ignored...>]
    //
    // V ignored       Anything following the 0C is ignored

    if !buf.has_data(1) {
        return;
    }

    let text = buf.read_string();
    grf_msg!(2, "GRFComment: {}", Bytes(&str_make_valid(text)));
}
