/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `newgrf_canal.h`'s `WaterFeature` and `_water_feature`, with `FinaliseCanals`
//! (`newgrf.cpp`). C++ views the array in place through the generated declaration; every
//! access holds the game-state mutex, and each member is loaded or stored at the original's
//! point.
use crate::game_state::GameState;
use crate::newgrf::{CanalFeature, GRFFile, GRFFileRef};
use crate::newgrf_callbacks::CanalCallbackMasks;
use crate::newgrf_spritegroup::SpriteGroup;
use crate::raw_field::{read_field, write_field};
use crate::services::Services as Shared;

/// `CF_END`, as an array length.
const CF_END: usize = CanalFeature::CF_END.to_underlying() as usize;

crate::abi::shared_records! {
    fn abi_record;
    /// `WaterFeature`: information about a water feature.
    #[derive(Clone, Copy)]
    "WaterFeature" ["newgrf_canal"] => pub struct WaterFeature {
        /// Sprite group to start resolving.
        pub group: *const SpriteGroup => "const SpriteGroup *",
        /// `NewGRF` where 'group' belongs to.
        pub grffile: *const GRFFile => "const GRFFile *",
        /// Bitmask of canal callbacks that have to be called.
        pub callback_mask: CanalCallbackMasks => "CanalCallbackMasks",
        /// Flags controlling display.
        pub flags: u8,
    }
}

/// `WaterFeature{}`.
const EMPTY: WaterFeature = WaterFeature {
    group: std::ptr::null(),
    grffile: std::ptr::null(),
    callback_mask: CanalCallbackMasks::from_base(0),
    flags: 0,
};

/// `_water_feature`: table of canal 'feature' sprite groups.
static WATER_FEATURE: GameState<[WaterFeature; CF_END]> = GameState::new([EMPTY; CF_END]);

/// The storage C++ aliases as `_water_feature`.
#[expect(unsafe_code, reason = "exports the storage under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_water_feature() -> *mut WaterFeature {
    WATER_FEATURE.get().cast()
}

/// `&_water_feature[feature]`, for a feature below `CF_END`.
fn element(feature: usize) -> *mut WaterFeature {
    WATER_FEATURE
        .get()
        .cast::<WaterFeature>()
        .wrapping_add(feature)
}

/// An element of `_water_feature`.
#[derive(Clone, Copy)]
pub(crate) struct WaterFeatureRef {
    water_feature: *mut WaterFeature,
}

/// `&_water_feature[feature]`: the water feature of a canal feature below `CF_END`.
pub(crate) fn water_feature(feature: CanalFeature) -> WaterFeatureRef {
    WaterFeatureRef {
        water_feature: element(usize::from(feature.to_underlying())),
    }
}

#[expect(
    unsafe_code,
    reason = "stores to the process-wide array's live element"
)]
impl WaterFeatureRef {
    /// Store `WaterFeature::grffile`: the `NewGRF` where `group` belongs to.
    pub(crate) fn set_grffile(self, grffile: *const GRFFile) {
        write_field!(self.water_feature, grffile, grffile);
    }

    /// Store `WaterFeature::group`: the sprite group to start resolving.
    pub(crate) fn set_group(self, group: *const SpriteGroup) {
        write_field!(self.water_feature, group, group);
    }
}

/// `_water_feature.fill({})`: reset canal sprite groups and flags.
#[expect(unsafe_code, reason = "a store of the process-wide array")]
pub(crate) fn reset_water_features() {
    // SAFETY: The game-state mutex is held; the store forms no reference.
    unsafe { WATER_FEATURE.get().write([EMPTY; CF_END]) };
}

/// `FinaliseCanals`: set to use the correct action0 properties for each canal feature.
#[expect(
    unsafe_code,
    reason = "loads and stores of the process-wide array's members"
)]
pub(crate) fn finalise_canals(shared: &Shared) {
    for i in 0..CF_END {
        let wf = element(i);
        let grffile = read_field!(wf, grffile);
        // SAFETY: A non-null file of a water feature is a live record of `_grf_files`.
        if let Some(grffile) = unsafe { GRFFileRef::new(shared, grffile) } {
            write_field!(
                wf,
                callback_mask,
                grffile.canal_local_properties(i).callback_mask
            );
            write_field!(wf, flags, grffile.canal_local_properties(i).flags);
        }
    }
}
