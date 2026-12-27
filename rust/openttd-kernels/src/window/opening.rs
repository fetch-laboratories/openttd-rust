/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Opening a window, making it anew, and the whole window system (`window.cpp`). The safety
//! contract is that of `window_gui.rs`.

use super::desc::{WindowDefaultFlag, WindowPosition};
use super::list::{bring_window_to_front, delete_closed_windows, is_empty, windows_from_back};
use super::placing::{by_step, relocate_all_windows, resize_window, rtl};
use super::rust_window::assert_none_borrowed;
use super::{
    FOCUSED_WINDOW, LAST_SCROLL_WINDOW, MOUSEOVER_LAST_W, edit_box_in_global_focus, focused_window,
    set_focused_window, store,
};
use crate::company_type::Owner;
use crate::game_state::GameState;
use crate::geometry_type::Dimension;
use crate::gfx_func::screen::{gui_scale, gui_zoom, mark_whole_screen_dirty, screen_size};
use crate::gfxinit;
use crate::math::clamp;
use crate::services_assert::native_assert;
use crate::settings_type::settings_client;
use crate::viewport::highlight::reset_tile_highlight;
use crate::widget::{invalidate_dimension_caches, make_window_nwidget_tree};
use crate::widget_type::stacked_zero_size_planes::SZSP_HORIZONTAL;
use crate::widget_type::{SizingType, WidgetType};
use crate::window_func::find_window_by_id;
#[cfg(test)]
use crate::window_func::testing::{Effect, note};
use crate::window_gui::{ResizeInfo, WindowFlag, WindowRef, setup_widget_dimensions};
use crate::window_openers::openers;
use crate::window_type::{WindowClass, WindowNumber};
use crate::zoom_type::ZoomLevel;

/// `_scrolling_viewport`: a viewport is being scrolled with the mouse. C++ reads and stores it.
#[expect(unsafe_code, reason = "exports the storage under its C++ name")]
#[unsafe(export_name = "_scrolling_viewport")]
static SCROLLING_VIEWPORT: GameState<bool> = GameState::new(false);
/// `_mouse_hovering`: the mouse is hovering over the same point. C++ reads and stores it.
#[expect(unsafe_code, reason = "exports the storage under its C++ name")]
#[unsafe(export_name = "_mouse_hovering")]
static MOUSE_HOVERING: GameState<bool> = GameState::new(false);

impl WindowRef {
    /// `CreateNestedTree`: perform the first part of the initialization of a nested widget tree.
    ///
    /// Construct a nested widget tree in `nested_root`, and fill the `widget_lookup` to provide
    /// quick access to the uninitialized widgets. This is mainly useful for setting very basic
    /// properties.
    pub(crate) fn create_nested_tree(self) {
        let (root, shade_select) = make_window_nwidget_tree(self.window_desc().parts());
        self.set_nested_root(root);
        self.set_shade_select(shade_select);
        root.fill_widget_lookup(self.widget_lookup());
    }

    /// `FinishInitNested`: perform the second part of the initialization of a nested widget tree.
    pub(crate) fn finish_init_nested(self, window_number: WindowNumber) {
        let Some(root) = self.root() else { return };
        root.adjust_padding_for_zoom();
        self.initialize_data(window_number);
        self.apply_defaults();
        self.place(window_number, true);
    }

    /// `InitNested`: perform complete initialization of the window with nested widgets, to allow
    /// use.
    pub(crate) fn init_nested(self, window_number: WindowNumber) {
        self.create_nested_tree();
        self.finish_init_nested(window_number);
    }

    /// Find the initial position of the window, and place it there.
    fn place(self, window_number: WindowNumber, allow_resize: bool) {
        let Some(root) = self.root() else { return };
        let smallest = || {
            (
                root.smallest_x().cast_signed(),
                root.smallest_y().cast_signed(),
            )
        };
        let (sm_width, sm_height) = smallest();
        let pt = self.on_initial_position(sm_width, sm_height, window_number);
        let (sm_width, sm_height) = smallest();
        self.initialize_position_size(pt, sm_width, sm_height);
        let desc = self.window_desc();
        self.find_window_placement_and_resize(
            desc.get_default_width().into(),
            desc.get_default_height().into(),
            allow_resize,
        );
    }

    /// Compute the smallest size of the window and give it that.
    fn assign_smallest_size(self) {
        let Some(root) = self.root() else { return };
        root.setup_smallest_size(self);
        root.assign_size_position(
            SizingType::ST_SMALLEST,
            0,
            0,
            root.smallest_x(),
            root.smallest_y(),
            rtl(),
        );
    }

    /// `ApplyDefaults`: read default values from the description's configuration and apply them to
    /// the window.
    fn apply_defaults(self) {
        let desc = self.window_desc();
        let has_stickybox = self
            .root()
            .and_then(|root| root.get_widget_of_type(WidgetType::WWT_STICKYBOX))
            .is_some();
        if !has_stickybox {
            // There is no stickybox; clear the preference in case someone tried to be funny
            desc.set_pref_sticky(false);
        } else if desc.pref_sticky() {
            self.set_flags(self.flags().set(WindowFlag::Sticky));
        }
    }

    /// `InitializeData`: initializes the data (except the position and initial size) of a new
    /// window, whose nested tree must be made.
    fn initialize_data(self, window_number: WindowNumber) {
        let Some(root) = self.root() else { return };
        // Set up window properties; some of them are needed to set up smallest size below
        let desc = self.window_desc();
        self.set_window_class(desc.cls());
        self.set_white_border();
        if desc.default_pos() == WindowPosition::WDP_CENTER {
            self.set_flags(self.flags().set(WindowFlag::Centred));
        }
        self.set_owner(Owner::INVALID_OWNER);
        self.set_nested_focus(None);
        self.set_window_number(window_number);

        self.on_init();
        // Initialize to smallest size.
        self.assign_smallest_size();

        // Further set up window properties; the position and the size are initialized later.
        self.set_resize(ResizeInfo {
            step_width: root.resize_x(),
            step_height: root.resize_y(),
        });

        // Give focus to the opened window unless a dropdown menu has focus or a text box of the
        // focused window has focus (so we don't interrupt typing) unless the new window has a text
        // box.
        let dropdown_active =
            focused_window().is_some_and(|w| w.window_class() == WindowClass::WC_DROPDOWN_MENU);
        let editbox_active = edit_box_in_global_focus()
            && root.get_widget_of_type(WidgetType::WWT_EDITBOX).is_none();
        if !dropdown_active && !editbox_active {
            set_focused_window(Some(self));
        }

        // Insert the window into the correct location in the z-ordering.
        bring_window_to_front(self, false);
    }

    /// `ReInit`: re-initialize a window, and optionally change its size.
    ///
    /// `rx` and `ry` are the horizontal and vertical resize of the window. If `reposition` is set,
    /// reposition the window to default location. For just resizing the window, use
    /// [`resize_window`] instead.
    pub(crate) fn re_init(self, rx: i32, ry: i32, reposition: bool) {
        let Some(root) = self.root() else { return };
        self.set_dirty(); // Mark whole current window as dirty.

        // Save current size.
        let window_width = self.width().wrapping_mul(gui_scale()) / self.scale();
        let window_height = self.height().wrapping_mul(gui_scale()) / self.scale();
        self.set_scale(gui_scale());

        self.on_init();
        // Re-initialize window smallest size.
        self.assign_smallest_size();
        self.set_width(root.smallest_x().cast_signed());
        self.set_height(root.smallest_y().cast_signed());
        self.set_resize(ResizeInfo {
            step_width: root.resize_x(),
            step_height: root.resize_y(),
        });

        // Resize as close to the original size + requested resize as possible.
        // dx and dy has to go by step.. calculate it.
        let resize = self.resize();
        let step = |step: u32, wanted: i32, size: i32| {
            if step == 0 {
                0
            } else {
                by_step(wanted.max(size) - size, step)
            }
        };
        let dx = step(resize.step_width, window_width + rx, self.width());
        let dy = step(resize.step_height, window_height + ry, self.height());

        if reposition {
            self.place(self.window_number(), false);
        }

        // This marks the window as dirty already, no need to do it again here.
        resize_window(self, dx, dy, true, false);
    }

    /// `SetShaded`: set the shaded state of the window to `make_shaded`.
    ///
    /// If true, shade the window (roll up until just the title bar is visible), else unshade/unroll
    /// the window to its original size. The method uses [`WindowRef::re_init`], thus after the
    /// call, the whole window should be considered changed.
    pub(crate) fn set_shaded(self, make_shaded: bool) {
        let Some(select) = self.shade_select() else {
            return;
        };

        let desired = if make_shaded { SZSP_HORIZONTAL } else { 0 };
        if select.shown_plane() == desired {
            return;
        }
        if make_shaded {
            if self.nested_focus().is_some() {
                self.unfocus_focused_widget();
            }
            self.set_unshaded_size(Dimension {
                width: self.width().cast_unsigned(),
                height: self.height().cast_unsigned(),
            });
            select.set_displayed_plane(desired);
            self.re_init(0, -self.height(), false);
        } else {
            select.set_displayed_plane(desired);
            let unshaded = self.unshaded_size();
            let dx = (unshaded.width.cast_signed() - self.width()).max(0);
            let dy = (unshaded.height.cast_signed() - self.height()).max(0);
            self.re_init(dx, dy, false);
        }
    }
}

/// `BringWindowToFrontById`: find a window and make it the relative top-window on the screen. The
/// window gets unshaded if it was shaded, and a white border is drawn at its edges for a brief
/// period of time to visualize its "activation".
pub(crate) fn bring_window_to_front_by_id(
    cls: WindowClass,
    number: WindowNumber,
) -> Option<WindowRef> {
    let w = find_window_by_id(cls, number)?;
    if w.is_shaded() {
        w.set_shaded(false); // Restore original window size if it was shaded.
    }

    w.set_white_border();
    bring_window_to_front(w, true);
    w.set_dirty();
    Some(w)
}

/// Measure the widgets and the windows' parts anew.
fn setup_dimensions() {
    setup_widget_dimensions();
    invalidate_dimension_caches(); // Reset cached sizes of several widgets.
    (openers().init_depot_window_block_sizes)();
}

/// `InitWindowSystem`: (re)initialize the windowing system.
pub(super) fn init_window_system() {
    (openers().iconsole_close)();

    store(&FOCUSED_WINDOW, None);
    store(&MOUSEOVER_LAST_W, None);
    store(&LAST_SCROLL_WINDOW, None);
    clear_mouse_state();

    setup_dimensions();

    (openers().show_first_error)();
}

/// No viewport is being scrolled, and the mouse does not hover.
#[expect(unsafe_code, reason = "stores to the module's statics")]
fn clear_mouse_state() {
    // SAFETY: The module's contract.
    unsafe {
        SCROLLING_VIEWPORT.get().write(false);
        MOUSE_HOVERING.get().write(false);
    }
}

/// `UnInitWindowSystem`: close down the windowing system.
pub(super) fn uninit_window_system() {
    (openers().unshow_critical_error)();

    for w in windows_from_back() {
        w.close(0);
    }

    delete_closed_windows();

    native_assert!(is_empty());
}

/// `ResetWindowSystem`: reset the windowing system, by means of shutting it down followed by
/// re-initialization.
pub(crate) fn reset_window_system() {
    uninit_window_system();
    init_window_system();
    reset_tile_highlight();
}

/// `CloseNonVitalWindows`: try to close a non-vital window.
///
/// Non-vital windows are windows other than the game selection, main toolbar, status bar, toolbar
/// menu, and tooltip windows. Stickied windows are also considered vital.
pub(super) fn close_non_vital_windows() {
    assert_none_borrowed();
    for w in windows_from_back() {
        if !w.window_desc().flags().test(WindowDefaultFlag::NoClose)
            && !w.flags().test(WindowFlag::Sticky)
        {
            // do not delete windows which are 'pinned'
            w.close(0);
        }
    }
}

/// `CloseAllNonVitalWindows`: close all windows that can be closed, also the stickied ones.
///
/// It is possible that a stickied window gets to a position where the 'close' button is outside
/// the gaming area. You cannot close it then; except with this function. Note that standard
/// windows (status bar, etc.) are not stickied, so these aren't affected.
pub(crate) fn close_all_non_vital_windows() {
    assert_none_borrowed();
    for w in windows_from_back() {
        if !w.window_desc().flags().test(WindowDefaultFlag::NoClose) {
            w.close(0);
        }
    }
}

/// `CloseConstructionWindows`: close all windows that are used for construction of vehicle etc.
/// Once done with that invalidate the others to ensure they get refreshed too.
pub(crate) fn close_construction_windows() {
    #[cfg(test)]
    note(Effect::CloseConstructionWindows);
    assert_none_borrowed();
    for w in windows_from_back() {
        if w.window_desc()
            .flags()
            .test(WindowDefaultFlag::Construction)
        {
            w.close(0);
        }
    }

    for w in windows_from_back() {
        w.set_dirty();
    }
}

/// `ReInitWindow`: re-initialize a window, if there is one. `zoom_changed` is set when the zoom
/// level of the interface has changed.
fn re_init_window(w: Option<WindowRef>, zoom_changed: bool) {
    let Some(w) = w else { return };
    if zoom_changed {
        if let Some(root) = w.root() {
            root.adjust_padding_for_zoom();
        }
        w.update_query_string_size();
    }
    w.re_init(0, 0, false);
}

/// `RescaleWindows`: adjust all window sizes to match the new zoom level, so that they don't appear
/// to move around when the application is moved to a screen with different DPI.
///
/// `automatic` is set if the change is occurring due to OS DPI scaling being changed, `old_scale`
/// is the `_gui_scale` before the change, and `old_gui_zoom` the `_gui_zoom` before the change.
pub(crate) fn rescale_windows(automatic: bool, old_scale: i32, old_gui_zoom: ZoomLevel) {
    let zoom_shift = old_gui_zoom.to_underlying() - gui_zoom().to_underlying();
    let gui = &settings_client().gui;
    for w in windows_from_back() {
        if automatic {
            w.set_left(w.left().wrapping_mul(gui_scale()) / old_scale);
            w.set_top(w.top().wrapping_mul(gui_scale()) / old_scale);
        }
        if let Some(viewport) = w.viewport() {
            let zoom = ZoomLevel::from_underlying(viewport.zoom().to_underlying() - zoom_shift);
            viewport.set_zoom(clamp(zoom, gui.zoom_min.get(), gui.zoom_max.get()));
        }
    }
}

/// `ReInitAllWindows`: re-initialize all windows.
pub(crate) fn re_init_all_windows(zoom_changed: bool) {
    #[cfg(test)]
    note(Effect::ReInitAllWindows(zoom_changed));
    setup_dimensions();

    // When _gui_zoom has changed, we need to resize toolbar and statusbar first,
    // so EnsureVisibleCaption uses the updated size information.
    let bars = [WindowClass::WC_MAIN_TOOLBAR, WindowClass::WC_STATUS_BAR];
    for bar in bars {
        re_init_window(
            find_window_by_id(bar, WindowNumber::from_base(0)),
            zoom_changed,
        );
    }
    for w in windows_from_back() {
        if !bars.contains(&w.window_class()) {
            re_init_window(Some(w), zoom_changed);
        }
    }

    (gfxinit::services().undraw_chat_message)();
    (openers().network_reinit_chat_box_size)();

    // Make sure essential parts of all windows are visible
    let (width, height) = screen_size();
    relocate_all_windows(width, height);
    mark_whole_screen_dirty();
}
