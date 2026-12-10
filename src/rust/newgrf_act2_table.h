/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file newgrf_act2_table.h Action 2's table: the sprite groups' and layouts' constructors, members and container operations; only the C++ that fills or calls it includes this header. */
#ifndef RUST_NEWGRF_ACT2_TABLE_H
#define RUST_NEWGRF_ACT2_TABLE_H
#include "newgrf_spritegroup_ffi.h"
#include "newgrf_bytereader_ffi.h"
#include "../newgrf_commons.h"
#include "../newgrf_spritegroup.h"
struct OpenTTDPalSpriteStorage {
	SpriteID *sprite;
	PaletteID *pal;
};
struct OpenTTDLayoutStorage {
	PalSpriteID *ground;
	uint32_t *consistent_max_offset;
};
struct OpenTTDSequenceStorage {
	PalSpriteID *image;
	int8_t *origin_x;
	int8_t *origin_y;
	int8_t *origin_z;
	uint8_t *extent_x;
	uint8_t *extent_y;
	uint8_t *extent_z;
};
struct OpenTTDAction2Services {
	void (*allocate)(NewGRFSpriteLayout *, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(allocate);
	void (*allocate_registers)(NewGRFSpriteLayout *) noexcept OPENTTD_SERVICE_DEFAULT(allocate_registers);
	const SpriteGroup *(*callback_result_sprite_group_new)(uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(callback_result_sprite_group_new);
	const OpenTTDSpriteGroupServices *(*common)() noexcept OPENTTD_SERVICE_DEFAULT(common);
	DeterministicSpriteGroupAdjust *(*deterministic_adjusts_emplace_back)(const SpriteGroup *) noexcept OPENTTD_SERVICE_DEFAULT(deterministic_adjusts_emplace_back);
	DeterministicSpriteGroupRange *(*deterministic_ranges_emplace_back)(const SpriteGroup *) noexcept OPENTTD_SERVICE_DEFAULT(deterministic_ranges_emplace_back);
	void (*deterministic_set_error_group)(const SpriteGroup *, const SpriteGroup *) noexcept OPENTTD_SERVICE_DEFAULT(deterministic_set_error_group);
	void (*deterministic_set_size)(const SpriteGroup *, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(deterministic_set_size);
	void (*deterministic_set_var_scope)(const SpriteGroup *, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(deterministic_set_var_scope);
	const SpriteGroup *(*deterministic_sprite_group_new)() noexcept OPENTTD_SERVICE_DEFAULT(deterministic_sprite_group_new);
	NewGRFSpriteLayout *(*dts)(const SpriteGroup *) noexcept OPENTTD_SERVICE_DEFAULT(dts);
	const SpriteGroup *(*get)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(get);
	uint32_t (*index)(const SpriteGroup *) noexcept OPENTTD_SERVICE_DEFAULT(index);
	const SpriteGroup *(*industry_production_sprite_group_new)() noexcept OPENTTD_SERVICE_DEFAULT(industry_production_sprite_group_new);
	bool (*is_parent_sprite)(const DrawTileSeqStruct *) noexcept OPENTTD_SERVICE_DEFAULT(is_parent_sprite);
	OpenTTDLayoutStorage (*layout_storage)(NewGRFSpriteLayout *) noexcept OPENTTD_SERVICE_DEFAULT(layout_storage);
	OpenTTDPalSpriteStorage (*pal_sprite_storage)(PalSpriteID *) noexcept OPENTTD_SERVICE_DEFAULT(pal_sprite_storage);
	void (*randomized_groups_push_back)(const SpriteGroup *, const SpriteGroup *) noexcept OPENTTD_SERVICE_DEFAULT(randomized_groups_push_back);
	void (*randomized_groups_reserve)(const SpriteGroup *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(randomized_groups_reserve);
	void (*randomized_set_cmp_mode)(const SpriteGroup *, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(randomized_set_cmp_mode);
	void (*randomized_set_count)(const SpriteGroup *, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(randomized_set_count);
	void (*randomized_set_lowest_randbit)(const SpriteGroup *, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(randomized_set_lowest_randbit);
	void (*randomized_set_triggers)(const SpriteGroup *, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(randomized_set_triggers);
	void (*randomized_set_var_scope)(const SpriteGroup *, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(randomized_set_var_scope);
	const SpriteGroup *(*randomized_sprite_group_new)() noexcept OPENTTD_SERVICE_DEFAULT(randomized_sprite_group_new);
	void (*real_loaded_push_back)(const SpriteGroup *, const SpriteGroup *) noexcept OPENTTD_SERVICE_DEFAULT(real_loaded_push_back);
	void (*real_loaded_reserve)(const SpriteGroup *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(real_loaded_reserve);
	void (*real_loading_push_back)(const SpriteGroup *, const SpriteGroup *) noexcept OPENTTD_SERVICE_DEFAULT(real_loading_push_back);
	void (*real_loading_reserve)(const SpriteGroup *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(real_loading_reserve);
	const SpriteGroup *(*real_sprite_group_new)() noexcept OPENTTD_SERVICE_DEFAULT(real_sprite_group_new);
	TileLayoutRegisters *(*registers)(NewGRFSpriteLayout *, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(registers);
	bool (*registers_empty)(const NewGRFSpriteLayout *) noexcept OPENTTD_SERVICE_DEFAULT(registers_empty);
	const SpriteGroup *(*result_sprite_group_new)(SpriteID, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(result_sprite_group_new);
	DrawTileSeqStruct *(*seq)(NewGRFSpriteLayout *, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(seq);
	OpenTTDSequenceStorage (*sequence_storage)(DrawTileSeqStruct *) noexcept OPENTTD_SERVICE_DEFAULT(sequence_storage);
	void (*set_nfo_line)(const SpriteGroup *, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(set_nfo_line);
	const SpriteGroup *(*tile_layout_sprite_group_new)() noexcept OPENTTD_SERVICE_DEFAULT(tile_layout_sprite_group_new);
};
const OpenTTDAction2Services &GetRustAction2Services() noexcept;
extern "C" {
void openttd_rust_action2_recolour(const OpenTTDAction2Services *, PalSpriteID *);
}
#endif
