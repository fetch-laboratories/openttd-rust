/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The choice and the change of the blitter, which needs a video driver no scenario has. The
//! expected blitters are those of the original's table in `SwitchNewGRFBlitter`.

use super::testing::{install, record, record_layout_resets, select, table, take};
use super::*;
use crate::gfx_type::SpriteType;
use crate::spritecache::testing::{is_loaded, set_sprite};
use crate::window::installed::{NO_WINDOWS, install as install_windows};
use std::sync::atomic::{AtomicU32, Ordering};

/// How many of the next calls of `AfterBlitterChange` fail.
static REFUSALS: AtomicU32 = AtomicU32::new(0);

/// A plain build with no optional blitters.
const PLAIN: BuildFeatures = BuildFeatures {
    with_dedicated: false,
    with_opengl: false,
    with_sse: false,
};

/// A test video driver that exposes an animation buffer and records `AfterBlitterChange`.
struct TestBlitterDriver;
impl crate::video_driver::VideoDriver for TestBlitterDriver {
    fn start(&self, _parm: &[&[u8]]) -> Result<(), std::borrow::Cow<'static, [u8]>> {
        Ok(())
    }
    fn stop(&self) {}
    fn make_dirty(&self, _left: i32, _top: i32, _width: i32, _height: i32) {}
    fn main_loop(&self, _session: &crate::session::Session<'_>) -> crate::session::Outcome {
        Ok(())
    }
    fn change_resolution(&self, _w: i32, _h: i32) -> bool {
        false
    }
    fn toggle_fullscreen(&self, _fullscreen: bool) -> bool {
        false
    }
    fn get_name(&self) -> &'static str {
        "test-blitter"
    }
    fn has_anim_buffer(&self) -> bool {
        true
    }
    fn after_blitter_change(&self) -> bool {
        record(format!("after {}", current_blitter().name()));
        let refusals = REFUSALS.load(Ordering::Relaxed);
        REFUSALS.store(refusals.saturating_sub(1), Ordering::Relaxed);
        refusals == 0
    }
}

fn install_tables() {
    static DRIVER: TestBlitterDriver = TestBlitterDriver;
    record_layout_resets();
    crate::driver::set_blitter_autodetected(true);
    crate::driver::testing::set_video_driver(&DRIVER);
    install(&table(), &crate::test_tables::SHARED, |_| {});
}

/// What a case of the choice sets: the depth of the base set, 8bpp support, the full animation,
/// and what the build has.
#[derive(Clone, Copy)]
struct Case {
    base: BlitterType,
    support8bpp: Support8bpp,
    animation: bool,
    opengl: bool,
    sse: bool,
}

/// Whether `SwitchNewGRFBlitter` changes something from `current`, and the blitter it queues.
fn switch(case: Case, current: &str) -> (bool, Vec<String>) {
    let build = BuildFeatures {
        with_dedicated: false,
        with_opengl: case.opengl,
        with_sse: case.sse,
    };
    assert!(
        select_blitter_with(build, current.as_bytes()).is_some(),
        "{current}"
    );
    crate::gfx_func::screen::set_support8bpp(case.support8bpp);
    crate::transparency::set_display_opt(
        u8::from(case.animation) << DisplayOptions::DO_FULL_ANIMATION.to_underlying(),
    );
    let mut set = GraphicsSet::new();
    set.blitter = case.base;
    GraphicsSet::media().use_new_set(set);
    take();
    let switched = switch_new_grf_blitter_with(build, |name| {
        record(format!("queue {}", String::from_utf8_lossy(name)));
    });
    (switched, take())
}

const BASE8: Case = Case {
    base: BlitterType::BLT_8BPP,
    support8bpp: Support8bpp::S8BPP_HARDWARE,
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
        support8bpp: Support8bpp::S8BPP_NONE,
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

    crate::fontcache::testing::set_global_aa();
    assert_eq!(switch(BASE8, "32bpp-simple").1, ["queue 32bpp-optimized"]);
}

#[test]
fn a_chosen_or_null_blitter_stays() {
    install_tables();
    assert_eq!(switch(BASE8, "null"), (false, vec![]));
    crate::driver::set_blitter_autodetected(false);
    assert_eq!(switch(BASE8, "32bpp-simple"), (false, vec![]));
}

/// The caches a change of the blitter clears, in the original's order.
const CLEARED: [&str; 5] = [
    "reset layout medium",
    "reset layout small",
    "reset layout large",
    "reset layout mono",
    "reinit_all_windows 0",
];

#[test]
fn a_change_the_driver_refuses_returns_to_the_old_blitter() {
    install_tables();
    // The new blitter has the interface measured again.
    install_windows(&NO_WINDOWS);
    select("8bpp-simple");
    take();

    real_change_blitter_with(PLAIN, b"8bpp-simple");
    assert_eq!(take(), [""; 0]);

    set_sprite(1, SpriteType::Normal, 1, &[0; 8]);
    real_change_blitter_with(PLAIN, b"32bpp-anim");
    assert!(!is_loaded(1));
    assert_eq!(take(), [&["after 32bpp-anim"], &CLEARED[..]].concat());

    REFUSALS.store(1, Ordering::Relaxed);
    real_change_blitter_with(PLAIN, b"8bpp-optimized");
    let calls = ["after 8bpp-optimized", "after 32bpp-anim"];
    assert_eq!(take(), [&calls, &CLEARED[..]].concat());
    assert_eq!(current_blitter(), BlitterKind::BPP32_ANIM);
}

#[test]
fn a_driver_that_refuses_both_blitters_ends_the_game() {
    crate::services_assert::isolate_test!(
        isolate_test_ends,
        1,
        "Error: Failed to reinitialize video driver. Specify a fixed blitter in the config",
    );
    install_tables();
    select("8bpp-simple");
    REFUSALS.store(2, Ordering::Relaxed);
    real_change_blitter_with(PLAIN, b"32bpp-anim");
    unreachable!("the error ends the process");
}
