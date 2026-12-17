/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `NewGRF` string mapping (`newgrf/newgrf_stringmapping.cpp`, `.h`): the strings a property
//! names, mapped once every file is loaded.
//!
//! `_string_to_grf_mapping` is a process-wide static, serialised by the game-state mutex like
//! every loader entry. A mapping holds the address of a member, a spec or an index, as the
//! original's captures do, valid under the loader's contract from the property that adds it
//! to `FinaliseStringMapping` in the same load. `ResetNewGRFData` does not clear the list.
use crate::debug::debug;
use crate::game_state::GameState;
use crate::math::is_inside_mm;
use crate::newgrf::GRFFileRef;
use crate::newgrf_text::get_grf_string_id;
use crate::newgrf_text_type::GRFStringID;
use crate::services::Services as Shared;
use crate::services_assert::native_assert;
use crate::strings_type::StringID;
use crate::table::strings::{
    STR_ABBREV_FIZZY_DRINKS, STR_ABBREV_NOTHING, STR_BAGS, STR_CARGO_PLURAL_FIZZY_DRINKS,
    STR_CARGO_PLURAL_NOTHING, STR_CARGO_SINGULAR_FIZZY_DRINK, STR_CARGO_SINGULAR_NOTHING,
    STR_COLOUR_DARK_BLUE, STR_COLOUR_WHITE, STR_CRATES, STR_EMPTY,
    STR_ERROR_CAN_ONLY_BE_POSITIONED, STR_ERROR_CAN_T_CONSTRUCT_THIS_INDUSTRY,
    STR_ERROR_FOREST_CAN_ONLY_BE_PLANTED, STR_INDUSTRY_NAME_COAL_MINE,
    STR_INDUSTRY_NAME_SUGAR_MINE, STR_ITEMS, STR_LITERS, STR_NEWS_INDUSTRY_CLOSURE_GENERAL,
    STR_NEWS_INDUSTRY_CLOSURE_LACK_OF_TREES, STR_NEWS_INDUSTRY_CONSTRUCTION,
    STR_NEWS_INDUSTRY_PLANTED, STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_FARM,
    STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_GENERAL, STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_FARM,
    STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_GENERAL, STR_PASSENGERS, STR_QUANTITY_FIZZY_DRINKS,
    STR_QUANTITY_NOTHING, STR_TONS, STR_TOWN_BUILDING_NAME_COTTAGES_1,
    STR_TOWN_BUILDING_NAME_IGLOO_1, STR_TOWN_BUILDING_NAME_OLD_HOUSES_1,
    STR_TOWN_BUILDING_NAME_PIGGY_BANK_1, STR_TOWN_BUILDING_NAME_SHOPPING_MALL_1,
    STR_TOWN_BUILDING_NAME_TALL_OFFICE_BLOCK_1, STR_UNDEFINED,
};
use std::ffi::c_void;

/// `std::function<void(StringID)>` of a mapping: `call(shared, capture, str)`. Every capture
/// of the original is one pointer or one index, which `capture` holds as its `std::function`
/// holds it, without an allocation.
#[derive(Clone, Copy)]
pub(crate) struct MappingFunc {
    /// The body of the original's lambda.
    pub(crate) call: fn(&Shared, *mut c_void, StringID),
    /// The lambda's one capture.
    pub(crate) capture: *mut c_void,
}

/// `StringIDMapping`: information for mapping static `StringID`s.
#[derive(Clone, Copy)]
struct StringIDMapping {
    /// Source `NewGRF`.
    grfid: u32,
    /// Source grf-local `GRFStringID`.
    source: GRFStringID,
    /// Function for mapping result.
    func: MappingFunc,
}

/// `_string_to_grf_mapping`: the original's own process-wide vector, which lives from one
/// load's properties to its `FinaliseStringMapping`; not a scratch container of one call.
struct StringToGrfMapping(Vec<StringIDMapping>);

/// `_string_to_grf_mapping`.
static STRING_TO_GRF_MAPPING: GameState<StringToGrfMapping> =
    GameState::new(StringToGrfMapping(Vec::new()));

/// `AddStringForMapping(source, func)`: record a static `StringID` for getting translated
/// later. `func` is called with `STR_UNDEFINED` at once, then with the mapped string in
/// `FinaliseStringMapping`.
/// @param source Source grf-local `GRFStringID`.
/// @param func Function to call to set the mapping result.
///
/// `grffile` is `_cur_gps.grffile`, whose `grfid` is read after the first call.
#[allow(unsafe_code, reason = "the loader's process-wide static")]
pub(crate) fn add_string_for_mapping_func(
    grffile: GRFFileRef<'_>,
    source: GRFStringID,
    func: MappingFunc,
) {
    (func.call)(grffile.shared(), func.capture, STR_UNDEFINED);
    let grfid = grffile.grfid();
    // SAFETY: The module's contract: the game-state mutex serialises the static, and the
    // borrow ends with the statement.
    unsafe { &mut *STRING_TO_GRF_MAPPING.get() }
        .0
        .push(StringIDMapping {
            grfid,
            source,
            func,
        });
}

/// The lambda of `AddStringForMapping(source, target)`: `*target = str`.
#[allow(unsafe_code, reason = "a store to the member the mapping holds")]
fn store_target(_: &Shared, target: *mut c_void, str: StringID) {
    // SAFETY: The module's contract: the mapping holds the address of a live member.
    unsafe { target.cast::<StringID>().write(str) };
}

/// `AddStringForMapping(source, target)`: record a static `StringID` for getting translated
/// later.
/// @param source Source grf-local `GRFStringID`.
/// @param target Destination for the mapping result.
pub(crate) fn add_string_for_mapping(
    grffile: GRFFileRef<'_>,
    source: GRFStringID,
    target: *mut StringID,
) {
    add_string_for_mapping_func(
        grffile,
        source,
        MappingFunc {
            call: store_target,
            capture: target.cast(),
        },
    );
}

/// `TEXTID_TO_STRINGID(begin, end, stringid, stringend)`'s `static_assert`: zero exactly when
/// the range of `TextIDs` and the range of strings it maps to have the same length, which a
/// zero-length array type requires at build time.
const fn length_difference(begin: u32, end: u32, stringid: StringID, stringend: StringID) -> usize {
    ((stringend.base() - stringid.base()) ^ (end - begin)) as usize
}

/// One `TEXTID_TO_STRINGID` row: `(begin, end, stringid)`, each checked at build time.
macro_rules! textid_to_stringid {
    ($begin:expr, $end:expr, $stringid:expr, $stringend:expr) => {{
        const _: [(); 0] = [(); length_difference($begin, $end, $stringid, $stringend)];
        ($begin, $end, $stringid)
    }};
}

/// The `TEXTID_TO_STRINGID` rows before the `units_volume` range.
const CARGO_RANGES: [(u32, u32, StringID); 2] = [
    /* We have some changes in our cargo strings, resulting in some missing. */
    textid_to_stringid!(
        0x000E,
        0x002D,
        STR_CARGO_PLURAL_NOTHING,
        STR_CARGO_PLURAL_FIZZY_DRINKS
    ),
    textid_to_stringid!(
        0x002E,
        0x004D,
        STR_CARGO_SINGULAR_NOTHING,
        STR_CARGO_SINGULAR_FIZZY_DRINK
    ),
];

/// The `TEXTID_TO_STRINGID` rows after the `units_volume` range, in the original's order.
const LATER_RANGES: [(u32, u32, StringID); 11] = [
    textid_to_stringid!(
        0x006E,
        0x008D,
        STR_QUANTITY_NOTHING,
        STR_QUANTITY_FIZZY_DRINKS
    ),
    textid_to_stringid!(0x008E, 0x00AD, STR_ABBREV_NOTHING, STR_ABBREV_FIZZY_DRINKS),
    textid_to_stringid!(0x00D1, 0x00E0, STR_COLOUR_DARK_BLUE, STR_COLOUR_WHITE),
    /* Map building names according to our lang file changes. There are several
     * ranges of house ids, all of which need to be remapped to allow newgrfs
     * to use original house names. */
    textid_to_stringid!(
        0x200F,
        0x201F,
        STR_TOWN_BUILDING_NAME_TALL_OFFICE_BLOCK_1,
        STR_TOWN_BUILDING_NAME_OLD_HOUSES_1
    ),
    textid_to_stringid!(
        0x2036,
        0x2041,
        STR_TOWN_BUILDING_NAME_COTTAGES_1,
        STR_TOWN_BUILDING_NAME_SHOPPING_MALL_1
    ),
    textid_to_stringid!(
        0x2059,
        0x205C,
        STR_TOWN_BUILDING_NAME_IGLOO_1,
        STR_TOWN_BUILDING_NAME_PIGGY_BANK_1
    ),
    /* Same thing for industries */
    textid_to_stringid!(
        0x4802,
        0x4826,
        STR_INDUSTRY_NAME_COAL_MINE,
        STR_INDUSTRY_NAME_SUGAR_MINE
    ),
    textid_to_stringid!(
        0x482D,
        0x482E,
        STR_NEWS_INDUSTRY_CONSTRUCTION,
        STR_NEWS_INDUSTRY_PLANTED
    ),
    textid_to_stringid!(
        0x4832,
        0x4834,
        STR_NEWS_INDUSTRY_CLOSURE_GENERAL,
        STR_NEWS_INDUSTRY_CLOSURE_LACK_OF_TREES
    ),
    textid_to_stringid!(
        0x4835,
        0x4838,
        STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_GENERAL,
        STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_FARM
    ),
    textid_to_stringid!(
        0x4839,
        0x483A,
        STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_GENERAL,
        STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_FARM
    ),
];

/// `StringID` table for `TextIDs` 0x4E->0x6D.
const UNITS_VOLUME: [StringID; 32] = [
    STR_ITEMS,
    STR_PASSENGERS,
    STR_TONS,
    STR_BAGS,
    STR_LITERS,
    STR_ITEMS,
    STR_CRATES,
    STR_TONS,
    STR_TONS,
    STR_TONS,
    STR_TONS,
    STR_BAGS,
    STR_TONS,
    STR_TONS,
    STR_TONS,
    STR_BAGS,
    STR_TONS,
    STR_TONS,
    STR_BAGS,
    STR_LITERS,
    STR_TONS,
    STR_LITERS,
    STR_TONS,
    STR_ITEMS,
    STR_BAGS,
    STR_LITERS,
    STR_TONS,
    STR_ITEMS,
    STR_TONS,
    STR_ITEMS,
    STR_LITERS,
    STR_ITEMS,
];

/// `TEXTID_TO_STRINGID`'s test and result for one row.
fn map_range(str: u32, (begin, end, stringid): (u32, u32, StringID)) -> Option<StringID> {
    (str >= begin && str <= end)
        .then(|| StringID::from_base(str.wrapping_add(stringid.base().wrapping_sub(begin))))
}

/// `TTDPStringIDToOTTDStringIDMapping`: perform a mapping from `TTDPatch`'s string IDs to
/// `OpenTTD`'s string IDs, but only for the ones we are aware off; the rest like likely
/// unused and will show a warning.
/// @param str the `TTDPatch` string ID to convert
/// @return the converted string ID
pub(crate) fn ttdp_string_id_to_ottd_string_id_mapping(str: GRFStringID) -> StringID {
    /* A string straight from a NewGRF; this was already translated by MapGRFStringID(). */
    native_assert!(!is_inside_mm(str.base() as usize, 0xD000, 0xD7FF));

    let value = str.base();
    for row in CARGO_RANGES {
        if let Some(mapped) = map_range(value, row) {
            return mapped;
        }
    }
    if (0x004E..=0x006D).contains(&value) {
        return UNITS_VOLUME[(value - 0x004E) as usize];
    }
    for row in LATER_RANGES {
        if let Some(mapped) = map_range(value, row) {
            return mapped;
        }
    }

    match value {
        0x4830 => return STR_ERROR_CAN_T_CONSTRUCT_THIS_INDUSTRY,
        0x4831 => return STR_ERROR_FOREST_CAN_ONLY_BE_PLANTED,
        0x483B => return STR_ERROR_CAN_ONLY_BE_POSITIONED,
        _ => {}
    }

    if value == 0 {
        return STR_EMPTY;
    }

    debug!(
        grf,
        0,
        "Unknown StringID 0x{:04X} remapped to STR_EMPTY. Please open a Feature Request if you need it",
        value
    );

    STR_EMPTY
}

/// `MapGRFStringID`: used when setting an object's property to map to the GRF's strings while
/// taking in consideration the "drift" between `TTDPatch` string system and `OpenTTD`'s one.
pub(crate) fn map_grf_string_id(grfid: u32, mut str: GRFStringID) -> StringID {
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
        ttdp_string_id_to_ottd_string_id_mapping(str)
    }
}

/// `MapGRFStringID` for its C++ caller, the formatting-time text stack.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_grf_text_map(grfid: u32, str: u32) -> u32 {
    map_grf_string_id(grfid, GRFStringID::from_base(str)).base()
}

/// `FinaliseStringMapping`: finalise all string mappings, in the order they were added, and
/// empty the list.
#[allow(unsafe_code, reason = "the loader's process-wide static")]
pub(crate) fn finalise_string_mapping(shared: &Shared) {
    let mut index = 0;
    // SAFETY: The module's contract; each borrow ends with its statement, before the
    // mapping's function runs.
    while let Some(it) = (unsafe { &*STRING_TO_GRF_MAPPING.get() })
        .0
        .get(index)
        .copied()
    {
        (it.func.call)(
            shared,
            it.func.capture,
            map_grf_string_id(it.grfid, it.source),
        );
        index += 1;
    }
    // SAFETY: As above.
    unsafe { &mut *STRING_TO_GRF_MAPPING.get() }.0.clear();
}

#[cfg(test)]
pub(crate) mod tests;
