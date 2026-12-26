/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file social_integration.cpp Facade of the social integration support that Rust owns (social_integration.rs). */

#include "stdafx.h"

#include "social_integration.h"

#include "rust/services_ffi.h"

#include "safeguards.h"

extern "C" {
void OPENTTD_RUST_CALL openttd_rust_social_integration_initialize(const OpenTTDSharedServices *shared, bool allow_invalid_signature);
OpenTTDSocialIntegrationPlugin *OPENTTD_RUST_CALL openttd_rust_social_integration_plugin(size_t index);
void OPENTTD_RUST_CALL openttd_rust_social_integration_shutdown();
}

std::vector<SocialIntegrationPlugin *> SocialIntegration::GetPlugins()
{
	std::vector<SocialIntegrationPlugin *> plugins;

	while (auto *plugin = openttd_rust_social_integration_plugin(plugins.size())) {
		plugins.push_back(static_cast<SocialIntegrationPlugin *>(plugin));
	}

	return plugins;
}

void SocialIntegration::Initialize()
{
#if defined(ALLOW_INVALID_SIGNATURE)
	constexpr bool allow_invalid_signature = true;
#else
	constexpr bool allow_invalid_signature = false;
#endif
	openttd_rust_social_integration_initialize(&GetRustSharedServices(), allow_invalid_signature);
}

void SocialIntegration::Shutdown()
{
	openttd_rust_social_integration_shutdown();
}
