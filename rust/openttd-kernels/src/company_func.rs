/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `company_func.h`: `_current_company`, the company that the running command, script or loop
//! acts for; the colour of a company's text; the parameters that name an owner; and the refresh
//! of the windows of companies whose finances changed.
//!
//! C++ reads and writes the static in place. The game-state mutex serializes every access, and
//! no reference to the static is formed: each access is one load or store of its byte.
#![deny(unsafe_code)]

use crate::bitmath_func::SetBitIterator;
use crate::company::CompanyRef;
use crate::company_identity::company_colour;
use crate::company_type::{CompanyID, CompanyMask, MAX_COMPANIES, Owner};
use crate::game_state::GameState;
use crate::gfx_type::{Colours, PaletteID, TextColour};
use crate::industrytype::NativeVec;
use crate::palette::get_colour_gradient;
use crate::palette_func::ColourShade;
use crate::services::Services;
use crate::services_assert::{native_assert, shared};
use crate::sprite::get_colour_palette;
use crate::strings_type::StringParameterData::{self, Empty, Integer};
use crate::table::strings::{STR_COMPANY_NAME, STR_COMPANY_SOMEONE, STR_TOWN_NAME};
use crate::tile_type::TileIndex;
use crate::vehicle_transactions::TransactionServices;
use crate::vehicle_type::VehicleType;
use crate::widgets::{
    WID_C_DESC_COMPANY_VALUE, WID_CF_BALANCE_VALUE, WID_CF_EXPS_PRICE3, WID_CF_LOAN_VALUE,
    WID_CF_MAXLOAN_VALUE, WID_CF_OWN_VALUE, WID_S_RIGHT,
};
use crate::window_func::{find_window_by_id, set_window_widget_dirty};
use crate::window_type::{WindowClass, WindowNumber};

/// `_current_company`: company currently doing an action.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(export_name = "_current_company")]
static CURRENT_COMPANY: GameState<CompanyID> = GameState::new(CompanyID::from_base(0));

/// `_company_manager_face`: for company manager face storage in openttd.cfg. C++ reads and writes
/// it in place.
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_company_manager_face")]
pub(crate) static COMPANY_MANAGER_FACE: GameState<NativeVec<u8>> = GameState::new(NativeVec::new());

/// `_current_company`, read at the original's observation point.
#[expect(unsafe_code, reason = "a field-sized load of the process-wide static")]
pub(crate) fn current_company() -> CompanyID {
    // SAFETY: The module's contract.
    unsafe { CURRENT_COMPANY.get().read() }
}

/// `_current_company = company`.
#[expect(unsafe_code, reason = "a field-sized store of the process-wide static")]
pub(crate) fn set_current_company(company: CompanyID) {
    // SAFETY: The module's contract.
    unsafe { CURRENT_COMPANY.get().write(company) };
}

/// `_local_company`: company controlled by the human player at this client. Can also be
/// `COMPANY_SPECTATOR`.
#[must_use]
pub fn local_company(s: &Services) -> CompanyID {
    CompanyID::from_base((s.local_company)())
}

/// The member of `Company::Get(company)->settings.vehicle` that holds the default service interval
/// of vehicles of the type, for a company that exists.
#[must_use]
pub fn company_service_interval(company: CompanyID, r#type: VehicleType) -> i32 {
    let company = CompanyRef::get(crate::services_assert::shared(), company);
    crate::company::company_service_interval(Some(company), r#type)
}

/// `Company::Get(company)->settings.vehicle.servint_ispercent`, for a company that exists.
#[must_use]
pub fn company_service_interval_is_percent(company: CompanyID) -> bool {
    let company = CompanyRef::get(crate::services_assert::shared(), company);
    TransactionServices::interval_is_percent_of(company)
}

/// `GetCompanyPalette` (`company_cmd.cpp`): get the palette for recolouring with the colour of a
/// company.
///
/// The sign list of the scenario editor asks for that of `OWNER_DEITY`. The original then reads
/// behind its array of colours, where its Linux build has a zero, which is dark blue.
#[must_use]
pub fn get_company_palette(company: CompanyID) -> PaletteID {
    let colour = if company.base() < MAX_COMPANIES {
        company_colour(company)
    } else {
        Colours::COLOUR_DARK_BLUE
    };
    get_colour_palette(colour)
}

/// `GetCompanyPalette`, for the C++ drawing and windows.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_get_company_palette(company: u8) -> PaletteID {
    get_company_palette(CompanyID::from_base(company))
}

/// `GetDrawStringCompanyColour` (`company_cmd.cpp`): get the colour for `DrawString`-subroutines
/// which matches the colour of the company.
pub(crate) fn get_draw_string_company_colour(s: &Services, company: CompanyID) -> TextColour {
    let colour = if crate::company_base::is_valid_id(s, company) {
        company_colour(company)
    } else {
        Colours::COLOUR_WHITE
    };
    get_colour_gradient(colour, ColourShade::SHADE_NORMAL).to_text_colour()
}

/// `_dirty_company_finances`: bitmask of company finances that should be marked dirty.
static DIRTY_COMPANY_FINANCES: GameState<CompanyMask> = GameState::new(CompanyMask::EMPTY);

/// `InvalidateCompanyWindows` (`company_cmd.cpp`): mark all finance windows owned by a company as
/// needing a refresh. The actual refresh is deferred until the end of the gameloop to reduce
/// duplicated work.
#[expect(unsafe_code, reason = "changes the process-wide static")]
pub(crate) fn invalidate_company_windows(cid: CompanyID) {
    // SAFETY: The module's contract; the borrow ends with the statement.
    unsafe { &mut *DIRTY_COMPANY_FINANCES.get() }.set(cid);
}

/// The callback of `invalidate_company_windows_interval`: refresh all company finance windows
/// previously marked dirty.
#[expect(unsafe_code, reason = "loads and stores of the process-wide static")]
pub(crate) fn refresh_company_windows() {
    let dirty = DIRTY_COMPANY_FINANCES.get();
    // SAFETY: The module's contract.
    let companies = unsafe { dirty.read() };
    for cid in SetBitIterator::new(companies.base().into()).map(CompanyID::from_base) {
        if cid == local_company(shared()) {
            set_window_widget_dirty(
                WindowClass::WC_STATUS_BAR,
                WindowNumber::from_base(0),
                WID_S_RIGHT,
            );
        }
        if let Some(w) = find_window_by_id(WindowClass::WC_FINANCES, cid.into()) {
            w.set_widget_dirty(WID_CF_EXPS_PRICE3);
            w.set_widget_dirty(WID_CF_OWN_VALUE);
            w.set_widget_dirty(WID_CF_LOAN_VALUE);
            w.set_widget_dirty(WID_CF_BALANCE_VALUE);
            w.set_widget_dirty(WID_CF_MAXLOAN_VALUE);
        }
        set_window_widget_dirty(
            WindowClass::WC_COMPANY,
            cid.into(),
            WID_C_DESC_COMPANY_VALUE,
        );
    }
    // SAFETY: The module's contract.
    unsafe { dirty.write(CompanyMask::EMPTY) };
}

/// `GetParamsForOwnedBy` (`company_cmd.cpp`): get the right parameters for `STR_ERROR_OWNED_BY`.
/// `owner` is the owner to get the name of, and `tile` optional, to get the right town; if `tile`
/// is 0 then the owner can't be `OWNER_TOWN`.
pub(crate) fn get_params_for_owned_by(
    s: &Services,
    owner: Owner,
    tile: TileIndex,
) -> [StringParameterData<'static>; 2] {
    if owner == Owner::OWNER_TOWN {
        native_assert!(tile != 0);
        let t = crate::town::spatial::closest_town_from_tile(s, tile, u32::MAX);
        return [
            Integer(STR_TOWN_NAME.base().into()),
            Integer(crate::town::index(t).base().into()),
        ];
    }

    if !crate::company_base::is_valid_id(s, owner) {
        return [Integer(STR_COMPANY_SOMEONE.base().into()), Empty];
    }

    [
        Integer(STR_COMPANY_NAME.base().into()),
        Integer(owner.base().into()),
    ]
}

/// `GetParamsForOwnedBy`, for the land information window: the values of the numbers among the two
/// parameters, and how many of them are numbers.
///
/// # Safety
/// `values` has room for two numbers.
#[expect(unsafe_code, reason = "a C ABI export that fills the caller's array")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_get_params_for_owned_by(
    owner: Owner,
    tile: TileIndex,
    values: *mut u64,
) -> u32 {
    let params = get_params_for_owned_by(shared(), owner, tile);
    let mut count = 0;
    for param in params {
        if let Integer(value) = param {
            // SAFETY: The caller's array of two.
            unsafe { values.add(count).write(value) };
            count += 1;
        }
    }
    if count == params.len() { 2 } else { 1 }
}

/// `_company_manager_face = value`.
#[cfg(test)]
#[expect(unsafe_code, reason = "assigns a string that C++ shares")]
pub(crate) fn set_company_manager_face(value: &[u8]) {
    // SAFETY: The module's contract, and `value` is live for the call.
    unsafe { NativeVec::assign(COMPANY_MANAGER_FACE.get(), value.as_ptr(), value.len()) };
}

/// `_company_manager_face`: a copy of the setting's bytes.
#[expect(unsafe_code, reason = "reads a string that C++ shares")]
pub(crate) fn company_manager_face() -> Vec<u8> {
    // SAFETY: The module's contract; the borrow ends with the copy.
    unsafe { &*COMPANY_MANAGER_FACE.get() }.to_vec()
}

/// What tests see of the companies whose windows wait for a refresh.
#[cfg(test)]
pub(crate) mod testing {
    use super::DIRTY_COMPANY_FINANCES;
    use crate::bitmath_func::SetBitIterator;
    use crate::company_type::CompanyMask;

    /// `_dirty_company_finances`, which is empty afterwards.
    #[expect(unsafe_code, reason = "exchanges the process-wide static")]
    pub(crate) fn take_dirty_finances() -> Vec<u8> {
        // SAFETY: Each test has its own process.
        let dirty = unsafe { DIRTY_COMPANY_FINANCES.get().replace(CompanyMask::EMPTY) };
        SetBitIterator::new(dirty.base().into()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry_type::Rect;
    use crate::gfx_func::testing::{take_invalid_rect, watch_screen_of};
    use crate::palette::openttd_rust_set_colour_gradient;
    use crate::test_kit::{company_identity, valid_companies};
    use crate::widget_type::{NWidgetClass, WidgetRecord, WidgetRef, WidgetType};
    use crate::window_func::testing::{Effect, NO_HANDLER, open_window, set_open, take};

    /// Company 2 is the local one.
    extern "C" fn second_company() -> u8 {
        2
    }

    /// A millisecond after a company changed, on whatever thread, the timer marks the year's
    /// expenses, the own funds, the loan, the balance and the maximum loan of its finances, and its
    /// value in its own window; for the local company alone the balance of the status bar too. It
    /// does so once.
    #[test]
    fn the_timer_refreshes_the_companies_that_changed() {
        crate::services_assert::isolate_test!(isolate_test_record);
        let _map = crate::map_func::fixture::TestMap::new(6, 6);
        let shared = Services {
            local_company: second_company,
            ..crate::test_tables::SHARED
        };
        crate::services_assert::bind_test_services(&shared, true);
        watch_screen_of(640, 480);
        let place = |left: i32| Rect {
            left,
            top: 100,
            right: left + 100,
            bottom: 200,
        };
        // One widget at a time stands in the finances of companies 2 and 7, which change, and of
        // company 4, which does not.
        for widget in 0..32 {
            set_open(None);
            for (company, left) in [(2, 0), (4, 200), (7, 400)] {
                let number = CompanyID::from_base(company).into();
                let w = open_window(
                    WindowClass::WC_FINANCES,
                    number,
                    place(left),
                    None,
                    &NO_HANDLER,
                );
                let record = WidgetRecord::new(NWidgetClass::Leaf, WidgetType::WWT_EMPTY, widget);
                let leaf = WidgetRef::make(record);
                leaf.set_pos_x(10);
                leaf.set_pos_y(20);
                leaf.set_current_x(30);
                leaf.set_current_y(40);
                leaf.insert_into(w.widget_lookup());
            }
            let marked = matches!(
                widget,
                WID_CF_EXPS_PRICE3
                    | WID_CF_BALANCE_VALUE
                    | WID_CF_LOAN_VALUE
                    | WID_CF_OWN_VALUE
                    | WID_CF_MAXLOAN_VALUE
            );
            // The timer itself runs in one round: the other core timers need 30 milliseconds.
            let pass = || match widget {
                WID_CF_EXPS_PRICE3 => crate::timer_window::elapsed(1),
                _ => refresh_company_windows(),
            };
            for changed in [2, 7] {
                take_invalid_rect();
                let nothing = take_invalid_rect();
                take();
                std::thread::spawn(move || {
                    invalidate_company_windows(CompanyID::from_base(changed));
                })
                .join()
                .unwrap();
                assert_eq!((take_invalid_rect(), take()), (nothing, vec![]));

                pass();
                let left = if changed == 2 { 10 } else { 410 };
                let rect = Rect {
                    left,
                    top: 120,
                    right: left + 30,
                    bottom: 160,
                };
                let expected = if marked { rect } else { nothing };
                assert_eq!(take_invalid_rect(), expected, "widget {widget}");
                let number = WindowNumber::from_base;
                let status_bar = Effect::SetWindowWidgetDirty(
                    WindowClass::WC_STATUS_BAR,
                    number(0),
                    WID_S_RIGHT,
                );
                let value = Effect::SetWindowWidgetDirty(
                    WindowClass::WC_COMPANY,
                    number(changed.into()),
                    WID_C_DESC_COMPANY_VALUE,
                );
                let mut effects = vec![value];
                if changed == 2 {
                    effects.insert(0, status_bar);
                }
                assert_eq!(take(), effects);

                pass();
                assert_eq!((take_invalid_rect(), take()), (nothing, vec![]));
            }
        }
        assert_eq!(testing::take_dirty_finances(), []);
    }

    /// The text of a company has the normal shade of its colour, and that of an invalid company
    /// the one of white.
    #[test]
    fn a_company_s_text_has_its_colour() {
        crate::services_assert::isolate_test!(isolate_test_record);
        let _map = crate::map_func::fixture::TestMap::new(6, 6);
        crate::services_assert::bind_test_services(&crate::test_tables::SHARED, true);
        valid_companies(&[3, 6]);
        let shared = Services {
            company_identity,
            ..crate::test_tables::SHARED
        };
        for colour in 0..Colours::COLOUR_END.to_underlying() {
            for shade in [
                ColourShade::SHADE_DARK,
                ColourShade::SHADE_NORMAL,
                ColourShade::SHADE_LIGHT,
            ] {
                openttd_rust_set_colour_gradient(
                    Colours::from_underlying(colour),
                    shade,
                    colour * 8 + shade.to_underlying(),
                );
            }
        }
        let normal = ColourShade::SHADE_NORMAL.to_underlying();
        for (company, colour) in [
            (3, Colours::COLOUR_MAUVE),
            (6, Colours::COLOUR_CREAM),
            (5, Colours::COLOUR_WHITE),
            (CompanyID::COMPANY_SPECTATOR.base(), Colours::COLOUR_WHITE),
        ] {
            let company = CompanyID::from_base(company);
            if company < MAX_COMPANIES {
                // Of company 5, which is not in the pool, the colour is not asked for.
                let of_company = if company == 5 {
                    Colours::COLOUR_RED
                } else {
                    colour
                };
                crate::company_identity::set_company_colour(company, of_company);
            }
            // `TC_IS_PALETTE_COLOUR` and the place in the palette.
            let expected = 0x100 | u16::from(colour.to_underlying() * 8 + normal);
            let text_colour = get_draw_string_company_colour(&shared, company);
            assert_eq!(text_colour.to_underlying(), expected);
        }
    }
}
