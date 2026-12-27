/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The widget classes of the toolbars (`toolbar_gui.cpp`): `NWidgetToolbarContainer`, and the two that
//! it is the base of. They differ in which buttons they show, which is [`Toolbar`] here.

use super::{ToolbarMode, toolbar_mode};
use openttd_kernels::gfx_type::Fill;
use openttd_kernels::gui_api::{
    CustomWidgetClass, GivenPlace, NWidgetClass, PC_DARK_RED, PC_VERY_DARK_RED, WidgetID,
    WidgetRef, WidgetType, WindowRef, ceil_div, gfx_fill_rect, make_custom_widget,
    set_toolbar_width, toolbar_width,
};
use openttd_kernels::services_assert::native_assert;
use openttd_kernels::widgets::{
    WID_TE_DATE_PANEL, WID_TE_FAST_FORWARD, WID_TE_HELP, WID_TE_INDUSTRY, WID_TE_LAND_GENERATE,
    WID_TE_MUSIC_SOUND, WID_TE_PAUSE, WID_TE_ROADS, WID_TE_SAVE, WID_TE_SETTINGS, WID_TE_SIGNS,
    WID_TE_SMALL_MAP, WID_TE_SPACER, WID_TE_SWITCH_BAR, WID_TE_TOWN_GENERATE, WID_TE_TRAMS,
    WID_TE_TREES, WID_TE_WATER, WID_TE_ZOOM_IN, WID_TE_ZOOM_OUT, WID_TN_AIR, WID_TN_AIRCRAFT,
    WID_TN_COMPANIES, WID_TN_FAST_FORWARD, WID_TN_FINANCES, WID_TN_GOAL, WID_TN_GRAPHS,
    WID_TN_HELP, WID_TN_INDUSTRIES, WID_TN_LANDSCAPE, WID_TN_LEAGUE, WID_TN_MESSAGES,
    WID_TN_MUSIC_SOUND, WID_TN_PAUSE, WID_TN_RAILS, WID_TN_ROADS, WID_TN_ROADVEHS, WID_TN_SAVE,
    WID_TN_SETTINGS, WID_TN_SHIPS, WID_TN_SMALL_MAP, WID_TN_STATIONS, WID_TN_STORY,
    WID_TN_SUBSIDIES, WID_TN_SWITCH_BAR, WID_TN_TOWNS, WID_TN_TRAINS, WID_TN_TRAMS, WID_TN_WATER,
    WID_TN_ZOOM_IN, WID_TN_ZOOM_OUT,
};
use std::cell::Cell;

/// The buttons that a toolbar of some width shows.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct ButtonArrangement {
    /// The visible items, from left to right.
    pub(super) row: &'static [WidgetID],
    /// Number of visible buttons.
    pub(super) button_count: u32,
    /// Number of spacers.
    pub(super) spacer_count: u32,
    /// The width of the toolbar without its panels.
    pub(super) width: u32,
}

/// 14 buttons in each of two rows.
static MAIN_ARRANGE_14: [WidgetID; 28] = [
    WID_TN_PAUSE,
    WID_TN_FAST_FORWARD,
    WID_TN_TRAINS,
    WID_TN_ROADVEHS,
    WID_TN_SHIPS,
    WID_TN_AIRCRAFT,
    WID_TN_ZOOM_IN,
    WID_TN_ZOOM_OUT,
    WID_TN_RAILS,
    WID_TN_ROADS,
    WID_TN_WATER,
    WID_TN_AIR,
    WID_TN_LANDSCAPE,
    WID_TN_SWITCH_BAR,
    // lower toolbar
    WID_TN_SETTINGS,
    WID_TN_SAVE,
    WID_TN_SMALL_MAP,
    WID_TN_TOWNS,
    WID_TN_SUBSIDIES,
    WID_TN_STATIONS,
    WID_TN_FINANCES,
    WID_TN_COMPANIES,
    WID_TN_GRAPHS,
    WID_TN_INDUSTRIES,
    WID_TN_MUSIC_SOUND,
    WID_TN_MESSAGES,
    WID_TN_HELP,
    WID_TN_SWITCH_BAR,
];

/// 15 buttons in each of two rows.
static MAIN_ARRANGE_15: [WidgetID; 30] = [
    WID_TN_PAUSE,
    WID_TN_FAST_FORWARD,
    WID_TN_SMALL_MAP,
    WID_TN_TRAINS,
    WID_TN_ROADVEHS,
    WID_TN_SHIPS,
    WID_TN_AIRCRAFT,
    WID_TN_RAILS,
    WID_TN_ROADS,
    WID_TN_WATER,
    WID_TN_AIR,
    WID_TN_LANDSCAPE,
    WID_TN_ZOOM_IN,
    WID_TN_ZOOM_OUT,
    WID_TN_SWITCH_BAR,
    // lower toolbar
    WID_TN_PAUSE,
    WID_TN_SETTINGS,
    WID_TN_SMALL_MAP,
    WID_TN_SAVE,
    WID_TN_TOWNS,
    WID_TN_SUBSIDIES,
    WID_TN_STATIONS,
    WID_TN_FINANCES,
    WID_TN_COMPANIES,
    WID_TN_GRAPHS,
    WID_TN_INDUSTRIES,
    WID_TN_MUSIC_SOUND,
    WID_TN_MESSAGES,
    WID_TN_HELP,
    WID_TN_SWITCH_BAR,
];

/// 16 buttons in each of two rows.
static MAIN_ARRANGE_16: [WidgetID; 32] = [
    WID_TN_PAUSE,
    WID_TN_FAST_FORWARD,
    WID_TN_SETTINGS,
    WID_TN_SMALL_MAP,
    WID_TN_TRAINS,
    WID_TN_ROADVEHS,
    WID_TN_SHIPS,
    WID_TN_AIRCRAFT,
    WID_TN_RAILS,
    WID_TN_ROADS,
    WID_TN_WATER,
    WID_TN_AIR,
    WID_TN_LANDSCAPE,
    WID_TN_ZOOM_IN,
    WID_TN_ZOOM_OUT,
    WID_TN_SWITCH_BAR,
    // lower toolbar
    WID_TN_PAUSE,
    WID_TN_FAST_FORWARD,
    WID_TN_SAVE,
    WID_TN_TOWNS,
    WID_TN_SUBSIDIES,
    WID_TN_STATIONS,
    WID_TN_FINANCES,
    WID_TN_COMPANIES,
    WID_TN_GRAPHS,
    WID_TN_INDUSTRIES,
    WID_TN_MUSIC_SOUND,
    WID_TN_MESSAGES,
    WID_TN_HELP,
    WID_TN_ZOOM_IN,
    WID_TN_ZOOM_OUT,
    WID_TN_SWITCH_BAR,
];

/// 17 buttons in each of two rows.
static MAIN_ARRANGE_17: [WidgetID; 34] = [
    WID_TN_PAUSE,
    WID_TN_FAST_FORWARD,
    WID_TN_SETTINGS,
    WID_TN_SMALL_MAP,
    WID_TN_SUBSIDIES,
    WID_TN_TRAINS,
    WID_TN_ROADVEHS,
    WID_TN_SHIPS,
    WID_TN_AIRCRAFT,
    WID_TN_RAILS,
    WID_TN_ROADS,
    WID_TN_WATER,
    WID_TN_AIR,
    WID_TN_LANDSCAPE,
    WID_TN_ZOOM_IN,
    WID_TN_ZOOM_OUT,
    WID_TN_SWITCH_BAR,
    // lower toolbar
    WID_TN_PAUSE,
    WID_TN_FAST_FORWARD,
    WID_TN_SAVE,
    WID_TN_SMALL_MAP,
    WID_TN_SUBSIDIES,
    WID_TN_TOWNS,
    WID_TN_STATIONS,
    WID_TN_FINANCES,
    WID_TN_COMPANIES,
    WID_TN_GRAPHS,
    WID_TN_INDUSTRIES,
    WID_TN_MUSIC_SOUND,
    WID_TN_MESSAGES,
    WID_TN_HELP,
    WID_TN_ZOOM_IN,
    WID_TN_ZOOM_OUT,
    WID_TN_SWITCH_BAR,
];

/// 18 buttons in each of two rows.
static MAIN_ARRANGE_18: [WidgetID; 36] = [
    WID_TN_PAUSE,
    WID_TN_FAST_FORWARD,
    WID_TN_SETTINGS,
    WID_TN_SMALL_MAP,
    WID_TN_TOWNS,
    WID_TN_SUBSIDIES,
    WID_TN_STATIONS,
    WID_TN_FINANCES,
    WID_TN_COMPANIES,
    WID_TN_INDUSTRIES,
    WID_TN_RAILS,
    WID_TN_ROADS,
    WID_TN_WATER,
    WID_TN_AIR,
    WID_TN_LANDSCAPE,
    WID_TN_ZOOM_IN,
    WID_TN_ZOOM_OUT,
    WID_TN_SWITCH_BAR,
    // lower toolbar
    WID_TN_PAUSE,
    WID_TN_FAST_FORWARD,
    WID_TN_SAVE,
    WID_TN_SMALL_MAP,
    WID_TN_TOWNS,
    WID_TN_SUBSIDIES,
    WID_TN_STATIONS,
    WID_TN_GRAPHS,
    WID_TN_TRAINS,
    WID_TN_ROADVEHS,
    WID_TN_SHIPS,
    WID_TN_AIRCRAFT,
    WID_TN_MUSIC_SOUND,
    WID_TN_MESSAGES,
    WID_TN_HELP,
    WID_TN_ZOOM_IN,
    WID_TN_ZOOM_OUT,
    WID_TN_SWITCH_BAR,
];

/// 19 buttons in each of two rows.
static MAIN_ARRANGE_19: [WidgetID; 38] = [
    WID_TN_PAUSE,
    WID_TN_FAST_FORWARD,
    WID_TN_SETTINGS,
    WID_TN_SMALL_MAP,
    WID_TN_TOWNS,
    WID_TN_SUBSIDIES,
    WID_TN_TRAINS,
    WID_TN_ROADVEHS,
    WID_TN_SHIPS,
    WID_TN_AIRCRAFT,
    WID_TN_RAILS,
    WID_TN_ROADS,
    WID_TN_WATER,
    WID_TN_AIR,
    WID_TN_LANDSCAPE,
    WID_TN_MUSIC_SOUND,
    WID_TN_ZOOM_IN,
    WID_TN_ZOOM_OUT,
    WID_TN_SWITCH_BAR,
    // lower toolbar
    WID_TN_PAUSE,
    WID_TN_FAST_FORWARD,
    WID_TN_SAVE,
    WID_TN_SMALL_MAP,
    WID_TN_STATIONS,
    WID_TN_FINANCES,
    WID_TN_COMPANIES,
    WID_TN_GRAPHS,
    WID_TN_INDUSTRIES,
    WID_TN_MESSAGES,
    WID_TN_RAILS,
    WID_TN_ROADS,
    WID_TN_WATER,
    WID_TN_AIR,
    WID_TN_LANDSCAPE,
    WID_TN_HELP,
    WID_TN_ZOOM_IN,
    WID_TN_ZOOM_OUT,
    WID_TN_SWITCH_BAR,
];

/// 20 buttons in each of two rows.
static MAIN_ARRANGE_20: [WidgetID; 40] = [
    WID_TN_PAUSE,
    WID_TN_FAST_FORWARD,
    WID_TN_SETTINGS,
    WID_TN_SMALL_MAP,
    WID_TN_TOWNS,
    WID_TN_SUBSIDIES,
    WID_TN_TRAINS,
    WID_TN_ROADVEHS,
    WID_TN_SHIPS,
    WID_TN_AIRCRAFT,
    WID_TN_RAILS,
    WID_TN_ROADS,
    WID_TN_WATER,
    WID_TN_AIR,
    WID_TN_LANDSCAPE,
    WID_TN_MUSIC_SOUND,
    WID_TN_GOAL,
    WID_TN_ZOOM_IN,
    WID_TN_ZOOM_OUT,
    WID_TN_SWITCH_BAR,
    // lower toolbar
    WID_TN_PAUSE,
    WID_TN_FAST_FORWARD,
    WID_TN_SAVE,
    WID_TN_SMALL_MAP,
    WID_TN_STATIONS,
    WID_TN_FINANCES,
    WID_TN_COMPANIES,
    WID_TN_GRAPHS,
    WID_TN_INDUSTRIES,
    WID_TN_MESSAGES,
    WID_TN_RAILS,
    WID_TN_ROADS,
    WID_TN_WATER,
    WID_TN_AIR,
    WID_TN_LANDSCAPE,
    WID_TN_STORY,
    WID_TN_HELP,
    WID_TN_ZOOM_IN,
    WID_TN_ZOOM_OUT,
    WID_TN_SWITCH_BAR,
];

/// All of them, in one row.
static MAIN_ARRANGE_ALL: [WidgetID; 30] = [
    WID_TN_PAUSE,
    WID_TN_FAST_FORWARD,
    WID_TN_SETTINGS,
    WID_TN_SAVE,
    WID_TN_SMALL_MAP,
    WID_TN_TOWNS,
    WID_TN_SUBSIDIES,
    WID_TN_STATIONS,
    WID_TN_FINANCES,
    WID_TN_COMPANIES,
    WID_TN_STORY,
    WID_TN_GOAL,
    WID_TN_GRAPHS,
    WID_TN_LEAGUE,
    WID_TN_INDUSTRIES,
    WID_TN_TRAINS,
    WID_TN_ROADVEHS,
    WID_TN_SHIPS,
    WID_TN_AIRCRAFT,
    WID_TN_ZOOM_IN,
    WID_TN_ZOOM_OUT,
    WID_TN_RAILS,
    WID_TN_ROADS,
    WID_TN_TRAMS,
    WID_TN_WATER,
    WID_TN_AIR,
    WID_TN_LANDSCAPE,
    WID_TN_MUSIC_SOUND,
    WID_TN_MESSAGES,
    WID_TN_HELP,
];

/// All of them, in one row.
static SCENARIO_ARRANGE_ALL: [WidgetID; 19] = [
    WID_TE_PAUSE,
    WID_TE_FAST_FORWARD,
    WID_TE_SETTINGS,
    WID_TE_SAVE,
    WID_TE_SPACER,
    WID_TE_DATE_PANEL,
    WID_TE_SMALL_MAP,
    WID_TE_ZOOM_IN,
    WID_TE_ZOOM_OUT,
    WID_TE_LAND_GENERATE,
    WID_TE_TOWN_GENERATE,
    WID_TE_INDUSTRY,
    WID_TE_ROADS,
    WID_TE_TRAMS,
    WID_TE_WATER,
    WID_TE_TREES,
    WID_TE_SIGNS,
    WID_TE_MUSIC_SOUND,
    WID_TE_HELP,
];

/// Without the text panel.
static SCENARIO_ARRANGE_NOPANEL: [WidgetID; 18] = [
    WID_TE_PAUSE,
    WID_TE_FAST_FORWARD,
    WID_TE_SETTINGS,
    WID_TE_SAVE,
    WID_TE_DATE_PANEL,
    WID_TE_SMALL_MAP,
    WID_TE_ZOOM_IN,
    WID_TE_ZOOM_OUT,
    WID_TE_LAND_GENERATE,
    WID_TE_TOWN_GENERATE,
    WID_TE_INDUSTRY,
    WID_TE_ROADS,
    WID_TE_TRAMS,
    WID_TE_WATER,
    WID_TE_TREES,
    WID_TE_SIGNS,
    WID_TE_MUSIC_SOUND,
    WID_TE_HELP,
];

/// Split in two: the row for building, then the lower toolbar.
static SCENARIO_ARRANGE_SWITCH: [WidgetID; 22] = [
    WID_TE_DATE_PANEL,
    WID_TE_SMALL_MAP,
    WID_TE_LAND_GENERATE,
    WID_TE_TOWN_GENERATE,
    WID_TE_INDUSTRY,
    WID_TE_ROADS,
    WID_TE_TRAMS,
    WID_TE_WATER,
    WID_TE_TREES,
    WID_TE_SIGNS,
    WID_TE_SWITCH_BAR,
    // lower toolbar
    WID_TE_PAUSE,
    WID_TE_FAST_FORWARD,
    WID_TE_SETTINGS,
    WID_TE_SAVE,
    WID_TE_DATE_PANEL,
    WID_TE_SMALL_MAP,
    WID_TE_ZOOM_IN,
    WID_TE_ZOOM_OUT,
    WID_TE_MUSIC_SOUND,
    WID_TE_HELP,
    WID_TE_SWITCH_BAR,
];

/// `lengthof(row)`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "GetButtonArrangement stores the size_t as uint (toolbar_gui.cpp)"
)]
const fn length_of(row: &[WidgetID]) -> u32 {
    row.len() as u32
}

/// The upper or the lower half of two rows of equal length.
fn shown_row(rows: &'static [WidgetID], mode: ToolbarMode) -> &'static [WidgetID] {
    let (upper, lower) = rows.split_at(rows.len() / 2);
    if mode == ToolbarMode::TB_LOWER {
        lower
    } else {
        upper
    }
}

/// `NWidgetMainToolbarContainer::GetButtonArrangement`: get the arrangement of the buttons for the
/// 'normal' main toolbar. `width` is the new width of the toolbar, `smallest_x` that of its widest
/// button, and `spacers` the number of its spacers.
pub(super) fn main_arrangement(
    width: u32,
    smallest_x: u32,
    spacers: u32,
    mode: ToolbarMode,
) -> ButtonArrangement {
    const SMALLEST_ARRANGEMENT: u32 = 14;
    const BIGGEST_ARRANGEMENT: u32 = 20;
    static ARRANGEMENTS: [&[WidgetID]; 7] = [
        &MAIN_ARRANGE_14,
        &MAIN_ARRANGE_15,
        &MAIN_ARRANGE_16,
        &MAIN_ARRANGE_17,
        &MAIN_ARRANGE_18,
        &MAIN_ARRANGE_19,
        &MAIN_ARRANGE_20,
    ];

    // The number of buttons of each row of the toolbar should match the number of items which we
    // want to be visible. The total number of buttons should be equal to arrangeable_count * 2.
    // No bad things happen, but we could see strange behaviours if we have buttons <
    // (arrangeable_count * 2) like a pause button appearing on the right of the lower toolbar and
    // weird resizing of the widgets even if there is enough space.
    // If at least BIGGEST_ARRANGEMENT fit, just spread all the buttons nicely
    let full_buttons = ceil_div(width, smallest_x).max(SMALLEST_ARRANGEMENT);
    if full_buttons > BIGGEST_ARRANGEMENT {
        return ButtonArrangement {
            row: &MAIN_ARRANGE_ALL,
            button_count: length_of(&MAIN_ARRANGE_ALL),
            spacer_count: spacers,
            width,
        };
    }

    // Introduce the split toolbar
    let rows = ARRANGEMENTS[(full_buttons - SMALLEST_ARRANGEMENT) as usize];
    ButtonArrangement {
        row: shown_row(rows, mode),
        button_count: full_buttons,
        spacer_count: spacers,
        width,
    }
}

/// `NWidgetScenarioToolbarContainer::GetButtonArrangement`, as [`main_arrangement`], for the
/// scenario editor's toolbar. `panel_widths` are the widths of the text panel and the date panel.
pub(super) fn scenario_arrangement(
    width: u32,
    smallest_x: u32,
    spacers: u32,
    mode: ToolbarMode,
    panel_widths: [u32; 2],
) -> ButtonArrangement {
    let [text_panel, date_panel] = panel_widths;
    // The original compares in size_t.
    let buttons_width =
        |row: &[WidgetID]| (row.len() - panel_widths.len()).wrapping_mul(smallest_x as usize);

    // If we can place all buttons *and* the panels, show them.
    let min_full_width = buttons_width(&SCENARIO_ARRANGE_ALL)
        .wrapping_add(text_panel as usize)
        .wrapping_add(date_panel as usize);
    if width as usize >= min_full_width {
        return ButtonArrangement {
            row: &SCENARIO_ARRANGE_ALL,
            button_count: length_of(&SCENARIO_ARRANGE_ALL) - 2,
            spacer_count: spacers,
            width: width.wrapping_sub(text_panel.wrapping_add(date_panel)),
        };
    }

    // Otherwise don't show the date panel and if we can't fit half the buttons and the panels
    // anymore, split the toolbar in two
    let min_small_width =
        (buttons_width(&SCENARIO_ARRANGE_SWITCH) / 2).wrapping_add(date_panel as usize);
    let width_left = width.wrapping_sub(date_panel);
    if width as usize > min_small_width {
        return ButtonArrangement {
            row: &SCENARIO_ARRANGE_NOPANEL,
            button_count: length_of(&SCENARIO_ARRANGE_NOPANEL) - 1,
            spacer_count: spacers.wrapping_sub(1),
            width: width_left,
        };
    }

    // Split toolbar
    let row = shown_row(&SCENARIO_ARRANGE_SWITCH, mode);
    ButtonArrangement {
        row,
        button_count: length_of(row) - 1,
        spacer_count: 0,
        width: width_left,
    }
}

/// Which toolbar a container is.
enum Toolbar {
    /// `NWidgetMainToolbarContainer`: container for the 'normal' main toolbar.
    Main,
    /// `NWidgetScenarioToolbarContainer`: container for the scenario editor's toolbar.
    Scenario {
        /// The width of the two panels (the text panel and date panel).
        panel_widths: Cell<[u32; 2]>,
    },
}

/// `NWidgetToolbarContainer`: full blown container to make it behave exactly as we want :)
struct ToolbarContainer {
    toolbar: Toolbar,
    /// Number of spacer widgets in this toolbar.
    spacers: Cell<u32>,
}

/// `IsButton`: check whether the given widget type is a button for us.
fn is_button(r#type: WidgetType) -> bool {
    matches!(
        r#type,
        WidgetType::WWT_IMGBTN | WidgetType::WWT_IMGBTN_2 | WidgetType::WWT_PUSHIMGBTN
    )
}

/// Make a container of either toolbar.
fn make_container(toolbar: Toolbar) -> WidgetRef {
    let container = ToolbarContainer {
        toolbar,
        spacers: Cell::new(0),
    };
    make_custom_widget(
        NWidgetClass::Container,
        WidgetType::NWID_HORIZONTAL,
        container,
    )
}

/// `std::make_unique<NWidgetMainToolbarContainer>()`.
pub(super) fn make_main_container() -> WidgetRef {
    make_container(Toolbar::Main)
}

/// `std::make_unique<NWidgetScenarioToolbarContainer>()`.
pub(super) fn make_scenario_container() -> WidgetRef {
    make_container(Toolbar::Scenario {
        panel_widths: Cell::new([0; 2]),
    })
}

impl ToolbarContainer {
    /// `GetButtonArrangement`: get the arrangement of the buttons for the toolbar at a new width.
    fn get_button_arrangement(&self, nwid: WidgetRef, width: u32) -> ButtonArrangement {
        let (smallest_x, spacers, mode) = (nwid.smallest_x(), self.spacers.get(), toolbar_mode());
        match &self.toolbar {
            Toolbar::Main => main_arrangement(width, smallest_x, spacers, mode),
            Toolbar::Scenario { panel_widths } => {
                scenario_arrangement(width, smallest_x, spacers, mode, panel_widths.get())
            }
        }
    }

    /// `NWidgetScenarioToolbarContainer::SetupSmallestSize`, after that of the base: find the size
    /// of the panels.
    fn setup_panels(nwid: WidgetRef, panel_widths: &Cell<[u32; 2]>) {
        let mut widths = [0; 2];
        let mut it = widths.iter_mut();
        for child_wid in nwid.children() {
            if child_wid.r#type() == WidgetType::NWID_SPACER || is_button(child_wid.r#type()) {
                continue;
            }

            let width = it.next();
            native_assert!(width.is_some());
            *width.expect("the toolbar has two panels") = child_wid.current_x();
            set_toolbar_width(toolbar_width().wrapping_add(child_wid.current_x()));
        }
        panel_widths.set(widths);
    }
}

impl CustomWidgetClass for ToolbarContainer {
    fn setup_smallest_size(&self, nwid: WidgetRef, w: WindowRef) {
        nwid.set_smallest_x(0); // Biggest child
        nwid.set_smallest_y(0); // Biggest child
        nwid.set_fill_x(1);
        nwid.set_fill_y(0);
        nwid.set_resize_x(1); // We only resize in this direction
        nwid.set_resize_y(0); // We never resize in this direction

        let mut spacers = 0_u32;
        let mut nbuttons = 0_u32;
        // First initialise some variables...
        for child_wid in nwid.children() {
            child_wid.setup_smallest_size(w);
            let padding = child_wid.padding();
            let height = child_wid.smallest_y().wrapping_add(padding.vertical());
            nwid.set_smallest_y(nwid.smallest_y().max(height));
            if is_button(child_wid.r#type()) {
                nbuttons += 1;
                let width = child_wid.smallest_x().wrapping_add(padding.horizontal());
                nwid.set_smallest_x(nwid.smallest_x().max(width));
            } else if child_wid.r#type() == WidgetType::NWID_SPACER {
                spacers += 1;
            }
        }
        self.spacers.set(spacers);

        // ... then in a second pass make sure the 'current' heights are set. Won't change ever.
        for child_wid in nwid.children() {
            child_wid.set_current_y(nwid.smallest_y());
            if !is_button(child_wid.r#type()) {
                child_wid.set_current_x(child_wid.smallest_x());
            }
        }

        // Exclude the switcher button which is not displayed when the toolbar fits the screen. When
        // the switch is displayed there will be no spacers anyway.
        nbuttons = nbuttons.wrapping_sub(1);

        // Allow space for all buttons, and include spacers at quarter the width of buttons.
        let buttons_width = nbuttons.wrapping_mul(nwid.smallest_x());
        let spacers_width = spacers.wrapping_mul(nwid.smallest_x()) / 4;
        set_toolbar_width(buttons_width.wrapping_add(spacers_width));

        if let Toolbar::Scenario { panel_widths } = &self.toolbar {
            Self::setup_panels(nwid, panel_widths);
        }
    }

    fn assign_size_position(&self, nwid: WidgetRef, place: GivenPlace) {
        native_assert!(
            place.given_width >= nwid.smallest_x() && place.given_height >= nwid.smallest_y()
        );

        nwid.set_pos_x(place.x);
        nwid.set_pos_y(place.y);
        nwid.set_current_x(place.given_width);
        nwid.set_current_y(place.given_height);

        // Figure out what are the visible buttons. Without the panels the toolbar is less wide.
        let ButtonArrangement {
            row,
            button_count,
            spacer_count,
            width: given_width,
        } = self.get_button_arrangement(nwid, place.given_width);

        for child_wid in nwid.children() {
            child_wid.set_current_x(0); // Hide widget, it will be revealed in the next step.
            native_assert!(
                child_wid.r#type() == WidgetType::NWID_SPACER || child_wid.widget_class().is_core()
            );
        }
        let last_slot = nwid.children().count() - 1;

        // Now assign the widgets to their rightful place
        let mut position = 0_u32; // Place to put next child relative to origin of the container.
        let buttons_width = button_count.wrapping_mul(nwid.smallest_x());
        // Remaining spacing for 'spacer' widgets
        let mut spacer_space = given_width
            .cast_signed()
            .wrapping_sub(buttons_width.cast_signed())
            .max(0)
            .cast_unsigned();
        // Remaining spacing for the buttons
        let mut button_space = given_width.wrapping_sub(spacer_space);
        let mut spacer_i = 0;
        let mut button_i = 0;

        for i in 0..row.len() {
            // From right to left the row is walked backwards.
            let widget = row[if place.rtl { row.len() - 1 - i } else { i }];
            let slot = nwid
                .children()
                .position(|child_wid| child_wid.index() == widget);
            let slot = slot.expect("the toolbar has every button of its arrangements");
            let child = |slot: usize| nwid.children().nth(slot);
            let child_wid = child(slot).expect("a widget that was found");

            // If we have space to give to the spacers, do that.
            if spacer_space > 0 && slot > 0 && slot < last_slot {
                let possible_spacer = child(if place.rtl { slot + 1 } else { slot - 1 });
                if possible_spacer.is_some_and(|w| w.r#type() == WidgetType::NWID_SPACER) {
                    let add = spacer_space / spacer_count.wrapping_sub(spacer_i);
                    position = position.wrapping_add(add);
                    spacer_space -= add;
                    spacer_i += 1;
                }
            }

            // Buttons can be scaled, the others not.
            if is_button(child_wid.r#type()) {
                child_wid.set_current_x(button_space / button_count.wrapping_sub(button_i));
                button_space = button_space.wrapping_sub(child_wid.current_x());
                button_i += 1;
            } else {
                child_wid.set_current_x(child_wid.smallest_x());
            }
            child_wid.assign_size_position(
                place.sizing,
                place.x.wrapping_add_unsigned(position),
                place.y,
                child_wid.current_x(),
                nwid.current_y(),
                place.rtl,
            );
            position = position.wrapping_add(child_wid.current_x());
        }
    }

    fn draw(&self, nwid: WidgetRef, w: WindowRef) {
        // Draw brown-red toolbar bg.
        let r = nwid.get_current_rect();
        gfx_fill_rect(r, Fill::Opaque(PC_VERY_DARK_RED));
        gfx_fill_rect(r, Fill::Checker(PC_DARK_RED));

        nwid.base_draw(w);
    }
}

#[cfg(test)]
mod tests;
