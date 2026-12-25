/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The native table of [`super`] for the tests of the base sets, the graphics and the `NewGRF`
//! scan: it records its calls, and every call no test expects is unreachable.

use super::{ServiceSlot, Services};
use crate::services::ByteSpan;
use crate::settings_type::SettingAddresses;
use crate::test_kit::leak;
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
recorded!(
    clear_font_caches,
    clear_sprite_cache,
    clear_system_sprites,
    network_after_newgrf_scan,
    reinit_all_windows
);

extern "C" fn queue_real_change_blitter(name: ByteSpan) {
    record(format!("queue {}", text(name)));
}
extern "C" fn show_info(message: ByteSpan) {
    record(format!("info {}", text(message)));
}
extern "C" fn no_font_aa() -> u8 {
    0
}
/// The answer of an operating system without a comparison of its own.
extern "C" fn os_string_compare(_: ByteSpan, _: ByteSpan) -> i32 {
    0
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
        clear_font_caches,
        clear_sprite_cache,
        clear_system_sprites,
        font_aa_state: no_font_aa,
        network_after_newgrf_scan,
        queue_real_change_blitter,
        reinit_all_windows,
        show_info,
        ..Services::TEST_TABLE
    }
}

/// `DEFAULT_PALETTE`: `_settings_client.gui.newgrf_default_palette`.
static DEFAULT_PALETTE: u8 = 1;

/// Bind `services` for the test's process, over a loader's table that `edit` completes and a
/// shared table with `shared`'s entries and `settings`.
#[expect(unsafe_code, reason = "binds a leaked table")]
pub(crate) fn install(
    services: &Services,
    shared: &crate::services::Services,
    settings: &SettingAddresses,
    edit: impl FnOnce(&mut crate::newgrf_loading::Services),
) {
    let settings = leak(SettingAddresses {
        newgrf_default_palette: &raw const DEFAULT_PALETTE,
        ..*settings
    });
    let shared = leak(crate::services::Services {
        settings,
        ..*shared
    });
    let mut engine = crate::engine_loading::Services::TEST_TABLE;
    engine.shared = shared;
    let mut table = crate::newgrf_loading::table_with_engine(leak(engine));
    edit(&mut table);
    GRF.exchange(leak(table));
    // SAFETY: The table is leaked.
    unsafe {
        crate::string_func::openttd_rust_string_bind(leak(crate::string_func::Services {
            os_string_compare,
            ..crate::string_func::Services::TEST_TABLE
        }));
    }
    super::SERVICES.exchange(leak(Services { grf, ..*services }));
}

/// [`install`] of the recording table alone.
pub(crate) fn install_default() {
    install(
        &table(),
        &crate::test_tables::SHARED,
        &SettingAddresses::NULL,
        |_| {},
    );
}
