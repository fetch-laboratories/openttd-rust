/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Link graph overlay (`src/linkgraph/linkgraph_gui.cpp`, `LinkGraphOverlay` and
//! `LinkProperties`).
//!
//! # Contract
//!
//! Everything here runs serially on the thread holding the game-state mutex. An overlay stores no
//! [`WindowRef`]; callers pass the live owner window on each operation (`viewport_draw_overlay`,
//! `show_viewport_overlay_tooltip`, `LinkGraphLegendWindow`, and the temporary `SmallMapWindow`
//! facade). `SharedLinkGraphOverlay` wraps [`Rc<WindowCell<LinkGraphOverlay>>`] so borrows are
//! checked against window reentrancy (`assert_none_borrowed`); any call that can enter a window
//! (`gui_show_tooltips`) runs after the cell borrow ends.

use crate::base_station_base::{self, BaseStation, Station};
use crate::cargo_type::{CargoType, CargoTypes};
use crate::cargotype::{SetCargoBitIterator, cargo_spec_get};
use crate::company::CompanyRef;
use crate::company_type::{CompanyID, CompanyMask};
use crate::game_state::GameState;
use crate::geometry_type::{Point, Rect, centre_bounds};
use crate::gfx_func::shapes::{gfx_draw_line, gfx_fill_rect};
use crate::gfx_type::{Colours, DrawPixelInfo, Fill, PixelColour};
use crate::palette::get_colour_gradient;
use crate::palette_func::ColourShade;
use crate::raw_field::read_field;
use crate::services_assert::{native_assert, shared};
use crate::settings_type::{settings_client, settings_game};
use crate::station_base::GoodsEntry;
use crate::station_type::StationID;
use crate::strings::append_get_string;
use crate::strings_func::{get_encoded_string, get_string};
use crate::strings_type::{EncodedString, StringParameterData};
use crate::table::strings::{
    STR_LINKGRAPH_STATS_TOOLTIP_MINUTE, STR_LINKGRAPH_STATS_TOOLTIP_MONTH,
    STR_LINKGRAPH_STATS_TOOLTIP_RETURN_EXTENSION, STR_LINKGRAPH_STATS_TOOLTIP_TIME_EXTENSION,
};
use crate::timer_game_economy::using_wallclock_units;
use crate::timer_game_tick::DAY_TICKS;
use crate::viewport::movement::get_viewport_station_middle;
use crate::window::rust_window::WindowCell;
use crate::window_gui::{TooltipCloseCondition, WindowRecord, WindowRef, gui_show_tooltips};
use crate::window_openers::get_small_map_station_middle;
use crate::window_type::WidgetID;
use crate::zoom_func::scale_gui_trad;
use std::collections::BTreeMap;
use std::rc::Rc;

/// `LinkGraphOverlay::LINK_COLOURS`: colours for the various "load" states of links. Ordered from
/// "unused" to "overloaded".
pub const LINK_COLOURS: [[PixelColour; 12]; 4] = [
    [
        PixelColour { p: 0x0f },
        PixelColour { p: 0xd1 },
        PixelColour { p: 0xd0 },
        PixelColour { p: 0x57 },
        PixelColour { p: 0x55 },
        PixelColour { p: 0x53 },
        PixelColour { p: 0xbf },
        PixelColour { p: 0xbd },
        PixelColour { p: 0xba },
        PixelColour { p: 0xb9 },
        PixelColour { p: 0xb7 },
        PixelColour { p: 0xb5 },
    ],
    [
        PixelColour { p: 0x0f },
        PixelColour { p: 0xd1 },
        PixelColour { p: 0xd0 },
        PixelColour { p: 0x57 },
        PixelColour { p: 0x55 },
        PixelColour { p: 0x53 },
        PixelColour { p: 0x96 },
        PixelColour { p: 0x95 },
        PixelColour { p: 0x94 },
        PixelColour { p: 0x93 },
        PixelColour { p: 0x92 },
        PixelColour { p: 0x91 },
    ],
    [
        PixelColour { p: 0x0f },
        PixelColour { p: 0x0b },
        PixelColour { p: 0x09 },
        PixelColour { p: 0x07 },
        PixelColour { p: 0x05 },
        PixelColour { p: 0x03 },
        PixelColour { p: 0xbf },
        PixelColour { p: 0xbd },
        PixelColour { p: 0xba },
        PixelColour { p: 0xb9 },
        PixelColour { p: 0xb7 },
        PixelColour { p: 0xb5 },
    ],
    [
        PixelColour { p: 0x0f },
        PixelColour { p: 0x0b },
        PixelColour { p: 0x0a },
        PixelColour { p: 0x09 },
        PixelColour { p: 0x08 },
        PixelColour { p: 0x07 },
        PixelColour { p: 0x06 },
        PixelColour { p: 0x05 },
        PixelColour { p: 0x04 },
        PixelColour { p: 0x03 },
        PixelColour { p: 0x02 },
        PixelColour { p: 0x01 },
    ],
];

/// Original `static std::string tooltip_extension` in `LinkGraphOverlay::ShowTooltip`.
static TOOLTIP_EXTENSION: GameState<Vec<u8>> = GameState::new(Vec::new());

/// `LinkProperties`: monthly statistics for a link between two stations.
/// Only the cargo type of the most saturated linkgraph is taken into account.
#[derive(Clone, Copy, Debug)]
struct LinkProperties {
    /// Cargo type of the link.
    cargo: CargoType,
    /// Capacity of the link.
    capacity: u32,
    /// Actual usage of the link.
    usage: u32,
    /// Planned usage of the link.
    planned: u32,
    /// Travel time of the link.
    time: u32,
    /// If this is a shared link to be drawn dashed.
    shared: bool,
}

impl Default for LinkProperties {
    fn default() -> Self {
        Self {
            cargo: CargoType::INVALID_CARGO,
            capacity: 0,
            usage: 0,
            planned: 0,
            time: 0,
            shared: false,
        }
    }
}

impl LinkProperties {
    /// `LinkProperties::Usage`: return the usage of the link to display.
    const fn usage_to_display(&self) -> u32 {
        if self.usage > self.planned {
            self.usage
        } else {
            self.planned
        }
    }
}

/// `LinkGraphOverlay`: handles drawing of links into some window.
/// The window must either be a smallmap or have a valid viewport.
#[derive(Debug)]
struct LinkGraphOverlay {
    /// ID of Widget in Window to be drawn to.
    widget_id: WidgetID,
    /// Bitmask of cargos to be displayed.
    cargo_mask: CargoTypes,
    /// Bitmask of companies to be displayed.
    company_mask: CompanyMask,
    /// Cache for links to reduce recalculation.
    cached_links: BTreeMap<StationID, BTreeMap<StationID, LinkProperties>>,
    /// Cache for stations to be drawn.
    cached_stations: Vec<(StationID, u32)>,
    /// Width of link lines.
    scale: u32,
    /// Set if overlay should be rebuilt.
    dirty: bool,
}

/// Shared handle to a [`LinkGraphOverlay`] (replaces `std::shared_ptr<LinkGraphOverlay>`).
#[derive(Clone, Debug)]
pub struct SharedLinkGraphOverlay(Rc<WindowCell<LinkGraphOverlay>>);

impl SharedLinkGraphOverlay {
    /// Create a link graph overlay.
    #[must_use]
    pub fn new(
        widget_id: WidgetID,
        cargo_mask: CargoTypes,
        company_mask: CompanyMask,
        scale: u32,
    ) -> Self {
        Self(Rc::new(WindowCell::new(LinkGraphOverlay {
            widget_id,
            cargo_mask,
            company_mask,
            cached_links: BTreeMap::new(),
            cached_stations: Vec::new(),
            scale,
            dirty: true,
        })))
    }

    /// `LinkGraphOverlay::Draw`: draw the linkgraph overlay or some part of it, in the area given.
    pub(crate) fn draw(&self, w: WindowRef, dpi: *const DrawPixelInfo) {
        self.0.with_mut(|overlay| {
            if overlay.dirty {
                overlay.rebuild_cache(w);
                overlay.dirty = false;
            }
            overlay.draw_links(w, dpi);
            overlay.draw_station_dots(w, dpi);
        });
    }

    /// `LinkGraphOverlay::SetCargoMask`: set a new cargo mask and rebuild the cache.
    ///
    /// # Panics
    /// Panics if `w` does not contain the overlay's `widget_id`.
    pub fn set_cargo_mask(&self, w: WindowRef, cargo_mask: CargoTypes) {
        let widget_id = self.0.with_mut(|overlay| {
            overlay.cargo_mask = cargo_mask;
            overlay.rebuild_cache(w);
            overlay.widget_id
        });
        w.widget(widget_id)
            .expect("overlay widget exists")
            .set_dirty(w);
    }

    /// `LinkGraphOverlay::SetCompanyMask`: set a new company mask and rebuild the cache.
    ///
    /// # Panics
    /// Panics if `w` does not contain the overlay's `widget_id`.
    pub fn set_company_mask(&self, w: WindowRef, company_mask: CompanyMask) {
        let widget_id = self.0.with_mut(|overlay| {
            overlay.company_mask = company_mask;
            overlay.rebuild_cache(w);
            overlay.widget_id
        });
        w.widget(widget_id)
            .expect("overlay widget exists")
            .set_dirty(w);
    }

    /// `LinkGraphOverlay::ShowTooltip`: show tooltip for the link at `pt` if any.
    #[must_use]
    pub fn show_tooltip(&self, w: WindowRef, pt: Point, close_cond: TooltipCloseCondition) -> bool {
        let tooltip = self.0.with(|overlay| overlay.find_tooltip(w, pt));
        if let Some(text) = tooltip {
            gui_show_tooltips(Some(w), &text, close_cond);
            true
        } else {
            gui_show_tooltips(Some(w), &EncodedString::default(), close_cond);
            false
        }
    }

    /// `LinkGraphOverlay::SetDirty`: mark the linkgraph dirty to be rebuilt next time `draw` is
    /// called.
    pub fn set_dirty(&self) {
        self.0.with_mut(|overlay| overlay.dirty = true);
    }

    /// `LinkGraphOverlay::GetCargoMask`: get a bitmask of the currently shown cargoes.
    #[must_use]
    pub fn cargo_mask(&self) -> CargoTypes {
        self.0.with(|overlay| overlay.cargo_mask)
    }

    /// `LinkGraphOverlay::GetCompanyMask`: get a bitmask of the currently shown companies.
    #[must_use]
    pub fn company_mask(&self) -> CompanyMask {
        self.0.with(|overlay| overlay.company_mask)
    }
}

/// `LinkGraphOverlay::IsPointVisible`: determine if a certain point is inside the given DPI, with
/// some lee way.
fn is_point_visible(pt: Point, dpi: *const DrawPixelInfo, padding: i32) -> bool {
    let dpi_left = DrawPixelInfo::left(dpi);
    let dpi_top = DrawPixelInfo::top(dpi);
    let dpi_width = DrawPixelInfo::width(dpi);
    let dpi_height = DrawPixelInfo::height(dpi);
    pt.x > dpi_left.wrapping_sub(padding)
        && pt.y > dpi_top.wrapping_sub(padding)
        && pt.x < dpi_left.wrapping_add(dpi_width).wrapping_add(padding)
        && pt.y < dpi_top.wrapping_add(dpi_height).wrapping_add(padding)
}

/// `LinkGraphOverlay::IsLinkVisible`: determine if a certain link crosses through the area given
/// by the dpi with some lee way. This may return false positives.
#[expect(
    clippy::cast_possible_truncation,
    reason = "original Cohen-Sutherland clips cast int64_t quotients to int"
)]
fn is_link_visible(pta: Point, ptb: Point, dpi: *const DrawPixelInfo, padding: i32) -> bool {
    // This method is an implementation of the Cohen-Sutherland line-clipping algorithm.
    // See: https://en.wikipedia.org/wiki/Cohen%E2%80%93Sutherland_algorithm
    const INSIDE: u8 = 0; // 0000
    const LEFT: u8 = 1; // 0001
    const RIGHT: u8 = 2; // 0010
    const BOTTOM: u8 = 4; // 0100
    const TOP: u8 = 8; // 1000

    let dpi_left = DrawPixelInfo::left(dpi);
    let dpi_top = DrawPixelInfo::top(dpi);
    let dpi_width = DrawPixelInfo::width(dpi);
    let dpi_height = DrawPixelInfo::height(dpi);
    let left = dpi_left.wrapping_sub(padding);
    let right = dpi_left.wrapping_add(dpi_width).wrapping_add(padding);
    let top = dpi_top.wrapping_sub(padding);
    let bottom = dpi_top.wrapping_add(dpi_height).wrapping_add(padding);

    let mut x0 = pta.x;
    let mut y0 = pta.y;
    let x1 = ptb.x;
    let y1 = ptb.y;

    let out_code = |x: i32, y: i32| -> u8 {
        let mut out = INSIDE;
        if x < left {
            out |= LEFT;
        } else if x > right {
            out |= RIGHT;
        }
        if y < top {
            out |= TOP;
        } else if y > bottom {
            out |= BOTTOM;
        }
        out
    };

    let mut c0 = out_code(x0, y0);
    let c1 = out_code(x1, y1);

    loop {
        if c0 == 0 || c1 == 0 {
            return true;
        }
        if (c0 & c1) != 0 {
            return false;
        }

        if (c0 & TOP) != 0 {
            // point 0 is above the clip window
            x0 = x0.wrapping_add(
                (i64::from(x1.wrapping_sub(x0)).wrapping_mul(i64::from(top.wrapping_sub(y0)))
                    / i64::from(y1.wrapping_sub(y0))) as i32,
            );
            y0 = top;
        } else if (c0 & BOTTOM) != 0 {
            // point 0 is below the clip window
            x0 = x0.wrapping_add(
                (i64::from(x1.wrapping_sub(x0)).wrapping_mul(i64::from(bottom.wrapping_sub(y0)))
                    / i64::from(y1.wrapping_sub(y0))) as i32,
            );
            y0 = bottom;
        } else if (c0 & RIGHT) != 0 {
            // point 0 is to the right of clip window
            y0 = y0.wrapping_add(
                (i64::from(y1.wrapping_sub(y0)).wrapping_mul(i64::from(right.wrapping_sub(x0)))
                    / i64::from(x1.wrapping_sub(x0))) as i32,
            );
            x0 = right;
        } else if (c0 & LEFT) != 0 {
            // point 0 is to the left of clip window
            y0 = y0.wrapping_add(
                (i64::from(y1.wrapping_sub(y0)).wrapping_mul(i64::from(left.wrapping_sub(x0)))
                    / i64::from(x1.wrapping_sub(x0))) as i32,
            );
            x0 = left;
        }

        c0 = out_code(x0, y0);
    }
}

/// `LinkGraphOverlay::AddStats`: add information from a given pair of link stat and flow stat to
/// the given link properties. The shown usage or plan is always the maximum of all link stats
/// involved.
fn add_stats(
    new_cargo: CargoType,
    new_cap: u32,
    new_usg: u32,
    new_plan: u32,
    time: u32,
    new_shared: bool,
    cargo: &mut LinkProperties,
) {
    // multiply the numbers by 32 in order to avoid comparing to 0 too often.
    if cargo.capacity == 0
        || cargo.usage_to_display().wrapping_mul(32) / cargo.capacity.wrapping_add(1)
            < new_usg.max(new_plan).wrapping_mul(32) / new_cap.wrapping_add(1)
    {
        cargo.cargo = new_cargo;
        cargo.capacity = new_cap;
        cargo.usage = new_usg;
        cargo.planned = new_plan;
        cargo.time = time;
    }
    if new_shared {
        cargo.shared = true;
    }
}

/// Colour index in `LINK_COLOURS[scheme]` for a link's capacity and usage.
///
/// Keeps `capacity * 2 + 1` and `capacity * 2 + 2` wrapping in `u32` (original `uint`), then
/// multiplies by `LINK_COLOURS[0].len()` and divides in `usize` (original `lengthof` returns
/// `size_t`).
const fn colour_index(capacity: u32, usage: u32) -> usize {
    let cap2_plus_1 = capacity.wrapping_mul(2).wrapping_add(1);
    let usage_or_plan = if cap2_plus_1 < usage {
        cap2_plus_1
    } else {
        usage
    };
    let denom = capacity.wrapping_mul(2).wrapping_add(2);
    (usage_or_plan as usize).wrapping_mul(LINK_COLOURS[0].len()) / (denom as usize)
}

/// `LinkGraphOverlay::DrawVertex`: draw a square symbolizing a producer of cargo.
fn draw_vertex(x: i32, y: i32, mut size: i32, colour: PixelColour, border_colour: PixelColour) {
    size = size.wrapping_sub(1);
    let w1 = size / 2;
    let w2 = size / 2 + size % 2;
    let borderwidth = scale_gui_trad(1);

    gfx_fill_rect(
        Rect {
            left: x.wrapping_sub(w1).wrapping_sub(borderwidth),
            top: y.wrapping_sub(w1).wrapping_sub(borderwidth),
            right: x.wrapping_add(w2).wrapping_add(borderwidth),
            bottom: y.wrapping_add(w2).wrapping_add(borderwidth),
        },
        Fill::Opaque(border_colour),
    );
    gfx_fill_rect(
        Rect {
            left: x.wrapping_sub(w1),
            top: y.wrapping_sub(w1),
            right: x.wrapping_add(w2),
            bottom: y.wrapping_add(w2),
        },
        Fill::Opaque(colour),
    );
}

impl LinkGraphOverlay {
    /// `LinkGraphOverlay::GetWidgetDpi`: get a DPI for the widget we will be drawing to.
    fn get_widget_dpi(&self, w: WindowRef) -> DrawPixelInfo {
        let wi = w.widget(self.widget_id).expect("overlay widget exists");
        DrawPixelInfo {
            dst_ptr: std::ptr::null_mut(),
            left: 0,
            top: 0,
            width: wi.current_x().cast_signed(),
            height: wi.current_y().cast_signed(),
            pitch: 0,
            zoom: crate::zoom_type::ZoomLevel::Min,
        }
    }

    /// `LinkGraphOverlay::GetStationMiddle`: determine the middle of a station in the current
    /// window.
    #[expect(
        unsafe_code,
        reason = "field-sized reads of a live station's bounding rectangle"
    )]
    fn get_station_middle(w: WindowRef, st: *const BaseStation) -> Point {
        if let Some(vp) = w.viewport() {
            get_viewport_station_middle(vp, st)
        } else {
            // assume this is a smallmap
            let r = base_station_base::rect(st.cast_mut());
            // SAFETY: `st` is a live station under the module's contract.
            let x = centre_bounds(read_field!(r, left), read_field!(r, right), 0);
            let y = centre_bounds(read_field!(r, top), read_field!(r, bottom), 0);
            get_small_map_station_middle(w, x, y)
        }
    }

    /// `LinkGraphOverlay::RebuildCache`: rebuild the cache and recalculate which links and
    /// stations to be shown.
    #[expect(
        unsafe_code,
        reason = "reads live station rectangles and live link graph nodes/edges"
    )]
    fn rebuild_cache(&mut self, w: WindowRef) {
        self.cached_links.clear();
        self.cached_stations.clear();
        if self.company_mask.none() {
            return;
        }

        let dpi = self.get_widget_dpi(w);
        let shared = shared();
        let graphs = crate::station_cmd::link_graph_services();

        for sta in Station::iterate(shared) {
            // SAFETY: `sta` is a live station from `Station::iterate`.
            if unsafe { crate::station::rect_is_empty(sta) } {
                continue;
            }

            let pta = Self::get_station_middle(w, sta);
            let from = base_station_base::index(sta);
            let from_owner = base_station_base::owner(sta);
            let mut seen_links = BTreeMap::new();

            let mut supply = 0_u32;
            for cargo in SetCargoBitIterator::new(self.cargo_mask) {
                if !cargo_spec_get(cargo).is_valid() {
                    continue;
                }
                let from_ge = base_station_base::goods(sta, cargo);
                let lg_id = GoodsEntry::link_graph(from_ge);
                let lg_ptr = graphs.get(lg_id);
                if lg_ptr.is_null() {
                    continue;
                }
                let from_node_id = usize::from(GoodsEntry::node(from_ge).base());
                let (node_supply, edge_count) = {
                    // SAFETY: Non-null live graph under the game-state mutex; borrow ends before
                    // any station or service call.
                    let lg = unsafe { &*lg_ptr };
                    let from_node = &lg.nodes[from_node_id];
                    (lg.monthly(from_node.supply), from_node.edges.len())
                };
                supply = supply.wrapping_add(node_supply);
                for edge_idx in 0..edge_count {
                    let to = {
                        // SAFETY: Non-null live graph under the game-state mutex; no station call
                        // runs inside this borrow, and `rebuild_cache` does not mutate link graphs.
                        let lg = unsafe { &*lg_ptr };
                        let dest_node = lg.nodes[from_node_id].edges[edge_idx].dest_node;
                        lg.nodes[usize::from(dest_node.base())].station
                    };
                    native_assert!(from != to);
                    if !Station::is_valid_id(shared, to) || seen_links.contains_key(&to) {
                        continue;
                    }
                    let stb = Station::get(shared, to);
                    native_assert!(sta != stb);

                    // Show links between stations of selected companies or "neutral" ones like
                    // oilrigs.
                    let to_owner = base_station_base::owner(stb);
                    if to_owner != CompanyID::OWNER_NONE
                        && from_owner != CompanyID::OWNER_NONE
                        && !self.company_mask.test(to_owner)
                    {
                        continue;
                    }
                    // SAFETY: `stb` is a live station from `Station::get`.
                    if unsafe { crate::station::rect_is_empty(stb) } {
                        continue;
                    }

                    if !is_link_visible(pta, Self::get_station_middle(w, stb), &raw const dpi, 0) {
                        continue;
                    }

                    // Make sure the destination entry is created and marked as seen even if
                    // `add_links` skips every cargo.
                    let props = seen_links.entry(to).or_default();
                    Self::add_links(
                        self.cargo_mask,
                        graphs,
                        sta,
                        from_owner,
                        stb,
                        to_owner,
                        props,
                    );
                }
            }
            self.cached_links.insert(from, seen_links);
            if is_point_visible(pta, &raw const dpi, 0) {
                self.cached_stations.push((from, supply));
            }
        }
    }

    /// `LinkGraphOverlay::AddLinks`: add all "interesting" links between the given stations to the
    /// cache.
    #[expect(
        unsafe_code,
        reason = "reads live link graph edges and live goods entry flow maps"
    )]
    fn add_links(
        cargo_mask: CargoTypes,
        graphs: &crate::linkgraph::live::Services,
        from: *mut BaseStation,
        from_owner: CompanyID,
        to: *mut BaseStation,
        to_owner: CompanyID,
        props: &mut LinkProperties,
    ) {
        let to_id = base_station_base::index(to);
        let is_shared = from_owner == CompanyID::OWNER_NONE || to_owner == CompanyID::OWNER_NONE;
        for cargo in SetCargoBitIterator::new(cargo_mask) {
            if !cargo_spec_get(cargo).is_valid() {
                continue;
            }
            let from_ge = base_station_base::goods(from, cargo);
            let to_ge = base_station_base::goods(to, cargo);
            let lg_id = GoodsEntry::link_graph(from_ge);
            if lg_id != GoodsEntry::link_graph(to_ge) {
                continue;
            }
            let lg_ptr = graphs.get(lg_id);
            if lg_ptr.is_null() {
                continue;
            }
            let from_node = usize::from(GoodsEntry::node(from_ge).base());
            let to_node = GoodsEntry::node(to_ge);
            let edge_stats = {
                // SAFETY: Non-null live graph under the game-state mutex; borrow ends before
                // reading station goods flows.
                let lg = unsafe { &*lg_ptr };
                lg.nodes[from_node].edge(to_node).map(|edge| {
                    (
                        lg.monthly(edge.capacity),
                        lg.monthly(edge.usage),
                        edge.travel_time() / DAY_TICKS.cast_unsigned(),
                    )
                })
            };
            if let Some((capacity, usage, time)) = edge_stats {
                let flows_ptr = GoodsEntry::flows(from_ge);
                let planned = if flows_ptr.is_null() {
                    0
                } else {
                    // SAFETY: Non-null flow map owned by the live goods entry; read-only.
                    unsafe { &*flows_ptr }.get_flow_via(to_id)
                };
                add_stats(cargo, capacity, usage, planned, time, is_shared, props);
            }
        }
    }

    /// `LinkGraphOverlay::DrawLinks`: draw the cached links or part of them into the given area.
    fn draw_links(&self, w: WindowRef, dpi: *const DrawPixelInfo) {
        let width = scale_gui_trad(self.scale.cast_signed());
        let shared = shared();
        for (&from, links) in &self.cached_links {
            if !Station::is_valid_id(shared, from) {
                continue;
            }
            let pta = Self::get_station_middle(w, Station::get(shared, from));
            for (&to, props) in links {
                if !Station::is_valid_id(shared, to) {
                    continue;
                }
                let ptb = Self::get_station_middle(w, Station::get(shared, to));
                if !is_link_visible(pta, ptb, dpi, width.wrapping_add(2)) {
                    continue;
                }
                self.draw_content(pta, ptb, props);
            }
        }
    }

    /// `LinkGraphOverlay::DrawContent`: draw one specific link.
    fn draw_content(&self, pta: Point, ptb: Point, cargo: &LinkProperties) {
        let scheme = usize::from(settings_client().gui.linkgraph_colours.get());
        let colour = LINK_COLOURS[scheme][colour_index(cargo.capacity, cargo.usage_to_display())];
        let width = scale_gui_trad(self.scale.cast_signed());
        let dash = if cargo.shared {
            width.wrapping_mul(4)
        } else {
            0
        };

        // Move line a bit 90° against its dominant direction to prevent it from
        // being hidden below the grey line.
        let side: i32 = if settings_game().vehicle.road_side.get() != 0 {
            1
        } else {
            -1
        };
        if pta.x.wrapping_sub(ptb.x).wrapping_abs() < pta.y.wrapping_sub(ptb.y).wrapping_abs() {
            let sign: i32 = if pta.y > ptb.y { 1 } else { -1 };
            let offset_x = sign.wrapping_mul(side).wrapping_mul(width);
            gfx_draw_line(
                pta.x.wrapping_add(offset_x),
                pta.y,
                ptb.x.wrapping_add(offset_x),
                ptb.y,
                colour,
                width,
                dash,
            );
        } else {
            let sign: i32 = if pta.x < ptb.x { 1 } else { -1 };
            let offset_y = sign.wrapping_mul(side).wrapping_mul(width);
            gfx_draw_line(
                pta.x,
                pta.y.wrapping_add(offset_y),
                ptb.x,
                ptb.y.wrapping_add(offset_y),
                colour,
                width,
                dash,
            );
        }

        gfx_draw_line(
            pta.x,
            pta.y,
            ptb.x,
            ptb.y,
            get_colour_gradient(Colours::COLOUR_GREY, ColourShade::SHADE_DARKEST),
            width,
            0,
        );
    }

    /// `LinkGraphOverlay::DrawStationDots`: draw dots for stations into the smallmap or viewport.
    /// The dots' sizes are determined by the amount of cargo produced there (station supply), and
    /// their colours by the owning company's colour (or grey for neutral stations).
    fn draw_station_dots(&self, w: WindowRef, dpi: *const DrawPixelInfo) {
        let width = scale_gui_trad(self.scale.cast_signed());
        let shared = shared();
        for &(station_id, supply) in &self.cached_stations {
            let st = Station::get_if_valid(shared, station_id);
            if st.is_null() {
                continue;
            }
            let pt = Self::get_station_middle(w, st);
            if !is_point_visible(pt, dpi, width.wrapping_mul(3)) {
                continue;
            }

            let w2 = width.wrapping_mul(2).cast_unsigned();
            let r = w2.wrapping_add(w2.wrapping_mul(supply.min(200)) / 200);
            let owner = base_station_base::owner(st);
            let company_colour = if owner == CompanyID::OWNER_NONE {
                Colours::COLOUR_GREY
            } else {
                CompanyRef::get(shared, owner).colour()
            };

            draw_vertex(
                pt.x,
                pt.y,
                r.cast_signed(),
                get_colour_gradient(company_colour, ColourShade::SHADE_LIGHT),
                get_colour_gradient(Colours::COLOUR_GREY, ColourShade::SHADE_DARKEST),
            );
        }
    }

    /// Find and format the tooltip for the link at `pt`, returning `None` if no link matches.
    #[expect(
        clippy::cast_precision_loss,
        reason = "original converts int64_t cross-product and squared length to double"
    )]
    #[expect(
        clippy::cast_possible_truncation,
        reason = "original narrows double distance to float before comparing with 4"
    )]
    fn find_tooltip(&self, w: WindowRef, pt: Point) -> Option<EncodedString> {
        let shared = shared();
        for (&from_id, links) in self.cached_links.iter().rev() {
            if !Station::is_valid_id(shared, from_id) {
                continue;
            }
            let pta = Self::get_station_middle(w, Station::get(shared, from_id));
            for (&to_id, link) in links.iter().rev() {
                if !Station::is_valid_id(shared, to_id) {
                    continue;
                }
                if from_id == to_id {
                    continue;
                }

                // Check the distance from the cursor to the line defined by the two stations.
                let ptb = Self::get_station_middle(w, Station::get(shared, to_id));
                let dx = i64::from(ptb.x.wrapping_sub(pta.x));
                let dy = i64::from(ptb.y.wrapping_sub(pta.y));
                let num = dx
                    .wrapping_mul(i64::from(pta.y.wrapping_sub(pt.y)))
                    .wrapping_sub(i64::from(pta.x.wrapping_sub(pt.x)).wrapping_mul(dy));
                let denom = dx.wrapping_mul(dx).wrapping_add(dy.wrapping_mul(dy));
                let dist = ((num.wrapping_abs() as f64) / (denom as f64).sqrt()) as f32;

                let usage = link.usage_to_display();
                if dist <= 4.0
                    && usage > 0
                    && pt.x.wrapping_add(2) >= pta.x.min(ptb.x)
                    && pt.x.wrapping_sub(2) <= pta.x.max(ptb.x)
                    && pt.y.wrapping_add(2) >= pta.y.min(ptb.y)
                    && pt.y.wrapping_sub(2) <= pta.y.max(ptb.y)
                {
                    let mut tooltip_extension = TOOLTIP_EXTENSION.take();
                    tooltip_extension.clear();
                    // Fill buf with more information if this is a bidirectional link.
                    let mut back_time = 0_u32;
                    if let Some(back) = self.cached_links.get(&to_id).and_then(|m| m.get(&from_id))
                    {
                        back_time = back.time;
                        let back_usage = back.usage_to_display();
                        if back_usage > 0 {
                            tooltip_extension = get_string(
                                STR_LINKGRAPH_STATS_TOOLTIP_RETURN_EXTENSION,
                                [
                                    StringParameterData::Integer(u64::from(back.cargo.base())),
                                    StringParameterData::Integer(u64::from(back_usage)),
                                    StringParameterData::Integer(u64::from(
                                        back_usage.wrapping_mul(100)
                                            / back.capacity.wrapping_add(1),
                                    )),
                                ],
                            );
                        }
                    }
                    // Add information about the travel time if known.
                    let time = if link.time != 0 {
                        if back_time != 0 {
                            link.time.wrapping_add(back_time) / 2
                        } else {
                            link.time
                        }
                    } else {
                        back_time
                    };
                    if time > 0 {
                        append_get_string(
                            &mut tooltip_extension,
                            STR_LINKGRAPH_STATS_TOOLTIP_TIME_EXTENSION,
                            [StringParameterData::Integer(u64::from(time))],
                        );
                    }
                    let str_id = if using_wallclock_units(false) {
                        STR_LINKGRAPH_STATS_TOOLTIP_MINUTE
                    } else {
                        STR_LINKGRAPH_STATS_TOOLTIP_MONTH
                    };
                    let encoded = get_encoded_string(
                        str_id,
                        &[
                            StringParameterData::Integer(u64::from(link.cargo.base())),
                            StringParameterData::Integer(u64::from(usage)),
                            StringParameterData::Integer(u64::from(from_id.base())),
                            StringParameterData::Integer(u64::from(to_id.base())),
                            StringParameterData::Integer(u64::from(
                                usage.wrapping_mul(100) / link.capacity.wrapping_add(1),
                            )),
                            StringParameterData::String(&tooltip_extension),
                        ],
                    );
                    TOOLTIP_EXTENSION.put(tooltip_extension);
                    return Some(encoded);
                }
            }
        }
        None
    }
}

/// Temporary C++ facade exports for `src/smallmap_gui.cpp` (retired in `#1516` PR 3).
#[expect(unsafe_code, reason = "C ABI export for temporary smallmap_gui facade")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_link_graph_overlay_new(
    widget_id: WidgetID,
    cargo_mask: u64,
    company_mask: u16,
    scale: u32,
) -> *mut SharedLinkGraphOverlay {
    Box::into_raw(Box::new(SharedLinkGraphOverlay::new(
        widget_id,
        CargoTypes::from_base(cargo_mask),
        CompanyMask::from_base(company_mask),
        scale,
    )))
}

/// Free an overlay handle allocated by [`openttd_rust_link_graph_overlay_new`].
///
/// # Safety
/// `overlay` is null or was returned by [`openttd_rust_link_graph_overlay_new`] and not yet freed.
#[expect(unsafe_code, reason = "C ABI export for temporary smallmap_gui facade")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_link_graph_overlay_delete(
    overlay: *mut SharedLinkGraphOverlay,
) {
    if !overlay.is_null() {
        // SAFETY: This function's contract.
        drop(unsafe { Box::from_raw(overlay) });
    }
}

/// `LinkGraphOverlay::Draw` for `src/smallmap_gui.cpp`.
///
/// # Safety
/// `overlay`, `w`, and `dpi` are live.
#[expect(unsafe_code, reason = "C ABI export for temporary smallmap_gui facade")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_link_graph_overlay_draw(
    overlay: *const SharedLinkGraphOverlay,
    w: *mut WindowRecord,
    dpi: *const DrawPixelInfo,
) {
    let w = WindowRef::from_ptr(w).expect("a live window");
    // SAFETY: This function's contract; overlay borrow ends on return and `dpi` is read
    // field-by-field.
    unsafe { (*overlay).draw(w, dpi) };
}

/// `LinkGraphOverlay::SetDirty` for `src/smallmap_gui.cpp`.
///
/// # Safety
/// `overlay` is live.
#[expect(unsafe_code, reason = "C ABI export for temporary smallmap_gui facade")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_link_graph_overlay_set_dirty(
    overlay: *const SharedLinkGraphOverlay,
) {
    // SAFETY: This function's contract.
    unsafe { (*overlay).set_dirty() };
}

/// `LinkGraphOverlay::SetCargoMask` for `src/smallmap_gui.cpp`.
///
/// # Safety
/// `overlay` and `w` are live.
#[expect(unsafe_code, reason = "C ABI export for temporary smallmap_gui facade")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_link_graph_overlay_set_cargo_mask(
    overlay: *const SharedLinkGraphOverlay,
    w: *mut WindowRecord,
    cargo_mask: u64,
) {
    let w = WindowRef::from_ptr(w).expect("a live window");
    // SAFETY: This function's contract.
    unsafe { (*overlay).set_cargo_mask(w, CargoTypes::from_base(cargo_mask)) };
}

/// `LinkGraphOverlay::SetCompanyMask` for `src/smallmap_gui.cpp`.
///
/// # Safety
/// `overlay` and `w` are live.
#[expect(unsafe_code, reason = "C ABI export for temporary smallmap_gui facade")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_link_graph_overlay_set_company_mask(
    overlay: *const SharedLinkGraphOverlay,
    w: *mut WindowRecord,
    company_mask: u16,
) {
    let w = WindowRef::from_ptr(w).expect("a live window");
    // SAFETY: This function's contract.
    unsafe { (*overlay).set_company_mask(w, CompanyMask::from_base(company_mask)) };
}

/// `LinkGraphOverlay::GetCompanyMask` for `src/smallmap_gui.cpp`.
///
/// # Safety
/// `overlay` is live.
#[expect(unsafe_code, reason = "C ABI export for temporary smallmap_gui facade")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_link_graph_overlay_get_company_mask(
    overlay: *const SharedLinkGraphOverlay,
) -> u16 {
    // SAFETY: This function's contract.
    unsafe { (*overlay).company_mask().base() }
}

/// `LinkGraphOverlay::LINK_COLOURS[scheme][index]` for `src/smallmap_gui.cpp`.
#[expect(unsafe_code, reason = "C ABI export for temporary smallmap_gui facade")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_link_graph_overlay_colour(scheme: u8, index: usize) -> u8 {
    LINK_COLOURS[usize::from(scheme)][index].p
}

#[cfg(test)]
mod tests {
    use super::{LinkProperties, add_stats, colour_index, is_link_visible};
    use crate::cargo_type::CargoType;
    use crate::geometry_type::Point;
    use crate::gfx_type::DrawPixelInfo;
    use crate::zoom_type::ZoomLevel;

    fn dpi(left: i32, top: i32, width: i32, height: i32) -> DrawPixelInfo {
        DrawPixelInfo {
            dst_ptr: std::ptr::null_mut(),
            left,
            top,
            width,
            height,
            pitch: 0,
            zoom: ZoomLevel::Min,
        }
    }

    #[test]
    fn add_stats_keeps_sticky_shared_and_overwrites_zero_capacity() {
        let mut props = LinkProperties::default();
        // Zero capacity always overwrites, even with zero usage.
        add_stats(CargoType::from_base(1), 0, 0, 0, 10, false, &mut props);
        assert_eq!(props.cargo, CargoType::from_base(1));
        assert_eq!(props.time, 10);
        // Zero existing capacity is overwritten by any subsequent cargo.
        add_stats(CargoType::from_base(2), 100, 80, 50, 12, false, &mut props);
        assert_eq!(props.cargo, CargoType::from_base(2));
        assert_eq!(props.capacity, 100);
        assert!(!props.shared);
        // A less saturated shared cargo loses the stats slot but still makes `shared` sticky.
        add_stats(CargoType::from_base(3), 100, 10, 5, 20, true, &mut props);
        assert_eq!(props.cargo, CargoType::from_base(2));
        assert_eq!(props.capacity, 100);
        assert!(props.shared);
        // Higher planned flow beats existing usage.
        add_stats(CargoType::from_base(4), 100, 10, 95, 7, false, &mut props);
        assert_eq!(props.cargo, CargoType::from_base(4));
        assert_eq!(props.planned, 95);
        assert!(props.shared);
        // 32-bit wrapping `* 32` before division: 200_000_000 * 32 wraps to 2_105_032_704, so
        // 2_105_032_704 / 200_000_001 == 10 < (80 * 32) / 101 == 25 and the first cargo stays
        // (widening to 64 bits before division would compute 31 > 25 and replace it).
        let mut wrap_props = LinkProperties::default();
        add_stats(
            CargoType::from_base(2),
            100,
            80,
            0,
            10,
            false,
            &mut wrap_props,
        );
        add_stats(
            CargoType::from_base(5),
            200_000_000,
            200_000_000,
            0,
            10,
            false,
            &mut wrap_props,
        );
        assert_eq!(wrap_props.cargo, CargoType::from_base(2));
        assert_eq!(wrap_props.capacity, 100);
    }

    #[test]
    fn colour_index_matches_size_t_width_and_zero_capacity() {
        // Zero capacity: usage 0 -> 0 * 12 / 2 = 0; usage >= 1 -> min(1, u) * 12 / 2 = 6.
        assert_eq!(colour_index(0, 0), 0);
        assert_eq!(colour_index(0, 1), 6);
        assert_eq!(colour_index(0, 100), 6);
        // Full capacity saturates at index 5 (`(c * 12) / (2c + 2)`).
        assert_eq!(colour_index(100, 100), 5);
        assert_eq!(colour_index(100, 201), 11);
        // 400_000_000 * 12 overflows u32 (wraps to 505_032_704 -> 0), but stays exact in 64-bit
        // usize (4_800_000_000 / 800_000_002 == 5).
        #[cfg(target_pointer_width = "64")]
        assert_eq!(colour_index(400_000_000, 400_000_000), 5);
        #[cfg(target_pointer_width = "32")]
        assert_eq!(colour_index(400_000_000, 400_000_000), 0);
    }

    #[test]
    fn is_link_visible_clips_all_four_edges_and_padding() {
        let area = dpi(100, 100, 100, 100);
        // Outside-to-outside crossing vertically (TOP -> BOTTOM) and horizontally (LEFT -> RIGHT).
        assert!(is_link_visible(
            Point { x: 150, y: 0 },
            Point { x: 150, y: 300 },
            &raw const area,
            0
        ));
        assert!(is_link_visible(
            Point { x: 150, y: 300 },
            Point { x: 150, y: 0 },
            &raw const area,
            0
        ));
        assert!(is_link_visible(
            Point { x: 0, y: 150 },
            Point { x: 300, y: 150 },
            &raw const area,
            0
        ));
        assert!(is_link_visible(
            Point { x: 300, y: 150 },
            Point { x: 0, y: 150 },
            &raw const area,
            0
        ));
        // Diagonal passing through the box vs missing just outside a corner.
        assert!(is_link_visible(
            Point { x: 50, y: 150 },
            Point { x: 150, y: 50 },
            &raw const area,
            0
        ));
        assert!(!is_link_visible(
            Point { x: 0, y: 140 },
            Point { x: 140, y: 0 },
            &raw const area,
            0
        ));
        // Padding brings a near-miss segment inside.
        assert!(is_link_visible(
            Point { x: 0, y: 140 },
            Point { x: 140, y: 0 },
            &raw const area,
            40
        ));
        // Long link across a 4,096-tile map crossing a 640x480 viewport: intermediate products
        // exceed 32 bits, so narrowing to i32 before widening would falsely return false.
        let wide = dpi(0, 0, 640, 480);
        assert!(is_link_visible(
            Point {
                x: 62_720,
                y: -30_960,
            },
            Point {
                x: -62_080,
                y: 31_440,
            },
            &raw const wide,
            0
        ));
    }
}
