/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The components, which no window shows until its owner ports it: their sizes, clicks and pixels,
//! worked out from the bodies of `dropdown_common_type.h`. Each test has a process of its own.

use super::*;
use crate::dropdown_func::{
    make_drop_down_list_checked_item, make_drop_down_list_divider_item,
    make_drop_down_list_icon_item, make_drop_down_list_string_item,
};
use crate::fontcache::spritefontcache::set_unicode_glyph;
use crate::gfx_func::load_string_width_table;
use crate::gfx_func::screen::{replace_cur_dpi, screen_address};
use crate::gfx_type::{DrawPixelInfo, FontSizes, SpriteType};
use crate::gfxinit::testing::{bind_blitters, install_default, select};
use crate::language::testing::{install_strings, set_right_to_left};
use crate::palette::openttd_rust_set_colour_gradient;
use crate::spritecache::testing::set_sprite;
use crate::sprites::{PAL_NONE, SPR_ARROW_LEFT, SPR_ARROW_RIGHT};
use crate::window_gui::setup_widget_dimensions;
use crate::zoom_type::ZoomLevel;
use std::collections::BTreeMap;

/// The row of an item, and the part for its content.
const FULL: Rect = Rect {
    left: 0,
    top: 0,
    right: 99,
    bottom: 11,
};
const CONTENT: Rect = Rect {
    left: 2,
    right: 97,
    ..FULL
};
const ICON: SpriteID = 60;
/// The palette index of the icon's pixels.
const ICON_INDEX: u8 = 50;

/// A sprite of one colour. A unit is a pixel of a font, and a fourth of one of any other sprite.
fn load(id: SpriteID, tp: SpriteType, (width, height): (u16, u16), index: u8) {
    let mut data: Vec<u8> = [height, width, 0, 0]
        .into_iter()
        .flat_map(u16::to_ne_bytes)
        .collect();
    data.resize(data.len() + usize::from(width) * usize::from(height), index);
    set_sprite(id, tp, 1, &data);
}

/// The palette index that the tests give a shade of a colour.
fn shade(colour: Colours, shade: ColourShade) -> u8 {
    100 + colour.to_underlying() * 8 + shade.to_underlying()
}

/// A letter `a` of 10 by 4 pixels, `A` of 5 in the small font, which leaves a pixel behind it, a checkmark of 7, an icon of 3 by 2,
/// and a toggle of 20 by 9.
#[expect(unsafe_code, reason = "stores to the process-wide screen")]
fn install() {
    install_default();
    bind_blitters(false, false);
    select("8bpp-simple");
    // Rectangles go by the pitch of the screen, sprites by that of what is drawn on.
    // SAFETY: One test uses the screen of its process, and no borrow of it exists.
    unsafe { (*screen_address()).pitch = 100 };
    let (normal, small) = (FontSize::FS_NORMAL, FontSize::FS_SMALL);
    for (id, fs, letter, width) in [
        (50, normal, b'a', 10),
        (51, normal, b'c', 7),
        (52, small, b'A', 5),
        (53, normal, b'?', 1),
        (54, small, b'?', 1),
    ] {
        load(id, SpriteType::Font, (width, 4), 1);
        set_unicode_glyph(fs, letter.into(), id);
    }
    load(ICON, SpriteType::Normal, (12, 8), ICON_INDEX);
    for arrow in [SPR_ARROW_LEFT, SPR_ARROW_RIGHT] {
        load(arrow, SpriteType::Normal, (16, 20), ICON_INDEX);
    }
    load_string_width_table(FontSizes::from_element(normal).set(small));
    install_strings(&[(STR_JUST_CHECKMARK, b"c".to_vec())]);
    setup_widget_dimensions();
    for colour in (0..Colours::COLOUR_END.to_underlying()).map(Colours::from_underlying) {
        for s in [
            ColourShade::SHADE_DARKER,
            ColourShade::SHADE_DARK,
            ColourShade::SHADE_NORMAL,
            ColourShade::SHADE_LIGHT,
            ColourShade::SHADE_LIGHTER,
            ColourShade::SHADE_LIGHTEST,
        ] {
            openttd_rust_set_colour_gradient(colour, s, shade(colour, s));
        }
    }
}

fn text(value: i32) -> DropDownListStringItem {
    make_drop_down_list_string_item(b"aa".to_vec(), value, false, false)
}

/// The base of the ends: a base whose click result says where its rectangle begins.
struct Probe(DropDownListItemRecord);
impl DropDownListItem for Probe {
    fn record(&self) -> &DropDownListItemRecord {
        &self.0
    }
    fn selectable(&self) -> bool {
        true
    }
    fn height(&self) -> u32 {
        1
    }
    fn width(&self) -> u32 {
        1000
    }
    fn on_click(&self, r: Rect, _pt: Point) -> i32 {
        r.left * 1000 + r.right
    }
    fn draw(&self, _full: Rect, _r: Rect, _sel: bool, _click_result: i32, _bg_colour: Colours) {}
}
const PROBE: Probe = Probe(DropDownListItemRecord::new(0, false, false));

const TOGGLE: (i32, Colours, Colours) = (7, Colours::COLOUR_YELLOW, Colours::COLOUR_GREY);

fn toggle<B>(on: bool, base: B) -> DropDownToggle<B> {
    let (click, button, background) = TOGGLE;
    DropDownToggle::new(on, click, button, background, base)
}

/// The width and height of each component, whether it can be chosen, and what it leaves to its base
/// from either side: `left * 1000 + right`.
#[test]
fn each_component_adds_its_size_and_leaves_the_rest_to_its_base() {
    install();
    let bounds = Dimension {
        width: 7,
        height: 14,
    };
    let string = |str: &[u8]| str.to_vec();
    let items: [(&str, Box<dyn DropDownListItem>, (u32, u32, bool), i32, i32); 15] = [
        (
            "divider",
            Box::new(DropDownDivider::<_>::new(PROBE)),
            (1000, 10, false),
            2097,
            2097,
        ),
        (
            "string",
            Box::new(DropDownString::<_>::new(string(b"aa"), PROBE)),
            (1020, 10, true),
            22_097,
            2077,
        ),
        (
            "small string at the end",
            Box::new(DropDownString::<_, FS_SMALL, true>::new(
                string(b"A"),
                PROBE,
            )),
            (1006, 6, true),
            2091,
            8097,
        ),
        (
            "icon",
            Box::new(DropDownIcon::<_>::new(ICON, PAL_NONE, PROBE)),
            (1005, 2, true),
            7097,
            2092,
        ),
        (
            "icon at the end",
            Box::new(DropDownIcon::<_, true>::new(ICON, PAL_NONE, PROBE)),
            (1005, 2, true),
            2092,
            7097,
        ),
        (
            "icon in bounds",
            Box::new(DropDownIcon::<_>::with_bounds(
                bounds, ICON, PAL_NONE, PROBE,
            )),
            (1009, 14, true),
            11_097,
            2088,
        ),
        (
            "check",
            Box::new(DropDownCheck::<_>::new(false, PROBE)),
            (1013, 10, true),
            15_097,
            2084,
        ),
        (
            "check at the end",
            Box::new(DropDownCheck::<_, true>::new(true, PROBE)),
            (1013, 10, true),
            2084,
            15_097,
        ),
        (
            "toggle",
            Box::new(toggle(true, PROBE)),
            (1026, 11, true),
            28_097,
            2071,
        ),
        (
            "indent",
            Box::new(DropDownIndent::<_>::new(3, PROBE)),
            (1030, 1, true),
            32_097,
            2067,
        ),
        (
            "indent at the end",
            Box::new(DropDownIndent::<_, true>::new(3, PROBE)),
            (1030, 1, true),
            2067,
            32_097,
        ),
        (
            "spacer",
            Box::new(DropDownSpacer::<_>::new(PROBE)),
            (1006, 1, true),
            8097,
            2091,
        ),
        (
            "spacer at the end",
            Box::new(DropDownSpacer::<_, true>::new(PROBE)),
            (1006, 1, true),
            2091,
            8097,
        ),
        (
            "unselectable",
            Box::new(DropDownUnselectable::new(PROBE)),
            (1000, 1, false),
            2097,
            2097,
        ),
        (
            "item",
            Box::new(DropDownListItemRecord::new(5, true, false)),
            (0, 0, true),
            -1,
            -1,
        ),
    ];
    // Outside of the toggle, which is 20 wide at the start and in rows 1 to 9.
    let middle = Point { x: 50, y: 5 };
    for (name, item, (width, height, selectable), left_to_right, _) in &items {
        assert_eq!((item.width(), item.height()), (*width, *height), "{name}");
        assert_eq!(item.selectable(), *selectable, "{name}");
        assert_eq!(item.on_click(CONTENT, middle), *left_to_right, "{name}");
    }
    let toggle = toggle(false, DropDownListItemRecord::new(5, false, false));
    let clicks =
        |points: [(i32, i32); 5]| points.map(|(x, y)| toggle.on_click(CONTENT, Point { x, y }));
    let points = [(2, 1), (21, 9), (22, 5), (5, 0), (5, 10)];
    assert_eq!(clicks(points), [7, 7, -1, -1, -1]);

    set_right_to_left();
    for (name, item, _, _, right_to_left) in &items {
        assert_eq!(item.on_click(CONTENT, middle), *right_to_left, "{name}");
    }
    let points = [(78, 1), (97, 9), (77, 5), (90, 0), (90, 10)];
    assert_eq!(clicks(points), [7, 7, -1, -1, -1]);
}

/// The common items give the window their value.
#[test]
fn the_common_items_have_the_size_of_their_parts() {
    install();
    let icon = (ICON, PAL_NONE);
    let string = || b"aa".to_vec();
    let items: [(Box<dyn DropDownListItem>, _); 4] = [
        (Box::new(make_drop_down_list_divider_item()), (-1, 0, 10)),
        (Box::new(text(3)), (3, 20, 10)),
        (
            Box::new(make_drop_down_list_icon_item(
                None,
                icon,
                string(),
                4,
                false,
                false,
            )),
            (4, 25, 10),
        ),
        (
            Box::new(make_drop_down_list_checked_item(
                true,
                string(),
                5,
                false,
                false,
                2,
            )),
            (5, 53, 10),
        ),
    ];
    for (item, expected) in &items {
        let result = item.record().result;
        assert_eq!((result, item.width(), item.height()), *expected);
    }
}

/// `std::sort` by `NatSortFunc`: without a collator, which no test has, case does not count. Items with
/// equal names have the order of `std::sort`, which for up to 16 elements is their own.
#[test]
fn strings_sort_by_their_names() {
    install();
    let item = |str: &str, value| {
        make_drop_down_list_string_item(str.as_bytes().to_vec(), value, false, false)
    };
    let names = ["c", "a", "b", "a", "B", "a"];
    let items = (0..).zip(names).map(|(value, str)| item(str, value));
    let sorted = DropDownListStringItem::sort_naturally(items.collect());
    let order: Vec<_> = sorted.iter().map(|item| item.record().result).collect();
    assert_eq!(order, [1, 3, 5, 2, 4, 0]);
}

/// The left, top, right and bottom pixel of each colour on the screen, by its palette index.
type Drawn = BTreeMap<u8, (i32, i32, i32, i32)>;

/// Draw an item on an empty screen.
fn drawn(item: &dyn DropDownListItem, sel: bool) -> Drawn {
    let mut pixels = vec![0u8; 1200];
    let mut dpi = DrawPixelInfo {
        dst_ptr: pixels.as_mut_ptr().cast(),
        left: 0,
        top: 0,
        width: 100,
        height: 12,
        pitch: 100,
        zoom: ZoomLevel::Min,
    };
    let old = replace_cur_dpi(&raw mut dpi);
    item.draw(FULL, CONTENT, sel, -1, Colours::COLOUR_ORANGE);
    replace_cur_dpi(old);

    let mut drawn = Drawn::new();
    for (&index, place) in pixels.iter().zip(0..) {
        let (x, y) = (place % 100, place / 100);
        if index != 0 {
            let area = drawn.entry(index).or_insert((x, y, x, y));
            *area = (area.0.min(x), area.1.min(y), area.2.max(x), area.3.max(y));
        }
    }
    drawn
}

const BLACK: u8 = 1;
const GREY: u8 = 6;
const SILVER: u8 = 12;
const WHITE: u8 = 15;

/// What each component draws, plain in both directions. The letters begin in row 1, as a line of 10
/// pixels is centred in 12, and take 4 rows.
#[test]
fn each_component_draws_in_its_place() {
    install();
    let orange = |s| shade(Colours::COLOUR_ORANGE, s);
    let bounds = Dimension {
        width: 7,
        height: 4,
    };
    let icon =
        |dim| make_drop_down_list_icon_item(dim, (ICON, PAL_NONE), b"aa".to_vec(), 0, false, false);
    let check =
        |checked| make_drop_down_list_checked_item(checked, b"aa".to_vec(), 0, false, false, 1);
    let line = |left, right| (left, 1, right, 4);
    let dark = orange(ColourShade::SHADE_DARK);
    let lightest = orange(ColourShade::SHADE_LIGHTEST);
    let light = orange(ColourShade::SHADE_LIGHT);
    let divider = vec![(dark, (0, 5, 99, 5)), (lightest, (0, 6, 99, 6))];

    let items: [(&str, Box<dyn DropDownListItem>, Vec<_>, Vec<_>); 9] = [
        (
            "string",
            Box::new(text(0)),
            vec![(BLACK, line(2, 21))],
            vec![(BLACK, line(78, 97))],
        ),
        (
            "small string at the end",
            Box::new(DropDownString::<_, FS_SMALL, true>::new(
                b"A".to_vec(),
                DropDownListItemRecord::new(0, false, false),
            )),
            vec![(BLACK, (92, 3, 96, 6))],
            vec![(BLACK, (2, 3, 6, 6))],
        ),
        (
            "icon",
            Box::new(icon(None)),
            vec![(BLACK, line(7, 26)), (ICON_INDEX, (2, 5, 4, 6))],
            vec![(BLACK, line(73, 92)), (ICON_INDEX, (95, 5, 97, 6))],
        ),
        (
            "icon in bounds",
            Box::new(icon(Some(bounds))),
            vec![(BLACK, line(11, 30)), (ICON_INDEX, (4, 5, 6, 6))],
            vec![(BLACK, line(69, 88)), (ICON_INDEX, (93, 5, 95, 6))],
        ),
        // From the left of the checkmark to the right of the text.
        (
            "checked",
            Box::new(check(true)),
            vec![(BLACK, line(12, 44))],
            vec![(BLACK, line(55, 87))],
        ),
        (
            "not checked",
            Box::new(check(false)),
            vec![(BLACK, line(25, 44))],
            vec![(BLACK, line(55, 74))],
        ),
        (
            "spacer",
            Box::new(DropDownSpacer::<_>::new(text(0))),
            vec![(BLACK, line(8, 27))],
            vec![(BLACK, line(72, 91))],
        ),
        (
            "divider",
            Box::new(make_drop_down_list_divider_item()),
            divider.clone(),
            divider,
        ),
        // Every second pixel of the row.
        (
            "masked",
            Box::new(make_drop_down_list_string_item(
                b"aa".to_vec(),
                0,
                true,
                false,
            )),
            vec![(BLACK, line(2, 21)), (light, (0, 0, 99, 11))],
            vec![(BLACK, line(78, 97)), (light, (0, 0, 99, 11))],
        ),
    ];
    for (name, item, left_to_right, _) in &items {
        let expected = left_to_right.iter().copied().collect();
        assert_eq!(drawn(item.as_ref(), false), expected, "{name}");
    }
    set_right_to_left();
    for (name, item, _, right_to_left) in &items {
        let expected = right_to_left.iter().copied().collect();
        assert_eq!(drawn(item.as_ref(), false), expected, "{name}");
    }
}

/// The colour of the text of an item, by whether it is shaded and selected.
#[test]
fn a_selected_or_shaded_item_has_another_colour() {
    install();
    for (shaded, sel, colour) in [
        (false, false, BLACK),
        (false, true, WHITE),
        (true, false, GREY),
        (true, true, SILVER),
    ] {
        let item = make_drop_down_list_checked_item(true, b"aa".to_vec(), 0, false, shaded, 0);
        let expected = Drawn::from([(colour, (2, 1, 34, 4))]);
        assert_eq!(
            drawn(&item, sel),
            expected,
            "shaded {shaded}, selected {sel}"
        );
    }
}

/// The toggle is a lowered frame of 20 by 9 pixels in the middle of the row, green when it is on.
/// Its button, a third of that width, covers the right of it when it is on, or the left from right
/// to left. The dark edge of the frame is what is left of its top and left sides.
#[test]
fn a_toggle_shows_its_state() {
    install();
    let (_, button, background) = TOGGLE;
    let seen = |on: bool, frame: Colours| {
        let drawn = drawn(&toggle(on, text(0)), false);
        let edge = shade(frame, ColourShade::SHADE_DARK);
        let interior = shade(button, ColourShade::SHADE_LIGHT);
        [BLACK, edge, interior].map(|index| drawn[&index])
    };
    let green = Colours::COLOUR_GREEN;
    let line = (28, 1, 47, 4);
    let off = seen(false, background);
    assert_eq!(off, [line, (8, 1, 21, 1), (3, 2, 6, 8)]);
    let on = seen(true, green);
    assert_eq!(on, [line, (2, 1, 15, 9), (17, 2, 20, 8)]);

    set_right_to_left();
    let line = (52, 1, 71, 4);
    let off = seen(false, background);
    assert_eq!(off, [line, (78, 1, 91, 9), (93, 2, 96, 8)]);
    let on = seen(true, green);
    assert_eq!(on, [line, (84, 1, 97, 1), (79, 2, 82, 8)]);
}
