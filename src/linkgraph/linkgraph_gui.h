/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file linkgraph_gui.h Thin C++ facade over Rust `LinkGraphOverlay` for `smallmap_gui.cpp` (retired in #1516 PR 3). */

#ifndef LINKGRAPH_GUI_H
#define LINKGRAPH_GUI_H

#include "../cargo_type.h"
#include "../company_type.h"
#include "../gfx_type.h"
#include "../rust/linkgraph_overlay_ffi.h"
#include "../window_gui.h"

/**
 * Thin C++ facade for `SmallMapWindow` over Rust `SharedLinkGraphOverlay`.
 */
class LinkGraphOverlay {
public:
	static PixelColour LinkColour(uint8_t scheme, size_t index)
	{
		return PixelColour{openttd_rust_link_graph_overlay_colour(scheme, index)};
	}

	LinkGraphOverlay(Window *w, WidgetID wid, CargoTypes cargo_mask, CompanyMask company_mask, uint scale) :
		window(w),
		inner(openttd_rust_link_graph_overlay_new(wid, cargo_mask, company_mask.base(), scale))
	{}

	~LinkGraphOverlay() { openttd_rust_link_graph_overlay_delete(this->inner); }
	LinkGraphOverlay(const LinkGraphOverlay &) = delete;
	LinkGraphOverlay &operator=(const LinkGraphOverlay &) = delete;

	void Draw(const DrawPixelInfo *dpi) { openttd_rust_link_graph_overlay_draw(this->inner, this->window, dpi); }
	void SetDirty() { openttd_rust_link_graph_overlay_set_dirty(this->inner); }
	void SetCargoMask(CargoTypes cargo_mask) { openttd_rust_link_graph_overlay_set_cargo_mask(this->inner, this->window, cargo_mask); }
	void SetCompanyMask(CompanyMask company_mask) { openttd_rust_link_graph_overlay_set_company_mask(this->inner, this->window, company_mask.base()); }
	CompanyMask GetCompanyMask() const
	{
		CompanyMask mask{};
		for (CompanyID c : SetBitIterator<CompanyID, uint16_t>(openttd_rust_link_graph_overlay_get_company_mask(this->inner))) {
			mask.Set(c);
		}
		return mask;
	}

private:
	Window *window;
	OpenTTDLinkGraphOverlay *inner;
};

#endif /* LINKGRAPH_GUI_H */
