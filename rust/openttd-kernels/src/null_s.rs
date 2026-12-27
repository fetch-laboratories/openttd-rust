/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The sound driver that doesn't produce sound (`sound/null_s.cpp`).

use crate::driver::DriverFactory;
use crate::sound_driver::SoundDriver;
use std::borrow::Cow;

/// `SoundDriver_Null`: implementation of the null sound driver.
struct SoundDriverNull;

/// `FSoundDriver_Null`: factory for the null sound driver.
pub(crate) fn factory() -> DriverFactory {
    crate::sound_driver::factory(1, "null", "Null Sound Driver", &SoundDriverNull)
}

impl SoundDriver for SoundDriverNull {
    fn start(&self, _: &[&[u8]]) -> Result<(), Cow<'static, [u8]>> {
        Ok(())
    }

    fn stop(&self) {}

    fn get_name(&self) -> &'static str {
        "null"
    }

    fn has_output(&self) -> bool {
        false
    }
}
