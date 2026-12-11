/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Articulated allocation, assembly and purchase-list consistency control.
#![allow(clippy::many_single_char_names)]
use super::{refit, vehicle_ref};
use crate::cargo_type::{CargoType, is_valid_cargo_type};
use crate::vehicle::VehicleRef;
use crate::vehicle_type::VehicleType;
#[repr(C)]
pub struct Services {
    pub build_year: extern "C" fn(*mut (), i32),
    pub refit: &'static refit::Services,
    pub new_train: extern "C" fn() -> *mut (),
    pub new_road: extern "C" fn() -> *mut (),
    pub copy_roadtype: extern "C" fn(*mut (), *mut ()),
    pub mark_train: extern "C" fn(*mut ()),
    pub mark_road: extern "C" fn(*mut ()),
    pub random_bits: extern "C" fn(*mut (), u16),
    pub flip_image: extern "C" fn(*mut ()),
}
impl Services {
    /// `Vehicle::UpdatePosition` of a live vehicle.
    pub(crate) fn position(&self, v: VehicleRef) {
        crate::vehicle::occupancy::update_position(v, self.refit.common.base.shared.map());
    }
}
/// `AddArticulatedParts`: add the remaining articulated parts to a newly built
/// vehicle `first`.
///
/// # Safety
/// A live head and immutable native specification/pool services. Every short
/// train/road owner access ends before allocation, callback or position work.
#[allow(clippy::too_many_lines)]
pub(crate) unsafe fn add_articulated_parts(s: &Services, first: VehicleRef) {
    let r = s.refit;
    let c = r.common;
    let kind = first.vehicle_type();
    if !crate::engine_capabilities::get(r.capabilities, first.engine_type())
        .info()
        .callback_mask()
        .test(crate::newgrf_callbacks::VehicleCallbackMask::ArticEngine)
    {
        return;
    }
    let mut v = first;
    for index in 1..crate::engine_capabilities::MAX_ARTICULATED_PARTS {
        let mut flip_image = false;
        let engine_type = crate::engine_capabilities::get_next_articulated_part(
            r.capabilities,
            index,
            first.engine_type(),
            Some(first),
            Some(&mut flip_image),
        );
        if engine_type == crate::engine_type::EngineID::INVALID {
            return;
        }
        /* In the (very rare) case the GRF reported wrong number of articulated parts
         * and we run out of available vehicles, bail out. */
        if !(c.vehicles.can_allocate)(1) {
            return;
        }
        crate::witness::hit(crate::witness::VT_ARTICULATED);
        let gcache = v.get_ground_vehicle_cache();
        crate::raw_field::write_field!(gcache, first_engine, v.engine_type().base()); // Needs to be set before first callback
        let e_artic = crate::engine_capabilities::get(r.capabilities, engine_type);
        match kind {
            VehicleType::VEH_TRAIN => {
                let front = crate::train::Handle::from_vehicle(first);
                let shell = (s.new_train)();
                let t = unsafe { vehicle_ref(shell, c.vehicles) };
                // SAFETY: New and previous records are live through assembly.
                unsafe { crate::vehicle_base::set_next(v.0.as_ptr(), t.0.as_ptr()) };
                v = t;
                v.set_subtype(0);
                // `Train *t = new Train()`: the new part is a train, so no cast is made.
                let t = crate::train::Handle::from_record(v.0.as_ptr());
                t.set_track(front.track());
                t.set_railtypes(front.railtypes());
                (c.vehicles.write_spritenum)(v, e_artic.rail_veh_info().image_index());
                if crate::engine_capabilities::can_carry_cargo(e_artic) {
                    v.set_cargo_type(c.vehicles, e_artic.get_default_cargo_type());
                    // Callback 36 is called when the consist is finished
                    v.set_cargo_cap(u16::from(e_artic.rail_veh_info().capacity()));
                } else {
                    // Needed for livery selection
                    v.set_cargo_type(c.vehicles, first.cargo_type(c.vehicles.newgrf()));
                    v.set_cargo_cap(0);
                }
                v.set_refit_cap(0);
                (s.mark_train)(v.shell().cast());
            }
            VehicleType::VEH_ROAD => {
                // `RoadVehicle::From(first)`'s type assertion.
                crate::services_assert::assert_with(|| {
                    first.vehicle_type() == VehicleType::VEH_ROAD
                });
                let shell = (s.new_road)();
                let t = unsafe { vehicle_ref(shell, c.vehicles) };
                // SAFETY: New and previous records are live through assembly.
                unsafe { crate::vehicle_base::set_next(v.0.as_ptr(), t.0.as_ptr()) };
                v = t;
                v.set_subtype(0);
                // Callback is called when the consist is finished
                crate::raw_field::write_field!(
                    gcache,
                    cached_veh_length,
                    crate::vehicle_type::VEHICLE_LENGTH as u8
                );
                unsafe {
                    crate::road::set_state(
                        v.road(),
                        crate::roadveh::RoadVehicleStates::RVSB_IN_DEPOT.to_underlying(),
                    )
                };
                (s.copy_roadtype)(v.shell().cast(), first.shell().cast());
                (c.vehicles.write_spritenum)(v, e_artic.road_veh_info().image_index());
                if crate::engine_capabilities::can_carry_cargo(e_artic) {
                    v.set_cargo_type(c.vehicles, e_artic.get_default_cargo_type());
                    crate::services_assert::assert_with(|| {
                        is_valid_cargo_type(v.cargo_type(c.vehicles.newgrf()))
                    });
                    // Callback 36 is called when the consist is finished
                    v.set_cargo_cap(u16::from(e_artic.road_veh_info().capacity()));
                } else {
                    // Needed for livery selection
                    v.set_cargo_type(c.vehicles, first.cargo_type(c.vehicles.newgrf()));
                    v.set_cargo_cap(0);
                }
                v.set_refit_cap(0);
                (s.mark_road)(v.shell().cast());
            }
            _ => {
                (c.base.shared.not_reached)();
                std::process::abort()
            }
        }
        /* get common values from first engine */
        let vehicles = c.vehicles;
        let newgrf = vehicles.newgrf();
        v.set_direction(first.direction());
        v.set_owner(first.owner());
        v.set_tile(first.tile());
        v.set_x_pos(first.x_pos());
        v.set_y_pos(first.y_pos());
        v.set_z_pos(first.z_pos());
        v.set_date_of_last_service(vehicles, first.date_of_last_service(newgrf));
        v.set_date_of_last_service_newgrf(vehicles, first.date_of_last_service_newgrf(newgrf));
        (s.build_year)(v.shell().cast(), first.build_year(newgrf).base());
        v.set_vehstatus(
            first
                .vehstatus()
                .reset(crate::vehicle_base::VehState::Stopped),
        );

        v.set_cargo_subtype(vehicles, 0);
        (vehicles.set_max_age)(v, crate::timer_game_calendar::CalendarTime::MIN_DATE.base());
        v.set_engine_type(engine_type);
        // SAFETY: The native maintenance table lives for the program.
        v.set_value(unsafe { &*vehicles.maintenance }, 0);
        (vehicles.write_sprite_seq)(v, crate::sprites::SPR_IMG_QUERY);
        (s.random_bits)(v.shell().cast(), c.base.shared.random() as u16);
        if flip_image {
            (s.flip_image)(v.shell().cast());
        }
        if v.vehicle_type() == VehicleType::VEH_TRAIN {
            let prob = crate::newgrf_vehicle::test_vehicle_build_probability(
                c.vehicles.newgrf(),
                Some(v),
                v.engine_type(),
                crate::newgrf_vehicle::BuildProbabilityType::Reversed,
            );
            if let Some(prob) = prob {
                let train = crate::train::Handle::from_vehicle(v);
                train.set_flags(if prob {
                    train.flags().set(crate::train::VehicleRailFlag::Flipped)
                } else {
                    train.flags().reset(crate::train::VehicleRailFlag::Flipped)
                });
            }
        }
        s.position(v);
    }
}
/// `CheckConsistencyOfArticulatedVehicle`: checks whether the specs of
/// freshly build articulated vehicles are consistent with the information
/// specified in the purchase list. Only essential information is checked to
/// leave room for magic tricks/workarounds to grfcoders.
///
/// # Safety
/// A live freshly built articulated chain; callbacks keep its shells alive.
pub(crate) unsafe fn check_consistency_of_articulated_vehicle(s: &Services, v: VehicleRef) {
    let r = s.refit;
    let c = r.common;
    let engine = (c.vehicles.engine)(v);
    let (purchase_union, purchase_intersection) =
        crate::engine_capabilities::get_articulated_refit_masks(
            r.capabilities,
            v.engine_type(),
            true,
        );
    let (purchase_union, purchase_intersection) =
        (purchase_union.base(), purchase_intersection.base());
    let purchase_capacity = crate::engine_capabilities::get_capacity_of_articulated_parts(
        r.capabilities,
        v.engine_type(),
    );
    let mut real_union = 0;
    let mut real_intersection = crate::cargo_type::CargoTypes::ALL_CARGOTYPES.base();
    let mut real_cargo = 0_u64;
    let mut part = Some(v);
    while let Some(v) = part {
        let mask = crate::engine_capabilities::get_available_vehicle_cargo_types(
            r.capabilities,
            v.engine_type(),
            true,
        )
        .base();
        real_union |= mask;
        if mask != 0 {
            real_intersection &= mask;
        }
        crate::services_assert::assert_with(|| {
            v.cargo_type(c.vehicles.newgrf()) < CargoType::NUM_CARGO
        });
        if v.cargo_cap() > 0 {
            crate::bitmath_func::set_bit64(
                &mut real_cargo,
                v.cargo_type(c.vehicles.newgrf()).base(),
            );
        }
        part = if v.has_articulated_part() {
            v.get_next_articulated_part()
        } else {
            None
        };
    }
    /* Check whether the vehicle carries more cargoes than expected */
    let mut more = false;
    for cargo in crate::cargotype::SetCargoBitIterator::new(
        crate::cargo_type::CargoTypes::from_base(real_cargo),
    ) {
        let cargo = usize::from(cargo.base());
        if purchase_capacity[cargo] == 0 {
            more = true;
            break;
        }
    }
    /* show a warning once for each GRF after each game load */
    if real_union != purchase_union || real_intersection != purchase_intersection || more {
        (c.vehicles.show_newgrf_vehicle_error)(
            crate::engine_capabilities::index(r.capabilities, engine).base(),
            crate::table::strings::STR_NEWGRF_BUGGY.base(),
            crate::table::strings::STR_NEWGRF_BUGGY_ARTICULATED_CARGO.base(),
            crate::newgrf_config::GRFBug::VehRefit,
            false,
        );
    }
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDVehicleArticulatedServices" ["probe"] => Services {
        build_year, refit,
        new_train, new_road, copy_roadtype, mark_train,
        mark_road, random_bits, flip_image,
    };
}
