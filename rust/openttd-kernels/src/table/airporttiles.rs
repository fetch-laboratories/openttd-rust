/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `table/airporttiles.h`: the specifications of the original airport tiles.

use crate::airport::{INVALID_AIRPORTTILE, NEW_AIRPORTTILE_OFFSET};
use crate::industrytype::{NativeVec, SubstituteProps};
use crate::newgrf_airport::AirportTileSpec;
use crate::newgrf_animation_type::{AirportAnimationInfo, AnimationStatus};
use crate::newgrf_callbacks::AirportTileCallbackMasks;
use crate::station_type::AirportAnimationTriggers;
use crate::table::strings::STR_NULL;

/// The rows of `_origin_airporttile_specs`: `AT(num_frames, anim_speed)` writes all airport tile
/// properties of an animated tile, and `AT_NOANIM` those of a tile without animation.
macro_rules! airport_tiles {
    {$($kind:ident $(($num_frames:literal, $anim_speed:literal))?),* $(,)?} => {
        [$(airport_tiles!(@$kind $($num_frames, $anim_speed)?)),*]
    };
    (@AT $num_frames:literal, $anim_speed:literal) => {
        origin_tile(AirportAnimationInfo {
            frames: $num_frames,
            status: AnimationStatus::Looping,
            speed: $anim_speed,
            triggers: AirportAnimationTriggers::EMPTY,
        })
    };
    (@AT_NOANIM) => {
        origin_tile(AirportAnimationInfo::DEFAULT)
    };
}

/// The members that `AT` and `AT_NOANIM` share.
const fn origin_tile(animation: AirportAnimationInfo) -> AirportTileSpec {
    AirportTileSpec {
        animation,
        name: STR_NULL,
        callback_mask: AirportTileCallbackMasks::from_base(0),
        animation_special_flags: 0,
        enabled: true,
        grf_prop: SubstituteProps::new(INVALID_AIRPORTTILE),
        badges: NativeVec::new(),
    }
}

/// `_origin_airporttile_specs`: all default airport tiles, in the order of
/// [`AirportTiles`](crate::table::airporttile_ids::AirportTiles).
pub(crate) const fn origin_airporttile_specs() -> [AirportTileSpec; NEW_AIRPORTTILE_OFFSET as usize]
{
    airport_tiles! {
        /* 0..9 */
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,

        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,

        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,

        AT_NOANIM,
        AT(11, 2), // APT_RADAR_GRASS_FENCE_SW
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,
        AT(3, 1), // APT_GRASS_FENCE_NE_FLAG

        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,

        AT_NOANIM,
        AT(11, 2), // APT_RADAR_FENCE_SW
        AT(11, 2), // APT_RADAR_FENCE_NE
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,

        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,

        AT_NOANIM,
        AT_NOANIM,
        AT_NOANIM,
        AT(3, 1), // APT_GRASS_FENCE_NE_FLAG_2
    }
}
