/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! What the start of a game does not show of the drivers' selection.

use super::*;
use crate::error::ErrorMessageData;
use crate::fileio_func::fixture::TestSearchPaths;
use crate::news_func::Sink;
use crate::test_kit::{TestDir, leak};
use crate::window::installed::{NO_WINDOWS, RustWindows, install};
use std::path::Path;
use std::sync::Mutex;

/// The parts of the name, as text.
fn split(name: &str) -> (String, Vec<String>) {
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    let (dname, parms) = split_name(name.as_bytes());
    (text(dname), parms.into_iter().map(text).collect())
}

/// The expectations are what `std::getline` leaves of each name.
#[test]
fn a_name_splits_at_its_first_colon_and_a_parameter_at_each_comma() {
    for (name, dname, parms) in [
        ("sdl", "sdl", &[][..]),
        ("sdl:", "sdl", &[]),
        ("sdl:a:b,c", "sdl", &["a:b", "c"]),
        ("sdl:a,,b", "sdl", &["a", "", "b"]),
        ("sdl:a,", "sdl", &["a"]),
        ("sdl:a,,", "sdl", &["a", ""]),
        ("sdl:,", "sdl", &[""]),
        (":a", "", &["a"]),
    ] {
        let parms = parms.iter().map(ToString::to_string).collect();
        assert_eq!(split(name), (dname.to_owned(), parms), "{name}");
    }
}

#[test]
fn a_parameter_matches_where_its_name_ends_or_has_a_value() {
    let parm: [&[u8]; 6] = [b"hzz=5", b"hz=22050", b"hz=1", b"bare", b"a=b=c", b"n= -7 "];
    assert_eq!(get_driver_param(&parm, b"hz"), Some(&b"22050"[..]));
    assert_eq!(get_driver_param(&parm, b"h"), None);
    assert_eq!(get_driver_param(&parm, b"bare"), Some(&b""[..]));
    assert_eq!(get_driver_param(&parm, b"a"), Some(&b"b=c"[..]));
    assert_eq!(get_driver_param_int(&parm, b"hz", 3), 22050);
    assert_eq!(get_driver_param_int(&parm, b"n", 3), -7);
    assert_eq!(get_driver_param_int(&parm, b"samples", 3), 3);
}

/// What the drivers and the messages did, in order.
static CALLS: Mutex<Vec<String>> = Mutex::new(Vec::new());
fn record(call: String) {
    CALLS.lock().unwrap().push(call);
}
fn take() -> Vec<String> {
    std::mem::take(&mut *CALLS.lock().unwrap())
}

/// The C++ factories of the test, by aligned address: one with hardware acceleration, whose driver
/// does not start, and one without.
const ACCELERATED: usize = 8;
const PLAIN: usize = 24;

/// The address of the active video driver, as published atomically.
fn active() -> usize {
    ACTIVE_VIDEO_INSTANCE.load(Ordering::Acquire).addr()
}
extern "C" fn create_instance(factory: *const c_void) -> *mut c_void {
    std::ptr::without_provenance_mut(factory.addr() + 8)
}
extern "C" fn destroy(driver: *mut c_void) {
    record(format!("destroy {} beside {}", driver.addr(), active()));
}
extern "C" fn start(
    driver: *mut c_void,
    _: *const ByteSpan,
    count: usize,
    sink: Sink,
    target: *mut c_void,
) -> u8 {
    record(format!("start {} beside {}", driver.addr(), active()));
    assert_eq!(count, 0);
    if driver.addr() == ACCELERATED + 8 {
        sink(target, b"no".as_ptr(), 2);
        return 0;
    }
    1
}
extern "C" fn uses_hardware_acceleration(factory: *const c_void) -> u8 {
    (factory.addr() == ACCELERATED).into()
}

/// The encoded string of a message.
fn encoded(id: crate::strings_type::StringID) -> Vec<u8> {
    crate::news_func::testing::encoded(id.base(), &[])
}
/// `ScheduleErrorMessage`.
fn schedule(data: &ErrorMessageData) {
    let is_critical = data.is_critical;
    let (summary, detailed) = (data.summary_msg.as_bytes(), data.detailed_msg.as_bytes());
    assert_eq!(summary, encoded(STR_VIDEO_DRIVER_ERROR));
    let reason = if detailed == encoded(STR_VIDEO_DRIVER_ERROR_HARDWARE_ACCELERATION_CRASH) {
        "crash"
    } else {
        assert_eq!(
            detailed,
            encoded(STR_VIDEO_DRIVER_ERROR_NO_HARDWARE_ACCELERATION)
        );
        "failure"
    };
    record(format!(
        "{reason}, critical: {is_critical}, beside {}",
        active()
    ));
}

/// Probe the video drivers in `dir` with hardware acceleration on.
#[expect(unsafe_code, reason = "sets a setting of the test's process")]
fn probe(dir: &Path) -> (Vec<String>, bool) {
    // SAFETY: The test's process has one thread that reaches the setting.
    unsafe { *VIDEO_HW_ACCEL.get() = true };
    select_driver(b"", DriverType::DT_VIDEO);
    assert!(!video_hw_accel());
    (take(), dir.join("hwaccel.dat").exists())
}

/// A driver with hardware acceleration that fails, or that a file says has crashed, turns it off
/// with a critical message. The old driver is out of sight while a new one starts, and back
/// before the message; the failed one goes last.
#[test]
fn hardware_acceleration_ends_with_a_critical_message() {
    reset_drivers_empty();
    let dir = TestDir::new();
    let _paths = TestSearchPaths::new(&[&dir]);
    SERVICES.exchange(leak(Services {
        create_instance,
        destroy,
        start,
        uses_hardware_acceleration,
        ..Services::TEST_TABLE
    }));
    install(leak(RustWindows {
        schedule_error_message: |data| schedule(&data),
        ..NO_WINDOWS
    }));
    for (factory, name, priority) in [(ACCELERATED, "fast", 9), (PLAIN, "plain", 8)] {
        let factory = || DriverFactory {
            r#type: DriverType::DT_VIDEO,
            priority,
            name: name.as_bytes(),
            description: name.as_bytes(),
            maker: Maker::Native(std::ptr::without_provenance(factory)),
        };
        assert!(register(factory()));
        assert!(!register(factory()));
    }

    let (calls, marked) = probe(dir.path());
    assert_eq!(
        calls,
        [
            "start 16 beside 0",
            "failure, critical: true, beside 0",
            "destroy 16 beside 0",
            "start 32 beside 0",
        ]
    );
    assert!(marked);

    // The file that the last probe left says that it crashed.
    let (calls, marked) = probe(dir.path());
    assert_eq!(
        calls,
        [
            "crash, critical: true, beside 32",
            "start 32 beside 0",
            "destroy 32 beside 32",
        ]
    );
    assert!(!marked);

    let (calls, _) = probe(dir.path());
    assert_eq!(
        calls,
        [
            "start 16 beside 0",
            "failure, critical: true, beside 32",
            "destroy 16 beside 32",
            "start 32 beside 0",
            "destroy 32 beside 32",
        ]
    );
}

/// The end of the process destroys the active drivers from the last type to the first, each while
/// C++ still sees it, including Rust music drivers' `destroy()` hook (`DirectMusic`).
#[test]
fn the_end_of_the_process_destroys_video_before_music() {
    struct DestroyRecordingMusic;
    impl MusicDriver for DestroyRecordingMusic {
        fn start(&self, _: &[&[u8]]) -> Result<(), &'static str> {
            Ok(())
        }
        fn stop(&self) {}
        fn destroy(&self) {
            record(format!("destroy music beside {}", active()));
        }
        fn play_song(&self, _: &crate::base_media_music::MusicSongInfo) {}
        fn stop_song(&self) {}
        fn is_song_playing(&self) -> bool {
            false
        }
        fn set_volume(&self, _: u8) {}
    }
    static TEST_MUSIC: DestroyRecordingMusic = DestroyRecordingMusic;

    SERVICES.exchange(leak(Services {
        destroy,
        ..Services::TEST_TABLE
    }));
    exchange_active_driver(
        DriverType::DT_MUSIC,
        Some(Active {
            driver: Driver::Music(&TEST_MUSIC),
            name: b"test",
        }),
    );
    exchange_active_driver(
        DriverType::DT_VIDEO,
        Some(Active {
            driver: Driver::Native(std::ptr::without_provenance_mut(16)),
            name: b"test",
        }),
    );
    openttd_rust_driver_destroy_active();
    assert_eq!(take(), ["destroy 16 beside 16", "destroy music beside 0"]);
    assert!(
        DriverType::ALL
            .into_iter()
            .all(|t| active_driver(t).is_none())
    );
    openttd_rust_driver_destroy_active();
    assert_eq!(take(), [""; 0]);
}

/// `SortResolutions` deduplicates entries and orders widths by the signed wrapped difference,
/// matching `Dimension::operator<` (`core/geometry_type.hpp`), then heights.
#[test]
fn sort_resolutions_deduplicates_and_uses_wrapped_width_difference() {
    set_resolutions(&[
        Dimension {
            width: 1024,
            height: 768,
        },
        Dimension {
            width: 800,
            height: 600,
        },
        Dimension {
            width: 800,
            height: 480,
        },
        Dimension {
            width: 800,
            height: 600,
        },
        Dimension {
            width: u32::MAX,
            height: 100,
        },
        Dimension {
            width: 0,
            height: 50,
        },
        Dimension {
            width: u32::MAX,
            height: 100,
        },
    ]);
    assert_eq!(
        resolutions(),
        [
            Dimension {
                width: u32::MAX,
                height: 100,
            },
            Dimension {
                width: 0,
                height: 50,
            },
            Dimension {
                width: 800,
                height: 480,
            },
            Dimension {
                width: 800,
                height: 600,
            },
            Dimension {
                width: 1024,
                height: 768,
            },
        ]
    );
}
