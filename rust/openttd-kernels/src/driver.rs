/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Base for all driver handling (`driver.cpp`, `driver.h`), with the settings that `driver.cpp`
//! defines: the drivers' names, the resolution and the emulated right click.
//!
//! Rust owns the map of the drivers' factories and the active driver of each type. The sound
//! drivers and most music drivers are Rust's; the video drivers and the music drivers of Windows
//! are C++ objects behind [`Services`], until #1522 and #1521 PR 2b port them.
//!
//! # Contract
//!
//! - C++ factories register themselves from their constructors, before `main`, and unregister
//!   from their destructors, at the end of the process. A factory's address is one that
//!   registered and has not unregistered; a driver's is one that `create_instance` returned and
//!   `destroy` has not taken. The text of their names lives for the process.
//! - [`Services`] is bound before `main`, for the process.
//! - Drivers are selected, stopped and destroyed on the main thread while no game thread runs.
//!   The one exception is a crash, whose handler stops the active drivers on the thread that
//!   crashed, as the original's does.
//! - No borrow of the map or of the active drivers is held while a driver or a service runs, as
//!   that may end the game, and the end of the process comes back here.
//! - C++ reads and writes the settings in place. The game-state mutex serializes every access,
//!   and a view of a string ends before the next assignment.

use crate::base_media_music::MusicSongInfo;
use crate::byte_strings::native_str_equals_ignore_case;
use crate::debug::{Bytes, debug, format};
use crate::error::schedule_error_message;
use crate::error_func::user_error;
use crate::fileio_func::{fio_find_full_path, fio_fopen_file, fio_remove};
use crate::fileio_type::Subdirectory;
use crate::fmt::compute_width;
use crate::game_state::{GameState, ServiceSlot};
use crate::geometry_type::Dimension;
use crate::industrytype::NativeVec;
use crate::integer::parse_integer;
use crate::music_driver::{Instance, MusicDriver};
use crate::services::{ByteSpan, ffi_slice};
use crate::sound_driver::SoundDriver;
use crate::strings_func::get_encoded_string;
use crate::table::strings::{
    STR_VIDEO_DRIVER_ERROR, STR_VIDEO_DRIVER_ERROR_HARDWARE_ACCELERATION_CRASH,
    STR_VIDEO_DRIVER_ERROR_NO_HARDWARE_ACCELERATION,
};
use crate::video_driver::VIDEO_HW_ACCEL;
use openttd_core::string_consumer::StringConsumer;
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::io::Write as _;
use std::ptr::null_mut;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

/// `_ini_videodriver`: the video driver as stored in the configuration file.
pub(crate) static INI_VIDEODRIVER: GameState<NativeVec<u8>> = GameState::new(NativeVec::new());
/// `_cur_resolution`: the current resolution.
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_cur_resolution")]
pub(crate) static CUR_RESOLUTION: GameState<Dimension> = GameState::new(Dimension {
    width: 0,
    height: 0,
});
/// `_rightclick_emulate`: whether right clicking is emulated.
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_rightclick_emulate")]
pub(crate) static RIGHTCLICK_EMULATE: GameState<bool> = GameState::new(false);
/// `_ini_sounddriver`: the sound driver as stored in the configuration file.
pub(crate) static INI_SOUNDDRIVER: GameState<NativeVec<u8>> = GameState::new(NativeVec::new());
/// `_ini_musicdriver`: the music driver as stored in the configuration file.
pub(crate) static INI_MUSICDRIVER: GameState<NativeVec<u8>> = GameState::new(NativeVec::new());
/// `_ini_blitter`: the blitter as stored in the configuration file.
pub(crate) static INI_BLITTER: GameState<NativeVec<u8>> = GameState::new(NativeVec::new());

/// Filename to test if we crashed last time we tried to use hardware acceleration.
const HWACCELERATION_TEST_FILE: &[u8] = b"hwaccel.dat";

crate::abi::service_table! {
    fn abi_service_table;
    /// The drivers that are C++ objects: a `DriverFactoryBase *` makes them, and a `Driver *` is
    /// one.
    "OpenTTDDriverServices" ["driver"] => pub struct Services {
        /// `factory->CreateInstance()`, which the caller owns.
        pub create_instance: extern "C" fn(*const c_void) -> *mut c_void,
        /// `delete driver`.
        pub destroy: extern "C" fn(*mut c_void),
        /// `NativeMusicDriver::IsSongPlaying()`.
        pub is_song_playing: extern "C" fn(*mut c_void) -> u8,
        /// `NativeMusicDriver::PlaySong(song)`.
        pub play_song: extern "C" fn(*mut c_void, *const MusicSongInfo),
        /// `NativeMusicDriver::SetVolume(vol)`.
        pub set_volume: extern "C" fn(*mut c_void, u8),
        /// `driver->Start(parm)` with the parameters at the pointer: whether the driver
        /// started. The sink takes the error message of one that did not.
        pub start: extern "C" fn(*mut c_void, *const ByteSpan, usize, extern "C" fn(*mut c_void, *const u8, usize), *mut c_void) -> u8,
        /// `driver->Stop()`.
        pub stop: extern "C" fn(*mut c_void),
        /// `NativeMusicDriver::StopSong()`.
        pub stop_song: extern "C" fn(*mut c_void),
        /// `factory->UsesHardwareAcceleration()`.
        pub uses_hardware_acceleration: extern "C" fn(*const c_void) -> u8,
    }
}

static SERVICES: ServiceSlot<Services> = ServiceSlot::null();

/// The bound table.
#[expect(unsafe_code, reason = "reads the bound native table")]
pub(crate) fn services() -> &'static Services {
    // SAFETY: The module's contract.
    unsafe { SERVICES.table() }
}

/// `Driver::Type`: the type of driver.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DriverType(u8);
impl DriverType {
    /// A music driver, needs to be before sound to properly shut down extmidi forked music players.
    pub(crate) const DT_MUSIC: Self = Self(0);
    /// A sound driver.
    pub(crate) const DT_SOUND: Self = Self(1);
    /// A video driver.
    pub(crate) const DT_VIDEO: Self = Self(2);
    /// `DT_BEGIN` to `DT_END`.
    const ALL: [Self; 3] = [Self::DT_MUSIC, Self::DT_SOUND, Self::DT_VIDEO];

    /// `GetDriverTypeName`: get the driver type name.
    fn name(self) -> &'static str {
        ["music", "sound", "video"][usize::from(self.0)]
    }
}

/// `DriverFactoryBase`: what makes a driver.
pub(crate) struct DriverFactory {
    /// The type of driver.
    pub(crate) r#type: DriverType,
    /// The priority of this factory.
    pub(crate) priority: i32,
    /// The name of the drivers of this factory.
    pub(crate) name: &'static [u8],
    /// The description of this driver.
    pub(crate) description: &'static [u8],
    /// The driver, or the C++ object that makes it.
    pub(crate) maker: Maker,
}

/// How a factory makes its driver.
#[derive(Clone, Copy)]
pub(crate) enum Maker {
    /// The one driver, whose state is in statics.
    Music(&'static dyn MusicDriver),
    /// Likewise.
    Sound(&'static dyn SoundDriver),
    /// A C++ `DriverFactoryBase`.
    Native(*const c_void),
}

impl DriverFactory {
    /// `CreateInstance`: create an instance of this driver-class.
    fn create_instance(&self) -> Driver {
        match self.maker {
            Maker::Music(driver) => Driver::Music(driver),
            Maker::Sound(driver) => Driver::Sound(driver),
            Maker::Native(factory) => Driver::Native((services().create_instance)(factory)),
        }
    }

    /// `UsesHardwareAcceleration`: does the driver use hardware acceleration (video-drivers only).
    fn uses_hardware_acceleration(&self) -> bool {
        match self.maker {
            Maker::Music(_) | Maker::Sound(_) => false,
            Maker::Native(factory) => (services().uses_hardware_acceleration)(factory) != 0,
        }
    }
}

/// `Driver`: a driver for communicating with the user.
#[derive(Clone, Copy)]
enum Driver {
    /// One of Rust's, which lives for the process.
    Music(&'static dyn MusicDriver),
    /// Likewise.
    Sound(&'static dyn SoundDriver),
    /// A C++ `Driver`, which its holder destroys.
    Native(*mut c_void),
}

impl Driver {
    /// `Start`: start this driver with the parameters passed to it, or an error message.
    fn start(self, parm: &[&[u8]]) -> Result<(), Vec<u8>> {
        /// Append the bytes to the message.
        #[expect(unsafe_code, reason = "a sink over a live message and live bytes")]
        extern "C" fn append(message: *mut c_void, bytes: *const u8, length: usize) {
            // SAFETY: `start` passes its own message, and the service lends live bytes.
            unsafe { (*message.cast::<Vec<u8>>()).extend_from_slice(ffi_slice(bytes, length)) };
        }
        match self {
            Self::Music(driver) => driver
                .start(parm)
                .map_err(|error| error.as_bytes().to_vec()),
            Self::Sound(driver) => driver.start(parm).map_err(Cow::into_owned),
            Self::Native(driver) => {
                let parm: Vec<ByteSpan> = parm.iter().map(|parm| ByteSpan::of(parm)).collect();
                let mut error = Vec::new();
                let target = (&raw mut error).cast();
                if (services().start)(driver, parm.as_ptr(), parm.len(), append, target) != 0 {
                    Ok(())
                } else {
                    Err(error)
                }
            }
        }
    }

    /// `Stop`: stop this driver.
    fn stop(self) {
        match self {
            Self::Music(driver) => driver.stop(),
            Self::Sound(driver) => driver.stop(),
            Self::Native(driver) => (services().stop)(driver),
        }
    }

    /// `~Driver`. Those of Rust have none.
    fn destroy(self) {
        match self {
            Self::Music(_) | Self::Sound(_) => {}
            Self::Native(driver) => (services().destroy)(driver),
        }
    }
}

/// `Drivers`: the factories by the name of their type and their own, in the order of its bytes.
/// It decides the order of the list and which driver of one priority is probed first.
type Drivers = BTreeMap<Vec<u8>, Rc<DriverFactory>>;

/// `GetDrivers()`: the map with drivers, which holds Rust's from its first use.
#[expect(
    unsafe_code,
    reason = "borrows the map while nothing else can reach it"
)]
fn with_drivers<R>(body: impl FnOnce(&mut Drivers) -> R) -> R {
    static DRIVERS: GameState<Option<Drivers>> = GameState::new(None);
    // SAFETY: The module's contract; the bodies are of this module and call nothing outside it.
    let drivers = unsafe { &mut *DRIVERS.get() };
    body(drivers.get_or_insert_with(|| {
        crate::sound_driver::factories()
            .chain(crate::music_driver::factories())
            .map(|factory| (typed_name(factory.r#type, factory.name), Rc::new(factory)))
            .collect()
    }))
}

/// Prefix the name with driver type to make it unique.
fn typed_name(r#type: DriverType, name: &[u8]) -> Vec<u8> {
    [r#type.name().as_bytes(), name].concat()
}

/// The factories of one type, in the order of the map. Each step borrows the map anew, and the
/// handle it gives keeps the factory while a driver of it runs.
fn factories(r#type: DriverType) -> impl Iterator<Item = Rc<DriverFactory>> {
    (0..)
        .map_while(|index| with_drivers(|drivers| drivers.values().nth(index).cloned()))
        .filter(move |d| d.r#type == r#type)
}

/// `_blitter_autodetected`: was the blitter autodetected or specified by the user?
static BLITTER_AUTODETECTED: AtomicBool = AtomicBool::new(false);

/// `_blitter_autodetected`.
pub(crate) fn blitter_autodetected() -> bool {
    BLITTER_AUTODETECTED.load(Ordering::Relaxed)
}
/// `_blitter_autodetected = autodetected`.
pub(crate) fn set_blitter_autodetected(autodetected: bool) {
    BLITTER_AUTODETECTED.store(autodetected, Ordering::Relaxed);
}

/// An active driver with its name, which is that of its factory.
#[derive(Clone, Copy)]
struct Active {
    driver: Driver,
    /// `GetName`: the name of this driver.
    name: &'static [u8],
}

impl Active {
    /// A new driver of the factory, which is not active yet.
    fn new(factory: &DriverFactory) -> Self {
        Self {
            driver: factory.create_instance(),
            name: factory.name,
        }
    }
}

/// `GetActiveDriver`: the active driver of each type.
static ACTIVE_DRIVERS: GameState<[Option<Active>; DriverType::ALL.len()]> =
    GameState::new([None; DriverType::ALL.len()]);
/// The active video driver where it is a C++ object, which `VideoDriver::GetInstance` reads in
/// place, the drawing thread's calls included: every store comes before that thread starts.
#[expect(unsafe_code, reason = "a static C++ reads by its symbol")]
#[unsafe(export_name = "_active_video_driver")]
static ACTIVE_VIDEO_DRIVER: AtomicPtr<c_void> = AtomicPtr::new(null_mut());

/// `GetActiveDriver(type)`: get the active driver for the given type.
#[expect(unsafe_code, reason = "copies a value of the serialized state")]
fn active_driver(r#type: DriverType) -> Option<Active> {
    // SAFETY: The module's contract; no borrow leaves the statement.
    unsafe { (*ACTIVE_DRIVERS.get())[usize::from(r#type.0)] }
}

/// `std::exchange(GetActiveDriver(type), active)`.
#[expect(unsafe_code, reason = "exchanges a value of the serialized state")]
fn exchange_active_driver(r#type: DriverType, active: Option<Active>) -> Option<Active> {
    // SAFETY: The module's contract; no borrow leaves the statement.
    let old =
        unsafe { std::mem::replace(&mut (*ACTIVE_DRIVERS.get())[usize::from(r#type.0)], active) };
    if r#type == DriverType::DT_VIDEO {
        let native = match active.map(|active| active.driver) {
            Some(Driver::Native(driver)) => driver,
            _ => null_mut(),
        };
        ACTIVE_VIDEO_DRIVER.store(native, Ordering::Release);
    }
    old
}

/// `GetActiveDriver(type)->GetName()`: the name of the active driver, if there is one.
pub(crate) fn active_driver_name(r#type: DriverType) -> Option<&'static [u8]> {
    active_driver(r#type).map(|active| active.name)
}

/// `MusicDriver::GetInstance`: the currently active instance of the music driver.
pub(crate) fn active_music_driver() -> Option<Instance> {
    match active_driver(DriverType::DT_MUSIC)?.driver {
        Driver::Music(driver) => Some(Instance::Rust(driver)),
        Driver::Native(driver) => Some(Instance::Native(driver)),
        Driver::Sound(_) => None,
    }
}

/// `SoundDriver::GetInstance`: the currently active instance of the sound driver.
pub(crate) fn active_sound_driver() -> Option<&'static dyn SoundDriver> {
    match active_driver(DriverType::DT_SOUND)?.driver {
        Driver::Sound(driver) => Some(driver),
        _ => None,
    }
}

/// `GetDriverParam`: get a string parameter the list of parameters. `parm` holds the parameters
/// and `name` is the parameter name we're looking for. Returns the parameter value.
#[cfg(any(test, not(openttd_dedicated)))]
pub(crate) fn get_driver_param<'a>(parm: &[&'a [u8]], name: &[u8]) -> Option<&'a [u8]> {
    parm.iter().find_map(|p| parameter_value(p, name))
}

/// The value that the parameter `p` gives `name`, if it is of that name.
fn parameter_value<'a>(p: &'a [u8], name: &[u8]) -> Option<&'a [u8]> {
    let mut consumer = StringConsumer::new(p);
    if !consumer.read_if(name) {
        return None;
    }
    (!consumer.any_bytes_left() || consumer.read_if(b"=")).then(|| consumer.read_all())
}

/// `GetDriverParamInt`: get an integer parameter the list of parameters. `parm` holds the
/// parameters, `name` is the parameter name we're looking for and `def` the default value if the
/// parameter doesn't exist. Returns the parameter value.
#[cfg(any(
    test,
    feature = "allegro",
    feature = "sdl2",
    all(windows, not(openttd_dedicated))
))]
pub(crate) fn get_driver_param_int(parm: &[&[u8]], name: &[u8], def: i32) -> i32 {
    get_driver_param(parm, name).map_or(def, |p| integer_value(name, p))
}

/// The integer `p` that a parameter gives `name`; another text ends the game.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the bits of the int that ParseInteger<int> returns"
)]
fn integer_value(name: &[u8], p: &[u8]) -> i32 {
    if let Some(value) = parse_integer(p, 10, 32, true) {
        return value as i32;
    }
    user_error(&format(format_args!(
        "Invalid value for driver parameter {}: {}",
        Bytes(name),
        Bytes(p)
    )));
}

/// `SelectDriver`: find the requested driver and make it the active one. `name` is the driver to
/// select and `type` the type of driver to select.
pub(crate) fn select_driver(name: &[u8], r#type: DriverType) {
    if with_drivers(|drivers| drivers.is_empty()) {
        user_error(&if name.is_empty() {
            format(format_args!("Failed to autoprobe {} driver", r#type.name()))
        } else {
            format(format_args!(
                "Failed to select requested {} driver '{}'",
                r#type.name(),
                Bytes(name)
            ))
        });
    }
    if name.is_empty() {
        probe_driver(r#type);
    } else {
        load_driver(name, r#type);
    }
}

/// `_video_hw_accel`.
#[expect(unsafe_code, reason = "copies a setting that C++ shares")]
fn video_hw_accel() -> bool {
    // SAFETY: The module's contract.
    unsafe { *VIDEO_HW_ACCEL.get() }
}

/// `_video_hw_accel = false`, with an error that says why.
#[expect(unsafe_code, reason = "stores a setting that C++ shares")]
fn disable_hardware_acceleration(reason: crate::strings_type::StringID) {
    // SAFETY: The module's contract.
    unsafe { *VIDEO_HW_ACCEL.get() = false };
    schedule_error_message(
        &get_encoded_string(STR_VIDEO_DRIVER_ERROR, &[]),
        &get_encoded_string(reason, &[]),
        true,
    );
}

/// Probe for the driver of `SelectDriverImpl` without a name.
fn probe_driver(r#type: DriverType) {
    let type_name = r#type.name();
    /* Probe for this driver, but do not fall back to dedicated/null! */
    for priority in (1..=10).rev() {
        for d in factories(r#type).filter(|d| d.priority == priority) {
            let accelerated = r#type == DriverType::DT_VIDEO && d.uses_hardware_acceleration();
            if accelerated && !video_hw_accel() {
                continue;
            }

            if accelerated {
                /* Check if we have already tried this driver in last run.
                 * If it is here, it most likely means we crashed. So skip
                 * hardware acceleration. */
                let filename = fio_find_full_path(Subdirectory::BASE_DIR, HWACCELERATION_TEST_FILE);
                if !filename.is_empty() {
                    fio_remove(&filename);

                    debug!(
                        driver,
                        1,
                        "Probing {type_name} driver '{}' skipped due to earlier crash",
                        Bytes(d.name)
                    );

                    disable_hardware_acceleration(
                        STR_VIDEO_DRIVER_ERROR_HARDWARE_ACCELERATION_CRASH,
                    );
                    continue;
                }

                /* Write empty file to note we are attempting hardware acceleration. */
                fio_fopen_file(HWACCELERATION_TEST_FILE, b"w", Subdirectory::BASE_DIR, None);
            }

            /* Keep old driver in case we need to switch back, or may still need to process an OS callback. */
            let oldd = exchange_active_driver(r#type, None);
            let newd = Active::new(&d);

            let Err(err) = newd.driver.start(&[]) else {
                debug!(
                    driver,
                    1,
                    "Successfully probed {type_name} driver '{}'",
                    Bytes(d.name)
                );
                exchange_active_driver(r#type, Some(newd));
                if let Some(oldd) = oldd {
                    oldd.driver.destroy();
                }
                return;
            };

            exchange_active_driver(r#type, oldd);
            debug!(
                driver,
                1,
                "Probing {type_name} driver '{}' failed with error: {}",
                Bytes(d.name),
                Bytes(&err)
            );

            if accelerated && video_hw_accel() {
                disable_hardware_acceleration(STR_VIDEO_DRIVER_ERROR_NO_HARDWARE_ACCELERATION);
            }
            newd.driver.destroy();
        }
    }
    user_error(&format(format_args!(
        "Couldn't find any suitable {type_name} driver"
    )));
}

/// Extract the driver name and the parameter list, as `std::getline` does: the name ends at the
/// first colon and each parameter at a comma, and nothing follows a delimiter at the end.
fn split_name(name: &[u8]) -> (&[u8], Vec<&[u8]>) {
    let dname = name.split(|&c| c == b':').next().unwrap_or_default();
    let buffer = name.get(dname.len() + 1..).unwrap_or_default();
    let mut parms: Vec<&[u8]> = buffer.split(|&c| c == b',').collect();
    parms.pop_if(|last| last.is_empty());
    (dname, parms)
}

/// Load the driver that `name` asks `SelectDriverImpl` for.
fn load_driver(name: &[u8], r#type: DriverType) {
    let type_name = r#type.name();
    let (dname, parms) = split_name(name);

    /* Find this driver */
    for d in factories(r#type) {
        /* Check driver name */
        if !native_str_equals_ignore_case(dname, d.name) {
            continue;
        }

        /* Found our driver, let's try it */
        let newd = Active::new(&d);
        if let Err(err) = newd.driver.start(&parms) {
            user_error(&format(format_args!(
                "Unable to load driver '{}'. The error was: {}",
                Bytes(d.name),
                Bytes(&err)
            )));
        }

        debug!(
            driver,
            1,
            "Successfully loaded {type_name} driver '{}'",
            Bytes(d.name)
        );
        if let Some(oldd) = exchange_active_driver(r#type, Some(newd)) {
            oldd.driver.destroy();
        }
        return;
    }
    user_error(&format(format_args!(
        "No such {type_name} driver: {}\n",
        Bytes(dname)
    )));
}

/// `VideoDriver::GetInstance()`: the published C++ object, or null. Any thread may ask, a fatal
/// error's and the crash handler's included.
pub(crate) fn video_driver() -> *mut c_void {
    ACTIVE_VIDEO_DRIVER.load(Ordering::Acquire)
}

/// `if (VideoDriver::GetInstance() != nullptr) VideoDriver::GetInstance()->Stop()`, on any thread.
pub(crate) fn stop_video_driver() {
    let driver = video_driver();
    if !driver.is_null() {
        (services().stop)(driver);
    }
}

/// `ShutdownDrivers`: shuts down all active drivers.
pub(crate) fn shutdown_drivers() {
    for active in DriverType::ALL.into_iter().filter_map(active_driver) {
        active.driver.stop();
    }
}

/// `MarkVideoDriverOperational`: mark the current video driver as operational.
fn mark_video_driver_operational() {
    /* As part of the detection whether the GPU driver crashes the game,
     * and as we are operational now, remove the hardware acceleration
     * test-file. */
    let filename = fio_find_full_path(Subdirectory::BASE_DIR, HWACCELERATION_TEST_FILE);
    if !filename.is_empty() {
        fio_remove(&filename);
    }
}

/// `GetDriversInfo`: build a human readable list of available drivers, grouped by type.
pub(crate) fn get_drivers_info() -> Vec<u8> {
    let mut output = Vec::new();
    // Writing to a `Vec` reports no error.
    for r#type in DriverType::ALL {
        let _ = writeln!(output, "List of {} drivers:", r#type.name());

        for priority in (0..=10).rev() {
            for d in factories(r#type).filter(|d| d.priority == priority) {
                let padding = 18_usize.saturating_sub(compute_width(d.name));
                output.extend(std::iter::repeat_n(b' ', padding));
                output.extend_from_slice(d.name);
                output.extend_from_slice(b": ");
                output.extend_from_slice(d.description);
                output.push(b'\n');
            }
        }

        output.push(b'\n');
    }
    output
}

/* Exports for the C++ drivers, their factories and the start and end of the game (driver.h). They
 * retire with their callers: #1521 PR 2b and #1522. */

/// Bind the table for the process.
#[expect(unsafe_code, reason = "exports the binding under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_driver_bind(table: *const Services) {
    SERVICES.exchange(table);
}

/// `DriverFactoryBase::DriverFactoryBase`: whether the map had no driver of the name yet.
///
/// # Safety
/// `name` and `description` view bytes that live for the process, and `type` is a `Driver::Type`.
#[expect(unsafe_code, reason = "an export over the caller's live bytes")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_driver_register(
    r#type: u8,
    priority: i32,
    name: ByteSpan,
    description: ByteSpan,
    factory: *const c_void,
) -> u8 {
    // SAFETY: This function's contract.
    let (name, description) = unsafe { (name.bytes(), description.bytes()) };
    let factory = DriverFactory {
        r#type: DriverType(r#type),
        priority,
        name,
        description,
        maker: Maker::Native(factory),
    };
    register(factory).into()
}

/// Add the factory, unless the map has a driver of its type and name: whether it had none.
fn register(factory: DriverFactory) -> bool {
    let typed_name = typed_name(factory.r#type, factory.name);
    with_drivers(|drivers| {
        let is_new = !drivers.contains_key(&typed_name);
        // `std::map::insert` keeps the entry it finds.
        drivers
            .entry(typed_name)
            .or_insert_with(|| Rc::new(factory));
        is_new
    })
}

/// `DriverFactoryBase::~DriverFactoryBase`: whether the map had the driver.
///
/// # Safety
/// `name` views live bytes, and `type` is a `Driver::Type`.
#[expect(unsafe_code, reason = "an export over the caller's live bytes")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_driver_unregister(r#type: u8, name: ByteSpan) -> u8 {
    // SAFETY: This function's contract.
    let typed_name = typed_name(DriverType(r#type), unsafe { name.bytes() });
    with_drivers(|drivers| drivers.remove(&typed_name))
        .is_some()
        .into()
}

/// The destruction of the array of `GetActiveDriver` at the end of the process: the last type
/// goes first.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_driver_destroy_active() {
    for r#type in DriverType::ALL.into_iter().rev() {
        if let Some(active) = active_driver(r#type) {
            active.driver.destroy();
            exchange_active_driver(r#type, None);
        }
    }
}

/// [`mark_video_driver_operational`].
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_driver_mark_video_operational() {
    mark_video_driver_operational();
}

/// [`active_driver_name`], which lives for the process; a null pointer without an active driver.
///
/// # Safety
/// `type` is a `Driver::Type`.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_driver_active_name(r#type: u8) -> ByteSpan {
    active_driver_name(DriverType(r#type)).map_or(ByteSpan::EMPTY, ByteSpan::of)
}

/// [`parameter_value`]: a view into the parameter `p`, or a null pointer if it is not of the name.
/// `GetDriverParam` asks for each parameter of the C++ list.
///
/// # Safety
/// Both spans view live bytes at pointers that are not null.
#[expect(unsafe_code, reason = "an export over the caller's live bytes")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_driver_param(p: ByteSpan, name: ByteSpan) -> ByteSpan {
    // SAFETY: This function's contract.
    let (p, name) = unsafe { (p.bytes(), name.bytes()) };
    parameter_value(p, name).map_or(ByteSpan::EMPTY, ByteSpan::of)
}

/// [`integer_value`].
///
/// # Safety
/// Both spans view live bytes.
#[expect(unsafe_code, reason = "an export over the caller's live bytes")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_driver_param_int(name: ByteSpan, p: ByteSpan) -> i32 {
    // SAFETY: This function's contract.
    unsafe { integer_value(name.bytes(), p.bytes()) }
}

/// What the tests of other modules need of the drivers.
#[cfg(test)]
pub(crate) mod testing {
    use super::{
        Active, Driver, DriverType, SERVICES, Services, SoundDriver, exchange_active_driver,
    };

    /// Make a C++ object that is not there the active video driver of the test's process, whose
    /// stop does nothing.
    pub(crate) fn set_absent_video_driver() {
        SERVICES.exchange(crate::test_kit::leak(Services {
            stop: crate::test_tables::noop1,
            ..Services::TEST_TABLE
        }));
        let driver = std::ptr::NonNull::dangling().as_ptr();
        let active = Active {
            driver: Driver::Native(driver),
            name: b"absent",
        };
        exchange_active_driver(DriverType::DT_VIDEO, Some(active));
    }

    /// Make `driver` the active sound driver of the test's process, without starting it.
    pub(crate) fn set_sound_driver(driver: &'static dyn SoundDriver) {
        let active = Active {
            driver: Driver::Sound(driver),
            name: b"test",
        };
        exchange_active_driver(DriverType::DT_SOUND, Some(active));
    }
}

#[cfg(test)]
mod tests;
