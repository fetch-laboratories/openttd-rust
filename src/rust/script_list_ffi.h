/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_list_ffi.h The Rust owner of a ScriptList and its bodies; see `script_list.rs`. */
#ifndef OPENTTD_RUST_SCRIPT_LIST_FFI_H
#define OPENTTD_RUST_SCRIPT_LIST_FFI_H
#include <stdint.h>
#include "call_ffi.h"
#include "abi-record-script_list.h"
#ifdef __cplusplus
extern "C" {
#endif
struct OpenTTDScriptList;
struct OpenTTDScriptListServices;
struct SQVM;
/* Each export takes the list owner of the calling ScriptList; a second list may be the first. */
struct OpenTTDScriptList *OPENTTD_RUST_CALL openttd_rust_list_new(void);
void OPENTTD_RUST_CALL openttd_rust_list_destroy(struct OpenTTDScriptList *);
int32_t OPENTTD_RUST_CALL openttd_rust_list_token(const struct OpenTTDScriptList *);
uint8_t OPENTTD_RUST_CALL openttd_rust_list_has_item(const struct OpenTTDScriptList *, int64_t);
void OPENTTD_RUST_CALL openttd_rust_list_clear(struct OpenTTDScriptList *);
void OPENTTD_RUST_CALL openttd_rust_list_add_item(struct OpenTTDScriptList *, int64_t, int64_t);
void OPENTTD_RUST_CALL openttd_rust_list_remove_item(struct OpenTTDScriptList *, int64_t);
int64_t OPENTTD_RUST_CALL openttd_rust_list_begin(struct OpenTTDScriptList *);
int64_t OPENTTD_RUST_CALL openttd_rust_list_next(struct OpenTTDScriptList *);
uint8_t OPENTTD_RUST_CALL openttd_rust_list_is_empty(const struct OpenTTDScriptList *);
uint8_t OPENTTD_RUST_CALL openttd_rust_list_is_end(struct OpenTTDScriptList *);
int64_t OPENTTD_RUST_CALL openttd_rust_list_count(const struct OpenTTDScriptList *);
int64_t OPENTTD_RUST_CALL openttd_rust_list_get_value(const struct OpenTTDScriptList *, int64_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_list_set_value(struct OpenTTDScriptList *, int64_t, int64_t);
void OPENTTD_RUST_CALL openttd_rust_list_sort(struct OpenTTDScriptList *, int32_t, uint8_t);
void OPENTTD_RUST_CALL openttd_rust_list_add_list(struct OpenTTDScriptList *, const struct OpenTTDScriptList *);
void OPENTTD_RUST_CALL openttd_rust_list_swap_list(struct OpenTTDScriptList *, struct OpenTTDScriptList *);
void OPENTTD_RUST_CALL openttd_rust_list_remove_above_value(struct OpenTTDScriptList *, int64_t);
void OPENTTD_RUST_CALL openttd_rust_list_remove_below_value(struct OpenTTDScriptList *, int64_t);
void OPENTTD_RUST_CALL openttd_rust_list_remove_between_value(struct OpenTTDScriptList *, int64_t, int64_t);
void OPENTTD_RUST_CALL openttd_rust_list_remove_value(struct OpenTTDScriptList *, int64_t);
void OPENTTD_RUST_CALL openttd_rust_list_remove_top(struct OpenTTDScriptList *, int64_t);
void OPENTTD_RUST_CALL openttd_rust_list_remove_bottom(struct OpenTTDScriptList *, int64_t);
void OPENTTD_RUST_CALL openttd_rust_list_remove_list(struct OpenTTDScriptList *, const struct OpenTTDScriptList *);
void OPENTTD_RUST_CALL openttd_rust_list_keep_above_value(struct OpenTTDScriptList *, int64_t);
void OPENTTD_RUST_CALL openttd_rust_list_keep_below_value(struct OpenTTDScriptList *, int64_t);
void OPENTTD_RUST_CALL openttd_rust_list_keep_between_value(struct OpenTTDScriptList *, int64_t, int64_t);
void OPENTTD_RUST_CALL openttd_rust_list_keep_value(struct OpenTTDScriptList *, int64_t);
void OPENTTD_RUST_CALL openttd_rust_list_keep_top(struct OpenTTDScriptList *, int64_t);
void OPENTTD_RUST_CALL openttd_rust_list_keep_bottom(struct OpenTTDScriptList *, int64_t);
void OPENTTD_RUST_CALL openttd_rust_list_keep_list(struct OpenTTDScriptList *, const struct OpenTTDScriptList *);
void OPENTTD_RUST_CALL openttd_rust_list_copy_list(struct OpenTTDScriptList *, const struct OpenTTDScriptList *);
int64_t OPENTTD_RUST_CALL openttd_rust_list__get(const struct OpenTTDScriptListServices *, struct SQVM *, const struct OpenTTDScriptList *);
int64_t OPENTTD_RUST_CALL openttd_rust_list__nexti(const struct OpenTTDScriptListServices *, struct SQVM *, struct OpenTTDScriptList *);
/* The resumable VM bodies (`script_list_control.rs`): each step reads the result of the last
 * action from the input and writes the next action, which ScriptList::VMControl::Drive performs. */
enum OpenTTDListControlActionKind {
	LC_RETURN, LC_TOP, LC_TYPE, LC_GET_INT, LC_GET_BOOL, LC_PUSH,
	LC_ROOT, LC_PUSH_INT, LC_PUSH_BOOL, LC_PUSH_NULL, LC_PUSH_STRING,
	LC_NEW_ARRAY, LC_NEW_TABLE, LC_APPEND, LC_RAW_SET, LC_NEXT,
	LC_POP, LC_POP_TOP, LC_CALL, LC_CHARGE, LC_DISABLE, LC_LIMIT,
	LC_ERROR, LC_THROW_RESULT, LC_ITEM, LC_GET_PAIR, LC_THROW_ERROR, LC_INDEX,
};
typedef void (OPENTTD_RUST_CALL *OpenTTDListControlStep)(struct OpenTTDListControl *, struct OpenTTDScriptList *, const struct OpenTTDListControlInput *, struct OpenTTDListControlAction *);
void OPENTTD_RUST_CALL openttd_rust_list_valuate_step(struct OpenTTDListControl *, struct OpenTTDScriptList *, const struct OpenTTDListControlInput *, struct OpenTTDListControlAction *);
void OPENTTD_RUST_CALL openttd_rust_list_fill_list_step(struct OpenTTDListControl *, struct OpenTTDScriptList *, const struct OpenTTDListControlInput *, struct OpenTTDListControlAction *);
void OPENTTD_RUST_CALL openttd_rust_list_save_object_step(struct OpenTTDListControl *, struct OpenTTDScriptList *, const struct OpenTTDListControlInput *, struct OpenTTDListControlAction *);
void OPENTTD_RUST_CALL openttd_rust_list_load_object_step(struct OpenTTDListControl *, struct OpenTTDScriptList *, const struct OpenTTDListControlInput *, struct OpenTTDListControlAction *);
void OPENTTD_RUST_CALL openttd_rust_list__set_step(struct OpenTTDListControl *, struct OpenTTDScriptList *, const struct OpenTTDListControlInput *, struct OpenTTDListControlAction *);
#ifdef __cplusplus
}
#endif
#endif /* OPENTTD_RUST_SCRIPT_LIST_FFI_H */
