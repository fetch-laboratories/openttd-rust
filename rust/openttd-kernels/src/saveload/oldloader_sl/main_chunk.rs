/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `main_chunk` of `oldloader_sl.cpp`, which describes a whole old savegame, with the
//! procedures of the animated tiles, the signs and the difficulty settings, and `LoadTTDMain`
//! and `LoadTTOMain`, which load it and convert the game.
//!
//! The tables hold the addresses of globals that live for the process, so each load builds them
//! on its stack. A row stores its raw value at its address, also where the global is a C++
//! `bool` or an enum: no Rust value of such a type is formed from it.

use super::{
    fix_old_towns, fix_old_vehicles, fix_ttd_depots, fix_ttd_map_array, fix_tto_companies,
    fix_tto_engines, fix_tto_map_array, load_old_company, load_old_custom_string, load_old_depot,
    load_old_engine, load_old_engine_name, load_old_industry, load_old_map_part1,
    load_old_map_part2, load_old_order, load_old_station, load_old_subsidy, load_old_town,
    load_old_vehicle, load_ttdpatch_extra_chunks, skip,
};
use crate::company::{cur_company_tick_index_storage, economy};
use crate::company_type::Owner;
use crate::debug::debug;
use crate::disaster::disaster_delay_storage;
use crate::economy_type::MAX_INFLATION;
use crate::landscape_type::{LandscapeType, NUM_LANDSCAPE};
use crate::math::clamp;
use crate::random_func::random_stream;
use crate::raw_field::{read_field, write_field};
use crate::saveload::SavegameType;
use crate::saveload::misc_sl::{age_cargo_skip_counter_storage, saved_scrollpos};
use crate::saveload::oldloader::{
    OldChunkType, State, Threw, load_chunk, ocl_assert, ocl_cchunk, ocl_chunk, ocl_cnull, ocl_null,
    ocl_var, read_uint16,
};
use crate::saveload::strings_sl::{copy_from_old_name, remap_old_string_id};
use crate::settings_type::{GameSettings, old_diff_level, old_units, settings_game};
use crate::signs_base::{SIGN_POOL, Sign, SignRef};
use crate::signs_type::SignID;
use crate::strings_type::StringID;
use crate::tile_loop::cur_tileloop_tile_storage;
use crate::tile_type::TileIndex;
use crate::timer_game_common::clock_storage;
use crate::timer_game_tick::tick_counter_address;
use crate::trees::trees_tick_ctr_storage;

/// `LoadOldAnimTileList`: the whole list is read before the first tile is added.
fn load_old_anim_tile_list(ls: State, _: i32) -> Result<bool, Threw> {
    let mut anim_list = [TileIndex::from_base(0); 256];
    for tile in &mut anim_list {
        *tile = TileIndex::from_base(u32::from(read_uint16(ls)?));
    }

    /* The first zero in the loaded array indicates the end of the list. */
    for tile in anim_list {
        if tile == TileIndex::from_base(0) {
            break;
        }
        crate::animated_tile::append(tile);
    }

    Ok(true)
}

/// `LoadOldSign`: the `sign_chunk` fields of the sign `num`, which goes again without a name's
/// string ID. A read that throws leaves the fields read before it and the sign in the pool.
#[expect(
    unsafe_code,
    reason = "reads the process-lifetime sign table's address"
)]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "SignID(num) converts the int to uint16_t, and OC_VAR_I8 stores the low byte of z"
)]
fn load_old_sign(ls: State, num: i32) -> Result<bool, Threw> {
    let Ok(si) = SIGN_POOL.allocate_at(SignID::from_base(num as u16), Sign::new) else {
        return Err(Threw);
    };
    let si = SignRef(si);

    let old_string_id = u32::from(read_uint16(ls)?);
    si.set_x(i32::from(read_uint16(ls)?));
    si.set_y(i32::from(read_uint16(ls)?));
    // `OC_VAR_I8` writes one byte of the `int32_t` member, whose others stay 0.
    si.set_z(i32::from(read_uint16(ls)? as u8));
    skip(ls, 6)?; // Width of sign, no longer in use

    if old_string_id != 0 {
        if ls.savegame_type() == SavegameType::SGT_TTO {
            if old_string_id != 0x140A {
                si.take_name(copy_from_old_name(StringID::from_base(
                    old_string_id + 0x2A00,
                )));
            }
        } else {
            si.take_name(copy_from_old_name(remap_old_string_id(
                StringID::from_base(old_string_id),
            )));
        }
        si.set_owner(Owner::OWNER_NONE);
    } else {
        // SAFETY: The table names the process-lifetime sign table.
        si.delete(unsafe { &*ls.services().signs });
    }

    Ok(true)
}

/// `LoadOldGameDifficulty`, over `game_difficulty_chunk`.
fn load_old_game_difficulty(ls: State, _: i32) -> Result<bool, Threw> {
    const SETTING: OldChunkType = OldChunkType::OC_FILE_U16.or(OldChunkType::OC_VAR_U8);
    let settings = settings_game();
    let game_difficulty_chunk = [
        ocl_var(SETTING, 1, settings.difficulty.max_no_competitors.as_ptr()),
        ocl_null(2), // competitor_start_time
        ocl_var(SETTING, 1, settings.difficulty.number_towns.as_ptr()),
        ocl_var(
            SETTING,
            1,
            settings.difficulty.industry_density.as_ptr().cast::<u8>(),
        ),
        ocl_var(
            OldChunkType::OC_FILE_U16.or(OldChunkType::OC_VAR_U32),
            1,
            settings.difficulty.max_loan.as_ptr(),
        ),
        ocl_var(SETTING, 1, settings.difficulty.initial_interest.as_ptr()),
        ocl_var(SETTING, 1, settings.difficulty.vehicle_costs.as_ptr()),
        ocl_var(SETTING, 1, settings.difficulty.competitor_speed.as_ptr()),
        ocl_null(2), // competitor_intelligence
        ocl_var(SETTING, 1, settings.difficulty.vehicle_breakdowns.as_ptr()),
        ocl_var(SETTING, 1, settings.difficulty.subsidy_multiplier.as_ptr()),
        ocl_var(SETTING, 1, settings.difficulty.construction_cost.as_ptr()),
        ocl_var(SETTING, 1, settings.difficulty.terrain_type.as_ptr()),
        ocl_var(SETTING, 1, settings.difficulty.quantity_sea_lakes.as_ptr()),
        ocl_var(SETTING, 1, settings.difficulty.economy.as_ptr()),
        ocl_var(SETTING, 1, settings.difficulty.line_reverse_mode.as_ptr()),
        ocl_var(SETTING, 1, settings.difficulty.disasters.as_ptr()),
    ];
    let ret = load_chunk(ls, &game_difficulty_chunk)?;
    settings
        .difficulty
        .max_loan
        .set(settings.difficulty.max_loan.get().wrapping_mul(1000));
    Ok(ret)
}

/// Loads `main_chunk`.
#[expect(
    unsafe_code,
    reason = "the addresses of the globals the savegame is loaded into"
)]
#[expect(
    clippy::too_many_lines,
    reason = "the original's table of 106 entries, one constructor each"
)]
fn load_main_chunk(ls: State) -> Result<bool, Threw> {
    let settings = settings_game();
    let clock = clock_storage();
    let economy = economy();
    let scrollpos = saved_scrollpos();
    // SAFETY: The address record and every global live for the process. The places are only
    // addressed: no reference is formed and nothing is read but the record.
    let main_chunk = unsafe {
        let date = &*ls.services().date_addresses;
        [
            ocl_assert(OldChunkType::OC_TTD, 0),
            ocl_assert(OldChunkType::OC_TTO, 0),
            ocl_var(
                OldChunkType::OC_FILE_U16.or(OldChunkType::OC_VAR_U32),
                1,
                &raw mut (*clock).calendar_date,
            ),
            ocl_var(
                OldChunkType::OC_UINT16,
                1,
                &raw mut (*clock).calendar_date_fract,
            ),
            ocl_null(600), // TextEffects
            ocl_var(
                OldChunkType::OC_UINT32,
                2,
                &raw mut (*random_stream()).state,
            ),
            ocl_assert(OldChunkType::OC_TTD, 0x264),
            ocl_assert(OldChunkType::OC_TTO, 0x264),
            ocl_cchunk(OldChunkType::OC_TTD, 70, load_old_town),
            ocl_cchunk(OldChunkType::OC_TTO, 80, load_old_town),
            ocl_assert(OldChunkType::OC_TTD, 0x1C18),
            ocl_assert(OldChunkType::OC_TTO, 0x1AC4),
            ocl_cchunk(OldChunkType::OC_TTD, 5000, load_old_order),
            ocl_cchunk(OldChunkType::OC_TTO, 3000, load_old_order),
            ocl_assert(OldChunkType::OC_TTD, 0x4328),
            ocl_assert(OldChunkType::OC_TTO, 0x3234),
            ocl_chunk(1, load_old_anim_tile_list),
            ocl_null(4), // old end-of-order-list-pointer, no longer in use
            ocl_assert(OldChunkType::OC_TTO, 0x3438),
            ocl_cchunk(OldChunkType::OC_TTD, 255, load_old_depot),
            ocl_cchunk(OldChunkType::OC_TTO, 252, load_old_depot),
            ocl_assert(OldChunkType::OC_TTD, 0x4B26),
            ocl_assert(OldChunkType::OC_TTO, 0x3A20),
            ocl_null(4), // town counter, no longer in use
            ocl_null(2), // timer_counter, no longer in use
            ocl_null(2), // land_code, no longer in use
            ocl_var(
                OldChunkType::OC_FILE_U16.or(OldChunkType::OC_VAR_U8),
                1,
                age_cargo_skip_counter_storage(),
            ),
            ocl_var(
                OldChunkType::OC_FILE_U16.or(OldChunkType::OC_VAR_U64),
                1,
                tick_counter_address(),
            ),
            ocl_var(OldChunkType::OC_TILE, 1, cur_tileloop_tile_storage()),
            ocl_assert(OldChunkType::OC_TTO, 0x3A2E),
            ocl_cnull(OldChunkType::OC_TTO, 48 * 6), // prices
            ocl_cnull(OldChunkType::OC_TTD, 49 * 6), // prices
            ocl_assert(OldChunkType::OC_TTO, 0x3B4E),
            ocl_cnull(OldChunkType::OC_TTO, 11 * 8), // cargo payment rates
            ocl_cnull(OldChunkType::OC_TTD, 12 * 8), // cargo payment rates
            ocl_assert(OldChunkType::OC_TTD, 0x4CBA),
            ocl_assert(OldChunkType::OC_TTO, 0x3BA6),
            ocl_chunk(1, load_old_map_part1),
            ocl_assert(OldChunkType::OC_TTD, 0x48CBA),
            ocl_assert(OldChunkType::OC_TTO, 0x23BA6),
            ocl_cchunk(OldChunkType::OC_TTD, 250, load_old_station),
            ocl_cchunk(OldChunkType::OC_TTO, 200, load_old_station),
            ocl_assert(OldChunkType::OC_TTO, 0x29E16),
            ocl_cchunk(OldChunkType::OC_TTD, 90, load_old_industry),
            ocl_cchunk(OldChunkType::OC_TTO, 100, load_old_industry),
            ocl_assert(OldChunkType::OC_TTO, 0x2ADB6),
            ocl_chunk(8, load_old_company),
            ocl_assert(OldChunkType::OC_TTD, 0x547F2),
            ocl_assert(OldChunkType::OC_TTO, 0x2C746),
            ocl_cchunk(OldChunkType::OC_TTD, 850, load_old_vehicle),
            ocl_cchunk(OldChunkType::OC_TTO, 800, load_old_vehicle),
            ocl_assert(OldChunkType::OC_TTD, 0x6F0F2),
            ocl_assert(OldChunkType::OC_TTO, 0x45746),
            ocl_cchunk(OldChunkType::OC_TTD, 500, load_old_custom_string),
            ocl_cchunk(OldChunkType::OC_TTO, 200, load_old_custom_string),
            ocl_assert(OldChunkType::OC_TTO, 0x46A06),
            ocl_null(0x2000), // Old hash-table, no longer in use
            ocl_chunk(40, load_old_sign),
            ocl_assert(OldChunkType::OC_TTO, 0x48C36),
            ocl_cchunk(OldChunkType::OC_TTD, 256, load_old_engine),
            ocl_cchunk(OldChunkType::OC_TTO, 103, load_old_engine),
            ocl_assert(OldChunkType::OC_TTO, 0x496AC),
            ocl_null(2), // _vehicle_id_ctr_day
            ocl_chunk(8, load_old_subsidy),
            ocl_assert(OldChunkType::OC_TTO, 0x496CE),
            ocl_var(
                OldChunkType::OC_FILE_U16.or(OldChunkType::OC_VAR_U32),
                1,
                date.competitor_period,
            ),
            ocl_cnull(OldChunkType::OC_TTO, 2), // available monorail bitmask
            ocl_var(
                OldChunkType::OC_FILE_I16.or(OldChunkType::OC_VAR_I32),
                1,
                &raw mut (*scrollpos).x,
            ),
            ocl_var(
                OldChunkType::OC_FILE_I16.or(OldChunkType::OC_VAR_I32),
                1,
                &raw mut (*scrollpos).y,
            ),
            ocl_var(
                OldChunkType::OC_FILE_U16.or(OldChunkType::OC_VAR_U8),
                1,
                &raw mut (*scrollpos).zoom,
            ),
            ocl_null(4), // max_loan
            ocl_var(
                OldChunkType::OC_FILE_U32.or(OldChunkType::OC_VAR_I64),
                1,
                &raw mut (*economy).old_max_loan_unround,
            ),
            ocl_var(OldChunkType::OC_INT16, 1, &raw mut (*economy).fluct),
            ocl_var(OldChunkType::OC_UINT16, 1, disaster_delay_storage()),
            ocl_assert(OldChunkType::OC_TTO, 0x496E4),
            ocl_cnull(OldChunkType::OC_TTD, 144), // cargo-stuff
            ocl_cchunk(OldChunkType::OC_TTD, 256, load_old_engine_name),
            ocl_cnull(OldChunkType::OC_TTD, 144), // AI cargo-stuff
            ocl_null(2),                          // Company indexes of companies, no longer in use
            ocl_null(1),                          // Station tick counter, no longer in use
            ocl_var(OldChunkType::OC_UINT8, 1, settings.locale.currency.as_ptr()),
            ocl_var(OldChunkType::OC_UINT8, 1, old_units().as_ptr()),
            ocl_var(
                OldChunkType::OC_FILE_U8.or(OldChunkType::OC_VAR_U32),
                1,
                cur_company_tick_index_storage(),
            ),
            ocl_null(2), // Date stuff, calculated automatically
            ocl_null(8), // Company colours, calculated automatically
            ocl_var(OldChunkType::OC_UINT8, 1, &raw mut (*economy).infl_amount),
            ocl_var(
                OldChunkType::OC_UINT8,
                1,
                &raw mut (*economy).infl_amount_pr,
            ),
            ocl_var(OldChunkType::OC_UINT8, 1, &raw mut (*economy).interest_rate),
            ocl_null(1), // available airports
            ocl_var(
                OldChunkType::OC_UINT8,
                1,
                settings.vehicle.road_side.as_ptr(),
            ),
            ocl_var(
                OldChunkType::OC_UINT8,
                1,
                settings.game_creation.town_name.as_ptr(),
            ),
            ocl_chunk(1, load_old_game_difficulty),
            ocl_assert(OldChunkType::OC_TTD, 0x77130),
            ocl_var(OldChunkType::OC_UINT8, 1, old_diff_level().as_ptr()),
            ocl_var(
                OldChunkType::OC_TTD.or(OldChunkType::OC_UINT8),
                1,
                settings.game_creation.landscape.as_ptr(),
            ),
            ocl_var(
                OldChunkType::OC_TTD.or(OldChunkType::OC_UINT8),
                1,
                trees_tick_ctr_storage(),
            ),
            ocl_cnull(OldChunkType::OC_TTD, 1), // Custom vehicle types yes/no, no longer used
            ocl_var(
                OldChunkType::OC_TTD.or(OldChunkType::OC_UINT8),
                1,
                settings.game_creation.snow_line_height.as_ptr(),
            ),
            ocl_cnull(OldChunkType::OC_TTD, 32), // new_industry_randtable, no longer used (because of new design)
            ocl_cnull(OldChunkType::OC_TTD, 36), // cargo-stuff
            ocl_assert(OldChunkType::OC_TTD, 0x77179),
            ocl_assert(OldChunkType::OC_TTO, 0x4971D),
            ocl_chunk(1, load_old_map_part2),
            ocl_assert(OldChunkType::OC_TTD, 0x97179),
            ocl_assert(OldChunkType::OC_TTO, 0x6971D),
            /* Below any (if available) extra chunks from TTDPatch can follow */
            ocl_chunk(1, load_ttdpatch_extra_chunks),
        ]
    };
    load_chunk(ls, &main_chunk)
}

/// `_settings_game.difficulty.town_council_tolerance = Clamp(_old_diff_level, 0, 2)`.
fn convert_diff_level(settings: &GameSettings) {
    /* We have a new difficulty setting */
    settings
        .difficulty
        .town_council_tolerance
        .set(clamp(old_diff_level().get(), 0, 2));
}

/// `LoadTTDMain`.
pub(in crate::saveload) fn load_ttd_main(ls: State) -> Result<bool, Threw> {
    debug!(oldloader, 3, "Reading main chunk...");

    /* Load the biggest chunk */
    if !load_main_chunk(ls)? {
        debug!(oldloader, 0, "Loading failed");
        return Ok(false);
    }

    debug!(oldloader, 3, "Done, converting game data...");

    fix_ttd_map_array(ls);
    fix_ttd_depots(ls);

    /* Fix some general stuff */
    let settings = settings_game();
    if settings.game_creation.landscape.get().to_underlying() >= NUM_LANDSCAPE {
        settings
            .game_creation
            .landscape
            .set(LandscapeType::Temperate);
    }

    /* Fix the game to be compatible with OpenTTD */
    fix_old_towns();
    fix_old_vehicles(ls);

    convert_diff_level(settings);

    debug!(oldloader, 3, "Finished converting game data");
    debug!(oldloader, 1, "TTD(Patch) savegame successfully converted");

    Ok(true)
}

/// `LoadTTOMain`.
#[expect(
    unsafe_code,
    reason = "the tree counter, the economy and the engine table's address"
)]
pub(in crate::saveload) fn load_tto_main(ls: State) -> Result<bool, Threw> {
    debug!(oldloader, 3, "Reading main chunk...");

    /* Load the biggest chunk */
    if !load_main_chunk(ls)? {
        debug!(oldloader, 0, "Loading failed");
        return Ok(false);
    }
    debug!(oldloader, 3, "Done, converting game data...");

    let settings = settings_game();
    if settings.game_creation.town_name.get() != 0 {
        settings.game_creation.town_name.set(
            settings_game()
                .game_creation
                .town_name
                .get()
                .wrapping_add(1),
        );
    }

    settings
        .game_creation
        .landscape
        .set(LandscapeType::Temperate);
    // SAFETY: The process-wide counter, serialized by the game-state mutex.
    unsafe { trees_tick_ctr_storage().write(0xFF) };

    // SAFETY: The table names the process-lifetime engine table.
    if !fix_tto_map_array(ls) || !fix_tto_engines(unsafe { &*ls.services().engines }) {
        debug!(oldloader, 0, "Conversion failed");
        return Ok(false);
    }

    fix_old_towns();
    fix_old_vehicles(ls);
    fix_tto_companies(ls);

    convert_diff_level(settings);

    /* SVXConverter about cargo payment rates correction:
     * "increase them to compensate for the faster time advance in TTD compared to TTO
     * which otherwise would cause much less income while the annual running costs of
     * the vehicles stay the same" */
    let economy = economy();
    let inflation_payment = read_field!(economy, inflation_payment).wrapping_mul(124) / 74;
    write_field!(
        economy,
        inflation_payment,
        inflation_payment.min(MAX_INFLATION)
    );

    debug!(oldloader, 3, "Finished converting game data");
    debug!(oldloader, 1, "TTO savegame successfully converted");

    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::super::tests::read;
    use super::{State, Threw, load_old_anim_tile_list, load_old_sign};
    use crate::animated_tile::animated_tile_indices;
    use crate::company_type::Owner;
    use crate::saveload::test_codec::TestCodec;
    use crate::saveload::{SaveLoadVersion, SavegameType, strings_sl};
    use crate::signs_base::{SIGN_POOL, fixture::TestSigns};
    use crate::signs_type::SignID;
    use crate::stdio::FileHandle;

    /// A sign of an old savegame: its string ID, x, y, z and the width.
    fn old_sign(string_id: u16, z: u16) -> Vec<u8> {
        let mut data: Vec<u8> = [string_id, 0xFFFE, 34, z]
            .into_iter()
            .flat_map(u16::to_le_bytes)
            .collect();
        data.extend([0xEE; 6]);
        data
    }

    /// [`read`] of a file that ends after `data`.
    #[expect(unsafe_code, reason = "gives the test's load its file")]
    fn read_cut(data: &[u8], f: impl FnOnce(State) -> Result<bool, Threw>) {
        let path = std::env::temp_dir().join(format!("openttd-old-save-{}", std::process::id()));
        std::fs::write(&path, b"").expect("an empty file");
        let file = FileHandle::open(path.to_str().expect("a UTF-8 path").as_bytes(), b"rb")
            .expect("the empty file");
        let (result, _) = read(SavegameType::SGT_TTD, data, |ls| {
            // SAFETY: The state of this load, whose file outlives it.
            unsafe { (*ls.0).file = file.as_ptr() };
            f(ls)
        });
        assert_eq!(result, Err(Threw));
        drop(file);
        std::fs::remove_file(path).expect("the empty file goes");
    }

    /// A sign's position, owner and name.
    type SignFields = ((i32, i32, i32), Owner, Vec<u8>);

    /// The fields of the sign in slot `index`.
    #[expect(unsafe_code, reason = "reads the loaded sign")]
    fn sign(index: u16) -> Option<SignFields> {
        let si = SIGN_POOL.get_if_valid(SignID::from_base(index))?;
        // SAFETY: The loaded sign, which nothing changes for the borrow.
        let si = unsafe { &*si };
        Some(((si.x, si.y, si.z), si.owner, si.name.to_vec()))
    }

    /// `LoadOldSign`: x and y widen unsigned and only the low byte of z is stored. String ID 0
    /// deletes the sign, TTO's 0x140A leaves no name, and any other ID is a custom name, 0x2A00
    /// on for TTO. A sign cut short stays in the pool with the fields read before the end.
    #[test]
    fn old_signs_load_their_position_and_name() {
        let _signs = TestSigns::new();
        let _codec = TestCodec::new(SaveLoadVersion::SL_MIN_VERSION);
        strings_sl::initialize_old_names();
        strings_sl::with_old_names(|names| names[3] = b"Here".to_vec());
        let load = |savegame_type, num, data: &[u8]| {
            read(savegame_type, data, |ls| load_old_sign(ls, num))
        };
        let (tto, ttd) = (SavegameType::SGT_TTO, SavegameType::SGT_TTD);
        assert_eq!(load(ttd, 0, &old_sign(0x7803, 0x01FF)), (Ok(true), 14));
        assert_eq!(load(tto, 1, &old_sign(0x4E03, 8)), (Ok(true), 14));
        assert_eq!(load(tto, 2, &old_sign(0x140A, 8)), (Ok(true), 14));
        assert_eq!(load(ttd, 3, &old_sign(0, 8)), (Ok(true), 14));
        assert_eq!(
            [0, 1, 2, 3].map(sign),
            [
                Some(((0xFFFE, 34, 255), Owner::OWNER_NONE, b"Here".to_vec())),
                Some(((0xFFFE, 34, 8), Owner::OWNER_NONE, b"Here".to_vec())),
                Some(((0xFFFE, 34, 8), Owner::OWNER_NONE, Vec::new())),
                None,
            ]
        );
        // The file ends after y.
        read_cut(&old_sign(0x7803, 8)[..6], |ls| load_old_sign(ls, 4));
        assert_eq!(
            sign(4),
            Some(((0xFFFE, 34, 0), Owner::INVALID_OWNER, Vec::new()))
        );
        strings_sl::reset_old_names();
    }

    /// `LoadOldAnimTileList`: the list ends at its first zero, all 256 entries are read, and a
    /// list cut short adds no tile.
    #[test]
    fn old_animated_tiles_end_at_the_first_zero() {
        let mut entries = [0; 256];
        entries[..4].copy_from_slice(&[5, 0xFFFF, 0, 7]);
        let bytes: Vec<u8> = entries.into_iter().flat_map(u16::to_le_bytes).collect();
        read_cut(&bytes[..511], |ls| load_old_anim_tile_list(ls, 0));
        assert_eq!(animated_tile_indices(), []);
        let loaded = read(SavegameType::SGT_TTD, &bytes, |ls| {
            load_old_anim_tile_list(ls, 0)
        });
        assert_eq!(loaded, (Ok(true), 512));
        assert_eq!(animated_tile_indices(), [5, 0xFFFF]);
    }
}
