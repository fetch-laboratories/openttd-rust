/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/* Real facades over the Rust monitoring maps. */
#include "cargomonitor.h"
#include "vehicle-record-fixture.hpp"
#include "industry-pool-fixture.hpp"
/* Monitors change only through final deliveries. The station's loaded catchment
 * supplies the nearby industry and the always-accepted passengers. */
struct MonitorSite {
	Station *st = nullptr;
	Industry *near = nullptr; ///< First delivery-list industry accepting #accepted.
	Industry *far = nullptr; ///< An industry outside the delivery list.
	CargoType accepted = INVALID_CARGO; ///< Accepted by #near, not always accepted at #st.
	Vehicle *front = nullptr;
};
static MonitorSite FindMonitorSite(CargoType pax)
{
	MonitorSite site;
	for (Station *st : Station::Iterate()) {
		if (site.st != nullptr || !HasBit(FIXTURE_FIELD(st, always_accepted), pax)) continue;
		for (const auto &entry : FIXTURE_INDUSTRIES_NEAR(st)) {
			if (site.st != nullptr) break;
			Industry *ind = entry.industry;
			if (ind->exclusive_supplier != INVALID_OWNER) continue;
			for (const auto &a : ind->accepted) {
				if (!IsValidCargoType(a.cargo) || HasBit(FIXTURE_FIELD(st, always_accepted), a.cargo) || a.waiting != 0) continue;
				site.st = st; site.near = ind; site.accepted = a.cargo; break;
			}
		}
	}
	if (site.st == nullptr) FixtureAbort(__LINE__);
	for (Industry *ind : Industries().Iterate()) {
		bool listed = false;
		for (const auto &entry : FIXTURE_INDUSTRIES_NEAR(site.st)) listed |= entry.industry == ind;
		if (!listed) { site.far = ind; break; }
	}
	for (Vehicle *v : Vehicle::Iterate()) if (FIXTURE_GET(v, Type, type) == VEH_TRAIN && v->IsPrimaryVehicle() && FIXTURE_FIELD(v, cargo_payment) == nullptr) { site.front = v; break; }
	if (site.far == nullptr || site.front == nullptr) FixtureAbort(__LINE__);
	return site;
}
/** Deliver @a repeat final payments of @a count pieces each from one packet at the site's station. */
static void MonitorDeliver(const MonitorSite &site, CargoType cargo, Source src, uint count, uint repeat = 1)
{
	if (!FixtureCanAllocatePackets() || !FixtureCanAllocatePayment()) FixtureAbort(__LINE__);
	CargoPacket *cp = FixtureNewPacket(site.st->index, UINT16_MAX, src); FixtureLoadPacket(cp, FIXTURE_FIELD(site.st, xy));
	CargoPayment *payment = FixtureNewPayment(site.front);
#ifdef WITH_RUST
	/* CargoPayment::PayFinalDelivery, whose body is Rust's. */
	for (uint n = 0; n < repeat; ++n) openttd_rust_cargo_payment_final(CargoStorageServices(), payment, cargo, cp, count, FIXTURE_FIELD(site.st, xy).base());
#else
	for (uint n = 0; n < repeat; ++n) payment->PayFinalDelivery(cargo, cp, count, FIXTURE_FIELD(site.st, xy));
#endif
	payment->route_profit = payment->visual_profit = payment->visual_transfer = 0; FixtureDeletePayment(payment); FixtureDeletePacket(cp);
}
static bool MonitorScenario(std::span<std::string_view> args)
{
	if (args[1] == "monitors-capture") {
		if (SaveOrLoad(args[2], SLO_SAVE, DFT_GAME_FILE, NO_DIRECTORY, false) != SL_OK) FixtureAbort(__LINE__);
		fmt::print(stderr, "MONITOR captured true\n"); return true;
	}
	const CargoType pax = GetCargoTypeByLabel(CT_PASSENGERS);
	if (!IsValidCargoType(pax)) FixtureAbort(__LINE__);
	MonitorSite site = FindMonitorSite(pax);
	Station *st = site.st;
	Backup<FIXTURE_FIELD_TYPE(site.front, last_station_visited)> last(FIXTURE_FIELD(site.front, last_station_visited), FixtureRaw(st->index));
	CompanyID company = FIXTURE_GET(site.front, Owner, owner);
	auto town = EncodeCargoTownMonitor(company, pax, FIXTURE_FIELD(st, town)->index);
	Source source{FIXTURE_FIELD(st, town)->index, SourceType::Town};
	ClearCargoPickupMonitoring(); ClearCargoDeliveryMonitoring();
	Industry *i = site.near, *j = site.far;
	auto town_cargo = EncodeCargoTownMonitor(company, site.accepted, FIXTURE_FIELD(st, town)->index);
	auto industry = EncodeCargoIndustryMonitor(company, site.accepted, i->index), other = EncodeCargoIndustryMonitor(company, site.accepted, j->index);
	bool good = DecodeMonitorCompany(industry) == company && DecodeMonitorCargoType(industry) == site.accepted && DecodeMonitorIndustry(industry) == i->index && DecodeMonitorTown(town) == FIXTURE_FIELD(st, town)->index;
	good &= GetPickupAmount(town, false) == 0 && GetDeliveryAmount(town, true) == 0 && GetPickupAmount(town, true) == 0;
	/* Industry cargo reaches the listed industry only and credits the supplier's
	 * pickup; the station's remainder delivery adds zero. */
	GetPickupAmount(other, true); GetPickupAmount(town_cargo, true); GetDeliveryAmount(industry, true); GetDeliveryAmount(other, true); GetDeliveryAmount(town_cargo, true);
	MonitorDeliver(site, site.accepted, {j->index, SourceType::Industry}, 5);
	good &= GetPickupAmount(other, true) == 5 && GetDeliveryAmount(industry, true) == 5 && GetDeliveryAmount(town_cargo, true) == 5 && GetDeliveryAmount(other, true) == 0;
	/* A town source has no industry pickup in the industry delivery. */
	MonitorDeliver(site, site.accepted, source, 7);
	good &= GetPickupAmount(town_cargo, true) == 0 && GetPickupAmount(other, true) == 0 && GetDeliveryAmount(industry, true) == 7 && GetDeliveryAmount(town_cargo, true) == 7 && GetDeliveryAmount(other, false) == 0;
	/* Always-accepted passengers credit the town pickup, unless the source is invalid or not a town. */
	GetPickupAmount(town, true); GetDeliveryAmount(town, true);
	MonitorDeliver(site, pax, source, 9);
	good &= GetPickupAmount(town, true) == 9 && GetDeliveryAmount(town, true) == 9 && GetDeliveryAmount(industry, true) == 0;
	for (Source src : {Source{Source::Invalid, SourceType::Town}, Source{FIXTURE_FIELD(st, town)->index, SourceType::Headquarters}}) {
		MonitorDeliver(site, pax, src, 9);
		good &= GetPickupAmount(town, true) == 0 && GetDeliveryAmount(town, true) == 9 && GetDeliveryAmount(industry, true) == 0;
	}
	/* Accumulated full packets saturate both maps at INT32_MAX: 32768 * 65535 + 32768 == INT32_MAX + 1. */
	MonitorDeliver(site, pax, source, UINT16_MAX, 32768);
	MonitorDeliver(site, pax, source, 32768);
	good &= GetPickupAmount(town, false) == INT32_MAX && GetDeliveryAmount(town, false) == INT32_MAX;
	GetPickupAmount(other, false); GetPickupAmount(town_cargo, false); GetDeliveryAmount(industry, false); GetDeliveryAmount(town_cargo, false);
	last.Restore();
	InitializeEconomy();
	fmt::print(stderr, "MONITOR controls {}\n", good);
	if (!good) FixtureAbort(__LINE__);
	return true;
}
