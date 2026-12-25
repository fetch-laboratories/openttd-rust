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
 * Scale a uint32_t number to be within the range [0,\a limit).
 * @param value The value to scale.
 * @param limit The limit to scale to.
 * @return The scaled value.
 */
static constexpr uint32_t ScaleToLimit(uint32_t value, uint32_t limit)
{
	return ((uint64_t)value * (uint64_t)limit) >> 32;
}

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

	/**
	 * Generate the next pseudo random number scaled to \a limit, excluding \a limit
	 * itself.
	 * @param limit Limit of the range to be generated from.
	 * @return Random number in [0,\a limit)
	 */
	inline uint32_t Next(uint32_t limit) { return ScaleToLimit(this->Next(), limit); }
};

extern "C" {
/* Rust's statics (random_func.rs), read and drawn from in place. */
extern Randomizer _random; ///< Random used in the game state calculations
extern Randomizer _interactive_random; ///< Random used everywhere else, where it does not (directly) influence the game state
uint32_t openttd_rust_randomizer_next(Randomizer *randomizer);
void openttd_rust_set_random_seed(uint32_t seed);
void openttd_rust_random_bytes_with_fallback(uint8_t *data, size_t size);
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

inline uint32_t InteractiveRandomRange(uint32_t limit)
{
	return _interactive_random.Next(limit);
}

/**
 * Checks if a given randomize-number is below a given probability.
 *
 * This function is used to check if the given probability by the fraction of (a/b)
 * is greater than low 16 bits of the given randomize-number r.
 *
 * Do not use this function twice on the same random 16 bits as it will yield
 * the same result. One can use a random number for two calls to Chance16I,
 * where one call sends the low 16 bits and the other the high 16 bits.
 *
 * @param a The numerator of the fraction
 * @param b The denominator of the fraction, must of course not be null
 * @param r The given randomize-number
 * @return True if the probability given by r is less or equal to (a/b)
 */
inline bool Chance16I(const uint32_t a, const uint32_t b, const uint32_t r)
{
	assert(b != 0);
	return (((uint16_t)r * b + b / 2) >> 16) < a;
}

/**
 * Flips a coin with given probability.
 *
 * This function returns true with (a/b) probability.
 *
 * @see Chance16I()
 * @param a The nominator of the fraction
 * @param b The denominator of the fraction
 * @return True with (a/b) probability
 */
inline bool Chance16(const uint32_t a, const uint32_t b)
{
	return Chance16I(a, b, Random());
}

/**
 * Fill the given buffer with random bytes, cryptographically strong ones if the system has them.
 * @param buf The buffer to fill with random bytes.
 */
inline void RandomBytesWithFallback(std::span<uint8_t> buf) { openttd_rust_random_bytes_with_fallback(buf.data(), buf.size()); }

#endif /* RANDOM_FUNC_HPP */
