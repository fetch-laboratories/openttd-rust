/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `EngineInfo` and the four `*VehicleInfo` records of `engine_type.h`, the variant that
//! holds one of them, and `Engine::Engine(type, local_id)` over the original engine data.
//! The variant's active tag, `vehicle_info_type`, gates every read of its payload.
use crate::cargo_type::{CargoLabel, CargoType};
use crate::engine_type::{EngineID, RailVehicleTypes};
use crate::newgrf::CargoLabelChoice;
use crate::rail_type::{RailType, RailTypes};
use crate::table::strings::{
    STR_VEHICLE_NAME_AIRCRAFT_SAMPSON_U52, STR_VEHICLE_NAME_ROAD_VEHICLE_MPS_REGAL_BUS,
    STR_VEHICLE_NAME_SHIP_MPS_OIL_TANKER, STR_VEHICLE_NAME_TRAIN_ENGINE_RAIL_KIRBY_PAUL_TANK_STEAM,
};
use crate::vehicle_type::VehicleType;
crate::abi::shared_records! {
    fn abi_record;
    /// `RailVehicleInfo` fields with their native widths.
    #[derive(Clone, Copy)]
    "RailVehicleInfo" ["engine_spec"] => pub struct RailVehicleInfo {
        pub image_index: u8,
        pub railveh_type: u8 => "RailVehicleTypes",
        pub cost_factor: u8,
        pub railtypes: u64 => "RailTypes",
        pub intended_railtypes: u64 => "RailTypes",
        pub ai_passenger_only: u8,
        pub max_speed: u16,
        pub power: u16,
        pub weight: u16,
        pub running_cost: u8,
        pub running_cost_class: u8 => "Price",
        pub engclass: u8 => "EngineClass",
        pub capacity: u8,
        pub pow_wag_power: u16,
        pub pow_wag_weight: u8,
        pub visual_effect: u8,
        pub shorten_factor: u8,
        pub tractive_effort: u8,
        pub air_drag: u8,
        pub user_def_data: u8,
        pub curve_speed_mod: i16,
    }
    /// `RoadVehicleInfo` fields with their native widths.
    #[derive(Clone, Copy)]
    "RoadVehicleInfo" ["engine_spec"] => pub struct RoadVehicleInfo {
        pub image_index: u8,
        pub cost_factor: u8,
        pub running_cost: u8,
        pub running_cost_class: u8 => "Price",
        pub sfx: u16 => "SoundID",
        pub max_speed: u16,
        pub capacity: u8,
        pub weight: u8,
        pub power: u8,
        pub tractive_effort: u8,
        pub air_drag: u8,
        pub visual_effect: u8,
        pub shorten_factor: u8,
        pub roadtype: u8 => "RoadType",
    }
    /// `ShipVehicleInfo` fields with their native widths.
    #[derive(Clone, Copy)]
    "ShipVehicleInfo" ["engine_spec"] => pub struct ShipVehicleInfo {
        pub image_index: u8,
        pub cost_factor: u8,
        pub running_cost: u8,
        pub acceleration: u8,
        pub max_speed: u16,
        pub capacity: u16,
        pub sfx: u16 => "SoundID",
        pub old_refittable: bool,
        pub visual_effect: u8,
        pub ocean_speed_frac: u8,
        pub canal_speed_frac: u8,
    }
    /// `AircraftVehicleInfo` fields with their native widths.
    #[derive(Clone, Copy, Default)]
    "AircraftVehicleInfo" ["engine_spec"] => pub struct AircraftVehicleInfo {
        pub image_index: u8,
        pub cost_factor: u8,
        pub running_cost: u8,
        pub subtype: u8,
        pub sfx: u16 => "SoundID",
        pub max_speed: u16,
        pub acceleration: u8,
        pub mail_capacity: u8,
        pub passenger_capacity: u16,
        pub max_range: u16,
    }
    /// `EngineInfo` fields with their native widths.
    #[derive(Clone, Copy)]
    "EngineInfo" ["engine_spec"] => pub struct EngineInfo {
        pub base_intro: i32 => "TimerGameCalendar::Date",
        pub lifelength: i32 => "TimerGameCalendar::Year",
        pub base_life: i32 => "TimerGameCalendar::Year",
        pub decay_speed: u8,
        pub load_amount: u8,
        pub climates: u8 => "LandscapeTypes",
        pub cargo_type: u8 => "CargoType",
        pub cargo_label: CargoLabelChoice => "OpenTTDNewGRFCargoLabel",
        pub refit_mask: u64 => "CargoTypes",
        pub refit_cost: u8,
        pub misc_flags: u8 => "EngineMiscFlags",
        pub callback_mask: u16 => "VehicleCallbackMasks",
        pub retire_early: i8,
        pub extra_flags: u8 => "ExtraEngineFlags",
        pub string_id: u32 => "StringID",
        pub cargo_age_period: u16,
        pub variant_id: EngineID => "EngineID",
    }
    /// The original variant payload; monostate is represented by its separate invalid tag.
    #[derive(Clone, Copy)]
    "OpenTTDEngineVehicleInfo" ["engine_spec"] => pub union VehicleInfo {
        pub rail: RailVehicleInfo,
        pub road: RoadVehicleInfo,
        pub ship: ShipVehicleInfo,
        pub aircraft: AircraftVehicleInfo,
    }
    /// Borrowed original tables, retained by native phase-4 data consumers.
    "OpenTTDEngineDefaults" ["engine_spec"] => pub struct Defaults {
        pub info: *const EngineInfo,
        pub rail: *const RailVehicleInfo,
        pub road: *const RoadVehicleInfo,
        pub ship: *const ShipVehicleInfo,
        pub aircraft: *const AircraftVehicleInfo,
        pub counts: [u8; 4] => "std::array<uint8_t, 4>",
        pub offsets: [u8; 4] => "std::array<uint8_t, 4>",
    }
}
impl Default for RailVehicleInfo {
    fn default() -> Self {
        Self {
            image_index: 0,
            railveh_type: crate::engine_type::RailVehicleTypes::RAILVEH_WAGON.to_underlying(),
            cost_factor: 0,
            railtypes: RailTypes::from_element(RailType::RAILTYPE_RAIL).base(),
            intended_railtypes: RailTypes::from_element(RailType::RAILTYPE_RAIL).base(),
            ai_passenger_only: 0,
            max_speed: 0,
            power: 0,
            weight: 0,
            running_cost: 0,
            running_cost_class: 0,
            engclass: 0,
            capacity: 0,
            pow_wag_power: 0,
            pow_wag_weight: 0,
            visual_effect: crate::engine_type::VisualEffect::VE_DEFAULT.to_underlying(),
            shorten_factor: 0,
            tractive_effort: 0,
            air_drag: 0,
            user_def_data: 0,
            curve_speed_mod: 0,
        }
    }
}
impl Default for RoadVehicleInfo {
    fn default() -> Self {
        Self {
            image_index: 0,
            cost_factor: 0,
            running_cost: 0,
            running_cost_class: 0,
            sfx: 0,
            max_speed: 0,
            capacity: 0,
            weight: 0,
            power: 0,
            tractive_effort: 0x4C,
            air_drag: 0,
            visual_effect: crate::engine_type::VisualEffect::VE_DEFAULT.to_underlying(),
            shorten_factor: 0,
            roadtype: 0,
        }
    }
}
impl Default for ShipVehicleInfo {
    fn default() -> Self {
        Self {
            image_index: 0,
            cost_factor: 0,
            running_cost: 0,
            acceleration: 1,
            max_speed: 0,
            capacity: 0,
            sfx: 0,
            old_refittable: false,
            visual_effect: crate::engine_type::VisualEffect::VE_DEFAULT.to_underlying(),
            ocean_speed_frac: 0,
            canal_speed_frac: 0,
        }
    }
}
impl Default for EngineInfo {
    fn default() -> Self {
        Self {
            base_intro: 0,
            lifelength: 0,
            base_life: 0,
            decay_speed: 0,
            load_amount: 0,
            climates: 0,
            cargo_type: 0,
            cargo_label: CargoLabelChoice {
                value: 0,
                mixed: false,
            },
            refit_mask: 0,
            refit_cost: 0,
            misc_flags: 0,
            callback_mask: 0,
            retire_early: 0,
            extra_flags: 0,
            string_id: crate::strings_type::StringID::INVALID_STRING_ID.base(),
            cargo_age_period: 0,
            variant_id: EngineID::from_base(0),
        }
    }
}
impl Default for VehicleInfo {
    fn default() -> Self {
        Self {
            rail: RailVehicleInfo::default(),
        }
    }
}
impl super::Lifecycle {
    /// `Engine::Engine(type, local_id)`, into the shell's freshly allocated `record`, from the
    /// original engine data in `defaults`.
    ///
    /// # Safety
    /// `record` is the shell's unique live record with its default fields, and no observer
    /// runs during construction. `defaults` borrows the original tables at their original
    /// sizes.
    #[allow(unsafe_code)] // The unique record and the original tables' elements.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the original's store of `CARGO_AGING_TICKS` in the `uint16_t` `cargo_age_period`"
    )]
    pub(crate) unsafe fn construct(
        record: *mut Self,
        defaults: &Defaults,
        r#type: VehicleType,
        local_id: u16,
    ) {
        // SAFETY: The constructor's unique live record (the caller's contract).
        let this = unsafe { &mut *record };
        this.r#type = r#type;
        this.bindings.grf_prop.local_id = local_id;
        this.list_position = local_id;
        this.preview_company = crate::company_type::CompanyID::Invalid.base();

        /* Check if this base engine is within the original engine data range */
        if local_id >= u16::from(defaults.counts[usize::from(r#type.to_underlying())]) {
            /* Initialise default type-specific information. */
            match r#type {
                VehicleType::VEH_TRAIN => {
                    this.vehicle_info = VehicleInfo {
                        rail: RailVehicleInfo::default(),
                    };
                    this.vehicle_info_type = r#type;
                }
                VehicleType::VEH_ROAD => {
                    this.vehicle_info = VehicleInfo {
                        road: RoadVehicleInfo::default(),
                    };
                    this.vehicle_info_type = r#type;
                }
                VehicleType::VEH_SHIP => {
                    this.vehicle_info = VehicleInfo {
                        ship: ShipVehicleInfo::default(),
                    };
                    this.vehicle_info_type = r#type;
                }
                VehicleType::VEH_AIRCRAFT => {
                    this.vehicle_info = VehicleInfo {
                        aircraft: AircraftVehicleInfo::default(),
                    };
                    this.vehicle_info_type = r#type;
                }
                _ => {}
            }
            /* Set model life to maximum to make wagons available */
            this.info.base_life = 0xFF;
            /* Aircraft must have CT_INVALID as default, as there is no property */
            this.info.cargo_type = CargoType::INVALID_CARGO.base();
            this.info.cargo_label = CargoLabelChoice {
                value: if r#type == VehicleType::VEH_AIRCRAFT {
                    CargoLabel::CT_INVALID.base()
                } else {
                    CargoLabel::CT_PASSENGERS.base()
                },
                mixed: false,
            };
            /* Set cargo aging period to the default value. */
            this.info.cargo_age_period = crate::timer_game_tick::CARGO_AGING_TICKS as u16;
            /* Not a variant */
            this.info.variant_id = EngineID::Invalid;
            return;
        }

        /* Copy the original engine info for this slot */
        // SAFETY: The offset and local ID index the original `_orig_engine_info`.
        this.info = unsafe {
            *defaults.info.add(
                usize::from(defaults.offsets[usize::from(r#type.to_underlying())])
                    + usize::from(local_id),
            )
        };

        /* Copy the original engine data for this slot */
        match r#type {
            VehicleType::VEH_TRAIN => {
                // SAFETY: The local ID indexes the original `_orig_rail_vehicle_info`.
                let rvi = unsafe { *defaults.rail.add(usize::from(local_id)) };
                this.vehicle_info = VehicleInfo { rail: rvi };
                this.vehicle_info_type = r#type;
                this.original_image_index = rvi.image_index;
                this.info.string_id = STR_VEHICLE_NAME_TRAIN_ENGINE_RAIL_KIRBY_PAUL_TANK_STEAM
                    .base()
                    .wrapping_add(u32::from(local_id));

                /* Set the default model life of original wagons to "infinite" */
                if RailVehicleTypes::from_underlying(rvi.railveh_type)
                    == RailVehicleTypes::RAILVEH_WAGON
                {
                    this.info.base_life = 0xFF;
                }
            }

            VehicleType::VEH_ROAD => {
                // SAFETY: The local ID indexes the original `_orig_road_vehicle_info`.
                let rvi = unsafe { *defaults.road.add(usize::from(local_id)) };
                this.vehicle_info = VehicleInfo { road: rvi };
                this.vehicle_info_type = r#type;
                this.original_image_index = rvi.image_index;
                this.info.string_id = STR_VEHICLE_NAME_ROAD_VEHICLE_MPS_REGAL_BUS
                    .base()
                    .wrapping_add(u32::from(local_id));
            }

            VehicleType::VEH_SHIP => {
                // SAFETY: The local ID indexes the original `_orig_ship_vehicle_info`.
                let svi = unsafe { *defaults.ship.add(usize::from(local_id)) };
                this.vehicle_info = VehicleInfo { ship: svi };
                this.vehicle_info_type = r#type;
                this.original_image_index = svi.image_index;
                this.info.string_id = STR_VEHICLE_NAME_SHIP_MPS_OIL_TANKER
                    .base()
                    .wrapping_add(u32::from(local_id));
            }

            VehicleType::VEH_AIRCRAFT => {
                // SAFETY: The local ID indexes the original `_orig_aircraft_vehicle_info`.
                let avi = unsafe { *defaults.aircraft.add(usize::from(local_id)) };
                this.vehicle_info = VehicleInfo { aircraft: avi };
                this.vehicle_info_type = r#type;
                this.original_image_index = avi.image_index;
                this.info.string_id = STR_VEHICLE_NAME_AIRCRAFT_SAMPSON_U52
                    .base()
                    .wrapping_add(u32::from(local_id));
            }

            _ => crate::services_assert::not_reached(),
        }
    }
}

/// [`super::Lifecycle::construct`] for `Engine::Engine(type, local_id)`.
///
/// # Safety
/// As [`super::Lifecycle::construct`].
#[allow(unsafe_code)] // Export attribute and the constructor's contract.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_engine_construct(
    record: *mut super::Lifecycle,
    defaults: &Defaults,
    r#type: VehicleType,
    local_id: u16,
) {
    // SAFETY: The caller's contract is the constructor's.
    unsafe { super::Lifecycle::construct(record, defaults, r#type, local_id) };
}

/// The original table sizes with no tables, for test tables that construct no engine.
#[cfg(test)]
pub(crate) const NO_DEFAULTS: Defaults = Defaults {
    info: std::ptr::null(),
    rail: std::ptr::null(),
    road: std::ptr::null(),
    ship: std::ptr::null(),
    aircraft: std::ptr::null(),
    counts: [116, 88, 11, 41],
    offsets: [0, 116, 204, 215],
};

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt::Write;

    #[test]
    #[allow(unsafe_code)] // The test reads the union payload the constructor installed.
    fn out_of_range_prototypes_match_original() {
        // Frozen Engine(type, UINT16_MAX) observations from unchanged 15.3,
        // 14ec60f248547d4d062a1160f0fc26d742319888, GNU/Linux x86_64.
        // All inputs take the out-of-range path; the production constructor must
        // return before reading any of the original specification table pointers.
        let tables = NO_DEFAULTS;
        let mut observed = String::new();
        for kind in [
            VehicleType::VEH_TRAIN,
            VehicleType::VEH_ROAD,
            VehicleType::VEH_SHIP,
            VehicleType::VEH_AIRCRAFT,
        ] {
            let mut record = super::super::Lifecycle::default();
            // SAFETY: A unique live record, a company vehicle type and an index
            // outside every original table. The constructor reads no table data.
            unsafe {
                openttd_rust_engine_construct(&raw mut record, &tables, kind, u16::MAX);
            }
            assert_eq!(
                record.vehicle_info_type.to_underlying(),
                kind.to_underlying()
            );
            assert!(!record.info.cargo_label.mixed);
            let extra = match kind {
                VehicleType::VEH_TRAIN => {
                    // SAFETY: The constructor has installed the rail variant.
                    let rail = unsafe { record.vehicle_info.rail };
                    assert_eq!(rail.railtypes, 1);
                    rail.railveh_type
                }
                // SAFETY: Each arm reads only the variant installed for kind.
                VehicleType::VEH_ROAD => unsafe { record.vehicle_info.road }.tractive_effort,
                // SAFETY: The constructor has installed the ship variant.
                VehicleType::VEH_SHIP => unsafe { record.vehicle_info.ship }.acceleration,
                // SAFETY: The constructor has installed the aircraft variant.
                VehicleType::VEH_AIRCRAFT => unsafe { record.vehicle_info.aircraft }.subtype,
                _ => unreachable!(),
            };
            writeln!(
                observed,
                "prototype {} {} {} {} {} {} {}",
                record.r#type.to_underlying(),
                record.info.base_life,
                record.info.cargo_type,
                record.info.cargo_label.value,
                record.info.cargo_age_period,
                record.info.variant_id.base(),
                extra
            )
            .unwrap();
        }
        assert_eq!(
            observed,
            include_str!("records/prototype-oracle.txt").replace("\r\n", "\n")
        );
    }
}
