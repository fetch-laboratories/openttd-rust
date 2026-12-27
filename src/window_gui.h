/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file window_gui.h Functions, definitions and such used only by the GUI. */

#ifndef WINDOW_GUI_H
#define WINDOW_GUI_H

#include "tilehighlight_type.h"
#include "rust/viewport_ffi.h"
#include "vehiclelist.h"
#include "vehicle_type.h"
#include "viewport_type.h"
#include "company_type.h"
#include "tile_type.h"
#include "widget_type.h"
#include "string_type.h"
#include "abi-record-gfx_text.h"
#include "abi-record-window_preferences.h"
#include "rust/byte_span_ffi.h"
#include "rust/window_func_ffi.h"

/**
 * Flags to describe the look of the frame
 */
enum class FrameFlag : uint8_t {
	Transparent, ///< Makes the background transparent if set
	BorderOnly, ///< Draw border only, no background
	Lowered, ///< If set the frame is lowered and the background colour brighter (ie. buttons when pressed)
	Darkened, ///< If set the background is darker, allows for lowered frames with normal background colour when used with FrameFlag::Lowered (ie. dropdown boxes)
};
using FrameFlags = EnumBitSet<FrameFlag, uint8_t>;

class WidgetDimensions {
public:
	RectPadding imgbtn;        ///< Padding around image button image.
	RectPadding inset;         ///< Padding inside inset container.
	RectPadding vscrollbar;    ///< Padding inside vertical scrollbar buttons.
	RectPadding hscrollbar;    ///< Padding inside horizontal scrollbar buttons.
	RectPadding bevel;         ///< Bevel thickness, affected by "scaled bevels" game option.
	RectPadding fullbevel;     ///< Always-scaled bevel thickness.
	RectPadding framerect;     ///< Standard padding inside many panels.
	RectPadding frametext;     ///< Padding inside frame with text.
	RectPadding matrix;        ///< Padding of WWT_MATRIX items.
	RectPadding shadebox;      ///< Padding around image in shadebox widget.
	RectPadding stickybox;     ///< Padding around image in stickybox widget.
	RectPadding debugbox;      ///< Padding around image in debugbox widget.
	RectPadding defsizebox;    ///< Padding around image in defsizebox widget.
	RectPadding resizebox;     ///< Padding around image in resizebox widget.
	RectPadding closebox;      ///< Padding around image in closebox widget.
	RectPadding captiontext;   ///< Padding for text within caption widget.
	RectPadding dropdowntext;  ///< Padding of drop down list item.
	RectPadding dropdownlist;  ///< Padding of complete drop down list.
	RectPadding modalpopup;    ///< Spacing for popup warning/information windows.
	RectPadding picker;        ///< Padding for a picker (dock, station, etc) window.
	RectPadding sparse;        ///< Padding used for 'sparse' widget window, usually containing multiple frames.
	RectPadding sparse_resize; ///< Padding used for a resizeable 'sparse' widget window, usually containing multiple frames.

	int vsep_picker;          ///< Vertical spacing of picker-window widgets.
	int vsep_normal;          ///< Normal vertical spacing.
	int vsep_sparse;          ///< Normal vertical spacing for 'sparse' widget window.
	int vsep_wide;            ///< Wide vertical spacing.
	int hsep_normal;          ///< Normal horizontal spacing.
	int hsep_wide;            ///< Wide horizontal spacing.
	int hsep_indent;          ///< Width of indentation for tree layouts.

	static const WidgetDimensions unscaled; ///< Unscaled widget dimensions.
	static WidgetDimensions &scaled;        ///< Widget dimensions scaled for current zoom level.

	static constexpr float ASPECT_LOCATION = 12.f / 14.f;
	static constexpr float ASPECT_RENAME = 12.f / 14.f;
	static constexpr float ASPECT_TOGGLE_SIZE = 12.f / 14.f;
	static constexpr float ASPECT_LEFT_RIGHT_BUTTON = 8.f / 12.f;
	static constexpr float ASPECT_UP_DOWN_BUTTON = 11.f / 12.f;
	static constexpr float ASPECT_VEHICLE_ICON = 15.f / 12.f;
	static constexpr float ASPECT_VEHICLE_FLAG = 11.f / 12.f;
};

inline constexpr WidgetDimensions WidgetDimensions::unscaled = {
	.imgbtn        = { .left =  1, .top =  1, .right =  1, .bottom =  1},
	.inset         = { .left =  2, .top =  1, .right =  2, .bottom =  1},
	.vscrollbar    = { .left =  2, .top =  3, .right =  2, .bottom =  3},
	.hscrollbar    = { .left =  3, .top =  2, .right =  3, .bottom =  2},
	.bevel         = { .left =  1, .top =  1, .right =  1, .bottom =  1},
	.fullbevel     = { .left =  1, .top =  1, .right =  1, .bottom =  1},
	.framerect     = { .left =  2, .top =  1, .right =  2, .bottom =  1},
	.frametext     = { .left =  6, .top =  6, .right =  6, .bottom =  6},
	.matrix        = { .left =  2, .top =  3, .right =  2, .bottom =  1},
	.shadebox      = { .left =  2, .top =  3, .right =  2, .bottom =  3},
	.stickybox     = { .left =  2, .top =  3, .right =  2, .bottom =  3},
	.debugbox      = { .left =  2, .top =  3, .right =  2, .bottom =  3},
	.defsizebox    = { .left =  2, .top =  3, .right =  2, .bottom =  3},
	.resizebox     = { .left =  2, .top =  2, .right =  2, .bottom =  2},
	.closebox      = { .left =  2, .top =  2, .right =  1, .bottom =  2},
	.captiontext   = { .left =  2, .top =  2, .right =  2, .bottom =  2},
	.dropdowntext  = { .left =  2, .top =  1, .right =  2, .bottom =  1},
	.dropdownlist  = { .left =  1, .top =  2, .right =  1, .bottom =  2},
	.modalpopup    = { .left = 20, .top = 10, .right = 20, .bottom = 10},
	.picker        = { .left =  3, .top =  3, .right =  3, .bottom =  3},
	.sparse        = { .left = 10, .top =  8, .right = 10, .bottom =  8},
	.sparse_resize = { .left = 10, .top =  8, .right = 10, .bottom =  0},
	.vsep_picker   = 1,
	.vsep_normal   = 2,
	.vsep_sparse   = 4,
	.vsep_wide     = 8,
	.hsep_normal   = 2,
	.hsep_wide     = 6,
	.hsep_indent   = 10,
};

extern "C" WidgetDimensions _widget_dimensions_scaled; ///< Rust owns it, and scales it in #SetupWidgetDimensions.
inline constexpr WidgetDimensions &WidgetDimensions::scaled = _widget_dimensions_scaled;

/* widget.cpp */
/** Draw a frame between the given edges, in the given colours; the flags control how it looks. */
inline void DrawFrameRect(int left, int top, int right, int bottom, Colours colour, FrameFlags flags) { openttd_rust_draw_frame_rect(left, top, right, bottom, colour, flags.base()); }

inline void DrawFrameRect(const Rect &r, Colours colour, FrameFlags flags)
{
	DrawFrameRect(r.left, r.top, r.right, r.bottom, colour, flags);
}

/** Draw a caption bar in the colour of the window, whose 'owner' may give it another one. */
inline void DrawCaption(const Rect &r, Colours colour, Owner owner, TextColour text_colour, std::string_view str, StringAlignment align, FontSize fs)
{
	const TextStyle style{text_colour, align, false, fs};
	openttd_rust_draw_caption(&r, colour, owner.base(), {reinterpret_cast<const uint8_t *>(str.data()), str.size()}, &style);
}

/** How do we the window to be placed? */
enum WindowPosition : uint8_t {
	WDP_MANUAL,        ///< Manually align the window (so no automatic location finding)
	WDP_AUTO,          ///< Find a place automatically
	WDP_CENTER,        ///< Center the window
	WDP_ALIGN_TOOLBAR, ///< Align toward the toolbar
};

/**
 * Window default widget/window handling flags
 */
enum class WindowDefaultFlag : uint8_t {
	Construction, ///< This window is used for construction; close it whenever changing company.
	Modal, ///< The window is a modal child of some other window, meaning the parent is 'inactive'
	NoFocus, ///< This window won't get focus/make any other window lose focus when click
	NoClose, ///< This window can't be interactively closed
};
using WindowDefaultFlags = EnumBitSet<WindowDefaultFlag, uint8_t>;

/**
 * Compute the position of the top-left corner of a window to be opened right under the toolbar.
 * @param window_width the width of the window to get the position for.
 * @return Coordinate of the top-left corner of the new window.
 */
inline Point GetToolbarAlignedWindowPosition(int window_width)
{
	Point pt;
	openttd_rust_get_toolbar_aligned_window_position(window_width, pt);
	return pt;
}

/**
 * Compute the position of the construction toolbars.
 * @param window_width the width of the toolbar to get the position for.
 * @return Coordinate of the top-left corner of the new toolbar.
 */
inline Point AlignInitialConstructionToolbar(int window_width)
{
	Point pt;
	openttd_rust_align_initial_construction_toolbar(window_width, pt);
	return pt;
}

struct HotkeyList;
struct OpenTTDHotkeyList;

struct WindowDesc;
#include "abi-record-window_desc.h"
extern "C" {
int16_t OPENTTD_RUST_CALL openttd_rust_window_desc_get_default_height(const OpenTTDWindowDesc *desc);
int16_t OPENTTD_RUST_CALL openttd_rust_window_desc_get_default_width(const OpenTTDWindowDesc *desc);
void OPENTTD_RUST_CALL openttd_rust_window_desc_load_from_config();
void OPENTTD_RUST_CALL openttd_rust_window_desc_register(WindowDesc *desc, OpenTTDByteSpan file);
void OPENTTD_RUST_CALL openttd_rust_window_desc_save_to_config();
void OPENTTD_RUST_CALL openttd_rust_window_desc_unregister(WindowDesc *desc);
const RustVector<OpenTTDWindowDescEntry> *OPENTTD_RUST_CALL openttd_rust_window_descs(); ///< List of the descriptions of both languages, valid until the next call.
}

/**
 * High level window description. Rust defines its members and has the list of all.
 */
struct WindowDesc : OpenTTDWindowDesc {

	WindowDesc(WindowPosition default_pos, std::string_view ini_key, int16_t def_width_trad, int16_t def_height_trad,
			WindowClass window_class, WindowClass parent_class, WindowDefaultFlags flags,
			const std::span<const NWidgetPart> nwid_parts, HotkeyList *hotkeys = nullptr,
			const std::source_location location = std::source_location::current());

	~WindowDesc() { openttd_rust_window_desc_unregister(this); }

	static void LoadFromConfig() { openttd_rust_window_desc_load_from_config(); }
	static void SaveToConfig() { openttd_rust_window_desc_save_to_config(); }

private:
	/**
	 * Delete copy constructor to prevent compilers from
	 * copying the structure, which fails due to the list of descriptions.
	 */
	WindowDesc(const WindowDesc &) = delete;
	WindowDesc& operator=(const WindowDesc &) = delete;
};

/**
 * List of the descriptions of windows. Those of C++ register themselves, and those of Rust stand in RUST_WINDOW_DESCS (window/desc.rs).
 * @return The descriptions, each with its source file and its place there. They are valid until the next call.
 */
inline std::span<const OpenTTDWindowDescEntry> WindowDescs()
{
	const RustVector<OpenTTDWindowDescEntry> &descs = *openttd_rust_window_descs();
	return {descs.begin(), descs.end()};
}

/** State of a sort direction button. */
enum SortButtonState : uint8_t {
	SBS_OFF,  ///< Do not sort (with this button).
	SBS_DOWN, ///< Sort ascending.
	SBS_UP,   ///< Sort descending.
};

/**
 * Window flags.
 */
enum class WindowFlag : uint8_t {
	Timeout,          ///< Window timeout counter.

	Dragging,         ///< Window is being dragged.
	SizingRight,      ///< Window is being resized towards the right.
	SizingLeft,       ///< Window is being resized towards the left.

	Sticky,           ///< Window is made sticky by user
	DisableVpScroll,  ///< Window does not do autoscroll, @see HandleAutoscroll().
	WhiteBorder,      ///< Window white border counter bit mask.
	Highlighted,      ///< Window has a widget that has a highlight.
	Centred,          ///< Window is centered and shall stay centered after ReInit.
};
using WindowFlags = EnumBitSet<WindowFlag, uint16_t>;

static const int TIMEOUT_DURATION = 7; ///< The initial timeout value for WindowFlag::Timeout.
static const int WHITE_BORDER_DURATION = 3; ///< The initial timeout value for WindowFlag::WhiteBorder.

/**
 * Data structure for a window viewport.
 * A viewport is either following a vehicle (its id in then in #follow_vehicle), or it aims to display a specific
 * location #dest_scrollpos_x, #dest_scrollpos_y (#follow_vehicle is then #VehicleID::Invalid()).
 * The actual location being shown is #scrollpos_x, #scrollpos_y.
 * @see InitializeViewport(), UpdateViewportPosition(), UpdateViewportCoordinates().
 */
struct ViewportData : Viewport {
	void CancelFollow(const Window &viewport_window);
};

struct QueryString;

/* misc_gui.cpp */
enum TooltipCloseCondition : uint8_t {
	TCC_RIGHT_CLICK,
	TCC_HOVER,
	TCC_NONE,
	TCC_EXIT_VIEWPORT,
};

#include "abi-record-querystring.h"
struct QueryStrings;
extern "C" QueryString **OPENTTD_RUST_CALL openttd_rust_window_query_string(QueryStrings *querystrings, WidgetID index);

/** QueryString associated to WWT_EDITBOX widgets, sorted by widget ID. Only Rust adds and removes entries. */
struct QueryStrings : RustVector<OpenTTDQueryStringEntry> {
	/**
	 * Get the place of a query string, which is added if there is none.
	 * @param index The index of the edit box.
	 * @return The place, valid until the next one is added.
	 */
	QueryString *&operator[](WidgetID index) { return *openttd_rust_window_query_string(this, index); }

	/**
	 * Find the entry of an edit box.
	 * @param index The index of the edit box.
	 * @return The entry, or end() if there is none.
	 */
	const OpenTTDQueryStringEntry *find(WidgetID index) const { return std::ranges::find(this->begin(), this->end(), index, &OpenTTDQueryStringEntry::first); }

	/** Count the entries of an edit box, which are one or none. */
	size_t count(WidgetID index) const { return this->find(index) != this->end() ? 1 : 0; }
};

/* The record of a window, from the types above, and the ends of the list of windows. */
#include "abi-record-window.h"
#include "abi-record-window_list.h"
extern "C" OpenTTDWindowList _window_list; ///< List of windows opened at the screen, linked in the windows from the back to the front.

/**
 * Data structure for an opened window. Rust defines the members that it reads or writes, in the record.
 */
struct Window : OpenTTDWindow {
private:
	static const OpenTTDWindowHandler handler_table; ///< The callbacks of every C++ window.
	friend bool CheckAbi_window();

protected:
	/**
	 * Set the position and smallest size of the window.
	 * @param x          Offset in pixels from the left of the screen of the new window.
	 * @param y          Offset in pixels from the top of the screen of the new window.
	 * @param sm_width   Smallest width in pixels of the window.
	 * @param sm_height  Smallest height in pixels of the window.
	 */
	void InitializePositionSize(int x, int y, int sm_width, int sm_height)
	{
		this->left = x;
		this->top = y;
		this->width = sm_width;
		this->height = sm_height;
	}

	/**
	 * Resize window towards the default size.
	 * @param def_width default width in pixels of the window
	 * @param def_height default height in pixels of the window
	 * @param allow_resize Set if resizing is permitted.
	 */
	virtual void FindWindowPlacementAndResize(int def_width, int def_height, bool allow_resize) { openttd_rust_window_base_find_window_placement_and_resize(this, def_width, def_height, allow_resize); }

	/* Protected to prevent deletion anywhere outside Window::DeleteClosedWindows(). */
	virtual ~Window();

public:
	Window(OpenTTDWindowDesc &desc);

	/**
	 * Helper allocation function to disallow something.
	 * Don't allow arrays; arrays of Windows are pointless as you need
	 * to destruct them all at the same time too, which is kinda hard.
	 * @param size the amount of space not to allocate
	 */
	inline void *operator new[](size_t size) = delete;

	template <class NWID>
	inline const NWID *GetWidget(WidgetID widnum) const;
	template <class NWID>
	inline NWID *GetWidget(WidgetID widnum);

	inline const Scrollbar *GetScrollbar(WidgetID widnum) const;
	inline Scrollbar *GetScrollbar(WidgetID widnum);

	/**
	 * Return the querystring associated to a editbox.
	 * @param widnum Editbox widget index
	 * @return QueryString or nullptr.
	 */
	const QueryString *GetQueryString(WidgetID widnum) const
	{
		auto query = this->querystrings.find(widnum);
		return query != this->querystrings.end() ? query->second : nullptr;
	}

	/**
	 * Return the querystring associated to a editbox.
	 * @param widnum Editbox widget index
	 * @return QueryString or nullptr.
	 */
	QueryString *GetQueryString(WidgetID widnum)
	{
		auto query = this->querystrings.find(widnum);
		return query != this->querystrings.end() ? query->second : nullptr;
	}

	virtual const struct Textbuf *GetFocusedTextbuf() const;
	virtual Point GetCaretPosition() const;
	virtual Rect GetTextBoundingRect(size_t from, size_t to) const;
	virtual ptrdiff_t GetTextCharacterAtPosition(const Point &pt) const;

	/**
	 * Perform complete initialization of the #Window with nested widgets, to allow use.
	 * @param number Number of the new window.
	 */
	void InitNested(WindowNumber number = 0) { openttd_rust_window_init_nested(this, number); }

	/** Perform the first part of the initialization of a nested widget tree: construct it, and fill the #widget_lookup. */
	void CreateNestedTree() { openttd_rust_window_create_nested_tree(this); }

	/**
	 * Perform the second part of the initialization of a nested widget tree.
	 * @param window_number Number of the new window.
	 */
	void FinishInitNested(WindowNumber window_number = 0) { openttd_rust_window_finish_init_nested(this, window_number); }

	/**
	 * Set the timeout flag of the window and initiate the timer.
	 */
	inline void SetTimeout()
	{
		this->flags.Set(WindowFlag::Timeout);
		this->timeout_timer = TIMEOUT_DURATION;
	}

	/**
	 * Set the timeout flag of the window and initiate the timer.
	 */
	inline void SetWhiteBorder()
	{
		this->flags.Set(WindowFlag::WhiteBorder);
		this->white_border_timer = WHITE_BORDER_DURATION;
	}

	/** Disable the highlighted status of all widgets. */
	void DisableAllWidgetHighlight() { openttd_rust_window_disable_all_widget_highlight(this); }

	/**
	 * Sets the highlighted status of a widget.
	 * @param widget_index index of this widget in the window
	 * @param highlighted_colour Colour of highlight, or TC_INVALID to disable.
	 */
	void SetWidgetHighlight(WidgetID widget_index, TextColour highlighted_colour) { openttd_rust_window_set_widget_highlight(this, widget_index, highlighted_colour); }

	inline bool IsWidgetHighlighted(WidgetID widget_index) const;

	/**
	 * Sets the enabled/disabled status of a widget.
	 * By default, widgets are enabled.
	 * On certain conditions, they have to be disabled.
	 * @param widget_index index of this widget in the window
	 * @param disab_stat status to use ie: disabled = true, enabled = false
	 */
	inline void SetWidgetDisabledState(WidgetID widget_index, bool disab_stat)
	{
		NWidgetCore *nwid = this->GetWidget<NWidgetCore>(widget_index);
		if (nwid != nullptr) nwid->SetDisabled(disab_stat);
	}

	/**
	 * Sets a widget to disabled.
	 * @param widget_index index of this widget in the window
	 */
	inline void DisableWidget(WidgetID widget_index)
	{
		SetWidgetDisabledState(widget_index, true);
	}

	/**
	 * Sets a widget to Enabled.
	 * @param widget_index index of this widget in the window
	 */
	inline void EnableWidget(WidgetID widget_index)
	{
		SetWidgetDisabledState(widget_index, false);
	}

	/**
	 * Gets the enabled/disabled status of a widget.
	 * @param widget_index index of this widget in the window
	 * @return status of the widget ie: disabled = true, enabled = false
	 */
	inline bool IsWidgetDisabled(WidgetID widget_index) const
	{
		return this->GetWidget<NWidgetCore>(widget_index)->IsDisabled();
	}

	/**
	 * Check if given widget is focused within this window
	 * @param widget_index : index of the widget in the window to check
	 * @return true if given widget is the focused window in this window
	 */
	inline bool IsWidgetFocused(WidgetID widget_index) const
	{
		return this->nested_focus != nullptr && this->nested_focus->GetIndex() == widget_index;
	}

	/**
	 * Check if given widget has user input focus. This means that both the window
	 * has focus and that the given widget has focus within the window.
	 * @param widget_index : index of the widget in the window to check
	 * @return true if given widget is the focused window in this window and this window has focus
	 */
	inline bool IsWidgetGloballyFocused(WidgetID widget_index) const
	{
		return _focused_window == this && IsWidgetFocused(widget_index);
	}

	/**
	 * Sets the lowered/raised status of a widget.
	 * @param widget_index index of this widget in the window
	 * @param lowered_stat status to use ie: lowered = true, raised = false
	 */
	inline void SetWidgetLoweredState(WidgetID widget_index, bool lowered_stat)
	{
		this->GetWidget<NWidgetCore>(widget_index)->SetLowered(lowered_stat);
	}

	/**
	 * Invert the lowered/raised  status of a widget.
	 * @param widget_index index of this widget in the window
	 */
	inline void ToggleWidgetLoweredState(WidgetID widget_index)
	{
		bool lowered_state = this->GetWidget<NWidgetCore>(widget_index)->IsLowered();
		this->GetWidget<NWidgetCore>(widget_index)->SetLowered(!lowered_state);
	}

	/**
	 * Marks a widget as lowered.
	 * @param widget_index index of this widget in the window
	 */
	inline void LowerWidget(WidgetID widget_index)
	{
		SetWidgetLoweredState(widget_index, true);
	}

	/**
	 * Marks a widget as raised.
	 * @param widget_index index of this widget in the window
	 */
	inline void RaiseWidget(WidgetID widget_index)
	{
		SetWidgetLoweredState(widget_index, false);
	}

	/**
	 * Marks a widget as raised and dirty (redraw), when it is marked as lowered.
	 * @param widget_index index of this widget in the window
	 */
	inline void RaiseWidgetWhenLowered(WidgetID widget_index)
	{
		if (this->IsWidgetLowered(widget_index)) {
			this->RaiseWidget(widget_index);
			this->SetWidgetDirty(widget_index);
		}
	}

	/**
	 * Gets the lowered state of a widget.
	 * @param widget_index index of this widget in the window
	 * @return status of the widget ie: lowered = true, raised= false
	 */
	inline bool IsWidgetLowered(WidgetID widget_index) const
	{
		return this->GetWidget<NWidgetCore>(widget_index)->IsLowered();
	}

	/** Makes no widget on this window have focus. The function however doesn't change which window has focus. */
	void UnfocusFocusedWidget() { openttd_rust_window_unfocus_focused_widget(this); }

	/**
	 * Set focus within this window to the given widget. The function however doesn't change which window has focus.
	 * @param widget_index Index of the widget in the window to set the focus to.
	 * @return Focus has changed.
	 */
	bool SetFocusedWidget(WidgetID widget_index) { return openttd_rust_window_set_focused_widget(this, widget_index) != 0; }

	EventState HandleEditBoxKey(WidgetID wid, char32_t key, uint16_t keycode);
	virtual void InsertTextString(WidgetID wid, std::string_view str, bool marked, std::optional<size_t> caret, std::optional<size_t> insert_location, std::optional<size_t> replacement_end);

	void HandleButtonClick(WidgetID widget);
	int GetRowFromWidget(int clickpos, WidgetID widget, int padding, int line_height = -1) const { return openttd_rust_window_get_row_from_widget(this, clickpos, widget, padding, line_height); }

	/**
	 * Raise the buttons of the window.
	 * @param autoraise Raise only the push buttons of the window.
	 */
	void RaiseButtons(bool autoraise = false) { openttd_rust_window_raise_buttons(this, autoraise); }

	/**
	 * Sets the enabled/disabled status of a list of widgets.
	 * By default, widgets are enabled.
	 * On certain conditions, they have to be disabled.
	 * @param disab_stat status to use ie: disabled = true, enabled = false
	 * @param widgets list of widgets
	 */
	template <typename... Args>
	void SetWidgetsDisabledState(bool disab_stat, Args... widgets)
	{
		(SetWidgetDisabledState(widgets, disab_stat), ...);
	}

	/**
	 * Sets the lowered/raised status of a list of widgets.
	 * @param lowered_stat status to use ie: lowered = true, raised = false
	 * @param widgets list of widgets
	 */
	template <typename... Args>
	void SetWidgetsLoweredState(bool lowered_stat, Args... widgets)
	{
		(SetWidgetLoweredState(widgets, lowered_stat), ...);
	}

	/**
	 * Raises the widgets and sets widgets dirty that are lowered.
	 * @param widgets list of widgets
	 */
	template <typename... Args>
	void RaiseWidgetsWhenLowered(Args... widgets)
	{
		(this->RaiseWidgetWhenLowered(widgets), ...);
	}

	/**
	 * Invalidate a widget, i.e. mark it as being changed and in need of redraw.
	 * @param widget_index the widget to redraw.
	 */
	void SetWidgetDirty(WidgetID widget_index) const { openttd_rust_window_set_widget_dirty(this, widget_index); }

	/** Paint all widgets of a window. */
	void DrawWidgets() const { openttd_rust_window_draw_widgets(this); }

	/**
	 * Draw a sort button's up or down arrow symbol.
	 * @param widget Sort button widget
	 * @param state State of sort button
	 */
	void DrawSortButtonState(WidgetID widget, SortButtonState state) const { openttd_rust_window_draw_sort_button_state(this, widget, state); }

	/**
	 * Get width of up/down arrow of sort button state.
	 * @return Width of space required by sort button arrow.
	 */
	static int SortButtonWidth() { return NWidgetScrollbar::GetVerticalDimension().width + 1; }

	/**
	 * Find the Window whose parent pointer points to this window
	 * @param wc Window class of the window to find; #WC_INVALID if class does not matter
	 * @return a Window pointer that is the child of this window, or \c nullptr otherwise
	 */
	Window *FindChildWindow(WindowClass wc = WC_INVALID) const { return openttd_rust_window_find_child_window(this, wc); }

	/**
	 * Close all children a window might have in a head-recursive manner
	 * @param wc Window class of the window to remove; #WC_INVALID if class does not matter
	 */
	void CloseChildWindows(WindowClass wc = WC_INVALID) const { openttd_rust_window_close_child_windows(this, wc); }

	/**
	 * Close all children a window might have in a head-recursive manner
	 * @param wc Window class of the window to remove.
	 * @param number Window number of the window to remove.
	 */
	void CloseChildWindowById(WindowClass wc, WindowNumber number) const { openttd_rust_window_close_child_window_by_id(this, wc, number); }

	/** Hide the window and all its child windows, and mark them for a later deletion. */
	virtual void Close([[maybe_unused]] int data = 0) { openttd_rust_window_base_close(this); }

	/** Delete all closed windows. */
	static void DeleteClosedWindows() { openttd_rust_delete_closed_windows(); }

	/** Mark entire window as dirty (in need of re-paint) */
	void SetDirty() const { openttd_rust_window_set_dirty(this); }
	/**
	 * Re-initialize a window, and optionally change its size.
	 * @param rx Horizontal resize of the window.
	 * @param ry Vertical resize of the window.
	 * @param reposition If set, reposition the window to default location.
	 * @note For just resizing the window, use #ResizeWindow instead.
	 */
	void ReInit(int rx = 0, int ry = 0, bool reposition = false) { openttd_rust_window_re_init(this, rx, ry, reposition); }

	/** Is window shaded currently? */
	inline bool IsShaded() const
	{
		return this->shade_select != nullptr && this->shade_select->shown_plane == SZSP_HORIZONTAL;
	}

	/**
	 * Set the shaded state of the window to \a make_shaded.
	 * @param make_shaded If \c true, shade the window (roll up until just the title bar is visible), else unshade/unroll the window to its original size.
	 */
	void SetShaded(bool make_shaded) { openttd_rust_window_set_shaded(this, make_shaded); }

	/** Mark this window as resized and in need of OnResize() event. */
	void ScheduleResize() { this->scheduled_resize = true; }

	/**
	 * Mark this window's data as invalid (in need of re-computing)
	 * @param data The data to invalidate with
	 * @param gui_scope Whether the function is called from GUI scope.
	 */
	void InvalidateData(int data = 0, bool gui_scope = true) { openttd_rust_window_invalidate_data(this, data, gui_scope); }

	/*** Event handling ***/

	/**
	 * Notification that the nested widget tree gets initialized. The event can be used to perform general computations.
	 * @note #nested_root and/or #widget_lookup (normally accessed via #GetWidget()) may not exist during this call.
	 */
	virtual void OnInit() { }


	/**
	 * Compute the initial position of the window.
	 * @param sm_width      Smallest width of the window.
	 * @param sm_height     Smallest height of the window.
	 * @param window_number The window number of the new window.
	 * @return Initial position of the top-left corner of the window.
	 */
	virtual Point OnInitialPosition(int16_t sm_width, int16_t sm_height, int window_number)
	{
		Point pt;
		openttd_rust_window_base_on_initial_position(this, sm_width, sm_height, window_number, pt);
		return pt;
	}

	/**
	 * The window must be repainted.
	 * @note This method should not change any state, it should only use drawing functions.
	 */
	virtual void OnPaint()
	{
		this->DrawWidgets();
	}

	/**
	 * Draw the contents of a nested widget.
	 * @param r      Rectangle occupied by the widget.
	 * @param widget Number of the widget to draw.
	 * @note This method may not change any state, it may only use drawing functions.
	 */
	virtual void DrawWidget([[maybe_unused]] const Rect &r, [[maybe_unused]] WidgetID widget) const {}

	/**
	 * Update size and resize step of a widget in the window.
	 * After retrieval of the minimal size and the resize-steps of a widget, this function is called to allow further refinement,
	 * typically by computing the real maximal size of the content. Afterwards, \a size is taken to be the minimal size of the widget
	 * and \a resize is taken to contain the resize steps. For the convenience of the callee, \a padding contains the amount of
	 * padding between the content and the edge of the widget. This should be added to the returned size.
	 * @param widget  Widget number.
	 * @param[in,out] size Size of the widget.
	 * @param padding Recommended amount of space between the widget content and the widget edge.
	 * @param[in,out] fill Fill step of the widget.
	 * @param[in,out] resize Resize step of the widget.
	 */
	virtual void UpdateWidgetSize([[maybe_unused]] WidgetID widget, [[maybe_unused]] Dimension &size, [[maybe_unused]] const Dimension &padding, [[maybe_unused]] Dimension &fill, [[maybe_unused]] Dimension &resize) {}

	/**
	 * Get the raw string for a widget.
	 * Calls to this function are also made during initialization to measure the size (that is as part of #InitNested()), during drawing,
	 * and while re-initializing the window. Only for widgets that render text initializing is requested.
	 * @param widget Widget number.
	 * @param stringid StringID assigned to widget.
	 * @returns raw string to display.
	 */
	virtual std::string GetWidgetString([[maybe_unused]] WidgetID widget, StringID stringid) const;

	/**
	 * The window has gained focus.
	 */
	virtual void OnFocus() { openttd_rust_window_base_on_focus(this); }

	/**
	 * The window has lost focus.
	 * @param closing True iff the window has lost focus in the process of closing.
	 */
	virtual void OnFocusLost([[maybe_unused]] bool closing) { openttd_rust_window_base_on_focus_lost(this); }

	/**
	 * A key has been pressed.
	 * @param key     the Unicode value of the key.
	 * @param keycode the untranslated key code including shift state.
	 * @return #ES_HANDLED if the key press has been handled and no other
	 *         window should receive the event.
	 */
	virtual EventState OnKeyPress([[maybe_unused]] char32_t key, [[maybe_unused]] uint16_t keycode) { return ES_NOT_HANDLED; }

	/**
	 * A hotkey has been pressed.
	 * @param hotkey  Hotkey index, by default a widget index of a button or editbox.
	 * @return #ES_HANDLED if the key press has been handled, and the hotkey is not unavailable for some reason.
	 */
	virtual EventState OnHotkey(int hotkey) { return openttd_rust_window_base_on_hotkey(this, hotkey); }

	/**
	 * The state of the control key has changed
	 * @return #ES_HANDLED if the change has been handled and no other
	 *         window should receive the event.
	 */
	virtual EventState OnCTRLStateChange() { return ES_NOT_HANDLED; }


	/**
	 * A click with the left mouse button has been made on the window.
	 * @param pt     the point inside the window that has been clicked.
	 * @param widget the clicked widget.
	 * @param click_count Number of fast consecutive clicks at same position
	 */
	virtual void OnClick([[maybe_unused]] Point pt, [[maybe_unused]] WidgetID widget, [[maybe_unused]] int click_count) {}

	/**
	 * A click with the right mouse button has been made on the window.
	 * @param pt     the point inside the window that has been clicked.
	 * @param widget the clicked widget.
	 * @return true if the click was actually handled, i.e. do not show a
	 *         tooltip if tooltip-on-right-click is enabled.
	 */
	virtual bool OnRightClick([[maybe_unused]] Point pt, [[maybe_unused]] WidgetID widget) { return false; }

	/**
	 * The mouse is hovering over a widget in the window, perform an action for it.
	 * @param pt     The point where the mouse is hovering.
	 * @param widget The widget where the mouse is hovering.
	 */
	virtual void OnHover([[maybe_unused]] Point pt, [[maybe_unused]] WidgetID widget) {}

	/**
	 * Event to display a custom tooltip.
	 * @param pt     The point where the mouse is located.
	 * @param widget The widget where the mouse is located.
	 * @return True if the event is handled, false if it is ignored.
	 */
	virtual bool OnTooltip([[maybe_unused]] Point pt, [[maybe_unused]] WidgetID widget, [[maybe_unused]] TooltipCloseCondition close_cond) { return false; }

	/**
	 * An 'object' is being dragged at the provided position, highlight the target if possible.
	 * @param pt     The point inside the window that the mouse hovers over.
	 * @param widget The widget the mouse hovers over.
	 */
	virtual void OnMouseDrag([[maybe_unused]] Point pt, [[maybe_unused]] WidgetID widget) {}

	/**
	 * A dragged 'object' has been released.
	 * @param pt     the point inside the window where the release took place.
	 * @param widget the widget where the release took place.
	 */
	virtual void OnDragDrop([[maybe_unused]] Point pt, [[maybe_unused]] WidgetID widget) {}

	/**
	 * Handle the request for (viewport) scrolling.
	 * @param delta the amount the viewport must be scrolled.
	 */
	virtual void OnScroll([[maybe_unused]] Point delta) {}

	/**
	 * Notify window that a scrollbar position has been updated.
	 * @note Only called when the user scrolls, not if a window moves its scrollbar.
	 * @param widget the scrollbar widget index.
	 */
	virtual void OnScrollbarScroll([[maybe_unused]] WidgetID widget) {}

	/**
	 * The mouse is currently moving over the window or has just moved outside
	 * of the window. In the latter case pt is (-1, -1).
	 * @param pt     the point inside the window that the mouse hovers over.
	 * @param widget the widget the mouse hovers over.
	 */
	virtual void OnMouseOver([[maybe_unused]] Point pt, [[maybe_unused]] WidgetID widget) {}

	/**
	 * The mouse wheel has been turned.
	 * @param wheel the amount of movement of the mouse wheel.
	 * @param widget the widget the mouse hovers over.
	 */
	virtual void OnMouseWheel([[maybe_unused]] int wheel, [[maybe_unused]] WidgetID widget) {}


	/**
	 * Called for every mouse loop run, which is at least once per (game) tick.
	 */
	virtual void OnMouseLoop() {}

	/**
	 * Called once per (game) tick.
	 */
	virtual void OnGameTick() {}

	/**
	 * Called periodically.
	 */
	virtual void OnRealtimeTick([[maybe_unused]] uint delta_ms) {}

	/**
	 * Called when this window's timeout has been reached.
	 */
	virtual void OnTimeout() {}


	/**
	 * Called after the window got resized.
	 * For nested windows with a viewport, call NWidgetViewport::UpdateViewportCoordinates.
	 */
	virtual void OnResize() {}

	/**
	 * A dropdown option associated to this window has been selected.
	 * @param widget the widget (button) that the dropdown is associated with.
	 * @param index  the element in the dropdown that is selected.
	 */
	virtual void OnDropdownSelect([[maybe_unused]] WidgetID widget, [[maybe_unused]] int index, [[maybe_unused]] int click_result) {}

	/**
	 * A dropdown window associated to this window has been closed.
	 * @param pt the point inside the window the mouse resides on after closure.
	 * @param widget the widget (button) that the dropdown is associated with.
	 * @param index the element in the dropdown that is selected.
	 * @param instant_close whether the dropdown was configured to close on mouse up.
	 */
	virtual void OnDropdownClose(Point pt, WidgetID widget, int index, int click_result, bool instant_close) { openttd_rust_window_base_on_dropdown_close(this, pt, widget, index, click_result, instant_close); }

	/**
	 * The text in an editbox has been edited.
	 * @param widget The widget of the editbox.
	 */
	virtual void OnEditboxChanged([[maybe_unused]] WidgetID widget) {}

	/**
	 * The query window opened from this window has closed.
	 * @param str the new value of the string, \c std::nullopt if the window
	 *            was cancelled or an empty string when the default
	 *            button was pressed, i.e. \c str->empty().
	 */
	virtual void OnQueryTextFinished([[maybe_unused]] std::optional<std::string> str) {}

	/**
	 * Some data on this window has become invalid.
	 * @param data information about the changed data.
	 * @param gui_scope Whether the call is done from GUI scope. You may not do everything when not in GUI scope. See #InvalidateWindowData() for details.
	 */
	virtual void OnInvalidateData([[maybe_unused]] int data = 0, [[maybe_unused]] bool gui_scope = true) {}

	/**
	 * The user clicked some place on the map when a tile highlight mode
	 * has been set.
	 * @param pt   the exact point on the map that has been clicked.
	 * @param tile the tile on the map that has been clicked.
	 */
	virtual void OnPlaceObject([[maybe_unused]] Point pt, [[maybe_unused]] TileIndex tile) {}

	/**
	 * The user clicked on a vehicle while HT_VEHICLE has been set.
	 * @param v clicked vehicle
	 * @return true if the click is handled, false if it is ignored
	 * @pre v->IsPrimaryVehicle() == true
	 */
	virtual bool OnVehicleSelect([[maybe_unused]] const struct Vehicle *v) { return false; }

	/**
	 * The user clicked on a vehicle while HT_VEHICLE has been set.
	 * @param v clicked vehicle
	 * @return True if the click is handled, false if it is ignored
	 * @pre v->IsPrimaryVehicle() == true
	 */
	virtual bool OnVehicleSelect([[maybe_unused]] VehicleList::const_iterator begin, [[maybe_unused]] VehicleList::const_iterator end) { return false; }

	/**
	 * The user cancelled a tile highlight mode that has been set.
	 */
	virtual void OnPlaceObjectAbort() {}


	/**
	 * The user is dragging over the map when the tile highlight mode
	 * has been set.
	 * @param select_method the method of selection (allowed directions)
	 * @param select_proc   what will be created when the drag is over.
	 * @param pt            the exact point on the map where the mouse is.
	 */
	virtual void OnPlaceDrag([[maybe_unused]] ViewportPlaceMethod select_method, [[maybe_unused]] ViewportDragDropSelectionProcess select_proc, [[maybe_unused]] Point pt) {}

	/**
	 * The user has dragged over the map when the tile highlight mode
	 * has been set.
	 * @param select_method the method of selection (allowed directions)
	 * @param select_proc   what should be created.
	 * @param pt            the exact point on the map where the mouse was released.
	 * @param start_tile    the begin tile of the drag.
	 * @param end_tile      the end tile of the drag.
	 */
	virtual void OnPlaceMouseUp([[maybe_unused]] ViewportPlaceMethod select_method, [[maybe_unused]] ViewportDragDropSelectionProcess select_proc, [[maybe_unused]] Point pt, [[maybe_unused]] TileIndex start_tile, [[maybe_unused]] TileIndex end_tile) {}

	/**
	 * The user moves over the map when a tile highlight mode has been set
	 * when the special mouse mode has been set to 'PRESIZE' mode. An
	 * example of this is the tile highlight for dock building.
	 * @param pt   the exact point on the map where the mouse is.
	 * @param tile the tile on the map where the mouse is.
	 */
	virtual void OnPlacePresize([[maybe_unused]] Point pt, [[maybe_unused]] TileIndex tile) {}

	/*** End of the event handling ***/

	/**
	 * Is the data related to this window NewGRF inspectable?
	 * @return true iff it is inspectable.
	 */
	virtual bool IsNewGRFInspectable() const { return false; }

	/**
	 * Show the NewGRF inspection window. When this function is called it is
	 * up to the window to call and pass the right parameters to the
	 * ShowInspectWindow function.
	 * @pre this->IsNewGRFInspectable()
	 */
	virtual void ShowNewGRFInspectWindow() const { NOT_REACHED(); }

	/**
	 * Iterator to iterate all valid Windows
	 * @tparam TtoBack whether we iterate towards the back.
	 */
	template <bool TtoBack>
	struct WindowIterator {
		typedef Window *value_type;
		typedef value_type *pointer;
		typedef value_type &reference;
		typedef size_t difference_type;
		typedef std::forward_iterator_tag iterator_category;

		WindowIterator() = default;
		/**
		 * Begin at a window, even a closed one.
		 * @param w The window, or \c nullptr to begin at the end.
		 */
		explicit WindowIterator(const Window *w) : it(const_cast<Window *>(w)) {}

		bool operator==(const WindowIterator &other) const { return this->it == other.it; }
		Window * operator*() const { return static_cast<Window *>(this->it); }
		WindowIterator & operator++() { this->Next(); this->Validate(); return *this; }

		bool IsEnd() const { return this->it == nullptr; }

		/**
		 * Begin where the iteration over all windows does.
		 * @return The iterator of the first window that is not closed.
		 */
		static WindowIterator Begin()
		{
			WindowIterator begin;
			begin.it = TtoBack ? _window_list.front : _window_list.back;
			begin.Validate();
			return begin;
		}

	private:
		OpenTTDWindow *it = nullptr;
		void Validate()
		{
			while (!this->IsEnd() && this->it->closed) this->Next();
		}
		void Next() { this->it = TtoBack ? this->it->z_previous : this->it->z_next; }
	};
	using IteratorToFront = WindowIterator<false>; //!< Iterate in Z order towards front.
	using IteratorToBack = WindowIterator<true>; //!< Iterate in Z order towards back.

	/**
	 * Iterable ensemble of all valid Windows
	 * @tparam Tfront Whether we iterate from front
	 */
	template <bool Tfront>
	struct AllWindows {
		AllWindows() {}
		WindowIterator<Tfront> begin() { return WindowIterator<Tfront>::Begin(); }
		WindowIterator<Tfront> end() { return WindowIterator<Tfront>(); }
	};
	using Iterate = AllWindows<false>; //!< Iterate all windows in whatever order is easiest.
	using IterateFromBack = AllWindows<false>; //!< Iterate all windows in Z order from back to front.
	using IterateFromFront = AllWindows<true>; //!< Iterate all windows in Z order from front to back.
};

/**
 * Generic helper function that checks if all elements of the range are equal with respect to the given predicate.
 * @param begin The start of the range.
 * @param end The end of the range.
 * @param pred The predicate to use.
 * @return True if all elements are equal, false otherwise.
 */
template <class It, class Pred>
inline bool AllEqual(It begin, It end, Pred pred)
{
	return std::adjacent_find(begin, end, std::not_fn(pred)) == end;
}

/**
 * Get the nested widget with number \a widnum from the nested widget tree.
 * @tparam NWID Type of the nested widget.
 * @param widnum Widget number of the widget to retrieve.
 * @return The requested widget if it is instantiated, \c nullptr otherwise.
 */
template <class NWID>
inline NWID *Window::GetWidget(WidgetID widnum)
{
	auto it = this->widget_lookup.find(widnum);
	if (it == std::end(this->widget_lookup)) return nullptr;
	NWID *nwid = NWidgetCast<NWID>(it->second);
	assert(nwid != nullptr);
	return nwid;
}

/** Specialized case of #Window::GetWidget for the nested widget base class. */
template <>
inline const NWidgetBase *Window::GetWidget<NWidgetBase>(WidgetID widnum) const
{
	auto it = this->widget_lookup.find(widnum);
	if (it == std::end(this->widget_lookup)) return nullptr;
	return it->second;
}

/**
 * Get the nested widget with number \a widnum from the nested widget tree.
 * @tparam NWID Type of the nested widget.
 * @param widnum Widget number of the widget to retrieve.
 * @return The requested widget if it is instantiated, \c nullptr otherwise.
 */
template <class NWID>
inline const NWID *Window::GetWidget(WidgetID widnum) const
{
	return const_cast<Window *>(this)->GetWidget<NWID>(widnum);
}

/**
 * Gets the highlighted status of a widget.
 * @param widget_index index of this widget in the window
 * @return status of the widget ie: highlighted = true, not highlighted = false
 */
inline bool Window::IsWidgetHighlighted(WidgetID widget_index) const
{
	const NWidgetBase *nwid = this->GetWidget<NWidgetBase>(widget_index);
	return nwid != nullptr && nwid->IsHighlighted();
}

/**
 * Return the Scrollbar to a widget index.
 * @param widnum Scrollbar widget index
 * @return Scrollbar to the widget
 */
inline const Scrollbar *Window::GetScrollbar(WidgetID widnum) const { return this->GetWidget<NWidgetScrollbar>(widnum); }

/**
 * Return the Scrollbar to a widget index.
 * @param widnum Scrollbar widget index
 * @return Scrollbar to the widget
 */
inline Scrollbar *Window::GetScrollbar(WidgetID widnum) { return this->GetWidget<NWidgetScrollbar>(widnum); }

/* What widgets and scrollbars need of a window. */

inline void NWidgetBase::Draw(const Window *w) { openttd_rust_nwidget_draw(this, w); }
inline void NWidgetBase::SetupSmallestSize(Window *w) { openttd_rust_nwidget_setup_smallest_size(this, w); }

/**
 * Mark the widget as 'dirty' (in need of repaint).
 * @param w Window owning the widget.
 */
inline void NWidgetBase::SetDirty(const Window *w) const { openttd_rust_nwidget_set_dirty(this, w); }

/**
 * Initialize the viewport of the window.
 * @param w            Window owning the viewport.
 * @param focus        Either the tile index or vehicle ID to focus.
 * @param zoom         Zoom level.
 */
inline void NWidgetViewport::InitializeViewport(Window *w, std::variant<TileIndex, VehicleID> focus, ZoomLevel zoom)
{
	const bool follows_vehicle = std::holds_alternative<VehicleID>(focus);
	const uint32_t target = follows_vehicle ? std::get<VehicleID>(focus).base() : std::get<TileIndex>(focus).base();
	openttd_rust_nwidget_initialize_viewport(this, w, follows_vehicle, target, to_underlying(zoom));
}

/**
 * Set capacity of visible elements from the size and resize properties of a widget.
 * @param w       Window.
 * @param widget  Widget with size and resize properties.
 * @param padding Padding to subtract from the size.
 * @note Updates the position if needed.
 */
inline void Scrollbar::SetCapacityFromWidget(Window *w, WidgetID widget, int padding) { openttd_rust_scrollbar_set_capacity_from_widget(this->Widget(), w, widget, padding); }

/**
 * Compute the row of a scrolled widget that a user clicked in.
 * @param clickpos    Vertical position of the mouse click (without taking scrolling into account).
 * @param w           The window the click was in.
 * @param widget      Widget number of the widget clicked in.
 * @param padding     Amount of empty space between the widget edge and the top of the first row. Default value is \c 0.
 * @param line_height Height of a single row. A negative value means using the vertical resize step of the widget.
 * @return Row number clicked at. If clicked at a wrong position, #Scrollbar::npos is returned.
 */
inline Scrollbar::size_type Scrollbar::GetScrolledRowFromWidget(int clickpos, const Window * const w, WidgetID widget, int padding, int line_height) const { return openttd_rust_scrollbar_get_scrolled_row_from_widget(this->Widget(), clickpos, w, widget, padding, line_height); }

/**
 * Base class for windows opened from a toolbar.
 */
class PickerWindowBase : public Window {

public:
	PickerWindowBase(WindowDesc &desc, Window *parent) : Window(desc)
	{
		this->parent = parent;
	}

	void Close([[maybe_unused]] int data = 0) override;
};

inline Window *BringWindowToFrontById(WindowClass cls, WindowNumber number) { return openttd_rust_bring_window_to_front_by_id(cls, number); }
inline Window *FindWindowFromPt(int x, int y) { return openttd_rust_find_window_from_pt(x, y); }

/**
 * Open a new window.
 * @tparam Twindow %Window class to use if the window does not exist.
 * @tparam Treturn_existing If set, also return the window if it already existed.
 * @param desc The pointer to the WindowDesc to be created
 * @param window_number the window number of the new window
 * @param extra_arguments optional extra arguments to pass to the window's constructor.
 * @return %Window pointer of the newly created window, or the existing one if \a Treturn_existing is set, or \c nullptr.
 */
template <typename Twindow, bool Treturn_existing = false, typename... Targs>
Twindow *AllocateWindowDescFront(WindowDesc &desc, WindowNumber window_number, Targs... extra_arguments)
{
	Twindow *w = static_cast<Twindow *>(BringWindowToFrontById(desc.cls, window_number));
	if (w != nullptr) return Treturn_existing ? w : nullptr;
	return new Twindow(desc, window_number, std::forward<Targs>(extra_arguments)...);
}

inline void PositionMainToolbar(Window *w) { openttd_rust_position_main_toolbar(w); }
inline void PositionNetworkChatWindow(Window *w) { openttd_rust_position_network_chat_window(w); }
inline void PositionNewsMessage(Window *w) { openttd_rust_position_news_message(w); }
inline void PositionStatusbar(Window *w) { openttd_rust_position_statusbar(w); }

/**
 * Relocate all windows to fit the new size of the game application screen
 * @param neww New width of the game application screen
 * @param newh New height of the game application screen.
 */
inline void RelocateAllWindows(int neww, int newh) { openttd_rust_relocate_all_windows(neww, newh); }

/**
 * Resize the window.
 * @param w               Window to resize
 * @param delta_x         Delta x-size of changed window (positive if larger, etc.)
 * @param delta_y         Delta y-size of changed window
 * @param clamp_to_screen Whether to make sure the whole window stays visible
 * @param schedule_resize Whether to call OnResize later, or at once.
 */
inline void ResizeWindow(Window *w, int delta_x, int delta_y, bool clamp_to_screen = true, bool schedule_resize = true) { openttd_rust_resize_window(w, delta_x, delta_y, clamp_to_screen, schedule_resize); }

void GuiShowTooltips(Window *parent, EncodedString &&text, TooltipCloseCondition close_tooltip);

/**
 * Returns the index for the widget located at the given position
 * relative to the window. It includes all widget-corner pixels as well.
 * @param *w Window to look inside
 * @param  x The Window client X coordinate
 * @param  y The Window client y coordinate
 * @return A widget index, or \c INVALID_WIDGET if no widget was found.
 */
inline WidgetID GetWidgetFromPos(const Window *w, int x, int y)
{
	NWidgetCore *nw = w->nested_root->GetWidgetFromPos(x, y);
	return (nw != nullptr) ? nw->GetIndex() : INVALID_WIDGET;
}

extern "C" {
extern Point _cursorpos_drag_start;

extern int _scrollbar_start_pos;
extern int _scrollbar_size;
extern uint8_t _scroller_click_timeout;

extern bool _draw_widget_outlines; ///< Whether to outline all widgets.
extern bool _window_highlight_colour; ///< If false, highlight is white, otherwise the by the widget defined colour.
}

extern "C" bool _scrolling_viewport; ///< A viewport is being scrolled with the mouse.
extern "C" bool _mouse_hovering;     ///< The mouse is hovering over the same point.

/** Mouse modes. */
enum SpecialMouseMode : uint8_t {
	WSM_NONE,     ///< No special mouse mode.
	WSM_DRAGDROP, ///< Drag&drop an object.
	WSM_SIZING,   ///< Sizing mode.
	WSM_PRESIZE,  ///< Presizing mode (docks, tunnels).
	WSM_DRAGGING, ///< Dragging mode (trees).
};
extern "C" SpecialMouseMode _special_mouse_mode; ///< Mode of the mouse, which Rust stores.

inline void SetFocusedWindow(Window *w) { openttd_rust_set_focused_window(w); }

/** Handle a click at a position of a scrollbar: its buttons and other scrolling. */
inline void ScrollbarClickHandler(Window *w, NWidgetCore *nw, int x, int y) { openttd_rust_scrollbar_click_handler(w, nw, x, y); }

/**
 * Apply 'scroll' to a rect to be drawn in.
 * @param r Rect to be 'scrolled'.
 * @param sb The scrollbar affecting the scroll.
 * @param resize_step Resize step of the widget/scrollbar (1 if the scrollbar is pixel-based.)
 * @returns Scrolled rect.
 */
inline Rect ScrollRect(Rect r, const Scrollbar &sb, int resize_step = 1)
{
	openttd_rust_scroll_rect(&r, static_cast<const NWidgetScrollbar *>(&sb), resize_step);
	return r;
}

/* The faces of `viewport/movement.rs` and `viewport/placing.rs` that take a window; the others are in viewport_func.h and tilehighlight_func.h. */

/**
 * Cancel viewport vehicle following, and raise follow location widget if needed.
 * @param viewport_window Window of this viewport.
 */
inline void ViewportData::CancelFollow(const Window &viewport_window) { openttd_rust_viewport_cancel_follow(this, viewport_window.window_class); }

inline void ZoomInOrOutToCursorWindow(bool in, Window *w) { openttd_rust_zoom_in_or_out_to_cursor_window(in, w); }
inline void HandleZoomMessage(Window *w, const Viewport &vp, WidgetID widget_zoom_in, WidgetID widget_zoom_out) { openttd_rust_handle_zoom_message(w, &vp, widget_zoom_in, widget_zoom_out); }

/**
 * Is a xy position inside the viewport of the window?
 * @param w Window to examine its viewport
 * @param x X coordinate of the xy position
 * @param y Y coordinate of the xy position
 * @return Pointer to the viewport if the xy position is in the viewport of the window,
 *         otherwise \c nullptr is returned.
 */
inline Viewport *IsPtInWindowViewport(const Window *w, int x, int y)
{
	Viewport *vp = w->viewport;
	return vp != nullptr && openttd_rust_is_pt_in_viewport(vp, x, y) != 0 ? vp : nullptr;
}

inline bool ScrollWindowTo(int x, int y, int z, Window *w, bool instant = false) { return openttd_rust_scroll_window_to(x, y, z, w, instant) != 0; }
inline bool ScrollWindowToTile(TileIndex tile, Window *w, bool instant = false) { return openttd_rust_scroll_window_to_tile(tile.base(), w, instant) != 0; }
inline void SetObjectToPlaceWnd(CursorID icon, PaletteID pal, HighLightStyle mode, Window *w) { openttd_rust_set_object_to_place_wnd(icon, pal, mode, w); }

/**
 * Handle the pressing of a button (to build things), with the playing of the click sound.
 * @param w Window which called the function.
 * @param widget ID of the widget (=button) that called this function.
 * @param cursor How should the cursor image change? E.g. cursor with depot image in it.
 * @param mode Tile highlighting mode, e.g. drawing a rectangle or a dot on the ground.
 * @return true if the button is clicked, false if it's unclicked.
 */
inline bool HandlePlacePushButton(Window *w, WidgetID widget, CursorID cursor, HighLightStyle mode) { return openttd_rust_handle_place_push_button(w, widget, cursor, mode) != 0; }
inline void UpdateViewportPosition(Window *w, uint32_t delta_ms) { openttd_rust_update_viewport_position(w, delta_ms); }

#endif /* WINDOW_GUI_H */
