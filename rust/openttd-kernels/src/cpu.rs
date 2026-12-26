/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `cpu.h` and `cpu.cpp`: OS/CPU/compiler dependent CPU specific calls. `HasCPUIDFlag` is one
//! function for each flag that the game asks for.

/// Declare one flag's test, false on architectures without CPUID.
macro_rules! feature {
    ($function:ident, $feature:tt, $flag:literal) => {
        #[doc = concat!("`HasCPUIDFlag(", $flag, ")`.")]
        pub(crate) fn $function() -> bool {
            #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
            {
                std::arch::is_x86_feature_detected!($feature)
            }
            #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
            {
                false
            }
        }
    };
}
feature!(has_sse2, "sse2", "1, 3, 26");
feature!(has_ssse3, "ssse3", "1, 2, 9");
feature!(has_sse4_1, "sse4.1", "1, 2, 19");

/// [`has_sse4_1`] for `ViewportSortParentSpritesSSE41Checker`.
#[expect(unsafe_code, reason = "exports the test under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_cpu_has_sse4_1() -> u8 {
    u8::from(has_sse4_1())
}
