/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file driver.h Base for all drivers (video, sound, music, etc). */

#ifndef DRIVER_H
#define DRIVER_H

#include "string_type.h"
#include "rust/driver_ffi.h"
#include "rust/owned_bytes.h"
#include "rust/string_services.h"

struct OpenTTDDriverServices;

std::optional<std::string_view> GetDriverParam(const StringList &parm, std::string_view name);
bool GetDriverParamBool(const StringList &parm, std::string_view name);
int GetDriverParamInt(const StringList &parm, std::string_view name, int def);

/** A driver for communicating with the user. */
class Driver {
public:
	/**
	 * Start this driver.
	 * @param parm Parameters passed to the driver.
	 * @return std::nullopt if everything went okay, otherwise an error message.
	 */
	virtual std::optional<std::string_view> Start(const StringList &parm) = 0;

	/**
	 * Stop this driver.
	 */
	virtual void Stop() = 0;

	virtual ~Driver() = default;

	/** The type of driver */
	enum Type : uint8_t {
		DT_MUSIC = 0, ///< A music driver, needs to be before sound to properly shut down extmidi forked music players
		DT_SOUND,     ///< A sound driver, which is Rust's
		DT_VIDEO,     ///< A video driver
	};

	/**
	 * Get the name of this driver.
	 * @return The name of the driver.
	 */
	virtual std::string_view GetName() const = 0;
};

/* The active drivers that are C++ objects: Rust's statics (driver.rs), read in place. */
extern "C" {
extern Driver *_active_music_driver; ///< The active music driver.
extern Driver *_active_video_driver; ///< The active video driver.
extern RustVector<uint8_t> _ini_sounddriver; ///< The sound driver as stored in the configuration file.
}

/**
 * Get the name of the active sound driver, which is Rust's.
 * @return The name, or std::nullopt without an active driver.
 */
inline std::optional<std::string_view> GetActiveSoundDriverName()
{
	OpenTTDByteSpan name = openttd_rust_driver_active_sound_name();
	if (name.data == nullptr) return std::nullopt;
	return RustByteSpanView(name);
}

/** Base for the factories of the drivers that are C++ objects. Rust (driver.rs) keeps them, selects the drivers and stops them. */
class DriverFactoryBase {
private:
	friend class VideoDriver;

	Driver::Type type;       ///< The type of driver.
	std::string_view name;        ///< The name of the drivers of this factory.

	static void MarkVideoDriverOperational() { openttd_rust_driver_mark_video_operational(); }

protected:
	DriverFactoryBase(Driver::Type type, int priority, std::string_view name, std::string_view description);

	virtual ~DriverFactoryBase();

	/**
	 * Does the driver use hardware acceleration (video-drivers only).
	 * @return True if the driver uses hardware acceleration.
	 */
	virtual bool UsesHardwareAcceleration() const
	{
		return false;
	}

public:
	/**
	 * Shuts down all active drivers
	 */
	static void ShutdownDrivers() { openttd_rust_driver_shutdown_all(); }

	/**
	 * Find the requested driver and make it the active one.
	 * @param name the driver to select.
	 * @param type the type of driver to select
	 */
	static void SelectDriver(const std::string &name, Driver::Type type) { openttd_rust_driver_select(RustByteSpan(name), type); }

	static void GetDriversInfo(std::back_insert_iterator<std::string> &output_iterator);

	/** The table through which Rust reaches the factories and their drivers. */
	static const OpenTTDDriverServices &GetRustServices() noexcept;

	/**
	 * Create an instance of this driver-class.
	 * @return The instance.
	 */
	virtual std::unique_ptr<Driver> CreateInstance() const = 0;
};

#endif /* DRIVER_H */
