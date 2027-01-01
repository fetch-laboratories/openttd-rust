/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `rail.cpp` and the `rail.h` helpers over the rail type table.
//!
//! `_railtypes` is a static of `type_registry.rs`, which C++ reads in place. [`RailTypeInfoRef`]
//! names one of its elements and reaches each member by one field-sized raw load or store, and a
//! reference to a vector member lives only inside one accessor call. An element never moves: the
//! string mappings of Action 0 hold the addresses of its `strings` until `FinaliseStringMapping`.
//! `NewGRF` loading alone changes the types, outside the game loop and command execution.
use crate::bitmath_func::SetBitIterator;
use crate::company_func::current_company;
use crate::company_type::CompanyID;
use crate::economy_type::Price;
use crate::engine_type::RailVehicleTypes;
use crate::engine_type::VehicleAccelerationModel;
use crate::flatset_type;
use crate::gfx_type::{CursorID, PixelColour, SpriteID};
use crate::industrytype::NativeVec;
use crate::map_func::World;
use crate::newgrf::GRFFile;
use crate::newgrf_badge_type::BadgeID;
use crate::newgrf_commons::TileContext;
use crate::newgrf_railtype::{get_custom_rail_sprite, get_custom_signal_sprite};
use crate::newgrf_specs::BadgeSpan;
use crate::newgrf_spritegroup::SpriteGroup;
use crate::rail_cmd::draw::SignalOffsets;
use crate::rail_type::{RailType, RailTypeLabel, RailTypes};
use crate::raw_field::{read_field, record_accessors, write_field};
use crate::services::Services as Shared;
use crate::services_assert::native_assert;
use crate::settings_type::settings_game;
use crate::signal_type::{SignalState, SignalType, SignalVariant};
use crate::strings_type::StringID;
use crate::tile_type::{TileIndex, TileType};
use crate::timer_game_calendar::CalendarDate;
use crate::timer_game_calendar::CalendarTime;
use crate::transport_type::TransportType;
use crate::type_availability::{Services, company_available, services};
use crate::type_registry::{railtypes, railtypes_hidden_mask};
use crate::vehicle_type::VehicleType;

/// `RTSG_END`, as the bound of a C array.
pub(crate) const RTSG_END: usize = RailTypeSpriteGroup::RTSG_END.to_underlying() as usize;
/// `SIGTYPE_END`, as the bound of a C array.
pub(crate) const SIGTYPE_END: usize = SignalType::SIGTYPE_END.to_underlying() as usize;

crate::abi::shared_records! {
    fn abi_record;
    /// `RailTypeInfo::base_sprites`: struct containing the main sprites. Not all sprites are
    /// listed, but only the ones used directly in the code.
    #[derive(Clone, Debug, PartialEq)]
    "OpenTTDRailTypeBaseSprites" ["rail_type_info"] => pub struct RailTypeBaseSprites {
        /// single piece of rail in Y direction, with ground
        pub track_y: SpriteID,
        /// two pieces of rail in North and South corner (East-West direction)
        pub track_ns: SpriteID,
        /// ground sprite for a 3-way switch
        pub ground: SpriteID,
        /// single piece of rail in X direction, without ground
        pub single_x: SpriteID,
        /// single piece of rail in Y direction, without ground
        pub single_y: SpriteID,
        /// single piece of rail in the northern corner
        pub single_n: SpriteID,
        /// single piece of rail in the southern corner
        pub single_s: SpriteID,
        /// single piece of rail in the eastern corner
        pub single_e: SpriteID,
        /// single piece of rail in the western corner
        pub single_w: SpriteID,
        /// single piece of rail for slopes
        pub single_sloped: SpriteID,
        /// level crossing, rail in X direction
        pub crossing: SpriteID,
        /// tunnel sprites base
        pub tunnel: SpriteID,
        /// bridge deck sprites base
        pub bridge_deck: SpriteID,
    }
    /// `RailTypeInfo::gui_sprites`: struct containing the sprites for the rail GUI. Only sprites
    /// referred to directly in the code are listed.
    #[derive(Clone, Debug, PartialEq)]
    "OpenTTDRailTypeGuiSprites" ["rail_type_info"] => pub struct RailTypeGuiSprites {
        /// button for building single rail in N-S direction
        pub build_ns_rail: SpriteID,
        /// button for building single rail in X direction
        pub build_x_rail: SpriteID,
        /// button for building single rail in E-W direction
        pub build_ew_rail: SpriteID,
        /// button for building single rail in Y direction
        pub build_y_rail: SpriteID,
        /// button for the autorail construction
        pub auto_rail: SpriteID,
        /// button for building depots
        pub build_depot: SpriteID,
        /// button for building a tunnel
        pub build_tunnel: SpriteID,
        /// button for converting rail
        pub convert_rail: SpriteID,
        /// signal GUI sprites (type, variant, state)
        pub signals: [[[SpriteID; 2]; 2]; SIGTYPE_END] => "SpriteID[SIGTYPE_END][2][2]",
    }
    /// `RailTypeInfo::cursor`: cursors associated with the rail type.
    #[derive(Clone, Copy, Debug, PartialEq)]
    "OpenTTDRailTypeCursors" ["rail_type_info"] => pub struct RailTypeCursors {
        /// Cursor for building rail in N-S direction
        pub rail_ns: CursorID,
        /// Cursor for building rail in X direction
        pub rail_swne: CursorID,
        /// Cursor for building rail in E-W direction
        pub rail_ew: CursorID,
        /// Cursor for building rail in Y direction
        pub rail_nwse: CursorID,
        /// Cursor for autorail tool
        pub autorail: CursorID,
        /// Cursor for building a depot
        pub depot: CursorID,
        /// Cursor for building a tunnel
        pub tunnel: CursorID,
        /// Cursor for converting track
        pub convert: CursorID,
    }
    /// `RailTypeInfo::strings`: strings associated with the rail type.
    #[derive(Clone, Debug, PartialEq)]
    "OpenTTDRailTypeStrings" ["rail_type_info"] => pub struct RailTypeStrings {
        /// Name of this rail type.
        pub name: StringID => "StringID",
        /// Caption in the construction toolbar GUI for this rail type.
        pub toolbar_caption: StringID => "StringID",
        /// Name of this rail type in the main toolbar dropdown.
        pub menu_text: StringID => "StringID",
        /// Caption of the build vehicle GUI for this rail type.
        pub build_caption: StringID => "StringID",
        /// Text used in the autoreplace GUI.
        pub replace_text: StringID => "StringID",
        /// Name of an engine for this type of rail in the engine preview GUI.
        pub new_loco: StringID => "StringID",
    }
    /// `RailTypeInfo`: this struct contains all the info that is needed to draw and construct
    /// tracks. C++ derives its `RailTypeInfo` from the generated declaration and adds the
    /// original's member functions, but no data.
    #[derive(Clone, Debug, PartialEq)]
    "OpenTTDRailTypeInfo" ["rail_type_info"] => pub struct RailTypeInfo {
        /// The main sprites.
        pub base_sprites: RailTypeBaseSprites,
        /// The sprites for the rail GUI.
        pub gui_sprites: RailTypeGuiSprites,
        /// Cursors associated with the rail type.
        pub cursor: RailTypeCursors,
        /// Strings associated with the rail type.
        pub strings: RailTypeStrings,
        /// sprite number difference between a piece of track on a snowy ground and the
        /// corresponding one on normal ground
        pub snow_offset: SpriteID,
        /// bitmask to the OTHER railtypes on which an engine of THIS railtype generates power
        pub powered_railtypes: RailTypes => "RailTypes",
        /// bitmask to the OTHER railtypes on which an engine of THIS railtype can physically
        /// travel
        pub compatible_railtypes: RailTypes => "RailTypes",
        /// Bridge offset
        pub bridge_offset: u8,
        /// Original railtype number to use when drawing non-newgrf railtypes, or when drawing
        /// stations.
        pub fallback_railtype: u8,
        /// Multiplier for curve maximum speed advantage
        pub curve_speed: u8,
        /// Bit mask of rail type flags
        pub flags: RailTypeFlags => "RailTypeFlags",
        /// Cost multiplier for building this rail type
        pub cost_multiplier: u16,
        /// Cost multiplier for maintenance of this rail type
        pub maintenance_multiplier: u16,
        /// Acceleration type of this rail type
        pub acceleration_type: VehicleAccelerationModel => "VehicleAccelerationModel",
        /// Maximum speed for vehicles travelling on this rail type
        pub max_speed: u16,
        /// Unique 32 bit rail type identifier
        pub label: RailTypeLabel => "RailTypeLabel",
        /// Rail type labels this type provides in addition to the main label: a `FlatSet`,
        /// ascending and unique.
        pub alternate_labels: NativeVec<RailTypeLabel> => "RustVector<RailTypeLabel>",
        /// Colour on mini-map
        pub map_colour: PixelColour => "PixelColour",
        /// Introduction date.
        /// When `INVALID_DATE` or a vehicle using this railtype gets introduced earlier,
        /// the vehicle's introduction date will be used instead for this railtype.
        /// The introduction at this date is furthermore limited by the
        /// `introduction_required_railtypes`.
        pub introduction_date: CalendarDate => "TimerGameCalendar::Date",
        /// Bitmask of railtypes that are required for this railtype to be introduced
        /// at a given `introduction_date`.
        pub introduction_required_railtypes: RailTypes => "RailTypes",
        /// Bitmask of which other railtypes are introduced when this railtype is introduced.
        pub introduces_railtypes: RailTypes => "RailTypes",
        /// The sorting order of this railtype for the toolbar dropdown.
        pub sorting_order: u8,
        /// `NewGRF` providing the Action3 for the railtype. `nullptr` if not available.
        pub grffile: [*const GRFFile; RTSG_END] => "const GRFFile *[RTSG_END]",
        /// Sprite groups for resolving sprites
        pub group: [*const SpriteGroup; RTSG_END] => "const SpriteGroup *[RTSG_END]",
        /// Badges of the rail type.
        pub badges: NativeVec<BadgeID> => "RustVector<BadgeID>",
    }
}

impl RailTypeInfo {
    /// `RailTypeInfo{}`.
    pub(crate) const DEFAULT: Self = Self {
        base_sprites: RailTypeBaseSprites {
            track_y: 0,
            track_ns: 0,
            ground: 0,
            single_x: 0,
            single_y: 0,
            single_n: 0,
            single_s: 0,
            single_e: 0,
            single_w: 0,
            single_sloped: 0,
            crossing: 0,
            tunnel: 0,
            bridge_deck: 0,
        },
        gui_sprites: RailTypeGuiSprites {
            build_ns_rail: 0,
            build_x_rail: 0,
            build_ew_rail: 0,
            build_y_rail: 0,
            auto_rail: 0,
            build_depot: 0,
            build_tunnel: 0,
            convert_rail: 0,
            signals: [[[0; 2]; 2]; SIGTYPE_END],
        },
        cursor: RailTypeCursors {
            rail_ns: 0,
            rail_swne: 0,
            rail_ew: 0,
            rail_nwse: 0,
            autorail: 0,
            depot: 0,
            tunnel: 0,
            convert: 0,
        },
        strings: RailTypeStrings {
            name: StringID::from_base(0),
            toolbar_caption: StringID::from_base(0),
            menu_text: StringID::from_base(0),
            build_caption: StringID::from_base(0),
            replace_text: StringID::from_base(0),
            new_loco: StringID::from_base(0),
        },
        snow_offset: 0,
        powered_railtypes: RailTypes::EMPTY,
        compatible_railtypes: RailTypes::EMPTY,
        bridge_offset: 0,
        fallback_railtype: 0,
        curve_speed: 0,
        flags: RailTypeFlags::EMPTY,
        cost_multiplier: 0,
        maintenance_multiplier: 0,
        acceleration_type: VehicleAccelerationModel::Normal,
        max_speed: 0,
        label: RailTypeLabel::from_base(0),
        alternate_labels: NativeVec::new(),
        map_colour: PixelColour { p: 0 },
        introduction_date: CalendarDate::from_base(0),
        introduction_required_railtypes: RailTypes::EMPTY,
        introduces_railtypes: RailTypes::EMPTY,
        sorting_order: 0,
        grffile: [std::ptr::null(); RTSG_END],
        group: [std::ptr::null(); RTSG_END],
        badges: NativeVec::new(),
    };
}

/// A `RailTypeInfo *`: an element of `_railtypes`, which lives for the process, so that a handle
/// may be kept across any call. What a member holds is read again at each call.
#[derive(Clone, Copy, Debug)]
pub struct RailTypeInfoRef(pub(crate) *mut RailTypeInfo);

/// `GetRailTypeInfo`: returns a pointer to the Railtype information for a given railtype.
#[inline]
#[must_use]
pub fn get_rail_type_info(railtype: RailType) -> RailTypeInfoRef {
    native_assert!(railtype < RailType::RAILTYPE_END);
    railtypes(railtype)
}

/// The cursors of a rail type, read in place one by one.
#[derive(Clone, Copy, Debug)]
pub struct RailTypeCursorsRef(RailTypeInfoRef);

impl RailTypeCursorsRef {
    record_accessors! {
        self => self.0.0, cursor;
        /// Cursor for building rail in N-S direction.
        @public get rail_ns: CursorID;
        /// Cursor for building rail in X direction.
        @public get rail_swne: CursorID;
        /// Cursor for building rail in E-W direction.
        @public get rail_ew: CursorID;
        /// Cursor for building rail in Y direction.
        @public get rail_nwse: CursorID;
        /// Cursor for autorail tool.
        @public get autorail: CursorID;
        /// Cursor for building a depot.
        @public get depot: CursorID;
        /// Cursor for building a tunnel.
        @public get tunnel: CursorID;
        /// Cursor for converting track.
        @public get convert: CursorID;
    }
}

impl RailTypeInfoRef {
    record_accessors! {
        self => self.0, strings;
        /// `RailTypeInfo::strings.name`: name of this rail type.
        @public get name: StringID;
        /// `RailTypeInfo::strings.menu_text`: name of this rail type in the main toolbar dropdown.
        @public get menu_text: StringID;
        /// `RailTypeInfo::strings.toolbar_caption`: caption in the construction toolbar GUI for this
        /// rail type.
        @public get toolbar_caption: StringID;
        /// `RailTypeInfo::strings.build_caption`: caption of the build vehicle GUI for this rail type.
        @public get build_caption: StringID;
        /// `RailTypeInfo::strings.replace_text`: text used in the autoreplace GUI.
        @public get replace_text: StringID;
        /// `RailTypeInfo::strings.new_loco`: name of an engine for this type of rail in the engine
        /// preview GUI.
        get new_loco: StringID;
    }
    record_accessors! {
        self => self.0, gui_sprites;
        /// `RailTypeInfo::gui_sprites.build_ns_rail`: button for building single rail in N-S
        /// direction.
        @public get build_ns_rail: SpriteID;
        /// `RailTypeInfo::gui_sprites.build_x_rail`: button for building single rail in X direction.
        @public get build_x_rail: SpriteID;
        /// `RailTypeInfo::gui_sprites.build_ew_rail`: button for building single rail in E-W
        /// direction.
        @public get build_ew_rail: SpriteID;
        /// `RailTypeInfo::gui_sprites.build_y_rail`: button for building single rail in Y direction.
        @public get build_y_rail: SpriteID;
        /// `RailTypeInfo::gui_sprites.auto_rail`: button for the autorail construction.
        @public get auto_rail: SpriteID;
        /// `RailTypeInfo::gui_sprites.build_depot`: button for building depots.
        @public get build_depot: SpriteID;
        /// `RailTypeInfo::gui_sprites.build_tunnel`: button for building a tunnel.
        @public get build_tunnel: SpriteID;
        /// `RailTypeInfo::gui_sprites.convert_rail`: button for converting rail.
        @public get convert_rail: SpriteID;
    }

    /// `RailTypeInfo::cursor`: the cursors associated with the rail type.
    #[must_use]
    pub const fn cursor(self) -> RailTypeCursorsRef {
        RailTypeCursorsRef(self)
    }

    /// `RailTypeInfo::gui_sprites.signals[type][variant][state]`: signal GUI sprite.
    #[expect(unsafe_code, reason = "one load from the live record")]
    #[must_use]
    pub fn signal_sprite(
        self,
        r#type: SignalType,
        variant: SignalVariant,
        state: bool,
    ) -> SpriteID {
        let r#type = usize::from(r#type.to_underlying());
        let variant = usize::from(variant.to_underlying());
        // SAFETY: The type's contract; the indices are checked, and no reference outlives the load.
        unsafe {
            (&raw const (*self.0).gui_sprites.signals[r#type][variant][usize::from(state)]).read()
        }
    }
    record_accessors! {
        self => self.0;
        /// `RailTypeInfo::powered_railtypes`: bitmask to the OTHER railtypes on which an engine of
        /// THIS railtype generates power.
        both powered_railtypes, set_powered_railtypes: RailTypes;
        /// `RailTypeInfo::compatible_railtypes`: bitmask to the OTHER railtypes on which an engine
        /// of THIS railtype can physically travel.
        both compatible_railtypes, set_compatible_railtypes: RailTypes;
        /// `RailTypeInfo::snow_offset`: sprite number difference between a piece of track on a
        /// snowy ground and the corresponding one on normal ground.
        get snow_offset: SpriteID;
        /// `RailTypeInfo::fallback_railtype`: original railtype number to use when drawing
        /// non-newgrf railtypes, or when drawing stations.
        both fallback_railtype, set_fallback_railtype: u8;
        /// `RailTypeInfo::bridge_offset`: bridge offset.
        get bridge_offset: u8;
        /// `RailTypeInfo::curve_speed`: multiplier for curve maximum speed advantage.
        both curve_speed, set_curve_speed: u8;
        /// `RailTypeInfo::flags`: bit mask of rail type flags.
        both flags, set_flags: RailTypeFlags;
        /// `RailTypeInfo::cost_multiplier`: cost multiplier for building this rail type.
        both cost_multiplier, set_cost_multiplier: u16;
        /// `RailTypeInfo::maintenance_multiplier`: cost multiplier for maintenance of this rail
        /// type.
        both maintenance_multiplier, set_maintenance_multiplier: u16;
        /// `RailTypeInfo::acceleration_type`: acceleration type of this rail type.
        @public both acceleration_type, set_acceleration_type: VehicleAccelerationModel;
        /// `RailTypeInfo::max_speed`: maximum speed for vehicles travelling on this rail type.
        @public both max_speed, set_max_speed: u16;
        /// `RailTypeInfo::label`: unique 32 bit rail type identifier.
        both label, set_label: RailTypeLabel;
        /// `RailTypeInfo::map_colour`: colour on mini-map.
        both map_colour, set_map_colour: PixelColour;
        /// `RailTypeInfo::introduction_date`: introduction date. When `INVALID_DATE` or a vehicle
        /// using this railtype gets introduced earlier, the vehicle's introduction date will be
        /// used instead for this railtype.
        @public both introduction_date, set_introduction_date: CalendarDate;
        /// `RailTypeInfo::introduction_required_railtypes`: bitmask of railtypes that are required
        /// for this railtype to be introduced at a given `introduction_date`.
        both introduction_required_railtypes, set_introduction_required_railtypes: RailTypes;
        /// `RailTypeInfo::introduces_railtypes`: bitmask of which other railtypes are introduced
        /// when this railtype is introduced.
        both introduces_railtypes, set_introduces_railtypes: RailTypes;
        /// `RailTypeInfo::sorting_order`: the sorting order of this railtype for the toolbar
        /// dropdown.
        both sorting_order, set_sorting_order: u8;
    }
}

impl RailTypeInfoRef {
    record_accessors! {
        self => self.0, base_sprites;
        /// `RailTypeInfo::base_sprites.track_y`: single piece of rail in Y direction, with ground.
        get track_y: SpriteID;
        /// `RailTypeInfo::base_sprites.track_ns`: two pieces of rail in North and South corner
        /// (East-West direction).
        get track_ns: SpriteID;
        /// `RailTypeInfo::base_sprites.ground`: ground sprite for a 3-way switch.
        get ground: SpriteID;
        /// `RailTypeInfo::base_sprites.single_x`: single piece of rail in X direction, without
        /// ground.
        get single_x: SpriteID;
        /// `RailTypeInfo::base_sprites.single_y`: single piece of rail in Y direction, without
        /// ground.
        get single_y: SpriteID;
        /// `RailTypeInfo::base_sprites.single_n`: single piece of rail in the northern corner.
        get single_n: SpriteID;
        /// `RailTypeInfo::base_sprites.single_s`: single piece of rail in the southern corner.
        get single_s: SpriteID;
        /// `RailTypeInfo::base_sprites.single_e`: single piece of rail in the eastern corner.
        get single_e: SpriteID;
        /// `RailTypeInfo::base_sprites.single_w`: single piece of rail in the western corner.
        get single_w: SpriteID;
        /// `RailTypeInfo::base_sprites.single_sloped`: single piece of rail for slopes.
        get single_sloped: SpriteID;
        /// `RailTypeInfo::base_sprites.crossing`: level crossing, rail in X direction.
        get crossing: SpriteID;
        /// `RailTypeInfo::base_sprites.tunnel`: tunnel sprites base.
        get tunnel: SpriteID;
        /// `RailTypeInfo::base_sprites.bridge_deck`: bridge deck sprites base.
        get bridge_deck: SpriteID;
    }

    /// `RailTypeInfo::UsesOverlay`.
    pub(crate) fn uses_overlay(self) -> bool {
        !self.group(RailTypeSpriteGroup::RTSG_GROUND).is_null()
    }

    /// `RailTypeInfo::GetRailtypeSpriteOffset`: offset between the current railtype and normal
    /// rail. This means that:
    /// 1) All the sprites in a railset MUST be in the same order. This order is determined by
    ///    normal rail. Check sprites 1005 and following for this order
    /// 2) The position where the railtype is loaded must always be the same, otherwise the offset
    ///    will fail.
    pub(crate) fn get_railtype_sprite_offset(self) -> u32 {
        82 * u32::from(self.fallback_railtype())
    }

    /// `RailTypeInfo::Index`: get the `RailType` for this `RailTypeInfo`: the `RailType` in static
    /// `RailTypeInfo` definitions.
    pub(crate) fn index(self) -> RailType {
        let index = (self.0.addr() - railtypes(RailType::RAILTYPE_BEGIN).0.addr())
            / size_of::<RailTypeInfo>();
        native_assert!(index < usize::from(RailType::RAILTYPE_END.to_underlying()));
        RailType::from_underlying(u8::try_from(index).expect("an element of the array"))
    }
}

#[expect(
    unsafe_code,
    reason = "places in a live element, and the reference to its vectors (the module contract)"
)]
impl RailTypeInfoRef {
    /// The element's value.
    #[cfg(test)]
    pub(crate) fn load(self) -> RailTypeInfo {
        // SAFETY: As for `assign`.
        unsafe { (*self.0).clone() }
    }

    /// `*this = rti`, which frees the vectors the element held.
    pub(crate) fn assign(self, rti: RailTypeInfo) {
        // SAFETY: The module contract: a live element, which always holds a value and to which no
        // reference is live.
        unsafe { *self.0 = rti };
    }

    /// `&RailTypeInfo::strings.name`: name of this rail type.
    pub(crate) fn strings_name(self) -> *mut StringID {
        // SAFETY: The module contract: a place in a live element.
        unsafe { &raw mut (*self.0).strings.name }
    }

    /// `&RailTypeInfo::strings.toolbar_caption`: caption in the construction toolbar GUI for this
    /// rail type.
    pub(crate) fn strings_toolbar_caption(self) -> *mut StringID {
        // SAFETY: As for `strings_name`.
        unsafe { &raw mut (*self.0).strings.toolbar_caption }
    }

    /// `&RailTypeInfo::strings.menu_text`: name of this rail type in the main toolbar dropdown.
    pub(crate) fn strings_menu_text(self) -> *mut StringID {
        // SAFETY: As for `strings_name`.
        unsafe { &raw mut (*self.0).strings.menu_text }
    }

    /// `&RailTypeInfo::strings.build_caption`: caption of the build vehicle GUI for this rail
    /// type.
    pub(crate) fn strings_build_caption(self) -> *mut StringID {
        // SAFETY: As for `strings_name`.
        unsafe { &raw mut (*self.0).strings.build_caption }
    }

    /// `&RailTypeInfo::strings.replace_text`: text used in the autoreplace GUI.
    pub(crate) fn strings_replace_text(self) -> *mut StringID {
        // SAFETY: As for `strings_name`.
        unsafe { &raw mut (*self.0).strings.replace_text }
    }

    /// `&RailTypeInfo::strings.new_loco`: name of an engine for this type of rail in the engine
    /// preview GUI.
    pub(crate) fn strings_new_loco(self) -> *mut StringID {
        // SAFETY: As for `strings_name`.
        unsafe { &raw mut (*self.0).strings.new_loco }
    }

    /// `alternate_labels.clear()`.
    pub(crate) fn alternate_labels_clear(self) {
        // SAFETY: The module contract: the one reference to the member, which ends here.
        unsafe { (*self.0).alternate_labels.clear() };
    }

    /// `alternate_labels.contains(label)`.
    pub(crate) fn alternate_labels_contains(self, label: RailTypeLabel) -> bool {
        // SAFETY: As for `alternate_labels_clear`.
        flatset_type::contains(unsafe { (*self.0).alternate_labels.as_slice() }, &label)
    }

    /// `alternate_labels.insert(label)`.
    pub(crate) fn alternate_labels_insert(self, label: RailTypeLabel) {
        // SAFETY: As for `alternate_labels_clear`.
        unsafe {
            (*self.0)
                .alternate_labels
                .edit(|data| flatset_type::insert(data, label));
        }
    }

    /// `RailTypeInfo::grffile[rtsg]`: `NewGRF` providing the Action3 for the railtype.
    pub(crate) fn grffile(self, rtsg: RailTypeSpriteGroup) -> *const GRFFile {
        read_field!(self.0, grffile[usize::from(rtsg.to_underlying())])
    }

    /// `RailTypeInfo::group[rtsg]`: sprite groups for resolving sprites.
    pub(crate) fn group(self, rtsg: RailTypeSpriteGroup) -> *const SpriteGroup {
        read_field!(self.0, group[usize::from(rtsg.to_underlying())])
    }

    /// Store `RailTypeInfo::grffile[rtsg]`: `NewGRF` providing the Action3 for the railtype.
    pub(crate) fn set_grffile(self, rtsg: RailTypeSpriteGroup, grffile: *const GRFFile) {
        write_field!(self.0, grffile[usize::from(rtsg.to_underlying())], grffile);
    }

    /// Store `RailTypeInfo::group[rtsg]`: sprite groups for resolving sprites.
    pub(crate) fn set_group(self, rtsg: RailTypeSpriteGroup, group: *const SpriteGroup) {
        write_field!(self.0, group[usize::from(rtsg.to_underlying())], group);
    }

    /// `RailTypeInfo::badges`.
    #[must_use]
    pub fn badges(self) -> BadgeSpan {
        // SAFETY: As for `alternate_labels_clear`.
        unsafe { &(*self.0).badges }.badge_view()
    }

    /// `badges = badges`, which frees the list the element held.
    pub(crate) fn set_badges(self, badges: Vec<BadgeID>) {
        // SAFETY: As for `alternate_labels_clear`.
        unsafe { (*self.0).badges = NativeVec::from_vec(badges) };
    }
}

/// `RailTypeFlag`: railtype flag bit numbers.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RailTypeFlag(u8);
crate::enum_type::impl_underlying!(RailTypeFlag, u8; #[cfg(test)] to_underlying);

impl RailTypeFlag {
    /// Bit number for drawing a catenary.
    pub const Catenary: Self = Self(0);
    /// Bit number for disallowing level crossings.
    pub const NoLevelCrossing: Self = Self(1);
    /// Bit number for hiding from selection.
    pub const Hidden: Self = Self(2);
    /// Bit number for using non-combined junctions.
    pub const NoSpriteCombine: Self = Self(3);
    /// Bit number for always allowed 90 degree turns, regardless of setting.
    pub const Allow90Deg: Self = Self(4);
    /// Bit number for never allowed 90 degree turns, regardless of setting.
    pub const Disallow90Deg: Self = Self(5);
}

/// `RailTypeFlags`: the set of [`RailTypeFlag`]s.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RailTypeFlags(u8);
crate::strong_typedef_type::impl_base!(RailTypeFlags, u8; #[cfg(test)] base, from_base);

crate::base_bitset_type::impl_enum_bitset!(RailTypeFlags, RailTypeFlag, u8; EMPTY, from_element, test);

/// `RailTypeSpriteGroup`: sprite groups for a rail type.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RailTypeSpriteGroup(u8);
crate::enum_type::impl_underlying!(RailTypeSpriteGroup, u8);

#[allow(
    dead_code,
    reason = "rail.h's whole enum, whose other groups the C++ drawing names"
)]
impl RailTypeSpriteGroup {
    /// Cursor and toolbar icon images
    pub const RTSG_CURSORS: Self = Self(0);
    /// Images for overlaying track
    pub const RTSG_OVERLAY: Self = Self(1);
    /// Main group of ground images
    pub const RTSG_GROUND: Self = Self(2);
    /// Main group of ground images for snow or desert
    pub const RTSG_TUNNEL: Self = Self(3);
    /// Catenary wires
    pub const RTSG_WIRES: Self = Self(4);
    /// Catenary pylons
    pub const RTSG_PYLONS: Self = Self(5);
    /// Bridge surface images
    pub const RTSG_BRIDGE: Self = Self(6);
    /// Level crossing overlay images
    pub const RTSG_CROSSING: Self = Self(7);
    /// Depot images
    pub const RTSG_DEPOT: Self = Self(8);
    /// Fence images
    pub const RTSG_FENCES: Self = Self(9);
    /// Tunnel portal overlay
    pub const RTSG_TUNNEL_PORTAL: Self = Self(10);
    /// Signal images
    pub const RTSG_SIGNALS: Self = Self(11);
    /// Complete ground images
    pub const RTSG_GROUND_COMPLETE: Self = Self(12);
    /// End marker
    pub const RTSG_END: Self = Self(13);
}

/// `RailTrackOffset`: offsets for sprites within an overlay/underlay set. These are the same for overlay and
/// underlay sprites.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RailTrackOffset(u8);
crate::enum_type::impl_underlying!(RailTrackOffset, u8; to_underlying);

impl RailTrackOffset {
    /// Piece of rail in X direction
    pub(crate) const RTO_X: Self = Self(0);
    /// Piece of rail in Y direction
    pub(crate) const RTO_Y: Self = Self(1);
    /// Piece of rail in northern corner
    pub(crate) const RTO_N: Self = Self(2);
    /// Piece of rail in southern corner
    pub(crate) const RTO_S: Self = Self(3);
    /// Piece of rail in eastern corner
    pub(crate) const RTO_E: Self = Self(4);
    /// Piece of rail in western corner
    pub(crate) const RTO_W: Self = Self(5);
    /// Piece of rail on slope with north-east raised
    pub(crate) const RTO_SLOPE_NE: Self = Self(6);
    /// Piece of rail on slope with south-east raised
    pub(crate) const RTO_SLOPE_SE: Self = Self(7);
    /// Piece of rail on slope with south-west raised
    pub(crate) const RTO_SLOPE_SW: Self = Self(8);
    /// Piece of rail on slope with north-west raised
    pub(crate) const RTO_SLOPE_NW: Self = Self(9);
    /// Crossing of X and Y rail, with ballast
    pub(crate) const RTO_CROSSING_XY: Self = Self(10);
    /// Ballast for junction 'pointing' SW
    pub(crate) const RTO_JUNCTION_SW: Self = Self(11);
    /// Ballast for junction 'pointing' NE
    pub(crate) const RTO_JUNCTION_NE: Self = Self(12);
    /// Ballast for junction 'pointing' SE
    pub(crate) const RTO_JUNCTION_SE: Self = Self(13);
    /// Ballast for junction 'pointing' NW
    pub(crate) const RTO_JUNCTION_NW: Self = Self(14);
    /// Ballast for full junction
    pub(crate) const RTO_JUNCTION_NSEW: Self = Self(15);
}

/// `RailTrackBridgeOffset`: offsets for sprites within a bridge surface overlay set.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RailTrackBridgeOffset(u8);
crate::enum_type::impl_underlying!(RailTrackBridgeOffset, u8; to_underlying);

impl RailTrackBridgeOffset {
    /// Piece of rail in X direction
    pub(crate) const RTBO_X: Self = Self(0);
    /// Piece of rail in Y direction
    pub(crate) const RTBO_Y: Self = Self(1);
    /// Sloped rail pieces, in order NE, SE, SW, NW
    pub(crate) const RTBO_SLOPE: Self = Self(2);
}

/// `RailFenceOffset`: offsets from base sprite for fence sprites. These are in the order of the sprites
/// in the original data files.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RailFenceOffset(u8);
crate::enum_type::impl_underlying!(RailFenceOffset, u8; to_underlying);

impl RailFenceOffset {
    /// Slope FLAT, Track X, Fence NW
    pub(crate) const RFO_FLAT_X_NW: Self = Self(0);
    /// Slope FLAT, Track Y, Fence NE
    pub(crate) const RFO_FLAT_Y_NE: Self = Self(1);
    /// Slope FLAT, Track LEFT, Fence E
    pub(crate) const RFO_FLAT_LEFT: Self = Self(2);
    /// Slope FLAT, Track UPPER, Fence S
    pub(crate) const RFO_FLAT_UPPER: Self = Self(3);
    /// Slope SW, Track X, Fence NW
    pub(crate) const RFO_SLOPE_SW_NW: Self = Self(4);
    /// Slope SE, Track Y, Fence NE
    pub(crate) const RFO_SLOPE_SE_NE: Self = Self(5);
    /// Slope NE, Track X, Fence NW
    pub(crate) const RFO_SLOPE_NE_NW: Self = Self(6);
    /// Slope NW, Track Y, Fence NE
    pub(crate) const RFO_SLOPE_NW_NE: Self = Self(7);
    /// Slope FLAT, Track X, Fence SE
    pub(crate) const RFO_FLAT_X_SE: Self = Self(8);
    /// Slope FLAT, Track Y, Fence SW
    pub(crate) const RFO_FLAT_Y_SW: Self = Self(9);
    /// Slope FLAT, Track RIGHT, Fence W
    pub(crate) const RFO_FLAT_RIGHT: Self = Self(10);
    /// Slope FLAT, Track LOWER, Fence N
    pub(crate) const RFO_FLAT_LOWER: Self = Self(11);
    /// Slope SW, Track X, Fence SE
    pub(crate) const RFO_SLOPE_SW_SE: Self = Self(12);
    /// Slope SE, Track Y, Fence SW
    pub(crate) const RFO_SLOPE_SE_SW: Self = Self(13);
    /// Slope NE, Track X, Fence SE
    pub(crate) const RFO_SLOPE_NE_SE: Self = Self(14);
    /// Slope NW, Track Y, Fence SW
    pub(crate) const RFO_SLOPE_NW_SW: Self = Self(15);
}

/// `_signal_lookup`: array of default GUI signal sprite numbers.
const SIGNAL_LOOKUP: [[SpriteID; SIGTYPE_END]; 2] = [
    [
        crate::sprites::SPR_IMG_SIGNAL_ELECTRIC_NORM,
        crate::sprites::SPR_IMG_SIGNAL_ELECTRIC_ENTRY,
        crate::sprites::SPR_IMG_SIGNAL_ELECTRIC_EXIT,
        crate::sprites::SPR_IMG_SIGNAL_ELECTRIC_COMBO,
        crate::sprites::SPR_IMG_SIGNAL_ELECTRIC_PBS,
        crate::sprites::SPR_IMG_SIGNAL_ELECTRIC_PBS_OWAY,
    ],
    [
        crate::sprites::SPR_IMG_SIGNAL_SEMAPHORE_NORM,
        crate::sprites::SPR_IMG_SIGNAL_SEMAPHORE_ENTRY,
        crate::sprites::SPR_IMG_SIGNAL_SEMAPHORE_EXIT,
        crate::sprites::SPR_IMG_SIGNAL_SEMAPHORE_COMBO,
        crate::sprites::SPR_IMG_SIGNAL_SEMAPHORE_PBS,
        crate::sprites::SPR_IMG_SIGNAL_SEMAPHORE_PBS_OWAY,
    ],
];

/// `ResolveRailTypeGUISprites` (`rail_cmd.cpp`): the sprites and cursors of the rail GUI of the
/// rail type `rti`, where its `NewGRF` gives any, and its GUI signal sprites.
#[expect(
    unsafe_code,
    reason = "field-sized stores to a live element (the module contract)"
)]
pub(crate) fn resolve_rail_type_gui_sprites(rti: RailTypeInfoRef) {
    let cursors_base = get_custom_rail_sprite(
        rti,
        TileIndex::INVALID_TILE,
        RailTypeSpriteGroup::RTSG_CURSORS,
        TileContext::TCX_NORMAL,
        None,
    );
    if cursors_base != 0 {
        // SAFETY: The module contract: a live element, to which no reference is live.
        unsafe {
            (*rti.0).gui_sprites.build_ns_rail = cursors_base;
            (*rti.0).gui_sprites.build_x_rail = cursors_base + 1;
            (*rti.0).gui_sprites.build_ew_rail = cursors_base + 2;
            (*rti.0).gui_sprites.build_y_rail = cursors_base + 3;
            (*rti.0).gui_sprites.auto_rail = cursors_base + 4;
            (*rti.0).gui_sprites.build_depot = cursors_base + 5;
            (*rti.0).gui_sprites.build_tunnel = cursors_base + 6;
            (*rti.0).gui_sprites.convert_rail = cursors_base + 7;
            (*rti.0).cursor.rail_ns = cursors_base + 8;
            (*rti.0).cursor.rail_swne = cursors_base + 9;
            (*rti.0).cursor.rail_ew = cursors_base + 10;
            (*rti.0).cursor.rail_nwse = cursors_base + 11;
            (*rti.0).cursor.autorail = cursors_base + 12;
            (*rti.0).cursor.depot = cursors_base + 13;
            (*rti.0).cursor.tunnel = cursors_base + 14;
            (*rti.0).cursor.convert = cursors_base + 15;
        }
    }

    for r#type in 0..SignalType::SIGTYPE_END.to_underlying() {
        for var in [SignalVariant::SIG_ELECTRIC, SignalVariant::SIG_SEMAPHORE] {
            let custom = |state| {
                get_custom_signal_sprite(
                    rti,
                    TileIndex::INVALID_TILE,
                    SignalType::from_underlying(r#type),
                    var,
                    state,
                    true,
                )
            };
            let red = custom(SignalState::SIGNAL_STATE_RED);
            let green = custom(SignalState::SIGNAL_STATE_GREEN);
            let (t, v) = (usize::from(r#type), usize::from(var.to_underlying()));
            let default = SIGNAL_LOOKUP[v][t];
            // SAFETY: As above.
            unsafe {
                (*rti.0).gui_sprites.signals[t][v][0] = if red != 0 {
                    red + SignalOffsets::SIGNAL_TO_SOUTH.to_underlying()
                } else {
                    default
                };
                (*rti.0).gui_sprites.signals[t][v][1] = if green != 0 {
                    green + SignalOffsets::SIGNAL_TO_SOUTH.to_underlying()
                } else {
                    default + 1
                };
            }
        }
    }
}

/// `GetAllCompatibleRailTypes`: returns all compatible rail types for a set of rail types.
pub(crate) fn get_all_compatible_rail_types(railtypes: RailTypes) -> RailTypes {
    let mut compatible = RailTypes::EMPTY;
    for rt in SetBitIterator::new(railtypes.base()).map(RailType::from_underlying) {
        compatible = compatible.with(get_rail_type_info(rt).compatible_railtypes());
    }
    compatible
}

/// `GetAllPoweredRailTypes`: returns all powered rail types for a set of rail types.
pub(crate) fn get_all_powered_rail_types(railtypes: RailTypes) -> RailTypes {
    let mut powered = RailTypes::EMPTY;
    for rt in SetBitIterator::new(railtypes.base()).map(RailType::from_underlying) {
        powered = powered.with(get_rail_type_info(rt).powered_railtypes());
    }
    powered
}

/// `GetAllIntroducesRailTypes`: returns all introduced rail types for a set of rail types.
pub(crate) fn get_all_introduces_rail_types(railtypes: RailTypes) -> RailTypes {
    let mut introduces = RailTypes::EMPTY;
    for rt in SetBitIterator::new(railtypes.base()).map(RailType::from_underlying) {
        introduces = introduces.with(get_rail_type_info(rt).introduces_railtypes());
    }
    introduces
}

/// `IsCompatibleRail(RailType, RailType)`: checks if an engine of the given `RailType` can
/// drive on a tile with a given `RailType`. This would normally just be an equality check,
/// but for electric rails (which also support non-electric engines).
pub(crate) fn is_compatible_rail(enginetype: RailType, tiletype: RailType) -> bool {
    get_rail_type_info(enginetype)
        .compatible_railtypes()
        .test(tiletype)
}

/// `IsCompatibleRail(RailTypes, RailType)`: checks if an engine of the given `RailTypes`
/// can drive on a tile with a given `RailType`.
pub(crate) fn is_compatible_rail_types(enginetype: RailTypes, tiletype: RailType) -> bool {
    get_all_compatible_rail_types(enginetype).test(tiletype)
}

/// `HasPowerOnRail(RailType, RailType)`: checks if an engine of the given `RailType` got
/// power on a tile with a given `RailType`. This would normally just be an equality check,
/// but for electric rails (which also support non-electric engines).
pub(crate) fn has_power_on_rail(enginetype: RailType, tiletype: RailType) -> bool {
    get_rail_type_info(enginetype)
        .powered_railtypes()
        .test(tiletype)
}

/// `HasPowerOnRail(RailTypes, RailType)`: checks if an engine of the given `RailTypes` got
/// power on a tile with a given `RailType`.
#[must_use]
pub fn has_power_on_rail_types(enginetype: RailTypes, tiletype: RailType) -> bool {
    get_all_powered_rail_types(enginetype).test(tiletype)
}

/// `RailNoLevelCrossings`: test if a rail type disallows building level crossings.
pub(crate) fn rail_no_level_crossings(rt: RailType) -> bool {
    get_rail_type_info(rt)
        .flags()
        .test(RailTypeFlag::NoLevelCrossing)
}

/// `Rail90DegTurnDisallowed`: test if 90 degree turns are disallowed between two railtypes.
/// `def` is the default value to use if the rail type doesn't specify anything.
pub(crate) fn rail_90_deg_turn_disallowed(rt1: RailType, rt2: RailType, def: bool) -> bool {
    if rt1 == RailType::INVALID_RAILTYPE || rt2 == RailType::INVALID_RAILTYPE {
        return def;
    }

    let flags1 = get_rail_type_info(rt1).flags();
    let flags2 = get_rail_type_info(rt2).flags();

    let rt1_90deg =
        flags1.test(RailTypeFlag::Disallow90Deg) || (!flags1.test(RailTypeFlag::Allow90Deg) && def);
    let rt2_90deg =
        flags2.test(RailTypeFlag::Disallow90Deg) || (!flags2.test(RailTypeFlag::Allow90Deg) && def);

    rt1_90deg || rt2_90deg
}

/// `RailBuildCost`: returns the cost of building the specified railtype.
#[must_use]
pub fn rail_build_cost(railtype: RailType) -> i64 {
    native_assert!(railtype < RailType::RAILTYPE_END);
    crate::company::price(Price::PR_BUILD_RAIL)
        .saturating_mul(i64::from(get_rail_type_info(railtype).cost_multiplier()))
        >> 3
}

/// `RailClearCost`: returns the 'cost' of clearing the specified railtype.
pub(crate) fn rail_clear_cost(railtype: RailType) -> i64 {
    /* Clearing rail in fact earns money, but if the build cost is set
     * very low then a loophole exists where money can be made.
     * In this case we limit the removal earnings to 3/4s of the build
     * cost.
     */
    native_assert!(railtype < RailType::RAILTYPE_END);
    std::cmp::max(
        crate::company::price(Price::PR_CLEAR_RAIL),
        rail_build_cost(railtype).saturating_neg().saturating_mul(3) / 4,
    )
}

/// `RailConvertCost`: calculates the cost of rail conversion from `from` to `to`, per
/// `TrackBit`.
pub(crate) fn rail_convert_cost(from: RailType, to: RailType) -> i64 {
    /* Get the costs for removing and building anew
     * A conversion can never be more costly */
    let rebuildcost = rail_build_cost(to).saturating_add(rail_clear_cost(from));

    /* Conversion between somewhat compatible railtypes:
     * Pay 1/8 of the target rail cost (labour costs) and additionally any difference in the
     * build costs, if the target type is more expensive (material upgrade costs).
     * Upgrade can never be more expensive than re-building. */
    if has_power_on_rail(from, to) || has_power_on_rail(to, from) {
        let upgradecost = (rail_build_cost(to) / 8).saturating_add(std::cmp::max(
            0,
            rail_build_cost(to).saturating_sub(rail_build_cost(from)),
        ));
        return std::cmp::min(upgradecost, rebuildcost);
    }

    /* make the price the same as remove + build new type for rail types
     * which are not compatible in any way */
    rebuildcost
}

impl World<'_> {
    /// `GetTileRailType`: return the rail type of tile, or `INVALID_RAILTYPE` if this is no
    /// rail tile.
    pub(crate) fn get_tile_rail_type(&self, tile: TileIndex) -> RailType {
        match self.kind(tile) {
            TileType::MP_RAILWAY => return self.get_rail_type(tile),
            /* rail/road crossing */
            TileType::MP_ROAD if self.is_level_crossing(tile) => return self.get_rail_type(tile),
            TileType::MP_STATION if self.has_station_rail(tile) => {
                return self.get_rail_type(tile);
            }
            TileType::MP_TUNNELBRIDGE
                if self.get_tunnel_bridge_transport_type(tile) == TransportType::TRANSPORT_RAIL =>
            {
                return self.get_rail_type(tile);
            }
            _ => {}
        }
        RailType::INVALID_RAILTYPE
    }
}

/// `HasRailTypeAvail`: finds out if a company has a certain buildable rail type available.
#[must_use]
pub fn has_rail_type_avail(s: &Services, company: CompanyID, railtype: RailType) -> bool {
    !railtypes_hidden_mask().test(railtype)
        && crate::company::CompanyRef::get(s.identity(), company)
            .avail_railtypes()
            .test(railtype)
}

/// `HasAnyRailTypesAvail`: test if any buildable rail type is available for a company.
pub(crate) fn has_any_rail_types_avail(s: &Services, company: CompanyID) -> bool {
    let mut avail = crate::company::CompanyRef::get(s.identity(), company).avail_railtypes();
    avail = avail.reset(railtypes_hidden_mask());
    avail.any()
}

/// `ValParamRailType`: validate functions for rail building.
#[must_use]
pub fn val_param_rail_type(shared: &Shared, rail: RailType) -> bool {
    rail < RailType::RAILTYPE_END && has_rail_type_avail(services(shared), current_company(), rail)
}

/// `Engine::IterateType(VEH_TRAIN)`: each train engine in ascending ID order.
fn train_engines(s: &Services) -> impl Iterator<Item = crate::vehicle::EngineRef> + '_ {
    crate::engine_capabilities::iterate_type(s.capabilities(), VehicleType::VEH_TRAIN)
}

/// `AddDateIntroducedRailTypes`: add the rail types that are to be introduced at the given
/// date.
pub(crate) fn add_date_introduced_rail_types(current: RailTypes, date: CalendarDate) -> RailTypes {
    let mut rts = current;

    for rt in RailType::range(RailType::RAILTYPE_BEGIN, RailType::RAILTYPE_END) {
        let rti = get_rail_type_info(rt);
        /* Unused rail type. */
        if rti.label() == RailTypeLabel::from_base(0) {
            continue;
        }

        /* Not date introduced. */
        let introduction_date = rti.introduction_date();
        if !crate::timer_game_calendar::is_introduction_date(introduction_date) {
            continue;
        }

        /* Not yet introduced at this date. */
        if introduction_date > date {
            continue;
        }

        /* Have we introduced all required railtypes? */
        let required = rti.introduction_required_railtypes();
        if !rts.all(required) {
            continue;
        }

        rts = rts.with(rti.introduces_railtypes());
    }

    /* When we added railtypes we need to run this method again; the added
     * railtypes might enable more rail types to become introduced. */
    if rts == current {
        rts
    } else {
        add_date_introduced_rail_types(rts, date)
    }
}

/// The `RailVehicleInfo::railtypes` of a train engine the caller's gates admitted, or its
/// introduced rail types, after the original's `assert(rvi->railtypes.Any())`.
fn engine_rail_types(railtypes: RailTypes, introduces: bool) -> RailTypes {
    native_assert!(railtypes.any());
    if introduces {
        get_all_introduces_rail_types(railtypes)
    } else {
        railtypes
    }
}

/// `GetCompanyRailTypes`: get the rail types the given company can build.
#[must_use]
pub fn get_company_rail_types(s: &Services, company: CompanyID, introduces: bool) -> RailTypes {
    let mut rts = RailTypes::EMPTY;
    for engine in train_engines(s) {
        if engine
            .info()
            .climates()
            .test(settings_game().game_creation.landscape.get())
            && company_available(engine, company)
            && engine.rail_veh_info().railveh_type() != RailVehicleTypes::RAILVEH_WAGON
        {
            rts = rts.with(engine_rail_types(
                engine.rail_veh_info().railtypes(),
                introduces,
            ));
        }
    }

    if introduces {
        return add_date_introduced_rail_types(rts, crate::timer_game_common::calendar_date());
    }
    rts
}

/// `GetRailTypes`: get list of rail types, regardless of company availability.
#[must_use]
pub fn get_rail_types(s: &Services, introduces: bool) -> RailTypes {
    let mut rts = RailTypes::EMPTY;
    for engine in train_engines(s) {
        if !engine
            .info()
            .climates()
            .test(settings_game().game_creation.landscape.get())
        {
            continue;
        }

        if engine.rail_veh_info().railveh_type() != RailVehicleTypes::RAILVEH_WAGON {
            rts = rts.with(engine_rail_types(
                engine.rail_veh_info().railtypes(),
                introduces,
            ));
        }
    }

    if introduces {
        return add_date_introduced_rail_types(rts, CalendarTime::MAX_DATE);
    }
    rts
}

/* Shims for `src/rail.cpp`'s facades. */

/// `RailMaintenanceCost`: calculates the maintenance cost of a number of track bits of
/// `railtype`, with `total_num` track bits of all rail types.
///
/// Each factor reaches `Money`'s `operator*=(const int)`, so `num` and `1 + IntSqrt(total_num)`
/// pass through `int` before the saturating multiplication.
#[allow(
    clippy::cast_possible_wrap,
    reason = "OverflowSafeInt::operator*(uint)'s conversion of its factor to operator*=(const int)"
)]
#[must_use]
pub fn rail_maintenance_cost(railtype: RailType, num: u32, total_num: u32) -> i64 {
    native_assert!(railtype < RailType::RAILTYPE_END);
    // 4 bits fraction for the multiplier and 7 bits scaling.
    crate::company::price(Price::PR_INFRASTRUCTURE_RAIL)
        .saturating_mul(i64::from(
            get_rail_type_info(railtype).maintenance_multiplier(),
        ))
        .saturating_mul(i64::from(num as i32))
        .saturating_mul(i64::from((1 + crate::math::int_sqrt(total_num)) as i32))
        >> 11
}

/// `SignalMaintenanceCost`: calculates the maintenance cost of a number of signals.
///
/// As `rail_maintenance_cost`, `num` and `1 + IntSqrt(num)` pass through `int`.
#[allow(
    clippy::cast_possible_wrap,
    reason = "OverflowSafeInt::operator*(uint)'s conversion of its factor to operator*=(const int)"
)]
#[must_use]
pub fn signal_maintenance_cost(num: u32) -> i64 {
    // 1 bit fraction for the multiplier and 7 bits scaling.
    crate::company::price(Price::PR_INFRASTRUCTURE_RAIL)
        .saturating_mul(15)
        .saturating_mul(i64::from(num as i32))
        .saturating_mul(i64::from((1 + crate::math::int_sqrt(num)) as i32))
        >> 8
}

#[cfg(test)]
mod maintenance_tests {
    use super::{rail_maintenance_cost, signal_maintenance_cost};
    use crate::company::price;
    use crate::company::testing::set_price;
    use crate::economy_type::Price;
    use crate::rail_type::RailType;
    use crate::type_registry::railtypes;

    /// `RailMaintenanceCost` is `_price[PR_INFRASTRUCTURE_RAIL]` times `maintenance_multiplier`,
    /// `num` and `1 + IntSqrt(total_num)`, shifted right by 11, in `Money`, worked out by hand:
    /// each factor passes through `OverflowSafeInt::operator*=(const int)`, so a `num` past
    /// `INT32_MAX` multiplies as its negative `int`, and a product past `Money`'s range
    /// saturates before the shift.
    #[test]
    fn rail_maintenance_cost_follows_the_original_formula() {
        let saved = price(Price::PR_INFRASTRUCTURE_RAIL);
        let cost = |price: i64, multiplier: u16, num: u32, total_num: u32| {
            set_price(Price::PR_INFRASTRUCTURE_RAIL, price);
            railtypes(RailType::RAILTYPE_MONO).set_maintenance_multiplier(multiplier);
            rail_maintenance_cost(RailType::RAILTYPE_MONO, num, total_num)
        };
        // 1000 * 20 * 5 * (1 + 10) = 1,100,000; >> 11 = 537.
        assert_eq!(cost(1000, 20, 5, 100), 537);
        // `int(4,000,000,000)` is -294,967,296 and `IntSqrt(UINT32_MAX)` rounds to 65,536:
        // 3 * 1 * -294,967,296 * 65,537 = -57,993,815,033,856; >> 11 = -28,317,292,497.
        assert_eq!(cost(3, 1, 4_000_000_000, u32::MAX), -28_317_292_497);
        // Saturation at either end of `Money`, then the arithmetic shift.
        assert_eq!(cost(i64::MAX / 2, 3, 1, 0), i64::MAX >> 11);
        assert_eq!(cost(i64::MIN / 2, 3, 1, 0), i64::MIN >> 11);
        set_price(Price::PR_INFRASTRUCTURE_RAIL, saved);
    }

    /// `SignalMaintenanceCost` is `_price[PR_INFRASTRUCTURE_RAIL]` times 15, `num` and
    /// `1 + IntSqrt(num)`, shifted right by 8, in `Money`, worked out by hand as
    /// `rail_maintenance_cost_follows_the_original_formula` is.
    #[test]
    fn signal_maintenance_cost_follows_the_original_formula() {
        let saved = price(Price::PR_INFRASTRUCTURE_RAIL);
        let cost = |price: i64, num: u32| {
            set_price(Price::PR_INFRASTRUCTURE_RAIL, price);
            signal_maintenance_cost(num)
        };
        // 1000 * 15 * 5 * (1 + 2) = 225,000; >> 8 = 878.
        assert_eq!(cost(1000, 5), 878);
        // 3 * 15 * -294,967,296 * 63,247 = -839,510,845,655,040; >> 8 = -3,279,339,240,840.
        assert_eq!(cost(3, 4_000_000_000), -3_279_339_240_840);
        // Saturation at either end of `Money`, then the arithmetic shift.
        assert_eq!(cost(i64::MAX / 2, 3), i64::MAX >> 8);
        assert_eq!(cost(i64::MIN / 2, 3), i64::MIN >> 8);
        set_price(Price::PR_INFRASTRUCTURE_RAIL, saved);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Lifecycle;
    use std::cell::RefCell;

    #[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
    thread_local! {
        static ENGINES: RefCell<crate::test_kit::TestEngines> =
            RefCell::new(crate::test_kit::TestEngines::new());
    }

    const fn rt(id: u8) -> RailType {
        RailType::from_underlying(id)
    }
    fn set(bits: &[u8]) -> RailTypes {
        RailTypes::from_base(bits.iter().fold(0, |m, &b| m | 1 << b))
    }

    /// An availability table over the fixture engines, in the temperate climate.
    fn tables() -> &'static Services {
        static TEMPERATE: u8 = 0;
        settings_game().game_creation.landscape.set(
            crate::landscape_type::LandscapeType::from_underlying(TEMPERATE),
        );
        let shared = Box::leak(Box::new(Shared {
            ..crate::test_tables::SHARED
        }));
        let mut capabilities = crate::engine_capabilities::TEST_TABLE;
        capabilities.pool = ENGINES.with_borrow(crate::test_kit::TestEngines::slot);
        let capabilities = Box::leak(Box::new(capabilities));
        Box::leak(Box::new(Services {
            capabilities,
            shared,
            ..crate::test_tables::TYPE_AVAILABILITY
        }))
    }

    /// The `rail.h` unions over a two-type set return the union of each type's member; the
    /// compatibility and power tests follow them for either overload.
    #[test]
    fn unions_join_each_type_and_the_tests_follow_them() {
        for (id, compatible, powered, introduces) in [
            (1, 0b0011, 0b0100, 0b1_0000),
            (2, 0b1000, 0b0110, 0b10_0000),
        ] {
            let rti = railtypes(rt(id));
            rti.set_compatible_railtypes(RailTypes::from_base(compatible));
            rti.set_powered_railtypes(RailTypes::from_base(powered));
            rti.set_introduces_railtypes(RailTypes::from_base(introduces));
        }
        let both = set(&[1, 2]);
        let union = RailTypes::from_base;
        assert_eq!(get_all_compatible_rail_types(both), union(0b1011));
        assert_eq!(get_all_powered_rail_types(both), union(0b0110));
        assert_eq!(get_all_introduces_rail_types(both), union(0b11_0000));

        assert!(is_compatible_rail(rt(1), rt(0)));
        assert!(!is_compatible_rail(rt(1), rt(3)));
        assert!(is_compatible_rail_types(both, rt(3)));
        assert!(!is_compatible_rail_types(both, rt(2)));
        assert!(!has_power_on_rail(rt(1), rt(1)));
        assert!(has_power_on_rail(rt(2), rt(1)));
        assert!(has_power_on_rail_types(both, rt(2)));
        assert!(!has_power_on_rail_types(both, rt(0)));
    }

    /// `Rail90DegTurnDisallowed`: a type without either flag follows the default, one with
    /// `Allow90Deg` allows its half whatever the default, one with `Disallow90Deg` forbids the
    /// turn whatever the other type says, and an invalid type leaves the default.
    #[test]
    fn a_90_deg_turn_follows_both_types_flags() {
        let (plain, allow, disallow) = (rt(1), rt(2), rt(3));
        let flags = |flag| RailTypeFlags::from_element(flag);
        railtypes(allow).set_flags(flags(RailTypeFlag::Allow90Deg));
        railtypes(disallow).set_flags(flags(RailTypeFlag::Disallow90Deg));
        let invalid = RailType::INVALID_RAILTYPE;
        // Each pair, either way round, with the result by default allowed and disallowed.
        for (a, b, expected) in [
            (plain, plain, [false, true]),
            (plain, allow, [false, true]),
            (allow, allow, [false, false]),
            (plain, disallow, [true, true]),
            (allow, disallow, [true, true]),
            (disallow, disallow, [true, true]),
            (invalid, plain, [false, true]),
            (invalid, allow, [false, true]),
            (invalid, disallow, [false, true]),
        ] {
            for (rt1, rt2) in [(a, b), (b, a)] {
                let result = [false, true].map(|def| rail_90_deg_turn_disallowed(rt1, rt2, def));
                assert_eq!(result, expected, "{rt1:?} {rt2:?}");
            }
        }
    }

    /// `rail.h`'s cost helpers: the build cost scales `PR_BUILD_RAIL` by the type's
    /// multiplier in eighths; the clear cost is `PR_CLEAR_RAIL` unless three quarters of the
    /// negated build cost is larger; conversion between types with power one way takes the
    /// cheaper of the upgrade and the rebuild, and between unrelated types the rebuild; the
    /// crossing test follows the type's flag.
    #[test]
    fn cost_helpers_follow_rail_h() {
        for (id, cost) in [(1, 8), (2, 24), (3, 16)] {
            railtypes(rt(id)).set_cost_multiplier(cost);
        }
        railtypes(rt(1)).set_powered_railtypes(RailTypes::from_base(0b100));
        railtypes(rt(1)).set_flags(RailTypeFlags::from_element(RailTypeFlag::NoLevelCrossing));
        let set_price = crate::economy_func::tests::set_price;
        let build = set_price(Price::PR_BUILD_RAIL, 800);
        let clear = set_price(Price::PR_CLEAR_RAIL, -100);

        assert_eq!(rail_build_cost(rt(1)), 800);
        assert_eq!(rail_build_cost(rt(2)), 2400);
        assert_eq!(rail_clear_cost(rt(1)), -100);
        // Upgrade 2400 / 8 + (2400 - 800) is below the rebuild 2400 + -100.
        assert_eq!(rail_convert_cost(rt(1), rt(2)), 1900);
        // No power either way: build 1600 plus clear max(-100, -1800).
        assert_eq!(rail_convert_cost(rt(2), rt(3)), 1500);

        set_price(Price::PR_CLEAR_RAIL, -1000);
        assert_eq!(rail_clear_cost(rt(1)), -600);
        // The rebuild 2400 + -600 is now below the upgrade 1900.
        assert_eq!(rail_convert_cost(rt(1), rt(2)), 1800);

        assert!(rail_no_level_crossings(rt(1)));
        assert!(!rail_no_level_crossings(rt(2)));

        set_price(Price::PR_BUILD_RAIL, build);
        set_price(Price::PR_CLEAR_RAIL, clear);
    }

    /// `AddDateIntroducedRailTypes` skips an unused type, one not date introduced, one not
    /// yet introduced and one whose required types are missing, and runs again when a type it
    /// introduced enables another.
    #[test]
    fn date_introduction_skips_each_gate_and_runs_again() {
        let l = u32::from_be_bytes(*b"TEST");
        // Each type with its label, date, required types and introduced types.
        let types: [(u8, u32, i32, &[u8], u8); 8] = [
            (0, 0, 0, &[], 5),
            (1, l, -1, &[], 6),
            (2, l, CalendarTime::MAX_DATE.base(), &[], 6),
            (3, l, 200, &[], 7),
            (4, l, 50, &[9], 8),
            (5, l, 100, &[], 10),
            (20, l, 50, &[21], 22),
            (30, l, 0, &[], 21),
        ];
        for (id, label, date, required, introduces) in types {
            let rti = railtypes(rt(id));
            rti.set_label(RailTypeLabel::from_base(label));
            rti.set_introduction_date(CalendarDate::from_base(date));
            rti.set_introduction_required_railtypes(set(required));
            rti.set_introduces_railtypes(set(&[introduces]));
        }
        let rts = add_date_introduced_rail_types(RailTypes::EMPTY, CalendarDate::from_base(100));
        assert_eq!(rts, set(&[10, 21, 22]));
        // A fixed point is returned as it is.
        assert_eq!(
            add_date_introduced_rail_types(rts, CalendarDate::from_base(100)),
            rts
        );
    }

    /// `GetCompanyRailTypes` and `GetRailTypes` differ for an engine that fails only the
    /// company's availability gate, and both skip wagons.
    #[test]
    fn company_rail_types_gate_on_availability_and_skip_wagons() {
        let engine = |railtypes: u8, wagon: bool, company_avail: u16| {
            let mut record = Lifecycle::default();
            record.r#type = VehicleType::VEH_TRAIN;
            record.vehicle_info_type = VehicleType::VEH_TRAIN;
            record.company_avail = company_avail;
            // The calendar date is 0, before its first year of exclusivity ends.
            record.intro_date = 1000;
            record.info.climates = 1;
            record.vehicle_info = crate::engine::records::VehicleInfo {
                rail: crate::engine::records::RailVehicleInfo {
                    railtypes: set(&[railtypes]).base(),
                    railveh_type: if wagon {
                        RailVehicleTypes::RAILVEH_WAGON.to_underlying()
                    } else {
                        0
                    },
                    ..crate::engine::records::RailVehicleInfo::default()
                },
            };
            record
        };
        ENGINES.with(|e| {
            let mut pool = e.borrow_mut();
            for (id, record) in
                (0_u16..).zip([engine(0, false, 0), engine(2, true, 1), engine(1, false, 1)])
            {
                pool.add(crate::engine_type::EngineID::from_base(id), record);
            }
        });
        railtypes(rt(0)).set_introduces_railtypes(set(&[3]));
        railtypes(rt(1)).set_introduces_railtypes(set(&[4]));
        let s = tables();
        assert_eq!(
            get_company_rail_types(s, CompanyID::from_base(0), false),
            set(&[1])
        );
        assert_eq!(get_rail_types(s, false), set(&[0, 1]));
        assert_eq!(
            get_company_rail_types(s, CompanyID::from_base(0), true),
            set(&[4])
        );
        assert_eq!(get_rail_types(s, true), set(&[3, 4]));
    }
}
