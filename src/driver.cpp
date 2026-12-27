/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file driver.cpp The C++ side of the driver handling of Rust (driver.rs), and what changes the screen. */

#include "stdafx.h"
#include "debug.h"
#include "driver.h"
#include "video/video_driver.hpp"
#include "rust/driver_table.h"
#include "rust/service_table_check.hpp"
#include "abi-visit-OpenTTDDriverServices.hpp"

#include "safeguards.h"

std::vector<Dimension> _resolutions; ///< List of resolutions.
bool _blitter_autodetected;          ///< Was the blitter autodetected or specified by the user?

/**
 * Change the resolution of the screen, unless it is this one already.
 * @param width The new width.
 * @param height The new height.
 * @return Whether the screen has the resolution.
 */
bool ChangeResInGame(int width, int height)
{
	return (_screen.width == width && _screen.height == height) || VideoDriver::GetInstance()->ChangeResolution(width, height);
}

bool ToggleFullScreen(bool fs)
{
	bool result = VideoDriver::GetInstance()->ToggleFullscreen(fs);
	if (_fullscreen != fs && _resolutions.empty()) {
		Debug(driver, 0, "Could not find a suitable fullscreen resolution");
	}
	return result;
}

void SortResolutions()
{
	std::sort(_resolutions.begin(), _resolutions.end());

	/* Remove any duplicates from the list. */
	auto last = std::unique(_resolutions.begin(), _resolutions.end());
	_resolutions.erase(last, _resolutions.end());
}

/** The parameters as Rust reads them, for one call. */
static std::vector<OpenTTDByteSpan> DriverParamSpans(const StringList &parm)
{
	std::vector<OpenTTDByteSpan> spans;
	for (const auto &p : parm) spans.push_back(RustByteSpan(p));
	return spans;
}

/**
 * Get a string parameter the list of parameters.
 * @param parm The parameters.
 * @param name The parameter name we're looking for.
 * @return The parameter value.
 */
std::optional<std::string_view> GetDriverParam(const StringList &parm, std::string_view name)
{
	auto spans = DriverParamSpans(parm);
	OpenTTDByteSpan value = openttd_rust_driver_param(spans.data(), spans.size(), RustByteSpan(name));
	if (value.data == nullptr) return std::nullopt;
	return RustByteSpanView(value);
}

/**
 * Get a boolean parameter the list of parameters.
 * @param parm The parameters.
 * @param name The parameter name we're looking for.
 * @return The parameter value.
 */
bool GetDriverParamBool(const StringList &parm, std::string_view name)
{
	return GetDriverParam(parm, name).has_value();
}

/**
 * Get an integer parameter the list of parameters.
 * @param parm The parameters.
 * @param name The parameter name we're looking for.
 * @param def  The default value if the parameter doesn't exist.
 * @return The parameter value.
 */
int GetDriverParamInt(const StringList &parm, std::string_view name, int def)
{
	auto spans = DriverParamSpans(parm);
	return openttd_rust_driver_param_int(spans.data(), spans.size(), RustByteSpan(name), def);
}

/**
 * Build a human readable list of available drivers, grouped by type.
 * @param output_iterator The iterator to write the string to.
 */
void DriverFactoryBase::GetDriversInfo(std::back_insert_iterator<std::string> &output_iterator)
{
	openttd_rust_driver_list([](void *target, const uint8_t *bytes, size_t length) noexcept {
		std::copy_n(bytes, length, *static_cast<std::back_insert_iterator<std::string> *>(target));
	}, &output_iterator);
}

/**
 * Construct a new DriverFactory.
 * @param type        The type of driver.
 * @param priority    The priority within the driver class.
 * @param name        The name of the driver.
 * @param description A long-ish description of the driver.
 */
DriverFactoryBase::DriverFactoryBase(Driver::Type type, int priority, std::string_view name, std::string_view description) :
	type(type), name(name)
{
	[[maybe_unused]] bool is_new = openttd_rust_driver_register(type, priority, RustByteSpan(name), RustByteSpan(description), this) != 0;
	assert(is_new);
}

/** Have Rust forget the factory. */
DriverFactoryBase::~DriverFactoryBase()
{
	[[maybe_unused]] bool was_known = openttd_rust_driver_unregister(this->type, RustByteSpan(this->name)) != 0;
	assert(was_known);
}

/** Has the end of the process destroy the active drivers, which it does before it destroys the factories, as they were constructed first. */
struct ActiveDriversOwner {
	~ActiveDriversOwner() { openttd_rust_driver_destroy_active(); }
};

/* static */ const OpenTTDDriverServices &DriverFactoryBase::GetRustServices() noexcept
{
	static const OpenTTDDriverServices services{
		.create_instance = [](const void *factory) noexcept -> void * {
			static ActiveDriversOwner owner;
			return static_cast<const DriverFactoryBase *>(factory)->CreateInstance().release();
		},
		.destroy = [](void *driver) noexcept { delete static_cast<Driver *>(driver); },
		.start = [](void *driver, const OpenTTDByteSpan *parm, size_t count, OpenTTDRustStringSink sink, void *target) noexcept -> uint8_t {
			StringList list;
			for (const auto &p : std::span(parm, count)) list.emplace_back(RustByteSpanView(p));
			auto err = static_cast<Driver *>(driver)->Start(list);
			if (!err) return true;
			OpenTTDByteSpan message = RustByteSpan(*err);
			sink(target, message.data, message.size);
			return false;
		},
		.stop = [](void *driver) noexcept { static_cast<Driver *>(driver)->Stop(); },
		.uses_hardware_acceleration = [](const void *factory) noexcept -> uint8_t { return static_cast<const DriverFactoryBase *>(factory)->UsesHardwareAcceleration(); },
	};
	return services;
}
/* Bound before main. */
[[maybe_unused]] static const bool _rust_drivers_bound = (openttd_rust_driver_bind(&DriverFactoryBase::GetRustServices()), true);
bool CheckAbi_driver() { return AbiServicesComplete(DriverFactoryBase::GetRustServices()); }
static_assert(Driver::DT_MUSIC == 0 && Driver::DT_SOUND == 1 && Driver::DT_VIDEO == 2);
