/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Data tables for `NewGRF` debugging (`table/newgrf_debug_data.h`).

use openttd_kernels::gui_api::InspectFeature;
use openttd_kernels::newgrf_callbacks::{
    AirportTileCallbackMask, AirportTileCallbackMasks, CallbackID, HouseCallbackMask,
    HouseCallbackMasks, IndustryCallbackMask, IndustryCallbackMasks, IndustryTileCallbackMask,
    IndustryTileCallbackMasks, ObjectCallbackMask, ObjectCallbackMasks, RoadStopCallbackMask,
    RoadStopCallbackMasks, StationCallbackMask, StationCallbackMasks, VehicleCallbackMask,
    VehicleCallbackMasks,
};

/// `NIType`: the type of a property to show, providing an appropriate representation in the GUI.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct NIType(u8);

impl NIType {
    /// `NIT_INT`: the property is a simple integer.
    pub(super) const NIT_INT: Self = Self(0);
    /// `NIT_CARGO`: the property is a cargo.
    pub(super) const NIT_CARGO: Self = Self(1);
}

/// Which cargo slot of an industry an [`NIProperty`] reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum NIPropertySource {
    /// `Industry::GetProduced(slot).cargo`.
    IndustryProducedCargo(usize),
    /// `Industry::GetAccepted(slot).cargo`.
    IndustryAcceptedCargo(usize),
}

/// `NIProperty`: representation of the data from a `NewGRF` property.
pub(super) struct NIProperty {
    /// A (human readable) name for the property.
    pub(super) name: &'static str,
    /// Where to read the value from the instance.
    pub(super) source: NIPropertySource,
    /// The number of the property.
    pub(super) prop: u8,
    /// How to display the value.
    pub(super) r#type: NIType,
}

/// The callback mask bit that needs to be set for an [`NICallback`] to be enabled, or `Unmasked`
/// (`std::monostate`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CallbackMaskBit {
    /// `std::monostate`: callback is unmasked.
    Unmasked,
    /// `VehicleCallbackMask`.
    Vehicle(VehicleCallbackMask),
    /// `StationCallbackMask`.
    Station(StationCallbackMask),
    /// `RoadStopCallbackMask`.
    RoadStop(RoadStopCallbackMask),
    /// `HouseCallbackMask`.
    House(HouseCallbackMask),
    /// `IndustryCallbackMask`.
    Industry(IndustryCallbackMask),
    /// `IndustryTileCallbackMask`.
    IndustryTile(IndustryTileCallbackMask),
    /// `ObjectCallbackMask`.
    Object(ObjectCallbackMask),
    /// `AirportTileCallbackMask`.
    AirportTile(AirportTileCallbackMask),
}

impl CallbackMaskBit {
    /// Test whether `value` has this callback's mask bit set (`std::visit(visitor{value}, cb_bit)`).
    #[expect(
        clippy::cast_possible_truncation,
        reason = "each callback mask is widened to u32 by the reader and cast back to its original storage width"
    )]
    pub(super) fn test(self, value: u32) -> bool {
        match self {
            Self::Unmasked => false,
            Self::Vehicle(bit) => VehicleCallbackMasks::from_base(value as u16).test(bit),
            Self::Station(bit) => StationCallbackMasks::from_base(value as u16).test(bit),
            Self::RoadStop(bit) => RoadStopCallbackMasks::from_base(value as u8).test(bit),
            Self::House(bit) => HouseCallbackMasks::from_base(value as u16).test(bit),
            Self::Industry(bit) => IndustryCallbackMasks::from_base(value as u16).test(bit),
            Self::IndustryTile(bit) => IndustryTileCallbackMasks::from_base(value as u8).test(bit),
            Self::Object(bit) => ObjectCallbackMasks::from_base(value as u8).test(bit),
            Self::AirportTile(bit) => AirportTileCallbackMasks::from_base(value as u8).test(bit),
        }
    }
}

/// `NICallback`: representation of the available callbacks with information on when they actually
/// apply.
pub(super) struct NICallback {
    /// The human readable name of the callback.
    pub(super) name: &'static str,
    /// The bit that needs to be set for this callback to be enabled.
    pub(super) cb_bit: CallbackMaskBit,
    /// The number of the callback.
    pub(super) cb_id: CallbackID,
}

/// `NIVariable`: representation of a `NewGRF` variable.
pub(super) struct NIVariable {
    /// Human readable name of the variable.
    pub(super) name: &'static str,
    /// Variable number.
    pub(super) var: u8,
}

/// Static tables for one [`InspectFeature`] (`NIFeature`).
pub(super) struct NIFeatureData {
    /// The properties associated with this feature.
    pub(super) properties: &'static [NIProperty],
    /// The callbacks associated with this feature.
    pub(super) callbacks: &'static [NICallback],
    /// The variables associated with this feature.
    pub(super) variables: &'static [NIVariable],
}

/// Build an [`NIVariable`] row.
const fn niv(var: u8, name: &'static str) -> NIVariable {
    NIVariable { name, var }
}

/// Build an [`NICallback`] row.
const fn nic(cb_id: CallbackID, name: &'static str, cb_bit: CallbackMaskBit) -> NICallback {
    NICallback {
        name,
        cb_bit,
        cb_id,
    }
}

/// Build an industry produced cargo [`NIProperty`] row.
const fn nip_produced_cargo(slot: usize, name: &'static str) -> NIProperty {
    NIProperty {
        name,
        source: NIPropertySource::IndustryProducedCargo(slot),
        prop: 0x25,
        r#type: NIType::NIT_CARGO,
    }
}

/// Build an industry accepted cargo [`NIProperty`] row.
const fn nip_accepted_cargo(slot: usize, name: &'static str) -> NIProperty {
    NIProperty {
        name,
        source: NIPropertySource::IndustryAcceptedCargo(slot),
        prop: 0x26,
        r#type: NIType::NIT_CARGO,
    }
}

// === NewGRF Vehicles ===

const NIC_VEHICLES: &[NICallback] = &[
    nic(
        CallbackID::CBID_VEHICLE_VISUAL_EFFECT,
        "CBID_VEHICLE_VISUAL_EFFECT",
        CallbackMaskBit::Vehicle(VehicleCallbackMask::VisualEffect),
    ),
    nic(
        CallbackID::CBID_VEHICLE_LENGTH,
        "CBID_VEHICLE_LENGTH",
        CallbackMaskBit::Vehicle(VehicleCallbackMask::Length),
    ),
    nic(
        CallbackID::CBID_VEHICLE_LOAD_AMOUNT,
        "CBID_VEHICLE_LOAD_AMOUNT",
        CallbackMaskBit::Vehicle(VehicleCallbackMask::LoadAmount),
    ),
    nic(
        CallbackID::CBID_VEHICLE_REFIT_CAPACITY,
        "CBID_VEHICLE_REFIT_CAPACITY",
        CallbackMaskBit::Vehicle(VehicleCallbackMask::RefitCapacity),
    ),
    nic(
        CallbackID::CBID_VEHICLE_ARTIC_ENGINE,
        "CBID_VEHICLE_ARTIC_ENGINE",
        CallbackMaskBit::Vehicle(VehicleCallbackMask::ArticEngine),
    ),
    nic(
        CallbackID::CBID_VEHICLE_CARGO_SUFFIX,
        "CBID_VEHICLE_CARGO_SUFFIX",
        CallbackMaskBit::Vehicle(VehicleCallbackMask::CargoSuffix),
    ),
    nic(
        CallbackID::CBID_TRAIN_ALLOW_WAGON_ATTACH,
        "CBID_TRAIN_ALLOW_WAGON_ATTACH",
        CallbackMaskBit::Unmasked,
    ),
    nic(
        CallbackID::CBID_VEHICLE_ADDITIONAL_TEXT,
        "CBID_VEHICLE_ADDITIONAL_TEXT",
        CallbackMaskBit::Unmasked,
    ),
    nic(
        CallbackID::CBID_VEHICLE_COLOUR_MAPPING,
        "CBID_VEHICLE_COLOUR_MAPPING",
        CallbackMaskBit::Vehicle(VehicleCallbackMask::ColourRemap),
    ),
    nic(
        CallbackID::CBID_VEHICLE_START_STOP_CHECK,
        "CBID_VEHICLE_START_STOP_CHECK",
        CallbackMaskBit::Unmasked,
    ),
    nic(
        CallbackID::CBID_VEHICLE_32DAY_CALLBACK,
        "CBID_VEHICLE_32DAY_CALLBACK",
        CallbackMaskBit::Unmasked,
    ),
    nic(
        CallbackID::CBID_VEHICLE_SOUND_EFFECT,
        "CBID_VEHICLE_SOUND_EFFECT",
        CallbackMaskBit::Vehicle(VehicleCallbackMask::SoundEffect),
    ),
    nic(
        CallbackID::CBID_VEHICLE_AUTOREPLACE_SELECTION,
        "CBID_VEHICLE_AUTOREPLACE_SELECTION",
        CallbackMaskBit::Unmasked,
    ),
    nic(
        CallbackID::CBID_VEHICLE_MODIFY_PROPERTY,
        "CBID_VEHICLE_MODIFY_PROPERTY",
        CallbackMaskBit::Unmasked,
    ),
    nic(
        CallbackID::CBID_VEHICLE_NAME,
        "CBID_VEHICLE_NAME",
        CallbackMaskBit::Vehicle(VehicleCallbackMask::Name),
    ),
];

const NIV_VEHICLES: &[NIVariable] = &[
    niv(0x40, "position in consist and length"),
    niv(0x41, "position and length of chain of same vehicles"),
    niv(0x42, "transported cargo types"),
    niv(0x43, "player info"),
    niv(0x44, "aircraft info"),
    niv(0x45, "curvature info"),
    niv(0x46, "motion counter"),
    niv(0x47, "vehicle cargo info"),
    niv(0x48, "vehicle type info"),
    niv(0x49, "year of construction"),
    niv(0x4A, "current rail/road type info"),
    niv(0x4B, "long date of last service"),
    niv(0x4C, "current max speed"),
    niv(0x4D, "position in articulated vehicle"),
    niv(0x60, "count vehicle id occurrences"),
    // 0x61 not useful, since it requires register 0x10F
    niv(0x62, "curvature/position difference to other vehicle"),
    niv(0x63, "tile compatibility wrt. track-type"),
];

// === NewGRF station (tiles) ===

const NIC_STATIONS: &[NICallback] = &[
    nic(
        CallbackID::CBID_STATION_AVAILABILITY,
        "CBID_STATION_AVAILABILITY",
        CallbackMaskBit::Station(StationCallbackMask::Avail),
    ),
    nic(
        CallbackID::CBID_STATION_DRAW_TILE_LAYOUT,
        "CBID_STATION_DRAW_TILE_LAYOUT",
        CallbackMaskBit::Station(StationCallbackMask::DrawTileLayout),
    ),
    nic(
        CallbackID::CBID_STATION_BUILD_TILE_LAYOUT,
        "CBID_STATION_BUILD_TILE_LAYOUT",
        CallbackMaskBit::Unmasked,
    ),
    nic(
        CallbackID::CBID_STATION_ANIMATION_TRIGGER,
        "CBID_STATION_ANIMATION_TRIGGER",
        CallbackMaskBit::Unmasked,
    ),
    nic(
        CallbackID::CBID_STATION_ANIMATION_NEXT_FRAME,
        "CBID_STATION_ANIMATION_NEXT_FRAME",
        CallbackMaskBit::Station(StationCallbackMask::AnimationNextFrame),
    ),
    nic(
        CallbackID::CBID_STATION_ANIMATION_SPEED,
        "CBID_STATION_ANIMATION_SPEED",
        CallbackMaskBit::Station(StationCallbackMask::AnimationSpeed),
    ),
    nic(
        CallbackID::CBID_STATION_LAND_SLOPE_CHECK,
        "CBID_STATION_LAND_SLOPE_CHECK",
        CallbackMaskBit::Station(StationCallbackMask::SlopeCheck),
    ),
];

const NIV_STATIONS: &[NIVariable] = &[
    niv(0x40, "platform info and relative position"),
    niv(
        0x41,
        "platform info and relative position for individually built sections",
    ),
    niv(0x42, "terrain and track type"),
    niv(0x43, "player info"),
    niv(0x44, "path signalling info"),
    niv(0x45, "rail continuation info"),
    niv(0x46, "platform info and relative position from middle"),
    niv(
        0x47,
        "platform info and relative position from middle for individually built sections",
    ),
    niv(0x48, "bitmask of accepted cargoes"),
    niv(
        0x49,
        "platform info and relative position of same-direction section",
    ),
    niv(0x4A, "current animation frame"),
    niv(0x60, "amount of cargo waiting"),
    niv(0x61, "time since last cargo pickup"),
    niv(0x62, "rating of cargo"),
    niv(0x63, "time spent on route"),
    niv(0x64, "information about last vehicle picking cargo up"),
    niv(0x65, "amount of cargo acceptance"),
    niv(0x66, "animation frame of nearby tile"),
    niv(0x67, "land info of nearby tiles"),
    niv(0x68, "station info of nearby tiles"),
    niv(0x69, "information about cargo accepted in the past"),
    niv(0x6A, "GRFID of nearby station tiles"),
    niv(0x6B, "station ID of nearby tiles"),
];

// === NewGRF house tiles ===

const NIC_HOUSE: &[NICallback] = &[
    nic(
        CallbackID::CBID_HOUSE_ALLOW_CONSTRUCTION,
        "CBID_HOUSE_ALLOW_CONSTRUCTION",
        CallbackMaskBit::House(HouseCallbackMask::AllowConstruction),
    ),
    nic(
        CallbackID::CBID_HOUSE_ANIMATION_NEXT_FRAME,
        "CBID_HOUSE_ANIMATION_NEXT_FRAME",
        CallbackMaskBit::House(HouseCallbackMask::AnimationNextFrame),
    ),
    nic(
        CallbackID::CBID_HOUSE_ANIMATION_TRIGGER_TILE_LOOP,
        "CBID_HOUSE_ANIMATION_TRIGGER_TILE_LOOP",
        CallbackMaskBit::House(HouseCallbackMask::AnimationTriggerTileLoop),
    ),
    nic(
        CallbackID::CBID_HOUSE_ANIMATION_TRIGGER_CONSTRUCTION_STAGE_CHANGED,
        "CBID_HOUSE_ANIMATION_TRIGGER_CONSTRUCTION_STAGE_CHANGED",
        CallbackMaskBit::House(HouseCallbackMask::AnimationTriggerConstructionStageChanged),
    ),
    nic(
        CallbackID::CBID_HOUSE_COLOUR,
        "CBID_HOUSE_COLOUR",
        CallbackMaskBit::House(HouseCallbackMask::Colour),
    ),
    nic(
        CallbackID::CBID_HOUSE_CARGO_ACCEPTANCE,
        "CBID_HOUSE_CARGO_ACCEPTANCE",
        CallbackMaskBit::House(HouseCallbackMask::CargoAcceptance),
    ),
    nic(
        CallbackID::CBID_HOUSE_ANIMATION_SPEED,
        "CBID_HOUSE_ANIMATION_SPEED",
        CallbackMaskBit::House(HouseCallbackMask::AnimationSpeed),
    ),
    nic(
        CallbackID::CBID_HOUSE_DESTRUCTION,
        "CBID_HOUSE_DESTRUCTION",
        CallbackMaskBit::House(HouseCallbackMask::Destruction),
    ),
    nic(
        CallbackID::CBID_HOUSE_ACCEPT_CARGO,
        "CBID_HOUSE_ACCEPT_CARGO",
        CallbackMaskBit::House(HouseCallbackMask::AcceptCargo),
    ),
    nic(
        CallbackID::CBID_HOUSE_PRODUCE_CARGO,
        "CBID_HOUSE_PRODUCE_CARGO",
        CallbackMaskBit::House(HouseCallbackMask::ProduceCargo),
    ),
    nic(
        CallbackID::CBID_HOUSE_DENY_DESTRUCTION,
        "CBID_HOUSE_DENY_DESTRUCTION",
        CallbackMaskBit::House(HouseCallbackMask::DenyDestruction),
    ),
    nic(
        CallbackID::CBID_HOUSE_ANIMATION_TRIGGER_WATCHED_CARGO_ACCEPTED,
        "CBID_HOUSE_ANIMATION_TRIGGER_WATCHED_CARGO_ACCEPTED",
        CallbackMaskBit::Unmasked,
    ),
    nic(
        CallbackID::CBID_HOUSE_CUSTOM_NAME,
        "CBID_HOUSE_CUSTOM_NAME",
        CallbackMaskBit::Unmasked,
    ),
    nic(
        CallbackID::CBID_HOUSE_DRAW_FOUNDATIONS,
        "CBID_HOUSE_DRAW_FOUNDATIONS",
        CallbackMaskBit::House(HouseCallbackMask::DrawFoundations),
    ),
    nic(
        CallbackID::CBID_HOUSE_AUTOSLOPE,
        "CBID_HOUSE_AUTOSLOPE",
        CallbackMaskBit::House(HouseCallbackMask::Autoslope),
    ),
];

const NIV_HOUSE: &[NIVariable] = &[
    niv(0x40, "construction stage of tile and pseudo-random value"),
    niv(0x41, "age of building in years"),
    niv(0x42, "town zone"),
    niv(0x43, "terrain type"),
    niv(0x44, "building counts"),
    niv(0x45, "town expansion bits"),
    niv(0x46, "current animation frame"),
    niv(0x47, "xy coordinate of the building"),
    niv(0x60, "other building counts (old house type)"),
    niv(0x61, "other building counts (new house type)"),
    niv(0x62, "land info of nearby tiles"),
    niv(0x63, "current animation frame of nearby house tile"),
    niv(0x64, "cargo acceptance history of nearby stations"),
    niv(0x65, "distance of nearest house matching a given criterion"),
    niv(0x66, "class and ID of nearby house tile"),
    niv(0x67, "GRFID of nearby house tile"),
];

// === NewGRF industry tiles ===

const NIC_INDUSTRYTILES: &[NICallback] = &[
    nic(
        CallbackID::CBID_INDTILE_ANIMATION_TRIGGER,
        "CBID_INDTILE_ANIMATION_TRIGGER",
        CallbackMaskBit::Unmasked,
    ),
    nic(
        CallbackID::CBID_INDTILE_ANIMATION_NEXT_FRAME,
        "CBID_INDTILE_ANIMATION_NEXT_FRAME",
        CallbackMaskBit::IndustryTile(IndustryTileCallbackMask::AnimationNextFrame),
    ),
    nic(
        CallbackID::CBID_INDTILE_ANIMATION_SPEED,
        "CBID_INDTILE_ANIMATION_SPEED",
        CallbackMaskBit::IndustryTile(IndustryTileCallbackMask::AnimationSpeed),
    ),
    nic(
        CallbackID::CBID_INDTILE_CARGO_ACCEPTANCE,
        "CBID_INDTILE_CARGO_ACCEPTANCE",
        CallbackMaskBit::IndustryTile(IndustryTileCallbackMask::CargoAcceptance),
    ),
    nic(
        CallbackID::CBID_INDTILE_ACCEPT_CARGO,
        "CBID_INDTILE_ACCEPT_CARGO",
        CallbackMaskBit::IndustryTile(IndustryTileCallbackMask::AcceptCargo),
    ),
    nic(
        CallbackID::CBID_INDTILE_SHAPE_CHECK,
        "CBID_INDTILE_SHAPE_CHECK",
        CallbackMaskBit::IndustryTile(IndustryTileCallbackMask::ShapeCheck),
    ),
    nic(
        CallbackID::CBID_INDTILE_DRAW_FOUNDATIONS,
        "CBID_INDTILE_DRAW_FOUNDATIONS",
        CallbackMaskBit::IndustryTile(IndustryTileCallbackMask::DrawFoundations),
    ),
    nic(
        CallbackID::CBID_INDTILE_AUTOSLOPE,
        "CBID_INDTILE_AUTOSLOPE",
        CallbackMaskBit::IndustryTile(IndustryTileCallbackMask::Autoslope),
    ),
];

const NIV_INDUSTRYTILES: &[NIVariable] = &[
    niv(0x40, "construction stage of tile"),
    niv(0x41, "ground type"),
    niv(0x42, "current town zone in nearest town"),
    niv(0x43, "relative position"),
    niv(0x44, "animation frame"),
    niv(0x60, "land info of nearby tiles"),
    niv(0x61, "animation stage of nearby tiles"),
    niv(0x62, "get industry or airport tile ID at offset"),
];

// === NewGRF industries ===

const NIP_INDUSTRIES: &[NIProperty] = &[
    nip_produced_cargo(0, "produced cargo 0"),
    nip_produced_cargo(1, "produced cargo 1"),
    nip_produced_cargo(2, "produced cargo 2"),
    nip_produced_cargo(3, "produced cargo 3"),
    nip_produced_cargo(4, "produced cargo 4"),
    nip_produced_cargo(5, "produced cargo 5"),
    nip_produced_cargo(6, "produced cargo 6"),
    nip_produced_cargo(7, "produced cargo 7"),
    nip_produced_cargo(8, "produced cargo 8"),
    nip_produced_cargo(9, "produced cargo 9"),
    nip_produced_cargo(10, "produced cargo 10"),
    nip_produced_cargo(11, "produced cargo 11"),
    nip_produced_cargo(12, "produced cargo 12"),
    nip_produced_cargo(13, "produced cargo 13"),
    nip_produced_cargo(14, "produced cargo 14"),
    nip_produced_cargo(15, "produced cargo 15"),
    nip_accepted_cargo(0, "accepted cargo 0"),
    nip_accepted_cargo(1, "accepted cargo 1"),
    nip_accepted_cargo(2, "accepted cargo 2"),
    nip_accepted_cargo(3, "accepted cargo 3"),
    nip_accepted_cargo(4, "accepted cargo 4"),
    nip_accepted_cargo(5, "accepted cargo 5"),
    nip_accepted_cargo(6, "accepted cargo 6"),
    nip_accepted_cargo(7, "accepted cargo 7"),
    nip_accepted_cargo(8, "accepted cargo 8"),
    nip_accepted_cargo(9, "accepted cargo 9"),
    nip_accepted_cargo(10, "accepted cargo 10"),
    nip_accepted_cargo(11, "accepted cargo 11"),
    nip_accepted_cargo(12, "accepted cargo 12"),
    nip_accepted_cargo(13, "accepted cargo 13"),
    nip_accepted_cargo(14, "accepted cargo 14"),
    nip_accepted_cargo(15, "accepted cargo 15"),
];

const NIC_INDUSTRIES: &[NICallback] = &[
    nic(
        CallbackID::CBID_INDUSTRY_PROBABILITY,
        "CBID_INDUSTRY_PROBABILITY",
        CallbackMaskBit::Industry(IndustryCallbackMask::Probability),
    ),
    nic(
        CallbackID::CBID_INDUSTRY_LOCATION,
        "CBID_INDUSTRY_LOCATION",
        CallbackMaskBit::Industry(IndustryCallbackMask::Location),
    ),
    nic(
        CallbackID::CBID_INDUSTRY_PRODUCTION_CHANGE,
        "CBID_INDUSTRY_PRODUCTION_CHANGE",
        CallbackMaskBit::Industry(IndustryCallbackMask::ProductionChange),
    ),
    nic(
        CallbackID::CBID_INDUSTRY_MONTHLYPROD_CHANGE,
        "CBID_INDUSTRY_MONTHLYPROD_CHANGE",
        CallbackMaskBit::Industry(IndustryCallbackMask::MonthlyProdChange),
    ),
    nic(
        CallbackID::CBID_INDUSTRY_CARGO_SUFFIX,
        "CBID_INDUSTRY_CARGO_SUFFIX",
        CallbackMaskBit::Industry(IndustryCallbackMask::CargoSuffix),
    ),
    nic(
        CallbackID::CBID_INDUSTRY_FUND_MORE_TEXT,
        "CBID_INDUSTRY_FUND_MORE_TEXT",
        CallbackMaskBit::Industry(IndustryCallbackMask::FundMoreText),
    ),
    nic(
        CallbackID::CBID_INDUSTRY_WINDOW_MORE_TEXT,
        "CBID_INDUSTRY_WINDOW_MORE_TEXT",
        CallbackMaskBit::Industry(IndustryCallbackMask::WindowMoreText),
    ),
    nic(
        CallbackID::CBID_INDUSTRY_SPECIAL_EFFECT,
        "CBID_INDUSTRY_SPECIAL_EFFECT",
        CallbackMaskBit::Industry(IndustryCallbackMask::SpecialEffect),
    ),
    nic(
        CallbackID::CBID_INDUSTRY_REFUSE_CARGO,
        "CBID_INDUSTRY_REFUSE_CARGO",
        CallbackMaskBit::Industry(IndustryCallbackMask::RefuseCargo),
    ),
    nic(
        CallbackID::CBID_INDUSTRY_DECIDE_COLOUR,
        "CBID_INDUSTRY_DECIDE_COLOUR",
        CallbackMaskBit::Industry(IndustryCallbackMask::DecideColour),
    ),
    nic(
        CallbackID::CBID_INDUSTRY_INPUT_CARGO_TYPES,
        "CBID_INDUSTRY_INPUT_CARGO_TYPES",
        CallbackMaskBit::Industry(IndustryCallbackMask::InputCargoTypes),
    ),
    nic(
        CallbackID::CBID_INDUSTRY_OUTPUT_CARGO_TYPES,
        "CBID_INDUSTRY_OUTPUT_CARGO_TYPES",
        CallbackMaskBit::Industry(IndustryCallbackMask::OutputCargoTypes),
    ),
    nic(
        CallbackID::CBID_INDUSTRY_PROD_CHANGE_BUILD,
        "CBID_INDUSTRY_PROD_CHANGE_BUILD",
        CallbackMaskBit::Industry(IndustryCallbackMask::ProdChangeBuild),
    ),
];

const NIV_INDUSTRIES: &[NIVariable] = &[
    niv(0x40, "waiting cargo 0"),
    niv(0x41, "waiting cargo 1"),
    niv(0x42, "waiting cargo 2"),
    niv(0x43, "distance to closest dry/land tile"),
    niv(0x44, "layout number"),
    niv(0x45, "player info"),
    niv(0x46, "industry construction date"),
    niv(0x60, "get industry tile ID at offset"),
    niv(0x61, "get random tile bits at offset"),
    niv(0x62, "land info of nearby tiles"),
    niv(0x63, "animation stage of nearby tiles"),
    niv(0x64, "distance on nearest industry with given type"),
    niv(0x65, "get town zone and Manhattan distance of closest town"),
    niv(0x66, "get square of Euclidean distance of closes town"),
    niv(0x67, "count of industry and distance of closest instance"),
    niv(
        0x68,
        "count of industry and distance of closest instance with layout filter",
    ),
    niv(0x69, "produced cargo waiting"),
    niv(0x6A, "cargo produced this month"),
    niv(0x6B, "cargo transported this month"),
    niv(0x6C, "cargo produced last month"),
    niv(0x6D, "cargo transported last month"),
    niv(0x6E, "date since cargo was delivered"),
    niv(0x6F, "waiting input cargo"),
    niv(0x70, "production rate"),
    niv(0x71, "percentage of cargo transported last month"),
];

// === NewGRF objects ===

const NIC_OBJECTS: &[NICallback] = &[
    nic(
        CallbackID::CBID_OBJECT_LAND_SLOPE_CHECK,
        "CBID_OBJECT_LAND_SLOPE_CHECK",
        CallbackMaskBit::Object(ObjectCallbackMask::SlopeCheck),
    ),
    nic(
        CallbackID::CBID_OBJECT_ANIMATION_NEXT_FRAME,
        "CBID_OBJECT_ANIMATION_NEXT_FRAME",
        CallbackMaskBit::Object(ObjectCallbackMask::AnimationNextFrame),
    ),
    nic(
        CallbackID::CBID_OBJECT_ANIMATION_TRIGGER,
        "CBID_OBJECT_ANIMATION_TRIGGER",
        CallbackMaskBit::Unmasked,
    ),
    nic(
        CallbackID::CBID_OBJECT_ANIMATION_SPEED,
        "CBID_OBJECT_ANIMATION_SPEED",
        CallbackMaskBit::Object(ObjectCallbackMask::AnimationSpeed),
    ),
    nic(
        CallbackID::CBID_OBJECT_COLOUR,
        "CBID_OBJECT_COLOUR",
        CallbackMaskBit::Object(ObjectCallbackMask::Colour),
    ),
    nic(
        CallbackID::CBID_OBJECT_FUND_MORE_TEXT,
        "CBID_OBJECT_FUND_MORE_TEXT",
        CallbackMaskBit::Object(ObjectCallbackMask::FundMoreText),
    ),
    nic(
        CallbackID::CBID_OBJECT_AUTOSLOPE,
        "CBID_OBJECT_AUTOSLOPE",
        CallbackMaskBit::Object(ObjectCallbackMask::Autoslope),
    ),
];

const NIV_OBJECTS: &[NIVariable] = &[
    niv(0x40, "relative position"),
    niv(0x41, "tile information"),
    niv(0x42, "construction date"),
    niv(0x43, "animation counter"),
    niv(0x44, "object founder"),
    niv(0x45, "get town zone and Manhattan distance of closest town"),
    niv(0x46, "get square of Euclidean distance of closes town"),
    niv(0x47, "colour"),
    niv(0x48, "view"),
    niv(0x60, "get object ID at offset"),
    niv(0x61, "get random tile bits at offset"),
    niv(0x62, "land info of nearby tiles"),
    niv(0x63, "animation stage of nearby tiles"),
    niv(0x64, "distance on nearest object with given type"),
];

// === NewGRF rail types ===

const NIV_RAILTYPES: &[NIVariable] = &[
    niv(0x40, "terrain type"),
    niv(0x41, "enhanced tunnels"),
    niv(0x42, "level crossing status"),
    niv(0x43, "construction date"),
    niv(0x44, "town zone"),
    niv(0x45, "track types"),
];

// === NewGRF airport tiles ===

const NIC_AIRPORTTILES: &[NICallback] = &[
    nic(
        CallbackID::CBID_AIRPTILE_DRAW_FOUNDATIONS,
        "CBID_AIRPTILE_DRAW_FOUNDATIONS",
        CallbackMaskBit::AirportTile(AirportTileCallbackMask::DrawFoundations),
    ),
    nic(
        CallbackID::CBID_AIRPTILE_ANIMATION_TRIGGER,
        "CBID_AIRPTILE_ANIMATION_TRIGGER",
        CallbackMaskBit::Unmasked,
    ),
    nic(
        CallbackID::CBID_AIRPTILE_ANIMATION_NEXT_FRAME,
        "CBID_AIRPTILE_ANIMATION_NEXT_FRAME",
        CallbackMaskBit::AirportTile(AirportTileCallbackMask::AnimationNextFrame),
    ),
    nic(
        CallbackID::CBID_AIRPTILE_ANIMATION_SPEED,
        "CBID_AIRPTILE_ANIMATION_SPEED",
        CallbackMaskBit::AirportTile(AirportTileCallbackMask::AnimationSpeed),
    ),
];

// === NewGRF airports ===

const NIV_AIRPORTS: &[NIVariable] = &[
    niv(0x40, "Layout number"),
    niv(0x48, "bitmask of accepted cargoes"),
    niv(0x60, "amount of cargo waiting"),
    niv(0x61, "time since last cargo pickup"),
    niv(0x62, "rating of cargo"),
    niv(0x63, "time spent on route"),
    niv(0x64, "information about last vehicle picking cargo up"),
    niv(0x65, "amount of cargo acceptance"),
    niv(0x69, "information about cargo accepted in the past"),
    niv(0xF1, "type of the airport"),
    niv(0xF6, "airport block status"),
    niv(0xFA, "built date"),
];

// === NewGRF towns ===

const NIV_TOWNS: &[NIVariable] = &[
    niv(0x40, "larger town effect on this town"),
    niv(0x41, "town index"),
    niv(0x82, "population"),
    niv(0x94, "zone radius 0"),
    niv(0x96, "zone radius 1"),
    niv(0x98, "zone radius 2"),
    niv(0x9A, "zone radius 3"),
    niv(0x9C, "zone radius 4"),
    niv(0xB6, "number of buildings"),
];

// === NewGRF road types ===

const NIV_ROADTYPES: &[NIVariable] = &[
    niv(0x40, "terrain type"),
    niv(0x41, "enhanced tunnels"),
    niv(0x42, "level crossing status"),
    niv(0x43, "construction date"),
    niv(0x44, "town zone"),
    niv(0x45, "track types"),
];

// === NewGRF road stops ===

const NIC_ROADSTOPS: &[NICallback] = &[
    nic(
        CallbackID::CBID_STATION_AVAILABILITY,
        "CBID_STATION_AVAILABILITY",
        CallbackMaskBit::RoadStop(RoadStopCallbackMask::Avail),
    ),
    nic(
        CallbackID::CBID_STATION_ANIMATION_TRIGGER,
        "CBID_STATION_ANIMATION_TRIGGER",
        CallbackMaskBit::Unmasked,
    ),
    nic(
        CallbackID::CBID_STATION_ANIMATION_NEXT_FRAME,
        "CBID_STATION_ANIMATION_NEXT_FRAME",
        CallbackMaskBit::RoadStop(RoadStopCallbackMask::AnimationNextFrame),
    ),
    nic(
        CallbackID::CBID_STATION_ANIMATION_SPEED,
        "CBID_STATION_ANIMATION_SPEED",
        CallbackMaskBit::RoadStop(RoadStopCallbackMask::AnimationSpeed),
    ),
];

const NIV_ROADSTOPS: &[NIVariable] = &[
    niv(0x40, "view/rotation"),
    niv(0x41, "stop type"),
    niv(0x42, "terrain type"),
    niv(0x43, "road type"),
    niv(0x44, "tram type"),
    niv(0x45, "town zone and Manhattan distance of town"),
    niv(0x46, "square of Euclidean distance of town"),
    niv(0x47, "player info"),
    niv(0x48, "bitmask of accepted cargoes"),
    niv(0x49, "current animation frame"),
    niv(0x60, "amount of cargo waiting"),
    niv(0x61, "time since last cargo pickup"),
    niv(0x62, "rating of cargo"),
    niv(0x63, "time spent on route"),
    niv(0x64, "information about last vehicle picking cargo up"),
    niv(0x65, "amount of cargo acceptance"),
    niv(0x66, "animation frame of nearby tile"),
    niv(0x67, "land info of nearby tiles"),
    niv(0x68, "road stop info of nearby tiles"),
    niv(0x69, "information about cargo accepted in the past"),
    niv(0x6A, "GRFID of nearby road stop tiles"),
    niv(0x6B, "road stop ID of nearby tiles"),
];

/// Static property, callback, and variable tables for `feature`.
pub(super) const fn feature_data(feature: InspectFeature) -> NIFeatureData {
    match feature {
        InspectFeature::Vehicle => NIFeatureData {
            properties: &[],
            callbacks: NIC_VEHICLES,
            variables: NIV_VEHICLES,
        },
        InspectFeature::Station => NIFeatureData {
            properties: &[],
            callbacks: NIC_STATIONS,
            variables: NIV_STATIONS,
        },
        InspectFeature::House => NIFeatureData {
            properties: &[],
            callbacks: NIC_HOUSE,
            variables: NIV_HOUSE,
        },
        InspectFeature::IndustryTile => NIFeatureData {
            properties: &[],
            callbacks: NIC_INDUSTRYTILES,
            variables: NIV_INDUSTRYTILES,
        },
        InspectFeature::Industry => NIFeatureData {
            properties: NIP_INDUSTRIES,
            callbacks: NIC_INDUSTRIES,
            variables: NIV_INDUSTRIES,
        },
        InspectFeature::Airport => NIFeatureData {
            properties: &[],
            callbacks: &[],
            variables: NIV_AIRPORTS,
        },
        InspectFeature::Object => NIFeatureData {
            properties: &[],
            callbacks: NIC_OBJECTS,
            variables: NIV_OBJECTS,
        },
        InspectFeature::RailType => NIFeatureData {
            properties: &[],
            callbacks: &[],
            variables: NIV_RAILTYPES,
        },
        InspectFeature::AirportTile => NIFeatureData {
            properties: &[],
            callbacks: NIC_AIRPORTTILES,
            // Yes, they share this (at least now)
            variables: NIV_INDUSTRYTILES,
        },
        InspectFeature::RoadType | InspectFeature::TramType => NIFeatureData {
            properties: &[],
            callbacks: &[],
            variables: NIV_ROADTYPES,
        },
        InspectFeature::RoadStop => NIFeatureData {
            properties: &[],
            callbacks: NIC_ROADSTOPS,
            variables: NIV_ROADSTOPS,
        },
        InspectFeature::Town => NIFeatureData {
            properties: &[],
            callbacks: &[],
            variables: NIV_TOWNS,
        },
    }
}
