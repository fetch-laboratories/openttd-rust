/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file social_integration.h Interface definitions for game to report/respond to social integration. */

#ifndef SOCIAL_INTEGRATION_H
#define SOCIAL_INTEGRATION_H

#include "rust/owned_bytes.h"
#include "abi-record-social_integration.h"

/** Information of a plugin, which Rust makes and owns. It lives until the game ends. */
class SocialIntegrationPlugin : public OpenTTDSocialIntegrationPlugin {
public:
	SocialIntegrationPlugin() = delete;

	enum State : uint8_t {
		RUNNING, ///< The plugin is successfully loaded and running.

		FAILED, ///< The plugin failed to initialize.
		PLATFORM_NOT_RUNNING, ///< The plugin failed to initialize because the Social Platform is not running.
		UNLOADED, ///< The plugin is unloaded upon request.
		DUPLICATE, ///< Another plugin of the same Social Platform is already loaded.
		UNSUPPORTED_API, ///< The plugin does not support the current API version.
		INVALID_SIGNATURE, ///< The signature of the plugin is invalid.
	};
};

class SocialIntegration {
public:
	/**
	 * Get the list of loaded social integration plugins.
	 */
	static std::vector<SocialIntegrationPlugin *> GetPlugins();
};

#endif /* SOCIAL_INTEGRATION_H */
