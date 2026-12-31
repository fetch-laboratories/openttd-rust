/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI for stories (`story_gui.cpp`): the story book.
//!
//! The original's lists and its layout hold pointers to pages and to elements. Here they hold IDs.
//! A page or an element that is deleted makes them new at the next invalidation in GUI scope; until
//! then what is deleted is left out where the original would read it.

use crate::dropdown::show_drop_down_list;
use crate::goal_gui::{company_of_window, show_goals_list};
use crate::league_gui::go_to_tile;
use openttd_kernels::company_type::{CompanyID, Owner};
use openttd_kernels::gfx_type::{
    Colours, CursorID, FontSize, SpriteID, StringAlignment, TextColour,
};
use openttd_kernels::goal_type::GoalID;
use openttd_kernels::gui_api::{
    ANIMCURSOR_BUILDSIGNALS, ANIMCURSOR_DEMOLISH, ANIMCURSOR_LOWERLAND, ANIMCURSOR_PICKSTATION,
    ANIMCURSOR_RAISELAND, CalendarTime, CmdStoryPageButton, CommandCallback, Dimension,
    DropDownList, DropDownOptions, FrameFlag, FrameFlags, GUIList, GoalRef, HighLightStyle,
    NWidgetPart, PAL_NONE, Point, PostedCommand, Rect, RustWindowDesc, SPR_CURSOR_AIRPORT,
    SPR_CURSOR_AQUEDUCT, SPR_CURSOR_AUTOELRAIL, SPR_CURSOR_AUTOMAGLEV, SPR_CURSOR_AUTOMONO,
    SPR_CURSOR_AUTORAIL, SPR_CURSOR_AUTOROAD, SPR_CURSOR_AUTOTRAM, SPR_CURSOR_BRIDGE,
    SPR_CURSOR_BUOY, SPR_CURSOR_BUS_STATION, SPR_CURSOR_BUY_LAND, SPR_CURSOR_CANAL,
    SPR_CURSOR_CLONE_AIRPLANE, SPR_CURSOR_CLONE_ROADVEH, SPR_CURSOR_CLONE_SHIP,
    SPR_CURSOR_CLONE_TRAIN, SPR_CURSOR_CONVERT_ELRAIL, SPR_CURSOR_CONVERT_MAGLEV,
    SPR_CURSOR_CONVERT_MONO, SPR_CURSOR_CONVERT_RAIL, SPR_CURSOR_DESERT, SPR_CURSOR_DOCK,
    SPR_CURSOR_ELRAIL_DEPOT, SPR_CURSOR_HQ, SPR_CURSOR_INDUSTRY, SPR_CURSOR_LEVEL_LAND,
    SPR_CURSOR_LOCK, SPR_CURSOR_MAGLEV_DEPOT, SPR_CURSOR_MONO_DEPOT, SPR_CURSOR_MOUSE,
    SPR_CURSOR_QUERY, SPR_CURSOR_RAIL_DEPOT, SPR_CURSOR_RAIL_STATION, SPR_CURSOR_RIVER,
    SPR_CURSOR_ROAD_DEPOT, SPR_CURSOR_ROAD_TUNNEL, SPR_CURSOR_ROCKY_AREA, SPR_CURSOR_SHIP_DEPOT,
    SPR_CURSOR_SIGN, SPR_CURSOR_TOWN, SPR_CURSOR_TRANSMITTER, SPR_CURSOR_TREE,
    SPR_CURSOR_TRUCK_STATION, SPR_CURSOR_TUNNEL_ELRAIL, SPR_CURSOR_TUNNEL_MAGLEV,
    SPR_CURSOR_TUNNEL_MONO, SPR_CURSOR_TUNNEL_RAIL, SPR_CURSOR_WAYPOINT, SPR_CURSOR_ZZZ,
    SPR_IMG_GOAL, SPR_IMG_GOAL_BROKEN_REF, SPR_IMG_GOAL_COMPLETED, SPR_IMG_VIEW_LOCATION,
    StoryPageButtonCursor, StoryPageButtonData, StoryPageButtonFlag, StoryPageElementRef,
    StoryPageElementType, StoryPageRef, TextStyle, VehicleID, VehicleRef, VehicleType, WidgetID,
    WidgetSize, WidgetType, WindowCell, WindowClass, WindowDefaultFlags, WindowHandler,
    WindowNumber, WindowPosition, WindowRef, allocate_window_desc_front, draw_clipped_to,
    draw_frame_rect, draw_sprite, draw_string, draw_string_multi_line,
    draw_string_multi_line_with_clipping, find_window_by_id, get_height, get_sprite_size,
    get_string, get_string_bounding_box, get_string_height, gui_zoom, is_valid_company,
    iterate_story_page_elements, iterate_story_pages, make_drop_down_list_string_item, maxdim,
    new_window, reset_object_to_place, set_object_to_place_wnd, widget_dimensions,
};
use openttd_kernels::services_assert::not_reached;
use openttd_kernels::story_type::{StoryPageElementID, StoryPageID};
use openttd_kernels::strings_type::StringID;
use openttd_kernels::strings_type::StringParameterData::{Integer, String};
use openttd_kernels::table::strings::{
    STR_JUST_DATE_LONG, STR_STORY_BOOK_CAPTION, STR_STORY_BOOK_GENERIC_PAGE_ITEM,
    STR_STORY_BOOK_INVALID_GOAL_REF, STR_STORY_BOOK_NEXT_PAGE, STR_STORY_BOOK_NEXT_PAGE_TOOLTIP,
    STR_STORY_BOOK_PREV_PAGE, STR_STORY_BOOK_PREV_PAGE_TOOLTIP, STR_STORY_BOOK_SEL_PAGE_TOOLTIP,
    STR_STORY_BOOK_SPECTATOR_CAPTION, STR_STORY_BOOK_TITLE,
};
use openttd_kernels::tile_type::TileIndex;
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, nwidget, nwidget_id, set_fill, set_minimal_size, set_resize,
    set_scrollbar, set_string_tip, set_tool_tip,
};
use openttd_kernels::widgets::{
    WID_SB_CAPTION, WID_SB_NEXT_PAGE, WID_SB_PAGE_PANEL, WID_SB_PREV_PAGE, WID_SB_SCROLLBAR,
    WID_SB_SEL_PAGE,
};
use std::cell::Cell;

/// `StoryBookWindow::LayoutCacheElement`.
#[derive(Clone, Copy)]
struct LayoutCacheElement {
    pe: StoryPageElementID,
    bounds: Rect,
}

/// `StoryBookWindow::ElementFloat`.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq)]
struct ElementFloat(u8);

impl ElementFloat {
    /// `ElementFloat::None`.
    const None: Self = Self(0);
    /// `ElementFloat::Left`.
    const Left: Self = Self(1);
    /// `ElementFloat::Right`.
    const Right: Self = Self(2);
}

/// One of the two columns of floating elements, while the layout is built.
#[derive(Default)]
struct FloatColumn {
    /// Current bottom of the column
    y: i32,
    /// Current width of the column, 0 indicates no content in column
    width: i32,
    /// Indexes into element cache for yet unresolved floats
    floats: Vec<usize>,
}

impl FloatColumn {
    /// The space that the column takes of the main content, with what separates them.
    const fn offset(&self, element_dist: i32) -> i32 {
        if self.width == 0 {
            0
        } else {
            self.width + element_dist
        }
    }
}

/// Black text.
const BLACK: TextStyle = TextStyle {
    colour: TextColour::TC_BLACK,
    ..TextStyle::DEFAULT
};

/// `STR_STORY_BOOK_GENERIC_PAGE_ITEM`: the title of a page without one, by its number.
fn generic_title(page_num: usize) -> Vec<u8> {
    get_string(STR_STORY_BOOK_GENERIC_PAGE_ITEM, [Integer(page_num as u64)])
}

/// The data of an element that is a button.
fn button_data(pe: StoryPageElementRef) -> StoryPageButtonData {
    StoryPageButtonData {
        referenced_id: pe.referenced_id(),
    }
}

/// `Goal::Get((GoalID)pe.referenced_id)`, which is none if the goal was deleted.
#[expect(
    clippy::cast_possible_truncation,
    reason = "(GoalID)pe.referenced_id (story_gui.cpp)"
)]
fn goal_of(pe: StoryPageElementRef) -> Option<GoalRef> {
    GoalRef::get_nullable(GoalID::from_base(pe.referenced_id() as u16))
}

/// `StoryBookWindow`. Its number is the company whose book it is.
struct StoryBookWindow {
    /// Cached element layout.
    layout_cache: WindowCell<Vec<LayoutCacheElement>>,
    /// Sorted list of pages.
    story_pages: WindowCell<GUIList<StoryPageID>>,
    /// Sorted list of page elements that belong to the current page.
    story_page_elements: WindowCell<GUIList<StoryPageElementID>>,
    /// Pool index of selected page.
    selected_page_id: Cell<StoryPageID>,
    /// If the selected page doesn't have a custom title, this buffer is used to store a generic
    /// page title.
    selected_generic_title: WindowCell<Vec<u8>>,
    /// Which button element the player is currently using
    active_button_id: Cell<StoryPageElementID>,
}

impl StoryBookWindow {
    /// The constructor.
    fn open(desc: &'static RustWindowDesc, window_number: WindowNumber) -> WindowRef {
        new_window(
            desc,
            |_| Self {
                layout_cache: WindowCell::new(Vec::new()),
                story_pages: WindowCell::new(GUIList::new()),
                story_page_elements: WindowCell::new(GUIList::new()),
                // The first size of the window is measured with page 0 as the selected one, and
                // with number 0 as that of the window.
                selected_page_id: Cell::new(StoryPageID::Begin),
                selected_generic_title: WindowCell::new(Vec::new()),
                active_button_id: Cell::new(StoryPageElementID::Begin),
            },
            |this, w| {
                w.create_nested_tree();
                let step = get_height(FontSize::FS_NORMAL).cast_unsigned() as usize;
                w.scrollbar(WID_SB_SCROLLBAR).set_step_size(step);

                // Initialize page sort.
                this.story_pages.with_mut(GUIList::force_rebuild);
                this.build_story_page_list(w);
                // story_page_elements will get built by set_selected_page

                w.finish_init_nested(window_number);
                w.set_owner(Owner::from_base(company_of_window(w).base()));

                // Initialize selected vars.
                this.selected_generic_title.with_mut(Vec::clear);
                this.selected_page_id.set(StoryPageID::Invalid);

                this.active_button_id.set(StoryPageElementID::Invalid);

                this.on_invalidate_data(w, -1, true);
            },
        )
    }

    /// `BuildStoryPageList`: (re)build story page list.
    fn build_story_page_list(&self, w: WindowRef) {
        self.story_pages.with_mut(|pages| {
            if pages.need_rebuild() {
                let available = iterate_story_pages().filter(|&p| Self::is_page_available(w, p));
                pages.rebuild(available.map(StoryPageRef::index));
            }

            // `PageOrderSorter`: sort story pages by order value. Only a list that was just made is
            // sorted, so that every page in it exists.
            let order = |p: StoryPageID| page_of(p).map(StoryPageRef::sort_value);
            pages.sort(|&a, &b| order(a) < order(b));
        });
    }

    /// `BuildStoryPageElementList`: (re)build story page element list.
    fn build_story_page_element_list(&self) {
        let page = self.get_sel_page().map(StoryPageRef::index);
        self.story_page_elements.with_mut(|elements| {
            if elements.need_rebuild() {
                let of_page = iterate_story_page_elements().filter(|pe| Some(pe.page()) == page);
                elements.rebuild(of_page.map(StoryPageElementRef::index));
            }

            // `PageElementOrderSorter`: sort story page elements by order value.
            let order = |pe: StoryPageElementID| {
                StoryPageElementRef::get_if_valid(pe).map(StoryPageElementRef::sort_value)
            };
            elements.sort(|&a, &b| order(a) < order(b));
        });
        self.invalidate_story_page_element_layout();
    }

    /// `IsPageAvailable`: checks if a given page should be visible in the story book.
    fn is_page_available(w: WindowRef, page: StoryPageRef) -> bool {
        page.company() == CompanyID::Invalid || page.company() == company_of_window(w)
    }

    /// `GetSelPage`: get instance of selected page, or none if no page is selected.
    fn get_sel_page(&self) -> Option<StoryPageRef> {
        page_of(self.selected_page_id.get())
    }

    /// `GetSelPageNum`: get the page number of selected page: the number of available pages before
    /// the selected one, or none if no page is selected.
    fn get_sel_page_num(&self) -> Option<usize> {
        let selected = self.selected_page_id.get();
        self.story_pages
            .with(|pages| pages.iter().position(|&p| p == selected))
    }

    /// `IsFirstPageSelected`: check if the selected page is also the first available page.
    fn is_first_page_selected(&self) -> bool {
        // Verify that the selected page exist.
        if self.get_sel_page().is_none() {
            return false;
        }

        let selected = self.selected_page_id.get();
        self.story_pages
            .with(|pages| pages.first() == Some(&selected))
    }

    /// `IsLastPageSelected`: check if the selected page is also the last available page.
    fn is_last_page_selected(&self) -> bool {
        // Verify that the selected page exist.
        if self.get_sel_page().is_none() {
            return false;
        }

        let selected = self.selected_page_id.get();
        self.story_pages
            .with(|pages| pages.len() <= 1 || pages.last() == Some(&selected))
    }

    /// `RefreshSelectedPage`: updates the content of selected page.
    fn refresh_selected_page(&self, w: WindowRef) {
        // Generate generic title if selected page have no custom title.
        if self
            .get_sel_page()
            .is_some_and(StoryPageRef::is_title_empty)
        {
            let title = generic_title(self.get_sel_page_num().map_or(0, |num| num + 1));
            self.selected_generic_title.with_mut(|to| *to = title);
        }

        self.story_page_elements.with_mut(GUIList::force_rebuild);
        self.build_story_page_element_list();

        if self.active_button_id.get() != StoryPageElementID::Invalid {
            reset_object_to_place();
        }

        self.update_scrollbar_count(w);
        w.set_widget_dirty(WID_SB_SCROLLBAR);
        w.set_widget_dirty(WID_SB_SEL_PAGE);
        w.set_widget_dirty(WID_SB_PAGE_PANEL);
    }

    /// `this->vscroll->SetCount(this->GetContentHeight())`.
    fn update_scrollbar_count(&self, w: WindowRef) {
        let height = usize::try_from(self.get_content_height(w));
        let height = height.expect("no element ends above the page");
        w.scrollbar(WID_SB_SCROLLBAR).set_count(height);
    }

    /// `SelectPrevPage`: selects the previous available page before the currently selected page.
    fn select_prev_page(&self, w: WindowRef) {
        if self.get_sel_page().is_none() {
            return;
        }

        // Find the last available page which is previous to the current selected page.
        let previous = self.get_sel_page_num().and_then(|num| num.checked_sub(1));
        // Without one, no previous page available.
        self.select_page_at(w, previous);
    }

    /// `SelectNextPage`: selects the next available page after the currently selected page.
    fn select_next_page(&self, w: WindowRef) {
        if self.get_sel_page().is_none() {
            return;
        }

        // Find selected page. Select the page after selected page.
        let next = self.get_sel_page_num().map(|num| num + 1);
        self.select_page_at(w, next);
    }

    /// Select the page at a place of the list, if there is one.
    fn select_page_at(&self, w: WindowRef, place: Option<usize>) {
        let page = place.and_then(|place| self.story_pages.with(|pages| pages.get(place).copied()));
        if let Some(page) = page {
            self.set_selected_page(w, page);
        }
    }

    /// `BuildDropDownList`: builds the page selector drop down list.
    fn build_drop_down_list(&self) -> DropDownList {
        let selected = self.selected_page_id.get();
        let mut list = DropDownList::new();
        self.story_pages.with(|pages| {
            for (page_num, &p) in (1..).zip(pages.iter()) {
                // No custom title => use a generic page title with page number.
                let title = page_of(p).and_then(StoryPageRef::title);
                let title = title.unwrap_or_else(|| generic_title(page_num));
                let result = p.base().into();
                list.push(make_drop_down_list_string_item(
                    title,
                    result,
                    p == selected,
                    false,
                ));
            }
        });

        list
    }

    /// `GetAvailablePageContentWidth`: get the width available for displaying content on the page
    /// panel.
    fn get_available_page_content_width(w: WindowRef) -> i32 {
        let padding = widget_dimensions().frametext.horizontal();
        let width = w.core_widget(WID_SB_PAGE_PANEL).current_x();
        width.wrapping_sub(padding).wrapping_sub(1).cast_signed()
    }

    /// The title above the content of a page, which is its own or a generic one.
    fn page_title(&self, page: StoryPageRef) -> Vec<u8> {
        page.title()
            .unwrap_or_else(|| self.selected_generic_title.with(Vec::clone))
    }

    /// `GetHeadHeight`: counts how many pixels of height that are used by Date and Title (excluding
    /// marginal after Title, as each body element has an empty row before the element).
    /// `max_width` is the available width to display content.
    fn get_head_height(&self, max_width: i32) -> i32 {
        let Some(page) = self.get_sel_page() else {
            return 0;
        };

        // Date always use exactly one line.
        let date = get_height(FontSize::FS_NORMAL);
        // Title lines
        let title = get_string(STR_STORY_BOOK_TITLE, [String(&self.page_title(page))]);
        date + get_string_height(&title, max_width, FontSize::FS_NORMAL)
    }

    /// `GetPageElementSprite`: decides which sprite to display for a given page element, which is a
    /// goal or a location.
    fn get_page_element_sprite(pe: StoryPageElementRef) -> SpriteID {
        match pe.r#type() {
            StoryPageElementType::SPET_GOAL => match goal_of(pe) {
                None => SPR_IMG_GOAL_BROKEN_REF,
                Some(g) if g.completed() => SPR_IMG_GOAL_COMPLETED,
                Some(_) => SPR_IMG_GOAL,
            },
            StoryPageElementType::SPET_LOCATION => SPR_IMG_VIEW_LOCATION,
            _ => not_reached(),
        }
    }

    /// `GetPageElementHeight`: get the height in pixels used by a page element, in the available
    /// width `max_width`.
    fn get_page_element_height(pe: StoryPageElementRef, max_width: i32) -> i32 {
        match pe.r#type() {
            StoryPageElementType::SPET_TEXT => {
                get_string_height(&pe.text(), max_width, FontSize::FS_NORMAL)
            }

            StoryPageElementType::SPET_GOAL | StoryPageElementType::SPET_LOCATION => {
                let (sprite_dim, _) =
                    get_sprite_size(Self::get_page_element_sprite(pe), gui_zoom());
                sprite_dim.height.cast_signed()
            }

            StoryPageElementType::SPET_BUTTON_PUSH
            | StoryPageElementType::SPET_BUTTON_TILE
            | StoryPageElementType::SPET_BUTTON_VEHICLE => {
                Self::get_button_size(pe).height.cast_signed()
            }

            _ => not_reached(),
        }
    }

    /// The size of a button's text with the vertical margins, which the original adds to the width
    /// as well.
    fn get_button_size(pe: StoryPageElementRef) -> Dimension {
        let dim = get_string_bounding_box(&pe.text(), FontSize::FS_NORMAL);
        let dimensions = widget_dimensions();
        let margins = dimensions.framerect.vertical() + dimensions.frametext.vertical();
        Dimension {
            width: dim.width + margins,
            height: dim.height + margins,
        }
    }

    /// Whether an element is a button.
    fn is_button(pe: StoryPageElementRef) -> bool {
        matches!(
            pe.r#type(),
            StoryPageElementType::SPET_BUTTON_PUSH
                | StoryPageElementType::SPET_BUTTON_TILE
                | StoryPageElementType::SPET_BUTTON_VEHICLE
        )
    }

    /// `GetPageElementFloat`: get the float style of a page element.
    fn get_page_element_float(pe: StoryPageElementRef) -> ElementFloat {
        if !Self::is_button(pe) {
            return ElementFloat::None;
        }

        let flags = button_data(pe).get_flags();
        if flags.test(StoryPageButtonFlag::SPBF_FLOAT_LEFT) {
            ElementFloat::Left
        } else if flags.test(StoryPageButtonFlag::SPBF_FLOAT_RIGHT) {
            ElementFloat::Right
        } else {
            ElementFloat::None
        }
    }

    /// `GetPageElementFloatWidth`: get the width a page element would use if it was floating left or
    /// right.
    fn get_page_element_float_width(pe: StoryPageElementRef) -> i32 {
        match pe.r#type() {
            StoryPageElementType::SPET_BUTTON_PUSH
            | StoryPageElementType::SPET_BUTTON_TILE
            | StoryPageElementType::SPET_BUTTON_VEHICLE => {
                Self::get_button_size(pe).width.cast_signed()
            }

            _ => not_reached(), // only buttons can float
        }
    }

    /// `InvalidateStoryPageElementLayout`: invalidate the current page layout.
    fn invalidate_story_page_element_layout(&self) {
        self.layout_cache.with_mut(Vec::clear);
    }

    /// `EnsureStoryPageElementLayout`: create the page layout if it is missing.
    fn ensure_story_page_element_layout(&self, w: WindowRef) {
        self.layout_cache.with_mut(|layout_cache| {
            // Assume if the layout cache has contents it is valid
            if layout_cache.is_empty() && self.get_sel_page().is_some() {
                self.build_story_page_element_layout(w, layout_cache);
            }
        });
    }

    /// The part of `EnsureStoryPageElementLayout` that builds the layout of the selected page.
    fn build_story_page_element_layout(
        &self,
        w: WindowRef,
        layout_cache: &mut Vec<LayoutCacheElement>,
    ) {
        let max_width = Self::get_available_page_content_width(w);
        let element_dist = get_height(FontSize::FS_NORMAL);

        // Make space for the header
        let mut main_y = self.get_head_height(max_width) + element_dist;

        // Current bottom of left/right column
        // Current width of left/right column, 0 indicates no content in column
        let new_column = || FloatColumn {
            y: main_y,
            ..FloatColumn::default()
        };
        let (mut left, mut right) = (new_column(), new_column());

        // Build layout
        self.story_page_elements.with(|elements| {
            for pe in elements.iter().copied() {
                let Some(element) = StoryPageElementRef::get_if_valid(pe) else {
                    continue;
                };
                let fl = Self::get_page_element_float(element);

                if fl == ElementFloat::None {
                    // Verify available width
                    let min_required_width = 10 * get_height(FontSize::FS_NORMAL);
                    let mut left_offset = left.offset(element_dist);
                    let mut right_offset = right.offset(element_dist);
                    if left_offset + right_offset + min_required_width >= max_width {
                        // Width of floats leave too little for main content, push down
                        main_y = main_y.max(left.y).max(right.y);
                        (left_offset, right_offset) = (0, 0);
                        // Do not add element_dist here, to keep together elements which were
                        // supposed to float besides each other.
                    }
                    // Determine height
                    let available_width = max_width - left_offset - right_offset;
                    let height = Self::get_page_element_height(element, available_width);
                    // Check for button that needs extra margin
                    if left_offset == 0 && right_offset == 0 && Self::is_button(element) {
                        left_offset = available_width / 5;
                        right_offset = left_offset;
                    }
                    // Position element in main column
                    layout_cache.push(LayoutCacheElement {
                        pe,
                        bounds: Rect {
                            left: left_offset,
                            top: main_y,
                            right: max_width - right_offset,
                            bottom: main_y + height,
                        },
                    });
                    main_y += height + element_dist;
                    // Clear all floats
                    main_y = main_y.max(left.y).max(right.y);
                    for column in [&mut left, &mut right] {
                        column.width = 0;
                        column.y = main_y;
                        column.floats.clear();
                    }
                } else {
                    // Prepare references to correct column
                    let column = if fl == ElementFloat::Left {
                        &mut left
                    } else {
                        &mut right
                    };
                    // Position element
                    let width = Self::get_page_element_float_width(element);
                    column.width = column.width.max(width);
                    let top = column.y;
                    column.y += Self::get_page_element_height(element, column.width);
                    let across = if fl == ElementFloat::Left {
                        (0, column.width)
                    } else {
                        (max_width - column.width, max_width)
                    };
                    column.floats.push(layout_cache.len());
                    layout_cache.push(LayoutCacheElement {
                        pe,
                        bounds: Rect {
                            left: across.0,
                            top,
                            right: across.1,
                            bottom: column.y,
                        },
                    });
                    column.y += element_dist;
                    // Update floats in column to all have the same width
                    for &index in &column.floats {
                        let bounds = &mut layout_cache[index].bounds;
                        (bounds.left, bounds.right) = across;
                    }
                }
            }
        });
    }

    /// `GetContentHeight`: get the total height of the content displayed in this window, in pixels.
    fn get_content_height(&self, w: WindowRef) -> i32 {
        self.ensure_story_page_element_layout(w);

        // The largest bottom coordinate of any element is the height of the content
        self.layout_cache.with(|layout_cache| {
            let bottoms = layout_cache.iter().map(|ce| ce.bounds.bottom);
            bottoms.fold(0, i32::max)
        })
    }

    /// `DrawActionElement`: draws a page element that is composed of a sprite to the left and a
    /// single line of text after that. These page elements are generally clickable and are thus
    /// called action elements.
    ///
    /// `y_offset` is the top of the element, `width` the width of the region available for drawing,
    /// and `line_height` the height of one line of text.
    fn draw_action_element(
        y_offset: i32,
        width: i32,
        line_height: i32,
        action_sprite: SpriteID,
        text: &[u8],
    ) {
        let (sprite_dim, _) = get_sprite_size(action_sprite, gui_zoom());
        let sprite_height = sprite_dim.height.cast_signed();
        let element_height = sprite_height.max(line_height);

        let sprite_top = y_offset + (element_height - sprite_height) / 2;
        let text_top = y_offset + (element_height - line_height) / 2;

        draw_sprite(action_sprite, PAL_NONE, 0, sprite_top, None, gui_zoom());
        let left = sprite_dim.width.cast_signed() + i32::from(widget_dimensions().frametext.left);
        draw_string(left, width, text_top, text, BLACK);
    }

    /// Draw an element that is a button, whose place on the panel is `r`.
    fn draw_button(&self, pe: StoryPageElementRef, r: Rect) {
        let dimensions = widget_dimensions();
        let tmargin = i32::from(dimensions.bevel.top) + i32::from(dimensions.frametext.top);
        let frame = if self.active_button_id.get() == pe.index() {
            FrameFlags::from_element(FrameFlag::Lowered)
        } else {
            FrameFlags::EMPTY
        };
        let bgcolour = button_data(pe).get_colour();

        let outside = Rect {
            bottom: r.bottom - 1,
            ..r
        };
        draw_frame_rect(outside, bgcolour, frame);

        draw_string(
            r.left + i32::from(dimensions.bevel.left),
            r.right - i32::from(dimensions.bevel.right),
            r.top + tmargin,
            &pe.text(),
            TextStyle {
                colour: TextColour::TC_WHITE,
                align: StringAlignment::SA_CENTER,
                ..TextStyle::DEFAULT
            },
        );
    }

    /// Draw the elements of the page that are visible, in a panel of the size `fr` that is scrolled
    /// by `scrollpos`.
    fn draw_elements(&self, fr: Rect, line_height: i32, scrollpos: i32) {
        self.layout_cache.with(|layout_cache| {
            for ce in layout_cache {
                if ce.bounds.bottom - scrollpos < fr.top {
                    continue;
                }

                let bounds = ce.bounds.translate(0, -scrollpos);
                if bounds.top > fr.bottom {
                    return;
                }

                let Some(pe) = StoryPageElementRef::get_if_valid(ce.pe) else {
                    continue;
                };
                let width = bounds.right - bounds.left;
                let draw_action = |text: &[u8]| {
                    let sprite = Self::get_page_element_sprite(pe);
                    Self::draw_action_element(bounds.top, width, line_height, sprite, text);
                };
                match pe.r#type() {
                    StoryPageElementType::SPET_TEXT => {
                        let style = TextStyle {
                            align: StringAlignment::SA_TOP.with(StringAlignment::SA_LEFT),
                            ..BLACK
                        };
                        // The original ignores whether anything was visible.
                        let _ = draw_string_multi_line_with_clipping(bounds, &pe.text(), style);
                    }

                    StoryPageElementType::SPET_GOAL => {
                        let invalid = || get_string(STR_STORY_BOOK_INVALID_GOAL_REF, []);
                        draw_action(&goal_of(pe).map_or_else(invalid, GoalRef::text));
                    }

                    StoryPageElementType::SPET_LOCATION => draw_action(&pe.text()),

                    StoryPageElementType::SPET_BUTTON_PUSH
                    | StoryPageElementType::SPET_BUTTON_TILE
                    | StoryPageElementType::SPET_BUTTON_VEHICLE => self.draw_button(pe, bounds),

                    _ => not_reached(),
                }
            }
        });
    }

    /// `OnPageElementClick`: internal event handler for when a page element is clicked.
    fn on_page_element_click(&self, w: WindowRef, pe: StoryPageElementRef) {
        match pe.r#type() {
            StoryPageElementType::SPET_TEXT => {
                // Do nothing.
            }

            StoryPageElementType::SPET_LOCATION => {
                go_to_tile(TileIndex::from_base(pe.referenced_id()));
            }

            StoryPageElementType::SPET_GOAL => show_goals_list(company_of_window(w)),

            StoryPageElementType::SPET_BUTTON_PUSH => {
                if self.active_button_id.get() != StoryPageElementID::Invalid {
                    reset_object_to_place();
                }
                self.active_button_id.set(pe.index());
                w.set_timeout();
                w.set_widget_dirty(WID_SB_PAGE_PANEL);

                post_button(TileIndex::from_base(0), pe.index(), VehicleID::Invalid);
            }

            StoryPageElementType::SPET_BUTTON_TILE => {
                self.toggle_tool(w, pe, HighLightStyle::HT_RECT);
            }

            StoryPageElementType::SPET_BUTTON_VEHICLE => {
                self.toggle_tool(w, pe, HighLightStyle::HT_VEHICLE);
            }

            _ => not_reached(),
        }
    }

    /// Take the tool of a button that asks for a tile or a vehicle, or put it away.
    fn toggle_tool(&self, w: WindowRef, pe: StoryPageElementRef, mode: HighLightStyle) {
        if self.active_button_id.get() == pe.index() {
            reset_object_to_place();
            self.active_button_id.set(StoryPageElementID::Invalid);
        } else {
            let cursor = translate_story_page_button_cursor(button_data(pe).get_cursor());
            set_object_to_place_wnd(cursor, PAL_NONE, mode, w);
            self.active_button_id.set(pe.index());
        }
        w.set_widget_dirty(WID_SB_PAGE_PANEL);
    }

    /// `UpdatePrevNextDisabledState`: updates the disabled state of the prev/next buttons.
    fn update_prev_next_disabled_state(&self, w: WindowRef) {
        let empty = self.story_pages.with(|pages| pages.is_empty());
        w.set_widget_disabled_state(WID_SB_PREV_PAGE, empty || self.is_first_page_selected());
        w.set_widget_disabled_state(WID_SB_NEXT_PAGE, empty || self.is_last_page_selected());
        w.set_widget_dirty(WID_SB_PREV_PAGE);
        w.set_widget_dirty(WID_SB_NEXT_PAGE);
    }

    /// `SetSelectedPage`: sets the selected page. `page_index` is the pool index of the page.
    fn set_selected_page(&self, w: WindowRef, page_index: StoryPageID) {
        if self.selected_page_id.get() != page_index {
            // The original compares with 0, not with `Invalid`: any tool ends, whoever has it, but
            // not that of element 0.
            if self.active_button_id.get() != StoryPageElementID::Begin {
                reset_object_to_place();
            }
            self.active_button_id.set(StoryPageElementID::Invalid);
            self.selected_page_id.set(page_index);
            self.refresh_selected_page(w);
            self.update_prev_next_disabled_state(w);
        }
    }

    /// The active button, if it is of a type. If it is not, or was deleted, the tool ends.
    fn active_button_of(
        &self,
        w: WindowRef,
        r#type: StoryPageElementType,
    ) -> Option<StoryPageElementRef> {
        let pe = StoryPageElementRef::get_if_valid(self.active_button_id.get());
        let pe = pe.filter(|pe| pe.r#type() == r#type);
        if pe.is_none() {
            reset_object_to_place();
            self.active_button_id.set(StoryPageElementID::Invalid);
            w.set_widget_dirty(WID_SB_PAGE_PANEL);
        }
        pe
    }
}

/// `StoryPage::GetIfValid(index)`.
fn page_of(index: StoryPageID) -> Option<StoryPageRef> {
    StoryPageRef::get_if_valid(index.base().into())
}

/// `Command<CMD_STORY_PAGE_BUTTON>::Post(tile, page_element_id, reference)`.
fn post_button(tile: TileIndex, page_element_id: StoryPageElementID, reference: VehicleID) {
    CmdStoryPageButton {
        tile,
        page_element_id,
        reference,
    }
    .post(StringID::from_base(0), CommandCallback::NONE);
}

impl WindowHandler for StoryBookWindow {
    fn get_widget_string(&self, w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        match widget {
            WID_SB_SEL_PAGE => {
                let title = self.get_sel_page().and_then(StoryPageRef::title);
                title.unwrap_or_else(|| self.selected_generic_title.with(Vec::clone))
            }

            WID_SB_CAPTION => {
                let company = company_of_window(w);
                if company == CompanyID::Invalid {
                    return get_string(STR_STORY_BOOK_SPECTATOR_CAPTION, []);
                }
                get_string(STR_STORY_BOOK_CAPTION, [Integer(company.base().into())])
            }

            _ => WindowRef::base_get_widget_string(stringid),
        }
    }

    fn on_paint(&self, w: WindowRef) {
        // Detect if content has changed height. This can happen if a
        // multi-line text contains eg. {COMPANY} and that company is
        // renamed.
        if w.scrollbar(WID_SB_SCROLLBAR).count() != self.get_content_height(w) {
            self.update_scrollbar_count(w);
            w.set_widget_dirty(WID_SB_SCROLLBAR);
            w.set_widget_dirty(WID_SB_PAGE_PANEL);
        }

        w.draw_widgets();
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        if widget != WID_SB_PAGE_PANEL {
            return;
        }

        let Some(page) = self.get_sel_page() else {
            return;
        };

        let fr = r.shrink(widget_dimensions().frametext);

        // Set up a clipping region for the panel.
        draw_clipped_to(fr, || {
            // Draw content (now coordinates given to Draw** are local to the new clipping region).
            let fr = fr.translate(-fr.left, -fr.top);
            let line_height = get_height(FontSize::FS_NORMAL);
            let scrollpos = w.scrollbar(WID_SB_SCROLLBAR).pos();
            let y_offset = -scrollpos;

            // Date
            if page.date() != CalendarTime::INVALID_DATE {
                let date = Integer(i64::from(page.date().base()).cast_unsigned());
                let date = get_string(STR_JUST_DATE_LONG, [date]);
                draw_string(0, fr.right, y_offset, &date, BLACK);
            }

            // Title
            let title = get_string(STR_STORY_BOOK_TITLE, [String(&self.page_title(page))]);
            let below_date = Rect {
                left: 0,
                top: y_offset + line_height,
                ..fr
            };
            let centred = TextStyle {
                align: StringAlignment::SA_TOP.with(StringAlignment::SA_HOR_CENTER),
                ..BLACK
            };
            draw_string_multi_line(below_date, &title, centred);

            // Page elements
            self.ensure_story_page_element_layout(w);
            self.draw_elements(fr, line_height, scrollpos);
        });
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        let mut d = Dimension {
            width: 0,
            height: get_height(FontSize::FS_NORMAL).cast_unsigned(),
        };

        match widget {
            WID_SB_SEL_PAGE => {
                // Get max title width.
                self.story_pages.with(|pages| {
                    for &s in pages.iter() {
                        let title = page_of(s).and_then(StoryPageRef::title);
                        let title =
                            title.unwrap_or_else(|| self.selected_generic_title.with(Vec::clone));
                        let title_d = get_string_bounding_box(&title, FontSize::FS_NORMAL);
                        d.width = d.width.max(title_d.width);
                    }
                });

                d.width += size.padding.width;
                d.height += size.padding.height;
                size.size = maxdim(size.size, d);
            }

            WID_SB_PAGE_PANEL => {
                d.height *= 5;
                d.height += size.padding.height + widget_dimensions().frametext.vertical();
                size.size = maxdim(size.size, d);
            }

            _ => {}
        }
    }

    fn on_resize(&self, w: WindowRef) {
        self.invalidate_story_page_element_layout();
        w.scrollbar(WID_SB_SCROLLBAR).set_capacity_from_widget(
            w,
            WID_SB_PAGE_PANEL,
            widget_dimensions().frametext.vertical().cast_signed(),
        );
        self.update_scrollbar_count(w);
    }

    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, _click_count: i32) {
        match widget {
            WID_SB_SEL_PAGE => {
                let list = self.build_drop_down_list();
                if !list.is_empty() {
                    // The entry with the index of the selected page, or none.
                    let count = self.story_pages.with(|pages| pages.len());
                    let selected = self.get_sel_page_num().unwrap_or(count);
                    let selected = i32::try_from(selected).expect("a pool has at most 64000 pages");

                    let options = DropDownOptions::EMPTY;
                    show_drop_down_list(w, list, selected, widget, 0, options);
                }
            }

            WID_SB_PREV_PAGE => self.select_prev_page(w),

            WID_SB_NEXT_PAGE => self.select_next_page(w),

            WID_SB_PAGE_PANEL => {
                let clicked_y = w.scrollbar(WID_SB_SCROLLBAR).get_scrolled_row_from_widget(
                    pt.y,
                    w,
                    WID_SB_PAGE_PANEL,
                    widget_dimensions().frametext.top.into(),
                    -1,
                );
                self.ensure_story_page_element_layout(w);

                let clicked = self.layout_cache.with(|layout_cache| {
                    let mut elements = layout_cache.iter();
                    let clicked = elements.find(|ce| {
                        (ce.bounds.top..ce.bounds.bottom).contains(&clicked_y)
                            && (ce.bounds.left..ce.bounds.right).contains(&pt.x)
                    });
                    clicked.map(|ce| ce.pe)
                });
                if let Some(pe) = clicked.and_then(StoryPageElementRef::get_if_valid) {
                    self.on_page_element_click(w, pe);
                }
            }

            _ => {}
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "static_cast<StoryPageID>(index) (story_gui.cpp)"
    )]
    fn on_dropdown_select(&self, w: WindowRef, widget: WidgetID, index: i32, _click_result: i32) {
        if widget != WID_SB_SEL_PAGE {
            return;
        }

        // index (which is set in build_drop_down_list) is the page id.
        self.set_selected_page(w, StoryPageID::from_base(index as u16));
    }

    /// `data` is -1 to rebuild the page list and refresh the current page, or the ID of the page
    /// that needs to be refreshed. If it is not the current page, nothing happens.
    fn on_invalidate_data(&self, w: WindowRef, data: i32, gui_scope: bool) {
        if !gui_scope {
            return;
        }

        // If added/removed page, force rebuild. Sort order never change so just a
        // re-sort is never needed.
        if data == -1 {
            self.story_pages.with_mut(GUIList::force_rebuild);
            self.build_story_page_list(w);

            // Was the last page removed?
            let first = self.story_pages.with(|pages| pages.first().copied());
            if first.is_none() {
                self.selected_generic_title.with_mut(Vec::clear);
            }

            // Verify page selection.
            if self.get_sel_page().is_none() {
                self.selected_page_id.set(StoryPageID::Invalid);
            }
            if let Some(first) = first
                && self.selected_page_id.get() == StoryPageID::Invalid
            {
                // No page is selected, but there exist at least one available.
                // => Select first page.
                self.set_selected_page(w, first);
            }

            w.set_widget_disabled_state(WID_SB_SEL_PAGE, first.is_none());
            w.set_widget_dirty(WID_SB_SEL_PAGE);
            self.update_prev_next_disabled_state(w);
        } else if data >= 0 && i32::from(self.selected_page_id.get().base()) == data {
            self.refresh_selected_page(w);
        }
    }

    fn on_timeout(&self, w: WindowRef) {
        self.active_button_id.set(StoryPageElementID::Invalid);
        w.set_widget_dirty(WID_SB_PAGE_PANEL);
    }

    fn on_place_object(&self, w: WindowRef, _pt: Point, tile: TileIndex) {
        if let Some(pe) = self.active_button_of(w, StoryPageElementType::SPET_BUTTON_TILE) {
            post_button(tile, pe.index(), VehicleID::Invalid);
            reset_object_to_place();
        }
    }

    fn on_vehicle_select(&self, w: WindowRef, v: VehicleID) -> bool {
        let Some(pe) = self.active_button_of(w, StoryPageElementType::SPET_BUTTON_VEHICLE) else {
            return false;
        };

        // Check that the vehicle matches the requested type
        let wanted_vehtype = button_data(pe).get_vehicle_type();
        if wanted_vehtype != VehicleType::VEH_INVALID
            && wanted_vehtype != VehicleRef::get(v).r#type()
        {
            return false;
        }

        post_button(TileIndex::from_base(0), pe.index(), v);
        reset_object_to_place();
        true
    }

    fn on_place_object_abort(&self, w: WindowRef) {
        self.active_button_id.set(StoryPageElementID::Invalid);
        w.set_widget_dirty(WID_SB_PAGE_PANEL);
    }
}

/// `_nested_story_book_widgets`.
#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_STORY_BOOK_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_BROWN),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_BROWN, WID_SB_CAPTION),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_BROWN),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_BROWN, WID_SB_PAGE_PANEL), set_resize(1, 1), set_scrollbar(WID_SB_SCROLLBAR), end_container(),
        nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_BROWN, WID_SB_SCROLLBAR),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_BROWN, WID_SB_PREV_PAGE), set_minimal_size(100, 0), set_fill(0, 0), set_string_tip(STR_STORY_BOOK_PREV_PAGE, STR_STORY_BOOK_PREV_PAGE_TOOLTIP),
        nwidget_id(WidgetType::NWID_BUTTON_DROPDOWN, Colours::COLOUR_BROWN, WID_SB_SEL_PAGE), set_minimal_size(93, 12), set_fill(1, 0),
                                                set_tool_tip(STR_STORY_BOOK_SEL_PAGE_TOOLTIP), set_resize(1, 0),
        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_BROWN, WID_SB_NEXT_PAGE), set_minimal_size(100, 0), set_fill(0, 0), set_string_tip(STR_STORY_BOOK_NEXT_PAGE, STR_STORY_BOOK_NEXT_PAGE_TOOLTIP),
        nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_BROWN),
    end_container(),
];

/// `_story_book_desc`.
pub(crate) static STORY_BOOK_DESC: RustWindowDesc =
    book_desc(WindowPosition::WDP_AUTO, "view_story");

/// `_story_book_gs_desc`.
pub(crate) static STORY_BOOK_GS_DESC: RustWindowDesc =
    book_desc(WindowPosition::WDP_CENTER, "view_story_gs");

/// The description of a story book that the player opens, or a game script.
const fn book_desc(default_pos: WindowPosition, ini_key: &'static str) -> RustWindowDesc {
    RustWindowDesc::new(
        default_pos,
        ini_key,
        (400, 300),
        WindowClass::WC_STORY_BOOK,
        WindowClass::WC_NONE,
        WindowDefaultFlags::EMPTY,
        NESTED_STORY_BOOK_WIDGETS,
    )
}

/// `TranslateStoryPageButtonCursor`.
fn translate_story_page_button_cursor(cursor: StoryPageButtonCursor) -> CursorID {
    use StoryPageButtonCursor as Cursor;
    match cursor {
        Cursor::SPBC_MOUSE => SPR_CURSOR_MOUSE,
        Cursor::SPBC_ZZZ => SPR_CURSOR_ZZZ,
        Cursor::SPBC_BUOY => SPR_CURSOR_BUOY,
        Cursor::SPBC_HQ => SPR_CURSOR_HQ,
        Cursor::SPBC_SHIP_DEPOT => SPR_CURSOR_SHIP_DEPOT,
        Cursor::SPBC_SIGN => SPR_CURSOR_SIGN,
        Cursor::SPBC_TREE => SPR_CURSOR_TREE,
        Cursor::SPBC_BUY_LAND => SPR_CURSOR_BUY_LAND,
        Cursor::SPBC_LEVEL_LAND => SPR_CURSOR_LEVEL_LAND,
        Cursor::SPBC_TOWN => SPR_CURSOR_TOWN,
        Cursor::SPBC_INDUSTRY => SPR_CURSOR_INDUSTRY,
        Cursor::SPBC_ROCKY_AREA => SPR_CURSOR_ROCKY_AREA,
        Cursor::SPBC_DESERT => SPR_CURSOR_DESERT,
        Cursor::SPBC_TRANSMITTER => SPR_CURSOR_TRANSMITTER,
        Cursor::SPBC_AIRPORT => SPR_CURSOR_AIRPORT,
        Cursor::SPBC_DOCK => SPR_CURSOR_DOCK,
        Cursor::SPBC_CANAL => SPR_CURSOR_CANAL,
        Cursor::SPBC_LOCK => SPR_CURSOR_LOCK,
        Cursor::SPBC_RIVER => SPR_CURSOR_RIVER,
        Cursor::SPBC_AQUEDUCT => SPR_CURSOR_AQUEDUCT,
        Cursor::SPBC_BRIDGE => SPR_CURSOR_BRIDGE,
        Cursor::SPBC_RAIL_STATION => SPR_CURSOR_RAIL_STATION,
        Cursor::SPBC_TUNNEL_RAIL => SPR_CURSOR_TUNNEL_RAIL,
        Cursor::SPBC_TUNNEL_ELRAIL => SPR_CURSOR_TUNNEL_ELRAIL,
        Cursor::SPBC_TUNNEL_MONO => SPR_CURSOR_TUNNEL_MONO,
        Cursor::SPBC_TUNNEL_MAGLEV => SPR_CURSOR_TUNNEL_MAGLEV,
        Cursor::SPBC_AUTORAIL => SPR_CURSOR_AUTORAIL,
        Cursor::SPBC_AUTOELRAIL => SPR_CURSOR_AUTOELRAIL,
        Cursor::SPBC_AUTOMONO => SPR_CURSOR_AUTOMONO,
        Cursor::SPBC_AUTOMAGLEV => SPR_CURSOR_AUTOMAGLEV,
        Cursor::SPBC_WAYPOINT => SPR_CURSOR_WAYPOINT,
        Cursor::SPBC_RAIL_DEPOT => SPR_CURSOR_RAIL_DEPOT,
        Cursor::SPBC_ELRAIL_DEPOT => SPR_CURSOR_ELRAIL_DEPOT,
        Cursor::SPBC_MONO_DEPOT => SPR_CURSOR_MONO_DEPOT,
        Cursor::SPBC_MAGLEV_DEPOT => SPR_CURSOR_MAGLEV_DEPOT,
        Cursor::SPBC_CONVERT_RAIL => SPR_CURSOR_CONVERT_RAIL,
        Cursor::SPBC_CONVERT_ELRAIL => SPR_CURSOR_CONVERT_ELRAIL,
        Cursor::SPBC_CONVERT_MONO => SPR_CURSOR_CONVERT_MONO,
        Cursor::SPBC_CONVERT_MAGLEV => SPR_CURSOR_CONVERT_MAGLEV,
        Cursor::SPBC_AUTOROAD => SPR_CURSOR_AUTOROAD,
        Cursor::SPBC_AUTOTRAM => SPR_CURSOR_AUTOTRAM,
        Cursor::SPBC_ROAD_DEPOT => SPR_CURSOR_ROAD_DEPOT,
        Cursor::SPBC_BUS_STATION => SPR_CURSOR_BUS_STATION,
        Cursor::SPBC_TRUCK_STATION => SPR_CURSOR_TRUCK_STATION,
        Cursor::SPBC_ROAD_TUNNEL => SPR_CURSOR_ROAD_TUNNEL,
        Cursor::SPBC_CLONE_TRAIN => SPR_CURSOR_CLONE_TRAIN,
        Cursor::SPBC_CLONE_ROADVEH => SPR_CURSOR_CLONE_ROADVEH,
        Cursor::SPBC_CLONE_SHIP => SPR_CURSOR_CLONE_SHIP,
        Cursor::SPBC_CLONE_AIRPLANE => SPR_CURSOR_CLONE_AIRPLANE,
        Cursor::SPBC_DEMOLISH => ANIMCURSOR_DEMOLISH,
        Cursor::SPBC_LOWERLAND => ANIMCURSOR_LOWERLAND,
        Cursor::SPBC_RAISELAND => ANIMCURSOR_RAISELAND,
        Cursor::SPBC_PICKSTATION => ANIMCURSOR_PICKSTATION,
        Cursor::SPBC_BUILDSIGNALS => ANIMCURSOR_BUILDSIGNALS,
        // SPBC_QUERY is one of these.
        _ => SPR_CURSOR_QUERY,
    }
}

/// `ShowStoryBook`: raise or create the story book window for `company`, at page `page_id`.
///
/// `company` is the 'owner' of the story book, and may be `CompanyID::Invalid`. `page_id` is the
/// page to open, and may be `StoryPageID::Invalid`. `centered` is whether to open the window
/// centered.
pub(crate) fn show_story_book(mut company: CompanyID, page_id: StoryPageID, centered: bool) {
    if !is_valid_company(company) {
        company = CompanyID::Invalid;
    }

    let desc = if centered {
        &STORY_BOOK_GS_DESC
    } else {
        &STORY_BOOK_DESC
    };
    let number = WindowNumber::from(company);
    let opened =
        allocate_window_desc_front(desc, number, |number| StoryBookWindow::open(desc, number));
    if page_id != StoryPageID::Invalid {
        let w = opened.or_else(|| find_window_by_id(WindowClass::WC_STORY_BOOK, number));
        let w = w.expect("the book is open now");
        w.with_state(|this: &StoryBookWindow| this.set_selected_page(w, page_id));
    }
}
