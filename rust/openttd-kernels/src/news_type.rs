/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Types related to news (`news_type.h`).

use crate::company::CompanyRef;
use crate::company_type::CompanyManagerFace;
use crate::endian_buffer::{
    CommandArg, Destination, EndianBufferReader, EndianBufferWriter, ReadArg,
};
use crate::engine_type::EngineID;
use crate::gfx_type::Colours;
use crate::industry_type::IndustryID;
use crate::services_assert::native_assert;
use crate::settings::get_setting_from_name;
use crate::settings_type::settings_client;
use crate::sound_type::SoundFx;
use crate::station_type::StationID;
use crate::strings_func::get_string;
use crate::strings_type::{EncodedString, StringID, StringParameterData};
use crate::table::strings::{
    STR_COMPANY_NAME, STR_MESSAGE_NEWS_FORMAT, STR_PRESIDENT_NAME_MANAGER,
};
use crate::tile_type::TileIndex;
use crate::timer_game_calendar::CalendarDate;
use crate::timer_game_common::{calendar_date, calendar_year, economy_date};
use crate::timer_game_economy::EconomyDate;
use crate::town_type::TownID;
use crate::vehicle_type::VehicleID;

/// Type of news (`NewsType`).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct NewsType(u8);
crate::enum_type::impl_underlying!(NewsType, u8; to_underlying, from_underlying);
impl NewsType {
    /// First vehicle arrived for company
    pub const ArrivalCompany: Self = Self(0);
    /// First vehicle arrived for competitor
    pub const ArrivalOther: Self = Self(1);
    /// An accident or disaster has occurred
    pub const Accident: Self = Self(2);
    /// An accident or disaster has occurred
    pub const AccidentOther: Self = Self(3);
    /// Company info (new companies, bankruptcy messages)
    pub const CompanyInfo: Self = Self(4);
    /// Opening of industries
    pub const IndustryOpen: Self = Self(5);
    /// Closing of industries
    pub const IndustryClose: Self = Self(6);
    /// Economic changes (recession, industry up/dowm)
    pub const Economy: Self = Self(7);
    /// Production changes of industry serviced by local company
    pub const IndustryCompany: Self = Self(8);
    /// Production changes of industry serviced by competitor(s)
    pub const IndustryOther: Self = Self(9);
    /// Other industry production changes
    pub const IndustryNobody: Self = Self(10);
    /// Bits of news about vehicles of the company
    pub const Advice: Self = Self(11);
    /// New vehicle has become available
    pub const NewVehicles: Self = Self(12);
    /// A type of cargo is (no longer) accepted
    pub const Acceptance: Self = Self(13);
    /// News about subsidies (announcements, expirations, acceptance)
    pub const Subsidies: Self = Self(14);
    /// General news (from towns)
    pub const General: Self = Self(15);
    /// end-of-array marker
    pub const End: Self = Self(16);
}

/// Sub type of the `NewsType::Advice` to be able to remove specific news items (`AdviceType`).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AdviceType(u8);
crate::enum_type::impl_underlying!(AdviceType, u8; to_underlying);
impl AdviceType {
    /// Next (order) destination is too far for the aircraft type.
    pub const AircraftDestinationTooFar: Self = Self(0);
    /// Autorenew or autoreplace failed.
    pub const AutorenewFailed: Self = Self(1);
    /// Something wrong with the order, e.g. invalid or duplicate entries, too few entries.
    pub const Order: Self = Self(2);
    /// The refit order failed to execute.
    pub const RefitFailed: Self = Self(3);
    /// The train got stuck and needs to be unstuck manually.
    pub const TrainStuck: Self = Self(4);
    /// The vehicle has become lost.
    pub const VehicleLost: Self = Self(5);
    /// The vehicle is starting to get old.
    pub const VehicleOld: Self = Self(6);
    /// The vehicle is costing you money.
    pub const VehicleUnprofitable: Self = Self(7);
    /// The vehicle is waiting in the depot.
    pub const VehicleWaiting: Self = Self(8);
    /// No advice type.
    pub const Invalid: Self = Self(9);
}

/// News Window Styles (`NewsStyle`).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NewsStyle(u8);
crate::enum_type::impl_underlying!(NewsStyle, u8; to_underlying, from_underlying);
impl NewsStyle {
    /// Thin news item. (Newspaper with headline and viewport)
    pub const Thin: Self = Self(0);
    /// Small news item. (Information window with text and viewport)
    pub const Small: Self = Self(1);
    /// Normal news item. (Newspaper with text only)
    pub const Normal: Self = Self(2);
    /// Vehicle news item. (new engine available)
    pub const Vehicle: Self = Self(3);
    /// Company news item. (Newspaper with face)
    pub const Company: Self = Self(4);
}

/// Various OR-able news-item flags (`NewsFlag`).
///
/// `NewsFlag::InColour` is set automatically if needed.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NewsFlag(u8);
impl NewsFlag {
    /// News item is shown in colour (otherwise it is shown in black & white).
    pub const InColour: Self = Self(0);
    /// News item disables transparency in the viewport.
    pub const NoTransparency: Self = Self(1);
    /// News item uses shaded colours.
    pub const Shaded: Self = Self(2);
    /// String param 0 contains a vehicle ID. (special autoreplace behaviour)
    pub const VehicleParam0: Self = Self(3);
}

/// `NewsFlags`, an `EnumBitSet<NewsFlag, uint8_t>`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NewsFlags(u8);
openttd_core::impl_enum_bitset!(NewsFlags, NewsFlag, u8; EMPTY, from_element, test, set);
impl NewsFlags {
    /// The set `{flags...}`.
    #[must_use]
    pub const fn new(flags: &[NewsFlag]) -> Self {
        let mut set = Self::EMPTY;
        let mut i = 0;
        while i < flags.len() {
            set = set.set(flags[i]);
            i += 1;
        }
        set
    }
}

/// News display options (`NewsDisplay`).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NewsDisplay(u8);
crate::enum_type::impl_underlying!(NewsDisplay, u8; to_underlying, from_underlying);
impl NewsDisplay {
    /// Only show a reminder in the status bar.
    pub const Off: Self = Self(0);
    /// Show ticker.
    pub const Summary: Self = Self(1);
    /// Show newspaper.
    pub const Full: Self = Self(2);
}

/// Per-`NewsType` data (`NewsTypeData`).
#[derive(Clone, Copy, Debug)]
pub(crate) struct NewsTypeData {
    /// Name of the display setting.
    pub(crate) name: &'static [u8],
    /// Maximum age of news items (in days).
    pub(crate) age: u8,
    /// Sound to play.
    pub(crate) sound: SoundFx,
}

impl NewsTypeData {
    /// Construct this entry.
    pub(crate) const fn new(name: &'static [u8], age: u8, sound: SoundFx) -> Self {
        Self { name, age, sound }
    }

    /// `NewsTypeData::GetDisplay`: return the news display option.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "NewsTypeData::GetDisplay casts IntSettingDesc::Read (int32_t) to NewsDisplay (uint8_t)"
    )]
    pub(crate) fn get_display(&self) -> NewsDisplay {
        let sd = get_setting_from_name(self.name);
        native_assert!(sd.is_some_and(|sd| sd.int().is_some()));
        let value = sd
            .expect("news_display setting exists")
            .read_int(std::ptr::null_mut());
        NewsDisplay::from_underlying(value as u8)
    }
}

/// References to objects in news (`NewsReference`).
///
/// Be careful! Vehicles are a special case, as news are kept when vehicles are
/// autoreplaced/renewed. You have to make sure, `ChangeVehicleNews` catches the `DParams` of
/// your message. This is NOT ensured by the references.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NewsReference {
    /// `std::monostate`.
    #[default]
    None,
    /// A tile.
    Tile(TileIndex),
    /// A vehicle.
    Vehicle(VehicleID),
    /// A station.
    Station(StationID),
    /// An industry.
    Industry(IndustryID),
    /// A town.
    Town(TownID),
    /// An engine.
    Engine(EngineID),
}

impl NewsReference {
    /// The alternative's index in the original's `std::variant`: 0 `std::monostate`, then tile,
    /// vehicle, station, industry, town and engine.
    #[must_use]
    pub const fn variant_index(self) -> u8 {
        match self {
            Self::None => 0,
            Self::Tile(_) => 1,
            Self::Vehicle(_) => 2,
            Self::Station(_) => 3,
            Self::Industry(_) => 4,
            Self::Town(_) => 5,
            Self::Engine(_) => 6,
        }
    }
}

/// The operators `misc/endian_buffer.hpp` gives a `std::variant`: the alternative's index as
/// one byte, then the alternative, which is nothing for `std::monostate`.
impl CommandArg for NewsReference {
    const MAX_SIZE: Option<usize> = Some(1 + size_of::<u32>());
    fn write<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
        self.variant_index().write(w);
        match self {
            Self::None => {}
            Self::Tile(tile) => tile.write(w),
            Self::Vehicle(vehicle) => vehicle.write(w),
            Self::Station(station) => station.write(w),
            Self::Industry(industry) => industry.write(w),
            Self::Town(town) => town.write(w),
            Self::Engine(engine) => engine.write(w),
        }
    }
}

/// An index that names no alternative leaves the first and reads nothing more.
impl ReadArg<'_> for NewsReference {
    const TYPE: &'static str = "NewsReference";
    fn read(r: &mut EndianBufferReader<'_>) -> Self {
        match u8::read(r) {
            1 => Self::Tile(ReadArg::read(r)),
            2 => Self::Vehicle(ReadArg::read(r)),
            3 => Self::Station(ReadArg::read(r)),
            4 => Self::Industry(ReadArg::read(r)),
            5 => Self::Town(ReadArg::read(r)),
            6 => Self::Engine(ReadArg::read(r)),
            _ => Self::None,
        }
    }
}

/// Data that needs to be stored for company news messages (`CompanyNewsInformation`).
///
/// The problem with company news messages are the custom name of the companies and the fact
/// that the company data is reset, resulting in wrong names and such.
#[derive(Clone, Debug)]
pub struct CompanyNewsInformation {
    /// The name of the company.
    pub company_name: Vec<u8>,
    /// The name of the president.
    pub president_name: Vec<u8>,
    /// The name of the company taking over this one.
    pub other_company_name: Vec<u8>,
    /// Title string ID.
    pub title: StringID,
    /// The face of the president.
    pub face: CompanyManagerFace,
    /// The colour related to the company.
    pub colour: Colours,
}

impl CompanyNewsInformation {
    /// `CompanyNewsInformation::CompanyNewsInformation` (`company_cmd.cpp`): fill the
    /// `CompanyNewsInformation` struct with the required data. `c` is the current company, and
    /// `other` is the other company (`None` if not relevant).
    #[must_use]
    pub(crate) fn new(title: StringID, mut c: CompanyRef, other: Option<CompanyRef>) -> Self {
        let company_name = get_string(
            STR_COMPANY_NAME,
            [StringParameterData::Integer(c.index().base().into())],
        );

        let other_company_name = if let Some(other) = other {
            let name = get_string(
                STR_COMPANY_NAME,
                [StringParameterData::Integer(other.index().base().into())],
            );
            c = other;
            name
        } else {
            Vec::new()
        };

        let president_name = get_string(
            STR_PRESIDENT_NAME_MANAGER,
            [StringParameterData::Integer(c.index().base().into())],
        );

        Self {
            company_name,
            president_name,
            other_company_name,
            title,
            face: c.face(),
            colour: c.colour(),
        }
    }
}

/// Information about a single item of news (`NewsItem`).
#[derive(Clone, Debug)]
pub struct NewsItem {
    /// Headline of news.
    pub headline: EncodedString,
    /// Calendar date to show for the news.
    pub date: CalendarDate,
    /// Economy date of the news item, never shown but used to calculate age.
    pub economy_date: EconomyDate,
    /// Type of the news.
    pub r#type: NewsType,
    /// The type of advice, to be able to remove specific advices later on.
    pub advice_type: AdviceType,
    /// Window style for the news.
    pub style: NewsStyle,
    /// `NewsFlags` bits.
    pub flags: NewsFlags,
    /// Reference 1 to some object: used for a possible viewport, scrolling after clicking on the
    /// news, and for deleting the news when the object is deleted.
    pub ref1: NewsReference,
    /// Reference 2 to some object: used for scrolling after clicking on the news, and for
    /// deleting the news when the object is deleted.
    pub ref2: NewsReference,
    /// Custom data for the news item that will be deallocated (deleted) when the news item has
    /// reached its end. `CompanyNewsInformation` is the only type of additional data used.
    pub data: Option<Box<CompanyNewsInformation>>,
}

impl NewsItem {
    /// `NewsItem::NewsItem` (`news_gui.cpp`): create a new news item to be shown.
    #[must_use]
    pub(crate) fn new(args: crate::news_func::AddNewsItemArgs) -> Self {
        let mut flags = args.flags;
        // show this news message in colour?
        if calendar_year() >= settings_client().gui.coloured_news_year.get() {
            flags = flags.set(NewsFlag::InColour);
        }
        Self {
            headline: args.headline,
            date: calendar_date(),
            economy_date: economy_date(),
            r#type: args.r#type,
            advice_type: args.advice_type,
            style: args.style,
            flags,
            ref1: args.ref1,
            ref2: args.ref2,
            data: args.data,
        }
    }

    /// `NewsItem::GetStatusText` (`news_gui.cpp`): get the formatted status-bar / history text.
    #[must_use]
    pub fn get_status_text(&self) -> Vec<u8> {
        format_news_status_text(&self.headline, self.data.as_deref().map(|cni| cni.title))
    }
}

/// Shared body of `NewsItem::GetStatusText` (`news_gui.cpp`), used by both [`NewsItem`] and the
/// crash-survey snapshot in `news_gui.rs`.
pub(crate) fn format_news_status_text(
    headline: &EncodedString,
    company_title: Option<StringID>,
) -> Vec<u8> {
    let decoded = headline.get_decoded_string();
    if let Some(title) = company_title {
        // CompanyNewsInformation is the only type of additional data used.
        return get_string(
            STR_MESSAGE_NEWS_FORMAT,
            [
                StringParameterData::Integer(title.base().into()),
                StringParameterData::String(&decoded),
            ],
        );
    }
    decoded
}
