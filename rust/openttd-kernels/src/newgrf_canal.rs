/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `newgrf_canal.h`'s `WaterFeature` and `_water_feature`. The records stay C++ in the static
//! array `_water_feature` until its storage port (#669), so every element lives for the
//! process; each member is written through its own slot of the shared table.
use crate::newgrf::{CanalFeature, GRFFile};
use crate::newgrf_spritegroup::SpriteGroup;
use crate::services::Services as Shared;

/// `WaterFeature`: information about a water feature, stored in C++. Opaque to Rust.
#[repr(C)]
pub struct WaterFeature {
    _private: [u8; 0],
}

/// An element of `_water_feature`.
#[derive(Clone, Copy)]
pub(crate) struct WaterFeatureRef<'a> {
    shared: &'a Shared,
    water_feature: *mut WaterFeature,
}

/// `&_water_feature[feature]`: the water feature of a canal feature below `CF_END`.
pub(crate) fn water_feature(shared: &Shared, feature: CanalFeature) -> WaterFeatureRef<'_> {
    WaterFeatureRef {
        shared,
        water_feature: (shared.water_feature)(feature.to_underlying()),
    }
}

impl WaterFeatureRef<'_> {
    /// Store `WaterFeature::grffile`: the `NewGRF` where `group` belongs to.
    pub(crate) fn set_grffile(self, grffile: *const GRFFile) {
        (self.shared.water_feature_set_grffile)(self.water_feature, grffile);
    }

    /// Store `WaterFeature::group`: the sprite group to start resolving.
    pub(crate) fn set_group(self, group: *const SpriteGroup) {
        (self.shared.water_feature_set_group)(self.water_feature, group);
    }
}
