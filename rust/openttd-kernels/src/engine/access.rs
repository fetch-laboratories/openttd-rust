/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `Engine`'s members, its `VehInfo<T>()` variant accessor and the inline member functions
//! of `engine_base.h`, read in place from the generated record.
//!
//! An [`EngineRef`], and each view taken from it, names a live engine record: one of the
//! engine pool's, which C++ allocates and frees outside the game loop and command
//! execution, or a test's own record. A handle is formed in the current serialized entry,
//! and each reader is one field-sized load at its call; none keeps a reference into the
//! record across a callback, a mutation or the record's destruction.
use crate::cargo_type::{CargoType, CargoTypes};
use crate::company_type::{CompanyID, CompanyMask, MAX_COMPANIES};
use crate::economy_type::Price;
use crate::engine::Lifecycle;
use crate::engine::records::{
    AircraftVehicleInfo, EngineInfo, RailVehicleInfo, RoadVehicleInfo, ShipVehicleInfo,
};
use crate::engine_type::{
    EngineClass, EngineDisplayFlags, EngineFlags, EngineID, EngineMiscFlags, ExtraEngineFlags,
    RailVehicleTypes,
};
use crate::landscape_type::LandscapeTypes;
use crate::newgrf::CargoLabelChoice;
use crate::newgrf_badge_type::BadgeID;
use crate::newgrf_callbacks::VehicleCallbackMasks;
use crate::rail_type::RailTypes;
use crate::raw_field::{read_field, write_field};
use crate::road_type::RoadType;
use crate::sound_type::SoundID;
use crate::strings_type::StringID;
use crate::timer_game_calendar::{CalendarDate, CalendarYear};
use crate::vehicle::EngineRef;
use crate::vehicle_type::VehicleType;
use std::ptr::NonNull;

#[allow(unsafe_code)] // Field-sized loads and field addresses of the live record.
impl EngineRef {
    /// The handle of a record the original dereferences without a test (`Engine::Get`,
    /// `v->GetEngine()`, a member function's `this`).
    pub(crate) fn of(record: *const Lifecycle) -> Self {
        // SAFETY: The record is live, as the type's contract states, so it is not null.
        Self(unsafe { NonNull::new_unchecked(record.cast_mut()) })
    }

    /// `Engine::index`: the engine's pool index, or a staged record's position.
    pub(crate) fn index(self) -> EngineID {
        read_field!(self.0.as_ptr(), index)
    }

    /// `Engine::type`: vehicle type, ie `VEH_ROAD`, `VEH_TRAIN`, etc.
    pub(crate) fn r#type(self) -> VehicleType {
        read_field!(self.0.as_ptr(), r#type)
    }

    /// `Engine::flags`: flags of the engine. @see `EngineFlags`
    pub(crate) fn flags(self) -> EngineFlags {
        EngineFlags::from_base(read_field!(self.0.as_ptr(), flags))
    }

    /// `Engine::company_avail`: bit for each company whether the engine is available for
    /// that company.
    pub(crate) fn company_avail(self) -> CompanyMask {
        CompanyMask::from_base(read_field!(self.0.as_ptr(), company_avail))
    }

    /// `Engine::reliability`: current reliability of the engine.
    pub(crate) fn reliability(self) -> u16 {
        read_field!(self.0.as_ptr(), reliability)
    }

    /// `Engine::reliability_spd_dec`: speed of reliability decay between services (per day).
    pub(crate) fn reliability_spd_dec(self) -> u16 {
        read_field!(self.0.as_ptr(), reliability_spd_dec)
    }

    /// `Engine::info`.
    pub(crate) fn info(self) -> EngineInfoRef {
        // SAFETY: The record is live (the type's contract); this takes its address only.
        EngineInfoRef(unsafe { &raw const (*self.0.as_ptr()).info })
    }

    /// `VehInfo<RailVehicleInfo>()`, as `RailVehInfo` reads it.
    pub(crate) fn rail_veh_info(self) -> RailVehicleInfoRef {
        // SAFETY: The record is live (the type's contract).
        RailVehicleInfoRef(unsafe { Lifecycle::rail(self.0.as_ptr()) })
    }

    /// `VehInfo<RoadVehicleInfo>()`, as `RoadVehInfo` reads it.
    pub(crate) fn road_veh_info(self) -> RoadVehicleInfoRef {
        // SAFETY: The record is live (the type's contract).
        RoadVehicleInfoRef(unsafe { Lifecycle::road(self.0.as_ptr()) })
    }

    /// `VehInfo<ShipVehicleInfo>()`, as `ShipVehInfo` reads it.
    pub(crate) fn ship_veh_info(self) -> ShipVehicleInfoRef {
        // SAFETY: The record is live (the type's contract).
        ShipVehicleInfoRef(unsafe { Lifecycle::ship(self.0.as_ptr()) })
    }

    /// `VehInfo<AircraftVehicleInfo>()`, as `AircraftVehInfo` reads it.
    pub(crate) fn aircraft_veh_info(self) -> AircraftVehicleInfoRef {
        // SAFETY: The record is live (the type's contract).
        AircraftVehicleInfoRef(unsafe { Lifecycle::aircraft(self.0.as_ptr()) })
    }

    /// `Engine::grf_prop`: link to `NewGRF`.
    pub(crate) fn grf_prop(self) -> crate::engine::bindings::GrfPropsRef {
        // SAFETY: The record is live (the type's contract); this takes its address only.
        crate::engine::bindings::GrfPropsRef(unsafe {
            &raw mut (*self.0.as_ptr()).bindings.grf_prop
        })
    }

    /// `Engine::badges`.
    pub(crate) fn badges(self) -> crate::newgrf_specs::BadgeSpan {
        // SAFETY: The record is live (the type's contract); the view ends before any write
        // to the vector.
        unsafe { &(*self.0.as_ptr()).bindings.badges }.badge_view()
    }

    /// `e->badges = badges`: the record takes the owned list, so the old list is dropped with
    /// no borrow of it live.
    pub(crate) fn set_badges(self, badges: Vec<BadgeID>) {
        // SAFETY: The record is live (the type's contract) and its badge vector Rust-owned; no
        // view of it is held across this store.
        unsafe {
            (*self.0.as_ptr()).bindings.badges = crate::industrytype::NativeVec::from_vec(badges);
        }
    }

    /// `e->badges`, edited in place by `edit`, which makes no call that reaches the engine.
    pub(crate) fn edit_badges<R>(self, edit: impl FnOnce(&mut Vec<BadgeID>) -> R) -> R {
        // SAFETY: The record is live (the type's contract) and its badge vector Rust-owned;
        // nothing else borrows it during the edit.
        unsafe { (*self.0.as_ptr()).bindings.badges.edit(edit) }
    }

    /// `Engine::GetGRF`: the `NewGRF` the engine is tied to, the GRF providing the Action 3;
    /// `None` where it is null.
    pub(crate) fn get_grf(
        self,
        shared: &crate::services::Services,
    ) -> Option<crate::newgrf::GRFFileRef<'_>> {
        // SAFETY: A non-null `grf_prop.grffile` is a live file: engines are rebuilt before
        // the loader frees the files they name.
        unsafe { crate::newgrf::GRFFileRef::new(shared, self.grf_prop().grffile()) }
    }
}

/// The members `engine.cpp`'s bodies read and store, each a field-sized load or store at
/// its call through the record's pointer.
#[allow(
    unsafe_code,
    reason = "field-sized loads, stores and the name's address of the live record"
)]
impl EngineRef {
    /// `Engine::company_hidden`: bit for each company whether the engine is normally hidden
    /// in the build gui for that company.
    pub(crate) fn company_hidden(self) -> CompanyMask {
        CompanyMask::from_base(read_field!(self.0.as_ptr(), company_hidden))
    }
    /// `Engine::preview_asked`: bit for each company which has already been offered a
    /// preview.
    pub(crate) fn preview_asked(self) -> CompanyMask {
        CompanyMask::from_base(read_field!(self.0.as_ptr(), preview_asked))
    }
    /// `Engine::preview_company`: company which is currently being offered a preview
    /// `CompanyID::Invalid()` means no company.
    pub(crate) fn preview_company(self) -> CompanyID {
        CompanyID::from_base(read_field!(self.0.as_ptr(), preview_company))
    }
    /// `Engine::preview_wait`: daily countdown timer for timeout of offering the engine to
    /// the `preview_company` company.
    pub(crate) fn preview_wait(self) -> u8 {
        read_field!(self.0.as_ptr(), preview_wait)
    }
    /// `Engine::intro_date`: date of introduction of the engine.
    pub(crate) fn intro_date(self) -> CalendarDate {
        CalendarDate::from_base(read_field!(self.0.as_ptr(), intro_date))
    }
    /// `Engine::age`: age of the engine in months.
    pub(crate) fn age(self) -> i32 {
        read_field!(self.0.as_ptr(), age)
    }
    /// `Engine::reliability_start`: initial reliability of the engine.
    pub(crate) fn reliability_start(self) -> u16 {
        read_field!(self.0.as_ptr(), reliability_start)
    }
    /// `Engine::reliability_max`: maximal reliability of the engine.
    pub(crate) fn reliability_max(self) -> u16 {
        read_field!(self.0.as_ptr(), reliability_max)
    }
    /// `Engine::reliability_final`: final reliability of the engine.
    pub(crate) fn reliability_final(self) -> u16 {
        read_field!(self.0.as_ptr(), reliability_final)
    }
    /// `Engine::duration_phase_1`: first reliability phase in months, increasing reliability
    /// from `reliability_start` to `reliability_max`.
    pub(crate) fn duration_phase_1(self) -> u16 {
        read_field!(self.0.as_ptr(), duration_phase_1)
    }
    /// `Engine::duration_phase_2`: second reliability phase in months, keeping
    /// `reliability_max`.
    pub(crate) fn duration_phase_2(self) -> u16 {
        read_field!(self.0.as_ptr(), duration_phase_2)
    }
    /// `Engine::duration_phase_3`: third reliability phase in months, decaying to
    /// `reliability_final`.
    pub(crate) fn duration_phase_3(self) -> u16 {
        read_field!(self.0.as_ptr(), duration_phase_3)
    }
    /// `Engine::display_last_variant`: NOSAVE client-side-only last variant selected.
    pub(crate) fn display_last_variant(self) -> EngineID {
        EngineID::from_base(read_field!(self.0.as_ptr(), display_last_variant))
    }
    /// `e->name == name`: whether the custom name of engine is `name`. The name is borrowed
    /// only for the comparison, so no view of it outlives this call.
    pub(crate) fn has_name(self, name: &[u8]) -> bool {
        // SAFETY: The record is live (the type's contract) and its name vector Rust-owned; no
        // borrow of it can be held by the caller, since none leaves this module.
        unsafe { (*self.0.as_ptr()).name.as_slice() == name }
    }

    /// `e->age = age`.
    pub(crate) fn set_age(self, age: i32) {
        write_field!(self.0.as_ptr(), age, age);
    }
    /// `e->flags = flags`.
    pub(crate) fn set_flags(self, flags: EngineFlags) {
        write_field!(self.0.as_ptr(), flags, flags.base());
    }
    /// `e->company_avail = company_avail`.
    pub(crate) fn set_company_avail(self, company_avail: CompanyMask) {
        write_field!(self.0.as_ptr(), company_avail, company_avail.base());
    }
    /// `e->company_hidden = company_hidden`.
    pub(crate) fn set_company_hidden(self, company_hidden: CompanyMask) {
        write_field!(self.0.as_ptr(), company_hidden, company_hidden.base());
    }
    /// `e->preview_asked = preview_asked`.
    pub(crate) fn set_preview_asked(self, preview_asked: CompanyMask) {
        write_field!(self.0.as_ptr(), preview_asked, preview_asked.base());
    }
    /// `e->preview_company = preview_company`.
    pub(crate) fn set_preview_company(self, preview_company: CompanyID) {
        write_field!(self.0.as_ptr(), preview_company, preview_company.base());
    }
    /// `e->preview_wait = preview_wait`.
    pub(crate) fn set_preview_wait(self, preview_wait: u8) {
        write_field!(self.0.as_ptr(), preview_wait, preview_wait);
    }
    /// `e->intro_date = intro_date`.
    pub(crate) fn set_intro_date(self, intro_date: CalendarDate) {
        write_field!(self.0.as_ptr(), intro_date, intro_date.base());
    }
    /// `e->reliability = reliability`.
    pub(crate) fn set_reliability(self, reliability: u16) {
        write_field!(self.0.as_ptr(), reliability, reliability);
    }
    /// `e->reliability_spd_dec = reliability_spd_dec`.
    pub(crate) fn set_reliability_spd_dec(self, reliability_spd_dec: u16) {
        write_field!(self.0.as_ptr(), reliability_spd_dec, reliability_spd_dec);
    }
    /// `e->reliability_start = reliability_start`.
    pub(crate) fn set_reliability_start(self, reliability_start: u16) {
        write_field!(self.0.as_ptr(), reliability_start, reliability_start);
    }
    /// `e->reliability_max = reliability_max`.
    pub(crate) fn set_reliability_max(self, reliability_max: u16) {
        write_field!(self.0.as_ptr(), reliability_max, reliability_max);
    }
    /// `e->reliability_final = reliability_final`.
    pub(crate) fn set_reliability_final(self, reliability_final: u16) {
        write_field!(self.0.as_ptr(), reliability_final, reliability_final);
    }
    /// `e->duration_phase_1 = duration_phase_1`.
    pub(crate) fn set_duration_phase_1(self, duration_phase_1: u16) {
        write_field!(self.0.as_ptr(), duration_phase_1, duration_phase_1);
    }
    /// `e->duration_phase_2 = duration_phase_2`.
    pub(crate) fn set_duration_phase_2(self, duration_phase_2: u16) {
        write_field!(self.0.as_ptr(), duration_phase_2, duration_phase_2);
    }
    /// `e->duration_phase_3 = duration_phase_3`.
    pub(crate) fn set_duration_phase_3(self, duration_phase_3: u16) {
        write_field!(self.0.as_ptr(), duration_phase_3, duration_phase_3);
    }
    /// `e->display_last_variant = display_last_variant`.
    pub(crate) fn set_display_last_variant(self, display_last_variant: EngineID) {
        write_field!(
            self.0.as_ptr(),
            display_last_variant,
            display_last_variant.base()
        );
    }
    /// `Engine::name`, as its owned bytes.
    pub(crate) fn name(self) -> Vec<u8> {
        // SAFETY: The record is live (the type's contract) and its name vector Rust-owned; the
        // copy ends the borrow.
        unsafe { (*self.0.as_ptr()).name.to_vec() }
    }
    /// `e->name = text`: the record takes the owned bytes, so the old name is dropped with no
    /// borrow of it live.
    pub(crate) fn set_name(self, text: Vec<u8>) {
        // SAFETY: The record is live (the type's contract) and its name vector Rust-owned.
        unsafe { (*self.0.as_ptr()).name = crate::industrytype::NativeVec::from_vec(text) };
    }
    /// `Engine::display_flags`: NOSAVE client-side-only display flags for build engine list.
    pub(crate) fn display_flags(self) -> EngineDisplayFlags {
        EngineDisplayFlags::from_base(read_field!(self.0.as_ptr(), display_flags))
    }
    /// `e->display_flags = display_flags`.
    pub(crate) fn set_display_flags(self, display_flags: EngineDisplayFlags) {
        write_field!(self.0.as_ptr(), display_flags, display_flags.base());
    }
    /// `e->list_position = list_position`.
    pub(crate) fn set_list_position(self, list_position: u16) {
        write_field!(self.0.as_ptr(), list_position, list_position);
    }
}

impl EngineRef {
    /// `Engine::IsHidden`: check whether the engine is hidden in the GUI for the given
    /// company.
    pub(crate) fn is_hidden(self, c: CompanyID) -> bool {
        c < MAX_COMPANIES && self.company_hidden().test(c)
    }
    /// The handle of a record the original tests for null (`Engine::GetIfValid`), or
    /// `None` for a null record.
    pub(crate) fn new(record: *const Lifecycle) -> Option<Self> {
        NonNull::new(record.cast_mut()).map(Self)
    }

    /// The record itself, for a service or export that takes it.
    pub(crate) fn as_ptr(self) -> *const Lifecycle {
        self.0.as_ptr()
    }

    /// `Engine::GetDefaultCargoType`: determines the default cargo type of an engine.
    ///
    /// Usually a valid cargo is returned, even though the vehicle has zero capacity, and can
    /// therefore not carry anything. But the cargotype is still used for livery selection
    /// etc..
    ///
    /// Vehicles with `INVALID_CARGO` as default cargo are usually not available, but it can
    /// appear as default cargo of articulated parts.
    pub(crate) fn get_default_cargo_type(self) -> CargoType {
        self.info().cargo_type()
    }

    /// `Engine::IsGroundVehicle`: true iff the engine is a train or a road vehicle.
    pub(crate) fn is_ground_vehicle(self) -> bool {
        self.r#type() == VehicleType::VEH_TRAIN || self.r#type() == VehicleType::VEH_ROAD
    }
}

#[allow(unsafe_code)] // The live record's union payload addresses.
impl Lifecycle {
    /// `std::get<T>(vehicle_info)`'s test: the record holds `variant`, or the original's
    /// `std::bad_variant_access` ends the game.
    fn holds(record: *const Self, variant: VehicleType) {
        if read_field!(record, vehicle_info_type) != variant {
            crate::services_assert::bad_variant_access();
        }
    }

    /// `VehInfo<RailVehicleInfo>()` of a live record: its rail payload, never retained across
    /// a mutation or the record's destruction.
    pub(crate) unsafe fn rail(record: *const Self) -> *mut RailVehicleInfo {
        Self::holds(record, VehicleType::VEH_TRAIN);
        // SAFETY: The record is live (the caller's contract) and holds this variant.
        unsafe { &raw mut (*record.cast_mut()).vehicle_info.rail }
    }

    /// `VehInfo<RoadVehicleInfo>()` of a live record: its road payload, never retained across
    /// a mutation or the record's destruction.
    pub(crate) unsafe fn road(record: *const Self) -> *mut RoadVehicleInfo {
        Self::holds(record, VehicleType::VEH_ROAD);
        // SAFETY: The record is live (the caller's contract) and holds this variant.
        unsafe { &raw mut (*record.cast_mut()).vehicle_info.road }
    }

    /// `VehInfo<ShipVehicleInfo>()` of a live record: its ship payload, never retained across
    /// a mutation or the record's destruction.
    pub(crate) unsafe fn ship(record: *const Self) -> *mut ShipVehicleInfo {
        Self::holds(record, VehicleType::VEH_SHIP);
        // SAFETY: The record is live (the caller's contract) and holds this variant.
        unsafe { &raw mut (*record.cast_mut()).vehicle_info.ship }
    }

    /// `VehInfo<AircraftVehicleInfo>()` of a live record: its aircraft payload, never retained
    /// across a mutation or the record's destruction.
    pub(crate) unsafe fn aircraft(record: *const Self) -> *mut AircraftVehicleInfo {
        Self::holds(record, VehicleType::VEH_AIRCRAFT);
        // SAFETY: The record is live (the caller's contract) and holds this variant.
        unsafe { &raw mut (*record.cast_mut()).vehicle_info.aircraft }
    }
}

/// `Engine::info` of a live engine, under [`EngineRef`]'s contract.
#[derive(Clone, Copy)]
pub(crate) struct EngineInfoRef(*const EngineInfo);
#[allow(unsafe_code)] // Field-sized loads and stores of the live record.
impl EngineInfoRef {
    /// `EngineInfo::lifelength`: lifetime of a single vehicle.
    pub(crate) fn lifelength(self) -> CalendarYear {
        CalendarYear::from_base(read_field!(self.0, lifelength))
    }
    /// `EngineInfo::load_amount`.
    pub(crate) fn load_amount(self) -> u8 {
        read_field!(self.0, load_amount)
    }
    /// `EngineInfo::climates`: climates supported by the engine.
    pub(crate) fn climates(self) -> LandscapeTypes {
        LandscapeTypes::from_base(read_field!(self.0, climates))
    }
    /// `EngineInfo::cargo_type`.
    pub(crate) fn cargo_type(self) -> CargoType {
        CargoType::from_base(read_field!(self.0, cargo_type))
    }
    /// `EngineInfo::refit_mask`.
    pub(crate) fn refit_mask(self) -> CargoTypes {
        CargoTypes::from_base(read_field!(self.0, refit_mask))
    }
    /// `EngineInfo::refit_cost`.
    pub(crate) fn refit_cost(self) -> u8 {
        read_field!(self.0, refit_cost)
    }
    /// `EngineInfo::misc_flags`: miscellaneous flags. @see `EngineMiscFlags`
    pub(crate) fn misc_flags(self) -> EngineMiscFlags {
        EngineMiscFlags::from_base(read_field!(self.0, misc_flags))
    }
    /// `EngineInfo::callback_mask`: bitmask of vehicle callbacks that have to be called.
    pub(crate) fn callback_mask(self) -> VehicleCallbackMasks {
        VehicleCallbackMasks::from_base(read_field!(self.0, callback_mask))
    }
    /// `EngineInfo::string_id`: default name of engine.
    pub(crate) fn string_id(self) -> StringID {
        StringID::from_base(read_field!(self.0, string_id))
    }
    /// `EngineInfo::cargo_age_period`: number of ticks before carried cargo is aged.
    pub(crate) fn cargo_age_period(self) -> u16 {
        read_field!(self.0, cargo_age_period)
    }
    /// `EngineInfo::base_intro`: basic date of engine introduction (without random parts).
    pub(crate) fn base_intro(self) -> CalendarDate {
        CalendarDate::from_base(read_field!(self.0, base_intro))
    }
    /// `EngineInfo::base_life`: basic duration of engine availability (without random
    /// parts). `0xFF` = infinite life.
    pub(crate) fn base_life(self) -> CalendarYear {
        CalendarYear::from_base(read_field!(self.0, base_life))
    }
    /// `EngineInfo::decay_speed`.
    pub(crate) fn decay_speed(self) -> u8 {
        read_field!(self.0, decay_speed)
    }
    /// `EngineInfo::retire_early`: vehicle will be retired this many years early.
    pub(crate) fn retire_early(self) -> i8 {
        read_field!(self.0, retire_early)
    }
    /// `EngineInfo::extra_flags`.
    pub(crate) fn extra_flags(self) -> ExtraEngineFlags {
        ExtraEngineFlags::from_base(read_field!(self.0, extra_flags))
    }
    /// `EngineInfo::variant_id`: engine variant ID. If set, will be treated specially in
    /// purchase lists.
    pub(crate) fn variant_id(self) -> EngineID {
        read_field!(self.0, variant_id)
    }
    /// `EngineInfo::cargo_label`.
    pub(crate) fn cargo_label(self) -> CargoLabelChoice {
        read_field!(self.0, cargo_label)
    }
    /// `ei->cargo_type = cargo_type`.
    pub(crate) fn set_cargo_type(self, cargo_type: CargoType) {
        write_field!(self.0.cast_mut(), cargo_type, cargo_type.base());
    }
    /// `ei->refit_mask = refit_mask`.
    pub(crate) fn set_refit_mask(self, refit_mask: CargoTypes) {
        write_field!(self.0.cast_mut(), refit_mask, refit_mask.base());
    }
    /// `ei->climates = climates`.
    pub(crate) fn set_climates(self, climates: LandscapeTypes) {
        write_field!(self.0.cast_mut(), climates, climates.base());
    }
    /// `ei->string_id = string_id`.
    pub(crate) fn set_string_id(self, string_id: StringID) {
        write_field!(self.0.cast_mut(), string_id, string_id.base());
    }
    /// `ei->variant_id = variant_id`.
    pub(crate) fn set_variant_id(self, variant_id: EngineID) {
        write_field!(self.0.cast_mut(), variant_id, variant_id);
    }
    /// `ei->base_intro = base_intro`: basic date of engine introduction (without random parts).
    pub(crate) fn set_base_intro(self, base_intro: CalendarDate) {
        write_field!(self.0.cast_mut(), base_intro, base_intro.base());
    }
    /// `ei->decay_speed = decay_speed`.
    pub(crate) fn set_decay_speed(self, decay_speed: u8) {
        write_field!(self.0.cast_mut(), decay_speed, decay_speed);
    }
    /// `ei->lifelength = lifelength`: lifetime of a single vehicle.
    pub(crate) fn set_lifelength(self, lifelength: CalendarYear) {
        write_field!(self.0.cast_mut(), lifelength, lifelength.base());
    }
    /// `ei->base_life = base_life`: basic duration of engine availability (without random parts).
    /// `0xFF` means infinite life.
    pub(crate) fn set_base_life(self, base_life: CalendarYear) {
        write_field!(self.0.cast_mut(), base_life, base_life.base());
    }
    /// `ei->load_amount = load_amount`.
    pub(crate) fn set_load_amount(self, load_amount: u8) {
        write_field!(self.0.cast_mut(), load_amount, load_amount);
    }
    /// `ei->cargo_label = cargo_label`.
    pub(crate) fn set_cargo_label(self, cargo_label: CargoLabelChoice) {
        write_field!(self.0.cast_mut(), cargo_label, cargo_label);
    }
    /// `ei->refit_cost = refit_cost`.
    pub(crate) fn set_refit_cost(self, refit_cost: u8) {
        write_field!(self.0.cast_mut(), refit_cost, refit_cost);
    }
    /// `ei->callback_mask = callback_mask`: bitmask of vehicle callbacks that have to be called.
    pub(crate) fn set_callback_mask(self, callback_mask: VehicleCallbackMasks) {
        write_field!(self.0.cast_mut(), callback_mask, callback_mask.base());
    }
    /// `ei->retire_early = retire_early`: number of years early to retire vehicle.
    pub(crate) fn set_retire_early(self, retire_early: i8) {
        write_field!(self.0.cast_mut(), retire_early, retire_early);
    }
    /// `ei->misc_flags = misc_flags`: miscellaneous flags. @see `EngineMiscFlags`
    pub(crate) fn set_misc_flags(self, misc_flags: EngineMiscFlags) {
        write_field!(self.0.cast_mut(), misc_flags, misc_flags.base());
    }
    /// `ei->cargo_age_period = cargo_age_period`: number of ticks before carried cargo is aged.
    pub(crate) fn set_cargo_age_period(self, cargo_age_period: u16) {
        write_field!(self.0.cast_mut(), cargo_age_period, cargo_age_period);
    }
    /// `ei->extra_flags = extra_flags`.
    pub(crate) fn set_extra_flags(self, extra_flags: ExtraEngineFlags) {
        write_field!(self.0.cast_mut(), extra_flags, extra_flags.base());
    }
}

/// `VehInfo<RailVehicleInfo>()` of a live train engine, under [`EngineRef`]'s contract:
/// information about a rail vehicle.
#[derive(Clone, Copy)]
pub(crate) struct RailVehicleInfoRef(*const RailVehicleInfo);
#[allow(unsafe_code)] // Field-sized loads and stores of the live record.
impl RailVehicleInfoRef {
    /// `RailVehicleInfo::image_index`.
    pub(crate) fn image_index(self) -> u8 {
        read_field!(self.0, image_index)
    }
    /// `RailVehicleInfo::railveh_type`.
    pub(crate) fn railveh_type(self) -> RailVehicleTypes {
        RailVehicleTypes::from_underlying(read_field!(self.0, railveh_type))
    }
    /// `RailVehicleInfo::cost_factor`: purchase cost factor; for multiheaded engines the sum
    /// of both engine prices.
    pub(crate) fn cost_factor(self) -> u8 {
        read_field!(self.0, cost_factor)
    }
    /// `RailVehicleInfo::railtypes`: railtypes, mangled if elrail is disabled.
    pub(crate) fn railtypes(self) -> RailTypes {
        RailTypes::from_base(read_field!(self.0, railtypes))
    }
    /// `RailVehicleInfo::intended_railtypes`: intended railtypes, regardless of elrail being
    /// enabled or disabled.
    pub(crate) fn intended_railtypes(self) -> RailTypes {
        RailTypes::from_base(read_field!(self.0, intended_railtypes))
    }
    /// `RailVehicleInfo::max_speed`: maximum speed (1 unit = 1/1.6 mph = 1 km-ish/h).
    pub(crate) fn max_speed(self) -> u16 {
        read_field!(self.0, max_speed)
    }
    /// `RailVehicleInfo::power`: power of engine (hp); for multiheaded engines the sum of
    /// both engine powers.
    pub(crate) fn power(self) -> u16 {
        read_field!(self.0, power)
    }
    /// `RailVehicleInfo::weight`: weight of vehicle (tons); for multiheaded engines the
    /// weight of each single engine.
    pub(crate) fn weight(self) -> u16 {
        read_field!(self.0, weight)
    }
    /// `RailVehicleInfo::running_cost`: running cost of engine; for multiheaded engines the
    /// sum of both running costs.
    pub(crate) fn running_cost(self) -> u8 {
        read_field!(self.0, running_cost)
    }
    /// `RailVehicleInfo::running_cost_class`.
    pub(crate) fn running_cost_class(self) -> Price {
        Price::from_underlying(read_field!(self.0, running_cost_class))
    }
    /// `RailVehicleInfo::engclass`: class of engine for this vehicle.
    pub(crate) fn engclass(self) -> EngineClass {
        EngineClass::from_underlying(read_field!(self.0, engclass))
    }
    /// `RailVehicleInfo::capacity`: cargo capacity of vehicle; for multiheaded engines the
    /// capacity of each single engine.
    pub(crate) fn capacity(self) -> u8 {
        read_field!(self.0, capacity)
    }
    /// `RailVehicleInfo::pow_wag_power`: extra power applied to consist if wagon should be
    /// powered.
    pub(crate) fn pow_wag_power(self) -> u16 {
        read_field!(self.0, pow_wag_power)
    }
    /// `RailVehicleInfo::pow_wag_weight`: extra weight applied to consist if wagon should be
    /// powered.
    pub(crate) fn pow_wag_weight(self) -> u8 {
        read_field!(self.0, pow_wag_weight)
    }
    /// `RailVehicleInfo::visual_effect`: bitstuffed `NewGRF` visual effect data.
    pub(crate) fn visual_effect(self) -> u8 {
        read_field!(self.0, visual_effect)
    }
    /// `RailVehicleInfo::shorten_factor`: length on main map for this type is
    /// 8 - `shorten_factor`.
    pub(crate) fn shorten_factor(self) -> u8 {
        read_field!(self.0, shorten_factor)
    }
    /// `RailVehicleInfo::tractive_effort`: tractive effort coefficient.
    pub(crate) fn tractive_effort(self) -> u8 {
        read_field!(self.0, tractive_effort)
    }
    /// `RailVehicleInfo::air_drag`: coefficient of air drag.
    pub(crate) fn air_drag(self) -> u8 {
        read_field!(self.0, air_drag)
    }
    /// `RailVehicleInfo::user_def_data`: property 0x25, "User-defined bit mask". Used only
    /// for (very few) `NewGRF` vehicles.
    pub(crate) fn user_def_data(self) -> u8 {
        read_field!(self.0, user_def_data)
    }
    /// `RailVehicleInfo::curve_speed_mod`: modifier to maximum speed in curves (fixed-point
    /// binary with 8 fractional bits).
    pub(crate) fn curve_speed_mod(self) -> i16 {
        read_field!(self.0, curve_speed_mod)
    }
    /// `rvi->railtypes = railtypes`.
    pub(crate) fn set_railtypes(self, railtypes: RailTypes) {
        write_field!(self.0.cast_mut(), railtypes, railtypes.base());
    }
    /// `rvi->intended_railtypes = intended_railtypes`.
    pub(crate) fn set_intended_railtypes(self, intended_railtypes: RailTypes) {
        write_field!(
            self.0.cast_mut(),
            intended_railtypes,
            intended_railtypes.base()
        );
    }
    /// `RailVehicleInfo::ai_passenger_only`: bit value to tell AI that this engine is for
    /// passenger use only.
    pub(crate) fn ai_passenger_only(self) -> u8 {
        read_field!(self.0, ai_passenger_only)
    }
    /// `rvi->ai_passenger_only = ai_passenger_only`: bit value to tell AI that this engine is for
    /// passenger use only.
    pub(crate) fn set_ai_passenger_only(self, ai_passenger_only: u8) {
        write_field!(self.0.cast_mut(), ai_passenger_only, ai_passenger_only);
    }
    /// `rvi->max_speed = max_speed`: maximum speed (1 unit = 1/1.6 mph = 1 km-ish/h).
    pub(crate) fn set_max_speed(self, max_speed: u16) {
        write_field!(self.0.cast_mut(), max_speed, max_speed);
    }
    /// `rvi->power = power`: power of engine (hp); for multiheaded engines the sum of both engine
    /// powers.
    pub(crate) fn set_power(self, power: u16) {
        write_field!(self.0.cast_mut(), power, power);
    }
    /// `rvi->railveh_type = railveh_type`.
    pub(crate) fn set_railveh_type(self, railveh_type: RailVehicleTypes) {
        write_field!(
            self.0.cast_mut(),
            railveh_type,
            railveh_type.to_underlying()
        );
    }
    /// `rvi->running_cost = running_cost`: running cost of engine; for multiheaded engines the sum
    /// of both running costs.
    pub(crate) fn set_running_cost(self, running_cost: u8) {
        write_field!(self.0.cast_mut(), running_cost, running_cost);
    }
    /// `rvi->running_cost_class = running_cost_class`.
    pub(crate) fn set_running_cost_class(self, running_cost_class: Price) {
        write_field!(
            self.0.cast_mut(),
            running_cost_class,
            running_cost_class.to_underlying()
        );
    }
    /// `rvi->image_index = image_index`.
    pub(crate) fn set_image_index(self, image_index: u8) {
        write_field!(self.0.cast_mut(), image_index, image_index);
    }
    /// `rvi->capacity = capacity`: cargo capacity of vehicle; for multiheaded engines the capacity
    /// of each single engine.
    pub(crate) fn set_capacity(self, capacity: u8) {
        write_field!(self.0.cast_mut(), capacity, capacity);
    }
    /// `rvi->weight = weight`: weight of vehicle (tons); for multiheaded engines the weight of each
    /// single engine.
    pub(crate) fn set_weight(self, weight: u16) {
        write_field!(self.0.cast_mut(), weight, weight);
    }
    /// `rvi->cost_factor = cost_factor`: purchase cost factor; for multiheaded engines the sum of
    /// both engine prices.
    pub(crate) fn set_cost_factor(self, cost_factor: u8) {
        write_field!(self.0.cast_mut(), cost_factor, cost_factor);
    }
    /// `rvi->engclass = engclass`: class of engine for this vehicle.
    pub(crate) fn set_engclass(self, engclass: EngineClass) {
        write_field!(self.0.cast_mut(), engclass, engclass.to_underlying());
    }
    /// `rvi->pow_wag_power = pow_wag_power`: extra power applied to consist if wagon should be
    /// powered.
    pub(crate) fn set_pow_wag_power(self, pow_wag_power: u16) {
        write_field!(self.0.cast_mut(), pow_wag_power, pow_wag_power);
    }
    /// `rvi->tractive_effort = tractive_effort`: tractive effort coefficient.
    pub(crate) fn set_tractive_effort(self, tractive_effort: u8) {
        write_field!(self.0.cast_mut(), tractive_effort, tractive_effort);
    }
    /// `rvi->air_drag = air_drag`: coefficient of air drag.
    pub(crate) fn set_air_drag(self, air_drag: u8) {
        write_field!(self.0.cast_mut(), air_drag, air_drag);
    }
    /// `rvi->shorten_factor = shorten_factor`: length on main map for this type is 8 -
    /// `shorten_factor`.
    pub(crate) fn set_shorten_factor(self, shorten_factor: u8) {
        write_field!(self.0.cast_mut(), shorten_factor, shorten_factor);
    }
    /// `rvi->visual_effect = visual_effect`: bitstuffed `NewGRF` visual effect data.
    pub(crate) fn set_visual_effect(self, visual_effect: u8) {
        write_field!(self.0.cast_mut(), visual_effect, visual_effect);
    }
    /// `rvi->pow_wag_weight = pow_wag_weight`: extra weight applied to consist if wagon should be
    /// powered.
    pub(crate) fn set_pow_wag_weight(self, pow_wag_weight: u8) {
        write_field!(self.0.cast_mut(), pow_wag_weight, pow_wag_weight);
    }
    /// `rvi->user_def_data = user_def_data`: property 0x25, "User-defined bit mask". Used only for
    /// (very few) `NewGRF` vehicles.
    pub(crate) fn set_user_def_data(self, user_def_data: u8) {
        write_field!(self.0.cast_mut(), user_def_data, user_def_data);
    }
    /// `rvi->curve_speed_mod = curve_speed_mod`: modifier to maximum speed in curves (fixed-point
    /// binary with 8 fractional bits).
    pub(crate) fn set_curve_speed_mod(self, curve_speed_mod: i16) {
        write_field!(self.0.cast_mut(), curve_speed_mod, curve_speed_mod);
    }
}

/// `VehInfo<RoadVehicleInfo>()` of a live road vehicle engine, under [`EngineRef`]'s
/// contract: information about a road vehicle.
#[derive(Clone, Copy)]
pub(crate) struct RoadVehicleInfoRef(*const RoadVehicleInfo);
#[allow(unsafe_code)] // Field-sized loads and stores of the live record.
impl RoadVehicleInfoRef {
    /// `RoadVehicleInfo::image_index`.
    pub(crate) fn image_index(self) -> u8 {
        read_field!(self.0, image_index)
    }
    /// `RoadVehicleInfo::cost_factor`.
    pub(crate) fn cost_factor(self) -> u8 {
        read_field!(self.0, cost_factor)
    }
    /// `RoadVehicleInfo::running_cost`.
    pub(crate) fn running_cost(self) -> u8 {
        read_field!(self.0, running_cost)
    }
    /// `RoadVehicleInfo::running_cost_class`.
    pub(crate) fn running_cost_class(self) -> Price {
        Price::from_underlying(read_field!(self.0, running_cost_class))
    }
    /// `RoadVehicleInfo::sfx`.
    pub(crate) fn sfx(self) -> SoundID {
        SoundID::from_base(read_field!(self.0, sfx))
    }
    /// `RoadVehicleInfo::max_speed`: maximum speed (1 unit = 1/3.2 mph = 0.5 km-ish/h).
    pub(crate) fn max_speed(self) -> u16 {
        read_field!(self.0, max_speed)
    }
    /// `RoadVehicleInfo::capacity`.
    pub(crate) fn capacity(self) -> u8 {
        read_field!(self.0, capacity)
    }
    /// `RoadVehicleInfo::weight`: weight in 1/4t units.
    pub(crate) fn weight(self) -> u8 {
        read_field!(self.0, weight)
    }
    /// `RoadVehicleInfo::power`: power in 10hp units.
    pub(crate) fn power(self) -> u8 {
        read_field!(self.0, power)
    }
    /// `RoadVehicleInfo::tractive_effort`: coefficient of tractive effort.
    pub(crate) fn tractive_effort(self) -> u8 {
        read_field!(self.0, tractive_effort)
    }
    /// `RoadVehicleInfo::air_drag`: coefficient of air drag.
    pub(crate) fn air_drag(self) -> u8 {
        read_field!(self.0, air_drag)
    }
    /// `RoadVehicleInfo::visual_effect`: bitstuffed `NewGRF` visual effect data.
    pub(crate) fn visual_effect(self) -> u8 {
        read_field!(self.0, visual_effect)
    }
    /// `RoadVehicleInfo::shorten_factor`: length on main map for this type is
    /// 8 - `shorten_factor`.
    pub(crate) fn shorten_factor(self) -> u8 {
        read_field!(self.0, shorten_factor)
    }
    /// `RoadVehicleInfo::roadtype`: road type.
    pub(crate) fn roadtype(self) -> RoadType {
        RoadType::from_underlying(read_field!(self.0, roadtype))
    }
    /// `rvi->max_speed = max_speed`.
    pub(crate) fn set_max_speed(self, max_speed: u16) {
        write_field!(self.0.cast_mut(), max_speed, max_speed);
    }
    /// `rvi->roadtype = roadtype`.
    pub(crate) fn set_roadtype(self, roadtype: RoadType) {
        write_field!(self.0.cast_mut(), roadtype, roadtype.to_underlying());
    }
    /// `rvi->running_cost = running_cost`.
    pub(crate) fn set_running_cost(self, running_cost: u8) {
        write_field!(self.0.cast_mut(), running_cost, running_cost);
    }
    /// `rvi->running_cost_class = running_cost_class`.
    pub(crate) fn set_running_cost_class(self, running_cost_class: Price) {
        write_field!(
            self.0.cast_mut(),
            running_cost_class,
            running_cost_class.to_underlying()
        );
    }
    /// `rvi->image_index = image_index`.
    pub(crate) fn set_image_index(self, image_index: u8) {
        write_field!(self.0.cast_mut(), image_index, image_index);
    }
    /// `rvi->capacity = capacity`.
    pub(crate) fn set_capacity(self, capacity: u8) {
        write_field!(self.0.cast_mut(), capacity, capacity);
    }
    /// `rvi->cost_factor = cost_factor`.
    pub(crate) fn set_cost_factor(self, cost_factor: u8) {
        write_field!(self.0.cast_mut(), cost_factor, cost_factor);
    }
    /// `rvi->sfx = sfx`.
    pub(crate) fn set_sfx(self, sfx: SoundID) {
        write_field!(self.0.cast_mut(), sfx, sfx.base());
    }
    /// `rvi->power = power`: power in 10hp units.
    pub(crate) fn set_power(self, power: u8) {
        write_field!(self.0.cast_mut(), power, power);
    }
    /// `rvi->weight = weight`: weight in 1/4t units.
    pub(crate) fn set_weight(self, weight: u8) {
        write_field!(self.0.cast_mut(), weight, weight);
    }
    /// `rvi->tractive_effort = tractive_effort`: coefficient of tractive effort.
    pub(crate) fn set_tractive_effort(self, tractive_effort: u8) {
        write_field!(self.0.cast_mut(), tractive_effort, tractive_effort);
    }
    /// `rvi->air_drag = air_drag`: coefficient of air drag.
    pub(crate) fn set_air_drag(self, air_drag: u8) {
        write_field!(self.0.cast_mut(), air_drag, air_drag);
    }
    /// `rvi->visual_effect = visual_effect`: bitstuffed `NewGRF` visual effect data.
    pub(crate) fn set_visual_effect(self, visual_effect: u8) {
        write_field!(self.0.cast_mut(), visual_effect, visual_effect);
    }
    /// `rvi->shorten_factor = shorten_factor`: length on main map for this type is 8 -
    /// `shorten_factor`.
    pub(crate) fn set_shorten_factor(self, shorten_factor: u8) {
        write_field!(self.0.cast_mut(), shorten_factor, shorten_factor);
    }
}

/// `VehInfo<ShipVehicleInfo>()` of a live ship engine, under [`EngineRef`]'s contract:
/// information about a ship vehicle.
#[derive(Clone, Copy)]
pub(crate) struct ShipVehicleInfoRef(*const ShipVehicleInfo);
#[allow(unsafe_code)] // Field-sized loads and stores of the live record.
impl ShipVehicleInfoRef {
    /// `ShipVehicleInfo::image_index`.
    pub(crate) fn image_index(self) -> u8 {
        read_field!(self.0, image_index)
    }
    /// `ShipVehicleInfo::cost_factor`.
    pub(crate) fn cost_factor(self) -> u8 {
        read_field!(self.0, cost_factor)
    }
    /// `ShipVehicleInfo::running_cost`.
    pub(crate) fn running_cost(self) -> u8 {
        read_field!(self.0, running_cost)
    }
    /// `ShipVehicleInfo::acceleration`: acceleration (1 unit = 1/3.2 mph per tick =
    /// 0.5 km-ish/h per tick).
    pub(crate) fn acceleration(self) -> u8 {
        read_field!(self.0, acceleration)
    }
    /// `ShipVehicleInfo::max_speed`: maximum speed (1 unit = 1/3.2 mph = 0.5 km-ish/h).
    pub(crate) fn max_speed(self) -> u16 {
        read_field!(self.0, max_speed)
    }
    /// `ShipVehicleInfo::capacity`.
    pub(crate) fn capacity(self) -> u16 {
        read_field!(self.0, capacity)
    }
    /// `ShipVehicleInfo::visual_effect`: bitstuffed `NewGRF` visual effect data.
    pub(crate) fn visual_effect(self) -> u8 {
        read_field!(self.0, visual_effect)
    }
    /// `ShipVehicleInfo::ocean_speed_frac`: fraction of maximum speed for ocean tiles.
    pub(crate) fn ocean_speed_frac(self) -> u8 {
        read_field!(self.0, ocean_speed_frac)
    }
    /// `ShipVehicleInfo::canal_speed_frac`: fraction of maximum speed for canal/river tiles.
    pub(crate) fn canal_speed_frac(self) -> u8 {
        read_field!(self.0, canal_speed_frac)
    }
    /// `ShipVehicleInfo::old_refittable`: is ship refittable; only used during
    /// initialisation. Later use `EngineInfo::refit_mask`.
    pub(crate) fn old_refittable(self) -> bool {
        read_field!(self.0, old_refittable)
    }
    /// `svi->old_refittable = old_refittable`.
    pub(crate) fn set_old_refittable(self, old_refittable: bool) {
        write_field!(self.0.cast_mut(), old_refittable, old_refittable);
    }
    /// `svi->image_index = image_index`.
    pub(crate) fn set_image_index(self, image_index: u8) {
        write_field!(self.0.cast_mut(), image_index, image_index);
    }
    /// `svi->cost_factor = cost_factor`.
    pub(crate) fn set_cost_factor(self, cost_factor: u8) {
        write_field!(self.0.cast_mut(), cost_factor, cost_factor);
    }
    /// `svi->max_speed = max_speed`: maximum speed (1 unit = 1/3.2 mph = 0.5 km-ish/h).
    pub(crate) fn set_max_speed(self, max_speed: u16) {
        write_field!(self.0.cast_mut(), max_speed, max_speed);
    }
    /// `svi->capacity = capacity`.
    pub(crate) fn set_capacity(self, capacity: u16) {
        write_field!(self.0.cast_mut(), capacity, capacity);
    }
    /// `svi->running_cost = running_cost`.
    pub(crate) fn set_running_cost(self, running_cost: u8) {
        write_field!(self.0.cast_mut(), running_cost, running_cost);
    }
    /// `svi->sfx = sfx`.
    pub(crate) fn set_sfx(self, sfx: SoundID) {
        write_field!(self.0.cast_mut(), sfx, sfx.base());
    }
    /// `svi->ocean_speed_frac = ocean_speed_frac`: fraction of maximum speed for ocean tiles.
    pub(crate) fn set_ocean_speed_frac(self, ocean_speed_frac: u8) {
        write_field!(self.0.cast_mut(), ocean_speed_frac, ocean_speed_frac);
    }
    /// `svi->canal_speed_frac = canal_speed_frac`: fraction of maximum speed for canal/river tiles.
    pub(crate) fn set_canal_speed_frac(self, canal_speed_frac: u8) {
        write_field!(self.0.cast_mut(), canal_speed_frac, canal_speed_frac);
    }
    /// `svi->visual_effect = visual_effect`: bitstuffed `NewGRF` visual effect data.
    pub(crate) fn set_visual_effect(self, visual_effect: u8) {
        write_field!(self.0.cast_mut(), visual_effect, visual_effect);
    }
    /// `svi->acceleration = acceleration`: acceleration (1 unit = 1/3.2 mph per tick = 0.5 km-ish/h
    /// per tick).
    pub(crate) fn set_acceleration(self, acceleration: u8) {
        write_field!(self.0.cast_mut(), acceleration, acceleration);
    }
}

/// `VehInfo<AircraftVehicleInfo>()` of a live aircraft engine, under [`EngineRef`]'s
/// contract: information about an aircraft vehicle.
#[derive(Clone, Copy)]
pub(crate) struct AircraftVehicleInfoRef(*const AircraftVehicleInfo);
#[allow(unsafe_code)] // Field-sized loads and stores of the live record.
impl AircraftVehicleInfoRef {
    /// `AircraftVehicleInfo::image_index`.
    pub(crate) fn image_index(self) -> u8 {
        read_field!(self.0, image_index)
    }
    /// `AircraftVehicleInfo::cost_factor`.
    pub(crate) fn cost_factor(self) -> u8 {
        read_field!(self.0, cost_factor)
    }
    /// `AircraftVehicleInfo::running_cost`.
    pub(crate) fn running_cost(self) -> u8 {
        read_field!(self.0, running_cost)
    }
    /// `AircraftVehicleInfo::subtype`: type of aircraft. @see `AircraftSubTypeBits`
    pub(crate) fn subtype(self) -> u8 {
        read_field!(self.0, subtype)
    }
    /// `AircraftVehicleInfo::sfx`.
    pub(crate) fn sfx(self) -> SoundID {
        SoundID::from_base(read_field!(self.0, sfx))
    }
    /// `AircraftVehicleInfo::max_speed`: maximum speed (1 unit = 8 mph = 12.8 km-ish/h).
    pub(crate) fn max_speed(self) -> u16 {
        read_field!(self.0, max_speed)
    }
    /// `AircraftVehicleInfo::acceleration`.
    pub(crate) fn acceleration(self) -> u8 {
        read_field!(self.0, acceleration)
    }
    /// `AircraftVehicleInfo::mail_capacity`: mail capacity (bags).
    pub(crate) fn mail_capacity(self) -> u8 {
        read_field!(self.0, mail_capacity)
    }
    /// `AircraftVehicleInfo::passenger_capacity`: passenger capacity (persons).
    pub(crate) fn passenger_capacity(self) -> u16 {
        read_field!(self.0, passenger_capacity)
    }
    /// `AircraftVehicleInfo::max_range`: maximum range of this aircraft.
    pub(crate) fn max_range(self) -> u16 {
        read_field!(self.0, max_range)
    }
    /// `avi->image_index = image_index`.
    pub(crate) fn set_image_index(self, image_index: u8) {
        write_field!(self.0.cast_mut(), image_index, image_index);
    }
    /// `avi->subtype = subtype`: type of aircraft. @see `AircraftSubTypeBits`
    pub(crate) fn set_subtype(self, subtype: u8) {
        write_field!(self.0.cast_mut(), subtype, subtype);
    }
    /// `avi->cost_factor = cost_factor`.
    pub(crate) fn set_cost_factor(self, cost_factor: u8) {
        write_field!(self.0.cast_mut(), cost_factor, cost_factor);
    }
    /// `avi->max_speed = max_speed`: maximum speed (1 unit = 8 mph = 12.8 km-ish/h).
    pub(crate) fn set_max_speed(self, max_speed: u16) {
        write_field!(self.0.cast_mut(), max_speed, max_speed);
    }
    /// `avi->acceleration = acceleration`.
    pub(crate) fn set_acceleration(self, acceleration: u8) {
        write_field!(self.0.cast_mut(), acceleration, acceleration);
    }
    /// `avi->running_cost = running_cost`.
    pub(crate) fn set_running_cost(self, running_cost: u8) {
        write_field!(self.0.cast_mut(), running_cost, running_cost);
    }
    /// `avi->passenger_capacity = passenger_capacity`: passenger capacity (persons).
    pub(crate) fn set_passenger_capacity(self, passenger_capacity: u16) {
        write_field!(self.0.cast_mut(), passenger_capacity, passenger_capacity);
    }
    /// `avi->mail_capacity = mail_capacity`: mail capacity (bags).
    pub(crate) fn set_mail_capacity(self, mail_capacity: u8) {
        write_field!(self.0.cast_mut(), mail_capacity, mail_capacity);
    }
    /// `avi->sfx = sfx`.
    pub(crate) fn set_sfx(self, sfx: SoundID) {
        write_field!(self.0.cast_mut(), sfx, sfx.base());
    }
    /// `avi->max_range = max_range`: maximum range of this aircraft.
    pub(crate) fn set_max_range(self, max_range: u16) {
        write_field!(self.0.cast_mut(), max_range, max_range);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::records::VehicleInfo;

    extern "C" fn no_check(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {}

    /// `VehInfo<RailVehicleInfo>()` of a road engine ends the game through the shared
    /// `bad_variant_access` leaf, as the original's `std::get` throws
    /// `std::bad_variant_access`, and returns no view of the road payload.
    #[test]
    #[allow(unsafe_code)] // The binder's map contract.
    fn a_view_of_another_vehicle_type_ends_through_bad_variant_access() {
        const NAME: &str =
            "engine::access::tests::a_view_of_another_vehicle_type_ends_through_bad_variant_access";
        const CODE: i32 = 74;
        const MARKER: &str = "openttd-rust test: bad_variant_access";
        extern "C" fn exit_bad_variant_access() {
            eprintln!("{MARKER}");
            std::process::exit(CODE);
        }
        if crate::services_assert::isolate_test_ends(NAME, CODE, MARKER) {
            return;
        }
        let shared: &'static crate::services::Services =
            Box::leak(Box::new(crate::services::Services {
                bad_variant_access: exit_bad_variant_access,
                map: crate::map_func::fixture::statics(),
                ..crate::test_tables::SHARED
            }));
        // SAFETY: The fixture's map statics live for the child process.
        unsafe {
            crate::services_assert::bind_test_policy(no_check, shared);
        }
        let mut record = Lifecycle::default();
        record.r#type = VehicleType::VEH_ROAD;
        record.vehicle_info_type = VehicleType::VEH_ROAD;
        record.vehicle_info = VehicleInfo {
            road: RoadVehicleInfo::default(),
        };
        let e = EngineRef::of(&raw const record);
        let _ = e.rail_veh_info();
        panic!("a view of another vehicle type returned");
    }
}
