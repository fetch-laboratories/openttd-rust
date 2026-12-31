/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file random_func.hpp Pseudo random number generator. */

#ifndef RANDOM_FUNC_HPP
#define RANDOM_FUNC_HPP

/**
 * Structure to encapsulate the pseudo random number generators.
 */
struct Randomizer {
	/** The state of the randomizer */
	uint32_t state[2];

	inline uint32_t Next();

	/**
	 * (Re)set the state of the random number generator.
	 * @param seed the new state
	 */
	inline void SetSeed(uint32_t seed)
	{
		this->state[0] = seed;
		this->state[1] = seed;
	}
};

extern "C" {
/* Rust's statics (random_func.rs), read and drawn from in place. */
extern Randomizer _random; ///< Random used in the game state calculations
extern Randomizer _interactive_random; ///< Random used everywhere else, where it does not (directly) influence the game state
uint32_t openttd_rust_randomizer_next(Randomizer *randomizer);
void openttd_rust_set_random_seed(uint32_t seed);
}

/**
 * Generate the next pseudo random number
 * @return the random number
 */
inline uint32_t Randomizer::Next() { return openttd_rust_randomizer_next(this); }

/** Stores the state of all random number generators */
struct SavedRandomSeeds {
	Randomizer random;
	Randomizer interactive_random;
};

/**
 * Saves the current seeds
 * @param storage Storage for saving
 */
inline void SaveRandomSeeds(SavedRandomSeeds *storage)
{
	storage->random = _random;
	storage->interactive_random = _interactive_random;
}

/**
 * Restores previously saved seeds
 * @param storage Storage where SaveRandomSeeds() stored th seeds
 */
inline void RestoreRandomSeeds(const SavedRandomSeeds &storage)
{
	_random = storage.random;
	_interactive_random = storage.interactive_random;
}

/**
 * (Re)set the state of the random number generators.
 * @param seed the new state
 */
inline void SetRandomSeed(uint32_t seed) { openttd_rust_set_random_seed(seed); }

inline uint32_t Random()
{
	return _random.Next();
}

inline uint32_t InteractiveRandom()
{
	return _interactive_random.Next();
}

#endif /* RANDOM_FUNC_HPP */
