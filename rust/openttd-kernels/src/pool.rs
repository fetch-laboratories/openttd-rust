/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `core/pool_func.hpp` policy. Native shells retain their allocator, constructors,
//! index layout and destructor chain. Records bind at owner initialization, not allocation.
//!
//! # Safety
//! All raw operations require a stable live owner and the game-state mutex/startup
//! contract. No pool, buffer, shell or record borrow may span a callback. Callbacks
//! cannot unwind; destroy must retire the record and call `free_item` through sized
//! delete. Allocation/deallocation/index leaves cannot mutate this pool. Post hooks
//! and destructors may reenter; buffer pointers expire on growth/cleaning. Dropping
//! the owner releases buffers only, without implicitly deleting native shells.
#![allow(clippy::missing_safety_doc)] // Raw entry points share the module's access contract.

use crate::bitmath_func::{clr_bit_size, find_first_bit, set_bit_size};
use crate::game_state::GameState;
use crate::industrytype::NativeVec;
use crate::math::align;
use crate::services_assert::native_assert;
use std::ffi::c_void;
use std::marker::PhantomData;
use std::ptr::null_mut;

crate::abi::shared_records! {
    fn abi_record;
    /// Shell and record have independent construction/destruction observation points.
    #[derive(Clone, Copy)]
    "RustPoolSlot" ["pool"] => pub struct PoolSlot {
        /// Native shell, published before construction and retained through destruction.
        pub shell: *mut c_void,
        /// Rust record, published and retired by its actual owner.
        pub record: *mut c_void,
    }
    /// Intrusive link in dead, natively allocated shell bytes.
    "RustPoolCacheLink" ["pool"] => pub struct PoolCacheLink {
        /// Previous cache head; stored only after shell destruction.
        pub next: *mut PoolCacheLink,
    }
    /// Canonical storage; its address stays stable until the owner is dropped.
    "RustPoolDescriptor" ["pool"] => pub struct PoolDescriptor {
        /// Initialized slots, with canonical buffer pointer, length and capacity.
        pub slots: NativeVec<PoolSlot> => "RustVector<RustPoolSlot>",
        /// Native-size occupancy words, including occupied tail padding.
        pub used_bitmap: NativeVec<usize> => "RustVector<std::size_t>",
        /// Ordinary search starts at the word containing this coordinate.
        pub first_free: usize,
        /// Live extent; freeing a slot never decreases it.
        pub first_unused: usize,
        /// Number of occupied shell slots.
        pub items: usize,
        /// `WITH_ASSERT` allocation credit; untouched when assertions are disabled.
        pub checked: usize,
        /// Suppresses bitmap clearing and post hooks during cleanup.
        pub cleaning: bool,
        /// LIFO list of dead native shell allocations.
        pub alloc_cache: *mut PoolCacheLink,
        /// `Tindex::End().base()`: maximum number of pool slots.
        pub max_size: usize,
        /// Native `WITH_ASSERT`, independent of Rust build profile.
        pub assertions: bool,
    }
    /// Native leaves, copied before callbacks so no Rust owner borrow survives reentry.
    #[derive(Clone, Copy)]
    "RustPoolNativeOps" ["pool"] => pub struct NativeOps {
        /// Stable native binding context; not a pool metadata mirror.
        pub context: *mut c_void,
        /// `std::allocator<uint8_t>::allocate(size)`; does not zero bytes.
        pub allocate: unsafe extern "C" fn(*mut c_void, usize) -> *mut c_void,
        /// Matching native byte allocator, with the original size.
        pub deallocate: unsafe extern "C" fn(*mut c_void, *mut c_void, usize),
        /// Write `PoolItem::index` through its actual native layout.
        pub set_index: unsafe extern "C" fn(*mut c_void, *mut c_void, usize),
        /// `delete Titem *`, including record teardown and sized delete.
        pub destroy: unsafe extern "C" fn(*mut c_void, *mut c_void),
        /// `Titem::PostDestructor(index)`; may reuse this index immediately.
        pub post_destructor: unsafe extern "C" fn(*mut c_void, usize),
    }

    /// Immutable native instantiation parameters.
    #[derive(Clone, Copy)]
    "RustPoolConfig" ["pool"] => pub struct PoolConfig {
        /// `Tindex::End().base()`.
        pub max_size: usize,
        /// Power-of-two `Tgrowth_step` required by original `Align`.
        pub growth_step: usize,
        /// `Tcache`.
        pub cache: bool,
        /// `sizeof(Titem)` for cached reuse/drain, not a derived allocation size.
        pub item_size: usize,
        /// Native `WITH_ASSERT`, independent of Rust build profile.
        pub assertions: bool,
    }


}

/// `Pool::BITMAP_SIZE`: the number of slots in one `BitmapStorage` (`size_t`) word.
const BITMAP_SIZE: usize = usize::BITS as usize;
/// `Pool::NO_FREE_ITEM`: constant to indicate we can't allocate any more items
const NO_FREE_ITEM: usize = usize::MAX;

/// Allocation failures returned before the native caller formats/throws an error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AllocationError {
    /// `FatalError("{}: no more free items", name)`.
    Exhausted,
    /// `SlErrorCorruptFmt("{} index {} out of range ({})", name, index, max)`.
    OutOfRange,
    /// `SlErrorCorruptFmt("{} index {} already in use", name, index)`.
    AlreadyUsed,
}

impl PoolDescriptor {
    /// Source unsigned subtraction, including `count > max_size` wraparound.
    ///
    /// # Safety
    /// `view` must point to a live, writable `PoolDescriptor` with no concurrent conflicting
    /// access.
    #[must_use]
    #[expect(
        unsafe_code,
        reason = "reads and updates the live PoolDescriptor capacity and assertion credit in place"
    )]
    pub unsafe fn can_allocate(view: *mut Self, count: usize) -> bool {
        // SAFETY: Caller guarantees `view` points to a live, uniquely accessible descriptor.
        unsafe {
            let ok = (*view).items <= (*view).max_size.wrapping_sub(count);
            if (*view).assertions {
                (*view).checked = if ok { count } else { 0 };
            }
            ok
        }
    }
}

/// Non-descriptor `PoolCore` allocation parameters; `max_size` and `assertions` live only in
/// `PoolCore::view` (`PoolDescriptor`) so capacity checks and allocation share one authority.
struct PoolCorePolicy {
    growth_step: usize,
    cache: bool,
    item_size: usize,
}

/// Stable owner. There is no second `Vec` or descriptor metadata to synchronize.
pub struct PoolCore {
    view: PoolDescriptor,
    policy: PoolCorePolicy,
    ops: NativeOps,
}

impl PoolCore {
    /// Allocate a stable descriptor. `PoolBase` registration remains native.
    #[must_use]
    pub fn new(config: PoolConfig, ops: NativeOps) -> Box<Self> {
        Box::new(Self {
            view: PoolDescriptor {
                slots: NativeVec::new(),
                used_bitmap: NativeVec::new(),
                first_free: 0,
                first_unused: 0,
                items: 0,
                checked: 0,
                cleaning: false,
                alloc_cache: null_mut(),
                max_size: config.max_size,
                assertions: config.assertions,
            },
            policy: PoolCorePolicy {
                growth_step: config.growth_step,
                cache: config.cache,
                item_size: config.item_size,
            },
            ops,
        })
    }

    /// Inline native readers retain this pointer, refreshing buffer pointers on mutation.
    #[expect(
        unsafe_code,
        reason = "takes the address of the live PoolCore descriptor"
    )]
    pub unsafe fn descriptor(pool: *mut Self) -> *mut PoolDescriptor {
        // SAFETY: Under the module safety contract, `pool` points to a live `PoolCore` owner.
        unsafe { &raw mut (*pool).view }
    }

    /// Source unsigned subtraction, including `n > max_size` wraparound.
    #[expect(
        unsafe_code,
        reason = "delegates to PoolDescriptor::can_allocate on the live PoolCore descriptor"
    )]
    pub unsafe fn can_allocate(pool: *mut Self, n: usize) -> bool {
        // SAFETY: Caller guarantees `pool` points to a live, uniquely accessible `PoolCore`.
        unsafe { PoolDescriptor::can_allocate(&raw mut (*pool).view, n) }
    }

    /// `ResizeFor`: resizes the pool so `index` can be addressed. Preconditions:
    /// `index >= size` and `index < MAX_SIZE`.
    #[expect(
        unsafe_code,
        reason = "resizes slot and bitmap vectors in place on the live PoolCore"
    )]
    unsafe fn resize_for(pool: *mut Self, index: usize) {
        // SAFETY: Under the module safety contract, `pool` is uniquely accessible with no
        // surviving borrows; `old_size / BITMAP_SIZE` and `new_size / BITMAP_SIZE` are strictly
        // below `used_bitmap.len()` (`align(new_size, BITMAP_SIZE) / BITMAP_SIZE`) whenever the
        // corresponding size is not a multiple of `BITMAP_SIZE`.
        unsafe {
            let old_size = (*pool).view.slots.len();
            native_assert!((*pool).view.assertions => index >= old_size);
            native_assert!((*pool).view.assertions => index < (*pool).view.max_size);
            let step = (*pool).policy.growth_step;
            let new_size = align(index + 1, step);
            let new_size = new_size.min((*pool).view.max_size);
            (*pool).view.slots.resize(
                new_size,
                PoolSlot {
                    shell: null_mut(),
                    record: null_mut(),
                },
            );
            (*pool)
                .view
                .used_bitmap
                .resize(align(new_size, BITMAP_SIZE) / BITMAP_SIZE, 0);
            let bitmap = (*pool).view.used_bitmap.as_mut_ptr();
            if !old_size.is_multiple_of(BITMAP_SIZE) {
                // Already-allocated bits above old size are now unused.
                *bitmap.add(old_size / BITMAP_SIZE) &= !(usize::MAX << (old_size % BITMAP_SIZE));
            }
            if !new_size.is_multiple_of(BITMAP_SIZE) {
                // Bits above new size are considered used.
                *bitmap.add(new_size / BITMAP_SIZE) |= usize::MAX << (new_size % BITMAP_SIZE);
            }
        }
    }

    /// `FindFirstFree`: searches for first free index. Returns the first free index,
    /// `NO_FREE_ITEM` on failure.
    #[expect(
        unsafe_code,
        reason = "scans the occupancy bitmap and grows PoolCore in place"
    )]
    unsafe fn find_first_free(pool: *mut Self) -> usize {
        // SAFETY: Under the module safety contract, `pool` is uniquely accessible; `word` stays
        // below `used_bitmap.len()`, and `resize_for` is called only when `first_unused < max_size`.
        unsafe {
            let bits = BITMAP_SIZE;
            for word in ((*pool).view.first_free / bits)..(*pool).view.used_bitmap.len() {
                let available = !*(*pool).view.used_bitmap.as_mut_ptr().add(word);
                if available != 0 {
                    return word * bits + usize::from(find_first_bit(available as u64));
                }
            }
            native_assert!((*pool).view.assertions => (*pool).view.first_unused == (*pool).view.slots.len());
            if (*pool).view.first_unused < (*pool).view.max_size {
                Self::resize_for(pool, (*pool).view.first_unused);
                return (*pool).view.first_unused;
            }
            native_assert!((*pool).view.assertions => (*pool).view.first_unused == (*pool).view.max_size);
            NO_FREE_ITEM
        }
    }

    /// Ordinary new: search/grow precedes assertion-credit consumption and exhaustion.
    ///
    /// # Errors
    /// Returns `Exhausted` after consuming ordinary assertion credit.
    #[expect(
        unsafe_code,
        reason = "allocates a shell slot in the live PoolCore through native callbacks"
    )]
    pub unsafe fn allocate(pool: *mut Self, size: usize) -> Result<*mut c_void, AllocationError> {
        // SAFETY: Under the module safety contract, `pool` is uniquely accessible; `find_first_free`
        // returns either `NO_FREE_ITEM` or a free index below `slots.len()`.
        unsafe {
            let index = Self::find_first_free(pool);
            if (*pool).view.assertions {
                native_assert!((*pool).view.assertions => (*pool).view.checked != 0);
                (*pool).view.checked = (*pool).view.checked.wrapping_sub(1);
            }
            if index == NO_FREE_ITEM {
                return Err(AllocationError::Exhausted);
            }
            (*pool).view.first_free = index + 1;
            Ok(Self::allocate_item(pool, size, index))
        }
    }

    /// Indexed load allocation leaves ordinary cursor and assertion credit unchanged.
    ///
    /// # Errors
    /// Returns `OutOfRange` before growth, or `AlreadyUsed` after growth if occupied.
    #[expect(
        unsafe_code,
        reason = "allocates a specific shell slot in the live PoolCore"
    )]
    pub unsafe fn allocate_at(
        pool: *mut Self,
        size: usize,
        index: usize,
    ) -> Result<*mut c_void, AllocationError> {
        // SAFETY: Under the module safety contract, `pool` is uniquely accessible; `resize_for`
        // guarantees `index < slots.len()` before dereferencing slot `index`.
        unsafe {
            if index >= (*pool).view.max_size {
                return Err(AllocationError::OutOfRange);
            }
            if index >= (*pool).view.slots.len() {
                Self::resize_for(pool, index);
            }
            if !(*(*pool).view.slots.as_mut_ptr().add(index))
                .shell
                .is_null()
            {
                return Err(AllocationError::AlreadyUsed);
            }
            Ok(Self::allocate_item(pool, size, index))
        }
    }

    /// `AllocateItem`: makes given index valid. Preconditions: `index < size` and the slot
    /// is empty.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "SetBit takes the bit position as uint8_t; index % BITMAP_SIZE narrows to it"
    )]
    #[expect(
        unsafe_code,
        reason = "publishes the allocated shell pointer and updates bitmap and native index"
    )]
    unsafe fn allocate_item(pool: *mut Self, size: usize, index: usize) -> *mut c_void {
        // SAFETY: Under the module safety contract, `pool` is uniquely accessible, `index` is
        // below `slots.len()` and `used_bitmap.len() * BITMAP_SIZE`, every non-null `alloc_cache`
        // node stores a valid `PoolCacheLink` written by `free_item`, `ops` is copied before
        // calling non-reentrant `allocate`/`set_index`, and no Rust reference spans those calls.
        unsafe {
            native_assert!((*pool).view.assertions => (*(*pool).view.slots.as_mut_ptr().add(index))
                    .shell
                    .is_null());
            (*pool).view.first_unused = (*pool).view.first_unused.max(index + 1);
            (*pool).view.items += 1;
            let ops = (*pool).ops;
            let shell = if (*pool).policy.cache && !(*pool).view.alloc_cache.is_null() {
                native_assert!((*pool).view.assertions => (*pool).policy.item_size == size);
                let cached = (*pool).view.alloc_cache;
                (*pool).view.alloc_cache = (*cached).next;
                cached.cast()
            } else {
                (ops.allocate)(ops.context, size)
            };
            (*(*pool).view.slots.as_mut_ptr().add(index)).shell = shell;
            set_bit_size(
                &mut *(*pool)
                    .view
                    .used_bitmap
                    .as_mut_ptr()
                    .add(index / BITMAP_SIZE),
                (index % BITMAP_SIZE) as u8,
            );
            (ops.set_index)(ops.context, shell, index);
            shell
        }
    }

    /// Publish only at real record-owner initialization; borrowed shells never bind.
    #[expect(
        unsafe_code,
        reason = "publishes the Rust record pointer into an occupied PoolCore slot"
    )]
    pub unsafe fn bind_record(pool: *mut Self, index: usize, record: *mut c_void) {
        // SAFETY: Under the module safety contract, `pool` is live and `index < slots.len()`.
        unsafe {
            (*(*pool).view.slots.as_mut_ptr().add(index)).record = record;
        }
    }

    /// Called at record-owner destruction, before its Rust allocation becomes invalid.
    #[expect(
        unsafe_code,
        reason = "clears the Rust record pointer from an occupied PoolCore slot"
    )]
    pub unsafe fn retire_record(pool: *mut Self, index: usize) {
        // SAFETY: Under the module safety contract, `pool` is live and `index < slots.len()`.
        unsafe {
            (*(*pool).view.slots.as_mut_ptr().add(index)).record = null_mut();
        }
    }

    /// Sized delete calls this after the destructor chain, while shell is still published.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "ClrBit takes the bit position as uint8_t; index % BITMAP_SIZE narrows to it"
    )]
    #[expect(
        unsafe_code,
        reason = "deallocates or caches a freed shell and updates PoolCore metadata"
    )]
    pub unsafe fn free_item(pool: *mut Self, size: usize, index: usize) {
        // SAFETY: Under the module safety contract, `pool` is live and uniquely accessible,
        // `index < slots.len()`, the shell at `index` was allocated with size/alignment able to
        // hold `PoolCacheLink` when `cache` is enabled, `ops` is copied before `deallocate` and
        // potentially reentrant `post_destructor`, and no Rust borrow spans either callback.
        unsafe {
            native_assert!((*pool).view.assertions => index < (*pool).view.slots.len());
            let shell = (*(*pool).view.slots.as_mut_ptr().add(index)).shell;
            native_assert!((*pool).view.assertions => !shell.is_null());
            let ops = (*pool).ops;
            if (*pool).policy.cache {
                let cached = shell.cast::<PoolCacheLink>();
                (*cached).next = (*pool).view.alloc_cache;
                (*pool).view.alloc_cache = cached;
            } else {
                (ops.deallocate)(ops.context, shell, size);
            }
            (*(*pool).view.slots.as_mut_ptr().add(index)).shell = null_mut();
            (*pool).view.first_free = (*pool).view.first_free.min(index);
            (*pool).view.items -= 1;
            if !(*pool).view.cleaning {
                clr_bit_size(
                    &mut *(*pool)
                        .view
                        .used_bitmap
                        .as_mut_ptr()
                        .add(index / BITMAP_SIZE),
                    (index % BITMAP_SIZE) as u8,
                );
                (ops.post_destructor)(ops.context, index);
            }
        }
    }

    /// Ascending live traversal. Cleanup preserves assertion credit and suppresses post hooks.
    #[expect(
        unsafe_code,
        reason = "destroys all live shells and drains cached allocations in PoolCore"
    )]
    pub unsafe fn clean(pool: *mut Self) {
        // SAFETY: Under the module safety contract, `pool` is live, `ops` is copied before
        // reentrant `destroy` calls, `first_unused` and `slots.as_mut_ptr()` are reread every
        // iteration with no surviving borrows, and cached shell nodes are valid `PoolCacheLink`s
        // allocated with `item_size`.
        unsafe {
            (*pool).view.cleaning = true;
            let ops = (*pool).ops;
            let mut index = 0;
            while index < (*pool).view.first_unused {
                let shell = (*(*pool).view.slots.as_mut_ptr().add(index)).shell;
                if !shell.is_null() {
                    (ops.destroy)(ops.context, shell);
                }
                index += 1;
            }
            native_assert!((*pool).view.assertions => (*pool).view.items == 0);
            (*pool).view.slots = NativeVec::new();
            (*pool).view.used_bitmap = NativeVec::new();
            (*pool).view.first_unused = 0;
            (*pool).view.first_free = 0;
            (*pool).view.cleaning = false;
            if (*pool).policy.cache {
                while !(*pool).view.alloc_cache.is_null() {
                    let cached = (*pool).view.alloc_cache;
                    (*pool).view.alloc_cache = (*cached).next;
                    (ops.deallocate)(ops.context, cached.cast(), (*pool).policy.item_size);
                }
            }
        }
    }
}

/// An owner's existing transparent pool-ID type supplies its native integer coordinate.
pub trait PoolId: Copy {
    /// Convert without generation checks or changing the native integer domain.
    fn index(self) -> usize;
}

/// Implements [`PoolId`] for an original ID type by its `base()`.
macro_rules! pool_id {
    ($id:ty) => {
        impl $crate::pool::PoolId for $id {
            fn index(self) -> usize {
                self.base() as usize
            }
        }
    };
}
pub(crate) use pool_id;

/// `GetRawIndex(size_t)`.
impl PoolId for usize {
    fn index(self) -> usize {
        self
    }
}

pool_id!(crate::vehicle_type::VehicleID);

/// Nonowning typed access, invalidated when the owner is destroyed.
pub struct TypedPool<I, R, S> {
    view: *const PoolDescriptor,
    marker: PhantomData<fn(I) -> (R, S)>,
}

impl<I, R, S> Clone for TypedPool<I, R, S> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<I, R, S> Copy for TypedPool<I, R, S> {}
impl<I: PoolId, R, S> TypedPool<I, R, S> {
    /// The descriptor must outlive this view; raw reads follow the module's access contract.
    #[must_use]
    #[expect(
        unsafe_code,
        reason = "unsafe constructor requires caller to guarantee descriptor lifetime"
    )]
    pub const unsafe fn from_descriptor(view: *const PoolDescriptor) -> Self {
        Self {
            view,
            marker: PhantomData,
        }
    }
    /// Resolve the current record directly, with one slot pointer load; a hole returns null.
    #[expect(unsafe_code, reason = "reads the live pool descriptor slot in place")]
    pub unsafe fn record(&self, id: I) -> *mut R {
        // SAFETY: Under the module safety contract, `self.view` is live with no concurrent
        // mutation, and `index < first_unused <= slots.len()`.
        unsafe {
            let index = id.index();
            if index < (*self.view).first_unused {
                (*(*self.view).slots.as_mut_ptr().add(index)).record.cast()
            } else {
                null_mut()
            }
        }
    }
    /// `Pool::Get`: returns the record at index `id`, which must be below the pool's live
    /// extent. The extent assertion takes the native path; the slot load follows it, and a
    /// free slot returns null. Where assertions are disabled, an index at or past the extent
    /// returns null rather than reading past the slots.
    ///
    /// # Safety
    /// The view's descriptor is live.
    #[expect(unsafe_code, reason = "reads the live pool descriptor extent and slot")]
    pub unsafe fn get(&self, id: I) -> *mut R {
        let index = id.index();
        // SAFETY: The view's live descriptor.
        native_assert!(index < unsafe { (*self.view).first_unused });
        // SAFETY: As above.
        unsafe { self.record(id) }
    }
    /// Native shell identity remains distinct from the typed Rust record.
    #[expect(unsafe_code, reason = "reads the live pool descriptor slot in place")]
    pub unsafe fn shell(&self, id: I) -> *mut S {
        // SAFETY: Under the module safety contract, `self.view` is live with no concurrent
        // mutation, and `index < first_unused <= slots.len()`.
        unsafe {
            let index = id.index();
            if index < (*self.view).first_unused {
                (*(*self.view).slots.as_mut_ptr().add(index)).shell.cast()
            } else {
                null_mut()
            }
        }
    }
    /// `Pool::GetPoolSize`: returns first unused index. Useful when iterating over all pool
    /// items.
    ///
    /// # Safety
    /// The view's descriptor is live.
    #[must_use]
    #[expect(
        unsafe_code,
        reason = "reads first_unused from the live pool descriptor"
    )]
    pub unsafe fn pool_size(&self) -> usize {
        // SAFETY: The view's live descriptor.
        unsafe { (*self.view).first_unused }
    }
    /// `PoolIterator::ValidateIndex` and the item it yields: the first slot at or after `index`
    /// that holds a shell, as its index, shell and record, rereading the live extent and slots
    /// at each slot; `None` where the iterator reaches its end sentinel. One slot load serves
    /// both the validity test and `Get(index)`.
    ///
    /// # Safety
    /// The view's descriptor is live, and nothing mutates the pool during this call.
    #[must_use]
    #[expect(unsafe_code, reason = "scans live slots in the pool descriptor")]
    pub unsafe fn next_item(&self, mut index: usize) -> Option<(usize, *mut S, *mut R)> {
        // SAFETY: Under the module safety contract, `self.view` is live with no concurrent
        // mutation, and `index < first_unused <= slots.len()` on every slot load.
        unsafe {
            while index < (*self.view).first_unused {
                let slot = *(*self.view).slots.as_mut_ptr().add(index);
                if !slot.shell.is_null() {
                    return Some((index, slot.shell.cast(), slot.record.cast()));
                }
                index += 1;
            }
            None
        }
    }
    /// `Pool::CanAllocate`: tests whether `count` items can be allocated using source unsigned
    /// subtraction (including wraparound when `count > max_size`) and updates `checked` when
    /// `assertions` is enabled.
    ///
    /// # Safety
    /// `self.view` must point to live mutable pool storage (`PoolCore` heap allocation or
    /// `TestPool`) with no concurrent conflicting access.
    #[must_use]
    #[expect(
        unsafe_code,
        reason = "calls PoolDescriptor::can_allocate on live mutable pool storage"
    )]
    pub unsafe fn can_allocate(&self, count: usize) -> bool {
        // SAFETY: Caller guarantees `self.view` points to live mutable pool storage with exclusive
        // access.
        unsafe { PoolDescriptor::can_allocate(self.view.cast_mut(), count) }
    }
    /// `Pool::IsValidID`: tests whether `id` is within the live extent and holds a non-null shell.
    /// Checks `shell` rather than `record`, matching `Pool::IsValidID` and `RustPool::IsValidID`.
    ///
    /// # Safety
    /// The view's descriptor is live and nothing mutates the pool during this call.
    #[must_use]
    #[expect(
        unsafe_code,
        reason = "reads the live pool descriptor extent and shell slot"
    )]
    pub unsafe fn is_valid_id(&self, id: I) -> bool {
        // SAFETY: Caller guarantees the descriptor is live with no concurrent mutation.
        unsafe {
            let index = id.index();
            index < (*self.view).first_unused
                && !(*(*self.view).slots.as_mut_ptr().add(index))
                    .shell
                    .is_null()
        }
    }
    /// `Pool::GetNumItems`: returns the number of occupied shell slots.
    ///
    /// # Safety
    /// The view's descriptor is live.
    #[must_use]
    #[expect(
        unsafe_code,
        reason = "reads items count from the live pool descriptor"
    )]
    pub unsafe fn num_items(&self) -> usize {
        // SAFETY: Caller guarantees the descriptor is live.
        unsafe { (*self.view).items }
    }
    /// `Pool::CleaningPool`: returns whether the pool is currently being cleaned.
    ///
    /// # Safety
    /// The view's descriptor is live.
    #[must_use]
    #[expect(
        unsafe_code,
        reason = "reads cleaning flag from the live pool descriptor"
    )]
    pub unsafe fn cleaning(&self) -> bool {
        // SAFETY: Caller guarantees the descriptor is live.
        unsafe { (*self.view).cleaning }
    }
    /// `Pool::Iterate`: ascending iterator over all live shell slots starting at index `0`.
    /// Each `next()` call rereads `first_unused` and `slots` via [`Self::next_item`].
    ///
    /// # Safety
    /// The descriptor must stay live through the iterator's last `next()` call, and nothing may
    /// mutate the pool concurrently during a `next()` call.
    #[must_use]
    #[expect(
        unsafe_code,
        reason = "unsafe iterator entry requires caller to guarantee descriptor lifetime"
    )]
    pub unsafe fn iter(self) -> TypedPoolIter<I, R, S> {
        TypedPoolIter {
            pool: self,
            next: 0,
        }
    }
    /// `Pool::Iterate(from)`: ascending iterator over all live shell slots starting at `from`.
    /// Each `next()` call rereads `first_unused` and `slots` via [`Self::next_item`].
    ///
    /// # Safety
    /// The descriptor must stay live through the iterator's last `next()` call, and nothing may
    /// mutate the pool concurrently during a `next()` call.
    #[must_use]
    #[expect(
        unsafe_code,
        reason = "unsafe iterator entry requires caller to guarantee descriptor lifetime"
    )]
    pub unsafe fn iter_from(self, from: usize) -> TypedPoolIter<I, R, S> {
        TypedPoolIter {
            pool: self,
            next: from,
        }
    }
    /// Resolve an ordinary 1-based wire saveload reference to `(shell, record)`.
    ///
    /// Wire value `0` denotes null (`Ok(None)`). Non-zero values address slot `raw_ref - 1`.
    /// Pre-save-version-4.4 `REF_VEHICLE_OLD` translation stays with the saveload codec.
    ///
    /// # Errors
    /// Returns `Err(raw_ref - 1)` when the decoded slot index is out of range or vacant (null
    /// shell).
    ///
    /// # Safety
    /// The view's descriptor is live and nothing mutates the pool during this call.
    #[expect(
        unsafe_code,
        reason = "reads the live pool descriptor slot for saveload resolution"
    )]
    pub unsafe fn resolve_saveload_ref(
        &self,
        raw_ref: usize,
    ) -> Result<Option<(*mut S, *mut R)>, usize> {
        let Some(index) = raw_ref.checked_sub(1) else {
            return Ok(None);
        };
        // SAFETY: Caller guarantees the descriptor is live with no concurrent mutation.
        unsafe {
            if index < (*self.view).first_unused {
                let slot = *(*self.view).slots.as_mut_ptr().add(index);
                if !slot.shell.is_null() {
                    return Ok(Some((slot.shell.cast(), slot.record.cast())));
                }
            }
        }
        Err(index)
    }
    /// Resolve an ordinary 1-based wire saveload reference to its record pointer.
    ///
    /// Wire value `0` returns `Ok(null_mut())`. Pre-save-version-4.4 `REF_VEHICLE_OLD` translation
    /// stays with the saveload codec.
    ///
    /// # Errors
    /// Returns `Err(raw_ref - 1)` when the decoded slot index is out of range or vacant (null
    /// shell).
    ///
    /// # Safety
    /// The view's descriptor is live and nothing mutates the pool during this call.
    #[expect(
        unsafe_code,
        reason = "delegates to resolve_saveload_ref on the live descriptor"
    )]
    pub unsafe fn resolve_saveload_record(&self, raw_ref: usize) -> Result<*mut R, usize> {
        // SAFETY: Caller guarantees the descriptor is live with no concurrent mutation.
        unsafe { self.resolve_saveload_ref(raw_ref) }
            .map(|entry| entry.map_or(null_mut(), |(_, record)| record))
    }
    /// Resolve an ordinary 1-based wire saveload reference to its shell pointer.
    ///
    /// Wire value `0` returns `Ok(null_mut())`. Pre-save-version-4.4 `REF_VEHICLE_OLD` translation
    /// stays with the saveload codec.
    ///
    /// # Errors
    /// Returns `Err(raw_ref - 1)` when the decoded slot index is out of range or vacant (null
    /// shell).
    ///
    /// # Safety
    /// The view's descriptor is live and nothing mutates the pool during this call.
    #[expect(
        unsafe_code,
        reason = "delegates to resolve_saveload_ref on the live descriptor"
    )]
    pub unsafe fn resolve_saveload_shell(&self, raw_ref: usize) -> Result<*mut S, usize> {
        // SAFETY: Caller guarantees the descriptor is live with no concurrent mutation.
        unsafe { self.resolve_saveload_ref(raw_ref) }
            .map(|entry| entry.map_or(null_mut(), |(shell, _)| shell))
    }
    /// `PoolIterator::ValidateIndex`: reread live extent/slots, using the native end sentinel.
    #[must_use]
    #[expect(
        unsafe_code,
        reason = "delegates to next_item on the live pool descriptor"
    )]
    pub unsafe fn next_index(&self, index: usize, max_size: usize) -> usize {
        // SAFETY: The caller's live descriptor.
        unsafe { self.next_item(index) }.map_or(max_size, |(index, _, _)| index)
    }
}

/// Ascending iterator over live shell slots of a [`TypedPool`].
///
/// Rereads `first_unused` and `slots` on every `next()` call so mid-iteration pool mutations stay
/// observed until exhaustion. Exhaustion is terminal, matching `PoolIterator::ValidateIndex`
/// storing `MAX_SIZE`.
pub struct TypedPoolIter<I, R, S> {
    pool: TypedPool<I, R, S>,
    next: usize,
}

impl<I, R, S> std::fmt::Debug for TypedPoolIter<I, R, S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TypedPoolIter")
            .field("view", &self.pool.view)
            .field("next", &self.next)
            .finish()
    }
}

impl<I: PoolId, R, S> Iterator for TypedPoolIter<I, R, S> {
    type Item = (usize, *mut S, *mut R);

    #[expect(
        unsafe_code,
        reason = "reads the live pool descriptor guaranteed by TypedPool::iter"
    )]
    fn next(&mut self) -> Option<Self::Item> {
        if self.next == usize::MAX {
            return None;
        }
        // SAFETY: `TypedPool::iter` / `iter_from` guarantee the descriptor stays live through
        // the last `next()` call and nothing mutates the pool concurrently during `next()`.
        let Some(item) = (unsafe { self.pool.next_item(self.next) }) else {
            self.next = usize::MAX;
            return None;
        };
        self.next = item.0 + 1;
        Some(item)
    }
}

impl<I: PoolId, R, S> std::iter::FusedIterator for TypedPoolIter<I, R, S> {}

/// A record that is its own pool item: the pool's slot holds the record as shell and record, and
/// no C++ shell exists.
pub(crate) trait PoolRecord: Sized + 'static {
    /// `Tindex`.
    type Index: PoolId;
    /// The pool's name, which its messages start with.
    const NAME: &'static str;
    /// `Tindex::End().base()`.
    const MAX_SIZE: usize;
    /// `Tgrowth_step`.
    const GROWTH_STEP: usize;
    /// `Tcache`: whether the next allocation takes the bytes of the item freed last.
    const CACHE: bool = false;
    /// `Tindex{static_cast<Tindex::BaseType>(index)}`.
    fn id(index: usize) -> Self::Index;
    /// The address of `PoolItem::index` in the record at `item`, which may be uninitialised.
    fn index_address(item: *mut Self) -> *mut Self::Index;
}

/// Implements [`PoolRecord`] for a record with its ID in the field `index`, and [`PoolId`] for
/// that ID, from what the original's `Pool<Titem, Tindex, Tgrowth_step, Tpool_type, Tcache>`
/// and pool name state: `pool_record!(Depot, DepotID(u16), "Depot", 64)`, with the ID's base
/// type in brackets and a last `cache` where `Tcache` is set.
macro_rules! pool_record {
    ($record:ty, $id:ident($base:ty), $name:literal, $growth_step:literal $(, $cache:ident)?) => {
        impl $crate::pool::PoolRecord for $record {
            type Index = $id;
            const NAME: &'static str = $name;
            const MAX_SIZE: usize = $id::End.base() as usize;
            const GROWTH_STEP: usize = $growth_step;
            $(const CACHE: bool = $crate::pool::pool_record!(@$cache);)?

            #[expect(
                clippy::cast_possible_truncation,
                reason = "Tindex{static_cast<Tindex::BaseType>(index)} of the pool's set_index"
            )]
            fn id(index: usize) -> $id {
                $id::from_base(index as $base)
            }

            #[expect(unsafe_code, reason = "the address of the pool item's field")]
            fn index_address(item: *mut Self) -> *mut $id {
                // SAFETY: The pool passes the address of an item; no reference is formed.
                unsafe { &raw mut (*item).index }
            }
        }
        $crate::pool::pool_id!($id);
    };
    (@cache) => {
        true
    };
}
pub(crate) use pool_record;

/// The process-wide pool of a [`PoolRecord`], made at its first use and never freed, as the
/// original's static, with no `PostDestructor`. Every operation runs under the
/// module's contract: the game-state mutex serializes the pool.
pub(crate) struct RecordPool<T: PoolRecord> {
    core: GameState<*mut PoolCore>,
    max_size: usize,
    marker: PhantomData<fn() -> T>,
}

/// The pool's `allocate`: a record's bytes, not zeroed.
#[expect(unsafe_code, reason = "the pool's allocation leaf")]
unsafe extern "C" fn allocate_record<T>(_: *mut c_void, _: usize) -> *mut c_void {
    let layout = std::alloc::Layout::new::<T>();
    // SAFETY: A pool record holds its index, so its size is nonzero.
    let bytes = unsafe { std::alloc::alloc(layout) };
    if bytes.is_null() {
        std::alloc::handle_alloc_error(layout);
    }
    bytes.cast()
}

/// The pool's `deallocate`.
#[expect(unsafe_code, reason = "the pool's deallocation leaf")]
unsafe extern "C" fn deallocate_record<T>(_: *mut c_void, item: *mut c_void, _: usize) {
    // SAFETY: The pool frees bytes `allocate_record` returned.
    unsafe { std::alloc::dealloc(item.cast(), std::alloc::Layout::new::<T>()) };
}

/// The pool's `set_index`: a store to the new item, whose other bytes are not yet written.
#[expect(unsafe_code, reason = "a field-sized store to the new item")]
unsafe extern "C" fn set_record_index<T: PoolRecord>(
    _: *mut c_void,
    item: *mut c_void,
    index: usize,
) {
    // SAFETY: `item` is the pool's new allocation.
    unsafe { T::index_address(item.cast()).write(T::id(index)) };
}

/// The pool's `destroy`: `delete item`, in the pool `context`. The item's slot is the one its
/// `index` names, or is searched for where a record's `index` does not name it.
#[expect(unsafe_code, reason = "the pool's destruction leaf")]
unsafe extern "C" fn destroy_record<T: PoolRecord>(context: *mut c_void, item: *mut c_void) {
    let item = item.cast::<T>();
    // SAFETY: Cleaning passes a live item of the pool that `context` is.
    unsafe {
        let view =
            TypedPool::<T::Index, T, T>::from_descriptor(PoolCore::descriptor(context.cast()));
        let index = T::index_address(item).read();
        let slot = if view.shell(index) == item {
            index.index()
        } else {
            view.iter()
                .find(|&(_, live, _)| live == item)
                .map(|(slot, _, _)| slot)
                .expect("a live item sits in a slot of the pool")
        };
        delete_record(context.cast(), item, slot);
    }
}

/// The pool's `post_destructor`: the items have none.
extern "C" fn no_post_destructor(_: *mut c_void, _: usize) {}

/// `delete item`: unbind and drop the item, then free its slot. `PoolItem::operator delete`
/// frees the slot the item's `index` names, which it asserts is this item's; where a record's
/// `index` names another slot, that is undefined past a disabled assertion, and the slot freed
/// here is the item's own.
///
/// # Safety
/// `item` is the live item in slot `slot` of the live pool `core`, not read after.
#[expect(unsafe_code, reason = "destroys a pool item")]
unsafe fn delete_record<T: PoolRecord>(core: *mut PoolCore, item: *mut T, slot: usize) {
    // SAFETY: The caller's contract; the record is retired before it is dropped, and its index
    // is read before.
    unsafe {
        let index = T::index_address(item).read();
        PoolCore::retire_record(core, slot);
        std::ptr::drop_in_place(item);
        let view = TypedPool::<T::Index, T, T>::from_descriptor(PoolCore::descriptor(core));
        native_assert!(view.shell(index) == item);
        PoolCore::free_item(core, size_of::<T>(), slot);
    }
}

impl<T: PoolRecord> RecordPool<T> {
    /// The pool, not yet made.
    pub(crate) const fn new() -> Self {
        Self::with_max_size(T::MAX_SIZE)
    }

    /// A pool of at most `max_size` items; a test's stands in for a full production pool.
    const fn with_max_size(max_size: usize) -> Self {
        Self {
            core: GameState::new(null_mut()),
            max_size,
            marker: PhantomData,
        }
    }

    /// The pool's owner, made at its first use.
    #[expect(unsafe_code, reason = "the pool's slot")]
    pub(crate) fn core(&self) -> *mut PoolCore {
        // SAFETY: The module's contract serializes the slot.
        unsafe {
            let slot = self.core.get();
            if (*slot).is_null() {
                let config = PoolConfig {
                    max_size: self.max_size,
                    growth_step: T::GROWTH_STEP,
                    cache: T::CACHE,
                    item_size: size_of::<T>(),
                    assertions: crate::services_assert::asserting(),
                };
                let ops = NativeOps {
                    context: null_mut(),
                    allocate: allocate_record::<T>,
                    deallocate: deallocate_record::<T>,
                    set_index: set_record_index::<T>,
                    destroy: destroy_record::<T>,
                    post_destructor: no_post_destructor,
                };
                let core = Box::into_raw(PoolCore::new(config, ops));
                (*core).ops.context = core.cast();
                *slot = core;
            }
            *slot
        }
    }

    /// The typed view of the pool.
    #[expect(unsafe_code, reason = "a view of the pool")]
    pub(crate) fn view(&self) -> TypedPool<T::Index, T, T> {
        // SAFETY: The pool is never freed.
        unsafe { TypedPool::from_descriptor(PoolCore::descriptor(self.core())) }
    }

    /// `T::Get(index)`.
    #[expect(unsafe_code, reason = "reads the live pool")]
    pub(crate) fn get(&self, index: T::Index) -> *mut T {
        // SAFETY: The pool is never freed.
        unsafe { self.view().get(index) }
    }

    /// `T::Get(index)` of a `size_t` index that may not fit the ID: [`Self::get`] at that width.
    #[expect(unsafe_code, reason = "reads the live pool")]
    pub(crate) fn get_at(&self, index: usize) -> *mut T {
        // SAFETY: The pool is never freed.
        unsafe {
            TypedPool::<usize, T, T>::from_descriptor(PoolCore::descriptor(self.core())).get(index)
        }
    }

    /// `T::GetIfValid(index)`.
    #[expect(unsafe_code, reason = "reads the live pool")]
    pub(crate) fn get_if_valid(&self, index: T::Index) -> Option<*mut T> {
        // SAFETY: The pool is never freed.
        let item = unsafe { self.view().record(index) };
        (!item.is_null()).then_some(item)
    }

    /// `T::GetPoolSize()`.
    #[expect(unsafe_code, reason = "reads the live pool")]
    pub(crate) fn pool_size(&self) -> usize {
        // SAFETY: The pool is never freed.
        unsafe { self.view().pool_size() }
    }

    /// `T::GetNumItems()`.
    #[expect(unsafe_code, reason = "reads the live pool")]
    pub(crate) fn num_items(&self) -> usize {
        // SAFETY: The pool is never freed.
        unsafe { self.view().num_items() }
    }

    /// `T::Iterate()`: each live item in ascending slot order, the pool's live extent reread at
    /// each step, so that a body may delete the item it visits.
    pub(crate) fn iter(&self) -> impl Iterator<Item = *mut T> + use<T> {
        self.iter_slots().map(|(_, item)| item)
    }

    /// [`Self::iter`], each item with its slot, for records whose `index` may name another.
    #[expect(unsafe_code, reason = "iterates the live pool")]
    pub(crate) fn iter_slots(&self) -> impl Iterator<Item = (usize, *mut T)> + use<T> {
        // SAFETY: The pool is never freed; each step's reads end before the caller's body runs.
        unsafe { self.view().iter() }.map(|(slot, _, item)| (slot, item))
    }

    /// `T::CanAllocateItem(count)`: whether `count` more items fit, which the next `count`
    /// allocations' assertion credit records.
    #[expect(unsafe_code, reason = "the live pool")]
    pub(crate) fn can_allocate(&self, count: usize) -> bool {
        // SAFETY: The module's contract.
        unsafe { PoolCore::can_allocate(self.core(), count) }
    }

    /// `new T(...)`: take the lowest free slot, then have `init` build the record from its
    /// index, then bind it. `FatalError` when the pool is full.
    #[expect(unsafe_code, reason = "allocates and initialises a pool item")]
    pub(crate) fn allocate(
        &self,
        shared: &crate::services::Services,
        init: impl FnOnce(T::Index) -> T,
    ) -> *mut T {
        // SAFETY: The module's contract.
        let Ok(item) = (unsafe { PoolCore::allocate(self.core(), size_of::<T>()) }) else {
            crate::error_func::fatal_error(shared, &format!("{}: no more free items", T::NAME));
        };
        self.construct(item.cast(), init)
    }

    /// `new (index) T(...)`, for the chunk that loads the item in slot `index`; `Err` holds the
    /// message of the `SlErrorCorrupt` the original raises.
    #[expect(unsafe_code, reason = "allocates and initialises a pool item")]
    pub(crate) fn allocate_at(
        &self,
        index: T::Index,
        init: impl FnOnce(T::Index) -> T,
    ) -> Result<*mut T, String> {
        let index = index.index();
        // SAFETY: The module's contract.
        match unsafe { PoolCore::allocate_at(self.core(), size_of::<T>(), index) } {
            Ok(item) => Ok(self.construct(item.cast(), init)),
            Err(AllocationError::OutOfRange) => Err(format!(
                "{} index {index} out of range ({})",
                T::NAME,
                self.max_size
            )),
            Err(_) => Err(format!("{} index {index} already in use", T::NAME)),
        }
    }

    /// Build the record of the pool's new allocation `item` and bind it.
    #[expect(unsafe_code, reason = "initialises a pool item")]
    fn construct(&self, item: *mut T, init: impl FnOnce(T::Index) -> T) -> *mut T {
        // SAFETY: The allocation is the pool's, of `T`'s layout, with the index `set_index`
        // stored. The record is written before it is bound, and no borrow spans `init`.
        unsafe {
            let index = T::index_address(item).read();
            item.write(init(index));
            PoolCore::bind_record(self.core(), index.index(), item.cast());
        }
        item
    }

    /// `delete item`. The item is dead afterwards.
    ///
    /// # Safety
    /// `item` is a live item of this pool, whose `index` is its slot.
    #[expect(unsafe_code, reason = "destroys a pool item")]
    pub(crate) unsafe fn delete(&self, item: *mut T) {
        // SAFETY: The caller's contract; the item's `index` is its slot.
        unsafe { delete_record(self.core(), item, T::index_address(item).read().index()) };
    }

    /// [`Self::delete`] of the item in `slot`, whose `index` may name another slot.
    ///
    /// # Safety
    /// `item` is the live item in `slot` of this pool.
    #[expect(unsafe_code, reason = "destroys a pool item")]
    pub(crate) unsafe fn delete_at(&self, item: *mut T, slot: usize) {
        // SAFETY: The caller's contract.
        unsafe { delete_record(self.core(), item, slot) };
    }

    /// `CleanPool()`.
    #[expect(unsafe_code, reason = "the live pool")]
    pub(crate) fn clean(&self) {
        // SAFETY: The module's contract.
        unsafe { PoolCore::clean(self.core()) };
    }
}

#[cfg(test)]
impl<T: PoolRecord> RecordPool<T> {
    /// A pool that `max_size` items fill, running the production operations.
    pub(crate) const fn small(max_size: usize) -> Self {
        Self::with_max_size(max_size)
    }
}

#[cfg(test)]
pub(crate) mod fixture {
    use super::{PoolDescriptor, PoolId, PoolSlot, TypedPool};
    use crate::industrytype::NativeVec;
    use std::cell::UnsafeCell;
    use std::marker::PhantomData;
    use std::ptr::{NonNull, null, null_mut};

    struct TestPoolInner {
        descriptor: UnsafeCell<PoolDescriptor>,
        descriptor_ptr: *const PoolDescriptor,
    }

    /// Drop-safe, address-stable in-memory pool fixture for unit tests.
    ///
    /// Both `descriptor()` and `descriptor_slot()` point into a single heap allocation whose
    /// address stays fixed even when `TestPool` is moved.
    pub(crate) struct TestPool<I, R, S> {
        inner: NonNull<TestPoolInner>,
        marker: PhantomData<fn(I) -> (R, S)>,
    }

    impl<I, R, S> Drop for TestPool<I, R, S> {
        #[expect(
            unsafe_code,
            reason = "reclaims the uniquely owned TestPoolInner allocation created by Box::into_raw"
        )]
        fn drop(&mut self) {
            // SAFETY: `self.inner` was allocated with `Box::into_raw` in `with_assertions` and is
            // reclaimed exactly once here. `NativeVec` drops its slot buffer with the descriptor.
            unsafe {
                drop(Box::from_raw(self.inner.as_ptr()));
            }
        }
    }

    impl<I, R, S> TestPool<I, R, S> {
        /// Create an empty pool fixture with `assertions = false`.
        #[must_use]
        pub(crate) fn new(max_size: usize) -> Self {
            Self::with_assertions(max_size, false)
        }

        /// Create an empty pool fixture with explicit `max_size` and `assertions` flags.
        #[must_use]
        #[expect(
            unsafe_code,
            reason = "initializes the self-referencing descriptor_ptr after Box::into_raw"
        )]
        pub(crate) fn with_assertions(max_size: usize, assertions: bool) -> Self {
            let raw = Box::into_raw(Box::new(TestPoolInner {
                descriptor: UnsafeCell::new(PoolDescriptor {
                    slots: NativeVec::new(),
                    used_bitmap: NativeVec::new(),
                    first_free: 0,
                    first_unused: 0,
                    items: 0,
                    checked: 0,
                    cleaning: false,
                    alloc_cache: null_mut(),
                    max_size,
                    assertions,
                }),
                descriptor_ptr: null(),
            }));
            // SAFETY: `raw` is a non-null, uniquely owned allocation returned by `Box::into_raw`.
            // Computing `descriptor_ptr` after `Box::into_raw` avoids invalidating it on move.
            let inner = unsafe {
                (*raw).descriptor_ptr = UnsafeCell::raw_get(&raw const (*raw).descriptor);
                NonNull::new_unchecked(raw)
            };
            Self {
                inner,
                marker: PhantomData,
            }
        }

        /// Stable pointer to the heap-allocated `PoolDescriptor`.
        #[must_use]
        pub(crate) fn descriptor(&self) -> *const PoolDescriptor {
            self.descriptor_mut().cast_const()
        }

        /// Stable mutable pointer to the heap-allocated `PoolDescriptor`.
        #[must_use]
        #[expect(
            unsafe_code,
            reason = "takes the stable UnsafeCell pointer from the live TestPoolInner"
        )]
        pub(crate) fn descriptor_mut(&self) -> *mut PoolDescriptor {
            // SAFETY: `self.inner` points to a live `TestPoolInner` owned by `self`.
            unsafe { UnsafeCell::raw_get(&raw const (*self.inner.as_ptr()).descriptor) }
        }

        /// Stable pointer to a slot holding `self.descriptor()`, matching service tables that
        /// store `*const *const PoolDescriptor`.
        #[must_use]
        #[expect(
            unsafe_code,
            reason = "takes the stable descriptor_ptr slot address from the live TestPoolInner"
        )]
        pub(crate) fn descriptor_slot(&self) -> *const *const PoolDescriptor {
            // SAFETY: `self.inner` points to a live `TestPoolInner` owned by `self`.
            unsafe { &raw const (*self.inner.as_ptr()).descriptor_ptr }
        }

        /// Insert `(shell, record)` at `index`, growing `slots` with empty entries as needed, and
        /// update `first_unused`, `items`, and `first_free`.
        #[expect(
            unsafe_code,
            reason = "mutates the uniquely borrowed TestPool descriptor in place"
        )]
        pub(crate) fn insert(&mut self, index: usize, shell: *mut S, record: *mut R) {
            // SAFETY: `&mut self` grants unique access to the descriptor.
            let descriptor = unsafe { &mut *self.descriptor_mut() };
            let empty = PoolSlot {
                shell: null_mut(),
                record: null_mut(),
            };
            if index >= descriptor.slots.len() {
                descriptor.slots.resize(index + 1, empty);
            }
            let slot = &mut descriptor.slots[index];
            let was_occupied = !slot.shell.is_null();
            let now_occupied = !shell.is_null();
            *slot = PoolSlot {
                shell: shell.cast(),
                record: record.cast(),
            };
            descriptor.first_unused = descriptor.first_unused.max(index + 1);
            match (was_occupied, now_occupied) {
                (false, true) => descriptor.items += 1,
                (true, false) => {
                    descriptor.items -= 1;
                    descriptor.first_free = descriptor.first_free.min(index);
                }
                _ => {}
            }
            while descriptor.first_free < descriptor.first_unused
                && !descriptor.slots[descriptor.first_free].shell.is_null()
            {
                descriptor.first_free += 1;
            }
        }

        /// Insert `(shell, record)` at `first_unused` and return that index.
        #[expect(
            unsafe_code,
            reason = "reads first_unused from the uniquely borrowed TestPool descriptor"
        )]
        pub(crate) fn push(&mut self, shell: *mut S, record: *mut R) -> usize {
            // SAFETY: `&mut self` grants unique access to the descriptor.
            let index = unsafe { (*self.descriptor_mut()).first_unused };
            self.insert(index, shell, record);
            index
        }

        /// Clear slot `index` if it holds a live shell, updating `items` and `first_free`.
        /// Matches `PoolCore::free_item` by leaving `first_unused` unchanged.
        #[expect(
            unsafe_code,
            reason = "clears a slot in the uniquely borrowed TestPool descriptor"
        )]
        pub(crate) fn remove(&mut self, index: usize) {
            // SAFETY: `&mut self` grants unique access to the descriptor.
            let descriptor = unsafe { &mut *self.descriptor_mut() };
            if index < descriptor.slots.len() && !descriptor.slots[index].shell.is_null() {
                descriptor.slots[index] = PoolSlot {
                    shell: null_mut(),
                    record: null_mut(),
                };
                descriptor.first_free = descriptor.first_free.min(index);
                descriptor.items -= 1;
            }
        }

        /// Remove all slots and reset `first_unused`, `first_free`, `items`, and `checked`.
        #[expect(
            unsafe_code,
            reason = "resets the uniquely borrowed TestPool descriptor"
        )]
        pub(crate) fn clear(&mut self) {
            // SAFETY: `&mut self` grants unique access to the descriptor.
            let descriptor = unsafe { &mut *self.descriptor_mut() };
            descriptor.slots = NativeVec::new();
            descriptor.first_unused = 0;
            descriptor.first_free = 0;
            descriptor.items = 0;
            descriptor.checked = 0;
        }

        /// Set the descriptor's `cleaning` flag.
        #[expect(
            unsafe_code,
            reason = "writes cleaning on the uniquely borrowed TestPool descriptor"
        )]
        pub(crate) fn set_cleaning(&mut self, cleaning: bool) {
            // SAFETY: `&mut self` grants unique access to the descriptor.
            unsafe {
                (*self.descriptor_mut()).cleaning = cleaning;
            }
        }

        /// Return the slot stored at `index`.
        ///
        /// # Panics
        /// Panics if `index >= self.slots_len()`.
        #[must_use]
        #[expect(
            unsafe_code,
            reason = "reads a slot from the immutably borrowed TestPool descriptor"
        )]
        pub(crate) fn slot(&self, index: usize) -> PoolSlot {
            // SAFETY: `self.inner` points to a live descriptor with no concurrent mutable
            // reference.
            unsafe { (*self.descriptor()).slots.as_slice()[index] }
        }

        /// Return the allocated length of the descriptor's `slots` vector.
        #[must_use]
        #[expect(
            unsafe_code,
            reason = "reads slots length from the immutably borrowed TestPool descriptor"
        )]
        pub(crate) fn slots_len(&self) -> usize {
            // SAFETY: `self.inner` points to a live descriptor with no concurrent mutable
            // reference.
            unsafe { (*self.descriptor()).slots.len() }
        }
    }

    /// Borrowed ascending iterator over live slots of a [`TestPool`].
    pub(crate) struct TestPoolIter<'a, I, R, S> {
        pool: &'a TestPool<I, R, S>,
        next: usize,
    }

    impl<I, R, S> std::fmt::Debug for TestPoolIter<'_, I, R, S> {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("TestPoolIter")
                .field("descriptor", &self.pool.descriptor())
                .field("next", &self.next)
                .finish()
        }
    }

    impl<I: PoolId, R, S> Iterator for TestPoolIter<'_, I, R, S> {
        type Item = (usize, *mut S, *mut R);

        #[expect(
            unsafe_code,
            reason = "scans live slots in the immutably borrowed TestPool descriptor"
        )]
        fn next(&mut self) -> Option<Self::Item> {
            if self.next == usize::MAX {
                return None;
            }
            // SAFETY: `self.pool` is borrowed immutably for `'a`, so its descriptor stays live and
            // cannot be mutated through `&mut TestPool` while this iterator exists.
            let Some(item) = (unsafe { self.pool.typed().next_item(self.next) }) else {
                self.next = usize::MAX;
                return None;
            };
            self.next = item.0 + 1;
            Some(item)
        }
    }

    impl<I: PoolId, R, S> std::iter::FusedIterator for TestPoolIter<'_, I, R, S> {}

    impl<I: PoolId, R, S> TestPool<I, R, S> {
        /// Construct a non-owning [`TypedPool`] pointing at this fixture's descriptor.
        ///
        /// # Safety
        /// The caller must not use the returned [`TypedPool`] after `self` is dropped.
        #[must_use]
        #[expect(
            unsafe_code,
            reason = "constructs a non-owning TypedPool view over TestPool's stable descriptor"
        )]
        pub(crate) unsafe fn typed(&self) -> TypedPool<I, R, S> {
            // SAFETY: Caller ensures the returned view is not used after `self` drops.
            unsafe { TypedPool::from_descriptor(self.descriptor()) }
        }

        /// `Pool::CanAllocate`: tests whether `count` items can be allocated and updates `checked`
        /// when `assertions` is enabled.
        #[must_use]
        #[expect(
            unsafe_code,
            reason = "delegates to TypedPool::can_allocate on TestPool's live UnsafeCell descriptor"
        )]
        pub(crate) fn can_allocate(&self, count: usize) -> bool {
            // SAFETY: `self.inner` points to a live `UnsafeCell<PoolDescriptor>`, and no other
            // reference to the descriptor exists during this synchronous call.
            unsafe { self.typed().can_allocate(count) }
        }

        /// `Pool::IsValidID`: tests whether `id` is within `first_unused` and has a non-null
        /// shell.
        #[must_use]
        #[expect(
            unsafe_code,
            reason = "delegates to TypedPool::is_valid_id on TestPool's live descriptor"
        )]
        pub(crate) fn is_valid_id(&self, id: I) -> bool {
            // SAFETY: `self` stays live and unaliased mutably during this synchronous call.
            unsafe { self.typed().is_valid_id(id) }
        }

        /// `Pool::GetNumItems`: returns the number of occupied shell slots.
        #[must_use]
        #[expect(
            unsafe_code,
            reason = "delegates to TypedPool::num_items on TestPool's live descriptor"
        )]
        pub(crate) fn num_items(&self) -> usize {
            // SAFETY: `self` stays live during this synchronous call.
            unsafe { self.typed().num_items() }
        }

        /// `Pool::GetPoolSize`: returns `first_unused`.
        #[must_use]
        #[expect(
            unsafe_code,
            reason = "delegates to TypedPool::pool_size on TestPool's live descriptor"
        )]
        pub(crate) fn pool_size(&self) -> usize {
            // SAFETY: `self` stays live during this synchronous call.
            unsafe { self.typed().pool_size() }
        }

        /// `Pool::CleaningPool`: returns whether `cleaning` is set.
        #[must_use]
        #[expect(
            unsafe_code,
            reason = "delegates to TypedPool::cleaning on TestPool's live descriptor"
        )]
        pub(crate) fn cleaning(&self) -> bool {
            // SAFETY: `self` stays live during this synchronous call.
            unsafe { self.typed().cleaning() }
        }

        /// Resolve the record pointer at `id`, returning null if out of range or empty.
        #[must_use]
        #[expect(
            unsafe_code,
            reason = "delegates to TypedPool::record on TestPool's live descriptor"
        )]
        pub(crate) fn record(&self, id: I) -> *mut R {
            // SAFETY: `self` stays live and unaliased mutably during this synchronous call.
            unsafe { self.typed().record(id) }
        }

        /// Resolve the shell pointer at `id`, returning null if out of range or empty.
        #[must_use]
        #[expect(
            unsafe_code,
            reason = "delegates to TypedPool::shell on TestPool's live descriptor"
        )]
        pub(crate) fn shell(&self, id: I) -> *mut S {
            // SAFETY: `self` stays live and unaliased mutably during this synchronous call.
            unsafe { self.typed().shell(id) }
        }

        /// Borrowed ascending iterator over all live shell slots starting at index `0`.
        #[must_use]
        pub(crate) fn iter(&self) -> TestPoolIter<'_, I, R, S> {
            TestPoolIter {
                pool: self,
                next: 0,
            }
        }

        /// Borrowed ascending iterator over all live shell slots starting at `from`.
        #[must_use]
        pub(crate) fn iter_from(&self, from: usize) -> TestPoolIter<'_, I, R, S> {
            TestPoolIter {
                pool: self,
                next: from,
            }
        }

        /// Resolve an ordinary 1-based wire saveload reference to `(shell, record)`.
        ///
        /// # Errors
        /// Returns `Err(raw_ref - 1)` when the decoded slot index is out of range or vacant.
        #[expect(
            unsafe_code,
            reason = "delegates to TypedPool::resolve_saveload_ref on TestPool's live descriptor"
        )]
        pub(crate) fn resolve_saveload_ref(
            &self,
            raw_ref: usize,
        ) -> Result<Option<(*mut S, *mut R)>, usize> {
            // SAFETY: `self` stays live and unaliased mutably during this synchronous call.
            unsafe { self.typed().resolve_saveload_ref(raw_ref) }
        }

        /// Resolve an ordinary 1-based wire saveload reference to its record pointer.
        ///
        /// # Errors
        /// Returns `Err(raw_ref - 1)` when the decoded slot index is out of range or vacant.
        #[expect(
            unsafe_code,
            reason = "delegates to TypedPool::resolve_saveload_record on TestPool's live descriptor"
        )]
        pub(crate) fn resolve_saveload_record(&self, raw_ref: usize) -> Result<*mut R, usize> {
            // SAFETY: `self` stays live and unaliased mutably during this synchronous call.
            unsafe { self.typed().resolve_saveload_record(raw_ref) }
        }

        /// Resolve an ordinary 1-based wire saveload reference to its shell pointer.
        ///
        /// # Errors
        /// Returns `Err(raw_ref - 1)` when the decoded slot index is out of range or vacant.
        #[expect(
            unsafe_code,
            reason = "delegates to TypedPool::resolve_saveload_shell on TestPool's live descriptor"
        )]
        pub(crate) fn resolve_saveload_shell(&self, raw_ref: usize) -> Result<*mut S, usize> {
            // SAFETY: `self` stays live and unaliased mutably during this synchronous call.
            unsafe { self.typed().resolve_saveload_shell(raw_ref) }
        }
    }
}

#[cfg(test)]
mod tests;

/// Native pool facade construction; parameters and operation table are copied.
#[expect(
    unsafe_code,
    reason = "C ABI export reading PoolConfig and NativeOps pointers"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_pool_new(
    config: *const PoolConfig,
    ops: *const NativeOps,
) -> *mut PoolCore {
    // SAFETY: Native caller passes valid `PoolConfig` and `NativeOps` pointers per module contract.
    unsafe { Box::into_raw(PoolCore::new(*config, *ops)) }
}
/// Release buffers after the native facade's final use; shells are cleaned explicitly.
#[expect(
    unsafe_code,
    reason = "C ABI export reclaiming a PoolCore heap allocation"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_pool_drop(pool: *mut PoolCore) {
    // SAFETY: `pool` was returned by `openttd_rust_pool_new` and is reclaimed once after final use.
    unsafe {
        drop(Box::from_raw(pool));
    }
}
/// Stable canonical metadata, invalidated only when the owner is dropped.
#[expect(
    unsafe_code,
    reason = "C ABI export returning the live PoolCore descriptor pointer"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_pool_descriptor(pool: *mut PoolCore) -> *mut PoolDescriptor {
    // SAFETY: Caller passes a live `PoolCore` owner per the module safety contract.
    unsafe { PoolCore::descriptor(pool) }
}
/// Source `CanAllocate` with native assertion-credit behavior.
#[expect(unsafe_code, reason = "C ABI export invoking PoolCore::can_allocate")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_pool_can_allocate(pool: *mut PoolCore, count: usize) -> u8 {
    // SAFETY: Caller passes a live, serialized `PoolCore` owner per the module safety contract.
    u8::from(unsafe { PoolCore::can_allocate(pool, count) })
}
/// Null means `Exhausted`; the native caller formats `FatalError` after return.
#[expect(unsafe_code, reason = "C ABI export invoking PoolCore::allocate")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_pool_allocate(
    pool: *mut PoolCore,
    size: usize,
) -> *mut c_void {
    // SAFETY: Caller passes a live, serialized `PoolCore` owner per the module safety contract.
    unsafe { PoolCore::allocate(pool, size).unwrap_or(null_mut()) }
}
/// Null means `OutOfRange` or `AlreadyUsed`; index distinguishes the native error text.
#[expect(unsafe_code, reason = "C ABI export invoking PoolCore::allocate_at")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_pool_allocate_at(
    pool: *mut PoolCore,
    size: usize,
    index: usize,
) -> *mut c_void {
    // SAFETY: Caller passes a live, serialized `PoolCore` owner per the module safety contract.
    unsafe { PoolCore::allocate_at(pool, size, index).unwrap_or(null_mut()) }
}
/// Publish at record-owner initialization, after native shell publication.
#[expect(unsafe_code, reason = "C ABI export invoking PoolCore::bind_record")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_pool_bind_record(
    pool: *mut PoolCore,
    index: usize,
    record: *mut c_void,
) {
    // SAFETY: Caller passes a live `PoolCore` and in-bounds occupied `index` per module contract.
    unsafe {
        PoolCore::bind_record(pool, index, record);
    }
}
/// Retire before dropping the owning record allocation.
#[expect(unsafe_code, reason = "C ABI export invoking PoolCore::retire_record")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_pool_retire_record(pool: *mut PoolCore, index: usize) {
    // SAFETY: Caller passes a live `PoolCore` and in-bounds occupied `index` per module contract.
    unsafe {
        PoolCore::retire_record(pool, index);
    }
}
/// Native sized delete preserves free-before-PostDestructor ordering.
#[expect(unsafe_code, reason = "C ABI export invoking PoolCore::free_item")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_pool_free(pool: *mut PoolCore, size: usize, index: usize) {
    // SAFETY: Caller passes a live `PoolCore`, matching allocation `size`, and occupied `index`.
    unsafe {
        PoolCore::free_item(pool, size, index);
    }
}
/// Native `PoolBase` keeps registration/cleanup-mask order.
#[expect(unsafe_code, reason = "C ABI export invoking PoolCore::clean")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_pool_clean(pool: *mut PoolCore) {
    // SAFETY: Caller passes a live, serialized `PoolCore` owner per the module safety contract.
    unsafe {
        PoolCore::clean(pool);
    }
}
