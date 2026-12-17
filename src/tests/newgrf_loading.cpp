/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file newgrf_loading.cpp Canonical loading aliases across serialized game threads. */
#include "../stdafx.h"
#include "../3rdparty/catch2/catch.hpp"
#include "../newgrf/newgrf_internal.h"
#include "../rust/newgrf_text_table.h"
#include "../rust/newgrf_act2_table.h"
#include "../rust/newgrf_loading_table.h"
#include "../rust/newgrf_loading_ffi.h"
#include "../core/backup_type.hpp"
#include "../newgrf.h"
#include "../newgrf_badge.h"
#include "../newgrf_object.h"
#include "abi_layout.hpp"
#include <thread>

TEST_CASE("Rust NewGRF loading - native ABI")
{
	ABI_LAYOUT_CHECK;
#include "abi-layout-grf_loading.inc"
#include "abi-layout-act2.inc"
}

TEST_CASE("Rust NewGRF loading - canonical aliases cross serialized threads")
{
	auto *state = openttd_rust_grf_execution();
	auto saved = *state;
	bool aliases = false;
	std::thread writer([&] {
		GrfProcessingState view;
		aliases = &view.stage == &state->stage && &view.spriteid == &state->spriteid && &view.file == &state->file && &view.grffile == &state->grffile && &view.grfconfig == &state->grfconfig && &view.nfo_line == &state->nfo_line && &view.skip_sprites == &state->skip_sprites && &view.spritegroups == &state->spritegroups;
		view.stage = GLS_RESERVE;
		view.nfo_line = 41;
		view.skip_sprites = -1;
		view.AddSpriteSets(GSF_SOUNDFX, 100, UINT32_MAX - 1, 2, 3);
	});
	writer.join();
	bool observed = false;
	std::thread reader([&] {
		GrfProcessingState view;
		observed = view.stage == GLS_RESERVE && view.nfo_line == 41 && view.skip_sprites == -1 && view.HasValidSpriteSets(GSF_SOUNDFX) && view.IsValidSpriteSet(GSF_SOUNDFX, UINT32_MAX) && view.GetSprite(GSF_SOUNDFX, UINT32_MAX) == 103 && view.GetNumEnts(GSF_SOUNDFX, UINT32_MAX) == 3;
	});
	reader.join();
	*state = saved;
	CHECK(aliases);
	CHECK(observed);
}

TEST_CASE("Rust NewGRF loading - an empty badge list replaces a nonempty one", "[newgrf][badges]")
{
	const BadgeID id = GetOrCreateBadge("test/empty-badge-list").index;
	Backup features(GetBadge(id)->features);
	static GRFFile file;
	file.grfid = 0x42474C45;
	file.badge_list = {id};
	AutoRestoreBackup current(_cur_gps.grffile, &file);
	auto change = [](int prop, std::initializer_list<uint8_t> bytes) {
		const std::vector<uint8_t> data(bytes);
		ChangeInfoResult result{};
		size_t left = SIZE_MAX;
		CHECK(openttd_rust_grf_change_info_activation(&GetRustGrfLoadingServices(), GSF_OBJECTS, 0, 1, prop, data.data(), data.size(), &result, &left) != 0);
		CHECK(result == CIR_SUCCESS);
		CHECK(left == 0);
	};
	change(0x08, {'T', 'E', 'S', 'T'});
	REQUIRE(file.objectspec.size() == 1);
	REQUIRE(file.objectspec[0] != nullptr);
	change(0x19, {1, 0, 0, 0});
	CHECK(file.objectspec[0]->badges == std::vector<BadgeID>{id});
	change(0x19, {0, 0});
	CHECK(file.objectspec[0]->badges.empty());
	file.objectspec.clear();
	features.Restore();
}
