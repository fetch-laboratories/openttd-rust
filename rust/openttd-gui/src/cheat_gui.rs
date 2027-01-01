/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI related to cheating (`cheat_gui.cpp`).

use crate::misc_gui::show_query_string;
use crate::settingentry_gui::value_param_data;
use openttd_core::strings_type::TextDirection;
use openttd_kernels::company_type::MAX_COMPANIES;
use openttd_kernels::gfx_type::{Colours, FontSize, StringAlignment, TextColour};
use openttd_kernels::gui_api::{
    ArrowButtons, BoolButton, CalendarTime, CmdMoneyCheat, CommandCallback, Dimension,
    DropDownButton, NWidgetPart, Point, PostedCommand, Priority, QueryStringFlag, QueryStringFlags,
    Rect, RustWindowDesc, SPR_COMPANY_ICON, SettingDesc, SettingFlag, TPeriod, TextStyle,
    TooltipCloseCondition, Trigger, WidgetDimensions, WidgetID, WidgetSize, WidgetType,
    WindowCalendarTimer, WindowClass, WindowDefaultFlags, WindowFlag, WindowHandler, WindowNumber,
    WindowPosition, WindowRef, calendar_date, calendar_year, change_company_cheat,
    change_date_cheat, change_max_hl_cheat, clamp_to_i32, close_window_by_id, convert_ymd_to_date,
    crossing_tunnels, current_text_dir, draw_arrow_buttons, draw_bool_button, draw_company_icon,
    draw_drop_down_button, draw_string, get_currency, get_encoded_string, get_game_settings,
    get_height, get_sprite_size, get_string, get_string_bounding_box, gui_show_tooltips, gui_zoom,
    invalidate_window_classes_data, is_inside_mm, local_company, magic_bulldozer, new_window,
    no_jetcrash, parse_signed_integer_clamped, parse_signed_integer_clamped_i64, sandbox_settings,
    set_change_date_been_used, set_crossing_tunnels, set_crossing_tunnels_been_used,
    set_edit_max_hl_been_used, set_int_setting_value, set_left_button_clicked, set_magic_bulldozer,
    set_magic_bulldozer_been_used, set_money_been_used, set_no_jetcrash, set_no_jetcrash_been_used,
    set_setup_prod, set_setup_prod_been_used, set_station_rating, set_station_rating_been_used,
    set_switch_company_been_used, setting_button_size, settings_game, setup_prod, station_rating,
    widget_dimensions,
};
use openttd_kernels::services_assert::{native_assert, shared};
use openttd_kernels::string_type::CharSetFilter;
use openttd_kernels::strings_type::{StringID, StringParameterData};
use openttd_kernels::table::strings::{
    STR_CHEAT_CHANGE_COMPANY, STR_CHEAT_CHANGE_DATE, STR_CHEAT_CHANGE_DATE_QUERY_CAPT,
    STR_CHEAT_CROSSINGTUNNELS, STR_CHEAT_EDIT_MAX_HL, STR_CHEAT_EDIT_MAX_HL_QUERY_CAPT,
    STR_CHEAT_EXTRA_DYNAMITE, STR_CHEAT_MONEY, STR_CHEAT_NO_JETCRASH, STR_CHEAT_SETUP_PROD,
    STR_CHEAT_STATION_RATING, STR_CHEATS, STR_CONFIG_SETTING_OFF, STR_CONFIG_SETTING_ON,
    STR_CONFIG_SETTING_QUERY_CAPTION, STR_CONFIG_SETTING_VALUE, STR_JUST_INT, STR_NULL,
    STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS,
};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, nwidget, nwidget_id, set_padding_rect, set_string_tip,
};
use openttd_kernels::widgets::{WID_C_PANEL, WID_C_SETTINGS};
use std::cell::Cell;

/// `_money_cheat_amount`: the 'amount' to cheat with.
const MONEY_CHEAT_AMOUNT: i32 = 10_000_000;

/// An integer as a parameter of a string.
fn int_param(value: i64) -> StringParameterData<'static> {
    StringParameterData::Integer(value.cast_unsigned())
}

/// A `StringID` as a parameter of a string.
fn str_param(id: StringID) -> StringParameterData<'static> {
    StringParameterData::Integer(id.base().into())
}

/// `ClickMoneyCheat`: handle cheating of money.
///
/// Note that the amount of money of a company must be changed through a command
/// rather than by setting a variable. Since the cheat data structure expects a
/// variable, the amount of given/taken money is used for this purpose.
fn click_money_cheat(_new_value: i32, change_direction: i32) -> i32 {
    CmdMoneyCheat {
        amount: i64::from(MONEY_CHEAT_AMOUNT).wrapping_mul(i64::from(change_direction)),
    }
    .post(STR_NULL, CommandCallback::NONE);
    MONEY_CHEAT_AMOUNT
}

/// `ClickSetProdCheat`: allow (or disallow) changing production of all industries.
fn click_set_prod_cheat(new_value: i32, _change_direction: i32) -> i32 {
    set_setup_prod(new_value != 0);
    invalidate_window_classes_data(WindowClass::WC_INDUSTRY_VIEW, 0, false);
    i32::from(setup_prod())
}

/// Available cheats (`CheatNumbers`).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CheatNumbers(u8);
impl CheatNumbers {
    /// Change amount of money.
    const CHT_MONEY: Self = Self(0);
    /// Switch company.
    const CHT_CHANGE_COMPANY: Self = Self(1);
    /// Dynamite anything.
    const CHT_EXTRA_DYNAMITE: Self = Self(2);
    /// Allow tunnels to cross each other.
    const CHT_CROSSINGTUNNELS: Self = Self(3);
    /// Disable jet-airplane crashes.
    const CHT_NO_JETCRASH: Self = Self(4);
    /// Allow manually editing of industry production.
    const CHT_SETUP_PROD: Self = Self(5);
    /// Fix station ratings at 100%.
    const CHT_STATION_RATING: Self = Self(6);
    /// Edit maximum allowed heightlevel.
    const CHT_EDIT_MAX_HL: Self = Self(7);
    /// Do time traveling.
    const CHT_CHANGE_DATE: Self = Self(8);
    /// Number of cheats.
    const CHT_NUM_CHEATS: usize = 9;
}

/// Typed storage & click handler for one entry in [`CHEATS_UI`].
enum CheatKind {
    /// Boolean cheat (`SLE_BOOL`).
    Bool {
        read: fn() -> bool,
        write: fn(bool),
        proc: Option<fn(i32, i32) -> i32>,
    },
    /// Integer selector cheat (`SLE_INT32` / `SLE_UINT8`).
    Integer {
        read: fn() -> i32,
        proc: fn(i32, i32) -> i32,
    },
}

/// Information of a cheat (`CheatEntry`).
struct CheatEntry {
    /// Entry identifier matching its index in [`CHEATS_UI`].
    id: CheatNumbers,
    /// String with descriptive text.
    str: StringID,
    /// Mark whether this cheat has been used before.
    set_been_used: fn(bool),
    /// Typed variable binding and action handler.
    kind: CheatKind,
}

impl CheatEntry {
    /// Read the cheat's current integer value.
    fn read(&self) -> i32 {
        match self.kind {
            CheatKind::Bool { read, .. } => i32::from(read()),
            CheatKind::Integer { read, .. } => read(),
        }
    }

    /// Write back a changed boolean cheat value; integer cheats update their target inside `proc`.
    fn write(&self, value: i32) {
        if let CheatKind::Bool { write, .. } = self.kind {
            write(value != 0);
        }
    }
}

/// Read `_money_cheat_amount`.
fn read_money_cheat_amount() -> i32 {
    MONEY_CHEAT_AMOUNT
}

/// Read `_local_company.base()`.
fn read_local_company() -> i32 {
    i32::from(local_company(shared()).base())
}

/// Read `_settings_game.construction.map_height_limit`.
fn read_map_height_limit() -> i32 {
    i32::from(settings_game().construction.map_height_limit.get())
}

/// Read `TimerGameCalendar::year.base()`.
fn read_calendar_year() -> i32 {
    calendar_year().base()
}

/// Adapter matching `CheckButtonClick` for `change_max_hl_cheat`.
fn click_change_max_hl_cheat(new_value: i32, _change_direction: i32) -> i32 {
    change_max_hl_cheat(new_value)
}

/// Adapter matching `CheckButtonClick` for `change_date_cheat`.
fn click_change_date_cheat(new_value: i32, _change_direction: i32) -> i32 {
    change_date_cheat(new_value)
}

/// The available cheats (`_cheats_ui`). Order matches with the values of [`CheatNumbers`].
const CHEATS_UI: [CheatEntry; CheatNumbers::CHT_NUM_CHEATS] = [
    CheatEntry {
        id: CheatNumbers::CHT_MONEY,
        str: STR_CHEAT_MONEY,
        set_been_used: set_money_been_used,
        kind: CheatKind::Integer {
            read: read_money_cheat_amount,
            proc: click_money_cheat,
        },
    },
    CheatEntry {
        id: CheatNumbers::CHT_CHANGE_COMPANY,
        str: STR_CHEAT_CHANGE_COMPANY,
        set_been_used: set_switch_company_been_used,
        kind: CheatKind::Integer {
            read: read_local_company,
            proc: change_company_cheat,
        },
    },
    CheatEntry {
        id: CheatNumbers::CHT_EXTRA_DYNAMITE,
        str: STR_CHEAT_EXTRA_DYNAMITE,
        set_been_used: set_magic_bulldozer_been_used,
        kind: CheatKind::Bool {
            read: magic_bulldozer,
            write: set_magic_bulldozer,
            proc: None,
        },
    },
    CheatEntry {
        id: CheatNumbers::CHT_CROSSINGTUNNELS,
        str: STR_CHEAT_CROSSINGTUNNELS,
        set_been_used: set_crossing_tunnels_been_used,
        kind: CheatKind::Bool {
            read: crossing_tunnels,
            write: set_crossing_tunnels,
            proc: None,
        },
    },
    CheatEntry {
        id: CheatNumbers::CHT_NO_JETCRASH,
        str: STR_CHEAT_NO_JETCRASH,
        set_been_used: set_no_jetcrash_been_used,
        kind: CheatKind::Bool {
            read: no_jetcrash,
            write: set_no_jetcrash,
            proc: None,
        },
    },
    CheatEntry {
        id: CheatNumbers::CHT_SETUP_PROD,
        str: STR_CHEAT_SETUP_PROD,
        set_been_used: set_setup_prod_been_used,
        kind: CheatKind::Bool {
            read: setup_prod,
            write: set_setup_prod,
            proc: Some(click_set_prod_cheat),
        },
    },
    CheatEntry {
        id: CheatNumbers::CHT_STATION_RATING,
        str: STR_CHEAT_STATION_RATING,
        set_been_used: set_station_rating_been_used,
        kind: CheatKind::Bool {
            read: station_rating,
            write: set_station_rating,
            proc: None,
        },
    },
    CheatEntry {
        id: CheatNumbers::CHT_EDIT_MAX_HL,
        str: STR_CHEAT_EDIT_MAX_HL,
        set_been_used: set_edit_max_hl_been_used,
        kind: CheatKind::Integer {
            read: read_map_height_limit,
            proc: click_change_max_hl_cheat,
        },
    },
    CheatEntry {
        id: CheatNumbers::CHT_CHANGE_DATE,
        str: STR_CHEAT_CHANGE_DATE,
        set_been_used: set_change_date_been_used,
        kind: CheatKind::Integer {
            read: read_calendar_year,
            proc: click_change_date_cheat,
        },
    },
];

const _: u8 = {
    let mut i = 0;
    let mut acc = 0;
    while i < CheatNumbers::CHT_NUM_CHEATS {
        acc += [0_u8; 1][(CHEATS_UI[i].id.0 as usize) ^ i];
        i += 1;
    }
    acc
};

/// Widget definitions of the cheat GUI (`_nested_cheat_widgets`).
#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_CHEAT_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY), set_string_tip(STR_CHEATS, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_GREY),
    end_container(),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY),
        ncontainer(WidgetType::NWID_VERTICAL), set_padding_rect(WidgetDimensions::UNSCALED.framerect),
            nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_C_PANEL),
            nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_C_SETTINGS),
        end_container(),
    end_container(),
];

/// GUI for the cheats (`CheatWindow`).
struct CheatWindow {
    clicked: Cell<i32>,
    clicked_cheat: Cell<CheatNumbers>,
    line_height: Cell<u32>,
    /// Dimension of company icon sprite.
    icon: Cell<Dimension>,

    sandbox_settings: Vec<&'static SettingDesc>,
    clicked_setting: Cell<Option<&'static SettingDesc>>,
    last_clicked_setting: Cell<Option<&'static SettingDesc>>,
    valuewindow_entry: Cell<Option<&'static SettingDesc>>,

    _daily_interval: WindowCalendarTimer<Self>,
}

impl CheatWindow {
    /// `CheatWindow::DrawCheatWidget`.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        clippy::cast_sign_loss,
        reason = "GUI coordinates, row count (9), and clicked - (i * 2) button state match original int/uint8_t arithmetic"
    )]
    fn draw_cheat_widget(&self, r: Rect) {
        let ir = r;
        let mut y = ir.top;

        let scaled = widget_dimensions();
        let button_size = setting_button_size();
        let button_width = button_size.width as i32;
        let button_height = button_size.height as i32;
        let line_height = self.line_height.get() as i32;

        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let button_left = if rtl {
            ir.right.wrapping_sub(button_width)
        } else {
            ir.left
        };
        let text_left = ir.left.wrapping_add(if rtl {
            0
        } else {
            scaled.hsep_wide.wrapping_add(button_width)
        });
        let text_right = ir.right.wrapping_sub(if rtl {
            scaled.hsep_wide.wrapping_add(button_width)
        } else {
            0
        });

        let text_y_offset = line_height.wrapping_sub(get_height(FontSize::FS_NORMAL)) / 2;
        let button_y_offset = line_height.wrapping_sub(button_height) / 2;
        let icon_y_offset = line_height.wrapping_sub(self.icon.get().height as i32) / 2;

        for (i, ce) in CHEATS_UI.iter().enumerate() {
            let str = match ce.kind {
                CheatKind::Bool { read, .. } => {
                    let on = read();

                    draw_bool_button(BoolButton {
                        corner: Point {
                            x: button_left,
                            y: y.wrapping_add(button_y_offset),
                        },
                        button_colour: Colours::COLOUR_YELLOW,
                        background: Colours::COLOUR_GREY,
                        state: on,
                        clickable: true,
                    });
                    get_string(
                        ce.str,
                        [str_param(if on {
                            STR_CONFIG_SETTING_ON
                        } else {
                            STR_CONFIG_SETTING_OFF
                        })],
                    )
                }

                CheatKind::Integer { read, .. } => {
                    let val = read();

                    // Draw [<][>] boxes for settings of an integer-type
                    draw_arrow_buttons(ArrowButtons {
                        corner: Point {
                            x: button_left,
                            y: y.wrapping_add(button_y_offset),
                        },
                        button_colour: Colours::COLOUR_YELLOW,
                        state: self.clicked.get().wrapping_sub((i as i32) * 2) as u8,
                        clickable_left: true,
                        clickable_right: true,
                    });

                    match ce.str {
                        // Display date for change date cheat
                        STR_CHEAT_CHANGE_DATE => {
                            get_string(ce.str, [int_param(i64::from(calendar_date().base()))])
                        }

                        // Draw coloured flag for change company cheat
                        STR_CHEAT_CHANGE_COMPANY => {
                            let s = get_string(ce.str, [int_param(i64::from(val.wrapping_add(1)))]);
                            let offset = scaled.hsep_indent.wrapping_add(
                                get_string_bounding_box(&s, FontSize::FS_NORMAL).width as i32,
                            );
                            let icon_x = if rtl {
                                text_right
                                    .wrapping_sub(offset)
                                    .wrapping_sub(scaled.hsep_indent)
                            } else {
                                text_left.wrapping_add(offset)
                            };
                            draw_company_icon(
                                local_company(shared()),
                                icon_x,
                                y.wrapping_add(icon_y_offset),
                            );
                            s
                        }

                        _ => get_string(ce.str, [int_param(i64::from(val))]),
                    }
                }
            };

            draw_string(
                text_left,
                text_right,
                y.wrapping_add(text_y_offset),
                &str,
                TextStyle::DEFAULT,
            );

            y = y.wrapping_add(line_height);
        }
    }

    /// `CheatWindow::DrawSettingsWidget`.
    #[expect(
        clippy::cast_possible_wrap,
        reason = "line_height is small and matches original int height/translate"
    )]
    fn draw_settings_widget(&self, r: Rect) {
        let line_height = self.line_height.get() as i32;
        let mut ir = r.with_height(line_height, false);

        for &desc in &self.sandbox_settings {
            self.draw_setting(ir, desc);
            ir = ir.translate(0, line_height);
        }
    }

    /// `CheatWindow::DrawSetting`.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        clippy::cast_sign_loss,
        reason = "GUI button coordinates and clicked state match original int/uint8_t arithmetic"
    )]
    fn draw_setting(&self, r: Rect, desc: &'static SettingDesc) {
        let sd = desc.as_int_setting_ref();
        let state = if self
            .clicked_setting
            .get()
            .is_some_and(|clicked| std::ptr::eq(clicked, sd))
        {
            self.clicked.get()
        } else {
            0
        };

        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let scaled = widget_dimensions();
        let button_size = setting_button_size();
        let button_width = button_size.width as i32;
        let button_height = button_size.height as i32;

        let mut buttons = r.with_width(button_width, rtl);
        let mut text = r.indent(button_width.wrapping_add(scaled.hsep_wide), rtl);
        buttons.top = buttons
            .top
            .wrapping_add(r.height().wrapping_sub(button_height) / 2);
        text.top = text
            .top
            .wrapping_add(r.height().wrapping_sub(get_height(FontSize::FS_NORMAL)) / 2);

        // We do not allow changes of some items when we are a client in a network game
        let editable = sd.is_editable(false);

        let (min_val, max_val) = sd.get_range();
        let object = std::ptr::from_ref(get_game_settings()).cast_mut().cast();
        let value = sd.read_int(object);
        if sd.is_bool_setting() {
            // Draw checkbox for boolean-value either on/off
            draw_bool_button(BoolButton {
                corner: Point {
                    x: buttons.left,
                    y: buttons.top,
                },
                button_colour: Colours::COLOUR_YELLOW,
                background: Colours::COLOUR_GREY,
                state: value != 0,
                clickable: editable,
            });
        } else if sd.test(SettingFlag::GuiDropdown) {
            // Draw [v] button for settings of an enum-type
            draw_drop_down_button(DropDownButton {
                corner: Point {
                    x: buttons.left,
                    y: buttons.top,
                },
                button_colour: Colours::COLOUR_YELLOW,
                state: state != 0,
                clickable: editable,
            });
        } else {
            // Draw [<][>] boxes for settings of an integer-type
            draw_arrow_buttons(ArrowButtons {
                corner: Point {
                    x: buttons.left,
                    y: buttons.top,
                },
                button_colour: Colours::COLOUR_YELLOW,
                state: state as u8,
                clickable_left: editable
                    && value
                        != if sd.test(SettingFlag::GuiZeroIsSpecial) {
                            0
                        } else {
                            min_val
                        },
                clickable_right: editable && value.cast_unsigned() != max_val,
            });
        }
        let (param1, param2) = value_param_data(sd.get_value_params(value));
        let label = get_string(
            sd.get_title(),
            [str_param(STR_CONFIG_SETTING_VALUE), param1, param2],
        );
        draw_string(
            text.left,
            text.right,
            text.top,
            &label,
            TextStyle {
                colour: TextColour::TC_LIGHT_BLUE,
                align: StringAlignment::SA_LEFT,
                underline: false,
                fontsize: FontSize::FS_NORMAL,
            },
        );
    }

    /// `CheatWindow::UpdateCheatPanelSize`.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "GUI dimensions and CHEATS_UI.len() (9) are non-negative and fit in u32"
    )]
    fn update_cheat_panel_size(&self, size: &mut Dimension) {
        let scaled = widget_dimensions();
        let mut width = 0_u32;
        for ce in &CHEATS_UI {
            match ce.kind {
                CheatKind::Bool { .. } => {
                    width = width.max(
                        get_string_bounding_box(
                            &get_string(ce.str, [str_param(STR_CONFIG_SETTING_ON)]),
                            FontSize::FS_NORMAL,
                        )
                        .width,
                    );
                    width = width.max(
                        get_string_bounding_box(
                            &get_string(ce.str, [str_param(STR_CONFIG_SETTING_OFF)]),
                            FontSize::FS_NORMAL,
                        )
                        .width,
                    );
                }

                CheatKind::Integer { .. } => match ce.str {
                    // Display date for change date cheat
                    STR_CHEAT_CHANGE_DATE => {
                        let max_date = convert_ymd_to_date(CalendarTime::MAX_YEAR, 11, 31);
                        width = width.max(
                            get_string_bounding_box(
                                &get_string(ce.str, [int_param(i64::from(max_date.base()))]),
                                FontSize::FS_NORMAL,
                            )
                            .width,
                        );
                    }

                    // Draw coloured flag for change company cheat
                    STR_CHEAT_CHANGE_COMPANY => {
                        width = width.max(
                            get_string_bounding_box(
                                &get_string(ce.str, [int_param(i64::from(MAX_COMPANIES))]),
                                FontSize::FS_NORMAL,
                            )
                            .width
                            .wrapping_add(scaled.hsep_wide as u32),
                        );
                    }

                    _ => {
                        width = width.max(
                            get_string_bounding_box(
                                &get_string(ce.str, [int_param(i64::MAX)]),
                                FontSize::FS_NORMAL,
                            )
                            .width,
                        );
                    }
                },
            }
        }

        let button_size = setting_button_size();
        let line_height = self
            .icon
            .get()
            .height
            .max(button_size.height)
            .max(get_height(FontSize::FS_NORMAL) as u32)
            .wrapping_add(scaled.framerect.vertical());
        self.line_height.set(line_height);

        size.width = width
            .wrapping_add((scaled.hsep_wide as u32).wrapping_mul(2))
            .wrapping_add(button_size.width);
        size.height = line_height.wrapping_mul(CHEATS_UI.len() as u32);
    }

    /// `CheatWindow::UpdateSettingsPanelSize`.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "GUI dimensions and sandbox_settings.len() are non-negative and fit in u32"
    )]
    fn update_settings_panel_size(&self, size: &mut Dimension) {
        let mut width = 0_u32;
        for &desc in &self.sandbox_settings {
            let sd = desc.as_int_setting_ref();

            let (param1, param2) = value_param_data(sd.get_value_params(sd.get_default_value()));
            let label = get_string(
                sd.get_title(),
                [str_param(STR_CONFIG_SETTING_VALUE), param1, param2],
            );
            width = width.max(get_string_bounding_box(&label, FontSize::FS_NORMAL).width);
        }

        let scaled = widget_dimensions();
        let button_size = setting_button_size();
        size.width = width
            .wrapping_add((scaled.hsep_wide as u32).wrapping_mul(2))
            .wrapping_add(button_size.width);
        size.height = self
            .line_height
            .get()
            .wrapping_mul(self.sandbox_settings.len() as u32);
    }

    /// `CheatWindow::CheatPanelClick`.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        reason = "GUI coordinates and btn index (< 9) fit in i32/u8"
    )]
    fn cheat_panel_click(&self, w: WindowRef, pt: Point) {
        let r = w
            .widget(WID_C_PANEL)
            .expect("cheat panel exists")
            .get_current_rect()
            .shrink(widget_dimensions().framerect);
        let btn = pt.y.wrapping_sub(r.top).cast_unsigned() / self.line_height.get();
        let mut x = pt.x.wrapping_sub(r.left);
        let rtl = current_text_dir() == TextDirection::TD_RTL;
        if rtl {
            x = r.width().wrapping_sub(1).wrapping_sub(x);
        }

        if (btn as usize) >= CHEATS_UI.len() {
            return;
        }

        let btn_num = CheatNumbers(btn as u8);
        let ce = &CHEATS_UI[btn as usize];
        let mut value = ce.read();
        let oldvalue = value;
        let button_width = setting_button_size().width as i32;

        if btn_num == CheatNumbers::CHT_CHANGE_DATE && x >= button_width {
            // Click at the date text directly.
            self.clicked_cheat.set(CheatNumbers::CHT_CHANGE_DATE);
            let current = get_string(STR_JUST_INT, [int_param(i64::from(value))]);
            show_query_string(
                &current,
                STR_CHEAT_CHANGE_DATE_QUERY_CAPT,
                8,
                w,
                CharSetFilter::CS_NUMERAL,
                QueryStringFlags::EMPTY.set(QueryStringFlag::AcceptUnchanged),
            );
            return;
        } else if btn_num == CheatNumbers::CHT_EDIT_MAX_HL && x >= button_width {
            self.clicked_cheat.set(CheatNumbers::CHT_EDIT_MAX_HL);
            let current = get_string(STR_JUST_INT, [int_param(i64::from(value))]);
            show_query_string(
                &current,
                STR_CHEAT_EDIT_MAX_HL_QUERY_CAPT,
                8,
                w,
                CharSetFilter::CS_NUMERAL,
                QueryStringFlags::EMPTY.set(QueryStringFlag::AcceptUnchanged),
            );
            return;
        }

        // Not clicking a button?
        if !is_inside_mm(
            x.cast_unsigned() as usize,
            0,
            button_width.cast_unsigned() as usize,
        ) {
            return;
        }

        self.clicked_setting.set(None);
        (ce.set_been_used)(true);

        match ce.kind {
            CheatKind::Bool { proc, .. } => {
                value ^= 1;
                if let Some(proc) = proc {
                    let _ = proc(value, 0);
                }
            }

            CheatKind::Integer { proc, .. } => {
                let dir = if x >= button_width / 2 { 1 } else { -1 };
                // Take whatever the function returns
                value = proc(value.wrapping_add(dir), dir);

                // The first cheat (money), doesn't return a different value.
                if value != oldvalue || btn_num == CheatNumbers::CHT_MONEY {
                    let side = i32::from((x >= button_width / 2) != rtl);
                    self.clicked.set(
                        (btn as i32)
                            .wrapping_mul(2)
                            .wrapping_add(1)
                            .wrapping_add(side),
                    );
                }
            }
        }

        if value != oldvalue {
            ce.write(value);
        }

        w.set_timeout();

        w.set_dirty();
    }

    /// `CheatWindow::SettingsPanelClick`.
    #[expect(
        clippy::cast_possible_wrap,
        clippy::cast_sign_loss,
        reason = "row is checked against i32::MAX (non-negative from get_row_from_widget); coordinates fit in i32"
    )]
    fn settings_panel_click(&self, w: WindowRef, pt: Point) {
        let scaled = widget_dimensions();
        let row = w.get_row_from_widget(
            pt.y,
            WID_C_SETTINGS,
            i32::from(scaled.framerect.top),
            self.line_height.get() as i32,
        );
        if row == i32::MAX {
            return;
        }

        let desc = self.sandbox_settings[row as usize];
        let sd = desc.as_int_setting_ref();

        if !sd.is_editable(false) {
            return;
        }

        let r = w
            .widget(WID_C_SETTINGS)
            .expect("settings panel exists")
            .get_current_rect()
            .shrink(scaled.framerect);
        let mut x = pt.x.wrapping_sub(r.left);
        let rtl = current_text_dir() == TextDirection::TD_RTL;
        if rtl {
            x = r.width().wrapping_sub(1).wrapping_sub(x);
        }

        let button_width = setting_button_size().width as i32;
        if x < button_width {
            self.change_setting_value(w, sd, x);
        } else {
            // Only open editbox if clicked for the second time, and only for types where it is sensible for.
            if self
                .last_clicked_setting
                .get()
                .is_some_and(|last| std::ptr::eq(last, sd))
                && !sd.is_bool_setting()
                && !sd.test(SettingFlag::GuiDropdown)
            {
                let object = std::ptr::from_ref(get_game_settings()).cast_mut().cast();
                let mut value64 = i64::from(sd.read_int(object));

                // Show the correct currency-translated value
                if sd.test(SettingFlag::GuiCurrency) {
                    value64 = value64.wrapping_mul(i64::from(get_currency().rate()));
                }

                // default, only numeric input allowed; special case, also allow '-' sign for negative input
                let charset_filter = if sd.min() < 0 {
                    CharSetFilter::CS_NUMERAL_SIGNED
                } else {
                    CharSetFilter::CS_NUMERAL
                };

                self.valuewindow_entry.set(Some(sd));

                // Limit string length to 14 so that MAX_INT32 * max currency rate doesn't exceed MAX_INT64.
                let text = get_string(STR_JUST_INT, [int_param(value64)]);
                show_query_string(
                    &text,
                    STR_CONFIG_SETTING_QUERY_CAPTION,
                    15,
                    w,
                    charset_filter,
                    QueryStringFlags::EMPTY.set(QueryStringFlag::EnableDefault),
                );
            }

            self.clicked_setting.set(Some(sd));
        }
    }

    /// `CheatWindow::ChangeSettingValue`.
    #[expect(
        clippy::cast_possible_wrap,
        reason = "button_width is small and fits in i32"
    )]
    fn change_setting_value(&self, w: WindowRef, sd: &'static SettingDesc, x: i32) {
        let object = std::ptr::from_ref(get_game_settings()).cast_mut().cast();
        let mut value = sd.read_int(object);
        let oldvalue = value;
        if sd.is_bool_setting() {
            value ^= 1;
        } else {
            // don't allow too fast scrolling
            if w.flags().test(WindowFlag::Timeout) && w.timeout_timer() > 1 {
                set_left_button_clicked(false);
                return;
            }

            // Add a dynamic step-size to the scroller. In a maximum of
            // 50-steps you should be able to get from min to max,
            // unless specified otherwise in the 'interval' variable
            // of the current setting.
            let min_val = sd.min();
            let max_val = sd.max();
            let mut step = if sd.interval() == 0 {
                max_val.wrapping_sub(min_val.cast_unsigned()) / 50
            } else {
                sd.interval().cast_unsigned()
            };
            if step == 0 {
                step = 1;
            }

            let button_width = setting_button_size().width as i32;
            // Increase or decrease the value and clamp it to extremes
            if x >= button_width / 2 {
                value = value.wrapping_add(step.cast_signed());
                if min_val < 0 {
                    native_assert!(max_val.cast_signed() >= 0);
                    if value > max_val.cast_signed() {
                        value = max_val.cast_signed();
                    }
                } else if value.cast_unsigned() > max_val {
                    value = max_val.cast_signed();
                }
                if value < min_val {
                    value = min_val; // skip between "disabled" and minimum
                }
            } else {
                value = value.wrapping_sub(step.cast_signed());
                if value < min_val {
                    value = if sd.test(SettingFlag::GuiZeroIsSpecial) {
                        0
                    } else {
                        min_val
                    };
                }
            }

            // Set up scroller timeout for numeric values
            if value != oldvalue {
                self.last_clicked_setting.set(None);
                self.clicked_setting.set(Some(sd));
                self.clicked.set(
                    if (x >= button_width / 2) == (current_text_dir() == TextDirection::TD_RTL) {
                        1
                    } else {
                        2
                    },
                );
                w.set_timeout();
                set_left_button_clicked(false);
            }
        }

        if value != oldvalue {
            let _ = set_int_setting_value(sd, value, false);
            w.set_dirty();
        }
    }
}

impl WindowHandler for CheatWindow {
    fn on_init(&self, _w: WindowRef) {
        self.icon
            .set(get_sprite_size(SPR_COMPANY_ICON, gui_zoom()).0);
    }

    fn draw_widget(&self, _w: WindowRef, r: Rect, widget: WidgetID) {
        match widget {
            WID_C_PANEL => self.draw_cheat_widget(r),
            WID_C_SETTINGS => self.draw_settings_widget(r),
            _ => {}
        }
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        match widget {
            WID_C_PANEL => self.update_cheat_panel_size(&mut size.size),
            WID_C_SETTINGS => self.update_settings_panel_size(&mut size.size),
            _ => {}
        }
    }

    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, _click_count: i32) {
        match widget {
            WID_C_PANEL => self.cheat_panel_click(w, pt),
            WID_C_SETTINGS => self.settings_panel_click(w, pt),
            _ => {}
        }
    }

    #[expect(
        clippy::cast_possible_wrap,
        clippy::cast_sign_loss,
        reason = "row is checked against i32::MAX (non-negative from get_row_from_widget)"
    )]
    fn on_tooltip(
        &self,
        w: WindowRef,
        pt: Point,
        widget: WidgetID,
        close_cond: TooltipCloseCondition,
    ) -> bool {
        if widget != WID_C_SETTINGS {
            return false;
        }

        let row = w.get_row_from_widget(
            pt.y,
            widget,
            i32::from(widget_dimensions().framerect.top),
            self.line_height.get() as i32,
        );
        if row == i32::MAX {
            return false;
        }

        let desc = self.sandbox_settings[row as usize];
        let sd = desc.as_int_setting_ref();
        gui_show_tooltips(Some(w), &get_encoded_string(sd.get_help(), &[]), close_cond);

        true
    }

    fn on_timeout(&self, w: WindowRef) {
        self.clicked_setting.set(None);
        self.clicked.set(0);
        w.set_dirty();
    }

    fn on_query_text_finished(&self, w: WindowRef, str: Option<&[u8]>) {
        // Was 'cancel' pressed or nothing entered?
        let Some(str) = str else {
            return;
        };
        if str.is_empty() {
            return;
        }

        if let Some(entry) = self.valuewindow_entry.get() {
            let sd = entry.as_int_setting_ref();

            let Some(mut llvalue) = parse_signed_integer_clamped_i64(str, 10) else {
                return;
            };

            // Save the correct currency-translated value
            if sd.test(SettingFlag::GuiCurrency) {
                llvalue /= i64::from(get_currency().rate());
            }

            let value = clamp_to_i32(llvalue);
            let _ = set_int_setting_value(sd, value, false);
        } else {
            let ce = &CHEATS_UI[usize::from(self.clicked_cheat.get().0)];
            let oldvalue = ce.read();
            let Some(value) = parse_signed_integer_clamped(str, 10) else {
                return;
            };
            (ce.set_been_used)(true);
            let value = match ce.kind {
                CheatKind::Integer { proc, .. } => proc(value, value.wrapping_sub(oldvalue)),
                CheatKind::Bool { proc, .. } => {
                    proc.map_or(value, |proc| proc(value, value.wrapping_sub(oldvalue)))
                }
            };

            if value != oldvalue {
                ce.write(value);
            }
        }

        self.valuewindow_entry.set(None);
        w.set_dirty();
    }
}

/// Window description of the cheats GUI (`_cheats_desc`).
pub(crate) static CHEATS_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "cheats",
    (0, 0),
    WindowClass::WC_CHEATS,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_CHEAT_WIDGETS,
);

/// `ShowCheatWindow`: open cheat window.
pub(crate) fn show_cheat_window() {
    close_window_by_id(WindowClass::WC_CHEATS, WindowNumber::from_base(0), true, 0);
    new_window(
        &CHEATS_DESC,
        |w| CheatWindow {
            clicked: Cell::new(0),
            clicked_cheat: Cell::new(CheatNumbers::CHT_MONEY),
            line_height: Cell::new(0),
            icon: Cell::new(Dimension {
                width: 0,
                height: 0,
            }),
            sandbox_settings: sandbox_settings(),
            clicked_setting: Cell::new(None),
            last_clicked_setting: Cell::new(None),
            valuewindow_entry: Cell::new(None),
            _daily_interval: WindowCalendarTimer::new(
                w,
                TPeriod {
                    trigger: Trigger::MONTH,
                    priority: Priority::NONE,
                },
                |_, w| w.set_dirty(),
            ),
        },
        |_, w| {
            w.init_nested(WindowNumber::from_base(0));
        },
    );
}
