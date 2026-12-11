/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `newgrf/newgrf_stringmapping.cpp`'s `MapGRFStringID`: `NewGRF` string mapping. The mapping of
//! original TTD string IDs, `TTDPStringIDToOTTDStringIDMapping`, is unported and reached through
//! the text table's leaf.
use crate::math::is_inside_mm;
use crate::newgrf_text::{Services, get_grf_string_id};
use crate::newgrf_text_type::GRFStringID;
use crate::strings_type::StringID;

/// `MapGRFStringID`: used when setting an object's property to map to the GRF's strings while
/// taking in consideration the "drift" between `TTDPatch` string system and `OpenTTD`'s one.
pub(crate) fn map_grf_string_id(s: &Services, grfid: u32, mut str: GRFStringID) -> StringID {
    if is_inside_mm(str.base() as usize, 0xD800, 0x10000) {
        // General text provided by NewGRF.
        // In the specs this is called the 0xDCxx range (misc persistent texts),
        // but we meanwhile extended the range to 0xD800-0xFFFF.
        // Note: We are not involved in the "persistent" business, since we do not store
        // any NewGRF strings in savegames.
        get_grf_string_id(grfid, str)
    } else if is_inside_mm(str.base() as usize, 0xD000, 0xD800) {
        // Callback text provided by NewGRF.
        // In the specs this is called the 0xD0xx range (misc graphics texts).
        // These texts can be returned by various callbacks.
        //
        // Due to how TTDP implements the GRF-local- to global-textid translation
        // texts included via 0x80 or 0x81 control codes have to add 0x400 to the textid.
        // We do not care about that difference and just mask out the 0x400 bit.
        str = GRFStringID::from_base(str.base() & !0x400);
        get_grf_string_id(grfid, str)
    } else {
        // The NewGRF wants to include/reference an original TTD string.
        // Try our best to find an equivalent one.
        StringID::from_base((s.ttdp_string_id_to_ottd_string_id_mapping)(str.base()))
    }
}

/// `MapGRFStringID` for its C++ callers.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_grf_text_map(s: &Services, grfid: u32, str: u32) -> u32 {
    map_grf_string_id(s, grfid, GRFStringID::from_base(str)).base()
}
