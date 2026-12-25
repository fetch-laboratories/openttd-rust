/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file base_media_graphics.h Generic functions for replacing base graphics data. */

#ifndef BASE_MEDIA_GRAPHICS_H
#define BASE_MEDIA_GRAPHICS_H

#include "base_media_base.h"
#include "gfx_type.h"
#include "newgrf_config.h"

/** Blitter type for base graphics sets. */
enum BlitterType : uint8_t {
	BLT_8BPP,       ///< Base set has 8 bpp sprites only.
	BLT_32BPP,      ///< Base set has both 8 bpp and 32 bpp sprites.
};

#include "abi-record-base_media_graphics.h"

/** All data of a graphics set. */
struct GraphicsSet : BaseSet<OpenTTDGraphicsSet> {
	/** Parameters for extra GRF, or \c nullptr where nothing asked for them yet. */
	const GRFConfig *GetExtraConfig() const { return this->extra_cfg; }
	/** Return configuration for the extra GRF, or lazily create it. */
	GRFConfig &GetOrCreateExtraConfig() const { return *openttd_rust_graphics_set_extra_config(this); }
	/** Whether the extra GRF has parameters. */
	bool IsConfigurable() const { return openttd_rust_graphics_set_is_configurable(this) != 0; }
};

/** All data/functions related with replacing the base graphics. */
class BaseGraphics : public BaseMedia<GraphicsSet, OpenTTDBaseSetKind::Graphics> {
public:
	/** Values loaded from config file. */
	struct Ini {
		std::string name;
		uint32_t shortname;                 ///< unique key for base set
		uint32_t extra_version;             ///< version of the extra GRF
		std::vector<uint32_t> extra_params; ///< parameters for the extra GRF
	};
	static inline Ini ini_data;
};

#endif /* BASE_MEDIA_BASE_H */
