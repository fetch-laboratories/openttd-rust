/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file newgrf_act2_services.inc Action 2's table: one leaf per constructor, member or container operation of the sprite groups and layouts. */
#include "newgrf_act2_table.h"
#include "newgrf_bytereader_services.h"
// Scalar enum aliases have explicit uint8_t representation, including unnamed grammar values.
static_assert(std::is_same_v<std::underlying_type_t<DeterministicSpriteGroupAdjustOperation>, uint8_t> && std::is_same_v<std::underlying_type_t<DeterministicSpriteGroupAdjustType>, uint8_t>);
static_assert(std::is_same_v<std::underlying_type_t<VarSpriteGroupScope>, uint8_t> && std::is_same_v<std::underlying_type_t<RandomizedSpriteGroupCompareMode>, uint8_t>);
static_assert(GSF_TRAINS == 0 && GSF_ROADVEHICLES == 1 && GSF_SHIPS == 2 && GSF_AIRCRAFT == 3 && GSF_STATIONS == 4 && GSF_CANALS == 5 && GSF_HOUSES == 7);
static_assert(GSF_INDUSTRYTILES == 9 && GSF_INDUSTRIES == 10 && GSF_AIRPORTS == 13 && GSF_OBJECTS == 15 && GSF_AIRPORTTILES == 17 && GSF_TRAMTYPES == 19 && GSF_ROADSTOPS == 20 && GSF_BADGES == 21 && MAX_SPRITEGROUP == UINT8_MAX);
static_assert(TLF_DODRAW == 1 && TLF_SPRITE == 2 && TLF_PALETTE == 4 && TLF_CUSTOM_PALETTE == 8);
static_assert(TLF_BB_XY_OFFSET == 16 && TLF_BB_Z_OFFSET == 32 && TLF_CHILD_X_OFFSET == 16 && TLF_CHILD_Y_OFFSET == 32);
static_assert(TLF_SPRITE_VAR10 == 64 && TLF_PALETTE_VAR10 == 128 && TLF_KNOWN_FLAGS == 255 && TLR_MAX_VAR10 == 7);
static_assert(SPR_IMG_QUERY == 723 && PAL_NONE == 0 && SPRITE_WIDTH == 24);
static_assert(SPRITE_MODIFIER_CUSTOM_SPRITE == 29 && SPRITE_MODIFIER_OPAQUE == 28 && PALETTE_MODIFIER_TRANSPARENT == 31 && PALETTE_MODIFIER_COLOUR == 30);
static_assert(INDUSTRY_NUM_INPUTS == 16 && INDUSTRY_NUM_OUTPUTS == 16 && INDUSTRY_ORIGINAL_NUM_INPUTS == 3 && INDUSTRY_ORIGINAL_NUM_OUTPUTS == 2);

const OpenTTDAction2Services &GetRustAction2Services() noexcept
{
	static const OpenTTDAction2Services services{
		.allocate = [](NewGRFSpriteLayout *dts, uint32_t num_sprites) noexcept { dts->Allocate(num_sprites); },
		.allocate_registers = [](NewGRFSpriteLayout *dts) noexcept { dts->AllocateRegisters(); },
		.callback_result_sprite_group_new = [](uint16_t value) noexcept -> const SpriteGroup * { assert(CallbackResultSpriteGroup::CanAllocateItem()); return new CallbackResultSpriteGroup(value); },
		.common = []() noexcept { return &GetRustSpriteGroupServices(); },
		.deterministic_adjusts_emplace_back = [](const SpriteGroup *group) noexcept { return &const_cast<DeterministicSpriteGroup *>(static_cast<const DeterministicSpriteGroup *>(group))->adjusts.emplace_back(); },
		.deterministic_ranges_emplace_back = [](const SpriteGroup *group) noexcept { return &const_cast<DeterministicSpriteGroup *>(static_cast<const DeterministicSpriteGroup *>(group))->ranges.emplace_back(); },
		.deterministic_set_error_group = [](const SpriteGroup *group, const SpriteGroup *error_group) noexcept { const_cast<DeterministicSpriteGroup *>(static_cast<const DeterministicSpriteGroup *>(group))->error_group = error_group; },
		.deterministic_set_size = [](const SpriteGroup *group, uint8_t size) noexcept { const_cast<DeterministicSpriteGroup *>(static_cast<const DeterministicSpriteGroup *>(group))->size = static_cast<DeterministicSpriteGroupSize>(size); },
		.deterministic_set_var_scope = [](const SpriteGroup *group, uint8_t var_scope) noexcept { const_cast<DeterministicSpriteGroup *>(static_cast<const DeterministicSpriteGroup *>(group))->var_scope = static_cast<VarSpriteGroupScope>(var_scope); },
		.deterministic_sprite_group_new = []() noexcept -> const SpriteGroup * { assert(DeterministicSpriteGroup::CanAllocateItem()); return new DeterministicSpriteGroup(); },
		.dts = [](const SpriteGroup *group) noexcept { return &const_cast<TileLayoutSpriteGroup *>(static_cast<const TileLayoutSpriteGroup *>(group))->dts; },
		.get = [](uint32_t index) noexcept -> const SpriteGroup * { return SpriteGroup::Get(SpriteGroupID(index)); },
		.index = [](const SpriteGroup *group) noexcept { return group->index.base(); },
		.industry_production_sprite_group_new = []() noexcept -> const SpriteGroup * { assert(IndustryProductionSpriteGroup::CanAllocateItem()); return new IndustryProductionSpriteGroup(); },
		.is_parent_sprite = [](const DrawTileSeqStruct *seq) noexcept { return seq->IsParentSprite(); },
		.layout_storage = [](NewGRFSpriteLayout *dts) noexcept { return OpenTTDLayoutStorage{&dts->ground, &dts->consistent_max_offset}; },
		.pal_sprite_storage = [](PalSpriteID *grf_sprite) noexcept { return OpenTTDPalSpriteStorage{&grf_sprite->sprite, &grf_sprite->pal}; },
		.randomized_groups_push_back = [](const SpriteGroup *group, const SpriteGroup *result) noexcept { const_cast<RandomizedSpriteGroup *>(static_cast<const RandomizedSpriteGroup *>(group))->groups.push_back(result); },
		.randomized_groups_reserve = [](const SpriteGroup *group, size_t count) noexcept { const_cast<RandomizedSpriteGroup *>(static_cast<const RandomizedSpriteGroup *>(group))->groups.reserve(count); },
		.randomized_set_cmp_mode = [](const SpriteGroup *group, uint8_t cmp_mode) noexcept { const_cast<RandomizedSpriteGroup *>(static_cast<const RandomizedSpriteGroup *>(group))->cmp_mode = static_cast<RandomizedSpriteGroupCompareMode>(cmp_mode); },
		.randomized_set_count = [](const SpriteGroup *group, uint8_t count) noexcept { const_cast<RandomizedSpriteGroup *>(static_cast<const RandomizedSpriteGroup *>(group))->count = count; },
		.randomized_set_lowest_randbit = [](const SpriteGroup *group, uint8_t lowest_randbit) noexcept { const_cast<RandomizedSpriteGroup *>(static_cast<const RandomizedSpriteGroup *>(group))->lowest_randbit = lowest_randbit; },
		.randomized_set_triggers = [](const SpriteGroup *group, uint8_t triggers) noexcept { const_cast<RandomizedSpriteGroup *>(static_cast<const RandomizedSpriteGroup *>(group))->triggers = triggers; },
		.randomized_set_var_scope = [](const SpriteGroup *group, uint8_t var_scope) noexcept { const_cast<RandomizedSpriteGroup *>(static_cast<const RandomizedSpriteGroup *>(group))->var_scope = static_cast<VarSpriteGroupScope>(var_scope); },
		.randomized_sprite_group_new = []() noexcept -> const SpriteGroup * { assert(RandomizedSpriteGroup::CanAllocateItem()); return new RandomizedSpriteGroup(); },
		.real_loaded_push_back = [](const SpriteGroup *group, const SpriteGroup *result) noexcept { const_cast<RealSpriteGroup *>(static_cast<const RealSpriteGroup *>(group))->loaded.push_back(result); },
		.real_loaded_reserve = [](const SpriteGroup *group, size_t count) noexcept { const_cast<RealSpriteGroup *>(static_cast<const RealSpriteGroup *>(group))->loaded.reserve(count); },
		.real_loading_push_back = [](const SpriteGroup *group, const SpriteGroup *result) noexcept { const_cast<RealSpriteGroup *>(static_cast<const RealSpriteGroup *>(group))->loading.push_back(result); },
		.real_loading_reserve = [](const SpriteGroup *group, size_t count) noexcept { const_cast<RealSpriteGroup *>(static_cast<const RealSpriteGroup *>(group))->loading.reserve(count); },
		.real_sprite_group_new = []() noexcept -> const SpriteGroup * { assert(RealSpriteGroup::CanAllocateItem()); return new RealSpriteGroup(); },
		.registers = [](NewGRFSpriteLayout *dts, uint32_t index) noexcept { return &dts->registers[index]; },
		.registers_empty = [](const NewGRFSpriteLayout *dts) noexcept { return dts->registers.empty(); },
		.result_sprite_group_new = [](SpriteID sprite, uint8_t num_sprites) noexcept -> const SpriteGroup * { assert(ResultSpriteGroup::CanAllocateItem()); return new ResultSpriteGroup(sprite, num_sprites); },
		.seq = [](NewGRFSpriteLayout *dts, uint32_t index) noexcept { return &dts->seq[index]; },
		.sequence_storage = [](DrawTileSeqStruct *seq) noexcept { return OpenTTDSequenceStorage{&seq->image, &seq->origin.x, &seq->origin.y, &seq->origin.z, &seq->extent.x, &seq->extent.y, &seq->extent.z}; },
		.set_nfo_line = [](const SpriteGroup *group, uint32_t nfo_line) noexcept { const_cast<SpriteGroup *>(group)->nfo_line = nfo_line; },
		.tile_layout_sprite_group_new = []() noexcept -> const SpriteGroup * { assert(TileLayoutSpriteGroup::CanAllocateItem()); return new TileLayoutSpriteGroup(); },
	};
	return services;
}
