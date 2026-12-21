/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
#pragma once
#include "newgrf_object.h"
/* StandardGRFFileProps derives from a base with fields, so offsetof is conditionally supported;
 * every offset of it and of the ObjectSpec record embedding it is checked under each ABI. */
static void ObjectSpecLayouts()
{
#if defined(__GNUC__)
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Winvalid-offsetof"
#endif
#include "abi-layout-object_spec.inc"
#if defined(__GNUC__)
#pragma GCC diagnostic pop
#endif
}
ABI_PROBE(ObjectSpecLayouts);
