/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
#pragma once
#include "newgrf_airporttiles.h"
#include "rust/airport_definition_table.h"
/* SubstituteGRFFileProps derives from a base with fields, so offsetof is conditionally supported;
 * every offset of it and of the records embedding it is checked under each ABI. The depots'
 * std::span is checked word by word in sprite.inc. */
static void AirportSpecLayouts()
{
#if defined(__GNUC__)
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Winvalid-offsetof"
#endif
#include "abi-layout-airport_spec.inc"
#if defined(__GNUC__)
#pragma GCC diagnostic pop
#endif
}
ABI_PROBE(AirportSpecLayouts);
