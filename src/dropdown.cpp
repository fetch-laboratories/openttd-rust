/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file dropdown.cpp The lists that C++ windows build: their items, and handing them over to the drop-down window (openttd-gui, dropdown.rs). It goes with the last such list. */

#include "stdafx.h"
#include "dropdown_type.h"
#include "dropdown_func.h"
#include "strings_func.h"
#include "window_gui.h"

#include "table/strings.h"

#include "dropdown_common_type.h"
#include "rust/dropdown_item_table.h"
#include "rust/service_table_check.hpp"

#include "safeguards.h"

std::unique_ptr<DropDownListItem> MakeDropDownListDividerItem()
{
	return std::make_unique<DropDownListDividerItem>(-1);
}

std::unique_ptr<DropDownListItem> MakeDropDownListStringItem(StringID str, int value, bool masked, bool shaded)
{
	return MakeDropDownListStringItem(GetString(str), value, masked, shaded);
}

std::unique_ptr<DropDownListItem> MakeDropDownListStringItem(std::string &&str, int value, bool masked, bool shaded)
{
	return std::make_unique<DropDownListStringItem>(std::move(str), value, masked, shaded);
}

std::unique_ptr<DropDownListItem> MakeDropDownListIconItem(SpriteID sprite, PaletteID palette, StringID str, int value, bool masked, bool shaded)
{
	return std::make_unique<DropDownListIconItem>(sprite, palette, GetString(str), value, masked, shaded);
}

std::unique_ptr<DropDownListItem> MakeDropDownListIconItem(const Dimension &dim, SpriteID sprite, PaletteID palette, StringID str, int value, bool masked, bool shaded)
{
	return std::make_unique<DropDownListIconItem>(dim, sprite, palette, GetString(str), value, masked, shaded);
}

std::unique_ptr<DropDownListItem> MakeDropDownListCheckedItem(bool checked, StringID str, int value, bool masked, bool shaded, uint indent)
{
	return std::make_unique<DropDownListCheckedItem>(indent, checked, GetString(str), value, masked, shaded);
}

/**
 * Determine width and height required to fully display a DropDownList
 * @param list The list.
 * @return Dimension required to display the list.
 */
Dimension GetDropDownListDimension(const DropDownList &list)
{
	Dimension dim{};
	for (const auto &item : list) {
		dim.height += item->Height();
		dim.width = std::max(dim.width, item->Width());
	}
	dim.width += WidgetDimensions::scaled.dropdowntext.Horizontal();
	return dim;
}

/** The items of a list on their way to Rust, which owns them from the call on. */
class HandedOverList {
	std::vector<OpenTTDDropDownListItem *> items; ///< The items, which the list has released.
	OpenTTDDropDownItems span; ///< What Rust reads.
public:
	explicit HandedOverList(DropDownList &&list)
	{
		this->items.reserve(list.size());
		for (auto &item : list) this->items.push_back(const_cast<DropDownListItem *>(item.release()));
		list.clear();
		this->span = {this->items.data(), this->items.size()};
	}

	const OpenTTDDropDownItems *Get() const { return &this->span; }
};

/**
 * Replace the items of the open list of a window. Without an open list, nothing happens.
 * @param parent          Parent window of the list.
 * @param list            Prepopulated DropDownList.
 * @param selected_result The selected list item, or std::nullopt to keep it.
 */
void ReplaceDropDownList(Window *parent, DropDownList &&list, std::optional<int> selected_result)
{
	const HandedOverList items(std::move(list));
	openttd_rust_replace_drop_down_list(parent, items.Get(), selected_result.has_value() ? &*selected_result : nullptr);
}

/**
 * Show a drop down list.
 * @param w        Parent window for the list.
 * @param list     Prepopulated DropDownList.
 * @param selected The initially selected list item.
 * @param button   The widget which is passed to Window::OnDropdownSelect and OnDropdownClose.
 *                 Unless you override those functions, this should be then widget index of the dropdown button.
 * @param wi_rect  Coord of the parent drop down button, used to position the dropdown menu.
 * @param options Drop Down options for this menu.
 */
void ShowDropDownListAt(Window *w, DropDownList &&list, int selected, WidgetID button, Rect wi_rect, Colours wi_colour, DropDownOptions options)
{
	const HandedOverList items(std::move(list));
	openttd_rust_show_drop_down_list_at(w, items.Get(), selected, button, &wi_rect, wi_colour, options.base());
}

/**
 * Show a drop down list.
 * @param w        Parent window for the list.
 * @param list     Prepopulated DropDownList.
 * @param selected The initially selected list item.
 * @param button   The widget within the parent window that is used to determine
 *                 the list's location.
 * @param width    Override the minimum width determined by the selected widget and list contents.
 * @param options Drop Down options for this menu.
 */
void ShowDropDownList(Window *w, DropDownList &&list, int selected, WidgetID button, uint width, DropDownOptions options)
{
	const HandedOverList items(std::move(list));
	openttd_rust_show_drop_down_list(w, items.Get(), selected, button, width, options.base());
}

/** The item that Rust knows by its record. */
static const DropDownListItem &Item(const OpenTTDDropDownListItem *item) { return *static_cast<const DropDownListItem *>(item); }

static const OpenTTDDropDownItemServices _rust_drop_down_item_services{
	.delete_item = [](OpenTTDDropDownListItem *item) noexcept { delete static_cast<DropDownListItem *>(item); },
	.draw = [](const OpenTTDDropDownListItem *item, const Rect *full, const Rect *r, bool sel, int32_t click_result, uint8_t bg_colour) noexcept { Item(item).Draw(*full, *r, sel, click_result, static_cast<Colours>(bg_colour)); },
	.height = [](const OpenTTDDropDownListItem *item) noexcept -> uint32_t { return Item(item).Height(); },
	.on_click = [](const OpenTTDDropDownListItem *item, const Rect *r, Point pt) noexcept -> int32_t { return Item(item).OnClick(*r, pt); },
	.selectable = [](const OpenTTDDropDownListItem *item) noexcept -> uint8_t { return Item(item).Selectable(); },
	.width = [](const OpenTTDDropDownListItem *item) noexcept -> uint32_t { return Item(item).Width(); },
};
/* Bound before main, as the other tables are. */
[[maybe_unused]] static const bool _rust_drop_down_item_bound = (openttd_rust_drop_down_item_bind(&_rust_drop_down_item_services), true);
#include "abi-visit-OpenTTDDropDownItemServices.hpp"
bool CheckAbi_dropdown_item() { return AbiServicesComplete(_rust_drop_down_item_services); }
