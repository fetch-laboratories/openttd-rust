/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file environment_table.h The environment service table C++ fills for Rust; only the C++ that fills or calls it includes this header. */
#ifndef RUST_ENVIRONMENT_TABLE_H
#define RUST_ENVIRONMENT_TABLE_H
#include "service_defaults.hpp"
struct OpenTTDEnvironmentServices {
	bool (*editor)() noexcept OPENTTD_SERVICE_DEFAULT(editor);
	bool (*freeform_edges)() noexcept OPENTTD_SERVICE_DEFAULT(freeform_edges);
};
#endif /* RUST_ENVIRONMENT_TABLE_H */
