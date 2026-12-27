/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The detailed types of events (`script/api/script_event_types.hpp`).
//!
//! An event crosses as one [`ScriptEvent`] record: its type and the values its class holds.
//! The native factory constructs the class the type names; one constructor below per class
//! fills the fields that class takes. The preview and merger events' methods are here too; the
//! native classes keep their values and pass them.

use crate::cargo_type::CargoType;
use crate::company::CmdBuyCompany;
use crate::company_type::CompanyID;
use crate::engine::CmdWantEnginePreview;
use crate::engine_capabilities;
use crate::engine_type::EngineID;
use crate::industry_type::IndustryID;
use crate::script_company;
use crate::script_engine;
use crate::script_error::enforce_company_mode_valid;
use crate::script_event::ScriptEventType;
use crate::script_goal::QuestionButton;
use crate::script_host::{self, Services};
use crate::script_object::CommandPlan;
use crate::script_vehicle::VehicleType;
use crate::station_type::StationID;
use crate::story_type::{StoryPageElementID, StoryPageID};
use crate::subsidy_type::SubsidyID;
use crate::tile_type::TileIndex;
use crate::town_type::TownID;
use crate::vehicle::EngineRef;
use crate::vehicle_type::VehicleID;
use crate::window_type::{WidgetID, WindowClass, WindowNumber};

/// The reasons for vehicle crashes (`ScriptEventVehicleCrashed::CrashReason`).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CrashReason(i32);
crate::enum_type::impl_underlying!(CrashReason, i32; #[cfg(test)] from_underlying);
impl CrashReason {
    /// Two trains collided
    pub const CRASH_TRAIN: Self = Self(0);
    /// Road vehicle got under a train
    pub const CRASH_RV_LEVEL_CROSSING: Self = Self(1);
    /// Road vehicle got under a landing ufo
    pub const CRASH_RV_UFO: Self = Self(2);
    /// Plane crashed on landing
    pub const CRASH_PLANE_LANDING: Self = Self(3);
    /// Aircraft crashed after it found not a single airport for landing
    pub const CRASH_AIRCRAFT_NO_AIRPORT: Self = Self(4);
    /// Vehicle was flooded
    pub const CRASH_FLOODED: Self = Self(5);
}

crate::abi::shared_records! {
    fn abi_record;
    /// One `ScriptEvent` to construct natively: its type and the constructor arguments of
    /// its class, as base integers. Fields the class does not take are zero.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    "OpenTTDScriptEvent" ["script_event"] => pub struct ScriptEvent {
        /// `ScriptEvent::GetEventType`.
        pub r#type: ScriptEventType,
        /// A vehicle.
        pub vehicle: u32,
        /// A second vehicle: `ScriptEventVehicleAutoReplaced`'s new vehicle.
        pub other_vehicle: u32,
        /// A tile.
        pub tile: u32,
        /// `ScriptEventVehicleCrashed::CrashReason`.
        pub crash_reason: CrashReason,
        /// Number of victims.
        pub victims: u32,
        /// `ScriptGoal::QuestionButton`: the button a goal question was answered with.
        pub button: u32,
        /// A station.
        pub station: u16,
        /// A subsidy.
        pub subsidy: u16,
        /// An industry.
        pub industry: u16,
        /// An engine.
        pub engine: u16,
        /// A town.
        pub town: u16,
        /// The unique ID of a goal question.
        pub unique_id: u16,
        /// A story page.
        pub page: u16,
        /// A story page element.
        pub element: u16,
        /// `ScriptWindow::WindowClass`: the class of a window.
        pub window: WindowClass,
        /// The number of a window within its class.
        pub number: WindowNumber,
        /// A widget of a window.
        pub widget: WidgetID,
        /// A company.
        pub company: u8,
        /// A second company: `ScriptEventCompanyMerger`'s new owner.
        pub other_company: u8,
        /// A `Money` value: `ScriptEventCompanyAskMerger`'s value.
        pub value: i64,
        /// A name's bytes, borrowed for the call: `ScriptEventCompanyRenamed` and
        /// `ScriptEventPresidentRenamed` copy them into their `std::string`.
        pub text: *const u8,
        /// Byte length of `text`.
        pub text_length: usize,
    }
}

impl ScriptEvent {
    /// The record without a name: a plain dispatch sends only this, so a record that
    /// points at a name reaches native code only through `ScriptTextEvent`.
    #[must_use]
    pub(crate) const fn without_text(self) -> Self {
        Self {
            text: std::ptr::null(),
            text_length: 0,
            ..self
        }
    }

    /// The record of an event class with every argument zero and no text.
    pub(crate) const fn of(r#type: ScriptEventType) -> Self {
        Self {
            r#type,
            vehicle: 0,
            other_vehicle: 0,
            tile: 0,
            crash_reason: CrashReason(0),
            victims: 0,
            button: 0,
            station: 0,
            subsidy: 0,
            industry: 0,
            engine: 0,
            town: 0,
            unique_id: 0,
            page: 0,
            element: 0,
            window: WindowClass::WC_MAIN_WINDOW,
            number: WindowNumber::from_base(0),
            widget: 0,
            company: 0,
            other_company: 0,
            value: 0,
            text: std::ptr::null(),
            text_length: 0,
        }
    }

    /// `ScriptEventVehicleCrashed(vehicle, crash_site, crash_reason, victims, company)`.
    #[must_use]
    pub const fn vehicle_crashed(
        vehicle: VehicleID,
        crash_site: TileIndex,
        crash_reason: CrashReason,
        victims: u32,
        company: CompanyID,
    ) -> Self {
        Self {
            vehicle: vehicle.base(),
            tile: crash_site.base(),
            crash_reason,
            victims,
            company: company.base(),
            ..Self::of(ScriptEventType::ET_VEHICLE_CRASHED)
        }
    }

    /// `ScriptEventDisasterZeppelinerCrashed(station)`: a zeppeliner crashed into an
    /// airport and is blocking the runway.
    #[must_use]
    pub const fn disaster_zeppeliner_crashed(station: StationID) -> Self {
        Self {
            station: station.base(),
            ..Self::of(ScriptEventType::ET_DISASTER_ZEPPELINER_CRASHED)
        }
    }

    /// `ScriptEventDisasterZeppelinerCleared(station)`: a zeppeliner crash at an airport
    /// was cleared.
    #[must_use]
    pub const fn disaster_zeppeliner_cleared(station: StationID) -> Self {
        Self {
            station: station.base(),
            ..Self::of(ScriptEventType::ET_DISASTER_ZEPPELINER_CLEARED)
        }
    }

    /// `ScriptEventSubsidyOffer(subsidy_id)`.
    #[must_use]
    pub const fn subsidy_offer(subsidy_id: SubsidyID) -> Self {
        Self {
            subsidy: subsidy_id.base(),
            ..Self::of(ScriptEventType::ET_SUBSIDY_OFFER)
        }
    }

    /// `ScriptEventSubsidyOfferExpired(subsidy_id)`.
    #[must_use]
    pub const fn subsidy_offer_expired(subsidy_id: SubsidyID) -> Self {
        Self {
            subsidy: subsidy_id.base(),
            ..Self::of(ScriptEventType::ET_SUBSIDY_OFFER_EXPIRED)
        }
    }

    /// `ScriptEventSubsidyAwarded(subsidy_id)`.
    #[must_use]
    pub const fn subsidy_awarded(subsidy_id: SubsidyID) -> Self {
        Self {
            subsidy: subsidy_id.base(),
            ..Self::of(ScriptEventType::ET_SUBSIDY_AWARDED)
        }
    }

    /// `ScriptEventSubsidyExpired(subsidy_id)`.
    #[must_use]
    pub const fn subsidy_expired(subsidy_id: SubsidyID) -> Self {
        Self {
            subsidy: subsidy_id.base(),
            ..Self::of(ScriptEventType::ET_SUBSIDY_EXPIRED)
        }
    }

    /// `ScriptEventEnginePreview(engine)`: an engine was offered to test.
    #[must_use]
    pub const fn engine_preview(engine: EngineID) -> Self {
        Self {
            engine: engine.base(),
            ..Self::of(ScriptEventType::ET_ENGINE_PREVIEW)
        }
    }

    /// `ScriptEventEngineAvailable(engine)`: an engine is available.
    #[must_use]
    pub const fn engine_available(engine: EngineID) -> Self {
        Self {
            engine: engine.base(),
            ..Self::of(ScriptEventType::ET_ENGINE_AVAILABLE)
        }
    }

    /// `ScriptEventIndustryOpen(industry_id)`.
    #[must_use]
    pub const fn industry_open(industry_id: IndustryID) -> Self {
        Self {
            industry: industry_id.base(),
            ..Self::of(ScriptEventType::ET_INDUSTRY_OPEN)
        }
    }

    /// `ScriptEventIndustryClose(industry_id)`.
    #[must_use]
    pub const fn industry_close(industry_id: IndustryID) -> Self {
        Self {
            industry: industry_id.base(),
            ..Self::of(ScriptEventType::ET_INDUSTRY_CLOSE)
        }
    }

    /// `ScriptEventStationFirstVehicle(station, vehicle)`.
    #[must_use]
    pub const fn station_first_vehicle(station: StationID, vehicle: VehicleID) -> Self {
        Self {
            station: station.base(),
            vehicle: vehicle.base(),
            ..Self::of(ScriptEventType::ET_STATION_FIRST_VEHICLE)
        }
    }

    /// `ScriptEventVehicleLost(vehicle_id)`: a vehicle can't find its way to its destination.
    #[must_use]
    pub const fn vehicle_lost(vehicle_id: VehicleID) -> Self {
        Self {
            vehicle: vehicle_id.base(),
            ..Self::of(ScriptEventType::ET_VEHICLE_LOST)
        }
    }

    /// `ScriptEventVehicleUnprofitable(vehicle_id)`: a vehicle lost money last year.
    #[must_use]
    pub const fn vehicle_unprofitable(vehicle_id: VehicleID) -> Self {
        Self {
            vehicle: vehicle_id.base(),
            ..Self::of(ScriptEventType::ET_VEHICLE_UNPROFITABLE)
        }
    }

    /// `ScriptEventVehicleWaitingInDepot(vehicle_id)`: a vehicle has arrived a depot and is
    /// now waiting there.
    #[must_use]
    pub const fn vehicle_waiting_in_depot(vehicle_id: VehicleID) -> Self {
        Self {
            vehicle: vehicle_id.base(),
            ..Self::of(ScriptEventType::ET_VEHICLE_WAITING_IN_DEPOT)
        }
    }

    /// `ScriptEventVehicleAutoReplaced(old_id, new_id)`: a vehicle has been replaced by
    /// autoreplace.
    #[must_use]
    pub const fn vehicle_auto_replaced(old_id: VehicleID, new_id: VehicleID) -> Self {
        Self {
            vehicle: old_id.base(),
            other_vehicle: new_id.base(),
            ..Self::of(ScriptEventType::ET_VEHICLE_AUTOREPLACED)
        }
    }

    /// `ScriptEventTownFounded(town)`.
    #[must_use]
    pub const fn town_founded(town: TownID) -> Self {
        Self {
            town: town.base(),
            ..Self::of(ScriptEventType::ET_TOWN_FOUNDED)
        }
    }

    /// `ScriptEventAircraftDestTooFar(vehicle_id)`.
    #[must_use]
    pub const fn aircraft_dest_too_far(vehicle_id: VehicleID) -> Self {
        Self {
            vehicle: vehicle_id.base(),
            ..Self::of(ScriptEventType::ET_AIRCRAFT_DEST_TOO_FAR)
        }
    }

    /// `ScriptEventExclusiveTransportRights(company, town)`.
    #[must_use]
    pub const fn exclusive_transport_rights(company: CompanyID, town: TownID) -> Self {
        Self {
            company: company.base(),
            town: town.base(),
            ..Self::of(ScriptEventType::ET_EXCLUSIVE_TRANSPORT_RIGHTS)
        }
    }

    /// `ScriptEventCompanyNew(owner)`.
    #[must_use]
    pub const fn company_new(owner: CompanyID) -> Self {
        Self {
            company: owner.base(),
            ..Self::of(ScriptEventType::ET_COMPANY_NEW)
        }
    }

    /// `ScriptEventCompanyInTrouble(owner)`.
    #[must_use]
    pub const fn company_in_trouble(owner: CompanyID) -> Self {
        Self {
            company: owner.base(),
            ..Self::of(ScriptEventType::ET_COMPANY_IN_TROUBLE)
        }
    }

    /// `ScriptEventCompanyAskMerger(owner, value)`.
    #[must_use]
    pub const fn company_ask_merger(owner: CompanyID, value: i64) -> Self {
        Self {
            company: owner.base(),
            value,
            ..Self::of(ScriptEventType::ET_COMPANY_ASK_MERGER)
        }
    }

    /// `ScriptEventCompanyMerger(old_owner, new_owner)`.
    #[must_use]
    pub const fn company_merger(old_owner: CompanyID, new_owner: CompanyID) -> Self {
        Self {
            company: old_owner.base(),
            other_company: new_owner.base(),
            ..Self::of(ScriptEventType::ET_COMPANY_MERGER)
        }
    }

    /// `ScriptEventCompanyBankrupt(owner)`.
    #[must_use]
    pub const fn company_bankrupt(owner: CompanyID) -> Self {
        Self {
            company: owner.base(),
            ..Self::of(ScriptEventType::ET_COMPANY_BANKRUPT)
        }
    }

    /// `ScriptEventRoadReconstruction(company, town)`.
    #[must_use]
    pub const fn road_reconstruction(company: CompanyID, town: TownID) -> Self {
        Self {
            company: company.base(),
            town: town.base(),
            ..Self::of(ScriptEventType::ET_ROAD_RECONSTRUCTION)
        }
    }

    /// `ScriptEventWindowWidgetClick(window, number, widget)`: a user clicked on a highlighted
    /// widget.
    #[must_use]
    pub const fn window_widget_click(
        window: WindowClass,
        number: WindowNumber,
        widget: WidgetID,
    ) -> Self {
        Self {
            window,
            number,
            widget,
            ..Self::of(ScriptEventType::ET_WINDOW_WIDGET_CLICK)
        }
    }

    /// `ScriptEventGoalQuestionAnswer(uniqueid, company, button)`: a company answered a
    /// question.
    #[must_use]
    pub const fn goal_question_answer(
        uniqueid: u16,
        company: CompanyID,
        button: QuestionButton,
    ) -> Self {
        Self {
            unique_id: uniqueid,
            company: company.base(),
            button: button.to_underlying(),
            ..Self::of(ScriptEventType::ET_GOAL_QUESTION_ANSWER)
        }
    }

    /// `ScriptEventStoryPageButtonClick(company_id, page_id, element_id)`: a story page
    /// push button was clicked.
    #[must_use]
    pub const fn story_page_button_click(
        company_id: CompanyID,
        page_id: StoryPageID,
        element_id: StoryPageElementID,
    ) -> Self {
        Self {
            company: company_id.base(),
            page: page_id.base(),
            element: element_id.base(),
            ..Self::of(ScriptEventType::ET_STORYPAGE_BUTTON_CLICK)
        }
    }

    /// `ScriptEventStoryPageTileSelect(company_id, page_id, element_id, tile_index)`: a tile
    /// was selected with a story page button.
    #[must_use]
    pub const fn story_page_tile_select(
        company_id: CompanyID,
        page_id: StoryPageID,
        element_id: StoryPageElementID,
        tile_index: TileIndex,
    ) -> Self {
        Self {
            company: company_id.base(),
            page: page_id.base(),
            element: element_id.base(),
            tile: tile_index.base(),
            ..Self::of(ScriptEventType::ET_STORYPAGE_TILE_SELECT)
        }
    }

    /// `ScriptEventStoryPageVehicleSelect(company_id, page_id, element_id, vehicle_id)`: a
    /// vehicle was selected with a story page button.
    #[must_use]
    pub const fn story_page_vehicle_select(
        company_id: CompanyID,
        page_id: StoryPageID,
        element_id: StoryPageElementID,
        vehicle_id: VehicleID,
    ) -> Self {
        Self {
            company: company_id.base(),
            page: page_id.base(),
            element: element_id.base(),
            vehicle: vehicle_id.base(),
            ..Self::of(ScriptEventType::ET_STORYPAGE_VEHICLE_SELECT)
        }
    }
}

/// `ScriptEventEnginePreview`, as its methods read it: the engine the preview is for. A company
/// does not own a previewed engine yet, so [`Self::get_valid_engine`] is not
/// `ScriptEngine::IsValidEngine`: it checks no company and sets no error.
#[derive(Clone, Copy)]
pub(crate) struct ScriptEventEnginePreview {
    /// The engine the preview is for.
    pub(crate) engine: EngineID,
}

impl ScriptEventEnginePreview {
    /// `IsEngineValid`: the engine when it is still valid, for the queries that read it.
    fn get_valid_engine(self, s: &Services) -> Option<EngineRef> {
        let engines = script_host::engines(s);
        engine_capabilities::get_if_valid(engines.capabilities, self.engine)
            .filter(|&e| crate::engine::is_enabled(e))
    }

    /// `IsEngineValid`: check whether the engine from this preview is still valid.
    pub(crate) fn is_engine_valid(self, s: &Services) -> bool {
        self.get_valid_engine(s).is_some()
    }

    /// `GetCargoType`: get the cargo-type of the offered engine. In case it can transport
    /// multiple cargoes, it returns the first/main.
    pub(crate) fn get_cargo_type(self, s: &Services) -> CargoType {
        self.get_valid_engine(s)
            .map_or(CargoType::INVALID_CARGO, |e| {
                script_engine::cargo_type_of(script_host::engines(s).capabilities, e)
            })
    }

    /// `GetCapacity`: get the capacity of the offered engine. In case it can transport multiple
    /// cargoes, it returns the first/main.
    pub(crate) fn get_capacity(self, s: &Services) -> i32 {
        self.get_valid_engine(s)
            .and_then(|e| script_engine::capacity_of(script_host::engines(s).capabilities, e))
            .map_or(-1, u32::cast_signed)
    }

    /// `GetMaxSpeed`: get the maximum speed of the offered engine.
    pub(crate) fn get_max_speed(self, s: &Services) -> i32 {
        self.get_valid_engine(s).map_or(-1, |e| {
            script_engine::max_speed_of(script_host::engines(s).capabilities, e).cast_signed()
        })
    }

    /// `GetPrice`: get the new cost of the offered engine.
    pub(crate) fn get_price(self, s: &Services) -> i64 {
        self.get_valid_engine(s).map_or(-1, |e| {
            engine_capabilities::get_cost(script_host::engines(s).capabilities, e)
        })
    }

    /// `GetRunningCost`: get the running cost of the offered engine.
    pub(crate) fn get_running_cost(self, s: &Services) -> i64 {
        self.get_valid_engine(s).map_or(-1, |e| {
            engine_capabilities::get_running_cost(script_host::engines(s).capabilities, e)
        })
    }

    /// `GetVehicleType`: get the type of the offered engine.
    pub(crate) fn get_vehicle_type(self, s: &Services) -> VehicleType {
        self.get_valid_engine(s)
            .map_or(VehicleType::VT_INVALID, script_engine::vehicle_type_of)
    }

    /// `AcceptPreview`: accept the engine preview.
    pub(crate) fn accept_preview(self, s: &Services, plan: &mut CommandPlan) -> bool {
        if !enforce_company_mode_valid(s.command.shared) {
            return false;
        }
        if !self.is_engine_valid(s) {
            return false;
        }

        plan.write(&CmdWantEnginePreview {
            engine_id: self.engine,
        });
        true
    }
}

/// `ScriptEventCompanyAskMerger::AcceptMerger`: take over the company `owner` for this merger.
pub(crate) fn accept_merger(
    s: &Services,
    owner: script_company::CompanyID,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_company_mode_valid(s.command.shared) {
        return false;
    }

    plan.write(&CmdBuyCompany {
        target_company: script_company::from_script_company_id(owner),
        hostile_takeover: false,
    });
    true
}

/// `ScriptEventEnginePreview::IsEngineValid`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_engine_preview_is_engine_valid(
    s: &Services,
    engine: u16,
) -> u8 {
    u8::from(
        ScriptEventEnginePreview {
            engine: EngineID::from_base(engine),
        }
        .is_engine_valid(s),
    )
}

/// `ScriptEventEnginePreview::GetCargoType`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_engine_preview_cargo_type(s: &Services, engine: u16) -> u8 {
    ScriptEventEnginePreview {
        engine: EngineID::from_base(engine),
    }
    .get_cargo_type(s)
    .base()
}

/// `ScriptEventEnginePreview::GetCapacity`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_engine_preview_capacity(s: &Services, engine: u16) -> i32 {
    ScriptEventEnginePreview {
        engine: EngineID::from_base(engine),
    }
    .get_capacity(s)
}

/// `ScriptEventEnginePreview::GetMaxSpeed`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_engine_preview_max_speed(s: &Services, engine: u16) -> i32 {
    ScriptEventEnginePreview {
        engine: EngineID::from_base(engine),
    }
    .get_max_speed(s)
}

/// `ScriptEventEnginePreview::GetPrice`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_engine_preview_price(s: &Services, engine: u16) -> i64 {
    ScriptEventEnginePreview {
        engine: EngineID::from_base(engine),
    }
    .get_price(s)
}

/// `ScriptEventEnginePreview::GetRunningCost`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_engine_preview_running_cost(
    s: &Services,
    engine: u16,
) -> i64 {
    ScriptEventEnginePreview {
        engine: EngineID::from_base(engine),
    }
    .get_running_cost(s)
}

/// `ScriptEventEnginePreview::GetVehicleType`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_engine_preview_vehicle_type(
    s: &Services,
    engine: u16,
) -> VehicleType {
    ScriptEventEnginePreview {
        engine: EngineID::from_base(engine),
    }
    .get_vehicle_type(s)
}

/// `ScriptEventEnginePreview::AcceptPreview`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_engine_preview_accept(
    plan: &mut CommandPlan,
    s: &Services,
    engine: u16,
) -> u8 {
    u8::from(
        ScriptEventEnginePreview {
            engine: EngineID::from_base(engine),
        }
        .accept_preview(s, plan),
    )
}

/// `ScriptEventCompanyAskMerger::AcceptMerger`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_event_accept_merger(
    plan: &mut CommandPlan,
    s: &Services,
    owner: script_company::CompanyID,
) -> u8 {
    u8::from(accept_merger(s, owner, plan))
}
