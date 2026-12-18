/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `NewGRF` Action 0x00 handler for bridges (`newgrf/newgrf_act0_bridges.cpp`).
//!
//! The body runs under the loader's contract (`newgrf_loading.rs`'s module comment). The
//! bridge specs are `_bridge`'s (`bridge.rs`); a sprite table entry's address is used before
//! the next resize of its table.
use crate::bridge::{
    BridgeSpecRef, ControlFlag, MAX_BRIDGES, SPRITES_PER_BRIDGE_PIECE, bridge_spec,
};
use crate::bridge_type::BridgePillarFlags;
use crate::bridge_type::{BridgePieces, NUM_BRIDGE_MIDDLE_PIECES};
use crate::debug::grf_msg;
use crate::direction_type::Axis;
use crate::gfx_type::{PaletteID, SpriteID};
use crate::math::clamp;
use crate::newgrf::GRFFileRef;
use crate::newgrf_bytereader::{ByteReader, OTTDByteReaderSignal};
use crate::newgrf_internal::ChangeInfoResult;
use crate::newgrf_loading::Services;
use crate::newgrf_stringmapping::add_string_for_mapping;
use crate::newgrf_text_type::GRFStringID;
use crate::timer_game_calendar::{CalendarTime, CalendarYear};

/// `BridgeChangeInfo`: define properties for bridges.
/// @param first Bridge ID of the first bridge.
/// @param last Bridge ID of the last bridge.
/// @param prop The property to change.
/// @param buf The property value.
/// @return `ChangeInfoResult`.
///
/// `grffile` is `_cur_gps.grffile`.
#[allow(
    clippy::cast_possible_wrap,
    reason = "TimerGameCalendar::Year(buf.ReadDWord()), the int32_t from the uint32_t"
)]
pub(crate) fn bridge_change_info(
    s: &Services,
    grffile: GRFFileRef<'_>,
    first: u32,
    last: u32,
    prop: i32,
    buf: &mut ByteReader,
) -> Result<ChangeInfoResult, OTTDByteReaderSignal> {
    let mut ret = ChangeInfoResult::CIR_SUCCESS;

    if last > MAX_BRIDGES {
        grf_msg!(
            1,
            "BridgeChangeInfo: Bridge {} is invalid, max {}, ignoring",
            last,
            MAX_BRIDGES
        );
        return Ok(ChangeInfoResult::CIR_INVALID_ID);
    }

    for id in first..last {
        let bridge = bridge_spec(grffile.shared(), id);

        match prop {
            // Year of availability
            0x08 => {
                // We treat '0' as always available
                let year = buf.read_byte()?;
                bridge.set_avail_year(if year > 0 {
                    CalendarTime::ORIGINAL_BASE_YEAR.plus(i32::from(year))
                } else {
                    CalendarYear::from_base(0)
                });
            }

            // Minimum length
            0x09 => bridge.set_min_length(buf.read_byte()?),

            // Maximum length
            0x0A => {
                let max_length = u16::from(buf.read_byte()?);
                bridge.set_max_length(max_length);
                // The original tests the member it just stored, which holds `max_length`.
                if max_length > 16 {
                    bridge.set_max_length(u16::MAX);
                }
            }

            // Cost factor
            0x0B => bridge.set_price(u16::from(buf.read_byte()?)),

            // Maximum speed
            0x0C => {
                let speed = buf.read_word()?;
                bridge.set_speed(speed);
                // The original tests the member it just stored, which holds `speed`.
                if speed == 0 {
                    bridge.set_speed(u16::MAX);
                }
            }

            // Bridge sprite tables
            0x0D => bridge_sprite_tables(s, bridge, buf)?,

            // Flags; bit 0 - disable far pillars
            0x0E => bridge.set_flags(buf.read_byte()?),

            // Long format year of availability (year since year 0)
            0x0F => bridge.set_avail_year(clamp(
                CalendarYear::from_base(buf.read_dword()? as i32),
                CalendarTime::MIN_YEAR,
                CalendarTime::MAX_YEAR,
            )),

            // purchase string
            0x10 => add_string_for_mapping(
                grffile,
                GRFStringID::from_base(u32::from(buf.read_word()?)),
                bridge.material(),
            ),

            // description of bridge with rails
            0x11 => add_string_for_mapping(
                grffile,
                GRFStringID::from_base(u32::from(buf.read_word()?)),
                bridge.transport_name(0),
            ),

            // description of bridge with roads
            0x12 => add_string_for_mapping(
                grffile,
                GRFStringID::from_base(u32::from(buf.read_word()?)),
                bridge.transport_name(1),
            ),

            // 16 bits cost multiplier
            0x13 => bridge.set_price(buf.read_word()?),

            // Pillar information for each bridge piece.
            0x15 => {
                let tiles = buf.read_extended_byte()?;
                for j in 0..u32::from(tiles) {
                    if j < NUM_BRIDGE_MIDDLE_PIECES {
                        let x = BridgePillarFlags::from_base(buf.read_byte()?);
                        bridge.set_pillar_flags(j as usize, Axis::AXIS_X, x);
                        let y = BridgePillarFlags::from_base(buf.read_byte()?);
                        bridge.set_pillar_flags(j as usize, Axis::AXIS_Y, y);
                    } else {
                        buf.read_word()?;
                    }
                }
                let mut ctrl_flags = bridge.ctrl_flags();
                ctrl_flags.reset(ControlFlag::INVALID_PILLAR_FLAGS);
                ctrl_flags.set(ControlFlag::CUSTOM_PILLAR_FLAGS);
                bridge.set_ctrl_flags(ctrl_flags);
            }

            _ => ret = ChangeInfoResult::CIR_UNKNOWN,
        }
    }

    Ok(ret)
}

/// Property 0x0D of `BridgeChangeInfo`: bridge sprite tables.
fn bridge_sprite_tables(
    s: &Services,
    bridge: BridgeSpecRef<'_>,
    buf: &mut ByteReader,
) -> Result<(), OTTDByteReaderSignal> {
    let num_bridge_pieces = usize::from(BridgePieces::NUM_BRIDGE_PIECES.to_underlying());
    let mut tableid = buf.read_byte()?;
    let mut numtables = buf.read_byte()?;
    let size = usize::from(tableid) + usize::from(numtables);

    if bridge.sprite_table_size() < size {
        // Allocate memory for sprite table pointers and zero out
        bridge.sprite_table_resize(size.min(num_bridge_pieces));
    }

    while numtables != 0 {
        numtables -= 1;
        if usize::from(tableid) >= num_bridge_pieces {
            // skip invalid data
            grf_msg!(
                1,
                "BridgeChangeInfo: Table {} >= {}, skipping",
                tableid,
                num_bridge_pieces
            );
            for _sprite in 0..SPRITES_PER_BRIDGE_PIECE {
                buf.read_dword()?;
            }
            tableid = tableid.wrapping_add(1);
            continue;
        }

        let piece = usize::from(tableid);
        if bridge.sprite_table_empty(piece) {
            bridge.sprite_table_piece_resize(piece, usize::from(SPRITES_PER_BRIDGE_PIECE));
        }

        for sprite in 0..SPRITES_PER_BRIDGE_PIECE {
            let image = SpriteID::from(buf.read_word()?);
            let pal = PaletteID::from(buf.read_word()?);

            let entry = bridge.sprite_table_entry(piece, usize::from(sprite));
            store_sprite(s, entry, image, pal);
        }
        tableid = tableid.wrapping_add(1);
    }
    if !bridge.ctrl_flags().test(ControlFlag::CUSTOM_PILLAR_FLAGS) {
        let mut ctrl_flags = bridge.ctrl_flags();
        ctrl_flags.set(ControlFlag::INVALID_PILLAR_FLAGS);
        bridge.set_ctrl_flags(ctrl_flags);
    }
    Ok(())
}

/// `entry->sprite = image; entry->pal = pal; MapSpriteMappingRecolour(entry)` of a sprite
/// table entry, through the Action 2 table's view of a `PalSpriteID`.
#[allow(
    unsafe_code,
    reason = "stores to the live sprite table entry the bridge slot returned"
)]
fn store_sprite(
    s: &Services,
    entry: *mut crate::newgrf_layout::PalSpriteID,
    image: SpriteID,
    pal: PaletteID,
) {
    // SAFETY: The module's contract: `entry` is a live entry of the table, which nothing
    // resizes before the stores below, each a field-sized store.
    unsafe {
        let storage = (s.action2().pal_sprite_storage)(entry);
        storage.sprite.write(image);
        storage.pal.write(pal);
        crate::newgrf_act2::map_sprite_mapping_recolour(&storage);
    }
}
