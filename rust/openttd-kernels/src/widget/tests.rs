/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! What no frame of a game shows of the widgets: freeing them, and the keys that move through a
//! list.

use super::*;
use crate::gfx_type::WindowKeyCodes;
use crate::test_alloc::frees_during;
use crate::widget_type::ScrollbarRef;
use crate::window_type::EventState;
use std::sync::atomic::{AtomicUsize, Ordering};

/// How often a widget of a class of a window file was destroyed.
static DESTROYED: AtomicUsize = AtomicUsize::new(0);

/// The C++ destructor of such a class: it clears the record and frees its own memory, here a box.
#[expect(unsafe_code, reason = "frees the box that `tree` made")]
extern "C" fn destroy(nwid: *mut WidgetRecord) {
    DESTROYED.fetch_add(1, Ordering::Relaxed);
    let widget = WidgetRef::from_ptr(nwid).unwrap();
    widget.clear();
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
