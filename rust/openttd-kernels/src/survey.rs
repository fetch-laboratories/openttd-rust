/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `survey.cpp`: functions to survey the current game, for the crash log and the network
//! survey, with `SurveyGamelog` of `crashlog.cpp` and `SurveyOS` of `survey_unix.cpp` and
//! `survey_win.cpp`. Here are the bodies whose state is in Rust; C++ keeps the others.
//!
//! Contract: every entry runs under the game-state mutex or in the crash handler, on a live
//! null value that nothing else accesses.
//!
//! In the crash handler the state may be damaged, and reading it can crash again. The entry is
//! then left where it is, and the log goes on behind it (`crashlog.rs`). So an entry takes no
//! lock, and what it holds while it reads the state is memory alone, which the crash loses. A
//! panic is such a crash too, but on Windows a second one in a log would lose all of it:
//! arithmetic on the state wraps, as in the original, and nothing indexes by it with a check of
//! its own.

mod libraries;

pub(crate) use libraries::survey_libraries;

use crate::base_media_base::{BaseSet, Set};
use crate::base_media_graphics::GraphicsSet;
use crate::base_media_music::MusicSet;
use crate::base_media_sounds::SoundsSet;
use crate::company::CompanyRef;
use crate::company_base::CompanyInfrastructure;
use crate::driver::{DriverType, active_driver_name};
use crate::fontcache::get_font_name;
use crate::gfx_type::FontSize;
use crate::json::Value;
use crate::math::{ceil, ceil_div};
use crate::newgrf_config::{GRFConfig, GRFConfigFlag, GRFPalette, GRFStatus};
use crate::raw_field::read_field;
use crate::script_info::Info;
use crate::services::Services;
use crate::settings::{GENERIC_SETTING_TABLES, SettingTable, custom_currency};
use crate::settings_type::{settings_client, settings_game};
use crate::social_integration::{SocialIntegrationPlugin, State};
use crate::table::settings::{COMPANY_SETTINGS, CURRENCY_SETTINGS, MISC_SETTINGS};
use crate::timer_game_common::{self as clock, ClockServices};
use crate::timer_game_tick::tick_counter;
use crate::vehicle_type::VehicleType;
use crate::{timer_game_calendar, timer_game_economy};
use std::ffi::c_void;

/// `_vehicle_type_to_string`: lookup table to convert a `VehicleType` to a string.
const VEHICLE_TYPE_TO_STRING: [(VehicleType, &str); 4] = [
    (VehicleType::VEH_TRAIN, "train"),
    (VehicleType::VEH_ROAD, "roadveh"),
    (VehicleType::VEH_SHIP, "ship"),
    (VehicleType::VEH_AIRCRAFT, "aircraft"),
];

/// The JSON text of a `GRFStatus`; a value outside the enumeration has the first one's.
const fn grf_status_to_string(status: GRFStatus) -> &'static str {
    match status {
        GRFStatus::GCS_DISABLED => "disabled",
        GRFStatus::GCS_NOT_FOUND => "not found",
        GRFStatus::GCS_INITIALISED => "initialised",
        GRFStatus::GCS_ACTIVATED => "activated",
        _ => "unknown",
    }
}

/// The JSON text of a `SocialIntegrationPlugin::State`; a value outside the enumeration has the
/// first one's.
const fn plugin_state_to_string(state: State) -> &'static str {
    match state {
        State::FAILED => "failed",
        State::PLATFORM_NOT_RUNNING => "platform_not_running",
        State::UNLOADED => "unloaded",
        State::DUPLICATE => "duplicate",
        State::UNSUPPORTED_API => "unsupported_api",
        State::INVALID_SIGNATURE => "invalid_signature",
        _ => "running",
    }
}

/// `fmt::format("{}.{}", info->GetName(), info->GetVersion())` of a live info.
#[expect(unsafe_code, reason = "reads the live info in place")]
fn script_name(info: *const Info) -> Value {
    let version = read_field!(info, version);
    // SAFETY: The module's contract; the borrow ends with the statement.
    let mut name = unsafe { &(*info).name }.to_vec();
    name.extend_from_slice(format!(".{version}").as_bytes());
    Value::String(name)
}

/// `SurveyOpenTTD`: convert generic `OpenTTD` information to JSON.
pub(crate) fn survey_openttd(survey: &mut Value, shared: &Services) {
    let revision = crate::rev::revision(shared);
    let text = |bytes: &[u8]| Value::String(bytes.to_vec());
    if let Some(version) = survey.member(b"version") {
        version.set("revision", text(revision.revision()));
        version.set("modified", u32::from(revision.revision_modified).into());
        version.set("tagged", u32::from(revision.revision_tagged).into());
        version.set("hash", text(revision.revision_hash()));
        version.set("newgrf", format!("{:X}", revision.newgrf_version).into());
        version.set("content", text(revision.content_version()));
    }
    survey.set("build_date", text(revision.build_date()));
    survey.set("bits", usize::BITS.into());
    survey.set(
        "endian",
        if cfg!(target_endian = "little") {
            "little"
        } else {
            "big"
        }
        .into(),
    );
    survey.set(
        "dedicated_build",
        if cfg!(openttd_dedicated) { "yes" } else { "no" }.into(),
    );
}

/// `SurveyGameSession`: convert game session information to JSON.
#[expect(unsafe_code, reason = "a borrow of the serialized savegame ID")]
pub(crate) fn survey_game_session(survey: &mut Value) {
    // SAFETY: The module's contract; the borrow ends with the copy.
    let id = unsafe { &*crate::session::savegame_id() }.clone();
    survey.set("id", Value::String(id));
    survey.set(
        "seconds",
        Value::NumberInteger(crate::session::session_seconds()),
    );
    if let Some(savegame_size) = crate::session::savegame_size() {
        survey.set("savegame_size", Value::NumberUnsigned(savegame_size as u64));
    }
}

/// `fmt::format("{}.{}", set.name, fmt::join(set.version, "."))`.
fn format_base_set(set: &BaseSet) -> Vec<u8> {
    let mut out = set.name.to_vec();
    out.push(b'.');
    for (index, part) in set.version.iter().enumerate() {
        if index != 0 {
            out.push(b'.');
        }
        out.extend_from_slice(part.to_string().as_bytes());
    }
    out
}

/// `SurveyConfiguration`: convert generic game information to JSON.
#[expect(
    unsafe_code,
    reason = "reads the used graphics set and its optional extra config in place"
)]
pub(crate) fn survey_configuration(survey: &mut Value) {
    let network = if crate::network::networking() {
        if crate::network::network_server() {
            "server"
        } else {
            "client"
        }
    } else {
        "no"
    };
    survey.set("network", network.into());

    if let Some(lang) = crate::language::current_language()
        && let Some(language) = survey.member(b"language")
    {
        language.set("filename", Value::String(crate::language::filename(lang)));
        language.set(
            "name",
            Value::String(crate::stdio::until_nul(&lang.header.name).to_vec()),
        );
        language.set(
            "isocode",
            Value::String(crate::stdio::until_nul(&lang.header.isocode).to_vec()),
        );
    }
    if let Some(blitter) = crate::blitter::get_current_blitter() {
        survey.set("blitter", blitter.name().into());
    }
    if let Some(name) = active_driver_name(DriverType::DT_MUSIC) {
        survey.set("music_driver", Value::String(name.to_vec()));
    }
    if let Some(name) = active_driver_name(DriverType::DT_SOUND) {
        survey.set("sound_driver", Value::String(name.to_vec()));
    }
    if let Some(video) = crate::video_driver::active() {
        if let Some(name) = active_driver_name(DriverType::DT_VIDEO) {
            survey.set("video_driver", Value::String(name.to_vec()));
        }
        survey.set(
            "video_info",
            Value::String(crate::video_driver::info_string(video)),
        );
    }
    let graphics = GraphicsSet::media().get_used_set();
    if !graphics.is_null() {
        // SAFETY: The module's contract: a set in a list is never freed.
        let graphics = unsafe { &*graphics };
        survey.set(
            "graphics_set",
            Value::String(format_base_set(&graphics.base)),
        );
        let params = graphics.extra_config().map_or_else(Vec::new, |cfg| {
            cfg.param.iter().map(|&v| v.into()).collect()
        });
        survey.set("graphics_set_parameters", Value::Array(params));
    }
    if let Some(music) = MusicSet::media().used_base_set() {
        survey.set("music_set", Value::String(format_base_set(music)));
    }
    if let Some(sounds) = SoundsSet::media().used_base_set() {
        survey.set("sound_set", Value::String(format_base_set(sounds)));
    }
}

/// `SurveyCompiler`: convert compiler information to JSON. That is `rustc`, which compiles the
/// game; the original names its C++ compiler.
pub(crate) fn survey_compiler(survey: &mut Value) {
    /// What `rustc -V` prints: its name, its version, and in brackets its commit.
    const RUSTC: &str = env!("OPENTTD_RUSTC_VERSION");
    survey.set("name", "rustc".into());
    survey.set("version", RUSTC.split(' ').nth(1).unwrap_or(RUSTC).into());
    survey.set("extra", RUSTC.into());
}

/// `SurveyFont`: convert font information to JSON.
pub(crate) fn survey_font(survey: &mut Value) {
    for (key, fs) in [
        ("small", FontSize::FS_SMALL),
        ("medium", FontSize::FS_NORMAL),
        ("large", FontSize::FS_LARGE),
        ("mono", FontSize::FS_MONO),
    ] {
        survey.set(key, Value::String(get_font_name(fs)));
    }
}

/// `SurveySettingsTable`: convert a settings table to JSON. `object` is the object to get the
/// settings from, and `skip_if_default` skips any settings that are on their default value.
fn survey_settings_table(
    survey: &mut Value,
    table: SettingTable,
    object: *mut c_void,
    skip_if_default: bool,
) {
    for sd in table {
        /* Skip any old settings we no longer save/load. */
        if !sd.save.is_currently_valid() {
            continue;
        }

        if skip_if_default && sd.is_default_value(object) {
            continue;
        }
        if let Some(value) = survey.member(sd.name()) {
            *value = Value::String(sd.format_value(object));
        }
    }
}

/// `SurveySettings`: convert settings to JSON.
pub(crate) fn survey_settings(survey: &mut Value, skip_if_default: bool) {
    let none = std::ptr::null_mut();
    survey_settings_table(survey, MISC_SETTINGS, none, skip_if_default);
    #[cfg(all(windows, not(openttd_dedicated)))]
    survey_settings_table(
        survey,
        crate::settings::win32_settings(),
        none,
        skip_if_default,
    );
    let game = std::ptr::from_ref(settings_game()).cast_mut().cast();
    for table in GENERIC_SETTING_TABLES {
        survey_settings_table(survey, table, game, skip_if_default);
    }
    survey_settings_table(
        survey,
        CURRENCY_SETTINGS,
        custom_currency(),
        skip_if_default,
    );
    let company = settings_client().company.as_ptr().cast();
    survey_settings_table(survey, COMPANY_SETTINGS, company, skip_if_default);
}

/// `SurveyCompanies`: convert company information to JSON.
pub(crate) fn survey_companies(survey: &mut Value, shared: &Services) {
    for c in crate::company_base::iterate(shared, 0) {
        let c = CompanyRef(c);
        let index = c.index();
        let info = crate::ai::get_info(index);
        if let Some(company) = survey.member(index.base().to_string().as_bytes()) {
            survey_company(company, c, info);
        }
    }
}

/// The body of `SurveyCompanies`' loop: one company, whose AI has `info` if it has an AI.
#[expect(unsafe_code, reason = "reads the live company in place")]
fn survey_company(company: &mut Value, c: CompanyRef, info: *const Info) {
    if info.is_null() {
        company.set("type", "human".into());
    } else {
        company.set("type", "ai".into());
        company.set("script", script_name(info));
    }

    if let Some(vehicles) = company.member(b"vehicles") {
        for (r#type, name) in VEHICLE_TYPE_TO_STRING {
            let amount = crate::company::num_vehicle(c, r#type);
            vehicles.set(name, u32::from(amount).into());
        }
    }

    if let Some(infrastructure) = company.member(b"infrastructure") {
        let counts: *const CompanyInfrastructure = c.infrastructure();
        // SAFETY: The module's contract: the company is live and serialized.
        let (road, tram, rail) = unsafe {
            (
                CompanyInfrastructure::get_road_total(counts),
                CompanyInfrastructure::get_tram_total(counts),
                CompanyInfrastructure::get_rail_total(counts),
            )
        };
        infrastructure.set("road", road.into());
        infrastructure.set("tram", tram.into());
        infrastructure.set("rail", rail.into());
        infrastructure.set("signal", read_field!(counts, signal).into());
        infrastructure.set("water", read_field!(counts, water).into());
        infrastructure.set("station", read_field!(counts, station).into());
        infrastructure.set("airport", read_field!(counts, airport).into());
    }
}

/// `SurveyTimers`: convert timer information to JSON.
pub(crate) fn survey_timers(survey: &mut Value) {
    let ticks = tick_counter();
    survey.set("ticks", Value::NumberUnsigned(ticks));

    let ymd = timer_game_economy::convert_date_to_ymd(clock::economy_date());
    let fract = clock::economy_date_fract();
    let economy = format_date(ymd.year.base(), ymd.month, ymd.day, fract);
    survey.set("economy", economy.into());

    let ymd = timer_game_calendar::convert_date_to_ymd(clock::calendar_date());
    let fract = clock::calendar_date_fract();
    let calendar = format_date(ymd.year.base(), ymd.month, ymd.day, fract);
    survey.set("calendar", calendar.into());
}

/// The format of both dates of `SurveyTimers`.
fn format_date(year: i32, month: clock::Month, day: clock::Day, fract: clock::DateFract) -> String {
    let month = i32::from(month) + 1;
    format!("{year:04}-{month:02}-{day:02} ({fract})")
}

/// `SurveyGrfs`: convert GRF information to JSON.
#[expect(unsafe_code, reason = "reads the live configs in place")]
pub(crate) fn survey_grfs(survey: &mut Value) {
    // SAFETY: The module's contract: the list and its configs are live and nothing here
    // changes them.
    for &c in unsafe { &*crate::newgrf_config::grfconfig() } {
        // SAFETY: As above.
        survey_grf(survey, unsafe { &*c });
    }
}

/// The body of `SurveyGrfs`' loop: one config.
fn survey_grf(survey: &mut Value, c: &GRFConfig) {
    let grfid = c.ident.grfid.swap_bytes();
    let Some(grf) = survey.member(format!("{grfid:08x}").as_bytes()) else {
        return;
    };

    let md5sum = crate::byte_strings::array_as_hex(&c.ident.md5sum);
    grf.set("md5sum", Value::String(md5sum));
    grf.set("status", grf_status_to_string(c.status).into());

    let palette = |mask: GRFPalette| GRFPalette::from_underlying(c.palette & mask.to_underlying());
    match palette(GRFPalette::GRFP_GRF_MASK) {
        GRFPalette::GRFP_GRF_UNSET => grf.set("palette", "unset".into()),
        GRFPalette::GRFP_GRF_DOS => grf.set("palette", "dos".into()),
        GRFPalette::GRFP_GRF_WINDOWS => grf.set("palette", "windows".into()),
        GRFPalette::GRFP_GRF_ANY => grf.set("palette", "any".into()),
        _ => {}
    }
    match palette(GRFPalette::GRFP_BLT_MASK) {
        GRFPalette::GRFP_BLT_UNSET => grf.set("blitter", "unset".into()),
        GRFPalette::GRFP_BLT_32BPP => grf.set("blitter", "32bpp".into()),
        _ => {}
    }

    let is_static = c.flags.test(GRFConfigFlag::Static);
    grf.set("is_static", Value::Boolean(is_static));
    let parameters = c.param.iter().map(|&value| value.into()).collect();
    grf.set("parameters", Value::Array(parameters));
}

/// `SurveyGameScript`: convert game-script information to JSON.
pub(crate) fn survey_game_script(survey: &mut Value) {
    let info = crate::game::get_info();
    if info.is_null() {
        return;
    }

    *survey = script_name(info);
}

/// `SurveyGamelog`: writes the gamelog data to the buffer, as an array of its lines.
pub(crate) fn survey_gamelog(survey: &mut Value) {
    *survey = Value::Array(Vec::new());

    crate::gamelog::print(|s| {
        if let Value::Array(lines) = survey {
            lines.push(Value::String(s.to_vec()));
        }
    });
}

/// `SurveyRecentNews` (`crashlog.cpp`): writes up to 32 (actually 33, as the original checks
/// `if (++i > 32) break;`) recent news messages to the buffer, with the most recent first.
pub(crate) fn survey_recent_news(survey: &mut Value) {
    *survey = Value::Array(Vec::new());

    crate::news_gui::for_each_survey_news_item(|news| {
        let ymd = timer_game_calendar::convert_date_to_ymd(news.date);
        let mut line = format!(
            "({}-{:02}-{:02}) String: ",
            ymd.year.base(),
            u32::from(ymd.month) + 1,
            ymd.day,
        )
        .into_bytes();
        line.extend_from_slice(&news.get_status_text());
        line.extend_from_slice(
            format!(
                ", Type: {}, Ref1: {}, {}, Ref2: {}, {}",
                news.r#type.to_underlying(),
                news.ref1.variant_index(),
                crate::news_gui::serialise_news_reference(news.ref1),
                news.ref2.variant_index(),
                crate::news_gui::serialise_news_reference(news.ref2),
            )
            .as_bytes(),
        );
        if let Value::Array(entries) = survey {
            entries.push(Value::String(line));
        }
    });
}

/// `SurveyPlugins`: convert plugin information to JSON.
#[expect(unsafe_code, reason = "reads the live plugins in place")]
pub(crate) fn survey_plugins(survey: &mut Value) {
    for plugin in crate::social_integration::get_plugins() {
        // SAFETY: The module's contract: nothing here changes or frees a plugin.
        survey_plugin(survey, unsafe { &*plugin });
    }
}

/// The body of `SurveyPlugins`' loop: one plugin, in the array of its platform.
fn survey_plugin(survey: &mut Value, plugin: &SocialIntegrationPlugin) {
    let Some(platform) = survey.member(&plugin.social_platform) else {
        return;
    };
    let Some(entry) = platform.push_back(Value::Null) else {
        return;
    };
    entry.set("name", Value::String(plugin.name.clone()));
    entry.set("version", Value::String(plugin.version.clone()));
    entry.set("basepath", Value::String(plugin.basepath.clone()));
    entry.set("state", plugin_state_to_string(plugin.state).into());
}

/// `SurveyMemoryToText`: change the bytes of memory into a textual version rounded up to the
/// biggest unit.
///
/// For example, 16751108096 would become 16 GiB.
#[expect(
    clippy::cast_possible_truncation,
    reason = "CeilDiv takes a uint, and so the original loses the high bits of the KiB too"
)]
fn survey_memory_to_text(memory: u64) -> String {
    let memory = memory / 1024; // KiB
    let memory = ceil_div(memory as u32, 1024); // MiB

    // Anything above 512 MiB we represent in GiB.
    if memory > 512 {
        return format!("{} GiB", ceil_div(memory, 1024));
    }

    // Anything above 64 MiB we represent in a multiplier of 128 MiB.
    if memory > 64 {
        return format!("{} MiB", ceil(memory, 128));
    }

    // Anything else in a multiplier of 4 MiB.
    format!("{} MiB", ceil(memory, 4))
}

/// `SurveyOS`: convert information of the operating system to JSON.
#[cfg(unix)]
#[expect(
    unsafe_code,
    reason = "system calls over a local record, and its strings"
)]
#[expect(
    clippy::cast_sign_loss,
    reason = "the original's product of two long is passed as a uint64_t"
)]
pub(crate) fn survey_os(json: &mut Value) {
    use std::ffi::{CStr, c_char};

    /// A string of the record.
    fn text(name: &[c_char]) -> Value {
        // SAFETY: The system terminates every string of the record.
        let name = unsafe { CStr::from_ptr(name.as_ptr()) };
        Value::String(name.to_bytes().to_vec())
    }

    let mut name = std::mem::MaybeUninit::<libc::utsname>::uninit();
    // SAFETY: A writable record.
    if unsafe { libc::uname(name.as_mut_ptr()) } < 0 {
        json.set("os", "Unix".into());
        return;
    }
    // SAFETY: The call succeeded, and filled the record.
    let name = unsafe { name.assume_init_ref() };

    json.set("os", text(&name.sysname));
    json.set("release", text(&name.release));
    json.set("machine", text(&name.machine));
    json.set("version", text(&name.version));

    // SAFETY: Calls without a precondition.
    let (pages, page_size) = unsafe {
        (
            libc::sysconf(libc::_SC_PHYS_PAGES),
            libc::sysconf(libc::_SC_PAGE_SIZE),
        )
    };
    let memory = pages.wrapping_mul(page_size) as u64;
    json.set("memory", survey_memory_to_text(memory).into());
    json.set("hardware_concurrency", hardware_concurrency().into());
}

/// `std::thread::hardware_concurrency()` of the GNU C++ library. Rust's
/// `available_parallelism` also reads the quota of a container.
#[cfg(unix)]
#[expect(unsafe_code, reason = "a C library call without a precondition")]
fn hardware_concurrency() -> u32 {
    unsafe extern "C" {
        fn get_nprocs() -> std::ffi::c_int;
    }
    // SAFETY: It has no precondition.
    unsafe { get_nprocs() }.cast_unsigned()
}

/// `SurveyOS`: convert information of the operating system to JSON.
#[cfg(windows)]
#[expect(unsafe_code, reason = "system calls over local records")]
pub(crate) fn survey_os(json: &mut Value) {
    use windows_sys::Win32::System::SystemInformation::{
        GetVersionExA, GlobalMemoryStatusEx, MEMORYSTATUSEX, OSVERSIONINFOA,
    };
    /// `sizeof(T)` as the member that tells the system the record's version.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the size of a small record into the original's DWORD"
    )]
    const fn size_of_record<T>() -> u32 {
        size_of::<T>() as u32
    }

    let mut os = OSVERSIONINFOA {
        dwOSVersionInfoSize: size_of_record::<OSVERSIONINFOA>(),
        ..Default::default()
    };
    // SAFETY: A writable record that says its size.
    unsafe { GetVersionExA(&raw mut os) };

    json.set("os", "Windows".into());
    let mut release = format!(
        "{}.{}.{} (",
        os.dwMajorVersion, os.dwMinorVersion, os.dwBuildNumber
    )
    .into_bytes();
    let version = os.szCSDVersion.map(i8::cast_unsigned);
    release.extend_from_slice(crate::stdio::until_nul(&version));
    release.push(b')');
    json.set("release", Value::String(release));

    let mut status = MEMORYSTATUSEX {
        dwLength: size_of_record::<MEMORYSTATUSEX>(),
        ..Default::default()
    };
    // SAFETY: A writable record that says its size.
    unsafe { GlobalMemoryStatusEx(&raw mut status) };

    json.set("memory", survey_memory_to_text(status.ullTotalPhys).into());
    json.set("hardware_concurrency", hardware_concurrency().into());
}

/// `std::thread::hardware_concurrency()` of Microsoft's C++ library. Rust's
/// `available_parallelism` could differ from it.
#[cfg(windows)]
#[expect(unsafe_code, reason = "a system call over a local record")]
fn hardware_concurrency() -> u32 {
    use windows_sys::Win32::System::SystemInformation::{GetNativeSystemInfo, SYSTEM_INFO};
    let mut info = SYSTEM_INFO::default();
    // SAFETY: A writable record.
    unsafe { GetNativeSystemInfo(&raw mut info) };
    info.dwNumberOfProcessors
}

/// `SurveyCompanies`.
///
/// # Safety
/// The module's contract.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export over a live value")]
pub unsafe extern "C" fn openttd_rust_survey_companies(
    survey: *mut Value,
    services: &ClockServices,
) {
    // SAFETY: The module's contract.
    survey_companies(unsafe { &mut *survey }, services.shared());
}

/// `SurveyConfiguration`.
///
/// # Safety
/// The module's contract.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export over a live value")]
pub unsafe extern "C" fn openttd_rust_survey_configuration(survey: *mut Value) {
    // SAFETY: The module's contract.
    survey_configuration(unsafe { &mut *survey });
}

/// `SurveyCompiler`.
///
/// # Safety
/// The module's contract.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export over a live value")]
pub unsafe extern "C" fn openttd_rust_survey_compiler(survey: *mut Value) {
    // SAFETY: The module's contract.
    survey_compiler(unsafe { &mut *survey });
}

/// `SurveyFont`.
///
/// # Safety
/// The module's contract.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export over a live value")]
pub unsafe extern "C" fn openttd_rust_survey_font(survey: *mut Value) {
    // SAFETY: The module's contract.
    survey_font(unsafe { &mut *survey });
}

/// `SurveyGameSession`.
///
/// # Safety
/// The module's contract.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export over a live value")]
pub unsafe extern "C" fn openttd_rust_survey_game_session(survey: *mut Value) {
    // SAFETY: The module's contract.
    survey_game_session(unsafe { &mut *survey });
}

/// `SurveyLibraries`.
///
/// # Safety
/// The module's contract.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export over a live value")]
pub unsafe extern "C" fn openttd_rust_survey_libraries(survey: *mut Value) {
    // SAFETY: The module's contract.
    survey_libraries(unsafe { &mut *survey });
}

/// `SurveyOpenTTD`.
///
/// # Safety
/// The module's contract.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export over a live value")]
pub unsafe extern "C" fn openttd_rust_survey_openttd(survey: *mut Value, shared: &Services) {
    // SAFETY: The module's contract.
    survey_openttd(unsafe { &mut *survey }, shared);
}

/// `SurveyGameScript`.
///
/// # Safety
/// The module's contract.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export over a live value")]
pub unsafe extern "C" fn openttd_rust_survey_game_script(survey: *mut Value) {
    // SAFETY: The module's contract.
    survey_game_script(unsafe { &mut *survey });
}

/// `SurveyGrfs`.
///
/// # Safety
/// The module's contract.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export over a live value")]
pub unsafe extern "C" fn openttd_rust_survey_grfs(survey: *mut Value) {
    // SAFETY: The module's contract.
    survey_grfs(unsafe { &mut *survey });
}

/// `SurveyOS`.
///
/// # Safety
/// The module's contract.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export over a live value")]
pub unsafe extern "C" fn openttd_rust_survey_os(survey: *mut Value) {
    // SAFETY: The module's contract.
    survey_os(unsafe { &mut *survey });
}

/// `SurveyPlugins`.
///
/// # Safety
/// The module's contract.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export over a live value")]
pub unsafe extern "C" fn openttd_rust_survey_plugins(survey: *mut Value) {
    // SAFETY: The module's contract.
    survey_plugins(unsafe { &mut *survey });
}

/// `SurveySettings`.
///
/// # Safety
/// The module's contract.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export over a live value")]
pub unsafe extern "C" fn openttd_rust_survey_settings(survey: *mut Value, skip_if_default: u8) {
    // SAFETY: The module's contract.
    survey_settings(unsafe { &mut *survey }, skip_if_default != 0);
}

/// `SurveyTimers`.
///
/// # Safety
/// The module's contract.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export over a live value")]
pub unsafe extern "C" fn openttd_rust_survey_timers(survey: *mut Value) {
    // SAFETY: The module's contract.
    survey_timers(unsafe { &mut *survey });
}

#[cfg(test)]
mod tests;
