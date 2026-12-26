/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `ConDumpInfo` of `console_cmds.cpp`: the road, rail and cargo types with the `NewGRF`s that
//! define them.

use super::help;
use crate::byte_strings::native_str_equals_ignore_case;
use crate::cargotype::CargoClass;
use crate::console_func::iconsole_print;
use crate::console_type::CC_DEFAULT;
use crate::debug::Bytes;
use crate::newgrf::GRFFile;
use crate::newgrf_profiling::grf_file;
use crate::rail::{RailTypeFlag, RailTypeSpriteGroup, get_rail_type_info};
use crate::rail_type::RailType;
use crate::road::availability::road_type_is_tram;
use crate::road::{RoadTypeFlag, RoadTypeSpriteGroup, get_road_type_info};
use crate::road_type::RoadType;
use crate::strings_type::StringID;
use std::collections::BTreeMap;

/// `FormatLabel`: format a label as a string. If all elements are visible ASCII (excluding space)
/// then the label will be formatted as a string of 4 characters, otherwise it will be output as an
/// 8-digit hexadecimal value.
fn format_label(label: u32) -> String {
    let bytes = label.to_be_bytes();
    if bytes.iter().all(u8::is_ascii_graphic) {
        return bytes.map(char::from).iter().collect();
    }

    format!("{label:08X}")
}

/// The files that define the types, by their IDs, whose bytes are not swapped for the order.
#[derive(Default)]
struct Grfs(BTreeMap<u32, *const GRFFile>);

impl Grfs {
    /// Add the file of a type, if it has one. Returns its ID, or 0, as it is printed.
    fn add(&mut self, grf: *const GRFFile) -> u32 {
        if grf.is_null() {
            return 0;
        }
        let grfid = grf_file(grf).grfid();
        self.0.entry(grfid).or_insert(grf);
        grfid.swap_bytes()
    }

    /// Print the ID and the name of each file.
    fn print(&self) {
        for (grfid, &grf) in &self.0 {
            iconsole_print!(
                CC_DEFAULT,
                "  GRF: {:08X} = {}",
                grfid.swap_bytes(),
                Bytes(grf_file(grf).filename())
            );
        }
    }
}

/// The letter of each flag that is set, and `-` for each that is not.
fn letters<const N: usize>(flags: [(bool, char); N]) -> String {
    let letter = |(set, letter)| if set { letter } else { '-' };
    flags.into_iter().map(letter).collect()
}

/// `GetStringPtr(string)`, whose text the next print uses up.
#[expect(unsafe_code, reason = "a view of the loaded texts")]
fn string_ptr(string: StringID) -> &'static [u8] {
    // SAFETY: Each caller prints the text at once, which replaces no pack and no text.
    unsafe { crate::strings::get_string_ptr(string) }
}

/// Print `lines`, each a text of its own.
fn print(lines: &[&str]) {
    for line in lines {
        iconsole_print(CC_DEFAULT, line.as_bytes());
    }
}

/// `ConDumpRoadTypes`.
#[expect(unsafe_code, reason = "a load of the live road type's name")]
fn con_dump_road_types() {
    print(&[
        "  Flags:",
        "    c = catenary",
        "    l = no level crossings",
        "    X = no houses",
        "    h = hidden",
        "    T = buildable by towns",
    ]);

    let mut grfs = Grfs::default();
    for rt in RoadType::range(RoadType::ROADTYPE_BEGIN, RoadType::ROADTYPE_END) {
        let rti = get_road_type_info(rt);
        if rti.label().base() == 0 {
            continue;
        }
        let grfid = grfs.add(rti.grffile(RoadTypeSpriteGroup::ROTSG_GROUND.to_underlying()));
        let flags = rti.flags();
        iconsole_print!(
            CC_DEFAULT,
            "  {:02} {} {}, Flags: {}, GRF: {:08X}, {}",
            rt.to_underlying(),
            if road_type_is_tram(rt) {
                "Tram"
            } else {
                "Road"
            },
            format_label(rti.label().base()),
            letters([
                (flags.test(RoadTypeFlag::Catenary), 'c'),
                (flags.test(RoadTypeFlag::NoLevelCrossing), 'l'),
                (flags.test(RoadTypeFlag::NoHouses), 'X'),
                (flags.test(RoadTypeFlag::Hidden), 'h'),
                (flags.test(RoadTypeFlag::TownBuild), 'T'),
            ]),
            grfid,
            // SAFETY: `strings_name` is a place in the live element.
            Bytes(string_ptr(unsafe { rti.strings_name().read() }))
        );
    }
    grfs.print();
}

/// `ConDumpRailTypes`.
#[expect(unsafe_code, reason = "a load of the live rail type's name")]
fn con_dump_rail_types() {
    print(&[
        "  Flags:",
        "    c = catenary",
        "    l = no level crossings",
        "    h = hidden",
        "    s = no sprite combine",
        "    a = always allow 90 degree turns",
        "    d = always disallow 90 degree turns",
    ]);

    let mut grfs = Grfs::default();
    for rt in RailType::range(RailType::RAILTYPE_BEGIN, RailType::RAILTYPE_END) {
        let rti = get_rail_type_info(rt);
        if rti.label().base() == 0 {
            continue;
        }
        let grfid = grfs.add(rti.grffile(RailTypeSpriteGroup::RTSG_GROUND.to_underlying()));
        let flags = rti.flags();
        iconsole_print!(
            CC_DEFAULT,
            "  {:02} {}, Flags: {}, GRF: {:08X}, {}",
            rt.to_underlying(),
            format_label(rti.label().base()),
            letters([
                (flags.test(RailTypeFlag::Catenary), 'c'),
                (flags.test(RailTypeFlag::NoLevelCrossing), 'l'),
                (flags.test(RailTypeFlag::Hidden), 'h'),
                (flags.test(RailTypeFlag::NoSpriteCombine), 's'),
                (flags.test(RailTypeFlag::Allow90Deg), 'a'),
                (flags.test(RailTypeFlag::Disallow90Deg), 'd'),
            ]),
            grfid,
            // SAFETY: `strings_name` is a place in the live element.
            Bytes(string_ptr(unsafe { rti.strings_name().read() }))
        );
    }
    grfs.print();
}

/// `ConDumpCargoTypes`.
fn con_dump_cargo_types() {
    print(&[
        "  Cargo classes:",
        "    p = passenger",
        "    m = mail",
        "    x = express",
        "    a = armoured",
        "    b = bulk",
        "    g = piece goods",
        "    l = liquid",
        "    r = refrigerated",
        "    h = hazardous",
        "    c = covered/sheltered",
        "    o = oversized",
        "    d = powderized",
        "    n = not pourable",
        "    e = potable",
        "    i = non-potable",
        "    S = special",
    ]);

    let mut grfs = Grfs::default();
    for spec in crate::cargotype::iterate() {
        let grfid = grfs.add(spec.grffile());
        let classes = spec.classes();
        iconsole_print!(
            CC_DEFAULT,
            "  {:02} Bit: {:2}, Label: {}, Callback mask: 0x{:02X}, Cargo class: {}, GRF: {:08X}, {}",
            spec.index().base(),
            spec.bitnum(),
            format_label(spec.label().base()),
            spec.callback_mask().base(),
            letters([
                (classes.test(CargoClass::Passengers), 'p'),
                (classes.test(CargoClass::Mail), 'm'),
                (classes.test(CargoClass::Express), 'x'),
                (classes.test(CargoClass::Armoured), 'a'),
                (classes.test(CargoClass::Bulk), 'b'),
                (classes.test(CargoClass::PieceGoods), 'g'),
                (classes.test(CargoClass::Liquid), 'l'),
                (classes.test(CargoClass::Refrigerated), 'r'),
                (classes.test(CargoClass::Hazardous), 'h'),
                (classes.test(CargoClass::Covered), 'c'),
                (classes.test(CargoClass::Oversized), 'o'),
                (classes.test(CargoClass::Powderized), 'd'),
                (classes.test(CargoClass::NotPourable), 'n'),
                (classes.test(CargoClass::Potable), 'e'),
                (classes.test(CargoClass::NonPotable), 'i'),
                (classes.test(CargoClass::Special), 'S'),
            ]),
            grfid,
            Bytes(string_ptr(spec.name()))
        );
    }
    grfs.print();
}

/// `ConDumpInfo`.
pub(super) fn con_dump_info(argv: &[&[u8]]) -> bool {
    let &[_, name] = argv else {
        return help(&[
            "Dump debugging information.",
            "Usage: 'dump_info roadtypes|railtypes|cargotypes'.",
            "  Show information about road/tram types, rail types or cargo types.",
        ]);
    };

    if native_str_equals_ignore_case(name, b"roadtypes") {
        con_dump_road_types();
        return true;
    }

    if native_str_equals_ignore_case(name, b"railtypes") {
        con_dump_rail_types();
        return true;
    }

    if native_str_equals_ignore_case(name, b"cargotypes") {
        con_dump_cargo_types();
        return true;
    }

    false
}
