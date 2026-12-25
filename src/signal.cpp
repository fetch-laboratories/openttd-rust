/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file signal.cpp functions related to rail signals updating */

#include "stdafx.h"
#include "signal_func.h"

#include "table/signal_data.h"

#include "safeguards.h"

#include "rust/services_rail.h"
#include "rust/signal_ffi.h"

static const OpenTTDSignalServices _signal_services{
#ifdef WITH_ASSERT
	.assertions = true,
#else
	.assertions = false,
#endif
};

const OpenTTDSignalServices &GetRustSignalServices() noexcept
{
	return _signal_services;
}

void UpdateSignalsInBuffer()
{
	openttd_rust_signal_flush(&GetRustSharedServices(), &_signal_services);
}
