/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Types from `script/api/script_goal.hpp`.

/// Types of buttons that can be in the question window. These values represent part of the
/// string list starting with `STR_GOAL_QUESTION_BUTTON_CANCEL`; a mask may combine several.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QuestionButton(pub i32);
