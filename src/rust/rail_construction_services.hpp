/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file rail_construction_services.hpp Native rail shell allocation, field stores and presentation leaves. */

/* Original `CmdBuildRailWagon` statements from the allocation through the sprite
 * cache, in source order; Rust draws the random bits that follow. */
static void *RailNewWagon(uint32_t tile_index, const OpenTTDEngine *engine) noexcept
{
	const Engine *e = EngineOf(engine);
	const RailVehicleInfo *rvi = &e->VehInfo<RailVehicleInfo>();
	TileIndex tile(tile_index);
	Train *v = new Train();
	v->Record().spritenum = rvi->image_index;

	RustVehicleSetEngine(RustVehicle(v), e->index.base());
	RustGroundSetFirstEngine(&v->gcache, EngineID::Invalid()); // needs to be set before first callback

	DiagDirection dir = RustRailDepotDirection(tile.base());

	v->SetDirection(DiagDirToDir(dir));
	RustWriteVehicleTile(v, tile);

	int x = TileX(tile) * TILE_SIZE | _vehicle_initial_x_fract[dir];
	int y = TileY(tile) * TILE_SIZE | _vehicle_initial_y_fract[dir];

	RustWriteVehicleX(v, x);
	RustWriteVehicleY(v, y);
	RustWriteVehicleZ(v, SharedSlopePixelZ(x, y, true));
	RustVehicleSetOwner(RustVehicle(v), RustCurrentCompanyID());
	v->SetTrack(TRACK_BIT_DEPOT);
	RustWriteVehicleStatus(v, {VehState::Hidden, VehState::DefaultPalette});

	v->SetWagon();

	v->SetFreeWagon();
	RustVehicleInvalidateDepot(v);

	v->Record().cargo_type = RustEngineDefaultCargo(engine);
	assert(IsValidCargoType(v->Record().cargo_type));
	RustVehicleSetCargoCap(RustVehicle(v), RustEngineRailCapacity(engine));
	v->Record().refit_cap = 0;

	v->SetRailTypes(RailTypes{RustEngineRailTypes(e)});

	v->SetDateOfLastService(TimerGameEconomy::date);
	v->SetDateOfLastServiceNewGRF(TimerGameCalendar::date);
	v->SetBuildYear(TimerGameCalendar::year);
	RustWriteVehicleSpriteSequence(v, SPR_IMG_QUERY);
	return v;
}
/* Original `CmdBuildRailVehicle` statements through the sprite cache. */
static void *RailNewEngine(uint32_t tile_index, const OpenTTDEngine *engine) noexcept
{
	const Engine *e = EngineOf(engine);
	const RailVehicleInfo *rvi = &e->VehInfo<RailVehicleInfo>();
	TileIndex tile(tile_index);
	DiagDirection dir = RustRailDepotDirection(tile.base());
	int x = TileX(tile) * TILE_SIZE + _vehicle_initial_x_fract[dir];
	int y = TileY(tile) * TILE_SIZE + _vehicle_initial_y_fract[dir];

	Train *v = new Train();
	v->SetDirection(DiagDirToDir(dir));
	RustWriteVehicleTile(v, tile);
	RustVehicleSetOwner(RustVehicle(v), RustCurrentCompanyID());
	RustWriteVehicleX(v, x);
	RustWriteVehicleY(v, y);
	RustWriteVehicleZ(v, SharedSlopePixelZ(x, y, true));
	v->SetTrack(TRACK_BIT_DEPOT);
	RustWriteVehicleStatus(v, {VehState::Hidden, VehState::Stopped, VehState::DefaultPalette});
	v->Record().spritenum = rvi->image_index;
	v->Record().cargo_type = RustEngineDefaultCargo(engine);
	assert(IsValidCargoType(v->Record().cargo_type));
	RustVehicleSetCargoCap(RustVehicle(v), RustEngineRailCapacity(engine));
	v->Record().refit_cap = 0;
	v->SetLastStationVisited(StationID::Invalid());
	v->SetLastLoadingStation(StationID::Invalid());

	RustVehicleSetEngine(RustVehicle(v), e->index.base());
	RustGroundSetFirstEngine(&v->gcache, EngineID::Invalid()); // needs to be set before first callback

	v->Record().reliability = e->Record().reliability;
	v->Record().reliability_spd_dec = e->Record().reliability_spd_dec;
	return v;
}
static void RailEngineDates(void *shell, const OpenTTDEngine *engine) noexcept
{
	Train *v = static_cast<Train *>(shell);
	const Engine *e = EngineOf(engine);

	v->SetRailTypes(RailTypes{RustEngineRailTypes(e)});

	v->SetServiceInterval(Company::Get(_current_company)->settings.vehicle.servint_trains);
	v->SetDateOfLastService(TimerGameEconomy::date);
	v->SetDateOfLastServiceNewGRF(TimerGameCalendar::date);
	v->SetBuildYear(TimerGameCalendar::year);
	RustWriteVehicleSpriteSequence(v, SPR_IMG_QUERY);
}
/* Original `AddRearEngineToMultiheadedTrain` statements through the sprite cache,
 * including the front's `Money` value halving. */
static void *RailNewRear(void *front) noexcept
{
	Train *v = static_cast<Train *>(front);
	Train *u = new Train();
	v->SetValue(v->GetValue() >> 1);
	u->SetValue(v->GetValue());
	u->SetDirection(v->GetDirection());
	RustVehicleSetOwner(RustVehicle(u), RustVehicleOwner(v));
	RustWriteVehicleTile(u, v->GetTile());
	RustWriteVehicleX(u, v->Record().x_pos);
	RustWriteVehicleY(u, v->Record().y_pos);
	RustWriteVehicleZ(u, v->Record().z_pos);
	u->SetTrack(TRACK_BIT_DEPOT);
	RustWriteVehicleStatus(u, v->GetVehStatus());
	u->SetVehStatus(u->GetVehStatus().Reset(VehState::Stopped));
	u->Record().spritenum = v->Record().spritenum + 1;
	u->Record().cargo_type = v->Record().cargo_type;
	u->Record().cargo_subtype = v->Record().cargo_subtype;
	u->Record().cargo_cap = v->Record().cargo_cap;
	u->Record().refit_cap = v->Record().refit_cap;
	u->SetRailTypes(RailTypes{RustTrainRailTypes(v)});
	RustVehicleSetEngine(RustVehicle(u), RustVehicleEngineID(v));
	u->SetDateOfLastService(v->GetDateOfLastService());
	u->SetDateOfLastServiceNewGRF(v->GetDateOfLastServiceNewGRF());
	u->SetBuildYear(v->GetBuildYear());
	RustWriteVehicleSpriteSequence(u, SPR_IMG_QUERY);
	return u;
}
static void RailCompanyDirty() noexcept { SetWindowDirty(WC_COMPANY, OpenTTDCurrentCompany()); }
static void RailDepotChanged(uint32_t tile) noexcept
{
	RustVehicleInvalidateDepotTile(TileIndex(tile));
	InvalidateWindowClassesData(WC_TRAINS_LIST, 0);
}
const OpenTTDRailConstructionServices &GetRustRailConstructionServices() noexcept
{
	static const OpenTTDRailConstructionServices services{
		.train_if_valid = RustTrainGetIfValid,
		.new_wagon = RailNewWagon,
		.new_engine = RailNewEngine,
		.engine_dates = RailEngineDates,
		.new_rear = RailNewRear,
		.invalidate_grf = RustOpaqueVehicleInvoke<RustVehicleInvalidateNewGRFCache>,
		.use_unit = RustOpaqueVehicleInvoke<RustVehicleUseUnitNumber, uint16_t>,
		.release_unit = RustOpaqueVehicleInvoke<RustVehicleReleaseUnitNumber>,
		.company_dirty = RailCompanyDirty,
		.depot_changed = RailDepotChanged,
	};
	return services;
}
