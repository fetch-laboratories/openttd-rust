/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `table/object_land.h`: the specifications of the original objects. The sprite tables of
//! `object_land.h` stay with the C++ drawing.

use crate::landscape_type::{LandscapeType, LandscapeTypes};
use crate::newgrf_animation_type::AnimationStatus;
use crate::newgrf_callbacks::ObjectCallbackMasks;
use crate::newgrf_commons::StandardProps;
use crate::newgrf_object::{ObjectAnimationInfo, ObjectClassID, ObjectFlag, ObjectFlags, ObjectSpec};
use crate::object_type::{ObjectAnimationTriggers, ObjectType};
use crate::strings_type::StringID;
use crate::table::strings::{
    STR_LAI_OBJECT_DESCRIPTION_COMPANY_HEADQUARTERS, STR_LAI_OBJECT_DESCRIPTION_COMPANY_OWNED_LAND,
    STR_LAI_OBJECT_DESCRIPTION_LIGHTHOUSE, STR_LAI_OBJECT_DESCRIPTION_TRANSMITTER,
    STR_TOWN_BUILDING_NAME_STATUE_1,
};
use crate::timer_game_calendar::{CalendarDate, CalendarTime};

/// The macro `M`: an original object, with an invalid class, the default GRF properties and
/// animation, available from the first date until after the last, and one view.
#[expect(
    clippy::too_many_arguments,
    reason = "the original macro M's eight parameters, in its order"
)]
const fn m(
    name: StringID,
    size: u8,
    build_cost_multiplier: u8,
    clear_cost_multiplier: u8,
    height: u8,
    climate: LandscapeTypes,
    gen_amount: u8,
    flags: ObjectFlags,
) -> ObjectSpec {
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
        name,
        climate,
        size,
        build_cost_multiplier,
        clear_cost_multiplier,
        introduction_date: CalendarDate::from_base(0),
        end_of_life_date: CalendarDate::from_base(CalendarTime::MAX_DATE.base() + 1),
        flags,
        callback_mask: ObjectCallbackMasks::from_base(0),
        height,
        views: 1,
        generate_amount: gen_amount,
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
pub(crate) const fn original_objects() -> [ObjectSpec; ObjectType::NEW_OBJECT_OFFSET.base() as usize] {
    const T: LandscapeType = LandscapeType::Temperate;
    const A: LandscapeType = LandscapeType::Arctic;
    const S: LandscapeType = LandscapeType::Tropic;
    const Y: LandscapeType = LandscapeType::Toyland;
    [
        m(STR_LAI_OBJECT_DESCRIPTION_TRANSMITTER, 0x11, 0, 0, 10, climates(&[T, A, S]), 15, flags(&[ObjectFlag::CannotRemove, ObjectFlag::OnlyInScenedit])),
        m(STR_LAI_OBJECT_DESCRIPTION_LIGHTHOUSE, 0x11, 0, 0, 8, climates(&[T, A]), 8, flags(&[ObjectFlag::CannotRemove, ObjectFlag::OnlyInScenedit, ObjectFlag::ScaleByWater])),
        // Yes, we disallow building this everywhere. Happens in "special" case!
        m(STR_TOWN_BUILDING_NAME_STATUE_1, 0x11, 0, 0, 5, climates(&[T, S, A, Y]), 0, flags(&[ObjectFlag::CannotRemove, ObjectFlag::OnlyInGame, ObjectFlag::OnlyInScenedit])),
        // Only non-silly use case is to use it when you cannot build a station, so disallow bridges
        m(STR_LAI_OBJECT_DESCRIPTION_COMPANY_OWNED_LAND, 0x11, 10, 10, 0, climates(&[T, S, A, Y]), 0, flags(&[ObjectFlag::Autoremove, ObjectFlag::OnlyInGame, ObjectFlag::ClearIncome, ObjectFlag::HasNoFoundation])),
        m(STR_LAI_OBJECT_DESCRIPTION_COMPANY_HEADQUARTERS, 0x22, 0, 0, 7, climates(&[T, S, A, Y]), 0, flags(&[ObjectFlag::CannotRemove, ObjectFlag::OnlyInGame])),
    ]
}
