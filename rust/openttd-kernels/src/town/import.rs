/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `LoadTownData` (`genworld.cpp`): ordered validation and partial import of a JSON file of towns,
//! coordinates, founding attempts, failure signs and bounded expansion. Each town is checked when
//! the import reaches it, so a malformed later one leaves the earlier towns founded and
//! unexpanded.
#![deny(unsafe_code)]

use super::commands::{CmdExpandTown, ExpandTownContext};
use super::founding::{
    CmdFoundTown, FoundTownContext, FoundingServices, Frame, TownSize, cmd_found_town,
};
use super::{TOWN_POOL, Town};
use crate::command::internal_post;
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::company_type::CompanyID;
use crate::error::{WarningLevel, show_error_message};
use crate::fileio_func::fio_fopen_file;
use crate::fileio_type::Subdirectory;
use crate::heightmap::HeightmapRotation;
use crate::json::{self, Value};
use crate::services::{ByteSpan, CommandServices, Services};
use crate::settings_type::settings_game;
use crate::signs_cmd::CmdPlaceSign;
use crate::strings_func::get_encoded_string;
use crate::strings_type::{EncodedString, StringID, StringParameterData};
use crate::table::strings::{
    STR_TOWN_DATA_ERROR_BAD_COORDINATE, STR_TOWN_DATA_ERROR_FAILED_TO_FOUND_TOWN,
    STR_TOWN_DATA_ERROR_JSON_FORMATTED_INCORRECTLY, STR_TOWN_DATA_ERROR_LOAD_FAILED,
    STR_TOWN_DATA_ERROR_TOWN_FORMATTED_INCORRECTLY,
};
use crate::tile_type::TileIndex;
use crate::town_type::{TownExpandMode, TownID};

/// One town of the file, after every type check.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Feature<'a> {
    /// The name of the town.
    name: &'a [u8],
    /// The target population of the town when created in `OpenTTD`.
    population: u32,
    /// Should it be created as a city in `OpenTTD`?
    is_city: bool,
    /// The X coordinate of the town, as a proportion 0..1 of the maximum X coordinate.
    x_proportion: f32,
    /// The Y coordinate of the town, as a proportion 0..1 of the maximum Y coordinate.
    y_proportion: f32,
}

/// Why a feature is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Malformed<'a> {
    /// It is no object, or its name is missing or no string.
    Name,
    /// Another field of the town of this name is missing or has another type.
    Field(&'a [u8]),
}

/// `get_to(uint32_t)` of a number: `static_cast<uint32_t>` of the type it is held as.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the original's static_cast<uint32_t>"
)]
fn get_u32(number: &Value) -> Option<u32> {
    match *number {
        Value::NumberInteger(value) => Some(value as u32),
        Value::NumberUnsigned(value) => Some(value as u32),
        // x86-64 compilers truncate to a signed 64-bit integer and keep its low 32 bits. The
        // integer of a number outside its range has the sign bit alone.
        Value::NumberFloat(value) if value.abs() < 9_223_372_036_854_775_808.0 => {
            Some(value as i64 as u32)
        }
        Value::NumberFloat(_) => Some(0),
        _ => None,
    }
}

/// `get_to(float)` of a number: one rounding of the value held.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    reason = "the original's static_cast<float>"
)]
fn get_f32(number: &Value) -> Option<f32> {
    match *number {
        Value::NumberInteger(value) => Some(value as f32),
        Value::NumberUnsigned(value) => Some(value as f32),
        Value::NumberFloat(value) => Some(value as f32),
        _ => None,
    }
}

impl<'a> Feature<'a> {
    /// The checks of `LoadTownData` that all fields exist and are of the correct type, and
    /// their conversions.
    fn read(feature: &'a Value) -> Result<Self, Malformed<'a>> {
        // Ensure JSON is formatted properly.
        let Value::Object(members) = feature else {
            return Err(Malformed::Name);
        };
        let member = |key: &str| members.get(key.as_bytes()).map(|member| &**member);

        // Check to ensure all fields exist and are of the correct type.
        // If the town name is formatted wrong, all we can do is give a general warning.
        let Some(Value::String(name)) = member("name") else {
            return Err(Malformed::Name);
        };

        // If other fields are formatted wrong, we can actually inform the player which town is the problem.
        let malformed = Malformed::Field(name);
        let Some(&Value::Boolean(is_city)) = member("city") else {
            return Err(malformed);
        };
        let number = |key: &str| member(key).ok_or(malformed);
        Ok(Self {
            // Set town properties.
            name,
            population: number("population").and_then(|n| get_u32(n).ok_or(malformed))?,
            is_city,
            // Set town coordinates.
            x_proportion: number("x").and_then(|n| get_f32(n).ok_or(malformed))?,
            y_proportion: number("y").and_then(|n| get_f32(n).ok_or(malformed))?,
        })
    }
}

/// Read and parse the town data file: its array of towns, or `None` for a file that cannot be
/// read whole or is no JSON array.
fn read_town_data(filename: &[u8]) -> Option<Value> {
    // Load the JSON file as a string initially. We'll parse it soon.
    let mut filesize = 0;
    let heightmap_dir = Subdirectory::HEIGHTMAP_DIR;
    let mut f = fio_fopen_file(filename, b"rb", heightmap_dir, Some(&mut filesize))?;
    let text = f.read_text(filesize)?;
    drop(f);

    // Now parse the JSON.
    let town_data = json::parse(&text)?;

    // Check for JSON formatting errors with the array of towns.
    matches!(town_data, Value::Array(_)).then_some(town_data)
}

/// `ShowErrorMessage(GetEncodedString(STR_TOWN_DATA_ERROR_LOAD_FAILED), detail, WL_ERROR)`.
fn load_error(detail: &EncodedString) {
    show_error_message(
        &get_encoded_string(STR_TOWN_DATA_ERROR_LOAD_FAILED, &[]),
        detail,
        WarningLevel::WL_ERROR,
        0,
        0,
        &EncodedString::default(),
        CompanyID::Invalid,
    );
}

/// The general warning about the file's format.
fn format_error() {
    load_error(&get_encoded_string(
        STR_TOWN_DATA_ERROR_JSON_FORMATTED_INCORRECTLY,
        &[],
    ));
}

/// The error `detail` about the town `name`.
fn named_error(detail: StringID, name: &[u8]) {
    load_error(&get_encoded_string(
        detail,
        &[StringParameterData::String(name)],
    ));
}

/// One `LoadTownData`.
struct Import<'a> {
    /// The tables and native frames of `CmdFoundTown`.
    founding: FoundTownContext,
    /// The command table.
    command: &'a CommandServices,
    /// The table of the sign commands.
    signs: &'a crate::signs_cmd::Services,
    /// The shared table.
    shared: &'a Services,
}

impl Import<'_> {
    /// `LoadTownData`: find the target tile with the original float products and unsigned conversions.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "the original's float products and its conversions to uint"
    )]
    fn target(
        shared: &Services,
        rotation: HeightmapRotation,
        x_proportion: f32,
        y_proportion: f32,
    ) -> TileIndex {
        let map = shared.map();
        let max_x = map.max_x() as f32;
        let max_y =
            crate::map_func::Map::max_y(crate::map_func::World::new(shared).size_y()) as f32;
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
                crate::services_assert::not_reached_through(shared.not_reached);
                TileIndex::from_base(0)
            }
        }
    }

    /// `LoadTownData`'s founding loop over `SpiralTileSequence(target_tile, 16, 0, 0)`.
    fn found(&self, target_tile: TileIndex, feature: &Feature<'_>) -> TownID {
        let s = self.shared;
        let layout = settings_game().economy.town_layout.get();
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
            town_id = self.found_town(CmdFoundTown {
                tile,
                size: TownSize::TSZ_SMALL,
                city: feature.is_city,
                layout,
                random_location: false,
                townnameparts: 0,
                text: ByteSpan::of(feature.name),
            });
            // Check if the command succeeded.
            if town_id != TownID::Invalid {
                break;
            }
            spiral = spiral.advance(map.size_x(), size_y);
        }
        town_id
    }

    /// `std::get<TownID>(Command<CMD_FOUND_TOWN>::Do(DoCommandFlag::Execute, ...))`. A tile that
    /// `Do` rejects gives the default ID, 0, which is not `TownID::Invalid`.
    #[expect(
        unsafe_code,
        reason = "the process-lifetime tables and the call-local result"
    )]
    fn found_town(&self, cmd: CmdFoundTown) -> TownID {
        // SAFETY: The tables and the native frames are live for the import; `with_cost`
        // constructs and destroys the native result around the synchronous command.
        unsafe {
            crate::command::with_cost(self.command.cost, |out| {
                crate::command::command_do(
                    self.command,
                    out,
                    cmd.tile,
                    DoCommandFlags::from_element(DoCommandFlag::Execute),
                    |flags| cmd_found_town(self.founding, out.0, flags, cmd),
                )
            })
        }
    }

    /// `Command<CMD_EXPAND_TOWN>::Post(town_id, grow_amount, modes)`.
    #[expect(unsafe_code, reason = "the process-lifetime table's getter")]
    fn expand_town(&self, cmd: CmdExpandTown) {
        // SAFETY: The founding table is live for the process.
        let s = unsafe { ((*self.founding.s).commands)() };
        let context = ExpandTownContext {
            s,
            road: self.founding.road,
        };
        internal_post((self.shared.command_post)(), &context, cmd);
    }

    /// `LoadTownData`: found the towns of the file `filename`, then expand them to their target
    /// populations.
    #[expect(unsafe_code, reason = "reads the founded town's live record")]
    fn load_town_data(&self, filename: &[u8], rotation: HeightmapRotation) {
        let Some(town_data) = read_town_data(filename) else {
            format_error();
            return;
        };
        let mut towns: Vec<(TownID, *mut Town, u32)> = Vec::new();
        let mut failed_towns: u32 = 0;
        // Iterate through towns and attempt to found them.
        for feature in town_data.iter() {
            let feature = match Feature::read(feature) {
                Ok(feature) => feature,
                Err(Malformed::Field(name)) => {
                    named_error(STR_TOWN_DATA_ERROR_TOWN_FORMATTED_INCORRECTLY, name);
                    return;
                }
                Err(Malformed::Name) => {
                    format_error();
                    return;
                }
            };
            let (x, y) = (feature.x_proportion, feature.y_proportion);
            // Check for improper coordinates and warn the player.
            if x <= 0.0 || y <= 0.0 || x >= 1.0 || y >= 1.0 {
                named_error(STR_TOWN_DATA_ERROR_BAD_COORDINATE, feature.name);
                return;
            }
            // Find the target tile for the town.
            let target_tile = Self::target(self.shared, rotation, x, y);
            let town_id = self.found(target_tile, &feature);
            if town_id == TownID::Invalid {
                // If we still fail to found the town, we'll create a sign at the intended location and tell the player how many towns we failed to create in an error message.
                // This allows the player to diagnose a heightmap misalignment, if towns end up in the sea, or place towns manually, if in rough terrain.
                let sign = CmdPlaceSign {
                    tile: target_tile,
                    text: feature.name,
                };
                internal_post((self.shared.command_post)(), self.signs, sign);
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
                self.expand_town(CmdExpandTown {
                    town_id,
                    grow_amount: HOUSES_TO_GROW,
                    modes: TownExpandMode::Buildings | TownExpandMode::Roads,
                });
                // SAFETY: As above.
                if unsafe { super::num_houses(state) } <= before {
                    fail_limit -= 1;
                }
                let tries = try_limit;
                try_limit -= 1;
                // SAFETY: As above.
                let grown = || unsafe { super::population(state) } >= population;
                if fail_limit <= 0 || tries <= 0 || grown() {
                    break;
                }
            }
        }
    }
}

/// `LoadTownData`: load town data from the file `filename`, place towns at the appropriate
/// locations, and expand them to their target populations.
///
/// # Safety
/// `founding` and `signs` are the process-lifetime tables. `road`, `frame` and the bytes of
/// `filename` are live for the call.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export over native tables and frames")]
pub unsafe extern "C" fn openttd_rust_load_town_data(
    founding: *const FoundingServices,
    signs: &crate::signs_cmd::Services,
    road: *const crate::road_cmd::CommandContext,
    frame: *mut Frame,
    filename: ByteSpan,
    rotation: u8,
) {
    // SAFETY: This function's contract, and the founding table's: its tables live as long.
    let (command, shared, filename) = unsafe {
        (
            &*(*founding).command,
            &*(*founding).shared,
            filename.bytes(),
        )
    };
    let import = Import {
        founding: FoundTownContext {
            s: founding,
            road,
            frame,
        },
        command,
        signs,
        shared,
    };
    import.load_town_data(filename, HeightmapRotation::from_underlying(rotation));
}

// AArch64 converts a negative float to 0, as the original does there.
#[cfg(all(test, not(target_arch = "aarch64")))]
mod tests {
    use super::{Feature, Import, Malformed};
    use crate::heightmap::HeightmapRotation;
    use crate::json::parse;
    use crate::map_func::fixture::TestMap;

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
            let proportion = f32::from_bits(bits);
            for (rotation, tile) in [
                (HeightmapRotation::HM_CLOCKWISE, clockwise),
                (HeightmapRotation::HM_COUNTER_CLOCKWISE, counter_clockwise),
            ] {
                let target = Import::target(map.shared(), rotation, proportion, proportion);
                assert_eq!(target.base(), tile, "{log_x} {bits:#x} {rotation:?}");
            }
        }
    }

    /// What the library of the original converts a population and a coordinate to on x86-64.
    #[test]
    fn numbers_convert_as_the_library_converts_them() {
        for (population, expected) in [
            ("-1", 4_294_967_295),
            ("4294967296", 0),
            ("18446744073709551615", 4_294_967_295),
            ("1.9", 1),
            ("-0.5", 0),
            ("-1.5", 4_294_967_295),
            ("4294967297.5", 1),
            ("9223372036854774784.0", 4_294_966_272),
            ("9223372036854775808.0", 0),
            ("-9223372036854775808.0", 0),
            ("1e19", 0),
            ("-1e30", 0),
        ] {
            let text = format!(
                r#"{{"name": "A", "population": {population}, "city": true, "x": 1, "y": 0.1}}"#
            );
            let value = parse(text.as_bytes()).expect("valid");
            let feature = Feature::read(&value).expect("every field");
            assert_eq!(feature.population, expected, "{population}");
            assert!(feature.is_city);
        }
        for (x, expected) in [
            ("1", 1.0_f32),
            ("-1", -1.0),
            ("16777217", 16_777_216.0),
            ("0.1", 0.1),
            ("0.99999999", 1.0),
            ("1e-46", 0.0),
            ("18446744073709551615", 18_446_744_073_709_551_616.0),
        ] {
            let text =
                format!(r#"{{"name": "", "population": 0, "city": false, "x": 0.5, "y": {x}}}"#);
            let value = parse(text.as_bytes()).expect("valid");
            let feature = Feature::read(&value).expect("every field");
            let coordinates = [feature.x_proportion, feature.y_proportion].map(f32::to_bits);
            assert_eq!(coordinates, [0.5_f32, expected].map(f32::to_bits), "{x}");
        }
    }

    /// A feature without a readable name gets the general warning, any other field one that
    /// names the town.
    #[test]
    fn a_malformed_field_names_its_town() {
        let valid = r#"{"name": "A", "population": 1, "city": false, "x": 0.1, "y": 0.2}"#;
        for (from, to, expected) in [
            (valid, "[]", Malformed::Name),
            (r#""name""#, r#""Name""#, Malformed::Name),
            (r#""A""#, "null", Malformed::Name),
            ("1,", "true,", Malformed::Field(b"A")),
            (r#""population""#, r#""p""#, Malformed::Field(b"A")),
            ("false", "0", Malformed::Field(b"A")),
            ("0.1", r#""0.1""#, Malformed::Field(b"A")),
            (r#""y""#, r#""z""#, Malformed::Field(b"A")),
        ] {
            let value = parse(valid.replacen(from, to, 1).as_bytes()).expect("valid");
            assert_eq!(Feature::read(&value), Err(expected), "{from} {to}");
        }
    }
}
