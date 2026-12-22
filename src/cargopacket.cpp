/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file cargopacket.cpp Implementation of the cargo packets. */

#include "stdafx.h"
#include "station_base.h"
#include "core/random_func.hpp"
#include "economy_base.h"
#include "order_type.h"
#include "rust/pool.hpp"

#include "safeguards.h"

/** The cargo packet pool's place in PoolBase's registration, for PoolBase::Clean. */
static RustRecordPoolBase _cargopacket_pool_base(PoolType::Normal, openttd_rust_cargo_packet_pool());

#include "rust/cargo_storage.hpp"

#include "rust/service_table_check.hpp"
#include "abi-visit-OpenTTDCargoStorageServices.hpp"
bool CheckAbi_cargopacket() { return AbiServicesComplete(_cargo_storage_services); }
