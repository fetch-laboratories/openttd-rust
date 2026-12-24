/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `LoadTownData`: ordered validation and partial import, coordinates, founding
//! attempts, failure signs and bounded expansion. File reading, JSON parsing and
//! each feature's typed extraction stay native; Rust asks for one feature at a
//! time, so a malformed later feature leaves earlier towns founded and unexpanded.
use super::founding::{FoundingServices, TownLayout, TownSize};
use super::{TOWN_POOL, Town};
use crate::company_type::CompanyID;
use crate::error::{WarningLevel, show_error_message};
use crate::heightmap::HeightmapRotation;
use crate::services::Services;
use crate::strings_func::get_encoded_string;
use crate::strings_type::{EncodedString, StringParameterData};
use crate::table::strings::{
    STR_TOWN_DATA_ERROR_BAD_COORDINATE, STR_TOWN_DATA_ERROR_FAILED_TO_FOUND_TOWN,
    STR_TOWN_DATA_ERROR_JSON_FORMATTED_INCORRECTLY, STR_TOWN_DATA_ERROR_LOAD_FAILED,
    STR_TOWN_DATA_ERROR_TOWN_FORMATTED_INCORRECTLY,
};
use crate::tile_type::TileIndex;
use crate::town_type::TownExpandMode;
use crate::town_type::TownID;

#[repr(C)]
pub struct Frame {
    _private: [u8; 0],
}

/// One validated feature; the native frame keeps its name until the next `feature` call.
#[repr(C)]
pub struct Feature {
    /// Target population; original `population`.
    pub population: u32,
    /// Original `x_proportion`: proportion 0..1 of the maximum X coordinate.
    pub x: f32,
    /// Original `y_proportion`: proportion 0..1 of the maximum Y coordinate.
    pub y: f32,
    /// Original `is_city`: whether to create a city.
    pub city: bool,
}

/// The feature passed every type check.
pub const FEATURE_OK: u8 = 0;
/// Past the last array element; status 2 is a non-object or a missing or non-string name.
pub const FEATURE_END: u8 = 1;
/// Another field is missing or mistyped; the native frame retains the town name.
pub const FEATURE_NAMED_MALFORMED: u8 = 3;

#[repr(C)]
pub struct ImportServices {
    /// `Command<CMD_EXPAND_TOWN>::Post`.
    pub expand: extern "C" fn(u16, u32, u8),
    pub feature: extern "C" fn(*mut Frame, usize, *mut Feature) -> u8,
    /// `Command<CMD_FOUND_TOWN>::Do(DoCommandFlag::Execute, ...)`, returning the town ID.
    pub found: extern "C" fn(*const Frame, u32, TownSize, bool, TownLayout, bool, u32) -> u16,
    pub founding: *const FoundingServices,
    /// Read and parse `_file_to_saveload`; false for any file, parse or non-array failure.
    pub load: extern "C" fn(*mut Frame) -> bool,
    /// The current feature's `name`, which the frame keeps until the next feature call.
    pub name: extern "C" fn(*const Frame) -> crate::services::ByteSpan,
    /// `Command<CMD_PLACE_SIGN>::Post`.
    pub place_sign: extern "C" fn(u32, *const Frame),
    pub shared: *const Services,
}

impl ImportServices {
    /// `ShowErrorMessage(GetEncodedString(STR_TOWN_DATA_ERROR_LOAD_FAILED),
    /// GetEncodedString(detail, name), WL_ERROR)` for the frame's current feature name.
    fn named_error(&self, detail: crate::strings_type::StringID, frame: *const Frame) {
        let name = (self.name)(frame);
        // SAFETY: The frame keeps the name's bytes until the next feature call.
        let name = unsafe { name.bytes() };
        show_error_message(
            &get_encoded_string(STR_TOWN_DATA_ERROR_LOAD_FAILED, &[]),
            &get_encoded_string(detail, &[StringParameterData::String(name)]),
            WarningLevel::WL_ERROR,
            0,
            0,
            &EncodedString::default(),
            CompanyID::Invalid,
        );
    }
    fn format_error() {
        show_error_message(
            &get_encoded_string(STR_TOWN_DATA_ERROR_LOAD_FAILED, &[]),
            &get_encoded_string(STR_TOWN_DATA_ERROR_JSON_FORMATTED_INCORRECTLY, &[]),
            WarningLevel::WL_ERROR,
            0,
            0,
            &EncodedString::default(),
            CompanyID::Invalid,
        );
    }

    /// `LoadTownData`: find the target tile with the original float products and unsigned conversions.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss
    )]
    pub(crate) fn target(
        &self,
        rotation: HeightmapRotation,
        x_proportion: f32,
        y_proportion: f32,
    ) -> TileIndex {
        let s = unsafe { &*self.shared };
        let map = s.map();
        let max_x = map.max_x() as f32;
        let max_y = crate::map_func::Map::max_y(crate::map_func::World::new(s).size_y()) as f32;
        match rotation {
            HeightmapRotation::HM_CLOCKWISE => {
                // Tile coordinates align with what we expect.
                map.tile_xy((x_proportion * max_x) as u32, (y_proportion * max_y) as u32)
            }
            HeightmapRotation::HM_COUNTER_CLOCKWISE => {
                // Tile coordinates are rotated and must be adjusted.
                // AArch64 compilers contract the original subtraction and multiplication.
                #[cfg(target_arch = "aarch64")]
                let rotated_x = (-y_proportion).mul_add(max_x, 1.0);
                #[cfg(not(target_arch = "aarch64"))]
                let rotated_x = 1.0 - y_proportion * max_x;
                // AArch64 clamps the original negative float-to-uint conversion to zero.
                #[cfg(target_arch = "aarch64")]
                let tile_x = rotated_x as u32;
                // x86 compilers truncate through a signed integer, retaining the low 32 bits.
                #[cfg(not(target_arch = "aarch64"))]
                let tile_x = (rotated_x as i64) as u32;
                map.tile_xy(tile_x, (x_proportion * max_y) as u32)
            }
            _ => {
                crate::services_assert::not_reached_through(s.not_reached);
                TileIndex::from_base(0)
            }
        }
    }

    /// `LoadTownData`'s founding loop over `SpiralTileSequence(target_tile, 16, 0, 0)`.
    fn found(&self, frame: *mut Frame, target_tile: TileIndex, feature: &Feature) -> TownID {
        let s = unsafe { &*self.shared };
        let layout = s.settings().town_layout();
        let map = s.map();
        let size_y = crate::map_func::World::new(s).size_y();
        let mut spiral = crate::spiral::hole(
            map.tile_x(target_tile),
            map.tile_y(target_tile),
            16,
            0,
            0,
            map.size_x(),
            size_y,
        );
        let mut town_id = TownID::Invalid; // The TownID of the town in OpenTTD. Not imported, but set during the founding process and stored here for convenience.
        // Try founding on the target tile, and if that doesn't work, find the nearest suitable tile up to 16 tiles away.
        // The target might be on water, blocked somehow, or on a steep slope that can't be terraformed by the founding command.
        while !spiral.is_end() {
            let tile = map.tile_xy(spiral.x, spiral.y);
            town_id = TownID::from_base((self.found)(
                frame,
                tile.base(),
                TownSize::TSZ_SMALL,
                feature.city,
                layout,
                false,
                0,
            ));
            // Check if the command succeeded.
            if town_id != TownID::Invalid {
                break;
            }
            spiral = spiral.advance(map.size_x(), size_y);
        }
        town_id
    }

    /// `genworld.cpp::LoadTownData`: found towns, then expand to target populations.
    fn load_town_data(&self, frame: *mut Frame, rotation: HeightmapRotation) {
        // Load the JSON file as a string initially. We'll parse it soon.
        // Now parse the JSON.
        // Check for JSON formatting errors with the array of towns.
        if !(self.load)(frame) {
            Self::format_error();
            return;
        }
        let mut towns: Vec<(TownID, *mut Town, u32)> = Vec::new();
        let mut failed_towns: u32 = 0;
        let mut index = 0;
        // Iterate through towns and attempt to found them.
        loop {
            let mut feature = Feature {
                population: 0,
                x: 0.0,
                y: 0.0,
                city: false,
            };
            // Ensure JSON is formatted properly.
            // Check to ensure all fields exist and are of the correct type.
            match (self.feature)(frame, index, &raw mut feature) {
                FEATURE_OK => {}
                FEATURE_END => break,
                FEATURE_NAMED_MALFORMED => {
                    // If other fields are formatted wrong, we can actually inform the player which town is the problem.
                    self.named_error(STR_TOWN_DATA_ERROR_TOWN_FORMATTED_INCORRECTLY, frame);
                    return;
                }
                _ => {
                    // If the town name is formatted wrong, all we can do is give a general warning.
                    Self::format_error();
                    return;
                }
            }
            index += 1;
            // Check for improper coordinates and warn the player.
            if feature.x <= 0.0 || feature.y <= 0.0 || feature.x >= 1.0 || feature.y >= 1.0 {
                self.named_error(STR_TOWN_DATA_ERROR_BAD_COORDINATE, frame);
                return;
            }
            // Find the target tile for the town.
            let target_tile = self.target(rotation, feature.x, feature.y);
            let town_id = self.found(frame, target_tile, &feature);
            if town_id == TownID::Invalid {
                // If we still fail to found the town, we'll create a sign at the intended location and tell the player how many towns we failed to create in an error message.
                // This allows the player to diagnose a heightmap misalignment, if towns end up in the sea, or place towns manually, if in rough terrain.
                (self.place_sign)(target_tile.base(), frame);
                failed_towns = failed_towns.wrapping_add(1);
                continue;
            }
            towns.push((town_id, TOWN_POOL.get(town_id), feature.population));
        }
        // If we couldn't found a town (or multiple), display a message to the player with the number of failed towns.
        if failed_towns > 0 {
            show_error_message(
                &get_encoded_string(
                    STR_TOWN_DATA_ERROR_FAILED_TO_FOUND_TOWN,
                    &[StringParameterData::Integer(u64::from(failed_towns))],
                ),
                &EncodedString::default(),
                WarningLevel::WL_WARNING,
                0,
                0,
                &EncodedString::default(),
                CompanyID::Invalid,
            );
        }
        // Now that we've created the towns, let's grow them to their target populations.
        for (town_id, state, population) in towns {
            // Grow by a constant number of houses each time, instead of growth based on current town size.
            // We want our try limit to apply in a predictable way, no matter the road layout and other geography.
            const HOUSES_TO_GROW: u32 = 10;
            // Grid towns can grow almost forever, but the town growth algorithm gets less and less efficient as it wanders roads randomly,
            // so we set an arbitrary limit. With a flat map and a 3x3 grid layout this results in about 4900 houses, or 2800 houses with "Better roads."
            let mut try_limit: i32 = 1000;
            // If a town repeatedly fails to grow, continuing to try only wastes time.
            let mut fail_limit: i32 = 10;
            loop {
                // SAFETY: The founded town's owner lives through expansion; each read ends before Post.
                let before = unsafe { super::num_houses(state) };
                (self.expand)(
                    town_id.base(),
                    HOUSES_TO_GROW,
                    (TownExpandMode::Buildings | TownExpandMode::Roads).base(),
                );
                if unsafe { super::num_houses(state) } <= before {
                    fail_limit -= 1;
                }
                let tries = try_limit;
                try_limit -= 1;
                if !(fail_limit > 0
                    && tries > 0
                    && unsafe { super::population(state) } < population)
                {
                    break;
                }
            }
        }
    }
}

/// `LoadTownData`.
/// # Safety
/// Live services and a native frame for this synchronous call; no exception
/// leaves a service.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_load_town_data(
    services: *const ImportServices,
    frame: *mut Frame,
    rotation: u8,
) {
    unsafe { &*services }.load_town_data(frame, HeightmapRotation::from_underlying(rotation));
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDTownDataFeature" ["genworld"] => Feature { population, x, y, city, };
    "OpenTTDTownDataServices" ["genworld"] => ImportServices { expand, feature, found, founding, load, name, place_sign, shared, };
}

// AArch64 converts a negative float to 0, as the original does there.
#[cfg(all(test, not(target_arch = "aarch64")))]
mod tests {
    use super::ImportServices;
    use crate::heightmap::HeightmapRotation;
    use crate::map_func::fixture::TestMap;
    use crate::test_tables::{unreachable1, unreachable2, unreachable3, unreachable7};

    /// `LoadTownData`'s target tile for the same proportion on both axes of maps 64, 128 and
    /// 4096 tiles wide and 64 tiles high: the smallest counter-clockwise proportions whose
    /// rotated coordinate still rounds to 1, the next ones, and proportions up to 0.99, as the
    /// original's float products and x86's conversion of a negative float give them.
    #[test]
    fn a_town_s_tile_keeps_the_native_float_conversions() {
        const TARGETS: [(u32, u32, u32, u32); 24] = [
            (6, 0x3002_0820, 0, 1),
            (6, 0x3002_0821, 0, 1),
            (6, 0x3002_0822, 0, 0),
            (6, 0x38d1_b717, 0, 0),
            (6, 0x3c23_d70a, 0, 0),
            (6, 0x3e99_999a, 1170, 1135),
            (6, 0x3f00_0000, 2015, 1954),
            (6, 0x3f7d_70a4, 4030, 3907),
            (7, 0x2f81_0203, 0, 1),
            (7, 0x2f81_0204, 0, 1),
            (7, 0x2f81_0205, 0, 0),
            (7, 0x38d1_b717, 0, 0),
            (7, 0x3c23_d70a, 1, 0),
            (7, 0x3e99_999a, 2342, 2267),
            (7, 0x3f00_0000, 4031, 3906),
            (7, 0x3f7d_70a4, 8061, 7812),
            (12, 0x2d00_0800, 0, 1),
            (12, 0x2d00_0801, 0, 1),
            (12, 0x2d00_0802, 0, 0),
            (12, 0x38d1_b717, 0, 0),
            (12, 0x3c23_d70a, 40, 4_294_967_257),
            (12, 0x3e99_999a, 74956, 72501),
            (12, 0x3f00_0000, 129_023, 124_930),
            (12, 0x3f7d_70a4, 258_006, 249_899),
        ];
        for (log_x, bits, clockwise, counter_clockwise) in TARGETS {
            let map = TestMap::new(log_x, 6);
            let import = ImportServices {
                expand: unreachable3,
                feature: unreachable3,
                found: unreachable7,
                founding: std::ptr::null(),
                load: unreachable1,
                name: unreachable1,
                place_sign: unreachable2,
                shared: map.shared(),
            };
            let proportion = f32::from_bits(bits);
            for (rotation, tile) in [
                (HeightmapRotation::HM_CLOCKWISE, clockwise),
                (HeightmapRotation::HM_COUNTER_CLOCKWISE, counter_clockwise),
            ] {
                let target = import.target(rotation, proportion, proportion);
                assert_eq!(target.base(), tile, "{log_x} {bits:#x} {rotation:?}");
            }
        }
    }
}
