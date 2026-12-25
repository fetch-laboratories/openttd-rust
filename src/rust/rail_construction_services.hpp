/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file rail_construction_services.hpp Native rail presentation leaves. */
static void RailDepotChanged(uint32_t tile) noexcept
{
	RustVehicleInvalidateDepotTile(TileIndex(tile));
	InvalidateWindowClassesData(WC_TRAINS_LIST, 0);
}
const OpenTTDRailConstructionServices &GetRustRailConstructionServices() noexcept
{
	static const OpenTTDRailConstructionServices services{
		.depot_changed = RailDepotChanged,
	};
	return services;
}
