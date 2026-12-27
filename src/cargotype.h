/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file cargotype.h Types/functions related to cargoes. */

#ifndef CARGOTYPE_H
#define CARGOTYPE_H

#include "economy_type.h"
#include "cargo_type.h"
#include "gfx_type.h"
#include "newgrf_callbacks.h"
#include "strings_type.h"
#include "landscape_type.h"
#include "core/bitmath_func.hpp"

/** Town growth effect when delivering cargo. */
enum TownAcceptanceEffect : uint8_t {
	TAE_BEGIN = 0,
	TAE_NONE = TAE_BEGIN, ///< Cargo has no effect.
	TAE_PASSENGERS, ///< Cargo behaves passenger-like.
	TAE_MAIL, ///< Cargo behaves mail-like.
	TAE_GOODS, ///< Cargo behaves goods/candy-like.
	TAE_WATER, ///< Cargo behaves water-like.
	TAE_FOOD, ///< Cargo behaves food/fizzy-drinks-like.
	TAE_END, ///< End of town effects.
	NUM_TAE = TAE_END, ///< Amount of town effects.
};

/** Town effect when producing cargo. */
enum TownProductionEffect : uint8_t {
	TPE_NONE, ///< Town will not produce this cargo type.
	TPE_PASSENGERS, ///< Cargo behaves passenger-like for production.
	TPE_MAIL, ///< Cargo behaves mail-like for production.
	NUM_TPE,

	/**
	 * Invalid town production effect. Used as a sentinel to indicate if a NewGRF has explicitly set an effect.
	 * This does not 'exist' after cargo types are finalised.
	 */
	INVALID_TPE,
};

/** Cargo classes. */
enum class CargoClass : uint8_t {
	Passengers   =  0, ///< Passengers
	Mail         =  1, ///< Mail
	Express      =  2, ///< Express cargo (Goods, Food, Candy, but also possible for passengers)
	Armoured     =  3, ///< Armoured cargo (Valuables, Gold, Diamonds)
	Bulk         =  4, ///< Bulk cargo (Coal, Grain etc., Ores, Fruit)
	PieceGoods   =  5, ///< Piece goods (Livestock, Wood, Steel, Paper)
	Liquid       =  6, ///< Liquids (Oil, Water, Rubber)
	Refrigerated =  7, ///< Refrigerated cargo (Food, Fruit)
	Hazardous    =  8, ///< Hazardous cargo (Nuclear Fuel, Explosives, etc.)
	Covered      =  9, ///< Covered/Sheltered Freight (Transportation in Box Vans, Silo Wagons, etc.)
	Oversized    = 10, ///< Oversized (stake/flatbed wagon)
	Powderized   = 11, ///< Powderized, moist protected (powder/silo wagon)
	NotPourable  = 12, ///< Not Pourable (open wagon, but not hopper wagon)
	Potable      = 13, ///< Potable / food / clean.
	NonPotable   = 14, ///< Non-potable / non-food / dirty.
	Special      = 15, ///< Special bit used for livery refit tricks instead of normal cargoes.
};
using CargoClasses = EnumBitSet<CargoClass, uint16_t>;

static const uint8_t INVALID_CARGO_BITNUM = 0xFF; ///< Constant representing invalid cargo

struct CargoSpec;
struct GRFFile;
struct SpriteGroup;
#include "rust/rust_vector.h"
#include "abi-record-cargo_spec.h"

/** Specification of a cargo type. The members are the Rust record's (OpenTTDCargoSpec, cargotype.rs); this adds no data. */
struct CargoSpec : OpenTTDCargoSpec {
	/**
	 * Determines index of this cargospec
	 * @return index (in the CargoSpec::array array)
	 */
	inline CargoType Index() const
	{
		return this - CargoSpec::array;
	}

	/**
	 * Tests for validity of this cargospec
	 * @return is this cargospec valid?
	 * @note assert(cs->IsValid()) can be triggered when GRF config is modified
	 */
	inline bool IsValid() const
	{
		return this->bitnum != INVALID_CARGO_BITNUM;
	}

	/**
	 * Total number of cargospecs, both valid and invalid
	 * @return length of CargoSpec::array
	 */
	static inline size_t GetArraySize()
	{
		return lengthof(CargoSpec::array);
	}

	/**
	 * Retrieve cargo details for the given cargo type
	 * @param index ID of cargo
	 * @pre index is a valid cargo type
	 */
	static inline CargoSpec *Get(size_t index)
	{
		assert(index < lengthof(CargoSpec::array));
		return &CargoSpec::array[index];
	}

	/**
	 * Get sprite for showing cargo of this type.
	 * @return Sprite number to use.
	 */
	inline SpriteID GetCargoIcon() const;

	inline uint64_t WeightOfNUnits(uint32_t n) const
	{
		return n * this->weight / 16u;
	}

	uint64_t WeightOfNUnitsInTrain(uint32_t n) const;

	/**
	 * Iterator to iterate all valid CargoSpec
	 */
	struct Iterator {
		typedef CargoSpec value_type;
		typedef CargoSpec *pointer;
		typedef CargoSpec &reference;
		typedef size_t difference_type;
		typedef std::forward_iterator_tag iterator_category;

		explicit Iterator(size_t index) : index(index)
		{
			this->ValidateIndex();
		};

		bool operator==(const Iterator &other) const { return this->index == other.index; }
		CargoSpec * operator*() const { return CargoSpec::Get(this->index); }
		Iterator & operator++() { this->index++; this->ValidateIndex(); return *this; }

	private:
		size_t index;
		void ValidateIndex() { while (this->index < CargoSpec::GetArraySize() && !(CargoSpec::Get(this->index)->IsValid())) this->index++; }
	};

	/*
	 * Iterable ensemble of all valid CargoSpec
	 */
	struct IterateWrapper {
		size_t from;
		IterateWrapper(size_t from = 0) : from(from) {}
		Iterator begin() { return Iterator(this->from); }
		Iterator end() { return Iterator(CargoSpec::GetArraySize()); }
		bool empty() { return this->begin() == this->end(); }
	};

	/**
	 * Returns an iterable ensemble of all valid CargoSpec
	 * @param from index of the first CargoSpec to consider
	 * @return an iterable ensemble of all valid CargoSpec
	 */
	static IterateWrapper Iterate(size_t from = 0) { return IterateWrapper(from); }

	/** List of cargo specs for each Town Product Effect. */
	static RustVector<const CargoSpec *> (&town_production_cargoes)[NUM_TPE];

private:
	static CargoSpec (&array)[NUM_CARGO]; ///< Array holding all CargoSpecs

	friend void SetupCargoForClimate(LandscapeType l);
	friend void BuildCargoLabelMap();
	friend inline CargoType GetCargoTypeByLabel(CargoLabel ct);

};
static_assert(sizeof(CargoSpec) == sizeof(OpenTTDCargoSpec) && alignof(CargoSpec) == alignof(OpenTTDCargoSpec));

extern CargoTypes &_cargo_mask;
extern CargoTypes &_standard_cargo_mask;

void SetupCargoForClimate(LandscapeType l);
bool IsDefaultCargo(CargoType cargo_type);
void BuildCargoLabelMap();

std::optional<std::string> BuildCargoAcceptanceString(const CargoArray &acceptance, StringID label);

#include "rust/cargo_registry_lookup.h"
inline CargoType GetCargoTypeByLabel(CargoLabel label) { return openttd_rust_cargo_by_label(label.base()); }

inline SpriteID CargoSpec::GetCargoIcon() const { return openttd_rust_cargo_icon(this); }

/**
 * Get dimensions of largest cargo icon.
 * @return Dimensions of largest cargo icon.
 */
inline Dimension GetLargestCargoIconSize()
{
	Dimension size;
	openttd_rust_largest_cargo_icon_size(&size);
	return size;
}

void InitializeSortedCargoSpecs();
extern std::span<uint8_t, NUM_CARGO> _sorted_cargo_types;
extern RustVector<const CargoSpec *> &_sorted_cargo_specs;
extern std::span<const CargoSpec *> &_sorted_standard_cargo_specs;

/**
 * Does cargo \a c have cargo class \a cc?
 * @param cargo Cargo type.
 * @param cc Cargo class.
 * @return The type fits in the class.
 */
inline bool IsCargoInClass(CargoType cargo, CargoClasses cc)
{
	return CargoSpec::Get(cargo)->classes.Any(cc);
}

using SetCargoBitIterator = SetBitIterator<CargoType, CargoTypes>;

/** Comparator to sort CargoType by according to desired order. */
struct CargoTypeComparator {
	bool operator() (const CargoType &lhs, const CargoType &rhs) const { return _sorted_cargo_types[lhs] < _sorted_cargo_types[rhs]; }
};

#endif /* CARGOTYPE_H */
