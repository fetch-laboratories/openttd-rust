/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Literal observations from the pinned original `core/pool_func.hpp`.
use super::*;
use std::alloc::{Layout, alloc, dealloc};
use std::ptr;

#[repr(C)]
struct Shell {
    index: usize,
    serial: usize,
    record: usize,
}
const SIZE: usize = size_of::<Shell>();
#[derive(Default)]
struct Context {
    pool: *mut PoolCore,
    events: Vec<(char, usize, usize)>,
    serial: usize,
    replace: bool,
    grow_on_destroy: bool,
}
#[allow(clippy::cast_ptr_alignment)] // Layout explicitly requests Shell alignment.
#[expect(
    unsafe_code,
    reason = "pool test allocator callback manipulating raw shell storage"
)]
unsafe extern "C" fn allocate(context: *mut c_void, size: usize) -> *mut c_void {
    // SAFETY: `context` points to the live raw-owned `Fixture` context serialized by the test;
    // `Layout` matches `Shell` alignment and `deallocate`.
    unsafe {
        let c = context.cast::<Context>();
        let shell =
            alloc(Layout::from_size_align(size, align_of::<Shell>()).unwrap()).cast::<Shell>();
        assert!(!shell.is_null());
        (*c).serial += 1;
        ptr::addr_of_mut!((*shell).serial).write((*c).serial);
        (*c).events.push(('A', (*c).serial, size));
        shell.cast()
    }
}
#[expect(
    unsafe_code,
    reason = "pool test deallocator callback freeing raw shell storage"
)]
unsafe extern "C" fn deallocate(context: *mut c_void, shell: *mut c_void, size: usize) {
    // SAFETY: `context` and `(*c).pool` are live raw-owned `Fixture` allocations, and `shell`
    // was allocated by `allocate` with matching `size` and `Shell` alignment.
    unsafe {
        let c = context.cast::<Context>();
        let view = PoolCore::descriptor((*c).pool);
        (*c).events.push((
            'X',
            (*shell.cast::<Shell>()).serial,
            usize::from((*view).cleaning),
        ));
        dealloc(
            shell.cast(),
            Layout::from_size_align(size, align_of::<Shell>()).unwrap(),
        );
    }
}
#[expect(
    unsafe_code,
    reason = "pool test set_index callback verifying slot and bitmap state"
)]
unsafe extern "C" fn set_index(context: *mut c_void, shell: *mut c_void, index: usize) {
    // SAFETY: `context` and `(*c).pool` are live raw-owned `Fixture` allocations, `index` is
    // below `slots.len()`, and `shell` is freshly allocated `Shell` storage.
    unsafe {
        let c = context.cast::<Context>();
        let view = PoolCore::descriptor((*c).pool);
        let slot = (*view).slots.as_mut_ptr().add(index);
        assert_eq!((*slot).shell, shell);
        assert!((*slot).record.is_null());
        assert_eq!(
            (*view).used_bitmap.as_slice()[index / BITMAP_SIZE] >> (index % BITMAP_SIZE) & 1,
            1
        );
        ptr::addr_of_mut!((*shell.cast::<Shell>()).index).write(index);
        (*c).events.push(('I', index, (*view).items));
    }
}
#[expect(
    unsafe_code,
    reason = "pool test destroy callback exercising PoolCore::free_item"
)]
unsafe extern "C" fn destroy(context: *mut c_void, shell: *mut c_void) {
    // SAFETY: `context` and `(*c).pool` are live raw-owned `Fixture` allocations, `shell` is an
    // occupied `Shell` whose `index` was initialized by `set_index`, and any non-null bound
    // `record` points to an initialized `usize`.
    unsafe {
        let c = context.cast::<Context>();
        let pool = (*c).pool;
        let view = PoolCore::descriptor(pool);
        let index = (*shell.cast::<Shell>()).index;
        assert_eq!((*(*view).slots.as_mut_ptr().add(index)).shell, shell);
        (*c).events
            .push(('D', index, usize::from((*view).cleaning)));
        let record = (*(*view).slots.as_mut_ptr().add(index))
            .record
            .cast::<usize>();
        if !record.is_null() {
            (*c).events.push(('R', index, *record));
        }
        if (*c).grow_on_destroy {
            (*c).grow_on_destroy = false;
            PoolCore::allocate_at(pool, SIZE, 8).unwrap();
        }
        PoolCore::retire_record(pool, index);
        PoolCore::free_item(pool, SIZE, index);
        if (*view).cleaning {
            (*c).events.push((
                'F',
                index,
                (*view).used_bitmap.as_slice()[index / BITMAP_SIZE] >> (index % BITMAP_SIZE) & 1,
            ));
        }
    }
}
#[expect(
    unsafe_code,
    reason = "pool test post_destructor callback exercising reentrant allocation"
)]
unsafe extern "C" fn post(context: *mut c_void, index: usize) {
    // SAFETY: `context` and `(*c).pool` are live raw-owned `Fixture` allocations and `index` is
    // below `slots.len()`.
    unsafe {
        let c = context.cast::<Context>();
        let pool = (*c).pool;
        let view = PoolCore::descriptor(pool);
        let slot = (*view).slots.as_mut_ptr().add(index);
        assert!((*slot).shell.is_null());
        assert!((*slot).record.is_null());
        (*c).events.push(('P', index, (*view).items));
        if (*c).replace {
            (*c).replace = false;
            PoolCore::allocate_at(pool, SIZE, index).unwrap();
        }
    }
}
struct Fixture {
    context: std::ptr::NonNull<Context>,
    pool: std::ptr::NonNull<PoolCore>,
}
impl Fixture {
    #[expect(
        unsafe_code,
        reason = "links raw-owned Context and PoolCore allocations before returning Fixture"
    )]
    fn new(max_size: usize, cache: bool, assertions: bool) -> Self {
        let context = Box::into_non_null(Box::<Context>::default());
        let ops = NativeOps {
            context: context.as_ptr().cast(),
            allocate,
            deallocate,
            set_index,
            destroy,
            post_destructor: post,
        };
        let pool = Box::into_non_null(PoolCore::new(
            PoolConfig {
                max_size,
                growth_step: 4,
                cache,
                item_size: SIZE,
                assertions,
            },
            ops,
        ));
        // SAFETY: Both `context` and `pool` are freshly raw-owned via `Box::into_non_null`, so
        // moving `Self` never invalidates the pointers published into `ops` or `Context`.
        unsafe {
            (*context.as_ptr()).pool = pool.as_ptr();
        }
        Self { context, pool }
    }
    fn raw(&self) -> *mut PoolCore {
        self.pool.as_ptr()
    }
    fn context_ptr(&self) -> *mut Context {
        self.context.as_ptr()
    }
}
impl Drop for Fixture {
    #[expect(
        unsafe_code,
        reason = "cleans PoolCore and reclaims raw-owned PoolCore and Context allocations"
    )]
    fn drop(&mut self) {
        // SAFETY: `pool` and `context` were allocated with `Box::into_non_null` in `Fixture::new`;
        // `PoolCore::clean` runs while both allocations are live, then `pool` and `context` are
        // reclaimed once in reverse dependency order.
        unsafe {
            PoolCore::clean(self.pool.as_ptr());
            drop(Box::from_raw(self.pool.as_ptr()));
            drop(Box::from_raw(self.context.as_ptr()));
        }
    }
}
#[derive(Clone, Copy)]
struct Id(usize);
impl PoolId for Id {
    fn index(self) -> usize {
        self.0
    }
}

#[test]
#[expect(
    unsafe_code,
    reason = "exercises unsafe PoolCore and TypedPool APIs in unit tests"
)]
fn indexed_growth_holes_and_live_typed_lookup() {
    // SAFETY: `f` owns its raw `PoolCore` and `Context` exclusively on this test thread.
    unsafe {
        let f = Fixture::new(10, false, true);
        let p = f.raw();
        let v = PoolCore::descriptor(p);
        let typed = TypedPool::<Id, usize, Shell>::from_descriptor(v);
        assert!(PoolCore::can_allocate(p, 3));
        let six = PoolCore::allocate_at(p, SIZE, 6).unwrap();
        assert_eq!(
            (
                (*v).slots.len(),
                (*v).first_unused,
                (*v).first_free,
                (*v).checked
            ),
            (8, 7, 0, 3)
        );
        assert!(typed.record(Id(6)).is_null());
        let record = &raw mut (*six.cast::<Shell>()).record;
        record.write(42);
        PoolCore::bind_record(p, 6, record.cast());
        assert_eq!(typed.record(Id(6)), record);
        assert_eq!(typed.shell(Id(6)), six.cast());
        for index in [0, 1] {
            let shell = PoolCore::allocate(p, SIZE).unwrap();
            assert_eq!((*shell.cast::<Shell>()).index, index);
        }
        assert_eq!(((*v).first_free, (*v).checked), (2, 1));
        assert_eq!(
            PoolCore::allocate_at(p, SIZE, 6),
            Err(AllocationError::AlreadyUsed)
        );
        assert_eq!(
            PoolCore::allocate_at(p, SIZE, 10),
            Err(AllocationError::OutOfRange)
        );
        assert_eq!(((*v).slots.len(), (*v).first_free, (*v).checked), (8, 2, 1));
        destroy(f.context_ptr().cast(), typed.shell(Id(1)).cast());
        assert_eq!(((*v).first_unused, (*v).first_free), (7, 1));
        let cursor = typed.next_index(1, 10);
        assert_eq!(cursor, 6);
        PoolCore::allocate(p, SIZE).unwrap();
        assert_eq!(typed.next_index(1, 10), 1);
        assert_eq!(typed.next_index(cursor + 1, 10), 10);
        let stable_record = typed.record(Id(6));
        PoolCore::allocate_at(p, SIZE, 9).unwrap();
        assert_eq!(((*v).slots.len(), (*v).first_unused), (10, 10));
        assert_eq!(typed.record(Id(6)), stable_record);
        assert_eq!(typed.next_index(7, 10), 9);
        assert_eq!(typed.next_index(10, 10), 10);
        assert!(typed.record(Id(10)).is_null());
    }
}

#[test]
#[expect(
    unsafe_code,
    reason = "exercises unsafe PoolCore capacity and credit paths in unit tests"
)]
fn maximum_tail_growth_capacity_and_credit() {
    // SAFETY: Each `Fixture` owns its raw `PoolCore` and `Context` exclusively on this test thread.
    unsafe {
        for maximum in [10, BITMAP_SIZE + 3] {
            let f = Fixture::new(maximum, false, true);
            let p = f.raw();
            let v = PoolCore::descriptor(p);
            assert!(PoolCore::can_allocate(p, 2));
            assert!(PoolCore::can_allocate(p, maximum + 1)); // Native unsigned subtraction wraps.
            for expected in 0..maximum {
                let shell = PoolCore::allocate(p, SIZE).unwrap();
                assert_eq!((*shell.cast::<Shell>()).index, expected);
                let len = (*v).slots.len();
                assert_eq!(len, ((expected + 4) & !3).min(maximum));
                if !len.is_multiple_of(BITMAP_SIZE) {
                    assert_eq!(
                        (*v).used_bitmap.as_slice().last().unwrap() >> (len % BITMAP_SIZE),
                        usize::MAX >> (len % BITMAP_SIZE)
                    );
                }
            }
            assert_eq!((*v).checked, 1);
            assert_eq!(PoolCore::allocate(p, SIZE), Err(AllocationError::Exhausted));
            assert_eq!((*v).checked, 0);
            assert!(!PoolCore::can_allocate(p, 1));
            assert!(PoolCore::can_allocate(p, 0));
            assert_eq!((*v).checked, 0);
        }
        let f = Fixture::new(10, false, false);
        let p = f.raw();
        let v = PoolCore::descriptor(p);
        (*v).checked = 19;
        assert!(PoolCore::can_allocate(p, 4));
        PoolCore::allocate(p, SIZE).unwrap();
        assert_eq!((*v).checked, 19); // Rust debug mode does not select WITH_ASSERT.
        // FindFirstFree inspects the entire first word, without masking below first_free.
        PoolCore::allocate_at(p, SIZE, 6).unwrap();
        (*v).first_free = 5;
        let shell = PoolCore::allocate(p, SIZE).unwrap();
        assert_eq!((*shell.cast::<Shell>()).index, 1);
    }
}

#[test]
#[expect(
    unsafe_code,
    reason = "exercises unsafe PoolCore destroy and post callbacks in unit tests"
)]
fn destructor_publication_post_reentrant_reuse() {
    // SAFETY: `f` owns its raw `PoolCore` and `Context` exclusively on this test thread, and
    // `record` is initialized before publication.
    unsafe {
        let f = Fixture::new(10, false, false);
        let p = f.raw();
        let v = PoolCore::descriptor(p);
        let shell = PoolCore::allocate_at(p, SIZE, 0).unwrap();
        let record = &raw mut (*shell.cast::<Shell>()).record;
        record.write(7);
        PoolCore::bind_record(p, 0, record.cast());
        (*f.context_ptr()).replace = true;
        destroy(f.context_ptr().cast(), shell);
        assert_eq!(
            (*f.context_ptr()).events,
            [
                ('A', 1, SIZE),
                ('I', 0, 1),
                ('D', 0, 0),
                ('R', 0, 7),
                ('X', 1, 0),
                ('P', 0, 0),
                ('A', 2, SIZE),
                ('I', 0, 1)
            ]
        );
        assert!(!(*(*v).slots.as_mut_ptr()).shell.is_null());
        assert!((*(*v).slots.as_mut_ptr()).record.is_null());
        assert_eq!(((*v).items, (*v).first_unused), (1, 1));
    }
}

#[test]
#[expect(
    unsafe_code,
    reason = "exercises unsafe PoolCore clean and cache LIFO paths in unit tests"
)]
fn cleanup_live_extent_bitmap_suppression_and_cache_lifo() {
    // SAFETY: `f` owns its raw `PoolCore` and `Context` exclusively on this test thread.
    unsafe {
        let f = Fixture::new(10, true, true);
        let p = f.raw();
        let v = PoolCore::descriptor(p);
        let first = PoolCore::allocate_at(p, SIZE, 0).unwrap();
        let second = PoolCore::allocate_at(p, SIZE, 2).unwrap();
        destroy(f.context_ptr().cast(), first);
        destroy(f.context_ptr().cast(), second);
        assert!(PoolCore::can_allocate(p, 5));
        assert_eq!(PoolCore::allocate(p, SIZE).unwrap(), second);
        assert_eq!(PoolCore::allocate(p, SIZE).unwrap(), first);
        assert_eq!((*v).checked, 3);
        (*f.context_ptr()).grow_on_destroy = true;
        (*f.context_ptr()).events.clear();
        PoolCore::clean(p);
        assert_eq!(
            (*f.context_ptr()).events,
            [
                ('D', 0, 1),
                ('A', 3, SIZE),
                ('I', 8, 3),
                ('F', 0, 1),
                ('D', 1, 1),
                ('F', 1, 1),
                ('D', 8, 1),
                ('F', 8, 1),
                ('X', 3, 0),
                ('X', 1, 0),
                ('X', 2, 0)
            ]
        );
        assert_eq!(
            (
                (*v).slots.len(),
                (*v).used_bitmap.len(),
                (*v).first_free,
                (*v).first_unused,
                (*v).items,
                (*v).checked
            ),
            (0, 0, 0, 0, 0, 3)
        );
        assert!(!(*v).cleaning);
        assert!((*v).alloc_cache.is_null());
        assert_eq!(PoolCore::descriptor(p), v);
    }
}

#[test]
#[expect(
    unsafe_code,
    reason = "exercises serialized cross-thread PoolCore access in unit tests"
)]
fn two_threads_share_serialized_owner() {
    use crate::game_state::GameState;
    use std::sync::Mutex;
    static OWNER: GameState<*mut PoolCore> = GameState::new(null_mut());
    static LOCK: Mutex<()> = Mutex::new(());
    let f = Fixture::new(10, false, false);
    // SAFETY: No worker thread has been spawned yet; `f` outlives both joined threads.
    unsafe {
        *OWNER.get() = f.raw();
    }
    std::thread::spawn(|| {
        let _lock = LOCK.lock().unwrap();
        // SAFETY: `LOCK` serializes access to the live raw-owned `Fixture` pool.
        unsafe {
            PoolCore::allocate_at(*OWNER.get(), SIZE, 6).unwrap();
        }
    })
    .join()
    .unwrap();
    std::thread::spawn(|| {
        let _lock = LOCK.lock().unwrap();
        // SAFETY: `LOCK` serializes access to the live raw-owned `Fixture` pool.
        unsafe {
            let p = *OWNER.get();
            let v = PoolCore::descriptor(p);
            assert_eq!(((*v).items, (*v).first_unused), (1, 7));
            PoolCore::allocate(p, SIZE).unwrap();
            assert_eq!(((*v).items, (*v).first_free), (2, 1));
            PoolCore::clean(p);
        }
    })
    .join()
    .unwrap();
    // SAFETY: Both worker threads have joined; `f` owns the pool exclusively.
    unsafe {
        assert_eq!((*PoolCore::descriptor(f.raw())).items, 0);
        *OWNER.get() = null_mut();
    }
}

#[test]
#[expect(
    unsafe_code,
    reason = "exercises unsafe TypedPool::can_allocate and PoolCore::allocate"
)]
fn typed_pool_can_allocate_matches_assertions_and_feeds_allocate() {
    // SAFETY: Each fixture owns its live descriptor exclusively for this test.
    unsafe {
        let f = Fixture::new(4, false, true);
        let p = f.raw();
        let v = PoolCore::descriptor(p);
        let typed = TypedPool::<Id, usize, Shell>::from_descriptor(v);

        assert!(typed.can_allocate(3));
        assert_eq!((*v).checked, 3);
        if let Err(err) = PoolCore::allocate(p, SIZE) {
            panic!("allocate must consume credit from TypedPool::can_allocate: {err:?}");
        }
        assert_eq!((*v).checked, 2);

        // Unsigned wraparound when count > max_size matches `Pool::CanAllocate`.
        assert!(typed.can_allocate(5));
        assert_eq!((*v).checked, 5);
        for _ in 0..3 {
            if let Err(err) = PoolCore::allocate(p, SIZE) {
                panic!("allocate must succeed within max_size: {err:?}");
            }
        }
        assert_eq!((*v).items, 4);
        assert_eq!((*v).checked, 2);

        assert!(!typed.can_allocate(1));
        assert_eq!((*v).checked, 0);
        assert!(typed.can_allocate(0));
        assert_eq!((*v).checked, 0);

        let f = Fixture::new(4, false, false);
        let p = f.raw();
        let v = PoolCore::descriptor(p);
        let typed = TypedPool::<Id, usize, Shell>::from_descriptor(v);
        (*v).checked = 77;
        assert!(typed.can_allocate(2));
        assert_eq!((*v).checked, 77);
        for _ in 0..4 {
            if let Err(err) = PoolCore::allocate(p, SIZE) {
                panic!("allocate must succeed with assertions disabled: {err:?}");
            }
        }
        assert!(!typed.can_allocate(1));
        assert_eq!((*v).checked, 77);
    }
}

#[test]
#[expect(
    unsafe_code,
    reason = "exercises unsafe TypedPool validity, count, and saveload APIs"
)]
fn typed_pool_validity_counts_cleaning_and_saveload_refs() {
    // SAFETY: The fixture owns its descriptor exclusively and stays live through every call.
    unsafe {
        let f = Fixture::new(8, false, true);
        let p = f.raw();
        let v = PoolCore::descriptor(p);
        let typed = TypedPool::<Id, usize, Shell>::from_descriptor(v);

        assert_eq!(typed.num_items(), 0);
        assert!(!typed.cleaning());
        assert!(!typed.is_valid_id(Id(0)));
        assert_eq!(typed.resolve_saveload_ref(0), Ok(None));
        assert_eq!(typed.resolve_saveload_record(0), Ok(null_mut()));
        assert_eq!(typed.resolve_saveload_shell(0), Ok(null_mut()));
        assert_eq!(typed.resolve_saveload_ref(1), Err(0));

        let Ok(shell2_void) = PoolCore::allocate_at(p, SIZE, 2) else {
            panic!("allocate_at(2) must succeed");
        };
        let shell2 = shell2_void.cast::<Shell>();
        assert!(typed.is_valid_id(Id(2)));
        assert!(!typed.is_valid_id(Id(0)));
        assert!(!typed.is_valid_id(Id(3)));
        assert_eq!(typed.num_items(), 1);
        assert_eq!(
            typed.resolve_saveload_ref(3),
            Ok(Some((shell2, null_mut())))
        );
        assert_eq!(typed.resolve_saveload_record(3), Ok(null_mut()));
        assert_eq!(typed.resolve_saveload_shell(3), Ok(shell2));

        let rec2 = &raw mut (*shell2).record;
        rec2.write(99);
        PoolCore::bind_record(p, 2, rec2.cast());
        assert_eq!(typed.resolve_saveload_ref(3), Ok(Some((shell2, rec2))));
        assert_eq!(typed.resolve_saveload_record(3), Ok(rec2));

        // Shell remains valid after retiring its record.
        PoolCore::retire_record(p, 2);
        assert!(typed.is_valid_id(Id(2)));
        assert_eq!(typed.resolve_saveload_record(3), Ok(null_mut()));
        assert_eq!(typed.resolve_saveload_shell(3), Ok(shell2));

        // Hole below first_unused fails saveload lookup and validity checks.
        destroy(f.context_ptr().cast(), shell2_void);
        assert!(!typed.is_valid_id(Id(2)));
        assert_eq!(typed.num_items(), 0);
        assert_eq!(typed.resolve_saveload_ref(3), Err(2));
        assert_eq!(typed.resolve_saveload_record(3), Err(2));
        assert_eq!(typed.resolve_saveload_shell(3), Err(2));
        assert_eq!(typed.resolve_saveload_ref(4), Err(3));

        (*v).cleaning = true;
        assert!(typed.cleaning());
        (*v).cleaning = false;
        assert!(!typed.cleaning());
    }
}

#[test]
#[expect(
    unsafe_code,
    reason = "exercises unsafe TypedPool::iter and iter_from with live mutations"
)]
fn typed_pool_iter_and_iter_from_observe_mid_iteration_mutations() {
    // SAFETY: Mutations happen strictly between `next()` calls on the single test thread, and
    // every bound `Shell::record` is initialized before publication so `destroy` reads valid data.
    unsafe {
        let f = Fixture::new(8, false, false);
        let p = f.raw();
        let v = PoolCore::descriptor(p);
        let typed = TypedPool::<Id, usize, Shell>::from_descriptor(v);

        let Ok(s0) = PoolCore::allocate_at(p, SIZE, 0) else {
            panic!("allocate_at(0) must succeed");
        };
        let Ok(s2) = PoolCore::allocate_at(p, SIZE, 2) else {
            panic!("allocate_at(2) must succeed");
        };
        let Ok(s4) = PoolCore::allocate_at(p, SIZE, 4) else {
            panic!("allocate_at(4) must succeed");
        };
        let r0 = &raw mut (*s0.cast::<Shell>()).record;
        let r2 = &raw mut (*s2.cast::<Shell>()).record;
        let r4 = &raw mut (*s4.cast::<Shell>()).record;
        r0.write(0);
        r2.write(2);
        r4.write(4);
        PoolCore::bind_record(p, 0, r0.cast());
        PoolCore::bind_record(p, 2, r2.cast());
        PoolCore::bind_record(p, 4, r4.cast());

        let mut it = typed.iter();
        assert_ne!(format!("{it:?}"), "");
        assert_eq!(it.next(), Some((0, s0.cast(), r0)));

        // Delete slot 2, insert slot 1 ahead of the cursor, and extend first_unused with slot 5.
        destroy(f.context_ptr().cast(), s2);
        let Ok(s1) = PoolCore::allocate_at(p, SIZE, 1) else {
            panic!("allocate_at(1) must succeed");
        };
        let Ok(s5) = PoolCore::allocate_at(p, SIZE, 5) else {
            panic!("allocate_at(5) must succeed");
        };
        let r1 = &raw mut (*s1.cast::<Shell>()).record;
        let r5 = &raw mut (*s5.cast::<Shell>()).record;
        r1.write(1);
        r5.write(5);
        PoolCore::bind_record(p, 1, r1.cast());
        PoolCore::bind_record(p, 5, r5.cast());

        assert_eq!(it.next(), Some((1, s1.cast(), r1)));
        assert_eq!(it.next(), Some((4, s4.cast(), r4)));
        assert_eq!(it.next(), Some((5, s5.cast(), r5)));
        assert_eq!(it.next(), None);

        // Exhaustion is terminal (`PoolIterator::ValidateIndex` stores `MAX_SIZE`), so growing
        // the pool after reaching the end never resumes the exhausted iterator.
        let Ok(s6) = PoolCore::allocate_at(p, SIZE, 6) else {
            panic!("allocate_at(6) must succeed");
        };
        let r6 = &raw mut (*s6.cast::<Shell>()).record;
        r6.write(6);
        PoolCore::bind_record(p, 6, r6.cast());
        assert_eq!(it.next(), None);

        let tail: Vec<_> = typed.iter_from(4).collect();
        assert_eq!(
            tail,
            vec![(4, s4.cast(), r4), (5, s5.cast(), r5), (6, s6.cast(), r6)]
        );
        assert_eq!(typed.iter_from(7).next(), None);
    }
}

#[test]
#[expect(
    unsafe_code,
    reason = "reads TestPool descriptor fields directly to verify move stability"
)]
fn test_pool_move_stability_and_queries() {
    use crate::test_kit::TestPool;

    let mut s0 = Shell {
        index: 0,
        serial: 1,
        record: 10,
    };
    let mut s1 = Shell {
        index: 1,
        serial: 2,
        record: 20,
    };
    let mut s2 = Shell {
        index: 2,
        serial: 3,
        record: 30,
    };
    let mut s3 = Shell {
        index: 3,
        serial: 4,
        record: 40,
    };
    let (p0, p1, p2, p3) = (&raw mut s0, &raw mut s1, &raw mut s2, &raw mut s3);
    let (r0, r1, r2, r3) = (
        &raw mut s0.record,
        &raw mut s1.record,
        &raw mut s2.record,
        &raw mut s3.record,
    );

    let pool = TestPool::<Id, usize, Shell>::new(4);
    let desc = pool.descriptor();
    let slot_ptr = pool.descriptor_slot();
    let boxed = Box::new(pool);
    let mut pool = *boxed;
    assert_eq!(pool.descriptor(), desc);
    assert_eq!(pool.descriptor_slot(), slot_ptr);
    // SAFETY: `pool` is alive and owns the stable allocation holding `slot_ptr`.
    unsafe {
        assert_eq!(*slot_ptr, desc);
    }

    assert_eq!(pool.slots_len(), 0);
    assert_eq!(pool.pool_size(), 0);
    assert_eq!(pool.num_items(), 0);
    assert!(!pool.cleaning());
    assert!(pool.can_allocate(4));
    assert!(pool.can_allocate(5)); // `max_size.wrapping_sub(count)` wraps when `count > max_size`.

    pool.insert(2, p2, r2);
    assert_eq!(pool.slots_len(), 3);
    assert_eq!(pool.pool_size(), 3);
    assert_eq!(pool.num_items(), 1);
    // SAFETY: `pool` owns its descriptor exclusively for this read.
    unsafe {
        assert_eq!((*pool.descriptor()).first_free, 0);
    }
    assert!(!pool.is_valid_id(Id(0)));
    assert!(pool.is_valid_id(Id(2)));
    assert_eq!(pool.slot(2).shell, p2.cast());
    assert_eq!(pool.slot(2).record, r2.cast());
    assert_eq!(pool.shell(Id(2)), p2);
    assert_eq!(pool.record(Id(2)), r2);

    // Replacing an occupied slot leaves `num_items` unchanged; pushing appends at `first_unused`.
    pool.insert(2, p2, r2);
    assert_eq!(pool.num_items(), 1);
    assert_eq!(pool.push(p3, r3), 3);
    pool.insert(0, p0, r0);
    pool.insert(1, p1, r1);
    assert_eq!(pool.num_items(), 4);
    assert_eq!(pool.pool_size(), 4);
    // SAFETY: `pool` owns its descriptor exclusively for this read.
    unsafe {
        assert_eq!((*pool.descriptor()).first_free, 4);
    }
    assert!(!pool.can_allocate(1));
    assert!(pool.can_allocate(5)); // 4usize.wrapping_sub(5) wraps.
}

#[test]
#[expect(
    unsafe_code,
    reason = "reads TestPool descriptor fields directly to verify mutation and drop"
)]
fn test_pool_mutations_saveload_and_drop() {
    use crate::test_kit::TestPool;

    let mut s0 = Shell {
        index: 0,
        serial: 1,
        record: 10,
    };
    let mut s1 = Shell {
        index: 1,
        serial: 2,
        record: 20,
    };
    let mut s2 = Shell {
        index: 2,
        serial: 3,
        record: 30,
    };
    let mut s3 = Shell {
        index: 3,
        serial: 4,
        record: 40,
    };
    let (p0, p1, p2, p3) = (&raw mut s0, &raw mut s1, &raw mut s2, &raw mut s3);
    let (r0, r1, r2, r3) = (
        &raw mut s0.record,
        &raw mut s1.record,
        &raw mut s2.record,
        &raw mut s3.record,
    );

    let mut pool = TestPool::<Id, usize, Shell>::new(4);
    pool.insert(0, p0, r0);
    pool.insert(1, p1, r1);
    pool.insert(2, p2, r2);
    pool.insert(3, p3, r3);

    pool.insert(1, null_mut(), null_mut());
    assert_eq!(pool.num_items(), 3);
    assert!(!pool.is_valid_id(Id(1)));
    assert_eq!(pool.resolve_saveload_ref(0), Ok(None));
    assert_eq!(pool.resolve_saveload_ref(2), Err(1));
    assert_eq!(pool.resolve_saveload_ref(3), Ok(Some((p2, r2))));
    assert_eq!(pool.resolve_saveload_record(3), Ok(r2));
    assert_eq!(pool.resolve_saveload_shell(3), Ok(p2));

    let it = pool.iter();
    assert_ne!(format!("{it:?}"), "");
    assert_eq!(
        it.collect::<Vec<_>>(),
        vec![(0, p0, r0), (2, p2, r2), (3, p3, r3)]
    );
    assert_eq!(
        pool.iter_from(2).collect::<Vec<_>>(),
        vec![(2, p2, r2), (3, p3, r3)]
    );

    // `remove` clears a live slot while leaving `first_unused` unchanged and ignores holes/OOB.
    pool.remove(2);
    pool.remove(2);
    pool.remove(9);
    assert_eq!(pool.num_items(), 2);
    assert_eq!(pool.pool_size(), 4);
    // SAFETY: `pool` owns its descriptor exclusively for this read.
    unsafe {
        assert_eq!((*pool.descriptor()).first_free, 1);
    }
    assert!(!pool.is_valid_id(Id(2)));
    assert!(pool.record(Id(2)).is_null());

    pool.set_cleaning(true);
    assert!(pool.cleaning());
    // SAFETY: `pool` outlives this local `TypedPool` view.
    unsafe {
        assert!(pool.typed().cleaning());
    }

    pool.clear();
    assert_eq!(pool.slots_len(), 0);
    assert_eq!(pool.pool_size(), 0);
    assert_eq!(pool.num_items(), 0);
    assert!(pool.can_allocate(4));

    let mut asserted = TestPool::<Id, usize, Shell>::with_assertions(2, true);
    assert!(asserted.can_allocate(2));
    // SAFETY: `asserted` owns its descriptor exclusively for this read.
    unsafe {
        assert_eq!((*asserted.descriptor()).checked, 2);
    }
    asserted.push(p0, r0);
    assert!(!asserted.can_allocate(2));
    // SAFETY: `asserted` owns its descriptor exclusively for this read and write.
    unsafe {
        assert_eq!((*asserted.descriptor_mut()).checked, 0);
    }
}
