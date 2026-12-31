/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! What a viewport shows of the vehicles (`vehicle.cpp`): `_vehicle_viewport_hash` with
//! `UpdateVehicleViewportHash` and the viewport part of `ResetVehicleHash`,
//! `Vehicle::UpdateBoundingBoxCoordinates`, both `UpdateViewport`,
//! `Vehicle::MarkAllViewportsDirty`, `ViewportAddVehicles` with `DoDrawVehicle`, and
//! `CheckClickOnVehicle`.
//!
//! The hash links are the record members `hash_viewport_next` and `hash_viewport_prev`. A
//! record's address is stable while it is in the hash: the record is boxed, and
//! `vehicle::lifecycle::delete_vehicle` removes the vehicle from the hash before it calls the
//! shell's destructor, which releases the record. Every record pointer in the hash is live and
//! serialized under the game-state mutex for each access here.
//!
//! No bucket is remembered: a vehicle's old and new place are hashed again and compared. A redraw
//! can change `coord` and leave the vehicle in its bucket, so the bucket that the old place gives
//! need not be the one that the vehicle is in. Unlinking goes through `hash_viewport_prev`, which
//! is right from any bucket.
//!
//! An update runs for each moving vehicle in the game loop. It allocates nothing, and
//! loads the address of the resolver's table without a call. A lookup of an image, whose callbacks
//! reach the record, writes to a sequence of its own.

use crate::bitmath_func::gb;
use crate::game_state::GameState;
use crate::geometry_type::Rect;
use crate::gfx_type::DrawPixelInfo;
use crate::landscape::remap_coords;
use crate::map_func::Map;
use crate::math::is_inside_mm;
use crate::network::network_dedicated;
use crate::sprite::Coord3D;
use crate::sprites::{PAL_NONE, PALETTE_CRASH};
use crate::tile_type::{MAX_VEHICLE_PIXEL_X, MAX_VEHICLE_PIXEL_Y};
use crate::transparency::{TransparencyOption, is_invisibility_set, is_transparency_set};
use crate::vehicle::palette::get_vehicle_palette;
use crate::vehicle::{VehicleRef, VehicleServices};
use crate::vehicle_base::{
    INVALID_COORD, VehState, VehicleRecord, VehicleSpriteSeq, get_image, update_delta_xy,
};
use crate::vehicle_type::{EngineImageType, VehicleType};
use crate::viewport::draw_bounding_boxes;
use crate::viewport::sprites::{
    add_sortable_sprite_to_draw, end_sprite_combine, start_sprite_combine,
};
use crate::viewport_type::Viewport;
use crate::zoom_func::scale_by_zoom;
use crate::zoom_type::{ZOOM_BASE, ZOOM_BASE_SHIFT};
use std::ptr;

/// `ZOOM_BASE_SHIFT`, as the hash shifts by it.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original adds the `uint` ZOOM_BASE_SHIFT, which is 2"
)]
const ZOOM_SHIFT: u8 = ZOOM_BASE_SHIFT as u8;

// Number of bits in the hash to use from each vehicle coord
const GEN_HASHX_BITS: u8 = 6;
const GEN_HASHY_BITS: u8 = 6;

// Size of each hash bucket
const GEN_HASHX_BUCKET_BITS: u8 = 7;
const GEN_HASHY_BUCKET_BITS: u8 = 6;

// Maximum size until hash repeats
const GEN_HASHX_SIZE: u32 = 1 << (GEN_HASHX_BUCKET_BITS + GEN_HASHX_BITS + ZOOM_SHIFT);
const GEN_HASHY_SIZE: u32 = 1 << (GEN_HASHY_BUCKET_BITS + GEN_HASHY_BITS + ZOOM_SHIFT);

// Increments to reach next bucket in hash table
const GEN_HASHX_INC: u32 = 1;
const GEN_HASHY_INC: u32 = 1 << GEN_HASHX_BITS;

// Mask to wrap-around buckets
const GEN_HASHX_MASK: u32 = (1 << GEN_HASHX_BITS) - 1;
const GEN_HASHY_MASK: u32 = ((1 << GEN_HASHY_BITS) - 1) << GEN_HASHX_BITS;

/// The number of buckets.
const TOTAL_HASH_SIZE: usize = 1 << (GEN_HASHX_BITS + GEN_HASHY_BITS);

// Border size of MAX_VEHICLE_PIXEL_xy
const BORDER_X: i32 = MAX_VEHICLE_PIXEL_X * ZOOM_BASE;
const BORDER_Y: i32 = MAX_VEHICLE_PIXEL_Y * ZOOM_BASE;

static VEHICLE_VIEWPORT_HASH: GameState<[*mut VehicleRecord; TOTAL_HASH_SIZE]> =
    GameState::new([ptr::null_mut(); TOTAL_HASH_SIZE]);

/// Compute hash for vehicle coord
fn get_viewport_hash_x(x: i32) -> u32 {
    gb(
        x.cast_unsigned(),
        GEN_HASHX_BUCKET_BITS + ZOOM_SHIFT,
        GEN_HASHX_BITS,
    )
}

/// Compute hash for vehicle coord
fn get_viewport_hash_y(y: i32) -> u32 {
    gb(
        y.cast_unsigned(),
        GEN_HASHY_BUCKET_BITS + ZOOM_SHIFT,
        GEN_HASHY_BITS,
    ) << GEN_HASHX_BITS
}

/// `&_vehicle_viewport_hash[hash]`.
fn bucket(hash: u32) -> *mut *mut VehicleRecord {
    VEHICLE_VIEWPORT_HASH
        .get()
        .cast::<*mut VehicleRecord>()
        .wrapping_add(hash as usize)
}

/// `_vehicle_viewport_hash[hash]`.
#[expect(unsafe_code, reason = "loads one bucket of the module's hash")]
fn hash_head(hash: u32) -> Option<VehicleRef> {
    // SAFETY: `hash` joins two masked parts, so it is below `TOTAL_HASH_SIZE`; the module's
    // serialized access.
    VehicleRef::of_nullable(unsafe { bucket(hash).read() })
}

/// The bucket of a place, or null for an invalid one.
fn bucket_of(x: i32, y: i32) -> *mut *mut VehicleRecord {
    if x == INVALID_COORD {
        ptr::null_mut()
    } else {
        bucket(get_viewport_hash_x(x) + get_viewport_hash_y(y))
    }
}

/// `UpdateVehicleViewportHash`: move the vehicle from the bucket of its old place to that of its
/// new one. An `x` of `INVALID_COORD` is no place.
#[expect(unsafe_code, reason = "links and unlinks a live record")]
fn update_vehicle_viewport_hash(v: VehicleRef, x: i32, y: i32, old_x: i32, old_y: i32) {
    let new_hash = bucket_of(x, y);
    let old_hash = bucket_of(old_x, old_y);

    if old_hash == new_hash {
        return;
    }

    /* remove from hash table? */
    if !old_hash.is_null() {
        if let Some(next) = VehicleRef::of_nullable(v.hash_viewport_next()) {
            next.set_hash_viewport_prev(v.hash_viewport_prev());
        }
        // SAFETY: The `hash_viewport_prev` of a vehicle in the hash addresses its bucket or its
        // predecessor's `hash_viewport_next`.
        unsafe { v.hash_viewport_prev().write(v.hash_viewport_next()) };
    }

    /* insert into hash table? */
    if !new_hash.is_null() {
        // SAFETY: `new_hash` is a bucket of the hash.
        v.set_hash_viewport_next(unsafe { new_hash.read() });
        if let Some(next) = VehicleRef::of_nullable(v.hash_viewport_next()) {
            next.set_hash_viewport_prev(v.hash_viewport_next_address());
        }
        v.set_hash_viewport_prev(new_hash);
        // SAFETY: As above.
        unsafe { new_hash.write(v.0.as_ptr()) };
    }
}

/// The viewport part of `ResetVehicleHash`: empty the hash, keeping each vehicle's stale links.
#[expect(unsafe_code, reason = "stores the module's whole hash")]
pub(crate) fn reset_vehicle_viewport_hash() {
    // SAFETY: The hash's whole extent; the module's serialized access.
    unsafe { ptr::write_bytes(bucket(0), 0, TOTAL_HASH_SIZE) };
}

/// `~Vehicle`'s `UpdateVehicleViewportHash(this, INVALID_COORD, 0, old_coord.left,
/// old_coord.top)`: remove a vehicle that is deleted from the hash.
pub(crate) fn remove_from_viewport_hash(v: VehicleRef) {
    #[cfg(test)]
    testing::observe(testing::Entry::RemoveFromViewportHash, v);
    let old_coord = v.old_coord();
    update_vehicle_viewport_hash(v, INVALID_COORD, 0, old_coord.left, old_coord.top);
}

/// `Vehicle::UpdateBoundingBoxCoordinates`: update the bounding box co-ordinates of the vehicle.
/// With `update_cache`, update the cached values for previous co-ordinate values.
fn update_bounding_box_coordinates(v: VehicleRef, update_cache: bool) {
    let mut new_coord = v.sprite_seq().get_bounds();
    let bounds = v.bounds();
    let (x, y, z) = (
        v.x_pos().wrapping_add(bounds.origin.x.into()),
        v.y_pos().wrapping_add(bounds.origin.y.into()),
        v.z_pos(),
    );

    /* z-bounds are not used. */
    let pt = remap_coords(
        x.wrapping_add(bounds.offset.x.into()),
        y.wrapping_add(bounds.offset.y.into()),
        z,
    );
    new_coord.left = new_coord.left.wrapping_add(pt.x);
    new_coord.top = new_coord.top.wrapping_add(pt.y);
    new_coord.right = new_coord
        .right
        .wrapping_add(pt.x)
        .wrapping_add(2 * ZOOM_BASE);
    new_coord.bottom = new_coord
        .bottom
        .wrapping_add(pt.y)
        .wrapping_add(2 * ZOOM_BASE);

    if draw_bounding_boxes() {
        let z = z.wrapping_add(bounds.origin.z.into());
        let far = (
            x.wrapping_add(bounds.extent.x.into()),
            y.wrapping_add(bounds.extent.y.into()),
            z.wrapping_add(bounds.extent.z.into()),
        );
        new_coord = Rect {
            left: new_coord.left.min(remap_coords(far.0, y, z).x),
            right: new_coord
                .right
                .max(remap_coords(x, far.1, z).x.wrapping_add(1)),
            top: new_coord.top.min(remap_coords(x, y, far.2).y),
            bottom: new_coord
                .bottom
                .max(remap_coords(far.0, far.1, z).y.wrapping_add(1)),
        };
    }

    let coord = v.coord();
    v.set_old_coord(if update_cache {
        /*
         * If the old coordinates are invalid, set the cache to the new coordinates for correct
         * behaviour the next time the coordinate cache is checked.
         */
        if coord.left == INVALID_COORD {
            new_coord
        } else {
            coord
        }
    } else {
        /* Extend the bounds of the existing cached bounding box so the next dirty window is correct */
        united(v.old_coord(), coord)
    });

    v.set_coord(new_coord);
}

/// The smallest rectangle around two: the original's `std::min` and `std::max` of each edge.
fn united(a: Rect, b: Rect) -> Rect {
    Rect {
        left: a.left.min(b.left),
        top: a.top.min(b.top),
        right: a.right.max(b.right),
        bottom: a.bottom.max(b.bottom),
    }
}

/// `Vehicle::UpdateViewport(dirty)`: update the vehicle on the viewport, updating the right hash
/// and setting the new coordinates. With `dirty`, mark the (new and old) coordinates of the
/// vehicle as dirty.
pub(crate) fn update_place_on_viewport(v: VehicleRef, dirty: bool) {
    #[cfg(test)]
    testing::observe(testing::Entry::UpdatePlace { dirty }, v);
    /* If the existing cache is invalid we should ignore it, as it will be set to the current coords by UpdateBoundingBoxCoordinates */
    let ignore_cached_coords = v.old_coord().left == INVALID_COORD;

    update_bounding_box_coordinates(v, true);

    let (coord, old_coord) = (v.coord(), v.old_coord());
    if ignore_cached_coords {
        update_vehicle_viewport_hash(v, coord.left, coord.top, INVALID_COORD, INVALID_COORD);
    } else {
        update_vehicle_viewport_hash(v, coord.left, coord.top, old_coord.left, old_coord.top);
    }

    if dirty {
        v.set_is_viewport_candidate(if ignore_cached_coords {
            mark_vehicle_dirty(v)
        } else {
            crate::viewport::mark_all_viewports_dirty(united(old_coord, coord))
        });
    }
}

/// `SpecializedVehicle::UpdateViewport(force_update, update_delta)`: update vehicle sprite- and
/// position caches. With `force_update`, force updating the vehicle on the viewport; with
/// `update_delta`, also update the delta.
pub(crate) fn update_viewport(
    vs: &VehicleServices,
    v: VehicleRef,
    force_update: bool,
    update_delta: bool,
) {
    #[cfg(test)]
    testing::observe(
        testing::Entry::UpdateViewport {
            force_update,
            update_delta,
        },
        v,
    );
    let mut sprite_has_changed = false;

    /* Skip updating sprites on dedicated servers without screen */
    if network_dedicated() {
        return;
    }

    if update_delta {
        update_delta_xy(vs, v);
    }

    /*
     * Only check for a new sprite sequence if the vehicle direction
     * has changed since we last checked it, assuming that otherwise
     * there won't be enough change in bounding box or offsets to need
     * to resolve a new sprite.
     */
    if v.direction() != v.sprite_cache_last_direction() || v.is_viewport_candidate() {
        let mut seq = VehicleSpriteSeq::EMPTY;

        let direction = v.direction();
        get_image(
            vs.newgrf(),
            v,
            direction,
            EngineImageType::EIT_ON_MAP,
            &mut seq,
        );
        if v.sprite_seq() != seq {
            sprite_has_changed = true;
            v.store_sprite_seq(seq);
        }

        v.set_sprite_cache_last_direction(v.direction());
        v.set_revalidate_before_draw(false);
    } else {
        /*
         * A change that could potentially invalidate the sprite has been
         * made, signal that we should still resolve it before drawing on a
         * viewport.
         */
        v.set_revalidate_before_draw(true);
    }

    if force_update || sprite_has_changed {
        update_place_on_viewport(v, true);
    }
}

/// `v->UpdatePositionAndViewport()`: update the position of the vehicle, and update the viewport.
/// `map` gives the entry's map, which only the position update reads.
pub(crate) fn update_position_and_viewport(v: VehicleRef, map: impl FnOnce() -> Map) {
    if v.r#type() != VehicleType::VEH_EFFECT {
        super::occupancy::update_position(v, map());
    }
    update_place_on_viewport(v, true);
}

/// `Vehicle::MarkAllViewportsDirty`: marks viewports dirty where the vehicle's image is. Returns
/// true if at least one viewport has a dirty block.
pub(crate) fn mark_vehicle_dirty(v: VehicleRef) -> bool {
    #[cfg(test)]
    testing::observe(testing::Entry::MarkDirty, v);
    crate::viewport::mark_all_viewports_dirty(v.coord())
}

/// `DoDrawVehicle`: add vehicle sprite for drawing to the screen.
fn do_draw_vehicle(v: VehicleRef) {
    let status = v.vehstatus();
    let pal = if !status.test(VehState::DefaultPalette) {
        PAL_NONE
    } else if status.test(VehState::Crashed) {
        PALETTE_CRASH
    } else {
        get_vehicle_palette(v)
    };

    /* Check whether the vehicle shall be transparent due to the game state */
    let shadowed = status.test(VehState::Shadow);

    if v.r#type() == VehicleType::VEH_EFFECT {
        /* Check whether the vehicle shall be transparent/invisible due to GUI settings.
         * However, transparent smoke and bubbles look weird, so always hide them. */
        let to = crate::effect::EffectVehicle::of(v).get_transparency_option();
        if to != TransparencyOption::TO_INVALID
            && (is_transparency_set(to) || is_invisibility_set(to))
        {
            return;
        }
    }

    let world = Coord3D {
        x: v.x_pos(),
        y: v.y_pos(),
        z: v.z_pos(),
    };
    let bounds = v.bounds();
    let seq = v.sprite_seq();
    start_sprite_combine();
    for image in &seq.seq[..seq.count as usize] {
        let pal2 = if image.pal == 0 || status.test(VehState::Crashed) {
            pal
        } else {
            image.pal
        };
        add_sortable_sprite_to_draw(image.sprite, pal2, world, &bounds, shadowed, None);
    }
    end_sprite_combine();
}

/// The buckets of an area, which wraps around: at least one on each axis.
#[derive(Clone, Copy, Debug)]
struct HashArea {
    /// `xl`: the first column.
    left: u32,
    /// `xu`: the last column.
    right: u32,
    /// `yl`: the first row.
    top: u32,
    /// `yu`: the last row.
    bottom: u32,
}

impl HashArea {
    /// Call `visit` with each vehicle of the area, in the order of the hash. `visit` changes no
    /// link.
    fn for_each(self, mut visit: impl FnMut(VehicleRef)) {
        let mut hy = self.top;
        loop {
            let mut hx = self.left;
            loop {
                let mut current = hash_head(hx + hy); // already masked & 0xFFF
                while let Some(v) = current {
                    visit(v);
                    current = VehicleRef::of_nullable(v.hash_viewport_next());
                }
                if hx == self.right {
                    break;
                }
                hx = (hx + GEN_HASHX_INC) & GEN_HASHX_MASK;
            }
            if hy == self.bottom {
                break;
            }
            hy = (hy + GEN_HASHY_INC) & GEN_HASHY_MASK;
        }
    }
}

/// Whether a vehicle's image, with a border around it, touches the area that is drawn.
fn is_in(area: Rect, coord: Rect, border_x: i32, border_y: i32) -> bool {
    area.left <= coord.right.wrapping_add(border_x)
        && area.top <= coord.bottom.wrapping_add(border_y)
        && area.right >= coord.left.wrapping_sub(border_x)
        && area.bottom >= coord.top.wrapping_sub(border_y)
}

/// Resolve the image of a vehicle that can be drawn as part of a viewport again, as the sprite may
/// not be correct.
fn revalidate(v: VehicleRef) {
    let mut seq = VehicleSpriteSeq::EMPTY;
    let vs = crate::services_assert::shared().vehicles();
    get_image(
        vs.newgrf(),
        v,
        v.direction(),
        EngineImageType::EIT_ON_MAP,
        &mut seq,
    );

    if seq.is_valid() && v.sprite_seq() != seq {
        v.store_sprite_seq(seq);
        /*
         * A sprite change may also result in a bounding box change,
         * so we need to update the bounding box again before we
         * check to see if the vehicle should be drawn. Note that
         * we can't interfere with the viewport hash at this point,
         * so we keep the original hash on the assumption there will
         * not be a significant change in the top and left coordinates
         * of the vehicle.
         */
        update_bounding_box_coordinates(v, false);
    }

    v.set_revalidate_before_draw(false);
}

/// `ViewportAddVehicles`: add the vehicle sprites that should be drawn at a part of the screen.
/// `dpi` is the rectangle being drawn.
#[inline(never)]
pub(crate) fn viewport_add_vehicles(dpi: &DrawPixelInfo) {
    /* The bounding rectangle */
    let area = Rect {
        left: dpi.left,
        top: dpi.top,
        right: dpi.left.wrapping_add(dpi.width),
        bottom: dpi.top.wrapping_add(dpi.height),
    };

    /* The hash area to scan */
    let (left, right) = if dpi.width.wrapping_add(BORDER_X).cast_unsigned() < GEN_HASHX_SIZE {
        (
            get_viewport_hash_x(area.left.wrapping_sub(BORDER_X)),
            get_viewport_hash_x(area.right),
        )
    } else {
        /* scan whole hash row */
        (0, GEN_HASHX_MASK)
    };
    let (top, bottom) = if dpi.height.wrapping_add(BORDER_Y).cast_unsigned() < GEN_HASHY_SIZE {
        (
            get_viewport_hash_y(area.top.wrapping_sub(BORDER_Y)),
            get_viewport_hash_y(area.bottom),
        )
    } else {
        /* scan whole column */
        (0, GEN_HASHY_MASK)
    };

    let buckets = HashArea {
        left,
        right,
        top,
        bottom,
    };
    buckets.for_each(|v| {
        if v.vehstatus().test(VehState::Hidden) || !is_in(area, v.coord(), BORDER_X, BORDER_Y) {
            return;
        }
        /*
         * This vehicle can potentially be drawn as part of this viewport and
         * needs to be revalidated, as the sprite may not be correct.
         */
        if v.revalidate_before_draw() {
            revalidate(v);
        }

        if is_in(area, v.coord(), 0, 0) {
            do_draw_vehicle(v);
        }
    });
}

/// `CheckClickOnVehicle`: find the vehicle close to the clicked coordinates. `x` and `y` are the
/// coordinates in the viewport `vp` that was clicked in. Returns the closest vehicle, or `None` if
/// none found.
#[expect(
    clippy::cast_sign_loss,
    reason = "IsInsideMM takes its arguments as size_t, which a negative place exceeds"
)]
pub(crate) fn check_click_on_vehicle(vp: &Viewport, x: i32, y: i32) -> Option<VehicleRef> {
    let x = x.wrapping_sub(vp.left);
    let y = y.wrapping_sub(vp.top);
    if !is_inside_mm(x as usize, 0, vp.width as usize)
        || !is_inside_mm(y as usize, 0, vp.height as usize)
    {
        return None;
    }

    let x = scale_by_zoom(x, vp.zoom).wrapping_add(vp.virtual_left);
    let y = scale_by_zoom(y, vp.zoom).wrapping_add(vp.virtual_top);

    /* The hash area to scan */
    let buckets = HashArea {
        left: get_viewport_hash_x(x.wrapping_sub(BORDER_X)),
        right: get_viewport_hash_x(x),
        top: get_viewport_hash_y(y.wrapping_sub(BORDER_Y)),
        bottom: get_viewport_hash_y(y),
    };

    let mut found = None;
    let mut best_dist = u32::MAX;
    buckets.for_each(|v| {
        let (status, coord) = (v.vehstatus(), v.coord());
        if status.test(VehState::Hidden)
            || status.test(VehState::Unclickable)
            || x < coord.left
            || x > coord.right
            || y < coord.top
            || y > coord.bottom
        {
            return;
        }

        let off_middle = |low: i32, high: i32, at: i32| {
            (low.wrapping_add(high) >> 1)
                .wrapping_sub(at)
                .wrapping_abs()
        };
        let dist = off_middle(coord.left, coord.right, x)
            .max(off_middle(coord.top, coord.bottom, y))
            .cast_unsigned();

        if dist < best_dist {
            found = Some(v);
            best_dist = dist;
        }
    });

    found
}

#[cfg(test)]
pub(crate) mod testing;
#[cfg(test)]
mod tests;
