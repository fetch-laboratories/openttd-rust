/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `newgrf_animation_base.h`: function implementations related to `NewGRF` animation.
//!
//! The contract of every function here is the original's: a spec is a live record of its
//! feature's type for the call, an object is what the feature's callback accepts for the tile,
//! and each entry runs in the game loop or a command, holding the game-state mutex, after
//! `InitializeAnimatedTiles` has installed the animated-tile table. A callback may change
//! frames, sounds and the animated-tile list but not the spec.
use crate::animated_tile::{add_animated_tile, delete_animated_tile, services};
use crate::base_bitset_type::BaseBitSet;
use crate::bitmath_func::gb;
use crate::map_func::World;
use crate::newgrf::{GRFFile, GRFFileRef};
use crate::newgrf_animation_type::AnimationStatus;
use crate::newgrf_callbacks::{CALLBACK_FAILED, CallbackID};
use crate::tile_type::TileIndex;

/// The animation frame get/set helper of an `AnimationBase` (`Tframehelper`).
pub trait AnimationFrameHelper<Tobj> {
    /// `Get(obj, tile)`: the tile's animation frame.
    fn get(obj: *mut Tobj, tile: TileIndex) -> u8;
    /// `Set(obj, tile, frame)`: set the tile's animation frame; whether it changed.
    fn set(obj: *mut Tobj, tile: TileIndex, frame: u8) -> bool;
}

/// `TileAnimationFrameAnimationHelper`: the frame is the tile's animation frame in the map.
pub struct TileAnimationFrameAnimationHelper;

impl<Tobj> AnimationFrameHelper<Tobj> for TileAnimationFrameAnimationHelper {
    fn get(_: *mut Tobj, tile: TileIndex) -> u8 {
        World::new(services().shared()).get_animation_frame(tile)
    }

    fn set(_: *mut Tobj, tile: TileIndex, frame: u8) -> bool {
        let map = World::new(services().shared());
        let prev_frame = map.get_animation_frame(tile);
        if prev_frame == frame {
            return false;
        }

        map.set_animation_frame(tile, frame);
        true
    }
}

/// Helper class for a unified approach to `NewGRF` animation. An implementation is one
/// instantiation of the original's template (`Tbase`); `Tspec` is the `NewGRF` specification
/// related to the animated tile, `Tobj` the object related to it, `Textra` the custom extra
/// callback data, [`Self::get_callback`] the callback function and `Tframehelper` the
/// animation frame get/set helper. The spec's members the template reads are the required
/// readers named after them.
pub trait AnimationBase {
    /// `Tspec`.
    type Tspec;
    /// `Tobj`.
    type Tobj;
    /// `Textra`.
    type Textra: Copy;
    /// `Tframehelper`.
    type Tframehelper: AnimationFrameHelper<Self::Tobj>;
    /// The type of `spec->callback_mask`.
    type CallbackMasks: BaseBitSet;

    /// `cb_animation_speed`.
    const CB_ANIMATION_SPEED: CallbackID;
    /// `cb_animation_next_frame`.
    const CB_ANIMATION_NEXT_FRAME: CallbackID;
    /// `cbm_animation_speed`.
    const CBM_ANIMATION_SPEED: <Self::CallbackMasks as BaseBitSet>::Element;
    /// `cbm_animation_next_frame`.
    const CBM_ANIMATION_NEXT_FRAME: <Self::CallbackMasks as BaseBitSet>::Element;

    /// `GetCallback`: the template's callback function parameter.
    fn get_callback(
        callback: CallbackID,
        param1: u32,
        param2: u32,
        spec: *const Self::Tspec,
        obj: *mut Self::Tobj,
        tile: TileIndex,
        extra_data: Self::Textra,
    ) -> u16;

    /// `spec->animation.speed`.
    fn animation_speed(spec: *const Self::Tspec) -> u8;
    /// `spec->animation.frames`.
    fn animation_frames(spec: *const Self::Tspec) -> u8;
    /// `spec->animation.status`.
    fn animation_status(spec: *const Self::Tspec) -> AnimationStatus;
    /// `spec->callback_mask`.
    fn callback_mask(spec: *const Self::Tspec) -> Self::CallbackMasks;
    /// `spec->grf_prop.grffile`.
    fn grffile(spec: *const Self::Tspec) -> *const GRFFile;
    /// `spec->grf_prop.grfid`.
    fn grfid(spec: *const Self::Tspec) -> u32;

    /// `AnimateTile`: animate a single tile. `spec` is the specification related to the tile,
    /// `obj` the object related to it, `tile` the tile to animate changes for,
    /// `random_animation` whether to pass random bits to the "next frame" callback and
    /// `extra_data` the custom extra callback data.
    #[allow(unsafe_code, reason = "the spec's file, under the module's contract")]
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the original stores Clamp's int and the callback's low byte to uint8_t"
    )]
    fn animate_tile(
        spec: *const Self::Tspec,
        obj: *mut Self::Tobj,
        tile: TileIndex,
        random_animation: bool,
        extra_data: Self::Textra,
    ) {
        crate::services_assert::assert_with(|| !spec.is_null());
        let shared = services().shared();

        /* Acquire the animation speed from the NewGRF. */
        let mut animation_speed = Self::animation_speed(spec);
        if Self::callback_mask(spec).test(Self::CBM_ANIMATION_SPEED) {
            let callback =
                Self::get_callback(Self::CB_ANIMATION_SPEED, 0, 0, spec, obj, tile, extra_data);
            if callback != CALLBACK_FAILED {
                // SAFETY: A spec whose callback ran has its live file, which the original
                // dereferences unchecked.
                if callback >= 0x100
                    && unsafe { GRFFileRef::of(shared, Self::grffile(spec)) }.grf_version() >= 8
                {
                    (shared.error_unknown_callback_result)(
                        Self::grfid(spec),
                        Self::CB_ANIMATION_SPEED,
                        callback,
                    );
                }
                animation_speed = crate::math::clamp(
                    i32::from(callback & 0xFF),
                    0,
                    16,
                    crate::services_assert::native_check,
                ) as u8;
            }
        }

        /* An animation speed of 2 means the animation frame changes 4 ticks, and
         * increasing this value by one doubles the wait. 0 is the minimum value
         * allowed for animation_speed, which corresponds to 30ms, and 16 is the
         * maximum, corresponding to around 33 minutes. */
        // The property's raw speeds of 64 and more reach the shift: the wrapping shift is the
        // pinned Linux build's masking of the count, and the C++ expression is undefined there.
        // Other targets remain unproved (#156).
        if !(shared.tick_counter)().is_multiple_of(1_u64.wrapping_shl(u32::from(animation_speed))) {
            return;
        }

        let mut frame = Self::Tframehelper::get(obj, tile);
        let num_frames = Self::animation_frames(spec);

        let mut frame_set_by_callback = false;

        if Self::callback_mask(spec).test(Self::CBM_ANIMATION_NEXT_FRAME) {
            let callback = Self::get_callback(
                Self::CB_ANIMATION_NEXT_FRAME,
                if random_animation { shared.random() } else { 0 },
                0,
                spec,
                obj,
                tile,
                extra_data,
            );

            if callback != CALLBACK_FAILED {
                frame_set_by_callback = true;

                match callback & 0xFF {
                    0xFF => delete_animated_tile(tile, false),

                    0xFE => frame_set_by_callback = false,

                    _ => frame = (callback & 0xFF) as u8,
                }

                /* If the lower 7 bits of the upper byte of the callback
                 * result are not empty, it is a sound effect. */
                if gb(u32::from(callback), 8, 7) != 0 && shared.settings().ambient() {
                    (shared.play_tile_sound)(
                        Self::grffile(spec),
                        gb(u32::from(callback), 8, 7) as u16,
                        tile.0,
                    );
                }
            }
        }

        if !frame_set_by_callback {
            if frame < num_frames {
                frame += 1;
            } else if frame == num_frames
                && Self::animation_status(spec) == AnimationStatus::Looping
            {
                /* This animation loops, so start again from the beginning */
                frame = 0;
            } else {
                /* This animation doesn't loop, so stay here */
                delete_animated_tile(tile, false);
            }
        }

        let changed = Self::Tframehelper::set(obj, tile, frame);
        if changed {
            (shared.mark_dirty)(tile.0);
        }
    }

    /// `ChangeAnimationFrame`: check a callback to determine what the next animation step is
    /// and execute that step. This includes stopping and starting animations as well as
    /// updating animation frames and playing sounds. `cb` is the callback to actually call,
    /// `spec` the specification related to the tile, `obj` the object related to it, `tile`
    /// the tile to consider animation changes for, `random_bits` the random bits for this
    /// update and `trigger` what triggered it, both passed as parameters to the `NewGRF`, and
    /// `extra_data` the custom extra data for callback processing.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "the original passes the uint16_t result and its sound bits to uint8_t and SoundID parameters"
    )]
    fn change_animation_frame(
        cb: CallbackID,
        spec: *const Self::Tspec,
        obj: *mut Self::Tobj,
        tile: TileIndex,
        random_bits: u32,
        trigger: u32,
        extra_data: Self::Textra,
    ) {
        let callback = Self::get_callback(cb, random_bits, trigger, spec, obj, tile, extra_data);
        if callback == CALLBACK_FAILED {
            return;
        }

        match callback & 0xFF {
            0xFD => { /* Do nothing. */ }
            0xFE => add_animated_tile(tile, false),
            0xFF => delete_animated_tile(tile, false),
            _ => {
                let changed = Self::Tframehelper::set(obj, tile, callback as u8);
                add_animated_tile(tile, changed);
            }
        }

        /* If the lower 7 bits of the upper byte of the callback
         * result are not empty, it is a sound effect. */
        let shared = services().shared();
        if gb(u32::from(callback), 8, 7) != 0 && shared.settings().ambient() {
            (shared.play_tile_sound)(
                Self::grffile(spec),
                gb(u32::from(callback), 8, 7) as u16,
                tile.0,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{AnimationBase, AnimationFrameHelper};
    use crate::newgrf::GRFFile;
    use crate::newgrf_animation_type::AnimationStatus;
    use crate::newgrf_callbacks::{CallbackID, ObjectCallbackMask, ObjectCallbackMasks};
    use crate::tile_type::TileIndex;

    /// A spec stand-in: no callback in its mask and an animation speed of 1.
    struct Spec;
    /// A frame helper that no case reaches.
    struct NoFrames;
    impl AnimationFrameHelper<()> for NoFrames {
        fn get(_: *mut (), _: TileIndex) -> u8 {
            unreachable!("AnimateTile read the frame")
        }
        fn set(_: *mut (), _: TileIndex, _: u8) -> bool {
            unreachable!("AnimateTile set the frame")
        }
    }
    /// An instantiation whose spec reads are constants and whose callback no case reaches.
    struct Base;
    impl AnimationBase for Base {
        type Tspec = Spec;
        type Tobj = ();
        type Textra = i32;
        type Tframehelper = NoFrames;
        type CallbackMasks = ObjectCallbackMasks;
        const CB_ANIMATION_SPEED: CallbackID = CallbackID::CBID_OBJECT_ANIMATION_SPEED;
        const CB_ANIMATION_NEXT_FRAME: CallbackID = CallbackID::CBID_OBJECT_ANIMATION_NEXT_FRAME;
        const CBM_ANIMATION_SPEED: ObjectCallbackMask = ObjectCallbackMask::AnimationSpeed;
        const CBM_ANIMATION_NEXT_FRAME: ObjectCallbackMask = ObjectCallbackMask::AnimationNextFrame;
        fn get_callback(
            _: CallbackID,
            _: u32,
            _: u32,
            _: *const Spec,
            _: *mut (),
            _: TileIndex,
            _: i32,
        ) -> u16 {
            unreachable!("AnimateTile ran a callback")
        }
        fn animation_speed(_: *const Spec) -> u8 {
            1
        }
        fn animation_frames(_: *const Spec) -> u8 {
            0
        }
        fn animation_status(_: *const Spec) -> AnimationStatus {
            AnimationStatus::NoAnimation
        }
        fn callback_mask(_: *const Spec) -> ObjectCallbackMasks {
            ObjectCallbackMasks::EMPTY
        }
        fn grffile(_: *const Spec) -> *const GRFFile {
            unreachable!("AnimateTile read the file")
        }
        fn grfid(_: *const Spec) -> u32 {
            unreachable!("AnimateTile read the GRF ID")
        }
    }
    extern "C" fn tick_one() -> u64 {
        1
    }

    /// A live spec passes the assertion, and at an odd tick a speed of 1 returns at the speed
    /// gate, before the frame read.
    #[test]
    #[allow(
        unsafe_code,
        reason = "the leaked test tables, installed under the test lock"
    )]
    fn animate_tile_with_a_spec_returns_at_the_closed_speed_gate() {
        let _guard = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let shared = Box::leak(Box::new(crate::services::Services {
            tick_counter: tick_one,
            ..crate::test_tables::SHARED
        }));
        let table = Box::leak(Box::new(crate::animated_tile::Services {
            shared,
            ..crate::test_tables::ANIMATION
        }));
        // SAFETY: The leaked table outlives its installation; the lock serializes the
        // registry, which is restored below.
        let previous = unsafe { crate::animated_tile::openttd_rust_animation_exchange(table) };
        Base::animate_tile(&Spec, std::ptr::null_mut(), TileIndex(5), false, 0);
        // SAFETY: As above.
        unsafe { crate::animated_tile::openttd_rust_animation_exchange(previous) };
    }

    /// `assert(spec != nullptr)` is `AnimateTile`'s first statement.
    #[test]
    fn animate_tile_with_a_null_spec_ends_at_the_native_assertion() {
        if crate::services_assert::isolate_test_exit(
            "newgrf_animation_base::tests::animate_tile_with_a_null_spec_ends_at_the_native_assertion",
        ) {
            return;
        }
        Base::animate_tile(
            std::ptr::null(),
            std::ptr::null_mut(),
            TileIndex(5),
            false,
            0,
        );
    }
}
