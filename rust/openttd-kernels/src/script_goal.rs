/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Types from `script/api/script_goal.hpp`.

/// Types of buttons that can be in the question window, over the `unsigned int` GCC and
/// Clang give the enum. These values represent part of the
/// string list starting with `STR_GOAL_QUESTION_BUTTON_CANCEL`; a mask may combine several.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QuestionButton(pub u32);
crate::enum_type::impl_underlying!(QuestionButton, u32);
impl QuestionButton {
    /// Cancel button.
    pub const BUTTON_CANCEL: Self = Self(1 << 0);
    /// OK button.
    pub const BUTTON_OK: Self = Self(1 << 1);
    /// No button.
    pub const BUTTON_NO: Self = Self(1 << 2);
    /// Yes button.
    pub const BUTTON_YES: Self = Self(1 << 3);
    /// Decline button.
    pub const BUTTON_DECLINE: Self = Self(1 << 4);
    /// Accept button.
    pub const BUTTON_ACCEPT: Self = Self(1 << 5);
    /// Ignore button.
    pub const BUTTON_IGNORE: Self = Self(1 << 6);
    /// Retry button.
    pub const BUTTON_RETRY: Self = Self(1 << 7);
    /// Previous button.
    pub const BUTTON_PREVIOUS: Self = Self(1 << 8);
    /// Next button.
    pub const BUTTON_NEXT: Self = Self(1 << 9);
    /// Stop button.
    pub const BUTTON_STOP: Self = Self(1 << 10);
    /// Start button.
    pub const BUTTON_START: Self = Self(1 << 11);
    /// Go button.
    pub const BUTTON_GO: Self = Self(1 << 12);
    /// Continue button.
    pub const BUTTON_CONTINUE: Self = Self(1 << 13);
    /// Restart button.
    pub const BUTTON_RESTART: Self = Self(1 << 14);
    /// Postpone button.
    pub const BUTTON_POSTPONE: Self = Self(1 << 15);
    /// Surrender button.
    pub const BUTTON_SURRENDER: Self = Self(1 << 16);
    /// Close button.
    pub const BUTTON_CLOSE: Self = Self(1 << 17);
}
