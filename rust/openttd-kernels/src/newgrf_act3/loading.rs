/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `newgrf/newgrf_act3.cpp`'s reader: `IsValidGroupID`, `VehicleMapSpriteGroup`, the
//! `MapSpriteGroupHandler`s, `MapSpriteGroup` and `FeatureMapSpriteGroup`.
//!
//! # Contract
//!
//! The loader runs Action 3 under the game-state mutex, with `_cur_gps` naming a live file.
//! `last_engines` is process-wide and survives loader resets. Its borrows end before each
//! engine lookup, and the one a wagon override lends to `SetWagonOverrideSprites` spans only
//! that Rust body, which copies the list into the engine's record without reaching the
//! static. Each spec a handler writes is resolved once, and a Rust-owned industry record is
//! borrowed only for the stores of one handler call.
use crate::bitmath_func::{gb, has_bit};
use crate::cargo_type::{CargoType, is_valid_cargo_type};
use crate::cargotype::cargo_spec_get;
use crate::debug::grf_msg;
use crate::engine::bindings::{
    GrfPropsRef, set_custom_engine_sprites, set_engine_grf, set_wagon_override_sprites,
};
use crate::engine_capabilities;
use crate::engine_loading::get_new_engine;
use crate::engine_type::EngineID;
use crate::game_state::GameState;
use crate::house::HouseSpec;
use crate::industrytype::{self, IndustrySpec, IndustryTileSpec};
use crate::newgrf::{CanalFeature, GRFFileRef, GrfSpecFeature};
use crate::newgrf_act0::handle_change_info_result;
use crate::newgrf_airport::AirportTileSpec;
use crate::newgrf_badge::get_badge;
use crate::newgrf_bytereader::{ByteReader, OTTDByteReaderSignal};
use crate::newgrf_canal::water_feature;
use crate::newgrf_commons::{CargoGRFFileProps, StandardSpriteGroup};
use crate::newgrf_generic::add_generic_callback;
use crate::newgrf_internal::{ChangeInfoResult, MAX_SPRITEGROUP};
use crate::newgrf_loading::{Services, cur_gps, cur_grffile};
use crate::newgrf_roadstop::{RoadStopClass, RoadStopSpec};
use crate::newgrf_spritegroup::SpriteGroup;
use crate::newgrf_station::{StationClass, StationSpec};
use crate::objects::ObjectSpec;
use crate::rail::RailTypeSpriteGroup;
use crate::rail_type::RailType;
use crate::road::RoadTypeSpriteGroup;
use crate::road_type::{RoadTramType, RoadType};
use crate::station_cmd::AirportSpec;
use crate::vehicle_type::VehicleType;
use std::marker::PhantomData;
use std::ptr;

/// `_cur_gps.spritegroups[groupid]`, of a group ID at most `MAX_SPRITEGROUP`.
#[allow(unsafe_code, reason = "a read of `_cur_gps`")]
fn spritegroup(groupid: u16) -> *const SpriteGroup {
    // SAFETY: The module's contract; the read ends with the expression.
    unsafe { (*cur_gps()).spritegroups[usize::from(groupid)] }
}

/// `IsValidGroupID`.
fn is_valid_group_id(groupid: u16, function: &str) -> bool {
    if u32::from(groupid) > MAX_SPRITEGROUP || spritegroup(groupid).is_null() {
        grf_msg!(
            1,
            "{}: Spritegroup 0x{:04X} out of range or empty, skipping.",
            function,
            groupid
        );
        return false;
    }

    true
}

/// `VehicleMapSpriteGroup`'s `last_engines`: Engine IDs are remembered in case the next action
/// is a wagon override.
static LAST_ENGINES: GameState<Vec<EngineID>> = GameState::new(Vec::new());

/// `last_engines.resize(idcount)`: new IDs are value-initialized.
#[allow(
    unsafe_code,
    reason = "borrows the serialized loader's static for one operation"
)]
fn last_engines_resize(idcount: u8) {
    // SAFETY: The module's contract: the game-state mutex serializes the loader; the borrow
    // ends with the operation.
    unsafe { (*LAST_ENGINES.get()).resize(usize::from(idcount), EngineID::from_base(0)) };
}

/// `last_engines[i] = engine`.
#[allow(
    unsafe_code,
    reason = "borrows the serialized loader's static for one operation"
)]
fn last_engines_set(i: usize, engine: EngineID) {
    // SAFETY: As `last_engines_resize`.
    unsafe { (&mut *LAST_ENGINES.get())[i] = engine };
}

/// `VehicleMapSpriteGroup`.
#[allow(
    unsafe_code,
    reason = "borrows the serialized loader's static for one operation at a time"
)]
#[allow(
    clippy::cast_possible_truncation,
    reason = "idcount = GB(idcount, 0, 7) stores to the uint8_t"
)]
fn vehicle_map_sprite_group(
    s: &Services,
    buf: &mut ByteReader,
    feature: GrfSpecFeature,
    mut idcount: u8,
) -> Result<(), OTTDByteReaderSignal> {
    let mut wagover = false;

    // Test for 'wagon override' flag
    if has_bit(idcount, 7) {
        wagover = true;
        // Strip off the flag
        idcount = gb(u32::from(idcount), 0, 7) as u8;

        // SAFETY: The module's contract; the borrow ends with the read.
        let size = unsafe { (*LAST_ENGINES.get()).len() };
        if size == 0 {
            grf_msg!(
                0,
                "VehicleMapSpriteGroup: WagonOverride: No engine to do override with"
            );
            return Ok(());
        }

        grf_msg!(
            6,
            "VehicleMapSpriteGroup: WagonOverride: {} engines, {} wagons",
            size,
            idcount
        );
    } else {
        last_engines_resize(idcount);
    }

    let grffile = cur_grffile(s);
    let mut engines = Vec::with_capacity(usize::from(idcount));
    for i in 0..usize::from(idcount) {
        let Some(e) = get_new_engine(
            s.engine(),
            grffile,
            VehicleType::from_underlying(feature.to_underlying()),
            buf.read_extended_byte()?,
            false,
        ) else {
            // No engine could be allocated?!? Deal with it. Okay,
            // this might look bad. Also make sure this NewGRF
            // gets disabled, as a half loaded one is bad.
            handle_change_info_result(
                "VehicleMapSpriteGroup",
                ChangeInfoResult::CIR_INVALID_ID,
                feature,
                0,
            );
            return Ok(());
        };

        engines.push((e, engine_capabilities::index(s.engine().capabilities, e)));
        if !wagover {
            last_engines_set(i, engines[i].1);
        }
    }

    let cidcount = buf.read_byte()?;
    for c in 0..cidcount {
        let ctype = buf.read_byte()?;
        let groupid = buf.read_word()?;
        if !is_valid_group_id(groupid, "VehicleMapSpriteGroup") {
            continue;
        }

        grf_msg!(
            8,
            "VehicleMapSpriteGroup: * [{}] Cargo type 0x{:X}, group id 0x{:02X}",
            c,
            ctype,
            groupid
        );

        let cargo_type = super::translate_cargo(feature, ctype, grffile);
        if !is_valid_cargo_type(cargo_type) {
            continue;
        }

        for (i, &(e, engine)) in engines.iter().enumerate() {
            grf_msg!(
                7,
                "VehicleMapSpriteGroup: [{i}] Engine {}...",
                engine.base()
            );

            if wagover {
                let group = spritegroup(groupid);
                // SAFETY: The module's contract: the callee copies the list and does not reach
                // the static, so the borrow ends with the call.
                set_wagon_override_sprites(e, cargo_type, group, unsafe { &*LAST_ENGINES.get() });
            } else {
                set_custom_engine_sprites(e, engine, cargo_type, spritegroup(groupid));
            }
        }
    }

    let groupid = buf.read_word()?;
    if !is_valid_group_id(groupid, "VehicleMapSpriteGroup") {
        return Ok(());
    }

    grf_msg!(8, "-- Default group id 0x{:04X}", groupid);

    for &(e, engine) in &engines {
        if wagover {
            let group = spritegroup(groupid);
            // SAFETY: As above.
            set_wagon_override_sprites(e, CargoGRFFileProps::SG_DEFAULT, group, unsafe {
                &*LAST_ENGINES.get()
            });
        } else {
            set_custom_engine_sprites(
                e,
                engine,
                CargoGRFFileProps::SG_DEFAULT,
                spritegroup(groupid),
            );
            set_engine_grf(s.shared(), e, grffile.as_ptr());
        }
    }
    Ok(())
}

/// `MapSpriteGroupHandler`: handler interface for mapping sprite groups.
trait MapSpriteGroupHandler {
    /// `MapSpecific`.
    fn map_specific(&self, local_id: u16, cid: u8, group: *const SpriteGroup);
    /// `MapDefault`.
    fn map_default(&self, local_id: u16, group: *const SpriteGroup);
}

/// `GetSpec<T>`: specializable function to retrieve a `NewGRF` spec of a particular type.
trait GetSpec {
    /// `GetSpec<T>(grffile, local_id)`: the spec of `local_id`, or null.
    fn get_spec(grffile: GRFFileRef<'_>, local_id: u16) -> *mut Self;
}

impl GetSpec for HouseSpec {
    fn get_spec(grffile: GRFFileRef<'_>, local_id: u16) -> *mut Self {
        if usize::from(local_id) < grffile.housespec_size() {
            grffile.housespec_get(usize::from(local_id))
        } else {
            ptr::null_mut()
        }
    }
}

#[allow(unsafe_code, reason = "the Rust-owned specs of the loader's file")]
impl GetSpec for IndustrySpec {
    fn get_spec(grffile: GRFFileRef<'_>, local_id: u16) -> *mut Self {
        // SAFETY: The module's contract: the file is live, and the borrow of its specs ends
        // with the expression.
        unsafe { industrytype::file_specs(grffile.as_ptr()) }
            .industries
            .get_mut(usize::from(local_id))
            .and_then(|spec| spec.as_deref_mut())
            .map_or(ptr::null_mut(), ptr::from_mut)
    }
}

#[allow(unsafe_code, reason = "the Rust-owned specs of the loader's file")]
impl GetSpec for IndustryTileSpec {
    fn get_spec(grffile: GRFFileRef<'_>, local_id: u16) -> *mut Self {
        // SAFETY: The module's contract: the file is live, and the borrow of its specs ends
        // with the expression.
        unsafe { industrytype::file_specs(grffile.as_ptr()) }
            .tiles
            .get_mut(usize::from(local_id))
            .and_then(|spec| spec.as_deref_mut())
            .map_or(ptr::null_mut(), ptr::from_mut)
    }
}

impl GetSpec for ObjectSpec {
    fn get_spec(grffile: GRFFileRef<'_>, local_id: u16) -> *mut Self {
        if usize::from(local_id) < grffile.objectspec_size() {
            grffile.objectspec_get(usize::from(local_id))
        } else {
            ptr::null_mut()
        }
    }
}

impl GetSpec for AirportSpec {
    fn get_spec(grffile: GRFFileRef<'_>, local_id: u16) -> *mut Self {
        if usize::from(local_id) < grffile.airportspec_size() {
            grffile.airportspec_get(usize::from(local_id))
        } else {
            ptr::null_mut()
        }
    }
}

impl GetSpec for AirportTileSpec {
    fn get_spec(grffile: GRFFileRef<'_>, local_id: u16) -> *mut Self {
        if usize::from(local_id) < grffile.airtspec_size() {
            grffile.airtspec_get(usize::from(local_id))
        } else {
            ptr::null_mut()
        }
    }
}

/// The `grf_prop` members of a spec that `PurchaseDefaultMapSpriteGroupHandler` writes.
trait StandardGrfProps: GetSpec {
    /// `spec->grf_prop.SetSpriteGroup(index, group)`.
    fn set_sprite_group(
        s: &Services,
        spec: *mut Self,
        index: StandardSpriteGroup,
        group: *const SpriteGroup,
    );
    /// `spec->grf_prop.SetGRFFile(grffile)`.
    fn set_grf_file(s: &Services, spec: *mut Self, grffile: GRFFileRef<'_>);
    /// `spec->grf_prop.local_id = local_id`.
    fn set_local_id(s: &Services, spec: *mut Self, local_id: u16);
}

#[expect(
    unsafe_code,
    reason = "a Rust-owned spec of the loader's file, borrowed for one store"
)]
impl StandardGrfProps for HouseSpec {
    fn set_sprite_group(
        _: &Services,
        spec: *mut Self,
        index: StandardSpriteGroup,
        group: *const SpriteGroup,
    ) {
        // SAFETY: The module's contract: `spec` is a live record of the file's specs.
        unsafe { (*spec).grf_prop.set_sprite_group(index, group) };
    }
    fn set_grf_file(_: &Services, spec: *mut Self, grffile: GRFFileRef<'_>) {
        // SAFETY: As above.
        unsafe { (*spec).grf_prop.set_grf_file(Some(grffile)) };
    }
    fn set_local_id(_: &Services, spec: *mut Self, local_id: u16) {
        // SAFETY: As above.
        unsafe { (*spec).grf_prop.local_id = local_id };
    }
}

impl StandardGrfProps for AirportSpec {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the StandardSpriteGroup enum class's int, passed as its uint8_t index"
    )]
    fn set_sprite_group(
        s: &Services,
        spec: *mut Self,
        index: StandardSpriteGroup,
        group: *const SpriteGroup,
    ) {
        let table = s.shared().specs().airport();
        (table.standard().set_sprite_group)(spec, index.to_underlying() as u8, group);
    }
    fn set_grf_file(s: &Services, spec: *mut Self, grffile: GRFFileRef<'_>) {
        (s.shared().specs().airport().set_grf_file)(spec, grffile.as_ptr());
    }
    fn set_local_id(s: &Services, spec: *mut Self, local_id: u16) {
        (s.shared().specs().airport().set_local_id)(spec, local_id);
    }
}

impl StandardGrfProps for AirportTileSpec {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the StandardSpriteGroup enum class's int, passed as its uint8_t index"
    )]
    fn set_sprite_group(
        s: &Services,
        spec: *mut Self,
        index: StandardSpriteGroup,
        group: *const SpriteGroup,
    ) {
        let table = s.shared().specs().airport_tile();
        (table.standard().set_sprite_group)(spec, index.to_underlying() as u8, group);
    }
    fn set_grf_file(s: &Services, spec: *mut Self, grffile: GRFFileRef<'_>) {
        (s.shared().specs().airport_tile().set_grf_file)(spec, grffile.as_ptr());
    }
    fn set_local_id(s: &Services, spec: *mut Self, local_id: u16) {
        (s.shared().specs().airport_tile().set_local_id)(spec, local_id);
    }
}

impl StandardGrfProps for ObjectSpec {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the StandardSpriteGroup enum class's int, passed as its uint8_t index"
    )]
    fn set_sprite_group(
        s: &Services,
        spec: *mut Self,
        index: StandardSpriteGroup,
        group: *const SpriteGroup,
    ) {
        let table = s.shared().specs().object();
        (table.standard().set_sprite_group)(spec, index.to_underlying() as u8, group);
    }
    fn set_grf_file(s: &Services, spec: *mut Self, grffile: GRFFileRef<'_>) {
        (s.shared().specs().object().set_grf_file)(spec, grffile.as_ptr());
    }
    fn set_local_id(s: &Services, spec: *mut Self, local_id: u16) {
        (s.shared().specs().object().set_local_id)(spec, local_id);
    }
}

#[allow(
    unsafe_code,
    reason = "a Rust-owned spec of the loader's file, borrowed for one store"
)]
impl StandardGrfProps for IndustrySpec {
    fn set_sprite_group(
        _: &Services,
        spec: *mut Self,
        index: StandardSpriteGroup,
        group: *const SpriteGroup,
    ) {
        // SAFETY: The module's contract: `spec` is a live record of the file's specs.
        unsafe { (*spec).grf_prop.set_sprite_group(index, group) };
    }
    fn set_grf_file(_: &Services, spec: *mut Self, grffile: GRFFileRef<'_>) {
        // SAFETY: As above.
        unsafe { (*spec).grf_prop.set_grf_file(Some(grffile)) };
    }
    fn set_local_id(_: &Services, spec: *mut Self, local_id: u16) {
        // SAFETY: As above.
        unsafe { (*spec).grf_prop.local_id = local_id };
    }
}

#[allow(
    unsafe_code,
    reason = "a Rust-owned spec of the loader's file, borrowed for one store"
)]
impl StandardGrfProps for IndustryTileSpec {
    fn set_sprite_group(
        _: &Services,
        spec: *mut Self,
        index: StandardSpriteGroup,
        group: *const SpriteGroup,
    ) {
        // SAFETY: The module's contract: `spec` is a live record of the file's specs.
        unsafe { (*spec).grf_prop.set_sprite_group(index, group) };
    }
    fn set_grf_file(_: &Services, spec: *mut Self, grffile: GRFFileRef<'_>) {
        // SAFETY: As above.
        unsafe { (*spec).grf_prop.set_grf_file(Some(grffile)) };
    }
    fn set_local_id(_: &Services, spec: *mut Self, local_id: u16) {
        // SAFETY: As above.
        unsafe { (*spec).grf_prop.local_id = local_id };
    }
}

/// `PurchaseDefaultMapSpriteGroupHandler<T>`: common handler for mapping sprite groups for
/// features which only support "Purchase" and "Default" sprites.
struct PurchaseDefaultMapSpriteGroupHandler<'a, T> {
    s: &'a Services,
    spec: PhantomData<T>,
}

impl<'a, T> PurchaseDefaultMapSpriteGroupHandler<'a, T> {
    fn new(s: &'a Services) -> Self {
        Self {
            s,
            spec: PhantomData,
        }
    }
}

impl<T: StandardGrfProps> MapSpriteGroupHandler for PurchaseDefaultMapSpriteGroupHandler<'_, T> {
    fn map_specific(&self, local_id: u16, cid: u8, group: *const SpriteGroup) {
        let s = self.s;
        if cid != 0xFF {
            grf_msg!(1, "MapSpriteGroup: Invalid cargo bitnum {}, skipping.", cid);
            return;
        }
        let spec = T::get_spec(cur_grffile(s), local_id);
        if spec.is_null() {
            grf_msg!(1, "MapSpriteGroup: {} undefined, skipping.", local_id);
        } else {
            T::set_sprite_group(s, spec, StandardSpriteGroup::Purchase, group);
        }
    }

    fn map_default(&self, local_id: u16, group: *const SpriteGroup) {
        let s = self.s;
        let grffile = cur_grffile(s);
        let spec = T::get_spec(grffile, local_id);
        if spec.is_null() {
            grf_msg!(1, "MapSpriteGroup: {} undefined, skipping.", local_id);
        } else {
            T::set_sprite_group(s, spec, StandardSpriteGroup::Default, group);
            T::set_grf_file(s, spec, grffile);
            T::set_local_id(s, spec, local_id);
        }
    }
}

/// `CargoTypeMapSpriteGroupHandler<T, Tclass>`: common handler for mapping sprite groups for
/// features which support cargo-type specific sprites.
struct CargoTypeMapSpriteGroupHandler<'a, T> {
    s: &'a Services,
    spec: PhantomData<T>,
}

impl<'a, T> CargoTypeMapSpriteGroupHandler<'a, T> {
    fn new(s: &'a Services) -> Self {
        Self {
            s,
            spec: PhantomData,
        }
    }
}

/// The specs `CargoTypeMapSpriteGroupHandler` maps: `T` with its `GetSpec<T>` and its
/// `Tclass::Assign`.
#[expect(
    unsafe_code,
    reason = "`Assign` takes a live spec, which the callers guarantee"
)]
trait CargoTypeMapSpec {
    /// `GetSpec<T>(grffile, local_id)`: the spec of `local_id`, or null if the file has none.
    fn get_spec(grffile: GRFFileRef<'_>, local_id: u16) -> *mut Self;
    /// `&spec->grf_prop`.
    fn grf_prop(spec: *mut Self) -> GrfPropsRef;
    /// `Tclass::Assign(spec)`.
    ///
    /// # Safety
    /// `spec` is a live spec whose class is allocated.
    unsafe fn assign(spec: *mut Self);
}

impl CargoTypeMapSpec for StationSpec {
    fn get_spec(grffile: GRFFileRef<'_>, local_id: u16) -> *mut Self {
        if usize::from(local_id) >= grffile.stations_size() {
            return ptr::null_mut();
        }
        grffile.stations_get(usize::from(local_id))
    }
    fn grf_prop(spec: *mut Self) -> GrfPropsRef {
        StationSpec::grf_prop_of(spec)
    }
    #[expect(unsafe_code, reason = "inserts the live spec into its class")]
    unsafe fn assign(spec: *mut Self) {
        // SAFETY: The caller's contract.
        unsafe { StationClass::assign(spec) };
    }
}

impl CargoTypeMapSpec for RoadStopSpec {
    fn get_spec(grffile: GRFFileRef<'_>, local_id: u16) -> *mut Self {
        if usize::from(local_id) >= grffile.roadstops_size() {
            return ptr::null_mut();
        }
        grffile.roadstops_get(usize::from(local_id))
    }
    fn grf_prop(spec: *mut Self) -> GrfPropsRef {
        RoadStopSpec::grf_prop_of(spec)
    }
    #[expect(unsafe_code, reason = "inserts the live spec into its class")]
    unsafe fn assign(spec: *mut Self) {
        // SAFETY: The caller's contract.
        unsafe { RoadStopClass::assign(spec) };
    }
}

#[allow(unsafe_code, reason = "the file's live specs, field by field")]
impl<T: CargoTypeMapSpec> MapSpriteGroupHandler for CargoTypeMapSpriteGroupHandler<'_, T> {
    fn map_specific(&self, local_id: u16, cid: u8, group: *const SpriteGroup) {
        let grffile = cur_grffile(self.s);
        let cargo_type =
            crate::newgrf_act3::translate_cargo(GrfSpecFeature::GSF_STATIONS, cid, grffile);
        if !is_valid_cargo_type(cargo_type) {
            return;
        }

        let spec = T::get_spec(grffile, local_id);
        if spec.is_null() {
            grf_msg!(1, "MapSpriteGroup: {} undefined, skipping", local_id);
        } else {
            T::grf_prop(spec).set_sprite_group(cargo_type, group);
        }
    }

    fn map_default(&self, local_id: u16, group: *const SpriteGroup) {
        let grffile = cur_grffile(self.s);
        let spec = T::get_spec(grffile, local_id);
        if spec.is_null() {
            grf_msg!(1, "MapSpriteGroup: {} undefined, skipping", local_id);
        } else if T::grf_prop(spec).has_grf_file() {
            grf_msg!(
                1,
                "MapSpriteGroup: {} mapped multiple times, skipping",
                local_id
            );
        } else {
            let grf_prop = T::grf_prop(spec);
            grf_prop.set_sprite_group(CargoGRFFileProps::SG_DEFAULT, group);
            grf_prop.set_grf_file(self.s.shared(), grffile.as_ptr());
            grf_prop.set_local_id(local_id);
            // SAFETY: Property 08 allocated the spec's class before any Action 3 maps it.
            unsafe { T::assign(spec) };
        }
    }
}

/// `StationMapSpriteGroupHandler`.
type StationMapSpriteGroupHandler<'a> = CargoTypeMapSpriteGroupHandler<'a, StationSpec>;
/// `TownHouseMapSpriteGroupHandler`.
type TownHouseMapSpriteGroupHandler<'a> = PurchaseDefaultMapSpriteGroupHandler<'a, HouseSpec>;
/// `IndustryMapSpriteGroupHandler`.
type IndustryMapSpriteGroupHandler<'a> = PurchaseDefaultMapSpriteGroupHandler<'a, IndustrySpec>;
/// `IndustryTileMapSpriteGroupHandler`.
type IndustryTileMapSpriteGroupHandler<'a> =
    PurchaseDefaultMapSpriteGroupHandler<'a, IndustryTileSpec>;
/// `ObjectMapSpriteGroupHandler`.
type ObjectMapSpriteGroupHandler<'a> = PurchaseDefaultMapSpriteGroupHandler<'a, ObjectSpec>;
/// `AirportMapSpriteGroupHandler`.
type AirportMapSpriteGroupHandler<'a> = PurchaseDefaultMapSpriteGroupHandler<'a, AirportSpec>;
/// `AirportTileMapSpriteGroupHandler`.
type AirportTileMapSpriteGroupHandler<'a> =
    PurchaseDefaultMapSpriteGroupHandler<'a, AirportTileSpec>;
/// `RoadStopMapSpriteGroupHandler`.
type RoadStopMapSpriteGroupHandler<'a> = CargoTypeMapSpriteGroupHandler<'a, RoadStopSpec>;

/// `CanalMapSpriteGroupHandler`.
struct CanalMapSpriteGroupHandler<'a> {
    s: &'a Services,
}

impl MapSpriteGroupHandler for CanalMapSpriteGroupHandler<'_> {
    fn map_specific(&self, _: u16, _: u8, _: *const SpriteGroup) {}

    #[allow(
        clippy::cast_possible_truncation,
        reason = "_water_feature[local_id] indexes the array below CF_END"
    )]
    fn map_default(&self, local_id: u16, group: *const SpriteGroup) {
        if local_id >= u16::from(CanalFeature::CF_END.to_underlying()) {
            grf_msg!(
                1,
                "CanalMapSpriteGroup: Canal subset {} out of range, skipping",
                local_id
            );
        } else {
            let wf = water_feature(CanalFeature::from_underlying(local_id as u8));
            wf.set_grffile(cur_grffile(self.s).as_ptr());
            wf.set_group(group);
        }
    }
}

/// `CargoMapSpriteGroupHandler`.
struct CargoMapSpriteGroupHandler<'a> {
    s: &'a Services,
}

impl MapSpriteGroupHandler for CargoMapSpriteGroupHandler<'_> {
    fn map_specific(&self, _: u16, _: u8, _: *const SpriteGroup) {}

    #[allow(
        clippy::cast_possible_truncation,
        reason = "CargoSpec::Get(local_id) takes the size_t index below NUM_CARGO"
    )]
    fn map_default(&self, local_id: u16, group: *const SpriteGroup) {
        if local_id >= u16::from(CargoType::NUM_CARGO.base()) {
            grf_msg!(
                1,
                "CargoMapSpriteGroup: Cargo type {} out of range, skipping",
                local_id
            );
        } else {
            let cs = cargo_spec_get(self.s.cargo(), CargoType::from_base(local_id as u8));
            cs.set_grffile(cur_grffile(self.s).as_ptr());
            cs.set_group(group);
        }
    }
}

/// `RailTypeMapSpriteGroupHandler`.
struct RailTypeMapSpriteGroupHandler<'a> {
    s: &'a Services,
}

impl MapSpriteGroupHandler for RailTypeMapSpriteGroupHandler<'_> {
    #[allow(unsafe_code, reason = "the file's rail type map, read in place")]
    fn map_specific(&self, local_id: u16, cid: u8, group: *const SpriteGroup) {
        if cid >= RailTypeSpriteGroup::RTSG_END.to_underlying() {
            return;
        }

        let grffile = cur_grffile(self.s);
        let type_map = grffile.railtype_map();
        let railtype = if usize::from(local_id) < type_map.size() {
            // SAFETY: The index is below the map's size, and the map is live for the action.
            unsafe { type_map.at(usize::from(local_id)) }
        } else {
            RailType::INVALID_RAILTYPE
        };
        if railtype == RailType::INVALID_RAILTYPE {
            return;
        }

        let rail = self.s.types().rail();
        let rti = (rail.spec)(railtype);
        (rail.set_grffile)(rti, cid, grffile.as_ptr());
        (rail.set_group)(rti, cid, group);
    }

    fn map_default(&self, _: u16, _: *const SpriteGroup) {}
}

/// `RoadTypeMapSpriteGroupHandler<TRoadTramType>`.
struct RoadTypeMapSpriteGroupHandler<'a> {
    s: &'a Services,
    road_tram_type: RoadTramType,
}

impl MapSpriteGroupHandler for RoadTypeMapSpriteGroupHandler<'_> {
    #[allow(
        unsafe_code,
        reason = "the file's road or tram type map, read in place"
    )]
    fn map_specific(&self, local_id: u16, cid: u8, group: *const SpriteGroup) {
        if cid >= RoadTypeSpriteGroup::ROTSG_END.to_underlying() {
            return;
        }

        let grffile = cur_grffile(self.s);
        let type_map = if self.road_tram_type == RoadTramType::RTT_TRAM {
            grffile.tramtype_map()
        } else {
            grffile.roadtype_map()
        };
        let roadtype = if usize::from(local_id) < type_map.size() {
            // SAFETY: The index is below the map's size, and the map is live for the action.
            unsafe { type_map.at(usize::from(local_id)) }
        } else {
            RoadType::INVALID_ROADTYPE
        };
        if roadtype == RoadType::INVALID_ROADTYPE {
            return;
        }

        let road = self.s.types().road();
        let rti = (road.spec)(roadtype);
        (road.set_grffile)(rti, cid, grffile.as_ptr());
        (road.set_group)(rti, cid, group);
    }

    fn map_default(&self, _: u16, _: *const SpriteGroup) {}
}

/// `BadgeMapSpriteGroupHandler`.
struct BadgeMapSpriteGroupHandler<'a> {
    s: &'a Services,
}

impl MapSpriteGroupHandler for BadgeMapSpriteGroupHandler<'_> {
    fn map_specific(&self, local_id: u16, cid: u8, group: *const SpriteGroup) {
        if cid >= GrfSpecFeature::GSF_END.to_underlying() {
            return;
        }

        match cur_grffile(self.s).badge_map_find(local_id) {
            None => grf_msg!(
                1,
                "BadgeMapSpriteGroup: Badge {} undefined, skipping",
                local_id
            ),
            Some(found) => {
                let badge = get_badge(self.s.shared(), found);
                badge.set_sprite_group(GrfSpecFeature::from_underlying(cid), group);
            }
        }
    }

    fn map_default(&self, local_id: u16, group: *const SpriteGroup) {
        let grffile = cur_grffile(self.s);
        match grffile.badge_map_find(local_id) {
            None => grf_msg!(
                1,
                "BadgeMapSpriteGroup: Badge {} undefined, skipping",
                local_id
            ),
            Some(found) => {
                let badge = get_badge(self.s.shared(), found);
                badge.set_sprite_group(GrfSpecFeature::GSF_DEFAULT, group);
                badge.set_grf_file(grffile.as_ptr());
                badge.set_local_id(local_id);
            }
        }
    }
}

/// `MapSpriteGroup`.
fn map_sprite_group(
    buf: &mut ByteReader,
    idcount: u8,
    handler: &impl MapSpriteGroupHandler,
) -> Result<(), OTTDByteReaderSignal> {
    // Read IDs to map into memory.
    let mut local_ids_buffer = [0u16; 256];
    for local_id in &mut local_ids_buffer[..usize::from(idcount)] {
        *local_id = buf.read_extended_byte()?;
    }
    let local_ids = &local_ids_buffer[..usize::from(idcount)];

    // Handle specific mappings.
    let cidcount = buf.read_byte()?;
    for _ in 0..cidcount {
        let cid = buf.read_byte()?;
        let groupid = buf.read_word()?;
        if !is_valid_group_id(groupid, "MapSpriteGroup") {
            continue;
        }
        for &local_id in local_ids {
            handler.map_specific(local_id, cid, spritegroup(groupid));
        }
    }

    // Handle default mapping.
    let groupid = buf.read_word()?;
    if !is_valid_group_id(groupid, "MapSpriteGroup") {
        return Ok(());
    }
    for &local_id in local_ids {
        handler.map_default(local_id, spritegroup(groupid));
    }
    Ok(())
}

/// `FeatureMapSpriteGroup`: Action 0x03.
pub(crate) fn feature_map_sprite_group(
    s: &Services,
    buf: &mut ByteReader,
) -> Result<(), OTTDByteReaderSignal> {
    use GrfSpecFeature as F;
    // <03> <feature> <n-id> <ids>... <num-cid> [<cargo-type> <cid>]... <def-cid>
    // id-list    := [<id>] [id-list]
    // cargo-list := <cargo-type> <cid> [cargo-list]
    //
    // B feature       see action 0
    // B n-id          bits 0-6: how many IDs this definition applies to
    //                 bit 7: if set, this is a wagon override definition (see below)
    // E ids           the IDs for which this definition applies
    // B num-cid       number of cargo IDs (sprite group IDs) in this definition
    //                 can be zero, in that case the def-cid is used always
    // B cargo-type    type of this cargo type (e.g. mail=2, wood=7, see below)
    // W cid           cargo ID (sprite group ID) for this type of cargo
    // W def-cid       default cargo ID (sprite group ID)

    let feature = GrfSpecFeature::from_underlying(buf.read_byte()?);
    let idcount = buf.read_byte()?;

    if feature >= GrfSpecFeature::GSF_END {
        grf_msg!(
            1,
            "FeatureMapSpriteGroup: Unsupported feature 0x{:02X}, skipping",
            feature.to_underlying()
        );
        return Ok(());
    }

    // If idcount is zero, this is a feature callback
    if idcount == 0 {
        // Skip number of cargo ids?
        buf.read_byte()?;
        let groupid = buf.read_word()?;
        if !is_valid_group_id(groupid, "FeatureMapSpriteGroup") {
            return Ok(());
        }

        grf_msg!(
            6,
            "FeatureMapSpriteGroup: Adding generic feature callback for feature 0x{:02X}",
            feature.to_underlying()
        );

        add_generic_callback(feature, cur_grffile(s).as_ptr(), spritegroup(groupid));
        return Ok(());
    }

    // Mark the feature as used by the grf (generic callbacks do not count)
    cur_grffile(s).grf_features_set(feature);

    grf_msg!(
        6,
        "FeatureMapSpriteGroup: Feature 0x{:02X}, {} ids",
        feature.to_underlying(),
        idcount
    );

    match feature {
        F::GSF_TRAINS | F::GSF_ROADVEHICLES | F::GSF_SHIPS | F::GSF_AIRCRAFT => {
            vehicle_map_sprite_group(s, buf, feature, idcount)
        }
        F::GSF_CANALS => map_sprite_group(buf, idcount, &CanalMapSpriteGroupHandler { s }),
        F::GSF_STATIONS => map_sprite_group(buf, idcount, &StationMapSpriteGroupHandler::new(s)),
        F::GSF_HOUSES => map_sprite_group(buf, idcount, &TownHouseMapSpriteGroupHandler::new(s)),
        F::GSF_INDUSTRIES => map_sprite_group(buf, idcount, &IndustryMapSpriteGroupHandler::new(s)),
        F::GSF_INDUSTRYTILES => {
            map_sprite_group(buf, idcount, &IndustryTileMapSpriteGroupHandler::new(s))
        }
        F::GSF_CARGOES => map_sprite_group(buf, idcount, &CargoMapSpriteGroupHandler { s }),
        F::GSF_AIRPORTS => map_sprite_group(buf, idcount, &AirportMapSpriteGroupHandler::new(s)),
        F::GSF_OBJECTS => map_sprite_group(buf, idcount, &ObjectMapSpriteGroupHandler::new(s)),
        F::GSF_RAILTYPES => map_sprite_group(buf, idcount, &RailTypeMapSpriteGroupHandler { s }),
        F::GSF_ROADTYPES => map_sprite_group(
            buf,
            idcount,
            &RoadTypeMapSpriteGroupHandler {
                s,
                road_tram_type: RoadTramType::RTT_ROAD,
            },
        ),
        F::GSF_TRAMTYPES => map_sprite_group(
            buf,
            idcount,
            &RoadTypeMapSpriteGroupHandler {
                s,
                road_tram_type: RoadTramType::RTT_TRAM,
            },
        ),
        F::GSF_AIRPORTTILES => {
            map_sprite_group(buf, idcount, &AirportTileMapSpriteGroupHandler::new(s))
        }
        F::GSF_ROADSTOPS => map_sprite_group(buf, idcount, &RoadStopMapSpriteGroupHandler::new(s)),
        F::GSF_BADGES => map_sprite_group(buf, idcount, &BadgeMapSpriteGroupHandler { s }),

        _ => {
            grf_msg!(
                1,
                "FeatureMapSpriteGroup: Unsupported feature 0x{:02X}, skipping",
                feature.to_underlying()
            );
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `last_engines`' resize keeps the leading IDs and fills new slots with zero, on
    /// whichever serialized thread runs the loader.
    #[test]
    #[allow(unsafe_code, reason = "reads the loader's static in place")]
    fn last_engines_serialized_threads_and_resize() {
        last_engines_resize(0);
        std::thread::spawn(|| {
            last_engines_resize(2);
            last_engines_set(0, EngineID::from_base(42));
            last_engines_set(1, EngineID::from_base(99));
        })
        .join()
        .unwrap();
        std::thread::spawn(|| {
            last_engines_resize(3);
            assert_eq!(
                // SAFETY: The spawning thread waits; this thread alone runs the loader.
                unsafe { (*LAST_ENGINES.get()).as_slice() },
                &[
                    EngineID::from_base(42),
                    EngineID::from_base(99),
                    EngineID::from_base(0)
                ]
            );
            last_engines_resize(1);
            last_engines_resize(2);
            assert_eq!(
                // SAFETY: The spawning thread waits; this thread alone runs the loader.
                unsafe { (*LAST_ENGINES.get()).as_slice() },
                &[EngineID::from_base(42), EngineID::from_base(0)]
            );
        })
        .join()
        .unwrap();
        last_engines_resize(0);
    }
}
