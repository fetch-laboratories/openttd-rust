/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `currency.h`, `currency.cpp`: support for different currencies.
//!
//! `_currency_specs` is a static array that C++ reads and writes in place; the game-state mutex
//! serialises every access. Each access here is a field-sized load or store, or an assignment of
//! one text, and none is live during a call that can reach the array.
use crate::bitmath_func::set_bit64;
use crate::game_state::GameState;
use crate::industrytype::NativeVec;
use crate::news_func::{AddNewsItemArgs, add_news_item};
use crate::news_type::{NewsFlags, NewsStyle, NewsType};
use crate::owned_bytes;
use crate::raw_field::record_accessors;
use crate::services::ByteSpan;
use crate::settings_type::{settings_game, settings_newgame};
use crate::strings_func::get_encoded_string;
use crate::strings_type::StringID;
use crate::table::strings::{
    STR_GAME_OPTIONS_CURRENCY_ATS, STR_GAME_OPTIONS_CURRENCY_BEF, STR_GAME_OPTIONS_CURRENCY_BRL,
    STR_GAME_OPTIONS_CURRENCY_CHF, STR_GAME_OPTIONS_CURRENCY_CNY, STR_GAME_OPTIONS_CURRENCY_CUSTOM,
    STR_GAME_OPTIONS_CURRENCY_CZK, STR_GAME_OPTIONS_CURRENCY_DEM, STR_GAME_OPTIONS_CURRENCY_DKK,
    STR_GAME_OPTIONS_CURRENCY_EEK, STR_GAME_OPTIONS_CURRENCY_ESP, STR_GAME_OPTIONS_CURRENCY_EUR,
    STR_GAME_OPTIONS_CURRENCY_FIM, STR_GAME_OPTIONS_CURRENCY_FRF, STR_GAME_OPTIONS_CURRENCY_GBP,
    STR_GAME_OPTIONS_CURRENCY_GEL, STR_GAME_OPTIONS_CURRENCY_GRD, STR_GAME_OPTIONS_CURRENCY_HKD,
    STR_GAME_OPTIONS_CURRENCY_HUF, STR_GAME_OPTIONS_CURRENCY_IDR, STR_GAME_OPTIONS_CURRENCY_INR,
    STR_GAME_OPTIONS_CURRENCY_IRR, STR_GAME_OPTIONS_CURRENCY_ISK, STR_GAME_OPTIONS_CURRENCY_ITL,
    STR_GAME_OPTIONS_CURRENCY_JPY, STR_GAME_OPTIONS_CURRENCY_KRW, STR_GAME_OPTIONS_CURRENCY_LTL,
    STR_GAME_OPTIONS_CURRENCY_LVL, STR_GAME_OPTIONS_CURRENCY_MXN, STR_GAME_OPTIONS_CURRENCY_MYR,
    STR_GAME_OPTIONS_CURRENCY_NLG, STR_GAME_OPTIONS_CURRENCY_NOK, STR_GAME_OPTIONS_CURRENCY_NTD,
    STR_GAME_OPTIONS_CURRENCY_PLN, STR_GAME_OPTIONS_CURRENCY_PTE, STR_GAME_OPTIONS_CURRENCY_RON,
    STR_GAME_OPTIONS_CURRENCY_RUB, STR_GAME_OPTIONS_CURRENCY_RUR, STR_GAME_OPTIONS_CURRENCY_SEK,
    STR_GAME_OPTIONS_CURRENCY_SIT, STR_GAME_OPTIONS_CURRENCY_SKK, STR_GAME_OPTIONS_CURRENCY_TRY,
    STR_GAME_OPTIONS_CURRENCY_UAH, STR_GAME_OPTIONS_CURRENCY_USD, STR_GAME_OPTIONS_CURRENCY_VND,
    STR_GAME_OPTIONS_CURRENCY_ZAR, STR_NEWS_EURO_INTRODUCTION,
};
use crate::timer_game_calendar::CalendarYear;
use crate::timer_game_common::calendar_year;

/// `CF_NOEURO`: currency never switches to the Euro (as far as known).
pub const CF_NOEURO: CalendarYear = CalendarYear::from_base(0);
/// `CF_ISEURO`: currency _is_ the Euro.
const CF_ISEURO: CalendarYear = CalendarYear::from_base(1);
/// `MIN_EURO_YEAR`: the earliest year custom currencies may switch to the Euro.
pub const MIN_EURO_YEAR: CalendarYear = CalendarYear::from_base(2000);

/// `Currencies`: unique currency ids for savegame compatibility.
///
/// The currencies no Rust code names are left out.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Currencies(u8);
crate::enum_type::impl_underlying!(Currencies, u8; to_underlying);

impl Currencies {
    /// British Pound
    pub const CURRENCY_GBP: Self = Self(0);
    /// US Dollar
    pub const CURRENCY_USD: Self = Self(1);
    /// Euro
    pub const CURRENCY_EUR: Self = Self(2);
    /// Japanese Yen
    pub const CURRENCY_JPY: Self = Self(3);
    /// Austrian Schilling
    pub const CURRENCY_ATS: Self = Self(4);
    /// Belgian Franc
    pub const CURRENCY_BEF: Self = Self(5);
    /// Swiss Franc
    pub const CURRENCY_CHF: Self = Self(6);
    /// Deutsche Mark
    pub const CURRENCY_DEM: Self = Self(8);
    /// Danish Krona
    pub const CURRENCY_DKK: Self = Self(9);
    /// Spanish Peseta
    pub const CURRENCY_ESP: Self = Self(10);
    /// Finish Markka
    pub const CURRENCY_FIM: Self = Self(11);
    /// French Franc
    pub const CURRENCY_FRF: Self = Self(12);
    /// Greek Drachma
    pub const CURRENCY_GRD: Self = Self(13);
    /// Hungarian Forint
    pub const CURRENCY_HUF: Self = Self(14);
    /// Italian Lira
    pub const CURRENCY_ITL: Self = Self(16);
    /// Dutch Gulden
    pub const CURRENCY_NLG: Self = Self(17);
    /// Polish Zloty
    pub const CURRENCY_PLN: Self = Self(19);
    /// Russian Rouble
    pub const CURRENCY_RUR: Self = Self(21);
    /// Swedish Krona
    pub const CURRENCY_SEK: Self = Self(23);
    /// Custom currency
    pub const CURRENCY_CUSTOM: Self = Self(31);
    /// always the last item
    pub const CURRENCY_END: Self = Self(46);
}

crate::abi::shared_records! {
    fn abi_record;
    /// Specification of a currency.
    #[derive(Debug)]
    "CurrencySpec" ["currency"] => pub struct CurrencySpec {
        /// The conversion rate compared to the base currency.
        pub rate: u16,
        /// The thousands separator for this currency.
        pub separator: NativeVec<u8> => "RustVector<uint8_t>",
        /// Year of switching to the Euro. May also be `CF_NOEURO` or `CF_ISEURO`.
        pub to_euro: CalendarYear => "TimerGameCalendar::Year",
        /// Prefix to apply when formatting money in this currency.
        pub prefix: NativeVec<u8> => "RustVector<uint8_t>",
        /// Suffix to apply when formatting money in this currency.
        pub suffix: NativeVec<u8> => "RustVector<uint8_t>",
        /// 3 letter untranslated code to identify the currency.
        pub code: NativeVec<u8> => "RustVector<uint8_t>",
        /// The currency symbol is represented by two possible values, prefix and suffix
        /// Usage of one or the other is determined by `symbol_pos`.
        /// 0 = prefix
        /// 1 = suffix
        /// 2 = both : Special case only for custom currency.
        ///            It is not a spec from Newgrf,
        ///            rather a way to let users do what they want with custom currency
        pub symbol_pos: u8,
        /// The currency's name.
        pub name: StringID,
    }
}

/// `CURRENCY_END` as a length.
const NUM_CURRENCIES: usize = Currencies::CURRENCY_END.to_underlying() as usize;

/// One row of [`ORIGIN_CURRENCY_SPECS`], whose separator is empty in every row.
struct OriginCurrencySpec {
    rate: u16,
    to_euro: CalendarYear,
    prefix: &'static str,
    suffix: &'static str,
    code: &'static str,
    symbol_pos: u8,
    name: StringID,
}

/// A row, in the order of the original's table.
const fn origin(
    rate: u16,
    to_euro: CalendarYear,
    prefix: &'static str,
    suffix: &'static str,
    code: &'static str,
    symbol_pos: u8,
    name: StringID,
) -> OriginCurrencySpec {
    OriginCurrencySpec {
        rate,
        to_euro,
        prefix,
        suffix,
        code,
        symbol_pos,
        name,
    }
}

/// `origin_currency_specs`: the original currency specifications.
#[rustfmt::skip]
const ORIGIN_CURRENCY_SPECS: [OriginCurrencySpec; NUM_CURRENCIES] = [
    // exchange rate, Euro year, prefix, postfix, code, symbol_pos, name
    origin(1, CF_NOEURO, "\u{a3}", "", "GBP", 0, STR_GAME_OPTIONS_CURRENCY_GBP), // british pound
    origin(2, CF_NOEURO, "$", "", "USD", 0, STR_GAME_OPTIONS_CURRENCY_USD), // american dollar
    origin(2, CF_ISEURO, "\u{20ac}", "", "EUR", 0, STR_GAME_OPTIONS_CURRENCY_EUR), // euro
    origin(220, CF_NOEURO, "\u{a5}", "", "JPY", 0, STR_GAME_OPTIONS_CURRENCY_JPY), // japanese yen
    origin(27, CalendarYear::from_base(2002), "", "\u{a0}S.", "ATS", 1, STR_GAME_OPTIONS_CURRENCY_ATS), // austrian schilling
    origin(81, CalendarYear::from_base(2002), "BEF\u{a0}", "", "BEF", 0, STR_GAME_OPTIONS_CURRENCY_BEF), // belgian franc
    origin(2, CF_NOEURO, "CHF\u{a0}", "", "CHF", 0, STR_GAME_OPTIONS_CURRENCY_CHF), // swiss franc
    origin(41, CF_NOEURO, "", "\u{a0}K\u{10d}", "CZK", 1, STR_GAME_OPTIONS_CURRENCY_CZK), // czech koruna
    origin(4, CalendarYear::from_base(2002), "DM\u{a0}", "", "DEM", 0, STR_GAME_OPTIONS_CURRENCY_DEM), // deutsche mark
    origin(11, CF_NOEURO, "", "\u{a0}kr", "DKK", 1, STR_GAME_OPTIONS_CURRENCY_DKK), // danish krone
    origin(333, CalendarYear::from_base(2002), "Pts\u{a0}", "", "ESP", 0, STR_GAME_OPTIONS_CURRENCY_ESP), // spanish peseta
    origin(12, CalendarYear::from_base(2002), "", "\u{a0}mk", "FIM", 1, STR_GAME_OPTIONS_CURRENCY_FIM), // finnish markka
    origin(13, CalendarYear::from_base(2002), "FF\u{a0}", "", "FRF", 0, STR_GAME_OPTIONS_CURRENCY_FRF), // french franc
    origin(681, CalendarYear::from_base(2002), "", "Dr.", "GRD", 1, STR_GAME_OPTIONS_CURRENCY_GRD), // greek drachma
    origin(378, CF_NOEURO, "", "\u{a0}Ft", "HUF", 1, STR_GAME_OPTIONS_CURRENCY_HUF), // hungarian forint
    origin(130, CF_NOEURO, "", "\u{a0}Kr", "ISK", 1, STR_GAME_OPTIONS_CURRENCY_ISK), // icelandic krona
    origin(3873, CalendarYear::from_base(2002), "", "\u{a0}L.", "ITL", 1, STR_GAME_OPTIONS_CURRENCY_ITL), // italian lira
    origin(4, CalendarYear::from_base(2002), "NLG\u{a0}", "", "NLG", 0, STR_GAME_OPTIONS_CURRENCY_NLG), // dutch gulden
    origin(12, CF_NOEURO, "", "\u{a0}Kr", "NOK", 1, STR_GAME_OPTIONS_CURRENCY_NOK), // norwegian krone
    origin(6, CF_NOEURO, "", "\u{a0}z\u{142}", "PLN", 1, STR_GAME_OPTIONS_CURRENCY_PLN), // polish zloty
    origin(5, CF_NOEURO, "", "\u{a0}Lei", "RON", 1, STR_GAME_OPTIONS_CURRENCY_RON), // romanian leu
    origin(50, CF_NOEURO, "", "\u{a0}p", "RUR", 1, STR_GAME_OPTIONS_CURRENCY_RUR), // russian rouble
    origin(479, CalendarYear::from_base(2007), "", "\u{a0}SIT", "SIT", 1, STR_GAME_OPTIONS_CURRENCY_SIT), // slovenian tolar
    origin(13, CF_NOEURO, "", "\u{a0}Kr", "SEK", 1, STR_GAME_OPTIONS_CURRENCY_SEK), // swedish krona
    origin(3, CF_NOEURO, "", "\u{a0}TL", "TRY", 1, STR_GAME_OPTIONS_CURRENCY_TRY), // turkish lira
    origin(60, CalendarYear::from_base(2009), "", "\u{a0}Sk", "SKK", 1, STR_GAME_OPTIONS_CURRENCY_SKK), // slovak koruna
    origin(4, CF_NOEURO, "R$\u{a0}", "", "BRL", 0, STR_GAME_OPTIONS_CURRENCY_BRL), // brazil real
    origin(31, CalendarYear::from_base(2011), "", "\u{a0}EEK", "EEK", 1, STR_GAME_OPTIONS_CURRENCY_EEK), // estonian krooni
    origin(4, CalendarYear::from_base(2015), "", "\u{a0}Lt", "LTL", 1, STR_GAME_OPTIONS_CURRENCY_LTL), // lithuanian litas
    origin(1850, CF_NOEURO, "\u{20a9}", "", "KRW", 0, STR_GAME_OPTIONS_CURRENCY_KRW), // south korean won
    origin(13, CF_NOEURO, "R\u{a0}", "", "ZAR", 0, STR_GAME_OPTIONS_CURRENCY_ZAR), // south african rand
    origin(1, CF_NOEURO, "", "", "", 2, STR_GAME_OPTIONS_CURRENCY_CUSTOM), // custom currency {add further languages below}
    origin(3, CF_NOEURO, "", "\u{a0}GEL", "GEL", 1, STR_GAME_OPTIONS_CURRENCY_GEL), // Georgian Lari
    origin(4901, CF_NOEURO, "", "\u{a0}Rls", "IRR", 1, STR_GAME_OPTIONS_CURRENCY_IRR), // Iranian Rial
    origin(80, CF_NOEURO, "", "\u{a0}rub", "RUB", 1, STR_GAME_OPTIONS_CURRENCY_RUB), // New Russian Ruble
    origin(24, CF_NOEURO, "$", "", "MXN", 0, STR_GAME_OPTIONS_CURRENCY_MXN), // Mexican peso
    origin(40, CF_NOEURO, "NTD\u{a0}", "", "NTD", 0, STR_GAME_OPTIONS_CURRENCY_NTD), // new taiwan dollar
    origin(8, CF_NOEURO, "\u{a5}", "", "CNY", 0, STR_GAME_OPTIONS_CURRENCY_CNY), // chinese renminbi
    origin(10, CF_NOEURO, "HKD\u{a0}", "", "HKD", 0, STR_GAME_OPTIONS_CURRENCY_HKD), // hong kong dollar
    origin(90, CF_NOEURO, "\u{20b9}", "", "INR", 0, STR_GAME_OPTIONS_CURRENCY_INR), // Indian Rupee
    origin(19, CF_NOEURO, "Rp", "", "IDR", 0, STR_GAME_OPTIONS_CURRENCY_IDR), // Indonesian Rupiah
    origin(5, CF_NOEURO, "RM", "", "MYR", 0, STR_GAME_OPTIONS_CURRENCY_MYR), // Malaysian Ringgit
    origin(1, CalendarYear::from_base(2014), "", "\u{a0}Ls", "LVL", 1, STR_GAME_OPTIONS_CURRENCY_LVL), // latvian lats
    origin(400, CalendarYear::from_base(2002), "", "$00", "PTE", 1, STR_GAME_OPTIONS_CURRENCY_PTE), // portuguese escudo
    origin(50, CF_NOEURO, "", "\u{a0}\u{20b4}", "UAH", 1, STR_GAME_OPTIONS_CURRENCY_UAH), // ukrainian hryvnia
    origin(35000, CF_NOEURO, "", "\u{a0}\u{20ab}", "VND", 1, STR_GAME_OPTIONS_CURRENCY_VND), // Vietnamese Dong
];

/// `_currency_specs`: array of currencies used by the system.
#[unsafe(export_name = "_currency_specs")]
#[expect(unsafe_code, reason = "a static C++ reads and writes by its symbol")]
static CURRENCY_SPECS: GameState<[CurrencySpec; NUM_CURRENCIES]> = GameState::new(
    [const {
        CurrencySpec {
            rate: 0,
            separator: NativeVec::new(),
            to_euro: CalendarYear::from_base(0),
            prefix: NativeVec::new(),
            suffix: NativeVec::new(),
            code: NativeVec::new(),
            symbol_pos: 0,
            name: StringID::from_base(0),
        }
    }; NUM_CURRENCIES],
);

/// `TTDPatch_To_OTTDIndex`: this array represent the position of `OpenTTD`'s currencies,
/// compared to `TTDPatch`'s ones. When a grf sends currencies, they are based on the order
/// defined by `TTDPatch`. So, we must reindex them to our own order.
const TTDPATCH_TO_OTTD_INDEX: [Currencies; 19] = [
    Currencies::CURRENCY_GBP,
    Currencies::CURRENCY_USD,
    Currencies::CURRENCY_FRF,
    Currencies::CURRENCY_DEM,
    Currencies::CURRENCY_JPY,
    Currencies::CURRENCY_ESP,
    Currencies::CURRENCY_HUF,
    Currencies::CURRENCY_PLN,
    Currencies::CURRENCY_ATS,
    Currencies::CURRENCY_BEF,
    Currencies::CURRENCY_DKK,
    Currencies::CURRENCY_FIM,
    Currencies::CURRENCY_GRD,
    Currencies::CURRENCY_CHF,
    Currencies::CURRENCY_NLG,
    Currencies::CURRENCY_ITL,
    Currencies::CURRENCY_SEK,
    Currencies::CURRENCY_RUR,
    Currencies::CURRENCY_EUR,
];

/// `GetNewgrfCurrencyIdConverted`: will return the ottd's index correspondence to the
/// ttdpatch's id. If the id is bigger than the array, it is a grf written for ottd, thus
/// returning the same id.
/// @param `grfcurr_id` currency id coming from newgrf
/// @return the corrected index
pub(crate) fn get_newgrf_currency_id_converted(grfcurr_id: u8) -> u8 {
    if usize::from(grfcurr_id) >= TTDPATCH_TO_OTTD_INDEX.len() {
        grfcurr_id
    } else {
        TTDPATCH_TO_OTTD_INDEX[usize::from(grfcurr_id)].to_underlying()
    }
}

/// `_currency_specs[index]`, a live record.
#[derive(Clone, Copy, Debug)]
pub struct CurrencySpecRef(*mut CurrencySpec);

/// `_currency_specs[index]`, for an index below `CURRENCY_END`.
#[expect(unsafe_code, reason = "the address of the static's element")]
#[must_use]
pub fn currency_spec(index: usize) -> CurrencySpecRef {
    // SAFETY: The static is live, and only an address is taken; an index past the end stops the
    // program.
    CurrencySpecRef(unsafe { &raw mut (*CURRENCY_SPECS.get())[index] })
}

/// `_currency_specs[_settings_game.locale.currency]`.
fn current_currency_spec() -> CurrencySpecRef {
    currency_spec(usize::from(settings_game().locale.currency.get()))
}

/// `GetCustomCurrency`: get the custom currency.
#[must_use]
pub fn get_custom_currency() -> CurrencySpecRef {
    currency_spec(usize::from(Currencies::CURRENCY_CUSTOM.to_underlying()))
}

/// `GetCurrency`: the currency of `GetGameSettings()`, which in the main menu are the settings for
/// a new game.
#[must_use]
pub fn get_currency() -> CurrencySpecRef {
    if crate::session::game_mode() == crate::openttd::GameMode::GM_MENU {
        currency_spec(usize::from(settings_newgame().locale.currency.get()))
    } else {
        current_currency_spec()
    }
}

impl CurrencySpecRef {
    /// The record's address.
    pub(crate) fn as_ptr(self) -> *mut CurrencySpec {
        self.0
    }
    record_accessors! {
        self => self.0;
        /// `CurrencySpec::rate`: the conversion rate compared to the base currency.
        @public both rate, set_rate: u16;
        /// `CurrencySpec::to_euro`: year of switching to the Euro.
        @public both to_euro, set_to_euro: CalendarYear;
        both symbol_pos, set_symbol_pos: u8;
        /// `CurrencySpec::name`: display name string of the currency.
        @public both name, set_name: StringID;
    }
}

#[expect(unsafe_code, reason = "views and assigns a text of the live record")]
impl CurrencySpecRef {
    /// `code`, until it is assigned.
    #[must_use]
    pub fn code(self) -> ByteSpan {
        // SAFETY: The module's contract; the borrow ends with the call.
        ByteSpan::of(unsafe { (*self.0).code.as_slice() })
    }
    /// `separator`, until it is assigned.
    #[must_use]
    pub fn separator(self) -> ByteSpan {
        // SAFETY: The module's contract; the borrow ends with the call.
        ByteSpan::of(unsafe { (*self.0).separator.as_slice() })
    }
    /// `prefix`, until it is assigned.
    #[must_use]
    pub fn prefix(self) -> ByteSpan {
        // SAFETY: As in `separator`.
        ByteSpan::of(unsafe { (*self.0).prefix.as_slice() })
    }
    /// `suffix`, until it is assigned.
    #[must_use]
    pub fn suffix(self) -> ByteSpan {
        // SAFETY: As in `separator`.
        ByteSpan::of(unsafe { (*self.0).suffix.as_slice() })
    }
    /// `separator = value`.
    pub fn set_separator(self, value: &[u8]) {
        // SAFETY: The module's contract: the live record's text.
        unsafe { owned_bytes::assign(&raw mut (*self.0).separator, ByteSpan::of(value)) };
    }
    /// `prefix = value`.
    pub fn set_prefix(self, value: &[u8]) {
        // SAFETY: As in `set_separator`.
        unsafe { owned_bytes::assign(&raw mut (*self.0).prefix, ByteSpan::of(value)) };
    }
    /// `suffix = value`.
    pub fn set_suffix(self, value: &[u8]) {
        // SAFETY: As in `set_separator`.
        unsafe { owned_bytes::assign(&raw mut (*self.0).suffix, ByteSpan::of(value)) };
    }
    /// `code = value`.
    pub(crate) fn set_code(self, value: &[u8]) {
        // SAFETY: As in `set_separator`.
        unsafe { owned_bytes::assign(&raw mut (*self.0).code, ByteSpan::of(value)) };
    }
}

/// `GetMaskOfAllowedCurrencies`: get a mask of the allowed currencies depending on the year.
#[must_use]
pub fn get_mask_of_allowed_currencies() -> u64 {
    let mut mask = 0;

    for i in 0..Currencies::CURRENCY_END.to_underlying() {
        let to_euro = currency_spec(usize::from(i)).to_euro();

        if to_euro != CF_NOEURO && to_euro != CF_ISEURO && calendar_year() >= to_euro {
            continue;
        }
        if to_euro == CF_ISEURO && calendar_year() < CalendarYear::from_base(2000) {
            continue;
        }
        set_bit64(&mut mask, i);
    }
    set_bit64(&mut mask, Currencies::CURRENCY_CUSTOM.to_underlying()); // always allow custom currency
    mask
}

/// `_check_switch_to_euro`: verify if the currency chosen by the user is about to be converted
/// to Euro.
pub(crate) fn check_switch_to_euro() {
    let to_euro = current_currency_spec().to_euro();
    if to_euro != CF_NOEURO && to_euro != CF_ISEURO && calendar_year() >= to_euro {
        settings_game().locale.currency.set(2); // this is the index of euro above.
        add_news_item(AddNewsItemArgs::new(
            get_encoded_string(STR_NEWS_EURO_INTRODUCTION, &[]),
            NewsType::Economy,
            NewsStyle::Normal,
            NewsFlags::new(&[]),
        ));
    }
}

/// `ResetCurrencies`: will fill `_currency_specs` array with default values from
/// `origin_currency_specs`. `preserve_custom` will not reset custom currency.
pub(crate) fn reset_currencies(preserve_custom: bool) {
    for (i, origin) in ORIGIN_CURRENCY_SPECS.iter().enumerate() {
        if preserve_custom && i == usize::from(Currencies::CURRENCY_CUSTOM.to_underlying()) {
            continue;
        }
        let currency = currency_spec(i);
        currency.set_rate(origin.rate);
        currency.set_separator(b"");
        currency.set_to_euro(origin.to_euro);
        currency.set_prefix(origin.prefix.as_bytes());
        currency.set_suffix(origin.suffix.as_bytes());
        currency.set_code(origin.code.as_bytes());
        currency.set_symbol_pos(origin.symbol_pos);
        currency.set_name(origin.name);
    }
}

/* Exports for the C++ facades of currency.h. */

/// `GetMaskOfAllowedCurrencies`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_get_mask_of_allowed_currencies() -> u64 {
    get_mask_of_allowed_currencies()
}

/// `ResetCurrencies`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_reset_currencies(preserve_custom: bool) {
    reset_currencies(preserve_custom);
}

#[cfg(test)]
mod tests {
    use super::{Currencies, check_switch_to_euro, reset_currencies};
    use crate::news_func::testing::{Effect, take};
    use crate::news_type::{NewsFlags, NewsReference, NewsStyle, NewsType};
    use crate::settings_type::settings_game;
    use crate::strings_func::get_encoded_string;
    use crate::table::strings::STR_NEWS_EURO_INTRODUCTION;
    use crate::timer_game_calendar::{CalendarYear, convert_ymd_to_date, set_date};

    /// `check_switch_to_euro` switches to Euro and posts `STR_NEWS_EURO_INTRODUCTION` only when
    /// the active currency has a Euro conversion year and the calendar has reached it; earlier
    /// years and non-converting currencies produce no news.
    #[test]
    fn check_switch_to_euro_only_converts_and_announces_at_currency_euro_year() {
        reset_currencies(false);
        let cases = [
            (
                2001,
                Currencies::CURRENCY_DEM,
                Currencies::CURRENCY_DEM,
                false,
            ),
            (
                2001,
                Currencies::CURRENCY_CHF,
                Currencies::CURRENCY_CHF,
                false,
            ),
            (
                2001,
                Currencies::CURRENCY_EUR,
                Currencies::CURRENCY_EUR,
                false,
            ),
            (
                2002,
                Currencies::CURRENCY_CHF,
                Currencies::CURRENCY_CHF,
                false,
            ),
            (
                2002,
                Currencies::CURRENCY_EUR,
                Currencies::CURRENCY_EUR,
                false,
            ),
            (
                2002,
                Currencies::CURRENCY_DEM,
                Currencies::CURRENCY_EUR,
                true,
            ),
        ];
        for (year, before, after, announces) in cases {
            settings_game().locale.currency.set(before.to_underlying());
            set_date(convert_ymd_to_date(CalendarYear::from_base(year), 0, 1), 0);
            take();
            check_switch_to_euro();
            assert_eq!(settings_game().locale.currency.get(), after.to_underlying());
            let effects = take();
            if announces {
                assert_eq!(
                    effects,
                    [Effect::News {
                        headline: get_encoded_string(STR_NEWS_EURO_INTRODUCTION, &[])
                            .as_bytes()
                            .to_vec(),
                        r#type: NewsType::Economy,
                        style: NewsStyle::Normal,
                        flags: NewsFlags::new(&[]),
                        ref1: NewsReference::None,
                        ref2: NewsReference::None,
                        data: None,
                        advice_type: crate::news_type::AdviceType::Invalid,
                    }]
                );
            } else {
                assert_eq!(
                    effects,
                    Vec::new(),
                    "year={year} before={}",
                    before.to_underlying()
                );
            }
        }
    }
}
