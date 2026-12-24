/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The company loops of `AfterLoadGame` and `InitializeWindowsAndCaches`
//! (`saveload/afterload.cpp`), each behind its version gate there, and `SLV_87`'s conversion of
//! the tiles whose owner is no company, under the parent's contract.
//!
//! The loops walk the company pool under `company_base`'s contract and allocate and delete no
//! company. `SLV_87` changes tiles through their owner procedures and `MakeClear`; it reads a
//! tile again after such a call and holds no reference to the map or a station across it.

use crate::base_station_base::{self, Waypoint};
use crate::bitmath_func::{has_bit, sb_u8};
use crate::clear_map::ClearGround;
use crate::company::{CompanyRef, get_first_playable_company_id};
use crate::company_base::{COMPANY_MAX_LOAN_DEFAULT, is_valid_id};
use crate::company_identity::{reset_company_livery, update_company_liveries};
use crate::company_type::{CompanyID, CompanyMask, MAX_COMPANIES, Owner};
use crate::direction_func::reverse_diag_dir;
use crate::direction_type::DiagDirection;
use crate::map_func::{Map, World};
use crate::movement::get_tile_track_status;
use crate::raw_field::{read_field, write_field};
use crate::road_map::RoadTileType;
use crate::road_type::{ROADTRAMTYPES, RoadTramType};
use crate::saveload::strings_sl::copy_from_old_name;
use crate::saveload::{SaveLoadVersion, version_before};
use crate::services::{ByteSpan, Services};
use crate::services_assert::native_assert;
use crate::settings_table::{CompanySettings, VehicleDefaults};
use crate::strings_type::SPECSTR_PRESIDENT_NAME;
use crate::table::strings::STR_SV_UNNAMED;
use crate::tile_map::set_tile_type;
use crate::tile_owner::{Context, change_tile_owner};
use crate::tile_type::{TileIndex, TileType};
use crate::timer_game_common::economy_year;
use crate::timer_game_economy::EconomyTime;
use crate::transport_type::TransportType;
use crate::vehicle_base::vehicles_of;
use crate::vehicle_type::VehicleType;
use crate::water_map::WaterClass;

/// `SLV_84`: the custom names of the companies and their presidents, which later savegames
/// store with the company.
fn company_names(s: &Services) {
    for c in CompanyRef::iterate(s) {
        c.set_name(ByteSpan::of(&copy_from_old_name(c.name_1())));
        if c.name().size != 0 {
            c.set_name_1(STR_SV_UNNAMED);
        }
        c.set_president_name(ByteSpan::of(&copy_from_old_name(c.president_name_1())));
        if c.president_name().size != 0 {
            c.set_president_name_1(SPECSTR_PRESIDENT_NAME);
        }
    }
}

/// [`company_names`]' export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_company_names(s: &Services) {
    company_names(s);
}

/// `SLV_106`: the headquarters' tile is `INVALID_TILE` where a company has none, instead of 0
/// or, before `SLV_4`, 0xFFFF.
#[expect(unsafe_code, reason = "field-sized access to the live records")]
fn company_headquarters(s: &Services) {
    for c in CompanyRef::iterate(s) {
        // SAFETY: A live company's member; one field-sized load.
        let location_of_hq = unsafe { c.location_of_hq().read() };
        if location_of_hq == TileIndex::from_base(0)
            || (version_before(SaveLoadVersion::SLV_4)
                && location_of_hq == TileIndex::from_base(0xFFFF))
        {
            // SAFETY: As above, one store.
            unsafe { c.location_of_hq().write(TileIndex::INVALID_TILE) };
        }
    }
}

/// [`company_headquarters`]' export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_company_headquarters(s: &Services) {
    company_headquarters(s);
}

/// `SLV_16`: from version 16.0, we included autorenew on engines, which are now saved, but of
/// course, we do need to initialize them for older savegames. `client_settings` is
/// `_settings_client.company`, or `None` where `_network_dedicated`.
///
/// The renewal head is overwritten, as the original does: an older savegame has no list.
#[expect(unsafe_code, reason = "stores to the live records")]
fn company_renewal(s: &Services, client_settings: Option<&CompanySettings>) {
    for c in CompanyRef::iterate(s) {
        // SAFETY: A live company's member; one field-sized store.
        unsafe { c.renewal_head().write(std::ptr::null_mut()) };
        write_field!(c.settings(), engine_renew, false);
        write_field!(c.settings(), engine_renew_months, 6);
        write_field!(c.settings(), engine_renew_money, 100_000);
    }

    /* When loading a game, _local_company is not yet set to the correct value.
     * However, in a dedicated server we are a spectator, so nothing needs to
     * happen. In case we are not a dedicated server, the local company always
     * becomes the first available company, unless we are in the scenario editor
     * where all the companies are 'invalid'.
     */
    let c = CompanyRef::get_if_valid(
        s,
        get_first_playable_company_id(crate::command_post::company(s)),
    );
    if let (Some(settings), Some(c)) = (client_settings, c) {
        // SAFETY: The live record's settings, which `_settings_client` does not overlap; they
        // are plain values.
        unsafe { std::ptr::copy_nonoverlapping(settings, c.settings(), 1) };
    }
}

/// [`company_renewal`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_company_renewal(
    s: &Services,
    client_settings: Option<&CompanySettings>,
) {
    company_renewal(s, client_settings);
}

/// `SLV_16`, 1: in version 16.1 of the savegame a company can decide if trains, which get
/// replaced, shall keep their old length. In all prior versions, just default to false.
#[expect(unsafe_code, reason = "field-sized access to the live records")]
fn company_renew_keep_length(s: &Services) {
    for c in CompanyRef::iterate(s) {
        write_field!(c.settings(), renew_keep_length, false);
    }
}

/// [`company_renew_keep_length`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_company_renew_keep_length(s: &Services) {
    company_renew_keep_length(s);
}

/// `SLV_34`: savegames without livery information get the company colour for every scheme.
fn company_livery_resets(s: &Services) {
    for c in CompanyRef::iterate(s) {
        reset_company_livery(c);
    }
}

/// [`company_livery_resets`]' export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_company_livery_resets(s: &Services) {
    company_livery_resets(s);
}

/// The rail and road types each company can build.
fn company_available_types(s: &Services) {
    let types = crate::type_availability::services(s);
    for c in CompanyRef::iterate(s) {
        c.set_avail_railtypes(crate::rail::get_company_rail_types(types, c.index(), true));
        c.set_avail_roadtypes(crate::road::availability::get_company_road_types(
            types,
            c.index(),
            true,
        ));
    }
}

/// [`company_available_types`]' export, which `AfterLoadGame` calls for every savegame.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_company_available_types(s: &Services) {
    company_available_types(s);
}

/// `SLV_31`'s company statement: economy years count from 0 instead of 1920.
fn company_inaugurated_years(s: &Services) {
    for c in CompanyRef::iterate(s) {
        c.set_inaugurated_year(c.inaugurated_year() + EconomyTime::ORIGINAL_BASE_YEAR);
    }
}

/// [`company_inaugurated_years`]' export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_company_inaugurated_years(s: &Services) {
    company_inaugurated_years(s);
}

/// `SLV_104`: more companies ... an offer made to all eight was made to all.
#[expect(unsafe_code, reason = "field-sized access to the live records")]
fn company_bankrupt_asked(s: &Services) {
    for c in CompanyRef::iterate(s) {
        if read_field!(c.finances(), bankrupt_asked).base() == 0xFF {
            write_field!(
                c.finances(),
                bankrupt_asked,
                *CompanyMask::default().set_all()
            );
        }
    }
}

/// [`company_bankrupt_asked`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_company_bankrupt_asked(s: &Services) {
    company_bankrupt_asked(s);
}

/// `SLV_120`: the vehicle defaults, `old_vds`, moved from the game's settings to each company's.
#[expect(unsafe_code, reason = "stores to the live records")]
fn company_vehicle_defaults(s: &Services, old_vds: &VehicleDefaults) {
    for c in CompanyRef::iterate(s) {
        // SAFETY: The live record's settings, which `_old_vds` does not overlap; they are plain
        // values.
        unsafe { std::ptr::copy_nonoverlapping(old_vds, c.vehicle_defaults(), 1) };
    }
}

/// [`company_vehicle_defaults`]' export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_company_vehicle_defaults(
    s: &Services,
    old_vds: &VehicleDefaults,
) {
    company_vehicle_defaults(s, old_vds);
}

/// `SLV_156`: introduced terraform/clear limits.
#[expect(unsafe_code, reason = "field-sized access to the live records")]
fn company_landscaping_limits(s: &Services) {
    let limits = s.settings().limits;
    for c in CompanyRef::iterate(s) {
        write_field!(
            c.finances(),
            terraform_limit,
            u32::from(read_field!(limits, terraform_frame_burst)) << 16
        );
        write_field!(
            c.finances(),
            clear_limit,
            u32::from(read_field!(limits, clear_frame_burst)) << 16
        );
    }
}

/// [`company_landscaping_limits`]' export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_company_landscaping_limits(s: &Services) {
    company_landscaping_limits(s);
}

/// `SLV_175`: introduced tree planting limit.
#[expect(unsafe_code, reason = "field-sized access to the live records")]
fn company_tree_limits(s: &Services) {
    let limits = s.settings().limits;
    for c in CompanyRef::iterate(s) {
        write_field!(
            c.finances(),
            tree_limit,
            u32::from(read_field!(limits, tree_frame_burst)) << 16
        );
    }
}

/// [`company_tree_limits`]' export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_company_tree_limits(s: &Services) {
    company_tree_limits(s);
}

/// `SLV_177`: we have to convert the quarters of bankruptcy into months of bankruptcy. The
/// product narrows to the member's 8 bits.
#[expect(unsafe_code, reason = "field-sized access to the live records")]
fn company_months_of_bankruptcy(s: &Services) {
    for c in CompanyRef::iterate(s) {
        let quarters = read_field!(c.finances(), months_of_bankruptcy);
        write_field!(c.finances(), months_of_bankruptcy, quarters.wrapping_mul(3));
    }
}

/// [`company_months_of_bankruptcy`]'s export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_company_months_of_bankruptcy(s: &Services) {
    company_months_of_bankruptcy(s);
}

/// `SLV_MAX_LOAN_FOR_COMPANY`: each company's maximum loan follows the economy's.
#[expect(unsafe_code, reason = "field-sized access to the live records")]
fn company_max_loans(s: &Services) {
    for c in CompanyRef::iterate(s) {
        write_field!(c.finances(), max_loan, COMPANY_MAX_LOAN_DEFAULT);
    }
}

/// [`company_max_loans`]' export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_company_max_loans(s: &Services) {
    company_max_loans(s);
}

/// `SLV_COMPANY_INAUGURATED_PERIOD_V2`: the calendar year of starting each company.
fn company_calendar_years(s: &Services) {
    for c in CompanyRef::iterate(s) {
        c.set_inaugurated_year_calendar(s.settings().starting_year());
    }
}

/// [`company_calendar_years`]' export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_company_calendar_years(s: &Services) {
    company_calendar_years(s);
}

/// Each company's schemes that follow its default livery.
#[expect(unsafe_code, reason = "borrows the process-lifetime identity table")]
fn company_liveries(s: &Services) {
    // SAFETY: `company_identity` returns the process-lifetime company identity table.
    let identity = unsafe { &*(s.company_identity)() };
    for c in CompanyRef::iterate(s) {
        update_company_liveries(identity, c);
    }
}

/// [`company_liveries`]' export, which `AfterLoadGame` calls for every savegame.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_company_liveries(s: &Services) {
    company_liveries(s);
}

/// For each company, verify (while loading a scenario) that the inauguration date is the
/// current year and set it accordingly if it is not the case. No need to set it on companies
/// that are not been used already, thus the `MIN_YEAR` (which is really nothing more than Zero,
/// initialized value) test.
fn scenario_company_years(s: &Services) {
    for c in CompanyRef::iterate(s) {
        if c.inaugurated_year() != EconomyTime::MIN_YEAR {
            c.set_inaugurated_year(economy_year());
        }
    }
}

/// [`scenario_company_years`]' export, which `InitializeWindowsAndCaches` calls for a scenario.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_scenario_company_years(s: &Services) {
    scenario_company_years(s);
}

/// `FixOwnerOfRailTrack`: tries to change owner of this rail tile to a valid owner. In very old
/// versions it could happen that a rail track had an invalid owner. When conversion isn't
/// possible, track is removed.
#[expect(unsafe_code, reason = "the process-lifetime water table")]
fn fix_owner_of_rail_track(s: &Services, w: &World<'_>, t: TileIndex) {
    native_assert!(w.assertions() => !is_valid_id(s, w.owner(t))
        && (w.is_level_crossing_tile(t) || w.is_plain_rail_tile(t)));

    /* remove leftover rail piece from crossing (from very old savegames) */
    if let Some(v) = vehicles_of(s, Some(VehicleType::VEH_TRAIN)).find(|v| v.tile() == t) {
        /* when there is a train on crossing (it could happen in TTD), set owner of crossing to train owner */
        w.set_tile_owner(t, v.owner());
        return;
    }

    /* try to find any connected rail */
    for dd in DiagDirection::range(DiagDirection::DIAGDIR_BEGIN, DiagDirection::DIAGDIR_END) {
        let tt = t + w.dimensions.tile_offs_by_diag_dir(dd);
        if get_tile_track_status(s, t, TransportType::TRANSPORT_RAIL, 0, dd) != 0
            && get_tile_track_status(
                s,
                tt,
                TransportType::TRANSPORT_RAIL,
                0,
                reverse_diag_dir(dd),
            ) != 0
            && is_valid_id(s, w.owner(tt))
        {
            w.set_tile_owner(t, w.owner(tt));
            return;
        }
    }

    if w.is_level_crossing_tile(t) {
        let m = &w.types;
        /* else change the crossing to normal road (road vehicles won't care) */
        let road = w.get_road_owner(t, RoadTramType::RTT_ROAD);
        let tram = w.get_road_owner(t, RoadTramType::RTT_TRAM);
        let bits = w.get_crossing_road_bits(t).to_underlying();
        let hasroad = has_bit(u32::from(World::byte(m.m7(t))), 6);
        let hastram = has_bit(u32::from(World::byte(m.m7(t))), 7);

        /* MakeRoadNormal */
        set_tile_type(w, t, TileType::MP_ROAD, || s.settings().freeform_edges());
        w.set_tile_owner(t, road);
        let _ = m.set_m3(t, if hasroad { bits } else { 0 });
        let _ = m.set_m5(
            t,
            if hastram { bits } else { 0 } | (RoadTileType::Normal.to_underlying() << 6),
        );
        let mut m6 = World::byte(m.m6(t));
        sb_u8(&mut m6, 2, 4, 0);
        let _ = m.set_m6(t, m6);
        w.set_road_owner(t, RoadTramType::RTT_TRAM, tram);
        return;
    }

    /* if it's not a crossing, make it clean land */
    // SAFETY: The shared table's process-lifetime water table.
    let clear = unsafe { &*(s.water_services)() }.clear();
    (clear.make_clear)(t.base(), ClearGround::CLEAR_GRASS, 0);
}

/// `ChangeTileOwner(t, o, INVALID_OWNER)`, run as `o`.
#[expect(
    unsafe_code,
    reason = "the tile owner procedures over the caller's context"
)]
fn remove_tile_owner(s: &Services, ownership: &Context, t: TileIndex, o: Owner) {
    let finance = crate::command_post::company(s).finance;
    let cur_company = CompanyID::from_base((s.current_company)());
    (finance.set_current_company)(o.base());
    // SAFETY: The native caller's canonical tables and its own scratch, used by one call at a
    // time.
    unsafe { change_tile_owner(ownership, t, o, Owner::INVALID_OWNER) };
    (finance.set_current_company)(cur_company.base());
}

/// `SLV_87`: tiles of companies that no longer exist lose their owner.
#[expect(unsafe_code, reason = "the caller's process-lifetime tables")]
fn dead_company_tiles(ownership: &Context) {
    // SAFETY: The context names the process-lifetime tables.
    let s = unsafe { &*(*ownership.services).shared };
    let w = World::new(s);
    let (max_x, max_y) = (w.dimensions.max_x(), Map::max_y(w.size_y()));
    let dead = |o: Owner| o < MAX_COMPANIES && !is_valid_id(s, o);
    for t in Map::iterate(w.types.count()) {
        /* skip oil rigs at borders! */
        if (w.is_tile_type(t, TileType::MP_WATER) || w.is_buoy_tile(t))
            && (w.dimensions.tile_x(t) == 0
                || w.dimensions.tile_y(t) == 0
                || w.dimensions.tile_x(t) == max_x - 1
                || w.dimensions.tile_y(t) == max_y - 1)
        {
            /* Some version 86 savegames have wrong water class at map borders (under buoy, or after removing buoy).
             * This conversion has to be done before buoys with invalid owner are removed. */
            w.set_water_class(t, WaterClass::Sea);
        }

        if w.is_buoy_tile(t)
            || w.is_drive_through_stop_tile(t)
            || w.is_tile_type(t, TileType::MP_WATER)
        {
            let o = w.owner(t);
            if dead(o) {
                remove_tile_owner(s, ownership, t, o);
            }
            if w.is_buoy_tile(t) {
                /* reset buoy owner to OWNER_NONE in the station struct
                 * (even if it is owned by active company) */
                base_station_base::set_owner(Waypoint::get_by_tile(&w, t), Owner::OWNER_NONE);
            }
        } else if w.is_tile_type(t, TileType::MP_ROAD) {
            /* works for all RoadTileType */
            for rtt in ROADTRAMTYPES {
                /* update even non-existing road types to update tile owner too */
                if dead(w.get_road_owner(t, rtt)) {
                    w.set_road_owner(t, rtt, Owner::OWNER_NONE);
                }
            }
            if w.is_level_crossing(t) && !is_valid_id(s, w.owner(t)) {
                fix_owner_of_rail_track(s, &w, t);
            }
        } else if w.is_plain_rail_tile(t) && !is_valid_id(s, w.owner(t)) {
            fix_owner_of_rail_track(s, &w, t);
        }
    }
}

/// [`dead_company_tiles`]' export, behind its version gate in `AfterLoadGame`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_afterload_dead_company_tiles(ownership: &Context) {
    dead_company_tiles(ownership);
}

#[cfg(test)]
mod tests;
