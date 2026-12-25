/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Functions related to news (`news_func.h`).
//!
//! The inline wrappers of `news_func.h` are ported here; they call the native `AddNewsItem`
//! (`news_gui.cpp`), which owns the news list until the GUI is ported. The native table is
//! bound once for the process, as `console.rs` binds its table; it also carries the string
//! services of `strings_func.rs`, `ShowErrorMessage` of `error.rs`, `NetworkTextMessage` of
//! `network_internal.rs`, `NetworkServerSendChat` of `network_server.rs` and the
//! `CompanyNewsInformation` services of `news_type.rs`. Every service is a synchronous
//! `noexcept` call that holds no Rust borrow.

use crate::encoded::Descriptor;
use crate::industry_type::IndustryID;
use crate::news_type::{
    AdviceType, NewsAllocatedData, NewsFlag, NewsFlags, NewsReference, NewsReferenceRecord,
    NewsStyle, NewsType,
};
use crate::services::ByteSpan;
use crate::station_type::StationID;
use crate::strings_type::EncodedString;
use crate::tile_type::TileIndex;
use crate::vehicle_type::VehicleID;
use std::ffi::c_void;
use std::sync::OnceLock;

/// Receives the bytes of a native `std::string` during the call that produced it.
pub type Sink = extern "C" fn(*mut c_void, *const u8, usize);

crate::abi::service_table! {
    fn abi_service_table;
    /// Native news and string services.
    "OpenTTDNewsServices" ["news"] => pub struct Services {
        /// `AddNewsItem`.
        pub add_news_item: extern "C" fn(*const AddNewsItemArgs),
        /// The `WITH_ASSERT` check of `GetEncodedStringWithArgs` on a string parameter beginning
        /// with this codepoint, of this encoded length (`AssertRustEncoded`).
        pub assert_encoded: extern "C" fn(u32, usize),
        /// Sink `CompanyNewsInformation::company_name`.
        pub company_news_company_name: extern "C" fn(*const NewsAllocatedData, extern "C" fn(*mut c_void, *const u8, usize), *mut c_void),
        /// `new CompanyNewsInformation(title, c, other)`; `other` is null when not relevant.
        pub company_news_information: extern "C" fn(
            u32,
            *const crate::company_type::OpenTTDCompany,
            *const crate::company_type::OpenTTDCompany,
        ) -> *mut NewsAllocatedData,
        /// Sink `CompanyNewsInformation::other_company_name`.
        pub company_news_other_company_name: extern "C" fn(*const NewsAllocatedData, extern "C" fn(*mut c_void, *const u8, usize), *mut c_void),
        /// `DeleteIndustryNews`.
        pub delete_industry_news: extern "C" fn(u16),
        /// `DeleteStationNews`.
        pub delete_station_news: extern "C" fn(u16),
        /// `DeleteVehicleNews`.
        pub delete_vehicle_news: extern "C" fn(u32, u8),
        /// `GetStringWithArgs`, sinking the result.
        pub get_string: extern "C" fn(
            u32,
            *const Descriptor,
            *mut crate::strings_func::StringParameterSlot,
            usize,
            extern "C" fn(*mut c_void, *const u8, usize),
            *mut c_void,
        ),
        /// `NetworkServerSendChat(action, type, dest, msg, from_id, data, from_admin)`, with the
        /// message's bytes borrowed for the call.
        pub network_server_send_chat: extern "C" fn(u8, u8, i32, ByteSpan, u32, i64, bool),
        /// `NetworkTextMessage(action, colour, self_send, name, str, data)`, with the bytes and
        /// the parameter's descriptor borrowed for the call.
        pub network_text_message: extern "C" fn(u8, u16, bool, ByteSpan, ByteSpan, *const Descriptor),
        /// `ShowErrorMessage(summary_msg, detailed_msg, wl, x, y, extra_msg, company)`, with the
        /// encoded strings' bytes borrowed for the call.
        pub show_error_message: extern "C" fn(ByteSpan, ByteSpan, u8, i32, i32, ByteSpan, u8),
        /// One when the native build defines `WITH_ASSERT`.
        pub string_assertions: u8,
    }
}

crate::abi::shared_records! {
    fn abi_record;
    /// The parameters of `AddNewsItem`, in the original's order.
    #[derive(Clone, Copy)]
    "OpenTTDAddNewsItemArgs" ["news"] => pub struct AddNewsItemArgs {
        /// The encoded headline's bytes, borrowed for the call.
        pub headline: *const u8,
        /// Byte length of `headline`.
        pub headline_length: usize,
        /// Type of the news.
        pub r#type: NewsType,
        /// Window style for the news.
        pub style: NewsStyle,
        /// `NewsFlags` bits.
        pub flags: NewsFlags,
        /// Reference 1 to some object.
        pub ref1: NewsReferenceRecord,
        /// Reference 2 to some object.
        pub ref2: NewsReferenceRecord,
        /// Owned custom data, or null; the native news item takes ownership.
        pub data: *mut NewsAllocatedData,
        /// The type of advice, to be able to remove specific advices later on.
        pub advice_type: AdviceType,
    }
}

impl AddNewsItemArgs {
    /// The arguments of an item with this headline and the original's defaults: no
    /// references, no data and `AdviceType::Invalid`. The record borrows the headline.
    #[must_use]
    pub(crate) fn new(
        headline: &EncodedString,
        r#type: NewsType,
        style: NewsStyle,
        flags: NewsFlags,
    ) -> Self {
        let headline = headline.as_bytes();
        Self {
            headline: headline.as_ptr(),
            headline_length: headline.len(),
            r#type,
            style,
            flags,
            ref1: NewsReference::None.record(),
            ref2: NewsReference::None.record(),
            data: std::ptr::null_mut(),
            advice_type: AdviceType::Invalid,
        }
    }
}

extern "C" fn unbound_add_news_item(_: *const AddNewsItemArgs) {
    std::process::abort()
}
extern "C" fn unbound_assert_encoded(_: u32, _: usize) {
    std::process::abort()
}
extern "C" fn unbound_company_news_company_name(
    _: *const NewsAllocatedData,
    _: Sink,
    _: *mut c_void,
) {
    std::process::abort()
}
extern "C" fn unbound_company_news_information(
    _: u32,
    _: *const crate::company_type::OpenTTDCompany,
    _: *const crate::company_type::OpenTTDCompany,
) -> *mut NewsAllocatedData {
    std::process::abort()
}
extern "C" fn unbound_delete_id(_: u16) {
    std::process::abort()
}
extern "C" fn unbound_delete_vehicle_news(_: u32, _: u8) {
    std::process::abort()
}
extern "C" fn unbound_get_string(
    _: u32,
    _: *const Descriptor,
    _: *mut crate::strings_func::StringParameterSlot,
    _: usize,
    _: Sink,
    _: *mut c_void,
) {
    std::process::abort()
}
extern "C" fn unbound_network_server_send_chat(
    _: u8,
    _: u8,
    _: i32,
    _: ByteSpan,
    _: u32,
    _: i64,
    _: bool,
) {
    std::process::abort()
}
extern "C" fn unbound_network_text_message(
    _: u8,
    _: u16,
    _: bool,
    _: ByteSpan,
    _: ByteSpan,
    _: *const Descriptor,
) {
    std::process::abort()
}
extern "C" fn unbound_show_error_message(
    _: ByteSpan,
    _: ByteSpan,
    _: u8,
    _: i32,
    _: i32,
    _: ByteSpan,
    _: u8,
) {
    std::process::abort()
}
/// Services before the native table binds; each call aborts.
static UNBOUND: Services = Services {
    add_news_item: unbound_add_news_item,
    assert_encoded: unbound_assert_encoded,
    company_news_company_name: unbound_company_news_company_name,
    company_news_information: unbound_company_news_information,
    company_news_other_company_name: unbound_company_news_company_name,
    delete_industry_news: unbound_delete_id,
    delete_station_news: unbound_delete_id,
    delete_vehicle_news: unbound_delete_vehicle_news,
    get_string: unbound_get_string,
    network_server_send_chat: unbound_network_server_send_chat,
    network_text_message: unbound_network_text_message,
    show_error_message: unbound_show_error_message,
    string_assertions: 0,
};
static SERVICES: OnceLock<&'static Services> = OnceLock::new();

/// Bind the native table during static initialization.
///
/// # Safety
/// `services` lives for the process.
#[allow(
    unsafe_code,
    reason = "the binding export and its process-lifetime pointer contract"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_news_bind(services: *const Services) {
    // SAFETY: This function's contract.
    bind(unsafe { &*services });
}

/// Bind `services` for the process; the first binding stays.
pub(crate) fn bind(services: &'static Services) {
    let _ = SERVICES.set(services);
}

/// The bound table, or the aborting services before the native table binds.
pub(crate) fn services() -> &'static Services {
    SERVICES.get().copied().unwrap_or(&UNBOUND)
}

/// `AddNewsItem`: add a new newsitem to be shown.
///
/// The headline the arguments borrow lives for the call; a non-null `data` passes its
/// ownership to the news item, which deletes it at its end of life.
pub(crate) fn add_news_item(args: &AddNewsItemArgs) {
    (services().add_news_item)(args);
}

/// The flags of the thin news items below.
const THIN_FLAGS: NewsFlags = NewsFlags::new(&[NewsFlag::NoTransparency, NewsFlag::Shaded]);

/// `station == StationID::Invalid() ? NewsReference{} : station`.
fn station_reference(station: StationID) -> NewsReference {
    if station == StationID::Invalid {
        NewsReference::None
    } else {
        NewsReference::Station(station)
    }
}

/// `AddVehicleNewsItem`: adds a newsitem referencing a vehicle; pass
/// `StationID::Invalid` for the original's default `station`.
///
/// The `DParams` may not reference the vehicle due to autoreplace stuff. See
/// [`add_vehicle_advice_news_item`] for how that can be done.
pub(crate) fn add_vehicle_news_item(
    headline: &EncodedString,
    r#type: NewsType,
    vehicle: VehicleID,
    station: StationID,
) {
    add_news_item(&AddNewsItemArgs {
        ref1: NewsReference::Vehicle(vehicle).record(),
        ref2: station_reference(station).record(),
        ..AddNewsItemArgs::new(headline, r#type, NewsStyle::Thin, THIN_FLAGS)
    });
}

/// `AddVehicleAdviceNewsItem`: adds a vehicle-advice news item.
///
/// `DParam` 0 must reference the vehicle!
pub(crate) fn add_vehicle_advice_news_item(
    advice_type: AdviceType,
    headline: &EncodedString,
    vehicle: VehicleID,
) {
    add_news_item(&AddNewsItemArgs {
        ref1: NewsReference::Vehicle(vehicle).record(),
        advice_type,
        ..AddNewsItemArgs::new(
            headline,
            NewsType::Advice,
            NewsStyle::Small,
            NewsFlags::new(&[NewsFlag::InColour, NewsFlag::VehicleParam0]),
        )
    });
}

/// `AddTileNewsItem`; pass `StationID::Invalid` for the original's default `station`.
pub(crate) fn add_tile_news_item(
    headline: &EncodedString,
    r#type: NewsType,
    tile: TileIndex,
    station: StationID,
) {
    add_news_item(&AddNewsItemArgs {
        ref1: NewsReference::Tile(tile).record(),
        ref2: station_reference(station).record(),
        ..AddNewsItemArgs::new(headline, r#type, NewsStyle::Thin, THIN_FLAGS)
    });
}

/// `AddCompanyNewsItem`: add a company news item with the company information `cni`, which
/// passes to the news item.
pub(crate) fn add_company_news_item(
    headline: &EncodedString,
    cni: crate::news_type::CompanyNewsInformation,
) {
    add_news_item(&AddNewsItemArgs {
        data: cni.into_data(),
        ..AddNewsItemArgs::new(
            headline,
            NewsType::CompanyInfo,
            NewsStyle::Company,
            NewsFlags::default(),
        )
    });
}

/// `AddIndustryNewsItem`.
pub(crate) fn add_industry_news_item(
    headline: &EncodedString,
    r#type: NewsType,
    industry: IndustryID,
) {
    add_news_item(&AddNewsItemArgs {
        ref1: NewsReference::Industry(industry).record(),
        ..AddNewsItemArgs::new(headline, r#type, NewsStyle::Thin, THIN_FLAGS)
    });
}

/// `DeleteVehicleNews`: remove news regarding given vehicle; `AdviceType::Invalid`, the
/// original's default, removes all of them.
pub(crate) fn delete_vehicle_news(vid: VehicleID, advice_type: AdviceType) {
    (services().delete_vehicle_news)(vid.base(), advice_type.to_underlying());
}

/// `DeleteStationNews`: remove news regarding given station.
pub(crate) fn delete_station_news(sid: StationID) {
    (services().delete_station_news)(sid.base());
}

/// `DeleteIndustryNews`: remove news regarding given industry.
pub(crate) fn delete_industry_news(iid: IndustryID) {
    (services().delete_industry_news)(iid.base());
}

/// Recording news, string and script event tables shared by the tests of every caller.
#[cfg(test)]
pub(crate) mod testing {
    use super::{AddNewsItemArgs, Services, Sink};
    use crate::encoded::Descriptor;
    use crate::news_type::NewsAllocatedData;
    use crate::script_event_types::ScriptEvent;
    use std::cell::RefCell;
    use std::ffi::c_void;
    use std::sync::Once;

    /// One observable native call, in the order the code under test made it.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub(crate) enum Effect {
        /// `AddNewsItem(headline, type, style, flags, ref1, ref2, data, advice_type)`;
        /// `data` is the company name of recorded `CompanyNewsInformation` data.
        News {
            headline: Vec<u8>,
            r#type: crate::news_type::NewsType,
            style: crate::news_type::NewsStyle,
            flags: crate::news_type::NewsFlags,
            ref1: crate::news_type::NewsReference,
            ref2: crate::news_type::NewsReference,
            data: Option<Vec<u8>>,
            advice_type: crate::news_type::AdviceType,
        },
        /// The native `WITH_ASSERT` check of an encoded string parameter.
        AssertEncoded(u32, usize),
        DeleteVehicleNews(u32, u8),
        DeleteStationNews(u16),
        DeleteIndustryNews(u16),
        /// `GetString(string, args...)`: the string and its numeric parameters.
        GetString(u32, Vec<u64>),
        /// `GetString(string, args...)` with a string or empty parameter: the string and its
        /// parameters.
        GetStringParameters(u32, Vec<Parameter>),
        /// `IConsolePrint(colour_code, string)`, as the console window receives it.
        IConsolePrint(u16, Vec<u8>),
        /// `NetworkAdminConsole(origin, string)`.
        NetworkAdminConsole(Vec<u8>, Vec<u8>),
        /// `NetworkServerSendChat(action, type, dest, msg, from_id, data, from_admin)`.
        NetworkServerSendChat {
            action: u8,
            r#type: u8,
            dest: i32,
            msg: Vec<u8>,
            from_id: u32,
            data: i64,
            from_admin: bool,
        },
        /// `NetworkTextMessage(action, colour, self_send, name, str, data)`.
        NetworkTextMessage {
            action: u8,
            colour: u16,
            self_send: bool,
            name: Vec<u8>,
            str: Vec<u8>,
            data: Parameter,
        },
        /// `ShowErrorMessage(summary_msg, detailed_msg, wl, x, y, extra_msg, company)`, with
        /// the encoded strings' bytes.
        ShowErrorMessage {
            summary_msg: Vec<u8>,
            detailed_msg: Vec<u8>,
            wl: u8,
            x: i32,
            y: i32,
            extra_msg: Vec<u8>,
            company: u8,
        },
        /// `new CompanyNewsInformation(title, c, other)`, with the companies' handles; `other`
        /// is null when not relevant.
        CompanyNewsInformation(
            u32,
            *const crate::company_type::OpenTTDCompany,
            *const crate::company_type::OpenTTDCompany,
        ),
        /// `new ScriptEvent...(...)` of an `AI::NewEvent`, `AI::BroadcastNewEvent` or
        /// `Game::NewEvent` argument. The recording table is a network client's, so the AI and
        /// Game cores release each event unqueued; their own tests observe the routing.
        ScriptEventNew(ScriptEvent),
        /// `new ScriptEvent...(..., name)` of an event with a name: the event without its
        /// borrowed text and the text's bytes.
        ScriptEventNewText(ScriptEvent, Vec<u8>),
    }

    /// The text of a `GetString` call.
    type Answer = fn() -> Vec<u8>;
    thread_local! {
        static EFFECTS: RefCell<Vec<Effect>> = const { RefCell::new(Vec::new()) };
        static ON_ERROR_MESSAGE: std::cell::Cell<Option<fn()>> = const { std::cell::Cell::new(None) };
        static OBSERVER: std::cell::Cell<Option<fn(&Effect)>> = const { std::cell::Cell::new(None) };
        static ANSWER: std::cell::Cell<Option<Answer>> = const { std::cell::Cell::new(None) };
    }
    /// Call `observe` with each of this thread's recorded effects as it is made, so a test
    /// can order them against its other recorders; `None` stops.
    pub(crate) fn observe(observe: Option<fn(&Effect)>) {
        OBSERVER.set(observe);
    }
    /// Have `answer` give the text of this thread's later `GetString` calls, asked as each
    /// starts, in place of [`formatted`]; `None` stops.
    pub(crate) fn answer_get_string(answer: Option<Answer>) {
        ANSWER.set(answer);
    }
    /// Run `observe` as this thread's recording `ShowErrorMessage` receives each message,
    /// so a test sees state at the call itself; `None` stops.
    pub(crate) fn on_error_message(observe: Option<fn()>) {
        ON_ERROR_MESSAGE.set(observe);
    }
    /// The `len` values at `p`, which the code under test passes for this call.
    #[allow(
        unsafe_code,
        reason = "the recording services copy the records Rust passes them"
    )]
    fn copied<T: Clone>(p: *const T, len: usize) -> Vec<T> {
        unsafe { std::slice::from_raw_parts(p, len) }.to_vec()
    }
    fn push(effect: Effect) {
        if let Some(observe) = OBSERVER.get() {
            observe(&effect);
        }
        EFFECTS.with(|e| e.borrow_mut().push(effect));
    }

    /// The text the recording `GetString` returns: `S<string>:<params>`.
    pub(crate) fn formatted(string: u32, params: &[u64]) -> Vec<u8> {
        let params: Vec<String> = params.iter().map(u64::to_string).collect();
        format!("S{string}:{}", params.join(",")).into_bytes()
    }
    /// The test handle of company `id`: a pointer no test dereferences, unique per company.
    pub(crate) fn company(id: u8) -> *mut crate::company_type::OpenTTDCompany {
        std::ptr::without_provenance_mut(usize::from(id) + 1)
    }
    /// The company name of recorded `CompanyNewsInformation` data for the handle `c`.
    pub(crate) fn company_news_name(c: *const crate::company_type::OpenTTDCompany) -> Vec<u8> {
        format!("company {}", c.addr() - 1).into_bytes()
    }
    /// The recorded data of a `CompanyNewsInformation`: the company name first, as
    /// `add_news_item` reads it.
    #[repr(C)]
    #[derive(Clone)]
    struct Information {
        company_name: Vec<u8>,
        other_company_name: Vec<u8>,
    }

    fn reference(record: crate::news_type::NewsReferenceRecord) -> crate::news_type::NewsReference {
        use crate::news_type::NewsReference as R;
        let value = record.value;
        match record.index {
            0 => R::None,
            1 => R::Tile(crate::tile_type::TileIndex::from_base(value)),
            2 => R::Vehicle(crate::vehicle_type::VehicleID::from_base(value)),
            3 => R::Station(crate::station_type::StationID::from_base(
                u16::try_from(value).unwrap(),
            )),
            4 => R::Industry(crate::industry_type::IndustryID::from_base(
                u16::try_from(value).unwrap(),
            )),
            5 => R::Town(crate::town_type::TownID::from_base(
                u16::try_from(value).unwrap(),
            )),
            6 => R::Engine(crate::engine_type::EngineID::from_base(
                u16::try_from(value).unwrap(),
            )),
            _ => unreachable!(),
        }
    }
    extern "C" fn add_news_item(args: *const AddNewsItemArgs) {
        let a = copied(args, 1).remove(0);
        let data =
            (!a.data.is_null()).then(|| copied(a.data.cast::<Vec<u8>>().cast_const(), 1).remove(0));
        push(Effect::News {
            headline: copied(a.headline, a.headline_length),
            r#type: a.r#type,
            style: a.style,
            flags: a.flags,
            ref1: reference(a.ref1),
            ref2: reference(a.ref2),
            data,
            advice_type: a.advice_type,
        });
    }
    extern "C" fn assert_encoded(codepoint: u32, length: usize) {
        push(Effect::AssertEncoded(codepoint, length));
    }
    extern "C" fn company_news_company_name(
        data: *const NewsAllocatedData,
        sink: Sink,
        target: *mut c_void,
    ) {
        let name = copied(data.cast::<Vec<u8>>(), 1).remove(0);
        sink(target, name.as_ptr(), name.len());
    }
    extern "C" fn company_news_information(
        title: u32,
        c: *const crate::company_type::OpenTTDCompany,
        other: *const crate::company_type::OpenTTDCompany,
    ) -> *mut NewsAllocatedData {
        push(Effect::CompanyNewsInformation(title, c, other));
        Box::into_raw(Box::new(Information {
            company_name: company_news_name(c),
            other_company_name: if other.is_null() {
                Vec::new()
            } else {
                company_news_name(other)
            },
        }))
        .cast()
    }
    extern "C" fn company_news_other_company_name(
        data: *const NewsAllocatedData,
        sink: Sink,
        target: *mut c_void,
    ) {
        let name = copied(data.cast::<Information>(), 1)
            .remove(0)
            .other_company_name;
        sink(target, name.as_ptr(), name.len());
    }
    extern "C" fn delete_industry_news(id: u16) {
        push(Effect::DeleteIndustryNews(id));
    }
    extern "C" fn delete_station_news(id: u16) {
        push(Effect::DeleteStationNews(id));
    }
    extern "C" fn delete_vehicle_news(id: u32, advice_type: u8) {
        push(Effect::DeleteVehicleNews(id, advice_type));
    }
    extern "C" fn get_string(
        string: u32,
        args: *const Descriptor,
        _: *mut crate::strings_func::StringParameterSlot,
        count: usize,
        sink: Sink,
        target: *mut c_void,
    ) {
        let descriptors = copied(args, count);
        if descriptors.iter().all(|d| d.kind == 1) {
            let params: Vec<u64> = descriptors.iter().map(|d| d.value).collect();
            let text = ANSWER
                .get()
                .map_or_else(|| formatted(string, &params), |answer| answer());
            push(Effect::GetString(string, params));
            sink(target, text.as_ptr(), text.len());
            return;
        }
        // A string or empty parameter: the text is `S<string>:` and each parameter, a number
        // in decimal, the bytes of a string, or `_` for `std::monostate`.
        let params: Vec<Parameter> = descriptors
            .iter()
            .map(|d| match d.kind {
                0 => Parameter::Empty,
                1 => Parameter::Integer(d.value),
                _ => Parameter::String(if d.length == 0 {
                    Vec::new()
                } else {
                    copied(d.bytes, d.length)
                }),
            })
            .collect();
        let mut text = format!("S{string}:").into_bytes();
        for (i, param) in params.iter().enumerate() {
            if i != 0 {
                text.push(b',');
            }
            match param {
                Parameter::Empty => text.push(b'_'),
                Parameter::Integer(value) => text.extend(value.to_string().bytes()),
                Parameter::String(bytes) => text.extend_from_slice(bytes),
            }
        }
        push(Effect::GetStringParameters(string, params));
        sink(target, text.as_ptr(), text.len());
    }
    /// The bytes a recorded span denotes, copied.
    pub(crate) fn bytes(span: crate::services::ByteSpan) -> Vec<u8> {
        if span.size == 0 {
            Vec::new()
        } else {
            copied(span.data, span.size)
        }
    }
    extern "C" fn show_error_message(
        summary_msg: crate::services::ByteSpan,
        detailed_msg: crate::services::ByteSpan,
        wl: u8,
        x: i32,
        y: i32,
        extra_msg: crate::services::ByteSpan,
        company: u8,
    ) {
        if let Some(observe) = ON_ERROR_MESSAGE.get() {
            observe();
        }
        push(Effect::ShowErrorMessage {
            summary_msg: bytes(summary_msg),
            detailed_msg: bytes(detailed_msg),
            wl,
            x,
            y,
            extra_msg: bytes(extra_msg),
            company,
        });
    }
    /// A `StringParameter` as the native service receives it.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub(crate) enum Parameter {
        Empty,
        Integer(u64),
        String(Vec<u8>),
    }
    extern "C" fn gui_print(colour_code: u16, string: crate::services::ByteSpan) {
        push(Effect::IConsolePrint(colour_code, bytes(string)));
    }
    extern "C" fn admin_console(
        origin: crate::services::ByteSpan,
        string: crate::services::ByteSpan,
    ) {
        push(Effect::NetworkAdminConsole(bytes(origin), bytes(string)));
    }
    /// The console table of a game that is no dedicated server, at the settings' defaults.
    fn console() -> &'static crate::console::Services {
        use crate::settings_type::SettingAddresses;
        use crate::test_kit::leak;
        leak(crate::console::Services {
            admin_console,
            gui_print,
            is_valid_console_colour: crate::test_tables::const_true1,
            network_dedicated: leak(false),
            shared: leak(crate::services::Services {
                settings: leak(SettingAddresses {
                    developer: leak(1_u8),
                    show_date_in_logs: leak(false),
                    ..SettingAddresses::NULL
                }),
                ..crate::test_tables::SHARED
            }),
            ..crate::console::Services::TEST_TABLE
        })
    }
    extern "C" fn network_server_send_chat(
        action: u8,
        r#type: u8,
        dest: i32,
        msg: crate::services::ByteSpan,
        from_id: u32,
        data: i64,
        from_admin: bool,
    ) {
        push(Effect::NetworkServerSendChat {
            action,
            r#type,
            dest,
            msg: bytes(msg),
            from_id,
            data,
            from_admin,
        });
    }
    extern "C" fn network_text_message(
        action: u8,
        colour: u16,
        self_send: bool,
        name: crate::services::ByteSpan,
        str: crate::services::ByteSpan,
        data: *const Descriptor,
    ) {
        let d = copied(data, 1).remove(0);
        let data = match d.kind {
            0 => Parameter::Empty,
            1 => Parameter::Integer(d.value),
            2 if d.length == 0 => Parameter::String(Vec::new()),
            2 => Parameter::String(copied(d.bytes, d.length)),
            _ => unreachable!(),
        };
        push(Effect::NetworkTextMessage {
            action,
            colour,
            self_send,
            name: bytes(name),
            str: bytes(str),
            data,
        });
    }
    /// The recorded `ShowErrorMessage(summary_msg, detailed_msg, wl)` with the original's
    /// defaults for the other arguments.
    pub(crate) fn error_message(summary_msg: Vec<u8>, detailed_msg: Vec<u8>, wl: u8) -> Effect {
        Effect::ShowErrorMessage {
            summary_msg,
            detailed_msg,
            wl,
            x: 0,
            y: 0,
            extra_msg: Vec::new(),
            company: crate::company_type::CompanyID::Invalid.base(),
        }
    }
    static NEWS: Services = Services {
        add_news_item,
        assert_encoded,
        company_news_company_name,
        company_news_information,
        company_news_other_company_name,
        delete_industry_news,
        delete_station_news,
        delete_vehicle_news,
        get_string,
        network_server_send_chat,
        network_text_message,
        show_error_message,
        string_assertions: 1,
    };
    /// The event without its borrowed text, and the text's bytes while they live.
    fn text_event(event: *const ScriptEvent) -> (ScriptEvent, Option<Vec<u8>>) {
        let mut event = copied(event, 1)[0];
        if event.text.is_null() {
            return (event, None);
        }
        let text = copied(event.text, event.text_length);
        event.text = std::ptr::null();
        event.text_length = 0;
        (event, Some(text))
    }
    /// The address of the `n`th recorded event: distinct, and never dereferenced.
    fn native_event(n: usize) -> *mut crate::script_host::ScriptEvent {
        std::ptr::without_provenance_mut(n * 16 + 16)
    }
    extern "C" fn event_new(event: *const ScriptEvent) -> *mut crate::script_host::ScriptEvent {
        push(match text_event(event) {
            (event, None) => Effect::ScriptEventNew(event),
            (event, Some(text)) => Effect::ScriptEventNewText(event, text),
        });
        native_event(EFFECTS.with(|e| e.borrow().len()))
    }
    thread_local! {
        /// This thread's `AddRef` and `Release` calls on native events.
        static REFERENCES: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
    }
    extern "C" fn add_ref(_: *mut crate::script_host::ScriptEvent) {
        REFERENCES.set((REFERENCES.get().0 + 1, REFERENCES.get().1));
    }
    extern "C" fn release(_: *mut crate::script_host::ScriptEvent) {
        REFERENCES.set((REFERENCES.get().0, REFERENCES.get().1 + 1));
    }
    /// Return and clear this thread's counts of native event `AddRef` and `Release` calls.
    pub(crate) fn take_references() -> (usize, usize) {
        REFERENCES.replace((0, 0))
    }
    static EVENTS: crate::script_event::Services =
        crate::script_event::Services::new(add_ref, event_new, release);

    /// Bind the recording tables once for the process; return and clear this thread's
    /// recorded effects.
    pub(crate) fn take() -> Vec<Effect> {
        static BIND: Once = Once::new();
        BIND.call_once(|| {
            super::bind(&NEWS);
            crate::console::bind(console());
            crate::script_event::bind(&EVENTS);
            crate::script_instance::tests::bind();
        });
        EFFECTS.with(|e| std::mem::take(&mut *e.borrow_mut()))
    }

    /// The bytes the original `GetEncodedStringWithArgs` writes, built independently of
    /// `encoded.rs`: `SCC_ENCODED_INTERNAL` and the ID in lower-case hexadecimal, then per
    /// parameter `SCC_RECORD_SEPARATOR` and `SCC_ENCODED_NUMERIC` with hexadecimal digits or
    /// `SCC_ENCODED_STRING` with the bytes.
    pub(crate) fn encoded(id: u32, params: &[Param<'_>]) -> Vec<u8> {
        let mut out = "\u{E001}".as_bytes().to_vec();
        out.extend(format!("{id:x}").bytes());
        for param in params {
            out.push(0x1E);
            match param {
                Param::E => {}
                Param::N(value) => {
                    out.extend("\u{E002}".bytes());
                    out.extend(format!("{value:x}").bytes());
                }
                Param::S(bytes) => {
                    out.extend("\u{E003}".bytes());
                    out.extend_from_slice(bytes);
                }
            }
        }
        out
    }
    /// One parameter of [`encoded`].
    pub(crate) enum Param<'a> {
        /// `std::monostate`: the separator alone.
        E,
        N(u64),
        S(&'a [u8]),
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{Effect, Param, encoded, take};
    use crate::news_type::{AdviceType, NewsFlag, NewsFlags, NewsReference, NewsStyle, NewsType};
    use crate::station_type::StationID;
    use crate::strings_type::{StringID, StringParameterData};
    use crate::tile_type::TileIndex;
    use crate::vehicle_type::VehicleID;

    fn headline() -> crate::strings_type::EncodedString {
        crate::strings_func::get_encoded_string(StringID::from_base(7), &[])
    }
    fn news(
        r#type: NewsType,
        style: NewsStyle,
        flags: &[NewsFlag],
        ref1: NewsReference,
        ref2: NewsReference,
        advice_type: AdviceType,
    ) -> Effect {
        Effect::News {
            headline: encoded(7, &[]),
            r#type,
            style,
            flags: NewsFlags::new(flags),
            ref1,
            ref2,
            data: None,
            advice_type,
        }
    }

    /// The inline wrappers of `news_func.h`: their styles, flags, references and defaults.
    #[test]
    fn wrappers_pass_the_original_styles_flags_and_references() {
        take();
        let thin = [NewsFlag::NoTransparency, NewsFlag::Shaded];
        super::add_vehicle_news_item(
            &headline(),
            NewsType::ArrivalOther,
            VehicleID::from_base(5),
            StationID::from_base(9),
        );
        super::add_vehicle_news_item(
            &headline(),
            NewsType::ArrivalCompany,
            VehicleID::from_base(5),
            StationID::Invalid,
        );
        super::add_vehicle_advice_news_item(
            AdviceType::VehicleWaiting,
            &headline(),
            VehicleID::from_base(6),
        );
        super::add_tile_news_item(
            &headline(),
            NewsType::Accident,
            TileIndex::from_base(77),
            StationID::from_base(3),
        );
        super::add_tile_news_item(
            &headline(),
            NewsType::IndustryOpen,
            TileIndex::from_base(78),
            StationID::Invalid,
        );
        super::add_industry_news_item(
            &headline(),
            NewsType::IndustryClose,
            crate::industry_type::IndustryID::from_base(4),
        );
        super::delete_vehicle_news(
            VehicleID::from_base(5),
            AdviceType::AircraftDestinationTooFar,
        );
        super::delete_station_news(StationID::from_base(3));
        super::delete_industry_news(crate::industry_type::IndustryID::from_base(4));
        assert_eq!(
            take(),
            [
                news(
                    NewsType::ArrivalOther,
                    NewsStyle::Thin,
                    &thin,
                    NewsReference::Vehicle(VehicleID::from_base(5)),
                    NewsReference::Station(StationID::from_base(9)),
                    AdviceType::Invalid
                ),
                news(
                    NewsType::ArrivalCompany,
                    NewsStyle::Thin,
                    &thin,
                    NewsReference::Vehicle(VehicleID::from_base(5)),
                    NewsReference::None,
                    AdviceType::Invalid
                ),
                news(
                    NewsType::Advice,
                    NewsStyle::Small,
                    &[NewsFlag::InColour, NewsFlag::VehicleParam0],
                    NewsReference::Vehicle(VehicleID::from_base(6)),
                    NewsReference::None,
                    AdviceType::VehicleWaiting
                ),
                news(
                    NewsType::Accident,
                    NewsStyle::Thin,
                    &thin,
                    NewsReference::Tile(TileIndex::from_base(77)),
                    NewsReference::Station(StationID::from_base(3)),
                    AdviceType::Invalid
                ),
                news(
                    NewsType::IndustryOpen,
                    NewsStyle::Thin,
                    &thin,
                    NewsReference::Tile(TileIndex::from_base(78)),
                    NewsReference::None,
                    AdviceType::Invalid
                ),
                news(
                    NewsType::IndustryClose,
                    NewsStyle::Thin,
                    &thin,
                    NewsReference::Industry(crate::industry_type::IndustryID::from_base(4)),
                    NewsReference::None,
                    AdviceType::Invalid
                ),
                Effect::DeleteVehicleNews(5, 0),
                Effect::DeleteStationNews(3),
                Effect::DeleteIndustryNews(4),
            ]
        );
    }

    /// `GetEncodedString` writes the original's encoding; `GetString` passes its parameters.
    #[test]
    fn strings_encode_and_format_through_the_table() {
        take();
        let name = crate::strings_func::get_string(
            StringID::from_base(0x55),
            [StringParameterData::Integer(3)],
        );
        assert_eq!(name, super::testing::formatted(0x55, &[3]));
        let headline = crate::strings_func::get_encoded_string(
            StringID::from_base(0x1234),
            &[
                StringParameterData::Integer(0xAB),
                StringParameterData::String(&name),
            ],
        );
        assert_eq!(
            headline.as_bytes(),
            encoded(0x1234, &[Param::N(0xAB), Param::S(&name)])
        );
        assert_eq!(take(), [Effect::GetString(0x55, vec![3])]);
    }

    /// Under `WITH_ASSERT` an encoded string parameter reaches the native assertion.
    #[test]
    fn an_encoded_string_parameter_reaches_the_native_assertion() {
        take();
        let inner = encoded(1, &[]);
        crate::strings_func::get_encoded_string(
            StringID::from_base(2),
            &[StringParameterData::String(&inner)],
        );
        assert_eq!(take(), [Effect::AssertEncoded(0xE001, 3)]);
    }
}
