/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file newgrf_translation_table.h The leaves of a GRFFile's translation tables, which LoadTranslationTable writes; only the C++ that fills them includes this header. */
#ifndef RUST_NEWGRF_TRANSLATION_TABLE_H
#define RUST_NEWGRF_TRANSLATION_TABLE_H
#include "service_defaults.hpp"
struct GRFFile;
struct OpenTTDTranslationTable;
struct OpenTTDTranslationServices {
	OpenTTDTranslationTable *(*gettable)(GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(gettable);
	void (*clear)(OpenTTDTranslationTable *) noexcept OPENTTD_SERVICE_DEFAULT(clear);
	void (*reserve)(OpenTTDTranslationTable *, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(reserve);
	void (*push_back)(OpenTTDTranslationTable *, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(push_back);
	void (*assign)(OpenTTDTranslationTable *, const OpenTTDTranslationTable *) noexcept OPENTTD_SERVICE_DEFAULT(assign);
};
struct OpenTTDTranslationTables {
	OpenTTDTranslationServices cargo_list;
	OpenTTDTranslationServices railtype_list;
	OpenTTDTranslationServices roadtype_list;
	OpenTTDTranslationServices tramtype_list;
};
#endif
