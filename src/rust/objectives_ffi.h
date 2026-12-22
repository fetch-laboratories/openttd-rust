/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file objectives_ffi.h The goal, story and league commands, their pools and the story counters. */
#ifndef RUST_OBJECTIVES_FFI_H
#define RUST_OBJECTIVES_FFI_H
#include <cstddef>
#include <cstdint>
#include "byte_span_ffi.h"
#include "abi-record-objectives.h"
struct OpenTTDObjectivesServices;
struct OpenTTDStoryState;
struct RustPoolCore;
/* A command's text is a span of the caller's encoded string, borrowed for the call. Commands hold
 * the game-state mutex. */
extern "C" {
RustPoolCore *openttd_rust_goal_pool();
RustPoolCore *openttd_rust_league_table_element_pool();
RustPoolCore *openttd_rust_league_table_pool();
RustPoolCore *openttd_rust_story_page_element_pool();
RustPoolCore *openttd_rust_story_page_pool();
OpenTTDStoryState *openttd_rust_story_storage();
uint8_t openttd_rust_create_goal_abi(const OpenTTDObjectivesServices *, uint16_t, uint8_t, uint8_t, uint32_t, OpenTTDByteSpan, uint16_t *);
extern "C++" inline bool openttd_rust_create_goal(const OpenTTDObjectivesServices *a0, uint16_t a1, uint8_t a2, uint8_t a3, uint32_t a4, OpenTTDByteSpan a5, uint16_t *a6) { return openttd_rust_create_goal_abi(a0, a1, a2, a3, a4, a5, a6) != 0; }
uint8_t openttd_rust_remove_goal_abi(const OpenTTDObjectivesServices *, uint16_t, uint16_t);
extern "C++" inline bool openttd_rust_remove_goal(const OpenTTDObjectivesServices *a0, uint16_t a1, uint16_t a2) { return openttd_rust_remove_goal_abi(a0, a1, a2) != 0; }
uint8_t openttd_rust_set_goal_destination_abi(const OpenTTDObjectivesServices *, uint16_t, uint16_t, uint8_t, uint32_t);
extern "C++" inline bool openttd_rust_set_goal_destination(const OpenTTDObjectivesServices *a0, uint16_t a1, uint16_t a2, uint8_t a3, uint32_t a4) { return openttd_rust_set_goal_destination_abi(a0, a1, a2, a3, a4) != 0; }
uint8_t openttd_rust_set_goal_text_abi(const OpenTTDObjectivesServices *, uint16_t, uint16_t, OpenTTDByteSpan);
extern "C++" inline bool openttd_rust_set_goal_text(const OpenTTDObjectivesServices *a0, uint16_t a1, uint16_t a2, OpenTTDByteSpan a3) { return openttd_rust_set_goal_text_abi(a0, a1, a2, a3) != 0; }
uint8_t openttd_rust_set_goal_progress_abi(const OpenTTDObjectivesServices *, uint16_t, uint16_t, OpenTTDByteSpan);
extern "C++" inline bool openttd_rust_set_goal_progress(const OpenTTDObjectivesServices *a0, uint16_t a1, uint16_t a2, OpenTTDByteSpan a3) { return openttd_rust_set_goal_progress_abi(a0, a1, a2, a3) != 0; }
uint8_t openttd_rust_set_goal_completed_abi(const OpenTTDObjectivesServices *, uint16_t, uint16_t, bool);
extern "C++" inline bool openttd_rust_set_goal_completed(const OpenTTDObjectivesServices *a0, uint16_t a1, uint16_t a2, bool a3) { return openttd_rust_set_goal_completed_abi(a0, a1, a2, a3) != 0; }
uint8_t openttd_rust_goal_question_abi(const OpenTTDObjectivesServices *, uint16_t, const OpenTTDCmdGoalQuestion *);
extern "C++" inline bool openttd_rust_goal_question(const OpenTTDObjectivesServices *a0, uint16_t a1, const OpenTTDCmdGoalQuestion *a2) { return openttd_rust_goal_question_abi(a0, a1, a2) != 0; }
uint8_t openttd_rust_goal_question_answer_abi(const OpenTTDObjectivesServices *, uint16_t, uint16_t, uint8_t);
extern "C++" inline bool openttd_rust_goal_question_answer(const OpenTTDObjectivesServices *a0, uint16_t a1, uint16_t a2, uint8_t a3) { return openttd_rust_goal_question_answer_abi(a0, a1, a2, a3) != 0; }
uint8_t openttd_rust_create_story_page_abi(const OpenTTDObjectivesServices *, uint16_t, uint8_t, OpenTTDByteSpan, uint16_t *);
extern "C++" inline bool openttd_rust_create_story_page(const OpenTTDObjectivesServices *a0, uint16_t a1, uint8_t a2, OpenTTDByteSpan a3, uint16_t *a4) { return openttd_rust_create_story_page_abi(a0, a1, a2, a3, a4) != 0; }
uint8_t openttd_rust_create_story_page_element_abi(const OpenTTDObjectivesServices *, uint16_t, const OpenTTDCmdCreateStoryPageElement *, uint16_t *);
extern "C++" inline bool openttd_rust_create_story_page_element(const OpenTTDObjectivesServices *a0, uint16_t a1, const OpenTTDCmdCreateStoryPageElement *a2, uint16_t *a3) { return openttd_rust_create_story_page_element_abi(a0, a1, a2, a3) != 0; }
uint8_t openttd_rust_update_story_page_element_abi(const OpenTTDObjectivesServices *, uint16_t, uint32_t, uint16_t, uint32_t, OpenTTDByteSpan);
extern "C++" inline bool openttd_rust_update_story_page_element(const OpenTTDObjectivesServices *a0, uint16_t a1, uint32_t a2, uint16_t a3, uint32_t a4, OpenTTDByteSpan a5) { return openttd_rust_update_story_page_element_abi(a0, a1, a2, a3, a4, a5) != 0; }
uint8_t openttd_rust_set_story_page_title_abi(const OpenTTDObjectivesServices *, uint16_t, uint16_t, OpenTTDByteSpan);
extern "C++" inline bool openttd_rust_set_story_page_title(const OpenTTDObjectivesServices *a0, uint16_t a1, uint16_t a2, OpenTTDByteSpan a3) { return openttd_rust_set_story_page_title_abi(a0, a1, a2, a3) != 0; }
uint8_t openttd_rust_set_story_page_date_abi(const OpenTTDObjectivesServices *, uint16_t, uint16_t, int32_t);
extern "C++" inline bool openttd_rust_set_story_page_date(const OpenTTDObjectivesServices *a0, uint16_t a1, uint16_t a2, int32_t a3) { return openttd_rust_set_story_page_date_abi(a0, a1, a2, a3) != 0; }
uint8_t openttd_rust_show_story_page_abi(const OpenTTDObjectivesServices *, uint16_t, uint16_t);
extern "C++" inline bool openttd_rust_show_story_page(const OpenTTDObjectivesServices *a0, uint16_t a1, uint16_t a2) { return openttd_rust_show_story_page_abi(a0, a1, a2) != 0; }
uint8_t openttd_rust_remove_story_page_abi(const OpenTTDObjectivesServices *, uint16_t, uint16_t);
extern "C++" inline bool openttd_rust_remove_story_page(const OpenTTDObjectivesServices *a0, uint16_t a1, uint16_t a2) { return openttd_rust_remove_story_page_abi(a0, a1, a2) != 0; }
uint8_t openttd_rust_remove_story_page_element_abi(const OpenTTDObjectivesServices *, uint16_t, uint16_t);
extern "C++" inline bool openttd_rust_remove_story_page_element(const OpenTTDObjectivesServices *a0, uint16_t a1, uint16_t a2) { return openttd_rust_remove_story_page_element_abi(a0, a1, a2) != 0; }
uint8_t openttd_rust_story_page_button_abi(const OpenTTDObjectivesServices *, uint16_t, uint32_t, uint16_t, uint32_t);
extern "C++" inline bool openttd_rust_story_page_button(const OpenTTDObjectivesServices *a0, uint16_t a1, uint32_t a2, uint16_t a3, uint32_t a4) { return openttd_rust_story_page_button_abi(a0, a1, a2, a3, a4) != 0; }
uint8_t openttd_rust_create_league_table_abi(const OpenTTDObjectivesServices *, uint16_t, OpenTTDByteSpan, OpenTTDByteSpan, OpenTTDByteSpan, uint8_t *);
extern "C++" inline bool openttd_rust_create_league_table(const OpenTTDObjectivesServices *a0, uint16_t a1, OpenTTDByteSpan a2, OpenTTDByteSpan a3, OpenTTDByteSpan a4, uint8_t *a5) { return openttd_rust_create_league_table_abi(a0, a1, a2, a3, a4, a5) != 0; }
uint8_t openttd_rust_create_league_table_element_abi(const OpenTTDObjectivesServices *, uint16_t, const OpenTTDCmdCreateLeagueTableElement *, uint16_t *);
extern "C++" inline bool openttd_rust_create_league_table_element(const OpenTTDObjectivesServices *a0, uint16_t a1, const OpenTTDCmdCreateLeagueTableElement *a2, uint16_t *a3) { return openttd_rust_create_league_table_element_abi(a0, a1, a2, a3) != 0; }
uint8_t openttd_rust_update_league_table_element_data_abi(const OpenTTDObjectivesServices *, uint16_t, uint16_t, uint8_t, OpenTTDByteSpan, uint8_t, uint32_t);
extern "C++" inline bool openttd_rust_update_league_table_element_data(const OpenTTDObjectivesServices *a0, uint16_t a1, uint16_t a2, uint8_t a3, OpenTTDByteSpan a4, uint8_t a5, uint32_t a6) { return openttd_rust_update_league_table_element_data_abi(a0, a1, a2, a3, a4, a5, a6) != 0; }
uint8_t openttd_rust_update_league_table_element_score_abi(const OpenTTDObjectivesServices *, uint16_t, uint16_t, int64_t, OpenTTDByteSpan);
extern "C++" inline bool openttd_rust_update_league_table_element_score(const OpenTTDObjectivesServices *a0, uint16_t a1, uint16_t a2, int64_t a3, OpenTTDByteSpan a4) { return openttd_rust_update_league_table_element_score_abi(a0, a1, a2, a3, a4) != 0; }
uint8_t openttd_rust_remove_league_table_element_abi(const OpenTTDObjectivesServices *, uint16_t, uint16_t);
extern "C++" inline bool openttd_rust_remove_league_table_element(const OpenTTDObjectivesServices *a0, uint16_t a1, uint16_t a2) { return openttd_rust_remove_league_table_element_abi(a0, a1, a2) != 0; }
}
#endif /* RUST_OBJECTIVES_FFI_H */
