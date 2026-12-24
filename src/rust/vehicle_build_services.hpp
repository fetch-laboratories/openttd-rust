/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file vehicle_build_services.hpp Native pools, specification helpers and presentation leaves. */
/* Road vehicle and aircraft construction leaves: shell allocation, and the field stores of the road vehicle's. */
static OpenTTDVehicle *VehicleConstructNewRoad(uint32_t tile) noexcept
{
	RoadVehicle *v = new RoadVehicle();
	v->SetDirection(DiagDirToDir(static_cast<DiagDirection>(Shared_road_depot_direction(tile))));
	RustVehicleSetOwner(RustVehicle(v), RustCurrentCompanyID());
	RustWriteVehicleTile(v, TileIndex(tile));
	int x = TileX(v->GetTile()) * TILE_SIZE + TILE_SIZE / 2;
	int y = TileY(v->GetTile()) * TILE_SIZE + TILE_SIZE / 2;
	RustWriteVehicleX(v, x);
	RustWriteVehicleY(v, y);
	RustWriteVehicleZ(v, SharedSlopePixelZ(x, y, true));
	RustWriteVehicleStatus(v, {VehState::Hidden, VehState::Stopped, VehState::DefaultPalette});
	return v->record;
}
static OpenTTDVehicle *VehicleConstructNewAircraft() noexcept { return (new Aircraft())->record; }
static const OpenTTDVehicleConstructServices &GetVehicleConstructServices() noexcept
{
	static const OpenTTDVehicleConstructServices services{
		.articulated = &GetRustVehicleArticulatedServices(),
		.new_road = VehicleConstructNewRoad,
		.new_aircraft = VehicleConstructNewAircraft,
	};
	return services;
}
static OpenTTDVehicle *VehicleBuildNewShip() noexcept { return (new Ship())->record; }
static void VehicleBuildPresentation(OpenTTDVehicle *record, VehicleType type) noexcept
{
	Vehicle *v = VehicleOf(record);
	RustVehicleInvalidateDepot(v);
	InvalidateWindowClassesData(GetWindowClassForVehicleType(type), 0);
	SetWindowDirty(WC_COMPANY, OpenTTDCurrentCompany());
	if (RustIsLocalCompany()) InvalidateAutoreplaceWindow(v->GetEngineType(), v->GetGroupID());
}
const OpenTTDVehicleBuildServices &GetRustVehicleBuildServices() noexcept
{
	static const OpenTTDVehicleBuildServices services{
		.refit = &GetRustVehicleRefitServices(), .mass = &GetVehicleMassServices(), .random = &GetRustRandomServices(),
		.construct = &GetVehicleConstructServices(), .rail = &GetRustRailConstructionServices(),
		.new_ship = VehicleBuildNewShip,

		.presentation = VehicleBuildPresentation,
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
