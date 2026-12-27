/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file base_media_sounds.h Generic functions for replacing base sounds data. */

#ifndef BASE_MEDIA_SOUNDS_H
#define BASE_MEDIA_SOUNDS_H

#include "base_media_base.h"
#include "rust/owned_bytes.h"
#include "abi-record-base_media_sounds.h"

/** All data of a sounds set. */
struct SoundsSet : BaseSet<OpenTTDSoundsSet> {};

/** All data/functions related with replacing the base sounds */
class BaseSounds : public BaseMedia<SoundsSet, OpenTTDBaseSetKind::Sounds> {};

/** The set as saved in the config file: Rust's static (base_media_sounds.rs), read and written in place. */
extern "C" RustVector<uint8_t> _base_sounds_ini_set;

#endif /* BASE_MEDIA_SOUNDS_H */
