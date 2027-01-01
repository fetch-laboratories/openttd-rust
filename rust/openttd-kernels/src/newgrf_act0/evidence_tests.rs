/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Action 0 of stations, road stops, airports and airport tiles whose data ends early. A full load
//! frees the specs of such a file, so only the handlers show what each read left. The expected
//! values are the assertions that the retired `definitions-partial` and `airport-def-partial`
//! cases of the station consoles made of the original.
#![deny(unsafe_code)]
use super::invoke_grf_change_info_handler;
use crate::airport::{AIRPORTFTA_CITY, AIRPORTFTA_COUNTRY};
use crate::direction_type::Direction;
use crate::industrytype::NativeVec;
use crate::newgrf::{GRFFile, GrfLoadingStage, GrfSpecFeature, GrfSpecFeatures};
use crate::newgrf_airport::AirportSpec;
use crate::newgrf_animation_type::AnimationStatus;
use crate::newgrf_badge::testing as badges;
use crate::newgrf_badge_type::BadgeID;
use crate::newgrf_bytereader::ByteReader;
use crate::newgrf_internal::ChangeInfoResult;
use crate::newgrf_loading::Services;
use crate::timer_game_calendar::{CalendarTime, CalendarYear};
use std::ptr;

const GRFID: u32 = 0x3239_3450;
/// What a handler returned, where the data did not end first, and the bytes it left.
type Read = (Option<ChangeInfoResult>, usize);
const DONE: Read = (Some(ChangeInfoResult::CIR_SUCCESS), 0);
/// The data ended first.
const ENDED: Read = (None, 0);
/// The data ended inside a label, whose two bytes stay.
const LABEL_CUT: Read = (None, 2);

/// A version 8 file as `_cur_gps.grffile`.
struct Loader {
    file: *mut GRFFile,
    services: Services,
    _engine: Box<crate::engine_loading::Services>,
}

#[expect(unsafe_code, reason = "the loader's state, in a process with one test")]
impl Loader {
    fn new() -> Self {
        badges::fill(3);
        let engine = Box::new(crate::engine_loading::Services::TEST_TABLE);
        let services = crate::newgrf_loading::table_with_engine(&engine);
        let mut record = GRFFile::new();
        record.grfid = GRFID;
        record.grf_version = 8;
        // Badge 1 is the file's first badge, and 2 its second.
        record.badge_list = NativeVec::from_vec([1, 2].map(BadgeID::from_base).to_vec());
        let file = Box::into_raw(Box::new(record));
        // SAFETY: The loader's state, which the process's one test reaches.
        unsafe { (*crate::newgrf_loading::cur_gps()).grffile = file };
        Self {
            file,
            services,
            _engine: engine,
        }
    }
    /// The live file.
    fn file(&self) -> &GRFFile {
        // SAFETY: The loader's own file; no borrow spans a handler.
        unsafe { &*self.file }
    }
    /// Run property `prop` of the local IDs from `first` to `last` over `data`.
    fn read(&self, feature: GrfSpecFeature, ids: [u32; 2], prop: i32, data: &[u8]) -> Read {
        // SAFETY: `data` outlives the reader and is not written.
        let mut reader = unsafe { ByteReader::new(data.as_ptr(), data.len()) };
        let result = invoke_grf_change_info_handler(
            &self.services,
            feature,
            ids[0],
            ids[1],
            prop,
            &mut reader,
            GrfLoadingStage::GLS_ACTIVATION,
        );
        (result.ok(), reader.remaining())
    }
}
#[expect(unsafe_code, reason = "the loader's state, in a process with one test")]
impl Drop for Loader {
    fn drop(&mut self) {
        // SAFETY: As in `new`; the file and its specs are the test's.
        unsafe {
            (*crate::newgrf_loading::cur_gps()).grffile = ptr::null_mut();
            let file = crate::newgrf::GRFFileRef::of(&crate::test_tables::SHARED, self.file);
            file.stations_clear();
            file.airportspec_clear();
            file.airtspec_clear();
            file.roadstops_clear();
            drop(Box::from_raw(self.file));
        }
        crate::newgrf_badge::reset_badges();
        crate::debug::tests::take();
    }
}

/// The badges a feature uses, as `MarkBadgeSeen` left them.
fn seen_by(badge: u32, features: &[GrfSpecFeature]) -> Vec<(u32, GrfSpecFeatures)> {
    vec![(badge, GrfSpecFeatures::from_elements(features))]
}

/// A property of a station or road stop spec that the data cuts short: a field already read is
/// stored, the fields after it keep their value, and a sprite layout holds the part it read. A
/// list of layouts, badges or platforms is stored whole or not at all, but a badge read before
/// the end is marked as used. A property of an undefined
/// station stops there; an undefined road stop skips it.
#[test]
#[expect(unsafe_code, reason = "reads the file's live specs")]
fn station_and_road_stop_properties_keep_what_was_read() {
    let loader = Loader::new();
    let rail = |prop, data: &[u8]| loader.read(GrfSpecFeature::GSF_STATIONS, [0, 1], prop, data);
    let road = |prop, data: &[u8]| loader.read(GrfSpecFeature::GSF_ROADSTOPS, [0, 1], prop, data);
    // SAFETY: A defined spec of the live file; each borrow ends before the next read.
    let station = || unsafe { &*loader.file().stations[0] };
    // SAFETY: As above.
    let stop = || unsafe { &*loader.file().roadstops[0] };

    assert_eq!(rail(0x08, b"DF"), LABEL_CUT);
    assert_eq!(loader.file().stations.len(), 1);
    assert_eq!(rail(0x08, b"DFLT"), DONE);
    assert_eq!(rail(0x16, &[7]), ENDED);
    assert_eq!(station().animation.frames, 7);
    assert_eq!(station().animation.status, AnimationStatus::NoAnimation);
    assert_eq!(rail(0x20, &[3, 4, 5]), ENDED);
    let heights: Vec<u8> = station().bridgeable_info.iter().map(|i| i.height).collect();
    assert_eq!(heights, [4, 5, 0]);
    // Property 09: two layouts, of which the first ground sprite is cut.
    assert_eq!(rail(0x09, &[2, 1, 0]).0, None);
    assert_eq!(station().renderdata.len(), 1);
    assert_eq!(rail(0x1A, &[2, 1, 1, 0]).0, None);
    assert_eq!(station().renderdata.len(), 1);
    assert_eq!(rail(0x0E, &[2, 2, 0, 1, 2]).0, None);
    assert!(station().layouts.is_empty());
    let undefined = loader.read(GrfSpecFeature::GSF_STATIONS, [1, 2], 0x16, &[4, 0]);
    assert_eq!(undefined.0, Some(ChangeInfoResult::CIR_INVALID_ID));

    // An undefined road stop skips the property's data.
    let ignored = loader.read(GrfSpecFeature::GSF_ROADSTOPS, [1, 2], 0x0E, &[4, 0]);
    assert_eq!(ignored, DONE);
    assert_eq!(road(0x08, b"DF"), LABEL_CUT);
    assert_eq!(road(0x08, b"DFLT"), DONE);
    assert_eq!(road(0x15, &[23]), ENDED);
    let multipliers = (stop().build_cost_multiplier, stop().clear_cost_multiplier);
    assert_eq!(multipliers, (23, 16));
    assert_eq!(road(0x13, &[7, 4, 5, 6]), ENDED);
    assert_eq!(
        stop().bridgeable_info.each_ref().map(|i| i.height),
        [4, 5, 6, 0, 0, 0]
    );
    // An unknown property reads nothing.
    let unknown = loader.read(GrfSpecFeature::GSF_ROADSTOPS, [0, 2], 0xFE, &[99]);
    assert_eq!(unknown, (Some(ChangeInfoResult::CIR_UNKNOWN), 1));

    // An undefined road stop skips its badge without marking it.
    let skipped = loader.read(GrfSpecFeature::GSF_ROADSTOPS, [1, 2], 0x16, &[1, 0, 1, 0]);
    assert_eq!(skipped, DONE);
    assert_eq!(badges::seen(), []);
    assert_eq!(rail(0x1F, &[2, 0, 0, 0]).0, None);
    assert!(station().badges.is_empty());
    assert_eq!(badges::seen(), seen_by(1, &[GrfSpecFeature::GSF_STATIONS]));
    assert_eq!(road(0x16, &[2, 0, 0, 0]).0, None);
    assert!(stop().badges.is_empty());
    assert_eq!(
        badges::seen(),
        seen_by(
            1,
            &[GrfSpecFeature::GSF_STATIONS, GrfSpecFeature::GSF_ROADSTOPS]
        )
    );

    // The first layout is whole and has no building sprites; the second is cut.
    assert_eq!(rail(0x09, &[2, 1, 0, 0, 0, 5, 6]).0, None);
    let first = &station().renderdata[0];
    assert_eq!((first.ground.sprite, first.seq.len()), (1, 0));
}

/// Property 0A of an airport: one layout that faces east, of an invalid tile west of the origin
/// and a new tile that no file defines.
const LAYOUT: [u8; 16] = [
    1, 0xFF, 0xFF, 0xFF, 0xFF, 3, 0xFF, 2, 0xFF, 2, 0xFF, 0xFE, 99, 0, 0, 0x80,
];

/// A property of an airport or airport tile spec cut at each byte: property 0C stores the years it
/// read, 0A the layouts and size only once they are whole, and 0F the frames before the status.
/// The substitute of a defined airport does not change, and substitute 0xFF disables an original
/// airport. The badges of an airport tile are marked as used by trams, as in the original.
#[test]
#[expect(unsafe_code, reason = "reads and edits the file's live specs")]
fn airport_properties_keep_what_was_read() {
    let loader = Loader::new();
    let _specs = crate::newgrf_airport::fixture::Specs::install();
    let _managers = crate::override_manager::fixture::Managers::install();
    // The two first original airports: each has one layout, of its own size and state machine.
    let machines = [&AIRPORTFTA_COUNTRY, &AIRPORTFTA_CITY];
    for (id, size) in [(0_u8, 4), (1, 6)] {
        // SAFETY: The installed specs, in a process with one test.
        let spec = unsafe { &mut *AirportSpec::get_without_override(id) };
        spec.fsm = Some(machines[usize::from(id)]);
        (spec.size_x, spec.size_y) = (size, size);
        spec.layouts = NativeVec::from_vec(vec![crate::newgrf_airport::AirportTileLayout {
            tiles: NativeVec::new(),
            rotation: Direction::DIR_N,
        }]);
    }
    // SAFETY: As above.
    unsafe { (*AirportSpec::get_without_override(7)).enabled = true };
    let ids = [0, 1];
    let airport = |prop, data: &[u8]| loader.read(GrfSpecFeature::GSF_AIRPORTS, ids, prop, data);
    let tile = |prop, data: &[u8]| loader.read(GrfSpecFeature::GSF_AIRPORTTILES, ids, prop, data);
    let invalid = Some(ChangeInfoResult::CIR_INVALID_ID);

    assert_eq!(airport(0x09, &[]).0, Some(ChangeInfoResult::CIR_UNKNOWN));
    assert_eq!(loader.file().airportspec.as_slice(), [ptr::null_mut()]);
    assert_eq!(airport(0x0C, &[]).0, invalid);
    assert_eq!(airport(0x08, &[0]), DONE);
    let spec = loader.file().airportspec[0];
    let state = || {
        // SAFETY: The defined spec of the live file; field-sized loads.
        let (subst_id, fsm) = unsafe { ((*spec).grf_prop.subst_id, (*spec).fsm) };
        (subst_id, fsm.map(std::ptr::from_ref))
    };
    let first = Some(std::ptr::from_ref(machines[0]));
    assert_eq!(state(), (0, first));
    assert_eq!(airport(0x08, &[1]), DONE);
    assert_eq!((loader.file().airportspec[0], state()), (spec, (0, first)));
    let disable = loader.read(GrfSpecFeature::GSF_AIRPORTS, [7, 8], 0x08, &[255]);
    assert_eq!(disable, DONE);
    // SAFETY: As above.
    assert!(!unsafe { (*AirportSpec::get_without_override(7)).enabled });

    let years = [0x34, 0x12, 0xFF, 0xFF];
    let year = CalendarYear::from_base;
    for n in 0..=years.len() {
        // SAFETY: As above; field-sized stores.
        unsafe { ((*spec).min_year, (*spec).max_year) = (year(1), year(2)) };
        assert_eq!(airport(0x0C, &years[..n]).0.is_none(), n < years.len());
        let min = if n >= 2 { year(0x1234) } else { year(1) };
        let max = if n == 4 {
            CalendarTime::MAX_YEAR
        } else {
            year(2)
        };
        // SAFETY: As above.
        assert_eq!(unsafe { ((*spec).min_year, (*spec).max_year) }, (min, max));
    }

    let shape = || {
        // SAFETY: As above; the borrow ends with the copy.
        let spec = unsafe { &*spec };
        let layouts: Vec<_> = spec
            .layouts
            .iter()
            .map(|l| {
                let tiles: Vec<_> = l
                    .tiles
                    .iter()
                    .map(|t| (t.ti.x, t.ti.y, t.gfx.base()))
                    .collect();
                (l.rotation, tiles)
            })
            .collect();
        (spec.size_x, spec.size_y, layouts)
    };
    let before = shape();
    assert_eq!(before, (4, 4, vec![(Direction::DIR_N, vec![])]));
    for n in 0..LAYOUT.len() {
        assert_eq!(airport(0x0A, &LAYOUT[..n]).0, None, "{n} bytes");
        assert_eq!(shape(), before, "{n} bytes");
    }
    assert_eq!(airport(0x0A, &LAYOUT), DONE);
    let tiles = vec![(-1, 2, 0xFF), (2, 255, 0xFE)];
    let (size_x, size_y, layouts) = shape();
    assert_eq!(layouts, [(Direction::DIR_E, tiles)]);
    assert_eq!((size_x, size_y), (3, 3));

    assert_eq!(tile(0x08, &[0]), DONE);
    let tile_spec = loader.file().airtspec[0];
    // SAFETY: The defined tile spec of the live file; field-sized accesses.
    let animation = || unsafe { ((*tile_spec).animation.frames, (*tile_spec).animation.status) };
    assert_eq!(animation(), (0, AnimationStatus::NoAnimation));
    // SAFETY: The installed manager, in a process with one test.
    let id = unsafe { (*crate::override_manager::airporttile_mngr()).get_id(0, GRFID) };
    assert_eq!(id, u16::from(crate::airport::NEW_AIRPORTTILE_OFFSET));
    for (n, frames) in [(0, 0), (1, 7)] {
        assert_eq!(tile(0x0F, &[7, 0][..n]), ENDED);
        assert_eq!(animation(), (frames, AnimationStatus::NoAnimation));
    }

    assert_eq!(tile(0x12, &[2, 0, 0, 0]).0, None);
    // SAFETY: As above.
    assert!(unsafe { (*tile_spec).badges.is_empty() });
    assert_eq!(badges::seen(), seen_by(1, &[GrfSpecFeature::GSF_TRAMTYPES]));
    assert_eq!(airport(0x12, &[2, 0, 0, 0]).0, None);
    // SAFETY: As above.
    assert!(unsafe { (*spec).badges.is_empty() });
    assert_eq!(
        badges::seen(),
        seen_by(
            1,
            &[GrfSpecFeature::GSF_TRAMTYPES, GrfSpecFeature::GSF_AIRPORTS]
        )
    );
}

/// Exhausting airport tile and airport override slots matches the pinned original:
/// - `AirportTileOverrideManager::SetEntitySpec` (`newgrf_airporttiles.cpp:69-78`) narrows
///   `INVALID_AIRPORTTILE` (256) to `StationGfx(0)` before comparing with `INVALID_AIRPORTTILE`,
///   so tile 182 publishes into slot 0.
/// - `AirportOverrideManager::SetEntitySpec` (`newgrf_airport.cpp:137-146`) returns `AT_INVALID`
///   (254) for airport 118 and rejects it without overwriting any slot.
#[test]
#[expect(
    unsafe_code,
    reason = "publishes the file's live specs into test slots"
)]
fn airport_publication_exhaustion_matches_original() {
    use crate::airport::{AirportTypes, INVALID_AIRPORTTILE};
    use crate::airport_definitions::{airport_set_entity_spec, airport_tile_set_entity_spec};
    use crate::newgrf_airport::AirportTileSpec;
    use crate::station_map::StationGfx;

    let loader = Loader::new();
    let _specs = crate::newgrf_airport::fixture::Specs::install();
    let _managers = crate::override_manager::fixture::Managers::install();

    for local in 0..183_u32 {
        assert_eq!(
            loader.read(
                GrfSpecFeature::GSF_AIRPORTTILES,
                [local, local + 1],
                0x08,
                &[0]
            ),
            DONE
        );
        if local == 182 {
            assert_eq!(
                loader.read(
                    GrfSpecFeature::GSF_AIRPORTTILES,
                    [local, local + 1],
                    0x0F,
                    &[19, 0]
                ),
                DONE
            );
        }
        let ats = loader.file().airtspec[local as usize];
        // SAFETY: Installed test specs/managers and the file's live box in a single-test process.
        unsafe { airport_tile_set_entity_spec(crate::override_manager::airporttile_mngr(), ats) };
    }

    // SAFETY: Installed test specs/managers in a single-test process.
    unsafe {
        assert_eq!(
            (*crate::override_manager::airporttile_mngr()).get_id(182, GRFID),
            INVALID_AIRPORTTILE
        );
        let slot0 = &*AirportTileSpec::get(StationGfx::from_base(0));
        assert_eq!(slot0.animation.frames, 19);
        assert_eq!(slot0.grf_prop.props.local_id, 182);
        assert_eq!(slot0.grf_prop.props.grfid, GRFID);
        // `AirportTileOverrideManager::CheckValidNewID` skips 0xFF (`APT_EMPTY`), so locals
        // 0..=180 fill slots 74..=254 and slot 255 remains unused.
        let slot254 = &*AirportTileSpec::get(StationGfx::from_base(254));
        assert_eq!(slot254.grf_prop.props.local_id, 180);
        assert_eq!(slot254.grf_prop.props.grfid, GRFID);
        let slot255 = &*AirportTileSpec::get(StationGfx::from_base(255));
        assert_eq!(slot255.grf_prop.props.grfid, 0);
    }

    for local in 0..119_u32 {
        assert_eq!(
            loader.read(GrfSpecFeature::GSF_AIRPORTS, [local, local + 1], 0x08, &[0]),
            DONE
        );
        let airport = loader.file().airportspec[local as usize];
        // SAFETY: Installed test specs/managers and the file's live box in a single-test process.
        unsafe { airport_set_entity_spec(crate::override_manager::airport_mngr(), airport) };
    }

    // SAFETY: Installed test specs/managers in a single-test process.
    unsafe {
        assert_eq!(
            (*crate::override_manager::airport_mngr()).get_id(118, GRFID),
            u16::from(AirportTypes::AT_INVALID.to_underlying())
        );
        let last = &*AirportSpec::get_without_override(127);
        assert_eq!(last.grf_prop.props.local_id, 117);
        assert_eq!(last.grf_prop.props.grfid, GRFID);
        let slot0 = &*AirportSpec::get_without_override(0);
        assert_eq!(slot0.grf_prop.props.grfid, 0);
        for id in 0..AirportTypes::NUM_AIRPORTS.to_underlying() {
            let spec = &*AirportSpec::get_without_override(id);
            assert!(
                !(spec.grf_prop.props.grfid == GRFID && spec.grf_prop.props.local_id == 118),
                "exhausted airport 118 must not publish into slot {id}"
            );
        }
    }
}
