/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `table/object_land.h`: the specifications of the original objects. The sprite tables of
//! `object_land.h` stay with the C++ drawing.

use crate::landscape_type::{LandscapeType, LandscapeTypes};
use crate::newgrf_animation_type::AnimationStatus;
use crate::newgrf_callbacks::ObjectCallbackMasks;
use crate::newgrf_commons::StandardProps;
use crate::newgrf_object::{
    ObjectAnimationInfo, ObjectClassID, ObjectFlag, ObjectFlags, ObjectSpec,
};
use crate::object_type::{ObjectAnimationTriggers, ObjectType};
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
