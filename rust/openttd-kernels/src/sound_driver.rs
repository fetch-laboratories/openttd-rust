/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Base for all sound drivers (`sound/sound_driver.hpp`).
//!
//! A driver's state is in statics of its module. The main thread starts and stops it, and the
//! game's side runs its main loop, one call at a time; a crash stops it on the thread that crashed.

use crate::driver::{DriverFactory, DriverType, Maker};
use std::borrow::Cow;

/// `SoundDriver`: base for all sound drivers.
pub(crate) trait SoundDriver: Sync {
    /// `Start`: start this driver with the parameters passed to it, or an error message.
    fn start(&self, parm: &[&[u8]]) -> Result<(), Cow<'static, [u8]>>;

    /// `Stop`: stop this driver.
    fn stop(&self);

    /// `GetName`: get the name of this driver.
    fn get_name(&self) -> &'static str;

    /// `MainLoop`: called once every tick.
    fn main_loop(&self) {}

    /// `HasOutput`: whether the driver has an output from which the user can hear sound. Or in
    /// other words, whether we should warn the user if no soundset is loaded and that loading
    /// one would fix the sound problems. Returns true for all drivers except null.
    fn has_output(&self) -> bool {
        true
    }
}

/// An error message that is a constant.
#[cfg(any(feature = "allegro", all(windows, not(openttd_dedicated))))]
pub(crate) const fn error(message: &'static str) -> Cow<'static, [u8]> {
    Cow::Borrowed(message.as_bytes())
}

/// A factory of a sound driver.
pub(crate) const fn factory(
    priority: i32,
    name: &'static str,
    description: &'static str,
    driver: &'static dyn SoundDriver,
) -> DriverFactory {
    DriverFactory {
        r#type: DriverType::DT_SOUND,
        priority,
        name: Cow::Borrowed(name.as_bytes()),
        description: Cow::Borrowed(description.as_bytes()),
        maker: Maker::Sound(driver),
    }
}

/// The factories of the sound drivers that this build has.
pub(crate) fn factories() -> impl Iterator<Item = DriverFactory> {
    [
        #[cfg(feature = "allegro")]
        Some(crate::allegro_s::factory()),
        Some(crate::null_s::factory()),
        #[cfg(feature = "sdl2")]
        Some(crate::sdl2_s::factory()),
        #[cfg(all(windows, not(openttd_dedicated)))]
        Some(crate::win32_s::factory()),
        #[cfg(all(windows, not(openttd_dedicated)))]
        crate::xaudio2_s::factory(),
    ]
    .into_iter()
    .flatten()
}

/// `SoundDriver::GetInstance()`, where the original follows the pointer without a check.
pub(crate) fn instance() -> &'static dyn SoundDriver {
    crate::driver::active_sound_driver().expect("the start of the game selects a sound driver")
}
