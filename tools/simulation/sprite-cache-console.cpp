/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file sprite-cache-console.cpp What both games decode, cache and evict of the same sprites, and their palettes. */
#include "stdafx.h"
#include "console_internal.h"
#ifdef WITH_RUST
#include "blitter/base.hpp"
#else
#include "blitter/factory.hpp"
#endif
#include "core/backup_type.hpp"
#include "gfx_func.h"
#include "grf-config-fixture.hpp"
#include "newgrf.h"
#include "palette_func.h"
#include "settings_type.h"
#include "spritecache.h"
#include "strings_func.h"
#include "table/sprites.h"
#include "zoom_func.h"

/** FNV-1a over what a sprite consists of. */
struct Digest {
	uint64_t value = 0xCBF29CE484222325;

	void Byte(uint8_t byte) { this->value = (this->value ^ byte) * 0x100000001B3; }
	void Number(uint32_t number) { for (int i = 0; i < 4; i++) this->Byte(GB(number, i * 8, 8)); }
	void Bytes(const uint8_t *bytes, size_t size) { for (size_t i = 0; i < size; i++) this->Byte(bytes[i]); }
};

/** An encoder that digests what the loader hands over: the size, offsets, components and pixels of each zoom level. */
class DigestEncoder : public SpriteEncoder {
public:
	bool is_32bpp;
	uint alignment;
	Digest digest;

	DigestEncoder(bool is_32bpp, uint alignment) : is_32bpp(is_32bpp), alignment(alignment) {}

	bool Is32BppSupported() override { return this->is_32bpp; }
	uint GetSpriteAlignment() override { return this->alignment; }

	Sprite *Encode(SpriteType sprite_type, const SpriteLoader::SpriteCollection &sprite, SpriteAllocator &allocator) override
	{
		this->digest.Byte(to_underlying(sprite_type));
		for (ZoomLevel zoom = ZoomLevel::Begin; zoom != ZoomLevel::End; zoom++) {
			const SpriteLoader::Sprite &level = sprite[zoom];
			this->digest.Number(level.width);
			this->digest.Number(level.height);
			this->digest.Number(level.x_offs);
			this->digest.Number(level.y_offs);
			this->digest.Byte(level.colours.base());
			static_assert(sizeof(*level.data) == 5);
			this->digest.Bytes(&level.data->r, sizeof(*level.data) * level.width * level.height);
		}
		return allocator.Allocate<Sprite>(sizeof(Sprite));
	}
};

/** The digests of a sprite with each kind of encoder; the brief ones pair each value with one of the other. */
static std::string Decode(SpriteID id, SpriteType type, bool is_brief = false)
{
	std::string result;
	for (bool is_32bpp : {false, true}) {
		for (uint alignment : {0, 32}) {
			if (is_brief && is_32bpp != (alignment != 0)) continue;
			DigestEncoder encoder(is_32bpp, alignment);
			UniquePtrSpriteAllocator allocator;
			GetRawSprite(id, type, &allocator, &encoder);
			format_append(result, " {:016x}", encoder.digest.value);
		}
	}
	return result;
}

/** The digest of a sprite that is used as it is stored. */
static std::string Stored(SpriteID id, SpriteType type)
{
	Digest digest;
	if (type == SpriteType::Recolour) {
		digest.Bytes(GetNonSprite(id, type), 257);
	} else {
		const Sprite *sprite = GetSprite(id, type);
		digest.Bytes(reinterpret_cast<const uint8_t *>(sprite), sizeof(Sprite) + sprite->width * sprite->height);
	}
	return fmt::format(" {:016x}", digest.value);
}

/** Every sprite from a number on: where it is from, and its digests. */
static void Sprites(const char *phase, SpriteID begin)
{
	fmt::print(stderr, "SPRITES {} until {}\n", phase, GetMaxSpriteID());
	for (SpriteID id = begin; id < GetMaxSpriteID(); id++) {
		if (!SpriteExists(id)) continue;
		const SpriteType type = GetSpriteType(id);
		const SpriteFile *file = GetOriginFile(id);
		const bool is_decoded = type == SpriteType::Normal || type == SpriteType::Font;
		fmt::print(stderr, "SPRITES {} {} {} {} {}{}\n", phase, id, to_underlying(type), file == nullptr ? "-" : file->GetSimplifiedFilename(), GetSpriteLocalID(id), is_decoded ? Decode(id, type, begin == 0) : Stored(id, type));
	}
}

/** Load the files of a folder; the ones whose name starts with "win" have the Windows palette. */
static void LoadFiles(std::string_view folder)
{
	ClearGRFConfigList(_grfconfig);
	for (std::string_view name : {"dos-1", "dos-2", "win-1", "win-2"}) {
		auto config = FixtureMakeGRFConfig(fmt::format("{}/{}.grf", folder, name));
		const bool is_filled = FillGRFDetails(*config, false, NO_DIRECTORY);
		config->flags.Reset(GRFConfigFlag::InitOnly);
		config->palette = name.starts_with("win") ? GRFP_GRF_WINDOWS | GRFP_USE_WINDOWS : GRFP_GRF_DOS | GRFP_USE_DOS;
		fmt::print(stderr, "SPRITES file {} {}\n", name, is_filled);
		FixtureAppend(_grfconfig, std::move(config));
	}
	ReloadNewGRFData();
	for (size_t i = 0; i < _grfconfig.size(); i++) fmt::print(stderr, "SPRITES status {} {}\n", i, to_underlying(_grfconfig[i]->status));
	for (const auto &file : GetCachedSpriteFiles()) fmt::print(stderr, "SPRITES cached {}\n", file->GetSimplifiedFilename());
}

/** Requests of another type than the sprite has, and of a sprite that does not exist. */
static void WrongRequests()
{
	/* A number from the original's characters, and one after it. */
	static constexpr SpriteID GLYPH = SPR_ASCII_SPACE + 33;
	/* The type is read after the request, which can change it. */
	auto wrong = [](const char *name, SpriteID id, SpriteType type) {
		const std::string digests = Decode(id, type);
		fmt::print(stderr, "SPRITES wrong {}{} {}\n", name, digests, to_underlying(GetSpriteType(id)));
	};
	for (int i = 0; i < 2; i++) {
		wrong("recolour", PALETTE_TO_RED, SpriteType::Normal);
		fmt::print(stderr, "SPRITES wrong normal {}\n", Stored(SPR_IMG_QUERY, SpriteType::Recolour));
		wrong("missing", GetMaxSpriteID() + 5, SpriteType::Normal);
		wrong("font", PALETTE_TO_RED, SpriteType::Font);
		wrong("glyph", GLYPH, SpriteType::Font);
		wrong("glyph as normal", GLYPH, SpriteType::Normal);
	}
	/* Font sprites with another zoom level as the most detailed one. */
	AutoRestoreBackup zoom(_font_zoom, ZoomLevel::Normal);
	for (SpriteID id = SPR_ASCII_SPACE; id < SPR_ASCII_SPACE + 224; id++) fmt::print(stderr, "SPRITES font {}{}\n", id, Decode(id, SpriteType::Font));
}

static void SelectBlitter(std::string_view name)
{
#ifdef WITH_RUST
	if (openttd_rust_blitter_select({reinterpret_cast<const uint8_t *>(name.data()), name.size()}) == OpenTTDBlitterKind::Invalid) std::abort();
#else
	if (BlitterFactory::SelectBlitter(name) == nullptr) std::abort();
#endif
}

/** The palette after each of many steps of its animation, the contrasts and the colour gradients. */
static void Palettes()
{
	AutoRestoreBackup landscape(_settings_game.game_creation.landscape, _settings_game.game_creation.landscape);
	/* One for each Blitter::PaletteAnimation. */
	for (std::string_view blitter : {"32bpp-optimized", "8bpp-optimized", "32bpp-anim"}) {
		SelectBlitter(blitter);
		for (LandscapeType type : {LandscapeType::Temperate, LandscapeType::Toyland}) {
			_settings_game.game_creation.landscape = type;
			for (int i = 0; i < 512; i++) {
				GfxInitPalettes();
				Digest digest;
				for (const Colour &colour : _cur_palette.palette) digest.Number(colour.data);
				fmt::print(stderr, "SPRITES palette {} {} {} {:016x} {} {}\n", blitter, to_underlying(type), i, digest.value, _cur_palette.first_dirty, _cur_palette.count_dirty);
			}
		}
	}
	for (uint8_t threshold : {0, 73, 128}) {
		std::string contrasts;
		for (uint i = 0; i < 256; i++) format_append(contrasts, " {}", to_underlying(GetContrastColour(PixelColour(i), threshold)));
		fmt::print(stderr, "SPRITES contrast {}{}\n", threshold, contrasts);
	}
	for (Colours colour = COLOUR_BEGIN; colour != COLOUR_END; colour++) {
		std::string gradient;
		for (ColourShade shade = SHADE_BEGIN; shade != SHADE_END; shade++) format_append(gradient, " {}", GetColourGradient(colour, shade).p);
		fmt::print(stderr, "SPRITES gradient {}{}\n", to_underlying(colour), gradient);
	}
}

/** Load every sprite into a cache that is too small for them, so that the next game loop evicts. */
static void Fill()
{
	/* The null driver has no screen that this blitter could draw to, so leave it nothing to draw. */
	_screen.width = _screen.height = 0;
	ScreenSizeChanged();
	_sprite_cache_size = 1;
	SelectBlitter("32bpp-optimized");
	GfxClearSpriteCache();
	for (SpriteID id = 0; id < GetMaxSpriteID(); id++) {
		const SpriteType type = GetSpriteType(id);
		if (SpriteExists(id) && type != SpriteType::Invalid) GetRawSprite(id, type);
	}
}

static bool SpriteCacheScenario(std::span<std::string_view> args)
{
	if (args.size() != 2) return false;
	LoadFiles(args[1]);
	Sprites("base", 0);
	{
		AutoRestoreBackup zoom_min(_settings_client.gui.sprite_zoom_min, _settings_client.gui.sprite_zoom_min);
		for (ZoomLevel zoom : {ZoomLevel::In4x, ZoomLevel::In2x, ZoomLevel::Normal}) {
			_settings_client.gui.sprite_zoom_min = zoom;
			Sprites(fmt::format("zoom-{}", to_underlying(zoom)).c_str(), SPR_NEWGRFS_BASE);
		}
	}
	WrongRequests();
	Palettes();
	Fill();
	fmt::print(stderr, "SPRITES complete\n");
	return true;
}

extern "C" void __real__Z22IConsoleStdLibRegisterv();
extern "C" void __wrap__Z22IConsoleStdLibRegisterv()
{
	__real__Z22IConsoleStdLibRegisterv();
	IConsole::CmdRegister("sprite_cache_scenario", SpriteCacheScenario);
}
