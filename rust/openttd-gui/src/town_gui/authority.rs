/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The town local authority window (`view_town_authority`).

use openttd_core::strings_type::TextDirection;
use openttd_kernels::economy_type::Price;
use openttd_kernels::gfx_type::{Colours, FontSize, TextColour};
use openttd_kernels::gui_api::{
    CmdDoTownAction, CommandCallback, CompanyRef, Dimension, IntervalTimer, NWidgetPart, Point,
    PostedCommand, Rect, RustWindowDesc, SPR_COMPANY_ICON, SPR_EXCLUSIVE_TRANSPORT, TextStyle,
    TownAction, TownActions, TownRef, WidgetID, WidgetSize, WidgetType, WindowClass,
    WindowDefaultFlags, WindowHandler, WindowNumber, WindowPosition, WindowRef,
    allocate_window_desc_front, available_money, current_text_dir, draw_company_icon, draw_sprite,
    draw_string, draw_string_in, draw_string_multi_line, get_company_palette, get_height,
    get_sprite_size, get_string, get_string_id_bounding_box, get_string_multi_line_bounding_box,
    get_town_action_cost, gui_zoom, local_company, mark_whole_screen_dirty, maxdim, new_window,
    price, resize_window, settings_game, show_local_authority, snd_click_beep, town_action_mask,
    using_wallclock_units, widget_dimensions,
};
use openttd_kernels::services_assert::{native_assert, shared};
use openttd_kernels::strings_type::StringID;
use openttd_kernels::strings_type::StringParameterData::Integer;
use openttd_kernels::table::strings::{
    STR_CARGO_RATING_APPALLING, STR_CARGO_RATING_EXCELLENT, STR_CARGO_RATING_GOOD,
    STR_CARGO_RATING_MEDIOCRE, STR_CARGO_RATING_OUTSTANDING, STR_CARGO_RATING_POOR,
    STR_CARGO_RATING_VERY_GOOD, STR_CARGO_RATING_VERY_POOR, STR_ERROR_CAN_T_DO_THIS,
    STR_LOCAL_AUTHORITY_ACTION_SMALL_ADVERTISING_CAMPAIGN,
    STR_LOCAL_AUTHORITY_ACTION_TOOLTIP_BRIBE,
    STR_LOCAL_AUTHORITY_ACTION_TOOLTIP_EXCLUSIVE_TRANSPORT_MINUTES,
    STR_LOCAL_AUTHORITY_ACTION_TOOLTIP_EXCLUSIVE_TRANSPORT_MONTHS,
    STR_LOCAL_AUTHORITY_ACTION_TOOLTIP_LARGE_ADVERTISING,
    STR_LOCAL_AUTHORITY_ACTION_TOOLTIP_MEDIUM_ADVERTISING,
    STR_LOCAL_AUTHORITY_ACTION_TOOLTIP_NEW_BUILDINGS,
    STR_LOCAL_AUTHORITY_ACTION_TOOLTIP_ROAD_RECONSTRUCTION_MINUTES,
    STR_LOCAL_AUTHORITY_ACTION_TOOLTIP_ROAD_RECONSTRUCTION_MONTHS,
    STR_LOCAL_AUTHORITY_ACTION_TOOLTIP_SMALL_ADVERTISING,
    STR_LOCAL_AUTHORITY_ACTION_TOOLTIP_STATUE_OF_COMPANY, STR_LOCAL_AUTHORITY_ACTIONS_TITLE,
    STR_LOCAL_AUTHORITY_ACTIONS_TOOLTIP, STR_LOCAL_AUTHORITY_CAPTION,
    STR_LOCAL_AUTHORITY_COMPANY_RATING, STR_LOCAL_AUTHORITY_COMPANY_RATINGS,
    STR_LOCAL_AUTHORITY_DO_IT_BUTTON, STR_LOCAL_AUTHORITY_DO_IT_TOOLTIP, STR_LOCAL_AUTHORITY_ZONE,
    STR_LOCAL_AUTHORITY_ZONE_TOOLTIP,
};
use openttd_kernels::town_type::{
    RATING_APPALLING, RATING_EXCELLENT, RATING_GOOD, RATING_MEDIOCRE, RATING_POOR, RATING_VERYGOOD,
    RATING_VERYPOOR, TownID,
};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, nwidget, nwidget_id, set_fill, set_minimal_size, set_resize,
    set_string_tip, set_tool_tip,
};
use openttd_kernels::widgets::{
    WID_TA_ACTION_INFO, WID_TA_CAPTION, WID_TA_COMMAND_LIST, WID_TA_EXECUTE, WID_TA_RATING_INFO,
    WID_TA_ZONE_BUTTON,
};
use std::cell::Cell;

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_TOWN_AUTHORITY_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_BROWN),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_BROWN, WID_TA_CAPTION),
        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_BROWN, WID_TA_ZONE_BUTTON), set_minimal_size(50, 0), set_string_tip(STR_LOCAL_AUTHORITY_ZONE, STR_LOCAL_AUTHORITY_ZONE_TOOLTIP),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_BROWN),
    end_container(),
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_BROWN, WID_TA_RATING_INFO), set_minimal_size(317, 92), set_resize(1, 1), end_container(),
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_BROWN, WID_TA_COMMAND_LIST), set_minimal_size(317, 52), set_resize(1, 0), set_tool_tip(STR_LOCAL_AUTHORITY_ACTIONS_TOOLTIP), end_container(),
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_BROWN, WID_TA_ACTION_INFO), set_minimal_size(317, 52), set_resize(1, 0), end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_BROWN, WID_TA_EXECUTE), set_minimal_size(317, 12), set_resize(1, 0), set_fill(1, 0), set_string_tip(STR_LOCAL_AUTHORITY_DO_IT_BUTTON, STR_LOCAL_AUTHORITY_DO_IT_TOOLTIP),
        nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_BROWN),
    end_container(),
];

/// `_town_authority_desc`.
pub(crate) static TOWN_AUTHORITY_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "view_town_authority",
    (317, 222),
    WindowClass::WC_TOWN_AUTHORITY,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_TOWN_AUTHORITY_WIDGETS,
);

/// `TownAuthorityWindow`: town authority window.
struct TownAuthorityWindow {
    /// Town being displayed.
    town_id: TownID,
    /// Currently selected town action, `TownAction::End` means no action selected.
    sel_action: Cell<TownAction>,
    /// Actions that were available on the previous call to `OnPaint()`.
    displayed_actions_on_previous_painting: Cell<TownActions>,
    /// Actions that are enabled in settings.
    enabled_actions: Cell<TownActions>,
    /// Actions that are available to execute for the current company.
    available_actions: Cell<TownActions>,
    action_tooltips: [StringID; TownAction::End.to_underlying() as usize],
    /// Dimensions of company icon.
    icon_size: Cell<Dimension>,
    /// Dimensions of exclusive icon.
    exclusive_size: Cell<Dimension>,
    /// Redraw the whole window on a regular interval.
    _redraw_interval: IntervalTimer<Self>,
}

impl TownAuthorityWindow {
    /// `GetEnabledActions`: gets all town authority actions enabled in settings.
    fn get_enabled_actions() -> TownActions {
        let mut enabled = TownActions::ALL;
        let economy = &settings_game().economy;
        if !economy.fund_roads.get() {
            enabled.reset(TownAction::RoadRebuild);
        }
        if !economy.fund_buildings.get() {
            enabled.reset(TownAction::FundBuildings);
        }
        if !economy.exclusive_rights.get() {
            enabled.reset(TownAction::BuyRights);
        }
        if !economy.bribe.get() {
            enabled.reset(TownAction::Bribe);
        }
        enabled
    }

    /// `TownAuthorityWindow(desc, window_number)`.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the window number holds a TownID"
    )]
    fn open(window_number: WindowNumber) -> WindowRef {
        let town_id = TownID::from_base(window_number.base() as u16);
        let enabled = Self::get_enabled_actions();
        let realtime = using_wallclock_units(false);
        let action_tooltips = [
            STR_LOCAL_AUTHORITY_ACTION_TOOLTIP_SMALL_ADVERTISING,
            STR_LOCAL_AUTHORITY_ACTION_TOOLTIP_MEDIUM_ADVERTISING,
            STR_LOCAL_AUTHORITY_ACTION_TOOLTIP_LARGE_ADVERTISING,
            if realtime {
                STR_LOCAL_AUTHORITY_ACTION_TOOLTIP_ROAD_RECONSTRUCTION_MINUTES
            } else {
                STR_LOCAL_AUTHORITY_ACTION_TOOLTIP_ROAD_RECONSTRUCTION_MONTHS
            },
            STR_LOCAL_AUTHORITY_ACTION_TOOLTIP_STATUE_OF_COMPANY,
            STR_LOCAL_AUTHORITY_ACTION_TOOLTIP_NEW_BUILDINGS,
            if realtime {
                STR_LOCAL_AUTHORITY_ACTION_TOOLTIP_EXCLUSIVE_TRANSPORT_MINUTES
            } else {
                STR_LOCAL_AUTHORITY_ACTION_TOOLTIP_EXCLUSIVE_TRANSPORT_MONTHS
            },
            STR_LOCAL_AUTHORITY_ACTION_TOOLTIP_BRIBE,
        ];

        new_window(
            &TOWN_AUTHORITY_DESC,
            |w| Self {
                town_id,
                sel_action: Cell::new(TownAction::End),
                displayed_actions_on_previous_painting: Cell::new(TownActions::EMPTY),
                enabled_actions: Cell::new(enabled),
                available_actions: Cell::new(TownActions::EMPTY),
                action_tooltips,
                icon_size: Cell::new(Dimension::default()),
                exclusive_size: Cell::new(Dimension::default()),
                _redraw_interval: IntervalTimer::new(w, 3000, |_, w, _| w.set_dirty()),
            },
            |_, w| {
                w.init_nested(window_number);
            },
        )
    }

    /// `GetRatingString`.
    fn get_rating_string(rating: i32) -> StringID {
        if rating > RATING_EXCELLENT {
            return STR_CARGO_RATING_OUTSTANDING;
        }
        if rating > RATING_VERYGOOD {
            return STR_CARGO_RATING_EXCELLENT;
        }
        if rating > RATING_GOOD {
            return STR_CARGO_RATING_VERY_GOOD;
        }
        if rating > RATING_MEDIOCRE {
            return STR_CARGO_RATING_GOOD;
        }
        if rating > RATING_POOR {
            return STR_CARGO_RATING_MEDIOCRE;
        }
        if rating > RATING_VERYPOOR {
            return STR_CARGO_RATING_POOR;
        }
        if rating > RATING_APPALLING {
            return STR_CARGO_RATING_VERY_POOR;
        }
        STR_CARGO_RATING_APPALLING
    }

    /// `DrawRatings`: draw the contents of the ratings panel. May request a resize of the window
    /// if the contents does not fit.
    fn draw_ratings(&self, w: WindowRef) {
        let dims = widget_dimensions();
        let mut r = w
            .widget(WID_TA_RATING_INFO)
            .expect("WID_TA_RATING_INFO")
            .get_current_rect()
            .shrink(dims.framerect);

        let step_height = w.resize().step_height;
        let icon_size = self.icon_size.get();
        let exclusive_size = self.exclusive_size.get();
        let text_y_offset =
            (step_height.wrapping_sub(get_height(FontSize::FS_NORMAL).cast_unsigned()) / 2)
                .cast_signed();
        let icon_y_offset = (step_height.wrapping_sub(icon_size.height) / 2).cast_signed();
        let exclusive_y_offset =
            (step_height.wrapping_sub(exclusive_size.height) / 2).cast_signed();

        let header = get_string(STR_LOCAL_AUTHORITY_COMPANY_RATINGS, []);
        draw_string(
            r.left,
            r.right,
            r.top + text_y_offset,
            &header,
            TextStyle::DEFAULT,
        );
        r.top = r.top.wrapping_add_unsigned(step_height);

        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let hsep = dims.hsep_normal.cast_unsigned();
        let icon = r.with_width(icon_size.width.cast_signed(), rtl);
        let exclusive = r
            .indent(icon_size.width.wrapping_add(hsep).cast_signed(), rtl)
            .with_width(exclusive_size.width.cast_signed(), rtl);
        let mut text = r.indent(
            icon_size
                .width
                .wrapping_add(hsep)
                .wrapping_add(exclusive_size.width)
                .wrapping_add(hsep)
                .cast_signed(),
            rtl,
        );

        let town = TownRef::get(self.town_id);
        let have_ratings = town.have_ratings();
        let exclusivity = town.exclusivity();

        /* Draw list of companies */
        for c in CompanyRef::iterate_all() {
            let cid = c.index();
            if have_ratings.test(cid) || exclusivity == cid {
                draw_company_icon(cid, icon.left, text.top + icon_y_offset);

                if exclusivity == cid {
                    draw_sprite(
                        SPR_EXCLUSIVE_TRANSPORT,
                        get_company_palette(cid),
                        exclusive.left,
                        text.top + exclusive_y_offset,
                        None,
                        gui_zoom(),
                    );
                }

                let rating = i32::from(town.rating(cid));
                let line = get_string(
                    STR_LOCAL_AUTHORITY_COMPANY_RATING,
                    [
                        Integer(cid.base().into()),
                        Integer(cid.base().into()),
                        Integer(Self::get_rating_string(rating).base().into()),
                    ],
                );
                draw_string(
                    text.left,
                    text.right,
                    text.top + text_y_offset,
                    &line,
                    TextStyle::DEFAULT,
                );
                text.top = text.top.wrapping_add_unsigned(step_height);
            }
        }

        text.bottom = text.top - 1;
        if text.bottom > r.bottom {
            /* If the company list is too big to fit, mark ourself dirty and draw again. */
            resize_window(w, 0, text.bottom - r.bottom, false, true);
        }
    }

    /// `DrawActions`: draws the contents of the actions panel. May re-initialise window to resize
    /// panel, if the list does not fit.
    fn draw_actions(&self, w: WindowRef) {
        let mut r = w
            .widget(WID_TA_COMMAND_LIST)
            .expect("WID_TA_COMMAND_LIST")
            .get_current_rect()
            .shrink(widget_dimensions().framerect);

        let line_height = get_height(FontSize::FS_NORMAL);
        let title = get_string(STR_LOCAL_AUTHORITY_ACTIONS_TITLE, []);
        draw_string_in(r, &title, TextStyle::DEFAULT);
        r.top += line_height;

        let enabled = self.enabled_actions.get();
        let available = self.available_actions.get();
        let sel = self.sel_action.get();

        /* Draw list of actions */
        for i in TownAction::range(TownAction::AdvertiseSmall, TownAction::End) {
            /* Don't show actions if disabled in settings. */
            if !enabled.test(i) {
                continue;
            }

            /* Set colour of action based on ability to execute and if selected. */
            let mut action_colour = TextColour::TC_GREY.with_flag(TextColour::TC_NO_SHADE);
            if available.test(i) {
                action_colour = TextColour::TC_ORANGE;
            }
            if sel == i {
                action_colour = TextColour::TC_WHITE;
            }

            let label = get_string(
                StringID::from_base(
                    STR_LOCAL_AUTHORITY_ACTION_SMALL_ADVERTISING_CAMPAIGN.base()
                        + u32::from(i.to_underlying()),
                ),
                [],
            );
            draw_string_in(
                r,
                &label,
                TextStyle {
                    colour: action_colour,
                    ..TextStyle::DEFAULT
                },
            );
            r.top += line_height;
        }
    }

    /// Post `CMD_DO_TOWN_ACTION` for the selected action.
    fn execute_selected(&self) {
        let town = TownRef::get(self.town_id);
        CmdDoTownAction {
            town_id: self.town_id,
            action: self.sel_action.get(),
        }
        .post_at(town.xy(), STR_ERROR_CAN_T_DO_THIS, CommandCallback::NONE);
    }
}

impl WindowHandler for TownAuthorityWindow {
    fn on_init(&self, _w: WindowRef) {
        self.icon_size
            .set(get_sprite_size(SPR_COMPANY_ICON, gui_zoom()).0);
        self.exclusive_size
            .set(get_sprite_size(SPR_EXCLUSIVE_TRANSPORT, gui_zoom()).0);
    }

    fn on_paint(&self, w: WindowRef) {
        let town = TownRef::get(self.town_id);
        let available = town_action_mask(local_company(shared()), town);
        self.available_actions.set(available);
        if available != self.displayed_actions_on_previous_painting.get() {
            w.set_dirty();
        }
        self.displayed_actions_on_previous_painting.set(available);

        w.set_widget_lowered_state(WID_TA_ZONE_BUTTON, town.show_zone());
        let sel = self.sel_action.get();
        w.set_widget_disabled_state(
            WID_TA_EXECUTE,
            sel == TownAction::End || !available.test(sel),
        );

        w.draw_widgets();
        if !w.is_shaded() {
            self.draw_ratings(w);
            self.draw_actions(w);
        }
    }

    fn get_widget_string(&self, w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        if widget == WID_TA_CAPTION {
            return get_string(
                STR_LOCAL_AUTHORITY_CAPTION,
                [Integer(i64::from(w.window_number().base()).cast_unsigned())],
            );
        }

        WindowRef::base_get_widget_string(stringid)
    }

    fn draw_widget(&self, _w: WindowRef, r: Rect, widget: WidgetID) {
        if widget == WID_TA_ACTION_INFO {
            let sel = self.sel_action.get();
            if sel != TownAction::End {
                let action_cost = price(Price::PR_TOWN_ACTION)
                    .saturating_mul(i64::from(get_town_action_cost(sel)))
                    >> 8;
                let local = local_company(shared());
                let affordable =
                    CompanyRef::is_valid_id(local) && action_cost < available_money(local);

                let text = get_string(
                    self.action_tooltips[usize::from(sel.to_underlying())],
                    [Integer(action_cost.cast_unsigned())],
                );
                draw_string_multi_line(
                    r.shrink(widget_dimensions().framerect),
                    &text,
                    TextStyle {
                        colour: if affordable {
                            TextColour::TC_YELLOW
                        } else {
                            TextColour::TC_RED
                        },
                        ..TextStyle::DEFAULT
                    },
                );
            }
        }
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        let padding = size.padding;
        match widget {
            WID_TA_ACTION_INFO => {
                native_assert!(
                    size.size.width > padding.width && size.size.height > padding.height
                );
                let mut d = Dimension {
                    width: 0,
                    height: 0,
                };
                for i in TownAction::range(TownAction::AdvertiseSmall, TownAction::End) {
                    let action_price = price(Price::PR_TOWN_ACTION)
                        .saturating_mul(i64::from(get_town_action_cost(i)))
                        >> 8;
                    let text = get_string(
                        self.action_tooltips[usize::from(i.to_underlying())],
                        [Integer(action_price.cast_unsigned())],
                    );
                    d = maxdim(
                        d,
                        get_string_multi_line_bounding_box(&text, size.size, FontSize::FS_NORMAL),
                    );
                }
                d.width = d.width.wrapping_add(padding.width);
                d.height = d.height.wrapping_add(padding.height);
                size.size = maxdim(size.size, d);
            }

            WID_TA_COMMAND_LIST => {
                size.size.height = (u32::from(TownAction::End.to_underlying()) + 1)
                    * get_height(FontSize::FS_NORMAL).cast_unsigned()
                    + padding.height;
                size.size.width = get_string_id_bounding_box(
                    STR_LOCAL_AUTHORITY_ACTIONS_TITLE,
                    FontSize::FS_NORMAL,
                )
                .width;
                for i in TownAction::range(TownAction::AdvertiseSmall, TownAction::End) {
                    let item = get_string_id_bounding_box(
                        StringID::from_base(
                            STR_LOCAL_AUTHORITY_ACTION_SMALL_ADVERTISING_CAMPAIGN.base()
                                + u32::from(i.to_underlying()),
                        ),
                        FontSize::FS_NORMAL,
                    )
                    .width
                        + padding.width;
                    size.size.width = size.size.width.max(item);
                }
                size.size.width += padding.width;
            }

            WID_TA_RATING_INFO => {
                let vsep = widget_dimensions().vsep_normal.cast_unsigned();
                let h = (self.icon_size.get().height + vsep)
                    .max(self.exclusive_size.get().height + vsep)
                    .max(get_height(FontSize::FS_NORMAL).cast_unsigned());
                size.fill.height = h;
                size.resize.height = h;
                size.size.height = 9 * h + padding.height;
            }

            _ => {}
        }
    }

    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, click_count: i32) {
        match widget {
            WID_TA_ZONE_BUTTON => {
                let town = TownRef::get(self.town_id);
                let new_show_state = !town.show_zone();

                show_local_authority(self.town_id, new_show_state);

                town.set_show_zone(new_show_state);
                w.set_widget_lowered_state(widget, new_show_state);
                snd_click_beep();
                mark_whole_screen_dirty();
            }

            WID_TA_COMMAND_LIST => {
                let y = w.get_row_from_widget(
                    pt.y,
                    WID_TA_COMMAND_LIST,
                    1,
                    get_height(FontSize::FS_NORMAL),
                ) - 1;
                let Ok(y) = u32::try_from(y) else {
                    return;
                };
                let Some(action) = self.enabled_actions.get().get_nth_set_bit(y) else {
                    return;
                };

                self.sel_action.set(action);
                w.set_dirty();

                /* When double-clicking, continue */
                if click_count == 1 || !self.available_actions.get().test(action) {
                    return;
                }
                self.execute_selected();
            }

            WID_TA_EXECUTE => {
                self.execute_selected();
            }

            _ => {}
        }
    }

    fn on_invalidate_data(&self, _w: WindowRef, _data: i32, gui_scope: bool) {
        if !gui_scope {
            return;
        }

        let enabled = Self::get_enabled_actions();
        self.enabled_actions.set(enabled);
        if !enabled.test(self.sel_action.get()) {
            self.sel_action.set(TownAction::End);
        }
    }
}

/// `ShowTownAuthorityWindow`.
pub(super) fn show_town_authority_window(town: WindowNumber) {
    allocate_window_desc_front(&TOWN_AUTHORITY_DESC, town, TownAuthorityWindow::open);
}
