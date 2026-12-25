/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `table/railtypes.h`: all the railtype-specific information is stored here.

use crate::engine_type::VehicleAccelerationModel;
use crate::gfx_type::SpriteID;
use crate::industrytype::NativeVec;
use crate::palette_func::PC_GREY;
use crate::rail::{
    RTSG_END, RailTypeBaseSprites, RailTypeCursors, RailTypeFlag, RailTypeFlags,
    RailTypeGuiSprites, RailTypeInfo, RailTypeStrings, SIGTYPE_END,
};
use crate::rail_type::{RailType, RailTypeLabel, RailTypes};
use crate::sprites::{
    SPR_BRIDGE_DECKS_MGLV, SPR_BRIDGE_DECKS_MONO, SPR_BRIDGE_DECKS_RAIL, SPR_BUILD_EW_ELRAIL,
    SPR_BUILD_NS_ELRAIL, SPR_BUILD_TUNNEL_ELRAIL, SPR_BUILD_X_ELRAIL, SPR_BUILD_Y_ELRAIL,
    SPR_CROSSING_OFF_X_MAGLEV, SPR_CROSSING_OFF_X_MONO, SPR_CROSSING_OFF_X_RAIL,
    SPR_CURSOR_AUTOELRAIL, SPR_CURSOR_AUTOMAGLEV, SPR_CURSOR_AUTOMONO, SPR_CURSOR_AUTORAIL,
    SPR_CURSOR_CONVERT_ELRAIL, SPR_CURSOR_CONVERT_MAGLEV, SPR_CURSOR_CONVERT_MONO,
    SPR_CURSOR_CONVERT_RAIL, SPR_CURSOR_ELRAIL_DEPOT, SPR_CURSOR_EW_ELRAIL, SPR_CURSOR_EW_MAGLEV,
    SPR_CURSOR_EW_MONO, SPR_CURSOR_EW_TRACK, SPR_CURSOR_MAGLEV_DEPOT, SPR_CURSOR_MONO_DEPOT,
    SPR_CURSOR_NS_ELRAIL, SPR_CURSOR_NS_MAGLEV, SPR_CURSOR_NS_MONO, SPR_CURSOR_NS_TRACK,
    SPR_CURSOR_NWSE_ELRAIL, SPR_CURSOR_NWSE_MAGLEV, SPR_CURSOR_NWSE_MONO, SPR_CURSOR_NWSE_TRACK,
    SPR_CURSOR_RAIL_DEPOT, SPR_CURSOR_SWNE_ELRAIL, SPR_CURSOR_SWNE_MAGLEV, SPR_CURSOR_SWNE_MONO,
    SPR_CURSOR_SWNE_TRACK, SPR_CURSOR_TUNNEL_ELRAIL, SPR_CURSOR_TUNNEL_MAGLEV,
    SPR_CURSOR_TUNNEL_MONO, SPR_CURSOR_TUNNEL_RAIL, SPR_IMG_AUTOELRAIL, SPR_IMG_AUTOMAGLEV,
    SPR_IMG_AUTOMONO, SPR_IMG_AUTORAIL, SPR_IMG_CONVERT_ELRAIL, SPR_IMG_CONVERT_MAGLEV,
    SPR_IMG_CONVERT_MONO, SPR_IMG_CONVERT_RAIL, SPR_IMG_DEPOT_ELRAIL, SPR_IMG_DEPOT_MAGLEV,
    SPR_IMG_DEPOT_MONO, SPR_IMG_DEPOT_RAIL, SPR_IMG_TUNNEL_MAGLEV, SPR_IMG_TUNNEL_MONO,
    SPR_IMG_TUNNEL_RAIL, SPR_MGLV_SINGLE_EAST, SPR_MGLV_SINGLE_NORTH, SPR_MGLV_SINGLE_SOUTH,
    SPR_MGLV_SINGLE_WEST, SPR_MGLV_SINGLE_X, SPR_MGLV_SINGLE_Y, SPR_MGLV_SNOW_OFFSET,
    SPR_MGLV_TRACK_BASE, SPR_MGLV_TRACK_N_S, SPR_MGLV_TRACK_Y, SPR_MONO_SINGLE_EAST,
    SPR_MONO_SINGLE_NORTH, SPR_MONO_SINGLE_SOUTH, SPR_MONO_SINGLE_WEST, SPR_MONO_SINGLE_X,
    SPR_MONO_SINGLE_Y, SPR_MONO_SNOW_OFFSET, SPR_MONO_TRACK_BASE, SPR_MONO_TRACK_N_S,
    SPR_MONO_TRACK_Y, SPR_RAIL_SINGLE_EAST, SPR_RAIL_SINGLE_NORTH, SPR_RAIL_SINGLE_SOUTH,
    SPR_RAIL_SINGLE_WEST, SPR_RAIL_SINGLE_X, SPR_RAIL_SINGLE_Y, SPR_RAIL_SNOW_OFFSET,
    SPR_RAIL_TRACK_BASE, SPR_RAIL_TRACK_N_S, SPR_RAIL_TRACK_Y, SPR_TRACKS_FOR_SLOPES_MAGLEV_BASE,
    SPR_TRACKS_FOR_SLOPES_MONO_BASE, SPR_TRACKS_FOR_SLOPES_RAIL_BASE, SPR_TUNNEL_ENTRY_REAR_MAGLEV,
    SPR_TUNNEL_ENTRY_REAR_MONO, SPR_TUNNEL_ENTRY_REAR_RAIL,
};
use crate::table::strings::{
    STR_BUY_VEHICLE_TRAIN_ELRAIL_CAPTION, STR_BUY_VEHICLE_TRAIN_MAGLEV_CAPTION,
    STR_BUY_VEHICLE_TRAIN_MONORAIL_CAPTION, STR_BUY_VEHICLE_TRAIN_RAIL_CAPTION,
    STR_ENGINE_PREVIEW_ELRAIL_LOCOMOTIVE, STR_ENGINE_PREVIEW_MAGLEV_LOCOMOTIVE,
    STR_ENGINE_PREVIEW_MONORAIL_LOCOMOTIVE, STR_ENGINE_PREVIEW_RAILROAD_LOCOMOTIVE,
    STR_RAIL_MENU_ELRAIL_CONSTRUCTION, STR_RAIL_MENU_MAGLEV_CONSTRUCTION,
    STR_RAIL_MENU_MONORAIL_CONSTRUCTION, STR_RAIL_MENU_RAILROAD_CONSTRUCTION, STR_RAIL_NAME_ELRAIL,
    STR_RAIL_NAME_MAGLEV, STR_RAIL_NAME_MONORAIL, STR_RAIL_NAME_RAILROAD,
    STR_RAIL_TOOLBAR_ELRAIL_CONSTRUCTION_CAPTION, STR_RAIL_TOOLBAR_MAGLEV_CONSTRUCTION_CAPTION,
    STR_RAIL_TOOLBAR_MONORAIL_CONSTRUCTION_CAPTION, STR_RAIL_TOOLBAR_RAILROAD_CONSTRUCTION_CAPTION,
    STR_REPLACE_ELRAIL_VEHICLES, STR_REPLACE_MAGLEV_VEHICLES, STR_REPLACE_MONORAIL_VEHICLES,
    STR_REPLACE_RAIL_VEHICLES,
};
use crate::timer_game_calendar::CalendarTime;

/// `_original_railtypes`: global Railtype definition.
pub(crate) const ORIGINAL_RAILTYPES: [RailTypeInfo; 4] = [
    /* Railway */
    RailTypeInfo {
        /* Main sprites */
        base_sprites: RailTypeBaseSprites {
            track_y: SPR_RAIL_TRACK_Y,
            track_ns: SPR_RAIL_TRACK_N_S,
            ground: SPR_RAIL_TRACK_BASE,
            single_x: SPR_RAIL_SINGLE_X,
            single_y: SPR_RAIL_SINGLE_Y,
            single_n: SPR_RAIL_SINGLE_NORTH,
            single_s: SPR_RAIL_SINGLE_SOUTH,
            single_e: SPR_RAIL_SINGLE_EAST,
            single_w: SPR_RAIL_SINGLE_WEST,
            single_sloped: SPR_TRACKS_FOR_SLOPES_RAIL_BASE,
            crossing: SPR_CROSSING_OFF_X_RAIL,
            tunnel: SPR_TUNNEL_ENTRY_REAR_RAIL,
            bridge_deck: SPR_BRIDGE_DECKS_RAIL,
        },
        /* GUI sprites */
        gui_sprites: RailTypeGuiSprites {
            build_ns_rail: 0x4E3,
            build_x_rail: 0x4E4,
            build_ew_rail: 0x4E5,
            build_y_rail: 0x4E6,
            auto_rail: SPR_IMG_AUTORAIL,
            build_depot: SPR_IMG_DEPOT_RAIL,
            build_tunnel: SPR_IMG_TUNNEL_RAIL,
            convert_rail: SPR_IMG_CONVERT_RAIL,
            signals: [[[0; 2]; 2]; SIGTYPE_END],
        },
        cursor: RailTypeCursors {
            rail_ns: SPR_CURSOR_NS_TRACK,
            rail_swne: SPR_CURSOR_SWNE_TRACK,
            rail_ew: SPR_CURSOR_EW_TRACK,
            rail_nwse: SPR_CURSOR_NWSE_TRACK,
            autorail: SPR_CURSOR_AUTORAIL,
            depot: SPR_CURSOR_RAIL_DEPOT,
            tunnel: SPR_CURSOR_TUNNEL_RAIL,
            convert: SPR_CURSOR_CONVERT_RAIL,
        },
        /* strings */
        strings: RailTypeStrings {
            name: STR_RAIL_NAME_RAILROAD,
            toolbar_caption: STR_RAIL_TOOLBAR_RAILROAD_CONSTRUCTION_CAPTION,
            menu_text: STR_RAIL_MENU_RAILROAD_CONSTRUCTION,
            build_caption: STR_BUY_VEHICLE_TRAIN_RAIL_CAPTION,
            replace_text: STR_REPLACE_RAIL_VEHICLES,
            new_loco: STR_ENGINE_PREVIEW_RAILROAD_LOCOMOTIVE,
        },
        /* Offset of snow tiles */
        snow_offset: SPR_RAIL_SNOW_OFFSET as SpriteID,
        /* Powered railtypes */
        powered_railtypes: RailTypes::from_element(RailType::RAILTYPE_RAIL)
            .set(RailType::RAILTYPE_ELECTRIC, true),
        /* Compatible railtypes */
        compatible_railtypes: RailTypes::from_element(RailType::RAILTYPE_RAIL)
            .set(RailType::RAILTYPE_ELECTRIC, true),
        /* bridge offset */
        bridge_offset: 0,
        /* fallback_railtype */
        fallback_railtype: 0,
        /* curve speed advantage (multiplier) */
        curve_speed: 0,
        /* flags */
        flags: RailTypeFlags::EMPTY,
        /* cost multiplier */
        cost_multiplier: 8,
        /* maintenance cost multiplier */
        maintenance_multiplier: 8,
        /* acceleration type */
        acceleration_type: VehicleAccelerationModel::Normal,
        /* max speed */
        max_speed: 0,
        /* rail type label */
        label: RailTypeLabel::RAILTYPE_LABEL_RAIL,
        /* alternate labels */
        alternate_labels: NativeVec::new(),
        /* map colour */
        map_colour: PC_GREY,
        /* introduction date */
        introduction_date: CalendarTime::INVALID_DATE,
        /* railtypes required for this to be introduced */
        introduction_required_railtypes: RailTypes::EMPTY,
        /* introduction rail types */
        introduces_railtypes: RailTypes::from_element(RailType::RAILTYPE_RAIL),
        /* sort order */
        sorting_order: 7,
        grffile: [std::ptr::null(); RTSG_END],
        group: [std::ptr::null(); RTSG_END],
        badges: NativeVec::new(),
    },
    /* Electrified railway */
    RailTypeInfo {
        /* Main sprites */
        base_sprites: RailTypeBaseSprites {
            track_y: SPR_RAIL_TRACK_Y,
            track_ns: SPR_RAIL_TRACK_N_S,
            ground: SPR_RAIL_TRACK_BASE,
            single_x: SPR_RAIL_SINGLE_X,
            single_y: SPR_RAIL_SINGLE_Y,
            single_n: SPR_RAIL_SINGLE_NORTH,
            single_s: SPR_RAIL_SINGLE_SOUTH,
            single_e: SPR_RAIL_SINGLE_EAST,
            single_w: SPR_RAIL_SINGLE_WEST,
            single_sloped: SPR_TRACKS_FOR_SLOPES_RAIL_BASE,
            crossing: SPR_CROSSING_OFF_X_RAIL,
            tunnel: SPR_TUNNEL_ENTRY_REAR_RAIL,
            bridge_deck: SPR_BRIDGE_DECKS_RAIL,
        },
        /* GUI sprites */
        gui_sprites: RailTypeGuiSprites {
            build_ns_rail: SPR_BUILD_NS_ELRAIL,
            build_x_rail: SPR_BUILD_X_ELRAIL,
            build_ew_rail: SPR_BUILD_EW_ELRAIL,
            build_y_rail: SPR_BUILD_Y_ELRAIL,
            auto_rail: SPR_IMG_AUTOELRAIL,
            build_depot: SPR_IMG_DEPOT_ELRAIL,
            build_tunnel: SPR_BUILD_TUNNEL_ELRAIL,
            convert_rail: SPR_IMG_CONVERT_ELRAIL,
            signals: [[[0; 2]; 2]; SIGTYPE_END],
        },
        cursor: RailTypeCursors {
            rail_ns: SPR_CURSOR_NS_ELRAIL,
            rail_swne: SPR_CURSOR_SWNE_ELRAIL,
            rail_ew: SPR_CURSOR_EW_ELRAIL,
            rail_nwse: SPR_CURSOR_NWSE_ELRAIL,
            autorail: SPR_CURSOR_AUTOELRAIL,
            depot: SPR_CURSOR_ELRAIL_DEPOT,
            tunnel: SPR_CURSOR_TUNNEL_ELRAIL,
            convert: SPR_CURSOR_CONVERT_ELRAIL,
        },
        /* strings */
        strings: RailTypeStrings {
            name: STR_RAIL_NAME_ELRAIL,
            toolbar_caption: STR_RAIL_TOOLBAR_ELRAIL_CONSTRUCTION_CAPTION,
            menu_text: STR_RAIL_MENU_ELRAIL_CONSTRUCTION,
            build_caption: STR_BUY_VEHICLE_TRAIN_ELRAIL_CAPTION,
            replace_text: STR_REPLACE_ELRAIL_VEHICLES,
            new_loco: STR_ENGINE_PREVIEW_ELRAIL_LOCOMOTIVE,
        },
        /* Offset of snow tiles */
        snow_offset: SPR_RAIL_SNOW_OFFSET as SpriteID,
        /* Powered railtypes */
        powered_railtypes: RailTypes::from_element(RailType::RAILTYPE_ELECTRIC),
        /* Compatible railtypes */
        compatible_railtypes: RailTypes::from_element(RailType::RAILTYPE_RAIL)
            .set(RailType::RAILTYPE_ELECTRIC, true),
        /* bridge offset */
        bridge_offset: 0,
        /* fallback_railtype */
        fallback_railtype: 0,
        /* curve speed advantage (multiplier) */
        curve_speed: 0,
        /* flags */
        flags: RailTypeFlags::from_element(RailTypeFlag::Catenary),
        /* cost multiplier */
        cost_multiplier: 12,
        /* maintenance cost multiplier */
        maintenance_multiplier: 12,
        /* acceleration type */
        acceleration_type: VehicleAccelerationModel::Normal,
        /* max speed */
        max_speed: 0,
        /* rail type label */
        label: RailTypeLabel::RAILTYPE_LABEL_ELECTRIC,
        /* alternate labels */
        alternate_labels: NativeVec::new(),
        /* map colour */
        map_colour: PC_GREY,
        /* introduction date */
        introduction_date: CalendarTime::INVALID_DATE,
        /* railtypes required for this to be introduced */
        introduction_required_railtypes: RailTypes::EMPTY,
        /* introduction rail types */
        introduces_railtypes: RailTypes::from_element(RailType::RAILTYPE_ELECTRIC),
        /* sort order */
        sorting_order: 1 << 4 | 7,
        grffile: [std::ptr::null(); RTSG_END],
        group: [std::ptr::null(); RTSG_END],
        badges: NativeVec::new(),
    },
    /* Monorail */
    RailTypeInfo {
        /* Main sprites */
        base_sprites: RailTypeBaseSprites {
            track_y: SPR_MONO_TRACK_Y,
            track_ns: SPR_MONO_TRACK_N_S,
            ground: SPR_MONO_TRACK_BASE,
            single_x: SPR_MONO_SINGLE_X,
            single_y: SPR_MONO_SINGLE_Y,
            single_n: SPR_MONO_SINGLE_NORTH,
            single_s: SPR_MONO_SINGLE_SOUTH,
            single_e: SPR_MONO_SINGLE_EAST,
            single_w: SPR_MONO_SINGLE_WEST,
            single_sloped: SPR_TRACKS_FOR_SLOPES_MONO_BASE,
            crossing: SPR_CROSSING_OFF_X_MONO,
            tunnel: SPR_TUNNEL_ENTRY_REAR_MONO,
            bridge_deck: SPR_BRIDGE_DECKS_MONO,
        },
        /* GUI sprites */
        gui_sprites: RailTypeGuiSprites {
            build_ns_rail: 0x4E7,
            build_x_rail: 0x4E8,
            build_ew_rail: 0x4E9,
            build_y_rail: 0x4EA,
            auto_rail: SPR_IMG_AUTOMONO,
            build_depot: SPR_IMG_DEPOT_MONO,
            build_tunnel: SPR_IMG_TUNNEL_MONO,
            convert_rail: SPR_IMG_CONVERT_MONO,
            signals: [[[0; 2]; 2]; SIGTYPE_END],
        },
        cursor: RailTypeCursors {
            rail_ns: SPR_CURSOR_NS_MONO,
            rail_swne: SPR_CURSOR_SWNE_MONO,
            rail_ew: SPR_CURSOR_EW_MONO,
            rail_nwse: SPR_CURSOR_NWSE_MONO,
            autorail: SPR_CURSOR_AUTOMONO,
            depot: SPR_CURSOR_MONO_DEPOT,
            tunnel: SPR_CURSOR_TUNNEL_MONO,
            convert: SPR_CURSOR_CONVERT_MONO,
        },
        /* strings */
        strings: RailTypeStrings {
            name: STR_RAIL_NAME_MONORAIL,
            toolbar_caption: STR_RAIL_TOOLBAR_MONORAIL_CONSTRUCTION_CAPTION,
            menu_text: STR_RAIL_MENU_MONORAIL_CONSTRUCTION,
            build_caption: STR_BUY_VEHICLE_TRAIN_MONORAIL_CAPTION,
            replace_text: STR_REPLACE_MONORAIL_VEHICLES,
            new_loco: STR_ENGINE_PREVIEW_MONORAIL_LOCOMOTIVE,
        },
        /* Offset of snow tiles */
        snow_offset: SPR_MONO_SNOW_OFFSET as SpriteID,
        /* Powered railtypes */
        powered_railtypes: RailTypes::from_element(RailType::RAILTYPE_MONO),
        /* Compatible railtypes */
        compatible_railtypes: RailTypes::from_element(RailType::RAILTYPE_MONO),
        /* bridge offset */
        bridge_offset: 16,
        /* fallback_railtype */
        fallback_railtype: 1,
        /* curve speed advantage (multiplier) */
        curve_speed: 1,
        /* flags */
        flags: RailTypeFlags::EMPTY,
        /* cost multiplier */
        cost_multiplier: 16,
        /* maintenance cost multiplier */
        maintenance_multiplier: 16,
        /* acceleration type */
        acceleration_type: VehicleAccelerationModel::Monorail,
        /* max speed */
        max_speed: 0,
        /* rail type label */
        label: RailTypeLabel::RAILTYPE_LABEL_MONO,
        /* alternate labels */
        alternate_labels: NativeVec::new(),
        /* map colour */
        map_colour: PC_GREY,
        /* introduction date */
        introduction_date: CalendarTime::INVALID_DATE,
        /* railtypes required for this to be introduced */
        introduction_required_railtypes: RailTypes::EMPTY,
        /* introduction rail types */
        introduces_railtypes: RailTypes::from_element(RailType::RAILTYPE_MONO),
        /* sort order */
        sorting_order: 2 << 4 | 7,
        grffile: [std::ptr::null(); RTSG_END],
        group: [std::ptr::null(); RTSG_END],
        badges: NativeVec::new(),
    },
    /* Maglev */
    RailTypeInfo {
        /* Main sprites */
        base_sprites: RailTypeBaseSprites {
            track_y: SPR_MGLV_TRACK_Y,
            track_ns: SPR_MGLV_TRACK_N_S,
            ground: SPR_MGLV_TRACK_BASE,
            single_x: SPR_MGLV_SINGLE_X,
            single_y: SPR_MGLV_SINGLE_Y,
            single_n: SPR_MGLV_SINGLE_NORTH,
            single_s: SPR_MGLV_SINGLE_SOUTH,
            single_e: SPR_MGLV_SINGLE_EAST,
            single_w: SPR_MGLV_SINGLE_WEST,
            single_sloped: SPR_TRACKS_FOR_SLOPES_MAGLEV_BASE,
            crossing: SPR_CROSSING_OFF_X_MAGLEV,
            tunnel: SPR_TUNNEL_ENTRY_REAR_MAGLEV,
            bridge_deck: SPR_BRIDGE_DECKS_MGLV,
        },
        /* GUI sprites */
        gui_sprites: RailTypeGuiSprites {
            build_ns_rail: 0x4EB,
            build_x_rail: 0x4EC,
            build_ew_rail: 0x4EE,
            build_y_rail: 0x4ED,
            auto_rail: SPR_IMG_AUTOMAGLEV,
            build_depot: SPR_IMG_DEPOT_MAGLEV,
            build_tunnel: SPR_IMG_TUNNEL_MAGLEV,
            convert_rail: SPR_IMG_CONVERT_MAGLEV,
            signals: [[[0; 2]; 2]; SIGTYPE_END],
        },
        cursor: RailTypeCursors {
            rail_ns: SPR_CURSOR_NS_MAGLEV,
            rail_swne: SPR_CURSOR_SWNE_MAGLEV,
            rail_ew: SPR_CURSOR_EW_MAGLEV,
            rail_nwse: SPR_CURSOR_NWSE_MAGLEV,
            autorail: SPR_CURSOR_AUTOMAGLEV,
            depot: SPR_CURSOR_MAGLEV_DEPOT,
            tunnel: SPR_CURSOR_TUNNEL_MAGLEV,
            convert: SPR_CURSOR_CONVERT_MAGLEV,
        },
        /* strings */
        strings: RailTypeStrings {
            name: STR_RAIL_NAME_MAGLEV,
            toolbar_caption: STR_RAIL_TOOLBAR_MAGLEV_CONSTRUCTION_CAPTION,
            menu_text: STR_RAIL_MENU_MAGLEV_CONSTRUCTION,
            build_caption: STR_BUY_VEHICLE_TRAIN_MAGLEV_CAPTION,
            replace_text: STR_REPLACE_MAGLEV_VEHICLES,
            new_loco: STR_ENGINE_PREVIEW_MAGLEV_LOCOMOTIVE,
        },
        /* Offset of snow tiles */
        snow_offset: SPR_MGLV_SNOW_OFFSET as SpriteID,
        /* Powered railtypes */
        powered_railtypes: RailTypes::from_element(RailType::RAILTYPE_MAGLEV),
        /* Compatible railtypes */
        compatible_railtypes: RailTypes::from_element(RailType::RAILTYPE_MAGLEV),
        /* bridge offset */
        bridge_offset: 24,
        /* fallback_railtype */
        fallback_railtype: 2,
        /* curve speed advantage (multiplier) */
        curve_speed: 2,
        /* flags */
        flags: RailTypeFlags::EMPTY,
        /* cost multiplier */
        cost_multiplier: 24,
        /* maintenance cost multiplier */
        maintenance_multiplier: 24,
        /* acceleration type */
        acceleration_type: VehicleAccelerationModel::Maglev,
        /* max speed */
        max_speed: 0,
        /* rail type label */
        label: RailTypeLabel::RAILTYPE_LABEL_MAGLEV,
        /* alternate labels */
        alternate_labels: NativeVec::new(),
        /* map colour */
        map_colour: PC_GREY,
        /* introduction date */
        introduction_date: CalendarTime::INVALID_DATE,
        /* railtypes required for this to be introduced */
        introduction_required_railtypes: RailTypes::EMPTY,
        /* introduction rail types */
        introduces_railtypes: RailTypes::from_element(RailType::RAILTYPE_MAGLEV),
        /* sort order */
        sorting_order: 3 << 4 | 7,
        grffile: [std::ptr::null(); RTSG_END],
        group: [std::ptr::null(); RTSG_END],
        badges: NativeVec::new(),
    },
];

#[cfg(test)]
mod tests {
    use super::ORIGINAL_RAILTYPES;
    use crate::oracle;
    use crate::rail::RailTypeInfo;
    use crate::rail_type::RailTypes;
    use crate::road::RoadTypeInfo;
    use crate::road_type::RoadTypes;
    use crate::strings_type::StringID;
    use crate::table::roadtypes::ORIGINAL_ROADTYPES;

    /// The members of one type as the oracle prints them, each a decimal number.
    #[derive(Default)]
    struct Members(Vec<String>);
    impl Members {
        fn add<T: std::fmt::Display>(&mut self, members: impl IntoIterator<Item = T>) {
            self.0.extend(members.into_iter().map(|m| m.to_string()));
        }
        fn strings(&mut self, strings: impl IntoIterator<Item = StringID>) {
            self.add(strings.into_iter().map(StringID::base));
        }
        fn count_set<T>(&mut self, pointers: &[*const T]) {
            self.add([pointers.iter().filter(|p| !p.is_null()).count()]);
        }
    }

    /// Every member of `rti`, in declaration order.
    fn rail(rti: &RailTypeInfo) -> Members {
        let mut members = Members::default();
        let base = &rti.base_sprites;
        members.add([
            base.track_y,
            base.track_ns,
            base.ground,
            base.single_x,
            base.single_y,
        ]);
        members.add([base.single_n, base.single_s, base.single_e, base.single_w]);
        members.add([
            base.single_sloped,
            base.crossing,
            base.tunnel,
            base.bridge_deck,
        ]);
        let gui = &rti.gui_sprites;
        members.add([
            gui.build_ns_rail,
            gui.build_x_rail,
            gui.build_ew_rail,
            gui.build_y_rail,
        ]);
        members.add([
            gui.auto_rail,
            gui.build_depot,
            gui.build_tunnel,
            gui.convert_rail,
        ]);
        members.add(gui.signals.iter().flatten().flatten());
        let cursor = &rti.cursor;
        members.add([
            cursor.rail_ns,
            cursor.rail_swne,
            cursor.rail_ew,
            cursor.rail_nwse,
        ]);
        members.add([cursor.autorail, cursor.depot, cursor.tunnel, cursor.convert]);
        let s = &rti.strings;
        members.strings([s.name, s.toolbar_caption, s.menu_text]);
        members.strings([s.build_caption, s.replace_text, s.new_loco]);
        members.add([rti.snow_offset]);
        members.add([rti.powered_railtypes, rti.compatible_railtypes].map(RailTypes::base));
        members.add([rti.bridge_offset, rti.fallback_railtype, rti.curve_speed]);
        members.add([rti.flags.base()]);
        members.add([rti.cost_multiplier, rti.maintenance_multiplier]);
        members.add([rti.acceleration_type.to_underlying()]);
        members.add([rti.max_speed]);
        members.add([rti.label.base()]);
        members.add([rti.alternate_labels.len()]);
        members.add([rti.map_colour.p]);
        members.add([rti.introduction_date.base()]);
        members.add(
            [
                rti.introduction_required_railtypes,
                rti.introduces_railtypes,
            ]
            .map(RailTypes::base),
        );
        members.add([rti.sorting_order]);
        members.count_set(&rti.grffile);
        members.count_set(&rti.group);
        members.add([rti.badges.len()]);
        members
    }

    /// Every member of `rti`, in declaration order.
    fn road(rti: &RoadTypeInfo) -> Members {
        let mut members = Members::default();
        let gui = &rti.gui_sprites;
        members.add([gui.build_x_road, gui.build_y_road, gui.auto_road]);
        members.add([gui.build_depot, gui.build_tunnel, gui.convert_road]);
        let cursor = &rti.cursor;
        members.add([cursor.road_swne, cursor.road_nwse, cursor.autoroad]);
        members.add([cursor.depot, cursor.tunnel, cursor.convert_road]);
        let s = &rti.strings;
        members.strings([s.name, s.toolbar_caption, s.menu_text]);
        members.strings([s.build_caption, s.replace_text, s.new_engine]);
        members.strings([s.err_build_road, s.err_remove_road, s.err_depot]);
        members.strings(s.err_build_station);
        members.strings(s.err_remove_station);
        members.strings([s.err_convert_road]);
        members.strings(s.picker_title);
        members.strings(s.picker_tooltip);
        members.add([rti.powered_roadtypes.base()]);
        members.add([rti.flags.base()]);
        members.add([
            rti.cost_multiplier,
            rti.maintenance_multiplier,
            rti.max_speed,
        ]);
        members.add([rti.label.base()]);
        members.add([rti.alternate_labels.len()]);
        members.add([rti.map_colour.p]);
        members.add([rti.introduction_date.base()]);
        members.add(
            [
                rti.introduction_required_roadtypes,
                rti.introduces_roadtypes,
            ]
            .map(RoadTypes::base),
        );
        members.add([rti.sorting_order]);
        members.count_set(&rti.grffile);
        members.count_set(&rti.group);
        members.add([rti.badges.len()]);
        members
    }

    /// Every member of the default rail and road types.
    #[test]
    fn default_types_match_original() {
        let oracle = oracle::parse(include_str!("types-oracle.txt"));
        let row = |(index, members): (usize, Members)| {
            let output = format!("{index} {}", members.0.join(" "));
            (format!("type {index}"), output)
        };
        let rails = ORIGINAL_RAILTYPES
            .into_iter()
            .map(|rti| rail(&rti))
            .enumerate()
            .map(row);
        assert_eq!(oracle::check(&oracle, "rail", rails), 4);
        let roads = ORIGINAL_ROADTYPES
            .into_iter()
            .map(|rti| road(&rti))
            .enumerate()
            .map(row);
        assert_eq!(oracle::check(&oracle, "road", roads), 2);
    }
}
