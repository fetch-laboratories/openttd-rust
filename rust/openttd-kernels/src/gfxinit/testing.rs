/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The native table of [`super`] for the tests of the base sets, the graphics and the `NewGRF`
//! scan: it records its calls, and every call no test expects is unreachable.

use super::{ServiceSlot, Services};
use crate::blitter::{BlitterKind, openttd_rust_blitter_bind};
use crate::gfx_type::{FontSize, font_size_to_name};
use crate::services::ByteSpan;
use crate::settings_type::settings_client;
use crate::test_kit::{leak, observe_infos};
use crate::test_tables::noop0;
use crate::window_func::testing::Effect;
use std::sync::Mutex;

/// The calls so far, each as its name and argument.
static CALLS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Record a call.
pub(crate) fn record(call: impl Into<String>) {
    CALLS.lock().unwrap().push(call.into());
}

/// The calls since the last `take`.
pub(crate) fn take() -> Vec<String> {
    std::mem::take(&mut CALLS.lock().unwrap())
}

/// The text of a span that is live for the call.
#[expect(unsafe_code, reason = "the caller's live span")]
pub(crate) fn text(span: ByteSpan) -> String {
    // SAFETY: Each entry's caller passes live bytes.
    String::from_utf8(unsafe { span.bytes() }.to_vec()).unwrap()
}

/// Declare entries that record their own name.
macro_rules! recorded {
    ($($name:ident),+) => {
        $(extern "C" fn $name() {
            record(stringify!($name));
        })+
    };
}
recorded!(clear_system_sprites, network_after_newgrf_scan);
/// Record each call of `ReInitAllWindows`, whose body does its work.
fn window_call(effect: &Effect) {
    if let Effect::ReInitAllWindows(zoom_changed) = effect {
        record(format!("reinit_all_windows {}", u8::from(*zoom_changed)));
    }
}

extern "C" fn queue_real_change_blitter(name: ByteSpan) {
    record(format!("queue {}", text(name)));
}
/// Record each reset of the text layout.
pub(crate) fn record_layout_resets() {
    crate::gfx_layout::testing::observe_resets(|fs: FontSize| {
        record(format!("reset layout {}", font_size_to_name(fs)));
    });
}

static GRF: ServiceSlot<crate::newgrf_loading::Services> = ServiceSlot::null();
#[expect(unsafe_code, reason = "the installed table")]
extern "C" fn grf() -> *const crate::newgrf_loading::Services {
    // SAFETY: `install` leaks the table.
    unsafe { GRF.table() }
}

/// The table with the recording entries.
pub(crate) fn table() -> Services {
    Services {
        clear_system_sprites,
        network_after_newgrf_scan,
        queue_real_change_blitter,
        undraw_chat_message: noop0,
        ..Services::TEST_TABLE
    }
}

/// Bind `services` for the test's process, over a loader's table that `edit` completes and a
/// shared table with `shared`'s entries. The default palette is the Windows one.
pub(crate) fn install(
    services: &Services,
    shared: &crate::services::Services,
    edit: impl FnOnce(&mut crate::newgrf_loading::Services),
) {
    crate::window_func::testing::bind();
    crate::window_func::testing::observe(Some(window_call));
    settings_client().gui.newgrf_default_palette.set(1);
    let shared = leak(*shared);
    let mut engine = crate::engine_loading::Services::TEST_TABLE;
    engine.shared = shared;
    let mut table = crate::newgrf_loading::table_with_engine(leak(engine));
    edit(&mut table);
    GRF.exchange(leak(table));
    observe_infos(|message| {
        record(format!("info {}", String::from_utf8_lossy(message)));
    });
    super::SERVICES.exchange(leak(Services { grf, ..*services }));
}

/// [`install`] of the recording table alone.
pub(crate) fn install_default() {
    install(&table(), &crate::test_tables::SHARED, |_| {});
}

extern "C" fn has_anim_buffer() -> u8 {
    1
}
/// Make the blitter the current one.
#[expect(unsafe_code, reason = "the registry's export over a live name")]
pub(crate) fn select(name: &str) {
    // SAFETY: The name lives for the call.
    let kind =
        unsafe { crate::blitter::openttd_rust_blitter_select(ByteSpan::of(name.as_bytes())) };
    assert_ne!(kind, BlitterKind::INVALID, "{name}");
}

/// Bind a build of the blitters with or without the optional ones.
#[expect(unsafe_code, reason = "binds a leaked table")]
pub(crate) fn bind_blitters(with_opengl: bool, with_sse: bool) {
    let services = leak(crate::blitter::Services {
        has_anim_buffer,
        with_opengl,
        with_sse,
        ..crate::blitter::Services::TEST_TABLE
    });
    // SAFETY: The table is leaked.
    unsafe { openttd_rust_blitter_bind(services) };
}
