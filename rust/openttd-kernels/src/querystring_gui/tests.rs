/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Where the caret of an edit box stands in its window, which only the driver of Windows asks. The
//! expected places are worked out from the original's `misc_gui.cpp`, with characters of 10 pixels.
//! The test has a process of its own.

use super::QueryString;
use crate::geometry_type::{Point, Rect};
use crate::gfx_type::{Colours, SpriteType, WindowKeyCodes};
use crate::language::testing::set_right_to_left;
use crate::spritecache::testing::set_sprite;
use crate::sprites::{SPR_IMG_DELETE_LEFT, SPR_IMG_DELETE_RIGHT};
use crate::table::strings::STR_NULL;
use crate::textbuf_type::tests::install_font;
use crate::widget_type::{WidgetData, WidgetRecord, WidgetRef, WidgetType};
use crate::window_func::testing::{NO_HANDLER, open_window};
use crate::window_gui::WindowRef;
use crate::window_gui::testing::install_unscaled_dimensions;
use crate::window_type::{WidgetID, WindowClass, WindowNumber};

const EDIT_BOX: WidgetID = 0;

/// A window with an edit box of 64 by 12 pixels at 10, 20, which has the focus. The button that
/// deletes the text is 10 pixels wide, so 50 are left for the text and its caret.
#[expect(unsafe_code, reason = "gives a window of this test its widget")]
fn open() -> WindowRef {
    let nowhere = Rect {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    let number = WindowNumber::from_base(0);
    let w = open_window(WindowClass::WC_NONE, number, nowhere, None, &NO_HANDLER);
    let edit_box = WidgetRef::make(WidgetRecord::leaf(
        WidgetType::WWT_EDITBOX,
        Colours::COLOUR_GREY,
        EDIT_BOX,
        WidgetData::NONE,
        STR_NULL,
    ));
    edit_box.set_pos_x(10);
    edit_box.set_pos_y(20);
    edit_box.set_current_x(64);
    edit_box.set_current_y(12);
    // SAFETY: The window is open.
    edit_box.fill_widget_lookup(unsafe { &raw mut (*w.as_ptr()).widget_lookup });
    w.set_nested_focus(Some(edit_box));
    w
}

#[test]
fn the_caret_stands_where_the_text_is_scrolled_to() {
    install_font("a_?");
    install_unscaled_dimensions();
    // The image of the button is 8 pixels wide, and a sprite has four times as many.
    let button: Vec<u8> = [32u16, 32, 0, 0]
        .into_iter()
        .flat_map(u16::to_ne_bytes)
        .collect();
    for sprite in [SPR_IMG_DELETE_LEFT, SPR_IMG_DELETE_RIGHT] {
        set_sprite(sprite, SpriteType::Normal, 1, &button);
    }
    let w = open();
    assert_eq!(w.base_get_caret_position(), Point { x: 0, y: 0 });

    let query = QueryString::new(20, 20);
    w.set_query_string_entry(EDIT_BOX, query.0.0.as_ptr());
    // The caret at the end, after four steps back, and at the start.
    let positions = |text: &[u8], back: WindowKeyCodes| {
        query.assign(text);
        let position = || w.base_get_caret_position();
        let end = position();
        for _ in 0..4 {
            query.with_text(|text| text.move_pos(back));
        }
        let middle = position();
        query.with_text(|text| text.move_pos(WindowKeyCodes::WKC_HOME));
        [end, middle, position()].map(|pt| (pt.x, pt.y))
    };
    let left = WindowKeyCodes::WKC_LEFT;
    assert_eq!(positions(b"aa", left), [(32, 21), (12, 21), (12, 21)]);
    let scrolled = [(52, 21), (37, 21), (12, 21)];
    assert_eq!(positions(b"aaaaaaaa", left), scrolled);

    // From right to left the button is at the left. The caret stands at the right edge of its
    // character, and at the end at the left of all, and the right arrow leads back.
    set_right_to_left();
    let right = WindowKeyCodes::WKC_RIGHT;
    assert_eq!(positions(b"aa", right), [(22, 21), (31, 21), (31, 21)]);
    let scrolled = [(22, 21), (47, 21), (31, 21)];
    assert_eq!(positions(b"aaaaaaaa", right), scrolled);
}
