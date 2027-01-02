/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Shared safe test utilities: RAII thread-local guards and in-memory test pools.
//!
//! For in-memory tile maps, see [`crate::map_func::fixture::TestMap`].
//! For address-stable, drop-safe in-memory pools, see [`TestPool`].

#![forbid(unsafe_code)]

use crate::company_type::Owner;
pub(crate) use crate::pool::fixture::TestPool;
use crate::tile_type::TileIndex;
use std::cell::Cell;
use std::thread::LocalKey;

/// Temporarily replaces a thread-local `Cell<T>` value and restores the prior value on drop,
/// including when a test unwinds.
pub(crate) struct ScopedTls<T: Copy + 'static> {
    key: &'static LocalKey<Cell<T>>,
    previous: T,
}

impl<T: Copy + 'static> ScopedTls<T> {
    /// Replace `key`'s value with `value` until the returned guard is dropped.
    #[must_use]
    pub(crate) fn set(key: &'static LocalKey<Cell<T>>, value: T) -> Self {
        Self {
            key,
            previous: key.replace(value),
        }
    }
}

impl<T: Copy + 'static> Drop for ScopedTls<T> {
    fn drop(&mut self) {
        self.key.set(self.previous);
    }
}

/// An empty directory of one test, deleted with its contents when dropped. Where the process of
/// an isolated test ends before that, its parent deletes it
/// ([`crate::services_assert::isolate_test`]).
pub(crate) struct TestDir(std::path::PathBuf);

impl TestDir {
    /// Create the directory, with a name no other test or process has. A name that is taken is
    /// left alone: a killed process that had this one's number can have left it.
    pub(crate) fn new() -> Self {
        static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        loop {
            let count = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let name = format!("openttd-rust-test-{}-{count}", std::process::id());
            let path = std::env::temp_dir().join(name);
            match std::fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => panic!("no new directory {}: {error}", path.display()),
            }
        }
    }

    /// The directory.
    pub(crate) fn path(&self) -> &std::path::Path {
        &self.0
    }

    /// `name` in the directory, as the game's encoding writes it.
    pub(crate) fn name(&self, name: &str) -> Vec<u8> {
        crate::stdio::fs2ottd(self.0.join(name).as_os_str())
    }

    /// Write `contents` to the file `name`, creating its directories, and return its name.
    pub(crate) fn write(&self, name: &str, contents: &[u8]) -> Vec<u8> {
        let path = self.0.join(name);
        std::fs::create_dir_all(path.parent().expect("a directory")).expect("the directories");
        std::fs::write(path, contents).expect("the file");
        self.name(name)
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        // A directory that stays behind fails no test.
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A directory that a process with this one's number left is passed over, not deleted: whose it
/// is cannot be told (#1599).
#[test]
fn a_test_directory_passes_over_a_name_that_is_taken() {
    crate::services_assert::isolate_test!(isolate_test_record);
    let first = TestDir::new();
    let path = first.path().to_str().expect("a UTF-8 path");
    let (stem, count) = path.rsplit_once('-').expect("a count");
    let count: u32 = count.parse().expect("a count");
    let left = TestDir(format!("{stem}-{}", count + 1).into());
    std::fs::create_dir(left.path()).expect("the name is free");
    left.write("file", b"kept");
    let next = TestDir::new();
    assert_ne!(next.path(), left.path());
    assert_eq!(
        std::fs::read(left.path().join("file")).expect("the file"),
        b"kept"
    );
}

/// Leak `value` into `'static` storage for test fixtures that install borrowed service tables.
#[must_use]
pub(crate) fn leak<T>(value: T) -> &'static T {
    leak_mut(value)
}
/// `value` in the storage of its own that it keeps, to write.
pub(crate) fn leak_mut<T>(value: T) -> &'static mut T {
    Box::leak(Box::new(value))
}

#[cfg(test)]
mod tests {
    use super::ScopedTls;
    use std::cell::Cell;

    #[test]
    fn scoped_tls_restores_on_normal_drop_and_unwind() {
        thread_local! {
            static VALUE: Cell<u32> = const { Cell::new(7) };
        }
        let guard = ScopedTls::set(&VALUE, 42);
        assert_eq!(VALUE.get(), 42);
        drop(guard);
        assert_eq!(VALUE.get(), 7);
        let unwind = std::panic::catch_unwind(|| {
            let _guard = ScopedTls::set(&VALUE, 99);
            assert_eq!(VALUE.get(), 99);
            panic!("intentional unwind");
        });
        assert!(unwind.is_err());
        assert_eq!(VALUE.get(), 7);
    }
}

/// Companies for a test, in a `TestPool` at their IDs: each a default record (the original's
/// member initialisers) with its `index` and a distinct dangling shell handle, `index + 1`,
/// the handle `news_func::testing::company` names. Tables reach it through [`Self::slot`].
pub(crate) struct TestCompanies {
    pool: TestPool<
        crate::company_type::CompanyID,
        crate::company_base::Company,
        crate::company_type::OpenTTDCompany,
    >,
}

impl TestCompanies {
    /// An empty company pool, with the original's maximum.
    pub(crate) fn new() -> Self {
        Self {
            pool: TestPool::new(usize::from(crate::company_type::MAX_COMPANIES)),
        }
    }

    /// An empty company pool, with the original's maximum, that records the allocation
    /// credit as an asserting build does.
    pub(crate) fn with_assertions() -> Self {
        Self {
            pool: TestPool::with_assertions(usize::from(crate::company_type::MAX_COMPANIES), true),
        }
    }

    /// Add company `id`, its default record changed by `edit`; returns it.
    pub(crate) fn add(
        &mut self,
        id: crate::company_type::CompanyID,
        edit: impl FnOnce(&mut crate::company_base::Company),
    ) -> crate::company::CompanyRef {
        let shell = Self::shell(id);
        let record = Box::leak(Box::new(crate::company_base::Company {
            shell,
            index: id,
            ..Default::default()
        }));
        edit(record);
        let record: *mut crate::company_base::Company = record;
        self.pool.insert(usize::from(id.base()), shell, record);
        crate::company::CompanyRef(record)
    }

    /// Put company `c`, deleted earlier, back at its index.
    pub(crate) fn restore(&mut self, c: crate::company::CompanyRef) {
        let id = c.index();
        self.pool
            .insert(usize::from(id.base()), Self::shell(id), c.record());
    }

    /// The record at `id`, held or deleted.
    pub(crate) fn record(
        &self,
        id: crate::company_type::CompanyID,
    ) -> *mut crate::company_base::Company {
        self.pool.slot(usize::from(id.base())).record.cast()
    }

    /// Delete company `id` from the pool; its record stays readable.
    pub(crate) fn remove(&mut self, id: crate::company_type::CompanyID) {
        self.pool.remove(usize::from(id.base()));
    }

    /// The dangling shell handle of company `id`.
    pub(crate) fn shell(
        id: crate::company_type::CompanyID,
    ) -> *mut crate::company_type::OpenTTDCompany {
        std::ptr::without_provenance_mut(usize::from(id.base()) + 1)
    }

    /// The pool's descriptor slot, as a table's `pool` member holds it.
    pub(crate) fn slot(&self) -> *const *const crate::pool::PoolDescriptor {
        self.pool.descriptor_slot()
    }

    /// The pool's mutable descriptor, for a test of the allocation credit.
    pub(crate) fn descriptor(&self) -> *mut crate::pool::PoolDescriptor {
        self.pool.descriptor_mut()
    }

    /// `base` with its `pool` reaching these companies, leaked as the tables are.
    pub(crate) fn identity(
        &self,
        base: &crate::company_identity::Services,
    ) -> &'static crate::company_identity::Services {
        leak(crate::company_identity::Services {
            pool: self.slot(),
            ..*base
        })
    }

    /// Keep the companies for the rest of the test, as the tables that reach them are kept.
    pub(crate) fn leak(self) -> &'static mut Self {
        Box::leak(Box::new(self))
    }
}

/// Stations and waypoints for a test, in a `TestPool` at their IDs: each a leaked default record
/// (the original's member initialisers) with its `index` and a distinct dangling shell handle,
/// `index + 1`. Tables reach the pool through [`Self::slot`].
pub(crate) struct TestStations {
    pool: TestPool<
        crate::station_type::StationID,
        crate::base_station_base::BaseStation,
        crate::station_type::BaseStationShell,
    >,
}

impl TestStations {
    /// An empty station pool, with the original's maximum.
    pub(crate) fn new() -> Self {
        Self {
            pool: TestPool::new(usize::from(crate::station_type::StationID::End.base())),
        }
    }

    /// Add station `id`, its default record changed by `edit`; returns it.
    pub(crate) fn add(
        &mut self,
        id: crate::station_type::StationID,
        edit: impl FnOnce(*mut crate::base_station_base::BaseStation),
    ) -> *mut crate::base_station_base::BaseStation {
        let index = usize::from(id.base());
        let shell = std::ptr::without_provenance_mut(index + 1);
        let record = Box::into_raw(Box::new(crate::base_station_base::BaseStation::fixture(
            shell, id,
        )));
        edit(record);
        self.pool.insert(index, shell, record);
        record
    }

    /// The pool's descriptor slot, as a table's `station_pool` holds it.
    pub(crate) fn slot(&self) -> *const *const crate::pool::PoolDescriptor {
        self.pool.descriptor_slot()
    }

    /// [`Self::one`] with a sign at `xy`, owned by `owner`, and a rating of 200 for cargo 0.
    pub(crate) fn rated(
        id: crate::station_type::StationID,
        xy: TileIndex,
        owner: Owner,
    ) -> (
        *const *const crate::pool::PoolDescriptor,
        *mut crate::base_station_base::BaseStation,
    ) {
        Self::one(id, |st| {
            crate::base_station_base::set_xy(st, xy);
            crate::base_station_base::set_owner(st, owner);
            crate::station_service::fixture::rate(st, 200);
        })
    }

    /// The descriptor slot of a leaked pool holding station `id` alone, and its record.
    pub(crate) fn one(
        id: crate::station_type::StationID,
        edit: impl FnOnce(*mut crate::base_station_base::BaseStation),
    ) -> (
        *const *const crate::pool::PoolDescriptor,
        *mut crate::base_station_base::BaseStation,
    ) {
        let stations = Box::leak(Box::new(Self::new()));
        let record = stations.add(id, edit);
        (stations.slot(), record)
    }
}

/// Vehicles for a test, in a `TestPool` at their IDs, each record standing for its shell.
/// The shared table reaches the pool through [`Self::slot`].
pub(crate) struct TestVehicles {
    pool: TestPool<
        crate::vehicle_type::VehicleID,
        crate::vehicle_base::VehicleRecord,
        std::ffi::c_void,
    >,
}

impl TestVehicles {
    /// An empty vehicle pool, with the original's maximum.
    pub(crate) fn new() -> Self {
        Self {
            pool: TestPool::new(crate::vehicle_type::VehicleID::End.base() as usize),
        }
    }

    /// Count the pool's items as if `room` more vehicles fit; its slots stay as they are.
    pub(crate) fn leave_room(&self, room: usize) {
        self.pool.leave_room(room);
    }

    /// Place `v` at its index.
    pub(crate) fn put(&mut self, v: crate::vehicle::VehicleRef) {
        let record = v.0.as_ptr();
        self.pool
            .insert(v.index().base() as usize, record.cast(), record);
    }

    /// Free the slot of `v`, whose record stays the test's.
    pub(crate) fn remove(&mut self, v: crate::vehicle::VehicleRef) {
        self.pool.insert(
            v.index().base() as usize,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
    }

    /// The pool's descriptor slot, as the shared table's pool member holds it.
    pub(crate) fn slot(&self) -> *const *const crate::pool::PoolDescriptor {
        self.pool.descriptor_slot()
    }

    /// The pool's descriptor, whose size and assertion credit a test may set.
    pub(crate) fn descriptor(&self) -> *mut crate::pool::PoolDescriptor {
        self.pool.descriptor_mut()
    }

    /// Remove every vehicle; their records stay readable.
    pub(crate) fn clear(&mut self) {
        self.pool.clear();
    }

    /// The descriptor slot of a leaked pool of `vehicles`.
    pub(crate) fn leaked(
        vehicles: impl IntoIterator<Item = crate::vehicle::VehicleRef>,
    ) -> *const *const crate::pool::PoolDescriptor {
        let pool = Box::leak(Box::new(Self::new()));
        vehicles.into_iter().for_each(|v| pool.put(v));
        pool.slot()
    }
}

/// Engines for a test, in a `TestPool` at their IDs, each with a distinct dangling shell
/// handle. Tables reach the pool through [`Self::slot`].
pub(crate) struct TestEngines {
    pool: TestPool<
        crate::engine_type::EngineID,
        crate::engine::Lifecycle,
        crate::engine_type::NativeEngine,
    >,
}

impl TestEngines {
    /// An empty engine pool, with the original's maximum.
    pub(crate) fn new() -> Self {
        Self {
            pool: TestPool::new(usize::from(crate::engine_type::EngineID::End.base())),
        }
    }

    /// Add `record` as engine `id`, leaked; returns it.
    pub(crate) fn add(
        &mut self,
        id: crate::engine_type::EngineID,
        mut record: crate::engine::Lifecycle,
    ) -> crate::vehicle::EngineRef {
        record.index = id;
        let record = Box::into_raw(Box::new(record));
        self.put(id, record);
        crate::vehicle::EngineRef::of(record)
    }

    /// Place the test's own `record`, whose `index` the test sets, at `id`.
    pub(crate) fn put(
        &mut self,
        id: crate::engine_type::EngineID,
        record: *mut crate::engine::Lifecycle,
    ) {
        let index = usize::from(id.base());
        self.pool
            .insert(index, std::ptr::without_provenance_mut(index + 1), record);
    }

    /// The pool's descriptor slot, as a table's pool member holds it.
    pub(crate) fn slot(&self) -> *const *const crate::pool::PoolDescriptor {
        self.pool.descriptor_slot()
    }

    /// Remove every engine; their records stay readable.
    pub(crate) fn clear(&mut self) {
        self.pool.clear();
    }

    /// The descriptor slot of a leaked pool holding the test's own `record` alone, at `id`.
    pub(crate) fn one(
        id: crate::engine_type::EngineID,
        record: *mut crate::engine::Lifecycle,
    ) -> *const *const crate::pool::PoolDescriptor {
        let engines = Box::leak(Box::new(Self::new()));
        engines.put(id, record);
        engines.slot()
    }
}

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    /// The identity table [`company_identity`] returns on this thread.
    static IDENTITY: Cell<*const crate::company_identity::Services> = const { Cell::new(std::ptr::null()) };
}

/// A shared table's `company_identity`: the table [`install_company_identity`] set on this
/// thread.
pub(crate) extern "C" fn company_identity() -> *const crate::company_identity::Services {
    IDENTITY.get()
}

/// Make [`company_identity`] return `identity` on this thread until the guard drops.
pub(crate) fn install_company_identity(
    identity: &'static crate::company_identity::Services,
) -> ScopedTls<*const crate::company_identity::Services> {
    ScopedTls::set(&IDENTITY, identity)
}

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    /// The identity table of this thread's empty company pool.
    static NO_COMPANIES: &'static crate::company_identity::Services =
        TestCompanies::new().leak().identity(&crate::test_tables::COMPANY_IDENTITY);
}

/// A shared table's `company_identity` for a test without companies: an empty pool.
pub(crate) extern "C" fn no_companies() -> *const crate::company_identity::Services {
    NO_COMPANIES.with(|identity| *identity)
}

/// A table's `pool` over an empty company pool, for a test without companies.
pub(crate) fn no_company_pool() -> *const *const crate::pool::PoolDescriptor {
    NO_COMPANIES.with(|identity| identity.pool)
}

/// Make [`company_identity`] return `identity` on this thread for the rest of the test.
pub(crate) fn set_company_identity(identity: &'static crate::company_identity::Services) {
    IDENTITY.set(identity);
}

/// Companies `ids` with the original's member initialisers, reached through
/// [`company_identity`] on this thread for the rest of the test.
pub(crate) fn valid_companies(ids: &[u8]) -> &'static mut TestCompanies {
    let companies = TestCompanies::new().leak();
    for &id in ids {
        companies.add(crate::company_type::CompanyID::from_base(id), |_| {});
    }
    set_company_identity(companies.identity(&crate::test_tables::COMPANY_IDENTITY));
    companies
}

static INFO_OBSERVER: std::sync::OnceLock<fn(&[u8])> = std::sync::OnceLock::new();

/// Have every information for the player go to `observer`, and not to the console or a window.
pub(crate) fn observe_infos(observer: fn(&[u8])) {
    INFO_OBSERVER.get_or_init(|| observer);
}

/// Whether an observer took the information `str` of `ShowInfoI`.
pub(crate) fn observe_info(str: &[u8]) -> bool {
    INFO_OBSERVER
        .get()
        .inspect(|observer| observer(str))
        .is_some()
}

/// The table `groups` over the shared table `shared`, with the engines of `capabilities`, for what
/// counts them.
#[cfg(test)]
pub(crate) fn groups_with_engines(
    groups: &crate::fleet::GroupServices,
    shared: &'static crate::services::Services,
    capabilities: &'static crate::engine_capabilities::Services,
) -> &'static crate::fleet::GroupServices {
    let newgrf = leak(crate::newgrf_vehicle::TEST_TABLE.with_capabilities(capabilities));
    let vehicles = leak(crate::vehicle::VehicleServices {
        newgrf,
        ..*groups.vehicles
    });
    leak(crate::fleet::GroupServices {
        shared,
        vehicles,
        ..*groups
    })
}
