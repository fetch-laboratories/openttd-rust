/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The signs of stations, waypoints, towns and players on a viewport, and the text effects over
//! them: their position, marking them for repaint, collecting, drawing and clicking them.
//!
//! Contract: as [`super`]'s. A string is made while nothing of this module is borrowed.

use super::kdtree::{ItemID, find_contained, sign_maxwidth};
use super::{mark_viewport_dirty, services, with_drawer, with_open_viewports};
use crate::base_station_base::{self, BaseStation, Station};
use crate::bitmath_func::{has_bit, set_bit};
use crate::company_identity::company_colour;
use crate::company_type::{CompanyID, Owner};
use crate::fontcache::get_height;
use crate::geometry_type::{Rect, RectPadding};
use crate::gfx_func::text::{TextStyle, draw_string, get_string_bounding_box};
use crate::gfx_type::{Colours, DrawPixelInfo, FontSize, StringAlignment, TextColour};
use crate::math::align;
use crate::openttd::{DisplayOptions, GameMode};
use crate::palette::get_colour_gradient;
use crate::palette_func::ColourShade;
use crate::services::Services as Shared;
use crate::services_assert::native_assert;
use crate::session::game_mode;
use crate::settings_type::settings_client;
use crate::signs_base::SignRef;
use crate::station_type::{STATION_FACILITY_GHOST, StationFacilities};
use crate::strings_func::get_string;
use crate::strings_type::StringParameterData::Integer;
use crate::table::strings::{
    STR_SIGN_NAME, STR_STATION_NAME, STR_TOWN_NAME, STR_VIEWPORT_STATION, STR_VIEWPORT_TOWN_CITY,
    STR_VIEWPORT_TOWN_CITY_POP, STR_VIEWPORT_TOWN_POP, STR_WAYPOINT_NAME,
};
use crate::town::record::{larger_town, population};
use crate::town::{self, TOWN_POOL, Town};
use crate::transparency::{
    TransparencyOption, facility_display_opt, is_displayed, is_invisibility_set,
    is_transparency_set,
};
use crate::viewport_type::{
    TrackedViewportSign, Viewport, ViewportSign, ViewportStringFlag, ViewportStringFlags,
};
use crate::window_gui::{FrameFlag, FrameFlags};
use crate::zoom_func::{scale_by_zoom, un_scale_by_zoom};
use crate::zoom_type::ZoomLevel;

/// `StringSpriteToDraw`: a string of the view that is drawn.
#[derive(Debug)]
pub(super) struct StringSpriteToDraw {
    /// The text.
    string: Vec<u8>,
    /// Width of the string.
    width: u16,
    /// Colour of the sign background, or `INVALID_COLOUR` if transparent.
    colour: Colours,
    /// Flags to control the string's appearance.
    flags: ViewportStringFlags,
    /// Left position of string.
    x: i32,
    /// Top position of string.
    y: i32,
}

/// `WidgetDimensions::scaled.fullbevel`: always-scaled bevel thickness.
#[expect(unsafe_code, reason = "a load of the original's static")]
fn fullbevel() -> RectPadding {
    // SAFETY: C++'s static, which lives for the process and changes under the same mutex.
    unsafe { services().scaled_fullbevel.read() }
}

/// The larger one of the heights of both fonts that signs use.
fn max_character_height() -> i32 {
    get_height(FontSize::FS_NORMAL).max(get_height(FontSize::FS_SMALL))
}

/// The width of a sign with the text `str`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original stores the sum to the sign's `uint16_t`"
)]
fn sign_width(str: &[u8], fontsize: FontSize) -> u16 {
    let bevel = fullbevel();
    let text = align(get_string_bounding_box(str, fontsize).width as usize, 2);
    (usize::from(bevel.left) + text + usize::from(bevel.right)) as u16
}

impl ViewportSign {
    /// `UpdatePosition`: update the position of the viewport sign. `center` is the (preferred)
    /// center of the viewport sign, `top` the new top of the sign, `str` the string to show in
    /// the sign, and `str_small` the string to show when zoomed out. If the string is empty then
    /// `str` is used.
    pub(crate) fn update_position(&mut self, center: i32, top: i32, str: &[u8], str_small: &[u8]) {
        if self.width_normal != 0 {
            self.mark_dirty(ZoomLevel::Max);
        }

        self.top = top;

        self.width_normal = sign_width(str, FontSize::FS_NORMAL);
        self.center = center;

        // zoomed out version
        let str_small = if str_small.is_empty() { str } else { str_small };
        self.width_small = sign_width(str_small, FontSize::FS_SMALL);

        self.mark_dirty(ZoomLevel::Max);
    }

    /// `MarkDirty`: mark the sign dirty in all viewports. `maxzoom` is the maximum
    /// [`ZoomLevel`] at which the text is visible.
    #[expect(unsafe_code, reason = "reads the open windows' viewports")]
    pub(crate) fn mark_dirty(&self, maxzoom: ZoomLevel) {
        // We don't know which size will be drawn, so mark the largest area dirty.
        let half_width = i32::from(self.width_normal.max(self.width_small)) / 2 + 1;
        let bevel = fullbevel();
        let height = i32::from(bevel.top) + max_character_height() + i32::from(bevel.bottom) + 1;

        with_open_viewports(|open| {
            for &vp in &open.viewports {
                // SAFETY: A viewport on the list is live, and marking a block changes none.
                let vp = unsafe { &*vp };
                if vp.zoom <= maxzoom {
                    native_assert!(vp.width != 0);
                    let half_width = scale_by_zoom(half_width, vp.zoom);
                    let area = Rect {
                        left: self.center.wrapping_sub(half_width),
                        top: self.top.wrapping_sub(scale_by_zoom(1, vp.zoom)),
                        right: self.center.wrapping_add(half_width),
                        bottom: self.top.wrapping_add(scale_by_zoom(height, vp.zoom)),
                    };
                    mark_viewport_dirty(vp, area);
                }
            }
        });
    }

    /// The width of the sign in the font it is drawn with.
    const fn width(&self, small: bool) -> u16 {
        if small {
            self.width_small
        } else {
            self.width_normal
        }
    }
}

impl TrackedViewportSign {
    /// `UpdatePosition`: update the position of the viewport sign, as
    /// [`ViewportSign::update_position`], which the original hides with it.
    pub(crate) fn update_position(&mut self, center: i32, top: i32, str: &[u8], str_small: &[u8]) {
        self.kdtree_valid = true;
        self.base.update_position(center, top, str, str_small);
    }
}

/// The font of a sign's text.
const fn sign_font(small: bool) -> FontSize {
    if small {
        FontSize::FS_SMALL
    } else {
        FontSize::FS_NORMAL
    }
}

/// The height of a sign on the screen.
fn sign_height(small: bool) -> i32 {
    let bevel = fullbevel();
    i32::from(bevel.top) + get_height(sign_font(small)) + i32::from(bevel.bottom)
}

/// `ViewportAddString`: add a string to draw in the current viewport. `dpi` is the current
/// viewport area, `sign` the sign position and dimension, `flags` control the string's
/// appearance, and `colour` is the colour of the sign background, or `INVALID_COLOUR` if
/// transparent. Only a string inside the viewport bounds is made.
pub(crate) fn viewport_add_string(
    dpi: &DrawPixelInfo,
    sign: &ViewportSign,
    flags: ViewportStringFlags,
    colour: Colours,
    string: impl FnOnce() -> Vec<u8>,
) {
    let left = dpi.left;
    let top = dpi.top;
    let right = left.wrapping_add(dpi.width);
    let bottom = top.wrapping_add(dpi.height);

    let small = flags.test(ViewportStringFlag::Small);
    let sign_height = scale_by_zoom(sign_height(small), dpi.zoom);
    let sign_half_width = scale_by_zoom(i32::from(sign.width(small) / 2), dpi.zoom);

    if bottom < sign.top
        || top > sign.top.wrapping_add(sign_height)
        || right < sign.center.wrapping_sub(sign_half_width)
        || left > sign.center.wrapping_add(sign_half_width)
    {
        return;
    }

    let width = sign.width(small);
    native_assert!(width != 0);
    let sprite = StringSpriteToDraw {
        string: string(),
        width,
        colour,
        flags,
        x: sign.center.wrapping_sub(sign_half_width),
        y: sign.top,
    };
    with_drawer(|vd| vd.string_sprites_to_draw.push(sprite));
}

/// `ExpandRectWithViewportSignMargins`: the area with the margin in which the position of a sign
/// is that reaches into it.
fn expand_rect_with_viewport_sign_margins(r: Rect, zoom: ZoomLevel) -> Rect {
    let bevel = fullbevel();
    let fh = max_character_height();
    let max_tw = sign_maxwidth() / 2 + 1;
    let expand_y = scale_by_zoom(i32::from(bevel.top) + fh + i32::from(bevel.bottom), zoom);
    let expand_x = scale_by_zoom(
        i32::from(bevel.left) + max_tw + i32::from(bevel.right),
        zoom,
    );

    Rect {
        left: r.left.wrapping_sub(expand_x),
        right: r.right.wrapping_add(expand_x),
        top: r.top.wrapping_sub(expand_y),
        bottom: r.bottom.wrapping_add(expand_y),
    }
}

/// `ViewportAddTownStrings`: add town strings to a viewport. `small`: add small versions of
/// strings.
fn viewport_add_town_strings(dpi: &DrawPixelInfo, towns: &[*const Town], small: bool) {
    let mut flags = ViewportStringFlags::EMPTY;
    if small {
        flags = flags
            .set(ViewportStringFlag::Small)
            .set(ViewportStringFlag::Shadow);
    }

    let population_in_label = settings_client().gui.population_in_label.get();
    let (stringid_town, stringid_town_city) = match (small, population_in_label) {
        (true, _) => (STR_TOWN_NAME, STR_TOWN_NAME),
        (false, true) => (STR_VIEWPORT_TOWN_POP, STR_VIEWPORT_TOWN_CITY_POP),
        (false, false) => (STR_TOWN_NAME, STR_VIEWPORT_TOWN_CITY),
    };

    for &t in towns {
        let sign = town::sign(t).base;
        viewport_add_string(dpi, &sign, flags, Colours::INVALID_COLOUR, || {
            get_string(
                if larger_town(t) {
                    stringid_town_city
                } else {
                    stringid_town
                },
                [
                    Integer(town::index(t).base().into()),
                    Integer(population(t).into()),
                ],
            )
        });
    }
}

/// `ViewportAddSignStrings`: add sign strings to a viewport. `small`: add small versions of
/// strings.
fn viewport_add_sign_strings(dpi: &DrawPixelInfo, signs: &[SignRef], small: bool) {
    let mut flags = ViewportStringFlags::EMPTY;
    if small {
        flags = flags.set(ViewportStringFlag::Small);
    }

    // Signs placed by a game script don't have a frame.
    let deity_flags = flags;
    flags = flags.set(if is_transparency_set(TransparencyOption::TO_SIGNS) {
        ViewportStringFlag::TransparentRect
    } else {
        ViewportStringFlag::ColourRect
    });

    for si in signs {
        let owner = si.owner();
        let (flags, colour) = match owner {
            Owner::OWNER_NONE => (flags, Colours::COLOUR_GREY),
            Owner::OWNER_DEITY => (deity_flags, Colours::INVALID_COLOUR),
            _ => (flags, company_colour(owner)),
        };
        viewport_add_string(dpi, &si.sign().base, flags, colour, || {
            get_string(STR_SIGN_NAME, [Integer(si.index().base().into())])
        });
    }
}

/// `ViewportAddStationStrings`: add station strings to a viewport. `small`: add small versions
/// of strings.
fn viewport_add_station_strings(dpi: &DrawPixelInfo, stations: &[*mut BaseStation], small: bool) {
    // Transparent station signs have colour text instead of a colour panel.
    let mut flags =
        ViewportStringFlags::from_element(if is_transparency_set(TransparencyOption::TO_SIGNS) {
            ViewportStringFlag::TextColour
        } else {
            ViewportStringFlag::ColourRect
        });
    if small {
        flags = flags.set(ViewportStringFlag::Small);
    }

    for &st in stations {
        let owner = base_station_base::owner(st);
        let colour = if owner == Owner::OWNER_NONE || !base_station_base::is_in_use(st) {
            Colours::COLOUR_GREY
        } else {
            company_colour(owner)
        };
        let sign = base_station_base::sign(st).base;
        viewport_add_string(dpi, &sign, flags, colour, || {
            let index = Integer(base_station_base::index(st).base().into());
            if Station::is_expected(st) {
                // Station
                let facilities = base_station_base::facilities(st).base();
                get_string(
                    if small {
                        STR_STATION_NAME
                    } else {
                        STR_VIEWPORT_STATION
                    },
                    [index, Integer(facilities.into())],
                )
            } else {
                // Waypoint
                get_string(STR_WAYPOINT_NAME, [index])
            }
        });
    }
}

/// What the display options and the transparency show of the signs.
struct ShownSigns {
    /// The kinds of signs that are shown, as bits of `_display_opt`.
    kinds: u32,
    /// `_local_company`.
    local_company: CompanyID,
}

/// A sign that is shown.
#[derive(Clone, Copy)]
enum ShownSign {
    /// The name of a station or waypoint.
    Station(*mut BaseStation),
    /// The name of a town.
    Town(*const Town),
    /// A placed sign.
    Sign(SignRef),
}

impl ShownSigns {
    /// The kinds that the display options show, among those `possible`.
    fn new(s: &Shared, possible: impl Fn(DisplayOptions) -> bool) -> Self {
        let mut kinds = 0;
        for option in [
            DisplayOptions::DO_SHOW_TOWN_NAMES,
            DisplayOptions::DO_SHOW_STATION_NAMES,
            DisplayOptions::DO_SHOW_SIGNS,
            DisplayOptions::DO_SHOW_WAYPOINT_NAMES,
            DisplayOptions::DO_SHOW_COMPETITOR_SIGNS,
        ] {
            if is_displayed(option) && possible(option) {
                set_bit(&mut kinds, option.to_underlying());
            }
        }
        Self {
            kinds,
            local_company: local_company(s),
        }
    }

    /// Whether a kind of signs is shown.
    fn shows(&self, option: DisplayOptions) -> bool {
        has_bit(self.kinds, option.to_underlying())
    }

    /// Whether the names and signs of competitors are shown.
    fn shows_competitors(&self) -> bool {
        self.shows(DisplayOptions::DO_SHOW_COMPETITOR_SIGNS)
    }

    /// Whether a station or waypoint is shown whose names are.
    fn shows_owner(&self, st: *const BaseStation) -> bool {
        // Don't draw if station is owned by another company and competitor station names are
        // hidden. Stations owned by none are never ignored.
        let owner = base_station_base::owner(st);
        self.shows_competitors() || self.local_company == owner || owner == Owner::OWNER_NONE
    }

    /// Whether a station of these facilities is shown.
    fn shows_facilities(st: *const BaseStation) -> bool {
        // If no facilities are present the station is a ghost station.
        let mut facilities = base_station_base::facilities(st);
        if facilities == StationFacilities::EMPTY {
            facilities = StationFacilities::from_element(STATION_FACILITY_GHOST);
        }

        facilities.any(facility_display_opt())
    }

    /// Visit the shown signs whose position is within the margins around `area`, in the order the
    /// tree gives them.
    fn find(&self, s: &Shared, area: Rect, zoom: ZoomLevel, mut visit: impl FnMut(ShownSign)) {
        let search_rect = expand_rect_with_viewport_sign_margins(area, zoom);
        find_contained(search_rect, |id| match id {
            ItemID::Station(id) => {
                if self.shows(DisplayOptions::DO_SHOW_STATION_NAMES) {
                    let st = BaseStation::get(s, id);
                    if Self::shows_facilities(st) && self.shows_owner(st) {
                        visit(ShownSign::Station(st));
                    }
                }
            }
            ItemID::Waypoint(id) => {
                if self.shows(DisplayOptions::DO_SHOW_WAYPOINT_NAMES) {
                    let st = BaseStation::get(s, id);
                    if self.shows_owner(st) {
                        visit(ShownSign::Station(st));
                    }
                }
            }
            ItemID::Town(id) => {
                if self.shows(DisplayOptions::DO_SHOW_TOWN_NAMES) {
                    visit(ShownSign::Town(TOWN_POOL.get(id)));
                }
            }
            ItemID::Sign(id) => {
                if self.shows(DisplayOptions::DO_SHOW_SIGNS) {
                    let si = SignRef::get(id);
                    // Don't draw if sign is owned by another company and competitor signs should
                    // be hidden.
                    // Note: It is intentional that also signs owned by OWNER_NONE are hidden.
                    // Bankrupt companies can leave OWNER_NONE signs after them.
                    let owner = si.owner();
                    if self.shows_competitors()
                        || self.local_company == owner
                        || owner == Owner::OWNER_DEITY
                    {
                        visit(ShownSign::Sign(si));
                    }
                }
            }
        });
    }
}

/// `_local_company`.
fn local_company(s: &Shared) -> CompanyID {
    CompanyID::from_base((s.local_company)())
}

/// `ViewportAddKdtreeSigns`: add the strings of the signs in the area to those of the view.
pub(super) fn viewport_add_kdtree_signs(s: &Shared, dpi: &DrawPixelInfo) {
    let in_game = game_mode() != GameMode::GM_MENU;
    let signs_invisible = is_invisibility_set(TransparencyOption::TO_SIGNS);
    let shown = ShownSigns::new(s, |option| match option {
        DisplayOptions::DO_SHOW_SIGNS => !signs_invisible,
        DisplayOptions::DO_SHOW_COMPETITOR_SIGNS => true,
        _ => in_game,
    });

    // Collect all the items first and draw afterwards, to ensure layering
    let area = Rect {
        left: dpi.left,
        top: dpi.top,
        right: dpi.left.wrapping_add(dpi.width),
        bottom: dpi.top.wrapping_add(dpi.height),
    };
    let (mut stations, mut towns, mut signs) = (Vec::new(), Vec::new(), Vec::new());
    shown.find(s, area, dpi.zoom, |sign| match sign {
        ShownSign::Station(st) => stations.push(st),
        ShownSign::Town(t) => towns.push(t),
        ShownSign::Sign(si) => signs.push(si),
    });

    // Small versions of signs are used zoom level 4X and higher.
    let small = dpi.zoom >= ZoomLevel::Out4x;

    // Layering order (bottom to top): Town names, signs, stations
    viewport_add_town_strings(dpi, &towns, small);

    // Do not draw signs nor station names if they are set invisible
    if signs_invisible {
        return;
    }

    viewport_add_sign_strings(dpi, &signs, small);
    viewport_add_station_strings(dpi, &stations, small);
}

/// `ViewportDrawStrings`: draw one of the strings of a view.
fn viewport_draw_string(ss: &StringSpriteToDraw, zoom: ZoomLevel) {
    let small = ss.flags.test(ViewportStringFlag::Small);
    let w = i32::from(ss.width);
    let x = un_scale_by_zoom(ss.x, zoom);
    let y = un_scale_by_zoom(ss.y, zoom);
    let h = sign_height(small);
    let frame = Rect {
        left: x,
        top: y,
        right: x.wrapping_add(w).wrapping_sub(1),
        bottom: y.wrapping_add(h).wrapping_sub(1),
    };
    let draw_frame_rect = |flags: FrameFlags| {
        (services().draw_frame_rect)(
            frame.left,
            frame.top,
            frame.right,
            frame.bottom,
            ss.colour,
            flags,
        );
    };

    let mut colour = TextColour::TC_WHITE;
    if ss.flags.test(ViewportStringFlag::ColourRect) {
        if ss.colour != Colours::INVALID_COLOUR {
            draw_frame_rect(FrameFlags::EMPTY);
        }
        colour = TextColour::TC_BLACK;
    } else if ss.flags.test(ViewportStringFlag::TransparentRect) {
        draw_frame_rect(FrameFlags::from_element(FrameFlag::Transparent));
    }

    if ss.flags.test(ViewportStringFlag::TextColour) && ss.colour != Colours::INVALID_COLOUR {
        colour = get_colour_gradient(ss.colour, ColourShade::SHADE_LIGHTER).to_text_colour();
    }

    let bevel = fullbevel();
    let left = x.wrapping_add(bevel.left.into());
    let right = frame.right.wrapping_sub(bevel.right.into());
    let top = y.wrapping_add(bevel.top.into());
    let draw = |offset: i32, top: i32, colour: TextColour, fontsize: FontSize| {
        draw_string(
            left.wrapping_add(offset),
            right.wrapping_add(offset),
            top,
            &ss.string,
            TextStyle {
                colour,
                align: StringAlignment::SA_HOR_CENTER,
                underline: false,
                fontsize,
            },
        );
    };

    let mut shadow_offset = 0;
    if small && ss.flags.test(ViewportStringFlag::Shadow) {
        // Shadow needs to be shifted 1 pixel.
        shadow_offset = i32::from(bevel.top);
        draw(shadow_offset, top, TextColour::TC_BLACK, FontSize::FS_SMALL);
    }

    draw(0, top.wrapping_sub(shadow_offset), colour, sign_font(small));
}

/// `ViewportDrawStrings`: draw the strings of the view, and forget them.
pub(super) fn viewport_draw_strings(zoom: ZoomLevel) {
    // The frames are drawn through a slot, so nothing is borrowed meanwhile.
    let mut strings = with_drawer(|vd| std::mem::take(&mut vd.string_sprites_to_draw));
    for ss in &strings {
        viewport_draw_string(ss, zoom);
    }
    strings.clear();
    with_drawer(|vd| vd.string_sprites_to_draw = strings);
}

/// `CheckClickOnViewportSign(vp, x, y, sign)`: test whether a sign is below the mouse. `x` and
/// `y` are the position of the click in the viewport's coordinates.
fn is_click_on_sign(vp: &Viewport, x: i32, y: i32, sign: &ViewportSign) -> bool {
    let small = vp.zoom >= ZoomLevel::Out4x;
    let sign_half_width = scale_by_zoom(i32::from(sign.width(small) / 2), vp.zoom);
    let sign_height = scale_by_zoom(sign_height(small), vp.zoom);

    y >= sign.top
        && y < sign.top.wrapping_add(sign_height)
        && x >= sign.center.wrapping_sub(sign_half_width)
        && x < sign.center.wrapping_add(sign_half_width)
}

/// `CheckClickOnViewportSign(vp, x, y)`: check whether any viewport sign was clicked, and return
/// whose. `x` and `y` are the position of the click on the screen.
fn sign_at(s: &Shared, vp: &Viewport, x: i32, y: i32) -> Option<ItemID> {
    if game_mode() == GameMode::GM_MENU {
        return None;
    }

    let x = scale_by_zoom(x.wrapping_sub(vp.left), vp.zoom).wrapping_add(vp.virtual_left);
    let y = scale_by_zoom(y.wrapping_sub(vp.top), vp.zoom).wrapping_add(vp.virtual_top);

    let signs_visible = !is_invisibility_set(TransparencyOption::TO_SIGNS);
    let shown = ShownSigns::new(s, |option| match option {
        DisplayOptions::DO_SHOW_TOWN_NAMES | DisplayOptions::DO_SHOW_COMPETITOR_SIGNS => true,
        _ => signs_visible,
    });

    // Topmost of each type that was hit
    let (mut last_station, mut last_town, mut last_sign) = (None, None, None);

    // See viewport_add_kdtree_signs() for details on the search logic
    let area = Rect {
        left: x.wrapping_sub(1),
        top: y.wrapping_sub(1),
        right: x.wrapping_add(1),
        bottom: y.wrapping_add(1),
    };
    let is_hit = |sign: &TrackedViewportSign| is_click_on_sign(vp, x, y, &sign.base);
    shown.find(s, area, vp.zoom, |sign| match sign {
        ShownSign::Station(st) if is_hit(&base_station_base::sign(st)) => last_station = Some(st),
        ShownSign::Town(t) if is_hit(&town::sign(t)) => last_town = Some(t),
        ShownSign::Sign(si) if is_hit(&si.sign()) => last_sign = Some(si),
        _ => {}
    });

    // Select which hit to handle based on priority
    if let Some(st) = last_station {
        let index = base_station_base::index(st);
        Some(if Station::is_expected(st) {
            ItemID::Station(index)
        } else {
            ItemID::Waypoint(index)
        })
    } else if let Some(t) = last_town {
        Some(ItemID::Town(town::index(t)))
    } else {
        last_sign.map(|si| ItemID::Sign(si.index()))
    }
}

/// `CheckClickOnViewportSign(vp, x, y)`: whose sign is at a place on the screen. Returns its
/// `ViewportSignType` and stores its ID.
///
/// # Safety
/// `vp` is a live viewport, and `id` is writable.
#[expect(unsafe_code, reason = "a C ABI export that stores the ID it found")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_viewport_sign_at(
    vp: *const Viewport,
    x: i32,
    y: i32,
    id: *mut u16,
) -> u8 {
    // SAFETY: This function's contract; the copy ends the read.
    let vp = unsafe { vp.read() };
    let (kind, index) = match sign_at(crate::services_assert::shared(), &vp, x, y) {
        None => return 0,
        Some(ItemID::Station(id)) => (1, id.base()),
        Some(ItemID::Waypoint(id)) => (2, id.base()),
        Some(ItemID::Town(id)) => (3, id.base()),
        Some(ItemID::Sign(id)) => (4, id.base()),
    };
    // SAFETY: This function's contract.
    unsafe { id.write(index) };
    kind
}
