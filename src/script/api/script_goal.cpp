/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_goal.cpp Implementation of ScriptGoal. */

#include "../../stdafx.h"
#include "script_goal.hpp"
#include "script_text.hpp"
#include "../script_instance.hpp"
#include "../../goal_cmd.h"
#include "../../rust/script_goal_ffi.h"

#include "../../safeguards.h"

/* static */ bool ScriptGoal::IsValidGoal(GoalID goal_id)
{
	return openttd_rust_script_goal_is_valid_goal(&GetRustScriptHostServices(), goal_id.base()) != 0;
}

/* static */ bool ScriptGoal::IsValidGoalDestination(ScriptCompany::CompanyID company, GoalType type, SQInteger destination)
{
	return openttd_rust_script_goal_is_valid_goal_destination(&GetRustScriptHostServices(), company, type, destination) != 0;
}

/* static */ GoalID ScriptGoal::New(ScriptCompany::CompanyID company, Text *goal, GoalType type, SQInteger destination)
{
	ScriptTextHolder counter(goal);
	if (!ScriptObject::DoPlanned<CMD_CREATE_GOAL>(&ScriptInstance::DoCommandReturnGoalID, &openttd_rust_script_goal_new, company, &counter.input, type, destination)) return GOAL_INVALID;

	/* In case of test-mode, we return GoalID 0 */
	return GoalID::Begin();
}

/* static */ bool ScriptGoal::Remove(GoalID goal_id)
{
	return ScriptObject::DoPlanned<CMD_REMOVE_GOAL>(nullptr, &openttd_rust_script_goal_remove, goal_id.base());
}

/* static */ bool ScriptGoal::SetDestination(GoalID goal_id, GoalType type, SQInteger destination)
{
	return ScriptObject::DoPlanned<CMD_SET_GOAL_DESTINATION>(nullptr, &openttd_rust_script_goal_set_destination, goal_id.base(), type, destination);
}

/* static */ bool ScriptGoal::SetText(GoalID goal_id, Text *goal)
{
	ScriptTextHolder counter(goal);
	return ScriptObject::DoPlanned<CMD_SET_GOAL_TEXT>(nullptr, &openttd_rust_script_goal_set_text, goal_id.base(), &counter.input);
}

/* static */ bool ScriptGoal::SetProgress(GoalID goal_id, Text *progress)
{
	ScriptTextHolder counter(progress);
	return ScriptObject::DoPlanned<CMD_SET_GOAL_PROGRESS>(nullptr, &openttd_rust_script_goal_set_progress, goal_id.base(), &counter.input);
}

/* static */ bool ScriptGoal::SetCompleted(GoalID goal_id, bool completed)
{
	return ScriptObject::DoPlanned<CMD_SET_GOAL_COMPLETED>(nullptr, &openttd_rust_script_goal_set_completed, goal_id.base(), completed);
}

/* static */ bool ScriptGoal::IsCompleted(GoalID goal_id)
{
	return openttd_rust_script_goal_is_completed(&GetRustScriptHostServices(), goal_id.base()) != 0;
}

/* static */ bool ScriptGoal::DoQuestion(SQInteger uniqueid, uint32_t target, bool is_client, Text *question, QuestionType type, SQInteger buttons)
{
	ScriptTextHolder counter(question);
	return ScriptObject::DoPlanned<CMD_GOAL_QUESTION>(nullptr, &openttd_rust_script_goal_do_question, uniqueid, target, is_client, &counter.input, type, buttons);
}

/* static */ bool ScriptGoal::Question(SQInteger uniqueid, ScriptCompany::CompanyID company, Text *question, QuestionType type, SQInteger buttons)
{
	if (openttd_rust_script_goal_question(&GetRustScriptHostServices(), company) == 0) return false;
	return DoQuestion(uniqueid, ScriptCompany::FromScriptCompanyID(company).base(), false, question, type, buttons);
}

/* static */ bool ScriptGoal::QuestionClient(SQInteger uniqueid, ScriptClient::ClientID client, Text *question, QuestionType type, SQInteger buttons)
{
	if (openttd_rust_script_goal_question_client(&GetRustScriptHostServices(), client) == 0) return false;
	return DoQuestion(uniqueid, client, true, question, type, buttons);
}

/* static */ bool ScriptGoal::CloseQuestion(SQInteger uniqueid)
{
	return ScriptObject::DoPlanned<CMD_GOAL_QUESTION_ANSWER>(nullptr, &openttd_rust_script_goal_close_question, uniqueid);
}
