/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The choice and the change of the blitter, which needs a video driver no scenario has. The
//! expected blitters are those of the original's table in `SwitchNewGRFBlitter`.

use super::testing::{install, record, table, take, text};
use super::*;
use crate::blitter::openttd_rust_blitter_bind;
use crate::gfx_type::{Colour, Palette};
use crate::settings_type::SettingAddresses;
use crate::test_kit::leak;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};

static AUTODETECTED: AtomicBool = AtomicBool::new(true);
static SUPPORT8BPP: AtomicU8 = AtomicU8::new(0);
static FONT_AA: AtomicU8 = AtomicU8::new(0);
static DISPLAY_OPT: AtomicU8 = AtomicU8::new(0);
/// How many of the next calls of `AfterBlitterChange` fail.
static REFUSALS: AtomicU32 = AtomicU32::new(0);

extern "C" fn display_opt() -> u8 {
    DISPLAY_OPT.load(Ordering::Relaxed)
}
extern "C" fn font_aa_state() -> u8 {
    FONT_AA.load(Ordering::Relaxed)
}
extern "C" fn has_anim_buffer() -> u8 {
    1
}
/// `BlitterFactory::SelectBlitter`, whose choice the registry keeps.
extern "C" fn select_blitter(name: ByteSpan) -> u8 {
    record(format!("select {}", text(name)));
    select(&text(name));
    1
}
extern "C" fn after_blitter_change() -> u8 {
    record("after");
    let refusals = REFUSALS.load(Ordering::Relaxed);
    REFUSALS.store(refusals.saturating_sub(1), Ordering::Relaxed);
    u8::from(refusals == 0)
}
extern "C" fn user_error(message: *const u8, size: usize) {
    eprintln!(
        "{}",
        text(ByteSpan {
            data: message,
            size
        })
    );
    std::process::exit(3);
}

/// Make the blitter the current one.
#[expect(unsafe_code, reason = "the registry's export over a live name")]
fn select(name: &str) {
    // SAFETY: The name lives for the call.
    let kind =
        unsafe { crate::blitter::openttd_rust_blitter_select(ByteSpan::of(name.as_bytes())) };
    assert_ne!(kind, BlitterKind::INVALID, "{name}");
}

/// Bind a build of the blitters with or without the optional ones.
#[expect(unsafe_code, reason = "binds a leaked table")]
fn bind_blitters(with_opengl: bool, with_sse: bool) {
    // The animated blitters copy the current palette when they are made.
    let cur_palette = leak(Palette {
        palette: [Colour::default(); 256],
        first_dirty: 0,
        count_dirty: 0,
    });
    let services = leak(crate::blitter::Services {
        cur_palette,
        has_anim_buffer,
        with_opengl,
        with_sse,
        ..crate::blitter::Services::TEST_TABLE
    });
    // SAFETY: The table is leaked.
    unsafe { openttd_rust_blitter_bind(services) };
}

fn install_tables() {
    install(
        &Services {
            after_blitter_change,
            blitter_autodetected: AUTODETECTED.as_ptr(),
            font_aa_state,
            select_blitter,
            support8bpp: SUPPORT8BPP.as_ptr().cast(),
            ..table()
        },
        &crate::test_tables::SHARED,
        &SettingAddresses::NULL,
        |grf| {
            grf.display_opt = display_opt;
            grf.user_error = user_error;
        },
    );
}

/// What a case of the choice sets: the depth of the base set, 8bpp support, the full animation,
/// and what the build has.
#[derive(Clone, Copy)]
struct Case {
    base: BlitterType,
    support8bpp: u8,
    animation: bool,
    opengl: bool,
    sse: bool,
}

/// Whether `SwitchNewGRFBlitter` changes something from `current`, and the blitter it queues.
fn switch(case: Case, current: &str) -> (bool, Vec<String>) {
    bind_blitters(case.opengl, case.sse);
    select(current);
    SUPPORT8BPP.store(case.support8bpp, Ordering::Relaxed);
    DISPLAY_OPT.store(
        u8::from(case.animation) << DisplayOptions::DO_FULL_ANIMATION.to_underlying(),
        Ordering::Relaxed,
    );
    let mut set = GraphicsSet::new();
    set.blitter = case.base;
    GraphicsSet::media().use_new_set(set);
    take();
    (switch_new_grf_blitter(), take())
}

const BASE8: Case = Case {
    base: BlitterType::BLT_8BPP,
    support8bpp: 2,
    animation: false,
    opengl: false,
    sse: false,
};

/// Whether the computer runs every SSE blitter.
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
fn has_sse4_1() -> bool {
    std::arch::is_x86_feature_detected!("sse4.1")
}
#[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
fn has_sse4_1() -> bool {
    false
}

#[test]
fn the_blitter_follows_the_depth_the_animation_and_the_build() {
    install_tables();
    let base32 = Case {
        base: BlitterType::BLT_32BPP,
        ..BASE8
    };
    let animated = |case| Case {
        animation: true,
        ..case
    };
    let no8bpp = |case| Case {
        support8bpp: 0,
        ..case
    };
    let opengl = |case| Case {
        opengl: true,
        ..case
    };
    let sse = |case| Case { sse: true, ..case };
    let mut cases = vec![
        // 8bpp sprites with 8bpp support take the 8bpp blitter, with or without animation.
        (BASE8, "8bpp-optimized"),
        (animated(BASE8), "8bpp-optimized"),
        (opengl(BASE8), "8bpp-optimized"),
        // A NewGRF's or the system's depth forces a 32bpp blitter over 8bpp sprites.
        (no8bpp(BASE8), "32bpp-optimized"),
        (animated(no8bpp(BASE8)), "32bpp-anim"),
        (opengl(no8bpp(BASE8)), "40bpp-anim"),
        (animated(opengl(no8bpp(BASE8))), "40bpp-anim"),
        // So do 32bpp sprites, whatever the support.
        (base32, "32bpp-optimized"),
        (animated(base32), "32bpp-anim"),
        (opengl(base32), "40bpp-anim"),
    ];
    if has_sse4_1() {
        cases.extend([
            (sse(BASE8), "8bpp-optimized"),
            (sse(no8bpp(BASE8)), "32bpp-optimized"),
            (animated(sse(no8bpp(BASE8))), "32bpp-sse2-anim"),
            (sse(base32), "32bpp-sse4"),
            (animated(sse(base32)), "32bpp-sse4-anim"),
        ]);
    }
    for (index, (case, expected)) in cases.into_iter().enumerate() {
        let (switched, calls) = switch(case, "32bpp-simple");
        assert_eq!(
            (switched, calls),
            (true, vec![format!("queue {expected}")]),
            "{index}"
        );
        // The best blitter is left alone.
        assert_eq!(switch(case, expected), (false, vec![]), "{index}");
    }
}

/// A `NewGRF` that prefers 32bpp raises the depth unless it is disabled, missing or loaded for
/// its initialisation alone; so does the anti-aliasing of the fonts.
#[test]
fn grfs_and_fonts_raise_the_depth() {
    install_tables();
    let queued = |edit: fn(&mut GRFConfig)| {
        let mut config = GRFConfig::new(NativeVec::new());
        config.palette = GRFPalette::GRFP_BLT_32BPP.to_underlying();
        edit(&mut config);
        insert_grf_config(grfconfig(), 0, new_config(config));
        let calls = switch(BASE8, "32bpp-simple").1;
        erase_grf_configs(grfconfig(), 0, 1);
        calls
    };
    assert_eq!(queued(|_| {}), ["queue 32bpp-optimized"]);
    let ignored: [fn(&mut GRFConfig); 4] = [
        |c| c.palette = 0,
        |c| c.status = GRFStatus::GCS_DISABLED,
        |c| c.status = GRFStatus::GCS_NOT_FOUND,
        |c| c.flags.set(GRFConfigFlag::InitOnly),
    ];
    for edit in ignored {
        assert_eq!(queued(edit), ["queue 8bpp-optimized"]);
    }

    FONT_AA.store(1, Ordering::Relaxed);
    assert_eq!(switch(BASE8, "32bpp-simple").1, ["queue 32bpp-optimized"]);
}

#[test]
fn a_chosen_or_null_blitter_stays() {
    install_tables();
    assert_eq!(switch(BASE8, "null"), (false, vec![]));
    AUTODETECTED.store(false, Ordering::Relaxed);
    assert_eq!(switch(BASE8, "32bpp-simple"), (false, vec![]));
}

/// The caches a change of the blitter clears, in the original's order.
const CLEARED: [&str; 4] = [
    "clear_system_sprites",
    "clear_font_caches",
    "clear_sprite_cache",
    "reinit_all_windows",
];

#[test]
fn a_change_the_driver_refuses_returns_to_the_old_blitter() {
    install_tables();
    bind_blitters(false, false);
    select("8bpp-simple");
    take();

    real_change_blitter(b"8bpp-simple");
    assert_eq!(take(), [""; 0]);

    real_change_blitter(b"32bpp-anim");
    assert_eq!(
        take(),
        [&["select 32bpp-anim", "after"], &CLEARED[..]].concat()
    );

    REFUSALS.store(1, Ordering::Relaxed);
    real_change_blitter(b"8bpp-optimized");
    let calls = [
        "select 8bpp-optimized",
        "after",
        "select 32bpp-anim",
        "after",
    ];
    assert_eq!(take(), [&calls, &CLEARED[..]].concat());
    assert_eq!(current_blitter(), BlitterKind::BPP32_ANIM);
}

#[test]
fn a_driver_that_refuses_both_blitters_ends_the_game() {
    crate::services_assert::isolate_test!(
        isolate_test_ends,
        3,
        "Failed to reinitialize video driver. Specify a fixed blitter in the config",
    );
    install_tables();
    bind_blitters(false, false);
    select("8bpp-simple");
    REFUSALS.store(2, Ordering::Relaxed);
    real_change_blitter(b"32bpp-anim");
    unreachable!("the error ends the process");
}
