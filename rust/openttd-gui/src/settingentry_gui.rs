/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Classes for handling display of individual configuration settings (`settingentry_gui.h`,
//! `settingentry_gui.cpp`).
//!
//! The settings tree is a process-wide static built once on first use and lent as `&'static`.
//! `ResetAll` and changed settings can run callbacks that reinitialise or invalidate the options
//! window while walking the tree, so mutable display state (`flags` and `folded`) lives in
//! [`Cell`]s and no exclusive borrow of the tree is ever held.

use openttd_core::bitmath_func::{has_bit, set_bit};
use openttd_core::strings_type::TextDirection;
use openttd_kernels::gfx_type::{Colours, FontSize, StringAlignment, TextColour};
use openttd_kernels::gui_api::{
    ArrowButtons, BoolButton, ColourShade, CompanyRef, Dimension, DropDownButton, GameSettings,
    GameState, PAL_NONE, SPR_CIRCLE_FOLDED, SPR_CIRCLE_UNFOLDED, SettingCategory, SettingDesc,
    SettingFlag, SettingType, StringFilter, TextStyle, current_text_dir,
    draw_arrow_buttons, draw_bool_button, draw_drop_down_button, draw_sprite, draw_string,
    game_mode, get_colour_gradient, get_game_settings, get_height, get_setting_from_name,
    get_string, get_string_height, gfx_draw_line, local_company, set_int_setting_value,
    setting_button_size, settings_client, settings_newgame, widget_dimensions,
};
use openttd_kernels::openttd::GameMode;
use openttd_kernels::services_assert::{native_assert, shared};
use openttd_kernels::strings_type::{StringID, StringParameterData};
use openttd_kernels::zoom_type::ZoomLevel;
use openttd_kernels::table::strings::{
    STR_CONFIG_SETTING_ACCIDENTS, STR_CONFIG_SETTING_ACCOUNTING, STR_CONFIG_SETTING_ADVISORS,
    STR_CONFIG_SETTING_AI, STR_CONFIG_SETTING_AI_NPC, STR_CONFIG_SETTING_COMPANY,
    STR_CONFIG_SETTING_ENVIRONMENT, STR_CONFIG_SETTING_ENVIRONMENT_AUTHORITIES,
    STR_CONFIG_SETTING_ENVIRONMENT_CARGODIST, STR_CONFIG_SETTING_ENVIRONMENT_INDUSTRIES,
    STR_CONFIG_SETTING_ENVIRONMENT_TIME, STR_CONFIG_SETTING_ENVIRONMENT_TOWNS,
    STR_CONFIG_SETTING_ENVIRONMENT_TREES, STR_CONFIG_SETTING_GENWORLD, STR_CONFIG_SETTING_GRAPHICS,
    STR_CONFIG_SETTING_INTERFACE, STR_CONFIG_SETTING_INTERFACE_CONSTRUCTION,
    STR_CONFIG_SETTING_INTERFACE_GENERAL, STR_CONFIG_SETTING_INTERFACE_VIEWPORTS,
    STR_CONFIG_SETTING_LIMITATIONS, STR_CONFIG_SETTING_LOCALISATION, STR_CONFIG_SETTING_NETWORK,
    STR_CONFIG_SETTING_SOUND, STR_CONFIG_SETTING_VALUE, STR_CONFIG_SETTING_VEHICLES,
    STR_CONFIG_SETTING_VEHICLES_ORDERS, STR_CONFIG_SETTING_VEHICLES_PHYSICS,
    STR_CONFIG_SETTING_VEHICLES_ROUTING, STR_EMPTY,
};
use std::cell::Cell;
use std::ffi::c_void;

/// Flags for [`SettingEntry`].
///
/// [`SEF_BUTTONS_MASK`] matches expectations of the formal parameter `state` of
/// [`draw_arrow_buttons`].
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SettingEntryFlag(u8);
impl SettingEntryFlag {
    /// Of a numeric setting entry, the left button is depressed.
    pub(crate) const LeftDepressed: Self = Self(0);
    /// Of a numeric setting entry, the right button is depressed.
    pub(crate) const RightDepressed: Self = Self(1);
    /// This entry is the last one in a (sub-)page.
    pub(crate) const LastField: Self = Self(2);
    /// Entry is hidden by the string filter.
    pub(crate) const Filtered: Self = Self(3);
}

/// Bitset of [`SettingEntryFlag`].
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct SettingEntryFlags(u8);
openttd_core::impl_enum_bitset!(
    SettingEntryFlags,
    SettingEntryFlag,
    u8;
    EMPTY,
    from_element,
    test,
    set,
    reset
);
impl SettingEntryFlags {
    /// Underlying bitmask integer (`base()`).
    pub(crate) const fn base(self) -> u8 {
        self.0
    }

    /// Bitwise intersection (`a & b`).
    pub(crate) const fn intersect(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }

    /// Set or clear `element` according to `value`.
    const fn with_flag(self, element: SettingEntryFlag, value: bool) -> Self {
        if value {
            self.set(element)
        } else {
            self.reset(element)
        }
    }
}

/// Mask for button flags (`SEF_BUTTONS_MASK`).
pub(crate) const SEF_BUTTONS_MASK: SettingEntryFlags = SettingEntryFlags::EMPTY
    .set(SettingEntryFlag::LeftDepressed)
    .set(SettingEntryFlag::RightDepressed);

/// How the list of advanced settings is filtered (`RestrictionMode`).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct RestrictionMode(u8);
impl RestrictionMode {
    /// Display settings associated to the "basic" list.
    pub(crate) const RM_BASIC: Self = Self(0);
    /// Display settings associated to the "advanced" list.
    pub(crate) const RM_ADVANCED: Self = Self(1);
    /// List all settings regardless of the default/newgame/... values.
    pub(crate) const RM_ALL: Self = Self(2);
    /// Show only settings which are different compared to default values.
    pub(crate) const RM_CHANGED_AGAINST_DEFAULT: Self = Self(3);
    /// Show only settings which are different compared to the user's new game setting values.
    pub(crate) const RM_CHANGED_AGAINST_NEW: Self = Self(4);
    /// End for iteration.
    pub(crate) const RM_END: Self = Self(5);

    /// Convert from raw integer.
    pub(crate) const fn from_underlying(value: u8) -> Self {
        Self(value)
    }

    /// Underlying raw integer.
    pub(crate) const fn to_underlying(self) -> u8 {
        self.0
    }

    /// Increment mode (`++mode`).
    const fn next(self) -> Self {
        Self(self.0.wrapping_add(1))
    }
}

/// Filter for settings list (`SettingFilter`).
pub(crate) struct SettingFilter {
    /// Filter string.
    pub(crate) string: StringFilter,
    /// Minimum category needed to display all filtered strings (`RM_BASIC`, `RM_ADVANCED`, or
    /// `RM_ALL`).
    pub(crate) min_cat: RestrictionMode,
    /// Whether the type hides filtered strings.
    pub(crate) type_hides: bool,
    /// Filter based on category.
    pub(crate) mode: RestrictionMode,
    /// Filter based on type.
    pub(crate) r#type: SettingType,
}

impl SettingFilter {
    /// Default filter before constructor setup.
    pub(crate) const fn new() -> Self {
        Self {
            string: StringFilter::new(None, true),
            min_cat: RestrictionMode::RM_BASIC,
            type_hides: false,
            mode: RestrictionMode::RM_BASIC,
            r#type: SettingType::ST_GAME,
        }
    }
}

/// `BaseSettingEntry::circle_size`: dimension of the circle +/- icon.
static CIRCLE_SIZE: GameState<Dimension> = GameState::new(Dimension {
    width: 0,
    height: 0,
});
/// `BaseSettingEntry::line_height`: height of a single setting.
static LINE_HEIGHT: GameState<i32> = GameState::new(0);

/// Read `BaseSettingEntry::circle_size`.
#[expect(unsafe_code, reason = "one load of the serialized static")]
pub(crate) fn circle_size() -> Dimension {
    // SAFETY: The contract of `GameState`; one load.
    unsafe { CIRCLE_SIZE.get().read() }
}

/// Store `BaseSettingEntry::circle_size`.
#[expect(unsafe_code, reason = "one store of the serialized static")]
pub(crate) fn set_circle_size(value: Dimension) {
    // SAFETY: The contract of `GameState`; one store.
    unsafe { CIRCLE_SIZE.get().write(value) };
}

/// Read `BaseSettingEntry::line_height`.
#[expect(unsafe_code, reason = "one load of the serialized static")]
pub(crate) fn line_height() -> i32 {
    // SAFETY: The contract of `GameState`; one load.
    unsafe { LINE_HEIGHT.get().read() }
}

/// Store `BaseSettingEntry::line_height`.
#[expect(unsafe_code, reason = "one store of the serialized static")]
pub(crate) fn set_line_height(value: i32) {
    // SAFETY: The contract of `GameState`; one store.
    unsafe { LINE_HEIGHT.get().write(value) };
}

/// Parameters shared across a settings-tree draw pass.
pub(crate) struct DrawParams<'a> {
    /// Pointer to current values of all settings.
    pub(crate) settings_ptr: &'static GameSettings,
    /// Left-most position in window/panel to start drawing `first_row`.
    pub(crate) left: i32,
    /// Right-most x position to draw strings at.
    pub(crate) right: i32,
    /// Upper-most position in window/panel to start drawing `first_row`.
    pub(crate) y: i32,
    /// First row number to draw.
    pub(crate) first_row: u32,
    /// Row-number to stop drawing (the row-number of the row below the last row to draw).
    pub(crate) max_row: u32,
    /// Selected entry by the user.
    pub(crate) selected: Option<&'a SettingEntry>,
}

/// Convert `GetValueParams`'s second optional integer into a `StringParameterData`.
pub(crate) fn value_param_data(
    (str_id, value): (StringID, Option<i32>),
) -> (StringParameterData<'static>, StringParameterData<'static>) {
    let param1 = StringParameterData::Integer(str_id.base().into());
    let param2 = value.map_or(StringParameterData::Empty, |v| {
        StringParameterData::Integer(i64::from(v).cast_unsigned())
    });
    (param1, param2)
}

/// `ResolveObject`: select the object holding the value of `sd`.
pub(crate) fn resolve_object(
    settings_ptr: &'static GameSettings,
    sd: &SettingDesc,
) -> *mut c_void {
    if sd.test(SettingFlag::PerCompany) {
        let lc = local_company(shared());
        if CompanyRef::is_valid_id(lc) && game_mode() != GameMode::GM_MENU {
            return CompanyRef::from_id(lc).settings().cast();
        }
        return settings_client().company.as_ptr().cast();
    }
    std::ptr::from_ref(settings_ptr).cast_mut().cast()
}

/// Standard setting (`SettingEntry`).
pub(crate) struct SettingEntry {
    /// Flags of the setting entry.
    flags: Cell<SettingEntryFlags>,
    /// Nesting level of this setting entry.
    pub(crate) level: u8,
    /// Setting description of the setting.
    pub(crate) setting: &'static SettingDesc,
}

/// Data structure describing one page of settings in the settings window (`SettingsPage`).
pub(crate) struct SettingsPage {
    /// Flags of the setting entry.
    flags: Cell<SettingEntryFlags>,
    /// Nesting level of this setting entry.
    pub(crate) level: u8,
    /// Title of the sub-page.
    title: StringID,
    /// Sub-page is folded (not visible except for its title).
    pub(crate) folded: Cell<bool>,
    /// Settings on this page.
    entries: Vec<BaseSettingEntry>,
}

/// Either a leaf setting or a sub-page (`BaseSettingEntry`).
pub(crate) enum BaseSettingEntry {
    /// Standard setting (`SettingEntry`).
    Setting(SettingEntry),
    /// Sub-page (`SettingsPage`).
    Page(SettingsPage),
}

/// Container for [`BaseSettingEntry`] (`SettingsContainer`).
pub(crate) struct SettingsContainer {
    /// Settings on this page.
    entries: Vec<BaseSettingEntry>,
}

impl BaseSettingEntry {
    /// Nesting level of this entry.
    pub(crate) fn level(&self) -> u8 {
        match self {
            Self::Setting(entry) => entry.level,
            Self::Page(page) => page.level,
        }
    }

    /// Flags cell of this entry.
    fn flags_cell(&self) -> &Cell<SettingEntryFlags> {
        match self {
            Self::Setting(entry) => &entry.flags,
            Self::Page(page) => &page.flags,
        }
    }

    /// Check whether an entry is hidden due to filters (`IsFiltered`).
    fn is_filtered(&self) -> bool {
        self.flags_cell().get().test(SettingEntryFlag::Filtered)
    }

    /// Set whether this is the last visible entry of the parent node (`SetLastField`).
    fn set_last_field(&self, last_field: bool) {
        let cell = self.flags_cell();
        cell.set(cell.get().with_flag(SettingEntryFlag::LastField, last_field));
    }

    /// Reset this entry (or sub-page) to default values (`ResetAll`).
    fn reset_all(&self) {
        match self {
            Self::Setting(entry) => entry.reset_all(),
            Self::Page(page) => page.reset_all(),
        }
    }

    /// Recursively close all (filtered) folds of sub-pages (`FoldAll`).
    fn fold_all(&self) {
        if let Self::Page(page) = self {
            page.fold_all();
        }
    }

    /// Recursively open all (filtered) folds of sub-pages (`UnFoldAll`).
    fn unfold_all(&self) {
        if let Self::Page(page) = self {
            page.unfold_all();
        }
    }

    /// Return number of rows needed to display the (filtered) entry (`Length`).
    fn length(&self) -> u32 {
        match self {
            Self::Setting(entry) => entry.length(),
            Self::Page(page) => page.length(),
        }
    }

    /// Recursively accumulate the folding state of the (filtered) tree (`GetFoldingState`).
    fn get_folding_state(&self, all_folded: &mut bool, all_unfolded: &mut bool) {
        if let Self::Page(page) = self {
            page.get_folding_state(all_folded, all_unfolded);
        }
    }

    /// Check whether an entry is visible and not folded or filtered away (`IsVisible`).
    ///
    /// Note: This does not consider the scrolling range; it might still require scrolling to make
    /// the setting really visible.
    fn is_visible(&self, item: &SettingEntry) -> bool {
        match self {
            Self::Setting(entry) => !entry.is_filtered() && std::ptr::eq(entry, item),
            Self::Page(page) => page.is_visible(item),
        }
    }

    /// Find setting entry at row `row_num` (`FindEntry`).
    fn find_entry(&'static self, row_num: u32, cur_row: &mut u32) -> Option<&'static Self> {
        if self.is_filtered() {
            return None;
        }
        if row_num == *cur_row {
            return Some(self);
        }
        *cur_row = cur_row.wrapping_add(1);
        match self {
            Self::Setting(_) => None,
            Self::Page(page) => {
                if page.folded.get() {
                    return None;
                }
                find_entry_in(&page.entries, row_num, cur_row)
            }
        }
    }

    /// Update the filter state (`UpdateFilterState`).
    fn update_filter_state(&self, filter: &mut SettingFilter, force_visible: bool) -> bool {
        match self {
            Self::Setting(entry) => entry.update_filter_state(filter, force_visible),
            Self::Page(page) => page.update_filter_state(filter, force_visible),
        }
    }

    /// Draw a row in the settings panel (`BaseSettingEntry::Draw` / `SettingsPage::Draw`).
    ///
    /// The scrollbar uses rows of the page, while the page data structure is a tree of
    /// `SettingsPage` and `SettingEntry` objects. As a result, the drawing routine traverses the
    /// tree from top to bottom, counting rows in `cur_row` until it reaches `first_row`. Then it
    /// enables drawing rows while traversing until `max_row` is reached, at which point drawing is
    /// terminated.
    ///
    /// The `parent_last` parameter ensures that the vertical lines at the left are only drawn when
    /// another entry follows, preventing a stray left-most vertical line by setting bit `i` when
    /// page level `i` is its last field.
    fn draw(&self, params: &DrawParams<'_>, mut cur_row: u32, mut parent_last: u32) -> u32 {
        if self.is_filtered() {
            return cur_row;
        }
        if cur_row >= params.max_row {
            return cur_row;
        }

        cur_row = self.draw_row(params, cur_row, parent_last);

        if let Self::Page(page) = self
            && !page.folded.get()
        {
            if page.flags.get().test(SettingEntryFlag::LastField) {
                native_assert!(usize::from(page.level) < 8 * size_of_val(&parent_last));
                set_bit(&mut parent_last, page.level); // Add own last-field state
            }

            cur_row = draw_container(&page.entries, params, cur_row, parent_last);
        }

        cur_row
    }

    /// `BaseSettingEntry::Draw`: draw this single row (tree lines and setting/page content).
    fn draw_row(&self, params: &DrawParams<'_>, cur_row: u32, parent_last: u32) -> u32 {
        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let cw = circle_size().width.cast_signed();
        let offset = (if rtl { cw.wrapping_neg() } else { cw }) / 2;
        let scaled = widget_dimensions();
        let level_width = if rtl {
            scaled.hsep_indent.wrapping_neg()
        } else {
            scaled.hsep_indent
        };

        let mut x = if rtl { params.right } else { params.left };
        if cur_row >= params.first_row {
            let colour = get_colour_gradient(Colours::COLOUR_ORANGE, ColourShade::SHADE_NORMAL);
            let lh = line_height();
            let y = params.y.wrapping_add(
                cur_row
                    .wrapping_sub(params.first_row)
                    .cast_signed()
                    .wrapping_mul(lh),
            ); // Compute correct y start position

            // Draw vertical for parent nesting levels
            for lvl in 0..self.level() {
                if !has_bit(parent_last, lvl) {
                    gfx_draw_line(
                        x.wrapping_add(offset),
                        y,
                        x.wrapping_add(offset),
                        y.wrapping_add(lh).wrapping_sub(1),
                        colour,
                        1,
                        0,
                    );
                }
                x = x.wrapping_add(level_width);
            }
            // draw own |- prefix
            let halfway_y = y.wrapping_add(lh / 2);
            let bottom_y = if self.flags_cell().get().test(SettingEntryFlag::LastField) {
                halfway_y
            } else {
                y.wrapping_add(lh).wrapping_sub(1)
            };
            gfx_draw_line(
                x.wrapping_add(offset),
                y,
                x.wrapping_add(offset),
                bottom_y,
                colour,
                1,
                0,
            );
            // Small horizontal line from the last vertical line
            let hsep = if rtl {
                scaled.hsep_normal.wrapping_neg()
            } else {
                scaled.hsep_normal
            };
            gfx_draw_line(
                x.wrapping_add(offset),
                halfway_y,
                x.wrapping_add(level_width).wrapping_sub(hsep),
                halfway_y,
                colour,
                1,
                0,
            );
            x = x.wrapping_add(level_width);

            let (left, right) = if rtl {
                (params.left, x)
            } else {
                (x, params.right)
            };
            match self {
                Self::Setting(entry) => {
                    let highlight = params
                        .selected
                        .is_some_and(|selected| std::ptr::eq(entry, selected));
                    entry.draw_setting(params.settings_ptr, left, right, y, highlight);
                }
                Self::Page(page) => page.draw_setting(left, right, y),
            }
        }
        cur_row.wrapping_add(1)
    }
}

impl SettingEntry {
    /// Check whether this entry is hidden due to filters.
    fn is_filtered(&self) -> bool {
        self.flags.get().test(SettingEntryFlag::Filtered)
    }

    /// Sets the given setting entry to its default value (`ResetAll`).
    fn reset_all(&self) {
        set_int_setting_value(self.setting, self.setting.get_default_value(), false);
    }

    /// Set the button-depressed flags (`LeftDepressed` and `RightDepressed`) to a specified value
    /// (`SetButtons`).
    pub(crate) fn set_buttons(&self, new_val: SettingEntryFlags) {
        // Should not touch any flags outside the buttons
        native_assert!(new_val.intersect(SEF_BUTTONS_MASK) == new_val);
        let flags = self
            .flags
            .get()
            .with_flag(
                SettingEntryFlag::LeftDepressed,
                new_val.test(SettingEntryFlag::LeftDepressed),
            )
            .with_flag(
                SettingEntryFlag::RightDepressed,
                new_val.test(SettingEntryFlag::RightDepressed),
            );
        self.flags.set(flags);
    }

    /// Return number of rows needed to display the (filtered) entry (`Length`).
    fn length(&self) -> u32 {
        u32::from(!self.is_filtered())
    }

    /// Get the biggest height of the help text, if the width is at least `maxw`. Help text gets
    /// wrapped if needed (`GetMaxHelpHeight`).
    pub(crate) fn get_max_help_height(&self, maxw: i32) -> u32 {
        let help = get_string(self.setting.get_help(), []);
        get_string_height(&help, maxw, FontSize::FS_NORMAL).cast_unsigned()
    }

    /// Checks whether an entry shall be made visible based on the restriction mode
    /// (`IsVisibleByRestrictionMode`).
    fn is_visible_by_restriction_mode(&self, mode: RestrictionMode) -> bool {
        // There shall not be any restriction, i.e. all settings shall be visible.
        if mode == RestrictionMode::RM_ALL {
            return true;
        }

        let sd = self.setting;

        if mode == RestrictionMode::RM_BASIC {
            return (sd.cat().to_underlying() & SettingCategory::SC_BASIC_LIST.to_underlying())
                != 0;
        }
        if mode == RestrictionMode::RM_ADVANCED {
            return (sd.cat().to_underlying() & SettingCategory::SC_ADVANCED_LIST.to_underlying())
                != 0;
        }

        // Read the current value.
        let object = resolve_object(get_game_settings(), sd);
        let current_value = sd.read_int(object);
        let filter_value;

        if mode == RestrictionMode::RM_CHANGED_AGAINST_DEFAULT {
            // This entry shall only be visible, if the value deviates from its default value.

            // Read the default value.
            filter_value = sd.get_default_value();
        } else {
            native_assert!(mode == RestrictionMode::RM_CHANGED_AGAINST_NEW);
            // This entry shall only be visible, if the value deviates from
            // its value as used when starting a new game.

            // Make sure we're not comparing the new game settings against itself.
            native_assert!(!std::ptr::eq(get_game_settings(), settings_newgame()));

            // Read the new game's value.
            filter_value = sd.read_int(resolve_object(settings_newgame(), sd));
        }

        current_value != filter_value
    }

    /// Update the filter state (`UpdateFilterState`).
    fn update_filter_state(&self, filter: &mut SettingFilter, force_visible: bool) -> bool {
        self.flags
            .set(self.flags.get().reset(SettingEntryFlag::Filtered));

        let mut visible = true;

        let sd = self.setting;
        if !force_visible && !filter.string.is_empty() {
            // Process the search text filter for this item.
            filter.string.reset_state();

            let title = get_string(
                sd.get_title(),
                [StringParameterData::Integer(STR_EMPTY.base().into())],
            );
            filter.string.add_line(&title);
            let help = get_string(sd.get_help(), []);
            filter.string.add_line(&help);

            visible = filter.string.get_state();
        }

        if visible {
            if filter.r#type != SettingType::ST_ALL && sd.get_type() != filter.r#type {
                filter.type_hides = true;
                visible = false;
            }
            if !self.is_visible_by_restriction_mode(filter.mode) {
                while filter.min_cat < RestrictionMode::RM_ALL
                    && (filter.min_cat == filter.mode
                        || !self.is_visible_by_restriction_mode(filter.min_cat))
                {
                    filter.min_cat = filter.min_cat.next();
                }
                visible = false;
            }
        }

        if !visible {
            self.flags
                .set(self.flags.get().set(SettingEntryFlag::Filtered));
        }
        visible
    }

    /// Function to draw setting value (button + text + current value) (`DrawSetting`).
    fn draw_setting(
        &self,
        settings_ptr: &'static GameSettings,
        left: i32,
        right: i32,
        y: i32,
        highlight: bool,
    ) {
        let sd = self.setting;
        let state = self.flags.get().intersect(SEF_BUTTONS_MASK).base();

        let button = setting_button_size();
        let button_width = button.width.cast_signed();
        let button_height = button.height.cast_signed();
        let scaled = widget_dimensions();

        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let buttons_left = if rtl {
            right.wrapping_add(1).wrapping_sub(button_width)
        } else {
            left
        };
        let text_left = left.wrapping_add(if rtl {
            0
        } else {
            button_width.wrapping_add(scaled.hsep_wide)
        });
        let text_right = right.wrapping_sub(if rtl {
            button_width.wrapping_add(scaled.hsep_wide)
        } else {
            0
        });
        let lh = line_height();
        let button_y = y.wrapping_add(lh.wrapping_sub(button_height) / 2);

        // We do not allow changes of some items when we are a client in a networkgame
        let editable = sd.is_editable(false);

        let (min_val, max_val) = sd.get_range();
        let value = sd.read_int(resolve_object(settings_ptr, sd));
        let corner = openttd_kernels::gui_api::Point {
            x: buttons_left,
            y: button_y,
        };
        if sd.is_bool_setting() {
            // Draw checkbox for boolean-value either on/off
            draw_bool_button(BoolButton {
                corner,
                button_colour: Colours::COLOUR_YELLOW,
                background: Colours::COLOUR_MAUVE,
                state: value != 0,
                clickable: editable,
            });
        } else if sd.test(SettingFlag::GuiDropdown) {
            // Draw [v] button for settings of an enum-type
            draw_drop_down_button(DropDownButton {
                corner,
                button_colour: Colours::COLOUR_YELLOW,
                state: state != 0,
                clickable: editable,
            });
        } else {
            // Draw [<][>] boxes for settings of an integer-type
            let min_bound = if sd.test(SettingFlag::GuiZeroIsSpecial) {
                0
            } else {
                min_val
            };
            draw_arrow_buttons(ArrowButtons {
                corner,
                button_colour: Colours::COLOUR_YELLOW,
                state,
                clickable_left: editable && value != min_bound,
                clickable_right: editable && value.cast_unsigned() != max_val,
            });
        }
        let (param1, param2) = value_param_data(sd.get_value_params(value));
        let text = get_string(
            sd.get_title(),
            [
                StringParameterData::Integer(STR_CONFIG_SETTING_VALUE.base().into()),
                param1,
                param2,
            ],
        );
        draw_string(
            text_left,
            text_right,
            y.wrapping_add(lh.wrapping_sub(get_height(FontSize::FS_NORMAL)) / 2),
            &text,
            TextStyle {
                colour: if highlight {
                    TextColour::TC_WHITE
                } else {
                    TextColour::TC_LIGHT_BLUE
                },
                align: StringAlignment::SA_LEFT,
                underline: false,
                fontsize: FontSize::FS_NORMAL,
            },
        );
    }
}

impl SettingsPage {
    /// Check whether this page is hidden due to filters.
    fn is_filtered(&self) -> bool {
        self.flags.get().test(SettingEntryFlag::Filtered)
    }

    /// Resets all settings to their default values (`ResetAll`).
    fn reset_all(&self) {
        for entry in &self.entries {
            entry.reset_all();
        }
    }

    /// Recursively close all (filtered) folds of sub-pages (`FoldAll`).
    fn fold_all(&self) {
        if self.is_filtered() {
            return;
        }
        self.folded.set(true);

        for entry in &self.entries {
            entry.fold_all();
        }
    }

    /// Recursively open all (filtered) folds of sub-pages (`UnFoldAll`).
    fn unfold_all(&self) {
        if self.is_filtered() {
            return;
        }
        self.folded.set(false);

        for entry in &self.entries {
            entry.unfold_all();
        }
    }

    /// Recursively accumulate the folding state of the (filtered) tree (`GetFoldingState`).
    fn get_folding_state(&self, all_folded: &mut bool, all_unfolded: &mut bool) {
        if self.is_filtered() {
            return;
        }

        if self.folded.get() {
            *all_unfolded = false;
        } else {
            *all_folded = false;
        }

        for entry in &self.entries {
            entry.get_folding_state(all_folded, all_unfolded);
        }
    }

    /// Update the filter state (`UpdateFilterState`).
    fn update_filter_state(&self, filter: &mut SettingFilter, mut force_visible: bool) -> bool {
        if !force_visible && !filter.string.is_empty() {
            filter.string.reset_state();
            let title = get_string(self.title, []);
            filter.string.add_line(&title);
            force_visible = filter.string.get_state();
        }

        let visible = update_container_filter_state(&self.entries, filter, force_visible);
        self.flags
            .set(self.flags.get().with_flag(SettingEntryFlag::Filtered, !visible));
        visible
    }

    /// Check whether an entry is visible and not folded or filtered away (`IsVisible`).
    fn is_visible(&self, item: &SettingEntry) -> bool {
        if self.is_filtered() {
            return false;
        }
        if self.folded.get() {
            return false;
        }

        self.entries.iter().any(|entry| entry.is_visible(item))
    }

    /// Return number of rows needed to display the (filtered) entry (`Length`).
    fn length(&self) -> u32 {
        if self.is_filtered() {
            return 0;
        }
        if self.folded.get() {
            return 1; // Only displaying the title
        }

        1 + container_length(&self.entries)
    }

    /// Function to draw page title (fold/unfold icon + title text) (`DrawSetting`).
    fn draw_setting(&self, left: i32, right: i32, y: i32) {
        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let circle = circle_size();
        let cw = circle.width.cast_signed();
        let ch = circle.height.cast_signed();
        let lh = line_height();
        let hsep = widget_dimensions().hsep_normal;

        let sprite = if self.folded.get() {
            SPR_CIRCLE_FOLDED
        } else {
            SPR_CIRCLE_UNFOLDED
        };
        draw_sprite(
            sprite,
            PAL_NONE,
            if rtl { right.wrapping_sub(cw) } else { left },
            y.wrapping_add(lh.wrapping_sub(ch) / 2),
            None,
            ZoomLevel::Normal,
        );
        let text = get_string(self.title, []);
        draw_string(
            if rtl {
                left
            } else {
                left.wrapping_add(cw).wrapping_add(hsep)
            },
            if rtl {
                right.wrapping_sub(cw).wrapping_sub(hsep)
            } else {
                right
            },
            y.wrapping_add(lh.wrapping_sub(get_height(FontSize::FS_NORMAL)) / 2),
            &text,
            TextStyle {
                colour: TextColour::TC_ORANGE,
                align: StringAlignment::SA_LEFT,
                underline: false,
                fontsize: FontSize::FS_NORMAL,
            },
        );
    }
}

/// Update filter state across a container's entries in reverse order so `LastField` is set on the
/// last visible entry.
fn update_container_filter_state(
    entries: &[BaseSettingEntry],
    filter: &mut SettingFilter,
    force_visible: bool,
) -> bool {
    let mut visible = false;
    let mut first_visible = true;
    for entry in entries.iter().rev() {
        visible |= entry.update_filter_state(filter, force_visible);
        entry.set_last_field(first_visible);
        if visible && first_visible {
            first_visible = false;
        }
    }
    visible
}

/// Total displayed rows of a container.
fn container_length(entries: &[BaseSettingEntry]) -> u32 {
    entries.iter().map(BaseSettingEntry::length).sum()
}

/// Find the setting entry at row `row_num` inside `entries`.
fn find_entry_in(
    entries: &'static [BaseSettingEntry],
    row_num: u32,
    cur_row: &mut u32,
) -> Option<&'static BaseSettingEntry> {
    for entry in entries {
        if let Some(found) = entry.find_entry(row_num, cur_row) {
            return Some(found);
        }
    }
    None
}

/// Draw all visible rows of `entries`.
fn draw_container(
    entries: &[BaseSettingEntry],
    params: &DrawParams<'_>,
    mut cur_row: u32,
    parent_last: u32,
) -> u32 {
    for entry in entries {
        cur_row = entry.draw(params, cur_row, parent_last);
        if cur_row >= params.max_row {
            break;
        }
    }
    cur_row
}

impl SettingsContainer {
    /// Resets all settings to their default values (`ResetAll`).
    pub(crate) fn reset_all(&self) {
        for entry in &self.entries {
            entry.reset_all();
        }
    }

    /// Recursively close all folds of sub-pages (`FoldAll`).
    pub(crate) fn fold_all(&self) {
        for entry in &self.entries {
            entry.fold_all();
        }
    }

    /// Recursively open all folds of sub-pages (`UnFoldAll`).
    pub(crate) fn unfold_all(&self) {
        for entry in &self.entries {
            entry.unfold_all();
        }
    }

    /// Return number of rows needed to display the whole page (`Length`).
    pub(crate) fn length(&self) -> u32 {
        container_length(&self.entries)
    }

    /// Recursively accumulate the folding state of the tree (`GetFoldingState`).
    pub(crate) fn get_folding_state(&self, all_folded: &mut bool, all_unfolded: &mut bool) {
        for entry in &self.entries {
            entry.get_folding_state(all_folded, all_unfolded);
        }
    }

    /// Check whether an entry is visible and not folded or filtered away (`IsVisible`).
    pub(crate) fn is_visible(&self, item: &SettingEntry) -> bool {
        self.entries.iter().any(|entry| entry.is_visible(item))
    }

    /// Find the setting entry at row number `row_num` (`FindEntry`).
    pub(crate) fn find_entry(&'static self, row_num: u32) -> Option<&'static BaseSettingEntry> {
        let mut cur_row = 0;
        find_entry_in(&self.entries, row_num, &mut cur_row)
    }

    /// Update the filter state (`UpdateFilterState`).
    pub(crate) fn update_filter_state(
        &self,
        filter: &mut SettingFilter,
        force_visible: bool,
    ) -> bool {
        update_container_filter_state(&self.entries, filter, force_visible)
    }

    /// Draw the visible rows of the settings tree (`Draw`).
    pub(crate) fn draw(&self, params: &DrawParams<'_>) -> u32 {
        draw_container(&self.entries, params, 0, 0)
    }
}

/// Static specification of the settings tree.
enum TreeSpec {
    /// A single setting identified by its config name.
    Setting(&'static str),
    /// A sub-page with a title and nested entries.
    Page(StringID, &'static [TreeSpec]),
}

/// Pages and settings of `GetSettingsTree()`, in the original's order.
const SETTINGS_TREE_SPEC: &[TreeSpec] = &[
    TreeSpec::Page(
        STR_CONFIG_SETTING_LOCALISATION,
        &[
            TreeSpec::Setting("locale.units_velocity"),
            TreeSpec::Setting("locale.units_velocity_nautical"),
            TreeSpec::Setting("locale.units_power"),
            TreeSpec::Setting("locale.units_weight"),
            TreeSpec::Setting("locale.units_volume"),
            TreeSpec::Setting("locale.units_force"),
            TreeSpec::Setting("locale.units_height"),
            TreeSpec::Setting("gui.date_format_in_default_names"),
        ],
    ),
    TreeSpec::Page(
        STR_CONFIG_SETTING_GRAPHICS,
        &[
            TreeSpec::Setting("gui.zoom_min"),
            TreeSpec::Setting("gui.zoom_max"),
            TreeSpec::Setting("gui.sprite_zoom_min"),
            TreeSpec::Setting("gui.smallmap_land_colour"),
            TreeSpec::Setting("gui.linkgraph_colours"),
            TreeSpec::Setting("gui.graph_line_thickness"),
        ],
    ),
    TreeSpec::Page(
        STR_CONFIG_SETTING_SOUND,
        &[
            TreeSpec::Setting("sound.click_beep"),
            TreeSpec::Setting("sound.confirm"),
            TreeSpec::Setting("sound.news_ticker"),
            TreeSpec::Setting("sound.news_full"),
            TreeSpec::Setting("sound.new_year"),
            TreeSpec::Setting("sound.disaster"),
            TreeSpec::Setting("sound.vehicle"),
            TreeSpec::Setting("sound.ambient"),
        ],
    ),
    TreeSpec::Page(
        STR_CONFIG_SETTING_INTERFACE,
        &[
            TreeSpec::Page(
                STR_CONFIG_SETTING_INTERFACE_GENERAL,
                &[
                    TreeSpec::Setting("gui.osk_activation"),
                    TreeSpec::Setting("gui.hover_delay_ms"),
                    TreeSpec::Setting("gui.errmsg_duration"),
                    TreeSpec::Setting("gui.window_snap_radius"),
                    TreeSpec::Setting("gui.window_soft_limit"),
                    TreeSpec::Setting("gui.right_click_wnd_close"),
                    TreeSpec::Setting("gui.toolbar_dropdown_autoselect"),
                ],
            ),
            TreeSpec::Page(
                STR_CONFIG_SETTING_INTERFACE_VIEWPORTS,
                &[
                    TreeSpec::Setting("gui.auto_scrolling"),
                    TreeSpec::Setting("gui.scroll_mode"),
                    TreeSpec::Setting("gui.smooth_scroll"),
                    // While the horizontal scrollwheel scrolling is written as general code, only
                    // the cocoa (OSX) driver generates input for it.
                    // Since it's also able to completely disable the scrollwheel we display it on
                    // all platforms anyway.
                    TreeSpec::Setting("gui.scrollwheel_scrolling"),
                    TreeSpec::Setting("gui.scrollwheel_multiplier"),
                    TreeSpec::Setting("gui.population_in_label"),
                    TreeSpec::Setting("gui.liveries"),
                    TreeSpec::Setting("construction.train_signal_side"),
                    TreeSpec::Setting("gui.measure_tooltip"),
                    TreeSpec::Setting("gui.loading_indicators"),
                    TreeSpec::Setting("gui.show_track_reservation"),
                ],
            ),
            TreeSpec::Page(
                STR_CONFIG_SETTING_INTERFACE_CONSTRUCTION,
                &[
                    TreeSpec::Setting("gui.link_terraform_toolbar"),
                    TreeSpec::Setting("gui.persistent_buildingtools"),
                    TreeSpec::Setting("gui.default_rail_type"),
                    TreeSpec::Setting("gui.semaphore_build_before"),
                    TreeSpec::Setting("gui.signal_gui_mode"),
                    TreeSpec::Setting("gui.cycle_signal_types"),
                    TreeSpec::Setting("gui.drag_signals_fixed_distance"),
                    TreeSpec::Setting("gui.auto_remove_signals"),
                ],
            ),
            TreeSpec::Setting("gui.toolbar_pos"),
            TreeSpec::Setting("gui.statusbar_pos"),
            TreeSpec::Setting("gui.prefer_teamchat"),
            TreeSpec::Setting("gui.advanced_vehicle_list"),
            TreeSpec::Setting("gui.timetable_mode"),
            TreeSpec::Setting("gui.timetable_arrival_departure"),
            TreeSpec::Setting("gui.show_newgrf_name"),
            TreeSpec::Setting("gui.show_cargo_in_vehicle_lists"),
        ],
    ),
    TreeSpec::Page(
        STR_CONFIG_SETTING_ADVISORS,
        &[
            TreeSpec::Setting("gui.coloured_news_year"),
            TreeSpec::Setting("news_display.general"),
            TreeSpec::Setting("news_display.new_vehicles"),
            TreeSpec::Setting("news_display.accident"),
            TreeSpec::Setting("news_display.accident_other"),
            TreeSpec::Setting("news_display.company_info"),
            TreeSpec::Setting("news_display.acceptance"),
            TreeSpec::Setting("news_display.arrival_player"),
            TreeSpec::Setting("news_display.arrival_other"),
            TreeSpec::Setting("news_display.advice"),
            TreeSpec::Setting("gui.order_review_system"),
            TreeSpec::Setting("gui.vehicle_income_warn"),
            TreeSpec::Setting("gui.lost_vehicle_warn"),
            TreeSpec::Setting("gui.old_vehicle_warn"),
            TreeSpec::Setting("gui.show_finances"),
            TreeSpec::Setting("news_display.economy"),
            TreeSpec::Setting("news_display.subsidies"),
            TreeSpec::Setting("news_display.open"),
            TreeSpec::Setting("news_display.close"),
            TreeSpec::Setting("news_display.production_player"),
            TreeSpec::Setting("news_display.production_other"),
            TreeSpec::Setting("news_display.production_nobody"),
        ],
    ),
    TreeSpec::Page(
        STR_CONFIG_SETTING_COMPANY,
        &[
            TreeSpec::Setting("gui.starting_colour"),
            TreeSpec::Setting("gui.starting_colour_secondary"),
            TreeSpec::Setting("company.engine_renew"),
            TreeSpec::Setting("company.engine_renew_months"),
            TreeSpec::Setting("company.engine_renew_money"),
            TreeSpec::Setting("vehicle.servint_ispercent"),
            TreeSpec::Setting("vehicle.servint_trains"),
            TreeSpec::Setting("vehicle.servint_roadveh"),
            TreeSpec::Setting("vehicle.servint_ships"),
            TreeSpec::Setting("vehicle.servint_aircraft"),
        ],
    ),
    TreeSpec::Page(
        STR_CONFIG_SETTING_ACCOUNTING,
        &[
            TreeSpec::Setting("difficulty.infinite_money"),
            TreeSpec::Setting("economy.inflation"),
            TreeSpec::Setting("difficulty.initial_interest"),
            TreeSpec::Setting("difficulty.max_loan"),
            TreeSpec::Setting("difficulty.subsidy_multiplier"),
            TreeSpec::Setting("difficulty.subsidy_duration"),
            TreeSpec::Setting("economy.feeder_payment_share"),
            TreeSpec::Setting("economy.infrastructure_maintenance"),
            TreeSpec::Setting("difficulty.vehicle_costs"),
            TreeSpec::Setting("difficulty.construction_cost"),
        ],
    ),
    TreeSpec::Page(
        STR_CONFIG_SETTING_VEHICLES,
        &[
            TreeSpec::Page(
                STR_CONFIG_SETTING_VEHICLES_PHYSICS,
                &[
                    TreeSpec::Setting("vehicle.train_acceleration_model"),
                    TreeSpec::Setting("vehicle.train_slope_steepness"),
                    TreeSpec::Setting("vehicle.wagon_speed_limits"),
                    TreeSpec::Setting("vehicle.freight_trains"),
                    TreeSpec::Setting("vehicle.roadveh_acceleration_model"),
                    TreeSpec::Setting("vehicle.roadveh_slope_steepness"),
                    TreeSpec::Setting("vehicle.smoke_amount"),
                    TreeSpec::Setting("vehicle.plane_speed"),
                ],
            ),
            TreeSpec::Page(
                STR_CONFIG_SETTING_VEHICLES_ROUTING,
                &[
                    TreeSpec::Setting("vehicle.road_side"),
                    TreeSpec::Setting("difficulty.line_reverse_mode"),
                    TreeSpec::Setting("pf.reverse_at_signals"),
                    TreeSpec::Setting("pf.forbid_90_deg"),
                ],
            ),
            TreeSpec::Page(
                STR_CONFIG_SETTING_VEHICLES_ORDERS,
                &[
                    TreeSpec::Setting("gui.new_nonstop"),
                    TreeSpec::Setting("gui.quick_goto"),
                    TreeSpec::Setting("gui.stop_location"),
                ],
            ),
        ],
    ),
    TreeSpec::Page(
        STR_CONFIG_SETTING_LIMITATIONS,
        &[
            TreeSpec::Setting("construction.command_pause_level"),
            TreeSpec::Setting("construction.autoslope"),
            TreeSpec::Setting("construction.extra_dynamite"),
            TreeSpec::Setting("construction.map_height_limit"),
            TreeSpec::Setting("construction.max_bridge_length"),
            TreeSpec::Setting("construction.max_bridge_height"),
            TreeSpec::Setting("construction.max_tunnel_length"),
            TreeSpec::Setting("station.never_expire_airports"),
            TreeSpec::Setting("vehicle.never_expire_vehicles"),
            TreeSpec::Setting("vehicle.max_trains"),
            TreeSpec::Setting("vehicle.max_roadveh"),
            TreeSpec::Setting("vehicle.max_aircraft"),
            TreeSpec::Setting("vehicle.max_ships"),
            TreeSpec::Setting("vehicle.max_train_length"),
            TreeSpec::Setting("station.station_spread"),
            TreeSpec::Setting("station.distant_join_stations"),
            TreeSpec::Setting("station.modified_catchment"),
            TreeSpec::Setting("construction.road_stop_on_town_road"),
            TreeSpec::Setting("construction.road_stop_on_competitor_road"),
            TreeSpec::Setting("construction.crossing_with_competitor"),
            TreeSpec::Setting("vehicle.disable_elrails"),
            TreeSpec::Setting("order.station_length_loading_penalty"),
        ],
    ),
    TreeSpec::Page(
        STR_CONFIG_SETTING_ACCIDENTS,
        &[
            TreeSpec::Setting("difficulty.disasters"),
            TreeSpec::Setting("difficulty.economy"),
            TreeSpec::Setting("vehicle.plane_crashes"),
            TreeSpec::Setting("difficulty.vehicle_breakdowns"),
            TreeSpec::Setting("order.no_servicing_if_no_breakdowns"),
            TreeSpec::Setting("order.serviceathelipad"),
        ],
    ),
    TreeSpec::Page(
        STR_CONFIG_SETTING_GENWORLD,
        &[
            TreeSpec::Setting("game_creation.landscape"),
            TreeSpec::Setting("game_creation.land_generator"),
            TreeSpec::Setting("difficulty.terrain_type"),
            TreeSpec::Setting("game_creation.tgen_smoothness"),
            TreeSpec::Setting("game_creation.variety"),
            TreeSpec::Setting("game_creation.snow_coverage"),
            TreeSpec::Setting("game_creation.snow_line_height"),
            TreeSpec::Setting("game_creation.desert_coverage"),
            TreeSpec::Setting("game_creation.amount_of_rivers"),
        ],
    ),
    TreeSpec::Page(
        STR_CONFIG_SETTING_ENVIRONMENT,
        &[
            TreeSpec::Page(
                STR_CONFIG_SETTING_ENVIRONMENT_TIME,
                &[
                    TreeSpec::Setting("economy.timekeeping_units"),
                    TreeSpec::Setting("economy.minutes_per_calendar_year"),
                    TreeSpec::Setting("game_creation.ending_year"),
                    TreeSpec::Setting("gui.pause_on_newgame"),
                    TreeSpec::Setting("gui.fast_forward_speed_limit"),
                ],
            ),
            TreeSpec::Page(
                STR_CONFIG_SETTING_ENVIRONMENT_AUTHORITIES,
                &[
                    TreeSpec::Setting("difficulty.town_council_tolerance"),
                    TreeSpec::Setting("economy.bribe"),
                    TreeSpec::Setting("economy.exclusive_rights"),
                    TreeSpec::Setting("economy.fund_roads"),
                    TreeSpec::Setting("economy.fund_buildings"),
                    TreeSpec::Setting("economy.station_noise_level"),
                ],
            ),
            TreeSpec::Page(
                STR_CONFIG_SETTING_ENVIRONMENT_TOWNS,
                &[
                    TreeSpec::Setting("economy.town_cargo_scale"),
                    TreeSpec::Setting("economy.town_growth_rate"),
                    TreeSpec::Setting("economy.allow_town_roads"),
                    TreeSpec::Setting("economy.allow_town_level_crossings"),
                    TreeSpec::Setting("economy.found_town"),
                    TreeSpec::Setting("economy.place_houses"),
                    TreeSpec::Setting("economy.town_layout"),
                    TreeSpec::Setting("economy.larger_towns"),
                    TreeSpec::Setting("economy.initial_city_size"),
                    TreeSpec::Setting("economy.town_cargogen_mode"),
                ],
            ),
            TreeSpec::Page(
                STR_CONFIG_SETTING_ENVIRONMENT_INDUSTRIES,
                &[
                    TreeSpec::Setting("economy.industry_cargo_scale"),
                    TreeSpec::Setting("difficulty.industry_density"),
                    TreeSpec::Setting("construction.raw_industry_construction"),
                    TreeSpec::Setting("construction.industry_platform"),
                    TreeSpec::Setting("economy.multiple_industry_per_town"),
                    TreeSpec::Setting("game_creation.oil_refinery_limit"),
                    TreeSpec::Setting("economy.type"),
                    TreeSpec::Setting("station.serve_neutral_industries"),
                ],
            ),
            TreeSpec::Page(
                STR_CONFIG_SETTING_ENVIRONMENT_CARGODIST,
                &[
                    TreeSpec::Setting("linkgraph.recalc_time"),
                    TreeSpec::Setting("linkgraph.recalc_interval"),
                    TreeSpec::Setting("linkgraph.distribution_pax"),
                    TreeSpec::Setting("linkgraph.distribution_mail"),
                    TreeSpec::Setting("linkgraph.distribution_armoured"),
                    TreeSpec::Setting("linkgraph.distribution_default"),
                    TreeSpec::Setting("linkgraph.accuracy"),
                    TreeSpec::Setting("linkgraph.demand_distance"),
                    TreeSpec::Setting("linkgraph.demand_size"),
                    TreeSpec::Setting("linkgraph.short_path_saturation"),
                ],
            ),
            TreeSpec::Page(
                STR_CONFIG_SETTING_ENVIRONMENT_TREES,
                &[
                    TreeSpec::Setting("game_creation.tree_placer"),
                    TreeSpec::Setting("construction.extra_tree_placement"),
                ],
            ),
        ],
    ),
    TreeSpec::Page(
        STR_CONFIG_SETTING_AI,
        &[
            TreeSpec::Page(
                STR_CONFIG_SETTING_AI_NPC,
                &[
                    TreeSpec::Setting("script.script_max_opcode_till_suspend"),
                    TreeSpec::Setting("script.script_max_memory_megabytes"),
                    TreeSpec::Setting("difficulty.competitor_speed"),
                    TreeSpec::Setting("ai.ai_in_multiplayer"),
                    TreeSpec::Setting("ai.ai_disable_veh_train"),
                    TreeSpec::Setting("ai.ai_disable_veh_roadveh"),
                    TreeSpec::Setting("ai.ai_disable_veh_aircraft"),
                    TreeSpec::Setting("ai.ai_disable_veh_ship"),
                ],
            ),
            TreeSpec::Setting("economy.give_money"),
        ],
    ),
    TreeSpec::Page(
        STR_CONFIG_SETTING_NETWORK,
        &[TreeSpec::Setting("network.use_relay_service")],
    ),
];

/// Build the runtime tree from its constant specification and initialize nesting levels and
/// setting descriptors (`Init`).
fn build_entries(specs: &[TreeSpec], level: u8) -> Vec<BaseSettingEntry> {
    specs
        .iter()
        .map(|spec| match *spec {
            TreeSpec::Setting(name) => {
                let setting = get_setting_from_name(name.as_bytes())
                    .expect("every setting in the settings tree exists");
                BaseSettingEntry::Setting(SettingEntry {
                    flags: Cell::new(SettingEntryFlags::EMPTY),
                    level,
                    setting,
                })
            }
            TreeSpec::Page(title, children) => BaseSettingEntry::Page(SettingsPage {
                flags: Cell::new(SettingEntryFlags::EMPTY),
                level,
                title,
                folded: Cell::new(true),
                entries: build_entries(children, level + 1),
            }),
        })
        .collect()
}

/// Process-wide settings tree built once on first call (`GetSettingsTree`).
static SETTINGS_TREE: GameState<Option<SettingsContainer>> = GameState::new(None);

/// `GetSettingsTree`: construct (once per session) and return the settings tree.
#[expect(
    unsafe_code,
    reason = "initializes the process-wide settings tree once and lends it as &'static"
)]
pub(crate) fn get_settings_tree() -> &'static SettingsContainer {
    // SAFETY: The contract of `GameState`; initialized once and never replaced or mutated through
    // `&mut` afterwards (mutable display fields use `Cell`).
    let slot = unsafe { &mut *SETTINGS_TREE.get() };
    if slot.is_none() {
        // Build up the dynamic settings-array only once per OpenTTD session
        *slot = Some(SettingsContainer {
            entries: build_entries(SETTINGS_TREE_SPEC, 0),
        });
    }
    slot.as_ref().expect("the settings tree was initialized")
}
