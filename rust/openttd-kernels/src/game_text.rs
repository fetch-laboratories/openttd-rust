/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The game script's string metadata (`game/game_text.hpp`): the record of a game string's
//! parameter, and the names and parameter lists the script text encoder reads.
//!
//! The compiled game strings stay native with `game_text.cpp` and strgen. [`Services`] is
//! bound once for the process before `main`; its two leaves run `GetGameStringName` and
//! `GetGameStringParams` and return views into `_current_gamestrings_data`. The game strings
//! are compiled when a game script registers its translation and replaced only outside script
//! API calls, so [`GameStrings`] scopes each view to the call that reads it.

use crate::game_state::ServiceSlot;
use crate::services::ByteSpan;
use crate::strings_type::StringIndexInTab;

/// `StringParam::ParamType`: the kind of a game string's parameter.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParamType(u8);
impl ParamType {
    /// A parameter no command of the string consumes.
    pub const UNUSED: Self = Self(0);
    /// `{RAW_STRING}`.
    pub const RAW_STRING: Self = Self(1);
    /// `{STRING}` and the commands that compare as it.
    pub const STRING: Self = Self(2);
    /// Every other consuming command; the encoder's default arm takes it with any other
    /// value.
    #[cfg(test)]
    pub const OTHER: Self = Self(3);
}

crate::abi::shared_records! {
    fn abi_record;
    /// `StringParam`: a parameter of a game string, as `ExtractStringParams` records it.
    #[derive(Clone, Copy, Debug)]
    "StringParam" ["game_text"] => pub struct StringParam {
        /// The kind of the parameter.
        pub r#type: ParamType,
        /// The number of parameters the command consumes.
        pub consumes: u8,
        /// The command's name in the static strgen table, empty for an unused parameter.
        pub cmd: ByteSpan => "OpenTTDByteSpan",
    }
}

impl StringParam {
    /// The command's name.
    #[expect(unsafe_code, reason = "a view of the static strgen command table")]
    pub(crate) fn cmd(&self) -> &'static [u8] {
        // SAFETY: `cmd` names a command of the static strgen table, or is empty.
        unsafe { crate::game_state::ffi_slice(self.cmd.data, self.cmd.size) }
    }
}

crate::abi::service_table! {
    fn abi_service_table;
    /// The game strings' names and parameters, which `game_text.cpp` keeps.
    "OpenTTDGameTextServices" ["game_text"] => pub struct Services {
        /// `GetGameStringName(id)`.
        pub string_name: extern "C" fn(u32) -> ByteSpan,
        /// `GetGameStringParams(id)`: its first element, with the count stored at `count`.
        pub string_params: extern "C" fn(u32, *mut usize) -> *const StringParam,
    }
}

/// The bound table; the native table binds before `main`, and a test may rebind it.
static SERVICES: ServiceSlot<Services> = ServiceSlot::null();

/// Bind the native table during static initialization.
///
/// # Safety
/// `services` lives for the process.
#[expect(
    unsafe_code,
    reason = "the binding export and its process-lifetime pointer contract"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_game_text_bind(services: *const Services) {
    // The caller's contract: the table lives for the process.
    SERVICES.exchange(services);
}

/// The bound table; a call before the native table binds aborts.
#[expect(unsafe_code, reason = "reads the process-wide slot")]
fn services() -> &'static Services {
    // SAFETY: The slot holds null or a table that lives for the process; bindings run before
    // `main` or under the game-state mutex.
    let table = unsafe { *SERVICES.get() };
    if table.is_null() {
        std::process::abort();
    }
    // SAFETY: As above.
    unsafe { &*table }
}

/// A view of the current game strings for one script API call. The strings are replaced only
/// when a game script registers its translation, never during a call, so the views it gives
/// live as long as it does and no longer.
pub(crate) struct GameStrings {
    /// The bound table the views come through.
    services: &'static Services,
}

impl GameStrings {
    /// The current game strings, for the calling entry.
    pub(crate) fn current() -> Self {
        Self {
            services: services(),
        }
    }

    /// `GetGameStringName`: get the name of a particular game string; `STR_UNDEFINED` for an
    /// unknown one.
    #[expect(unsafe_code, reason = "a view of the native game strings")]
    pub(crate) fn name(&self, id: StringIndexInTab) -> &[u8] {
        let name = (self.services.string_name)(id.base());
        // SAFETY: The type's contract: the name lives until the game strings are replaced,
        // which no call holding this view does.
        unsafe { crate::game_state::ffi_slice(name.data, name.size) }
    }

    /// `GetGameStringParams`: get the string parameters of a particular game string; empty
    /// for an unknown one.
    #[expect(unsafe_code, reason = "a view of the native game strings")]
    pub(crate) fn params(&self, id: StringIndexInTab) -> &[StringParam] {
        let mut count = 0;
        let params = (self.services.string_params)(id.base(), &raw mut count);
        // SAFETY: As in `name`.
        unsafe { crate::game_state::ffi_slice(params, count) }
    }
}

/// Test-only: game strings bound for one test.
#[cfg(test)]
pub(crate) mod test_support {
    use super::{ByteSpan, ParamType, SERVICES, Services, StringParam};
    use crate::game_state::{GameState, ServiceGuard};

    /// One game string of the fixture: its name and its parameters.
    pub(crate) struct GameString {
        pub(crate) name: &'static [u8],
        pub(crate) params: Vec<StringParam>,
    }

    /// The strings the bound table reads, by index.
    static STRINGS: GameState<Vec<GameString>> = GameState::new(Vec::new());

    /// The fixture's strings; the caller holds the global test lock.
    #[expect(
        unsafe_code,
        reason = "the fixture's strings, which the test lock serializes"
    )]
    fn strings() -> &'static [GameString] {
        // SAFETY: Serialized by the test lock; `bind` replaces them only between tests.
        unsafe { &*STRINGS.get() }
    }

    extern "C" fn string_name(id: u32) -> ByteSpan {
        let name = strings()
            .get(id as usize)
            .map_or(&b"STR_UNDEFINED"[..], |s| s.name);
        ByteSpan::of(name)
    }

    #[expect(unsafe_code, reason = "the leaf's out-parameter")]
    extern "C" fn string_params(id: u32, count: *mut usize) -> *const StringParam {
        let params = strings().get(id as usize).map_or(&[][..], |s| &*s.params);
        // SAFETY: The caller passes its live count.
        unsafe { *count = params.len() };
        params.as_ptr()
    }

    static TABLE: Services = {
        let mut table = Services::TEST_TABLE;
        table.string_name = string_name;
        table.string_params = string_params;
        table
    };

    /// A parameter of `kind` consuming `consumes`, written by `cmd`.
    pub(crate) fn param(kind: ParamType, consumes: u8, cmd: &'static [u8]) -> StringParam {
        StringParam {
            r#type: kind,
            consumes,
            cmd: ByteSpan::of(cmd),
        }
    }

    /// Bind `strings` as the game strings, by index, until the guard drops. The caller holds
    /// the global test lock.
    #[expect(
        unsafe_code,
        reason = "the fixture's strings, which the test lock serializes"
    )]
    pub(crate) fn bind(strings: Vec<GameString>) -> ServiceGuard<Services> {
        // SAFETY: Serialized by the test lock; no view of the old strings is live.
        unsafe { *STRINGS.get() = strings };
        SERVICES.guard(&raw const TABLE)
    }
}
