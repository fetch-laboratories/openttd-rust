/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file crashlog.h Functions to be called to log a crash */

#ifndef CRASHLOG_H
#define CRASHLOG_H

/** The crash log, which Rust makes (crashlog.rs). */
class CrashLog {
public:
	/**
	 * Initialiser for crash logs; do the appropriate things so crashes are
	 * handled by our crash handler instead of returning straight to the OS.
	 */
	static void InitialiseCrashLog();

	/** Prepare crash log handler for a newly started thread. */
	static void InitThread();

	/**
	 * Sets a message for the error message handler.
	 * @param message The error message of the error.
	 */
	static void SetErrorMessage(const std::string &message);
};

#endif /* CRASHLOG_H */
