/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_object.hpp Main object, on which all objects depend. */

#ifndef SCRIPT_OBJECT_HPP
#define SCRIPT_OBJECT_HPP

#include "../../road_type.h"
#include "../../rail_type.h"
#include "../../string_func.h"
#include "../../command_func.h"
#include "../../core/random_func.hpp"

#include "script_types.hpp"
#include "script_log_types.hpp"
#include "../script_fatalerror.hpp"
#include "../script_suspend.hpp"
#include "../squirrel.hpp"
#include "../../rust/owned_bytes.h"
#include "../../rust/rust_vector.h"
#include "../../rust/script_host_ffi.h"
#include "abi-record-script_object.h"

#include <utility>

extern "C" Randomizer *OPENTTD_RUST_CALL openttd_rust_script_object_randomizer(uint8_t owner);
extern "C" void OPENTTD_RUST_CALL openttd_rust_script_object_initialize_randomizers(const Randomizer *random);

/**
 * Simple counted object. Use it as base of your struct/class if you want to use
 *  basic reference counting. Your struct/class will destroy and free itself when
 *  last reference to it is released (using Release() method). The initial reference
 *  count (when it is created) is zero (don't forget AddRef() at least one time if
 *  not using ScriptObjectRef.
 * @api -all
 */
class SimpleCountedObject {
public:
	SimpleCountedObject() : ref_count(0) {}
	virtual ~SimpleCountedObject() = default;

	inline void AddRef() { ++this->ref_count; }
	void Release();
	virtual void FinalRelease() {};

private:
	int32_t ref_count;
};

/**
 * Upper-parent object of all API classes. You should never use this class in
 *   your script, as it doesn't publish any public functions. It is used
 *   internally to have a common place to handle general things, like internal
 *   command processing, and command-validation checks.
 * @api none
 */
class ScriptObject : public SimpleCountedObject {
friend class ScriptInstance;
friend class ScriptController;
friend class TestScriptController;
protected:
	/**
	 * A class that handles the current active instance. By instantiating it at
	 *  the beginning of a function with the current active instance, it remains
	 *  active till the scope of the variable closes. It then automatically
	 *  reverts to the active instance it was before instantiating.
	 */
	class ActiveInstance {
	friend class ScriptObject;
	public:
		ActiveInstance(ScriptInstance &instance);
		~ActiveInstance();
	private:
		OpenTTDScriptHost *last_active; ///< The active instance before we go instantiated.
		ScriptAllocatorScope alc_scope; ///< Keep the correct allocator for the script instance activated
	};

	class DisableDoCommandScope : private AutoRestoreBackup<bool> {
	public:
		DisableDoCommandScope();
	};

	/**
	 * Save this object.
	 * Must push 2 elements on the stack:
	 *  - the name (classname without "Script") of the object (OT_STRING)
	 *  - the data for the object (any supported types)
	 * @return True iff saving this type is supported.
	 */
	virtual bool SaveObject(HSQUIRRELVM) { return false; }

	/**
	 * Load this object.
	 * The data for the object must be pushed on the stack before the call.
	 * @return True iff loading this type is supported.
	 */
	virtual bool LoadObject(HSQUIRRELVM) { return false; }

	/**
	 * Clone an object.
	 * @return The clone if cloning this type is supported, nullptr otherwise.
	 */
	virtual ScriptObject *CloneObject() { return nullptr; }

public:
	/**
	 * Store the latest result of a DoCommand per company.
	 * @param res The result of the last command.
	 */
	static void SetLastCommandRes(bool res) { GetStorage().last_command_res = res; }

	/**
	 * Store the extra data return by the last DoCommand.
	 * @param data Extra data return by the command.
	 */
	static void SetLastCommandResData(CommandDataBuffer data) { openttd_rust_script_set_result(data.data(), data.size()); }

	/**
	 * Get the currently active instance.
	 * @return The instance.
	 */
	static class ScriptInstance &GetActiveInstance();

	/**
	 * Get a reference of the randomizer that brings this script random values.
	 * @param owner The owner/script to get the randomizer for. This defaults to ScriptObject::GetRootCompany()
	 */
	static Randomizer &GetRandomizer(Owner owner = ScriptObject::GetRootCompany()) { return *openttd_rust_script_object_randomizer(owner.base()); }

	/**
	 * Initialize/reset the script random states. The state of the scripts are
	 * based on the current _random seed, but _random does not get changed.
	 */
	static void InitializeRandomizers() { openttd_rust_script_object_initialize_randomizers(&_random); }

	/**
	 * Used when trying to instantiate ScriptObject from squirrel.
	 */
	static SQInteger Constructor(HSQUIRRELVM);

	/**
	 * Used for 'clone' from squirrel.
	 */
	static SQInteger _cloned(HSQUIRRELVM);

protected:
	template <Commands TCmd, typename T> struct ScriptDoCommandHelper;

	/**
	 * Templated wrapper that exposes the command parameter arguments
	 * on the various DoCommand calls.
	 * @tparam Tcmd The command-id to execute.
	 * @tparam Tret Return type of the command.
	 * @tparam Targs The command parameter types.
	 */
	template <Commands Tcmd, typename Tret, typename... Targs>
	struct ScriptDoCommandHelper<Tcmd, Tret(*)(DoCommandFlags, Targs...)> {
		static bool Do(Script_SuspendCallbackProc *callback, Targs... args)
		{
			return Execute(callback, std::forward_as_tuple(args...));
		}

		static bool Do(Targs... args)
		{
			return Execute(nullptr, std::forward_as_tuple(args...));
		}

	private:
		static bool Execute(Script_SuspendCallbackProc *callback, std::tuple<Targs...> args);
	};

	template <Commands Tcmd>
	using Command = ScriptDoCommandHelper<Tcmd, typename ::CommandTraits<Tcmd>::ProcType>;

public:
	/**
	 * Execute the command a wrapper's Rust body planned: decode the packed arguments as
	 * the network does, and call Command<Tcmd>::Do with them, with the callback when the
	 * plan uses it.
	 * @tparam Tcmd The command the wrapper names.
	 * @param callback The wrapper's callback, or nullptr.
	 * @param plan The arguments the Rust body wrote.
	 * @return The result of Do.
	 */
	template <Commands Tcmd>
	static bool DoPlanned(Script_SuspendCallbackProc *callback, const OpenTTDScriptCommandPlan &plan)
	{
		auto args = EndianBufferReader::ToValue<typename ::CommandTraits<Tcmd>::Args>(std::span<const uint8_t>(plan.args, plan.size));
		return std::apply([&](const auto &... values) { return Command<Tcmd>::Do(plan.use_callback ? callback : nullptr, values...); }, args);
	}

	/**
	 * Run a wrapper's Rust body over its inputs, and the command it planned only when it
	 * returned 1. On a refusal (0) the body has set the error, and Do is not entered; on a
	 * fatal error (2) the message is in the plan's spill vector. Arguments that did not fit
	 * in place are in the spill vector too; it is emptied before Do runs or the error is
	 * thrown, so no Rust allocation is live across either.
	 * @tparam Tcmd The command the wrapper names.
	 * @param callback The wrapper's callback, or nullptr.
	 * @param body The wrapper's Rust body.
	 * @param inputs The wrapper's arguments, as their base integers.
	 * @return The result of Do, or false when the body refused.
	 */
	template <Commands Tcmd, typename... Tinputs>
	static bool DoPlanned(Script_SuspendCallbackProc *callback, uint8_t (OPENTTD_RUST_CALL *body)(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, Tinputs...), std::type_identity_t<Tinputs>... inputs)
	{
		OpenTTDScriptCommandPlan plan{};
		uint8_t status = body(&plan, &GetRustScriptHostServices(), inputs...);
		if (status == 0) return false;
		if (plan.spill.empty()) return DoPlanned<Tcmd>(callback, plan);

		if (status != 1) {
			std::string message{RustBytesView(plan.spill)};
			RustBytesAssign(plan.spill, {});
			throw Script_FatalError(message);
		}
		auto args = EndianBufferReader::ToValue<typename ::CommandTraits<Tcmd>::Args>(std::span<const uint8_t>(plan.spill));
		RustBytesAssign(plan.spill, {});
		return std::apply([&](const auto &... values) { return Command<Tcmd>::Do(plan.use_callback ? callback : nullptr, values...); }, args);
	}

protected:

	/**
	 * Store the latest command executed by the script.
	 */
	static void SetLastCommand(const CommandDataBuffer &data, Commands cmd);

	/**
	 * Check if it's the latest command executed by the script.
	 */

	/**
	 * Sets the DoCommand costs counter to a value.
	 */
	static void SetDoCommandCosts(Money value) { GetStorage().costs = value.base(); }

	/**
	 * Increase the current value of the DoCommand costs counter.
	 */
	static void IncreaseDoCommandCosts(Money value) { GetStorage().costs = (Money(GetStorage().costs) + value).base(); }

	/**
	 * Get the current DoCommand costs counter.
	 */
	static Money GetDoCommandCosts() { return GetStorage().costs; }

	/**
	 * Set the DoCommand last error.
	 */
	static void SetLastError(ScriptErrorType last_error) { GetStorage().last_error = last_error; }

	/**
	 * Get the DoCommand last error.
	 */
	static ScriptErrorType GetLastError() { return GetStorage().last_error; }

	/**
	 * Set the road type.
	 */
	static void SetRoadType(RoadType road_type) { GetStorage().road_type = road_type; }

	/**
	 * Get the road type.
	 */
	static RoadType GetRoadType() { return static_cast<RoadType>(GetStorage().road_type); }

	/**
	 * Set the rail type.
	 */
	static void SetRailType(RailType rail_type) { GetStorage().rail_type = rail_type; }

	/**
	 * Get the rail type.
	 */
	static RailType GetRailType() { return static_cast<RailType>(GetStorage().rail_type); }

	/**
	 * Set the current mode of your script to this proc.
	 */
	static void SetDoCommandMode(OpenTTDScriptMode mode, ScriptObject *instance) { GetStorage().mode = mode; GetStorage().mode_instance = instance; }

	/**
	 * Get the current mode your script is currently under.
	 */
	static OpenTTDScriptMode GetDoCommandMode() { return OpenTTDScriptMode{GetStorage().mode}; }

	/**
	 * Get the instance of the current mode your script is currently under.
	 */
	static ScriptObject *GetDoCommandModeInstance() { return GetStorage().mode_instance; }

	/**
	 * Set the current async mode of your script to this proc.
	 */
	static void SetDoCommandAsyncMode(OpenTTDScriptMode mode, ScriptObject *instance) { GetStorage().async_mode = mode; GetStorage().async_mode_instance = instance; }

	/**
	 * Get the current async mode your script is currently under.
	 */
	static OpenTTDScriptMode GetDoCommandAsyncMode() { return OpenTTDScriptMode{GetStorage().async_mode}; }

	/**
	 * Get the instance of the current async mode your script is currently under.
	 */
	static ScriptObject *GetDoCommandAsyncModeInstance() { return GetStorage().async_mode_instance; }

	/**
	 * Set the delay of the DoCommand.
	 */
	static void SetDoCommandDelay(uint ticks) { assert(ticks > 0); GetStorage().delay = ticks; }

	/**
	 * Get the delay of the DoCommand.
	 */
	static uint GetDoCommandDelay() { return GetStorage().delay; }

	/**
	 * Get the latest result of a DoCommand.
	 */
	static bool GetLastCommandRes() { return GetStorage().last_command_res; }

	/**
	 * Get the extra return data from the last DoCommand.
	 */
	static std::span<const uint8_t> GetLastCommandResData() { return {GetStorage().last_cmd_ret, GetStorage().last_cmd_ret_size}; }

	/**
	 * Set the current company to execute commands for or request
	 *  information about.
	 * @param company The new company.
	 */
	static void SetCompany(::CompanyID company) { openttd_rust_script_set_company(&GetStorage(), &GetRustScriptHostServices(), company.base()); }

	/**
	 * Get the current company we are executing commands for or
	 *  requesting information about.
	 * @return The current company.
	 */
	static ::CompanyID GetCompany() { return ::CompanyID(GetStorage().company); }

	/**
	 * Get the root company, the company that the script really
	 *  runs under / for.
	 * @return The root company.
	 */
	static ::CompanyID GetRootCompany() { return ::CompanyID(GetStorage().root_company); }

	/**
	 * Set the cost of the last command.
	 */
	static void SetLastCost(Money last_cost) { GetStorage().last_cost = last_cost.base(); }

	/**
	 * Get the cost of the last command.
	 */
	static Money GetLastCost() { return GetStorage().last_cost; }

	/**
	 * Set a variable that can be used by callback functions to pass information.
	 */
	static void SetCallbackVariable(int index, int value) { openttd_rust_script_set_callback_value(&GetStorage(), index, value); }

	/**
	 * Get the variable that is used by callback functions to pass information.
	 */
	static int GetCallbackVariable(int index) { return GetStorage().callback_value[index]; }

	/**
	 * Can we suspend the script at this moment?
	 */
	static bool CanSuspend();

	/**
	 * Get the host state of the active instance.
	 */
	static OpenTTDScriptHost &GetStorage() { assert(GetRustScriptContext().active != nullptr); return *GetRustScriptContext().active; }

private:
	/* Helper functions for DoCommand. */
	static std::tuple<bool, bool, bool, bool> DoCommandPrep();
	static bool IsCommandTileInBounds(TileIndex tile, CommandFlags flags);
	static bool DoCommandProcessResult(const CommandCost &res, Script_SuspendCallbackProc *callback, bool estimate_only, bool asynchronous);
	static CommandCallbackData *GetDoCommandCallback();
};

namespace ScriptObjectInternal {
	/** Validate a single string argument coming from network. */
	template <class T>
	static inline void SanitizeSingleStringHelper(T &data)
	{
		if constexpr (std::is_same_v<std::string, T>) {
			/* The string must be valid, i.e. not contain special codes. Since some
			 * can be made with GSText, make sure the control codes are removed. */
			::StrMakeValidInPlace(data, {});
		}
	}

	/** Helper function to perform validation on command data strings. */
	template <class Ttuple, size_t... Tindices>
	static inline void SanitizeStringsHelper(Ttuple &values, std::index_sequence<Tindices...>)
	{
		((SanitizeSingleStringHelper(std::get<Tindices>(values))), ...);
	}

	/** Helper to process a single ClientID argument. */
	template <class T>
	static inline void SetClientIdHelper(T &data)
	{
		if constexpr (std::is_same_v<ClientID, T>) {
			if (data == INVALID_CLIENT_ID) data = (ClientID)UINT32_MAX;
		}
	}

	/** Set all invalid ClientID's to the proper value. */
	template <class Ttuple, size_t... Tindices>
	static inline void SetClientIds(Ttuple &values, std::index_sequence<Tindices...>)
	{
		((SetClientIdHelper(std::get<Tindices>(values))), ...);
	}

	/** Remove the first element of a tuple. */
	template <template <typename...> typename Tt, typename T1, typename... Ts>
	static inline Tt<Ts...> RemoveFirstTupleElement(const Tt<T1, Ts...> &tuple)
	{
		return std::apply([](auto &&, const auto&... args) { return std::tie(args...); }, tuple);
	}
}

template <Commands Tcmd, typename Tret, typename... Targs>
bool ScriptObject::ScriptDoCommandHelper<Tcmd, Tret(*)(DoCommandFlags, Targs...)>::Execute(Script_SuspendCallbackProc *callback, std::tuple<Targs...> args)
{
	auto [err, estimate_only, asynchronous, networking] = ScriptObject::DoCommandPrep();
	if (err) return false;

	if (!::GetCommandFlags<Tcmd>().Test(CommandFlag::StrCtrl)) {
		ScriptObjectInternal::SanitizeStringsHelper(args, std::index_sequence_for<Targs...>{});
	}

	TileIndex tile{};
	if constexpr (std::is_same_v<TileIndex, std::tuple_element_t<0, decltype(args)>>) {
		tile = std::get<0>(args);
	}

	/* Do not even think about executing out-of-bounds tile-commands. */
	if (tile != 0 && !ScriptObject::IsCommandTileInBounds(tile, GetCommandFlags<Tcmd>())) return false;

	/* Only set ClientID parameters when the command does not come from the network. */
	if constexpr (::GetCommandFlags<Tcmd>().Test(CommandFlag::ClientID)) ScriptObjectInternal::SetClientIds(args, std::index_sequence_for<Targs...>{});

	/* Store the command for command callback validation. */
	if (!estimate_only && networking) ScriptObject::SetLastCommand(EndianBufferWriter<CommandDataBuffer>::FromValue(args), Tcmd);

	/* Try to perform the command. */
	Tret res = ::Command<Tcmd>::Unsafe((StringID)0, (!asynchronous && networking) ? ScriptObject::GetDoCommandCallback() : nullptr, false, estimate_only, tile, args);

	if constexpr (std::is_same_v<Tret, CommandCost>) {
		return ScriptObject::DoCommandProcessResult(res, callback, estimate_only, asynchronous);
	} else {
		ScriptObject::SetLastCommandResData(EndianBufferWriter<CommandDataBuffer>::FromValue(ScriptObjectInternal::RemoveFirstTupleElement(res)));
		return ScriptObject::DoCommandProcessResult(std::get<0>(res), callback, estimate_only, asynchronous);
	}
}

/**
 * Internally used class to automate the ScriptObject reference counting.
 * @api -all
 */
template <typename T>
class ScriptObjectRef {
private:
	T *data; ///< The reference counted object.
public:
	/**
	 * Create the reference counter for the given ScriptObject instance.
	 * @param data The underlying object.
	 */
	ScriptObjectRef(T *data) : data(data)
	{
		if (this->data != nullptr) this->data->AddRef();
	}

	/* No copy constructor. */
	ScriptObjectRef(const ScriptObjectRef<T> &ref) = delete;

	/* Move constructor. */
	ScriptObjectRef(ScriptObjectRef<T> &&ref) noexcept : data(std::exchange(ref.data, nullptr))
	{
	}

	/* No copy assignment. */
	ScriptObjectRef& operator=(const ScriptObjectRef<T> &other) = delete;

	/* Move assignment. */
	ScriptObjectRef& operator=(ScriptObjectRef<T> &&other) noexcept
	{
		std::swap(this->data, other.data);
		return *this;
	}

	/**
	 * Release the reference counted object.
	 */
	~ScriptObjectRef()
	{
		if (this->data != nullptr) this->data->Release();
	}

	/**
	 * Transfer ownership to the caller.
	 */
	[[nodiscard]] T *release()
	{
		return std::exchange(this->data, nullptr);
	}

	/**
	 * Dereferencing this reference returns a reference to the reference
	 * counted object
	 * @return Reference to the underlying object.
	 */
	T &operator*()
	{
		return *this->data;
	}

	/**
	 * The arrow operator on this reference returns the reference counted object.
	 * @return Pointer to the underlying object.
	 */
	T *operator->()
	{
		return this->data;
	}

	/**
	 * The arrow operator on this reference returns the reference counted object.
	 * @return Pointer to the underlying object.
	 */
	const T *operator->() const
	{
		return this->data;
	}
};

#endif /* SCRIPT_OBJECT_HPP */
