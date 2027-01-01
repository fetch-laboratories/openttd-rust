/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Where windows are and how large: the place and size of a new window, moving and resizing one,
//! and what a new size of the screen does to all of them (`window.cpp`). The safety contract is
//! that of `window_gui.rs`.

use super::desc::{WindowDescRef, WindowPosition};
use super::list::windows_from_back;
use crate::debug::debug;
use crate::fontcache::get_height;
use crate::geometry_type::{Point, Rect};
use crate::gfx_func::screen::{add_dirty_block, screen_size};
use crate::gfx_type::FontSize;
use crate::language::current_text_dir;
use crate::math::{ceil, clamp};
use crate::services_assert::{native_assert, not_reached};
use crate::settings_type::settings_client;
use crate::toolbar_gui::toolbar_width;
use crate::widget::leaf_dimensions;
use crate::widget_type::{SizingType, WidgetType};
use crate::window_func::{close_by_class, find_window_by_class, find_window_by_id};
use crate::window_gui::{WindowFlag, WindowRef, widget_dimensions};
use crate::window_type::{WindowClass, WindowNumber};
use openttd_core::strings_type::TextDirection;

/// The number of the main toolbar and of the status bar.
const FIRST: WindowNumber = WindowNumber::from_base(0);

/// `_current_text_dir == TD_RTL`: whether the language is written from right to left.
pub(super) fn rtl() -> bool {
    current_text_dir() == TextDirection::TD_RTL
}

/// The main toolbar, if there is one.
fn main_toolbar() -> Option<WindowRef> {
    find_window_by_id(WindowClass::WC_MAIN_TOOLBAR, FIRST)
}

/// The status bar, if there is one.
fn status_bar() -> Option<WindowRef> {
    find_window_by_id(WindowClass::WC_STATUS_BAR, FIRST)
}

/// `size` in whole steps, where a step of zero or one leaves it as it is.
pub(super) fn by_step(size: i32, step: u32) -> i32 {
    if step > 1 {
        size - size % step.cast_signed()
    } else {
        size
    }
}

/// How far a window under a window is indented: a closebox and at least the height of a caption.
fn indent_y() -> i32 {
    let height = leaf_dimensions().closebox.height.cast_signed();
    let caption = widget_dimensions().captiontext.vertical().cast_signed();
    height.max(get_height(FontSize::FS_NORMAL) + caption)
}

/// Whether a rectangle of a new window hides no other window, except for the main window in the
/// background.
fn is_free(left: i32, top: i32, width: i32, height: i32) -> bool {
    windows_from_back()
        .filter(|w| w.window_class() != WindowClass::WC_MAIN_WINDOW)
        .all(|w| {
            left + width <= w.left()
                || w.left() + w.width() <= left
                || top + height <= w.top()
                || w.top() + w.height() <= top
        })
}

/// The size of a new window and the height of the main toolbar, for the attempts to place it.
#[derive(Clone, Copy)]
struct Placement {
    width: i32,
    height: i32,
    toolbar_y: i32,
}

impl Placement {
    /// `IsGoodAutoPlace1`: decide whether a given rectangle is a good place to open a completely
    /// visible new window.
    ///
    /// The new window should be within screen borders, and not overlap with another already
    /// existing window (except for the main window in the background).
    fn is_good_auto_place1(self, left: i32, top: i32) -> bool {
        let (screen_width, screen_height) = screen_size();
        left >= 0
            && top >= self.toolbar_y
            && left + self.width <= screen_width
            && top + self.height <= screen_height
            && is_free(left, top, self.width, self.height)
    }

    /// `IsGoodAutoPlace2`: decide whether a given rectangle is a good place to open a mostly
    /// visible new window.
    ///
    /// The new window should be mostly within screen borders, and not overlap with another already
    /// existing window (except for the main window in the background).
    fn is_good_auto_place2(self, left: i32, top: i32) -> bool {
        let (screen_width, screen_height) = screen_size();
        // Left part of the rectangle may be at most 1/4 off-screen,
        // right part of the rectangle may be at most 1/2 off-screen
        let (off_left, off_right) = if rtl() {
            (self.width >> 1, self.width >> 2)
        } else {
            (self.width >> 2, self.width >> 1)
        };
        // Bottom part of the rectangle may be at most 1/4 off-screen
        (-off_left..=screen_width - off_right).contains(&left)
            && (self.toolbar_y..=screen_height - (self.height >> 2)).contains(&top)
            && is_free(left, top, self.width, self.height)
    }
}

/// `GetAutoPlacePosition`: find a good place for opening a new window of a given width and height.
/// Returns the top-left coordinate of the new window.
fn get_auto_place_position(width: i32, height: i32) -> Point {
    let rtl = rtl();
    let (screen_width, _) = screen_size();
    let others = || windows_from_back().filter(|w| w.window_class() != WindowClass::WC_MAIN_WINDOW);

    // First attempt, try top-left of the screen
    let main_toolbar = find_window_by_class(WindowClass::WC_MAIN_TOOLBAR);
    let toolbar_y = main_toolbar.map_or(0, WindowRef::height);
    let new = Placement {
        width,
        height,
        toolbar_y,
    };
    let corner = Point {
        x: if rtl { screen_width - width } else { 0 },
        y: toolbar_y,
    };
    if new.is_good_auto_place1(corner.x, corner.y) {
        return corner;
    }

    // Second attempt, try around all existing windows.
    // The new window must be entirely on-screen, and not overlap with an existing window.
    // Eight starting points are tried, two at each corner.
    for w in others() {
        let (left, top) = (w.left(), w.top());
        let (right, bottom) = (left + w.width(), top + w.height());
        let places = [
            (right, top),
            (left - width, top),
            (left, bottom),
            (left, top - height),
            (right, bottom - height),
            (left - width, bottom - height),
            (right - width, bottom),
            (right - width, top - height),
        ];
        for (x, y) in places {
            if new.is_good_auto_place1(x, y) {
                return Point { x, y };
            }
        }
    }

    // Third attempt, try around all existing windows.
    // The new window may be partly off-screen, and must not overlap with an existing window.
    // Only four starting points are tried.
    for w in others() {
        let (left, top) = (w.left(), w.top());
        let places = [
            (left + w.width(), top),
            (left - width, top),
            (left, top + w.height()),
            (left, top - height),
        ];
        for (x, y) in places {
            if new.is_good_auto_place2(x, y) {
                return Point { x, y };
            }
        }
    }

    // Fourth and final attempt, put window at diagonal starting from (0, toolbar_y), try multiples
    // of the closebox
    let closebox_width = leaf_dimensions().closebox.width.cast_signed();
    let offset_x = if rtl { -closebox_width } else { closebox_width };
    let offset_y = indent_y();
    let mut pt = corner;
    // The original starts again from the back after each step.
    while windows_from_back().any(|w| w.left() == pt.x && w.top() == pt.y) {
        pt.x += offset_x;
        pt.y += offset_y;
    }
    pt
}

/// `GetToolbarAlignedWindowPosition`: compute the position of the top-left corner of a window to be
/// opened right under the toolbar. `window_width` is the width of the window.
///
/// # Panics
/// There is no main toolbar yet.
#[must_use]
pub fn get_toolbar_aligned_window_position(window_width: i32) -> Point {
    let w = main_toolbar().expect("windows open under the main toolbar once there is one");
    Point {
        x: if rtl() {
            w.left()
        } else {
            w.left() + w.width() - window_width
        },
        y: w.top() + w.height(),
    }
}

/// `AlignInitialConstructionToolbar`: compute the position of the construction toolbars, whose
/// width is `window_width`.
///
/// If the terraform toolbar is open place them to the right/left of it, otherwise use default
/// toolbar aligned position.
#[must_use]
pub fn align_initial_construction_toolbar(window_width: i32) -> Point {
    let mut pt = get_toolbar_aligned_window_position(window_width);
    if let Some(w) = find_window_by_class(WindowClass::WC_SCEN_LAND_GEN)
        && w.top() == pt.y
        && !settings_client().gui.link_terraform_toolbar.get()
    {
        let beside = if rtl() { w.width() } else { -window_width };
        pt.x = w.left() + beside;
    }
    pt
}

/// The place of a child of the window `w`, or none if it falls too extremely outside.
fn child_placement(desc: WindowDescRef, w: WindowRef, default_width: i32) -> Option<Point> {
    let rtl = rtl();
    let toolbars = [WindowClass::WC_BUILD_TOOLBAR, WindowClass::WC_SCEN_LAND_GEN];
    if toolbars.contains(&desc.parent_cls()) {
        return Some(Point {
            x: w.left() + if rtl { w.width() - default_width } else { 0 },
            y: w.top() + w.height(),
        });
    }

    // Position child window with offset of closebox, but make sure that either closebox or
    // resizebox is visible
    //  - Y position: closebox of parent + closebox of child + statusbar
    //  - X position: closebox on left/right, resizebox on right/left (depending on ltr/rtl)
    let (screen_width, screen_height) = screen_size();
    let indent_y = indent_y();
    if w.top() + 3 * indent_y >= screen_height {
        return None;
    }
    let y = w.top() + indent_y;
    let boxes = leaf_dimensions();
    let indent_close = boxes.closebox.width.cast_signed();
    let indent_resize = boxes.resizebox.width.cast_signed();
    let (x, at_left, at_right) = if rtl {
        let x = (w.left() + w.width() - default_width - indent_close).max(0);
        (x, indent_close, indent_resize)
    } else {
        let x = (w.left() + indent_close).min(screen_width - default_width);
        (x, indent_resize, indent_close)
    };
    (x + default_width >= at_left && x + at_right <= screen_width).then_some(Point { x, y })
}

/// `LocalGetWindowPlacement`: compute the position of the top-left corner of a new window that is
/// opened.
///
/// By default position a child window at an offset of 10/10 of its parent. With the exception of
/// `WC_BUILD_TOOLBAR` (build railway/roads/ship docks/airports) and `WC_SCEN_LAND_GEN`
/// (landscaping). Whose child window has an offset of 0/toolbar-height of its parent. So it's
/// exactly under the parent toolbar and no buttons will be covered. However if it falls too
/// extremely outside window positions, reposition it to an automatic place.
///
/// `sm_width` and `sm_height` are the smallest size of the window.
fn local_get_window_placement(
    desc: WindowDescRef,
    sm_width: i16,
    sm_height: i16,
    window_number: WindowNumber,
) -> Point {
    let default_width = desc.get_default_width().max(sm_width).into();
    let default_height = desc.get_default_height().max(sm_height).into();

    if desc.parent_cls() != WindowClass::WC_NONE
        && let Some(w) = find_window_by_id(desc.parent_cls(), window_number)
        && let Some(pt) = child_placement(desc, w, default_width)
    {
        return pt;
    }

    match desc.default_pos() {
        // Align to the toolbar
        WindowPosition::WDP_ALIGN_TOOLBAR => get_toolbar_aligned_window_position(default_width),
        // Find a good automatic position for the window
        WindowPosition::WDP_AUTO => get_auto_place_position(default_width, default_height),
        // Centre the window horizontally
        WindowPosition::WDP_CENTER => {
            let (screen_width, screen_height) = screen_size();
            Point {
                x: (screen_width - default_width) / 2,
                y: (screen_height - default_height) / 2,
            }
        }
        WindowPosition::WDP_MANUAL => Point { x: 0, y: 0 },
        _ => not_reached(),
    }
}

impl WindowRef {
    /// `Window::OnInitialPosition`: compute the initial position of the window.
    pub(crate) fn base_on_initial_position(
        self,
        sm_width: i16,
        sm_height: i16,
        window_number: WindowNumber,
    ) -> Point {
        local_get_window_placement(self.window_desc(), sm_width, sm_height, window_number)
    }

    /// Move the window's place without anything else than its viewport.
    fn move_to(self, nx: i32, ny: i32) {
        if let Some(viewport) = self.viewport() {
            viewport.set_left(viewport.left() + (nx - self.left()));
            viewport.set_top(viewport.top() + (ny - self.top()));
        }
        self.set_left(nx);
        self.set_top(ny);
    }

    /// `InitializePositionSize`: set the position and smallest size of the window.
    pub(super) fn initialize_position_size(self, pt: Point, sm_width: i32, sm_height: i32) {
        self.set_left(pt.x);
        self.set_top(pt.y);
        self.set_width(sm_width);
        self.set_height(sm_height);
    }

    /// `InitializePositionSize` with the smallest size of the nested tree.
    pub fn initialize_position_size_to_smallest(self, pt: Point) {
        let Some(root) = self.root() else { return };
        let (width, height) = (root.smallest_x(), root.smallest_y());
        self.initialize_position_size(pt, width.cast_signed(), height.cast_signed());
    }

    /// `Window::FindWindowPlacementAndResize`: resize window towards the default size.
    ///
    /// Prior to construction, a position for the new window (for its default size) has been found
    /// with `LocalGetWindowPlacement`. Initially, the window is constructed with minimal size.
    /// Resizing the window to its default size is done here.
    ///
    /// `def_width` and `def_height` are the default size in pixels of the window, and
    /// `allow_resize` is set if resizing is permitted.
    pub fn base_find_window_placement_and_resize(
        self,
        def_width: i32,
        def_height: i32,
        allow_resize: bool,
    ) {
        let (screen_width, screen_height) = screen_size();
        if allow_resize {
            // Don't allow default size to be smaller than smallest size
            let def_width = def_width.max(self.width());
            let def_height = def_height.max(self.height());
            // Try to make windows smaller when our window is too small.
            // w->(width|height) is normally the same as min_(width|height),
            // but this way the GUIs can be made a little more dynamic;
            // one can use the same spec for multiple windows and those
            // can then determine the real minimum size of the window.
            if self.width() != def_width || self.height() != def_height {
                // Think about the overlapping toolbars when determining the minimum window size
                let free_height = screen_height
                    - status_bar().map_or(0, WindowRef::height)
                    - main_toolbar().map_or(0, WindowRef::height);

                let (width, height) = (self.width(), self.height());
                let enlarge_x = (def_width - width).min(screen_width - width).max(0);
                let enlarge_y = (def_height - height).min(free_height - height).max(0);

                // X and Y has to go by step.. calculate it.
                let resize = self.resize();
                let enlarge_x = by_step(enlarge_x, resize.step_width);
                let enlarge_y = by_step(enlarge_y, resize.step_height);

                // This calls OnResize().
                resize_window(self, enlarge_x, enlarge_y, true, false);
            } else {
                // Always call OnResize; that way the scrollbars and matrices get initialized.
                self.on_resize();
            }
        }

        let mut nx = self.left();
        if nx + self.width() > screen_width {
            nx -= nx + self.width() - screen_width;
        }

        let under = match main_toolbar() {
            Some(wt) if self != wt && self.top() != 0 => wt.height(),
            _ => 0,
        };
        self.move_to(nx.max(0), self.top().max(under));

        self.set_dirty();
    }
}

/// `PreventHideDirection`: direction for moving the window.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PreventHideDirection {
    /// Above v is a safe position.
    Up,
    /// Below v is a safe position.
    Down,
}

/// `PreventHiding`: do not allow hiding of the rectangle `rect` with base coordinates `pt` behind
/// window `v`. If needed, move the window base coordinates to keep it visible.
///
/// `rect` must stay visible (horizontally, vertically, or both), `v` lies in front of it, and `px`
/// is the previous horizontal base coordinate. If no room horizontally, the rectangle moves to the
/// position that `dir` indicates.
fn prevent_hiding(
    pt: &mut Point,
    rect: Rect,
    v: Option<WindowRef>,
    px: i32,
    dir: PreventHideDirection,
) {
    let Some(v) = v else { return };
    let (screen_width, _) = screen_size();

    let min_visible = rect.height();

    let v_bottom = v.top() + v.height() - 1;
    let v_right = v.left() + v.width() - 1;
    // Compute safe vertical position.
    let safe_y = if dir == PreventHideDirection::Up {
        v.top() - min_visible - rect.top
    } else {
        v_bottom + min_visible - rect.bottom
    };

    if pt.y + rect.top <= v.top() - min_visible {
        return; // Above v is enough space
    }
    if pt.y + rect.bottom >= v_bottom + min_visible {
        return; // Below v is enough space
    }

    // Vertically, the rectangle is hidden behind v.
    if pt.x + rect.left + min_visible < v.left() {
        // At left of v.
        if v.left() < min_visible {
            pt.y = safe_y; // But enough room, force it to a safe position.
        }
        return;
    }
    if pt.x + rect.right - min_visible > v_right {
        // At right of v.
        if v_right > screen_width - min_visible {
            pt.y = safe_y; // Not enough room, force it to a safe position.
        }
        return;
    }

    // Horizontally also hidden, force movement to a safe area.
    if px + rect.left < v.left() && v.left() >= min_visible {
        // Coming from the left, and enough room there.
        pt.x = v.left() - min_visible - rect.left;
    } else if px + rect.right > v_right && v_right <= screen_width - min_visible {
        // Coming from the right, and enough room there.
        pt.x = v_right + min_visible - rect.right;
    } else {
        pt.y = safe_y;
    }
}

/// `EnsureVisibleCaption`: make sure at least a part of the caption bar is still visible by moving
/// the window if necessary. `nx` and `ny` are the proposed new location of the window.
pub(crate) fn ensure_visible_caption(w: WindowRef, nx: i32, ny: i32) {
    let mut pt = Point { x: nx, y: ny };
    // Search for the title bar rectangle.
    let caption = w
        .root()
        .and_then(|root| root.get_widget_of_type(WidgetType::WWT_CAPTION));
    if let Some(caption) = caption {
        let caption_rect = caption.get_current_rect();
        let (screen_width, screen_height) = screen_size();

        let min_visible = caption_rect.height();

        // Make sure the window doesn't leave the screen
        pt.x = clamp(
            pt.x,
            min_visible - caption_rect.right,
            screen_width - min_visible - caption_rect.left,
        );
        pt.y = clamp(pt.y, 0, screen_height - min_visible);

        // Make sure the title bar isn't hidden behind the main tool bar or the status bar.
        let px = w.left();
        let toolbar = main_toolbar();
        prevent_hiding(
            &mut pt,
            caption_rect,
            toolbar,
            px,
            PreventHideDirection::Down,
        );
        prevent_hiding(
            &mut pt,
            caption_rect,
            status_bar(),
            px,
            PreventHideDirection::Up,
        );
    }
    w.move_to(pt.x, pt.y);
}

/// `delta` less what a new edge lies outside of the screen, in steps of the root.
fn clamped_to_screen(delta: i32, new_edge: i32, screen: i32, step: u32) -> i32 {
    if new_edge < screen {
        return delta;
    }
    let outside = (new_edge - screen).cast_unsigned();
    delta.wrapping_sub_unsigned(ceil(outside, step.max(1)))
}

/// How much larger than its smallest size a window becomes on an axis.
fn new_increment(current: u32, smallest: u32, step: u32, delta: i32) -> u32 {
    let increment = if step == 0 {
        0
    } else {
        current.wrapping_sub(smallest).cast_signed() + delta
    };
    let increment = increment.max(0).cast_unsigned();
    native_assert!(step == 0 || increment % step == 0);
    increment
}

/// `ResizeWindow`: resize the window.
///
/// Update all the widgets of a window based on their resize flags. Both the areas of the old
/// window and the new sized window are set dirty ensuring proper redrawing. `delta_x` and `delta_y`
/// are the changes of the size (positive if larger, etc.), and `clamp_to_screen` is whether to make
/// sure the whole window stays visible.
pub fn resize_window(
    w: WindowRef,
    mut delta_x: i32,
    mut delta_y: i32,
    clamp_to_screen: bool,
    schedule_resize: bool,
) {
    if (delta_x != 0 || delta_y != 0)
        && let Some(root) = w.root()
    {
        if clamp_to_screen {
            // Determine the new right/bottom position. If that is outside of the bounds of
            // the resolution clamp it in such a manner that it stays within the bounds.
            let (screen_width, screen_height) = screen_size();
            let new_right = w.left() + w.width() + delta_x;
            let new_bottom = w.top() + w.height() + delta_y;
            delta_x = clamped_to_screen(delta_x, new_right, screen_width, root.resize_x());
            delta_y = clamped_to_screen(delta_y, new_bottom, screen_height, root.resize_y());
        }

        w.set_dirty();

        let (smallest_x, smallest_y) = (root.smallest_x(), root.smallest_y());
        let width_increment = new_increment(root.current_x(), smallest_x, root.resize_x(), delta_x);
        let height_increment =
            new_increment(root.current_y(), smallest_y, root.resize_y(), delta_y);
        root.assign_size_position(
            SizingType::ST_RESIZE,
            0,
            0,
            smallest_x.wrapping_add(width_increment),
            smallest_y.wrapping_add(height_increment),
            rtl(),
        );
        w.set_width(root.current_x().cast_signed());
        w.set_height(root.current_y().cast_signed());
    }

    ensure_visible_caption(w, w.left(), w.top());

    // Schedule OnResize to make sure everything is initialised correctly if it needs to be.
    if schedule_resize {
        w.set_scheduled_resize(true);
    } else {
        w.on_resize();
    }
    w.set_dirty();
}

/// `GetMainViewTop`: return the uppermost vertical coordinate of the main view available for
/// general use. Above it is often the main toolbar.
#[must_use]
pub fn get_main_view_top() -> i32 {
    main_toolbar().map_or(0, |w| w.top() + w.height())
}

/// `GetMainViewBottom`: return the vertical coordinate of the first unusable row, so 'top + height
/// <= bottom' gives the correct result. At and below it is often the status bar.
#[must_use]
pub fn get_main_view_bottom() -> i32 {
    status_bar().map_or_else(|| screen_size().1, WindowRef::top)
}

/// `PositionWindow`: (re)position a window at the screen. `w` is the window, if the caller has it,
/// `clss` the class of the window to position, and `setting` the actual setting used for the
/// window's position. Returns the X coordinate of the left edge of the repositioned window.
fn position_window(w: Option<WindowRef>, clss: WindowClass, setting: u8) -> i32 {
    let Some(w) = w
        .filter(|w| w.window_class() == clss)
        .or_else(|| find_window_by_id(clss, FIRST))
    else {
        return 0;
    };

    let (screen_width, _) = screen_size();
    let left = match setting {
        1 => (screen_width - w.width()) / 2,
        2 => screen_width - w.width(),
        _ => 0,
    };
    w.move_to(left, w.top());
    // invalidate the whole row
    add_dirty_block(0, w.top(), screen_width, w.top() + w.height());
    w.left()
}

/// `PositionMainToolbar`: (re)position main toolbar window at the screen.
#[must_use]
pub fn position_main_toolbar(w: Option<WindowRef>) -> i32 {
    debug!(misc, 5, "Repositioning Main Toolbar...");
    let setting = settings_client().gui.toolbar_pos.get();
    position_window(w, WindowClass::WC_MAIN_TOOLBAR, setting)
}

/// `PositionStatusbar`: (re)position statusbar window at the screen.
#[expect(
    clippy::must_use_candidate,
    reason = "the windows of openttd-gui ignore the result, as the original's do"
)]
pub fn position_statusbar(w: Option<WindowRef>) -> i32 {
    debug!(misc, 5, "Repositioning statusbar...");
    let setting = settings_client().gui.statusbar_pos.get();
    position_window(w, WindowClass::WC_STATUS_BAR, setting)
}

/// `PositionNewsMessage`: (re)position news message window at the screen.
#[must_use]
pub fn position_news_message(w: Option<WindowRef>) -> i32 {
    debug!(misc, 5, "Repositioning news message...");
    let setting = settings_client().gui.statusbar_pos.get();
    position_window(w, WindowClass::WC_NEWS_WINDOW, setting)
}

/// `PositionNetworkChatWindow`: (re)position network chat window at the screen.
#[must_use]
pub fn position_network_chat_window(w: Option<WindowRef>) -> i32 {
    debug!(misc, 5, "Repositioning network chat window...");
    let setting = settings_client().gui.statusbar_pos.get();
    position_window(w, WindowClass::WC_SEND_NETWORK_MSG, setting)
}

/// Make a bar as wide as the main toolbar, or the screen of width `new_width` if that is narrower.
fn resize_bar(w: WindowRef, new_width: i32) {
    let width = new_width.cast_unsigned().min(toolbar_width()).cast_signed();
    resize_window(w, width.wrapping_sub(w.width()), 0, false, true);
}

/// `RelocateAllWindows`: relocate all windows to fit the new size of the game application screen,
/// `new_width` by `new_height`.
pub(crate) fn relocate_all_windows(new_width: i32, new_height: i32) {
    close_by_class(WindowClass::WC_DROPDOWN_MENU, 0);

    // Reposition toolbar then status bar before other all windows.
    if let Some(wt) = main_toolbar() {
        resize_bar(wt, new_width);
        wt.set_left(position_main_toolbar(Some(wt)));
    }

    if let Some(ws) = status_bar() {
        resize_bar(ws, new_width);
        ws.set_top(new_height - ws.height());
        ws.set_left(position_statusbar(Some(ws)));
    }

    for w in windows_from_back() {
        // XXX - this probably needs something more sane. For example specifying
        // in a 'backup'-desc that the window should always be centered.
        let (left, top) = match w.window_class() {
            WindowClass::WC_MAIN_WINDOW
            | WindowClass::WC_BOOTSTRAP
            | WindowClass::WC_HIGHSCORE
            | WindowClass::WC_ENDSCREEN => {
                resize_window(w, new_width, new_height, true, true);
                continue;
            }
            WindowClass::WC_MAIN_TOOLBAR | WindowClass::WC_STATUS_BAR => continue,
            WindowClass::WC_NEWS_WINDOW => {
                let top = new_height - w.height();
                (position_news_message(Some(w)), top)
            }
            WindowClass::WC_SEND_NETWORK_MSG => {
                resize_bar(w, new_width);
                let bar = status_bar().expect("a game with a chat window has a status bar");
                let top = new_height - w.height() - bar.height();
                (position_network_chat_window(Some(w)), top)
            }
            WindowClass::WC_CONSOLE => {
                super::installed::iconsole_resize(w);
                continue;
            }
            _ if w.flags().test(WindowFlag::Centred) => {
                ((new_width - w.width()) >> 1, (new_height - w.height()) >> 1)
            }
            _ => {
                let mut left = w.left();
                if left + (w.width() >> 1) >= new_width {
                    left = new_width - w.width();
                }
                let mut top = w.top();
                if top + (w.height() >> 1) >= new_height {
                    top = new_height - w.height();
                }
                (left.max(0), top)
            }
        };

        ensure_visible_caption(w, left, top);
    }
}

#[cfg(test)]
mod tests {
    //! Placing from right to left and hiding behind a narrow toolbar, against values worked out
    //! from the original's bodies. The scenarios reach neither.

    use super::*;
    use crate::geometry_type::Dimension;
    use crate::gfx_func::load_string_width_table;
    use crate::gfx_func::testing::watch_screen_of;
    use crate::gfx_type::FontSizes;
    use crate::gfxinit::testing::install_default;
    use crate::language::testing::set_right_to_left;
    use crate::widget::store_leaf_dimensions;
    use crate::widget_type::LeafDimensions;
    use crate::window_func::testing::{NO_HANDLER, open_window};

    /// Open a window at a place: `left`, `top`, `right` and `bottom`.
    fn open(cls: WindowClass, place: [i32; 4]) -> WindowRef {
        let [left, top, right, bottom] = place;
        let place = Rect {
            left,
            top,
            right,
            bottom,
        };
        open_window(cls, FIRST, place, None, &NO_HANDLER)
    }

    #[test]
    fn a_window_from_right_to_left_leaves_the_screen_or_goes_down_the_diagonal() {
        watch_screen_of(640, 480);
        set_right_to_left();
        install_default();
        load_string_width_table(FontSizes::from_element(FontSize::FS_NORMAL));
        // The step of the diagonal. The box is higher than a caption, whose height counts else.
        store_leaf_dimensions(LeafDimensions {
            closebox: Dimension {
                width: 11,
                height: 40,
            },
            ..LeafDimensions::UNKNOWN
        });
        let place = || {
            let pt = get_auto_place_position(200, 100);
            (pt.x, pt.y)
        };
        open(WindowClass::WC_MAIN_TOOLBAR, [0, 0, 640, 22]);
        assert_eq!(place(), (440, 22), "the free corner");

        // 120 pixels are free at the left. Up to half of the window may be off that edge, and only
        // a quarter from left to right.
        open(WindowClass::WC_TOWN_VIEW, [120, 22, 640, 480]);
        assert_eq!(place(), (-80, 22), "the third attempt");

        // Nothing is free. The place one step down is taken by a window behind the one in the
        // corner, so that the search must begin again to find it.
        open(WindowClass::WC_TOWN_VIEW, [0, 22, 120, 480]);
        open(WindowClass::WC_TOWN_VIEW, [429, 62, 629, 162]);
        open(WindowClass::WC_TOWN_VIEW, [440, 22, 640, 122]);
        assert_eq!(place(), (418, 102), "the fourth attempt");
    }

    #[test]
    fn a_caption_comes_out_beside_a_narrow_toolbar() {
        watch_screen_of(640, 480);
        let toolbar = open(WindowClass::WC_MAIN_TOOLBAR, [200, 0, 440, 22]);
        // The caption begins behind the closebox of a window 200 pixels wide, 5 pixels down.
        let caption = Rect {
            left: 11,
            top: 0,
            right: 199,
            bottom: 13,
        };
        let moved = |x: i32, px: i32| {
            let mut pt = Point { x, y: 5 };
            let down = PreventHideDirection::Down;
            prevent_hiding(&mut pt, caption, Some(toolbar), px, down);
            (pt.x, pt.y)
        };
        assert_eq!(
            moved(170, 170),
            (170, 5),
            "14 pixels are visible at the left"
        );
        assert_eq!(moved(230, 0), (175, 5), "from the left");
        assert_eq!(moved(230, 500), (254, 5), "from the right");
        assert_eq!(moved(230, 210), (230, 22), "from behind it");
    }
}
