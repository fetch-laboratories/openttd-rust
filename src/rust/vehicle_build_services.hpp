/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file vehicle_build_services.hpp Native pools, specification helpers and presentation leaves. */
static const OpenTTDVehicleConstructServices &GetVehicleConstructServices() noexcept
{
	static const OpenTTDVehicleConstructServices services{
		.articulated = &GetRustVehicleArticulatedServices(),
	};
	return services;
}
static void VehicleBuildPresentation(OpenTTDVehicle *record, uint8_t type) noexcept
{
	Vehicle *v = VehicleOf(record);
	RustVehicleInvalidateDepot(v);
	InvalidateWindowClassesData(GetWindowClassForVehicleType(VehicleType(type)), 0);
	SetWindowDirty(WC_COMPANY, OpenTTDCurrentCompany());
	if (RustIsLocalCompany()) InvalidateAutoreplaceWindow(v->GetEngineType(), v->GetGroupID());
}
const OpenTTDVehicleBuildServices &GetRustVehicleBuildServices() noexcept
{
	static const OpenTTDVehicleBuildServices services{
		.construct = &GetVehicleConstructServices(),
		.mass = &GetVehicleMassServices(),
		.presentation = VehicleBuildPresentation,
		.rail = &GetRustRailConstructionServices(),
		.refit = &GetRustVehicleRefitServices(),
	};
	return services;
}

static long VehicleCloneParseSuffix(OpenTTDByteSpan suffix) noexcept
{
	long num;
	const char *data = reinterpret_cast<const char *>(suffix.data);
	[[maybe_unused]] auto err = std::from_chars(data, data + suffix.size, num, 10).ec;
	assert(err == std::errc());
	return num;
}
const OpenTTDVehicleCloneServices &GetRustVehicleCloneServices() noexcept
{
	static const OpenTTDVehicleCloneServices services{
		.build = &GetRustVehicleBuildServices(),
		.parse_suffix = VehicleCloneParseSuffix,
	};
	return services;
}
