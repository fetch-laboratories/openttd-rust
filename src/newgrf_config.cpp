/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file newgrf_config.cpp Facades of finding NewGRFs and configuring them, which is in Rust (`newgrf_config.rs`). */

#include "stdafx.h"
#include "newgrf_config.h"
#include "textfile_gui.h"
#include "rust/newgrf_loading_ffi.h"
#include "rust/services_ffi.h"

#include "safeguards.h"

/**
 * Update the palettes of the graphics from the config file.
 * Called when changing the default palette in advanced settings.
 */
void UpdateNewGRFConfigPalette(int32_t)
{
	openttd_rust_update_newgrf_config_palette(&GetRustSharedServices());
}

/**
 * Find the GRFID of a given grf, and calculate its md5sum.
 * @param config    grf to fill.
 * @param is_static grf is static.
 * @param subdir    the subdirectory to search in.
 * @return Operation was successfully completed.
 */
bool FillGRFDetails(GRFConfig &config, bool is_static, Subdirectory subdir)
{
	return openttd_rust_fill_grf_details(&GetRustGrfLoadingServices(), &config, is_static, subdir) != 0;
}

/**
 * Search a textfile file next to this NewGRF.
 * @param config The NewGRF.
 * @param type The type of the textfile to search for.
 * @return The filename for the textfile.
 */
std::optional<std::string> GetTextfile(const GRFConfig &config, TextfileType type)
{
	return ::GetTextfile(type, NEWGRF_DIR, RustBytesView(config.filename));
}
