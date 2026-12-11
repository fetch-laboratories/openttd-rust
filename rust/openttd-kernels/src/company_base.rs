/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Live native company infrastructure from `company_base.h`.
//! The company pool owns this record. Raw accesses are serialized and finish before callbacks;
//! neither a Rust reference nor a copy of the record is retained across reentry.

use crate::company_type::CompanyID;
use crate::rail_type::RailType;
use crate::raw_field::read_field;
use crate::road_type::{RoadTramType, RoadType};

/// `COMPANY_MAX_LOAN_DEFAULT`: the max loan of a company that follows the economy's.
pub const COMPANY_MAX_LOAN_DEFAULT: i64 = i64::MIN;

/// Counts of company-owned infrastructure, at its original native address.
#[repr(C)]
pub struct CompanyInfrastructure {
    /// Count of company owned track bits for each rail type.
    pub rail: [u32; RailType::RAILTYPE_END.to_underlying() as usize],
    /// Count of company owned track bits for each road type.
    pub road: [u32; RoadType::ROADTYPE_END.to_underlying() as usize],
    /// Count of company owned signals.
    pub signal: u32,
    /// Count of company owned track bits for canals.
    pub water: u32,
    /// Count of company owned station tiles.
    pub station: u32,
    /// Count of company owned airports.
    pub airport: u32,
}

impl CompanyInfrastructure {
    /// `&Company::Get(id)->infrastructure`, resolved once at the original entry point.
    #[allow(
        unsafe_code,
        reason = "dereferences the company identity table the shared table returns"
    )]
    pub(crate) fn get(shared: &crate::services::Services, id: CompanyID) -> *mut Self {
        // SAFETY: `company_identity` returns the process-lifetime company identity table.
        let identity = unsafe { &*(shared.company_identity)() };
        (identity.infrastructure)((identity.company)(id))
    }
    /// Add a wrapping count to the original rail field.
    ///
    /// # Safety
    /// `this` points to live, writable, serialized native infrastructure and `rt` meets the original array subscript precondition.
    #[allow(
        unsafe_code,
        reason = "Adds to the live native `rail` counter with a field-sized raw load and store, as the original's `c->infrastructure.rail[rt] += n`."
    )]
    pub(crate) unsafe fn add_rail(this: *mut Self, rt: RailType, delta: u32) {
        // SAFETY: The caller preserves native lifetime, serialization and indexing contracts.
        unsafe {
            let field = std::ptr::addr_of_mut!((*this).rail)
                .cast::<u32>()
                .add(usize::from(rt.to_underlying()));
            field.write(field.read().wrapping_add(delta));
        }
    }
    /// Add a wrapping count to the original road field.
    ///
    /// # Safety
    /// `this` points to live, writable, serialized native infrastructure and `rt` meets the original array subscript precondition.
    #[allow(
        unsafe_code,
        reason = "Adds to the live native `road` counter with a field-sized raw load and store, as the original's `c->infrastructure.road[rt] += n`."
    )]
    pub(crate) unsafe fn add_road(this: *mut Self, rt: RoadType, delta: u32) {
        // SAFETY: The caller preserves native lifetime, serialization and indexing contracts.
        unsafe {
            let field = std::ptr::addr_of_mut!((*this).road)
                .cast::<u32>()
                .add(usize::from(rt.to_underlying()));
            field.write(field.read().wrapping_add(delta));
        }
    }
    /// Add a wrapping count to the original signal field.
    ///
    /// # Safety
    /// `this` points to live, writable, serialized native infrastructure.
    #[allow(
        unsafe_code,
        reason = "Adds to the live native `signal` counter with a field-sized raw load and store, as the original's `c->infrastructure.signal += n`."
    )]
    pub(crate) unsafe fn add_signal(this: *mut Self, delta: u32) {
        // SAFETY: The caller preserves native lifetime, serialization and indexing contracts.
        unsafe {
            let field = std::ptr::addr_of_mut!((*this).signal);
            field.write(field.read().wrapping_add(delta));
        }
    }
    /// Add a wrapping count to the original station field.
    ///
    /// # Safety
    /// `this` points to live, writable, serialized native infrastructure.
    #[allow(
        unsafe_code,
        reason = "Adds to the live native `station` counter with a field-sized raw load and store, as the original's `c->infrastructure.station += n`."
    )]
    pub(crate) unsafe fn add_station(this: *mut Self, delta: u32) {
        // SAFETY: The caller preserves native lifetime, serialization and indexing contracts.
        unsafe {
            let field = std::ptr::addr_of_mut!((*this).station);
            field.write(field.read().wrapping_add(delta));
        }
    }
    /// Add a wrapping count to the original airport field.
    ///
    /// # Safety
    /// `this` points to live, writable, serialized native infrastructure.
    #[allow(
        unsafe_code,
        reason = "Adds to the live native `airport` counter with a field-sized raw load and store, as the original's `c->infrastructure.airport += n`."
    )]
    pub(crate) unsafe fn add_airport(this: *mut Self, delta: u32) {
        // SAFETY: The caller preserves native lifetime, serialization and indexing contracts.
        unsafe {
            let field = std::ptr::addr_of_mut!((*this).airport);
            field.write(field.read().wrapping_add(delta));
        }
    }
    /// Add a wrapping count to the original water field.
    ///
    /// # Safety
    /// `this` points to live, writable, serialized native infrastructure.
    #[allow(
        unsafe_code,
        reason = "Adds to the live native `water` counter with a field-sized raw load and store, as the original's `c->infrastructure.water += n`."
    )]
    pub(crate) unsafe fn add_water(this: *mut Self, delta: u32) {
        // SAFETY: The caller keeps the native record live and serialized; no reference escapes.
        unsafe {
            let field = std::ptr::addr_of_mut!((*this).water);
            field.write(field.read().wrapping_add(delta));
        }
    }
    /// Get total sum of all owned track bits (`GetRailTotal`).
    ///
    /// # Safety
    /// The native record is live and serialized throughout this non-reentrant calculation.
    #[allow(
        unsafe_code,
        reason = "Reads each live native `rail` counter with a field-sized raw load, as the original's `std::accumulate` over `rail`."
    )]
    pub(crate) unsafe fn get_rail_total(this: *const Self) -> u32 {
        (RailType::RAILTYPE_BEGIN.to_underlying()..RailType::RAILTYPE_END.to_underlying())
            .fold(0_u32, |total, rt| {
                total.wrapping_add(read_field!(this, rail[usize::from(rt)]))
            })
    }
    /// `GetRoadTotal`.
    ///
    /// # Safety
    /// The native record is live and serialized throughout this non-reentrant calculation.
    #[allow(
        unsafe_code,
        reason = "Calls `get_road_tram_total`, whose contract this function's caller meets, as the original's `GetRoadTramTotal(RTT_ROAD)`."
    )]
    pub(crate) unsafe fn get_road_total(this: *const Self) -> u32 {
        // SAFETY: This function's caller meets `get_road_tram_total`'s contract, which is its own.
        unsafe { crate::company_cmd::get_road_tram_total(this, RoadTramType::RTT_ROAD) }
    }
    /// `GetTramTotal`.
    ///
    /// # Safety
    /// The native record is live and serialized throughout this non-reentrant calculation.
    #[allow(
        unsafe_code,
        reason = "Calls `get_road_tram_total`, whose contract this function's caller meets, as the original's `GetRoadTramTotal(RTT_TRAM)`."
    )]
    pub(crate) unsafe fn get_tram_total(this: *const Self) -> u32 {
        // SAFETY: This function's caller meets `get_road_tram_total`'s contract, which is its own.
        unsafe { crate::company_cmd::get_road_tram_total(this, RoadTramType::RTT_TRAM) }
    }
}

/// `Company::IsHumanID`: is this company a valid company, not controlled by a `NoAI` program?
/// If you know that `index` refers to a valid company, you can use this instead of
/// `IsValidHumanID`; `Company::Get` asserts that it is in the pool.
pub(crate) fn is_human_id(identity: &crate::company_identity::Services, index: CompanyID) -> bool {
    !(identity.is_ai)((identity.company)(index))
}

crate::abi::layouts! {
    fn abi_layout;
    "CompanyInfrastructure" ["company_economy"] => CompanyInfrastructure {
        rail, road, signal, water, station, airport,
    };
}
