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
use crate::random_func;
use crate::services_assert::native_assert;
use crate::sound_type::SoundID;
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

    /// `PlayTileSound` of the sound effect in the lower 7 bits of the upper byte of the callback
    /// result `callback`.
    #[expect(unsafe_code, reason = "the spec's file, under the module's contract")]
    fn play_tile_sound(spec: *const Self::Tspec, callback: u16, tile: TileIndex) {
        let shared = services().shared();
        // SAFETY: The module's contract: the spec's file is null or live.
        let file = unsafe { GRFFileRef::new(shared, Self::grffile(spec)) };
        let sound = SoundID::from_base((callback >> 8) & 0x7F);
        crate::newgrf_sound::play_tile_sound(shared, file, sound, tile);
    }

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
        native_assert!(!spec.is_null());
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
                    crate::newgrf_commons::error_unknown_callback_result(
                        Self::grfid(spec),
                        Self::CB_ANIMATION_SPEED,
                        callback,
                    );
                }
                animation_speed = crate::math::clamp(i32::from(callback & 0xFF), 0, 16) as u8;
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
                if random_animation {
                    random_func::random()
                } else {
                    0
                },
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
                    Self::play_tile_sound(spec, callback, tile);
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
            (shared.mark_dirty)(tile.base());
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
            Self::play_tile_sound(spec, callback, tile);
        }
    }
}

#[cfg(test)]
mod trigger_tests;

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
    fn animate_tile_with_a_spec_returns_at_the_closed_speed_gate() {
        let shared = Box::leak(Box::new(crate::services::Services {
            tick_counter: tick_one,
            ..crate::test_tables::SHARED
        }));
        let table = Box::leak(Box::new(crate::animated_tile::Services {
            shared,
            ..crate::test_tables::ANIMATION
        }));
        // The leaked table outlives its installation; the registry is restored below.
        let previous = crate::animated_tile::exchange(table);
        Base::animate_tile(
            &Spec,
            std::ptr::null_mut(),
            TileIndex::from_base(5),
            false,
            0,
        );
        crate::animated_tile::exchange(previous);
    }

    /// `assert(spec != nullptr)` is `AnimateTile`'s first statement.
    #[test]
    fn animate_tile_with_a_null_spec_ends_at_the_native_assertion() {
        crate::services_assert::isolate_test!(isolate_test_exit);
        Base::animate_tile(
            std::ptr::null(),
            std::ptr::null_mut(),
            TileIndex::from_base(5),
            false,
            0,
        );
    }
}

/// `AnimateTile` and `ChangeAnimationFrame` over a scripted callback, on a tile whose frame,
/// animated state and list entry are the map's and the module's own. The expected values are
/// the original's template (`newgrf_animation_base.h`), and equal what the pinned game printed
/// for the six features' tiles.
#[cfg(test)]
mod step_tests {
    use super::{AnimationBase, TileAnimationFrameAnimationHelper};
    use crate::animated_tile::{
        add_animated_tile, animated_tile_indices, initialize_animated_tiles,
    };
    use crate::animated_tile_map::AnimatedTileState;
    use crate::map_func::World;
    use crate::map_func::fixture::TestMap;
    use crate::newgrf::GRFFile;
    use crate::newgrf_animation_type::AnimationStatus;
    use crate::newgrf_callbacks::{
        CALLBACK_FAILED, CallbackID, ObjectCallbackMask, ObjectCallbackMasks,
    };
    use crate::newgrf_config::GRFBugs;
    use crate::random_func::testing::GAME;
    use crate::tile_type::{TileIndex, TileType};
    use std::cell::{Cell, RefCell};

    const TILE: TileIndex = TileIndex::from_base(70);
    const ANIMATED: AnimatedTileState = AnimatedTileState::Animated;
    const DELETED: AnimatedTileState = AnimatedTileState::Deleted;
    const GRFID: u32 = 0x385;
    const SPEED: CallbackID = CallbackID::CBID_OBJECT_ANIMATION_SPEED;
    const NEXT: CallbackID = CallbackID::CBID_OBJECT_ANIMATION_NEXT_FRAME;
    const TRIGGER: CallbackID = CallbackID::CBID_STATION_ANIMATION_TRIGGER;

    /// The members the template reads, and the scripted answers of the callbacks.
    struct Spec {
        speed: u8,
        status: AnimationStatus,
        mask: ObjectCallbackMasks,
        file: GRFFile,
        speed_result: u16,
        result: u16,
    }
    impl Spec {
        /// Seven frames, a speed of 0 (each tick) and no callback.
        fn new() -> Self {
            Self {
                speed: 0,
                status: AnimationStatus::NonLooping,
                mask: ObjectCallbackMasks::EMPTY,
                file: GRFFile {
                    grfid: GRFID,
                    grf_version: 7,
                    // Its local sounds keep their IDs in the pool.
                    sound_offset: crate::sound_type::ORIGINAL_SAMPLE_COUNT,
                    num_sounds: 100,
                    ..GRFFile::new()
                },
                speed_result: 0,
                result: CALLBACK_FAILED,
            }
        }
    }
    struct Base;
    impl AnimationBase for Base {
        type Tspec = Spec;
        type Tobj = ();
        type Textra = i32;
        type Tframehelper = TileAnimationFrameAnimationHelper;
        type CallbackMasks = ObjectCallbackMasks;
        const CB_ANIMATION_SPEED: CallbackID = SPEED;
        const CB_ANIMATION_NEXT_FRAME: CallbackID = NEXT;
        const CBM_ANIMATION_SPEED: ObjectCallbackMask = ObjectCallbackMask::AnimationSpeed;
        const CBM_ANIMATION_NEXT_FRAME: ObjectCallbackMask = ObjectCallbackMask::AnimationNextFrame;
        fn get_callback(
            callback: CallbackID,
            param1: u32,
            param2: u32,
            spec: *const Spec,
            _: *mut (),
            tile: TileIndex,
            _: i32,
        ) -> u16 {
            assert_eq!(tile, TILE);
            record(Event::Callback(callback, param1, param2, state()));
            with(spec, |s| {
                if callback == SPEED {
                    s.speed_result
                } else {
                    s.result
                }
            })
        }
        fn animation_speed(spec: *const Spec) -> u8 {
            with(spec, |s| s.speed)
        }
        fn animation_frames(_: *const Spec) -> u8 {
            7
        }
        fn animation_status(spec: *const Spec) -> AnimationStatus {
            with(spec, |s| s.status)
        }
        fn callback_mask(spec: *const Spec) -> ObjectCallbackMasks {
            with(spec, |s| s.mask)
        }
        fn grffile(spec: *const Spec) -> *const GRFFile {
            with(spec, |s| &raw const s.file)
        }
        fn grfid(_: *const Spec) -> u32 {
            GRFID
        }
    }
    #[expect(unsafe_code, reason = "a read of the test's own live spec")]
    fn with<R>(spec: *const Spec, f: impl FnOnce(&Spec) -> R) -> R {
        // SAFETY: Every case passes a spec that lives through its call.
        f(unsafe { &*spec })
    }

    /// What a step did, in order. A callback, a sound and a dirty mark carry the tile's state
    /// at their call.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Event {
        Callback(CallbackID, u32, u32, State),
        Random,
        Sound(u16, State),
        Dirty(State),
    }
    /// The tile's frame and its animated state.
    type State = (u8, AnimatedTileState);
    thread_local! {
        static EVENTS: RefCell<Vec<Event>> = const { RefCell::new(Vec::new()) };
        static TICK: Cell<u64> = const { Cell::new(0) };
        static AMBIENT: Cell<bool> = const { Cell::new(true) };
    }
    fn state() -> State {
        let map = World::new(crate::animated_tile::services().shared());
        (
            map.get_animation_frame(TILE),
            map.get_animated_tile_state(TILE),
        )
    }
    extern "C" fn tick() -> u64 {
        TICK.get()
    }
    /// Record the draws since the last event, then `event`.
    fn record(event: Event) {
        record_draws();
        EVENTS.with_borrow_mut(|e| e.push(event));
    }
    fn record_draws() {
        for _ in 0..GAME.taken() {
            EVENTS.with_borrow_mut(|e| e.push(Event::Random));
        }
    }
    extern "C" fn dirty(tile: u32) {
        assert_eq!(tile, TILE.base());
        record(Event::Dirty(state()));
    }
    /// A sound at [`TILE`] begins; [`events`] adds its ID.
    fn sound() {
        record(Event::Sound(u16::MAX, state()));
    }
    /// The events since the last call, each sound with the ID that was heard.
    fn events() -> Vec<Event> {
        let mut heard = crate::sound::testing::heard().into_iter();
        let mut events = EVENTS.take();
        for event in &mut events {
            if let Event::Sound(id, _) = event {
                *id = heard.next().expect("a sound on the tile");
            }
        }
        assert_eq!(heard.next(), None, "a sound without a call");
        events
    }

    /// Run `f` with an object tile on the map, the services above and one config of [`GRFID`].
    fn run(f: impl FnOnce()) {
        let shared = |s: &mut crate::services::Services| {
            s.tick_counter = tick;
            s.mark_dirty = dirty;
        };
        let mut map = TestMap::new(6, 6).with_shared(shared).with_movement();
        let place = crate::sound::testing::tile_box(6, 1, 0);
        crate::sound::testing::listen_at(place, Some(sound));
        map.set_tile_type(TILE, TileType::MP_OBJECT);
        crate::newgrf_commons::callback_tests::with_config(GRFID, GRFBugs::EMPTY, || {
            AMBIENT.set(true);
            let settings = crate::settings_type::SettingAddresses {
                ambient: AMBIENT.with(Cell::as_ptr).cast_const(),
                ..crate::settings_type::SettingAddresses::NULL
            };
            let shared = crate::services::Services {
                settings: &raw const settings,
                ..*map.shared()
            };
            let table = crate::animated_tile::Services {
                shared: &raw const shared,
                ..crate::test_tables::ANIMATION
            };
            let previous = crate::animated_tile::exchange(&raw const table);
            f();
            initialize_animated_tiles();
            crate::animated_tile::exchange(previous);
        });
    }
    /// Put the tile alone in the list, animated, at `frame`.
    fn start(frame: u8) {
        let map = World::new(crate::animated_tile::services().shared());
        initialize_animated_tiles();
        map.set_animated_tile_state(TILE, AnimatedTileState::None);
        add_animated_tile(TILE, false);
        map.set_animation_frame(TILE, frame);
        GAME.set(0x1234_5678, 0);
        events();
    }
    /// The tile's state after `AnimateTile`, and what the call did.
    fn animate(spec: &Spec, random: bool) -> (State, Vec<Event>) {
        Base::animate_tile(spec, std::ptr::null_mut(), TILE, random, 0);
        assert_eq!(animated_tile_indices(), [TILE.base()]);
        record_draws();
        (state(), events())
    }

    /// The next frame without a callback, and with each kind of result: `0xFF` stops the tile
    /// and keeps its frame, `0xFE` advances as without a callback, `0xFD` and other low bytes
    /// are the frame itself, and a failed callback advances. The callback receives a random
    /// draw only when the spec asks for one.
    #[test]
    fn next_frame_follows_the_callback_result_and_the_loop_flag() {
        run(|| {
            for looping in [false, true] {
                // Past the last frame: a loop restarts, anything else stops at the frame.
                let advanced = if looping { (0, ANIMATED) } else { (7, DELETED) };
                let mut spec = Spec::new();
                spec.status = if looping {
                    AnimationStatus::Looping
                } else {
                    AnimationStatus::NonLooping
                };
                start(3);
                assert_eq!(
                    animate(&spec, true),
                    ((4, ANIMATED), vec![Event::Dirty((4, ANIMATED))])
                );
                start(7);
                assert_eq!(animate(&spec, true).0, advanced);
                // A frame past the last one never loops.
                start(9);
                assert_eq!(animate(&spec, true), ((9, DELETED), vec![]));

                spec.mask =
                    ObjectCallbackMasks::from_element(ObjectCallbackMask::AnimationNextFrame);
                for (result, expected) in [
                    (CALLBACK_FAILED, advanced),
                    (0xFD, (0xFD, ANIMATED)),
                    (0xFE, advanced),
                    (0xFF, (7, DELETED)),
                    (3, (3, ANIMATED)),
                ] {
                    for bits in [false, true] {
                        spec.result = result;
                        start(7);
                        let (after, events) = animate(&spec, bits);
                        assert_eq!(after, expected, "{looping} {bits} {result:#x}");
                        let mut wanted = Vec::new();
                        if bits {
                            wanted.push(Event::Random);
                        }
                        let param1 = if bits { 0x1234_5678 } else { 0 };
                        wanted.push(Event::Callback(NEXT, param1, 0, (7, ANIMATED)));
                        if expected.0 != 7 {
                            wanted.push(Event::Dirty(expected));
                        }
                        assert_eq!(events, wanted, "{looping} {bits} {result:#x}");
                    }
                }
            }
        });
    }

    /// A step runs at the ticks its speed divides: the callback's speed is clamped to 16 (65536
    /// ticks), a failed one leaves the property, and the property's own value is not clamped:
    /// the shift count wraps at 64.
    #[test]
    fn speed_gates_the_tick_from_the_callback_or_the_property() {
        run(|| {
            let steps = |spec: &Spec| {
                [0, 1, 2, 65_536, 1 << 63].map(|tick| {
                    TICK.set(tick);
                    start(0);
                    animate(spec, false).0.0 == 1
                })
            };
            let mut spec = Spec::new();
            spec.speed = 1;
            spec.mask = ObjectCallbackMasks::from_element(ObjectCallbackMask::AnimationSpeed);
            for (result, expected) in [
                (0, [true, true, true, true, true]),
                (1, [true, false, true, true, true]),
                (16, [true, false, false, true, true]),
                (17, [true, false, false, true, true]),
                (255, [true, false, false, true, true]),
                (0x100, [true, true, true, true, true]),
                (0x10F, [true, false, false, true, true]),
                (CALLBACK_FAILED, [true, false, true, true, true]),
            ] {
                spec.speed_result = result;
                assert_eq!(steps(&spec), expected, "callback {result:#x}");
            }
            spec.mask = ObjectCallbackMasks::EMPTY;
            for (speed, expected) in [
                (0, [true, true, true, true, true]),
                (16, [true, false, false, true, true]),
                (63, [true, false, false, false, true]),
                (64, [true, true, true, true, true]),
                (255, [true, false, false, false, true]),
            ] {
                spec.speed = speed;
                assert_eq!(steps(&spec), expected, "property {speed}");
            }
            TICK.set(0);
        });
    }

    /// A speed result of `0x100` and more is reported once for a file of version 8, and not for
    /// version 7; a failed callback is not a result.
    #[test]
    fn an_invalid_speed_is_reported_for_version_8_only() {
        run(|| {
            let mut spec = Spec::new();
            spec.mask = ObjectCallbackMasks::from_element(ObjectCallbackMask::AnimationSpeed);
            let mut reported = |version, result| {
                spec.file.grf_version = version;
                spec.speed_result = result;
                start(0);
                animate(&spec, false);
                crate::newgrf_commons::callback_tests::reports()
            };
            for result in [0xFF, 0x100, 0x1FF, CALLBACK_FAILED] {
                assert_eq!(reported(7, result), [], "{result:#x}");
            }
            let callback = u64::from(SPEED.to_underlying());
            assert_eq!(reported(8, 0xFF), []);
            assert_eq!(reported(8, 0x100), [(callback, 0x100)]);
            assert_eq!(reported(8, 0x1FF), [(callback, 0x1FF)]);
            assert_eq!(reported(8, CALLBACK_FAILED), []);
        });
    }

    /// `AnimateTile` plays the sound of bits 8 to 14 after the callback and before it writes the
    /// frame, with ambient sound on; bit 15 is no sound.
    #[test]
    fn a_step_plays_its_sound_before_it_writes_the_frame() {
        run(|| {
            let mut spec = Spec::new();
            spec.mask = ObjectCallbackMasks::from_element(ObjectCallbackMask::AnimationNextFrame);
            for (result, sounds, after) in [
                (0x0103, true, (3, ANIMATED)),
                (0x7F03, true, (3, ANIMATED)),
                (0x01FF, true, (7, DELETED)),
                (0x8003, false, (3, ANIMATED)),
            ] {
                for ambient in [false, true] {
                    AMBIENT.set(ambient);
                    spec.result = result;
                    start(7);
                    let mut wanted = vec![Event::Callback(NEXT, 0, 0, (7, ANIMATED))];
                    if sounds && ambient {
                        let deleted = result & 0xFF == 0xFF;
                        let state = if deleted { DELETED } else { ANIMATED };
                        wanted.push(Event::Sound(result >> 8, (7, state)));
                    }
                    if after.0 != 7 {
                        wanted.push(Event::Dirty(after));
                    }
                    assert_eq!(animate(&spec, false), (after, wanted), "{result:#x}");
                }
            }
        });
    }

    /// `ChangeAnimationFrame`: a failed callback and `0xFD` change nothing, `0xFE` starts the
    /// tile, `0xFF` stops it, and a frame starts it and marks it dirty once, only if the frame
    /// changed. The sound follows the change.
    #[test]
    fn a_trigger_changes_the_frame_before_it_plays_its_sound() {
        run(|| {
            let mut spec = Spec::new();
            for deleted in [false, true] {
                let before = (7, if deleted { DELETED } else { ANIMATED });
                for (result, after, dirty) in [
                    (CALLBACK_FAILED, before, false),
                    (0x1FD, before, false),
                    (0x1FE, (7, ANIMATED), false),
                    (0x1FF, (7, DELETED), false),
                    (0x103, (3, ANIMATED), true),
                    (0x107, (7, ANIMATED), false),
                    (0x8003, (3, ANIMATED), true),
                ] {
                    spec.result = result;
                    start(7);
                    if deleted {
                        World::new(crate::animated_tile::services().shared())
                            .set_animated_tile_state(TILE, DELETED);
                    }
                    Base::change_animation_frame(
                        TRIGGER,
                        &raw const spec,
                        std::ptr::null_mut(),
                        TILE,
                        0xABCD,
                        9,
                        0,
                    );
                    let mut wanted = vec![Event::Callback(TRIGGER, 0xABCD, 9, before)];
                    if dirty {
                        // The mark comes before `AddAnimatedTile` changes the state.
                        wanted.push(Event::Dirty((after.0, before.1)));
                    }
                    if (0x100..0x8000).contains(&result) {
                        wanted.push(Event::Sound(1, after));
                    }
                    assert_eq!(events(), wanted, "{deleted} {result:#x}");
                    assert_eq!(state(), after, "{deleted} {result:#x}");
                    assert_eq!(animated_tile_indices(), [TILE.base()]);
                }
            }
        });
    }
}
