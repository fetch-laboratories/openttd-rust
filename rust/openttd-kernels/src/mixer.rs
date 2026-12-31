/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Mixing of sound samples (`mixer.cpp`).
//!
//! # Contract
//!
//! Two threads use the mixer: the game's side starts sounds under the game-state mutex, and the
//! sound driver's thread calls [`mx_mix_samples`], one call at a time. Everything here is
//! therefore process-wide.
//!
//! A channel of [`CHANNELS`] whose bit in [`ACTIVE_CHANNELS`] is clear belongs to the game's
//! side, and one whose bit is set to the mixing thread. The game's side sets a bit, with its
//! stores to the channel before it, and only the mixing thread clears one, after its last use of
//! the channel. So a channel is freed where the game takes it again, not on the mixing thread.

use crate::bitmath_func::{SetBitIterator, find_first_bit};
use crate::framerate_type::{PerformanceElement, PerformanceMeasurer};
use crate::math::clamp;
use crate::services_assert::native_assert;
use std::cell::UnsafeCell;
use std::ffi::c_void;
use std::mem::MaybeUninit;
use std::sync::atomic::{AtomicU8, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// `MixerChannel`.
struct MixerChannel {
    /// pointer to allocated buffer memory
    memory: Option<Arc<Vec<u8>>>,

    /// current position in memory
    pos: u32,
    frac_pos: u32,
    frac_speed: u32,
    samples_left: u32,

    /// Mixing volume
    volume_left: i32,
    volume_right: i32,

    is16bit: bool,
}

/// `MxStreamCallback`: type of callback functions for supplying PCM music.
///
/// A music decoder/renderer implements this function and installs it with `MxSetMusicSource`,
/// which also returns the sample rate used. It gets a pointer to an interleaved 2-channel signed
/// 16 bit PCM data buffer, guaranteed to be 0-initialized, and the number of samples that must be
/// filled into it.
pub(crate) type MxStreamCallback = extern "C" fn(*mut i16, usize);

/// `MixerChannelMask`: type representing a bitmask of mixer channels.
type MixerChannelMask = u8;

/// The number of channels, one for each bit of the mask.
const NUM_CHANNELS: usize = MixerChannelMask::BITS as usize;

/// `_channels`.
struct Channels(UnsafeCell<[MixerChannel; NUM_CHANNELS]>);
// SAFETY: The module's contract gives each channel to one thread at a time, and the bit that
// passes it on is stored with release and loaded with acquire ordering.
#[expect(unsafe_code, reason = "channels that the active mask hands over")]
unsafe impl Sync for Channels {}

static ACTIVE_CHANNELS: AtomicU8 = AtomicU8::new(0);
static STOP_CHANNELS: AtomicU8 = AtomicU8::new(0);
static CHANNELS: Channels = Channels(UnsafeCell::new(
    [const {
        MixerChannel {
            memory: None,
            pos: 0,
            frac_pos: 0,
            frac_speed: 0,
            samples_left: 0,
            volume_left: 0,
            volume_right: 0,
            is16bit: false,
        }
    }; NUM_CHANNELS],
));
static PLAY_RATE: AtomicU32 = AtomicU32::new(11025);
static MAX_SIZE: AtomicU32 = AtomicU32::new(u32::MAX);
static MUSIC_STREAM: Mutex<Option<MxStreamCallback>> = Mutex::new(None);
static EFFECT_VOL: AtomicU8 = AtomicU8::new(0);

/// `std::lock_guard` of `_music_stream_mutex`. A panic aborts, so the lock is never poisoned.
fn lock_music_stream() -> MutexGuard<'static, Option<MxStreamCallback>> {
    MUSIC_STREAM.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The theoretical maximum volume for a single sound sample. Multiple sound
/// samples should not exceed this limit as it will sound too loud. It also
/// stops overflowing when too many sounds are played at the same time, which
/// causes an even worse sound quality.
const MAX_VOLUME: i32 = 32767;

/// The template parameter `T` of `mix_int16`: the size of the buffer (8 or 16 bits).
trait Sample {
    /// `sizeof(T)`.
    const SIZE: usize;
    /// `b[index]`. A sample of 16 bits is read as its bytes, whose block promises no alignment.
    fn at(memory: &[u8], index: usize) -> i32;
}

impl Sample for i8 {
    const SIZE: usize = 1;
    fn at(memory: &[u8], index: usize) -> i32 {
        i32::from(memory[index].cast_signed())
    }
}

impl Sample for i16 {
    const SIZE: usize = 2;
    fn at(memory: &[u8], index: usize) -> i32 {
        let index = index * Self::SIZE;
        i32::from(Self::from_ne_bytes([memory[index], memory[index + 1]]))
    }
}

/// `RateConversion`: perform the rate conversion between the input and output. `index` is the
/// position in the buffer to read the data from and `frac_pos` the position from there till the
/// next element. Returns the converted value.
fn rate_conversion<T: Sample>(memory: &[u8], index: usize, frac_pos: u32) -> i32 {
    let frac_pos = frac_pos.cast_signed();
    ((T::at(memory, index) * ((1 << 16) - frac_pos)) + (T::at(memory, index + 1) * frac_pos)) >> 16
}

/// `mix_int16`: mix the channel into `buffer`, interleaved samples of two channels.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the uint of the span, and buffer's int16_t of a value Clamp keeps in its range (mixer.cpp)"
)]
fn mix_int16<T: Sample>(sc: &mut MixerChannel, buffer: &mut [i16], effect_vol: u8) {
    // Shift required to get sample value into range for the data type.
    let shift = T::SIZE * 8;

    let samples = ((buffer.len() / 2) as u32).min(sc.samples_left);
    sc.samples_left -= samples;
    // Without assertions the original's loop runs past the buffer here; this one does nothing.
    native_assert!(samples > 0);

    let Some(memory) = sc.memory.as_deref() else {
        return;
    };
    let mut b = sc.pos as usize;
    let mut frac_pos = sc.frac_pos;
    let frac_speed = sc.frac_speed;
    let volume_left = sc.volume_left * i32::from(effect_vol) / 255;
    let volume_right = sc.volume_right * i32::from(effect_vol) / 255;

    let mix = |out: &mut i16, data: i32, volume: i32| {
        *out = clamp(
            i32::from(*out) + ((data * volume) >> shift),
            -MAX_VOLUME,
            MAX_VOLUME,
        ) as i16;
    };
    let frames = buffer
        .as_chunks_mut::<2>()
        .0
        .iter_mut()
        .take(samples as usize);

    if frac_speed == 0x10000 {
        // Special case when frac_speed is 0x10000
        for frame in frames {
            let data = T::at(memory, b);
            mix(&mut frame[0], data, volume_left);
            mix(&mut frame[1], data, volume_right);
            b += 1;
        }
    } else {
        for frame in frames {
            let data = rate_conversion::<T>(memory, b, frac_pos);
            mix(&mut frame[0], data, volume_left);
            mix(&mut frame[1], data, volume_right);
            frac_pos = frac_pos.wrapping_add(frac_speed);
            b += (frac_pos >> 16) as usize;
            frac_pos &= 0xffff;
        }
    }

    sc.frac_pos = frac_pos;
    sc.pos = b as u32;
}

/// `MxCloseChannel`.
fn mx_close_channel(channel_index: u8) {
    ACTIVE_CHANNELS.fetch_and(!(1 << channel_index), Ordering::Release);
}

/// `MxCloseAllChannels`: close all mixer channels.
///
/// This signals to the mixer that each channel should be closed even if it has not played all
/// remaining samples. This is safe (and designed) to be called from the main thread.
pub(crate) fn mx_close_all_channels() {
    STOP_CHANNELS.fetch_or(!0, Ordering::Release);
}

/// `MxMixSamples`: fill `buffer` with `samples` samples of two channels.
///
/// # Safety
/// The caller is the mixing thread of the module's contract, and `buffer` is writable for
/// `2 * samples` values of 16 bits.
#[expect(
    unsafe_code,
    reason = "fills the driver's buffer and mixes the channels that the mask hands over"
)]
#[expect(
    clippy::cast_possible_truncation,
    reason = "MxMixSamples' uint8_t effect_vol of an int quotient (mixer.cpp)"
)]
pub(crate) unsafe fn mx_mix_samples(buffer: *mut i16, samples: u32) {
    static LAST_SAMPLES: AtomicU32 = AtomicU32::new(0);
    let mut storage = MaybeUninit::uninit();
    // SAFETY: The mixing thread is the only one that measures `PFE_SOUND`, whose measurements
    // `framerate_gui.cpp` queues under its own lock.
    let mut framerate =
        unsafe { PerformanceMeasurer::new(&mut storage, PerformanceElement::PFE_SOUND) };
    if samples != LAST_SAMPLES.load(Ordering::Relaxed) {
        framerate
            .set_expected_rate(f64::from(PLAY_RATE.load(Ordering::Relaxed)) / f64::from(samples));
        LAST_SAMPLES.store(samples, Ordering::Relaxed);
    }

    let len = 2 * samples as usize;
    // Clear the buffer
    // SAFETY: This function's contract.
    unsafe { buffer.write_bytes(0, len) };

    {
        let music_stream = lock_music_stream();
        // Fetch music if a sampled stream is available
        if let Some(music_stream) = *music_stream {
            music_stream(buffer, samples as usize);
        }
    }
    // SAFETY: As above; the buffer is initialized, and the callback has returned.
    let buffer = unsafe { crate::services::ffi_slice_mut(buffer, len) };

    // Check if any channels should be stopped.
    for idx in SetBitIterator::new(STOP_CHANNELS.load(Ordering::Acquire).into()) {
        mx_close_channel(idx);
    }

    /* Apply simple x^3 scaling to master effect volume. This increases the
     * perceived difference in loudness to better match expectations. effect_vol
     * is expected to be in the range 0-127 hence the division by 127 * 127 to
     * get back into range. */
    let effect_vol_setting = u32::from(EFFECT_VOL.load(Ordering::Relaxed));
    let effect_vol =
        (effect_vol_setting * effect_vol_setting * effect_vol_setting / (127 * 127)) as u8;

    // Mix each channel
    for idx in SetBitIterator::new(ACTIVE_CHANNELS.load(Ordering::Acquire).into()) {
        // SAFETY: The module's contract: the channel's bit is set, so it is this thread's.
        let mc = unsafe { &mut (*CHANNELS.0.get())[usize::from(idx)] };
        if mc.is16bit {
            mix_int16::<i16>(mc, buffer, effect_vol);
        } else {
            mix_int16::<i8>(mc, buffer, effect_vol);
        }
        if mc.samples_left == 0 {
            mx_close_channel(idx);
        }
    }
}

/// `MixerChannel *`: a channel that [`mx_allocate_channel`] gave to the game's side, until
/// [`FreeChannel::mx_activate`] takes it.
pub(crate) struct FreeChannel {
    channel_index: u8,
}

impl FreeChannel {
    #[expect(unsafe_code, reason = "a channel of the game's side")]
    fn get(&mut self) -> &mut MixerChannel {
        // SAFETY: The module's contract: the channel's bit is clear while this value lives, and
        // the game's side, which runs one body at a time, reaches the channel only through it.
        unsafe { &mut (*CHANNELS.0.get())[usize::from(self.channel_index)] }
    }
}

/// `MxAllocateChannel`: a channel that is not active, or `None` where every one is.
pub(crate) fn mx_allocate_channel() -> Option<FreeChannel> {
    let currently_active = ACTIVE_CHANNELS.load(Ordering::Acquire);
    let available = !currently_active;
    if available == 0 {
        return None;
    }

    let channel_index = find_first_bit(available.into());

    let mut mc = FreeChannel { channel_index };
    mc.get().memory = None;
    Some(mc)
}

/// `MxSetChannelRawSrc`: play the samples `mem`, at `rate` samples per second, on the channel.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's (uint)size, below _max_size (mixer.cpp)"
)]
pub(crate) fn mx_set_channel_raw_src(
    mc: &mut FreeChannel,
    mem: &Arc<Vec<u8>>,
    mut rate: u32,
    is16bit: bool,
) {
    let mc = mc.get();
    let play_rate = PLAY_RATE.load(Ordering::Relaxed);
    let max_size = MAX_SIZE.load(Ordering::Relaxed) as usize;
    mc.memory = Some(Arc::clone(mem));
    mc.frac_pos = 0;
    mc.pos = 0;

    mc.frac_speed = (rate << 16) / play_rate;

    let mut size = mem.len();
    if is16bit {
        size /= 2;
    }
    // Less 1 to allow for padding sample for the resampler.
    size -= 1;

    // adjust the magnitude to prevent overflow
    while size >= max_size {
        size >>= 1;
        rate = (rate >> 1) + 1;
    }

    // Scale number of samples by play rate.
    mc.samples_left = (size as u32).wrapping_mul(play_rate) / rate;
    mc.is16bit = is16bit;
}

/// `MxSetChannelVolume`: set volume and pan parameters for a sound. `volume` is the volume level
/// for sound, range is 0..16384, and `pan` the pan position for sound, range is 0..1.
#[expect(
    clippy::cast_possible_truncation,
    reason = "MxSetChannelVolume's (uint) of a double, stored to an int (mixer.cpp)"
)]
pub(crate) fn mx_set_channel_volume(mc: &mut FreeChannel, volume: u32, pan: f32) {
    use std::f64::consts::PI;
    /* The conversion to `uint` keeps the low bits of the 64 bit integer, so the negative volume
     * of a pan outside its range stays a negative number. */
    let convert = |volume: f64| volume as i64 as i32;

    let mc = mc.get();
    let (volume, pan) = (f64::from(volume), f64::from(pan));
    /* Use sinusoidal pan to maintain overall sound power level regardless
     * of position. */
    mc.volume_left = convert(((1.0 - pan) * PI / 2.0).sin() * volume);
    mc.volume_right = convert((pan * PI / 2.0).sin() * volume);
}

impl FreeChannel {
    /// `MxActivateChannel`: hand the channel to the mixing thread.
    pub(crate) fn mx_activate(self) {
        STOP_CHANNELS.fetch_and(!(1 << self.channel_index), Ordering::Release);
        ACTIVE_CHANNELS.fetch_or(1 << self.channel_index, Ordering::Release);
    }
}

/// `MxInitialize`: `rate` is the sample rate of the driver.
pub(crate) fn mx_initialize(rate: u32) {
    let mut music_stream = lock_music_stream();
    PLAY_RATE.store(rate, Ordering::Relaxed);
    MAX_SIZE.store(u32::MAX / rate, Ordering::Relaxed);
    *music_stream = None; // rate may have changed, any music source is now invalid
}

/* Exports for the C++ music driver, the volume sliders and the sound console (mixer.h). They
 * retire with their callers: #1521 PR 2, #1448 and #736. */

/// [`mx_mix_samples`].
///
/// # Safety
/// The caller is the mixing thread of the module's contract, and `buffer` is writable for
/// `samples` samples of two channels with 16 bits.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_mx_mix_samples(buffer: *mut c_void, samples: u32) {
    // SAFETY: This function's contract.
    unsafe { mx_mix_samples(buffer.cast(), samples) };
}

/// `MxSetMusicSource`: set source of PCM music. `music_callback` is the function that will be
/// called to fill sample buffers with music data. Returns the sample rate of the mixer, which the
/// buffers supplied to the callback must be rendered at.
pub(crate) fn mx_set_music_source(music_callback: Option<MxStreamCallback>) -> u32 {
    let mut music_stream = lock_music_stream();
    *music_stream = music_callback;
    PLAY_RATE.load(Ordering::Relaxed)
}

/// [`mx_set_music_source`].
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
extern "C" fn openttd_rust_mx_set_music_source(music_callback: Option<MxStreamCallback>) -> u32 {
    mx_set_music_source(music_callback)
}

/// [`mx_initialize`].
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_mx_initialize(rate: u32) {
    mx_initialize(rate);
}

/// `SetEffectVolume`.
pub(crate) fn set_effect_volume(volume: u8) {
    EFFECT_VOL.store(volume, Ordering::Relaxed);
}

/// [`set_effect_volume`] for C++.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_set_effect_volume(volume: u8) {
    set_effect_volume(volume);
}

/// What the mixing thread would play, for the tests of every caller.
#[cfg(any(test, feature = "test-kit"))]
pub(crate) mod testing {
    use super::{ACTIVE_CHANNELS, CHANNELS, mx_close_channel};
    use crate::bitmath_func::SetBitIterator;
    use std::sync::Arc;
    use std::sync::atomic::Ordering;

    /// Take the samples of the active channels, in the order of the channels, with their volumes
    /// left and right, and close them. The caller is the mixing thread of the module's contract.
    #[expect(
        unsafe_code,
        reason = "takes the samples of the mixing thread's channels"
    )]
    pub(crate) fn take() -> Vec<(Arc<Vec<u8>>, [i32; 2])> {
        let active = SetBitIterator::new(ACTIVE_CHANNELS.load(Ordering::Acquire).into());
        let taken = active.map(|idx| {
            // SAFETY: As in `mx_mix_samples`.
            let mc = unsafe { &mut (*CHANNELS.0.get())[usize::from(idx)] };
            let memory = mc.memory.take().expect("an active channel has samples");
            let volume = [mc.volume_left, mc.volume_right];
            mx_close_channel(idx);
            (memory, volume)
        });
        taken.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        mx_allocate_channel, mx_set_channel_raw_src, mx_set_channel_volume,
        openttd_rust_mx_mix_samples, openttd_rust_set_effect_volume,
    };
    use std::sync::Arc;

    /// The mixer's state is the process's: a sound that one thread starts is mixed on another. At
    /// the mixer's first rate a sample of 64 is played as it is, at a volume of 32640 in the
    /// middle: 64 * (23079 * 127 / 255) >> 8 on each side.
    #[test]
    #[expect(unsafe_code, reason = "mixes into the test's own buffer")]
    fn a_sound_of_one_thread_is_mixed_on_another() {
        let start = || {
            openttd_rust_set_effect_volume(127);
            let mut mc = mx_allocate_channel().expect("a free channel");
            mx_set_channel_raw_src(&mut mc, &Arc::new(vec![64, 64, 64, 0]), 11025, false);
            mx_set_channel_volume(&mut mc, 128 * 255, 0.5);
            mc.mx_activate();
        };
        std::thread::spawn(start).join().expect("the game's side");
        let mut buffer = [0x5555_i16; 10];
        // SAFETY: Five samples of two channels, on the only thread that mixes.
        unsafe { openttd_rust_mx_mix_samples(buffer.as_mut_ptr().cast(), 5) };
        assert_eq!(buffer, [2873, 2873, 2873, 2873, 2873, 2873, 0, 0, 0, 0]);
        assert!(super::testing::take().is_empty(), "the sound has ended");
    }
}
