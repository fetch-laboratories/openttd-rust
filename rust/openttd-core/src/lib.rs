/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Pure, host-buildable `OpenTTD` core primitives shared across workspace crates.
//!
//! Contains zero `unsafe` code and no C++ FFI boundary, so both runtime game crates
//! (`openttd-kernels` and future subsystem crates) and build-time tools (`openttd-strgen`)
//! can share one canonical port of each primitive without duplicating code.

#![forbid(unsafe_code)]

pub mod base_bitset_type;
pub mod bitmath_func;
pub mod byte_strings;
pub mod control_codes;
pub mod enum_type;
pub mod getoptdata;
pub mod ini_load;
pub mod integer;
pub mod language;
pub mod string_builder;
pub mod string_consumer;
pub mod string_func;
pub mod string_type;
pub mod string_validation;
pub mod strings_type;
pub mod strong_typedef_type;
pub mod utf8;
