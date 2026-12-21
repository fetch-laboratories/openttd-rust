/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file services_objectives.h Canonical native objectives record access. */
#ifndef RUST_OBJECTIVES_SERVICES_H
#define RUST_OBJECTIVES_SERVICES_H
#include "objectives_ffi.h"
#include "company_adapter.h"
#include "presentation_services.h"
#include "road_command_ffi.h"
#include "vehicle_ffi.h"
#include "../goal_base.h"
#include "../story_base.h"
#include "../league_base.h"
#include "../industry.h"
#include "../gui.h"
#include "../window_func.h"
/** The pool cursor of a record a leaf has just allocated: the record and its index. */
template <typename T> inline OpenTTDCompanyPoolCursor RustObjectives_cursor(T *item) noexcept { return {.item = item, .index = item->index.base()}; }
inline const OpenTTDObjectivesServices &GetRustObjectivesServices() noexcept
{
	static const OpenTTDObjectivesServices services{
		.company = &GetRustCompanyServices(),
		.road_commands = &GetRustRoadCommandServices(),
		.scheduler = &GetRustVehicleSchedulerServices(),
		.shared = &GetRustSharedServices(),
		.element = [](uint16_t id) noexcept { return StoryPageElement::GetIfValid(StoryPageElementID(id)); },
		.element_allocate = [](uint32_t sort, uint8_t type, uint16_t page) noexcept { return RustObjectives_cursor(new StoryPageElement(sort, StoryPageElementType(type), StoryPageID(page))); },
		.element_can_allocate = []() noexcept { return StoryPageElement::CanAllocateItem(); },
		.element_count = []() noexcept { return static_cast<uint32_t>(StoryPageElement::GetNumItems()); },
		.element_destroy = [](StoryPageElement *pe) noexcept { delete pe; },
		.element_next = [](uint32_t from) noexcept { for (StoryPageElement *pe : StoryPageElement::Iterate(from)) return RustObjectives_cursor(pe); return OpenTTDCompanyPoolCursor{.item = nullptr, .index = UINT32_MAX}; },
		.element_page = [](StoryPageElement *pe) noexcept { return reinterpret_cast<uint16_t *>(&pe->page); },
		.element_referenced_id = [](StoryPageElement *pe) noexcept { return &pe->referenced_id; },
		.element_sort_value = [](StoryPageElement *pe) noexcept { return &pe->sort_value; },
		.element_text = [](StoryPageElement *pe) noexcept { return &pe->text; },
		.element_type = [](StoryPageElement *pe) noexcept { return reinterpret_cast<uint8_t *>(&pe->type); },
		.entry = [](uint16_t id) noexcept { return LeagueTableElement::GetIfValid(LeagueTableElementID(id)); },
		.entry_allocate = [](uint8_t table, int64_t rating, uint8_t company, const EncodedString *text, const EncodedString *score, Link link) noexcept { return (new LeagueTableElement(LeagueTableID(table), rating, CompanyID(company), *text, *score, link))->index.base(); },
		.entry_can_allocate = []() noexcept { return LeagueTableElement::CanAllocateItem(); },
		.entry_company = [](LeagueTableElement *lte) noexcept { return reinterpret_cast<uint8_t *>(&lte->company); },
		.entry_destroy = [](LeagueTableElement *lte) noexcept { delete lte; },
		.entry_link = [](LeagueTableElement *lte) noexcept { return &lte->link; },
		.entry_rating = [](LeagueTableElement *lte) noexcept { return &lte->rating; },
		.entry_score = [](LeagueTableElement *lte) noexcept { return &lte->score; },
		.entry_table = [](LeagueTableElement *lte) noexcept { return reinterpret_cast<uint8_t *>(&lte->table); },
		.entry_text = [](LeagueTableElement *lte) noexcept { return &lte->text; },
		.goal = [](uint16_t id) noexcept { return Goal::GetIfValid(GoalID(id)); },
		.goal_allocate = [](uint8_t type, uint32_t dest, uint8_t company, const EncodedString *text) noexcept { return RustObjectives_cursor(new Goal(GoalType(type), dest, CompanyID(company), *text)); },
		.goal_can_allocate = []() noexcept { return Goal::CanAllocateItem(); },
		.goal_company = [](Goal *g) noexcept { return reinterpret_cast<uint8_t *>(&g->company); },
		.goal_completed = [](Goal *g) noexcept { return &g->completed; },
		.goal_count = []() noexcept { return static_cast<uint32_t>(Goal::GetNumItems()); },
		.goal_dst = [](Goal *g) noexcept { return &g->dst; },
		.goal_get = [](size_t index) noexcept { return Goal::Get(index); },
		.goal_progress = [](Goal *g) noexcept { return &g->progress; },
		.goal_text = [](Goal *g) noexcept { return &g->text; },
		.goal_type = [](Goal *g) noexcept { return reinterpret_cast<uint8_t *>(&g->type); },
		.industry_valid = [](uint32_t index) noexcept { return Industry::IsValidID(index); },
		.page = [](uint32_t id) noexcept { return StoryPage::GetIfValid(id); },
		.page_allocate = [](uint32_t sort, int32_t date, uint8_t company, const EncodedString *title) noexcept { return (new StoryPage(sort, TimerGameCalendar::Date(date), CompanyID(company), *title))->index.base(); },
		.page_can_allocate = []() noexcept { return StoryPage::CanAllocateItem(); },
		.page_company = [](StoryPage *p) noexcept { return reinterpret_cast<uint8_t *>(&p->company); },
		.page_count = []() noexcept { return static_cast<uint32_t>(StoryPage::GetNumItems()); },
		.page_date = [](StoryPage *p) noexcept { return reinterpret_cast<int32_t *>(&p->date); },
		.page_get = [](uint16_t id) noexcept { return StoryPage::Get(StoryPageID(id)); },
		.page_sort_value = [](StoryPage *p) noexcept { return &p->sort_value; },
		.page_title = [](StoryPage *p) noexcept { return &p->title; },
		.question_show = [](uint16_t id, uint8_t type, uint32_t button_mask, const EncodedString *question) noexcept { ShowGoalQuestion(id, GoalQuestionType(type), button_mask, *question); },
		.story_show = [](uint8_t company, uint16_t page_id) noexcept { ShowStoryBook(CompanyID(company), StoryPageID(page_id), true); },
		.table_allocate = [](const EncodedString *title, const EncodedString *header, const EncodedString *footer) noexcept { return (new LeagueTable(*title, *header, *footer))->index.base(); },
		.table_can_allocate = []() noexcept { return LeagueTable::CanAllocateItem(); },
		.table_valid = [](uint8_t index) noexcept { return LeagueTable::IsValidID(LeagueTableID(index)); },
		.text_assign = [](EncodedString *member, const EncodedString *text) noexcept { *member = *text; },
		.text_empty = [](const EncodedString *text) noexcept { return text->empty(); },
	};
	return services;
}
static_assert(COLOUR_END == 16 && SPBC_END == 55);
static_assert(VEH_INVALID == 255 && VEH_COMPANY_END == 4);
static_assert(GT_NONE == 0 && GT_TILE == 1 && GT_INDUSTRY == 2 && GT_TOWN == 3 && GT_COMPANY == 4 && GT_STORY_PAGE == 5);
static_assert(LT_NONE == 0 && LT_TILE == 1 && LT_INDUSTRY == 2 && LT_TOWN == 3 && LT_COMPANY == 4 && LT_STORY_PAGE == 5);
static_assert(SPET_TEXT == 0 && SPET_LOCATION == 1 && SPET_GOAL == 2 && SPET_BUTTON_PUSH == 3 && SPET_BUTTON_TILE == 4 && SPET_BUTTON_VEHICLE == 5);
static_assert(SPBF_FLOAT_LEFT == 1 && SPBF_FLOAT_RIGHT == 2 && GOAL_QUESTION_BUTTON_COUNT == 18 && GQT_QUESTION == 0 && GQT_END == 4);
static_assert(sizeof(GoalID) == sizeof(uint16_t) && sizeof(StoryPageID) == sizeof(uint16_t) && sizeof(StoryPageElementID) == sizeof(uint16_t));
static_assert(sizeof(LeagueTableID) == sizeof(uint8_t) && sizeof(LeagueTableElementID) == sizeof(uint16_t));
static_assert(sizeof(Link) == 8 && alignof(Link) == 4 && offsetof(Link, type) == 0 && offsetof(Link, target) == 4 && sizeof(LinkType) == 1 && sizeof(LinkTargetID) == 4);
static_assert(std::is_trivially_copyable_v<Link> && sizeof(TimerGameCalendar::Date) == sizeof(int32_t));
#endif /* RUST_OBJECTIVES_SERVICES_H */
