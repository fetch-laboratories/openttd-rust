/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `currency.h`, `currency.cpp`: the currency vocabulary the `NewGRF` loader uses, and
//! `_currency_specs`, which stays a C++ array until its storage port (phase 4) and is
//! written through [`CurrencySpecRef`].
//!
//! `_currency_specs` is a static array that lives for the process; an index below
//! `CURRENCY_END` names a live record.
use crate::services::Services as Shared;
use crate::strings_type::StringID;
use crate::timer_game_calendar::CalendarYear;

/// `Currencies`: this enum gives the currencies a unique id which must be maintained for
/// savegame compatibility and in order to refer to them quickly, especially for referencing
/// the custom one.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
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
    /// always the last item
    pub const CURRENCY_END: Self = Self(46);
}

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

/// `_currency_specs[index]`, an index below `CURRENCY_END`, with the shared table whose slots
/// write its members.
#[derive(Clone, Copy)]
pub(crate) struct CurrencySpecRef<'a> {
    shared: &'a Shared,
    index: usize,
}

/// `_currency_specs[index]`.
pub(crate) fn currency_spec(shared: &Shared, index: u32) -> CurrencySpecRef<'_> {
    CurrencySpecRef {
        shared,
        index: index as usize,
    }
}

impl CurrencySpecRef<'_> {
    /// Store `CurrencySpec::name`.
    pub(crate) fn set_name(self, name: StringID) {
        (self.shared.currency_spec_set_name)(self.index, name.base());
    }

    /// `CurrencySpec::code.clear()`.
    pub(crate) fn code_clear(self) {
        (self.shared.currency_spec_code_clear)(self.index);
    }

    /// Store `CurrencySpec::rate`: the conversion rate compared to the base currency.
    pub(crate) fn set_rate(self, rate: u16) {
        (self.shared.currency_spec_set_rate)(self.index, rate);
    }

    /// Store `CurrencySpec::separator`, bytes already made valid.
    pub(crate) fn set_separator(self, separator: &[u8]) {
        (self.shared.currency_spec_set_separator)(self.index, separator.as_ptr(), separator.len());
    }

    /// Store `CurrencySpec::symbol_pos`.
    pub(crate) fn set_symbol_pos(self, symbol_pos: u8) {
        (self.shared.currency_spec_set_symbol_pos)(self.index, symbol_pos);
    }

    /// Store `CurrencySpec::prefix`, bytes already made valid.
    pub(crate) fn set_prefix(self, prefix: &[u8]) {
        (self.shared.currency_spec_set_prefix)(self.index, prefix.as_ptr(), prefix.len());
    }

    /// Store `CurrencySpec::suffix`, bytes already made valid.
    pub(crate) fn set_suffix(self, suffix: &[u8]) {
        (self.shared.currency_spec_set_suffix)(self.index, suffix.as_ptr(), suffix.len());
    }

    /// Store `CurrencySpec::to_euro`: year of switching to the Euro.
    pub(crate) fn set_to_euro(self, to_euro: CalendarYear) {
        (self.shared.currency_spec_set_to_euro)(self.index, to_euro.base());
    }
}
