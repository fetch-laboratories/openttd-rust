/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_instance.cpp Implementation of ScriptInstance. */

#include "../stdafx.h"

#include <queue>

#include "../debug.h"
#include "../saveload/saveload.h"

#include "../script/squirrel_class.hpp"
#include "../script/squirrel_std.hpp"

#include "script_fatalerror.hpp"
#include "script_info.hpp"
#include "script_instance.hpp"

#include "api/script_controller.hpp"
#include "api/script_error.hpp"
#include "api/script_event.hpp"
#include "api/script_log.hpp"

#include "../company_base.h"
#include "../company_type.h"
#include "../fileio_func.h"
#include "../goal_type.h"
#include "../league_type.h"
#include "../signs_type.h"
#include "../story_type.h"
#include "../misc/endian_buffer.hpp"
#include "../rust/command_cost_services.h"
#include "../rust/command_services_ffi.h"
#include "../rust/company_adapter.h"
#include "../rust/script_host_table.h"
#include "../rust/script_instance_table.h"
#include "../rust/world_generation_ffi.h"
#include "../ai/ai_info.hpp"
#include "../ai/ai_instance.hpp"
#include "../game/game_info.hpp"
#include "../game/game_instance.hpp"
#include "script_scanner.hpp"
#include "../rust/service_table_check.hpp"
#include "abi-visit-OpenTTDScriptInstanceServices.hpp"

#include "../safeguards.h"

const OpenTTDScriptHostServices &GetRustScriptHostServices() noexcept
{
	static const OpenTTDScriptHostServices services{
		.command = &GetRustCommandServices(),
	};
	return services;
}

/* script_error.rs mirrors these error values. */
static_assert(ScriptError::ERR_NONE == 0 && ScriptError::ERR_UNKNOWN == 1 && ScriptError::ERR_PRECONDITION_FAILED == 2 && ScriptError::ERR_PRECONDITION_INVALID_COMPANY == 4 && ScriptError::ERR_NEWGRF_SUPPLIED_ERROR == 5);

/**
 * Run a VM frame for a Rust core: what it raises goes to the core's caller's exception slot.
 * @param unwind The caller's exception slot.
 * @param frame The frame.
 * @return Whether it returned without raising.
 */
template <typename F>
static bool RustScriptLeaf(ScriptUnwind *unwind, F &&frame) noexcept
{
	try {
		frame();
	} catch (...) {
		*reinterpret_cast<std::exception_ptr *>(unwind) = std::current_exception();
		return false;
	}
	return true;
}

/**
 * `std::make_unique<T>()` of an instance for a Rust core: the new instance's host, which the
 * core's slot owns until its `instance_delete`, or nullptr when the construction raised.
 * @param unwind The caller's exception slot.
 * @return The host.
 */
template <typename T>
static OpenTTDScriptHost *RustNewInstance(ScriptUnwind *unwind) noexcept
{
	OpenTTDScriptHost *host = nullptr;
	RustScriptLeaf(unwind, [&] { host = &(new T())->GetStorage(); });
	return host;
}

/** The VM statements of the instance's bodies that Rust owns. */
struct RustScriptInstanceFrames {
	/**
	 * Suspend script: the first statement of `ScriptInstance::Pause`.
	 * @param instance The instance.
	 * @param ops The opcodes to take: `script_max_opcode_till_suspend`.
	 */
	static void DecreaseOps(ScriptInstance &instance, uint32_t ops)
	{
		Squirrel::DecreaseOps(instance.engine->GetVM(), ops);
	}
};

/* Each frame is the original's own statement over the VM or the script save stream, which no Rust port has. */
static const OpenTTDScriptInstanceServices _rust_script_instance_services{
	.companies = GetRustCompanyServices,
	.scanner = GetRustScriptScannerServices,
	.world = GetRustWorldServices,

	.ai_initialize = [](ScriptUnwind *unwind, OpenTTDScriptHost *host, OpenTTDScriptInfo *info) noexcept { return RustScriptLeaf(unwind, [=] { static_cast<AIInstance *>(host->instance)->Initialize(static_cast<AIInfo *>(info->shell)); }); },
	.ai_new = RustNewInstance<AIInstance>,
	.collect_garbage = [](ScriptUnwind *unwind, OpenTTDScriptHost *host) noexcept { return RustScriptLeaf(unwind, [=] { host->instance->CollectGarbage(); }); },
	.company_pool_size = []() noexcept { return Company::GetPoolSize(); },
	.decrease_ops = [](OpenTTDScriptHost *host, uint32_t ops) noexcept { RustScriptInstanceFrames::DecreaseOps(*host->instance, ops); },
	.game_initialize = [](ScriptUnwind *unwind, OpenTTDScriptHost *host, OpenTTDScriptInfo *info) noexcept { return RustScriptLeaf(unwind, [=] { static_cast<GameInstance *>(host->instance)->Initialize(static_cast<GameInfo *>(info->shell)); }); },
	.game_loop = [](ScriptUnwind *unwind, OpenTTDScriptHost *host) noexcept { return RustScriptLeaf(unwind, [=] { host->instance->GameLoop(); }); },
	.game_new = RustNewInstance<GameInstance>,
	.instance_delete = [](OpenTTDScriptHost *host) noexcept { delete host->instance; },
	.load_on_stack = [](ScriptUnwind *unwind, OpenTTDScriptHost *host, OpenTTDScriptData *data) noexcept { return RustScriptLeaf(unwind, [=] { host->instance->LoadOnStack(reinterpret_cast<ScriptInstance::ScriptData *>(data)); }); },
	.save = [](ScriptUnwind *unwind, OpenTTDScriptHost *host) noexcept { return RustScriptLeaf(unwind, [=] { host->instance->Save(); }); },
	.save_empty = [](ScriptUnwind *unwind) noexcept { return RustScriptLeaf(unwind, [] { ScriptInstance::SaveEmpty(); }); },
};
[[maybe_unused]] static const bool _rust_script_instance_bound = (openttd_rust_script_instance_bind(&_rust_script_instance_services), true);

const OpenTTDScriptInstanceServices &GetRustScriptInstanceServices() noexcept
{
	return _rust_script_instance_services;
}

bool CheckAbi_script_instance() { return AbiServicesComplete(_rust_script_instance_services); }

/**
 * Callback called by squirrel when a script uses "print" and for error messages.
 * @param error_msg Is this an error message?
 * @param message The actual message text.
 */
static void PrintFunc(bool error_msg, std::string_view message)
{
	/* Convert to OpenTTD internal capable string */
	ScriptController::Print(error_msg, std::string{message});
}

void ScriptInstance::HostDeleter::operator()(OpenTTDScriptHost *host) const
{
	/* ScriptStorage::~ScriptStorage is defaulted: its ScriptEventQueue releases the events
	 * still queued in the order the platform's std::queue destructor destroys them, before
	 * the members declared ahead of it (the command data and callback values), and after
	 * `log_data`, declared after it. Free the log, move the events into such a queue, which
	 * adds a reference to each, release the reference the Rust queue held, let the queue go
	 * out of scope, then free the owner. */
	openttd_rust_script_host_release_log(host);
	{
		std::queue<ScriptObjectRef<ScriptEvent>> event_queue;
		while (ScriptEvent *event = openttd_rust_script_event_pop(host)) {
			event_queue.emplace(event);
			event->Release();
		}
	}
	openttd_rust_script_host_free(host);
}

ScriptInstance::ScriptInstance(std::string_view api_name)
{
	this->host.reset(openttd_rust_script_host_new(this));
	this->engine = std::make_unique<Squirrel>(api_name);
	this->engine->SetPrintFunction(&PrintFunc);
}

void ScriptInstance::Initialize(const std::string &main_script, const std::string &instance_name, CompanyID company)
{
	ScriptObject::ActiveInstance active(*this);

	this->controller = std::make_unique<ScriptController>(company);

	/* Register the API functions and classes */
	this->engine->SetGlobalPointer(this->engine.get());
	this->RegisterAPI();
	if (this->IsDead()) {
		/* Failed to register API; a message has already been logged. */
		return;
	}

	try {
		ScriptObject::DisableDoCommandScope disabler{};
		/* Load and execute the script for this script */
		if (main_script == "%_dummy") {
			this->LoadDummyScript();
		} else if (!this->engine->LoadScript(main_script) || this->engine->IsSuspended()) {
			if (this->engine->IsSuspended()) ScriptLog::Error("This script took too long to load script. AI is not started.");
			this->Died();
			return;
		}

		/* Create the main-class */
		this->instance = std::make_unique<SQObject>();
		if (!this->engine->CreateClassInstance(instance_name, this->controller.get(), this->instance.get())) {
			/* If CreateClassInstance has returned false instance has not been
			 * registered with squirrel, so avoid trying to Release it by clearing it now */
			this->instance.reset();
			this->Died();
			return;
		}
	} catch (Script_FatalError &e) {
		this->host->is_dead = true;
		this->engine->ThrowError(e.GetErrorMessage());
		this->engine->ResumeError();
		this->Died();
	}
}

void ScriptInstance::RegisterAPI()
{
	squirrel_register_std(*this->engine);
}

bool ScriptInstance::LoadCompatibilityScript(std::string_view api_version, Subdirectory dir)
{
	std::string script_name = fmt::format("compat_{}.nut", api_version);

	for (Searchpath sp : _valid_searchpaths) {
		std::string buf = FioGetDirectory(sp, dir);
		buf += script_name;
		if (!FileExists(buf)) continue;

		if (this->engine->LoadScript(buf)) return true;

		ScriptLog::Error(fmt::format("Failed to load API compatibility script for {}", api_version));
		Debug(script, 0, "Error compiling / running API compatibility script: {}", buf);
		return false;
	}

	ScriptLog::Warning(fmt::format("API compatibility script for {} not found", api_version));
	return true;
}

bool ScriptInstance::LoadCompatibilityScripts(Subdirectory dir, std::span<const std::string_view> api_versions)
{
	/* Don't try to load compatibility scripts for the current version. */
	if (this->api_version == api_versions.back()) return true;

	ScriptLog::Info(fmt::format("Downgrading API to be compatible with version {}", this->api_version));

	HSQUIRRELVM vm = this->engine->GetVM();
	sq_pushroottable(vm);
	sq_pushstring(vm, "CompatScriptRootTable");
	sq_pushroottable(vm);
	sq_newslot(vm, -3, SQFalse);
	sq_pop(vm, 1);

	/* Downgrade the API till we are the same version as the script. The last
	 * entry in the list is always the current version, so skip that one. */
	for (auto it = std::rbegin(api_versions) + 1; it != std::rend(api_versions); ++it) {
		if (!this->LoadCompatibilityScript(*it, dir)) return false;

		if (*it == this->api_version) break;
	}

	sq_pushroottable(vm);
	sq_pushstring(vm, "CompatScriptRootTable");
	sq_deleteslot(vm, -2, SQFalse);
	sq_pop(vm, 1);

	return true;
}

ScriptInstance::~ScriptInstance()
{
	ScriptObject::ActiveInstance active(*this);
	this->host->in_shutdown = true;

	if (instance != nullptr) this->engine->ReleaseObject(this->instance.get());

	/* Engine must be reset explicitly in scope of the active instance. */
	this->engine.reset();
}

void ScriptInstance::Continue()
{
	openttd_rust_script_continue(this->host.get());
}

void ScriptInstance::Died()
{
	Debug(script, 0, "The script died unexpectedly.");
	this->host->is_dead = true;
	this->host->in_shutdown = true;

	this->last_allocated_memory = this->GetAllocatedMemory(); // Update cache

	if (this->instance != nullptr) this->engine->ReleaseObject(this->instance.get());
	this->engine.reset();
	this->instance.reset();
}

void ScriptInstance::GameLoop()
{
	ScriptObject::ActiveInstance active(*this);

	if (this->IsDead()) return;
	if (this->engine->HasScriptCrashed()) {
		/* The script crashed during saving, kill it here. */
		this->Died();
		return;
	}
	OpenTTDScriptStep step = openttd_rust_script_loop(this->host.get(), &GetRustScriptHostServices());

	/* If there is a callback to call, call that first */
	if (step == OpenTTDScriptStep::Callback || step == OpenTTDScriptStep::PopCallback) {
		if (step == OpenTTDScriptStep::PopCallback) {
			sq_poptop(this->engine->GetVM());
			this->host->is_save_data_on_stack = false;
		}
		try {
			reinterpret_cast<Script_SuspendCallbackProc *>(this->host->callback)(*this);
		} catch (Script_Suspend &e) {
			openttd_rust_script_suspend(this->host.get(), e.GetSuspendTime(), reinterpret_cast<ScriptCallback *>(e.GetSuspendCallback()));
			return;
		}
		step = openttd_rust_script_callback_done(this->host.get());
	}
	if (step == OpenTTDScriptStep::Idle) return;

	if (step == OpenTTDScriptStep::Start) {
		try {
			{
				ScriptObject::DisableDoCommandScope disabler{};
				/* Run the constructor if it exists. Don't allow any DoCommands in it. */
				if (this->engine->MethodExists(*this->instance, "constructor")) {
					if (!this->engine->CallMethod(*this->instance, "constructor", MAX_CONSTRUCTOR_OPS) || this->engine->IsSuspended()) {
						if (this->engine->IsSuspended()) ScriptLog::Error("This script took too long to initialize. Script is not started.");
						this->Died();
						return;
					}
				}
				if (!this->CallLoad() || this->engine->IsSuspended()) {
					if (this->engine->IsSuspended()) ScriptLog::Error("This script took too long in the Load function. Script is not started.");
					this->Died();
					return;
				}
			}
			/* Start the script by calling Start() */
			if (!this->engine->CallMethod(*this->instance, "Start",  _settings_game.script.script_max_opcode_till_suspend) || !this->engine->IsSuspended()) this->Died();
		} catch (Script_Suspend &e) {
			openttd_rust_script_suspend(this->host.get(), e.GetSuspendTime(), reinterpret_cast<ScriptCallback *>(e.GetSuspendCallback()));
		} catch (Script_FatalError &e) {
			this->host->is_dead = true;
			this->engine->ThrowError(e.GetErrorMessage());
			this->engine->ResumeError();
			this->Died();
		}

		this->host->is_started = true;
		return;
	}
	if (step == OpenTTDScriptStep::PopResume) {
		sq_poptop(this->engine->GetVM());
		this->host->is_save_data_on_stack = false;
	}

	/* Continue the VM */
	try {
		if (!this->engine->Resume(_settings_game.script.script_max_opcode_till_suspend)) this->Died();
	} catch (Script_Suspend &e) {
		openttd_rust_script_suspend(this->host.get(), e.GetSuspendTime(), reinterpret_cast<ScriptCallback *>(e.GetSuspendCallback()));
	} catch (Script_FatalError &e) {
		this->host->is_dead = true;
		this->engine->ThrowError(e.GetErrorMessage());
		this->engine->ResumeError();
		this->Died();
	}
}

void ScriptInstance::CollectGarbage()
{
	ScriptObject::ActiveInstance active(*this);
	this->engine->CollectGarbage();
}

/* static */ void ScriptInstance::DoCommandReturn(ScriptInstance &instance)
{
	instance.engine->InsertResult(ScriptObject::GetLastCommandRes());
}

/* static */ void ScriptInstance::DoCommandReturnVehicleID(ScriptInstance &instance)
{
	instance.engine->InsertResult(EndianBufferReader::ToValue<VehicleID>(ScriptObject::GetLastCommandResData()));
}

/* static */ void ScriptInstance::DoCommandReturnSignID(ScriptInstance &instance)
{
	instance.engine->InsertResult(EndianBufferReader::ToValue<SignID>(ScriptObject::GetLastCommandResData()));
}

/* static */ void ScriptInstance::DoCommandReturnGroupID(ScriptInstance &instance)
{
	instance.engine->InsertResult(EndianBufferReader::ToValue<GroupID>(ScriptObject::GetLastCommandResData()));
}

/* static */ void ScriptInstance::DoCommandReturnGoalID(ScriptInstance &instance)
{
	instance.engine->InsertResult(EndianBufferReader::ToValue<GoalID>(ScriptObject::GetLastCommandResData()));
}

/* static */ void ScriptInstance::DoCommandReturnStoryPageID(ScriptInstance &instance)
{
	instance.engine->InsertResult(EndianBufferReader::ToValue<StoryPageID>(ScriptObject::GetLastCommandResData()));
}

/* static */ void ScriptInstance::DoCommandReturnStoryPageElementID(ScriptInstance &instance)
{
	instance.engine->InsertResult(EndianBufferReader::ToValue<StoryPageElementID>(ScriptObject::GetLastCommandResData()));
}

/* static */ void ScriptInstance::DoCommandReturnLeagueTableElementID(ScriptInstance &instance)
{
	instance.engine->InsertResult(EndianBufferReader::ToValue<LeagueTableElementID>(ScriptObject::GetLastCommandResData()));
}

/* static */ void ScriptInstance::DoCommandReturnLeagueTableID(ScriptInstance &instance)
{
	instance.engine->InsertResult(EndianBufferReader::ToValue<LeagueTableID>(ScriptObject::GetLastCommandResData()));
}


OpenTTDScriptHost &ScriptInstance::GetStorage()
{
	assert(this->host != nullptr);
	return *this->host;
}

ScriptLogTypes::LogData ScriptInstance::GetLogData()
{
	return {this->host->log_data, this->host->log_data_size};
}

/*
 * All data is stored in the following format:
 * First 1 byte indicating if there is a data blob at all.
 * 1 byte indicating the type of data.
 * The data itself, this differs per type:
 *  - integer: a binary representation of the integer (int32_t).
 *  - string:  First one byte with the string length, then a 0-terminated char
 *             array. The string can't be longer than 255 bytes (including
 *             terminating '\0').
 *  - array:   All data-elements of the array are saved recursive in this
 *             format, and ended with an element of the type
 *             SQSL_ARRAY_TABLE_END.
 *  - table:   All key/value pairs are saved in this format (first key 1, then
 *             value 1, then key 2, etc.). All keys and values can have an
 *             arbitrary type (as long as it is supported by the save function
 *             of course). The table is ended with an element of the type
 *             SQSL_ARRAY_TABLE_END.
 *  - bool:    A single byte with value 1 representing true and 0 false.
 *  - null:    No data.
 */

static uint8_t _script_sl_byte; ///< Used as source/target by the script saveload code to store/load a single byte.

/** SaveLoad array that saves/loads exactly one byte. */
static const SaveLoad _script_byte[] = {
	SLEG_VAR("type", _script_sl_byte, SLE_UINT8),
};

/* static */ bool ScriptInstance::SaveObject(HSQUIRRELVM vm, SQInteger index, int max_depth, bool test)
{
	if (max_depth == 0) {
		ScriptLog::Error("Savedata can only be nested to 25 deep. No data saved."); // SQUIRREL_MAX_DEPTH = 25
		return false;
	}

	switch (sq_gettype(vm, index)) {
		case OT_INTEGER: {
			if (!test) {
				_script_sl_byte = SQSL_INT;
				SlObject(nullptr, _script_byte);
			}
			SQInteger res;
			sq_getinteger(vm, index, &res);
			if (!test) {
				int64_t value = (int64_t)res;
				SlCopy(&value, 1, SLE_INT64);
			}
			return true;
		}

		case OT_STRING: {
			if (!test) {
				_script_sl_byte = SQSL_STRING;
				SlObject(nullptr, _script_byte);
			}
			std::string_view view;
			sq_getstring(vm, index, view);
			size_t len = view.size() + 1;
			if (len >= 255) {
				ScriptLog::Error("Maximum string length is 254 chars. No data saved.");
				return false;
			}
			if (!test) {
				_script_sl_byte = (uint8_t)len;
				SlObject(nullptr, _script_byte);
				SlCopy(const_cast<char *>(view.data()), len, SLE_CHAR);
			}
			return true;
		}

		case OT_ARRAY: {
			if (!test) {
				_script_sl_byte = SQSL_ARRAY;
				SlObject(nullptr, _script_byte);
			}
			sq_pushnull(vm);
			while (SQ_SUCCEEDED(sq_next(vm, index - 1))) {
				/* Store the value */
				bool res = SaveObject(vm, -1, max_depth - 1, test);
				sq_pop(vm, 2);
				if (!res) {
					sq_pop(vm, 1);
					return false;
				}
			}
			sq_pop(vm, 1);
			if (!test) {
				_script_sl_byte = SQSL_ARRAY_TABLE_END;
				SlObject(nullptr, _script_byte);
			}
			return true;
		}

		case OT_TABLE: {
			if (!test) {
				_script_sl_byte = SQSL_TABLE;
				SlObject(nullptr, _script_byte);
			}
			sq_pushnull(vm);
			while (SQ_SUCCEEDED(sq_next(vm, index - 1))) {
				/* Store the key + value */
				bool res = SaveObject(vm, -2, max_depth - 1, test) && SaveObject(vm, -1, max_depth - 1, test);
				sq_pop(vm, 2);
				if (!res) {
					sq_pop(vm, 1);
					return false;
				}
			}
			sq_pop(vm, 1);
			if (!test) {
				_script_sl_byte = SQSL_ARRAY_TABLE_END;
				SlObject(nullptr, _script_byte);
			}
			return true;
		}

		case OT_BOOL: {
			if (!test) {
				_script_sl_byte = SQSL_BOOL;
				SlObject(nullptr, _script_byte);
			}
			SQBool res;
			sq_getbool(vm, index, &res);
			if (!test) {
				_script_sl_byte = res ? 1 : 0;
				SlObject(nullptr, _script_byte);
			}
			return true;
		}

		case OT_NULL: {
			if (!test) {
				_script_sl_byte = SQSL_NULL;
				SlObject(nullptr, _script_byte);
			}
			return true;
		}

		case OT_INSTANCE:{
			if (!test) {
				_script_sl_byte = SQSL_INSTANCE;
				SlObject(nullptr, _script_byte);
			}
			SQInteger top = sq_gettop(vm);
			try {
				ScriptObject *obj = static_cast<ScriptObject *>(Squirrel::GetRealInstance(vm, -1, "Object"));
				if (!obj->SaveObject(vm)) throw std::exception();
				if (sq_gettop(vm) != top + 2) throw std::exception();
				if (sq_gettype(vm, -2) != OT_STRING || !SaveObject(vm, -2, max_depth - 1, test)) throw std::exception();
				if (!SaveObject(vm, -1, max_depth - 1, test)) throw std::exception();
				sq_settop(vm, top);
				return true;
			} catch (...) {
				ScriptLog::Error("You tried to save an unsupported type. No data saved.");
				sq_settop(vm, top);
				return false;
			}
		}

		default:
			ScriptLog::Error("You tried to save an unsupported type. No data saved.");
			return false;
	}
}

/* static */ void ScriptInstance::SaveEmpty()
{
	_script_sl_byte = 0;
	SlObject(nullptr, _script_byte);
}

void ScriptInstance::Save()
{
	ScriptObject::ActiveInstance active(*this);

	/* Don't save data if the script didn't start yet or if it crashed. */
	if (this->engine == nullptr || this->engine->HasScriptCrashed()) {
		SaveEmpty();
		return;
	}

	HSQUIRRELVM vm = this->engine->GetVM();
	if (this->host->is_save_data_on_stack) {
		_script_sl_byte = 1;
		SlObject(nullptr, _script_byte);
		/* Save the data that was just loaded. */
		SaveObject(vm, -1, SQUIRREL_MAX_DEPTH, false);
	} else if (!this->host->is_started) {
		SaveEmpty();
		return;
	} else if (this->engine->MethodExists(*this->instance, "Save")) {
		HSQOBJECT savedata;
		try {
			/* We don't want to be interrupted during the save function. */
			ScriptObject::DisableDoCommandScope disabler{};
			if (!this->engine->CallMethod(*this->instance, "Save", &savedata, MAX_SL_OPS)) {
				/* The script crashed in the Save function. We can't kill
				 * it here, but do so in the next script tick. */
				SaveEmpty();
				this->engine->CrashOccurred();
				return;
			}
		} catch (Script_FatalError &e) {
			/* If we don't mark the script as dead here cleaning up the squirrel
			 * stack could throw Script_FatalError again. */
			this->host->is_dead = true;
			this->engine->ThrowError(e.GetErrorMessage());
			this->engine->ResumeError();
			SaveEmpty();
			/* We can't kill the script here, so mark it as crashed (not dead) and
			 * kill it in the next script tick. */
			this->host->is_dead = false;
			this->engine->CrashOccurred();
			return;
		}

		if (!sq_istable(savedata)) {
			ScriptLog::Error(this->GetOpsTillSuspend() <= 0 ? "This script took too long to Save." : "Save function should return a table.");
			SaveEmpty();
			this->engine->CrashOccurred();
			return;
		}
		sq_pushobject(vm, savedata);
		if (SaveObject(vm, -1, SQUIRREL_MAX_DEPTH, true)) {
			_script_sl_byte = 1;
			SlObject(nullptr, _script_byte);
			SaveObject(vm, -1, SQUIRREL_MAX_DEPTH, false);
			this->host->is_save_data_on_stack = true;
		} else {
			SaveEmpty();
			this->engine->CrashOccurred();
		}
	} else {
		ScriptLog::Warning("Save function is not implemented");
		_script_sl_byte = 0;
		SlObject(nullptr, _script_byte);
	}
}

void ScriptInstance::Pause()
{
	/* Suspend script. */
	HSQUIRRELVM vm = this->engine->GetVM();
	Squirrel::DecreaseOps(vm, _settings_game.script.script_max_opcode_till_suspend);

	this->host->is_paused = true;
}

bool ScriptInstance::IsPaused()
{
	return this->host->is_paused;
}

/* static */ bool ScriptInstance::LoadObjects(ScriptData *data)
{
	SlObject(nullptr, _script_byte);
	switch (_script_sl_byte) {
		case SQSL_INT: {
			int64_t value;
			SlCopy(&value, 1, IsSavegameVersionBefore(SLV_SCRIPT_INT64) ? SLE_FILE_I32 | SLE_VAR_I64 : SLE_INT64);
			if (data != nullptr) data->push_back(static_cast<SQInteger>(value));
			return true;
		}

		case SQSL_STRING: {
			SlObject(nullptr, _script_byte);
			static char buf[std::numeric_limits<decltype(_script_sl_byte)>::max()];
			SlCopy(buf, _script_sl_byte, SLE_CHAR);
			if (data != nullptr) data->push_back(StrMakeValid(std::string_view(buf, _script_sl_byte)));
			return true;
		}

		case SQSL_ARRAY:
		case SQSL_TABLE: {
			if (data != nullptr) data->push_back(static_cast<SQSaveLoadType>(_script_sl_byte));
			while (LoadObjects(data));
			return true;
		}

		case SQSL_BOOL: {
			SlObject(nullptr, _script_byte);
			if (data != nullptr) data->push_back(static_cast<SQBool>(_script_sl_byte != 0));
			return true;
		}

		case SQSL_NULL: {
			if (data != nullptr) data->push_back(static_cast<SQSaveLoadType>(_script_sl_byte));
			return true;
		}

		case SQSL_INSTANCE: {
			if (data != nullptr) data->push_back(static_cast<SQSaveLoadType>(_script_sl_byte));
			return true;
		}

		case SQSL_ARRAY_TABLE_END: {
			if (data != nullptr) data->push_back(static_cast<SQSaveLoadType>(_script_sl_byte));
			return false;
		}

		default: SlErrorCorrupt("Invalid script data type");
	}
}

/* static */ bool ScriptInstance::LoadObjects(HSQUIRRELVM vm, ScriptData *data)
{
	ScriptDataVariant value = data->front();
	data->pop_front();

	struct visitor {
		HSQUIRRELVM vm;
		ScriptData *data;

		bool operator()(const SQInteger &value) { sq_pushinteger(this->vm, value); return true; }
		bool operator()(const std::string &value) { sq_pushstring(this->vm, value); return true; }
		bool operator()(const SQBool &value) { sq_pushbool(this->vm, value); return true; }
		bool operator()(const SQSaveLoadType &type)
		{
			switch (type) {
				case SQSL_ARRAY:
					sq_newarray(this->vm, 0);
					while (LoadObjects(this->vm, this->data)) {
						sq_arrayappend(this->vm, -2);
						/* The value is popped from the stack by squirrel. */
					}
					return true;

				case SQSL_TABLE:
					sq_newtable(this->vm);
					while (LoadObjects(this->vm, this->data)) {
						LoadObjects(this->vm, this->data);
						sq_rawset(this->vm, -3);
						/* The key (-2) and value (-1) are popped from the stack by squirrel. */
					}
					return true;

				case SQSL_NULL:
					sq_pushnull(this->vm);
					return true;

				case SQSL_INSTANCE: {
					SQInteger top = sq_gettop(this->vm);
					LoadObjects(this->vm, this->data);
					std::string_view view;
					sq_getstring(this->vm, -1, view);
					Squirrel *engine = static_cast<Squirrel *>(sq_getforeignptr(this->vm));
					std::string class_name = fmt::format("{}{}", engine->GetAPIName(), view);
					sq_pushroottable(this->vm);
					sq_pushstring(this->vm, class_name);
					if (SQ_FAILED(sq_get(this->vm, -2))) throw Script_FatalError(fmt::format("'{}' doesn't exist", class_name));
					sq_pushroottable(vm);
					if (SQ_FAILED(sq_call(this->vm, 1, SQTrue, SQFalse))) throw Script_FatalError(fmt::format("Failed to instantiate '{}'", class_name));
					HSQOBJECT res;
					sq_getstackobj(vm, -1, &res);
					sq_addref(vm, &res);
					sq_settop(this->vm, top);
					sq_pushobject(vm, res);
					sq_release(vm, &res);
					ScriptObject *obj = static_cast<ScriptObject *>(Squirrel::GetRealInstance(vm, -1, "Object"));
					LoadObjects(this->vm, this->data);
					if (!obj->LoadObject(vm)) throw Script_FatalError(fmt::format("Failed to load '{}'", class_name));
					sq_pop(this->vm, 1);
					return true;
				}

				case SQSL_ARRAY_TABLE_END:
					return false;

				default: NOT_REACHED();
			}
		}
	};

	return std::visit(visitor{vm, data}, value);
}

/* static */ void ScriptInstance::LoadEmpty()
{
	SlObject(nullptr, _script_byte);
	/* Check if there was anything saved at all. */
	if (_script_sl_byte == 0) return;

	LoadObjects(nullptr);
}

/* static */ ScriptInstance::ScriptData *ScriptInstance::Load(int version)
{
	if (version == -1) {
		LoadEmpty();
		return nullptr;
	}

	SlObject(nullptr, _script_byte);
	/* Check if there was anything saved at all. */
	if (_script_sl_byte == 0) return nullptr;

	ScriptData *data = new ScriptData();
	data->push_back((SQInteger)version);
	LoadObjects(data);
	return data;
}

void ScriptInstance::LoadOnStack(ScriptData *data)
{
	ScriptObject::ActiveInstance active(*this);

	if (this->IsDead() || data == nullptr) return;

	HSQUIRRELVM vm = this->engine->GetVM();

	ScriptDataVariant version = data->front();
	data->pop_front();
	SQInteger top = sq_gettop(vm);
	try {
		sq_pushinteger(vm, std::get<SQInteger>(version));
		LoadObjects(vm, data);
		this->host->is_save_data_on_stack = true;
	} catch (Script_FatalError &e) {
		ScriptLog::Warning(fmt::format("Loading failed: {}", e.GetErrorMessage()));
		/* Discard partially loaded savegame data and version. */
		sq_settop(vm, top);
	}
}

bool ScriptInstance::CallLoad()
{
	HSQUIRRELVM vm = this->engine->GetVM();
	/* Is there save data that we should load? */
	if (!this->host->is_save_data_on_stack) return true;
	/* Whatever happens, after CallLoad the savegame data is removed from the stack. */
	this->host->is_save_data_on_stack = false;

	if (!this->engine->MethodExists(*this->instance, "Load")) {
		ScriptLog::Warning("Loading failed: there was data for the script to load, but the script does not have a Load() function.");

		/* Pop the savegame data and version. */
		sq_pop(vm, 2);
		return true;
	}

	/* Go to the instance-root */
	sq_pushobject(vm, *this->instance);
	/* Find the function-name inside the script */
	sq_pushstring(vm, "Load");
	/* Change the "Load" string in a function pointer */
	sq_get(vm, -2);
	/* Push the main instance as "this" object */
	sq_pushobject(vm, *this->instance);
	/* Push the version data and savegame data as arguments */
	sq_push(vm, -5);
	sq_push(vm, -5);

	/* Call the script load function. sq_call removes the arguments (but not the
	 * function pointer) from the stack. */
	if (SQ_FAILED(sq_call(vm, 3, SQFalse, SQTrue, MAX_SL_OPS))) return false;

	/* Pop 1) The version, 2) the savegame data, 3) the object instance, 4) the function pointer. */
	sq_pop(vm, 4);
	return true;
}

SQInteger ScriptInstance::GetOpsTillSuspend()
{
	return this->engine->GetOpsTillSuspend();
}

bool ScriptInstance::DoCommandCallback(const CommandCost &result, const CommandDataBuffer &data, CommandDataBuffer result_data, Commands cmd)
{
	ScriptObject::ActiveInstance active(*this);

	Debug(script, 6, "CheckLastCommand company={:02d} cmd={} data={}", this->host->root_company, cmd, FormatArrayAsHex(data));
	const OpenTTDScriptCommandCallback args{
		.data = data.data(),
		.data_size = data.size(),
		.result_data = result_data.data(),
		.result_data_size = result_data.size(),
		.cmd = cmd,
	};
	if (openttd_rust_script_command_done(&GetRustScriptHostServices(), RustCommandCost(&result), &args) == 0) {
		Debug(script, 1, "DoCommandCallback terminating a script, last command does not match expected command");
		return false;
	}
	Debug(script, 6, "SetLastCommand company={:02d} cmd={} data={}", this->host->root_company, CMD_END, FormatArrayAsHex({}));

	return true;
}

size_t ScriptInstance::GetAllocatedMemory() const
{
	if (this->engine == nullptr) return this->last_allocated_memory;
	return this->engine->GetAllocatedMemory();
}

void ScriptInstance::ReleaseSQObject(HSQOBJECT *obj)
{
	if (!this->host->in_shutdown) this->engine->ReleaseObject(obj);
}
