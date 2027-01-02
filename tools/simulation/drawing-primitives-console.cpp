/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file drawing-primitives-console.cpp What both games draw with the functions of gfx_func.h, pixel by pixel, and which areas they repaint. */
#include "stdafx.h"
#include "console_internal.h"
#ifdef WITH_RUST
#include "blitter/base.hpp"
#else
#include "blitter/factory.hpp"
#endif
#include "core/backup_type.hpp"
#include "core/utf8.hpp"
#include "fontcache.h"
#include "gfx_func.h"
#include "language.h"
#include "newgrf_debug.h"
#include "palette_func.h"
#include "settings_type.h"
#include "spritecache.h"
#include "string_func.h"
#include "strings_func.h"
#include "table/control_codes.h"
#include "table/sprites.h"
#include "table/strings.h"
#ifndef WITH_RUST
#include "video/null_v.h"
#endif
#include "viewport_type.h"
#include "window_func.h"
#include "window_gui.h"
#include "zoom_func.h"

#ifdef WITH_RUST
static void CursorTick() { openttd_rust_cursor_tick(); }
static void DrawMouseCursor() { openttd_rust_draw_mouse_cursor(); }
static bool SelectBlitter(std::string_view name) { return openttd_rust_blitter_select({reinterpret_cast<const uint8_t *>(name.data()), name.size()}) != OpenTTDBlitterKind::Invalid; }
static bool UpdateCursorPosition(int x, int y) { return openttd_rust_update_cursor_position(x, y) != 0; }
#else
extern uint _dirty_block_colour;
static bool SelectBlitter(std::string_view name) { return BlitterFactory::SelectBlitter(name) != nullptr; }
static bool UpdateCursorPosition(int x, int y) { return _cursor.UpdateCursorPosition(x, y); }
#endif

/** The null video driver, which also notes what it is asked to show. It is selected with "-v drawing". */
#ifdef WITH_RUST
extern "C" void openttd_test_register_drawing_driver(
	void (*make_dirty)(int32_t, int32_t, int32_t, int32_t) noexcept,
	uint8_t (*use_system_cursor)() noexcept,
	void (*destroyed)() noexcept
);

struct NotingDriver {
	static inline std::string notes; ///< The calls since the step began.
	static inline bool has_system_cursor = false; ///< Whether the driver draws the mouse cursor by itself.
};

[[maybe_unused]] static const bool _noting_driver_registered = (
	openttd_test_register_drawing_driver(
		[](int32_t left, int32_t top, int32_t width, int32_t height) noexcept {
			format_append(NotingDriver::notes, " show {},{} {}x{}", left, top, width, height);
		},
		[]() noexcept -> uint8_t { return NotingDriver::has_system_cursor; },
		[]() noexcept { fmt::print(stderr, "DRAW destroyed\n"); }
	),
	true
);
#else
class NotingDriver : public VideoDriver_Null {
public:
	static inline std::string notes; ///< The calls since the step began.
	static inline bool has_system_cursor = false; ///< Whether the driver draws the mouse cursor by itself.

	void MakeDirty(int left, int top, int width, int height) override { format_append(notes, " show {},{} {}x{}", left, top, width, height); }
	bool UseSystemCursor() override { return has_system_cursor; }
	std::string_view GetName() const override { return "drawing"; }
	/** The end of the process destroys the active driver (driver.cpp). */
	~NotingDriver() override { fmt::print(stderr, "DRAW destroyed\n"); }
};

class NotingDriverFactory : public DriverFactoryBase {
public:
	NotingDriverFactory() : DriverFactoryBase(Driver::DT_VIDEO, 0, "drawing", "Null Video Driver that notes its calls") {}
	std::unique_ptr<Driver> CreateInstance() const override { return std::make_unique<NotingDriver>(); }
};
static NotingDriverFactory _noting_driver_factory;
#endif

#ifdef WITH_RUST
static Blitter *Blit()
{
	static std::optional<Blitter> blitter;
	blitter.emplace(openttd_rust_blitter_current());
	return &*blitter;
}
#else
static Blitter *Blit() { return BlitterFactory::GetCurrentBlitter(); }
#endif
static size_t PixelSize() { return Blit()->GetScreenDepth() / 8; }

/** FNV-1a, by words of eight bytes; the high half of each product goes back into the low one. */
static uint64_t Digest(std::span<const uint8_t> bytes)
{
	uint64_t value = 0xCBF29CE484222325;
	for (size_t i = 0; i < bytes.size(); i += sizeof(uint64_t)) {
		uint64_t word = 0;
		std::copy_n(&bytes[i], std::min(sizeof(word), bytes.size() - i), reinterpret_cast<uint8_t *>(&word));
		value = (value ^ word) * 0x100000001B3;
		value ^= value >> 32;
	}
	return value;
}

/* The screen of the scenario: a part of a larger buffer, so that a write beyond any of its edges shows. */

static constexpr int MARGIN = 8;
static std::vector<uint8_t> _buffer;     ///< The screen and its margins.
static std::vector<uint8_t> _before;     ///< The buffer when the step began.
static std::vector<uint8_t> _pristine;   ///< The buffer with nothing but the pattern.
static std::vector<uint8_t> _background; ///< The pattern, in the blitter's own form.

/** Give the game a screen of another size, with a pattern on it that has each colour but 0. */
static void SetScreen(int width, int height)
{
	const int pitch = width + 2 * MARGIN;
	_buffer.assign(PixelSize() * pitch * (height + 2 * MARGIN), 0x5A);
	_screen.width = width;
	_screen.height = height;
	_screen.pitch = pitch;
	_screen.dst_ptr = _buffer.data() + PixelSize() * (MARGIN * pitch + MARGIN);
	Blit()->PostResize();
	for (int y = 0; y < height; y++) {
		for (int x = 0; x < width; x++) Blit()->SetPixel(_screen.dst_ptr, x, y, PixelColour(static_cast<uint8_t>((x * 7 + y * 13 + x * y / 5) % 255 + 1)));
	}
	_pristine = _buffer;
	_background.resize(Blit()->BufferSize(width, height));
	Blit()->CopyToBuffer(_screen.dst_ptr, _background.data(), width, height);
}

static void ResetScreen()
{
	std::ranges::copy(_pristine, _buffer.begin());
	Blit()->CopyFromBuffer(_screen.dst_ptr, _background.data(), _screen.width, _screen.height);
}

/** The digest of the buffer after the animated colours changed, which shows what a blitter remembers of them. */
static uint64_t AnimatedDigest()
{
	Palette palette = _cur_palette;
	palette.first_dirty = PALETTE_ANIM_START;
	palette.count_dirty = PALETTE_ANIM_SIZE;
	const Palette normal = palette;
	for (int i = 0; i < PALETTE_ANIM_SIZE; i++) palette.palette[PALETTE_ANIM_START + i] = Colour(i * 9, 255 - i * 9, i);
	const std::string notes = NotingDriver::notes;
	Blit()->PaletteAnimate(palette);
	const uint64_t digest = Digest(_buffer);
	Blit()->PaletteAnimate(normal);
	NotingDriver::notes = notes;
	return digest;
}

/** What a step must do to the pixels in the original, so that none of them is blind. */
enum class Expect : uint8_t {
	Drawn,   ///< Some change.
	Nothing, ///< None changes.
	Any,     ///< At least one step of the group changes some.
};

static std::map<std::string, bool> _groups; ///< Whether any step of a group drew, for the steps that need not.

static void Blind(std::string_view what) { fmt::print(stderr, "DRAW BLIND {}\n", what); }

/** The part of a name before the last slash. */
static std::string GroupOf(const std::string &name) { return name.substr(0, name.rfind('/')); }

/** Run a function on what is on the screen, and print what it changed. */
template <typename F>
static void Continue(const std::string &name, Expect expect, F draw)
{
	_before = _buffer;
	NotingDriver::notes.clear();
	draw();
	const size_t size = PixelSize();
	size_t changed = 0;
	size_t outside = 0;
	const size_t row = _screen.pitch;
	for (size_t i = 0; i < _buffer.size() / size; i++) {
		if (i % row == 0 && std::equal(&_buffer[i * size], &_buffer[i * size] + row * size, &_before[i * size])) {
			i += row - 1;
			continue;
		}
		if (std::equal(&_buffer[i * size], &_buffer[i * size] + size, &_before[i * size])) continue;
		changed++;
		const int x = static_cast<int>(i % _screen.pitch) - MARGIN;
		const int y = static_cast<int>(i / _screen.pitch) - MARGIN;
		if (!IsInsideMM(x, 0, _screen.width) || !IsInsideMM(y, 0, _screen.height)) outside++;
	}
	std::string line = fmt::format("DRAW {} {} {:016x}", name, changed, Digest(_buffer));
	if (_screen.dst_ptr != nullptr && Blit()->UsePaletteAnimation() == Blitter::PaletteAnimation::Blitter) format_append(line, " {:016x}", AnimatedDigest());
	if (outside != 0) format_append(line, " outside {}", outside);
	fmt::print(stderr, "{}{}\n", line, NotingDriver::notes);
	if (expect == Expect::Any) {
		_groups[GroupOf(name)] |= changed != 0;
	} else if ((changed != 0) != (expect == Expect::Drawn)) {
		Blind(name);
	}
}

/** Run a function on the pattern, and print what it changed. */
template <typename F>
static void Step(const std::string &name, Expect expect, F draw)
{
	ResetScreen();
	Continue(name, expect, draw);
}

/** An area to draw into: its place on the screen, and the coordinates that its corner has. */
struct Part {
	std::string_view name;
	int x, y;
	int left, top, width, height;

	int Right() const { return this->left + this->width - 1; }
	int Bottom() const { return this->top + this->height - 1; }

	DrawPixelInfo Dpi(ZoomLevel zoom = ZoomLevel::Min) const
	{
		DrawPixelInfo dpi{};
		dpi.dst_ptr = Blit()->MoveTo(_screen.dst_ptr, this->x, this->y);
		dpi.left = ScaleByZoom(this->left, zoom);
		dpi.top = ScaleByZoom(this->top, zoom);
		dpi.width = ScaleByZoom(this->width, zoom);
		dpi.height = ScaleByZoom(this->height, zoom);
		dpi.pitch = _screen.pitch;
		dpi.zoom = zoom;
		return dpi;
	}
};

static constexpr int WIDTH = 160;
static constexpr int HEIGHT = 96;
static constexpr Part PARTS[] = {
	{"screen", 0, 0, 0, 0, WIDTH, HEIGHT},
	{"part", 45, 21, -9, 13, 70, 50},
};

using Fill = std::variant<PixelColour, PaletteID>;

/** A mode of filling, and what it fills with. */
struct FillCase {
	std::string_view name;
	FillRectMode mode;
	Fill colour;
	bool only_8bpp = false; ///< The other blitters know two recolour sprites alone, and only complain about this one.
};

static const FillCase FILLS[] = {
	{"opaque", FILLRECT_OPAQUE, PixelColour{0}},
	{"animated", FILLRECT_OPAQUE, PixelColour{PALETTE_ANIM_START + 3}},
	{"checker", FILLRECT_CHECKER, PixelColour{0}},
	{"transparent", FILLRECT_RECOLOUR, PALETTE_TO_TRANSPARENT},
	/* Bits above the number of the sprite. */
	{"newspaper", FILLRECT_RECOLOUR, PALETTE_NEWSPAPER | 1U << PALETTE_MODIFIER_COLOUR},
	{"crash", FILLRECT_RECOLOUR, PALETTE_CRASH, true},
	{"unlisted", static_cast<FillRectMode>(7), PixelColour{0}},
};

template <typename F>
static void ForEachFill(F function)
{
	for (const Part &part : PARTS) {
		DrawPixelInfo dpi = part.Dpi();
		AutoRestoreBackup backup(_cur_dpi, &dpi);
		for (const FillCase &fill : FILLS) {
			if (fill.only_8bpp && PixelSize() != 1) continue;
			function(part, fill);
		}
	}
}

static void Rectangles()
{
	ForEachFill([](const Part &part, const FillCase &fill) {
		const int l = part.left, t = part.top, r = part.Right(), b = part.Bottom();
		auto step = [&](std::string_view name, Expect expect, const Rect &rect) {
			Step(fmt::format("rect/{}/{}/{}", part.name, fill.name, name), expect, [&]() { GfxFillRect(rect, fill.colour, fill.mode); });
		};
		step("even", Expect::Drawn, {l + 10, t + 8, l + 40, t + 30});
		step("odd-x", Expect::Drawn, {l + 11, t + 8, l + 40, t + 30});
		step("odd-y", Expect::Drawn, {l + 10, t + 9, l + 40, t + 30});
		step("odd-both", Expect::Drawn, {l + 11, t + 9, l + 41, t + 31});
		step("row", Expect::Drawn, {l + 3, t + 5, l + 30, t + 5});
		step("column", Expect::Drawn, {l + 3, t + 5, l + 3, t + 30});
		step("over-left", Expect::Drawn, {l - 5, t + 8, l + 12, t + 20});
		step("over-left-odd", Expect::Drawn, {l - 6, t + 8, l + 12, t + 20});
		step("over-top", Expect::Drawn, {l + 8, t - 5, l + 20, t + 12});
		step("over-top-odd", Expect::Drawn, {l + 8, t - 6, l + 20, t + 12});
		step("over-right", Expect::Drawn, {r - 6, t + 8, r + 9, t + 20});
		step("over-bottom", Expect::Drawn, {l + 8, b - 6, l + 20, b + 9});
		step("over-left-top", Expect::Drawn, {l - 4, t - 3, l + 9, t + 7});
		step("over-right-top", Expect::Drawn, {r - 9, t - 3, r + 4, t + 7});
		step("over-left-bottom", Expect::Drawn, {l - 4, b - 9, l + 9, b + 7});
		step("over-right-bottom", Expect::Drawn, {r - 9, b - 9, r + 4, b + 7});
		step("over-all", Expect::Drawn, {l - 20, t - 21, r + 20, b + 20});
		step("far-over-all", Expect::Drawn, {-1000000000, -1000000000, 1000000000, 1000000000});
		step("exact", Expect::Drawn, {l, t, r, b});
		step("left-column", Expect::Drawn, {l - 10, t + 2, l, t + 20});
		step("top-row", Expect::Drawn, {l + 2, t - 10, l + 20, t});
		step("right-column", Expect::Drawn, {r, t + 2, r + 10, t + 20});
		step("bottom-row", Expect::Drawn, {l + 2, b, l + 20, b + 10});
		step("left-of-it", Expect::Nothing, {l - 10, t + 2, l - 1, t + 20});
		step("above-it", Expect::Nothing, {l + 2, t - 10, l + 20, t - 1});
		step("right-of-it", Expect::Nothing, {r + 1, t + 2, r + 10, t + 20});
		step("below-it", Expect::Nothing, {l + 2, b + 1, l + 20, b + 10});
		step("no-width", Expect::Nothing, {l + 20, t + 2, l + 19, t + 20});
		step("no-height", Expect::Nothing, {l + 2, t + 20, l + 20, t + 19});
	});
	DrawPixelInfo dpi = PARTS[0].Dpi(ZoomLevel::Normal);
	AutoRestoreBackup backup(_cur_dpi, &dpi);
	Step("rect/zoomed", Expect::Nothing, []() { GfxFillRect(10, 10, 50, 50, PixelColour{0}); });
}

static void Polygons()
{
	/* Coordinates within the part. */
	struct Shape {
		std::string_view name;
		Expect expect;
		std::vector<Point> points;
	};
	static const Shape SHAPES[] = {
		{"triangle", Expect::Drawn, {{10, 5}, {45, 20}, {20, 40}}},
		{"triangle-reversed", Expect::Drawn, {{20, 40}, {45, 20}, {10, 5}}},
		{"rectangle", Expect::Drawn, {{10, 10}, {30, 10}, {30, 25}, {10, 25}}},
		{"rectangle-odd", Expect::Drawn, {{11, 10}, {31, 10}, {31, 25}, {11, 25}}},
		{"diamond", Expect::Drawn, {{30, 3}, {55, 20}, {30, 37}, {5, 20}}},
		{"star", Expect::Drawn, {{30, 2}, {42, 42}, {6, 16}, {54, 16}, {18, 42}}},
		{"bow-tie", Expect::Drawn, {{5, 5}, {50, 35}, {50, 5}, {5, 35}}},
		{"notched", Expect::Drawn, {{5, 5}, {20, 5}, {20, 15}, {35, 15}, {35, 5}, {50, 5}, {50, 35}, {5, 35}}},
		{"spiral", Expect::Drawn, {{4, 4}, {50, 4}, {50, 40}, {12, 40}, {12, 12}, {40, 12}, {40, 30}, {20, 30}, {20, 34}, {44, 34}, {44, 8}, {4, 8}}},
		{"repeated-points", Expect::Drawn, {{10, 5}, {10, 5}, {45, 20}, {45, 20}, {20, 40}, {10, 5}}},
		{"flat-slopes", Expect::Drawn, {{2, 10}, {60, 12}, {58, 17}, {3, 14}}},
		{"over-left", Expect::Drawn, {{-20, 20}, {15, 5}, {15, 35}}},
		{"over-top", Expect::Drawn, {{30, -20}, {50, 15}, {10, 15}}},
		{"over-right", Expect::Drawn, {{300, 20}, {40, 5}, {40, 35}}},
		{"over-bottom", Expect::Drawn, {{30, 200}, {50, 25}, {10, 25}}},
		{"over-all", Expect::Drawn, {{30, -300}, {500, 30}, {30, 300}, {-500, 30}}},
		{"over-all-with-hole", Expect::Drawn, {{-50, -50}, {500, -50}, {500, 300}, {-50, 300}, {-50, 20}, {20, 20}, {20, 40}, {50, 40}, {50, 10}, {-50, 10}}},
		{"left-of-it", Expect::Nothing, {{-40, 5}, {-1, 20}, {-30, 40}}},
		{"above-it", Expect::Nothing, {{10, -30}, {45, -20}, {20, 0}}},
		{"right-of-it", Expect::Nothing, {{400, 5}, {450, 20}, {420, 40}}},
		{"below-it", Expect::Nothing, {{10, 300}, {45, 320}, {20, 340}}},
		{"no-points", Expect::Nothing, {}},
		{"point", Expect::Nothing, {{10, 10}}},
		{"two-points", Expect::Nothing, {{10, 10}, {30, 40}}},
		{"horizontal", Expect::Nothing, {{10, 10}, {30, 10}, {50, 10}}},
		{"back-and-forth", Expect::Nothing, {{10, 10}, {30, 40}, {10, 10}}},
	};
	ForEachFill([](const Part &part, const FillCase &fill) {
		for (const Shape &shape : SHAPES) {
			std::vector<Point> points = shape.points;
			for (Point &point : points) point = {point.x + part.left, point.y + part.top};
			Step(fmt::format("polygon/{}/{}/{}", part.name, fill.name, shape.name), shape.expect, [&]() { GfxFillPolygon(points, fill.colour, fill.mode); });
		}
	});
	DrawPixelInfo dpi = PARTS[0].Dpi(ZoomLevel::Normal);
	AutoRestoreBackup backup(_cur_dpi, &dpi);
	Step("polygon/zoomed", Expect::Nothing, []() { GfxFillPolygon(SHAPES[0].points, PixelColour{0}); });
}

/** A line, and the least width at which some of it is on the area. */
struct LineCase {
	std::string_view name;
	int x, y, x2, y2;
	int visible_from = 1;
};

static void Lines()
{
	static constexpr int NEVER = 99;
	for (const Part &part : PARTS) {
		DrawPixelInfo dpi = part.Dpi();
		AutoRestoreBackup backup(_cur_dpi, &dpi);
		const int l = part.left, t = part.top, r = part.Right(), b = part.Bottom();
		const LineCase lines[] = {
			{"point", l + 20, t + 20, l + 20, t + 20},
			{"point-at-corner", r, b, r, b},
			{"point-outside", r + 1, b + 1, r + 1, b + 1, NEVER},
			{"to-right", l + 5, t + 10, l + 50, t + 10},
			{"to-left", l + 50, t + 10, l + 5, t + 10},
			{"down", l + 30, t + 5, l + 30, t + 40},
			{"up", l + 30, t + 40, l + 30, t + 5},
			{"flat-down", l + 5, t + 10, l + 60, t + 23},
			{"flat-up", l + 5, t + 23, l + 60, t + 10},
			{"flat-down-left", l + 60, t + 10, l + 5, t + 23},
			{"flat-up-left", l + 60, t + 23, l + 5, t + 10},
			{"steep-down", l + 20, t + 4, l + 31, t + 45},
			{"steep-up", l + 20, t + 45, l + 31, t + 4},
			{"steep-down-left", l + 31, t + 4, l + 20, t + 45},
			{"steep-up-left", l + 31, t + 45, l + 20, t + 4},
			{"diagonal", l + 5, t + 5, l + 35, t + 35},
			{"diagonal-left", l + 35, t + 5, l + 5, t + 35},
			{"over-left", l - 31, t + 5, l + 25, t + 21},
			{"over-top", l + 5, t - 31, l + 21, t + 25},
			{"over-right", r - 25, t + 5, r + 31, t + 21},
			{"over-bottom", l + 5, b - 25, l + 21, b + 31},
			{"over-both-sides", l - 13, t + 5, r + 17, t + 31},
			{"over-top-and-bottom", l + 25, t - 13, l + 5, b + 17},
			{"horizontal-over-both-sides", l - 13, t + 12, r + 17, t + 12},
			{"vertical-over-both-sides", l + 12, t - 13, l + 12, b + 17},
			{"left-edge", l, t - 5, l, b + 5},
			{"top-edge", l - 5, t, r + 5, t},
			{"right-edge", r, t - 5, r, b + 5},
			{"bottom-edge", l - 5, b, r + 5, b},
			{"just-left", l - 1, t - 5, l - 1, b + 5, 2},
			{"just-above", l - 5, t - 1, r + 5, t - 1, 2},
			{"just-right", r + 1, t - 5, r + 1, b + 5, 3},
			{"just-below", l - 5, b + 1, r + 5, b + 1, 3},
			{"left-of-it", l - 20, t + 5, l - 9, t + 40, NEVER},
			{"above-it", l + 5, t - 20, l + 40, t - 9, NEVER},
			{"right-of-it", r + 9, t + 5, r + 20, t + 40, NEVER},
			{"below-it", l + 5, b + 9, l + 40, b + 20, NEVER},
			{"cut-corner", l - 10, t + 14, l + 14, t - 10},
			{"cut-other-corner", r + 10, b - 14, r - 14, b + 10},
			{"miss-corner", l - 40, t + 20, l + 20, t - 40, NEVER},
			{"far-flat", l - 1000000, t - 199990, l + 1000000, t + 200010},
			{"far-flat-left", l + 1000000, t - 199990, l - 1000000, t + 200010},
			{"far-steep", l - 199980, t - 1000000, l + 200020, t + 1000000},
			{"far-diagonal", l - 700000, t - 700000, l + 700000, t + 700000},
			{"far-end", l + 10, t + 10, l + 900000, t + 300000},
			{"far-over-corner", l - 700000, t + 700004, l + 700004, t - 700000},
			{"far-miss-below", l - 1000000, b - 99900, l + 1000000, b + 100100, NEVER},
			{"far-miss-above", l - 1000000, t - 100100, l + 1000000, t + 99900, NEVER},
			{"far-almost-horizontal", l - 1000000, t + 9, l + 1000000, t + 10},
			{"far-almost-vertical", l + 9, t - 1000000, l + 10, t + 1000000},
		};
		for (int width = 1; width <= 5; width++) {
			for (int dash : {0, 1, 4}) {
				for (const LineCase &line : lines) {
					Step(fmt::format("line/{}/width-{}/dash-{}/{}", part.name, width, dash, line.name), width >= line.visible_from ? Expect::Drawn : Expect::Nothing,
						[&]() { GfxDrawLine(line.x, line.y, line.x2, line.y2, PixelColour{0}, width, dash); });
				}
				const Rect outlines[] = {
					{l + 5, t + 5, l + 45, t + 35}, {l - 5, t + 5, l + 25, t + 35}, {l + 5, t - 5, l + 45, t + 25}, {r - 25, t + 5, r + 5, t + 35}, {l + 5, b - 25, l + 45, b + 5},
					{l, t, r, b}, {l + 20, t + 20, l + 20, t + 20}, {l + 45, t + 35, l + 5, t + 5}, {l - 20, t - 20, r + 20, b + 20},
				};
				for (size_t i = 0; i < std::size(outlines); i++) {
					Step(fmt::format("outline/{}/width-{}/dash-{}/{}", part.name, width, dash, i), i + 1 == std::size(outlines) ? Expect::Nothing : Expect::Drawn,
						[&]() { DrawRectOutline(outlines[i], PixelColour{PALETTE_ANIM_START}, width, dash); });
				}
			}
		}
		Step(fmt::format("line/{}/defaults", part.name), Expect::Drawn, [&]() { GfxDrawLine(l + 5, t + 5, r - 5, b - 9, PixelColour{0}); });
		Step(fmt::format("outline/{}/defaults", part.name), Expect::Drawn, [&]() { DrawRectOutline({l + 5, t + 5, r - 5, b - 9}, PixelColour{0}); });
	}
}

/** Boxes, the only drawing that brings the coordinates of a line to a zoom level. */
static void Boxes()
{
	struct Box {
		std::string_view name;
		Expect expect;
		int x, y, dx1, dy1, dx2, dy2, dx3, dy3;
	};
	static constexpr Box BOXES[] = {
		{"inside", Expect::Drawn, 32, 28, -20, -10, 24, -12, 0, 15},
		{"upwards", Expect::Drawn, 32, 40, -20, -10, 24, -12, 0, -15},
		{"skewed", Expect::Drawn, 20, 10, 25, 3, 7, 20, -9, 11},
		{"flat", Expect::Drawn, 32, 28, -20, -10, 24, -12, 0, 0},
		{"no-size", Expect::Drawn, 32, 28, 0, 0, 0, 0, 0, 0},
		{"over-left", Expect::Drawn, 5, 28, -20, -10, 24, -12, 0, 15},
		{"over-top", Expect::Drawn, 32, 5, -20, -10, 24, -12, 0, 15},
		{"over-right", Expect::Drawn, 150, 28, -90, -10, 24, -12, 0, 15},
		{"over-bottom", Expect::Drawn, 32, 90, -20, -10, 24, -12, 0, -60},
		{"left-of-it", Expect::Nothing, -40, 28, -20, -10, 24, -12, 0, 15},
		{"above-it", Expect::Nothing, 32, -40, -20, -10, 24, -12, 0, 15},
		{"right-of-it", Expect::Nothing, 220, 28, -20, -10, 24, -12, 0, 15},
		{"below-it", Expect::Nothing, 32, 160, -20, -10, 24, -12, 0, 15},
	};
	for (const Part &part : PARTS) {
		for (ZoomLevel zoom = ZoomLevel::Begin; zoom != ZoomLevel::End; zoom++) {
			DrawPixelInfo dpi = part.Dpi(zoom);
			AutoRestoreBackup backup(_cur_dpi, &dpi);
			for (const Box &box : BOXES) {
				/* An offset that no zoom level but the first shows as whole pixels. */
				for (int odd : {0, 1}) {
					auto scaled = [&](int value) { return ScaleByZoom(value, zoom) + odd; };
					Step(fmt::format("box/{}/zoom-{}/{}-{}", part.name, to_underlying(zoom), box.name, odd), box.expect, [&]() {
						DrawBox(scaled(box.x + part.left), scaled(box.y + part.top), scaled(box.dx1), scaled(box.dy1), scaled(box.dx2), scaled(box.dy2), scaled(box.dx3), scaled(box.dy3));
					});
				}
			}
		}
	}
}

/** Sprites of the base set: a tile, a building, a train and a button. */
static constexpr SpriteID SPRITES[] = {SPR_FLAT_GRASS_TILE, 1424, 2905, SPR_IMG_QUERY};

/** A way to draw a sprite. */
struct SpriteMode {
	std::string_view name;
	uint32_t flags;
	PaletteID pal;
};

static constexpr SpriteMode MODES[] = {
	{"normal", 0, PAL_NONE},
	{"transparent", 1U << PALETTE_MODIFIER_TRANSPARENT, PALETTE_TO_TRANSPARENT},
	{"transparent-flagged", 1U << PALETTE_MODIFIER_TRANSPARENT, PALETTE_TO_TRANSPARENT | 1U << PALETTE_MODIFIER_COLOUR},
	{"transparent-remap", 1U << PALETTE_MODIFIER_TRANSPARENT, PALETTE_NEWSPAPER},
	{"crash", 0, PALETTE_CRASH},
	/* With another bit it is a palette as any other. */
	{"crash-flagged", 0, PALETTE_CRASH | 1U << PALETTE_MODIFIER_COLOUR},
	{"black", 0, PALETTE_ALL_BLACK},
	{"company", 0, PALETTE_TO_GREEN},
	{"newspaper", 1U << SPRITE_MODIFIER_OPAQUE, PALETTE_NEWSPAPER},
};

/** Where the first pixel of a sprite of some size comes to lie. */
struct Place {
	std::string_view name;
	Expect expect;
	int x, y;
};

static std::vector<Place> Places(const Part &part, int width, int height)
{
	const int l = part.left, t = part.top, r = part.Right(), b = part.Bottom();
	const int x = l + 6, y = t + 5;
	return {
		{"inside", Expect::Drawn, x, y},
		{"over-left", Expect::Drawn, l - width / 2, y},
		{"over-top", Expect::Drawn, x, t - height / 2},
		{"over-right", Expect::Drawn, r + 1 - (width + 1) / 2, y},
		{"over-bottom", Expect::Drawn, x, b + 1 - (height + 1) / 2},
		{"over-left-top", Expect::Any, l - width / 2, t - height / 2},
		{"over-right-bottom", Expect::Any, r + 1 - (width + 1) / 2, b + 1 - (height + 1) / 2},
		{"last-column", Expect::Any, l - width + 1, y},
		{"last-row", Expect::Any, x, t - height + 1},
		{"first-column", Expect::Any, r, y},
		{"first-row", Expect::Any, x, b},
		{"left-of-it", Expect::Nothing, l - width, y},
		{"above-it", Expect::Nothing, x, t - height},
		{"right-of-it", Expect::Nothing, r + 1, y},
		{"below-it", Expect::Nothing, x, b + 1},
	};
}

/** Draws sprites by the place of their first pixel, in a viewport or not. */
struct SpriteDrawer {
	bool in_viewport;
	ZoomLevel zoom;

	std::string_view Name() const { return this->in_viewport ? "viewport" : "window"; }
	/** The size in pixels of the units of a part of a sprite. */
	int Unit() const { return this->in_viewport ? ZOOM_BASE : 1; }

	/** @param odd Units of the viewport by which the place is off. */
	void Draw(SpriteID id, const SpriteMode &mode, int x, int y, const SubSprite *sub = nullptr, int odd = 0) const
	{
		const Sprite *sprite = GetSprite(id, SpriteType::Normal);
		if (this->in_viewport) {
			DrawSpriteViewport(id | mode.flags, mode.pal, ScaleByZoom(x, this->zoom) - sprite->x_offs + odd, ScaleByZoom(y, this->zoom) - sprite->y_offs + odd, sub);
		} else {
			DrawSprite(id | mode.flags, mode.pal, x - UnScaleByZoom(sprite->x_offs, this->zoom), y - UnScaleByZoom(sprite->y_offs, this->zoom), sub, this->zoom);
		}
	}
};

template <typename F>
static void ForEachDrawer(F function)
{
	for (const Part &part : PARTS) {
		for (bool in_viewport : {false, true}) {
			for (ZoomLevel zoom = ZoomLevel::Begin; zoom != ZoomLevel::End; zoom++) {
				DrawPixelInfo dpi = part.Dpi(in_viewport ? zoom : ZoomLevel::Min);
				AutoRestoreBackup backup(_cur_dpi, &dpi);
				const SpriteDrawer drawer{in_viewport, zoom};
				function(part, drawer, fmt::format("{}/{}/zoom-{}", part.name, drawer.Name(), to_underlying(zoom)));
			}
		}
	}
}

static void Sprites()
{
	for (SpriteID id : SPRITES) {
		const Sprite *sprite = GetSprite(id, SpriteType::Normal);
		fmt::print(stderr, "DRAW sprite {} is {}x{} at {},{}\n", id, sprite->width, sprite->height, sprite->x_offs, sprite->y_offs);
	}
	ForEachDrawer([](const Part &part, const SpriteDrawer &drawer, const std::string &prefix) {
		for (SpriteID id : SPRITES) {
			const Sprite *sprite = GetSprite(id, SpriteType::Normal);
			const int width = UnScaleByZoom(sprite->width, drawer.zoom);
			const int height = UnScaleByZoom(sprite->height, drawer.zoom);
			for (const Place &place : Places(part, width, height)) {
				Step(fmt::format("sprite/{}/{}/{}", prefix, id, place.name), place.expect, [&]() { drawer.Draw(id, MODES[0], place.x, place.y); });
				if (!drawer.in_viewport || place.expect == Expect::Nothing) continue;
				Step(fmt::format("sprite/{}/{}/odd-{}", prefix, id, place.name), Expect::Any, [&]() { drawer.Draw(id, MODES[0], place.x, place.y, nullptr, 1); });
			}
			for (const SpriteMode &mode : MODES) {
				Step(fmt::format("sprite/{}/{}/{}-mode", prefix, id, mode.name), Expect::Drawn, [&]() { drawer.Draw(id, mode, part.left + 3, part.top + 2); });
				Step(fmt::format("sprite/{}/{}/{}-mode-cut", prefix, id, mode.name), Expect::Any, [&]() { drawer.Draw(id, mode, part.left - width / 2, part.top - height / 3); });
			}
		}
	});
	/* The zoom level that a caller does not name is that of the interface. */
	DrawPixelInfo dpi = PARTS[0].Dpi();
	AutoRestoreBackup backup(_cur_dpi, &dpi);
	for (ZoomLevel zoom : {ZoomLevel::Normal, ZoomLevel::In2x}) {
		AutoRestoreBackup gui_zoom(_gui_zoom, zoom);
		Step(fmt::format("sprite/default-zoom-{}", to_underlying(zoom)), Expect::Drawn, []() { DrawSprite(SPR_FLAT_GRASS_TILE, PAL_NONE, 60, 20); });
	}
}

/** Parts of sprites, given in units from the point that the offsets of the sprite are relative to. */
static void SubSprites()
{
	ForEachDrawer([](const Part &part, const SpriteDrawer &drawer, const std::string &prefix) {
		for (SpriteID id : {SPR_FLAT_GRASS_TILE, SPRITES[1]}) {
			const Sprite *sprite = GetSprite(id, SpriteType::Normal);
			const int unit = drawer.Unit();
			/* The position of some quarters of the sprite. */
			auto x = [&](int quarters) { return (sprite->x_offs + sprite->width * quarters / 4) / unit; };
			auto y = [&](int quarters) { return (sprite->y_offs + sprite->height * quarters / 4) / unit; };
			struct Cut {
				std::string_view name;
				Expect expect;
				SubSprite sub;
			};
			const Cut cuts[] = {
				{"whole", Expect::Drawn, {-10000, -10000, 10000, 10000}},
				{"left", Expect::Drawn, {-10000, -10000, x(2), 10000}},
				{"right", Expect::Drawn, {x(2), -10000, 10000, 10000}},
				{"top", Expect::Drawn, {-10000, -10000, 10000, y(2)}},
				{"bottom", Expect::Drawn, {-10000, y(2), 10000, 10000}},
				{"middle", Expect::Drawn, {x(1) + 1, y(1) + 1, x(3) - 1, y(3) - 1}},
				{"one-unit", Expect::Any, {x(2), y(2), x(2), y(2)}},
				{"left-of-sprite", Expect::Nothing, {-10000, -10000, x(0) - 1, 10000}},
				{"above-sprite", Expect::Nothing, {-10000, -10000, 10000, y(0) - 1}},
				{"right-of-sprite", Expect::Nothing, {x(4) + 1, -10000, 10000, 10000}},
				{"below-sprite", Expect::Nothing, {-10000, y(4) + 1, 10000, 10000}},
				{"no-area", Expect::Nothing, {x(3), y(3), x(1), y(1)}},
			};
			const int width = UnScaleByZoom(sprite->width, drawer.zoom);
			const int height = UnScaleByZoom(sprite->height, drawer.zoom);
			for (const Cut &cut : cuts) {
				for (const Place &place : Places(part, width, height)) {
					if (place.name != "inside" && !place.name.starts_with("over-")) continue;
					const Expect expect = cut.expect == Expect::Nothing ? Expect::Nothing : Expect::Any;
					Step(fmt::format("sub-sprite/{}/{}/{}/{}", prefix, id, cut.name, place.name), expect, [&]() { drawer.Draw(id, MODES[0], place.x, place.y, &cut.sub); });
				}
			}
		}
	});
}

/** The colours of a text. */
struct TextCase {
	std::string_view name;
	TextColour colour;
};

static constexpr TextCase TEXT_COLOURS[] = {
	{"blue", TC_BLUE}, {"gold", TC_GOLD}, {"white", TC_WHITE}, {"black", TC_BLACK},
	{"no-shade", TC_YELLOW | TC_NO_SHADE},
	{"forced", TC_ORANGE | TC_FORCED},
	{"palette", static_cast<TextColour>(203) | TC_IS_PALETTE_COLOUR},
	{"palette-no-shade", static_cast<TextColour>(99) | TC_IS_PALETTE_COLOUR | TC_NO_SHADE},
	/* The colour before it stays. */
	{"invalid", TC_INVALID},
	{"red", TC_RED},
	{"invalid-after-red", TC_INVALID},
};

static void Texts()
{
	for (const Part &part : PARTS) {
		DrawPixelInfo dpi = part.Dpi();
		AutoRestoreBackup backup(_cur_dpi, &dpi);
		/* Only sprites of the font have no other colours than the three that a text has. */
		static constexpr SpriteID LETTER = SPR_ASCII_SPACE + 'R' - ' ';
		const int l = part.left, t = part.top, r = part.Right(), b = part.Bottom();
		for (const TextCase &text : TEXT_COLOURS) {
			const PaletteID pal = 1U << PALETTE_TEXT_RECOLOUR | text.colour;
			Step(fmt::format("text-sprite/{}/window/{}", part.name, text.name), Expect::Drawn, [&]() { DrawSprite(LETTER, pal, l + 4, t + 4, nullptr, ZoomLevel::Min); });
			Step(fmt::format("text-sprite/{}/viewport/{}", part.name, text.name), Expect::Drawn, [&]() { DrawSpriteViewport(LETTER, pal, l + 4, t + 4); });
			for (char32_t c : {U'R', U'g', U'\u00e9', U'\u0416'}) {
				const std::string prefix = fmt::format("char/{}/{}/{:x}", part.name, text.name, static_cast<uint32_t>(c));
				auto step = [&](std::string_view name, Expect expect, const Rect &rect) {
					Step(fmt::format("{}/{}", prefix, name), expect, [&]() { DrawCharCentered(c, rect, text.colour); });
				};
				step("inside", Expect::Drawn, {l + 10, t + 10, l + 40, t + 30});
				step("odd", Expect::Drawn, {l + 10, t + 10, l + 41, t + 31});
				step("too-small", Expect::Drawn, {l + 20, t + 20, l + 21, t + 21});
				step("over-left", Expect::Drawn, {l - 10, t + 10, l + 10, t + 30});
				step("over-top", Expect::Drawn, {l + 10, t - 10, l + 30, t + 10});
				step("over-right", Expect::Any, {r - 10, t + 10, r + 10, t + 30});
				step("over-bottom", Expect::Drawn, {l + 10, b - 10, l + 30, b + 10});
				step("outside", Expect::Nothing, {r + 20, t + 10, r + 40, t + 30});
			}
		}
	}
}

/* Text: the language and the fonts are the game's, so this part changes them, and puts them back. */

#ifdef WITH_RUST
static const LanguagePackHeader &Header(const LanguageMetadata &lang) { return lang.header; }
#else
static const LanguagePackHeader &Header(const LanguageMetadata &lang) { return lang; }
#endif

static void ReadLanguage(std::string_view isocode)
{
	for (const LanguageMetadata &lang : _languages) {
		if (isocode == Header(lang).isocode && ReadLanguagePack(&lang)) {
			FontCache::ClearFontCaches(FONTSIZES_ALL);
			return;
		}
	}
	std::abort();
}

/** The font of sprites has no shadow; the other has one while it is smoothed. */
static void UseFont(bool prefer_sprite)
{
	_fcsettings.prefer_sprite = prefer_sprite;
	_fcsettings.global_aa = !prefer_sprite;
	FontCache::LoadFontCaches(FONTSIZES_ALL);
	LoadStringWidthTable(FONTSIZES_ALL);
}

/** The characters of these codes in UTF-8. */
template <typename... Codes>
static std::string Chars(Codes... codes)
{
	std::string result;
	for (char32_t c : {static_cast<char32_t>(codes)...}) {
		auto [buf, len] = EncodeUtf8(c);
		result.append(buf, len);
	}
	return result;
}

/** How a text is aligned across. */
struct AlignCase {
	std::string_view name;
	StringAlignment align;
};
static constexpr AlignCase ACROSS[] = {
	{"left", SA_LEFT}, {"centre", SA_HOR_CENTER}, {"right", SA_RIGHT},
	{"left-forced", SA_LEFT | SA_FORCE}, {"centre-forced", SA_HOR_CENTER | SA_FORCE}, {"right-forced", SA_RIGHT | SA_FORCE},
};
static constexpr AlignCase DOWN[] = {{"top", SA_TOP}, {"middle", SA_VERT_CENTER}, {"bottom", SA_BOTTOM}};

/* The original's ICU layout breaks lines of a freed text when the paragraph is longer than 27 UTF-16 units, so the texts that wrap are shorter. */
static const std::string SHORT_TEXT = "Bus 12";
static const std::string LONG_TEXT = "Transportgesellschaften fahren (1950)";
static const std::string HEBREW_TEXT = "\u05E8\u05DB\u05D1\u05EA 12 ab";
static const std::string WRAPPED_TEXT = "Office trains go, ab";

/** Print what a function returned beside what it drew. */
static void Returned(int value) { format_append(NotingDriver::notes, " returned {}", value); }

static void SingleLines(const std::string &prefix, const Part &part)
{
	const int l = part.left, t = part.top, r = part.Right(), b = part.Bottom();
	auto step = [&](const std::string &name, Expect expect, int left, int right, int top, std::string_view text, TextColour colour = TC_BLACK, StringAlignment align = SA_LEFT, bool underline = false, FontSize fs = FS_NORMAL) {
		Step(fmt::format("text/{}/{}", prefix, name), expect, [&]() { Returned(DrawString(left, right, top, text, colour, align, underline, fs)); });
	};
	for (const AlignCase &across : ACROSS) {
		auto name = [&across](std::string_view what) { return fmt::format("{}-{}", what, across.name); };
		step(name("short"), Expect::Drawn, l + 3, r - 3, t + 8, SHORT_TEXT, TC_WHITE, across.align);
		step(name("short-odd"), Expect::Drawn, l + 3, r - 4, t + 8, SHORT_TEXT, TC_WHITE, across.align);
		step(name("hebrew"), Expect::Drawn, l + 3, r - 3, t + 8, HEBREW_TEXT, TC_WHITE, across.align);
		step(name("icon"), Expect::Drawn, l + 3, r - 3, t + 8, "a" + Chars(SCC_TRAIN) + "b", TC_WHITE, across.align);
		step(name("truncated"), Expect::Drawn, l + 5, l + 60, t + 8, LONG_TEXT, TC_WHITE, across.align);
		step(name("truncated-odd"), Expect::Drawn, l + 5, l + 59, t + 8, LONG_TEXT, TC_WHITE, across.align);
		step(name("truncated-hebrew"), Expect::Drawn, l + 5, l + 28, t + 8, HEBREW_TEXT, TC_WHITE, across.align);
		step(name("ellipsis-alone"), Expect::Any, l + 5, l + 19, t + 8, LONG_TEXT, TC_WHITE, across.align);
		step(name("no-ellipsis"), Expect::Nothing, l + 5, l + 6, t + 8, LONG_TEXT, TC_WHITE, across.align);
		step(name("underlined"), Expect::Drawn, l + 3, r - 3, t + 8, SHORT_TEXT, TC_RED, across.align, true);
		step(name("underlined-truncated"), Expect::Drawn, l + 5, l + 60, t + 8, LONG_TEXT, TC_RED, across.align, true);
	}
	for (FontSize fs : FONTSIZES_ALL) step(fmt::format("size-{}", FontSizeToName(fs)), Expect::Drawn, l + 3, r - 3, t + 8, SHORT_TEXT, TC_GOLD, SA_LEFT, false, fs);

	const std::string coloured = "a" + Chars(SCC_RED) + "b" + Chars(SCC_PUSH_COLOUR, SCC_BLACK) + "c" + Chars(SCC_POP_COLOUR) + "d " + SHORT_TEXT;
	for (const TextCase &text : TEXT_COLOURS) {
		step(fmt::format("colour-{}", text.name), Expect::Drawn, l + 3, r - 3, t + 8, SHORT_TEXT, text.colour);
		step(fmt::format("coloured-{}", text.name), Expect::Drawn, l + 3, r - 3, t + 8, coloured, text.colour);
		step(fmt::format("coloured-truncated-{}", text.name), Expect::Drawn, l + 3, l + 34, t + 8, coloured, text.colour, SA_LEFT, true);
	}

	/* Over each edge pixel by pixel, where at some place only the shadow is left. */
	for (int i = -2; i <= 14; i++) {
		step(fmt::format("over-left/{}", i), Expect::Any, l - i, r, t + 8, "l", TC_WHITE, SA_LEFT | SA_FORCE);
		step(fmt::format("over-right/{}", i), Expect::Any, r - i, r + 40, t + 8, "l", TC_WHITE, SA_LEFT | SA_FORCE);
		step(fmt::format("over-top/{}", i), Expect::Any, l + 8, r, t - i, SHORT_TEXT, TC_WHITE, SA_LEFT | SA_FORCE);
		step(fmt::format("over-bottom/{}", i), Expect::Any, l + 8, r, b - i, SHORT_TEXT, TC_WHITE, SA_LEFT | SA_FORCE);
	}
	step("left-of-it", Expect::Nothing, l - 200, l - 100, t + 8, SHORT_TEXT);
	step("right-of-it", Expect::Nothing, r + 100, r + 200, t + 8, SHORT_TEXT);
	step("above-it", Expect::Nothing, l, r, t - 100, SHORT_TEXT);
	step("below-it", Expect::Nothing, l, r, b + 100, SHORT_TEXT);
	step("empty", Expect::Nothing, l, r, t + 8, "");
	step("id", Expect::Drawn, l + 3, r - 3, t + 8, GetString(STR_BUTTON_OK), TC_WHITE);
	Step(fmt::format("text/{}/string-id", prefix), Expect::Drawn, [&]() { Returned(DrawString(l + 3, r - 3, t + 8, STR_BUTTON_OK, TC_WHITE)); });
}

static void MultipleLines(const std::string &prefix, const Part &part)
{
	const int l = part.left, t = part.top, r = part.Right(), b = part.Bottom();
	const Rect inside{l + 4, t + 4, l + 64, b - 4};
	auto step = [&](const std::string &name, Expect expect, const Rect &rect, std::string_view text, StringAlignment align = SA_LEFT | SA_TOP, bool underline = false, FontSize fs = FS_NORMAL) {
		Step(fmt::format("lines/{}/{}", prefix, name), expect, [&]() { Returned(DrawStringMultiLine(rect, text, TC_WHITE, align, underline, fs)); });
		Step(fmt::format("lines/{}/clipping/{}", prefix, name), expect, [&]() { Returned(DrawStringMultiLineWithClipping(rect, text, TC_WHITE, align, underline, fs)); });
	};
	const std::string paragraphs = SHORT_TEXT + "\n\n" + Chars(SCC_RED) + "ab\n" + HEBREW_TEXT;
	for (const AlignCase &down : DOWN) {
		for (const AlignCase &across : ACROSS) {
			const StringAlignment align = down.align | across.align;
			auto name = [&](std::string_view what) { return fmt::format("{}-{}-{}", what, down.name, across.name); };
			step(name("wrapped"), Expect::Drawn, inside, WRAPPED_TEXT, align);
			step(name("wrapped-odd"), Expect::Drawn, {l + 4, t + 4, l + 63, b - 5}, WRAPPED_TEXT, align);
			step(name("paragraphs"), Expect::Any, inside, paragraphs, align, true, FS_SMALL);
			/* The first or the last lines have no room. */
			step(name("low"), Expect::Any, {l + 4, t + 4, l + 64, t + 18}, "ab\ncd\nef\ngh", align);
		}
	}
	step("no-height", Expect::Nothing, {l + 4, t + 20, l + 64, t + 19}, WRAPPED_TEXT);
	step("left-of-it", Expect::Nothing, {l - 200, t, l - 100, b}, WRAPPED_TEXT);
	step("right-of-it", Expect::Nothing, {r + 100, t, r + 200, b}, WRAPPED_TEXT);
	step("above-it", Expect::Nothing, {l, t - 200, r, t - 100}, WRAPPED_TEXT);
	step("below-it", Expect::Nothing, {l, b + 100, r, b + 200}, WRAPPED_TEXT);
	step("over-all", Expect::Drawn, {l - 10, t - 10, l + 60, b + 30}, WRAPPED_TEXT);
	Step(fmt::format("lines/{}/string-id", prefix), Expect::Drawn, [&]() { Returned(DrawStringMultiLine(inside, STR_BUTTON_OK, TC_WHITE)); });
}

static void Measures(const std::string &prefix)
{
	auto print = [&prefix](std::string_view name, const Dimension &d) { fmt::print(stderr, "DRAW measure/{}/{} {}x{}\n", prefix, name, d.width, d.height); };
	static constexpr StringID LIST[] = {STR_BUTTON_OK, STR_BUTTON_CANCEL, STR_EMPTY, STR_UNDEFINED};
	const std::string two_lines = SHORT_TEXT + "\n" + HEBREW_TEXT;
	for (FontSize fs : FONTSIZES_ALL) {
		const std::string size{FontSizeToName(fs)};
		for (const std::string &text : {std::string{}, SHORT_TEXT, HEBREW_TEXT, two_lines, "a" + Chars(SCC_BIGFONT) + "b"}) {
			print(size + "/box", GetStringBoundingBox(text, fs));
			for (int width : {1000, 60, 25}) print(size + "/suggested", GetStringMultiLineBoundingBox(text, Dimension(width, 7), fs));
		}
		print(size + "/box-id", GetStringBoundingBox(STR_BUTTON_CANCEL, fs));
		print(size + "/list", GetStringListBoundingBox(LIST, fs));
		print(size + "/list-width", Dimension(GetStringListWidth(LIST, fs), GetStringListWidth({}, fs)));
	}
	for (int width : {1000, 60, 40, 25}) {
		print("height", Dimension(GetStringHeight(WRAPPED_TEXT, width), GetStringHeight(STR_BUTTON_CANCEL, width)));
		print("lines", Dimension(GetStringLineCount(WRAPPED_TEXT, width), GetStringLineCount(two_lines, width)));
		print("suggested-id", GetStringMultiLineBoundingBox(STR_BUTTON_CANCEL, Dimension(width, 7)));
	}
}

static void Strings()
{
	Backup<bool> prefer_sprite(_fcsettings.prefer_sprite, _fcsettings.prefer_sprite);
	Backup<bool> global_aa(_fcsettings.global_aa, _fcsettings.global_aa);
	for (std::string_view language : {"he_IL", "en_GB"}) {
		ReadLanguage(language);
		for (bool sprites : {true, false}) {
			UseFont(sprites);
			const std::string font = fmt::format("{}/{}", language, sprites ? "sprites" : "smooth");
			if (!sprites && PixelSize() == 4 && !FontCache::Get(FS_NORMAL)->GetDrawGlyphShadow()) Blind(font);
			for (const Part &part : PARTS) {
				DrawPixelInfo dpi = part.Dpi();
				AutoRestoreBackup backup(_cur_dpi, &dpi);
				const std::string prefix = fmt::format("{}/{}", font, part.name);
				SingleLines(prefix, part);
				MultipleLines(prefix, part);
			}
			Measures(font);
		}
	}
	prefer_sprite.Restore();
	global_aa.Restore();
	FontCache::LoadFontCaches(FONTSIZES_ALL);
	LoadStringWidthTable(FONTSIZES_ALL);
}

static void SpriteSizes()
{
	bool has_offset = false;
	for (SpriteID id : {SPR_CURSOR_MOUSE, SPR_IMG_QUERY, SPR_FLAT_GRASS_TILE, SPR_SHADOW_CELL, SPR_CURSOR_ZZZ, SpriteID{1424}, SpriteID{1425}, SpriteID{2905}, SpriteID{2906}, SpriteID{3701}, SpriteID{3750}, SpriteID{4000}}) {
		std::string line;
		for (ZoomLevel zoom = ZoomLevel::Begin; zoom != ZoomLevel::End; zoom++) {
			Point offset{12345, 12345};
			const Dimension with = GetSpriteSize(id, &offset, zoom);
			const Dimension without = GetSpriteSize(id, nullptr, zoom);
			format_append(line, " | {}x{} {}x{} {},{}", with.width, with.height, without.width, without.height, offset.x, offset.y);
			has_offset |= offset.x < 0 && with.width > 0;
		}
		const Dimension by_default = GetSpriteSize(id);
		fmt::print(stderr, "DRAW size {} {}x{}{}\n", id, by_default.width, by_default.height, line);
	}
	if (!has_offset) Blind("size");
}

/** The sprites that the sprite picker finds under a pixel. Each click has a sprite of its own, as nothing here can empty the set. */
static void Picker()
{
	DrawPixelInfo dpi = PARTS[1].Dpi();
	AutoRestoreBackup backup(_cur_dpi, &dpi);
	const auto &picker = _newgrf_debug_sprite_picker.sprites;
	SpriteID id = 1430;
	/* The place of the click from the first pixel of the sprite, in quarters of its size and pixels. */
	struct Click {
		std::string_view name;
		bool is_hit;
		int quarters_x, x, quarters_y, y;
	};
	static constexpr Click CLICKS[] = {
		{"first-pixel", true, 0, 0, 0, 0}, {"last-pixel", true, 4, -1, 4, -1}, {"middle", true, 2, 0, 2, 0},
		{"last-of-first-row", true, 4, -1, 0, 0}, {"first-of-last-row", true, 0, 0, 4, -1},
		{"left", false, 0, -1, 2, 0}, {"right", false, 4, 0, 2, 0}, {"above", false, 2, 0, 0, -1}, {"below", false, 2, 0, 4, 0},
	};
	auto draw = [&](std::string_view name, bool is_hit, SpriteID sprite_id, int x, int y, int click_x, int click_y) {
		const size_t before = picker.size();
		/* Within the part, whose first pixel is at some place of the screen. */
		_newgrf_debug_sprite_picker.clicked_pixel = Blit()->MoveTo(dpi.dst_ptr, click_x - dpi.left, click_y - dpi.top);
		Step(fmt::format("picker/{}", name), Expect::Drawn, [&]() { SpriteDrawer{false, ZoomLevel::Normal}.Draw(sprite_id, MODES[0], x, y); });
		fmt::print(stderr, "DRAW picker/{} found {}\n", name, picker.size() - before);
		if ((picker.size() > before) != is_hit) Blind(fmt::format("picker/{}", name));
	};
	const int x = dpi.left + 5, y = dpi.top + 4;
	auto size = [](SpriteID sprite_id) {
		const Sprite *sprite = GetSprite(sprite_id, SpriteType::Normal);
		return Dimension(UnScaleByZoom(sprite->width, ZoomLevel::Normal), UnScaleByZoom(sprite->height, ZoomLevel::Normal));
	};
	draw("no-mode", false, id, x, y, x, y);
	_newgrf_debug_sprite_picker.mode = SPM_WAIT_CLICK;
	draw("waiting", false, id, x, y, x, y);
	_newgrf_debug_sprite_picker.mode = SPM_REDRAW;
	for (const Click &click : CLICKS) {
		/* The last sprite first, to show the order of the set. */
		const SpriteID sprite_id = id + static_cast<SpriteID>(std::size(CLICKS)) - static_cast<SpriteID>(&click - CLICKS);
		const Dimension d = size(sprite_id);
		const int w = std::min<int>(d.width, dpi.width - 5), h = std::min<int>(d.height, dpi.height - 4);
		draw(click.name, click.is_hit, sprite_id, x, y, x + w * click.quarters_x / 4 + click.x, y + h * click.quarters_y / 4 + click.y);
	}
	id += static_cast<SpriteID>(std::size(CLICKS)) + 1;
	/* A sprite that is cut at the left and the top; the pixel is its first one that shows. */
	draw("cut", true, id, dpi.left - 3, dpi.top - 2, dpi.left, dpi.top);
	draw("again", false, id, dpi.left - 3, dpi.top - 2, dpi.left, dpi.top);
	draw("cursor", false, SPR_CURSOR_MOUSE, x, y, x, y);
	_newgrf_debug_sprite_picker.mode = SPM_NONE;
	std::string found;
	for (SpriteID sprite : picker) format_append(found, " {}", sprite);
	fmt::print(stderr, "DRAW picker/set{}\n", found);
}

static void DrawPixelInfos()
{
	auto print = [](const std::string &name, bool expected, const DrawPixelInfo *outer, const Rect &r) {
		DrawPixelInfo inner{};
		AutoRestoreBackup backup(_cur_dpi, const_cast<DrawPixelInfo *>(outer));
		const bool is_filled = FillDrawPixelInfo(&inner, r.left, r.top, r.Width(), r.Height());
		if (is_filled != expected) Blind(name);
		if (!is_filled) {
			fmt::print(stderr, "DRAW {} is empty\n", name);
			return inner;
		}
		const auto offset = (static_cast<uint8_t *>(inner.dst_ptr) - static_cast<uint8_t *>(_screen.dst_ptr)) / static_cast<ptrdiff_t>(PixelSize());
		fmt::print(stderr, "DRAW {} at {},{} from {},{} {}x{} pitch {} zoom {}\n", name, offset % _screen.pitch, offset / _screen.pitch, inner.left, inner.top, inner.width, inner.height, inner.pitch, to_underlying(inner.zoom));
		DrawPixelInfo by_rect{};
		if (!FillDrawPixelInfo(&by_rect, r) || by_rect.dst_ptr != inner.dst_ptr || by_rect.width != inner.width || by_rect.height != inner.height) Blind(name);
		_cur_dpi = &inner;
		Step(fmt::format("{}/fill", name), Expect::Drawn, []() { GfxFillRect(-1000, -1000, 1000, 1000, PixelColour{0}, FILLRECT_CHECKER); });
		return inner;
	};
	for (const Part &part : PARTS) {
		const DrawPixelInfo outer = part.Dpi();
		const int l = part.left, t = part.top, r = part.Right(), b = part.Bottom();
		struct Area {
			std::string_view name;
			bool is_filled;
			Rect rect;
		};
		const Area areas[] = {
			{"inside", true, {l + 10, t + 8, l + 40, t + 30}},
			{"exact", true, {l, t, r, b}},
			{"over-left", true, {l - 7, t + 8, l + 40, t + 30}},
			{"over-top", true, {l + 10, t - 7, l + 40, t + 30}},
			{"over-right", true, {l + 10, t + 8, r + 7, t + 30}},
			{"over-bottom", true, {l + 10, t + 8, l + 40, b + 7}},
			{"over-all", true, {l - 7, t - 9, r + 11, b + 13}},
			{"last-column", true, {l - 7, t + 8, l, t + 30}},
			{"last-row", true, {l + 10, t - 7, l + 40, t}},
			{"first-column", true, {r, t + 8, r + 7, t + 30}},
			{"first-row", true, {l + 10, b, l + 40, b + 7}},
			{"left-of-it", false, {l - 7, t + 8, l - 1, t + 30}},
			{"above-it", false, {l + 10, t - 7, l + 40, t - 1}},
			{"right-of-it", false, {r + 1, t + 8, r + 7, t + 30}},
			{"below-it", false, {l + 10, b + 1, l + 40, b + 7}},
		};
		for (const Area &area : areas) print(fmt::format("dpi/{}/{}", part.name, area.name), area.is_filled, &outer, area.rect);
		const DrawPixelInfo first = print(fmt::format("dpi/{}/nested-1", part.name), true, &outer, {l - 5, t - 3, l + 50, t + 40});
		const DrawPixelInfo second = print(fmt::format("dpi/{}/nested-2", part.name), true, &first, {-2, 10, 30, 300});
		print(fmt::format("dpi/{}/nested-3", part.name), true, &second, {3, -4, 300, 12});
		print(fmt::format("dpi/{}/nested-outside", part.name), false, &second, {40, 0, 50, 10});
	}
	/* The zoom level of the area around it is not taken over. */
	DrawPixelInfo zoomed = PARTS[1].Dpi();
	zoomed.zoom = ZoomLevel::Out2x;
	print("dpi/zoomed", true, &zoomed, {0, 20, 20, 40});
}

static void Scrolls()
{
	struct Scroll {
		Expect expect;
		int left, top, width, height, xo, yo;
	};
	static constexpr Scroll SCROLLS[] = {
		{Expect::Nothing, 10, 10, 80, 60, 0, 0},
		{Expect::Drawn, 10, 10, 80, 60, 7, 0}, {Expect::Drawn, 10, 10, 80, 60, -7, 0}, {Expect::Drawn, 10, 10, 80, 60, 0, 5}, {Expect::Drawn, 10, 10, 80, 60, 0, -5},
		{Expect::Drawn, 10, 10, 80, 60, 7, 5}, {Expect::Drawn, 10, 10, 80, 60, -7, 5}, {Expect::Drawn, 10, 10, 80, 60, 7, -5}, {Expect::Drawn, 10, 10, 80, 60, -7, -5},
		{Expect::Drawn, 0, 0, WIDTH, HEIGHT, 1, 1}, {Expect::Drawn, 0, 0, WIDTH, HEIGHT, -50, -90},
	};
	for (const Scroll &scroll : SCROLLS) {
		Step(fmt::format("scroll/{},{}", scroll.xo, scroll.yo), scroll.expect, [&]() { GfxScroll(scroll.left, scroll.top, scroll.width, scroll.height, scroll.xo, scroll.yo); });
	}
}

/* The cursor. */

static void PrintCursor(std::string_view name)
{
	std::string sprites;
	for (const CursorSprite &sprite : _cursor.sprites) format_append(sprites, " {}/{} at {},{}", sprite.image.sprite, sprite.image.pal, sprite.pos.x, sprite.pos.y);
	fmt::print(stderr, "DRAW {} pos {},{} delta {},{} total {},{} {}x{} drawn {},{} {}x{} visible {} dirty {}{}\n", name, _cursor.pos.x, _cursor.pos.y, _cursor.delta.x, _cursor.delta.y,
		_cursor.total_offs.x, _cursor.total_offs.y, _cursor.total_size.x, _cursor.total_size.y, _cursor.draw_pos.x, _cursor.draw_pos.y, _cursor.draw_size.x, _cursor.draw_size.y, _cursor.visible, _cursor.dirty, sprites);
}

/** Take the cursor away, which must bring back what was below it. */
static void UndrawAndCompare(const std::string &name, const std::vector<uint8_t> &below)
{
	Continue(name, Expect::Drawn, []() { UndrawMouseCursor(); });
	if (_buffer != below) Blind(fmt::format("{} did not restore the screen", name));
}

static void MoveCursor(int x, int y)
{
	const bool is_warped = UpdateCursorPosition(x, y);
	if (is_warped != _cursor.fix_at) Blind("cursor/move");
}

static void CursorPlaces(const std::string &prefix)
{
	const Point offs = _cursor.total_offs, size = _cursor.total_size;
	struct CursorPlace {
		std::string_view name;
		Expect expect;
		int x, y; ///< The first pixel of the cursor.
	};
	const CursorPlace places[] = {
		{"inside", Expect::Drawn, 60, 30},
		{"over-left", Expect::Drawn, -size.x / 2, 30}, {"over-top", Expect::Drawn, 60, -size.y / 2},
		{"over-right", Expect::Drawn, WIDTH - size.x / 2, 30}, {"over-bottom", Expect::Drawn, 60, HEIGHT - size.y / 2},
		{"left-of-it", Expect::Nothing, -size.x, 30}, {"above-it", Expect::Nothing, 60, -size.y},
		{"right-of-it", Expect::Nothing, WIDTH, 30}, {"below-it", Expect::Nothing, 60, HEIGHT},
	};
	for (const CursorPlace &place : places) {
		const std::string name = fmt::format("{}/{}", prefix, place.name);
		ResetScreen();
		const std::vector<uint8_t> below = _buffer;
		_cursor.visible = false;
		MoveCursor(place.x - offs.x, place.y - offs.y);
		Continue(name, place.expect, []() { DrawMouseCursor(); });
		PrintCursor(name);
		if (place.expect == Expect::Nothing) {
			if (_cursor.visible) Blind(name);
			continue;
		}
		if (_cur_dpi != &_screen) Blind(fmt::format("{} left another area", name));
		Continue(fmt::format("{}/again", name), Expect::Nothing, []() { DrawMouseCursor(); });
		UndrawAndCompare(fmt::format("{}/undraw", name), below);
		Continue(fmt::format("{}/undraw-again", name), Expect::Nothing, []() { UndrawMouseCursor(); });
	}
}

/** The cursor over a screen that changes below it. */
static void CursorOverChanges()
{
	ResetScreen();
	_cursor.visible = false;
	MoveCursor(60, 40);
	Continue("cursor/changes/draw", Expect::Drawn, []() { DrawMouseCursor(); });
	Continue("cursor/changes/move", Expect::Drawn, []() {
		MoveCursor(66, 43);
		DrawMouseCursor();
	});
	/* Scrolling takes it away first, so that it does not move with the content. */
	Continue("cursor/changes/scroll", Expect::Drawn, []() { GfxScroll(20, 20, 100, 60, 9, -4); });
	PrintCursor("cursor/changes/scroll");
	if (_cursor.visible) Blind("cursor/changes/scroll");
	std::vector<uint8_t> below = _buffer;
	Continue("cursor/changes/draw-after-scroll", Expect::Drawn, []() { DrawMouseCursor(); });
	UndrawAndCompare("cursor/changes/undraw-after-scroll", below);
	/* A screen that scrolls by nothing keeps it. */
	Continue("cursor/changes/redraw", Expect::Drawn, []() { DrawMouseCursor(); });
	Continue("cursor/changes/no-scroll", Expect::Nothing, []() { GfxScroll(20, 20, 100, 60, 0, 0); });
	if (!_cursor.visible) Blind("cursor/changes/no-scroll");
	/* What is drawn over it is lost when it goes. */
	Continue("cursor/changes/draw-over", Expect::Drawn, []() {
		DrawPixelInfo dpi = PARTS[0].Dpi();
		AutoRestoreBackup backup(_cur_dpi, &dpi);
		GfxFillRect(50, 30, 100, 80, PixelColour{0});
	});
	Continue("cursor/changes/undraw-drawn-over", Expect::Drawn, []() { UndrawMouseCursor(); });
	/* Another sprite, which is larger than the one it replaces. */
	Continue("cursor/changes/small", Expect::Drawn, []() { DrawMouseCursor(); });
	Continue("cursor/changes/larger", Expect::Drawn, []() {
		SetMouseCursor(SPR_FLAT_GRASS_TILE, PAL_NONE);
		DrawMouseCursor();
	});
	Continue("cursor/changes/smaller", Expect::Drawn, []() {
		SetMouseCursor(SPR_CURSOR_MOUSE, PAL_NONE);
		DrawMouseCursor();
	});
	Continue("cursor/changes/end", Expect::Drawn, []() { UndrawMouseCursor(); });
}

/** Everything that keeps the cursor from being drawn. */
static void HiddenCursors()
{
	auto step = [](std::string_view name, Expect undrawn, auto hide, auto show) {
		ResetScreen();
		_cursor.visible = false;
		MoveCursor(60, 40);
		hide();
		Continue(fmt::format("cursor/hidden/{}", name), Expect::Nothing, []() { DrawMouseCursor(); });
		if (_cursor.visible) Blind(name);
		show();
		Continue(fmt::format("cursor/hidden/{}/draw", name), Expect::Drawn, []() { DrawMouseCursor(); });
		hide();
		Continue(fmt::format("cursor/hidden/{}/undraw", name), undrawn, []() { UndrawMouseCursor(); });
		fmt::print(stderr, "DRAW cursor/hidden/{} visible {}\n", name, _cursor.visible);
		show();
		UndrawMouseCursor();
	};
	/* The mouse may leave the window while the cursor is drawn, which must still go. */
	step("outside-window", Expect::Drawn, []() { _cursor.in_window = false; }, []() { _cursor.in_window = true; });
	step("system-cursor", Expect::Nothing, []() { NotingDriver::has_system_cursor = true; }, []() { NotingDriver::has_system_cursor = false; });
	static void *dst_ptr = _screen.dst_ptr;
	dst_ptr = _screen.dst_ptr;
	step("no-screen", Expect::Nothing, []() { _screen.dst_ptr = nullptr; }, []() { _screen.dst_ptr = dst_ptr; });
}

static void CursorAnimations()
{
	static constexpr AnimCursor FRAMES[] = {{SPR_CURSOR_DEMOLISH_FIRST, 3}, {SPR_CURSOR_DEMOLISH_1, 1}, {SPR_CURSOR_DEMOLISH_2, 2}, {SPR_CURSOR_DEMOLISH_LAST, 4}};
	/* A frame without a time stays. */
	static constexpr AnimCursor ENDS[] = {{SPR_CURSOR_RAISELAND_FIRST, 2}, {SPR_CURSOR_RAISELAND_1, 0}, {SPR_CURSOR_RAISELAND_LAST, 1}};
	auto run = [](std::string_view name, std::span<const AnimCursor> frames, int ticks) {
		std::set<SpriteID> seen;
		SetAnimatedMouseCursor(frames);
		for (int tick = 0; tick < ticks; tick++) {
			seen.insert(_cursor.sprites[0].image.sprite);
			Continue(fmt::format("cursor/{}/{}", name, tick), Expect::Any, []() { DrawMouseCursor(); });
			PrintCursor(fmt::format("cursor/{}/{}", name, tick));
			CursorTick();
		}
		if (seen.size() < 2) Blind(name);
	};
	ResetScreen();
	_cursor.visible = false;
	MoveCursor(60, 40);
	SetMouseCursor(SPR_CURSOR_MOUSE, PALETTE_CRASH);
	run("animation", FRAMES, 25);
	run("animation-ends", ENDS, 8);
	/* A plain cursor ends it. */
	SetAnimatedMouseCursor(FRAMES);
	SetMouseCursor(SPR_CURSOR_MOUSE, PALETTE_TO_GREEN);
	for (int tick = 0; tick < 5; tick++) CursorTick();
	PrintCursor("cursor/animation-replaced");
	if (_cursor.sprites[0].image.sprite != SPR_CURSOR_MOUSE) Blind("cursor/animation-replaced");
	/* The same one again changes nothing, another palette does. */
	for (PaletteID pal : {PALETTE_TO_GREEN, PALETTE_TO_RED}) {
		_cursor.dirty = false;
		SetMouseCursor(SPR_CURSOR_MOUSE, pal);
		if (_cursor.dirty != (pal == PALETTE_TO_RED)) Blind("cursor/same");
		PrintCursor("cursor/same");
	}
	/* Only the ordinary cursor becomes the busy one, and only that becomes the ordinary one. */
	for (CursorID id : {SPR_CURSOR_MOUSE, SPR_CURSOR_ZZZ, SPR_CURSOR_ROAD_DEPOT}) {
		for (bool busy : {true, false}) {
			SetMouseCursor(id, PALETTE_CRASH);
			SetMouseCursorBusy(busy);
			PrintCursor(fmt::format("cursor/busy-{}/{}", id, busy));
		}
	}
	UndrawMouseCursor();
	SetMouseCursor(SPR_CURSOR_MOUSE, PAL_NONE);
}

static void CursorMoves()
{
	_cursor.fix_at = false;
	auto move = [](std::string_view name, int x, int y) {
		_cursor.dirty = false;
		const bool is_warped = UpdateCursorPosition(x, y);
		fmt::print(stderr, "DRAW cursor/move/{} {}\n", name, is_warped);
		PrintCursor(fmt::format("cursor/move/{}", name));
	};
	move("start", 10, 20);
	move("other", 13, 15);
	move("same", 13, 15);
	move("only-x", 14, 15);
	move("only-y", 14, 16);
	_cursor.fix_at = true;
	move("fixed", 20, 9);
	move("fixed-same", 14, 16);
	_cursor.fix_at = false;
}

static void Cursors()
{
	_cursor.in_window = true;
	_cursor.fix_at = false;
	SetMouseCursor(SPR_CURSOR_MOUSE, PAL_NONE);
	CursorPlaces("cursor/mouse");
	SetMouseCursor(SPR_FLAT_GRASS_TILE, PALETTE_CRASH);
	CursorPlaces("cursor/tile");
	SetMouseCursor(SPR_FLAT_GRASS_TILE | 1U << PALETTE_MODIFIER_TRANSPARENT, PALETTE_TO_TRANSPARENT);
	CursorPlaces("cursor/transparent");
	SetMouseCursor(SPR_CURSOR_MOUSE, PAL_NONE);
	CursorOverChanges();
	HiddenCursors();
	CursorAnimations();
	CursorMoves();
}

/* The dirty blocks. */

static constexpr std::initializer_list<NWidgetPart> _nested_paint_widgets = {
	NWidget(WWT_EMPTY, INVALID_COLOUR, 0),
};

/** Of the class that is above all others that show while the map is generated. */
static WindowDesc _paint_desc(
	WDP_MANUAL, {}, 0, 0,
	WC_CONFIRM_POPUP_QUERY, WC_NONE,
	{WindowDefaultFlag::NoFocus, WindowDefaultFlag::NoClose},
	_nested_paint_widgets
);

/** A window over the whole of any screen here. It notes each area it paints, and fills it with another colour. */
struct PaintWindow : Window {
	uint paints = 0; ///< The areas that the step has painted.
	std::function<void(uint)> on_paint; ///< What the step does in each paint.

	PaintWindow() : Window(_paint_desc)
	{
		this->InitNested();
		this->left = this->top = 0;
		this->width = this->height = 4000;
	}

	Point OnInitialPosition(int16_t, int16_t, int) override { return {0, 0}; }

	void OnPaint() override
	{
		const DrawPixelInfo &dpi = *_cur_dpi;
		format_append(NotingDriver::notes, " paint {},{} {}x{}", dpi.left, dpi.top, dpi.width, dpi.height);
		GfxFillRect(dpi.left, dpi.top, dpi.left + dpi.width - 1, dpi.top + dpi.height - 1, PixelColour(static_cast<uint8_t>(this->paints)));
		const uint index = this->paints++;
		if (this->on_paint) this->on_paint(index);
	}
};

using Marks = std::initializer_list<Rect>;

static void Mark(Marks marks)
{
	for (const Rect &r : marks) AddDirtyBlock(r.left, r.top, r.right, r.bottom);
}

static void DirtyBlocks()
{
	/* Five columns of blocks and thirteen rows, the last of each cut by the edge. */
	static constexpr int DIRTY_WIDTH = 300;
	static constexpr int DIRTY_HEIGHT = 100;
	SetScreen(DIRTY_WIDTH, DIRTY_HEIGHT);
	ScreenSizeChanged();
	_cursor.visible = false;
	PaintWindow *window = new PaintWindow();
	const uint first_colour = _dirty_block_colour;

	auto draw = [&](const std::string &name, Expect expect, std::function<void(uint)> on_paint = nullptr) {
		window->paints = 0;
		window->on_paint = std::move(on_paint);
		Step(fmt::format("dirty/{}", name), expect, []() { DrawDirtyBlocks(); });
		window->on_paint = nullptr;
	};
	/* The window marked itself. */
	draw("begin", Expect::Drawn);
	draw("begin-again", Expect::Nothing);

	struct Case {
		std::string_view name;
		Expect expect;
		Marks marks;
	};
	static const Case CASES[] = {
		{"pixel", Expect::Drawn, {{70, 20, 71, 21}}},
		{"block", Expect::Drawn, {{64, 16, 128, 24}}},
		{"over-block-edges", Expect::Drawn, {{63, 15, 129, 25}}},
		{"touching-below", Expect::Drawn, {{64, 16, 128, 24}, {64, 24, 128, 32}}},
		{"touching-right", Expect::Drawn, {{64, 16, 128, 24}, {128, 16, 192, 24}}},
		{"touching-right-lower", Expect::Drawn, {{64, 16, 128, 32}, {128, 24, 192, 40}}},
		{"touching-right-shorter", Expect::Drawn, {{64, 16, 128, 40}, {128, 16, 192, 32}}},
		{"touching-right-taller", Expect::Drawn, {{64, 24, 128, 32}, {128, 16, 192, 40}}},
		{"overlapping", Expect::Drawn, {{30, 10, 150, 50}, {100, 30, 250, 70}}},
		{"apart", Expect::Drawn, {{10, 10, 20, 20}, {200, 60, 210, 90}}},
		{"apart-in-column", Expect::Drawn, {{10, 10, 20, 20}, {12, 60, 30, 70}}},
		{"ring", Expect::Drawn, {{64, 16, 256, 24}, {64, 48, 256, 56}, {64, 16, 128, 56}, {192, 16, 256, 56}}},
		{"reversed-order", Expect::Drawn, {{250, 80, 260, 90}, {130, 40, 140, 50}, {5, 5, 6, 6}}},
		{"over-left-top", Expect::Drawn, {{-30, -20, 10, 10}}},
		{"over-right-bottom", Expect::Drawn, {{280, 90, 400, 200}}},
		{"over-all", Expect::Drawn, {{-1000, -1000, 1000, 1000}}},
		{"last-pixel", Expect::Drawn, {{DIRTY_WIDTH - 1, DIRTY_HEIGHT - 1, DIRTY_WIDTH, DIRTY_HEIGHT}}},
		{"left-of-it", Expect::Nothing, {{-30, 10, 0, 20}}},
		{"above-it", Expect::Nothing, {{30, -10, 50, 0}}},
		{"right-of-it", Expect::Nothing, {{DIRTY_WIDTH, 10, DIRTY_WIDTH + 9, 20}}},
		{"below-it", Expect::Nothing, {{30, DIRTY_HEIGHT, 50, DIRTY_HEIGHT + 9}}},
		{"no-area", Expect::Nothing, {{30, 30, 30, 50}, {30, 30, 50, 30}, {50, 50, 30, 30}}},
	};
	for (const Case &test : CASES) {
		Mark(test.marks);
		draw(std::string{test.name}, test.expect);
	}
	MarkWholeScreenDirty();
	draw("whole", Expect::Drawn);

	/* Marks that a paint makes; the first one paints 64,16 to 192,40, which are two columns of three blocks. */
	static constexpr Rect GROUP{64, 16, 192, 40};
	struct Nested {
		std::string_view name;
		Expect later; ///< Whether the mark is left for the next time, and then drawn once the area is large enough.
		Rect mark;
	};
	static constexpr Nested NESTED[] = {
		{"ahead-right", Expect::Nothing, {260, 50, 270, 60}},
		{"ahead-below", Expect::Nothing, {70, 60, 80, 70}},
		{"ahead-above-right", Expect::Nothing, {200, 2, 210, 6}},
		{"behind-left", Expect::Drawn, {10, 60, 20, 70}},
		{"behind-above", Expect::Drawn, {70, 9, 80, 12}},
		{"within-first-block", Expect::Drawn, {70, 17, 80, 20}},
		{"within-below", Expect::Nothing, {70, 26, 80, 30}},
		{"within-right", Expect::Nothing, {140, 17, 150, 20}},
		{"within-all", Expect::Drawn, GROUP},
	};
	for (const Nested &test : NESTED) {
		Mark({GROUP});
		draw(fmt::format("{}/paint", test.name), Expect::Drawn, [&](uint index) { if (index == 0) Mark({test.mark}); });
		/* The block may be left, but the area to repaint is not. */
		draw(fmt::format("{}/next", test.name), Expect::Nothing);
		Mark({GROUP});
		draw(fmt::format("{}/paint-again", test.name), Expect::Drawn, [&](uint index) { if (index == 0) Mark({test.mark}); });
		/* Two pixels widen the area to the whole screen, so that a block that is left is painted beside them. */
		Mark({{0, 0, 1, 1}, {DIRTY_WIDTH - 1, DIRTY_HEIGHT - 1, DIRTY_WIDTH, DIRTY_HEIGHT}});
		draw(fmt::format("{}/widened", test.name), Expect::Drawn);
		if ((window->paints > 2) != (test.later == Expect::Drawn)) Blind(fmt::format("dirty/{} left {} areas", test.name, window->paints));
	}
	/* Each paint marks more, which widens the area for the paints after it. */
	Mark({{70, 20, 71, 21}});
	draw("chain", Expect::Drawn, [](uint index) {
		const int offset = static_cast<int>(index) * 30;
		if (index < 6) Mark({{75 + offset, 25 + offset / 3, 80 + offset, 30 + offset / 3}});
	});
	if (window->paints < 4) Blind("dirty/chain");

	/* A repaint takes the cursor away only when they share a pixel. */
	SetMouseCursor(SPR_CURSOR_MOUSE, PAL_NONE);
	UpdateCursorPosition(100 - _cursor.total_offs.x, 50 - _cursor.total_offs.y);
	const Rect cursor{100, 50, 100 + _cursor.total_size.x, 50 + _cursor.total_size.y};
	struct Redraw {
		std::string_view name;
		bool is_undrawn;
		Rect rect;
	};
	const Redraw redraws[] = {
		{"over-it", true, {90, 40, 150, 90}},
		{"first-pixel", true, {90, 40, cursor.left + 1, cursor.top + 1}},
		{"last-pixel", true, {cursor.right - 1, cursor.bottom - 1, 150, 90}},
		{"left-of-it", false, {90, 40, cursor.left, 90}},
		{"above-it", false, {90, 40, 150, cursor.top}},
		{"right-of-it", false, {cursor.right, 40, 150, 90}},
		{"below-it", false, {90, cursor.bottom, 150, 99}},
	};
	for (const Redraw &redraw : redraws) {
		window->paints = 0;
		const std::string name = fmt::format("redraw/{}", redraw.name);
		Step(name, Expect::Drawn, [&]() {
			_cursor.visible = false;
			DrawMouseCursor();
			RedrawScreenRect(redraw.rect.left, redraw.rect.top, redraw.rect.right, redraw.rect.bottom);
		});
		PrintCursor(name);
		if (_cursor.visible == redraw.is_undrawn) Blind(name);
		Continue(fmt::format("{}/undraw", name), redraw.is_undrawn ? Expect::Nothing : Expect::Drawn, []() { UndrawMouseCursor(); });
	}

	/* Marks before a change of the screen's size keep their index, which is another place on the new screen. */
	struct Size {
		int width, height;
	};
	static constexpr Size SIZES[] = {{DIRTY_WIDTH, 60}, {DIRTY_WIDTH, 180}, {120, DIRTY_HEIGHT}, {500, DIRTY_HEIGHT}, {130, 170}, {420, 64}, {DIRTY_WIDTH, DIRTY_HEIGHT}};
	for (const Size &size : SIZES) {
		const std::string name = fmt::format("resize-{}x{}", size.width, size.height);
		SetScreen(DIRTY_WIDTH, DIRTY_HEIGHT);
		ScreenSizeChanged();
		draw(fmt::format("{}/before", name), Expect::Nothing);
		Mark({{66, 18, 100, 30}, {200, 50, 290, 95}});
		_cursor.visible = true;
		SetScreen(size.width, size.height);
		ScreenSizeChanged();
		if (_cursor.visible) Blind(name);
		draw(fmt::format("{}/old-marks", name), Expect::Any);
		draw(fmt::format("{}/no-marks", name), Expect::Nothing);
		Mark({{3, 3, 9, 9}, {size.width - 5, size.height - 5, size.width, size.height}});
		draw(fmt::format("{}/new-marks", name), Expect::Drawn);
		MarkWholeScreenDirty();
		draw(fmt::format("{}/whole", name), Expect::Drawn);
	}
	fmt::print(stderr, "DRAW dirty/colour {}\n", _dirty_block_colour - first_colour);
	window->Close();
	Window::DeleteClosedWindows();
}

/* The scale of the interface. */

static void PrintScale(std::string_view name)
{
	fmt::print(stderr, "DRAW scale/{} {} gui {} font {}\n", name, _gui_scale, to_underlying(_gui_zoom), to_underlying(_font_zoom));
}

/** Everything that a change of the scale moves; `UpdateGUIZoom` alone moves nothing. */
static void PrintWindows(std::string_view name, bool is_changed)
{
	PrintScale(name);
	PrintCursor(fmt::format("scale/{}", name));
	fmt::print(stderr, "DRAW scale/{} changed {} height {} width {}{}\n", name, is_changed, GetCharacterHeight(FS_NORMAL), GetCharacterWidth(FS_NORMAL, 'W'), NotingDriver::notes);
	for (const Window *w : Window::Iterate()) {
		fmt::print(stderr, "DRAW scale/{} window {} {},{} {}x{} zoom {}\n", name, to_underlying(w->window_class), w->left, w->top, w->width, w->height, w->viewport == nullptr ? -1 : to_underlying(w->viewport->zoom));
	}
}

static void Scales()
{
	std::set<int> scales;
	_gui_scale_cfg = -1;
	static constexpr Dimension SIZES[] = {
		{640, 480}, {320, 200}, {797, 598}, {799, 599}, {800, 600}, {800, 599}, {959, 720}, {960, 719}, {960, 720}, {1119, 840}, {1152, 864}, {1279, 960}, {1280, 959}, {1280, 960},
		{1920, 1080}, {2560, 1440}, {3840, 2160}, {4000, 480}, {640, 4000}, {3199, 2400}, {3200, 2400}, {8000, 6000},
	};
	for (const Dimension &size : SIZES) {
		AutoRestoreBackup width(_screen.width, static_cast<int>(size.width));
		AutoRestoreBackup height(_screen.height, static_cast<int>(size.height));
		UpdateGUIZoom();
		PrintScale(fmt::format("automatic-{}x{}", size.width, size.height));
		scales.insert(_gui_scale);
	}
	if (scales.size() < 8) Blind("scale/automatic");
	for (int scale : {-100, -2, 0, 1, 99, 100, 101, 124, 149, 150, 199, 200, 250, 299, 300, 350, 399, 400, 499, 500, 501, 100000}) {
		_gui_scale_cfg = scale;
		UpdateGUIZoom();
		PrintScale(fmt::format("configured-{}", scale));
	}
	{
		AutoRestoreBackup zoom_min(_settings_client.gui.zoom_min, ZoomLevel::In2x);
		AutoRestoreBackup zoom_max(_settings_client.gui.zoom_max, ZoomLevel::In2x);
		for (int scale : {100, 200, 400}) {
			_gui_scale_cfg = scale;
			UpdateGUIZoom();
			PrintScale(fmt::format("limited-{}", scale));
		}
	}
	_gui_scale_cfg = 100;
	UpdateGUIZoom();

	SetMouseCursor(SPR_CURSOR_ZZZ, PAL_NONE);
	for (int scale : {100, 125, 200, 400, 400, 150, 500, 100}) {
		NotingDriver::notes.clear();
		const int old_scale = _gui_scale;
		_gui_scale_cfg = scale;
		const bool is_changed = AdjustGUIZoom(false);
		if (is_changed != (old_scale != scale)) Blind("scale/adjust");
		if (is_changed) ReInitAllWindows(true);
		PrintWindows(fmt::format("adjust-{}", scale), is_changed);
	}
	/* The automatic scale follows the size of the screen, and moves the windows. */
	_gui_scale_cfg = -1;
	const Dimension old_size(_screen.width, _screen.height);
	for (const Dimension &size : {Dimension(1280, 960), Dimension(1000, 700), Dimension(2560, 1920), Dimension(640, 480)}) {
		NotingDriver::notes.clear();
		_screen.width = size.width;
		_screen.height = size.height;
		const int old_scale = _gui_scale;
		ScreenSizeChanged();
		if (old_scale == _gui_scale) Blind("scale/screen");
		PrintWindows(fmt::format("screen-{}x{}", size.width, size.height), true);
	}
	_screen.width = old_size.width;
	_screen.height = old_size.height;
	SetMouseCursor(SPR_CURSOR_MOUSE, PAL_NONE);
}

static void GameSpeeds()
{
	AutoRestoreBackup speed(_game_speed, _game_speed);
	AutoRestoreBackup limit(_settings_client.gui.fast_forward_speed_limit, uint16_t{2345});
	for (bool fast : {true, false}) {
		ChangeGameSpeed(fast);
		fmt::print(stderr, "DRAW speed {}\n", _game_speed);
	}
}

static bool DrawingPrimitivesScenario(std::span<std::string_view> args)
{
	if (args.size() != 2) return false;
	const DrawPixelInfo screen = _screen;
	DrawPixelInfo *const cur_dpi = _cur_dpi;
	const int scale = _gui_scale_cfg;
	_gui_scale_cfg = 100;
	if (AdjustGUIZoom(false)) ReInitAllWindows(true);

	/* The caches hold sprites of the blitter before. */
	if (!SelectBlitter(args[1])) std::abort();
	GfxClearSpriteCache();
	FontCache::ClearFontCaches(FONTSIZES_ALL);
	fmt::print(stderr, "DRAW blitter {}\n", Blit()->GetName());

	SetScreen(WIDTH, HEIGHT);
	Rectangles();
	Polygons();
	Lines();
	Boxes();
	Sprites();
	SubSprites();
	Texts();
	Strings();
	SpriteSizes();
	Picker();
	DrawPixelInfos();
	Scrolls();
	Cursors();
	DirtyBlocks();
	Scales();
	GameSpeeds();
	for (const auto &[name, has_drawn] : _groups) {
		if (!has_drawn) Blind(name);
	}

	/* What the null driver had. */
	if (!SelectBlitter("null")) std::abort();
	GfxClearSpriteCache();
	FontCache::ClearFontCaches(FONTSIZES_ALL);
	_screen = screen;
	_cur_dpi = cur_dpi;
	_gui_scale_cfg = scale;
	ScreenSizeChanged();
	fmt::print(stderr, "DRAW complete\n");
	return true;
}

extern "C" void __real__Z22IConsoleStdLibRegisterv();
extern "C" void __wrap__Z22IConsoleStdLibRegisterv()
{
	__real__Z22IConsoleStdLibRegisterv();
	IConsole::CmdRegister("drawing_primitives_scenario", DrawingPrimitivesScenario);
}
