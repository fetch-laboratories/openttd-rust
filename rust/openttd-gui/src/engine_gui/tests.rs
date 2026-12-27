/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! In which scope an offer that ended closes its window, which no scenario shows: both calls come
//! before the next frame.

use super::EnginePreviewWindow;
use openttd_kernels::gfx_type::Colours;
use openttd_kernels::gui_api::{
    NWidgetPart, RustWindowDesc, Train, WidgetType, WindowClass, WindowDefaultFlags, WindowNumber,
    WindowPosition, find_window_by_id, install_trains, install_windows, new_window,
};
use openttd_kernels::widget::part_functions::{end_container, nwidget_id, set_minimal_size};
use std::cell::Cell;

/// A panel in place of what the window draws, which needs a language and sprites.
const PARTS: &[NWidgetPart] = &[
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_LIGHT_BLUE, 100),
    set_minimal_size(100, 12),
    end_container(),
];
static DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_CENTER,
    "",
    (0, 0),
    WindowClass::WC_ENGINE_PREVIEW,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    PARTS,
);

/// `EnginePreviewWindow::OnInvalidateData`, for an engine that is no longer offered to the local
/// company: the command that accepts the offer comes from a click on the window, so its own call
/// leaves the window open, and the one that it schedules closes it.
#[test]
fn an_ended_offer_closes_in_gui_scope_alone() {
    install_trains(&[Train {
        power: 0,
        running_cost: 0,
    }]);
    install_windows(320, 200);
    let number = WindowNumber::from_base(0);
    let w = new_window(
        &DESC,
        |_| EnginePreviewWindow {
            vehicle_space: Cell::new(0),
        },
        |_, w| w.init_nested(number),
    );
    let is_open = || find_window_by_id(WindowClass::WC_ENGINE_PREVIEW, number).is_some();
    assert!(is_open());
    w.invalidate_data(0, false);
    assert!(is_open());
    w.invalidate_data(0, true);
    assert!(!is_open());
}
