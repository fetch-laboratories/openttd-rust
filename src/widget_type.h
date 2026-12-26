/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file widget_type.h Definitions about widgets. */

#ifndef WIDGET_TYPE_H
#define WIDGET_TYPE_H

#include "core/math_func.hpp"
#include "strings_type.h"
#include "gfx_type.h"
#include "window_type.h"
#include "rust/rust_vector.h"

/** Values for an arrow widget */
enum ArrowWidgetValues : uint8_t {
	AWV_DECREASE, ///< Arrow to the left or in case of RTL to the right
	AWV_INCREASE, ///< Arrow to the right or in case of RTL to the left
	AWV_LEFT,     ///< Force the arrow to the left
	AWV_RIGHT,    ///< Force the arrow to the right
};

/** WidgetData values for a resize box widget. */
enum ResizeWidgetValues : uint8_t {
	RWV_SHOW_BEVEL, ///< Bevel of resize box is shown.
	RWV_HIDE_BEVEL, ///< Bevel of resize box is hidden.
};

/**
 * Window widget types, nested widget types, and nested widget part types.
 */
enum WidgetType : uint8_t {
	/* Window widget types. */
	WWT_EMPTY,      ///< Empty widget, place holder to reserve space in widget tree.

	WWT_PANEL,      ///< Simple depressed panel
	WWT_INSET,      ///< Pressed (inset) panel, most commonly used as combo box _text_ area
	WWT_IMGBTN,     ///< (Toggle) Button with image
	WWT_IMGBTN_2,   ///< (Toggle) Button with diff image when clicked
	WWT_ARROWBTN,   ///< (Toggle) Button with an arrow
	WWT_TEXTBTN,    ///< (Toggle) Button with text
	WWT_TEXTBTN_2,  ///< (Toggle) Button with diff text when clicked
	WWT_BOOLBTN,    ///< Standard boolean toggle button.
	WWT_IMGTEXTBTN, ///< (Toggle) Button with image and text
	WWT_LABEL,      ///< Centered label
	WWT_TEXT,       ///< Pure simple text
	WWT_MATRIX,     ///< Grid of rows and columns. @see MatrixWidgetValues
	WWT_FRAME,      ///< Frame
	WWT_CAPTION,    ///< Window caption (window title between closebox and stickybox)

	WWT_DEBUGBOX,   ///< NewGRF debug box (at top-right of a window, between WWT_CAPTION and WWT_SHADEBOX)
	WWT_SHADEBOX,   ///< Shade box (at top-right of a window, between WWT_DEBUGBOX and WWT_DEFSIZEBOX)
	WWT_DEFSIZEBOX, ///< Default window size box (at top-right of a window, between WWT_SHADEBOX and WWT_STICKYBOX)
	WWT_STICKYBOX,  ///< Sticky box (at top-right of a window, after WWT_DEFSIZEBOX)

	WWT_RESIZEBOX,  ///< Resize box (normally at bottom-right of a window)
	WWT_CLOSEBOX,   ///< Close box (at top-left of a window)
	WWT_DROPDOWN,   ///< Drop down list
	WWT_EDITBOX,    ///< a textbox for typing
	WWT_LAST,       ///< Last Item. use WIDGETS_END to fill up padding!!

	/* Nested widget types. */
	NWID_HORIZONTAL,      ///< Horizontal container.
	NWID_HORIZONTAL_LTR,  ///< Horizontal container that doesn't change the order of the widgets for RTL languages.
	NWID_VERTICAL,        ///< Vertical container.
	NWID_MATRIX,          ///< Matrix container.
	NWID_SPACER,          ///< Invisible widget that takes some space.
	NWID_SELECTION,       ///< Stacked widgets, only one visible at a time (eg in a panel with tabs).
	NWID_LAYER,           ///< Layered widgets, all visible together.
	NWID_VIEWPORT,        ///< Nested widget containing a viewport.
	NWID_BUTTON_DROPDOWN, ///< Button with a drop-down.
	NWID_HSCROLLBAR,      ///< Horizontal scrollbar
	NWID_VSCROLLBAR,      ///< Vertical scrollbar
	NWID_CUSTOM,          ///< General Custom widget.

	/* Nested widget part types. */
	WPT_ATTRIBUTE_BEGIN, ///< Begin marker for attribute NWidgetPart types.
	WPT_RESIZE,       ///< Widget part for specifying resizing.
	WPT_MINSIZE,      ///< Widget part for specifying minimal size.
	WPT_MINTEXTLINES, ///< Widget part for specifying minimal number of lines of text.
	WPT_FILL,         ///< Widget part for specifying fill.
	WPT_DATATIP,      ///< Widget part for specifying data and tooltip.
	WPT_PADDING,      ///< Widget part for specifying a padding.
	WPT_PIPSPACE,     ///< Widget part for specifying pre/inter/post space for containers.
	WPT_PIPRATIO,     ///< Widget part for specifying pre/inter/post ratio for containers.
	WPT_TEXTSTYLE,    ///< Widget part for specifying text colour.
	WPT_ALIGNMENT,    ///< Widget part for specifying text/image alignment.
	WPT_SCROLLBAR,    ///< Widget part for attaching a scrollbar.
	WPT_ASPECT,       ///< Widget part for specifying aspect ratio.
	WPT_TOOLBARSIZE,  ///< Widget part for specifying minimal size in terms of toolbar images.
	WPT_ATTRIBUTE_END, ///< End marker for attribute NWidgetPart types.

	WPT_FUNCTION, ///< Widget part for calling a user function.
	WPT_ENDCONTAINER, ///< Widget part to denote end of a container.

	/* Pushable window widget types. */
	WWT_MASK = 0x7F,

	WWB_PUSHBUTTON    = 1 << 7,

	WWT_PUSHBTN       = WWT_PANEL    | WWB_PUSHBUTTON,    ///< Normal push-button (no toggle button) with custom drawing
	WWT_PUSHTXTBTN    = WWT_TEXTBTN  | WWB_PUSHBUTTON,    ///< Normal push-button (no toggle button) with text caption
	WWT_PUSHIMGBTN    = WWT_IMGBTN   | WWB_PUSHBUTTON,    ///< Normal push-button (no toggle button) with image caption
	WWT_PUSHARROWBTN  = WWT_ARROWBTN | WWB_PUSHBUTTON,    ///< Normal push-button (no toggle button) with arrow caption
	WWT_PUSHIMGTEXTBTN = WWT_IMGTEXTBTN | WWB_PUSHBUTTON, ///< Normal push-button (no toggle button) with image and text caption
	NWID_PUSHBUTTON_DROPDOWN = NWID_BUTTON_DROPDOWN | WWB_PUSHBUTTON,
};

/** Different forms of sizing nested widgets, using NWidgetBase::AssignSizePosition() */
enum SizingType : uint8_t {
	ST_SMALLEST, ///< Initialize nested widget tree to smallest size. Also updates \e current_x and \e current_y.
	ST_RESIZE,   ///< Resize the nested widget tree.
};

enum class AspectFlag : uint8_t {
	ResizeX,
	ResizeY,
};
using AspectFlags = EnumBitSet<AspectFlag, uint8_t>;

/** Nested widget flags that affect display and interaction with 'real' widgets. */
enum NWidgetDisplayFlag : uint8_t {
	/* Generic. */
	Lowered, ///< Widget is lowered (pressed down) bit.
	Disabled, ///< Widget is disabled (greyed out) bit.

	/* Viewport widget. */
	NoTransparency, ///< Viewport is never transparent.
	ShadeGrey, ///< Shade viewport to grey-scale.
	ShadeDimmed, ///< Display dimmed colours in the viewport.

	/* Button dropdown widget. */
	DropdownActive, ///< Dropdown menu of the button dropdown widget is active. @see #NWID_BUTTON_DROPDOWN

	/* Scrollbar widget. */
	ScrollbarUp, ///< Up-button is lowered bit.
	ScrollbarDown, ///< Down-button is lowered bit.

	/* Generic. */
	Highlight, ///< Highlight of widget is on.
	DropdownClosed, ///< Dropdown menu of the dropdown widget has closed.
};
using NWidgetDisplayFlags = EnumBitSet<NWidgetDisplayFlag, uint16_t>;

/** Display planes with zero size for #NWidgetStacked. */
enum StackedZeroSizePlanes : int {
	SZSP_VERTICAL = INT_MAX / 2, ///< Display plane with zero size horizontally, and filling and resizing vertically.
	SZSP_HORIZONTAL,             ///< Display plane with zero size vertically, and filling and resizing horizontally.
	SZSP_NONE,                   ///< Display plane with zero size in both directions (none filling and resizing).

	SZSP_BEGIN = SZSP_VERTICAL,  ///< First zero-size plane.
};

/** Nested widget container flags, */
enum NWidContainerFlag : uint8_t {
	EqualSize, ///< Containers should keep all their (resizing) children equally large.
	BigFirst, ///< Allocate space to biggest resize first.
};
using NWidContainerFlags = EnumBitSet<NWidContainerFlag, uint8_t>;

/**
 * The class of a widget. A class and those derived from it are neighbours, so that a cast to it is a test of a range.
 * Of a class of a window file, which derives from #NWidgetCustom, it is the class below that one.
 */
enum class NWidgetClass : uint8_t {
	Base, ///< #NWidgetBase, of a class in a window file.
	Container, ///< #NWidgetContainer, of a class in a window file.
	Stacked, ///< #NWidgetStacked.
	Layer, ///< #NWidgetLayer.
	Horizontal, ///< #NWidgetHorizontal.
	HorizontalLTR, ///< #NWidgetHorizontalLTR.
	Vertical, ///< #NWidgetVertical.
	Matrix, ///< #NWidgetMatrix.
	Spacer, ///< #NWidgetSpacer.
	Background, ///< #NWidgetBackground.
	Viewport, ///< #NWidgetViewport.
	Scrollbar, ///< #NWidgetScrollbar.
	Leaf, ///< #NWidgetLeaf.
};

/** Container with the data associated to a single widget. */
struct WidgetData {
	StringID string{};
	SpriteID sprite{};
	ArrowWidgetValues arrow_widget_type{};
	ResizeWidgetValues resize_widget_type{};
	Colours alternate_colour = INVALID_COLOUR;
	Dimension matrix{};
};

/* Forward declarations. */
class NWidgetBase;
class NWidgetCore;
class NWidgetScrollbar;
class Scrollbar;
struct OpenTTDCustomWidget;
struct WidgetLookup;

/* The records of a widget and of an entry of a lookup, from the types above. */
#include "abi-record-widget.h"

/** Lookup between widget IDs and NWidget objects, sorted by ID. Only Rust adds entries. */
struct WidgetLookup : RustVector<OpenTTDWidgetLookupEntry> {
	/**
	 * Find the entry of a widget.
	 * @param index The index of the widget.
	 * @return The entry, or end() if there is none.
	 */
	const OpenTTDWidgetLookupEntry *find(WidgetID index) const
	{
		const OpenTTDWidgetLookupEntry *first = this->begin();
		size_t length = this->size();
		while (length > 0) {
			const size_t half = length / 2;
			if (first[half].first < index) {
				first += half + 1;
				length -= half + 1;
			} else {
				length = half;
			}
		}
		return (first != this->end() && first->first == index) ? first : this->end();
	}

	/** Remove all entries. */
	void clear() { this->count = 0; }
};

#include "rust/widget_ffi.h"

/**
 * Baseclass for nested widgets. All widget classes are faces of one record, which Rust defines and changes: none adds data to it or has virtual methods.
 * @invariant After initialization, \f$current\_x = smallest\_x + n * resize\_x, for n \geq 0\f$.
 * @invariant After initialization, \f$current\_y = smallest\_y + m * resize\_y, for m \geq 0\f$.
 * @ingroup NestedWidgets
 */
class NWidgetBase : public OpenTTDNWidget {
public:
	/* The classes this one is a base of. Each class has its own pair. */
	static constexpr NWidgetClass FIRST_CLASS = NWidgetClass::Base;
	static constexpr NWidgetClass LAST_CLASS = NWidgetClass::Leaf;

	NWidgetBase(WidgetType tp, WidgetID index = INVALID_WIDGET) { openttd_rust_nwidget_init_base(this, NWidgetClass::Base, tp, index); }
	NWidgetBase(const NWidgetBase &) = delete;
	NWidgetBase &operator=(const NWidgetBase &) = delete;

	/* Rust owns the memory of every widget but those of NWidgetCustom. */
	static void *operator new(size_t) { return openttd_rust_nwidget_allocate(); }
	/** Frees the widget and all widgets below it. */
	static void operator delete(NWidgetBase *nwid, std::destroying_delete_t) { openttd_rust_nwidget_delete(nwid); }
	/** Only for a widget whose constructor failed. */
	static void operator delete(void *nwid) { openttd_rust_nwidget_deallocate(static_cast<OpenTTDNWidget *>(nwid)); }

	void ApplyAspectRatio() { openttd_rust_nwidget_apply_aspect_ratio(this); }
	void AdjustPaddingForZoom() { openttd_rust_nwidget_adjust_padding_for_zoom(this); }
	inline void SetupSmallestSize(Window *w);
	void AssignSizePosition(SizingType sizing, int x, int y, uint given_width, uint given_height, bool rtl) { openttd_rust_nwidget_assign_size_position(this, sizing, x, y, given_width, given_height, rtl); }

	void FillWidgetLookup(WidgetLookup &widget_lookup) { openttd_rust_nwidget_fill_widget_lookup(this, &widget_lookup); }

	inline NWidgetCore *GetWidgetFromPos(int x, int y);
	NWidgetBase *GetWidgetOfType(WidgetType tp) { return static_cast<NWidgetBase *>(openttd_rust_nwidget_get_widget_of_type(this, tp)); }

	/**
	 * Get parent widget of type NWID.
	 * @tparam NWID Type of the nested widget.
	 * @returns Parent widget, or nullptr if no widget of the specified type is found.
	 */
	template <class NWID>
	NWID *GetParentWidget();

	/**
	 * Get parent widget of type NWID.
	 * @tparam NWID Type of the nested widget.
	 * @returns Parent widget, or nullptr if no widget of the specified type is found.
	 */
	template <class NWID>
	const NWID *GetParentWidget() const;

	inline WidgetID GetIndex() const { return this->index; }

	/** Return whether the widget is highlighted. */
	bool IsHighlighted() const { return this->disp_flags.Test(NWidgetDisplayFlag::Highlight); }
	/** Return the colour of the highlight. */
	TextColour GetHighlightColour() const { return this->highlight_colour; }
	inline void SetHighlighted(TextColour highlight_colour);

	/**
	 * Set additional space (padding) around the widget.
	 * @param top    Amount of additional space above the widget.
	 * @param right  Amount of additional space right of the widget.
	 * @param bottom Amount of additional space below the widget.
	 * @param left   Amount of additional space left of the widget.
	 */
	inline void SetPadding(uint8_t top, uint8_t right, uint8_t bottom, uint8_t left)
	{
		this->SetPadding(RectPadding{left, top, right, bottom});
	}

	/**
	 * Set additional space (padding) around the widget.
	 * @param padding Amount of padding around the widget.
	 */
	inline void SetPadding(const RectPadding &padding)
	{
		this->uz_padding = padding;
		this->AdjustPaddingForZoom();
	}

	inline uint GetHorizontalStepSize(SizingType sizing) const;
	inline uint GetVerticalStepSize(SizingType sizing) const;

	inline void Draw(const Window *w);
	inline void SetDirty(const Window *w) const;

	Rect GetCurrentRect() const
	{
		Rect r;
		r.left = this->pos_x;
		r.top = this->pos_y;
		r.right = this->pos_x + this->current_x - 1;
		r.bottom = this->pos_y + this->current_y - 1;
		return r;
	}

protected:
	/** For a derived class, whose constructor writes the record. */
	NWidgetBase() {}

	inline void StoreSizePosition(SizingType sizing, int x, int y, uint given_width, uint given_height);
};

/**
 * Get the horizontal sizing step.
 * @param sizing Type of resize being performed.
 */
inline uint NWidgetBase::GetHorizontalStepSize(SizingType sizing) const
{
	return (sizing == ST_RESIZE) ? this->resize_x : this->fill_x;
}

/**
 * Get the vertical sizing step.
 * @param sizing Type of resize being performed.
 */
inline uint NWidgetBase::GetVerticalStepSize(SizingType sizing) const
{
	return (sizing == ST_RESIZE) ? this->resize_y : this->fill_y;
}

/**
 * Store size and position.
 * @param sizing       Type of resizing to perform.
 * @param x            Horizontal offset of the widget relative to the left edge of the window.
 * @param y            Vertical offset of the widget relative to the top edge of the window.
 * @param given_width  Width allocated to the widget.
 * @param given_height Height allocated to the widget.
 */
inline void NWidgetBase::StoreSizePosition(SizingType sizing, int x, int y, uint given_width, uint given_height)
{
	this->pos_x = x;
	this->pos_y = y;
	if (sizing == ST_SMALLEST) {
		this->smallest_x = given_width;
		this->smallest_y = given_height;
	}
	this->current_x = given_width;
	this->current_y = given_height;
}

/**
 * Cast a widget to one of its classes.
 * @tparam NWID The class.
 * @param nwid The widget, or \c nullptr.
 * @return The widget, or \c nullptr if it is not of that class.
 */
template <class NWID>
inline NWID *NWidgetCast(NWidgetBase *nwid)
{
	if (nwid == nullptr || nwid->widget_class < NWID::FIRST_CLASS || nwid->widget_class > NWID::LAST_CLASS) return nullptr;
	if constexpr (std::is_polymorphic_v<NWID>) {
		/* A class of a window file: NWidgetCustom knows its own widgets by their table. */
		if (nwid->custom != &NWID::Custom::table) return nullptr;
		return dynamic_cast<NWID *>(static_cast<typename NWID::Custom *>(nwid));
	} else {
		return static_cast<NWID *>(nwid);
	}
}

/** Cast a constant widget to one of its classes. */
template <class NWID>
inline const NWID *NWidgetCast(const NWidgetBase *nwid)
{
	return NWidgetCast<NWID>(const_cast<NWidgetBase *>(nwid));
}

template <class NWID>
NWID *NWidgetBase::GetParentWidget()
{
	for (NWidgetBase *nwid_parent = this->parent; nwid_parent != nullptr; nwid_parent = nwid_parent->parent) {
		if (NWID *nwid = NWidgetCast<NWID>(nwid_parent); nwid != nullptr) return nwid;
	}
	return nullptr;
}

template <class NWID>
const NWID *NWidgetBase::GetParentWidget() const
{
	return const_cast<NWidgetBase *>(this)->GetParentWidget<NWID>();
}

/**
 * Base class for a resizable nested widget.
 * @ingroup NestedWidgets
 */
class NWidgetResizeBase : public NWidgetBase {
public:
	static constexpr NWidgetClass FIRST_CLASS = NWidgetClass::Spacer;
	static constexpr NWidgetClass LAST_CLASS = NWidgetClass::Leaf;

	/**
	 * Set minimal size of the widget.
	 * @param min_x Horizontal minimal size of the widget.
	 * @param min_y Vertical minimal size of the widget.
	 */
	void SetMinimalSize(uint min_x, uint min_y)
	{
		this->uz_min_x = std::max(this->uz_min_x, min_x);
		this->uz_min_y = std::max(this->uz_min_y, min_y);
	}

	/**
	 * Set minimal text lines for the widget.
	 * @param min_lines Number of text lines of the widget.
	 * @param spacing   Extra unscaled spacing (eg WidgetDimensions::unscaled.framerect.Vertical()) of the widget.
	 * @param size      Font size of text.
	 */
	void SetMinimalTextLines(uint8_t min_lines, uint8_t spacing, FontSize size)
	{
		this->uz_text_lines = min_lines;
		this->uz_text_spacing = spacing;
		this->uz_text_size = size;
	}

	/**
	 * Set minimal size of the widget in toolbar-icon-relative width.
	 * @param toolbar_size Toolbar button size of the widget.
	 */
	void SetToolbarMinimalSize(uint8_t toolbar_size) { this->toolbar_size = toolbar_size; }

	/**
	 * Set the filling of the widget from initial size.
	 * @param fill_x Horizontal fill step size, \c 0 means no filling is allowed.
	 * @param fill_y Vertical fill step size, \c 0 means no filling is allowed.
	 */
	void SetFill(uint fill_x, uint fill_y)
	{
		this->fill_x = fill_x;
		this->fill_y = fill_y;
	}

	/**
	 * Set resize step of the widget.
	 * @param resize_x Resize step in horizontal direction, value \c 0 means no resize, otherwise the step size in pixels.
	 * @param resize_y Resize step in vertical direction, value \c 0 means no resize, otherwise the step size in pixels.
	 */
	void SetResize(uint resize_x, uint resize_y)
	{
		this->resize_x = resize_x;
		this->resize_y = resize_y;
	}

	bool UpdateMultilineWidgetSize(std::string_view str, int max_lines) { return openttd_rust_nwidget_update_multiline_widget_size(this, {reinterpret_cast<const uint8_t *>(str.data()), str.size()}, max_lines) != 0; }
	bool UpdateVerticalSize(uint min_y) { return openttd_rust_nwidget_update_vertical_size(this, min_y) != 0; }

protected:
	NWidgetResizeBase() {}
};

/**
 * Base class for a 'real' widget.
 * @ingroup NestedWidgets
 */
class NWidgetCore : public NWidgetResizeBase {
public:
	static constexpr NWidgetClass FIRST_CLASS = NWidgetClass::Background;
	static constexpr NWidgetClass LAST_CLASS = NWidgetClass::Leaf;

	/** Set string of the nested widget. */
	void SetString(StringID string) { this->widget_data.string = string; }
	/** Set sprite of the nested widget. */
	void SetSprite(SpriteID sprite) { this->widget_data.sprite = sprite; }
	/** Set the tool tip of the nested widget. */
	void SetToolTip(StringID tool_tip) { this->tool_tip = tool_tip; }
	/** Set the text/image alignment of the nested widget. */
	void SetAlignment(StringAlignment align) { this->align = align; }

	/** Set string and tool tip of the nested widget. */
	void SetStringTip(StringID string, StringID tool_tip)
	{
		this->SetString(string);
		this->SetToolTip(tool_tip);
	}

	/** Set sprite and tool tip of the nested widget. */
	void SetSpriteTip(SpriteID sprite, StringID tool_tip)
	{
		this->SetSprite(sprite);
		this->SetToolTip(tool_tip);
	}

	/**
	 * Set the matrix dimension.
	 * @param columns The number of columns in the matrix (0 for autoscaling).
	 * @param rows The number of rows in the matrix (0 for autoscaling).
	 */
	void SetMatrixDimension(uint32_t columns, uint32_t rows) { this->widget_data.matrix = { columns, rows }; }

	/** Set the text style of the nested widget. */
	void SetTextStyle(TextColour colour, FontSize size)
	{
		this->text_colour = colour;
		this->text_size = size;
	}

	/** Get the tool tip of the nested widget. */
	StringID GetToolTip() const { return this->tool_tip; }
	/** Get the string that has been set for this nested widget. */
	StringID GetString() const { return this->widget_data.string; }
	/** Get the \c WidgetID of this nested widget's scrollbar. */
	WidgetID GetScrollbarIndex() const { return this->scrollbar_index; }

	inline void SetLowered(bool lowered);
	inline bool IsLowered() const;
	inline void SetDisabled(bool disabled);
	inline bool IsDisabled() const;

	inline TextColour GetTextColour() const { return this->text_colour; }
	inline FontSize GetFontSize() const { return this->text_size; }

protected:
	NWidgetCore() {}
};

inline NWidgetCore *NWidgetBase::GetWidgetFromPos(int x, int y)
{
	return static_cast<NWidgetCore *>(openttd_rust_nwidget_get_widget_from_pos(this, x, y));
}

/**
 * Highlight the widget or not. Only a 'real' widget can be highlighted.
 * @param highlight_colour Widget must be highlighted (blink).
 */
inline void NWidgetBase::SetHighlighted(TextColour highlight_colour)
{
	if (NWidgetCast<NWidgetCore>(this) == nullptr) return;
	highlight_colour != TC_INVALID ? this->disp_flags.Set(NWidgetDisplayFlag::Highlight) : this->disp_flags.Reset(NWidgetDisplayFlag::Highlight);
	this->highlight_colour = highlight_colour;
}

/**
 * Lower or raise the widget.
 * @param lowered Widget must be lowered (drawn pressed down).
 */
inline void NWidgetCore::SetLowered(bool lowered)
{
	lowered ? this->disp_flags.Set(NWidgetDisplayFlag::Lowered) : this->disp_flags.Reset(NWidgetDisplayFlag::Lowered);
}

/** Return whether the widget is lowered. */
inline bool NWidgetCore::IsLowered() const
{
	return this->disp_flags.Test(NWidgetDisplayFlag::Lowered);
}

/**
 * Disable (grey-out) or enable the widget.
 * @param disabled Widget must be disabled.
 */
inline void NWidgetCore::SetDisabled(bool disabled)
{
	this->disp_flags = disabled ? this->disp_flags.Set(NWidgetDisplayFlag::Disabled) : this->disp_flags.Reset(NWidgetDisplayFlag::Disabled);
}

/** Return whether the widget is disabled. */
inline bool NWidgetCore::IsDisabled() const
{
	return this->disp_flags.Test(NWidgetDisplayFlag::Disabled);
}


/**
 * Baseclass for container widgets.
 * @ingroup NestedWidgets
 */
class NWidgetContainer : public NWidgetBase {
public:
	static constexpr NWidgetClass FIRST_CLASS = NWidgetClass::Container;
	static constexpr NWidgetClass LAST_CLASS = NWidgetClass::Matrix;

	NWidgetContainer(WidgetType tp, WidgetID index = INVALID_WIDGET) : NWidgetContainer(NWidgetClass::Container, tp, index) {}

	inline void Add(std::unique_ptr<NWidgetBase> &&wid);

	/** Return whether the container is empty. */
	inline bool IsEmpty() { return this->children.empty(); }

	void UnfocusWidgets(Window *parent_window);

	/**
	 * Clears the container, deleting all widgets that were contained.
	 * @param parent_window Window that contains the container.
	 */
	inline void Clear(Window *parent_window)
	{
		this->UnfocusWidgets(parent_window);
		openttd_rust_nwidget_clear(this);
	}

protected:
	NWidgetContainer() {}
	NWidgetContainer(NWidgetClass widget_class, WidgetType tp, WidgetID index) { openttd_rust_nwidget_init_base(this, widget_class, tp, index); }
};

/**
 * Append widget \a wid to container.
 * @param wid Widget to append.
 */
inline void NWidgetContainer::Add(std::unique_ptr<NWidgetBase> &&wid)
{
	assert(wid != nullptr);
	openttd_rust_nwidget_add(this, wid.release());
}

/**
 * Stacked widgets, widgets all occupying the same space in the window.
 * #NWID_SELECTION allows for selecting one of several panels (planes) to be displayed. All planes must have the same size.
 * Since all planes are also initialized, switching between different planes can be done while the window is displayed.
 *
 * There are also a number of special planes (defined in #StackedZeroSizePlanes) that have zero size in one direction (and are stretchable in
 * the other direction) or have zero size in both directions. They are used to make all child planes of the widget disappear.
 * Unlike switching between the regular display planes (that all have the same size), switching from or to one of the zero-sized planes means that
 * a #Window::ReInit() is needed to re-initialize the window since its size changes.
 */
class NWidgetStacked : public NWidgetContainer {
public:
	static constexpr NWidgetClass FIRST_CLASS = NWidgetClass::Stacked;
	static constexpr NWidgetClass LAST_CLASS = NWidgetClass::Stacked;

	NWidgetStacked(WidgetID index) : NWidgetContainer(NWidgetClass::Stacked, NWID_SELECTION, index) {}

	bool SetDisplayedPlane(int plane) { return openttd_rust_nwidget_set_displayed_plane(this, plane) != 0; }
};

/**
 * Layered widgets, all visible together.
 * @ingroup NestedWidgets
 */
class NWidgetLayer : public NWidgetContainer {
public:
	static constexpr NWidgetClass FIRST_CLASS = NWidgetClass::Layer;
	static constexpr NWidgetClass LAST_CLASS = NWidgetClass::Layer;

	NWidgetLayer(WidgetID index) : NWidgetContainer(NWidgetClass::Layer, NWID_LAYER, index) {}
};

/** Container with pre/inter/post child space. */
class NWidgetPIPContainer : public NWidgetContainer {
public:
	static constexpr NWidgetClass FIRST_CLASS = NWidgetClass::Horizontal;
	static constexpr NWidgetClass LAST_CLASS = NWidgetClass::Matrix;

	void SetPIP(uint8_t pip_pre, uint8_t pip_inter, uint8_t pip_post) { openttd_rust_nwidget_set_pip(this, pip_pre, pip_inter, pip_post); }
	void SetPIPRatio(uint8_t pip_ratio_pre, uint8_t pip_ratio_inter, uint8_t pip_ratio_post) { openttd_rust_nwidget_set_pip_ratio(this, pip_ratio_pre, pip_ratio_inter, pip_ratio_post); }

protected:
	NWidgetPIPContainer() {}
	NWidgetPIPContainer(NWidgetClass widget_class, WidgetType tp, NWidContainerFlags flags, WidgetID index) { openttd_rust_nwidget_init_pip_container(this, widget_class, tp, flags.base(), index); }
};

/**
 * Horizontal container.
 * @ingroup NestedWidgets
 */
class NWidgetHorizontal : public NWidgetPIPContainer {
public:
	static constexpr NWidgetClass FIRST_CLASS = NWidgetClass::Horizontal;
	static constexpr NWidgetClass LAST_CLASS = NWidgetClass::HorizontalLTR;

	NWidgetHorizontal(NWidContainerFlags flags = {}, WidgetID index = INVALID_WIDGET) : NWidgetPIPContainer(NWidgetClass::Horizontal, NWID_HORIZONTAL, flags, index) {}

protected:
	NWidgetHorizontal(NWidgetClass widget_class, WidgetType tp, NWidContainerFlags flags, WidgetID index) : NWidgetPIPContainer(widget_class, tp, flags, index) {}
};

/**
 * Horizontal container that doesn't change the direction of the widgets for RTL languages.
 * @ingroup NestedWidgets
 */
class NWidgetHorizontalLTR : public NWidgetHorizontal {
public:
	static constexpr NWidgetClass FIRST_CLASS = NWidgetClass::HorizontalLTR;
	static constexpr NWidgetClass LAST_CLASS = NWidgetClass::HorizontalLTR;

	NWidgetHorizontalLTR(NWidContainerFlags flags = {}, WidgetID index = INVALID_WIDGET) : NWidgetHorizontal(NWidgetClass::HorizontalLTR, NWID_HORIZONTAL_LTR, flags, index) {}
};

/**
 * Vertical container.
 * @ingroup NestedWidgets
 */
class NWidgetVertical : public NWidgetPIPContainer {
public:
	static constexpr NWidgetClass FIRST_CLASS = NWidgetClass::Vertical;
	static constexpr NWidgetClass LAST_CLASS = NWidgetClass::Vertical;

	NWidgetVertical(NWidContainerFlags flags = {}, WidgetID index = INVALID_WIDGET) : NWidgetPIPContainer(NWidgetClass::Vertical, NWID_VERTICAL, flags, index) {}
};

/**
 * Matrix container with implicitly equal sized (virtual) sub-widgets.
 * This widget must have exactly one sub-widget. After that this sub-widget
 * is used to draw all of the data within the matrix piece by piece.
 * DrawWidget and OnClick calls will be done to that sub-widget, where the
 * 16 high bits are used to encode the index into the matrix.
 * @ingroup NestedWidgets
 */
class NWidgetMatrix : public NWidgetPIPContainer {
public:
	static constexpr NWidgetClass FIRST_CLASS = NWidgetClass::Matrix;
	static constexpr NWidgetClass LAST_CLASS = NWidgetClass::Matrix;

	NWidgetMatrix(Colours colour, WidgetID index) { openttd_rust_nwidget_init_matrix(this, colour, index); }

	void SetClicked(int clicked) { openttd_rust_nwidget_matrix_set_clicked(this, clicked); }
	void SetCount(int count) { openttd_rust_nwidget_matrix_set_count(this, count); }
	inline void SetScrollbar(Scrollbar *sb);
	/** Get the index of the current element. */
	int GetCurrentElement() const { return this->matrix.current_element; }
};


/**
 * Spacer widget.
 * @ingroup NestedWidgets
 */
class NWidgetSpacer : public NWidgetResizeBase {
public:
	static constexpr NWidgetClass FIRST_CLASS = NWidgetClass::Spacer;
	static constexpr NWidgetClass LAST_CLASS = NWidgetClass::Spacer;

	NWidgetSpacer(int width, int height) { openttd_rust_nwidget_init_spacer(this, width, height); }
};

/**
 * Nested widget with a child.
 * @ingroup NestedWidgets
 */
class NWidgetBackground : public NWidgetCore {
public:
	static constexpr NWidgetClass FIRST_CLASS = NWidgetClass::Background;
	static constexpr NWidgetClass LAST_CLASS = NWidgetClass::Background;

	NWidgetBackground(WidgetType tp, Colours colour, WidgetID index) { openttd_rust_nwidget_init_background(this, tp, colour, index); }

	void Add(std::unique_ptr<NWidgetBase> &&nwid) { openttd_rust_nwidget_add(this, nwid.release()); }
	void SetPIP(uint8_t pip_pre, uint8_t pip_inter, uint8_t pip_post) { openttd_rust_nwidget_set_pip(this, pip_pre, pip_inter, pip_post); }
	void SetPIPRatio(uint8_t pip_ratio_pre, uint8_t pip_ratio_inter, uint8_t pip_ratio_post) { openttd_rust_nwidget_set_pip_ratio(this, pip_ratio_pre, pip_ratio_inter, pip_ratio_post); }
};

/**
 * Nested widget to display a viewport in a window.
 * After initializing the nested widget tree, call #InitializeViewport(). After changing the window size,
 * call #UpdateViewportCoordinates() eg from Window::OnResize().
 * If the #disp_flags field contains the #ND_NO_TRANSPARENCY bit, the viewport will disable transparency.
 * Shading to grey-scale is controlled with the #ND_SHADE_GREY bit (used for B&W news papers), the #ND_SHADE_DIMMED gives dimmed colours (for colour news papers).
 * @todo Class derives from #NWidgetCore, but does not use #colour, #widget_data, or #tool_tip.
 * @ingroup NestedWidgets
 */
class NWidgetViewport : public NWidgetCore {
public:
	static constexpr NWidgetClass FIRST_CLASS = NWidgetClass::Viewport;
	static constexpr NWidgetClass LAST_CLASS = NWidgetClass::Viewport;

	NWidgetViewport(WidgetID index) { openttd_rust_nwidget_init_viewport(this, index); }

	void InitializeViewport(Window *w, std::variant<TileIndex, VehicleID> focus, ZoomLevel zoom);
	void UpdateViewportCoordinates(Window *w);
};

/**
 * Scrollbar data structure. Every scrollbar is the second base of a #NWidgetScrollbar, whose record holds the data.
 */
class Scrollbar {
public:
	using size_type = int32_t;
	static constexpr size_type max_size_type = std::numeric_limits<size_type>::max();
	static constexpr size_type npos = max_size_type;

	/** Stepping sizes when scrolling */
	enum ScrollbarStepping : uint8_t {
		SS_RAW,             ///< Step in single units.
		SS_SMALL,           ///< Step in #stepsize units.
		SS_BIG,             ///< Step in #cap units.
	};

	/* Defined below, where the widget is known. */
	inline size_type GetCount() const;
	inline size_type GetCapacity() const;
	inline size_type GetPosition() const;
	inline bool IsVertical() const;
	inline void SetStepSize(size_t stepsize);
	inline void SetCount(size_t num);
	inline void SetCapacity(size_t capacity);
	inline void SetCapacityFromWidget(Window *w, WidgetID widget, int padding = 0);
	inline bool SetPosition(size_type position);
	inline bool UpdatePosition(int difference, ScrollbarStepping unit = SS_SMALL);
	inline void ScrollTowards(size_type position);
	inline size_type GetScrolledRowFromWidget(int clickpos, const Window * const w, WidgetID widget, int padding = 0, int line_height = -1) const;
	inline EventState UpdateListPositionOnKeyPress(int &list_position, uint16_t keycode) const;

	/**
	 * Checks whether given current item is visible in the list
	 * @param item to check
	 * @return true iff the item is visible
	 */
	inline bool IsVisible(size_type item) const
	{
		return IsInsideBS(item, this->GetPosition(), this->GetCapacity());
	}

	/**
	 * Get a pair of iterators for the range of visible elements in a container.
	 * @param container Container of elements represented by the scrollbar.
	 * @returns Pair of iterators of visible elements.
	 */
	template <typename Tcontainer>
	auto GetVisibleRangeIterators(Tcontainer &container) const
	{
		assert(static_cast<size_t>(this->GetCount()) == container.size()); // Scrollbar and container size must match.
		auto first = std::next(std::begin(container), this->GetPosition());
		auto last = std::next(first, std::min<size_t>(this->GetCapacity(), this->GetCount() - this->GetPosition()));
		return std::make_pair(first, last);
	}

	/**
	 * Return an iterator pointing to the element of a scrolled widget that a user clicked in.
	 * @param container   Container of elements represented by the scrollbar.
	 * @param clickpos    Vertical position of the mouse click (without taking scrolling into account).
	 * @param w           The window the click was in.
	 * @param widget      Widget number of the widget clicked in.
	 * @param padding     Amount of empty space between the widget edge and the top of the first row. Default value is \c 0.
	 * @param line_height Height of a single row. A negative value means using the vertical resize step of the widget.
	 * @return Iterator to the element clicked at. If clicked at a wrong position, returns an iterator to the end of the container.
	 */
	template <typename Tcontainer>
	auto GetScrolledItemFromWidget(Tcontainer &container, int clickpos, const Window * const w, WidgetID widget, int padding = 0, int line_height = -1) const
	{
		assert(static_cast<size_t>(this->GetCount()) == container.size()); // Scrollbar and container size must match.
		size_type row = this->GetScrolledRowFromWidget(clickpos, w, widget, padding, line_height);
		if (row == Scrollbar::npos) return std::end(container);

		return std::next(std::begin(container), row);
	}

private:
	friend class NWidgetScrollbar;
	Scrollbar() {}
	Scrollbar(const Scrollbar &) = delete;
	Scrollbar &operator=(const Scrollbar &) = delete;

	inline NWidgetScrollbar *Widget();
	inline const NWidgetScrollbar *Widget() const;
};

/**
 * Nested widget to display and control a scrollbar in a window.
 * Also assign the scrollbar to other widgets using #SetScrollbar() to make the mousewheel work.
 * @ingroup NestedWidgets
 */
class EMPTY_BASES NWidgetScrollbar : public NWidgetCore, public Scrollbar {
public:
	static constexpr NWidgetClass FIRST_CLASS = NWidgetClass::Scrollbar;
	static constexpr NWidgetClass LAST_CLASS = NWidgetClass::Scrollbar;

	NWidgetScrollbar(WidgetType tp, Colours colour, WidgetID index) { openttd_rust_nwidget_init_scrollbar(this, tp, colour, index); }

	static void InvalidateDimensionCache() { openttd_rust_scrollbar_invalidate_dimension_cache(); }

	static Dimension GetVerticalDimension()
	{
		Dimension size;
		openttd_rust_scrollbar_get_vertical_dimension(&size);
		return size;
	}

	static Dimension GetHorizontalDimension()
	{
		Dimension size;
		openttd_rust_scrollbar_get_horizontal_dimension(&size);
		return size;
	}
};

inline NWidgetScrollbar *Scrollbar::Widget() { return static_cast<NWidgetScrollbar *>(this); }
inline const NWidgetScrollbar *Scrollbar::Widget() const { return static_cast<const NWidgetScrollbar *>(this); }

/** Gets the number of elements in the list. */
inline Scrollbar::size_type Scrollbar::GetCount() const { return this->Widget()->scrollbar.count; }
/** Gets the number of visible elements of the scrollbar. */
inline Scrollbar::size_type Scrollbar::GetCapacity() const { return this->Widget()->scrollbar.cap; }
/** Gets the position of the first visible element in the list. */
inline Scrollbar::size_type Scrollbar::GetPosition() const { return this->Widget()->scrollbar.pos; }
/** Is the scrollbar vertical or not? */
inline bool Scrollbar::IsVertical() const { return this->Widget()->scrollbar.is_vertical; }
/** Set the distance to scroll when using the buttons or the wheel. */
inline void Scrollbar::SetStepSize(size_t stepsize) { openttd_rust_scrollbar_set_step_size(this->Widget(), stepsize); }
/** Sets the number of elements in the list. */
inline void Scrollbar::SetCount(size_t num) { openttd_rust_scrollbar_set_count(this->Widget(), num); }
/** Set the capacity of visible elements. */
inline void Scrollbar::SetCapacity(size_t capacity) { openttd_rust_scrollbar_set_capacity(this->Widget(), capacity); }
/** Sets the position of the first visible element; true iff the position has changed. */
inline bool Scrollbar::SetPosition(size_type position) { return openttd_rust_scrollbar_set_position(this->Widget(), position) != 0; }
/** Updates the position of the first visible element by the given amount; true iff the position has changed. */
inline bool Scrollbar::UpdatePosition(int difference, ScrollbarStepping unit) { return openttd_rust_scrollbar_update_position(this->Widget(), difference, unit) != 0; }
/** Scroll towards the given position. */
inline void Scrollbar::ScrollTowards(size_type position) { openttd_rust_scrollbar_scroll_towards(this->Widget(), position); }
/** Update the given list position as if it were on this scroll bar when the given keycode was pressed. */
inline EventState Scrollbar::UpdateListPositionOnKeyPress(int &list_position, uint16_t keycode) const { return openttd_rust_scrollbar_update_list_position_on_key_press(this->Widget(), &list_position, keycode); }

/**
 * Assign a scrollbar to this matrix.
 * @param sb The scrollbar to assign to us.
 */
inline void NWidgetMatrix::SetScrollbar(Scrollbar *sb) { this->matrix.sb = static_cast<NWidgetScrollbar *>(sb); }

/**
 * Leaf widget.
 * @ingroup NestedWidgets
 */
class NWidgetLeaf : public NWidgetCore {
public:
	static constexpr NWidgetClass FIRST_CLASS = NWidgetClass::Leaf;
	static constexpr NWidgetClass LAST_CLASS = NWidgetClass::Leaf;

	NWidgetLeaf(WidgetType tp, Colours colour, WidgetID index, const WidgetData &data, StringID tip) { openttd_rust_nwidget_init_leaf(this, tp, colour, index, &data, tip); }

	bool ButtonHit(const Point &pt) { return openttd_rust_nwidget_leaf_button_hit(this, &pt) != 0; }

	/** Reset the cached dimensions. */
	static void InvalidateDimensionCache() { openttd_rust_nwidget_leaf_invalidate_dimension_cache(); }

	static constexpr Dimension &dropdown_dimension = _nwidget_leaf_dimensions.dropdown; ///< Cached size of a dropdown widget.
	static constexpr Dimension &resizebox_dimension = _nwidget_leaf_dimensions.resizebox; ///< Cached size of a resizebox widget.
	static constexpr Dimension &closebox_dimension = _nwidget_leaf_dimensions.closebox; ///< Cached size of a closebox widget.
};

/* Each class is a face of the record and nothing more, as Rust allocates its memory. */
static_assert(sizeof(NWidgetBase) == sizeof(OpenTTDNWidget) && !std::is_polymorphic_v<NWidgetBase>);
static_assert(sizeof(NWidgetContainer) == sizeof(OpenTTDNWidget));
static_assert(sizeof(NWidgetStacked) == sizeof(OpenTTDNWidget));
static_assert(sizeof(NWidgetLayer) == sizeof(OpenTTDNWidget));
static_assert(sizeof(NWidgetHorizontal) == sizeof(OpenTTDNWidget));
static_assert(sizeof(NWidgetHorizontalLTR) == sizeof(OpenTTDNWidget));
static_assert(sizeof(NWidgetVertical) == sizeof(OpenTTDNWidget));
static_assert(sizeof(NWidgetMatrix) == sizeof(OpenTTDNWidget));
static_assert(sizeof(NWidgetSpacer) == sizeof(OpenTTDNWidget));
static_assert(sizeof(NWidgetBackground) == sizeof(OpenTTDNWidget));
static_assert(sizeof(NWidgetViewport) == sizeof(OpenTTDNWidget));
static_assert(sizeof(NWidgetScrollbar) == sizeof(OpenTTDNWidget));
static_assert(sizeof(NWidgetLeaf) == sizeof(OpenTTDNWidget));
/* The records leave no padding at their end, which a derived class could use. */
static_assert(sizeof(OpenTTDNWidget) == offsetof(OpenTTDNWidget, align) + sizeof(OpenTTDNWidget::align));

/**
 * Base class of the widget classes in window files, which alone have virtual methods and data. Rust calls the methods through a table.
 * Each method of this class is that of \a Base: an override calls it as \c NWidgetCustom::SetupSmallestSize and so on.
 * @tparam Base The widget class to derive from.
 */
template <class Base>
class NWidgetCustom : public Base {
public:
	using Custom = NWidgetCustom<Base>;
	static const OpenTTDCustomWidget table; ///< The virtual methods, for Rust.

	/**
	 * Construct the widget.
	 * @param args The arguments of the constructor of \a Base.
	 */
	template <typename... Args>
	NWidgetCustom(Args &&... args) : Base(std::forward<Args>(args)...) { this->custom = &NWidgetCustom<Base>::table; }
	virtual ~NWidgetCustom() { openttd_rust_nwidget_clear(this); }

	/* These widgets hold data of C++, so C++ owns their memory. */
	static void *operator new(size_t size) { return ::operator new(size); }
	static void operator delete(void *nwid) { ::operator delete(nwid); }

	virtual void SetupSmallestSize(Window *w);
	virtual void AssignSizePosition(SizingType sizing, int x, int y, uint given_width, uint given_height, bool rtl);
	virtual void FillWidgetLookup(WidgetLookup &widget_lookup);
	virtual NWidgetCore *GetWidgetFromPos(int x, int y);
	virtual void Draw(const Window *w);
};

/* The classes that window files derive from; widget.cpp holds the methods. */
extern template class NWidgetCustom<NWidgetBase>;
extern template class NWidgetCustom<NWidgetContainer>;
extern template class NWidgetCustom<NWidgetVertical>;
extern template class NWidgetCustom<NWidgetLeaf>;


/**
 * Return the biggest possible size of a nested widget.
 * @param base      Base size of the widget.
 * @param max_space Available space for the widget.
 * @param step      Stepsize of the widget.
 * @return Biggest possible size of the widget, assuming that \a base may only be incremented by \a step size steps.
 */
inline uint ComputeMaxSize(uint base, uint max_space, uint step)
{
	if (base >= max_space || step == 0) return base;
	if (step == 1) return max_space;
	uint increment = max_space - base;
	increment -= increment % step;
	return base + increment;
}

/**
 * @defgroup NestedWidgetParts Hierarchical widget parts
 * To make nested widgets easier to enter, nested widget parts have been created. They allow the tree to be defined in a flat array of parts.
 *
 * - Leaf widgets start with a #NWidget(WidgetType tp, Colours col, int16_t idx) part.
 *   Next, specify its properties with one or more of
 *   - #SetMinimalSize Define the minimal size of the widget.
 *   - #SetFill Define how the widget may grow to make it nicely.
 *   - #SetStringTip Define the string and the tooltip of the widget.
 *   - #SetSpriteTip Define the sprite ID and the tooltip of the widget.
 *   - #SetToolTip Define the tooltip of the widget.
 *   - #SetResize Define how the widget may resize.
 *   - #SetPadding Create additional space around the widget.
 *
 * - To insert a nested widget tree from an external source, nested widget part #NWidgetFunction exists.
 *   For further customization, the #SetPadding part may be used.
 *
 * - Space widgets (#NWidgetSpacer) start with a #NWidget(WidgetType tp), followed by one or more of
 *   - #SetMinimalSize Define the minimal size of the widget.
 *   - #SetFill Define how the widget may grow to make it nicely.
 *   - #SetResize Define how the widget may resize.
 *   - #SetPadding Create additional space around the widget.
 *
 * - Container widgets #NWidgetHorizontal, #NWidgetHorizontalLTR, #NWidgetVertical, and #NWidgetMatrix, start with a #NWidget(WidgetType tp) part.
 *   Their properties are derived from the child widgets so they cannot be specified.
 *   You can however use
 *   - #SetPadding Define additional padding around the container.
 *   - #SetPIP Set additional pre/inter/post child widget space.
 *   .
 *   Underneath these properties, all child widgets of the container must be defined. To denote that they are children, add an indent before the nested widget parts of
 *   the child widgets (it has no meaning for the compiler but it makes the widget parts easier to read).
 *   Below the last child widget, use an #EndContainer part. This part should be aligned with the #NWidget part that started the container.
 *
 * - Stacked widgets #NWidgetStacked map each of their children onto the same space. It behaves like a container, except there is no pre/inter/post space,
 *   so the widget does not support #SetPIP. #SetPadding is allowed though.
 *   Like the other container widgets, below the last child widgets, a #EndContainer part should be used to denote the end of the stacked widget.
 *
 * - Background widgets #NWidgetBackground start with a #NWidget(WidgetType tp, Colours col, int16_t idx) part.
 *   What follows depends on how the widget is used.
 *   - If the widget is used as a leaf widget, that is, to create some space in the window to display a viewport or some text, use the properties of the
 *     leaf widgets to define how it behaves.
 *   - If the widget is used a background behind other widgets, it is considered to be a container widgets. Use the properties listed there to define its
 *     behaviour.
 *   .
 *   In both cases, the background widget \b MUST end with a #EndContainer widget part.
 *
 * @see NestedWidgets
 */

/**
 * Widget part for storing data and tooltip information.
 * @ingroup NestedWidgetParts
 */
struct NWidgetPartDataTip {
	WidgetData data; ///< Data value of the widget.
	StringID tooltip; ///< Tooltip of the widget.
};

/**
 * Widget part for storing basic widget information.
 * @ingroup NestedWidgetParts
 */
struct NWidgetPartWidget {
	Colours colour; ///< Widget colour.
	WidgetID index; ///< Index of the widget.
};

struct NWidgetPartContainer {
	NWidContainerFlags flags;
	WidgetID index;
};

/**
 * Widget part for storing padding.
 * @ingroup NestedWidgetParts
 */
struct NWidgetPartPaddings : RectPadding {
};

/**
 * Widget part for storing pre/inter/post spaces.
 * @ingroup NestedWidgetParts
 */
struct NWidgetPartPIP {
	uint8_t pre, inter, post; ///< Amount of space before/between/after child widgets.
};

/**
 * Widget part for storing minimal text line data.
 * @ingroup NestedWidgetParts
 */
struct NWidgetPartTextLines {
	uint8_t lines;   ///< Number of text lines.
	uint8_t spacing; ///< Extra spacing around lines.
	FontSize size; ///< Font size of text lines.
};

/**
 * Widget part for storing text colour.
 * @ingroup NestedWidgetParts
 */
struct NWidgetPartTextStyle {
	TextColour colour; ///< TextColour for DrawString.
	FontSize size; ///< Font size of text.
};

/**
 * Widget part for setting text/image alignment within a widget.
 * @ingroup NestedWidgetParts
 */
struct NWidgetPartAlignment {
	StringAlignment align; ///< Alignment of text/image.
};

struct NWidgetPartAspect {
	float ratio;
	AspectFlags flags;
};

/**
 * Pointer to function returning a nested widget.
 * @return Nested widget (tree).
 */
using NWidgetFunctionType = std::unique_ptr<NWidgetBase>();

/**
 * Partial widget specification to allow NWidgets to be written nested.
 * @ingroup NestedWidgetParts
 */
struct NWidgetPart {
	WidgetType type;                         ///< Type of the part. @see NWidgetPartType.
	union NWidgetPartUnion {
		Point xy;                        ///< Part with an x/y size.
		NWidgetPartDataTip data_tip;     ///< Part with a data/tooltip.
		NWidgetPartWidget widget;        ///< Part with a start of a widget.
		NWidgetPartPaddings padding;     ///< Part with paddings.
		NWidgetPartPIP pip;              ///< Part with pre/inter/post spaces.
		NWidgetPartTextLines text_lines; ///< Part with text line data.
		NWidgetPartTextStyle text_style; ///< Part with text style data.
		NWidgetPartAlignment align;      ///< Part with internal alignment.
		NWidgetFunctionType *func_ptr;   ///< Part with a function call.
		NWidgetPartContainer container;   ///< Part with container flags.
		NWidgetPartAspect aspect; ///< Part to set aspect ratio.

		/* Constructors for each NWidgetPartUnion data type. */
		constexpr NWidgetPartUnion() : xy() {}
		constexpr NWidgetPartUnion(Point xy) : xy(xy) {}
		constexpr NWidgetPartUnion(NWidgetPartDataTip data_tip) : data_tip(data_tip) {}
		constexpr NWidgetPartUnion(NWidgetPartWidget widget) : widget(widget) {}
		constexpr NWidgetPartUnion(NWidgetPartPaddings padding) : padding(padding) {}
		constexpr NWidgetPartUnion(NWidgetPartPIP pip) : pip(pip) {}
		constexpr NWidgetPartUnion(NWidgetPartTextLines text_lines) : text_lines(text_lines) {}
		constexpr NWidgetPartUnion(NWidgetPartTextStyle text_style) : text_style(text_style) {}
		constexpr NWidgetPartUnion(NWidgetPartAlignment align) : align(align) {}
		constexpr NWidgetPartUnion(NWidgetFunctionType *func_ptr) : func_ptr(func_ptr) {}
		constexpr NWidgetPartUnion(NWidgetPartContainer container) : container(container) {}
		constexpr NWidgetPartUnion(NWidgetPartAspect aspect) : aspect(aspect) {}
	} u;

	/* Constructors for each NWidgetPart data type. */
	explicit constexpr NWidgetPart(WidgetType type) : type(type), u() {}
	constexpr NWidgetPart(WidgetType type, Point xy) : type(type), u(xy) {}
	constexpr NWidgetPart(WidgetType type, NWidgetPartDataTip data_tip) : type(type), u(data_tip) {}
	constexpr NWidgetPart(WidgetType type, NWidgetPartWidget widget) : type(type), u(widget) {}
	constexpr NWidgetPart(WidgetType type, NWidgetPartPaddings padding) : type(type), u(padding) {}
	constexpr NWidgetPart(WidgetType type, NWidgetPartPIP pip) : type(type), u(pip) {}
	constexpr NWidgetPart(WidgetType type, NWidgetPartTextLines text_lines) : type(type), u(text_lines) {}
	constexpr NWidgetPart(WidgetType type, NWidgetPartTextStyle text_style) : type(type), u(text_style) {}
	constexpr NWidgetPart(WidgetType type, NWidgetPartAlignment align) : type(type), u(align) {}
	constexpr NWidgetPart(WidgetType type, NWidgetFunctionType *func_ptr) : type(type), u(func_ptr) {}
	constexpr NWidgetPart(WidgetType type, NWidgetPartContainer container) : type(type), u(container) {}
	constexpr NWidgetPart(WidgetType type, NWidgetPartAspect aspect) : type(type), u(aspect) {}
};

/**
 * Widget part function for setting the resize step.
 * @param dx Horizontal resize step. 0 means no horizontal resizing.
 * @param dy Vertical resize step. 0 means no vertical resizing.
 * @ingroup NestedWidgetParts
 */
constexpr NWidgetPart SetResize(int16_t dx, int16_t dy)
{
	return NWidgetPart{WPT_RESIZE, Point{dx, dy}};
}

/**
 * Widget part function for setting the minimal size.
 * @param x Horizontal minimal size.
 * @param y Vertical minimal size.
 * @ingroup NestedWidgetParts
 */
constexpr NWidgetPart SetMinimalSize(int16_t x, int16_t y)
{
	return NWidgetPart{WPT_MINSIZE, Point{x, y}};
}

/**
 * Widget part function to setting the minimal size for a toolbar spacer.
 * @ingroup NestedWidgetParts
 */
constexpr NWidgetPart SetToolbarSpacerMinimalSize()
{
	return NWidgetPart{WPT_MINSIZE, Point{4, 0}};
}

/**
 * Widget part function to setting the minimal size for a toolbar button.
 * @param width Width of button, measured in multiples of the standard toolbar button size.
 * @ingroup NestedWidgetParts
 */
constexpr NWidgetPart SetToolbarMinimalSize(int width)
{
	return NWidgetPart{WPT_TOOLBARSIZE, Point{width, 1}};
}

/**
 * Widget part function for setting the minimal text lines.
 * @param lines   Number of text lines.
 * @param spacing Extra spacing required.
 * @param size    Font size of text.
 * @ingroup NestedWidgetParts
 */
constexpr NWidgetPart SetMinimalTextLines(uint8_t lines, uint8_t spacing, FontSize size = FS_NORMAL)
{
	return NWidgetPart{WPT_MINTEXTLINES, NWidgetPartTextLines{lines, spacing, size}};
}

/**
 * Widget part function for setting the text style.
 * @param colour Colour to draw string within widget.
 * @param size Font size to draw string within widget.
 * @ingroup NestedWidgetParts
 */
constexpr NWidgetPart SetTextStyle(TextColour colour, FontSize size = FS_NORMAL)
{
	return NWidgetPart{WPT_TEXTSTYLE, NWidgetPartTextStyle{colour, size}};
}

/**
 * Widget part function for setting the alignment of text/images.
 * @param align  Alignment of text/image within widget.
 * @ingroup NestedWidgetParts
 */
constexpr NWidgetPart SetAlignment(StringAlignment align)
{
	return NWidgetPart{WPT_ALIGNMENT, NWidgetPartAlignment{align}};
}

/**
 * Widget part function for setting filling.
 * @param fill_x Horizontal filling step from minimal size.
 * @param fill_y Vertical filling step from minimal size.
 * @ingroup NestedWidgetParts
 */
constexpr NWidgetPart SetFill(uint16_t fill_x, uint16_t fill_y)
{
	return NWidgetPart{WPT_FILL, Point{fill_x, fill_y}};
}

/**
 * Widget part function for denoting the end of a container
 * (horizontal, vertical, WWT_FRAME, WWT_INSET, or WWT_PANEL).
 * @ingroup NestedWidgetParts
 */
constexpr NWidgetPart EndContainer()
{
	return NWidgetPart{WPT_ENDCONTAINER};
}

/**
 * Widget part function for setting the string and tooltip.
 * @param string String of the widget.
 * @param tip  Tooltip of the widget.
 * @ingroup NestedWidgetParts
 */
constexpr NWidgetPart SetStringTip(StringID string, StringID tip = {})
{
	return NWidgetPart{WPT_DATATIP, NWidgetPartDataTip{{.string = string}, tip}};
}

/**
 * Widget part function for setting the sprite and tooltip.
 * @param sprite Sprite of the widget.
 * @param tip  Tooltip of the widget.
 * @ingroup NestedWidgetParts
 */
constexpr NWidgetPart SetSpriteTip(SpriteID sprite, StringID tip = {})
{
	return NWidgetPart{WPT_DATATIP, NWidgetPartDataTip{{.sprite = sprite}, tip}};
}

/**
 * Widget part function for setting the sprite, string and tooltip.
 * @param sprite Sprite of the widget.
 * @param string String of the widget.
 * @param tip  Tooltip of the widget.
 * @ingroup NestedWidgetParts
 */
constexpr NWidgetPart SetSpriteStringTip(SpriteID sprite, StringID string, StringID tip = {})
{
	return NWidgetPart{WPT_DATATIP, NWidgetPartDataTip{{.string = string, .sprite = sprite}, tip}};
}

/**
 * Widget part function for setting the arrow widget type and tooltip.
 * @param widget_type Type of the widget to draw.
 * @param tip  Tooltip of the widget.
 * @ingroup NestedWidgetParts
 */
constexpr NWidgetPart SetArrowWidgetTypeTip(ArrowWidgetValues widget_type, StringID tip = {})
{
	return NWidgetPart{WPT_DATATIP, NWidgetPartDataTip{{.arrow_widget_type = widget_type}, tip}};
}

/**
 * Widget part function for setting the resize widget type and tooltip.
 * @param widget_type Type of the widget to draw.
 * @param tip  Tooltip of the widget.
 * @ingroup NestedWidgetParts
 */
constexpr NWidgetPart SetResizeWidgetTypeTip(ResizeWidgetValues widget_type, StringID tip)
{
	return NWidgetPart{WPT_DATATIP, NWidgetPartDataTip{{.resize_widget_type = widget_type}, tip}};
}

/**
 * Widget part function for setting the alternate colour and tooltip.
 * @param colour Alternate colour of the widget.
 * @param tip Tooltip of the widget.
 * @ingroup NestedWidgetParts
 */
constexpr NWidgetPart SetAlternateColourTip(Colours colour, StringID tip)
{
	return NWidgetPart{WPT_DATATIP, NWidgetPartDataTip{{.alternate_colour = colour}, tip}};
}

/**
 * Widget part function for setting the data and tooltip of WWT_MATRIX widgets
 * @param cols Number of columns. \c 0 means to use draw columns with width according to the resize step size.
 * @param rows Number of rows. \c 0 means to use draw rows with height according to the resize step size.
 * @param tip  Tooltip of the widget.
 * @ingroup NestedWidgetParts
 */
constexpr NWidgetPart SetMatrixDataTip(uint32_t cols, uint32_t rows, StringID tip = {})
{
	return NWidgetPart{WPT_DATATIP, NWidgetPartDataTip{{.matrix{ cols, rows }}, tip}};
}

/**
 * Widget part function for setting tooltip and clearing the widget data.
 * @param tip  Tooltip of the widget.
 * @ingroup NestedWidgetParts
 */
constexpr NWidgetPart SetToolTip(StringID tip)
{
	return NWidgetPart{WPT_DATATIP, NWidgetPartDataTip{{}, tip}};
}

/**
 * Widget part function for setting additional space around a widget.
 * Parameters start above the widget, and are specified in clock-wise direction.
 * @param top The padding above the widget.
 * @param right The padding right of the widget.
 * @param bottom The padding below the widget.
 * @param left The padding left of the widget.
 * @ingroup NestedWidgetParts
 */
constexpr NWidgetPart SetPadding(uint8_t top, uint8_t right, uint8_t bottom, uint8_t left)
{
	return NWidgetPart{WPT_PADDING, NWidgetPartPaddings{left, top, right, bottom}};
}

/**
 * Widget part function for setting additional space around a widget.
 * @param horizontal The padding on either side of the widget.
 * @param vertical The padding above and below the widget.
 * @ingroup NestedWidgetParts
 */
constexpr NWidgetPart SetPadding(uint8_t horizontal, uint8_t vertical)
{
	return NWidgetPart{WPT_PADDING, NWidgetPartPaddings{horizontal, vertical, horizontal, vertical}};
}

/**
 * Widget part function for setting additional space around a widget.
 * @param r The padding around the widget.
 * @ingroup NestedWidgetParts
 */
constexpr NWidgetPart SetPadding(const RectPadding &padding)
{
	return NWidgetPart{WPT_PADDING, NWidgetPartPaddings{padding}};
}

/**
 * Widget part function for setting a padding.
 * @param padding The padding to use for all directions.
 * @ingroup NestedWidgetParts
 */
constexpr NWidgetPart SetPadding(uint8_t padding)
{
	return SetPadding(padding, padding, padding, padding);
}

/**
 * Widget part function for setting a pre/inter/post spaces.
 * @param pre The amount of space before the first widget.
 * @param inter The amount of space between widgets.
 * @param post The amount of space after the last widget.
 * @ingroup NestedWidgetParts
 */
constexpr NWidgetPart SetPIP(uint8_t pre, uint8_t inter, uint8_t post)
{
	return NWidgetPart{WPT_PIPSPACE, NWidgetPartPIP{pre, inter, post}};
}

/**
 * Widget part function for setting a pre/inter/post ratio.
 * @param pre The ratio of space before the first widget.
 * @param inter The ratio of space between widgets.
 * @param post The ratio of space after the last widget.
 * @ingroup NestedWidgetParts
 */
constexpr NWidgetPart SetPIPRatio(uint8_t ratio_pre, uint8_t ratio_inter, uint8_t ratio_post)
{
	return NWidgetPart{WPT_PIPRATIO, NWidgetPartPIP{ratio_pre, ratio_inter, ratio_post}};
}

/**
 * Attach a scrollbar to a widget.
 * The scrollbar is controlled when using the mousewheel on the widget.
 * Multiple widgets can refer to the same scrollbar to make the mousewheel work in all of them.
 * @param index Widget index of the scrollbar.
 * @ingroup NestedWidgetParts
 */
constexpr NWidgetPart SetScrollbar(WidgetID index)
{
	return NWidgetPart{WPT_SCROLLBAR, NWidgetPartWidget{INVALID_COLOUR, index}};
}

/**
 * Widget part function for setting the aspect ratio.
 * @param ratio Desired aspect ratio, or 0 for none.
 * @param flags Dimensions which should be resized.
 * @ingroup NestedWidgetParts
 */
constexpr NWidgetPart SetAspect(float ratio, AspectFlags flags = AspectFlag::ResizeX)
{
	return NWidgetPart{WPT_ASPECT, NWidgetPartAspect{ratio, flags}};
}

/**
 * Widget part function for starting a new 'real' widget.
 * @param tp  Type of the new nested widget.
 * @param col Colour of the new widget.
 * @param idx Index of the widget.
 * @note with #WWT_PANEL, #WWT_FRAME, #WWT_INSET, a new container is started.
 *       Child widgets must have a index bigger than the parent index.
 * @ingroup NestedWidgetParts
 */
constexpr NWidgetPart NWidget(WidgetType tp, Colours col, WidgetID idx = INVALID_WIDGET)
{
	return NWidgetPart{tp, NWidgetPartWidget{col, idx}};
}

/**
 * Widget part function for starting a new horizontal container, vertical container, or spacer widget.
 * @param tp         Type of the new nested widget, #NWID_HORIZONTAL, #NWID_VERTICAL, #NWID_SPACER, #NWID_SELECTION, and #NWID_MATRIX.
 * @param cont_flags Flags for the containers (#NWID_HORIZONTAL and #NWID_VERTICAL).
 * @ingroup NestedWidgetParts
 */
constexpr NWidgetPart NWidget(WidgetType tp, NWidContainerFlags cont_flags = {}, WidgetID idx = INVALID_WIDGET)
{
	return NWidgetPart{tp, NWidgetPartContainer{cont_flags, idx}};
}

/**
 * Obtain a nested widget (sub)tree from an external source.
 * @param func_ptr Pointer to function that returns the tree.
 * @ingroup NestedWidgetParts
 */
constexpr NWidgetPart NWidgetFunction(NWidgetFunctionType *func_ptr)
{
	return NWidgetPart{WPT_FUNCTION, func_ptr};
}

/** Test if WidgetType is a container widget. */
inline bool IsContainerWidgetType(WidgetType tp) { return openttd_rust_is_container_widget_type(tp) != 0; }

/**
 * Construct a nested widget tree from an array of parts.
 * @param nwid_parts Span of nested widget parts.
 * @param container Container to add the nested widgets to. In case it is nullptr a vertical container is used.
 * @return Root of the nested widget tree, a vertical container containing the entire GUI.
 * @ingroup NestedWidgetParts
 */
inline std::unique_ptr<NWidgetBase> MakeNWidgets(std::span<const NWidgetPart> nwid_parts, std::unique_ptr<NWidgetBase> &&container)
{
	return std::unique_ptr<NWidgetBase>{static_cast<NWidgetBase *>(openttd_rust_make_nwidgets(nwid_parts.data(), nwid_parts.size(), container.release()))};
}

/**
 * Make a nested widget tree for a window from a parts array.
 * @param nwid_parts Span of nested widget parts.
 * @param[out] shade_select Pointer to the inserted shade selection widget (\c nullptr if not inserted).
 * @return Root of the nested widget tree, a vertical container containing the entire GUI.
 * @ingroup NestedWidgetParts
 */
inline std::unique_ptr<NWidgetBase> MakeWindowNWidgetTree(std::span<const NWidgetPart> nwid_parts, NWidgetStacked **shade_select)
{
	OpenTTDNWidget *select = nullptr;
	std::unique_ptr<NWidgetBase> root{static_cast<NWidgetBase *>(openttd_rust_make_window_nwidget_tree(nwid_parts.data(), nwid_parts.size(), &select))};
	*shade_select = static_cast<NWidgetStacked *>(select);
	return root;
}

/**
 * Make a number of rows with button-like graphics, for enabling/disabling each company.
 * @param widget_first The first widget index to use.
 * @param widget_last The last widget index to use.
 * @param button_colour The colour in which to draw the button.
 * @param max_length Maximal number of company buttons in one row.
 * @param button_tooltip The tooltip-string of every button.
 * @param resizable Whether the rows are resizable.
 * @return Panel with rows of company buttons.
 */
inline std::unique_ptr<NWidgetBase> MakeCompanyButtonRows(WidgetID widget_first, WidgetID widget_last, Colours button_colour, int max_length, StringID button_tooltip, bool resizable = true)
{
	return std::unique_ptr<NWidgetBase>{static_cast<NWidgetBase *>(openttd_rust_make_company_button_rows(widget_first, widget_last, button_colour, max_length, button_tooltip, resizable))};
}

/** Set up pre-scaled versions of Widget Dimensions. */
inline void SetupWidgetDimensions() { openttd_rust_setup_widget_dimensions(); }

#endif /* WIDGET_TYPE_H */
