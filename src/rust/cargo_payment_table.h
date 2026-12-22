/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file cargo_payment_table.h The cargo payment's native leaves, for the files that fill them. */
#ifndef RUST_CARGO_PAYMENT_TABLE_H
#define RUST_CARGO_PAYMENT_TABLE_H
#include "service_defaults.hpp"
#include "cargo_payment_ffi.h"
struct OpenTTDSharedServices;
struct OpenTTDStationServices;
/* Leaves cannot reenter payment or delivery owners or destroy the supplied world objects. Money add,
 * sub, neg and multiply saturate. The delivery destinations live for the process. Owners and outputs are live, nonnull and
 * exclusive; tables are immutable and shareable. All table entries have the declared ABI.
 * Resolvers cannot run script VMs or mutate payment/destination storage; callbacks retain no pointers,
 * and unresolved front handles are not dereferenced before load fixup. */
struct OpenTTDCargoServices {
	void (OPENTTD_RUST_CALL *feeder_animation)(int32_t, int32_t, int32_t, int64_t, int64_t) noexcept OPENTTD_SERVICE_DEFAULT(feeder_animation);
	const OpenTTDCompanyFinanceServices *finance;
	const OpenTTDCargoRegistryServices *registry;
	const OpenTTDIndustryResolverServices *resolver;
	void (OPENTTD_RUST_CALL *set_payment)(OpenTTDVehicle *, CargoPayment *) noexcept OPENTTD_SERVICE_DEFAULT(set_payment);
	const OpenTTDSharedServices *shared;
	const OpenTTDTownHandle *(OPENTTD_RUST_CALL *station_town)(const Station *) noexcept OPENTTD_SERVICE_DEFAULT(station_town);
	const OpenTTDStationServices *stations;
	const OpenTTDSubsidyServices *(OPENTTD_RUST_CALL *subsidies)() noexcept OPENTTD_SERVICE_DEFAULT(subsidies);
	const OpenTTDVehicleServices *vehicles;
};
#endif /* RUST_CARGO_PAYMENT_TABLE_H */
