/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Functions related to text effects (`texteff.hpp`, `texteff.cpp`), with those of `misc_gui.cpp`
//! that show one.
//!
//! Contract: everything here runs under the game-state mutex. Each function borrows the effects
//! once, also while it makes and measures their strings: that reaches no text effect.

use crate::command_type::CommandPauseLevel;
use crate::game_state::GameState;
use crate::geometry_type::Point;
use crate::gfx_type::{Colours, DrawPixelInfo};
use crate::landscape::remap_coords;
use crate::openttd::GameMode;
use crate::services::{ByteSpan, ffi_slice};
use crate::services_assert::native_assert;
use crate::session::{game_mode, pause_mode};
use crate::settings_type::{settings_client, settings_game};
use crate::strings_func::get_encoded_string;
use crate::strings_type::EncodedString;
use crate::strings_type::StringID;
use crate::strings_type::StringParameterData::Integer;
use crate::table::strings::{
    STR_FEEDER, STR_FEEDER_COST, STR_FEEDER_INCOME, STR_INCOME_FLOAT_COST, STR_INCOME_FLOAT_INCOME,
    STR_NULL,
};
use crate::timer_game_tick::DAY_TICKS;
use crate::transparency::{TransparencyOption, is_transparency_set};
use crate::vehicle::VehicleRef;
use crate::viewport::signs::viewport_add_string;
use crate::viewport_type::{ViewportSign, ViewportStringFlag, ViewportStringFlags};
use crate::zoom_type::{ZOOM_BASE, ZoomLevel};

/// `TextEffectID`: the identifier of a text effect, a plain `uint16_t` in the original.
pub(crate) type TextEffectID = u16;

/// `INVALID_TE_ID`: no text effect.
pub(crate) const INVALID_TE_ID: TextEffectID = u16::MAX;

/// `TextEffectMode`: text effect modes.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextEffectMode(u8);
impl TextEffectMode {
    /// Text effect is invalid.
    pub const TE_INVALID: Self = Self(0);
    /// Make the text effect slowly go upwards
    pub const TE_RISING: Self = Self(1);
    /// Keep the text effect static
    pub const TE_STATIC: Self = Self(2);
}

/// `TextEffect`: container for all information about a text effect
#[derive(Debug)]
struct TextEffect {
    /// Its place on the viewports.
    sign: ViewportSign,
    /// Type of text effect.
    mode: TextEffectMode,
    /// How long the text effect should stay, in ticks (applies only when mode == `TE_RISING`)
    duration: u8,
    /// Encoded message for text effect.
    msg: EncodedString,
}

impl TextEffect {
    /// `Reset`: reset the text effect
    fn reset(&mut self) {
        self.sign.mark_dirty(ZoomLevel::Max);
        self.sign.width_normal = 0;
        self.mode = TextEffectMode::TE_INVALID;
    }

    /// `IsValid`.
    fn is_valid(&self) -> bool {
        self.mode != TextEffectMode::TE_INVALID
    }

    /// `UpdatePosition(center, y, msg.GetDecodedString())`.
    fn update_position(&mut self, center: i32, y: i32) {
        let str = self.msg.get_decoded_string();
        self.sign.update_position(center, y, &str, &[]);
    }
}

/// `_text_effects`: text effects are stored there
#[derive(Debug)]
struct TextEffects {
    /// The effects by their ID.
    effects: Vec<TextEffect>,
}
static TEXT_EFFECTS: GameState<TextEffects> = GameState::new(TextEffects {
    effects: Vec::new(),
});

/// Use the effects.
#[expect(unsafe_code, reason = "the one borrow of the module's static")]
fn with_text_effects<R>(access: impl FnOnce(&mut Vec<TextEffect>) -> R) -> R {
    // SAFETY: The module's contract.
    access(unsafe { &mut (*TEXT_EFFECTS.get()).effects })
}

/// `AddTextEffect`.
pub(crate) fn add_text_effect(
    msg: EncodedString,
    center: i32,
    y: i32,
    duration: u8,
    mode: TextEffectMode,
) -> TextEffectID {
    if game_mode() == GameMode::GM_MENU {
        return INVALID_TE_ID;
    }

    with_text_effects(|effects| {
        let free = effects.iter().position(|te| !te.is_valid());
        let index = free.unwrap_or(effects.len());
        // The size is the maximum ID + 1 that has been allocated. We should not allocate
        // INVALID_TE_ID or beyond.
        let id = u16::try_from(index).unwrap_or(INVALID_TE_ID);
        if id == INVALID_TE_ID {
            return INVALID_TE_ID;
        }

        // Start defining this object
        let mut te = TextEffect {
            // Make sure we only dirty the new area
            sign: ViewportSign::new(),
            mode,
            duration,
            msg,
        };
        te.update_position(center, y);
        if free.is_some() {
            effects[index] = te;
        } else {
            effects.push(te);
        }
        id
    })
}

/// `UpdateTextEffect`.
fn update_text_effect(te_id: TextEffectID, msg: EncodedString) {
    with_text_effects(|effects| {
        // Update details
        let te = &mut effects[usize::from(te_id)];
        if msg == te.msg {
            return;
        }
        te.msg = msg;

        te.update_position(te.sign.center, te.sign.top);
    });
}

/// `UpdateAllTextEffectVirtCoords`.
pub(crate) fn update_all_text_effect_virt_coords() {
    with_text_effects(|effects| {
        for te in effects.iter_mut().filter(|te| te.is_valid()) {
            te.update_position(te.sign.center, te.sign.top);
        }
    });
}

/// `RemoveTextEffect`.
pub(crate) fn remove_text_effect(te_id: TextEffectID) {
    with_text_effects(|effects| effects[usize::from(te_id)].reset());
}

/// The callback of `move_all_text_effects_interval`: slowly move text effects upwards.
fn move_all_text_effects(count: u32) {
    if pause_mode().any()
        && game_mode() != GameMode::GM_EDITOR
        && settings_game().construction.command_pause_level.get()
            <= CommandPauseLevel::NoConstruction
    {
        return;
    }

    with_text_effects(|effects| {
        for te in effects {
            if te.mode != TextEffectMode::TE_RISING {
                continue;
            }

            let Some(duration) = u32::from(te.duration).checked_sub(count) else {
                te.reset();
                continue;
            };

            te.sign.mark_dirty(ZoomLevel::TextEffect);
            te.duration = u8::try_from(duration).expect("it only falls");
            let rise = count.cast_signed().wrapping_mul(ZOOM_BASE);
            te.sign.top = te.sign.top.wrapping_sub(rise);
            te.sign.mark_dirty(ZoomLevel::TextEffect);
        }
    });
}

/// `InitTextEffects`.
fn init_text_effects() {
    with_text_effects(|effects| *effects = Vec::new());
}

/// `DrawTextEffects`: add the texts in the area to those of the view.
pub(crate) fn draw_text_effects(dpi: &DrawPixelInfo) {
    // Don't draw the text effects when zoomed out a lot
    if dpi.zoom > ZoomLevel::TextEffect {
        return;
    }
    if is_transparency_set(TransparencyOption::TO_TEXT) {
        return;
    }

    let mut flags = ViewportStringFlags::EMPTY;
    if dpi.zoom >= ZoomLevel::TextEffect {
        flags = flags.set(ViewportStringFlag::Small);
    }

    let loading_indicators = settings_client().gui.loading_indicators.get() != 0;
    with_text_effects(|effects| {
        for te in effects.iter().filter(|te| te.is_valid()) {
            if te.mode == TextEffectMode::TE_RISING || loading_indicators {
                viewport_add_string(dpi, &te.sign, flags, Colours::INVALID_COLOUR, || {
                    te.msg.get_decoded_string()
                });
            }
        }
    });
}

/// `HideFillingPercent(&v->fill_percent_te_id)`: hide vehicle loading indicators.
#[expect(
    unsafe_code,
    reason = "a field-sized load and store of the live vehicle"
)]
pub(crate) fn hide_filling_percent(v: VehicleRef) {
    let te_id = v.fill_percent_te_id_address();
    // SAFETY: The live vehicle's field; the removal between the accesses reaches no vehicle.
    unsafe {
        if te_id.read() == INVALID_TE_ID {
            return;
        }

        remove_text_effect(te_id.read());
        te_id.write(INVALID_TE_ID);
    }
}

/// `AddTextEffect` of a text that rises over a world position for a day.
fn add_rising_text(msg: EncodedString, pt: Point) {
    const DURATION: u8 = {
        assert!(DAY_TICKS <= u8::MAX as i32);
        DAY_TICKS as u8
    };
    add_text_effect(msg, pt.x, pt.y, DURATION, TextEffectMode::TE_RISING);
}

/// `ShowCostOrIncomeAnimation`: display animated income or costs on the map. Does nothing if
/// cost is zero. `x`, `y` and `z` are the world position of the animation location, and `cost`
/// the estimated cost (or income if negative).
pub(crate) fn show_cost_or_income_animation(x: i32, y: i32, z: i32, mut cost: i64) {
    if cost == 0 {
        return;
    }
    let pt = remap_coords(x, y, z);
    let mut msg = STR_INCOME_FLOAT_COST;

    if cost < 0 {
        cost = cost.saturating_neg();
        msg = STR_INCOME_FLOAT_INCOME;
    }
    add_rising_text(
        get_encoded_string(msg, &[Integer(cost.cast_unsigned())]),
        pt,
    );
}

/// `ShowFeederIncomeAnimation`: display animated feeder income. `x`, `y` and `z` are the world
/// position of the animation location, `transfer` the estimated feeder income, and `income` the
/// real income from goods being delivered to their final destination.
pub(crate) fn show_feeder_income_animation(x: i32, y: i32, z: i32, transfer: i64, mut income: i64) {
    let pt = remap_coords(x, y, z);
    let transfer = Integer(transfer.cast_unsigned());

    if income == 0 {
        add_rising_text(get_encoded_string(STR_FEEDER, &[transfer]), pt);
    } else {
        let mut msg = STR_FEEDER_COST;
        if income < 0 {
            income = income.saturating_neg();
            msg = STR_FEEDER_INCOME;
        }
        let income = Integer(income.cast_unsigned());
        add_rising_text(get_encoded_string(msg, &[transfer, income]), pt);
    }
}

/// `ShowFillingPercent`: display vehicle loading indicators. `x`, `y` and `z` are the world
/// position of the animation location, and `string` is the string which is drawn on the map.
/// Returns the ID to be used for future updates of the loading indicators.
pub(crate) fn show_filling_percent(
    x: i32,
    y: i32,
    z: i32,
    percent: u8,
    string: StringID,
) -> TextEffectID {
    let pt = remap_coords(x, y, z);

    native_assert!(string != STR_NULL);

    let msg = get_encoded_string(string, &[Integer(percent.into())]);
    add_text_effect(msg, pt.x, pt.y, 0, TextEffectMode::TE_STATIC)
}

/// `UpdateFillingPercent`: update vehicle loading indicators. `string` is the string which is
/// printed.
pub(crate) fn update_filling_percent(te_id: TextEffectID, percent: u8, string: StringID) {
    native_assert!(string != STR_NULL);

    update_text_effect(
        te_id,
        get_encoded_string(string, &[Integer(percent.into())]),
    );
}

/// `AddTextEffect` of a text that rises for a day, for the vehicle windows.
///
/// # Safety
/// `msg` is the live bytes of an encoded string.
#[expect(unsafe_code, reason = "a C ABI export that copies the caller's text")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_add_rising_text(msg: ByteSpan, center: i32, y: i32) {
    // SAFETY: This function's contract.
    let msg = unsafe { ffi_slice(msg.data, msg.size) }.to_vec();
    add_rising_text(EncodedString::from_encoded(msg), Point { x: center, y });
}

/// `InitTextEffects`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_init_text_effects() {
    init_text_effects();
}

/// The callback of `move_all_text_effects_interval`, a timer that C++ declares.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_move_all_text_effects(count: u32) {
    move_all_text_effects(count);
}

/// What a test sees of the text effects.
#[cfg(test)]
pub(crate) mod testing {
    use super::{TextEffectID, TextEffectMode, with_text_effects};
    use crate::strings_type::EncodedString;

    /// A valid text effect.
    #[derive(Debug, PartialEq)]
    pub(crate) struct Shown {
        /// Its ID.
        pub(crate) id: TextEffectID,
        /// The center and the top of its sign.
        pub(crate) position: (i32, i32),
        /// How it moves.
        pub(crate) mode: TextEffectMode,
        /// For how long it stays.
        pub(crate) duration: u8,
        /// Its message.
        pub(crate) msg: EncodedString,
    }

    /// The valid effects by their ID.
    pub(crate) fn shown() -> Vec<Shown> {
        with_text_effects(|effects| {
            (0..)
                .zip(effects.iter())
                .filter(|(_, te)| te.is_valid())
                .map(|(id, te)| Shown {
                    id,
                    position: (te.sign.center, te.sign.top),
                    mode: te.mode,
                    duration: te.duration,
                    msg: te.msg.clone(),
                })
                .collect()
        })
    }

    /// The valid effects, which are forgotten.
    pub(crate) fn take() -> Vec<Shown> {
        let effects = shown();
        super::init_text_effects();
        effects
    }
}

#[cfg(test)]
mod tests {
    use super::testing::shown;
    use super::*;
    use crate::openttd::{PauseMode, PauseModes};

    /// Show texts in a running game.
    fn start() {
        crate::viewport::testing::bind();
        crate::session::set_game_mode(GameMode::GM_NORMAL);
    }
    fn add(duration: u8, mode: TextEffectMode) -> TextEffectID {
        add_text_effect(EncodedString::default(), 8, 100, duration, mode)
    }

    /// A removed effect gives its ID to the next one; without a free ID the list grows, but never
    /// to `INVALID_TE_ID`. The title screen has no effect.
    #[test]
    fn an_id_is_reused_and_the_last_one_is_not_given() {
        start();
        let ids: Vec<_> = (0..3).map(|_| add(0, TextEffectMode::TE_STATIC)).collect();
        assert_eq!(ids, [0, 1, 2]);
        remove_text_effect(1);
        assert_eq!(shown().iter().map(|te| te.id).collect::<Vec<_>>(), [0, 2]);
        assert_eq!(add(0, TextEffectMode::TE_STATIC), 1);
        assert_eq!(add(0, TextEffectMode::TE_STATIC), 3);

        for id in 4..INVALID_TE_ID {
            with_text_effects(|effects| {
                effects.push(TextEffect {
                    sign: ViewportSign::new(),
                    mode: TextEffectMode::TE_STATIC,
                    duration: 0,
                    msg: EncodedString::default(),
                });
                assert_eq!(effects.len(), usize::from(id) + 1);
            });
        }
        assert_eq!(add(0, TextEffectMode::TE_STATIC), INVALID_TE_ID);
        remove_text_effect(INVALID_TE_ID - 1);
        assert_eq!(add(0, TextEffectMode::TE_STATIC), INVALID_TE_ID - 1);

        remove_text_effect(0);
        crate::session::set_game_mode(GameMode::GM_MENU);
        assert_eq!(add(0, TextEffectMode::TE_STATIC), INVALID_TE_ID);
    }

    /// A rising effect moves by the intervals that passed and ends once they are more than its
    /// duration; a static one does neither. While the game is paused nothing moves.
    #[test]
    fn a_rising_effect_ends_when_less_than_the_count_is_left() {
        start();
        settings_game()
            .construction
            .command_pause_level
            .set(CommandPauseLevel::NoConstruction);
        add(5, TextEffectMode::TE_RISING);
        add(0, TextEffectMode::TE_STATIC);
        let state = || {
            let state = |te: testing::Shown| (te.id, te.duration, te.position.1);
            shown().into_iter().map(state).collect::<Vec<_>>()
        };
        move_all_text_effects(3);
        assert_eq!(state(), [(0, 2, 88), (1, 0, 100)]);
        move_all_text_effects(2);
        assert_eq!(state(), [(0, 0, 80), (1, 0, 100)]);
        let running = pause_mode();
        crate::session::set_pause_mode(PauseModes::from_element(PauseMode::Normal));
        move_all_text_effects(1);
        assert_eq!(state(), [(0, 0, 80), (1, 0, 100)]);
        crate::session::set_pause_mode(running);
        move_all_text_effects(1);
        assert_eq!(state(), [(1, 0, 100)]);
    }
}
