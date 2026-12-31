/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `table/object_land.h`: sprites to use and how to display them for object tiles, and the
//! specifications of the original objects.

use crate::gfx_type::SpriteID;
use crate::landscape_type::{LandscapeType, LandscapeTypes};
use crate::newgrf_animation_type::AnimationStatus;
use crate::newgrf_callbacks::ObjectCallbackMasks;
use crate::newgrf_commons::StandardProps;
use crate::newgrf_object::{
    ObjectAnimationInfo, ObjectClassID, ObjectFlag, ObjectFlags, ObjectSpec,
};
use crate::object_type::{ObjectAnimationTriggers, ObjectType};
use crate::sprite::{DrawTileSeqStruct, DrawTileSprites, tile_seq_line};
use crate::sprites::{
    PALETTE_MODIFIER_COLOUR, SPR_BOUGHT_LAND, SPR_CONCRETE_GROUND, SPR_FLAT_2_THIRD_GRASS_TILE,
    SPR_FLAT_BARE_LAND, SPR_HUGEHQ_EAST_BUILD, SPR_HUGEHQ_EAST_GROUND, SPR_HUGEHQ_NORTH_BUILD,
    SPR_HUGEHQ_NORTH_GROUND, SPR_HUGEHQ_SOUTH, SPR_HUGEHQ_WEST_BUILD, SPR_HUGEHQ_WEST_GROUND,
    SPR_LARGEHQ_EAST_BUILD, SPR_LARGEHQ_EAST_GROUND, SPR_LARGEHQ_NORTH_BUILD,
    SPR_LARGEHQ_NORTH_GROUND, SPR_LARGEHQ_SOUTH, SPR_LARGEHQ_WEST_BUILD, SPR_LARGEHQ_WEST_GROUND,
    SPR_LIGHTHOUSE, SPR_MEDIUMHQ_EAST, SPR_MEDIUMHQ_EAST_WALL, SPR_MEDIUMHQ_NORTH,
    SPR_MEDIUMHQ_NORTH_WALL, SPR_MEDIUMHQ_SOUTH, SPR_MEDIUMHQ_WEST, SPR_MEDIUMHQ_WEST_WALL,
    SPR_SMALLHQ_EAST, SPR_SMALLHQ_NORTH, SPR_SMALLHQ_SOUTH, SPR_SMALLHQ_WEST, SPR_STATUE_COMPANY,
    SPR_TINYHQ_EAST, SPR_TINYHQ_NORTH, SPR_TINYHQ_SOUTH, SPR_TINYHQ_WEST, SPR_TRANSMITTER,
};
use crate::strings_type::StringID;
use crate::table::strings::{
    STR_LAI_OBJECT_DESCRIPTION_COMPANY_HEADQUARTERS, STR_LAI_OBJECT_DESCRIPTION_COMPANY_OWNED_LAND,
    STR_LAI_OBJECT_DESCRIPTION_LIGHTHOUSE, STR_LAI_OBJECT_DESCRIPTION_TRANSMITTER,
    STR_TOWN_BUILDING_NAME_STATUE_1,
};
use crate::timer_game_calendar::{CalendarDate, CalendarTime};

/// The parameters of the macro `M`, in its order.
struct M {
    name: StringID,
    size: u8,
    build_cost_multiplier: u8,
    clear_cost_multiplier: u8,
    height: u8,
    climate: LandscapeTypes,
    gen_amount: u8,
    flags: ObjectFlags,
}

/// The macro `M`: an original object, with an invalid class, the default GRF properties and
/// animation, available from the first date until after the last, and one view.
const fn m(m: &M) -> ObjectSpec {
    ObjectSpec {
        class_index: ObjectClassID::INVALID_OBJECT_CLASS,
        index: 0,
        grf_prop: StandardProps::DEFAULT,
        animation: ObjectAnimationInfo {
            frames: 0,
            status: AnimationStatus::NoAnimation,
            speed: 2,
            triggers: ObjectAnimationTriggers::EMPTY,
        },
        name: m.name,
        climate: m.climate,
        size: m.size,
        build_cost_multiplier: m.build_cost_multiplier,
        clear_cost_multiplier: m.clear_cost_multiplier,
        introduction_date: CalendarDate::from_base(0),
        end_of_life_date: CalendarDate::from_base(CalendarTime::MAX_DATE.base() + 1),
        flags: m.flags,
        callback_mask: ObjectCallbackMasks::from_base(0),
        height: m.height,
        views: 1,
        generate_amount: m.gen_amount,
        badges: crate::industrytype::NativeVec::new(),
    }
}

/// `LandscapeTypes({...})` of the climates `T`, `A`, `S` and `Y`.
const fn climates(climates: &[LandscapeType]) -> LandscapeTypes {
    let mut set = LandscapeTypes::EMPTY;
    let mut i = 0;
    while i < climates.len() {
        set = set.with(LandscapeTypes::from_element(climates[i]));
        i += 1;
    }
    set
}

/// `ObjectFlags({...})`.
const fn flags(flags: &[ObjectFlag]) -> ObjectFlags {
    let mut set = ObjectFlags::from_element(flags[0]);
    let mut i = 1;
    while i < flags.len() {
        set = set.set(flags[i]);
        i += 1;
    }
    set
}

/// `_original_objects`: specification of the original object structures.
pub(crate) const fn original_objects() -> [ObjectSpec; ObjectType::NEW_OBJECT_OFFSET.base() as usize]
{
    const T: LandscapeType = LandscapeType::Temperate;
    const A: LandscapeType = LandscapeType::Arctic;
    const S: LandscapeType = LandscapeType::Tropic;
    const Y: LandscapeType = LandscapeType::Toyland;
    [
        m(&M {
            name: STR_LAI_OBJECT_DESCRIPTION_TRANSMITTER,
            size: 0x11,
            build_cost_multiplier: 0,
            clear_cost_multiplier: 0,
            height: 10,
            climate: climates(&[T, A, S]),
            gen_amount: 15,
            flags: flags(&[ObjectFlag::CannotRemove, ObjectFlag::OnlyInScenedit]),
        }),
        m(&M {
            name: STR_LAI_OBJECT_DESCRIPTION_LIGHTHOUSE,
            size: 0x11,
            build_cost_multiplier: 0,
            clear_cost_multiplier: 0,
            height: 8,
            climate: climates(&[T, A]),
            gen_amount: 8,
            flags: flags(&[
                ObjectFlag::CannotRemove,
                ObjectFlag::OnlyInScenedit,
                ObjectFlag::ScaleByWater,
            ]),
        }),
        // Yes, we disallow building this everywhere. Happens in "special" case!
        m(&M {
            name: STR_TOWN_BUILDING_NAME_STATUE_1,
            size: 0x11,
            build_cost_multiplier: 0,
            clear_cost_multiplier: 0,
            height: 5,
            climate: climates(&[T, S, A, Y]),
            gen_amount: 0,
            flags: flags(&[
                ObjectFlag::CannotRemove,
                ObjectFlag::OnlyInGame,
                ObjectFlag::OnlyInScenedit,
            ]),
        }),
        // Only non-silly use case is to use it when you cannot build a station, so disallow bridges
        m(&M {
            name: STR_LAI_OBJECT_DESCRIPTION_COMPANY_OWNED_LAND,
            size: 0x11,
            build_cost_multiplier: 10,
            clear_cost_multiplier: 10,
            height: 0,
            climate: climates(&[T, S, A, Y]),
            gen_amount: 0,
            flags: flags(&[
                ObjectFlag::Autoremove,
                ObjectFlag::OnlyInGame,
                ObjectFlag::ClearIncome,
                ObjectFlag::HasNoFoundation,
            ]),
        }),
        m(&M {
            name: STR_LAI_OBJECT_DESCRIPTION_COMPANY_HEADQUARTERS,
            size: 0x22,
            build_cost_multiplier: 0,
            clear_cost_multiplier: 0,
            height: 7,
            climate: climates(&[T, S, A, Y]),
            gen_amount: 0,
            flags: flags(&[ObjectFlag::CannotRemove, ObjectFlag::OnlyInGame]),
        }),
    ]
}

/// The macro `TILE_SEQ_LINE` of this table: a building on the whole tile.
const fn whole_tile(sz: u8, img: SpriteID) -> DrawTileSeqStruct {
    tile_seq_line([0, 0, 0], [16, 16, sz], img)
}

/// `_object_transmitter_seq`.
static OBJECT_TRANSMITTER_SEQ: [DrawTileSeqStruct; 1] =
    [tile_seq_line([7, 7, 0], [2, 2, 70], SPR_TRANSMITTER)];

/// `_object_lighthouse_seq`.
static OBJECT_LIGHTHOUSE_SEQ: [DrawTileSeqStruct; 1] =
    [tile_seq_line([4, 4, 0], [7, 7, 61], SPR_LIGHTHOUSE)];

/// `_object_statue_seq`.
static OBJECT_STATUE_SEQ: [DrawTileSeqStruct; 1] = [tile_seq_line(
    [0, 0, 0],
    [16, 16, 25],
    SPR_STATUE_COMPANY | 1 << PALETTE_MODIFIER_COLOUR,
)];

/// `_object_owned_land_seq`.
static OBJECT_OWNED_LAND_SEQ: [DrawTileSeqStruct; 1] = [tile_seq_line(
    [8, 8, 0],
    [1, 1, 6],
    SPR_BOUGHT_LAND | 1 << PALETTE_MODIFIER_COLOUR,
)];

/// `_object_hq_medium_north`.
static OBJECT_HQ_MEDIUM_NORTH: [DrawTileSeqStruct; 1] = [whole_tile(
    20,
    SPR_MEDIUMHQ_NORTH_WALL | 1 << PALETTE_MODIFIER_COLOUR,
)];

/// `_object_hq_medium_east`.
static OBJECT_HQ_MEDIUM_EAST: [DrawTileSeqStruct; 1] = [whole_tile(
    20,
    SPR_MEDIUMHQ_EAST_WALL | 1 << PALETTE_MODIFIER_COLOUR,
)];

/// `_object_hq_medium_west`.
static OBJECT_HQ_MEDIUM_WEST: [DrawTileSeqStruct; 1] = [whole_tile(
    20,
    SPR_MEDIUMHQ_WEST_WALL | 1 << PALETTE_MODIFIER_COLOUR,
)];

/// `_object_hq_large_north`.
static OBJECT_HQ_LARGE_NORTH: [DrawTileSeqStruct; 1] = [whole_tile(
    50,
    SPR_LARGEHQ_NORTH_BUILD | 1 << PALETTE_MODIFIER_COLOUR,
)];

/// `_object_hq_large_east`.
static OBJECT_HQ_LARGE_EAST: [DrawTileSeqStruct; 1] = [whole_tile(
    50,
    SPR_LARGEHQ_EAST_BUILD | 1 << PALETTE_MODIFIER_COLOUR,
)];

/// `_object_hq_large_west`.
static OBJECT_HQ_LARGE_WEST: [DrawTileSeqStruct; 1] = [whole_tile(
    50,
    SPR_LARGEHQ_WEST_BUILD | 1 << PALETTE_MODIFIER_COLOUR,
)];

/// `_object_hq_huge_north`.
static OBJECT_HQ_HUGE_NORTH: [DrawTileSeqStruct; 1] = [whole_tile(
    60,
    SPR_HUGEHQ_NORTH_BUILD | 1 << PALETTE_MODIFIER_COLOUR,
)];

/// `_object_hq_huge_east`.
static OBJECT_HQ_HUGE_EAST: [DrawTileSeqStruct; 1] = [whole_tile(
    60,
    SPR_HUGEHQ_EAST_BUILD | 1 << PALETTE_MODIFIER_COLOUR,
)];

/// `_object_hq_huge_west`.
static OBJECT_HQ_HUGE_WEST: [DrawTileSeqStruct; 1] = [whole_tile(
    60,
    SPR_HUGEHQ_WEST_BUILD | 1 << PALETTE_MODIFIER_COLOUR,
)];

/// `_objects`: the original objects but the headquarters.
pub(crate) static OBJECTS: [DrawTileSprites; 4] = [
    DrawTileSprites::new(SPR_FLAT_2_THIRD_GRASS_TILE, &OBJECT_TRANSMITTER_SEQ),
    DrawTileSprites::new(SPR_FLAT_2_THIRD_GRASS_TILE, &OBJECT_LIGHTHOUSE_SEQ),
    DrawTileSprites::new(SPR_CONCRETE_GROUND, &OBJECT_STATUE_SEQ),
    DrawTileSprites::new(SPR_FLAT_BARE_LAND, &OBJECT_OWNED_LAND_SEQ),
];

/// The macros `TILE_SPRITE_LINE` and `TILE_SPRITE_LINE_NOTHING`: a ground sprite in the colour of the
/// company, and what stands on it.
const fn tile_sprite_line(img: SpriteID, dtss: &'static [DrawTileSeqStruct]) -> DrawTileSprites {
    DrawTileSprites::new(img | 1 << PALETTE_MODIFIER_COLOUR, dtss)
}

/// `_object_hq`: the four tiles of the headquarters, for each of their five sizes.
#[rustfmt::skip]
pub(crate) static OBJECT_HQ: [DrawTileSprites; 5 * 4] = [
    tile_sprite_line(SPR_TINYHQ_NORTH, &[]),
    tile_sprite_line(SPR_TINYHQ_WEST, &[]),
    tile_sprite_line(SPR_TINYHQ_EAST, &[]),
    tile_sprite_line(SPR_TINYHQ_SOUTH, &[]),

    tile_sprite_line(SPR_SMALLHQ_NORTH, &[]),
    tile_sprite_line(SPR_SMALLHQ_WEST, &[]),
    tile_sprite_line(SPR_SMALLHQ_EAST, &[]),
    tile_sprite_line(SPR_SMALLHQ_SOUTH, &[]),

    tile_sprite_line(SPR_MEDIUMHQ_NORTH, &OBJECT_HQ_MEDIUM_NORTH),
    tile_sprite_line(SPR_MEDIUMHQ_WEST, &OBJECT_HQ_MEDIUM_WEST),
    tile_sprite_line(SPR_MEDIUMHQ_EAST, &OBJECT_HQ_MEDIUM_EAST),
    tile_sprite_line(SPR_MEDIUMHQ_SOUTH, &[]),

    tile_sprite_line(SPR_LARGEHQ_NORTH_GROUND, &OBJECT_HQ_LARGE_NORTH),
    tile_sprite_line(SPR_LARGEHQ_WEST_GROUND, &OBJECT_HQ_LARGE_WEST),
    tile_sprite_line(SPR_LARGEHQ_EAST_GROUND, &OBJECT_HQ_LARGE_EAST),
    tile_sprite_line(SPR_LARGEHQ_SOUTH, &[]),

    tile_sprite_line(SPR_HUGEHQ_NORTH_GROUND, &OBJECT_HQ_HUGE_NORTH),
    tile_sprite_line(SPR_HUGEHQ_WEST_GROUND, &OBJECT_HQ_HUGE_WEST),
    tile_sprite_line(SPR_HUGEHQ_EAST_GROUND, &OBJECT_HQ_HUGE_EAST),
    tile_sprite_line(SPR_HUGEHQ_SOUTH, &[]),
];
