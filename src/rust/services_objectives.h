/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file services_objectives.h The canonical table of the goal, story and league commands. */
#ifndef RUST_OBJECTIVES_SERVICES_H
#define RUST_OBJECTIVES_SERVICES_H
#include "objectives_ffi.h"
#include "objectives_table.h"
#include "company_adapter.h"
#include "presentation_services.h"
#include "road_command_ffi.h"
#include "session_ffi.h"
#include "vehicle_ffi.h"
#include "../goal_type.h"
#include "../story_base.h"
#include "../league_type.h"
#include "../industry.h"
#include "../gui.h"
inline const OpenTTDObjectivesServices &GetRustObjectivesServices() noexcept
{
	static const OpenTTDObjectivesServices services{
		.company = &GetRustCompanyServices(),
		.scheduler = &GetRustVehicleSchedulerServices(),
		.shared = &GetRustSharedServices(),
		.question_show = [](uint16_t id, uint8_t type, uint32_t button_mask, OpenTTDByteSpan question) noexcept { ShowGoalQuestion(id, GoalQuestionType(type), button_mask, RustEncodedString(question)); },
		.story_show = [](uint8_t company, uint16_t page_id) noexcept { ShowStoryBook(CompanyID(company), StoryPageID(page_id), true); },
	};
	return services;
}
/** The table, for the company table's getter. */
inline const OpenTTDObjectivesServices *RustObjectivesServices() noexcept { return &GetRustObjectivesServices(); }
static_assert(COLOUR_END == 16 && SPBC_END == 55);
static_assert(VEH_INVALID == 255 && VEH_COMPANY_END == 4);
static_assert(GT_NONE == 0 && GT_TILE == 1 && GT_INDUSTRY == 2 && GT_TOWN == 3 && GT_COMPANY == 4 && GT_STORY_PAGE == 5);
static_assert(LT_NONE == 0 && LT_TILE == 1 && LT_INDUSTRY == 2 && LT_TOWN == 3 && LT_COMPANY == 4 && LT_STORY_PAGE == 5);
static_assert(SPET_TEXT == 0 && SPET_LOCATION == 1 && SPET_GOAL == 2 && SPET_BUTTON_PUSH == 3 && SPET_BUTTON_TILE == 4 && SPET_BUTTON_VEHICLE == 5);
static_assert(SPBF_FLOAT_LEFT == 1 && SPBF_FLOAT_RIGHT == 2 && GOAL_QUESTION_BUTTON_COUNT == 18 && GQT_QUESTION == 0 && GQT_END == 4);
static_assert(sizeof(Link) == 8 && alignof(Link) == 4 && offsetof(Link, type) == 0 && offsetof(Link, target) == 4 && sizeof(LinkType) == 1 && sizeof(LinkTargetID) == 4);
static_assert(std::is_trivially_copyable_v<Link>);
#endif /* RUST_OBJECTIVES_SERVICES_H */
