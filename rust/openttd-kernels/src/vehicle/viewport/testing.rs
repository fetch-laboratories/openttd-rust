/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! What a test sees of the vehicles' updates on the viewports: which of [`super`]'s functions is
//! entered, for which vehicle. The function then runs. Each test has a process of its own.

use crate::console;
use crate::geometry_type::Rect;
use crate::gfx_type::{SpriteID, SpriteType};
use crate::spritecache::testing::set_sprite;
use crate::test_kit::leak;
use crate::vehicle::VehicleRef;
use std::cell::Cell;

/// A function that a vehicle's update enters, with its arguments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Entry {
    /// [`super::update_viewport`].
    UpdateViewport {
        force_update: bool,
        update_delta: bool,
    },
    /// [`super::update_place_on_viewport`].
    UpdatePlace { dirty: bool },
    /// [`super::mark_vehicle_dirty`].
    MarkDirty,
    /// [`super::remove_from_viewport_hash`].
    RemoveFromViewportHash,
    /// [`crate::vehicle_base::update_delta_xy`].
    UpdateDeltaXY,
}

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    static OBSERVER: Cell<Option<Observer>> = const { Cell::new(None) };
}

/// What a test does at an entry.
type Observer = fn(Entry, VehicleRef);

/// Call `see` at each entry, before the function's first statement.
pub(crate) fn observe_updates(see: Observer) {
    OBSERVER.set(Some(see));
}

/// Enter a function.
pub(crate) fn observe(entry: Entry, v: VehicleRef) {
    if let Some(see) = OBSERVER.get() {
        see(entry, v);
    }
}

/// Bind what an update asks for: the server that a vehicle moves on, and a sprite without a size
/// for each number that a vehicle without a `NewGRF` has.
fn bind(network_dedicated: bool) {
    console::bind(leak(console::Services {
        network_dedicated: std::ptr::from_mut(Box::leak(Box::new(network_dedicated))),
        ..console::Services::TEST_TABLE
    }));
    for sprite in 0..5000 {
        blank_sprite(sprite, (0, 0), (0, 0));
    }
}

/// Bind a dedicated server, on which a type's own update ends after its entry.
pub(crate) fn bind_dedicated() {
    bind(true);
}

/// Bind a game with a screen, on which an update looks for the image of its vehicle.
pub(crate) fn bind_with_screen() {
    bind(false);
}

/// Put a sprite of a size and an offset, but without pixels, in the cache.
pub(crate) fn blank_sprite(sprite: SpriteID, size: (u16, u16), offset: (i16, i16)) {
    // The header of a cached sprite begins with its height, width and offsets.
    let header = [
        size.1.to_ne_bytes(),
        size.0.to_ne_bytes(),
        offset.0.to_ne_bytes(),
        offset.1.to_ne_bytes(),
    ];
    set_sprite(sprite, SpriteType::Normal, 1, header.as_flattened());
}

/// Take a vehicle that a fixture frees out of the hash, which no observer sees: the test's own
/// updates are over.
pub(crate) fn leave_hash(v: VehicleRef) {
    let see = OBSERVER.take();
    super::remove_from_viewport_hash(v);
    OBSERVER.set(see);
}

/// Whether no vehicle is in the hash.
pub(crate) fn is_hash_empty() -> bool {
    (0_u32..)
        .take(super::TOTAL_HASH_SIZE)
        .all(|hash| super::hash_head(hash).is_none())
}

/// Give a vehicle that was never updated a place, for a viewport to hear its sounds. The
/// constructor leaves it nowhere.
pub(crate) fn place(v: VehicleRef) {
    v.set_coord(Rect::default());
}
