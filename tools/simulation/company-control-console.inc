/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file company-control-console.inc Native context, errors, notification order and saved keys. */
#include "company_cmd.h"
#include "vehicle-record-fixture.hpp"
#include "network/network_type.h"
#include "town.h"
#include "command-fixture.hpp"
#include "industry-pool-fixture.hpp"
#include "window_gui.h"

static bool _company_control_capture = false;
[[maybe_unused]] static bool _company_control_transfer = false; ///< Read by the original's wrapped command alone.
static std::vector<std::string_view> _company_control_events;
/** The vehicle whose seeded colour map shows where `ResetVehicleColourMap` ran, or null. */
static Vehicle *_company_control_coloured = nullptr;
#ifdef WITH_RUST
extern "C" uint8_t openttd_test_take_whole_screen_dirty();
#endif
static void CompanyControlRecord(std::string_view name, int cls = 0, int number = 0, int data = 0)
{
	/* Each notification precedes the reset: the seeded colour map is still in place. */
	if (name != "colourmap" && _company_control_coloured != nullptr && FIXTURE_FIELD(_company_control_coloured, colourmap) == PAL_NONE) FixtureAbort(__LINE__);
	_company_control_events.push_back(name);
	fmt::print(stderr, "COMPANY-CONTROL event {} {} {} {} current {} local {}\n", name, cls, number, data, _current_company.base(), _local_company.base());
}
/** The candidate marks the screen in Rust, past any wrap: record the mark before the next event, or after the last. */
static void CompanyControlScreen()
{
#ifdef WITH_RUST
	if (_company_control_capture && openttd_test_take_whole_screen_dirty() != 0) CompanyControlRecord("screen");
#endif
}
static void CompanyControlEvent(std::string_view name, int cls = 0, int number = 0, int data = 0)
{
	if (!_company_control_capture) return;
	CompanyControlScreen();
	CompanyControlRecord(name, cls, number, data);
}
/** Start to record events. */
static void CompanyControlStart()
{
#ifdef WITH_RUST
	openttd_test_take_whole_screen_dirty();
#endif
	_company_control_events.clear(); _company_control_capture = true;
}
/** Stop to record events. */
static void CompanyControlStop()
{
	CompanyControlScreen();
	_company_control_capture = false;
}
#ifndef WITH_RUST
extern "C" void __real__Z20MarkWholeScreenDirtyv();
extern "C" void __wrap__Z20MarkWholeScreenDirtyv() { CompanyControlEvent("screen"); __real__Z20MarkWholeScreenDirtyv(); }
#endif
/** The windows that notifications of company control tell, each of which records what it is told. The candidate calls them in Rust, past any wrap of the C++ functions. */
static WindowDesc _company_control_listener_desc(WDP_MANUAL, {}, 0, 0, WC_NONE, WC_NONE, WindowDefaultFlag::NoClose, {});
struct CompanyControlListener : Window {
	CompanyControlListener(WindowClass cls, WindowNumber number) : Window(_company_control_listener_desc)
	{ this->window_class = cls; this->window_number = number; }
	void OnInvalidateData(int data, bool gui_scope) override
	{
		CompanyControlEvent(gui_scope ? "gui-data" : "data", this->window_class, this->window_number, data);
	}
};
/** A construction window that records each request to close it, and stays open while events are recorded. */
static WindowDesc _company_control_construction_desc(WDP_MANUAL, {}, 0, 0, WC_NONE, WC_NONE, WindowDefaultFlag::Construction, {});
struct CompanyControlConstruction : Window {
	CompanyControlConstruction() : Window(_company_control_construction_desc) { this->window_class = WC_BUILD_VEHICLE; }
	void Close(int data) override
	{
		CompanyControlEvent("construction");
		if (!_company_control_capture) this->Window::Close(data);
	}
};
#ifndef WITH_RUST
/* The candidate runs the nested command in Rust. */
extern "C" CommandCost __real__Z19CmdChangeServiceInt10EnumBitSetI13DoCommandFlagtLS0_16EE6PoolIDIj12VehicleIDTagLj1044480ELj1048575EEtbb(DoCommandFlags, VehicleID, uint16_t, bool, bool);
extern "C" CommandCost __wrap__Z19CmdChangeServiceInt10EnumBitSetI13DoCommandFlagtLS0_16EE6PoolIDIj12VehicleIDTagLj1044480ELj1048575EEtbb(DoCommandFlags flags, VehicleID id, uint16_t interval, bool custom, bool percent)
{
	if (_company_control_transfer && flags.Test(DoCommandFlag::Bankrupt)) {
		const Vehicle *v = Vehicle::Get(id);
		if (flags != DoCommandFlags{DoCommandFlag::Execute, DoCommandFlag::Bankrupt} || custom) FixtureAbort(__LINE__);
		fmt::print(stderr, "COMPANY-CONTROL nested {} {} {} {} {} {} {}\n", id.base(), FIXTURE_GET(v, Type, type), FIXTURE_GET(v, Owner, owner).base(), flags.base(), interval, custom, percent);
	}
	return __real__Z19CmdChangeServiceInt10EnumBitSetI13DoCommandFlagtLS0_16EE6PoolIDIj12VehicleIDTagLj1044480ELj1048575EEtbb(flags, id, interval, custom, percent);
}
#endif
/** The key at `i` of the company's allow list. */
static std::string_view CompanyControlKey(const Company *c, size_t i)
{
#ifdef WITH_RUST
	return RustBytesView(CompanyMembers(c).allow_list[i]);
#else
	return c->allow_list[i];
#endif
}
static void CompanyControlInspect()
{
	for (const Company *c : Company::Iterate()) for (size_t i = 0; i < CompanyMembers(c).allow_list.size(); ++i) {
		fmt::print(stderr, "COMPANY-CONTROL key {} {} {}\n", c->index.base(), i, CompanyControlKey(c, i));
	}
}
static void CompanyControlProbe()
{
	AutoRestoreBackup<CompanyID> current(_current_company, CompanyID(0)), local(_local_company, CompanyID(0));
	SavedRandomSeeds before, after; SaveRandomSeeds(&before);
	/* `SetLocalCompany` ends with `ResetVehicleColourMap`, which the candidate runs in Rust
	 * over the pool: a vehicle seeded with a colour map, intact at every notification and
	 * reset after the call, observes it in both roles. */
	Vehicle *coloured = nullptr;
	for (Vehicle *v : Vehicle::Iterate()) { coloured = v; break; }
	if (coloured == nullptr) FixtureAbort(__LINE__);
	_company_control_coloured = coloured;
	const std::array<Window *, 7> listeners{
		new CompanyControlConstruction(),
		new CompanyControlListener(WC_SEND_NETWORK_MSG, DESTTYPE_TEAM),
		new CompanyControlListener(WC_COMPANY, 0),
		new CompanyControlListener(WC_SIGN_LIST, 0), new CompanyControlListener(WC_GOALS_LIST, 0),
		new CompanyControlListener(WC_COMPANY_COLOUR, 0), new CompanyControlListener(WC_CLIENT_LIST, 0),
	};
	for (CompanyID target : {CompanyID(0), CompanyID(1), COMPANY_SPECTATOR, COMPANY_SPECTATOR, OWNER_NONE, CompanyID(0)}) {
		bool switching = _local_company != target;
		FIXTURE_FIELD(coloured, colourmap) = 0x305;
		CompanyControlStart();
		SetLocalCompany(target);
		if (FIXTURE_FIELD(coloured, colourmap) == PAL_NONE) CompanyControlEvent("colourmap");
		CompanyControlStop();
		const std::vector<std::string_view> expected = switching ? std::vector<std::string_view>{"data", "data", "construction", "screen", "data", "data", "data", "colourmap"} : std::vector<std::string_view>{"screen", "data", "data", "data", "colourmap"};
		if (_company_control_events != expected || _current_company != target || _local_company != target) FixtureAbort(__LINE__);
		fmt::print(stderr, "COMPANY-CONTROL local {} {}\n", target.base(), switching);
	}
	_company_control_coloured = nullptr;
	const Town *town = *Towns().Iterate().begin();
	for (CompanyID observer : {CompanyID(0), COMPANY_SPECTATOR}) {
		_local_company = observer;
		for (Owner owner : {CompanyID(0), CompanyID(1), OWNER_NONE, OWNER_TOWN}) {
			auto cost = CheckOwnership(owner, town->xy);
			if (cost.Succeeded() != (owner == 0) || (!cost.Succeeded() && cost.GetErrorMessage() != STR_ERROR_OWNED_BY)) FixtureAbort(__LINE__);
			if (cost.GetErrorOwner() != (observer == 0 && owner != 0 && owner != OWNER_TOWN ? owner : INVALID_OWNER)) FixtureAbort(__LINE__);
			fmt::print(stderr, "COMPANY-CONTROL ownership {} {} {} {} {} {}\n", observer.base(), owner.base(), cost.Succeeded(), cost.GetErrorMessage(), cost.GetErrorOwner().base(), cost.GetEncodedMessage().GetDecodedString());
		}
	}
	_local_company = CompanyID(0);
	Company *company = Company::Get(_current_company);
	if (!CompanyMembers(company).allow_list.empty()) FixtureAbort(__LINE__);
	const std::string key(64, 'a'), upper(64, 'A'), missing(64, 'b'), nonhex(64, 'z');
	auto command = [&](std::string_view name, bool execute, CompanyAllowListCtrlAction action, const std::string &value, bool success, bool changed) {
		CompanyControlStart();
		auto cost = CommandProc<CMD_COMPANY_ALLOW_LIST_CTRL>::Run(execute ? DoCommandFlags{DoCommandFlag::Execute} : DoCommandFlags{}, action, value);
		CompanyControlStop();
		const std::vector<std::string_view> expected = changed ? std::vector<std::string_view>{"data"} : std::vector<std::string_view>{};
		if (cost.Succeeded() != success || _company_control_events != expected) FixtureAbort(__LINE__);
		fmt::print(stderr, "COMPANY-CONTROL allow {} {} {} {}\n", name, cost.Succeeded(), cost.GetErrorMessage(), CompanyMembers(company).allow_list.size());
	};
	_current_company = COMPANY_SPECTATOR;
	command("company", true, CALCA_ADD, key, false, false);
	_current_company = CompanyID(0);
	for (size_t size : {0U, 63U, 65U}) command("length", true, CALCA_ADD, std::string(size, 'a'), false, false);
	for (auto action : {CALCA_END, static_cast<CompanyAllowListCtrlAction>(255)}) command("action", true, action, key, false, false);
	command("test-action", false, CALCA_END, key, false, false);
	command("test-add", false, CALCA_ADD, key, true, false);
	command("add", true, CALCA_ADD, key, true, true);
	command("duplicate", true, CALCA_ADD, key, true, false);
	command("case", true, CALCA_ADD, upper, true, false);
	command("missing", true, CALCA_REMOVE, missing, true, false);
	command("test-remove", false, CALCA_REMOVE, upper, true, false);
	command("remove", true, CALCA_REMOVE, upper, true, true);
	command("remove-missing", true, CALCA_REMOVE, key, true, false);
	command("restore", true, CALCA_ADD, upper, true, true);
	command("nonhex", true, CALCA_ADD, nonhex, true, true);
	if (CompanyMembers(company).allow_list.size() != 2 || CompanyControlKey(company, 0) != upper || CompanyControlKey(company, 1) != nonhex) FixtureAbort(__LINE__);
	for (Window *w : listeners) w->Close();
	Window::DeleteClosedWindows();
	SaveRandomSeeds(&after);
	if (!SameRandom(before, after)) FixtureAbort(__LINE__);
	fmt::print(stderr, "COMPANY-CONTROL complete rng-unchanged true\n");
}
