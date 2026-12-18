/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `Engine`'s `NewGRF` members (`grf_prop`, `overrides`, `badges`), `CargoGRFFileProps`'
//! sprite group list and the `newgrf_engine.cpp` bodies that fill them.
//!
//! The GRF files and sprite groups these members name are borrowed: the loader rebuilds the
//! engines before it frees them. A [`GrfPropsRef`], like the [`EngineRef`] it comes from,
//! names a live engine record in the current serialized entry; each body ends its borrow of
//! a member vector before it logs or returns, and none runs a callback.
use crate::cargo_type::CargoType;
use crate::debug::grf_msg;
use crate::engine_type::EngineID;
use crate::industrytype::NativeVec;
use crate::newgrf::GRFFile;
use crate::newgrf_badge_type::BadgeID;
use crate::newgrf_commons::CargoGRFFileProps;
use crate::newgrf_spritegroup::SpriteGroup;
use crate::raw_field::{read_field, write_field};
use crate::services::Services;
use crate::services_assert::native_assert;
use crate::vehicle::EngineRef;
use std::ffi::c_void;
crate::abi::shared_records! {
    fn abi_record;
    /// Sorted cargo key and borrowed sprite group.
    #[derive(Clone, Copy)]
    "OpenTTDEngineCargoBinding" ["grf_props"] => pub struct CargoBinding {
        pub cargo: u8 => "CargoType",
        pub group: *const crate::newgrf_spritegroup::SpriteGroup => "const SpriteGroup *",
    }
    /// `CargoGRFFileProps`: the GRF identity and sorted cargo bindings of an engine, a
    /// station or a road stop.
    #[derive(Clone, Default)]
    "OpenTTDEngineGRFProps" ["grf_props"] => pub struct GrfProps {
        pub local_id: u16,
        pub grfid: u32,
        pub grffile: *const c_void => "const GRFFile *",
        pub spritegroups: NativeVec<CargoBinding> => "RustVector<OpenTTDEngineCargoBinding>",
    }
    /// Ordered wagon match and its independently owned engine IDs.
    #[derive(Clone)]
    "OpenTTDEngineWagonOverride" ["engine"] => pub struct WagonOverride {
        pub engines: NativeVec<EngineID> => "RustVector<EngineID>",
        pub cargo: u8 => "CargoType",
        pub group: *const crate::newgrf_spritegroup::SpriteGroup => "const SpriteGroup *",
    }
    /// Engine-owned containers; native readers borrow the generated layout.
    #[derive(Clone, Default)]
    "OpenTTDEngineBindings" ["engine"] => pub struct Bindings {
        pub grf_prop: GrfProps => "OpenTTDEngineGRFProps",
        pub overrides: NativeVec<WagonOverride> => "RustVector<OpenTTDEngineWagonOverride>",
        pub badges: NativeVec<u32> => "RustVector<BadgeID>",
    }
}
impl Drop for Bindings {
    fn drop(&mut self) {
        // Engine's native members retire in reverse declaration order.
        drop(std::mem::take(&mut self.badges));
        drop(std::mem::take(&mut self.overrides));
        drop(std::mem::take(&mut self.grf_prop.spritegroups));
    }
}

/// The `CargoGRFFileProps` of a live engine, station or road stop: `Engine::grf_prop`, under
/// [`EngineRef`]'s contract, or a spec's `grf_prop`, under its module's contract.
#[derive(Clone, Copy)]
pub(crate) struct GrfPropsRef(pub(crate) *mut GrfProps);
#[allow(unsafe_code)] // Field-sized loads and stores, and the sprite group vector, of the live record.
impl GrfPropsRef {
    /// `GRFFilePropsBase::local_id`: id defined by the grf file for this entity.
    pub(crate) fn local_id(self) -> u16 {
        read_field!(self.0, local_id)
    }

    /// Store `GRFFilePropsBase::local_id`.
    pub(crate) fn set_local_id(self, local_id: u16) {
        write_field!(self.0, local_id, local_id);
    }

    /// `GRFFilePropsBase::grfid`: grfid that introduced this entity.
    pub(crate) fn grfid(self) -> u32 {
        read_field!(self.0, grfid)
    }

    /// `GRFFilePropsBase::grffile`: grf file that introduced this entity.
    pub(crate) fn grffile(self) -> *const GRFFile {
        read_field!(self.0, grffile).cast()
    }

    /// `GRFFilePropsBase::SetGRFFile`: set the `NewGRF` file, and its grfid, associated with
    /// grf props.
    pub(crate) fn set_grf_file(self, shared: &Services, grffile: *const GRFFile) {
        write_field!(self.0, grffile, grffile.cast());
        let grfid = if grffile.is_null() {
            0
        } else {
            // SAFETY: A non-null file passed to the setter is live (the loader's file).
            unsafe { crate::newgrf::GRFFileRef::of(shared, grffile) }.grfid()
        };
        write_field!(self.0, grfid, grfid);
    }

    /// `VariableGRFFileProps::GetSpriteGroup`: the sprite group at the specified index, or
    /// null if not present.
    pub(crate) fn get_sprite_group(self, index: CargoType) -> *const SpriteGroup {
        // SAFETY: The record is live; the borrow ends before the return.
        let spritegroups = unsafe { &(*self.0).spritegroups }.as_slice();
        let it = spritegroups.partition_point(|entry| entry.cargo < index.base());
        match spritegroups.get(it) {
            Some(entry) if entry.cargo == index.base() => entry.group,
            _ => std::ptr::null(),
        }
    }

    /// `VariableGRFFileProps::SetSpriteGroup`: set the sprite group at the specified index.
    pub(crate) fn set_sprite_group(self, index: CargoType, spritegroup: *const SpriteGroup) {
        // SAFETY: The record is live and nothing else borrows its vector during the call.
        unsafe { &mut (*self.0).spritegroups }.edit(|spritegroups| {
            let it = spritegroups.partition_point(|entry| entry.cargo < index.base());
            if it == spritegroups.len() || spritegroups[it].cargo != index.base() {
                spritegroups.insert(
                    it,
                    CargoBinding {
                        cargo: index.base(),
                        group: spritegroup,
                    },
                );
            } else {
                spritegroups[it].group = spritegroup;
            }
        });
    }
}

/// A spec record that holds a `CargoGRFFileProps` as its `grf_prop`: a station or a road stop.
pub(crate) trait CargoGrfPropsSpec: Sized {
    /// `&spec->grf_prop` of a live spec.
    fn grf_prop_of(spec: *const Self) -> GrfPropsRef;
}

impl GrfPropsRef {
    /// `GRFFilePropsBase::HasGrfFile`: test if this entity was introduced by `NewGRF`.
    pub(crate) fn has_grf_file(self) -> bool {
        !self.grffile().is_null()
    }
}

/// `SetWagonOverrideSprites`: append a wagon override of `e` for `cargo`, used by the
/// engines `engine_ids`.
#[allow(unsafe_code)] // The live record's override vector.
pub(crate) fn set_wagon_override_sprites(
    e: EngineRef,
    cargo: CargoType,
    group: *const SpriteGroup,
    engine_ids: &[EngineID],
) {
    // Include SpriteGroupCargo::SG_DEFAULT and SpriteGroupCargo::SG_PURCHASE pseudo cargoes.
    native_assert!(cargo.base() < CargoType::NUM_CARGO.base() + 2);

    // SAFETY: The record is live and nothing else borrows its vector during the call.
    let overrides = unsafe { &mut (*e.0.as_ptr()).bindings.overrides };
    overrides.push(WagonOverride {
        engines: NativeVec::from_vec(engine_ids.to_vec()),
        cargo: cargo.base(),
        group,
    });
}

/// `GetWagonOverrideSpriteSet`: the group of the first wagon override of `e` for `cargo`, or
/// for the default cargo, that `overriding_engine` uses; null if there is none.
#[allow(unsafe_code)] // The live record's override vector.
pub(crate) fn get_wagon_override_sprite_set(
    e: EngineRef,
    cargo: CargoType,
    overriding_engine: EngineID,
) -> *const SpriteGroup {
    // SAFETY: The record is live; the borrow ends before the return.
    for wo in unsafe { &(*e.0.as_ptr()).bindings.overrides }.as_slice() {
        if wo.cargo != cargo.base() && wo.cargo != CargoGRFFileProps::SG_DEFAULT.base() {
            continue;
        }
        if wo.engines.as_slice().contains(&overriding_engine) {
            return wo.group;
        }
    }
    std::ptr::null()
}

/// `SetCustomEngineSprites`: set the sprite group of `e`, the engine `engine`, for `cargo`.
pub(crate) fn set_custom_engine_sprites(
    e: EngineRef,
    engine: EngineID,
    cargo: CargoType,
    group: *const SpriteGroup,
) {
    if !e.grf_prop().get_sprite_group(cargo).is_null() {
        grf_msg!(
            6,
            "SetCustomEngineSprites: engine {} cargo {} already has group -- replacing",
            engine.base(),
            cargo.base()
        );
    }
    e.grf_prop().set_sprite_group(cargo, group);
}

/// `SetEngineGRF`: tie a `GRFFile` entry to an engine, to allow us to retrieve GRF parameters
/// etc during a game.
pub(crate) fn set_engine_grf(shared: &Services, e: EngineRef, file: *const GRFFile) {
    e.grf_prop().set_grf_file(shared, file);
}

/// `AppendCopyableBadgeList(e->badges, src, feature)`: append the copyable badges of `src`
/// that `e` lacks. The list itself is `newgrf_badge.cpp`'s, behind the shared table's
/// `copyable_badges`.
pub(crate) fn append_copyable_badge_list(
    shared: &Services,
    e: EngineRef,
    src: crate::newgrf_specs::BadgeSpan,
    feature: crate::newgrf::GrfSpecFeature,
) {
    let dst = e.badges();
    // The leaf writes at most every badge of both lists.
    let mut result = vec![0; dst.len + src.len];
    let count = (shared.copyable_badges)(dst, src, feature.to_underlying(), result.as_mut_ptr());
    result.truncate(count);
    // The leaf has returned, so nothing borrows the vector.
    e.set_badges(result.into_iter().map(BadgeID::from_base).collect());
}
