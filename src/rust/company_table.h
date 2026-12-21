/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file company_table.h The company and finance service tables C++ fills for Rust; only the C++ that fills or calls them includes this header. */
#ifndef RUST_COMPANY_TABLE_H
#define RUST_COMPANY_TABLE_H
#include "company_ffi.h"
#include "service_defaults.hpp"
/** The finance services the money paths of other owners share. */
struct OpenTTDCompanyFinanceServices {
	void (OPENTTD_RUST_CALL *set_current_company)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_current_company);
	bool (OPENTTD_RUST_CALL *networking)() noexcept OPENTTD_SERVICE_DEFAULT(networking);
	CompanyFinances * (OPENTTD_RUST_CALL *company_finances)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(company_finances); ///< Null for an invalid ID.
	CompanyFinances * (OPENTTD_RUST_CALL *company_get_finances)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(company_get_finances); ///< Company::Get: asserts the ID is below the pool's first unused index.
	void (OPENTTD_RUST_CALL *invalidate_company_windows)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(invalidate_company_windows);
};

/**
 * The tables and the native callees of the company bodies. Every service is a typed
 * noexcept C++ call; environmental failures terminate inside it. Services that
 * reenter or delete (delete_*, allocate_company) run after Rust has ended
 * every raw field access they may invalidate. A slot that takes a company takes the
 * live Company the Rust caller resolved.
 */
struct OpenTTDCompanyServices {
	const OpenTTDCommandCostServices *cost;
	const OpenTTDCompanyFinanceServices *finance;
	const OpenTTDCompanyIdentityServices *identity;
	const OpenTTDSharedServices *shared;
	const OpenTTDEngineServices *(OPENTTD_RUST_CALL *engines)() noexcept OPENTTD_SERVICE_DEFAULT(engines);
	const OpenTTDObjectivesServices &(*objectives)() noexcept OPENTTD_SERVICE_DEFAULT(objectives);
	const OpenTTDSettingServices &(*settings)() noexcept OPENTTD_SERVICE_DEFAULT(settings);
	const OpenTTDSignServices &(*signs)() noexcept OPENTTD_SERVICE_DEFAULT(signs);
	const OpenTTDStationLifecycleServices *(OPENTTD_RUST_CALL *station_lifecycle)() noexcept OPENTTD_SERVICE_DEFAULT(station_lifecycle);
	const OpenTTDSubsidyServices *(OPENTTD_RUST_CALL *subsidies)() noexcept OPENTTD_SERVICE_DEFAULT(subsidies);
	Company *(OPENTTD_RUST_CALL *allocate_company)(uint8_t, bool) noexcept OPENTTD_SERVICE_DEFAULT(allocate_company);
	bool (OPENTTD_RUST_CALL *allow_list_add)(Company *, OpenTTDByteSpan) noexcept OPENTTD_SERVICE_DEFAULT(allow_list_add);
	bool (OPENTTD_RUST_CALL *allow_list_remove)(Company *, OpenTTDByteSpan) noexcept OPENTTD_SERVICE_DEFAULT(allow_list_remove);
	bool (OPENTTD_RUST_CALL *can_allocate_company)() noexcept OPENTTD_SERVICE_DEFAULT(can_allocate_company);
	void (OPENTTD_RUST_CALL *change_window_owner)(uint8_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(change_window_owner);
	void (OPENTTD_RUST_CALL *close_company_windows)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(close_company_windows);
	void (OPENTTD_RUST_CALL *close_construction_windows)() noexcept OPENTTD_SERVICE_DEFAULT(close_construction_windows);
	void (OPENTTD_RUST_CALL *company_admin_remove)(uint8_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(company_admin_remove);
	size_t (OPENTTD_RUST_CALL *company_count)() noexcept OPENTTD_SERVICE_DEFAULT(company_count);
	void (OPENTTD_RUST_CALL *delete_company)(Company *) noexcept OPENTTD_SERVICE_DEFAULT(delete_company);
	void (OPENTTD_RUST_CALL *delete_goal)(Goal *) noexcept OPENTTD_SERVICE_DEFAULT(delete_goal);
	void (OPENTTD_RUST_CALL *delete_story_page)(StoryPage *) noexcept OPENTTD_SERVICE_DEFAULT(delete_story_page);
	uint16_t (OPENTTD_RUST_CALL *draw_string_company_colour)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(draw_string_company_colour);
	void *(OPENTTD_RUST_CALL *group_all)(Company *, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(group_all);
	void *(OPENTTD_RUST_CALL *group_default)(Company *, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(group_default);
	uint32_t *(OPENTTD_RUST_CALL *location_of_hq)(Company *) noexcept OPENTTD_SERVICE_DEFAULT(location_of_hq);
	void (OPENTTD_RUST_CALL *network_admin_company_new)(Company *) noexcept OPENTTD_SERVICE_DEFAULT(network_admin_company_new);
	void (OPENTTD_RUST_CALL *network_clients_to_spectators)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(network_clients_to_spectators);
	bool (OPENTTD_RUST_CALL *network_server)() noexcept OPENTTD_SERVICE_DEFAULT(network_server);
	bool (OPENTTD_RUST_CALL *new_competitor_timeout_has_fired)() noexcept OPENTTD_SERVICE_DEFAULT(new_competitor_timeout_has_fired);
	void (OPENTTD_RUST_CALL *new_competitor_timeout_reset)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(new_competitor_timeout_reset);
	OpenTTDCompanyPoolCursor (OPENTTD_RUST_CALL *next_goal)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(next_goal);
	OpenTTDCompanyPoolCursor (OPENTTD_RUST_CALL *next_sign)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(next_sign);
	OpenTTDCompanyPoolCursor (OPENTTD_RUST_CALL *next_story_page)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(next_story_page);
	OpenTTDCompanyPoolCursor (OPENTTD_RUST_CALL *next_waypoint)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(next_waypoint);
	bool (OPENTTD_RUST_CALL *parse_company_manager_face)(Company *) noexcept OPENTTD_SERVICE_DEFAULT(parse_company_manager_face);
	void (OPENTTD_RUST_CALL *release_free_group)(Company *, uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(release_free_group);
	void (OPENTTD_RUST_CALL *send_company_manager_face)(Company *) noexcept OPENTTD_SERVICE_DEFAULT(send_company_manager_face);
	void (OPENTTD_RUST_CALL *set_avail_railtypes)(Company *, uint64_t) noexcept OPENTTD_SERVICE_DEFAULT(set_avail_railtypes);
	void (OPENTTD_RUST_CALL *set_avail_roadtypes)(Company *, uint64_t) noexcept OPENTTD_SERVICE_DEFAULT(set_avail_roadtypes);
	void (OPENTTD_RUST_CALL *set_default_company_settings)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_default_company_settings);
	void (OPENTTD_RUST_CALL *set_inaugurated_year)(Company *, int32_t) noexcept OPENTTD_SERVICE_DEFAULT(set_inaugurated_year);
	void (OPENTTD_RUST_CALL *set_inaugurated_year_calendar)(Company *, int32_t) noexcept OPENTTD_SERVICE_DEFAULT(set_inaugurated_year_calendar);
	void (OPENTTD_RUST_CALL *set_unitnumber)(OpenTTDVehicle *, uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(set_unitnumber);
	void (OPENTTD_RUST_CALL *show_buy_company_dialog)(uint8_t, bool) noexcept OPENTTD_SERVICE_DEFAULT(show_buy_company_dialog);
	void (OPENTTD_RUST_CALL *show_company_finances)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(show_company_finances);
	void (OPENTTD_RUST_CALL *snd_play_fx)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(snd_play_fx);
	void (OPENTTD_RUST_CALL *sync_company_settings)() noexcept OPENTTD_SERVICE_DEFAULT(sync_company_settings);
	uint16_t (OPENTTD_RUST_CALL *use_free_group)(Company *) noexcept OPENTTD_SERVICE_DEFAULT(use_free_group);
	uint16_t (OPENTTD_RUST_CALL *use_free_unit)(Company *, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(use_free_unit);
};
#endif /* RUST_COMPANY_TABLE_H */
