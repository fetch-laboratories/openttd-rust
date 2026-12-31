/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Everything to handle events from the game (`script/api/script_event.hpp`).

use crate::company_type::CompanyID;
use crate::game_state::ServiceSlot;
use crate::script_event_types::ScriptEvent;
use crate::script_host::ScriptEvent as NativeEvent;

/// The type of an event (`ScriptEvent::ScriptEventType`).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScriptEventType(i32);
crate::enum_type::impl_underlying!(ScriptEventType, i32; #[cfg(test)] to_underlying, #[cfg(test)] from_underlying);
impl ScriptEventType {
    /// `ET_SUBSIDY_OFFER`.
    pub const ET_SUBSIDY_OFFER: Self = Self(2);
    /// `ET_SUBSIDY_OFFER_EXPIRED`.
    pub const ET_SUBSIDY_OFFER_EXPIRED: Self = Self(3);
    /// `ET_SUBSIDY_AWARDED`.
    pub const ET_SUBSIDY_AWARDED: Self = Self(4);
    /// `ET_SUBSIDY_EXPIRED`.
    pub const ET_SUBSIDY_EXPIRED: Self = Self(5);
    /// `ET_ENGINE_PREVIEW`.
    pub const ET_ENGINE_PREVIEW: Self = Self(6);
    /// `ET_COMPANY_NEW`.
    pub const ET_COMPANY_NEW: Self = Self(7);
    /// `ET_COMPANY_IN_TROUBLE`.
    pub const ET_COMPANY_IN_TROUBLE: Self = Self(8);
    /// `ET_COMPANY_ASK_MERGER`.
    pub const ET_COMPANY_ASK_MERGER: Self = Self(9);
    /// `ET_COMPANY_MERGER`.
    pub const ET_COMPANY_MERGER: Self = Self(10);
    /// `ET_COMPANY_BANKRUPT`.
    pub const ET_COMPANY_BANKRUPT: Self = Self(11);
    /// `ET_VEHICLE_CRASHED`.
    pub const ET_VEHICLE_CRASHED: Self = Self(12);
    /// `ET_VEHICLE_LOST`.
    pub const ET_VEHICLE_LOST: Self = Self(13);
    /// `ET_VEHICLE_WAITING_IN_DEPOT`.
    pub const ET_VEHICLE_WAITING_IN_DEPOT: Self = Self(14);
    /// `ET_VEHICLE_UNPROFITABLE`.
    pub const ET_VEHICLE_UNPROFITABLE: Self = Self(15);
    /// `ET_INDUSTRY_OPEN`.
    pub const ET_INDUSTRY_OPEN: Self = Self(16);
    /// `ET_INDUSTRY_CLOSE`.
    pub const ET_INDUSTRY_CLOSE: Self = Self(17);
    /// `ET_ENGINE_AVAILABLE`.
    pub const ET_ENGINE_AVAILABLE: Self = Self(18);
    /// `ET_STATION_FIRST_VEHICLE`.
    pub const ET_STATION_FIRST_VEHICLE: Self = Self(19);
    /// `ET_DISASTER_ZEPPELINER_CRASHED`.
    pub const ET_DISASTER_ZEPPELINER_CRASHED: Self = Self(20);
    /// `ET_DISASTER_ZEPPELINER_CLEARED`.
    pub const ET_DISASTER_ZEPPELINER_CLEARED: Self = Self(21);
    /// `ET_TOWN_FOUNDED`.
    pub const ET_TOWN_FOUNDED: Self = Self(22);
    /// `ET_AIRCRAFT_DEST_TOO_FAR`.
    pub const ET_AIRCRAFT_DEST_TOO_FAR: Self = Self(23);
    /// `ET_ADMIN_PORT`.
    pub const ET_ADMIN_PORT: Self = Self(24);
    /// `ET_WINDOW_WIDGET_CLICK`.
    pub const ET_WINDOW_WIDGET_CLICK: Self = Self(25);
    /// `ET_GOAL_QUESTION_ANSWER`.
    pub const ET_GOAL_QUESTION_ANSWER: Self = Self(26);
    /// `ET_EXCLUSIVE_TRANSPORT_RIGHTS`.
    pub const ET_EXCLUSIVE_TRANSPORT_RIGHTS: Self = Self(27);
    /// `ET_ROAD_RECONSTRUCTION`.
    pub const ET_ROAD_RECONSTRUCTION: Self = Self(28);
    /// `ET_VEHICLE_AUTOREPLACED`.
    pub const ET_VEHICLE_AUTOREPLACED: Self = Self(29);
    /// `ET_STORYPAGE_BUTTON_CLICK`.
    pub const ET_STORYPAGE_BUTTON_CLICK: Self = Self(30);
    /// `ET_STORYPAGE_TILE_SELECT`.
    pub const ET_STORYPAGE_TILE_SELECT: Self = Self(31);
    /// `ET_STORYPAGE_VEHICLE_SELECT`.
    pub const ET_STORYPAGE_VEHICLE_SELECT: Self = Self(32);
    /// `ET_COMPANY_RENAMED`.
    pub const ET_COMPANY_RENAMED: Self = Self(33);
    /// `ET_PRESIDENT_RENAMED`.
    pub const ET_PRESIDENT_RENAMED: Self = Self(34);
}

/// Native script event leaves. The table is bound once for the process. The factory
/// constructs the native event a record names: a plain record without text, or one with text
/// formed only from a live `ScriptTextEvent`, whose bytes it copies during the call.
#[repr(C)]
pub struct Services {
    /// `event->AddRef()`.
    add_ref: extern "C" fn(*mut NativeEvent),
    /// `new ScriptEvent...(...)` of the record, with the reference that the original's
    /// `ScriptObjectRef counter(event)` takes.
    create_event: extern "C" fn(*const ScriptEvent) -> *mut NativeEvent,
    /// `event->Release()`.
    release_event: extern "C" fn(*mut NativeEvent),
}

#[cfg(test)]
impl Services {
    /// A table over the given leaves, for the test recorders.
    pub(crate) const fn new(
        add_ref: extern "C" fn(*mut NativeEvent),
        create_event: extern "C" fn(*const ScriptEvent) -> *mut NativeEvent,
        release_event: extern "C" fn(*mut NativeEvent),
    ) -> Self {
        Self {
            add_ref,
            create_event,
            release_event,
        }
    }
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDScriptEventServices" ["script_event"] => Services {
        add_ref,
        create_event,
        release_event,
    };
}

extern "C" fn unbound_add_ref(_: *mut NativeEvent) {
    std::process::abort()
}
extern "C" fn unbound_create_event(_: *const ScriptEvent) -> *mut NativeEvent {
    std::process::abort()
}
extern "C" fn unbound_release_event(_: *mut NativeEvent) {
    std::process::abort()
}
/// Services before the native table binds; each call aborts.
static UNBOUND: Services = Services {
    add_ref: unbound_add_ref,
    create_event: unbound_create_event,
    release_event: unbound_release_event,
};
/// The bound table; the native table binds at startup, and a probe may rebind it.
static SERVICES: ServiceSlot<Services> = ServiceSlot::null();

/// Bind the native table during static initialization.
///
/// # Safety
/// `services` lives for the process.
#[allow(
    unsafe_code,
    reason = "the binding export and its process-lifetime pointer contract"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_event_bind(services: *const Services) {
    // SAFETY: This function's contract.
    bind(unsafe { &*services });
}

/// Bind `services` for the process, in place of any earlier binding.
pub(crate) fn bind(services: &'static Services) {
    SERVICES.exchange(services);
}

/// The bound table, or the aborting services before the native table binds.
#[expect(unsafe_code, reason = "reads the process-wide slot")]
fn services() -> &'static Services {
    // SAFETY: The slot holds null or a table that lives for the process; bindings run at
    // startup or under the game-state mutex.
    let table = unsafe { *SERVICES.get() };
    if table.is_null() {
        &UNBOUND
    } else {
        // SAFETY: As above.
        unsafe { &*table }
    }
}

/// The native event of a record without a name, holding one reference.
pub(crate) fn create(event: &ScriptEvent) -> *mut NativeEvent {
    (services().create_event)(&event.without_text())
}

/// The native event of a record with a name, holding one reference: the factory copies the
/// bytes during the call.
pub(crate) fn create_text(event: &ScriptTextEvent<'_>) -> *mut NativeEvent {
    (services().create_event)(&event.record())
}

/// `ScriptObjectRef counter`'s release of the reference [`create`] took.
pub(crate) fn release(event: *mut NativeEvent) {
    (services().release_event)(event);
}

/// `ScriptInstance::InsertEvent` of the instance of `host`: `ScriptEventController`'s
/// `ScriptObjectRef(event).release()`, then the push on the host's queue, which holds that
/// reference.
pub(crate) fn insert_event(host: *mut crate::script_host::Host, event: *mut NativeEvent) {
    (services().add_ref)(event);
    crate::script_host::insert_event(host, event);
}

/// A script event carrying a text: `ScriptEventCompanyRenamed`, `ScriptEventPresidentRenamed` or
/// `ScriptEventAdminPort`. It holds the text's borrow; the raw record that points at
/// the bytes is formed only inside [`create_text`], so no record outlives the call.
#[derive(Clone, Copy)]
pub struct ScriptTextEvent<'a> {
    event: ScriptEvent,
    text: &'a [u8],
}

impl<'a> ScriptTextEvent<'a> {
    /// `ScriptEventCompanyRenamed(company, new_name)`.
    #[must_use]
    pub const fn company_renamed(company: CompanyID, new_name: &'a [u8]) -> Self {
        Self {
            event: ScriptEvent {
                company: company.base(),
                ..ScriptEvent::of(ScriptEventType::ET_COMPANY_RENAMED)
            },
            text: new_name,
        }
    }

    /// `ScriptEventPresidentRenamed(company, new_name)`.
    #[must_use]
    pub const fn president_renamed(company: CompanyID, new_name: &'a [u8]) -> Self {
        Self {
            event: ScriptEvent {
                company: company.base(),
                ..ScriptEvent::of(ScriptEventType::ET_PRESIDENT_RENAMED)
            },
            text: new_name,
        }
    }

    /// `ScriptEventAdminPort(json)`.
    #[must_use]
    pub const fn admin_port(json: &'a [u8]) -> Self {
        Self {
            event: ScriptEvent::of(ScriptEventType::ET_ADMIN_PORT),
            text: json,
        }
    }

    /// The raw record borrowing the text, for [`create_text`] only; [`create`] clears
    /// `text`, so no record pointing at the name outlives it.
    const fn record(&self) -> ScriptEvent {
        ScriptEvent {
            text: self.text.as_ptr(),
            text_length: self.text.len(),
            ..self.event
        }
    }
}
