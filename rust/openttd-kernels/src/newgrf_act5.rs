/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `newgrf/newgrf_act5.cpp`: `NewGRF` Action 0x05 handler, and `newgrf_act5.h`'s information
//! about `NewGRF` Action 5.
//!
//! The table of Action 5 types is defined here once; C++'s sprite aligner reads it in place
//! through `GetAction5Types()`.
//!
//! # Contract
//!
//! The loader runs Action 5 under the game-state mutex, with `_cur_gps` naming a live sprite
//! file and config. Each access to `_cur_gps` is a field-sized load or store that ends with
//! its statement, so no borrow of it lives across a leaf.
use crate::bitmath_func::{clr_bit8, has_bit};
use crate::debug::{Bytes, grf_msg};
use crate::gfx_type::SpriteID;
use crate::newgrf::{ShoreReplacement, TramReplacement};
use crate::newgrf_bytereader::{ByteReader, OTTDByteReaderSignal, Read};
use crate::newgrf_config::GRFConfigFlag;
use crate::newgrf_loading::{Services, cur_gps};
use crate::services::ByteSpan;
use crate::sprites::{
    AIRPORT_PREVIEW_SPRITE_COUNT, AIRPORTX_SPRITE_COUNT, AQUEDUCT_SPRITE_COUNT,
    AUTORAIL_SPRITE_COUNT, BRIDGE_DECKS_SPRITE_COUNT, CANALS_SPRITE_COUNT, ELRAIL_SPRITE_COUNT,
    NORMAL_AND_HALFTILE_FOUNDATION_SPRITE_COUNT, ONEWAY_SLOPE_N_OFFSET, ONEWAY_SLOPE_S_OFFSET,
    ONEWAY_SPRITE_COUNT, OPENTTD_SPRITE_COUNT, OVERLAY_ROCKS_SPRITE_COUNT, PALETTE_SPRITE_COUNT,
    PRESIGNAL_SEMAPHORE_AND_PBS_SPRITE_COUNT, RAILTYPE_TUNNEL_BASE_COUNT,
    ROAD_WAYPOINTS_SPRITE_COUNT, ROADSTOP_SPRITE_COUNT, SHORE_SPRITE_COUNT, SPR_2CCMAP_BASE,
    SPR_AIRPORT_PREVIEW_BASE, SPR_AIRPORTX_BASE, SPR_AQUEDUCT_BASE, SPR_AUTORAIL_BASE,
    SPR_BRIDGE_DECKS_BASE, SPR_CANALS_BASE, SPR_ELRAIL_BASE, SPR_ONEWAY_BASE, SPR_OPENTTD_BASE,
    SPR_OVERLAY_ROCKS_BASE, SPR_PALETTE_BASE, SPR_RAILTYPE_TUNNEL_BASE, SPR_ROAD_WAYPOINTS_BASE,
    SPR_ROADSTOP_BASE, SPR_SHORE_BASE, SPR_SIGNALS_BASE, SPR_SLOPES_BASE,
    SPR_TRACKS_FOR_SLOPES_BASE, SPR_TRAMWAY_BASE, SPR_TRAMWAY_DEPOT_NO_TRACK,
    SPR_TRAMWAY_DEPOT_WITH_TRACK, TRACKS_FOR_SLOPES_SPRITE_COUNT, TRAMWAY_SPRITE_COUNT,
    TWOCCMAP_SPRITE_COUNT,
};

/// `Action5BlockType`: the type of action 5 type.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Action5BlockType(u8);
impl Action5BlockType {
    /// Only allow replacing a whole block of sprites. (TTDP compatible)
    pub const A5BLOCK_FIXED: Self = Self(0);
    /// Allow replacing any subset by specifying an offset.
    pub const A5BLOCK_ALLOW_OFFSET: Self = Self(1);
    /// unknown/not-implemented type
    pub const A5BLOCK_INVALID: Self = Self(2);
}

crate::abi::shared_records! {
    fn abi_record;
    /// `Action5Type`: information about a single action 5 type.
    "Action5Type" ["action5"] => pub struct Action5Type {
        /// How is this Action5 type processed?
        pub block_type: Action5BlockType => "Action5BlockType",
        /// Load the sprites starting from this sprite.
        pub sprite_base: SpriteID,
        /// If the Action5 contains less sprites, the whole block will be ignored.
        pub min_sprites: u16,
        /// If the Action5 contains more sprites, only the first `max_sprites` sprites will be
        /// used.
        pub max_sprites: u16,
        /// Name for error messages.
        pub name: ByteSpan => "OpenTTDByteSpan",
    }
}

/// One row of the table.
const fn action5_type(
    block_type: Action5BlockType,
    sprite_base: SpriteID,
    min_sprites: u16,
    max_sprites: u16,
    name: &'static str,
) -> Action5Type {
    Action5Type {
        block_type,
        sprite_base,
        min_sprites,
        max_sprites,
        name: ByteSpan {
            data: name.as_ptr(),
            size: name.len(),
        },
    }
}

/// The table's static storage, which C++ reads in place.
struct Action5Types([Action5Type; 28]);
// SAFETY: The table is immutable and its names are static literals.
#[allow(unsafe_code, reason = "an immutable static table of static literals")]
unsafe impl Sync for Action5Types {}

use Action5BlockType as A5;

/// `_action5_types`: the information about action 5 types.
static ACTION5_TYPES: Action5Types = Action5Types([
    // Note: min_sprites should not be changed. Therefore these constants are directly here and not in sprites.h
    /* 0x00 */
    action5_type(A5::A5BLOCK_INVALID, 0, 0, 0, "Type 0x00"),
    /* 0x01 */ action5_type(A5::A5BLOCK_INVALID, 0, 0, 0, "Type 0x01"),
    /* 0x02 */ action5_type(A5::A5BLOCK_INVALID, 0, 0, 0, "Type 0x02"),
    /* 0x03 */ action5_type(A5::A5BLOCK_INVALID, 0, 0, 0, "Type 0x03"),
    /* 0x04 */
    action5_type(
        A5::A5BLOCK_ALLOW_OFFSET,
        SPR_SIGNALS_BASE,
        1,
        PRESIGNAL_SEMAPHORE_AND_PBS_SPRITE_COUNT,
        "Signal graphics",
    ),
    /* 0x05 */
    action5_type(
        A5::A5BLOCK_ALLOW_OFFSET,
        SPR_ELRAIL_BASE,
        1,
        ELRAIL_SPRITE_COUNT,
        "Rail catenary graphics",
    ),
    /* 0x06 */
    action5_type(
        A5::A5BLOCK_ALLOW_OFFSET,
        SPR_SLOPES_BASE,
        1,
        NORMAL_AND_HALFTILE_FOUNDATION_SPRITE_COUNT,
        "Foundation graphics",
    ),
    // Not used by OTTD.
    /* 0x07 */
    action5_type(A5::A5BLOCK_INVALID, 0, 75, 0, "TTDP GUI graphics"),
    /* 0x08 */
    action5_type(
        A5::A5BLOCK_ALLOW_OFFSET,
        SPR_CANALS_BASE,
        1,
        CANALS_SPRITE_COUNT,
        "Canal graphics",
    ),
    /* 0x09 */
    action5_type(
        A5::A5BLOCK_ALLOW_OFFSET,
        SPR_ONEWAY_BASE,
        1,
        ONEWAY_SPRITE_COUNT,
        "One way road graphics",
    ),
    /* 0x0A */
    action5_type(
        A5::A5BLOCK_ALLOW_OFFSET,
        SPR_2CCMAP_BASE,
        1,
        TWOCCMAP_SPRITE_COUNT,
        "2CC colour maps",
    ),
    /* 0x0B */
    action5_type(
        A5::A5BLOCK_ALLOW_OFFSET,
        SPR_TRAMWAY_BASE,
        1,
        TRAMWAY_SPRITE_COUNT,
        "Tramway graphics",
    ),
    // Not yet used by OTTD.
    /* 0x0C */
    action5_type(A5::A5BLOCK_INVALID, 0, 133, 0, "Snowy temperate tree"),
    /* 0x0D */
    action5_type(
        A5::A5BLOCK_FIXED,
        SPR_SHORE_BASE,
        16,
        SHORE_SPRITE_COUNT,
        "Shore graphics",
    ),
    // Not yet used by OTTD.
    /* 0x0E */
    action5_type(A5::A5BLOCK_INVALID, 0, 0, 0, "New Signals graphics"),
    /* 0x0F */
    action5_type(
        A5::A5BLOCK_ALLOW_OFFSET,
        SPR_TRACKS_FOR_SLOPES_BASE,
        1,
        TRACKS_FOR_SLOPES_SPRITE_COUNT,
        "Sloped rail track",
    ),
    /* 0x10 */
    action5_type(
        A5::A5BLOCK_ALLOW_OFFSET,
        SPR_AIRPORTX_BASE,
        1,
        AIRPORTX_SPRITE_COUNT,
        "Airport graphics",
    ),
    /* 0x11 */
    action5_type(
        A5::A5BLOCK_ALLOW_OFFSET,
        SPR_ROADSTOP_BASE,
        1,
        ROADSTOP_SPRITE_COUNT,
        "Road stop graphics",
    ),
    /* 0x12 */
    action5_type(
        A5::A5BLOCK_ALLOW_OFFSET,
        SPR_AQUEDUCT_BASE,
        1,
        AQUEDUCT_SPRITE_COUNT,
        "Aqueduct graphics",
    ),
    /* 0x13 */
    action5_type(
        A5::A5BLOCK_ALLOW_OFFSET,
        SPR_AUTORAIL_BASE,
        1,
        AUTORAIL_SPRITE_COUNT,
        "Autorail graphics",
    ),
    // deprecated, no longer used.
    /* 0x14 */
    action5_type(A5::A5BLOCK_INVALID, 0, 1, 0, "Flag graphics"),
    /* 0x15 */
    action5_type(
        A5::A5BLOCK_ALLOW_OFFSET,
        SPR_OPENTTD_BASE,
        1,
        OPENTTD_SPRITE_COUNT,
        "OpenTTD GUI graphics",
    ),
    /* 0x16 */
    action5_type(
        A5::A5BLOCK_ALLOW_OFFSET,
        SPR_AIRPORT_PREVIEW_BASE,
        1,
        AIRPORT_PREVIEW_SPRITE_COUNT,
        "Airport preview graphics",
    ),
    /* 0x17 */
    action5_type(
        A5::A5BLOCK_ALLOW_OFFSET,
        SPR_RAILTYPE_TUNNEL_BASE,
        1,
        RAILTYPE_TUNNEL_BASE_COUNT,
        "Railtype tunnel base",
    ),
    /* 0x18 */
    action5_type(
        A5::A5BLOCK_ALLOW_OFFSET,
        SPR_PALETTE_BASE,
        1,
        PALETTE_SPRITE_COUNT,
        "Palette",
    ),
    /* 0x19 */
    action5_type(
        A5::A5BLOCK_ALLOW_OFFSET,
        SPR_ROAD_WAYPOINTS_BASE,
        1,
        ROAD_WAYPOINTS_SPRITE_COUNT,
        "Road waypoints",
    ),
    /* 0x1A */
    action5_type(
        A5::A5BLOCK_ALLOW_OFFSET,
        SPR_OVERLAY_ROCKS_BASE,
        1,
        OVERLAY_ROCKS_SPRITE_COUNT,
        "Overlay rocks",
    ),
    /* 0x1B */
    action5_type(
        A5::A5BLOCK_ALLOW_OFFSET,
        SPR_BRIDGE_DECKS_BASE,
        1,
        BRIDGE_DECKS_SPRITE_COUNT,
        "Bridge decks",
    ),
]);

/// The name of the table's row `r#type`, for error messages.
#[allow(unsafe_code, reason = "the static table's name literals")]
fn action5_name(r#type: usize) -> &'static [u8] {
    // SAFETY: Every name of the static table is a static literal.
    unsafe { ACTION5_TYPES.0[r#type].name.bytes() }
}

/// `GetAction5Types`: the list of all action 5 types, for C++'s sprite aligner, which reads
/// the table in place. `count` receives the table's length.
#[allow(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_action5_types(count: &mut usize) -> *const Action5Type {
    *count = ACTION5_TYPES.0.len();
    ACTION5_TYPES.0.as_ptr()
}

/// `SanitizeSpriteOffset`: sanitize incoming sprite offsets for Action 5 graphics
/// replacements. `num` is the number of sprites to load, `offset` the offset from the base,
/// `max_sprites` the maximum number of sprites that can be loaded in this action 5 and `name`
/// is used for error warnings. Returns the number of sprites that is going to be skipped.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the uint16_t stores and return of SanitizeSpriteOffset (newgrf/newgrf_act5.cpp)"
)]
fn sanitize_sprite_offset(num: &mut u16, offset: u16, max_sprites: i32, name: &[u8]) -> u16 {
    if i32::from(offset) >= max_sprites {
        grf_msg!(
            1,
            "GraphicsNew: {} sprite offset must be less than {}, skipping",
            Bytes(name),
            max_sprites
        );
        let orig_num = u32::from(*num);
        *num = 0;
        return orig_num as u16;
    }

    if i32::from(offset) + i32::from(*num) > max_sprites {
        grf_msg!(
            4,
            "GraphicsNew: {} sprite overflow, truncating...",
            Bytes(name)
        );
        let orig_num = u32::from(*num);
        *num = std::cmp::max(max_sprites - i32::from(offset), 0) as u16;
        return orig_num.wrapping_sub(u32::from(*num)) as u16;
    }

    0
}

/// The ten shore sprites `openttd.grf` adds, in the order it holds them.
const MISSING_SHORE_SPRITES: [SpriteID; 10] = [
    0,  // SLOPE_STEEP_S
    5,  // SLOPE_STEEP_W
    7,  // SLOPE_WSE
    10, // SLOPE_STEEP_N
    11, // SLOPE_NWS
    13, // SLOPE_ENW
    14, // SLOPE_SEN
    15, // SLOPE_STEEP_E
    16, // SLOPE_EW
    17, // SLOPE_NS
];

/// `GraphicsNew`: Action 0x05.
#[allow(
    clippy::too_many_lines,
    reason = "one original body, GraphicsNew (newgrf/newgrf_act5.cpp)"
)]
#[allow(
    unsafe_code,
    reason = "the fields of `_cur_gps` (the module's contract)"
)]
pub(crate) fn graphics_new(s: &Services, buf: &mut ByteReader) -> Result<(), OTTDByteReaderSignal> {
    // <05> <graphics-type> <num-sprites> <other data...>
    //
    // B graphics-type What set of graphics the sprites define.
    // E num-sprites   How many sprites are in this set?
    // V other data    Graphics type specific data.  Currently unused.

    let mut r#type = buf.read_byte()?;
    let mut num = buf.read_extended_byte()?;
    let mut offset = if has_bit(r#type, 7) {
        buf.read_extended_byte()?
    } else {
        0
    };
    clr_bit8(&mut r#type, 7); // Clear the high bit as that only indicates whether there is an offset.

    let gps = cur_gps();
    let settings = s.shared().settings();
    // SAFETY: The module's contract; each access to `_cur_gps` ends with its statement.
    if r#type == 0x0D
        && num == 10
        // SAFETY: The module's contract; the access ends with its statement.
        && s.flags(unsafe { (*gps).grfconfig })
            .test(GRFConfigFlag::System)
    {
        // Special not-TTDP-compatible case used in openttd.grf
        // Missing shore sprites and initialisation of SPR_SHORE_BASE
        grf_msg!(
            2,
            "GraphicsNew: Loading 10 missing shore sprites from extra grf."
        );
        for sprite in MISSING_SHORE_SPRITES {
            // `nfo_line++`: the line before the increment.
            // SAFETY: The module's contract; the access ends with its statement.
            let (file, nfo_line) = unsafe {
                let nfo_line = (*gps).nfo_line;
                (*gps).nfo_line = nfo_line.wrapping_add(1);
                ((*gps).file, nfo_line)
            };
            (s.load_next_sprite)(SPR_SHORE_BASE + sprite, file, nfo_line);
        }
        if settings.shore() == ShoreReplacement::SHORE_REPLACE_NONE {
            settings.set_shore(ShoreReplacement::SHORE_REPLACE_ONLY_NEW);
        }
        return Ok(());
    }

    // Supported type?
    if usize::from(r#type) >= ACTION5_TYPES.0.len()
        || ACTION5_TYPES.0[usize::from(r#type)].block_type == A5::A5BLOCK_INVALID
    {
        grf_msg!(
            2,
            "GraphicsNew: Custom graphics (type 0x{:02X}) sprite block of length {} (unimplemented, ignoring)",
            r#type,
            num
        );
        // SAFETY: The module's contract; the access ends with its statement.
        unsafe { (*gps).skip_sprites = i32::from(num) };
        return Ok(());
    }

    let action5_type = &ACTION5_TYPES.0[usize::from(r#type)];

    // Contrary to TTDP we allow always to specify too few sprites as we allow always an offset,
    // except for the long version of the shore type:
    // Ignore offset if not allowed
    if action5_type.block_type != A5::A5BLOCK_ALLOW_OFFSET && offset != 0 {
        grf_msg!(
            1,
            "GraphicsNew: {} (type 0x{:02X}) do not allow an <offset> field. Ignoring offset.",
            Bytes(action5_name(usize::from(r#type))),
            r#type
        );
        offset = 0;
    }

    // Ignore action5 if too few sprites are specified. (for TTDP compatibility)
    // This does not make sense, if <offset> is allowed
    if action5_type.block_type == A5::A5BLOCK_FIXED && num < action5_type.min_sprites {
        grf_msg!(
            1,
            "GraphicsNew: {} (type 0x{:02X}) count must be at least {}. Only {} were specified. Skipping.",
            Bytes(action5_name(usize::from(r#type))),
            r#type,
            action5_type.min_sprites,
            num
        );
        // SAFETY: The module's contract; the access ends with its statement.
        unsafe { (*gps).skip_sprites = i32::from(num) };
        return Ok(());
    }

    // Load at most max_sprites sprites. Skip remaining sprites. (for compatibility with TTDP and future extensions)
    let skip_num = sanitize_sprite_offset(
        &mut num,
        offset,
        i32::from(action5_type.max_sprites),
        action5_name(usize::from(r#type)),
    );
    let mut replace = action5_type
        .sprite_base
        .wrapping_add(SpriteID::from(offset));

    // Load <num> sprites starting from <replace>, then skip <skip_num> sprites.
    grf_msg!(
        2,
        "GraphicsNew: Replacing sprites {} to {} of {} (type 0x{:02X}) at SpriteID 0x{:04X}",
        offset,
        i32::from(offset) + i32::from(num) - 1,
        Bytes(action5_name(usize::from(r#type))),
        r#type,
        replace
    );

    if r#type == 0x0D {
        settings.set_shore(ShoreReplacement::SHORE_REPLACE_ACTION_5);
    }

    if r#type == 0x0B {
        let depot_with_track_offset: SpriteID = SPR_TRAMWAY_DEPOT_WITH_TRACK - SPR_TRAMWAY_BASE;
        let depot_no_track_offset: SpriteID = SPR_TRAMWAY_DEPOT_NO_TRACK - SPR_TRAMWAY_BASE;
        let end = u32::from(offset) + u32::from(num);
        if u32::from(offset) <= depot_with_track_offset && end > depot_with_track_offset {
            settings.set_tram(TramReplacement::TRAMWAY_REPLACE_DEPOT_WITH_TRACK);
        }
        if u32::from(offset) <= depot_no_track_offset && end > depot_no_track_offset {
            settings.set_tram(TramReplacement::TRAMWAY_REPLACE_DEPOT_NO_TRACK);
        }
    }

    // If the baseset or grf only provides sprites for flat tiles (pre #10282), duplicate those for use on slopes.
    let dup_oneway_sprites =
        r#type == 0x09 && i32::from(offset) + i32::from(num) <= i32::from(ONEWAY_SLOPE_N_OFFSET);

    while num > 0 {
        // SAFETY: The module's contract; the access ends with its statement.
        let (load_index, file, nfo_line) = unsafe {
            (*gps).nfo_line = (*gps).nfo_line.wrapping_add(1);
            let load_index = if replace == 0 {
                let spriteid = (*gps).spriteid;
                (*gps).spriteid = spriteid.wrapping_add(1);
                spriteid
            } else {
                let load_index = replace;
                replace = replace.wrapping_add(1);
                load_index
            };
            (load_index, (*gps).file, (*gps).nfo_line)
        };
        (s.load_next_sprite)(load_index, file, nfo_line);
        if dup_oneway_sprites {
            (s.dup_sprite)(
                load_index,
                load_index.wrapping_add(SpriteID::from(ONEWAY_SLOPE_N_OFFSET)),
            );
            (s.dup_sprite)(
                load_index,
                load_index.wrapping_add(SpriteID::from(ONEWAY_SLOPE_S_OFFSET)),
            );
        }
        num -= 1;
    }

    // SAFETY: The module's contract; the access ends with its statement.
    unsafe { (*gps).skip_sprites = i32::from(skip_num) };
    Ok(())
}

/// `SkipAct5`: Action 0x05 (SKIP).
#[allow(
    unsafe_code,
    reason = "the fields of `_cur_gps` (the module's contract)"
)]
pub(crate) fn skip_act5(buf: &mut ByteReader) -> Result<(), OTTDByteReaderSignal> {
    // Ignore type byte
    buf.read_byte()?;

    // Skip the sprites of this action
    let skip_sprites = i32::from(buf.read_extended_byte()?);
    let gps = cur_gps();
    // SAFETY: The module's contract; each access ends with its statement.
    unsafe { (*gps).skip_sprites = skip_sprites };

    // SAFETY: The module's contract; the access ends with its statement.
    grf_msg!(3, "SkipAct5: Skipping {} sprites", unsafe {
        (*gps).skip_sprites
    });
    Ok(())
}
