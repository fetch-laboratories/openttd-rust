/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Rescanning retires stale `_all_grfs` pointers before the scan frees them while preserving the
//! numeric `avail_pos` through `GOID_NEWGRF_RESCANNED`'s `update_scroll_bars` call.
//!
//! No scenario can trigger `avail_sel != nullptr` across a rescan against `OpenTTD` 15.3 without
//! hitting the original's heap-address reuse UB in `BuildAvailables` (`find_index` matching a
//! freed pointer on glibc and leaving `WID_NS_ADD` enabled after `OnNewGRFsScanned`).

use super::{EDITBOX_MAX_SIZE, NewGRFWindow, OwnedGRFConfigList, before_newgrf_scan};
use crate::newgrf_gui::GrfConfigRef;
use openttd_kernels::gfx_type::{Colours, WindowKeyCodes};
use openttd_kernels::gui_api::{
    EventState, GUIList, NWidgetPart, QueryString, RustWindowDesc, StringFilter, WidgetType,
    WindowCell, WindowClass, WindowDefaultFlags, WindowHandler, WindowNumber, WindowNumberEnum,
    WindowPosition, install_missing_sprite, install_windows, new_window,
};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, nwidget_id, set_minimal_size,
};
use openttd_kernels::widgets::{
    WID_NS_AVAIL_LIST, WID_NS_FILE_LIST, WID_NS_SCROLL2BAR, WID_NS_SCROLLBAR,
};
use std::cell::Cell;

/// Minimal widget tree carrying the two lists and scrollbars that `on_resize` and
/// `update_scroll_bars` touch.
const PARTS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
    nwidget_id(
        WidgetType::WWT_PANEL,
        Colours::COLOUR_MAUVE,
        WID_NS_FILE_LIST,
    ),
    set_minimal_size(60, 60),
    nwidget_id(
        WidgetType::NWID_VSCROLLBAR,
        Colours::COLOUR_MAUVE,
        WID_NS_SCROLLBAR,
    ),
    set_minimal_size(12, 60),
    nwidget_id(
        WidgetType::WWT_PANEL,
        Colours::COLOUR_MAUVE,
        WID_NS_AVAIL_LIST,
    ),
    set_minimal_size(60, 60),
    nwidget_id(
        WidgetType::NWID_VSCROLLBAR,
        Colours::COLOUR_MAUVE,
        WID_NS_SCROLL2BAR,
    ),
    set_minimal_size(12, 60),
    end_container(),
];

static DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_CENTER,
    "",
    (0, 0),
    WindowClass::WC_GAME_OPTIONS,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    PARTS,
);

/// `before_newgrf_scan` retires `avail_sel` and `avails` before `_all_grfs` is freed while keeping
/// the numeric `avail_pos`, `handle_rescanned` scrolls `vscroll2` back from the wheel position to
/// `avail_pos`, and `on_newgrfs_scanned` then clears `avail_pos` to `-1`.
#[test]
fn rescan_retires_available_pointers_before_free_and_restores_viewport_position() {
    install_windows(320, 200);
    install_missing_sprite();

    // Non-null sentinel pointer (never dereferenced, proving pre-scan retirement does not read
    // through stale `_all_grfs` pointers).
    let avail_ref = GrfConfigRef::new(std::ptr::dangling_mut()).expect("dangling_mut is non-null");

    let number = WindowNumber::from(WindowNumberEnum::WN_GAME_OPTIONS_NEWGRF_STATE);
    let w = new_window(
        &DESC,
        |_| NewGRFWindow {
            avails: WindowCell::new(GUIList::new()),
            filter_enabled: Cell::new(false),
            avail_sel: Cell::new(Some(avail_ref)),
            avail_pos: Cell::new(2),
            string_filter: WindowCell::new(StringFilter::new(None, true)),
            filter_editbox: QueryString::new(EDITBOX_MAX_SIZE, usize::from(u16::MAX)),
            grf_presets: WindowCell::new(Vec::new()),
            actives: WindowCell::new(OwnedGRFConfigList::new()),
            active_sel: Cell::new(None),
            orig_list: std::ptr::null_mut(),
            editable: true,
            show_params: true,
            execute: false,
            preset: Cell::new(-1),
            active_over: Cell::new(-1),
            modified: Cell::new(false),
        },
        |this, w| {
            this.avails.with_mut(|avails| avails.push(avail_ref));
            w.init_nested(number);
        },
    );

    // Viewport shows 5 rows of a 30-row list, wheeled away from selected row 2 to row 18.
    let vscroll2 = w.scrollbar(WID_NS_SCROLL2BAR);
    vscroll2.set_count(30);
    vscroll2.set_capacity(5);
    let _ = vscroll2.set_position(18);
    assert_eq!(vscroll2.pos(), 18);

    // Before `ClearGRFConfigList(_all_grfs)` runs, stale pointers are retired while `avail_pos`
    // stays numeric.
    before_newgrf_scan();
    w.with_state(|this: &NewGRFWindow| {
        assert_eq!(this.avail_sel.get(), None);
        assert!(this.avails.with(|a| a.is_empty() && a.need_rebuild()));
        assert_eq!(this.avail_pos.get(), 2);
    });

    // Mid-scan keyboard navigation while `avails` is cleared and `vscroll2` still reports the
    // pre-scan count must neither panic nor disturb the saved `avail_pos`.
    let mid_scan_key = w.with_state(|this: &NewGRFWindow| {
        this.on_key_press(w, 0, WindowKeyCodes::WKC_DOWN.to_underlying())
    });
    assert_eq!(mid_scan_key, Some(EventState::ES_HANDLED));
    w.with_state(|this: &NewGRFWindow| {
        assert_eq!(this.avail_sel.get(), None);
        assert_eq!(this.avail_pos.get(), 2);
    });

    // `GOID_NEWGRF_RESCANNED` calls `update_scroll_bars`, scrolling `vscroll2` back to row 2, and
    // clears `avail_pos` immediately afterward so callbackless scans do not leave a stale index.
    w.with_state(|this: &NewGRFWindow| this.handle_rescanned(w));
    assert_eq!(w.scrollbar(WID_NS_SCROLL2BAR).pos(), 2);
    w.with_state(|this: &NewGRFWindow| {
        assert_eq!(this.avail_sel.get(), None);
        assert_eq!(this.avail_pos.get(), -1);
    });

    // Without calling `on_newgrfs_scanned` (console `rescan_newgrf` / content download), filtering
    // the available list to zero rows and pressing Down must not index the empty list.
    w.scrollbar(WID_NS_SCROLL2BAR).set_count(0);
    let state = w.with_state(|this: &NewGRFWindow| {
        this.on_key_press(w, 0, WindowKeyCodes::WKC_DOWN.to_underlying())
    });
    assert_eq!(state, Some(EventState::ES_HANDLED));
    w.with_state(|this: &NewGRFWindow| {
        assert_eq!(this.avail_pos.get(), -1);
    });

    // The window's scan callback leaves both selection fields cleared.
    w.with_state(|this: &NewGRFWindow| this.on_newgrfs_scanned(w));
    w.with_state(|this: &NewGRFWindow| {
        assert_eq!(this.avail_sel.get(), None);
        assert_eq!(this.avail_pos.get(), -1);
    });
}
