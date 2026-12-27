/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file vehicle_record_ffi.h Lifetime and chain operations of the shared vehicle record. */
#ifndef RUST_VEHICLE_RECORD_FFI_H
#define RUST_VEHICLE_RECORD_FFI_H
#include "call_ffi.h"
#include "rust_vector.h"
#include "../gfx_type.h"
#include "../sprite.h"
#include <algorithm>
#include <array>
#include <concepts>
#include <span>

/** Sprite sequence for a vehicle part. */
struct VehicleSpriteSeq {
	std::array<PalSpriteID, 8> seq;
	uint count;

	bool operator==(const VehicleSpriteSeq &other) const
	{
		return std::ranges::equal(std::span(this->seq.data(), this->count), std::span(other.seq.data(), other.count));
	}

	/**
	 * Check whether the sequence contains any sprites.
	 */
	bool IsValid() const
	{
		return this->count != 0;
	}

	/**
	 * Clear all information.
	 */
	void Clear()
	{
		this->count = 0;
	}

	/**
	 * Assign a single sprite to the sequence.
	 */
	void Set(SpriteID sprite)
	{
		this->count = 1;
		this->seq[0].sprite = sprite;
		this->seq[0].pal = 0;
	}


	inline void GetBounds(Rect *bounds) const;
	inline void Draw(int x, int y, PaletteID default_pal, bool force_pal) const;
};

#include "abi-record-vehicle.h"
/** Exact types only: #WindowNumber converts to any class, so a plain overload makes its comparisons ambiguous. */
template <std::same_as<NewGRFCache> T>
inline bool operator==(const T &a, const T &b)
{
	return a.position_consist_length == b.position_consist_length && a.position_same_id_length == b.position_same_id_length &&
			a.consist_cargo_information == b.consist_cargo_information && a.company_information == b.company_information &&
			a.position_in_vehicle == b.position_in_vehicle && a.cache_valid == b.cache_valid;
}
struct Vehicle;
struct OpenTTDSharedServices;
/** Canonical native identity of a live shared record; null stays null. */
inline Vehicle *VehicleFromRecord(const OpenTTDVehicle *record) noexcept { return record == nullptr ? nullptr : reinterpret_cast<Vehicle *>(record->shell); }
extern "C" {
/* One record per shell, created before the shell's members and released after
 * its whole base destructor; first points to the record itself. */
OpenTTDVehicle *OPENTTD_RUST_CALL openttd_rust_vehicle_record_new(OpenTTDVehicleShell *, uint8_t type);
void OPENTTD_RUST_CALL openttd_rust_vehicle_record_delete(OpenTTDVehicle *);
/* Vehicle::SetNext after its self-link assertion. */
void OPENTTD_RUST_CALL openttd_rust_vehicle_set_next(OpenTTDVehicle *, OpenTTDVehicle *);
/* Vehicle::ShiftDates. */
void OPENTTD_RUST_CALL openttd_rust_vehicle_shift_dates(OpenTTDVehicle *, int32_t);
void OPENTTD_RUST_CALL openttd_rust_vehicle_sprite_seq_draw(const VehicleSpriteSeq *, int x, int y, PaletteID default_pal, bool force_pal);
void OPENTTD_RUST_CALL openttd_rust_vehicle_sprite_seq_get_bounds(const VehicleSpriteSeq *, Rect *bounds);
}
/**
 * Determine shared bounds of all sprites.
 * @param[out] bounds Shared bounds.
 */
inline void VehicleSpriteSeq::GetBounds(Rect *bounds) const { openttd_rust_vehicle_sprite_seq_get_bounds(this, bounds); }
/**
 * Draw the sprite sequence.
 * @param x X position
 * @param y Y position
 * @param default_pal Vehicle palette
 * @param force_pal Whether to ignore individual palettes, and draw everything with \a default_pal.
 */
inline void VehicleSpriteSeq::Draw(int x, int y, PaletteID default_pal, bool force_pal) const { openttd_rust_vehicle_sprite_seq_draw(this, x, y, default_pal, force_pal); }
#endif /* RUST_VEHICLE_RECORD_FFI_H */
