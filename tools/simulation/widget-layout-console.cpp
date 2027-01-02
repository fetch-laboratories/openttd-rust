/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file widget-layout-console.cpp How both games lay out the widgets of every window description, and which widget they find at a point. */
#include "stdafx.h"
#include "console_internal.h"
#include "core/backup_type.hpp"
#include "core/geometry_func.hpp"
#include "gfx_func.h"
#include "language.h"
#include "newgrf_config.h"
#include "settings_type.h"
#include "smallmap_gui.h"
#include "strings_func.h"
#include "toolbar_gui.h"
#include "window_func.h"
#include "window_gui.h"
#include "widgets/newgrf_widget.h"
#include "table/strings.h"
#include "zoom_func.h"

#ifndef WITH_RUST
using OpenTTDWindowDesc = WindowDesc; // The candidate's name for the members, which a description of either language has.
#endif

/** The path of a source file below src/. */
[[maybe_unused]] static std::string_view BelowSrc(std::string_view path) { return path.substr(path.rfind("src/") + 4); }

/** A description with its source file, and a number that rises with its place there. */
struct Listed {
	OpenTTDWindowDesc *desc;
	std::string_view file;
	uint32_t place;
};

#ifdef WITH_RUST
static const LanguagePackHeader &Header(const LanguageMetadata &lang) { return lang.header; }
static std::string_view Key(const OpenTTDWindowDesc &desc) { return RustByteSpanView(desc.ini_key); }
static NWidgetCore *WidgetFromPos(NWidgetBase &root, int x, int y) { return static_cast<NWidgetCore *>(openttd_rust_nwidget_get_widget_from_pos(&root, x, y)); }
static void SetupSmallest(NWidgetBase &root, Window *w) { openttd_rust_nwidget_setup_smallest_size(&root, w); }

/** The descriptions of both languages. */
static std::vector<Listed> List()
{
	std::vector<Listed> list;
	for (const OpenTTDWindowDescEntry &entry : WindowDescs()) list.emplace_back(entry.desc, RustByteSpanView(entry.file), entry.place);
	return list;
}
#else
/** Defined in window.cpp; each description adds itself. */
extern std::vector<WindowDesc *> *_window_descs;

static const LanguagePackHeader &Header(const LanguageMetadata &lang) { return lang; }
static std::string_view Key(const OpenTTDWindowDesc &desc) { return desc.ini_key; }
static NWidgetCore *WidgetFromPos(NWidgetBase &root, int x, int y) { return root.GetWidgetFromPos(x, y); }
static void SetupSmallest(NWidgetBase &root, Window *w) { root.SetupSmallestSize(w); }

static std::vector<Listed> List()
{
	std::vector<Listed> list;
	for (WindowDesc *desc : *_window_descs) list.emplace_back(desc, BelowSrc(desc->source_location.file_name()), desc->source_location.line());
	return list;
}
#endif

/** The one layout whose widgets are printed instead of the digests of all; empty for the digests. */
static std::string _detail;
/** Whether the layout at hand is that one. */
static bool _is_detailed = false;
/** The description, scale and language of the layouts that follow. */
static std::string _context;

/** FNV-1a over numbers. */
struct Digest {
	uint64_t value = 0xCBF29CE484222325;

	void Add(int64_t number)
	{
		for (uint i = 0; i < 64; i += 8) this->value = (this->value ^ GB(number, i, 8)) * 0x100000001B3;
	}
};

/** All that the layout gives a widget. */
static std::vector<int64_t> Numbers(const NWidgetBase &wid)
{
	return {
		wid.type, wid.GetIndex(), wid.pos_x, wid.pos_y, wid.current_x, wid.current_y, wid.smallest_x, wid.smallest_y,
		wid.fill_x, wid.fill_y, wid.resize_x, wid.resize_y, wid.padding.left, wid.padding.top, wid.padding.right, wid.padding.bottom,
	};
}

/** Add a widget to a digest, or print it. */
static void Note(Digest &digest, const std::string &name, const NWidgetBase *wid)
{
	if (wid == nullptr) {
		digest.Add(-1);
		if (_is_detailed) fmt::print(stderr, "WIDGET {} none\n", name);
		return;
	}
	const std::vector<int64_t> n = Numbers(*wid);
	for (int64_t number : n) digest.Add(number);
	if (!_is_detailed) return;
	fmt::print(stderr, "WIDGET {} type {} id {} at {},{} size {}x{} smallest {}x{} fill {},{} resize {},{} padding {},{},{},{}\n",
		name, n[0], n[1], n[2], n[3], n[4], n[5], n[6], n[7], n[8], n[9], n[10], n[11], n[12], n[13], n[14], n[15]);
}

/** Print one layout of a window: its size, the widgets of its lookup, and those found by position and by type. */
static void Print(Window *w, const std::string &variant, const NWidgetMatrix *matrix = nullptr, const Scrollbar *sb = nullptr)
{
	const std::string name = fmt::format("{} {}", _context, variant);
	/* The other layouts are searched too, as a search moves the child of a matrix. */
	_is_detailed = _detail == name;
	NWidgetBase &root = *w->nested_root;

	Digest widgets;
	uint count = 0;
	uint sized = 0;
	for (const auto &[id, wid] : w->widget_lookup) {
		widgets.Add(id);
		Note(widgets, fmt::format("lookup {}", id), wid);
		count++;
		if (wid->current_x != 0 && wid->current_y != 0) sized++;
	}

	/* The first and the last points are outside of the window. */
	static constexpr int POINTS = 24;
	Digest found;
	uint hits = 0;
	for (int row = 0; row < POINTS; row++) {
		for (int column = 0; column < POINTS; column++) {
			const int x = column * (static_cast<int>(root.current_x) + 1) / (POINTS - 1) - 1;
			const int y = row * (static_cast<int>(root.current_y) + 1) / (POINTS - 1) - 1;
			const NWidgetCore *wid = WidgetFromPos(root, x, y);
			if (wid != nullptr) hits++;
			Note(found, fmt::format("point {},{}", x, y), wid);
			if (matrix == nullptr) continue;
			found.Add(matrix->GetCurrentElement());
			if (_is_detailed) fmt::print(stderr, "WIDGET point {},{} element {}\n", x, y, matrix->GetCurrentElement());
		}
	}
	for (WidgetType type : {WWT_PANEL, WWT_CAPTION, WWT_EDITBOX, NWID_VSCROLLBAR, NWID_VIEWPORT}) {
		Note(found, fmt::format("first {}", static_cast<int>(type)), root.GetWidgetOfType(type));
	}

	std::string rest;
	if (w->window_class == WC_GAME_OPTIONS && w->window_number == WN_GAME_OPTIONS_NEWGRF_STATE && !w->IsWidgetDisabled(WID_NS_FILTER)) {
		/* The lists of the NewGRF window stand side by side only when it is wide. A window that is read-only hides one of them. */
		const bool is_beside = w->GetWidget<NWidgetBase>(WID_NS_FILE_LIST)->pos_x != w->GetWidget<NWidgetBase>(WID_NS_AVAIL_LIST)->pos_x;
		rest = is_beside ? " columns 3" : " columns 2";
	}
	if (sb != nullptr) rest = fmt::format(" bar {} {} {}", sb->GetCount(), sb->GetCapacity(), sb->GetPosition());
	if (!_detail.empty() && !_is_detailed) return;
	fmt::print(stderr, "LAYOUT {} size {}x{} step {},{} widgets {} sized {} {:016x} hits {} {:016x}{}\n", name,
		root.current_x, root.current_y, root.resize_x, root.resize_y, count, sized, widgets.value, hits, found.value, rest);
}

/** A window of any description, which is never shown. */
struct LayoutWindow : Window {
	/** The one widget that fills in steps of several pixels. Two of them side by side may never fit, which the containers refuse. */
	WidgetID stepped = INVALID_WIDGET;

	LayoutWindow(OpenTTDWindowDesc &desc) : Window(desc)
	{
		this->window_class = desc.cls;
		this->window_number = INT32_MAX; // No window of the game has it.
		this->CreateNestedTree();
		this->nested_root->AdjustPaddingForZoom();
		std::vector<WidgetID> ids;
		for (const auto &[id, wid] : this->widget_lookup) {
			if (HasContents(wid->type)) ids.push_back(id);
		}
		if (!ids.empty()) this->stepped = ids[ids.size() / 2];
	}

	/** Whether a real window gives a widget of the type its size. */
	static bool HasContents(WidgetType type)
	{
		return type == WWT_PANEL || type == WWT_INSET || type == WWT_FRAME || type == WWT_MATRIX || type == WWT_EMPTY;
	}

	bool IsNewGRFInspectable() const override { return true; }

	/** Give the widgets that a real window sizes some size, and steps that differ between neighbours. */
	void UpdateWidgetSize(WidgetID widget, Dimension &size, const Dimension &padding, Dimension &fill, Dimension &resize) override
	{
		const WidgetType type = this->GetWidget<NWidgetBase>(widget)->type;
		if (HasContents(type)) {
			const uint id = widget;
			const Dimension content(ScaleGUITrad(9 + id * 7 % 40), ScaleGUITrad(5 + id * 5 % 23));
			size = maxdim(size, Dimension(content.width + padding.width, content.height + padding.height));
			fill = widget == this->stepped ? Dimension(5, 7) : Dimension(id % 5 != 4, id % 6 != 5);
			resize = Dimension((id + 1) % 7, (id + 3) % 8);
		} else if (type == NWID_MATRIX) {
			size.width += 2 * resize.width + padding.width;
			size.height += resize.height;
			fill = Dimension(1, 1);
		}
	}
};

/** Lay out a window anew at its smallest size. */
static void LayOutSmallest(Window *w)
{
	NWidgetBase &root = *w->nested_root;
	SetupSmallest(root, w);
	root.AssignSizePosition(ST_SMALLEST, 0, 0, root.smallest_x, root.smallest_y, _current_text_dir == TD_RTL);
}

/** The largest number of whole steps within a length, but one step at least. */
static uint WholeSteps(uint step, int length)
{
	if (step == 0) return 0;
	const uint scaled = ScaleGUITrad(length);
	return std::max(step, scaled - scaled % step);
}

/** Lay out a window larger than its smallest size. */
static void LayOutLarger(Window *w, int width, int height)
{
	NWidgetBase &root = *w->nested_root;
	root.AssignSizePosition(ST_RESIZE, 0, 0, root.smallest_x + WholeSteps(root.resize_x, width), root.smallest_y + WholeSteps(root.resize_y, height), _current_text_dir == TD_RTL);
}

struct Growth {
	int width;
	int height;
};
/** What the larger sizes add at a scale of 100%. The first is one step. */
static constexpr Growth GROWTHS[] = {{0, 0}, {61, 203}, {350, 90}, {997, 450}};
static constexpr Growth MIDDLE = GROWTHS[2];

/** Reads the number of planes, which the widget keeps to itself. */
struct Planes : NWidgetStacked {
	static size_t Count(const NWidgetStacked &stacked) { return (stacked.*(&Planes::children)).size(); }
};

/** The IDs of the widgets of a type. */
static std::vector<WidgetID> WidgetsOfType(const Window *w, WidgetType type)
{
	std::vector<WidgetID> ids;
	for (const auto &[id, wid] : w->widget_lookup) {
		if (wid->type == type) ids.push_back(id);
	}
	return ids;
}

/** Show each plane of each selection in turn, and each plane without a size. */
static void PrintPlanes(Window *w)
{
	for (WidgetID id : WidgetsOfType(w, NWID_SELECTION)) {
		NWidgetStacked *stacked = w->GetWidget<NWidgetStacked>(id);
		const int shown = stacked->shown_plane;
		std::vector<int> planes{SZSP_VERTICAL, SZSP_HORIZONTAL, SZSP_NONE};
		for (size_t plane = 0; plane < Planes::Count(*stacked); plane++) planes.push_back(static_cast<int>(plane));
		for (int plane : planes) {
			stacked->SetDisplayedPlane(plane);
			LayOutSmallest(w);
			Print(w, fmt::format("plane/{}/{}/smallest", id, plane));
			LayOutLarger(w, MIDDLE.width, MIDDLE.height);
			Print(w, fmt::format("plane/{}/{}/larger", id, plane));
		}
		stacked->SetDisplayedPlane(shown);
	}
}

/** Fill each matrix with some elements, with a scrollbar of either direction and without. */
static void PrintMatrices(Window *w)
{
	for (WidgetID id : WidgetsOfType(w, NWID_MATRIX)) {
		NWidgetMatrix *matrix = w->GetWidget<NWidgetMatrix>(id);
		matrix->SetPIP(2, 1, 5); // Right to left swaps the first and the last, which are equal in the original.
		for (WidgetType type : {WWT_EMPTY, NWID_VSCROLLBAR, NWID_HSCROLLBAR}) {
			std::unique_ptr<NWidgetBase> bar;
			if (type != WWT_EMPTY) bar = MakeNWidgets(std::array{NWidget(type, COLOUR_GREY, 0)}, nullptr);
			NWidgetScrollbar *sb = bar == nullptr ? nullptr : static_cast<NWidgetScrollbar *>(bar->GetWidgetOfType(type));
			matrix->SetScrollbar(sb);
			for (int count : {0, 1, 7, 40}) {
				for (bool is_larger : {false, true}) {
					matrix->SetClicked(-1);
					matrix->SetCount(count);
					LayOutSmallest(w);
					if (is_larger) LayOutLarger(w, MIDDLE.width, MIDDLE.height);
					const std::string name = fmt::format("matrix/{}/{}/{}/{}", id, static_cast<int>(type), count, is_larger ? "larger" : "smallest");
					Print(w, name, matrix, sb);
					if (sb == nullptr || count == 0) continue;
					/* A part of an element is scrolled out of view. */
					sb->SetPosition(ScaleGUITrad(13));
					Print(w, name + "/scrolled", matrix, sb);
					matrix->SetClicked(count - 1);
					Print(w, name + "/clicked", matrix, sb);
				}
			}
			matrix->SetClicked(-1);
			matrix->SetCount(0);
			matrix->SetScrollbar(nullptr);
		}
	}
}

/** Whether the containers of a window that have a spacing type are plain ones. The toolbars and the server list have a class of their own without spacing. */
static bool HasPlainContainers(const Window *w)
{
	return w->window_class != WC_MAIN_TOOLBAR && w->window_class != WC_NETWORK_WINDOW;
}

/**
 * Give each widget another padding on each side, and each container another space before and after its widgets.
 * In the original few have that, and no widget in a selection. A panel or a frame sets the padding of its content itself.
 */
static void PrintPadded(Window *w)
{
	std::set<NWidgetBase *> padded;
	for (const auto &[_, first] : w->widget_lookup) {
		/* Most containers have no ID, but a widget knows its parent. */
		for (NWidgetBase *wid = first; wid->parent != nullptr; wid = wid->parent) {
			if (!padded.insert(wid).second) continue;
			const uint8_t n = static_cast<uint8_t>(padded.size() % 4);
			const bool is_spaced = wid->type == NWID_HORIZONTAL || wid->type == NWID_HORIZONTAL_LTR || wid->type == NWID_VERTICAL;
			if (is_spaced && HasPlainContainers(w)) static_cast<NWidgetPIPContainer *>(wid)->SetPIP(n + 1, 3 - n, 7 - n);
			const WidgetType parent = wid->parent->type;
			if (parent != WWT_PANEL && parent != WWT_FRAME && parent != WWT_INSET) wid->SetPadding(n, 9 - n, 2 * n + 1, n + 1);
		}
	}
	LayOutSmallest(w);
	Print(w, "padded/smallest");
	LayOutLarger(w, MIDDLE.width, MIDDLE.height);
	Print(w, "padded/larger");
}

/** Replace the label with the version of the build, which differs between the games in its width. It has no ID, but it is below the middle of the title. */
static void ReplaceVersion(Window *w)
{
	NWidgetBase &root = *w->nested_root;
	for (int y = 0; y < static_cast<int>(root.current_y); y++) {
		NWidgetCore *wid = WidgetFromPos(root, root.current_x / 2, y);
		if (wid == nullptr || wid->GetString() != STR_ABOUT_VERSION) continue;
		wid->SetString(STR_ABOUT_ORIGINAL_COPYRIGHT);
		LayOutSmallest(w);
		return;
	}
}

/** Every layout of a description that needs no window of its own class. */
static void PrintDescription(OpenTTDWindowDesc &desc)
{
	LayoutWindow *w = new LayoutWindow(desc);
	LayOutSmallest(w);
	ReplaceVersion(w);
	Print(w, "smallest");
	for (const Growth &growth : GROWTHS) {
		LayOutLarger(w, growth.width, growth.height);
		Print(w, fmt::format("larger/{}x{}", growth.width, growth.height));
	}
	if (w->shade_select != nullptr) {
		w->shade_select->SetDisplayedPlane(SZSP_HORIZONTAL);
		LayOutSmallest(w);
		Print(w, "shaded");
		w->shade_select->SetDisplayedPlane(0);
	}
	PrintPlanes(w);
	PrintMatrices(w);
	PrintPadded(w);
	w->Close();
	Window::DeleteClosedWindows();
}

/** Resize a window that the game opened, and shade it if it can be. */
static void PrintOpened(Window *w, const std::string &name)
{
	if (w == nullptr) std::abort();
	Print(w, name + "smallest");
	for (const Growth &growth : GROWTHS) {
		const NWidgetBase &root = *w->nested_root;
		const int width = root.smallest_x + WholeSteps(root.resize_x, growth.width);
		const int height = root.smallest_y + WholeSteps(root.resize_y, growth.height);
		ResizeWindow(w, width - w->width, height - w->height, false);
		Print(w, fmt::format("{}larger/{}x{}", name, growth.width, growth.height));
	}
	if (w->shade_select != nullptr) {
		w->SetShaded(true);
		Print(w, name + "shaded");
	}
	w->Close();
	Window::DeleteClosedWindows();
}

/** The two windows with widgets that insist on their own class of window. */
static bool PrintOwnWindow(const OpenTTDWindowDesc &desc)
{
	if (Key(desc) == "smallmap") {
		ShowSmallMap();
		PrintOpened(FindWindowById(WC_SMALLMAP, 0), "");
		return true;
	}
	if (Key(desc) == "settings_newgrf") {
		for (bool is_editable : {true, false}) {
			ShowNewGRFSettings(is_editable, true, false, _grfconfig_newgame);
			PrintOpened(FindWindowById(WC_GAME_OPTIONS, WN_GAME_OPTIONS_NEWGRF_STATE), is_editable ? "" : "read-only/");
		}
		return true;
	}
	return false;
}

/** A description, by its source file and its place among those of the file. */
struct Described {
	OpenTTDWindowDesc *desc;
	std::string name;
};

static std::vector<Described> Descriptions()
{
	/* Writing the configuration sorts the original's list by another key. */
	std::vector<Listed> list = List();
	std::ranges::stable_sort(list, {}, [](const Listed &listed) { return std::pair(listed.file, listed.place); });
	std::vector<Described> described;
	std::map<std::string_view, uint> counts;
	for (const Listed &listed : list) described.emplace_back(listed.desc, fmt::format("{}#{}", listed.file, counts[listed.file]++));
	return described;
}

static void SetScale(int scale)
{
	_gui_scale_cfg = scale;
	AdjustGUIZoom(false);
	NWidgetLeaf::InvalidateDimensionCache();
	NWidgetScrollbar::InvalidateDimensionCache();
}

static void SetLanguage(std::string_view isocode)
{
	for (const LanguageMetadata &lang : _languages) {
		if (isocode == Header(lang).isocode && ReadLanguagePack(&lang)) return;
	}
	std::abort();
}

/** Print the digests of all layouts, or the widgets of the one that the arguments name. */
static bool WidgetLayoutScenario(std::span<std::string_view> args)
{
	if (args.size() != 1 && args.size() != 5) return false;
	if (args.size() == 5) _detail = fmt::format("{} {} {} {}", args[1], args[2], args[3], args[4]);

	const int old_scale = _gui_scale_cfg;
	const LanguageMetadata *old_language = _current_language;
	const uint old_toolbar_width = _toolbar_width;
	{
		AutoRestoreBackup developer_tools(_settings_client.gui.newgrf_developer_tools, false);
		const std::vector<Described> descriptions = Descriptions();
		for (std::string_view language : {"en_GB", "he_IL"}) {
			SetLanguage(language);
			for (int scale : {100, 200, 500}) {
				SetScale(scale);
				/* The debug button has a width only with these. */
				_settings_client.gui.newgrf_developer_tools = scale == 200;
				for (const auto &[desc, name] : descriptions) {
					_context = fmt::format("{} {} {}", name, language, scale);
					if (!_detail.empty() && !_detail.starts_with(_context + " ")) continue;
					if (!PrintOwnWindow(*desc)) PrintDescription(*desc);
				}
			}
		}
	}
	if (!ReadLanguagePack(old_language)) std::abort();
	SetScale(old_scale);
	_toolbar_width = old_toolbar_width;
	_detail.clear();
	_is_detailed = false;
	fmt::print(stderr, "LAYOUT complete\n");
	return true;
}

extern "C" void __real__Z22IConsoleStdLibRegisterv();
extern "C" void __wrap__Z22IConsoleStdLibRegisterv()
{
	__real__Z22IConsoleStdLibRegisterv();
	IConsole::CmdRegister("widget_layout_scenario", WidgetLayoutScenario);
}
