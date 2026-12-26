/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Initializing of the (GRF) graphics (`gfxinit.cpp`): the sprites of the used base set, the
//! check of the base sets' files and the choice of the blitter.
//!
//! The native table is bound for the process before `main`, because `-h` lists the base sets while
//! the command line is read. Everything runs at startup or under the game-state mutex; the change
//! of the blitter runs on the main thread, when the video driver takes it from its queue.

use crate::base_media_base::{BaseSet, ChecksumResult, Set};
use crate::base_media_func::check_whole_md5;
use crate::base_media_graphics::{
    BlitterType, GraphicsFileType, GraphicsSet, get_or_create_extra_config,
};
use crate::base_media_sounds::SoundsSet;
use crate::blitter::{BlitterKind, blitter_of, get_blitter_factory, get_current_blitter};
use crate::debug::{Bytes, debug, format};
use crate::fileio_type::Subdirectory;
use crate::fontcache::spritefontcache::initialize_unicode_glyph_map;
use crate::fontcache::{clear_font_caches, get_font_aa_state};
use crate::game_state::{GameState, ServiceSlot};
use crate::gfx_func::cursor::update_cursor_size;
use crate::gfx_func::screen::support8bpp;
use crate::gfx_type::{FontSizes, PaletteType, SpriteID, Support8bpp};
use crate::industrytype::NativeVec;
use crate::landscape_type::LandscapeType;
use crate::newgrf_config::{
    GRFConfig, GRFConfigFlag, GRFPalette, GRFStatus, erase_grf_configs, fill_grf_details,
    grfconfig, insert_grf_config, list_at, list_len, new_config, set_parameter_defaults,
};
use crate::openttd::DisplayOptions;
use crate::palette::gfx_init_palettes;
use crate::services::ByteSpan;
use crate::services_assert::{native_assert, not_reached};
use crate::settings_type::settings_game;
use crate::sprite_file_type::SpriteFileRef;
use crate::spritecache::{
    get_sprite_count_for_file, gfx_clear_sprite_cache, gfx_init_sprite_mem, load_next_sprite,
    open_cached_sprite_file, read_grf_sprite_offsets,
};
use crate::sprites::{MAX_SPRITES, SPR_NEWGRFS_BASE, SPR_OPENTTD_BASE};
use crate::table::landscape_sprite::{
    LANDSCAPE_SPRITEINDEXES_ARCTIC, LANDSCAPE_SPRITEINDEXES_TOYLAND, LANDSCAPE_SPRITEINDEXES_TROPIC,
};
use crate::zoom_type::ZoomLevel;

crate::abi::service_table! {
    fn abi_service_table;
    /// The original bodies that loading the graphics calls and that are still C++.
    "OpenTTDGfxInitServices" ["gfxinit"] => pub struct Services {
        /// `VideoDriver::GetInstance()->AfterBlitterChange()`.
        pub after_blitter_change: extern "C" fn() -> u8,
        /// `WidgetDimensions::scaled.bevel.top`: the height of the line below underlined text.
        pub bevel_top: *const u8,
        /// `_blitter_autodetected`: was the blitter autodetected or specified by the user?
        pub blitter_autodetected: *const bool,
        /// `VideoDriver::GetInstance()->ClearSystemSprites()`.
        pub clear_system_sprites: extern "C" fn(),
        /// `DrawOverlappedWindowForAll(left, top, right, bottom)`.
        pub draw_overlapped_window_for_all: extern "C" fn(i32, i32, i32, i32),
        /// The `NewGRF` loader's table, whose sprite file calls this module shares.
        pub grf: extern "C" fn() -> *const crate::newgrf_loading::Services,
        /// `VideoDriver::GetInstance() != nullptr`.
        pub has_video_driver: extern "C" fn() -> u8,
        /// `NetworkAfterNewGRFScan`.
        pub network_after_newgrf_scan: extern "C" fn(),
        /// `VideoDriver::GetInstance()->QueueOnMainThread` of
        /// [`openttd_rust_real_change_blitter`] with the name, which lives for the process.
        pub queue_real_change_blitter: extern "C" fn(ByteSpan),
        /// `ReInitAllWindows(zoom_changed)`.
        pub reinit_all_windows: extern "C" fn(u8),
        /// Adjust all window sizes to match the new zoom level: the loop over the windows of
        /// `AdjustGUIZoom(automatic)`, with the old values of `_gui_scale` and `_gui_zoom`.
        pub rescale_windows: extern "C" fn(u8, i32, ZoomLevel),
        /// `BlitterFactory::SelectBlitter(name) != nullptr`, which also makes the C++ object that
        /// forwards to the blitter.
        pub select_blitter: extern "C" fn(ByteSpan) -> u8,
        /// `SetupWidgetDimensions`.
        pub setup_widget_dimensions: extern "C" fn(),
        /// `ShowInfoI(message)`.
        pub show_info: extern "C" fn(ByteSpan),
        /// `if (_networking) NetworkUndrawChatMessage()`.
        pub undraw_chat_message: extern "C" fn(),
        /// `UpdateAllVirtCoords`.
        pub update_all_virt_coords: extern "C" fn(),
        /// `VideoDriver::GetInstance()->UseSystemCursor()`.
        pub use_system_cursor: extern "C" fn() -> u8,
    }
}

static SERVICES: ServiceSlot<Services> = ServiceSlot::null();

/// The bound native table.
#[expect(unsafe_code, reason = "reads the bound native table")]
pub(crate) fn services() -> &'static Services {
    // SAFETY: The module's contract: bound before `main`, for the process.
    unsafe { SERVICES.table() }
}

/// The `NewGRF` loader's table.
#[expect(unsafe_code, reason = "borrows the loader's process-lifetime table")]
pub(crate) fn grf_services() -> &'static crate::newgrf_loading::Services {
    // SAFETY: C++ returns its static table.
    unsafe { &*(services().grf)() }
}

/// `ShowInfo` of a formatted message.
pub(crate) fn show_info(message: &[u8]) {
    (services().show_info)(ByteSpan::of(message));
}

/// `UserError` of a formatted message, which ends the game.
pub(crate) fn user_error(message: &[u8]) -> ! {
    (grf_services().user_error)(message.as_ptr(), message.len());
    /* The native UserErrorI is [[noreturn]]. */
    std::process::abort()
}

/// `_missing_extra_graphics`: number of sprites provided by the fallback extra GRF, i.e. missing
/// in the baseset. C++ reads it in place.
#[unsafe(export_name = "_missing_extra_graphics")]
#[expect(unsafe_code, reason = "a static C++ reads by its symbol")]
static MISSING_EXTRA_GRAPHICS: GameState<u32> = GameState::new(0);

/// `_landscape_spriteindexes`: offsets for loading the different "replacement" sprites in the
/// files.
const LANDSCAPE_SPRITEINDEXES: [&[(SpriteID, SpriteID)]; 3] = [
    &LANDSCAPE_SPRITEINDEXES_ARCTIC,
    &LANDSCAPE_SPRITEINDEXES_TROPIC,
    &LANDSCAPE_SPRITEINDEXES_TOYLAND,
];

/// Open the file `filename` of a base set at its first sprite, as `LoadGrfFile` and
/// `LoadGrfFileIndexed` do; `kind` names the file in the debug output.
fn open_grf_file(filename: &[u8], needs_palette_remap: bool, kind: &str) -> SpriteFileRef {
    let file = open_cached_sprite_file(filename, Subdirectory::BASESET_DIR, needs_palette_remap);

    debug!(sprite, 2, "Reading {kind} '{}'", Bytes(filename));

    let container_ver = file.get_container_version();
    if container_ver == 0 {
        user_error(&format(format_args!(
            "Base grf '{}' is corrupt",
            Bytes(filename)
        )));
    }
    read_grf_sprite_offsets(file);
    if container_ver >= 2 {
        // Read compression.
        let compression = file.read_byte();
        if compression != 0 {
            user_error(b"Unsupported compression format");
        }
    }
    file
}

/// `LoadGrfFile`: load an old fashioned GRF file. `filename` is the name of the file to open,
/// `load_index` the offset of the first sprite and `needs_palette_remap` whether the colours in
/// the GRF file need a palette remap.
fn load_grf_file(filename: &[u8], mut load_index: SpriteID, needs_palette_remap: bool) {
    let mut sprite_id = 0;
    let file = open_grf_file(filename, needs_palette_remap, "grf-file");

    while load_next_sprite(load_index, file, sprite_id) {
        load_index += 1;
        sprite_id += 1;
        if load_index >= MAX_SPRITES {
            user_error(
                b"Too many sprites. Recompile with higher MAX_SPRITES value or remove some custom GRF files.",
            );
        }
    }
    debug!(sprite, 2, "Currently {load_index} sprites are loaded");
}

/// `LoadGrfFileIndexed`: load an old fashioned GRF file to replace already loaded sprites.
/// `index_tbl` holds the offsets of each of the sprites; the others are as in [`load_grf_file`].
fn load_grf_file_indexed(
    filename: &[u8],
    index_tbl: &[(SpriteID, SpriteID)],
    needs_palette_remap: bool,
) {
    let mut sprite_id = 0;
    let file = open_grf_file(filename, needs_palette_remap, "indexed grf-file");

    for &(first, last) in index_tbl {
        for load_index in first..=last {
            let b = load_next_sprite(load_index, file, sprite_id);
            native_assert!(b);
            sprite_id += 1;
        }
    }
}

/// The text of `CheckExternalFiles` about the files of a set, `set_type` naming its kind.
fn incomplete_set(set: &BaseSet, set_type: &str) -> Vec<u8> {
    format(format_args!(
        "Trying to load {set_type} set '{}', but it is incomplete. The game will probably not run correctly until you properly install this set or select another one. See section 1.4 of README.md.\n\nThe following files are corrupted or missing:\n",
        Bytes(&set.name)
    ))
}

/// `CheckExternalFiles`: checks whether the MD5 checksums of the files are correct.
///
/// Note: also checks sample.cat and other required non-NewGRF GRFs for corruption.
pub(crate) fn check_external_files() {
    let (Some(used_set), Some(sounds_set)) = (
        GraphicsSet::media().used_base_set(),
        SoundsSet::media().used_base_set(),
    ) else {
        return;
    };

    debug!(
        grf,
        1,
        "Using the {} base graphics set",
        Bytes(&used_set.name)
    );

    let mut error_msg = Vec::new();
    let file_state = |res: ChecksumResult| {
        if res == ChecksumResult::CR_MISMATCH {
            "corrupt"
        } else {
            "missing"
        }
    };
    if used_set.get_num_invalid() != 0 {
        // Not all files were loaded successfully, see which ones
        error_msg.extend(incomplete_set(used_set, "graphics"));
        for file in &used_set.files {
            let res = GraphicsSet::check_md5(file, Subdirectory::BASESET_DIR);
            if res != ChecksumResult::CR_MATCH {
                error_msg.extend(format(format_args!(
                    "\t{} is {} ({})\n",
                    Bytes(&file.filename),
                    file_state(res),
                    Bytes(&file.missing_warning)
                )));
            }
        }
        error_msg.push(b'\n');
    }

    if sounds_set.get_num_invalid() != 0 {
        error_msg.extend(incomplete_set(sounds_set, "sound"));

        // No need to loop each file, as long as there is only a single sound file.
        let _: [(); 1] = [(); SoundsSet::FILENAMES.len()];
        let file = &sounds_set.files[0];
        let res = check_whole_md5(file, Subdirectory::BASESET_DIR);
        error_msg.extend(format(format_args!(
            "\t{} is {} ({})\n",
            Bytes(&file.filename),
            file_state(res),
            Bytes(&file.missing_warning)
        )));
    }

    if !error_msg.is_empty() {
        show_info(&error_msg);
    }
}

/// `GetDefaultExtraGRFConfig`: get `GRFConfig` for the default extra graphics, which the caller
/// owns.
#[expect(unsafe_code, reason = "the config this function made")]
fn get_default_extra_grf_config() -> *mut GRFConfig {
    let mut config = GRFConfig::new(NativeVec::from_vec(b"OPENTTD.GRF".to_vec()));
    config.palette |= GRFPalette::GRFP_GRF_DOS.to_underlying();
    let gc = new_config(config);
    fill_grf_details(grf_services(), gc, false, Subdirectory::BASESET_DIR);
    // SAFETY: The config is live and this function's own.
    unsafe { (*gc).flags.reset(GRFConfigFlag::InitOnly) };
    gc
}

/// `GetBasesetExtraGRFConfig`: get `GRFConfig` for the baseset extra graphics, which the caller
/// owns.
#[expect(
    unsafe_code,
    reason = "the used set's config and the one this function made"
)]
fn get_baseset_extra_grf_config() -> *mut GRFConfig {
    let extra_cfg = get_or_create_extra_config(GraphicsSet::media().get_used_set());
    // SAFETY: The set owns its live config; the borrow ends with the copy.
    let gc = new_config(unsafe { &*extra_cfg }.clone());
    // SAFETY: The copy is live and this function's own; each borrow ends with its statement.
    if unsafe { (*gc).param.is_empty() } {
        set_parameter_defaults(gc);
    }
    // SAFETY: As above.
    unsafe { (*gc).flags.reset(GRFConfigFlag::InitOnly) };
    gc
}

/// The used graphics set, which exists wherever the original dereferences it.
#[expect(unsafe_code, reason = "a borrow of the used set's fixed fields")]
fn used_graphics_set() -> (&'static BaseSet, PaletteType, BlitterType) {
    let used_set = GraphicsSet::media().get_used_set();
    // SAFETY: The graphics are loaded only once a set is used, which is never freed; its palette,
    // its blitter and its base do not change.
    unsafe { (&(*used_set).base, (*used_set).palette, (*used_set).blitter) }
}

/// `LoadSpriteTables`: actually load the sprite tables.
#[expect(
    unsafe_code,
    reason = "the config this function made and the static's count"
)]
fn load_sprite_tables() {
    let (used_set, palette, _) = used_graphics_set();
    let filename = |index: usize| used_set.files[index].filename.as_slice();
    let needs_palette_remap = PaletteType::PAL_DOS != palette;

    load_grf_file(
        filename(GraphicsFileType::GFT_BASE.index()),
        0,
        needs_palette_remap,
    );

    // The second basic file always starts at the given location and does
    // contain a different amount of sprites depending on the "type"; DOS
    // has a few sprites less. However, we do not care about those missing
    // sprites as they are not shown anyway (logos in intro game).
    load_grf_file(
        filename(GraphicsFileType::GFT_LOGOS.index()),
        4793,
        needs_palette_remap,
    );

    // Load additional sprites for climates other than temperate.
    // This overwrites some of the temperate sprites, such as foundations
    // and the ground sprites.
    let landscape = settings_game().game_creation.landscape.get();
    if landscape != LandscapeType::Temperate {
        let climate = usize::from(landscape.to_underlying()) - 1;
        load_grf_file_indexed(
            filename(GraphicsFileType::GFT_ARCTIC.index() + climate),
            LANDSCAPE_SPRITEINDEXES[climate],
            needs_palette_remap,
        );
    }

    // Initialize the unicode to sprite mapping table
    initialize_unicode_glyph_map();

    // Load the base and extra NewGRF with OTTD required graphics as first NewGRF.
    // However, we do not want it to show up in the list of used NewGRFs,
    // so we have to manually add it, and then remove it later.

    let default_extra = get_default_extra_grf_config();
    let baseset_extra = get_baseset_extra_grf_config();
    // SAFETY: The config is live; the borrow ends with the copy.
    let default_filename = unsafe { &(*default_extra).filename }.to_vec();

    insert_grf_config(grfconfig(), 0, default_extra);
    insert_grf_config(grfconfig(), 1, baseset_extra);

    crate::newgrf_loading::load_new_grf(grf_services(), SPR_NEWGRFS_BASE, 2);

    let total_extra_graphics = SPR_NEWGRFS_BASE - SPR_OPENTTD_BASE;
    debug!(sprite, 4, "Checking sprites from fallback grf");
    let mut missing =
        get_sprite_count_for_file(&default_filename, SPR_OPENTTD_BASE..SPR_NEWGRFS_BASE);
    debug!(
        sprite,
        1,
        "{total_extra_graphics} extra sprites, {} from baseset, {missing} from fallback",
        total_extra_graphics.wrapping_sub(missing)
    );

    // The original baseset extra graphics intentionally make use of the fallback graphics.
    // Let's say everything which provides less than 500 sprites misses the rest intentionally.
    if 500 + missing > total_extra_graphics {
        missing = 0;
    }
    // SAFETY: The module's contract; one store.
    unsafe { *MISSING_EXTRA_GRAPHICS.get() = missing };

    // Remove the default and baseset extra graphics from the config.
    erase_grf_configs(grfconfig(), 0, 2);
}

/// The current blitter, which startup selects before any graphics are loaded.
fn current_blitter() -> BlitterKind {
    get_current_blitter().expect("startup selects a blitter before it loads graphics")
}

/// Clear caches that might have sprites for another blitter.
fn clear_caches() {
    clear_font_caches(FontSizes::ALL);
    gfx_clear_sprite_cache();
    (services().reinit_all_windows)(0);
}

/// `RealChangeBlitter`.
fn real_change_blitter(repl_blitter: &[u8]) {
    let s = services();
    let cur_blitter = current_blitter().name();
    if cur_blitter.as_bytes() == repl_blitter {
        return;
    }

    debug!(
        driver,
        1,
        "Switching blitter from '{cur_blitter}' to '{}'... ",
        Bytes(repl_blitter)
    );
    if (s.select_blitter)(ByteSpan::of(repl_blitter)) == 0 {
        not_reached();
    }
    debug!(
        driver,
        1,
        "Successfully switched to {}.",
        Bytes(repl_blitter)
    );

    if (s.after_blitter_change)() == 0 {
        // Failed to switch blitter, let's hope we can return to the old one.
        if (s.select_blitter)(ByteSpan::of(cur_blitter.as_bytes())) == 0
            || (s.after_blitter_change)() == 0
        {
            user_error(
                b"Failed to reinitialize video driver. Specify a fixed blitter in the config",
            );
        }
    }

    (s.clear_system_sprites)();
    clear_caches();
}

/// A blitter that may replace the current one.
struct ReplacementBlitter {
    name: &'static str,
    /// 0: no support, 1: do support, 2: both
    animation: u8,
    /// `min_base_depth` to `max_base_depth`.
    base_depth: std::ops::RangeInclusive<u8>,
    /// `min_grf_depth` to `max_grf_depth`.
    grf_depth: std::ops::RangeInclusive<u8>,
    /// Whether only a build `WITH_SSE` has it.
    sse: bool,
}

/// An entry of [`REPLACEMENT_BLITTERS`].
const fn replacement(
    name: &'static str,
    animation: u8,
    base_depth: std::ops::RangeInclusive<u8>,
    grf_depth: std::ops::RangeInclusive<u8>,
    sse: bool,
) -> ReplacementBlitter {
    ReplacementBlitter {
        name,
        animation,
        base_depth,
        grf_depth,
        sse,
    }
}

/// `replacement_blitters`, the best first.
const REPLACEMENT_BLITTERS: [ReplacementBlitter; 9] = [
    replacement("8bpp-optimized", 2, 8..=8, 8..=8, false),
    replacement("40bpp-anim", 2, 8..=32, 8..=32, false),
    replacement("32bpp-sse4", 0, 32..=32, 8..=32, true),
    replacement("32bpp-ssse3", 0, 32..=32, 8..=32, true),
    replacement("32bpp-sse2", 0, 32..=32, 8..=32, true),
    replacement("32bpp-sse4-anim", 1, 32..=32, 8..=32, true),
    replacement("32bpp-optimized", 0, 8..=32, 8..=32, false),
    replacement("32bpp-sse2-anim", 1, 8..=32, 8..=32, true),
    replacement("32bpp-anim", 1, 8..=32, 8..=32, false),
];

/// The depth required by some `NewGRF` of the current configuration, or by the fonts.
#[expect(unsafe_code, reason = "the current configs")]
fn get_depth_wanted_by_grf() -> u8 {
    let mut depth_wanted_by_grf = if support8bpp() == Support8bpp::S8BPP_NONE {
        32
    } else {
        8
    };
    for index in 0..list_len(grfconfig()) {
        // SAFETY: The list holds live configs; the borrow makes no call.
        let c = unsafe { &*list_at(grfconfig(), index) };
        if c.status == GRFStatus::GCS_DISABLED
            || c.status == GRFStatus::GCS_NOT_FOUND
            || c.flags.test(GRFConfigFlag::InitOnly)
        {
            continue;
        }
        if c.palette & GRFPalette::GRFP_BLT_32BPP.to_underlying() != 0 {
            depth_wanted_by_grf = 32;
        }
    }
    // We need a 32bpp blitter for font anti-alias.
    if get_font_aa_state() {
        depth_wanted_by_grf = 32;
    }
    depth_wanted_by_grf
}

/// `SwitchNewGRFBlitter`: check blitter needed by `NewGRF` config and switch if needed. Returns
/// false when nothing changed, true otherwise.
#[expect(unsafe_code, reason = "one load of the native flag")]
fn switch_new_grf_blitter() -> bool {
    // Never switch if the blitter was specified by the user.
    // SAFETY: The table names the process-wide flag.
    if !unsafe { services().blitter_autodetected.read() } {
        return false;
    }

    // Null driver => dedicated server => do nothing.
    if blitter_of(current_blitter()).screen_depth() == 0 {
        return false;
    }

    // Get preferred depth.
    //  - depth_wanted_by_base: Depth required by the baseset, i.e. the majority of the sprites.
    //  - depth_wanted_by_grf:  Depth required by some NewGRF.
    // Both can force using a 32bpp blitter. depth_wanted_by_base is used to select
    // between multiple 32bpp blitters, which perform differently with 8bpp sprites.
    let (_, _, blitter) = used_graphics_set();
    let depth_wanted_by_base = if blitter == BlitterType::BLT_32BPP {
        32
    } else {
        8
    };
    let depth_wanted_by_grf = get_depth_wanted_by_grf();

    let animation_wanted = crate::bitmath_func::has_bit(
        (grf_services().display_opt)(),
        DisplayOptions::DO_FULL_ANIMATION.to_underlying(),
    );
    let cur_blitter = current_blitter().name();
    let blitters = crate::blitter::services();

    // Search the best blitter.
    for replacement_blitter in &REPLACEMENT_BLITTERS {
        if replacement_blitter.sse && !blitters.with_sse {
            continue;
        }
        if animation_wanted && replacement_blitter.animation == 0 {
            continue;
        }
        if !animation_wanted && replacement_blitter.animation == 1 {
            continue;
        }

        if !replacement_blitter
            .base_depth
            .contains(&depth_wanted_by_base)
        {
            continue;
        }
        if !replacement_blitter.grf_depth.contains(&depth_wanted_by_grf) {
            continue;
        }

        if replacement_blitter.name == cur_blitter {
            return false;
        }
        let name = replacement_blitter.name.as_bytes();
        if get_blitter_factory(blitters, name).is_none() {
            continue;
        }

        // Inform the video driver we want to switch blitter as soon as possible.
        (services().queue_real_change_blitter)(ByteSpan::of(name));
        break;
    }

    true
}

/// `CheckBlitter`: check whether we still use the right blitter, or use another (better) one.
fn check_blitter() {
    if !switch_new_grf_blitter() {
        return;
    }

    clear_caches();
}

/// `GfxLoadSprites`: initialise and load all the sprites.
pub(crate) fn gfx_load_sprites() {
    let s = services();
    debug!(
        sprite,
        2,
        "Loading sprite set {}",
        settings_game()
            .game_creation
            .landscape
            .get()
            .to_underlying()
    );

    switch_new_grf_blitter();
    (s.clear_system_sprites)();
    clear_font_caches(FontSizes::ALL);
    gfx_init_sprite_mem();
    load_sprite_tables();
    gfx_init_palettes();

    update_cursor_size();
}

/// Bind the native table.
///
/// # Safety
/// `services` and what it points at live for the process.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub unsafe extern "C" fn openttd_rust_gfxinit_bind(services: *const Services) {
    SERVICES.exchange(services);
}

/// `CheckBlitter`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_check_blitter() {
    check_blitter();
}

/// `RealChangeBlitter`, from the video driver's queue.
///
/// # Safety
/// `repl_blitter` views live bytes.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live bytes")]
pub unsafe extern "C" fn openttd_rust_real_change_blitter(repl_blitter: ByteSpan) {
    // SAFETY: This function's contract.
    real_change_blitter(unsafe { repl_blitter.bytes() });
}

#[cfg(test)]
pub(crate) mod testing;
#[cfg(test)]
mod tests;
