/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Airport and airport tile definitions: Action 0's properties (`newgrf_act0_airports.cpp`),
//! the resets of the spec arrays, publication through the override managers and the binding
//! of the specs to their classes.
//!
//! The specs are `newgrf_airport.rs`'s records: a file's specs are Rust boxes in
//! `GRFFile::airportspec` and `GRFFile::airtspec`, and published specs live in the static
//! arrays. The default tables stay constant C++ tables of the same records, which Rust only
//! clones. Every entry holds the game-state mutex; Rust writes each member in place, and no
//! reference into a spec or a manager survives a call that can reach it. A failed read
//! returns through Action 0's dispatch; a layout read into a local vector drops on failure.
use crate::airport::{
    AirportTypes, INVALID_AIRPORTTILE, NEW_AIRPORTTILE_OFFSET, NUM_AIRPORTTILES,
    NUM_AIRPORTTILES_PER_GRF,
};
use crate::debug::grf_msg;
use crate::direction_type::Direction;
use crate::industrytype::NativeVec;
use crate::map_type::TileIndexDiffC;
use crate::newgrf::GRFFileRef;
use crate::newgrf_airport::{
    AirportClass, AirportSpec, AirportTileLayout, AirportTileSpec, AirportTileTable,
};
use crate::newgrf_animation_type::{AirportAnimationInfo, AnimationStatus};
use crate::newgrf_bytereader::{ByteReader, OTTDByteReaderSignal};
use crate::newgrf_callbacks::AirportTileCallbackMasks;
use crate::newgrf_internal::ChangeInfoResult;
use crate::override_manager::{self, OverrideManagerBase};
use crate::station_map::StationGfx;
use crate::station_type::AirportAnimationTriggers;
use crate::timer_game_calendar::{CalendarTime, CalendarYear};

/// The airport definitions' table, which C++ fills: the addresses of the two default tables.
#[repr(C)]
pub struct Services {
    /// `_origin_airport_specs`, of `NEW_AIRPORT_OFFSET` specs (`table/airport_defaults.h`).
    pub(crate) origin: *const AirportSpec,
    /// `_origin_airporttile_specs`, of `NEW_AIRPORTTILE_OFFSET` specs
    /// (`table/airporttiles.h`).
    pub(crate) origin_tiles: *const AirportTileSpec,
}
crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDAirportDefinitionServices" ["airport_spec"] => Services { origin, origin_tiles };
}

/// `AirportChangeInfo`: define properties for airports.
/// @param first Local ID of the first airport.
/// @param last Local ID of the last airport.
/// @param prop The property to change.
/// @param buf The property value.
/// @return `ChangeInfoResult`.
///
/// # Safety
/// The file is the loader's live current file; its specs are its own boxes.
#[expect(
    unsafe_code,
    reason = "field writes of the file's live boxes and the spec slots"
)]
#[expect(
    clippy::too_many_lines,
    reason = "the complete AirportChangeInfo property switch"
)]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the original's uint id as uint8_t and uint16_t, its uint16_t tile IDs as StationGfx, its std::max<uint8_t> of the int16_t extents and its uint8_t catchment from Clamp"
)]
pub(crate) unsafe fn airport_change_info(
    grffile: GRFFileRef<'_>,
    first: u32,
    last: u32,
    prop: i32,
    buf: &mut ByteReader,
) -> Result<ChangeInfoResult, OTTDByteReaderSignal> {
    let mut ret = ChangeInfoResult::CIR_SUCCESS;

    let num_airports_per_grf = u32::from(AirportTypes::NUM_AIRPORTS_PER_GRF.to_underlying());
    if last > num_airports_per_grf {
        grf_msg!(
            1,
            "AirportChangeInfo: Too many airports, trying id ({}), max ({}). Ignoring.",
            last,
            num_airports_per_grf
        );
        return Ok(ChangeInfoResult::CIR_INVALID_ID);
    }

    /* Allocate industry specs if they haven't been allocated already. */
    if grffile.airportspec_size() < last as usize {
        grffile.airportspec_resize(last as usize);
    }

    for id in first..last {
        let mut r#as = grffile.airportspec_get(id as usize);

        if r#as.is_null() && prop != 0x08 && prop != 0x09 {
            grf_msg!(
                2,
                "AirportChangeInfo: Attempt to modify undefined airport {}, ignoring",
                id
            );
            return Ok(ChangeInfoResult::CIR_INVALID_ID);
        }

        match prop {
            // Modify original airport
            0x08 => {
                let subs_id = buf.read_byte()?;
                if subs_id == 0xFF {
                    /* Instead of defining a new airport, an airport id
                     * of 0xFF disables the old airport with the current id. */
                    // SAFETY: A slot of the static array; a field-sized store.
                    unsafe { (*AirportSpec::get_without_override(id as u8)).enabled = false };
                    continue;
                } else if subs_id >= AirportTypes::NEW_AIRPORT_OFFSET.to_underlying() {
                    /* The substitute id must be one of the original airports. */
                    grf_msg!(
                        2,
                        "AirportChangeInfo: Attempt to use new airport {} as substitute airport for {}. Ignoring.",
                        subs_id,
                        id
                    );
                    continue;
                }

                /* Allocate space for this airport.
                 * Only need to do it once. If ever it is called again, it should not
                 * do anything */
                if r#as.is_null() {
                    // SAFETY: A slot of the static array, cloned before the box is stored.
                    r#as = grffile.airportspec_make_unique(id as usize, unsafe {
                        &*AirportSpec::get_without_override(subs_id)
                    });

                    // SAFETY: The file's new box, which no other reference reaches.
                    unsafe {
                        (*r#as).enabled = true;
                        (*r#as).grf_prop.props.local_id = id as u16;
                        (*r#as).grf_prop.subst_id = u16::from(subs_id);
                        (*r#as).grf_prop.set_grf_file(Some(grffile));
                    }
                    /* override the default airport */
                    // SAFETY: `_airport_mngr` is `override_manager`'s static `AIRPORT_MNGR`.
                    unsafe {
                        (*override_manager::airport_mngr()).add(
                            id as u16,
                            grffile.grfid(),
                            u32::from(subs_id),
                        );
                    }
                }
            }

            // Set airport layout
            0x0A => {
                let num_layouts = buf.read_byte()?;
                buf.read_dword()?; // Total size of definition, unneeded.
                let mut size_x = 0u8;
                let mut size_y = 0u8;

                let mut layouts = Vec::with_capacity(usize::from(num_layouts));

                for _ in 0..num_layouts {
                    // Rotation can only be DIR_NORTH, DIR_EAST, DIR_SOUTH or DIR_WEST.
                    let rotation = Direction::from_underlying(buf.read_byte()? & 6);
                    let mut tiles = Vec::new();

                    loop {
                        let mut x = i16::from(buf.read_byte()?);
                        let mut y = i16::from(buf.read_byte()?);
                        if x == 0 && y == 0x80 {
                            /* Terminator, remove and finish up. */
                            break;
                        }

                        let mut gfx = buf.read_byte()?;

                        if gfx == 0xFE {
                            /* Use a new tile from this GRF */
                            let local_tile_id = buf.read_word()?;

                            /* Read the ID from the _airporttile_mngr. */
                            // SAFETY: `_airporttile_mngr` is `override_manager`'s static `AIRPORTTILE_MNGR`.
                            let tempid = unsafe {
                                (*override_manager::airporttile_mngr())
                                    .get_id(local_tile_id, grffile.grfid())
                            };

                            if tempid == INVALID_AIRPORTTILE {
                                grf_msg!(
                                    2,
                                    "AirportChangeInfo: Attempt to use airport tile {} with airport id {}, not yet defined. Ignoring.",
                                    local_tile_id,
                                    id
                                );
                            } else {
                                /* Declared as been valid, can be used */
                                gfx = tempid as u8;
                            }
                        } else if gfx == 0xFF {
                            x = i16::from(x as i8);
                            y = i16::from(y as i8);
                        }

                        /* Determine largest size. */
                        // std::max<uint8_t> narrows the extent before comparing it.
                        if rotation == Direction::DIR_E || rotation == Direction::DIR_W {
                            size_x = size_x.max(y.wrapping_add(1) as u8);
                            size_y = size_y.max(x.wrapping_add(1) as u8);
                        } else {
                            size_x = size_x.max(x.wrapping_add(1) as u8);
                            size_y = size_y.max(y.wrapping_add(1) as u8);
                        }
                        tiles.push(AirportTileTable {
                            ti: TileIndexDiffC { x, y },
                            gfx: StationGfx::from_base(gfx),
                        });
                    }
                    layouts.push(AirportTileLayout {
                        tiles: NativeVec::from_vec(tiles),
                        rotation,
                    });
                }
                // SAFETY: The file's live box, which no other reference reaches.
                unsafe {
                    (*r#as).layouts = NativeVec::from_vec(layouts);
                    (*r#as).size_x = size_x;
                    (*r#as).size_y = size_y;
                }
            }

            0x0C => {
                let min_year = CalendarYear::from_base(i32::from(buf.read_word()?));
                // SAFETY: The file's live box; field-sized stores in the original's order.
                unsafe { (*r#as).min_year = min_year };
                let max_year = buf.read_word()?;
                // SAFETY: As above.
                unsafe {
                    (*r#as).max_year = if max_year == 0xFFFF {
                        CalendarTime::MAX_YEAR
                    } else {
                        CalendarYear::from_base(i32::from(max_year))
                    };
                }
            }

            0x0D => {
                let ttd_airport_type = buf.read_byte()?;
                // SAFETY: The file's live box; a field-sized store.
                unsafe {
                    (*r#as).ttd_airport_type =
                        crate::newgrf_airport::TTDPAirportType::from_underlying(ttd_airport_type);
                }
            }

            // `Clamp(buf.ReadByte(), 1, MAX_CATCHMENT)`, whose result lies in `uint8_t`.
            0x0E => {
                let catchment = crate::math::clamp(
                    i32::from(buf.read_byte()?),
                    1,
                    i32::from(crate::station_type::MAX_CATCHMENT),
                ) as u8;
                // SAFETY: The file's live box; a field-sized store.
                unsafe { (*r#as).catchment = catchment };
            }

            0x0F => {
                let noise_level = buf.read_byte()?;
                // SAFETY: The file's live box; a field-sized store.
                unsafe { (*r#as).noise_level = noise_level };
            }

            0x10 => crate::newgrf_stringmapping::add_string_for_mapping(
                grffile,
                crate::newgrf_text_type::GRFStringID::from_base(u32::from(buf.read_word()?)),
                // SAFETY: The file's live box, which stays at this address until
                // `FinaliseStringMapping` writes the name, before publication moves it.
                unsafe { &raw mut (*r#as).name },
            ),

            // Maintenance cost factor
            0x11 => {
                let maintenance_cost = buf.read_word()?;
                // SAFETY: The file's live box; a field-sized store.
                unsafe { (*r#as).maintenance_cost = maintenance_cost };
            }

            // Badge list
            0x12 => {
                let badges = crate::newgrf_act0::read_badge_list(
                    grffile,
                    buf,
                    crate::newgrf::GrfSpecFeature::GSF_AIRPORTS,
                )?;
                // SAFETY: The file's live box; the old badges drop.
                unsafe { (*r#as).badges = NativeVec::from_vec(badges) };
            }

            _ => ret = ChangeInfoResult::CIR_UNKNOWN,
        }
    }

    Ok(ret)
}

/// `AirportTilesChangeInfo`'s property 08 for an undefined tile: allocate the file's spec of
/// local ID `id` as a copy of the original tile `subs_id`, and pre-reserve its slot.
#[expect(unsafe_code, reason = "field writes of the file's new box")]
fn define_airport_tile(grffile: GRFFileRef<'_>, id: u16, subs_id: u8) {
    // SAFETY: A slot of the static array, cloned before the box is stored.
    let tsp = grffile.airtspec_make_unique(usize::from(id), unsafe {
        &*AirportTileSpec::get(StationGfx::from_base(subs_id))
    });

    // SAFETY: The file's new box, which no other reference reaches.
    unsafe {
        (*tsp).enabled = true;

        (*tsp).animation = AirportAnimationInfo::DEFAULT;

        (*tsp).grf_prop.props.local_id = id;
        (*tsp).grf_prop.subst_id = u16::from(subs_id);
        (*tsp).grf_prop.set_grf_file(Some(grffile));
    }
    // pre-reserve the tile slot
    // SAFETY: `_airporttile_mngr` is `override_manager`'s static `AIRPORTTILE_MNGR`.
    unsafe {
        override_manager::airport_tile_add_entity_id(
            override_manager::airporttile_mngr(),
            id,
            grffile.grfid(),
            u16::from(subs_id),
        );
    }
}

/// `AirportTilesChangeInfo`: define properties for airport tiles.
///
/// # Safety
/// As [`airport_change_info`].
#[expect(unsafe_code, reason = "field writes of the file's live boxes")]
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's uint id as uint16_t"
)]
pub(crate) unsafe fn airport_tiles_change_info(
    grffile: GRFFileRef<'_>,
    first: u32,
    last: u32,
    prop: i32,
    buf: &mut ByteReader,
) -> Result<ChangeInfoResult, OTTDByteReaderSignal> {
    let mut ret = ChangeInfoResult::CIR_SUCCESS;

    if last > NUM_AIRPORTTILES_PER_GRF {
        grf_msg!(
            1,
            "AirportTileChangeInfo: Too many airport tiles loaded ({}), max ({}). Ignoring.",
            last,
            NUM_AIRPORTTILES_PER_GRF
        );
        return Ok(ChangeInfoResult::CIR_INVALID_ID);
    }

    /* Allocate airport tile specs if they haven't been allocated already. */
    if grffile.airtspec_size() < last as usize {
        grffile.airtspec_resize(last as usize);
    }

    for id in first..last {
        let tsp = grffile.airtspec_get(id as usize);

        if prop != 0x08 && tsp.is_null() {
            grf_msg!(
                2,
                "AirportTileChangeInfo: Attempt to modify undefined airport tile {}. Ignoring.",
                id
            );
            return Ok(ChangeInfoResult::CIR_INVALID_ID);
        }

        match prop {
            // Substitute airport tile type
            0x08 => {
                let subs_id = buf.read_byte()?;
                if subs_id >= NEW_AIRPORTTILE_OFFSET {
                    /* The substitute id must be one of the original airport tiles. */
                    grf_msg!(
                        2,
                        "AirportTileChangeInfo: Attempt to use new airport tile {} as substitute airport tile for {}. Ignoring.",
                        subs_id,
                        id
                    );
                    continue;
                }

                /* Allocate space for this airport tile. */
                if tsp.is_null() {
                    define_airport_tile(grffile, id as u16, subs_id);
                }
            }

            // Airport tile override
            0x09 => {
                let override_id = buf.read_byte()?;

                /* The airport tile being overridden must be an original airport tile. */
                if override_id >= NEW_AIRPORTTILE_OFFSET {
                    grf_msg!(
                        2,
                        "AirportTileChangeInfo: Attempt to override new airport tile {} with airport tile id {}. Ignoring.",
                        override_id,
                        id
                    );
                    continue;
                }

                // SAFETY: `_airporttile_mngr` is `override_manager`'s static `AIRPORTTILE_MNGR`.
                unsafe {
                    (*override_manager::airporttile_mngr()).add(
                        id as u16,
                        grffile.grfid(),
                        u32::from(override_id),
                    );
                }
            }

            // Callback mask
            0x0E => {
                let callback_mask = AirportTileCallbackMasks::from_base(buf.read_byte()?);
                // SAFETY: The file's live box; a field-sized store.
                unsafe { (*tsp).callback_mask = callback_mask };
            }

            // Animation information
            0x0F => {
                let frames = buf.read_byte()?;
                // SAFETY: The file's live box; field-sized stores in the original's order.
                unsafe { (*tsp).animation.frames = frames };
                let status = AnimationStatus::from_underlying(buf.read_byte()?);
                // SAFETY: As above.
                unsafe { (*tsp).animation.status = status };
            }

            // Animation speed
            0x10 => {
                let speed = buf.read_byte()?;
                // SAFETY: The file's live box; a field-sized store.
                unsafe { (*tsp).animation.speed = speed };
            }

            // Animation triggers
            0x11 => {
                let triggers = AirportAnimationTriggers::from_base(buf.read_byte()?);
                // SAFETY: The file's live box; a field-sized store.
                unsafe { (*tsp).animation.triggers = triggers };
            }

            // Badge list. AirportTilesChangeInfo uses the tram feature for badge-seen
            // bookkeeping.
            0x12 => {
                let badges = crate::newgrf_act0::read_badge_list(
                    grffile,
                    buf,
                    crate::newgrf::GrfSpecFeature::GSF_TRAMTYPES,
                )?;
                // SAFETY: The file's live box; the old badges drop.
                unsafe { (*tsp).badges = NativeVec::from_vec(badges) };
            }

            _ => ret = ChangeInfoResult::CIR_UNKNOWN,
        }
    }

    Ok(ret)
}

/// `AirportSpec::ResetAirports`: this function initializes the airportspec array.
///
/// # Safety
/// `s` is the definition table, whose default table holds `NEW_AIRPORT_OFFSET` live specs.
#[expect(unsafe_code, reason = "clones the default table into the spec slots")]
pub(crate) unsafe fn reset_airports(s: *const Services) {
    // SAFETY: The caller's contract.
    let origin = unsafe { (*s).origin };
    /* std::copy of the defaults, then std::fill of the rest with AirportSpec{}. */
    for id in 0..AirportTypes::NUM_AIRPORTS.to_underlying() {
        let slot = AirportSpec::slot(usize::from(id));
        // SAFETY: A slot of the static array and an entry of the default table; the default
        // entry is a C++ constant, which the clone only reads.
        unsafe {
            if id < AirportTypes::NEW_AIRPORT_OFFSET.to_underlying() {
                (*slot).clone_from(&*origin.add(usize::from(id)));
            } else {
                *slot = AirportSpec::DEFAULT;
            }
        }
    }
    // SAFETY: `_airport_mngr` is `override_manager`'s static `AIRPORT_MNGR`.
    unsafe { (*override_manager::airport_mngr()).reset_override() };
}

/// `AirportTileSpec::ResetAirportTiles`: this function initializes the tile array of
/// `AirportTileSpec`.
///
/// # Safety
/// `s` is the definition table, whose default table holds `NEW_AIRPORTTILE_OFFSET` live
/// specs.
#[expect(unsafe_code, reason = "clones the default table into the spec slots")]
#[expect(
    clippy::cast_possible_truncation,
    reason = "every index is below NUM_AIRPORTTILES, which is StationGfx's range"
)]
pub(crate) unsafe fn reset_airport_tiles(s: *const Services) {
    // SAFETY: The caller's contract.
    let origin = unsafe { (*s).origin_tiles };
    /* std::copy of the defaults, then std::fill of the rest with AirportTileSpec{}. */
    for id in 0..NUM_AIRPORTTILES {
        let slot = AirportTileSpec::get(StationGfx::from_base(id as u8));
        // SAFETY: As in `reset_airports`.
        unsafe {
            if id < u16::from(NEW_AIRPORTTILE_OFFSET) {
                (*slot).clone_from(&*origin.add(usize::from(id)));
            } else {
                *slot = AirportTileSpec::DEFAULT;
            }
        }
    }

    /* Reset any overrides that have been set. */
    // SAFETY: `_airporttile_mngr` is `override_manager`'s static `AIRPORTTILE_MNGR`.
    unsafe { (*override_manager::airporttile_mngr()).reset_override() };
}

/// `AirportOverrideManager::SetEntitySpec`: install the airport spec in its slot and apply the
/// overrides of the original airports.
///
/// # Safety
/// `manager` is `_airport_mngr` and `r#as` a file's live box, distinct from every slot.
#[expect(unsafe_code, reason = "moves the file's box into its slot")]
#[expect(
    clippy::cast_possible_truncation,
    reason = "uint8_t airport_id = this->AddEntityID(...) and GetWithoutOverride(int i)"
)]
unsafe fn airport_set_entity_spec(manager: *mut OverrideManagerBase, r#as: *mut AirportSpec) {
    // SAFETY: The caller's contract; field-sized loads.
    let (local_id, grfid, subst_id) = unsafe {
        let props = &(*r#as).grf_prop;
        (props.local_id, props.grfid, props.subst_id)
    };
    // SAFETY: The caller's contract.
    let airport_id =
        unsafe { override_manager::airport_add_entity_id(manager, local_id, grfid, subst_id) }
            as u8;

    // SAFETY: The caller's contract.
    let (invalid_id, max_offset) = unsafe { ((*manager).invalid_id(), (*manager).max_offset()) };
    if u16::from(airport_id) == invalid_id {
        grf_msg!(
            1,
            "Airport.SetEntitySpec: Too many airports allocated. Ignoring."
        );
        return;
    }

    let slot = AirportSpec::slot(usize::from(airport_id));
    // SAFETY: A slot of the static array and the caller's box, which are distinct.
    unsafe { (*slot).move_from(&mut *r#as) };

    /* Now add the overrides. */
    for i in 0..max_offset {
        let overridden_as = AirportSpec::get_without_override(i as u8);

        // SAFETY: Slots of the static array and the live manager; field-sized accesses.
        unsafe {
            if (*manager).entity_overrides(i) != (*slot).grf_prop.props.local_id
                || (*manager).grfid_overrides(i) != (*slot).grf_prop.props.grfid
            {
                continue;
            }

            (*overridden_as).grf_prop.override_id = u16::from(airport_id);
            (*overridden_as).enabled = false;
            (*manager).set_entity_overrides(i, invalid_id);
            (*manager).set_grfid_overrides(i, 0);
        }
    }
}

/// `AirportTileOverrideManager::SetEntitySpec`: install the airport tile spec in its slot and
/// apply the overrides of the original airport tiles.
///
/// # Safety
/// `manager` is `_airporttile_mngr` and `airpts` a file's live box, distinct from every slot.
#[expect(unsafe_code, reason = "moves the file's box into its slot")]
#[expect(
    clippy::cast_possible_truncation,
    reason = "StationGfx airpt_id = this->AddEntityID(...) and &tiles[int i]"
)]
unsafe fn airport_tile_set_entity_spec(
    manager: *mut OverrideManagerBase,
    airpts: *mut AirportTileSpec,
) {
    // SAFETY: The caller's contract; field-sized loads.
    let (local_id, grfid, subst_id) = unsafe {
        let props = &(*airpts).grf_prop;
        (props.local_id, props.grfid, props.subst_id)
    };
    // SAFETY: The caller's contract.
    let airpt_id = StationGfx::from_base(unsafe {
        override_manager::airport_tile_add_entity_id(manager, local_id, grfid, subst_id)
    } as u8);

    // SAFETY: The caller's contract.
    let (invalid_id, max_offset) = unsafe { ((*manager).invalid_id(), (*manager).max_offset()) };
    // The narrowed ID is compared with the wide invalid ID, as the original does.
    if u16::from(airpt_id.base()) == invalid_id {
        grf_msg!(
            1,
            "AirportTile.SetEntitySpec: Too many airport tiles allocated. Ignoring."
        );
        return;
    }

    let slot = AirportTileSpec::get(airpt_id);
    // SAFETY: A slot of the static array and the caller's box, which are distinct.
    unsafe { (*slot).move_from(&mut *airpts) };

    /* Now add the overrides. */
    for i in 0..max_offset {
        let overridden_airpts = AirportTileSpec::get(StationGfx::from_base(i as u8));

        // SAFETY: As in `airport_set_entity_spec`.
        unsafe {
            if (*manager).entity_overrides(i) != (*slot).grf_prop.props.local_id
                || (*manager).grfid_overrides(i) != (*slot).grf_prop.props.grfid
            {
                continue;
            }

            (*overridden_airpts).grf_prop.override_id = u16::from(airpt_id.base());
            (*overridden_airpts).enabled = false;
            (*manager).set_entity_overrides(i, invalid_id);
            (*manager).set_grfid_overrides(i, 0);
        }
    }
}

/// `FinaliseAirportsArray`: add all new airports to the airport array. Airport properties can
/// be set at any time in the GRF file, so we can only add an airport spec to the airport array
/// after the file has finished loading.
///
/// # Safety
/// The loader runs, and every loaded file is live.
#[expect(unsafe_code, reason = "publishes each file's live boxes")]
pub(crate) unsafe fn finalise_airports_array(shared: &crate::services::Services) {
    for index in 0..crate::newgrf::grf_files_size() {
        let file = crate::newgrf::grf_file_at(index);
        // SAFETY: A loaded file is live while the loader runs.
        let grffile = unsafe { GRFFileRef::of(shared, file.cast()) };
        for id in 0..grffile.airportspec_size() {
            let r#as = grffile.airportspec_get(id);
            // SAFETY: A non-null slot is the file's live box; a field-sized load.
            if !r#as.is_null() && unsafe { (*r#as).enabled } {
                // SAFETY: As above.
                unsafe { airport_set_entity_spec(override_manager::airport_mngr(), r#as) };
            }
        }

        for id in 0..grffile.airtspec_size() {
            let ats = grffile.airtspec_get(id);
            // SAFETY: As above.
            if !ats.is_null() && unsafe { (*ats).enabled } {
                // SAFETY: As above.
                unsafe {
                    airport_tile_set_entity_spec(override_manager::airporttile_mngr(), ats);
                }
            }
        }

        /* Won't be used again */
        grffile.airportspec_clear();
        grffile.airportspec_shrink_to_fit();
        grffile.airtspec_clear();
        grffile.airtspec_shrink_to_fit();
    }
}

/// `BindAirportSpecs`: tie all airportspecs to their class.
#[expect(
    unsafe_code,
    reason = "reads the spec slots and assigns them to their classes"
)]
pub(crate) fn bind_airport_specs() {
    for i in 0..AirportTypes::NUM_AIRPORTS.to_underlying() {
        let r#as = AirportSpec::get_without_override(i);
        // SAFETY: A slot of the static array; a field-sized load.
        if unsafe { (*r#as).enabled } {
            // SAFETY: A slot of the static array, whose address never changes.
            unsafe { AirportClass::assign(r#as) };
        }
    }
}
