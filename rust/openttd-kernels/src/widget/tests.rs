/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! What no scenario reaches of the widgets: freeing them, the keys that move through a list, clicks
//! on a button with a drop-down, texts that need a wider widget, and scrolling in the directions
//! that no window of the scenarios uses.

use super::custom::{CustomWidgetClass, make_custom_widget};
use super::*;
use crate::fontcache::spritefontcache::set_unicode_glyph;
use crate::gfx_func::load_string_width_table;
use crate::gfx_type::{FontSizes, SpriteType, WindowKeyCodes};
use crate::gfxinit::testing::install_default;
use crate::language::testing::set_right_to_left;
use crate::spritecache::testing::set_sprite;
use crate::test_alloc::frees_during;
use crate::widget_type::ScrollbarRef;
use crate::window_gui::WindowRecord;
use crate::window_type::EventState;
use std::sync::atomic::{AtomicUsize, Ordering};

/// How often a widget of a class of a window file was destroyed.
static DESTROYED: AtomicUsize = AtomicUsize::new(0);

/// The C++ destructor of such a class: it clears the record and frees its own memory, here a box.
#[expect(unsafe_code, reason = "frees the box that `tree` made")]
extern "C" fn destroy(nwid: *mut WidgetRecord) {
    DESTROYED.fetch_add(1, Ordering::Relaxed);
    let widget = WidgetRef::from_ptr(nwid).unwrap();
    widget.delete_children();
    // SAFETY: `tree` made the box, and the widget's owner gives it up.
    drop(unsafe { Box::from_raw(nwid) });
}

static CUSTOM: CustomWidget = CustomWidget {
    destroy,
    ..CustomWidget::TEST_TABLE
};

fn leaf(tp: WidgetType) -> WidgetRef {
    let colour = Colours::INVALID_COLOUR;
    WidgetRef::make(WidgetRecord::leaf(
        tp,
        colour,
        0,
        WidgetData::NONE,
        STR_NULL,
    ))
}

fn container(widget_class: NWidgetClass) -> WidgetRef {
    let tp = WidgetType::NWID_VERTICAL;
    WidgetRef::make(WidgetRecord::new(widget_class, tp, INVALID_WIDGET))
}

/// A column with a panel, which holds a leaf and a widget of a window file with a leaf of its own,
/// and with a selection of two spacers.
fn tree() -> WidgetRef {
    let root = container(NWidgetClass::Vertical);
    let panel = WidgetRef::make(WidgetRecord::background(
        WidgetType::WWT_PANEL,
        Colours::COLOUR_GREY,
        INVALID_WIDGET,
    ));
    let mut record = WidgetRecord::new(
        NWidgetClass::Container,
        WidgetType::NWID_VERTICAL,
        INVALID_WIDGET,
    );
    record.custom = &raw const CUSTOM;
    let custom = WidgetRef::make(record);
    let selection = container(NWidgetClass::Stacked);

    root.add(panel);
    panel.add(leaf(WidgetType::WWT_EMPTY));
    panel.add(custom);
    custom.add(leaf(WidgetType::WWT_EMPTY));
    root.add(selection);
    selection.add(WidgetRef::make(WidgetRecord::spacer(1, 1)));
    selection.add(WidgetRef::make(WidgetRecord::spacer(1, 1)));
    root
}

/// A widget and all widgets below it.
fn all(nwid: WidgetRef) -> Vec<WidgetRef> {
    let below = nwid.children().flat_map(all);
    std::iter::once(nwid).chain(below).collect()
}

/// Freeing a tree frees each widget once, and one of a window file through its own destructor.
#[test]
fn deleting_a_tree_frees_each_widget_once() {
    // The nine widgets include the column that the panel makes for its children.
    assert_eq!(all(tree()).len(), 9);
    for watched in 0..9 {
        let root = tree();
        let widget = all(root)[watched];
        DESTROYED.store(0, Ordering::Relaxed);
        let frees = frees_during(widget.as_ptr(), || root.delete());
        assert_eq!(frees, 1, "widget {watched}");
        assert_eq!(DESTROYED.load(Ordering::Relaxed), 1);
    }
}

/// The data of a widget class that is Rust, which counts how often it is dropped.
struct CountedClass;

impl Drop for CountedClass {
    fn drop(&mut self) {
        DESTROYED.fetch_add(1, Ordering::Relaxed);
    }
}

/// It overrides the smallest size alone.
impl CustomWidgetClass for CountedClass {
    fn setup_smallest_size(&self, nwid: WidgetRef, _w: WindowRef) {
        nwid.set_smallest_x(7);
    }
}

/// A widget of a class that is Rust, in a tree: the method that the class has runs in place of the
/// base's, one that it leaves out runs the base's, and freeing the tree drops the class's data once.
#[test]
fn a_class_of_rust_overrides_and_inherits_and_is_dropped_once() {
    let root = container(NWidgetClass::Vertical);
    let tp = WidgetType::NWID_VERTICAL;
    let custom = make_custom_widget(NWidgetClass::Vertical, tp, CountedClass);
    let child = leaf(WidgetType::WWT_EMPTY);
    root.add(custom);
    custom.add(child);

    let mut window = WindowRecord::new(std::ptr::null(), std::ptr::null_mut());
    custom.setup_smallest_size(WindowRef::new(&raw mut window));
    assert_eq!((custom.smallest_x(), child.smallest_x()), (7, 0));

    // The column of the base gives its child the place that it gets itself.
    custom.assign_size_position(SizingType::ST_SMALLEST, 3, 4, 20, 10, false);
    assert_eq!((custom.current_x(), custom.current_y()), (20, 10));
    assert_eq!((child.pos_x(), child.pos_y()), (3, 4));
    assert_eq!(
        custom.get_widget_from_pos(3, 4),
        child.get_widget_from_pos(3, 4)
    );

    DESTROYED.store(0, Ordering::Relaxed);
    let frees = frees_during(custom.as_ptr(), || root.delete());
    assert_eq!((frees, DESTROYED.load(Ordering::Relaxed)), (1, 1));
}

/// `UpdateListPositionOnKeyPress` (`widget.cpp`) at both ends of a list of ten, with a page that
/// is shorter and one that is longer than the list, and with no list at all.
#[test]
fn keys_move_through_a_list_and_stop_at_its_ends() {
    use WindowKeyCodes as Key;
    let mut record = WidgetRecord::scrollbar(
        WidgetType::NWID_VSCROLLBAR,
        Colours::COLOUR_GREY,
        INVALID_WIDGET,
    );
    let widget = WidgetRef::from_ptr(&raw mut record).unwrap();
    let press = |count: usize, page: usize, from: i32, key: Key| {
        let sb = ScrollbarRef(widget);
        sb.set_count(count);
        sb.set_capacity(page);
        let mut position = from;
        let state = sb.update_list_position_on_key_press(&mut position, key);
        (state == EventState::ES_HANDLED, position)
    };

    for (page, key, from_first, from_fifth, from_last) in [
        (4, Key::WKC_UP, 0, 4, 8),
        (4, Key::WKC_DOWN, 1, 6, 9),
        (4, Key::WKC_PAGEUP, 0, 1, 5),
        (4, Key::WKC_PAGEDOWN, 4, 9, 9),
        (4, Key::WKC_HOME, 0, 0, 0),
        (4, Key::WKC_END, 9, 9, 9),
        (25, Key::WKC_PAGEUP, 0, 0, 0),
        (25, Key::WKC_PAGEDOWN, 9, 9, 9),
    ] {
        for (from, to) in [(0, from_first), (5, from_fifth), (9, from_last)] {
            assert_eq!(
                press(10, page, from, key),
                (true, to),
                "{key:?} from {from}"
            );
        }
        // A list without elements keeps its position, but the key is handled.
        assert_eq!(press(0, page, 3, key), (true, 3), "{key:?}");
    }
    assert_eq!(press(10, 4, 5, Key::WKC_LEFT), (false, 5));
}

/// Each constructor gives its widget the class that belongs to its type, and the 'real' widgets are
/// those from the background on. `services_constants.cpp` checks the ranges of the C++ casts
/// against the bases of the C++ classes.
#[test]
fn every_constructor_gives_the_class_of_its_type() {
    use NWidgetClass as Class;
    let grey = Colours::COLOUR_GREY;
    let background = |tp| WidgetRecord::background(tp, grey, 0);
    let scrollbar = |tp| WidgetRecord::scrollbar(tp, grey, 0);
    let leaf = |tp| WidgetRecord::leaf(tp, grey, 0, WidgetData::NONE, STR_NULL);
    let records = [
        (
            WidgetRecord::matrix(grey, 0),
            WidgetType::NWID_MATRIX,
            Class::Matrix,
            false,
        ),
        (
            WidgetRecord::spacer(1, 1),
            WidgetType::NWID_SPACER,
            Class::Spacer,
            false,
        ),
        (
            background(WidgetType::WWT_PANEL),
            WidgetType::WWT_PANEL,
            Class::Background,
            true,
        ),
        (
            background(WidgetType::WWT_INSET),
            WidgetType::WWT_INSET,
            Class::Background,
            true,
        ),
        (
            background(WidgetType::WWT_FRAME),
            WidgetType::WWT_FRAME,
            Class::Background,
            true,
        ),
        (
            WidgetRecord::viewport(0),
            WidgetType::NWID_VIEWPORT,
            Class::Viewport,
            true,
        ),
        (
            scrollbar(WidgetType::NWID_HSCROLLBAR),
            WidgetType::NWID_HSCROLLBAR,
            Class::Scrollbar,
            true,
        ),
        (
            scrollbar(WidgetType::NWID_VSCROLLBAR),
            WidgetType::NWID_VSCROLLBAR,
            Class::Scrollbar,
            true,
        ),
        (
            leaf(WidgetType::WWT_MATRIX),
            WidgetType::WWT_MATRIX,
            Class::Leaf,
            true,
        ),
        (
            leaf(WidgetType::WWT_DROPDOWN),
            WidgetType::WWT_DROPDOWN,
            Class::Leaf,
            true,
        ),
    ];
    for (record, tp, class, core) in records {
        assert_eq!((record.r#type, record.widget_class), (tp, class));
        assert_eq!(class.is_core(), core, "{class:?}");
    }
    // The containers, whose C++ constructors name both.
    for class in [
        Class::Container,
        Class::Stacked,
        Class::Layer,
        Class::Horizontal,
        Class::HorizontalLTR,
        Class::Vertical,
    ] {
        assert!(!class.is_core(), "{class:?}");
    }
}

/// `ButtonHit` (`widget.cpp`): a drop-down of 12 pixels lies at the right of the button, or at its
/// left in a right-to-left language.
#[test]
fn a_click_hits_the_button_beside_its_drop_down() {
    let button = leaf(WidgetType::NWID_BUTTON_DROPDOWN);
    button.set_pos_x(100);
    button.set_current_x(50);
    let mut dimensions = LeafDimensions::UNKNOWN;
    dimensions.dropdown.width = 12;
    store_leaf_dimensions(dimensions);
    let hits = |xs: [i32; 4]| xs.map(|x| button.button_hit(Point { x, y: 25 }));

    assert_eq!(hits([100, 137, 138, 149]), [true, true, false, false]);
    set_right_to_left();
    assert_eq!(hits([100, 111, 112, 149]), [false, false, true, true]);
    button.delete();
}

/// `UpdateMultilineWidgetSize` (`widget.cpp`): a text of at most three lines sets the height alone.
/// A longer one asks for half the width of the whole text and the height of three lines.
#[test]
fn a_text_with_too_many_lines_asks_for_a_wider_widget() {
    install_default();
    // Each character is 10 pixels wide: a font sprite's height, width and offsets, and no pixels.
    let sprite: Vec<u8> = [1u16, 10, 0, 0]
        .into_iter()
        .flat_map(u16::to_ne_bytes)
        .collect();
    for (character, id) in [(b'a', 50), (b' ', 51), (b'?', 52)] {
        set_sprite(id, SpriteType::Font, 1, &sprite);
        set_unicode_glyph(FontSize::FS_NORMAL, character.into(), id);
    }
    // Installs the font too.
    load_string_width_table(FontSizes::from_element(FontSize::FS_NORMAL));
    let line = get_height(FontSize::FS_NORMAL).cast_unsigned();
    assert_ne!(line, 0);

    let text = leaf(WidgetType::WWT_EMPTY);
    text.set_min_x(20);
    // The width of the widget, whether its smallest size changes, and that size.
    for (width, changed, min_x, lines) in [
        (155, true, 20, 1),
        (155, false, 20, 1),
        (75, true, 20, 2),
        (35, true, 75, 3),
        (35, false, 75, 3),
    ] {
        text.set_current_x(width);
        let result = text.update_multiline_widget_size(b"aaa aaa aaa aaa", 3);
        assert_eq!(result, changed, "width {width}");
        assert_eq!((text.min_x(), text.min_y()), (min_x, lines * line));
    }
    // Another width alone is a change too.
    text.set_min_x(74);
    assert!(text.update_multiline_widget_size(b"aaa aaa aaa aaa", 3));
    assert_eq!((text.min_x(), text.min_y()), (75, 3 * line));
    text.delete();
}

/// `ScrollRect` (`widget_type.h`): ten elements of 4 pixels, scrolled by three of them.
#[test]
fn a_rectangle_scrolls_along_its_scrollbar() {
    let scrolled = |tp| {
        let grey = Colours::COLOUR_GREY;
        let widget = WidgetRef::make(WidgetRecord::scrollbar(tp, grey, INVALID_WIDGET));
        let sb = ScrollbarRef(widget);
        sb.set_count(10);
        sb.set_capacity(5);
        assert!(sb.set_position(3));
        let r = Rect {
            left: 100,
            top: 200,
            right: 180,
            bottom: 260,
        };
        let r = sb.scroll_rect(r, 4);
        widget.delete();
        (r.left, r.top, r.right, r.bottom)
    };
    let vertical = (100, 188, 180, 228);
    assert_eq!(scrolled(WidgetType::NWID_VSCROLLBAR), vertical);
    assert_eq!(scrolled(WidgetType::NWID_HSCROLLBAR), (88, 200, 128, 260));
    set_right_to_left();
    assert_eq!(scrolled(WidgetType::NWID_VSCROLLBAR), vertical);
    assert_eq!(scrolled(WidgetType::NWID_HSCROLLBAR), (152, 200, 192, 260));
}
