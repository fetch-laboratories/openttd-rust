/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file script_instance_table.h The native frames of the script instances that the Rust AI and Game cores call (`script_instance.rs` `Services`); only `script_instance.cpp` includes this header. */
#ifndef RUST_SCRIPT_INSTANCE_TABLE_H
#define RUST_SCRIPT_INSTANCE_TABLE_H
#include <stddef.h>
#include <stdint.h>
#include "service_defaults.hpp"

struct OpenTTDCompanyServices;
struct OpenTTDScriptHost;
struct OpenTTDScriptInfo;
struct OpenTTDScriptScannerServices;
struct OpenTTDWorldServices;
struct OpenTTDScriptData;
struct ScriptUnwind;

struct OpenTTDScriptInstanceServices {
	const OpenTTDCompanyServices &(*companies)() noexcept OPENTTD_SERVICE_DEFAULT(companies);
	const OpenTTDScriptScannerServices &(*scanner)() noexcept OPENTTD_SERVICE_DEFAULT(scanner);
	const OpenTTDWorldServices &(*world)() noexcept OPENTTD_SERVICE_DEFAULT(world);

	bool (*ai_initialize)(ScriptUnwind *, OpenTTDScriptHost *, OpenTTDScriptInfo *) noexcept OPENTTD_SERVICE_DEFAULT(ai_initialize);
	OpenTTDScriptHost *(*ai_new)(ScriptUnwind *) noexcept OPENTTD_SERVICE_DEFAULT(ai_new);
	bool (*collect_garbage)(ScriptUnwind *, OpenTTDScriptHost *) noexcept OPENTTD_SERVICE_DEFAULT(collect_garbage);
	size_t (*company_pool_size)() noexcept OPENTTD_SERVICE_DEFAULT(company_pool_size);
	void (*decrease_ops)(OpenTTDScriptHost *, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(decrease_ops);
	bool (*game_initialize)(ScriptUnwind *, OpenTTDScriptHost *, OpenTTDScriptInfo *) noexcept OPENTTD_SERVICE_DEFAULT(game_initialize);
	bool (*game_loop)(ScriptUnwind *, OpenTTDScriptHost *) noexcept OPENTTD_SERVICE_DEFAULT(game_loop);
	OpenTTDScriptHost *(*game_new)(ScriptUnwind *) noexcept OPENTTD_SERVICE_DEFAULT(game_new);
	void (*instance_delete)(OpenTTDScriptHost *) noexcept OPENTTD_SERVICE_DEFAULT(instance_delete);
	bool (*load_on_stack)(ScriptUnwind *, OpenTTDScriptHost *, OpenTTDScriptData *) noexcept OPENTTD_SERVICE_DEFAULT(load_on_stack);
	bool (*save)(ScriptUnwind *, OpenTTDScriptHost *) noexcept OPENTTD_SERVICE_DEFAULT(save);
	bool (*save_empty)(ScriptUnwind *) noexcept OPENTTD_SERVICE_DEFAULT(save_empty);
};
extern "C" void openttd_rust_script_instance_bind(const OpenTTDScriptInstanceServices *services);
/** The production table, which `script_instance.cpp` binds at startup. */
const OpenTTDScriptInstanceServices &GetRustScriptInstanceServices() noexcept;
#endif /* RUST_SCRIPT_INSTANCE_TABLE_H */
