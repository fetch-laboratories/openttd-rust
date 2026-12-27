/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `GetTileDesc` and `ClickTile` for the tiles that the saves of the scenarios `gui-land-info` and
//! `gui-land-info-later` do not have. Expectations are worked out from the original's bodies.

use super::{TileDesc, click_tile, get_tile_desc};
use crate::bridge::bridge_spec;
use crate::bridge_map::MakeRoadBridgeRamp;
use crate::company_type::{CompanyID, Owner};
use crate::depot_base::fixture::TestDepots;
use crate::depot_type::DepotID;
use crate::direction_type::{Axis, DiagDirection, Direction};
use crate::industry::record::fixture::TestIndustries;
use crate::industry_type::{IndustryGfx, IndustryID, IndustryType};
use crate::industrytype::{NativeSpan, NativeVec, get_industry_spec};
use crate::map_func::World;
use crate::map_func::fixture::TestMap;
use crate::map_type::TileIndexDiffC;
use crate::newgrf::GRFFile;
use crate::newgrf_airport::{AirportSpec, AirportTileSpec, HangarTileTable};
use crate::newgrf_config::GRFConfig;
use crate::object_base::fixture::TestObjects;
use crate::object_type::ObjectType;
use crate::rail_type::RailType;
use crate::road_map::{MakeRoadCrossing, MakeRoadNormal};
use crate::road_type::{RoadBits, RoadType};
use crate::services::ByteSpan;
use crate::services_assert::isolate_test;
use crate::settings_type::settings_game;
use crate::signal_type::SignalType;
use crate::station_base::Airport;
use crate::station_map::{MakeDriveThroughRoadStop, MakeRoadStop, StationGfx};
use crate::station_type::{
    RoadStopType, StationFacilities, StationFacility, StationID, StationType,
};
use crate::strings_type::StringID;
use crate::table::strings as text;
use crate::test_kit::{TestStations, leak};
use crate::tile_type::TileIndex;
use crate::timer_game_calendar::CalendarDate;
use crate::town_type::TownID;
use crate::track_type::{Track, TrackBits};
use crate::vehicle_type::{AccelerationModel, VehicleType};
use crate::water_map::{DepotPart, WaterClass};
use crate::window_openers::Openers;
use std::cell::{Cell, RefCell};

const TILE: TileIndex = TileIndex::from_base(20 * 64 + 20);
const STATION: StationID = StationID::from_base(3);
const OWN: Owner = Owner::from_base(0);
const OTHER: Owner = Owner::from_base(1);
const THIRD: Owner = Owner::from_base(2);
const ROAD: RoadType = RoadType::ROADTYPE_ROAD;
const TRAM: RoadType = RoadType::ROADTYPE_TRAM;
const NONE: RoadType = RoadType::INVALID_ROADTYPE;
const GRFID: u32 = 0x4142_4344;
/// The names that the configs of `GRFID` and `TILE_GRFID` have.
const FILE_NAME: Option<&[u8]> = Some(b"grf-41424344");
const TILE_GRFID: u32 = 0x5152_5354;
const TILE_FILE_NAME: Option<&[u8]> = Some(b"grf-51525354");
const ROADS: StringID = text::STR_LAND_AREA_INFORMATION_ROAD_OWNER;
const TRAMS: StringID = text::STR_LAND_AREA_INFORMATION_TRAM_OWNER;
/// The date of construction in the tests, and the names that they give to specs.
const DATE: CalendarDate = CalendarDate::from_base(1234);
const fn name(id: u32) -> StringID {
    StringID::from_base(id)
}
/// The label that the land information window gives the first owner.
const LABEL: StringID = text::STR_LAND_AREA_INFORMATION_OWNER;

/// A flat map of 64 by 64 clear tiles, with one station, and the tables that the bodies read.
struct Game {
    map: TestMap,
    stations: TestStations,
}
impl Game {
    fn new() -> Self {
        crate::type_registry::reset_types();
        let stations = TestStations::new();
        let map = TestMap::new(6, 6).with_shared(|s| s.station_pool = stations.slot());
        crate::services_assert::bind_test_services(map.shared(), true);
        let airports = crate::newgrf_airport::Services::with_shared(leak(*map.shared()));
        crate::newgrf_airport::exchange(leak(airports));
        bind_openers();
        Self { map, stations }
    }

    /// The description of the tile that `make` makes.
    fn describe(&self, make: impl FnOnce(&World<'_>)) -> TileDesc {
        self.map.with_world(make);
        describe()
    }

    /// The windows that a click opens on the tile that `make` makes, and its answer.
    fn click(&self, make: impl FnOnce(&World<'_>)) -> (Vec<Opened>, bool) {
        self.map.with_world(make);
        let clicked = click_tile(TILE);
        (OPENED.take(), clicked)
    }
}

/// The description of the tile, from the record as the window passes it.
fn describe() -> TileDesc {
    const NO: StringID = StringID::from_base(0);
    let mut td = TileDesc {
        str: NO,
        dparam: 0,
        owner: [OWN; 4],
        owner_type: [LABEL, NO, NO, NO],
        build_date: CalendarDate::from_base(-1),
        station_class: NO,
        station_name: NO,
        airport_class: NO,
        airport_name: NO,
        airport_tile_name: NO,
        grf: ByteSpan::EMPTY,
        railtype: NO,
        rail_speed: 0,
        roadtype: NO,
        road_speed: 0,
        tramtype: NO,
        tram_speed: 0,
        has_town_can_upgrade: 0,
        town_can_upgrade: 0,
    };
    get_tile_desc(TILE, &mut td);
    td
}

/// The owners that a description names, each with its label.
fn owners(td: &TileDesc) -> Vec<(StringID, Owner)> {
    let named = td.owner_type.into_iter().zip(td.owner);
    named
        .filter(|(label, _)| *label != text::STR_NULL)
        .collect()
}

/// The name of the file that a description names.
#[expect(unsafe_code, reason = "the live config of the description")]
fn grf(td: &TileDesc) -> Option<&[u8]> {
    // SAFETY: The test keeps the configs while it looks at a description.
    (!td.grf.data.is_null()).then(|| unsafe { td.grf.bytes() })
}

/// A file with this ID, and a config of it called `grf-<id>`.
fn add_file(grfid: u32) -> *const GRFFile {
    let name = NativeVec::from_vec(format!("grf-{grfid:x}").into_bytes());
    let mut config = GRFConfig::new(name);
    config.ident.grfid = grfid;
    crate::newgrf_config::append_to_grf_config_list(
        crate::newgrf_config::grfconfig(),
        crate::newgrf_config::new_config(config),
    );
    let mut file = GRFFile::new();
    file.grfid = grfid;
    leak(file)
}

/// A window that a click opened: its function, and the arguments.
type Opened = (&'static str, u32, Option<VehicleType>);
#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    static OPENED: RefCell<Vec<Opened>> = const { RefCell::new(Vec::new()) };
}
fn opened(window: &'static str, number: u32, r#type: Option<VehicleType>) {
    OPENED.with_borrow_mut(|opened| opened.push((window, number, r#type)));
}
#[expect(unsafe_code, reason = "binds a table that lives for the process")]
fn bind_openers() {
    extern "C" fn show_company(company: CompanyID) {
        opened("company", company.base().into(), None);
    }
    extern "C" fn show_depot_window(tile: TileIndex, r#type: VehicleType) {
        opened("depot", tile.base(), Some(r#type));
    }
    extern "C" fn show_industry_view_window(industry: IndustryID) {
        opened("industry", industry.base().into(), None);
    }
    extern "C" fn show_station_view_window(station: StationID) {
        opened("station", station.base().into(), None);
    }
    extern "C" fn show_waypoint_window(wp: StationID) {
        opened("waypoint", wp.base().into(), None);
    }
    let openers = leak(Openers {
        show_company,
        show_depot_window,
        show_industry_view_window,
        show_station_view_window,
        show_waypoint_window,
        ..Openers::TEST_TABLE
    });
    // SAFETY: The table is leaked.
    unsafe { crate::window_openers::openttd_rust_window_openers_bind(openers) };
}

/// Clear land is named by its ground, and by a text of its own under snow; grass without any
/// density is bare land. Trees have three names: for the rainforest, for a cactus, and for the rest.
#[test]
fn grounds_and_trees_have_their_names() {
    use crate::clear_map::ClearGround;
    use crate::tree_map::{TreeGround, TreeGrowthStage, TreeType};
    isolate_test!(isolate_test_record);
    let game = Game::new();
    for (ground, density, plain, snowy) in [
        (
            ClearGround::CLEAR_GRASS,
            0,
            text::STR_LAI_CLEAR_DESCRIPTION_BARE_LAND,
            Some(text::STR_LAI_CLEAR_DESCRIPTION_SNOWY_GRASS),
        ),
        (
            ClearGround::CLEAR_GRASS,
            1,
            text::STR_LAI_CLEAR_DESCRIPTION_GRASS,
            Some(text::STR_LAI_CLEAR_DESCRIPTION_SNOWY_GRASS),
        ),
        (
            ClearGround::CLEAR_ROUGH,
            0,
            text::STR_LAI_CLEAR_DESCRIPTION_ROUGH_LAND,
            Some(text::STR_LAI_CLEAR_DESCRIPTION_SNOWY_ROUGH_LAND),
        ),
        (
            ClearGround::CLEAR_ROCKS,
            0,
            text::STR_LAI_CLEAR_DESCRIPTION_ROCKS,
            Some(text::STR_LAI_CLEAR_DESCRIPTION_SNOWY_ROCKS),
        ),
        (
            ClearGround::CLEAR_FIELDS,
            3,
            text::STR_LAI_CLEAR_DESCRIPTION_FIELDS,
            None,
        ),
        (
            ClearGround::CLEAR_DESERT,
            0,
            text::STR_LAI_CLEAR_DESCRIPTION_DESERT,
            None,
        ),
    ] {
        let td = game.describe(|w| w.make_clear(TILE, ground, density));
        assert_eq!(
            (td.str, owners(&td)),
            (plain, vec![(LABEL, Owner::OWNER_NONE)])
        );
        if let Some(snowy) = snowy {
            let td = game.describe(|w| w.make_snow(TILE, density));
            assert_eq!(td.str, snowy);
        }
    }

    // The rainforest's trees are 0x14 to 0x1A, and the cactus is 0x1B.
    for tree in 0..0x29 {
        let td = game.describe(|w| {
            w.make_tree(
                TILE,
                TreeType::from_underlying(tree),
                1,
                TreeGrowthStage::Grown,
                TreeGround::TREE_GROUND_GRASS,
                0,
            );
        });
        let name = match tree {
            0x14..=0x1A => text::STR_LAI_TREE_NAME_RAINFOREST,
            0x1B => text::STR_LAI_TREE_NAME_CACTUS_PLANTS,
            _ => text::STR_LAI_TREE_NAME_TREES,
        };
        assert_eq!(
            (td.str, owners(&td)),
            (name, vec![(LABEL, Owner::OWNER_NONE)])
        );
    }
    assert_eq!(crate::services_assert::failure_count(), 0);
}

/// The text of a track with signals names the types of both tracks, whichever has which. In
/// `english.txt` the six texts for one type come first, in the order of the types, and then one for
/// each pair, sorted by the lower and then by the higher type.
#[test]
fn signals_name_both_types() {
    // The signals that are present on the upper track, and on the lower one.
    const UPPER: u32 = 0b1100;
    const LOWER: u32 = 0b0011;
    isolate_test!(isolate_test_record);
    let game = Game::new();
    let first = text::STR_LAI_RAIL_DESCRIPTION_TRACK_WITH_NORMAL_SIGNALS.base();
    let pairs: Vec<_> = (0..6_u8)
        .flat_map(|low| (low + 1..6).map(move |high| (low, high)))
        .collect();
    let expected = |a: u8, b: u8| {
        let place = pairs.iter().position(|&pair| pair == (a.min(b), a.max(b)));
        first + place.map_or(a.into(), |place| 6 + u32::try_from(place).unwrap())
    };
    for upper in 0..6 {
        for lower in 0..6 {
            for (present, string) in [
                (UPPER | LOWER, expected(upper, lower)),
                (UPPER, expected(upper, upper)),
                (LOWER, expected(lower, lower)),
            ] {
                let td = game.describe(|w| {
                    w.make_rail_normal(
                        TILE,
                        OTHER,
                        TrackBits::TRACK_BIT_HORZ,
                        RailType::RAILTYPE_RAIL,
                    );
                    w.set_has_signals(TILE, true);
                    w.set_present_signals(TILE, present);
                    let r#type = SignalType::from_underlying;
                    w.set_signal_type(TILE, Track::TRACK_UPPER, r#type(upper));
                    w.set_signal_type(TILE, Track::TRACK_LOWER, r#type(lower));
                });
                assert_eq!(td.str.base(), string, "{upper} {lower} {present:#b}");
                assert_eq!(owners(&td), [(LABEL, OTHER)]);
            }
        }
    }
    assert_eq!(crate::services_assert::failure_count(), 0);
}

/// Bridges lower the speed of their road, tram and rail, and one without a limit clears it, as its
/// 65,535 becomes 0 before it is compared. Roads and trams show half their type's speed, bridges
/// all of theirs. A rail depot has 61 at most, also where its type has no limit, but not with the
/// original's acceleration. An aqueduct has no speed.
#[test]
fn speed_limits_of_bridges_and_depots() {
    isolate_test!(isolate_test_record);
    let game = Game::new();
    let depots = TestDepots::new();
    let date = CalendarDate::from_base(4321);
    depots.add_at(7, |d| d.build_date = date);
    let rail = crate::rail::get_rail_type_info(RailType::RAILTYPE_RAIL);
    let bridge = bridge_spec(5);
    let end = DiagDirection::DIAGDIR_NE;
    // The type's limit, the bridge's, and what a rail bridge and a road bridge show.
    for (own, speed, on_rail, on_road) in [
        (200, u16::MAX, 0, 0),
        (200, 60, 60, 60),
        (200, 150, 150, 100),
        (200, 300, 200, 100),
        (0, 150, 150, 150),
        (0, u16::MAX, 0, 0),
    ] {
        rail.set_max_speed(own);
        for rt in [ROAD, TRAM] {
            crate::road::get_road_type_info(rt).set_max_speed(own);
        }
        bridge.set_speed(speed);
        let td =
            game.describe(|w| w.make_rail_bridge_ramp(TILE, OWN, 5, end, RailType::RAILTYPE_RAIL));
        assert_eq!(
            (td.rail_speed, td.road_speed, td.tram_speed),
            (on_rail, 0, 0)
        );
        assert_eq!(td.railtype, rail.name());
        for (road_rt, tram_rt) in [(ROAD, NONE), (NONE, TRAM), (ROAD, TRAM)] {
            let td = game.describe(|w| {
                w.make_road_bridge_ramp(
                    TILE,
                    MakeRoadBridgeRamp {
                        o: OWN,
                        owner_road: OWN,
                        owner_tram: OWN,
                        bridgetype: 5,
                        d: end,
                        road_rt,
                        tram_rt,
                    },
                );
            });
            let shown = |rt| if rt == NONE { 0 } else { on_road };
            assert_eq!(
                (td.rail_speed, td.road_speed, td.tram_speed),
                (0, shown(road_rt), shown(tram_rt)),
                "{own} {speed}"
            );
            assert_eq!(td.roadtype == text::STR_NULL, road_rt == NONE);
            assert_eq!(td.tramtype == text::STR_NULL, tram_rt == NONE);
        }
        // A tunnel shows its type's limit.
        let td = game.describe(|w| w.make_road_tunnel(TILE, OWN, end, ROAD, TRAM));
        assert_eq!((td.road_speed, td.tram_speed), (own / 2, own / 2));
        assert_eq!(td.str, text::STR_LAI_TUNNEL_DESCRIPTION_ROAD);
    }

    for (own, realistic) in [(0, 61), (40, 40), (61, 61), (200, 61)] {
        rail.set_max_speed(own);
        for (model, speed) in [
            (AccelerationModel::AM_ORIGINAL, own),
            (AccelerationModel::AM_REALISTIC, realistic),
        ] {
            settings_game().vehicle.train_acceleration_model.set(model);
            let td = game.describe(|w| {
                w.make_rail_depot(
                    TILE,
                    OWN,
                    DepotID::from_base(7),
                    end,
                    RailType::RAILTYPE_RAIL,
                );
            });
            assert_eq!((td.rail_speed, td.build_date), (speed, date), "{own}");
            assert_eq!(td.str, text::STR_LAI_RAIL_DESCRIPTION_TRAIN_DEPOT);
        }
    }

    let td = game.describe(|w| w.make_aqueduct_bridge_ramp(TILE, OTHER, end));
    assert_eq!(td.str, text::STR_LAI_BRIDGE_DESCRIPTION_AQUEDUCT);
    assert_eq!((td.rail_speed, td.road_speed, td.tram_speed), (0, 0, 0));
    assert_eq!(owners(&td), [(LABEL, OTHER)]);
    assert_eq!(crate::services_assert::failure_count(), 0);
}

/// A road with several owners names those of its rail, road and tram from the first place on, and a
/// road with one names that.
#[test]
fn owners_of_roads() {
    const RAIL: StringID = text::STR_LAND_AREA_INFORMATION_RAIL_OWNER;
    isolate_test!(isolate_test_record);
    let game = Game::new();

    for (road, tram, rail, expected) in [
        (Some(OWN), Some(OWN), OWN, vec![(LABEL, OWN)]),
        (Some(OWN), None, OTHER, vec![(RAIL, OTHER), (ROADS, OWN)]),
        (None, Some(OWN), OTHER, vec![(RAIL, OTHER), (TRAMS, OWN)]),
        (None, Some(OTHER), OTHER, vec![(LABEL, OTHER)]),
        (
            Some(OWN),
            Some(OTHER),
            OWN,
            vec![(RAIL, OWN), (ROADS, OWN), (TRAMS, OTHER)],
        ),
        (
            Some(OWN),
            Some(OTHER),
            THIRD,
            vec![(RAIL, THIRD), (ROADS, OWN), (TRAMS, OTHER)],
        ),
    ] {
        let td = game.describe(|w| {
            w.make_road_crossing(
                TILE,
                MakeRoadCrossing {
                    road: road.unwrap_or(Owner::OWNER_NONE),
                    tram: tram.unwrap_or(Owner::OWNER_NONE),
                    rail,
                    roaddir: Axis::AXIS_X,
                    rat: RailType::RAILTYPE_RAIL,
                    road_rt: if road.is_some() { ROAD } else { NONE },
                    tram_rt: if tram.is_some() { TRAM } else { NONE },
                    town: TownID::Invalid,
                },
            );
        });
        assert_eq!(owners(&td), expected);
        assert_eq!(
            td.str,
            text::STR_LAI_ROAD_DESCRIPTION_ROAD_RAIL_LEVEL_CROSSING
        );
    }

    // A tramway of another owner than the road below it, and one alone.
    for (road_rt, tram, string, expected) in [
        (
            ROAD,
            OTHER,
            text::STR_LAI_ROAD_DESCRIPTION_ROAD,
            vec![(ROADS, OWN), (TRAMS, OTHER)],
        ),
        (
            NONE,
            OTHER,
            text::STR_LAI_ROAD_DESCRIPTION_TRAMWAY,
            vec![(LABEL, OTHER)],
        ),
    ] {
        let td = game.describe(|w| {
            w.make_road_normal(
                TILE,
                MakeRoadNormal {
                    bits: RoadBits::ROAD_X,
                    road_rt,
                    tram_rt: TRAM,
                    town: TownID::Invalid,
                    road: OWN,
                    tram,
                },
            );
        });
        assert_eq!((td.str, owners(&td)), (string, expected));
    }
    assert_eq!(crate::services_assert::failure_count(), 0);
}

/// A bridge and a drive-through stop keep the owner of the tile first, and name those of the road
/// and the tramway after it when one of them is another. A stop at the end of a road names only
/// the owner of the tile.
#[test]
fn owners_of_bridges_and_stops() {
    isolate_test!(isolate_test_record);
    let mut game = Game::new();
    game.stations.add(STATION, |_| {});
    for (road, tram, expected) in [
        (OWN, OWN, vec![(LABEL, OWN)]),
        (OWN, OTHER, vec![(LABEL, OWN), (ROADS, OWN), (TRAMS, OTHER)]),
        (OTHER, OWN, vec![(LABEL, OWN), (ROADS, OTHER), (TRAMS, OWN)]),
    ] {
        let bridge = game.describe(|w| {
            w.make_road_bridge_ramp(
                TILE,
                MakeRoadBridgeRamp {
                    o: OWN,
                    owner_road: road,
                    owner_tram: tram,
                    bridgetype: 0,
                    d: DiagDirection::DIAGDIR_NE,
                    road_rt: ROAD,
                    tram_rt: TRAM,
                },
            );
        });
        assert_eq!(owners(&bridge), expected);
        let drive_through = game.describe(|w| {
            w.make_drive_through_road_stop(
                TILE,
                MakeDriveThroughRoadStop {
                    station: OWN,
                    road,
                    tram,
                    sid: STATION,
                    rst: StationType::Bus,
                    road_rt: ROAD,
                    tram_rt: TRAM,
                    a: Axis::AXIS_X,
                },
            );
        });
        assert_eq!(owners(&drive_through), expected);
        assert_eq!(
            drive_through.str,
            text::STR_LAI_STATION_DESCRIPTION_BUS_STATION
        );
    }

    let bay = game.describe(|w| {
        w.make_road_stop(
            TILE,
            MakeRoadStop {
                o: OWN,
                sid: STATION,
                rst: RoadStopType::Truck,
                road_rt: ROAD,
                tram_rt: NONE,
                d: DiagDirection::DIAGDIR_NE,
            },
        );
        w.set_road_owner(TILE, crate::road_type::RoadTramType::RTT_ROAD, OTHER);
    });
    assert_eq!(owners(&bay), [(LABEL, OWN)]);
    assert_eq!(
        bay.str,
        text::STR_LAI_STATION_DESCRIPTION_TRUCK_LOADING_AREA
    );
    assert_eq!(crate::services_assert::failure_count(), 0);
}

/// A custom rail station names its class, its type and the file, on a station and on a waypoint,
/// whose rail type counts too.
#[test]
#[expect(unsafe_code, reason = "changes a spec that nothing else reaches")]
fn names_of_custom_stations() {
    use crate::base_station_base::{SpecMapping, set_build_date, speclist};
    use crate::newgrf_station::{StationClass, StationClassID, StationSpec};
    isolate_test!(isolate_test_record);
    let mut game = Game::new();
    let file = add_file(GRFID);

    StationClass::reset();
    let class = StationClass::allocate(77, StationClassID::STAT_CLASS_MAX);
    StationClass::get(class).set_name(name(501));
    let mut spec = StationSpec::DEFAULT;
    spec.class_index = class;
    spec.name = name(502);
    let spec = Box::into_raw(Box::new(spec));
    game.stations.add(STATION, |st| {
        set_build_date(st, DATE);
        speclist(st).push(SpecMapping::NONE);
        speclist(st).push(SpecMapping {
            spec,
            ..SpecMapping::NONE
        });
    });
    let rail = crate::rail::get_rail_type_info(RailType::RAILTYPE_RAIL);
    rail.set_max_speed(123);
    for with_file in [false, true] {
        if with_file {
            // SAFETY: The test's own spec, which no reference borrows.
            unsafe {
                (*spec).grf_prop.grffile = file.cast();
                (*spec).grf_prop.grfid = GRFID;
            }
        }
        for waypoint in [false, true] {
            let td = game.describe(|w| {
                let (axis, rt) = (Axis::AXIS_X, RailType::RAILTYPE_RAIL);
                if waypoint {
                    w.make_rail_waypoint(TILE, OTHER, STATION, axis, 0, rt);
                } else {
                    w.make_rail_station(TILE, OTHER, STATION, axis, 0, rt);
                }
                w.set_custom_station_spec_index(TILE, 1);
            });
            assert_eq!((td.station_class, td.station_name), (name(501), name(502)));
            assert_eq!((td.railtype, td.rail_speed), (rail.name(), 123));
            assert_eq!((td.build_date, owners(&td)), (DATE, vec![(LABEL, OTHER)]));
            assert_eq!(grf(&td), FILE_NAME.filter(|_| with_file));
            assert_eq!(
                td.str,
                if waypoint {
                    text::STR_LAI_STATION_DESCRIPTION_WAYPOINT
                } else {
                    text::STR_LAI_STATION_DESCRIPTION_RAILROAD_STATION
                }
            );
        }
    }
    assert_eq!(crate::services_assert::failure_count(), 0);
}

/// An airport names its class, itself and its tile, and its file wins over the file of the tile.
#[test]
#[expect(unsafe_code, reason = "changes specs that nothing else reaches")]
fn names_of_airports() {
    use crate::newgrf_airport::AirportClass;
    isolate_test!(isolate_test_record);
    let mut game = Game::new();
    let (file, tile_file) = (add_file(GRFID), add_file(TILE_GRFID));
    let _airports = crate::newgrf_airport::fixture::Specs::install();
    game.stations.add(STATION, |st| {
        Airport::set_area(st, crate::tilearea::TileArea::new(TILE, 1, 1));
        Airport::set_type(st, 4);
        Airport::set_rotation(st, Direction::DIR_N);
    });

    AirportClass::reset();
    let r#as = AirportSpec::get(4);
    let ats = AirportTileSpec::get(StationGfx::from_base(11));
    // SAFETY: The test's own spec, which no reference borrows.
    unsafe {
        (*r#as).name = name(601);
        (*ats).name = name(602);
        (*ats).grf_prop.override_id = crate::airport::INVALID_AIRPORTTILE;
        AirportClass::get((*r#as).class_index).set_name(name(603));
    }
    for (airport, tile, expected) in [
        (false, false, None),
        (false, true, TILE_FILE_NAME),
        (true, true, FILE_NAME),
    ] {
        let handle = |of: *const GRFFile, given: bool| {
            // SAFETY: The leaked file.
            given.then(|| unsafe { crate::newgrf::GRFFileRef::of(game.map.shared(), of) })
        };
        // SAFETY: The test's own spec, which no reference borrows.
        unsafe {
            (*r#as).grf_prop.props.set_grf_file(handle(file, airport));
            (*ats).grf_prop.props.set_grf_file(handle(tile_file, tile));
        }
        let td = game.describe(|w| w.make_airport(TILE, OWN, STATION, 11, WaterClass::Invalid));
        assert_eq!(
            (td.airport_name, td.airport_tile_name, td.airport_class),
            (name(601), name(602), name(603))
        );
        assert_eq!(grf(&td), expected);
        assert_eq!(td.str, text::STR_LAI_STATION_DESCRIPTION_AIRPORT);
    }
    assert_eq!(crate::services_assert::failure_count(), 0);
}

/// An industry and an object name their file, and an oil rig that of its industry, whose owner it
/// takes.
#[test]
#[expect(unsafe_code, reason = "changes specs that nothing else reaches")]
fn names_of_files_of_industries_and_objects() {
    use crate::base_station_base::{set_build_date, set_industry};
    isolate_test!(isolate_test_record);
    let mut game = Game::new();
    let file = add_file(GRFID);
    let industries = TestIndustries::new();
    let industry = industries.add_at(9, |i| {
        i.r#type = IndustryType::from_base(5);
        i.owner = THIRD;
    });
    game.stations.add(STATION, |st| {
        set_build_date(st, DATE);
        set_industry(st, industry);
    });

    // SAFETY: The leaked file.
    let file = unsafe { crate::newgrf::GRFFileRef::of(game.map.shared(), file) };
    let is = get_industry_spec(IndustryType::from_base(5));
    // SAFETY: The test's own spec, which no reference borrows.
    unsafe {
        (*is).name = 701;
        (*is).grf_prop.props.set_grf_file(Some(file));
    }
    let td = game.describe(|w| w.make_oilrig(TILE, STATION, WaterClass::Sea));
    assert_eq!((td.str, owners(&td)), (name(701), vec![(LABEL, THIRD)]));
    assert_eq!((td.build_date, grf(&td)), (DATE, FILE_NAME));
    for completed in [true, false] {
        let td = game.describe(|w| {
            let gfx = IndustryGfx::from_base(0);
            w.make_industry(TILE, IndustryID::from_base(9), gfx, 0, WaterClass::Invalid);
            if completed {
                w.set_industry_completed(TILE);
            }
        });
        let expected = if completed {
            (name(701), 0)
        } else {
            let building = text::STR_LAI_TOWN_INDUSTRY_DESCRIPTION_UNDER_CONSTRUCTION;
            (building, 701)
        };
        assert_eq!((td.str, td.dparam), expected);
        assert_eq!((owners(&td), grf(&td)), (vec![(LABEL, THIRD)], FILE_NAME));
    }

    crate::newgrf_object::reset_objects();
    let objects = TestObjects::new();
    let o = objects.add(|o| {
        o.r#type = ObjectType::OBJECT_LIGHTHOUSE;
        o.build_date = DATE;
    });
    let spec = crate::newgrf_object::ObjectSpec::get(ObjectType::OBJECT_LIGHTHOUSE).cast_mut();
    for given in [None, Some(file)] {
        // SAFETY: The test's own spec, which no reference borrows.
        unsafe { (*spec).grf_prop.set_grf_file(given) };
        let td = game.describe(|w| w.make_object(TILE, OTHER, o.index(), WaterClass::Invalid, 0));
        assert_eq!(td.str, text::STR_LAI_OBJECT_DESCRIPTION_LIGHTHOUSE);
        assert_eq!((td.build_date, owners(&td)), (DATE, vec![(LABEL, OTHER)]));
        assert_eq!(grf(&td), FILE_NAME.filter(|_| given.is_some()));
    }
    assert_eq!(crate::services_assert::failure_count(), 0);
}

/// A click opens the window of a depot of trains, road vehicles and ships, of an industry and of
/// the company of a headquarters. Rail, road, water and objects without one of these, and the
/// other types, do nothing.
#[test]
fn clicks_open_depots_industries_and_companies() {
    isolate_test!(isolate_test_record);
    let game = Game::new();
    let depot = |tile: TileIndex, r#type| (vec![("depot", tile.base(), Some(r#type))], true);
    let nothing = (vec![], false);
    let (rail, id) = (RailType::RAILTYPE_RAIL, DepotID::from_base(0));
    let end = DiagDirection::DIAGDIR_NE;

    assert_eq!(game.click(|_| {}), nothing);
    let click = game.click(|w| w.make_rail_normal(TILE, OWN, TrackBits::TRACK_BIT_X, rail));
    assert_eq!(click, nothing);
    let click = game.click(|w| w.make_rail_depot(TILE, OWN, id, end, rail));
    assert_eq!(click, depot(TILE, VehicleType::VEH_TRAIN));
    let click = game.click(|w| {
        w.make_road_normal(
            TILE,
            MakeRoadNormal {
                bits: RoadBits::ROAD_X,
                road_rt: ROAD,
                tram_rt: NONE,
                town: TownID::Invalid,
                road: OWN,
                tram: OWN,
            },
        );
    });
    assert_eq!(click, nothing);
    let click = game.click(|w| w.make_road_depot(TILE, OWN, id, end, ROAD));
    assert_eq!(click, depot(TILE, VehicleType::VEH_ROAD));
    let click = game.click(|w| w.make_rail_tunnel(TILE, OWN, end, rail));
    assert_eq!(click, nothing);
    assert_eq!(game.click(|w| w.make_river(TILE, 0)), nothing);
    // The southern part of a ship depot opens the northern one.
    let click = game.click(|w| {
        w.make_ship_depot(
            TILE,
            OWN,
            id,
            DepotPart::South,
            Axis::AXIS_X,
            WaterClass::Sea,
        );
    });
    let north = TileIndex::from_base(TILE.base() - 1);
    assert_eq!(click, depot(north, VehicleType::VEH_SHIP));
    let click = game.click(|w| {
        let (index, gfx) = (IndustryID::from_base(9), IndustryGfx::from_base(0));
        w.make_industry(TILE, index, gfx, 0, WaterClass::Invalid);
    });
    assert_eq!(click, (vec![("industry", 9, None)], true));

    crate::newgrf_object::reset_objects();
    let objects = TestObjects::new();
    for (r#type, expected) in [
        (ObjectType::OBJECT_LIGHTHOUSE, nothing.clone()),
        (ObjectType::OBJECT_HQ, (vec![("company", 2, None)], true)),
    ] {
        let o = objects.add(|o| o.r#type = r#type).index();
        let click = game.click(|w| w.make_object(TILE, THIRD, o, WaterClass::Invalid, 0));
        assert_eq!(click, expected);
    }

    assert_eq!(crate::services_assert::failure_count(), 0);
}

/// A click on a hangar opens the first tile of the hangar's number, and one on another tile of an
/// airport, on a station and on a waypoint the window of each.
#[test]
#[expect(unsafe_code, reason = "changes a spec that nothing else reaches")]
fn clicks_open_hangars_stations_and_waypoints() {
    isolate_test!(isolate_test_record);
    let mut game = Game::new();
    let _airports = crate::newgrf_airport::fixture::Specs::install();
    crate::newgrf_airport::AirportClass::reset();
    let hangar_at = |x: u32| {
        let tile = TILE.base() - x;
        (vec![("depot", tile, Some(VehicleType::VEH_AIRCRAFT))], true)
    };
    let rail = RailType::RAILTYPE_RAIL;

    // An airport of three by one tiles: the first and the last are the hangar 0, the second none.
    let hangar = |x| HangarTileTable {
        ti: TileIndexDiffC { x, y: 0 },
        dir: Direction::DIR_SE,
        hangar_num: 0,
    };
    let depots: &[_] = leak([hangar(0), hangar(2)]);
    // SAFETY: The test's own arrays of specs.
    unsafe {
        let r#as = AirportSpec::get(4);
        (*r#as).depots = NativeSpan {
            data: depots.as_ptr(),
            len: depots.len(),
        };
        ((*r#as).size_x, (*r#as).size_y) = (3, 1);
    }
    let airport = |place: u32| {
        move |st| {
            let tile = TileIndex::from_base(TILE.base() - place);
            Airport::set_area(st, crate::tilearea::TileArea::new(tile, 3, 1));
            Airport::set_type(st, 4);
            Airport::set_rotation(st, Direction::DIR_N);
        }
    };
    let station = (vec![("station", 3, None)], true);
    for (place, expected) in [(0, hangar_at(0)), (1, station.clone()), (2, hangar_at(2))] {
        game.stations.add(STATION, airport(place));
        let click = game.click(|w| w.make_airport(TILE, OWN, STATION, 0, WaterClass::Invalid));
        assert_eq!(click, expected);
        let hangar = text::STR_LAI_STATION_DESCRIPTION_AIRCRAFT_HANGAR;
        assert_eq!(describe().str == hangar, place != 1);
    }

    let click = game.click(|w| w.make_rail_station(TILE, OWN, STATION, Axis::AXIS_X, 0, rail));
    assert_eq!(click, station);
    game.stations.add(STATION, |st| {
        let waypoint = StationFacilities::from_element(StationFacility::Waypoint);
        crate::base_station_base::add_facilities(st, waypoint);
    });
    let click = game.click(|w| w.make_buoy(TILE, STATION, WaterClass::Sea));
    assert_eq!(click, (vec![("waypoint", 3, None)], true));
    assert_eq!(describe().str, text::STR_LAI_STATION_DESCRIPTION_BUOY);
    assert_eq!(crate::services_assert::failure_count(), 0);
}

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    /// The answer of the callback for the name of a house, and what it leaves in register 0x100.
    static ANSWER: Cell<(u16, i32)> = const { Cell::new((0, 0)) };
    /// The first parameter of each call.
    static ASKED: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
}

/// The text that the specification of [`install_houses`] names a house by.
const PLAIN: StringID = StringID::from_base(801);

/// The group of every house: it answers the callback for its name with [`ANSWER`].
#[expect(unsafe_code, reason = "reads the evaluating record")]
extern "C" fn answer(
    _: *const crate::newgrf_spritegroup::SpriteGroup,
    ro: *mut crate::newgrf_spritegroup::ResolverObject,
) -> crate::newgrf_spritegroup::ResultValue {
    // SAFETY: The evaluator passes its live record.
    let ro = unsafe { &*ro };
    assert_eq!(
        ro.callback,
        crate::newgrf_callbacks::CallbackID::CBID_HOUSE_CUSTOM_NAME
    );
    ASKED.with_borrow_mut(|asked| asked.push(ro.callback_param1));
    let (answer, register) = ANSWER.get();
    crate::newgrf_spritegroup::set_register(0x100, register);
    if answer == crate::newgrf_callbacks::CALLBACK_FAILED {
        crate::newgrf_spritegroup::ResolverResult::Monostate.into()
    } else {
        crate::newgrf_spritegroup::ResolverResult::CallbackResult(answer).into()
    }
}
extern "C" fn sprite_groups() -> *const crate::newgrf_spritegroup::Services {
    leak(crate::newgrf_spritegroup::native_table(answer))
}

/// Specifications of houses, all alike, from the file `GRFID` or from none.
#[expect(unsafe_code, reason = "a handle over a leaked file")]
fn install_houses(
    shared: &crate::services::Services,
    with_file: bool,
) -> crate::house::fixture::Specs {
    let mut spec = crate::house::HouseSpec::EMPTY;
    spec.building_name = PLAIN;
    spec.grf_prop.set_sprite_group(
        crate::newgrf_commons::StandardSpriteGroup::Default,
        crate::newgrf_spritegroup::native_group(),
    );
    if with_file {
        let mut file = GRFFile::new();
        file.grfid = GRFID;
        file.grf_version = 8;
        // SAFETY: The leaked file.
        let file = unsafe { crate::newgrf::GRFFileRef::of(shared, leak(file)) };
        spec.grf_prop.props.set_grf_file(Some(file));
    }
    crate::house::fixture::Specs::install(vec![spec; 110])
}

/// The name of a house comes from its callback, which runs once, also without a file: 0x400 and a
/// failure keep the specification's name, and so does a text that the file does not have; 0x40F
/// takes the number of the text from register 0x100; any other result from 0x401 on is reported.
/// A house under construction has the name as the parameter of its text.
#[test]
fn names_of_houses() {
    use crate::newgrf_callbacks::{CALLBACK_FAILED, CallbackID};
    use crate::newgrf_commons::callback_tests::{reports, with_config};
    use crate::newgrf_text::{AddGRFString, add_grf_string};
    use crate::newgrf_text_type::GRFStringID;
    use crate::town::resolver::ResolverServices;
    use crate::town_map::MakeHouseTile;
    const CUSTOM_NAME: CallbackID = CallbackID::CBID_HOUSE_CUSTOM_NAME;
    const HOUSE: u16 = 3;

    isolate_test!(isolate_test_record);
    let game = Game::new();
    let shared = leak(crate::services::Services {
        sprite_groups,
        ..*game.map.shared()
    });
    crate::town::resolver::exchange(leak(ResolverServices {
        shared,
        ..ResolverServices::TEST_TABLE
    }));
    let towns = crate::town::record::fixture::TestTowns::new();
    towns.add_at(5, |_| {});
    let add = |stringid| {
        add_grf_string(&AddGRFString {
            grfid: GRFID,
            stringid,
            langid_to_add: 1,
            new_scheme: true,
            allow_newlines: false,
            text_to_add: b"name",
            def_string: text::STR_UNDEFINED,
        })
    };
    let misc = add(GRFStringID::GRFSTR_MISC_GRF_TEXT + 5);
    let named = add(GRFStringID::from_base(0xD123));

    for with_file in [true, false] {
        let _specs = install_houses(game.map.shared(), with_file);
        with_config(GRFID, crate::newgrf_config::GRFBugs::EMPTY, || {
            for (answer, register, name) in [
                (CALLBACK_FAILED, 0, PLAIN),
                (0x400, 0xD123, PLAIN),
                (0x005, 0xD123, misc),
                (0x3FF, 0, PLAIN),
                (0x40F, 0xD123, named),
                (0x40F, 0xD777, PLAIN),
                (0x401, 0xD123, PLAIN),
                (0x410, 0xD123, PLAIN),
            ] {
                // Without a file there is no text to find, and no config to report.
                let reported = answer == 0x401 || answer == 0x410;
                if !with_file && reported {
                    continue;
                }
                let name = if with_file { name } else { PLAIN };
                ANSWER.set((answer, register));
                for (completed, protected) in [(true, false), (false, true)] {
                    let td = game.describe(|w| {
                        w.make_clear(TILE, crate::clear_map::ClearGround::CLEAR_GRASS, 3);
                        w.make_house_tile(
                            TILE,
                            MakeHouseTile {
                                tid: TownID::from_base(5),
                                counter: 0,
                                stage: if completed { 3 } else { 1 },
                                r#type: HOUSE,
                                random_bits: 0,
                                house_protected: protected,
                            },
                        );
                    });
                    let expected = if completed {
                        (name, 0)
                    } else {
                        let building = text::STR_LAI_TOWN_INDUSTRY_DESCRIPTION_UNDER_CONSTRUCTION;
                        (building, name.base().into())
                    };
                    assert_eq!((td.str, td.dparam), expected, "{answer:#x}");
                    assert_eq!(ASKED.take(), [u32::from(completed)], "{answer:#x}");
                    assert_eq!(
                        (td.has_town_can_upgrade, td.town_can_upgrade),
                        (1, u8::from(!protected))
                    );
                    assert_eq!(owners(&td), [(LABEL, Owner::OWNER_TOWN)]);
                    assert_eq!(grf(&td), with_file.then_some(&b"grf-41424344"[..]));
                    let report = (CUSTOM_NAME.to_underlying().into(), answer.into());
                    assert_eq!(reports(), vec![report; usize::from(reported)]);
                }
            }
        });
    }
    assert_eq!(crate::services_assert::failure_count(), 0);
}
