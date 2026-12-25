/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! OTTD Perlin Noise Landscape Generator, aka `TerraGenesis` Perlin (`tgp.cpp`).
//!
//! `_height_map` is a process-wide static, serialised by the game-state mutex. Only
//! `generate_terrain_perlin` and `free_height_map` borrow it, and the stages take the
//! borrow they are passed. `generate_terrain_perlin` ends each of its borrows before
//! `IncreaseGeneratingWorldProgress`, where a cancellation runs the abort callback
//! `free_height_map`, and before its own call of that function; no other code reaches the
//! static.

// Quickie guide to Perlin Noise
// Perlin noise is a predictable pseudo random number sequence. By generating
// it in 2 dimensions, it becomes a useful random map that, for a given seed
// and starting X & Y, is entirely predictable. On the face of it, that may not
// be useful. However, it means that if you want to replay a map in a different
// terrain, or just vary the sea level, you just re-run the generator with the
// same seed. The seed is an int32_t, and is randomised on each run of New Game.
// The Scenario Generator does not randomise the value, so that you can
// experiment with one terrain until you are happy, or click "Random" for a new
// random seed.
//
// Perlin Noise is a series of "octaves" of random noise added together. By
// reducing the amplitude of the noise with each octave, the first octave of
// noise defines the main terrain sweep, the next the ripples on that, and the
// next the ripples on that. I use 6 octaves, with the amplitude controlled by
// a power ratio, usually known as a persistence or p value. This I vary by the
// smoothness selection, as can be seen in the table below. The closer to 1,
// the more of that octave is added. Each octave is however raised to the power
// of its position in the list, so the last entry in the "smooth" row, 0.35, is
// raised to the power of 6, so can only add 0.001838...  of the amplitude to
// the running total.
//
// In other words; the first p value sets the general shape of the terrain, the
// second sets the major variations to that, ... until finally the smallest
// bumps are added.
//
// Usefully, this routine is totally scalable; so when 32bpp comes along, the
// terrain can be as bumpy as you like! It is also infinitely expandable; a
// single random seed terrain continues in X & Y as far as you care to
// calculate. In theory, we could use just one seed value, but randomly select
// where in the Perlin XY space we use for the terrain. Personally I prefer
// using a simple (0, 0) to (X, Y), with a varying seed.
//
//
// Other things i have had to do: mountainous wasn't mountainous enough, and
// since we only have 0..15 heights available, I add a second generated map
// (with a modified seed), onto the original. This generally raises the
// terrain, which then needs scaling back down. Overall effect is a general
// uplift.
//
// However, the values on the top of mountains are then almost guaranteed to go
// too high, so large flat plateaus appeared at height 15. To counter this, I
// scale all heights above 12 to proportion up to 15. It still makes the
// mountains have flattish tops, rather than craggy peaks, but at least they
// aren't smooth as glass.
//
//
// For a full discussion of Perlin Noise, please visit:
// http://freespace.virgin.net/hugo.elias/models/m_perlin.htm
//
//
// Evolution II
//
// The algorithm as described in the above link suggests to compute each tile height
// as composition of several noise waves. Some of them are computed directly by
// noise(x, y) function, some are calculated using linear approximation. Our
// first implementation of perlin_noise_2D() used 4 noise(x, y) calls plus
// 3 linear interpolations. It was called 6 times for each tile. This was a bit
// CPU expensive.
//
// The following implementation uses optimized algorithm that should produce
// the same quality result with much less computations, but more memory accesses.
// The overall speedup should be 300% to 800% depending on CPU and memory speed.
//
// I will try to explain it on the example below:
//
// Have a map of 4x4 tiles, our simplified noise generator produces only two
// values -1 and +1, use 3 octaves with wave length 1, 2 and 4, with amplitudes
// 3, 2, 1. Original algorithm produces:
//
// h00 = lerp(lerp(-3, 3, 0/4), lerp(3, -3, 0/4), 0/4) + lerp(lerp(-2,  2, 0/2), lerp( 2, -2, 0/2), 0/2) + -1 = lerp(-3.0,  3.0, 0/4) + lerp(-2,  2, 0/2) + -1 = -3.0  + -2 + -1 = -6.0
// h01 = lerp(lerp(-3, 3, 1/4), lerp(3, -3, 1/4), 0/4) + lerp(lerp(-2,  2, 1/2), lerp( 2, -2, 1/2), 0/2) +  1 = lerp(-1.5,  1.5, 0/4) + lerp( 0,  0, 0/2) +  1 = -1.5  +  0 +  1 = -0.5
// h02 = lerp(lerp(-3, 3, 2/4), lerp(3, -3, 2/4), 0/4) + lerp(lerp( 2, -2, 0/2), lerp(-2,  2, 0/2), 0/2) + -1 = lerp(   0,    0, 0/4) + lerp( 2, -2, 0/2) + -1 =    0  +  2 + -1 =  1.0
// h03 = lerp(lerp(-3, 3, 3/4), lerp(3, -3, 3/4), 0/4) + lerp(lerp( 2, -2, 1/2), lerp(-2,  2, 1/2), 0/2) +  1 = lerp( 1.5, -1.5, 0/4) + lerp( 0,  0, 0/2) +  1 =  1.5  +  0 +  1 =  2.5
//
// h10 = lerp(lerp(-3, 3, 0/4), lerp(3, -3, 0/4), 1/4) + lerp(lerp(-2,  2, 0/2), lerp( 2, -2, 0/2), 1/2) +  1 = lerp(-3.0,  3.0, 1/4) + lerp(-2,  2, 1/2) +  1 = -1.5  +  0 +  1 = -0.5
// h11 = lerp(lerp(-3, 3, 1/4), lerp(3, -3, 1/4), 1/4) + lerp(lerp(-2,  2, 1/2), lerp( 2, -2, 1/2), 1/2) + -1 = lerp(-1.5,  1.5, 1/4) + lerp( 0,  0, 1/2) + -1 = -0.75 +  0 + -1 = -1.75
// h12 = lerp(lerp(-3, 3, 2/4), lerp(3, -3, 2/4), 1/4) + lerp(lerp( 2, -2, 0/2), lerp(-2,  2, 0/2), 1/2) +  1 = lerp(   0,    0, 1/4) + lerp( 2, -2, 1/2) +  1 =    0  +  0 +  1 =  1.0
// h13 = lerp(lerp(-3, 3, 3/4), lerp(3, -3, 3/4), 1/4) + lerp(lerp( 2, -2, 1/2), lerp(-2,  2, 1/2), 1/2) + -1 = lerp( 1.5, -1.5, 1/4) + lerp( 0,  0, 1/2) + -1 =  0.75 +  0 + -1 = -0.25
//
//
// Optimization 1:
//
// 1) we need to allocate a bit more tiles: (size_x + 1) * (size_y + 1) = (5 * 5):
//
// 2) setup corner values using amplitude 3
// {    -3.0        X          X          X          3.0   }
// {     X          X          X          X          X     }
// {     X          X          X          X          X     }
// {     X          X          X          X          X     }
// {     3.0        X          X          X         -3.0   }
//
// 3a) interpolate values in the middle
// {    -3.0        X          0.0        X          3.0   }
// {     X          X          X          X          X     }
// {     0.0        X          0.0        X          0.0   }
// {     X          X          X          X          X     }
// {     3.0        X          0.0        X         -3.0   }
//
// 3b) add patches with amplitude 2 to them
// {    -5.0        X          2.0        X          1.0   }
// {     X          X          X          X          X     }
// {     2.0        X         -2.0        X          2.0   }
// {     X          X          X          X          X     }
// {     1.0        X          2.0        X         -5.0   }
//
// 4a) interpolate values in the middle
// {    -5.0       -1.5        2.0        1.5        1.0   }
// {    -1.5       -0.75       0.0        0.75       1.5   }
// {     2.0        0.0       -2.0        0.0        2.0   }
// {     1.5        0.75       0.0       -0.75      -1.5   }
// {     1.0        1.5        2.0       -1.5       -5.0   }
//
// 4b) add patches with amplitude 1 to them
// {    -6.0       -0.5        1.0        2.5        0.0   }
// {    -0.5       -1.75       1.0       -0.25       2.5   }
// {     1.0        1.0       -3.0        1.0        1.0   }
// {     2.5       -0.25       1.0       -1.75      -0.5   }
// {     0.0        2.5        1.0       -0.5       -6.0   }
//
//
//
// Optimization 2:
//
// As you can see above, each noise function was called just once. Therefore
// we don't need to use noise function that calculates the noise from x, y and
// some prime. The same quality result we can obtain using standard Random()
// function instead.

use crate::game_state::GameState;
use crate::genworld::{
    CUSTOM_SEA_LEVEL_NUMBER_DIFFICULTY, CUSTOM_TERRAIN_TYPE_NUMBER_DIFFICULTY, GenWorldProgress,
};
use crate::landscape_generation::{Frame, World};
use crate::landscape_type::{BORDERFLAGS_ALL, BorderFlag, BorderFlags, LandscapeType};
use crate::map_type::MIN_MAP_SIZE_BITS;
use crate::services::Services;
use crate::services_assert::native_assert;
use crate::tile_type::TileIndex;
use std::f64::consts::FRAC_PI_2 as M_PI_2;

/// Fixed point type for heights.
type Height = i16;
const HEIGHT_DECIMAL_BITS: i32 = 4;

/// Fixed point array for amplitudes.
type Amplitude = i32;
const AMPLITUDE_DECIMAL_BITS: i32 = 10;

/// Height map - allocated array of heights `(Map::SizeX() + 1) * (Map::SizeY() + 1)`.
struct HeightMap {
    /// Array of heights.
    h: Vec<Height>,
    // Even though the sizes are always positive, there are many cases where
    // X and Y need to be signed integers due to subtractions.
    /// Height map size: `size_x` `Map::SizeX() + 1`.
    dim_x: i32,
    /// `Map::SizeX()`.
    size_x: i32,
    /// `Map::SizeY()`.
    size_y: i32,
}

impl HeightMap {
    /// Height map accessor: the height at X position `x` and Y position `y`, as a fixed
    /// point number.
    #[allow(
        clippy::cast_sign_loss,
        reason = "HeightMap::height's uint x + y * dim_x, with the int dim_x promoted to uint"
    )]
    #[inline]
    fn height(&mut self, x: u32, y: u32) -> &mut Height {
        &mut self.h[x.wrapping_add(y.wrapping_mul(self.dim_x as u32)) as usize]
    }
}

/// Global height map instance.
static HEIGHT_MAP: GameState<HeightMap> = GameState::new(HeightMap {
    h: Vec::new(),
    dim_x: 0,
    size_x: 0,
    size_y: 0,
});

/// `I2H`: conversion from int to Height.
#[allow(
    clippy::cast_possible_truncation,
    reason = "I2H's int result returned as Height (int16_t)"
)]
const fn i2h(i: i32) -> Height {
    (i << HEIGHT_DECIMAL_BITS) as Height
}

/// `H2I`: conversion from Height to int.
fn h2i(i: Height) -> i32 {
    i32::from(i) >> HEIGHT_DECIMAL_BITS
}

/// `A2H`: conversion from Amplitude to Height.
#[allow(
    clippy::cast_possible_truncation,
    reason = "A2H's int result returned as Height (int16_t)"
)]
const fn a2h(i: Amplitude) -> Height {
    (i >> (AMPLITUDE_DECIMAL_BITS - HEIGHT_DECIMAL_BITS)) as Height
}

/// Maximum number of TGP noise frequencies.
const MAX_TGP_FREQUENCIES: i32 = 10;

const WATER_PERCENT_FACTOR: i32 = 1024;

/// Desired water percentage (100% == 1024) - indexed by
/// `_settings_game.difficulty.quantity_sea_lakes`.
const WATER_PERCENT: [i64; 4] = [70, 170, 270, 420];

/// `TGPGetMaxHeight`: gets the maximum allowed height while generating a map based on
/// mapsize, terraintype, and the maximum height level.
///
/// Values should never be lower than 3 since the minimum snowline height is 2.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    reason = "TGPGetMaxHeight's uint map_size_bucket stored as int, std::min<uint> stored as int and I2H(...) - 1 returned as Height"
)]
fn tgp_get_max_height(s: &Services) -> Height {
    // Desired maximum height - indexed by:
    //  - _settings_game.difficulty.terrain_type
    //  - min(Map::LogX(), Map::LogY()) - MIN_MAP_SIZE_BITS
    //
    // It is indexed by map size as well as terrain type since the map size limits the height of
    // a usable mountain. For example, on a 64x64 map a 24 high single peak mountain (as if you
    // raised land 24 times in the center of the map) will leave only a ring of about 10 tiles
    // around the mountain to build on. On a 4096x4096 map, it won't cover any major part of the map.
    const MAX_HEIGHT: [[i32; (crate::map_type::MAX_MAP_SIZE_BITS - MIN_MAP_SIZE_BITS + 1)
        as usize]; 5] = [
        /* 64  128  256  512 1024 2048 4096 */
        [3, 3, 3, 3, 4, 5, 7],        // Very flat
        [5, 7, 8, 9, 14, 19, 31],     // Flat
        [8, 9, 10, 15, 23, 37, 61],   // Hilly
        [10, 11, 17, 19, 49, 63, 73], // Mountainous
        [12, 19, 25, 31, 67, 75, 87], // Alpinist
    ];

    let settings = s.settings();
    if u32::from(settings.terrain_type()) == CUSTOM_TERRAIN_TYPE_NUMBER_DIFFICULTY {
        // TGP never reaches this height; this means that if a user inputs "2",
        // it would create a flat map without the "+ 1". But that would
        // overflow on "255". So we reduce it by 1 to get back in range.
        return (i32::from(i2h(i32::from(settings.custom_terrain_type()) + 1)) - 1) as Height;
    }

    let map_size_bucket = s
        .map()
        .log_x
        .min(s.map_log_y())
        .wrapping_sub(MIN_MAP_SIZE_BITS) as i32;
    let mut max_height_from_table =
        MAX_HEIGHT[usize::from(settings.terrain_type())][map_size_bucket as usize];

    // If there is a manual map height limit, clamp to it.
    if settings.map_height_limit() != 0 {
        max_height_from_table =
            (max_height_from_table as u32).min(u32::from(settings.map_height_limit())) as i32;
    }

    i2h(max_height_from_table)
}

/// `GetEstimationTGPMapHeight`: get an overestimation of the highest peak TGP wants to
/// generate.
#[allow(
    clippy::cast_sign_loss,
    reason = "GetEstimationTGPMapHeight's int H2I(...) returned as uint"
)]
pub(crate) fn get_estimation_tgp_map_height(s: &Services) -> u32 {
    h2i(tgp_get_max_height(s)) as u32
}

/// `GetAmplitude`: get the amplitude associated with the currently selected smoothness and
/// maximum height level, for the frequency `frequency`.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    reason = "GetAmplitude's static_cast<int>(std::size(...)), its non-negative table index and (Amplitude)(double)"
)]
fn get_amplitude(s: &Services, frequency: i32) -> Amplitude {
    // Base noise amplitudes (multiplied by 1024) and indexed by "smoothness setting" and log2(frequency).
    const AMPLITUDES: [[Amplitude; 7]; 4] = [
        /* lowest frequency ...... highest (every corner) */
        [16000, 5600, 1968, 688, 240, 16, 16], // Very smooth
        [24000, 12800, 6400, 2700, 1024, 128, 16], // Smooth
        [32000, 19200, 12800, 8000, 3200, 256, 64], // Rough
        [48000, 24000, 19200, 16000, 8000, 512, 320], // Very rough
    ];
    // Extrapolation factors for ranges before the table.
    // The extrapolation is needed to account for the higher map heights. They need larger
    // areas with a particular gradient so that we are able to create maps without too
    // many steep slopes up to the wanted height level. It's definitely not perfect since
    // it will bring larger rectangles with similar slopes which makes the rectangular
    // behaviour of TGP more noticeable. However, these height differentiations cannot
    // happen over much smaller areas; we basically double the "range" to give a similar
    // slope for every doubling of map height.
    const EXTRAPOLATION_FACTORS: [f64; 4] = [3.3, 2.8, 2.3, 1.8];

    let smoothness = usize::from(s.settings().tgen_smoothness());

    // Get the table index, and return that value if possible.
    let mut index = frequency - MAX_TGP_FREQUENCIES + AMPLITUDES[smoothness].len() as i32;
    let mut amplitude = AMPLITUDES[smoothness][0.max(index) as usize];
    if index >= 0 {
        return amplitude;
    }

    // We need to extrapolate the amplitude.
    let extrapolation_factor = EXTRAPOLATION_FACTORS[smoothness];
    let mut height_range = i32::from(i2h(16));
    loop {
        amplitude = (extrapolation_factor * f64::from(amplitude)) as Amplitude;
        height_range <<= 1;
        index += 1;
        if index >= 0 {
            break;
        }
    }

    crate::math::clamp(
        (i32::from(tgp_get_max_height(s)) - height_range) / height_range,
        0,
        1,
    ) * amplitude
}

/// `IsValidXY`: check if a X/Y set are within the map.
fn is_valid_xy(hm: &HeightMap, x: i32, y: i32) -> bool {
    x >= 0 && x < hm.size_x && y >= 0 && y < hm.size_y
}

/// `AllocHeightMap`: allocate array of `(Map::SizeX() + 1) * (Map::SizeY() + 1)` heights and
/// init the `_height_map` structure members.
#[allow(
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    reason = "AllocHeightMap stores the uint Map::SizeX() and Map::SizeY() in int members and static_cast<size_t>s them"
)]
fn alloc_height_map(hm: &mut HeightMap, s: &Services) {
    native_assert!(hm.h.is_empty());

    let map = crate::map_func::World::new(s);
    hm.size_x = map.dimensions.size_x() as i32;
    hm.size_y = map.size_y() as i32;

    // Allocate memory block for height map row pointers
    let total_size = (hm.size_x + 1) as usize * (hm.size_y + 1) as usize;
    hm.dim_x = hm.size_x + 1;
    hm.h.resize(total_size, 0);
}

/// `FreeHeightMap`: free height map. It is the abort callback of generation's progress, so
/// it runs inside a cancelled `IncreaseGeneratingWorldProgress` too, and keeps the vector's
/// capacity as `std::vector::clear` does.
#[allow(unsafe_code)]
extern "C" fn free_height_map() {
    // SAFETY: The module's contract: this runs from a cancelled progress call or at the end
    // of `generate_terrain_perlin`, where none of its borrows is alive.
    unsafe { &mut *HEIGHT_MAP.get() }.h.clear();
}

/// `RandomHeight`: generates new random height in given amplitude (generated numbers will
/// range from - amplitude to + amplitude). `r_max` is the limit of the result.
#[allow(
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    reason = "RandomHeight's int 2 * r_max + 1 passed as uint32_t and RandomRange(...) - r_max converted to Amplitude"
)]
fn random_height(s: &Services, r_max: Amplitude) -> Height {
    // Spread height into range -r_max..+r_max
    a2h(s
        .random_range(r_max.wrapping_mul(2).wrapping_add(1) as u32)
        .wrapping_sub(r_max as u32) as Amplitude)
}

/// `HeightMapGenerate`: base Perlin noise generator - fills height map with raw Perlin noise.
///
/// This runs several iterations with increasing precision; the last iteration looks at
/// areas of 1 by 1 tiles, the second to last at 2 by 2 tiles and the initial
/// 2**`MAX_TGP_FREQUENCIES` by 2**`MAX_TGP_FREQUENCIES` tiles.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    reason = "HeightMapGenerate's (int)std::min(Map::LogX(), Map::LogY()), its non-negative int coordinates as uint and (h00 + h02) / 2 stored as Height"
)]
fn height_map_generate(hm: &mut HeightMap, s: &Services) {
    // Trying to apply noise to uninitialized height map
    native_assert!(!hm.h.is_empty());

    let start = (MAX_TGP_FREQUENCIES - s.map().log_x.min(s.map_log_y()) as i32).max(0);
    let mut first = true;

    for frequency in start..MAX_TGP_FREQUENCIES {
        let amplitude = get_amplitude(s, frequency);

        // Ignore zero amplitudes; it means our map isn't height enough for this
        // amplitude, so ignore it and continue with the next set of amplitude.
        if amplitude == 0 {
            continue;
        }

        let step: i32 = 1 << (MAX_TGP_FREQUENCIES - frequency - 1);

        if first {
            // This is first round, we need to establish base heights with step = size_min
            let mut y = 0;
            while y <= hm.size_y {
                let mut x = 0;
                while x <= hm.size_x {
                    let height = if amplitude > 0 {
                        random_height(s, amplitude)
                    } else {
                        0
                    };
                    *hm.height(x as u32, y as u32) = height;
                    x += step;
                }
                y += step;
            }
            first = false;
            continue;
        }

        // It is regular iteration round.
        // Interpolate height values at odd x, even y tiles
        let mut y = 0;
        while y <= hm.size_y {
            let mut x = 0;
            while x <= hm.size_x - 2 * step {
                let h00 = *hm.height(x as u32, y as u32);
                let h02 = *hm.height((x + 2 * step) as u32, y as u32);
                // `(h00 + h02) / 2`: the int division rounds towards zero, as `midpoint` does.
                let h01 = i32::from(h00).midpoint(i32::from(h02)) as Height;
                *hm.height((x + step) as u32, y as u32) = h01;
                x += 2 * step;
            }
            y += 2 * step;
        }

        // Interpolate height values at odd y tiles
        let mut y = 0;
        while y <= hm.size_y - 2 * step {
            let mut x = 0;
            while x <= hm.size_x {
                let h00 = *hm.height(x as u32, y as u32);
                let h20 = *hm.height(x as u32, (y + 2 * step) as u32);
                let h10 = i32::from(h00).midpoint(i32::from(h20)) as Height;
                *hm.height(x as u32, (y + step) as u32) = h10;
                x += step;
            }
            y += 2 * step;
        }

        // Add noise for next higher frequency (smaller steps)
        let mut y = 0;
        while y <= hm.size_y {
            let mut x = 0;
            while x <= hm.size_x {
                let noise = random_height(s, amplitude);
                let h = hm.height(x as u32, y as u32);
                *h = h.wrapping_add(noise);
                x += step;
            }
            y += step;
        }
    }
}

/// `HeightMapGetMinMaxAvg`: returns min, max and average height from height map.
#[allow(
    clippy::cast_possible_truncation,
    reason = "HeightMapGetMinMaxAvg's (Height)(h_accu / ...)"
)]
fn height_map_get_min_max_avg(hm: &mut HeightMap) -> (Height, Height, Height) {
    let mut h_accu: i64 = 0;
    let mut h_min = *hm.height(0, 0);
    let mut h_max = h_min;

    // Get h_min, h_max and accumulate heights into h_accu
    for &h in &hm.h {
        if h < h_min {
            h_min = h;
        }
        if h > h_max {
            h_max = h;
        }
        h_accu += i64::from(h);
    }

    // Get average height
    let h_avg = (h_accu / i64::from(hm.size_x * hm.size_y)) as Height;

    // Return required results
    (h_min, h_max, h_avg)
}

/// `HeightMapMakeHistogram`: fill the histogram `hist_buf`, whose first count is that of
/// the height `h_min`; the caller indexes it from that offset, as the original's returned
/// base point does.
#[allow(
    clippy::cast_sign_loss,
    reason = "HeightMapMakeHistogram's hist[h] with hist = hist_buf - h_min, at the non-negative h - h_min"
)]
fn height_map_make_histogram(hm: &HeightMap, h_min: Height, h_max: Height, hist_buf: &mut [i32]) {
    // Count the heights and fill the histogram
    for &h in &hm.h {
        native_assert!(h >= h_min);
        native_assert!(h <= h_max);
        hist_buf[(i32::from(h) - i32::from(h_min)) as usize] += 1;
    }
}

/// `HeightMapSineTransform`: applies sine wave redistribution onto height map.
#[allow(
    clippy::cast_possible_truncation,
    reason = "HeightMapSineTransform's (Height)(double)"
)]
fn height_map_sine_transform(hm: &mut HeightMap, s: &Services, h_min: Height, h_max: Height) {
    // No write, call or random draw in the loop can change the setting, so one load serves
    // every height.
    let landscape = s.settings().landscape();
    for h in &mut hm.h {
        if *h < h_min {
            continue;
        }

        // Transform height into 0..1 space
        let mut fheight = f64::from(i32::from(*h) - i32::from(h_min))
            / f64::from(i32::from(h_max) - i32::from(h_min));
        // Apply sine transform depending on landscape type
        match landscape {
            LandscapeType::Toyland | LandscapeType::Temperate => {
                // Move and scale 0..1 into -1..+1
                fheight = 2.0 * fheight - 1.0;
                // Sine transform
                fheight = (fheight * M_PI_2).sin();
                // Transform it back from -1..1 into 0..1 space; `0.5 * (fheight + 1)`, which
                // `midpoint` computes with the same rounding for these magnitudes.
                fheight = fheight.midpoint(1.0);
            }

            LandscapeType::Arctic => {
                // Arctic terrain needs special height distribution.
                // Redistribute heights to have more tiles at highest (75%..100%) range
                let sine_upper_limit = 0.75;
                let linear_compression = 2.0;
                if fheight >= sine_upper_limit {
                    // Over the limit we do linear compression up
                    fheight = 1.0 - (1.0 - fheight) / linear_compression;
                } else {
                    let m = 1.0 - (1.0 - sine_upper_limit) / linear_compression;
                    // Get 0..sine_upper_limit into -1..1
                    fheight = 2.0 * fheight / sine_upper_limit - 1.0;
                    // Sine wave transform
                    fheight = (fheight * M_PI_2).sin();
                    // Get -1..1 back to 0..(1 - (1 - sine_upper_limit) / linear_compression) == 0.0..m
                    fheight = fheight.midpoint(1.0) * m;
                }
            }

            LandscapeType::Tropic => {
                // Desert terrain needs special height distribution.
                // Half of tiles should be at lowest (0..25%) heights
                let sine_lower_limit = 0.5;
                let linear_compression = 2.0;
                if fheight <= sine_lower_limit {
                    // Under the limit we do linear compression down
                    fheight /= linear_compression;
                } else {
                    let m = sine_lower_limit / linear_compression;
                    // Get sine_lower_limit..1 into -1..1
                    fheight = 2.0 * ((fheight - sine_lower_limit) / (1.0 - sine_lower_limit)) - 1.0;
                    // Sine wave transform
                    fheight = (fheight * M_PI_2).sin();
                    // Get -1..1 back to (sine_lower_limit / linear_compression)..1.0
                    fheight = 0.5 * ((1.0 - m) * fheight + (1.0 + m));
                }
            }

            _ => crate::services_assert::not_reached(),
        }
        // Transform it back into h_min..h_max space
        *h =
            (fheight * f64::from(i32::from(h_max) - i32::from(h_min)) + f64::from(h_min)) as Height;
        if *h < 0 {
            *h = i2h(0);
        }
        if *h >= h_max {
            *h = h_max.wrapping_sub(1);
        }
    }
}

/// Basically scale height X to height Y. Everything in between is interpolated.
#[derive(Clone, Copy)]
struct ControlPoint {
    /// The height to scale from.
    x: Height,
    /// The height to scale to.
    y: Height,
}

/// `HeightMapCurves`: additional map variety is provided by applying different curve maps
/// to different parts of the map. A randomized low resolution grid contains which curve map
/// to use on each part of the make. This filtered non-linearly to smooth out transitions
/// between curves, so each tile could have between 100% of one map applied or 25% of four
/// maps.
///
/// The curve maps define different land styles, i.e. lakes, low-lands, hills and mountain
/// ranges, although these are dependent on the landscape style chosen as well.
///
/// The level parameter dictates the resolution of the grid. A low resolution grid will
/// result in larger continuous areas of a land style, a higher resolution grid splits the
/// style into smaller areas. `level` is a rough indication of the size of the grid
/// sections to style. Small level means large grid sections.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    reason = "HeightMapCurves' (Height), (int), (uint) and (float) casts, its int coordinates promoted to uint and float, and its float results stored as Height"
)]
fn height_map_curves(hm: &mut HeightMap, s: &Services, level: u32) {
    let mh = (i32::from(tgp_get_max_height(s)) - i32::from(i2h(1))) as Height; // height levels above sea level only

    // Scaled curve maps; value is in height_ts.
    let scale = |fraction: f64| (fraction * f64::from(mh)) as Height; // F(fraction)
    // Basically scale height X to height Y. Everything in between is interpolated:
    // `x` is the height to scale from, `y` the height to scale to.
    let p = |x: f64, y: f64| ControlPoint {
        x: scale(x),
        y: scale(y),
    };
    let curve_map_1 = [p(0.0, 0.0), p(0.8, 0.13), p(1.0, 0.4)];
    let curve_map_2 = [p(0.0, 0.0), p(0.53, 0.13), p(0.8, 0.27), p(1.0, 0.6)];
    let curve_map_3 = [p(0.0, 0.0), p(0.53, 0.27), p(0.8, 0.57), p(1.0, 0.8)];
    let curve_map_4 = [
        p(0.0, 0.0),
        p(0.4, 0.3),
        p(0.7, 0.8),
        p(0.92, 0.99),
        p(1.0, 0.99),
    ];

    let curve_maps: [&[ControlPoint]; 4] = [&curve_map_1, &curve_map_2, &curve_map_3, &curve_map_4];

    let mut ht: [Height; 4] = [0; 4];

    // Set up a grid to choose curve maps based on location; attempt to get a somewhat square grid
    let factor = (hm.size_x as f32 / hm.size_y as f32).sqrt();
    // `(uint)Clamp((int)(side + 0.5), 1, 128)` of each float side of the grid.
    let grid = |side: f32| crate::math::clamp((f64::from(side) + 0.5) as i32, 1, 128) as u32;
    let sx = grid((1_i32 << level) as f32 * factor);
    let sy = grid((1_i32 << level) as f32 / factor);
    let mut c = vec![0_u8; sx as usize * sy as usize];

    for i in 0..sx * sy {
        c[i as usize] = s.random_range(curve_maps.len() as u32) as u8;
    }

    // Apply curves
    for x in 0..hm.size_x {
        // Get our X grid positions and bi-linear ratio
        let fx = sx.wrapping_mul(x as u32) as f32 / hm.size_x as f32 + 1.0;
        let mut x1 = fx as u32;
        let mut x2 = x1;
        let mut xr = 2.0 * (fx - x1 as f32) - 1.0;
        xr = (f64::from(xr) * M_PI_2).sin() as f32;
        xr = (f64::from(xr) * M_PI_2).sin() as f32;
        xr = xr.midpoint(1.0); // 0.5f * (xr + 1.0f)
        let xri = 1.0 - xr;

        if x1 > 0 {
            x1 -= 1;
            if x2 >= sx {
                x2 -= 1;
            }
        }

        for y in 0..hm.size_y {
            // Get our Y grid position and bi-linear ratio
            let fy = sy.wrapping_mul(y as u32) as f32 / hm.size_y as f32 + 1.0;
            let mut y1 = fy as u32;
            let mut y2 = y1;
            let mut yr = 2.0 * (fy - y1 as f32) - 1.0;
            yr = (f64::from(yr) * M_PI_2).sin() as f32;
            yr = (f64::from(yr) * M_PI_2).sin() as f32;
            yr = yr.midpoint(1.0); // 0.5f * (yr + 1.0f)
            let yri = 1.0 - yr;

            if y1 > 0 {
                y1 -= 1;
                if y2 >= sy {
                    y2 -= 1;
                }
            }

            let corner_a = u32::from(c[(x1 + sx * y1) as usize]);
            let corner_b = u32::from(c[(x1 + sx * y2) as usize]);
            let corner_c = u32::from(c[(x2 + sx * y1) as usize]);
            let corner_d = u32::from(c[(x2 + sx * y2) as usize]);

            // Bitmask of which curve maps are chosen, so that we do not bother
            // calculating a curve which won't be used.
            let mut corner_bits: u32 = 0;
            corner_bits |= 1 << corner_a;
            corner_bits |= 1 << corner_b;
            corner_bits |= 1 << corner_c;
            corner_bits |= 1 << corner_d;

            let h = hm.height(x as u32, y as u32);

            // Do not touch sea level
            if *h < i2h(1) {
                continue;
            }

            // Only scale above sea level
            *h = h.wrapping_sub(i2h(1));

            // Apply all curve maps that are used on this tile.
            for (t, cm) in curve_maps.iter().enumerate() {
                if !crate::bitmath_func::has_bit(corner_bits, t as u8) {
                    continue;
                }

                let mut found = false;
                for i in 0..cm.len() - 1 {
                    let p1 = cm[i];
                    let p2 = cm[i + 1];

                    if *h >= p1.x && *h < p2.x {
                        ht[t] = (i32::from(p1.y)
                            + (i32::from(*h) - i32::from(p1.x))
                                * (i32::from(p2.y) - i32::from(p1.y))
                                / (i32::from(p2.x) - i32::from(p1.x)))
                            as Height;
                        found = true;
                        break;
                    }
                }
                native_assert!(found);
            }

            // Apply interpolation of curve map results.
            *h = ((f32::from(ht[corner_a as usize]) * yri + f32::from(ht[corner_b as usize]) * yr)
                * xri
                + (f32::from(ht[corner_c as usize]) * yri + f32::from(ht[corner_d as usize]) * yr)
                    * xr) as Height;

            // Re-add sea level
            *h = h.wrapping_add(i2h(1));
        }
    }
}

/// `HeightMapAdjustWaterLevel`: adjusts heights in height map to contain required amount of
/// water tiles.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "HeightMapAdjustWaterLevel's std::vector<int>(h_max - h_min + 1), hist[h_water_level] at the non-negative offset from h_min and its (Height) of an int"
)]
fn height_map_adjust_water_level(hm: &mut HeightMap, water_percent: i64, h_max_new: Height) {
    let (h_min, h_max, _h_avg) = height_map_get_min_max_avg(hm);

    // Allocate histogram buffer and clear its cells
    let mut hist_buf = vec![0_i32; (i32::from(h_max) - i32::from(h_min) + 1) as usize];
    // Fill histogram
    height_map_make_histogram(hm, h_min, h_max, &mut hist_buf);
    let hist = |h: Height| hist_buf[(i32::from(h) - i32::from(h_min)) as usize];

    // How many water tiles do we want?
    let desired_water_tiles = water_percent * i64::from(hm.size_x) * i64::from(hm.size_y)
        / i64::from(WATER_PERCENT_FACTOR);

    // Raise water_level and accumulate values from histogram until we reach required number of water tiles
    let mut h_water_level = h_min;
    let mut water_tiles: i64 = 0;
    while h_water_level < h_max {
        water_tiles += i64::from(hist(h_water_level));
        if water_tiles >= desired_water_tiles {
            break;
        }
        h_water_level += 1;
    }

    // We now have the proper water level value.
    // Transform the height map into new (normalized) height map:
    //   values from range: h_min..h_water_level will become negative so it will be clamped to 0
    //   values from range: h_water_level..h_max are transformed into 0..h_max_new
    //   where h_max_new is depending on terrain type and map size.
    for h in &mut hm.h {
        // Transform height from range h_water_level..h_max into 0..h_max_new range
        *h = ((i32::from(h_max_new) * (i32::from(*h) - i32::from(h_water_level))
            / (i32::from(h_max) - i32::from(h_water_level))) as Height)
            .wrapping_add(i2h(1));
        // Make sure all values are in the proper range (0..h_max_new)
        if *h < 0 {
            *h = i2h(0);
        }
        if *h >= h_max_new {
            *h = h_max_new.wrapping_sub(1);
        }
    }
}

/// `HeightMapCoastLines`: this routine sculpts in from the edge a random amount, again a
/// Perlin sequence, to avoid the rigid flat-edge slopes that were present before. The
/// Perlin noise map doesn't know where we are going to slice across, and so we often cut
/// straight through high terrain. The smoothing routine makes it legal, gradually
/// increasing up from the edge to the original terrain height. By cutting parts of this
/// away, it gives a far more irregular edge to the map-edge. Sometimes it works
/// beautifully with the existing sea & lakes, and creates a very realistic coastline.
/// Other times the variation is less, and the map-edge shows its cliff-like roots.
///
/// This routine may be extended to randomly sculpt the height of the terrain near the
/// edge. This will have the coast edge at low level (1-3), rising in smoothed steps inland
/// to about 15 tiles in. This should make it look as though the map has been built for
/// the map size, rather than a slice through a larger map.
///
/// Please note that all the small numbers; 53, 101, 167, etc. are small primes to help
/// give the perlin noise a bit more of a random feel.
#[allow(
    clippy::cast_sign_loss,
    reason = "HeightMapCoastLines' non-negative int coordinates passed to HeightMap::height as uint"
)]
fn height_map_coast_lines(hm: &mut HeightMap, s: &Services, water_borders: BorderFlags) {
    let settings = s.settings();
    let smallest_size = i32::from(settings.map_x().min(settings.map_y()));
    let margin = 4;
    // `generation_seed`, which `int_noise` reads and nothing below writes.
    let seed = settings.generation_seed();
    let noise = |x: i32, y: i32, p: f64, prime: i32| {
        perlin_coast_noise_2d(f64::from(x), f64::from(y), p, prime, seed)
    };
    let base = f64::from(smallest_size * smallest_size / 64);

    // Lower to sea level
    for y in 0..=hm.size_y {
        if water_borders.test(BorderFlag::NorthEast) {
            // Top right
            let mut max_x = ((noise(hm.size_y - y, y, 0.9, 53) + 0.25) * 5.0
                + (noise(y, y, 0.35, 179) + 1.0) * 12.0)
                .abs();
            max_x = (base + max_x).max(base + f64::from(margin) - max_x);
            if smallest_size < 8 && max_x > 5.0 {
                max_x /= 1.5;
            }
            let mut x = 0;
            while f64::from(x) < max_x {
                *hm.height(x as u32, y as u32) = 0;
                x += 1;
            }
        }

        if water_borders.test(BorderFlag::SouthWest) {
            // Bottom left
            let mut max_x = ((noise(hm.size_y - y, y, 0.85, 101) + 0.3) * 6.0
                + (noise(y, y, 0.45, 67) + 0.75) * 8.0)
                .abs();
            max_x = (base + max_x).max(base + f64::from(margin) - max_x);
            if smallest_size < 8 && max_x > 5.0 {
                max_x /= 1.5;
            }
            let mut x = hm.size_x;
            while f64::from(x) > f64::from(hm.size_x - 1) - max_x {
                *hm.height(x as u32, y as u32) = 0;
                x -= 1;
            }
        }
    }

    // Lower to sea level
    for x in 0..=hm.size_x {
        if water_borders.test(BorderFlag::NorthWest) {
            // Top left
            let mut max_y = ((noise(x, hm.size_y / 2, 0.9, 167) + 0.4) * 5.0
                + (noise(x, hm.size_y / 3, 0.4, 211) + 0.7) * 9.0)
                .abs();
            max_y = (base + max_y).max(base + f64::from(margin) - max_y);
            if smallest_size < 8 && max_y > 5.0 {
                max_y /= 1.5;
            }
            let mut y = 0;
            while f64::from(y) < max_y {
                *hm.height(x as u32, y as u32) = 0;
                y += 1;
            }
        }

        if water_borders.test(BorderFlag::SouthEast) {
            // Bottom right
            let mut max_y = ((noise(x, hm.size_y / 3, 0.85, 71) + 0.25) * 6.0
                + (noise(x, hm.size_y / 3, 0.35, 193) + 0.75) * 12.0)
                .abs();
            max_y = (base + max_y).max(base + f64::from(margin) - max_y);
            if smallest_size < 8 && max_y > 5.0 {
                max_y /= 1.5;
            }
            let mut y = hm.size_y;
            while f64::from(y) > f64::from(hm.size_y - 1) - max_y {
                *hm.height(x as u32, y as u32) = 0;
                y -= 1;
            }
        }
    }
}

/// `HeightMapSmoothCoastInDirection`: start at given point, move in given direction, find
/// and Smooth coast in that direction.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    reason = "HeightMapSmoothCoastInDirection's static_cast<Height>(std::min<uint>(h, h_prev + (4 + depth))) and its valid int coordinates as uint"
)]
fn height_map_smooth_coast_in_direction(
    hm: &mut HeightMap,
    org_x: i32,
    org_y: i32,
    dir_x: i32,
    dir_y: i32,
) {
    const MAX_COAST_DIST_FROM_EDGE: i32 = 35;
    const MAX_COAST_SMOOTH_DEPTH: i32 = 35;

    let mut h_prev = i2h(1);

    native_assert!(is_valid_xy(hm, org_x, org_y));

    // Search for the coast (first non-water tile)
    let (mut x, mut y, mut ed) = (org_x, org_y, 0); // ed: coast distance from edge
    while is_valid_xy(hm, x, y) && ed < MAX_COAST_DIST_FROM_EDGE {
        // Coast found?
        if *hm.height(x as u32, y as u32) >= i2h(1) {
            break;
        }

        // Coast found in the neighbourhood?
        if is_valid_xy(hm, x + dir_y, y + dir_x)
            && *hm.height((x + dir_y) as u32, (y + dir_x) as u32) > 0
        {
            break;
        }

        // Coast found in the neighbourhood on the other side
        if is_valid_xy(hm, x - dir_y, y - dir_x)
            && *hm.height((x - dir_y) as u32, (y - dir_x) as u32) > 0
        {
            break;
        }
        x += dir_x;
        y += dir_y;
        ed += 1;
    }

    // Coast found or max_coast_dist_from_edge has been reached.
    // Soften the coast slope
    let mut depth = 0;
    while is_valid_xy(hm, x, y) && depth <= MAX_COAST_SMOOTH_DEPTH {
        let mut h = *hm.height(x as u32, y as u32);
        h = (h as u32).min((i32::from(h_prev) + (4 + depth)) as u32) as Height; // coast softening formula
        *hm.height(x as u32, y as u32) = h;
        h_prev = h;
        depth += 1;
        x += dir_x;
        y += dir_y;
    }
}

/// `HeightMapSmoothCoasts`: smooth coasts by modulating height of tiles close to map edges
/// with cosine of distance from edge.
fn height_map_smooth_coasts(hm: &mut HeightMap, water_borders: BorderFlags) {
    // First Smooth NW and SE coasts (y close to 0 and y close to size_y)
    for x in 0..hm.size_x {
        if water_borders.test(BorderFlag::NorthWest) {
            height_map_smooth_coast_in_direction(hm, x, 0, 0, 1);
        }
        if water_borders.test(BorderFlag::SouthEast) {
            height_map_smooth_coast_in_direction(hm, x, hm.size_y - 1, 0, -1);
        }
    }
    // First Smooth NE and SW coasts (x close to 0 and x close to size_x)
    for y in 0..hm.size_y {
        if water_borders.test(BorderFlag::NorthEast) {
            height_map_smooth_coast_in_direction(hm, 0, y, 1, 0);
        }
        if water_borders.test(BorderFlag::SouthWest) {
            height_map_smooth_coast_in_direction(hm, hm.size_x - 1, y, -1, 0);
        }
    }
}

/// `HeightMapSmoothSlopes`: this routine provides the essential cleanup necessary before
/// OTTD can display the terrain. When generated, the terrain heights can jump more than one
/// level between tiles. This routine smooths out those differences so that the most it can
/// change is one level. When OTTD can support cliffs, this routine may not be necessary.
#[allow(
    clippy::cast_sign_loss,
    reason = "HeightMapSmoothSlopes' non-negative int coordinates passed to HeightMap::height as uint"
)]
fn height_map_smooth_slopes(hm: &mut HeightMap, dh_max: Height) {
    for y in 0..=hm.size_y {
        for x in 0..=hm.size_x {
            let h_max = (*hm.height((if x > 0 { x - 1 } else { x }) as u32, y as u32))
                .min(*hm.height(x as u32, (if y > 0 { y - 1 } else { y }) as u32))
                .wrapping_add(dh_max);
            if *hm.height(x as u32, y as u32) > h_max {
                *hm.height(x as u32, y as u32) = h_max;
            }
        }
    }
    for y in (0..=hm.size_y).rev() {
        for x in (0..=hm.size_x).rev() {
            let h_max = (*hm.height((if x < hm.size_x { x + 1 } else { x }) as u32, y as u32))
                .min(*hm.height(x as u32, (if y < hm.size_y { y + 1 } else { y }) as u32))
                .wrapping_add(dh_max);
            if *hm.height(x as u32, y as u32) > h_max {
                *hm.height(x as u32, y as u32) = h_max;
            }
        }
    }
}

/// `HeightMapNormalize`: height map terraform post processing:
///  - water level adjusting
///  - coast Smoothing
///  - slope Smoothing
///  - height histogram redistribution by sine wave transform
#[allow(
    clippy::cast_possible_truncation,
    reason = "HeightMapNormalize's Height roughness = 7 + 3 * tgen_smoothness and GB(Random(), 0, 4) stored in the uint8_t BorderFlags"
)]
fn height_map_normalize(hm: &mut HeightMap, s: &Services) {
    let settings = s.settings();
    let water_percent: i64 =
        if u32::from(settings.quantity_sea_lakes()) == CUSTOM_SEA_LEVEL_NUMBER_DIFFICULTY {
            i64::from(i32::from(settings.custom_sea_level()) * WATER_PERCENT_FACTOR / 100)
        } else {
            WATER_PERCENT[usize::from(settings.quantity_sea_lakes())]
        };
    let h_max_new = tgp_get_max_height(s);
    let roughness = (7 + 3 * i32::from(settings.tgen_smoothness())) as Height;

    height_map_adjust_water_level(hm, water_percent, h_max_new);

    let mut water_borders = if settings.freeform_edges() {
        settings.water_borders()
    } else {
        BORDERFLAGS_ALL
    };
    if water_borders == BorderFlags::from_element(BorderFlag::Random) {
        water_borders = BorderFlags::from_base(crate::bitmath_func::gb(s.random(), 0, 4) as u8);
    }

    height_map_coast_lines(hm, s, water_borders);
    height_map_smooth_slopes(hm, roughness);

    height_map_smooth_coasts(hm, water_borders);
    height_map_smooth_slopes(hm, roughness);

    height_map_sine_transform(hm, s, i2h(1), h_max_new);

    if settings.variety() > 0 {
        height_map_curves(hm, s, u32::from(settings.variety()));
    }
}

/// `int_noise`: the Perlin Noise calculation using large primes.
/// The initial number is adjusted by two values; the `generation_seed`, here `seed`, and
/// the passed parameter; prime.
/// prime is used to allow the perlin noise generator to create useful random numbers from
/// slightly different series.
#[allow(
    clippy::cast_sign_loss,
    reason = "int_noise's long x, y and prime, of which only the low 31 result bits are observed"
)]
fn int_noise(x: i32, y: i32, prime: i32, seed: u32) -> f64 {
    // C++ long is 64 bits on LP64 and 32 on Windows. Only the low 31 bits of the result
    // are observed, and the polynomial's low bits depend only on its operands' low bits,
    // so wrapping 32-bit arithmetic gives the same bits on both.
    let mut n = (x as u32)
        .wrapping_add((y as u32).wrapping_mul(prime as u32))
        .wrapping_add(seed);

    n = n.wrapping_shl(13) ^ n;

    // Pseudo-random number generator, using several large primes
    1.0 - f64::from(
        n.wrapping_mul(n.wrapping_mul(n).wrapping_mul(15731).wrapping_add(789_221))
            .wrapping_add(1_376_312_589)
            & 0x7fff_ffff,
    ) / 1_073_741_824.0
}

/// `linear_interpolate`: this routine determines the interpolated value between a and b.
fn linear_interpolate(a: f64, b: f64, x: f64) -> f64 {
    a + x * (b - a)
}

/// `interpolated_noise`: this routine returns the smoothed interpolated noise for an x and
/// y, using the values from the surrounding positions.
#[allow(
    clippy::cast_possible_truncation,
    reason = "interpolated_noise's (int)x and (int)y"
)]
fn interpolated_noise(x: f64, y: f64, prime: i32, seed: u32) -> f64 {
    let integer_x = x as i32;
    let integer_y = y as i32;

    let fractional_x = x - f64::from(integer_x);
    let fractional_y = y - f64::from(integer_y);

    let v1 = int_noise(integer_x, integer_y, prime, seed);
    let v2 = int_noise(integer_x + 1, integer_y, prime, seed);
    let v3 = int_noise(integer_x, integer_y + 1, prime, seed);
    let v4 = int_noise(integer_x + 1, integer_y + 1, prime, seed);

    let i1 = linear_interpolate(v1, v2, fractional_x);
    let i2 = linear_interpolate(v3, v4, fractional_x);

    linear_interpolate(i1, i2, fractional_y)
}

/// `perlin_coast_noise_2D`: this is a similar function to the main perlin noise
/// calculation, but uses the value p passed as a parameter rather than selected from the
/// predefined sequences. as you can guess by its title, i use this to create the indented
/// coastline, which is just another perlin sequence.
fn perlin_coast_noise_2d(x: f64, y: f64, p: f64, prime: i32, seed: u32) -> f64 {
    let mut total = 0.0;

    for i in 0..6 {
        let frequency = f64::from(1 << i);
        // The platform pow, as C++ pow(p, (double)i) calls it.
        let amplitude = p.powf(f64::from(i));

        total += interpolated_noise((x * frequency) / 64.0, (y * frequency) / 64.0, prime, seed)
            * amplitude;
    }

    total
}

/// `TgenSetTileHeight`: a small helper function to initialize the terrain.
fn tgen_set_tile_height(
    world: &World<'_>,
    view: &crate::map_func::World<'_>,
    tile: TileIndex,
    height: i32,
) {
    crate::tile_map::set_tile_height(view, tile, height.cast_unsigned());

    // Only clear the tiles within the map area.
    if crate::tile_map::is_inner_tile(view, tile, || world.s.settings().freeform_edges()) {
        view.make_clear(tile, crate::clear_map::ClearGround::CLEAR_GRASS, 3);
    }
}

/// `GenerateTerrainPerlin`: the main new land generator using Perlin noise. Desert
/// landscape is handled different to all others to give a desert valley between two high
/// mountains. Clearly if a low height terrain (flat/very flat) is chosen, then the tropic
/// areas won't be high enough, and there will be very little tropic on the map. Thus
/// Tropic works best on Hilly or Mountainous.
///
/// It returns false where a progress call was cancelled, after the cancellation ran
/// `free_height_map`, the abort callback it registers.
#[allow(
    clippy::cast_sign_loss,
    reason = "GenerateTerrainPerlin's non-negative int coordinates passed to TileXY and HeightMap::height as uint"
)]
#[allow(unsafe_code)]
pub(crate) fn generate_terrain_perlin(world: &World<'_>, frame: *mut Frame) -> bool {
    let s = world.s;
    {
        // SAFETY: The module's contract; this borrow ends before the progress call.
        let hm = unsafe { &mut *HEIGHT_MAP.get() };
        alloc_height_map(hm, s);
        crate::genworld::generate_world_set_abort_callback(Some(free_height_map));

        height_map_generate(hm, s);
    }

    if !world.increase_progress(frame, GenWorldProgress::GWP_LANDSCAPE) {
        crate::witness::hit(crate::witness::GENERATION_TGP_ABORT);
        return false;
    }

    {
        // SAFETY: As above; this borrow ends before the progress call.
        let hm = unsafe { &mut *HEIGHT_MAP.get() };
        height_map_normalize(hm, s);
    }

    if !world.increase_progress(frame, GenWorldProgress::GWP_LANDSCAPE) {
        crate::witness::hit(crate::witness::GENERATION_TGP_ABORT);
        return false;
    }

    // First make sure the tiles at the north border are void tiles if needed.
    if s.settings().freeform_edges() {
        world.void_top_edges();
    }

    let max_height = h2i(tgp_get_max_height(s));

    // Transfer height map into OTTD map
    // No progress call runs inside this loop, so one map view and one borrow of the height
    // map span it.
    let view = crate::map_func::World::new(s);
    // SAFETY: As above; `MakeClear` and the map writes leave `_height_map` alone, and the
    // borrow ends before `free_height_map`.
    let hm = unsafe { &mut *HEIGHT_MAP.get() };
    for y in 0..hm.size_y {
        for x in 0..hm.size_x {
            let height = crate::math::clamp(h2i(*hm.height(x as u32, y as u32)), 0, max_height);
            tgen_set_tile_height(
                world,
                &view,
                view.dimensions.tile_xy(x as u32, y as u32),
                height,
            );
        }
    }

    free_height_map();
    crate::genworld::generate_world_set_abort_callback(None);
    true
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    static FAILED_CHECKS: AtomicU32 = AtomicU32::new(0);
    extern "C" fn count_failed_check(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
        FAILED_CHECKS.fetch_add(1, Ordering::Relaxed);
    }

    /// `AllocHeightMap` asserts that the height map is empty (`tgp.cpp:328`), and
    /// `HeightMapMakeHistogram` that each height lies within the bounds it is given
    /// (`tgp.cpp:452` and `:453`); generation never fails them.
    #[test]
    fn alloc_and_histogram_report_the_original_assertions() {
        if crate::services_assert::isolate_test_check(
            "tgp::tests::alloc_and_histogram_report_the_original_assertions",
            count_failed_check,
        ) {
            return;
        }
        let s = crate::services::Services {
            map: crate::map_func::fixture::statics(),
            ..crate::test_tables::SHARED
        };
        // A 64 by 128 map: `Map::SizeX()` from its width, `Map::SizeY()` from its size.
        crate::map_func::fixture::set(
            crate::map_func::TileTypeAllocation {
                base: std::ptr::null(),
                extended: std::ptr::null(),
                count: 64 * 128,
                assertions: true,
            },
            6,
        );

        let mut hm = super::HeightMap {
            h: Vec::new(),
            dim_x: 0,
            size_x: 0,
            size_y: 0,
        };
        super::alloc_height_map(&mut hm, &s);
        assert_eq!(FAILED_CHECKS.load(Ordering::Relaxed), 0);
        assert_eq!(
            (hm.size_x, hm.size_y, hm.dim_x, hm.h.len()),
            (64, 128, 65, 65 * 129)
        );

        // The map is not empty: the assertion fails, and the vector is resized as it was.
        super::alloc_height_map(&mut hm, &s);
        assert_eq!(FAILED_CHECKS.load(Ordering::Relaxed), 1);
        assert_eq!(hm.h.len(), 65 * 129);

        *hm.height(3, 2) = 9;
        *hm.height(0, 0) = -4;
        let mut hist = [0_i32; 16];
        // Every height lies in -4..=11.
        super::height_map_make_histogram(&hm, -4, 11, &mut hist);
        assert_eq!(FAILED_CHECKS.load(Ordering::Relaxed), 1);
        assert_eq!((hist[0], hist[4], hist[13]), (1, 65 * 129 - 2, 1));

        // The height 9 is above the bounds -4..=8: `h <= h_max` fails once, and the count
        // lands where the original's would.
        let mut hist = [0_i32; 16];
        super::height_map_make_histogram(&hm, -4, 8, &mut hist);
        assert_eq!(FAILED_CHECKS.load(Ordering::Relaxed), 2);
        assert_eq!(hist[13], 1);
    }

    /// `HeightMapMakeHistogram` asserts `h >= h_min` (`tgp.cpp:452`) before it counts the
    /// height below the buffer: the child ends at that assertion.
    #[test]
    fn histogram_asserts_each_height_is_at_least_its_minimum() {
        if crate::services_assert::isolate_test_exit(
            "tgp::tests::histogram_asserts_each_height_is_at_least_its_minimum",
        ) {
            return;
        }
        let hm = super::HeightMap {
            h: vec![2, 1, 3],
            dim_x: 2,
            size_x: 1,
            size_y: 1,
        };
        let mut hist = [0_i32; 2];
        super::height_map_make_histogram(&hm, 2, 3, &mut hist);
        unreachable!("the height 1 is below the minimum 2");
    }

    /// A map of 64 by 64 tiles with the settings and draws of a Terragenesis world.
    fn map_to_generate() -> crate::map_func::fixture::TestMap {
        use crate::test_kit::leak;
        thread_local! {
            static STATE: std::cell::Cell<u32> = const { std::cell::Cell::new(1) };
        }
        extern "C" fn random(_: *mut std::ffi::c_void) -> u32 {
            STATE.set(
                STATE
                    .get()
                    .wrapping_mul(0x0019_660D)
                    .wrapping_add(0x3C6E_F35F),
            );
            STATE.get()
        }
        let settings = leak(crate::settings_type::SettingAddresses {
            custom_terrain_type: leak(30),
            freeform_edges: leak(true),
            generation_seed: Box::into_raw(Box::new(5)),
            land_generator: leak(1),
            landscape: leak(0),
            map_height_limit: Box::into_raw(Box::new(30)),
            map_x: leak(6),
            map_y: leak(6),
            quantity_sea_lakes: leak(1),
            terrain_type: leak(2),
            tgen_smoothness: leak(1),
            variety: leak(0),
            water_borders: leak(0xF),
            ..crate::settings_type::SettingAddresses::NULL
        });
        crate::map_func::fixture::TestMap::new(6, 6).with_shared(|s| {
            s.settings = settings;
            s.random = random;
        })
    }

    /// Generation cancelled at each of its first three progress calls, which the native frame
    /// answers by running the registered abort callback and unwinding. Terragenesis has
    /// registered nothing at the first, `GenerateLandscape`'s own; at the two after it, which
    /// follow the noise and the normalised heights, `FreeHeightMap` runs and leaves the height
    /// map empty, so the next generation can allocate it. No tile is written.
    #[test]
    #[expect(unsafe_code, reason = "drives generation over the test's own tables")]
    fn a_cancelled_generation_frees_the_height_map() {
        use crate::genworld::{GenWorldMode, GenWorldProgress, abortp};
        use crate::heightmap::Input;
        use crate::landscape_generation::{Frame, GenerationServices, generate_landscape};
        use crate::test_tables::{unreachable1, unreachable2};
        use std::cell::Cell;
        thread_local! {
            /// The progress calls left before the cancellation.
            static LEFT: Cell<u32> = const { Cell::new(0) };
            /// Whether an abort callback was registered at the cancellation, and the lengths
            /// of the height map before and after it ran.
            static CANCELLED: Cell<Option<(bool, usize, usize)>> = const { Cell::new(None) };
        }
        fn heights() -> usize {
            // SAFETY: No generation borrows the height map across a progress call.
            unsafe { &*super::HEIGHT_MAP.get() }.h.len()
        }
        fn progress() -> bool {
            if LEFT.get() > 0 {
                LEFT.set(LEFT.get() - 1);
                return true;
            }
            let before = heights();
            let callback = abortp();
            if let Some(callback) = callback {
                callback();
            }
            CANCELLED.set(Some((callback.is_some(), before, heights())));
            false
        }
        extern "C" fn set_progress(_: *mut Frame, stage: GenWorldProgress, total: u32) -> bool {
            assert!(stage == GenWorldProgress::GWP_LANDSCAPE && total == 4);
            progress()
        }
        extern "C" fn increase_progress(_: *mut Frame, stage: GenWorldProgress) -> bool {
            assert!(stage == GenWorldProgress::GWP_LANDSCAPE);
            progress()
        }
        if crate::services_assert::isolate_test_check(
            "tgp::tests::a_cancelled_generation_frees_the_height_map",
            count_failed_check,
        ) {
            return;
        }
        let map = map_to_generate();
        let table = GenerationServices {
            shared: map.shared(),
            trees: std::ptr::null(),
            landscape_commands: std::ptr::null(),
            water_commands: std::ptr::null(),
            set_progress,
            increase_progress,
            begin_loop: unreachable1,
            end_loop: unreachable1,
            terrain_template: unreachable1,
            file_to_saveload_detailed: std::ptr::null(),
        };
        let input = Input {
            context: std::ptr::null_mut(),
            png: unreachable2,
            bmp_header: unreachable2,
            bmp_bitmap: unreachable2,
            finish: unreachable1,
        };
        for (call, cancelled) in [
            (0, (false, 0, 0)),
            (1, (true, 65 * 65, 0)),
            (2, (true, 65 * 65, 0)),
        ] {
            crate::genworld::generate_world_set_abort_callback(None);
            LEFT.set(call);
            // SAFETY: The test's own live tables; no native frame is dereferenced.
            let generated = unsafe {
                let mode = GenWorldMode::GWM_NEWGAME;
                generate_landscape(
                    &raw const table,
                    std::ptr::null_mut(),
                    &raw const input,
                    mode,
                )
            };
            assert!(!generated);
            assert_eq!(CANCELLED.take(), Some(cancelled));
            map.with_world(|w| {
                for tile in 0..64 * 64 {
                    let tile = crate::tile_type::TileIndex::from_base(tile);
                    assert_eq!(w.kind(tile), crate::tile_type::TileType::MP_CLEAR);
                    assert_eq!(crate::tile_map::tile_height_in(w, tile), 0);
                }
            });
        }
        assert_eq!(FAILED_CHECKS.load(Ordering::Relaxed), 0);
    }
}
