/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file highscore.h Declaration of functions and types defined in highscore.h and highscore_gui.h */

#ifndef HIGHSCORE_H
#define HIGHSCORE_H

#include "strings_type.h"
#include "company_type.h"
#include "settings_type.h"
#include "rust/highscore_ffi.h"

/* The table, its file and what fills them are Rust's (highscore.rs). */

/** Save HighScore table to file */
inline void SaveToHighScore() { openttd_rust_highscore_save(); }
/** Initialize the highscore table to 0 and if any file exists, load in values */
inline void LoadFromHighScore() { openttd_rust_highscore_load(); }
inline StringID EndGameGetPerformanceTitleFromValue(uint value) { return StringID{openttd_rust_highscore_performance_title(value)}; }
void ShowHighscoreTable(int difficulty = SP_CUSTOM, int8_t rank = -1);

#endif /* HIGHSCORE_H */
