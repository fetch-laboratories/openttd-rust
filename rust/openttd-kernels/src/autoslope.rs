/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Functions related to autoslope (`autoslope.h`), including `AutoslopeEnabled`
//! (`autoslope_enabled`).
use crate::depot_func::can_build_depot_by_tileh;
use crate::direction_func::{axis_to_diag_dir, reverse_diag_dir};
use crate::direction_type::{Axis, DiagDirection};
use crate::map_func::World;
use crate::slope_func::get_slope_max_z;
use crate::slope_type::Slope;
use crate::tile_type::TileIndex;

/// `AutoslopeCheckForEntranceEdge`: autoslope check for tiles with an entrance on an edge,
/// e.g. depots. The test succeeds if the slope is not steep and at least one corner of the
/// entrance edge is on the `TileMaxZ()` level.
///
/// The test does not check if autoslope is enabled at all.
pub(crate) fn autoslope_check_for_entrance_edge(
    world: &World<'_>,
    tile: TileIndex,
    z_new: i32,
    tileh_new: Slope,
    entrance: DiagDirection,
) -> bool {
    if world.tile_max_z(tile) != z_new.wrapping_add(get_slope_max_z(tileh_new)) {
        return false;
    }
    tileh_new == Slope::SLOPE_FLAT || can_build_depot_by_tileh(entrance, tileh_new)
}

/// `AutoslopeCheckForAxis`: autoslope check for tiles with something built along an axis, e.g.
/// railway stations and drive through road stops. The test succeeds if the slope is not steep
/// and at least one corner at either of the entrance edges is on the `TileMaxZ()` level.
///
/// The test does not check if autoslope is enabled at all.
pub(crate) fn autoslope_check_for_axis(
    world: &World<'_>,
    tile: TileIndex,
    z_new: i32,
    tileh_new: Slope,
    axis: Axis,
) -> bool {
    let direction = axis_to_diag_dir(axis);
    autoslope_check_for_entrance_edge(world, tile, z_new, tileh_new, direction)
        && autoslope_check_for_entrance_edge(
            world,
            tile,
            z_new,
            tileh_new,
            reverse_diag_dir(direction),
        )
}

/// `AutoslopeEnabled` (`autoslope.h`): tests if autoslope is enabled for `_current_company`.
///
/// Autoslope is disabled for town/industry construction.
pub(crate) fn autoslope_enabled(shared: &crate::services::Services) -> bool {
    if !shared.settings().autoslope() {
        return false;
    }
    let current = crate::company_type::CompanyID::from_base((shared.current_company)());
    current < crate::company_type::MAX_COMPANIES
        || (current == crate::company_type::Owner::OWNER_NONE
            && crate::session::game_mode() == crate::openttd::GameMode::GM_EDITOR)
}

#[cfg(test)]
mod tests {
    use super::{autoslope_check_for_entrance_edge, autoslope_enabled};
    use crate::company_type::{MAX_COMPANIES, Owner};
    use crate::direction_type::DiagDirection;
    use crate::map_func::{BaseTileLayout, ExtendedTileLayout, TileTypeAllocation, World};
    use crate::openttd::GameMode;
    use crate::settings_type::SettingAddresses;
    use crate::slope_type::Slope;
    use crate::tile_type::TileIndex;
    use std::sync::atomic::{AtomicU8, Ordering};

    extern "C" fn no_random(_: *mut std::ffi::c_void) -> u32 {
        std::process::abort()
    }

    /// A 64 by 64 map whose tile 65 has its four corners at height 1: its `GetTileMaxZ` is 1.
    #[test]
    fn entrance_edge_needs_the_old_maximum_height_and_a_depot_slope() {
        let mut base: Vec<BaseTileLayout> = (0..4096)
            .map(|_| BaseTileLayout {
                r#type: crate::tile_type::TileType::MP_CLEAR.to_underlying() << 4,
                height: 0,
                m2: 0,
                m1: 0,
                m3: 0,
                m4: 0,
                m5: 0,
            })
            .collect();
        let extended: Vec<ExtendedTileLayout> = (0..4096)
            .map(|_| ExtendedTileLayout {
                m6: 0,
                m7: 0,
                m8: 0,
            })
            .collect();
        for corner in [65, 66, 129, 130] {
            base[corner].height = 1;
        }
        crate::map_func::fixture::set(
            TileTypeAllocation {
                base: base.as_ptr(),
                extended: extended.as_ptr(),
                count: 4096,
                assertions: true,
            },
            6,
        );
        let shared = crate::services::fixture(std::ptr::null_mut(), no_random);
        let world = World::new(&shared);
        let tile = TileIndex::from_base(65);
        let ne = DiagDirection::DIAGDIR_NE;

        // A flat slope one level below the old maximum height.
        assert!(!autoslope_check_for_entrance_edge(
            &world,
            tile,
            0,
            Slope::SLOPE_FLAT,
            ne
        ));
        // A flat slope at the old maximum height.
        assert!(autoslope_check_for_entrance_edge(
            &world,
            tile,
            1,
            Slope::SLOPE_FLAT,
            ne
        ));
        // SLOPE_SW raises the corners away from the north-east entrance: no depot stands on it.
        assert!(!autoslope_check_for_entrance_edge(
            &world,
            tile,
            0,
            Slope::SLOPE_SW,
            ne
        ));
        // SLOPE_NE raises the entrance corners.
        assert!(autoslope_check_for_entrance_edge(
            &world,
            tile,
            0,
            Slope::SLOPE_NE,
            ne
        ));

        crate::map_func::fixture::set(
            TileTypeAllocation {
                base: std::ptr::null(),
                extended: std::ptr::null(),
                count: 0,
                assertions: true,
            },
            6,
        );
    }

    #[test]
    fn autoslope_enabled_matches_setting_company_and_game_mode() {
        struct RestoreMode(GameMode);
        impl Drop for RestoreMode {
            fn drop(&mut self) {
                crate::session::set_game_mode(self.0);
            }
        }

        static CURRENT_COMPANY: AtomicU8 = AtomicU8::new(0);
        extern "C" fn read_company() -> u8 {
            CURRENT_COMPANY.load(Ordering::Relaxed)
        }

        let _guard = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let _restore = RestoreMode(crate::session::game_mode());

        // Setting false short-circuits before reading `_current_company`.
        let autoslope_off = false;
        let off_settings = SettingAddresses {
            autoslope: &raw const autoslope_off,
            ..SettingAddresses::NULL
        };
        let mut shared = crate::services::fixture(std::ptr::null_mut(), no_random);
        shared.settings = &raw const off_settings;
        shared.current_company = crate::test_tables::unreachable0;
        crate::session::set_game_mode(GameMode::GM_EDITOR);
        assert!(!autoslope_enabled(&shared));

        let autoslope_on = true;
        let on_settings = SettingAddresses {
            autoslope: &raw const autoslope_on,
            ..SettingAddresses::NULL
        };
        shared.settings = &raw const on_settings;
        shared.current_company = read_company;

        for company in [0, MAX_COMPANIES - 1] {
            CURRENT_COMPANY.store(company, Ordering::Relaxed);
            crate::session::set_game_mode(GameMode::GM_NORMAL);
            assert!(autoslope_enabled(&shared));
            crate::session::set_game_mode(GameMode::GM_EDITOR);
            assert!(autoslope_enabled(&shared));
        }

        CURRENT_COMPANY.store(Owner::OWNER_NONE.base(), Ordering::Relaxed);
        crate::session::set_game_mode(GameMode::GM_EDITOR);
        assert!(autoslope_enabled(&shared));
        crate::session::set_game_mode(GameMode::GM_NORMAL);
        assert!(!autoslope_enabled(&shared));

        crate::session::set_game_mode(GameMode::GM_EDITOR);
        for owner in [Owner::OWNER_TOWN, Owner::OWNER_DEITY] {
            CURRENT_COMPANY.store(owner.base(), Ordering::Relaxed);
            assert!(!autoslope_enabled(&shared));
        }
    }
}
