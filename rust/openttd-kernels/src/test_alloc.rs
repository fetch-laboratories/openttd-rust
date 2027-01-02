/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The unit tests' global allocator: the system's, which also counts how often the calling
//! thread frees one watched address. It shows a deallocation that leaves no other trace.
#![deny(unsafe_code)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::ptr;

#[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
thread_local! {
    static WATCHED: Cell<*const u8> = const { Cell::new(ptr::null()) };
    static FREES: Cell<usize> = const { Cell::new(0) };
    static ALLOCS: Cell<usize> = const { Cell::new(0) };
}

struct Watching;

#[global_allocator]
static ALLOCATOR: Watching = Watching;

#[expect(
    unsafe_code,
    reason = "implements the unsafe allocator trait over the system's"
)]
// SAFETY: Every operation is the system allocator's, with the caller's arguments; the cells
// have constant initialisers and no destructor, so reading them does not allocate.
unsafe impl GlobalAlloc for Watching {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCS.set(ALLOCS.get() + 1);
        // SAFETY: The caller's contract.
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        ALLOCS.set(ALLOCS.get() + 1);
        // SAFETY: The caller's contract.
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        ALLOCS.set(ALLOCS.get() + 1);
        // SAFETY: The caller's contract.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if ptr::eq(WATCHED.get(), ptr) {
            FREES.set(FREES.get() + 1);
        }
        // SAFETY: The caller's contract.
        unsafe { System.dealloc(ptr, layout) }
    }
}

/// How often this thread frees the block at `block` during `body`, which allocates nothing.
pub(crate) fn frees_during<T>(block: *const T, body: impl FnOnce()) -> usize {
    assert!(!block.is_null());
    FREES.set(0);
    WATCHED.set(block.cast());
    body();
    WATCHED.set(ptr::null());
    FREES.get()
}

/// How many global allocations (`alloc`, `alloc_zeroed`, `realloc`) this thread performs
/// during `body`, paired with `body`'s return value.
pub(crate) fn allocations_during<R>(body: impl FnOnce() -> R) -> (usize, R) {
    ALLOCS.set(0);
    let result = body();
    (ALLOCS.get(), result)
}
