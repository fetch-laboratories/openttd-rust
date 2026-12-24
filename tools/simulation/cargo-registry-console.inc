#ifdef WITH_RUST
#include "session-fixture.hpp"
#endif
#include "vehicle-record-fixture.hpp"
/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/* Native loaders remain compiled unchanged so fixtures exercise their real publication phases. */
#include "newgrf.cpp"
#ifndef WITH_RUST
/* The reference's CargoReserveInfo, which the candidate runs in Rust. */
#include "newgrf/newgrf_act0_cargo.cpp"
#endif
#include "change-info-fixture.hpp"
#include "economy_func.h"
#include "newgrf_profiling.h"
#include "grf-file-fixture.hpp"

static void CargoRequire(bool good, int line) { if (!good) { fmt::print(stderr, "CARGO failure {}\n", line); std::abort(); } }
#define CARGO_REQUIRE(good) CargoRequire(good, __LINE__)
static void CargoSnapshot(std::string_view phase)
{
	fmt::print(stderr, "CARGO registry {} {} {}", phase, _cargo_mask, _standard_cargo_mask);
	for (uint8_t order : _sorted_cargo_types) fmt::print(stderr, " {}", order);
	for (const CargoSpec *cs : _sorted_cargo_specs) fmt::print(stderr, " s{}", cs->Index());
	for (const CargoSpec *cs : _sorted_standard_cargo_specs) fmt::print(stderr, " n{}", cs->Index());
	for (uint8_t effect = 0; effect < NUM_TPE; ++effect) for (const CargoSpec *cs : CargoSpec::town_production_cargoes[effect]) fmt::print(stderr, " t{}:{}", effect, cs->Index());
	fmt::print(stderr, "\n");
}
static void CargoFixtureFinalise()
{
#ifdef WITH_RUST
	openttd_rust_cargo_finalise();
#else
	FinaliseCargoArray();
#endif
}
static void CargoFixtureBuildInverse()
{
#ifdef WITH_RUST
	openttd_rust_cargo_build_inverse(_cur_gps.grffile);
#else
	BuildCargoTranslationMap();
#endif
}
struct CargoNullSpriteResult final : FixtureNativeSpriteGroup {
	ResolverResult Resolve(ResolverObject &) const override { return static_cast<const ResultSpriteGroup *>(nullptr); }
};
/** GetCustomCargoSprite over a cargo's group, whose callers are the windows. */
static void CargoSpriteFixture()
{
	CargoSpec *cs = CargoSpec::Get(GetCargoTypeByLabel(CT_COAL));
	CargoSpec saved = *cs;
	FixtureGRFFile file; file.grf_version = 8;
	cs->grffile = &file;
	FixtureStack<CallbackResultSpriteGroup> result(0x4001); cs->group = FixtureBase(&result);
	CARGO_REQUIRE(GetCustomCargoSprite(cs) == 0);
	cs->group = nullptr;
	CARGO_REQUIRE(GetCustomCargoSprite(cs) == 0);
	CargoNullSpriteResult null_sprite; cs->group = &null_sprite;
	CARGO_REQUIRE(GetCustomCargoSprite(cs) == 0);
	FixtureStack<ResultSpriteGroup> sprite(17, 0); cs->group = FixtureBase(&sprite);
	CARGO_REQUIRE(GetCustomCargoSprite(cs) == 0); sprite.num_sprites = 1;
	CARGO_REQUIRE(GetCustomCargoSprite(cs) == 17);
	*cs = saved;
}
static bool CargoRegistryScenario(std::span<std::string_view> args)
{
	if (args[1] != "cargo-registry") return false;
	auto *saved_file = _cur_gps.grffile;
	for (LandscapeType climate : {LandscapeType::Temperate, LandscapeType::Arctic, LandscapeType::Tropic, LandscapeType::Toyland}) {
		SetupCargoForClimate(climate);
		CargoFixtureFinalise(); InitializeSortedCargoSpecs();
		CargoSnapshot("climate");
		FixtureGRFFile file;
		_cur_gps.grffile = &file;
		for (uint8_t version : {6, 7, 8}) {
			file.grf_version = version;
			for (uint8_t cargo = 0; cargo < 64; ++cargo) for (bool usebit : {false, true}) fmt::print(stderr, "CARGO forward {} {} {} {}\n", version, cargo, usebit, GetCargoTranslation(cargo, &file, usebit));
			CargoFixtureBuildInverse();
			for (uint8_t cargo = 0; cargo < 64; ++cargo) fmt::print(stderr, "CARGO inverse {} {} {}\n", version, cargo, file.cargo_map[cargo]);
		}
		const CargoSpec original = *CargoSpec::Get(0);
		*CargoSpec::Get(20) = original;
		BuildCargoLabelMap(); CARGO_REQUIRE(GetCargoTypeByLabel(original.label) == 0);
		CargoSpec::Get(0)->bitnum = INVALID_CARGO_BITNUM;
		BuildCargoLabelMap(); CARGO_REQUIRE(GetCargoTypeByLabel(original.label) == 20 && IsDefaultCargo(20));
		CargoSpec::Get(21)->bitnum = 20; CargoSpec::Get(21)->label = CargoLabel{};
		CargoSpec::Get(22)->bitnum = 21; CargoSpec::Get(22)->label = CT_INVALID;
		BuildCargoLabelMap(); CARGO_REQUIRE(GetCargoTypeByLabel(CargoLabel{}) == INVALID_CARGO && GetCargoTypeByLabel(CT_INVALID) == INVALID_CARGO);
		/* Use the real Action0 handler, including rebuilding before fallback installation. */
		std::array<uint8_t, 4> label{'T', 'E', 'S', 'T'};
		CARGO_REQUIRE(ChangeInfoFixture<GSF_CARGOES>(GLS_RESERVE, 23, 24, 0x17, label).result == CIR_SUCCESS);
		CARGO_REQUIRE(file.cargo_list_is_fallback && file.cargo_list.size() >= 24 && file.cargo_list[23] == CargoLabel{0x54455354});
		std::array<uint8_t, 1> bitnum{22};
		CARGO_REQUIRE(ChangeInfoFixture<GSF_CARGOES>(GLS_RESERVE, 23, 24, 0x08, bitnum).result == CIR_SUCCESS);
		CARGO_REQUIRE(GetCargoTypeByLabel(CargoLabel{0x54455354}) == 23 && HasBit(_cargo_mask, 23));
		for (uint8_t version : {6, 7, 8}) {
			file.grf_version = version;
			CARGO_REQUIRE(GetCargoTranslation(23, &file, false) == 23 && GetCargoTranslation(23, &file, true) == 23);
		}
		std::array<uint8_t, 1> disabled{INVALID_CARGO_BITNUM};
		ChangeInfoFixture<GSF_CARGOES>(GLS_RESERVE, 23, 24, 0x08, disabled);
		CARGO_REQUIRE(!HasBit(_cargo_mask, 23) && GetCargoTypeByLabel(CargoLabel{0x54455354}) == INVALID_CARGO && CargoSpec::Get(23)->grffile == &file);
		ChangeInfoFixture<GSF_CARGOES>(GLS_RESERVE, 23, 24, 0x08, bitnum);
		CARGO_REQUIRE(HasBit(_cargo_mask, 23) && GetCargoTranslation(23, &file) == 23);
		std::array<uint8_t, 5> partial{'P', 'A', 'R', 'T', 0};
		const bool truncated = ChangeInfoFixture<GSF_CARGOES>(GLS_RESERVE, 25, 27, 0x17, partial).bounds;
		CARGO_REQUIRE(truncated && CargoSpec::Get(25)->label == CargoLabel{0x50415254} && CargoSpec::Get(26)->label == CargoLabel{} && file.cargo_list[25] == CargoLabel{0x50415254});
		std::array<uint8_t, 4> wide{'W', 'I', 'D', 'E'};
		ChangeInfoFixture<GSF_CARGOES>(GLS_RESERVE, 40, 41, 0x17, wide);
		CARGO_REQUIRE(file.cargo_list.size() == 41 && file.cargo_list[40] == CargoLabel{0x57494445});
		FixtureAssign(file.cargo_list, std::vector<CargoLabel>(300, CT_INVALID)); file.cargo_list[257] = original.label; file.cargo_list[258] = original.label;
		file.cargo_list_is_fallback = false; file.grf_version = 8;
		CargoFixtureBuildInverse(); CARGO_REQUIRE(file.cargo_map[20] == 1);
		CARGO_REQUIRE(GetCargoTranslation(1, &file) == INVALID_CARGO);
		FixtureAssign(file.cargo_list, {original.label, original.label});
		for (uint8_t version : {6, 7, 8}) {
			file.grf_version = version;
			CargoFixtureBuildInverse();
			CARGO_REQUIRE(file.cargo_map[20] == 0 && GetCargoTranslation(1, &file, true) == 20 && GetCargoTranslation(1, &file, false) == (version < 7 ? 1 : 20));
		}
		/* Same names and bitnums retain the native unstable sorter and its ties. */
		*CargoSpec::Get(24) = original; CargoSpec::Get(24)->classes.Set(CargoClass::Special);
		CargoSpec::Get(24)->town_production_effect = TPE_MAIL;
		CargoSpec::Get(20)->town_production_effect = INVALID_TPE;
		CargoFixtureFinalise(); InitializeSortedCargoSpecs();
		CARGO_REQUIRE(CargoSpec::Get(20)->town_production_effect == TPE_PASSENGERS && CargoSpec::Get(0)->name == STR_NEWGRF_INVALID_CARGO && CargoSpec::Get(25)->town_production_effect == TPE_NONE);
		CargoSnapshot("changed");
		auto old_order = _sorted_cargo_types[20];
		CargoSpec::Get(20)->bitnum = INVALID_CARGO_BITNUM;
		BuildCargoLabelMap(); InitializeSortedCargoSpecs();
		CARGO_REQUIRE(_sorted_cargo_types[20] == old_order);
		CARGO_REQUIRE(CargoSpec::town_production_cargoes[TPE_MAIL].back()->Index() == 24);
		CargoSnapshot("disabled");
	}
	_cur_gps.grffile = saved_file;
	ReloadNewGRFData(); CargoSnapshot("reloaded");
	CargoSpriteFixture();
	fmt::print(stderr, "CARGO registry-controls true\n");
	return true;
}
#undef CARGO_REQUIRE
