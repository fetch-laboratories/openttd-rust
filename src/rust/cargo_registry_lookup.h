/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file cargo_registry_lookup.h Native cargo label and icon facades. */
#ifndef RUST_CARGO_REGISTRY_LOOKUP_H
#define RUST_CARGO_REGISTRY_LOOKUP_H
#include <cstdint>
struct CargoSpec;
struct Dimension;
extern "C" {
uint8_t openttd_rust_cargo_by_label(uint32_t);
uint32_t openttd_rust_cargo_icon(const CargoSpec *);
void openttd_rust_largest_cargo_icon_size(Dimension *);
}
#endif
