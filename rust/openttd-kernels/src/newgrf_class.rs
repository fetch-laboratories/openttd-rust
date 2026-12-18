/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `newgrf_class.h` and `newgrf_class_func.h`: `NewGRFClass`, the classes of the `NewGRF`
//! stations, road stops, airports and objects.
//!
//! Rust owns each instantiation's `classes` and the members of each class. C++ reads the
//! three shared members of a class in place through `Classes()` and `Get`, and a class's specs
//! through the spans its facade borrows; both alias the Rust buffers until the next `Reset`,
//! `Allocate` or `Insert`, as they alias the original's vectors. The game-state mutex
//! serializes every access, the specs are native records that outlive their membership, and
//! no registry borrow survives an availability check or a native spec leaf.
use crate::debug::grf_msg;
use crate::game_state::GameState;
use crate::newgrf_specs::{SpecServices, Specs};
use crate::services_assert::native_assert;
use crate::strings_type::StringID;
use crate::table::strings::STR_EMPTY;
use std::marker::PhantomData;
use std::ptr;

/// Struct containing information relating to `NewGRF` classes for stations and airports.
/// Its three members are shared with the C++ `NewGRFClass`, which reads them in place.
#[repr(C)]
pub struct NewGRFClass<T> {
    /// Global ID for class, e.g. 'DFLT', 'WAYP', etc.
    pub global_id: u32,
    /// Name of this class.
    pub name: StringID,
    /// Index of class within the list of classes. The original's member is a `Tindex`; the
    /// shared record holds it as `u32` for every instantiation, so `index()` narrows it back.
    index: u32,
    spec_type: PhantomData<*mut T>,
}

/// The members of a class that only Rust reads, kept beside `classes` in its registry.
struct ClassMembers<T> {
    /// Number of specs in this class potentially available to the user.
    ui_count: u32,
    /// List of specifications.
    spec: Vec<*mut T>,
}

/// One instantiation's `NewGRFClass::classes`, with the Rust-only members of each class at
/// the class's index.
pub(crate) struct Registry<T> {
    /// The actual classes. This may be reallocated during initialization so pointers may be
    /// invalidated.
    classes: Vec<NewGRFClass<T>>,
    members: Vec<ClassMembers<T>>,
}
impl<T> Registry<T> {
    pub(crate) const fn new() -> Self {
        Self {
            classes: Vec::new(),
            members: Vec::new(),
        }
    }
}

/// A registry's `Tindex`: the class-ID wrapper its `NewGRFClass` instantiation indexes by.
/// The exports pass it as `u16`; `from_index` narrows as the original's
/// `static_cast<Tindex>` does.
pub trait ClassIndex: Copy {
    fn from_index(index: u16) -> Self;
    fn index(self) -> u16;
}
impl ClassIndex for crate::newgrf_station::StationClassID {
    fn from_index(index: u16) -> Self {
        Self::from_underlying(index)
    }
    fn index(self) -> u16 {
        self.to_underlying()
    }
}
impl ClassIndex for crate::newgrf_roadstop::RoadStopClassID {
    fn from_index(index: u16) -> Self {
        Self::from_underlying(index)
    }
    fn index(self) -> u16 {
        self.to_underlying()
    }
}
impl ClassIndex for crate::newgrf_airport::AirportClassID {
    #[allow(
        clippy::cast_possible_truncation,
        reason = "static_cast<AirportClassID> narrows to the enum's uint8_t"
    )]
    fn from_index(index: u16) -> Self {
        Self::from_underlying(index as u8)
    }
    fn index(self) -> u16 {
        u16::from(self.to_underlying())
    }
}
impl ClassIndex for crate::newgrf_object::ObjectClassID {
    fn from_index(index: u16) -> Self {
        Self::from_underlying(index)
    }
    fn index(self) -> u16 {
        self.to_underlying()
    }
}

/// The spec type of one `NewGRFClass` instantiation: its `Tindex`, its registry, the reads
/// of its spec the generic class code makes, and the specialisations the original writes per
/// instantiation.
#[expect(
    unsafe_code,
    reason = "the spec reads take a live spec, which the callers guarantee"
)]
pub(crate) trait ClassSpec: Sized + 'static {
    /// `Tindex`.
    type Index: ClassIndex;
    /// This instantiation's registry.
    fn registry() -> *mut Registry<Self>;
    /// `spec->class_index`.
    ///
    /// # Safety
    /// `spec` is a live spec.
    unsafe fn class_index(spec: *const Self) -> Self::Index;
    /// `spec->index = index`.
    ///
    /// # Safety
    /// `spec` is a live spec, which no reference reaches during the store.
    unsafe fn set_index(spec: *mut Self, index: u16);
    /// `spec->grf_prop.local_id`.
    ///
    /// # Safety
    /// `spec` is a live spec.
    unsafe fn local_id(spec: *const Self) -> u16;
    /// `spec->grf_prop.grfid`.
    ///
    /// # Safety
    /// `spec` is a live spec.
    unsafe fn grfid(spec: *const Self) -> u32;
    /// `NewGRFClass::IsUIAvailable`: check whether the spec will be available to the user at
    /// some point in time.
    fn is_ui_available(class: ClassRef<Self>, index: u32) -> bool;
    /// `NewGRFClass::InsertDefaults`: initialise the defaults.
    fn insert_defaults();
}

/// A spec type whose `class_index`, `index` and GRF identity C++ still stores, with the table
/// C++ installs at each `Reset` to reach them: the airports and the objects.
pub(crate) trait NativeClassSpec: ClassSpec {
    /// The animation trigger type of the spec's leaves in `Specs`.
    type Triggers;
    /// The slot of the class table C++ installs at each `Reset`.
    fn services_slot() -> &'static GameState<*const Services<Self>>;
    /// The class table C++ installed at the last `Reset`, which every entry but `Reset`
    /// runs after.
    #[allow(unsafe_code)]
    fn services() -> &'static Services<Self> {
        // SAFETY: Every entry runs after the reset that installs the table.
        unsafe { Self::services_slot().table() }
    }
    /// The spec's leaves in the shared spec tables.
    const SPEC_SERVICES: fn(&Specs) -> &SpecServices<Self, Self::Triggers>;
}

/// Implement [`ClassSpec`]'s spec reads for a [`NativeClassSpec`] over its leaves.
macro_rules! native_class_spec_reads {
    () => {
        #[allow(unsafe_code)]
        unsafe fn class_index(spec: *const Self) -> Self::Index {
            use crate::newgrf_class::{ClassIndex, NativeClassSpec};
            // SAFETY: The caller's contract.
            Self::Index::from_index(unsafe {
                (<Self as NativeClassSpec>::services().class_index)(spec)
            })
        }
        #[allow(unsafe_code)]
        unsafe fn set_index(spec: *mut Self, index: u16) {
            use crate::newgrf_class::NativeClassSpec;
            // SAFETY: The caller's contract.
            unsafe { (<Self as NativeClassSpec>::services().set_index)(spec, index) };
        }
        #[allow(unsafe_code)]
        unsafe fn local_id(spec: *const Self) -> u16 {
            use crate::newgrf_class::NativeClassSpec;
            // SAFETY: The class table names the process-lifetime shared table.
            let shared = unsafe { &*<Self as NativeClassSpec>::services().shared };
            (<Self as NativeClassSpec>::SPEC_SERVICES(shared.specs()).local_id)(spec)
        }
        #[allow(unsafe_code)]
        unsafe fn grfid(spec: *const Self) -> u32 {
            use crate::newgrf_class::NativeClassSpec;
            // SAFETY: The class table names the process-lifetime shared table.
            let shared = unsafe { &*<Self as NativeClassSpec>::services().shared };
            (<Self as NativeClassSpec>::SPEC_SERVICES(shared.specs()).grfid)(spec)
        }
    };
}
pub(crate) use native_class_spec_reads;

/// The native leaves of a spec's `class_index` and `index` members, and the tables the
/// instantiation's specialisations read. C++ fills one for the airport and one for the object
/// instantiation.
#[repr(C)]
pub struct Services<T> {
    /// `static_cast<uint16_t>(spec->class_index)`.
    pub class_index: unsafe extern "C" fn(*const T) -> u16,
    /// `spec->index = index`.
    pub set_index: unsafe extern "C" fn(*mut T, u16),
    /// The object table, which only the object instantiation's `IsUIAvailable` reads; null
    /// for the others.
    pub object: *const crate::objects::ObjectServices,
    pub(crate) shared: *const crate::services::Services,
}

/// A class of a registry, the `NewGRFClass *` that `Get` returns, with its Rust-only members.
/// C++ reads and writes the shared record in place, so the handle holds its address and
/// reads and writes each member with a field-sized access. The handle resolves the registry
/// once, where it is made, and is valid until the next `Reset` or `Allocate`.
pub(crate) struct ClassRef<T> {
    record: *mut NewGRFClass<T>,
    members: *mut ClassMembers<T>,
}
impl<T> Clone for ClassRef<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for ClassRef<T> {}

impl<T: ClassSpec> ClassRef<T> {
    /// `global_id`.
    #[allow(unsafe_code)]
    pub(crate) fn global_id(self) -> u32 {
        // SAFETY: The module's serialization contract; the handle names a live class.
        unsafe { (*self.record).global_id }
    }
    /// Store `name`.
    #[allow(unsafe_code)]
    pub(crate) fn set_name(self, name: StringID) {
        // SAFETY: As for `global_id`.
        unsafe { (*self.record).name = name };
    }
    /// `NewGRFClass::Index`.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "the shared u32 holds a Tindex, which the narrowing restores"
    )]
    #[allow(unsafe_code)]
    pub(crate) fn index(self) -> T::Index {
        // SAFETY: As for `global_id`.
        T::Index::from_index(unsafe { (*self.record).index } as u16)
    }
    /// `NewGRFClass::Specs`: get read-only span of specs of this class, as its start and
    /// length.
    #[allow(unsafe_code)]
    pub(crate) fn specs(self) -> (*const *mut T, usize) {
        // SAFETY: The module's serialization contract; the handle's members are live, and
        // the vector's header is read, not its elements.
        unsafe { ((*self.members).spec.as_ptr(), (*self.members).spec.len()) }
    }

    /// `NewGRFClass::GetSpecCount`: get the number of allocated specs within the class.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "the size narrows to uint, as the original's static_cast"
    )]
    #[allow(unsafe_code)]
    pub(crate) fn get_spec_count(self) -> u32 {
        // SAFETY: As for `specs`.
        unsafe { (*self.members).spec.len() as u32 }
    }

    /// `NewGRFClass::GetUISpecCount`: get the number of potentially user-available specs
    /// within the class.
    #[allow(unsafe_code)]
    pub(crate) fn get_ui_spec_count(self) -> u32 {
        // SAFETY: As for `specs`.
        unsafe { (*self.members).ui_count }
    }

    /// `NewGRFClass::GetSpec`: get a spec from the class at a given index.
    #[allow(unsafe_code)]
    pub(crate) fn get_spec(self, index: u32) -> *const T {
        /* If the custom spec isn't defined any more, then the GRF file probably was not loaded. */
        if index < self.get_spec_count() {
            // SAFETY: As for `specs`; `index` is below the count.
            unsafe { *self.specs().0.add(index as usize) }
        } else {
            ptr::null()
        }
    }

    /// `NewGRFClass::Insert`: insert a spec into the class, and update its index.
    /// # Safety
    /// The class table is installed, and a non-null `spec` is a live native spec.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "the position narrows to uint16_t, as the original's static_cast"
    )]
    #[allow(unsafe_code)]
    pub(crate) unsafe fn insert(self, spec: *mut T) {
        let members = self.members;
        // SAFETY: As for `specs`; the borrow ends with the statement.
        let index = unsafe {
            (*members).spec.push(spec);
            ((*members).spec.len() - 1) as u16
        };
        if !spec.is_null() {
            // SAFETY: The caller's spec contract.
            unsafe { T::set_index(spec, index) };
        }

        // The availability is checked at the narrowed index, even after it wraps.
        if T::is_ui_available(self, u32::from(index)) {
            // SAFETY: As above; the availability check holds no borrow of the members.
            unsafe { (*members).ui_count = (*members).ui_count.wrapping_add(1) };
        }
    }
}

impl<T: NativeClassSpec> NewGRFClass<T> {
    /// `NewGRFClass::Reset` of an instantiation whose specs C++ stores, after installing the
    /// class table `services`.
    /// # Safety
    /// `services` is a process-lifetime class table.
    #[allow(unsafe_code)]
    pub(crate) unsafe fn reset_native(services: *const Services<T>) {
        T::services_slot().exchange(services);
        Self::reset();
    }
}

impl<T: ClassSpec> NewGRFClass<T> {
    /// `NewGRFClass::classes`, whose records C++ reads in place.
    #[allow(unsafe_code)]
    fn classes() -> *mut Self {
        // SAFETY: The module's serialization contract.
        unsafe { (*T::registry()).classes.as_mut_ptr() }
    }
    /// The class at position `i` of the registry, which is also its index, with its members,
    /// from one resolution of the registry.
    #[allow(unsafe_code)]
    fn at(i: usize) -> ClassRef<T> {
        let registry = T::registry();
        // SAFETY: The module's serialization contract; the vectors' headers are read.
        let (classes, members) = unsafe {
            (
                (*registry).classes.as_mut_ptr(),
                (*registry).members.as_mut_ptr(),
            )
        };
        ClassRef {
            record: classes.wrapping_add(i),
            members: members.wrapping_add(i),
        }
    }

    /// `NewGRFClass::Reset`: reset the classes, i.e. clear everything.
    #[allow(unsafe_code)]
    pub(crate) fn reset() {
        // SAFETY: The module's serialization contract.
        unsafe { *T::registry() = Registry::new() };
        T::insert_defaults();
    }

    /// `NewGRFClass::Allocate`: allocate a class with a given global class ID. Returns the
    /// (non global!) class ID for the class. Upon allocating the same global class ID for a
    /// second time, this first allocation will be given.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "the position narrows to Tindex, as the original's static_cast"
    )]
    #[allow(unsafe_code)]
    pub(crate) fn allocate(global_id: u32, tmax: T::Index) -> T::Index {
        let registry = T::registry();
        // SAFETY: The module's serialization contract; the vector's header is read, and each
        // class's `global_id` with a field-sized load.
        let (classes, members, count) = unsafe {
            (
                (*registry).classes.as_mut_ptr(),
                (*registry).members.as_mut_ptr(),
                (*registry).classes.len(),
            )
        };
        // SAFETY: As above; each position is below the count.
        let found = (0..count).find(|&i| unsafe { (*classes.add(i)).global_id } == global_id);

        /* Id is already allocated, so reuse it. */
        if let Some(found) = found {
            let found = ClassRef {
                record: classes.wrapping_add(found),
                members: members.wrapping_add(found),
            };
            return found.index();
        }

        /* More slots available, allocate a slot to the global id. */
        // SAFETY: As above; no reference to a class is live while the vectors grow.
        unsafe {
            if count < usize::from(tmax.index()) {
                let index = T::Index::from_index(count as u16);
                (*registry).classes.push(NewGRFClass {
                    global_id,
                    name: STR_EMPTY,
                    index: u32::from(index.index()),
                    spec_type: PhantomData,
                });
                (*registry).members.push(ClassMembers {
                    ui_count: 0,
                    spec: Vec::new(),
                });
                return index;
            }
        }

        grf_msg!(
            2,
            "ClassAllocate: already allocated {} classes, using default",
            tmax.index()
        );
        T::Index::from_index(0)
    }
    /// `NewGRFClass::Assign`: assign a spec to one of the classes. The spec must have a valid
    /// class index set.
    /// # Safety
    /// The class table is installed and `spec` is a live native spec.
    #[allow(unsafe_code)]
    pub(crate) unsafe fn assign(spec: *mut T) {
        // SAFETY: The caller's contracts.
        let class_index = unsafe { T::class_index(spec) };
        native_assert!(usize::from(class_index.index()) < Self::get_class_count() as usize);
        // SAFETY: The caller's contracts.
        unsafe { Self::get(class_index).insert(spec) };
    }

    /// `NewGRFClass::Get`: get a particular class.
    #[allow(unsafe_code)]
    pub(crate) fn get(class_index: T::Index) -> ClassRef<T> {
        let class_index = usize::from(class_index.index());
        let registry = T::registry();
        // SAFETY: The module's serialization contract; the vector's header is read.
        let (classes, members, count) = unsafe {
            (
                (*registry).classes.as_mut_ptr(),
                (*registry).members.as_mut_ptr(),
                (*registry).classes.len(),
            )
        };
        native_assert!(class_index < count);
        // A build without assertions indexes past the end, as the original's
        // `classes[class_index]`.
        ClassRef {
            record: classes.wrapping_add(class_index),
            members: members.wrapping_add(class_index),
        }
    }

    /// `NewGRFClass::GetClassCount`: get the number of allocated classes.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "the size narrows to uint, as the original's static_cast"
    )]
    #[allow(unsafe_code)]
    pub(crate) fn get_class_count() -> u32 {
        // SAFETY: The module's serialization contract.
        unsafe { (*T::registry()).classes.len() as u32 }
    }

    /// `NewGRFClass::GetUIClassCount`: get the number of classes available to the user.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "count_if's difference narrows to the uint result"
    )]
    #[allow(unsafe_code)]
    pub(crate) fn get_ui_class_count() -> u32 {
        let registry = T::registry();
        // SAFETY: The module's serialization contract; the vector's header is read.
        let (classes, members, count) = unsafe {
            (
                (*registry).classes.as_mut_ptr(),
                (*registry).members.as_mut_ptr(),
                (*registry).classes.len(),
            )
        };
        (0..count)
            .map(|i| ClassRef {
                record: classes.wrapping_add(i),
                members: members.wrapping_add(i),
            })
            .filter(|cls| cls.get_ui_spec_count() > 0)
            .count() as u32
    }

    /// `NewGRFClass::GetByGrf`: retrieve a spec by GRF location. The spec comes with the
    /// slot the walk found it at in its class, which `Insert` stored as its `index`.
    #[allow(unsafe_code)]
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the slot narrows to uint16_t, as Insert's static_cast of the spec's index"
    )]
    pub(crate) fn get_by_grf(grfid: u32, local_id: u16) -> GrfSpec<T> {
        let registry = T::registry();
        // SAFETY: The module's serialization contract; the vector's header is read.
        let (members, classes) =
            unsafe { ((*registry).members.as_ptr(), (*registry).classes.len()) };
        for class in 0..classes {
            // SAFETY: As above; each class has its members at its position, and only the
            // span's start and length are read.
            let (specs, count) = unsafe {
                (
                    (*members.add(class)).spec.as_ptr(),
                    (*members.add(class)).spec.len(),
                )
            };
            for i in 0..count {
                // SAFETY: As above; the pointer is copied before the native leaves run.
                let spec = unsafe { *specs.add(i) };
                if spec.is_null() {
                    continue;
                }
                // SAFETY: A spec in a class is live.
                if unsafe { T::local_id(spec) } != local_id {
                    continue;
                }
                // SAFETY: As above.
                if unsafe { T::grfid(spec) } == grfid {
                    return GrfSpec {
                        spec,
                        index: i as u16,
                    };
                }
            }
        }

        GrfSpec {
            spec: ptr::null(),
            index: 0,
        }
    }
}

/// What `NewGRFClass::GetByGrf` found: the spec, or null, and for a spec its slot in the
/// class it was inserted into, which `Insert` stored as `spec->index`. A later Action 0 can
/// change `spec->class_index` without moving the spec, so the class is read from the spec.
pub(crate) struct GrfSpec<T> {
    pub(crate) spec: *const T,
    pub(crate) index: u16,
}

/// The closure Action 0 registers for a class name property: `Get(spec->class_index)->name =
/// str` once the string is mapped, reading `class_index` when it runs.
/// # Safety
/// The class table is installed and `spec` is a live native spec.
#[allow(unsafe_code)]
pub(crate) unsafe fn set_class_name<T: ClassSpec>(spec: *const T, name: StringID) {
    // SAFETY: The caller's contracts.
    let class_index = unsafe { T::class_index(spec) };
    NewGRFClass::<T>::get(class_index).set_name(name);
}

/// The lambda of [`set_class_name`] for the string mapping, with the spec as its capture.
#[allow(unsafe_code)]
fn store_class_name<T: ClassSpec>(
    _: &crate::services::Services,
    spec: *mut std::ffi::c_void,
    name: StringID,
) {
    // SAFETY: The string mapping's contract: it holds a live spec until it is finalised, and
    // the class tables are installed while files load.
    unsafe { set_class_name(spec.cast_const().cast::<T>(), name) };
}

/// `AddStringForMapping(source, [spec](StringID str) { Get(spec->class_index)->name = str; })`
/// of a class name property.
pub(crate) fn add_class_name_for_mapping<T: ClassSpec>(
    grffile: crate::newgrf::GRFFileRef<'_>,
    source: crate::newgrf_text_type::GRFStringID,
    spec: *const T,
) {
    crate::newgrf_stringmapping::add_string_for_mapping_func(
        grffile,
        source,
        crate::newgrf_stringmapping::MappingFunc {
            call: store_class_name::<T>,
            capture: spec.cast_mut().cast(),
        },
    );
}

/// `NewGRFClass::Reset`.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_station_class_reset() {
    NewGRFClass::<crate::newgrf_station::StationSpec>::reset();
}
/// `NewGRFClass::Allocate`, with the facade's `Tmax`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_station_class_allocate(global_id: u32, tmax: u16) -> u16 {
    NewGRFClass::<crate::newgrf_station::StationSpec>::allocate(
        global_id,
        crate::newgrf_station::StationClassID::from_index(tmax),
    )
    .index()
}
/// `NewGRFClass::Assign`.
/// # Safety
/// `spec` is a live native spec.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_class_assign(
    spec: *mut crate::newgrf_station::StationSpec,
) {
    // SAFETY: The caller's spec contract.
    unsafe { NewGRFClass::assign(spec) };
}
/// `NewGRFClass::classes`, which `Classes()` and `Get` read in place.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_station_class_classes()
-> *mut NewGRFClass<crate::newgrf_station::StationSpec> {
    NewGRFClass::classes()
}
/// `NewGRFClass::GetClassCount`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_station_class_count() -> u32 {
    NewGRFClass::<crate::newgrf_station::StationSpec>::get_class_count()
}
/// `NewGRFClass::GetUIClassCount`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_station_class_ui_count() -> u32 {
    NewGRFClass::<crate::newgrf_station::StationSpec>::get_ui_class_count()
}
/// `NewGRFClass::Specs` of the C++ class whose `Index()` is `class`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_station_class_specs(
    class: u16,
) -> *const *mut crate::newgrf_station::StationSpec {
    NewGRFClass::at(usize::from(class)).specs().0
}
/// `NewGRFClass::GetSpecCount` of the C++ class whose `Index()` is `class`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_station_class_spec_count(class: u16) -> u32 {
    NewGRFClass::<crate::newgrf_station::StationSpec>::at(usize::from(class)).get_spec_count()
}
/// `NewGRFClass::GetUISpecCount` of the C++ class whose `Index()` is `class`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_station_class_ui_spec_count(class: u16) -> u32 {
    NewGRFClass::<crate::newgrf_station::StationSpec>::at(usize::from(class)).get_ui_spec_count()
}
/// `NewGRFClass::GetSpec` of the C++ class whose `Index()` is `class`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_station_class_spec(
    class: u16,
    index: u32,
) -> *const crate::newgrf_station::StationSpec {
    NewGRFClass::at(usize::from(class)).get_spec(index)
}
/// `NewGRFClass::GetByGrf`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_station_class_by_grf(
    grfid: u32,
    local_id: u16,
) -> *const crate::newgrf_station::StationSpec {
    NewGRFClass::get_by_grf(grfid, local_id).spec
}

/// `NewGRFClass::Reset`.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_roadstop_class_reset() {
    NewGRFClass::<crate::newgrf_roadstop::RoadStopSpec>::reset();
}
/// `NewGRFClass::Allocate`, with the facade's `Tmax`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_roadstop_class_allocate(global_id: u32, tmax: u16) -> u16 {
    NewGRFClass::<crate::newgrf_roadstop::RoadStopSpec>::allocate(
        global_id,
        crate::newgrf_roadstop::RoadStopClassID::from_index(tmax),
    )
    .index()
}
/// `NewGRFClass::Assign`.
/// # Safety
/// `spec` is a live native spec.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_roadstop_class_assign(
    spec: *mut crate::newgrf_roadstop::RoadStopSpec,
) {
    // SAFETY: The caller's spec contract.
    unsafe { NewGRFClass::assign(spec) };
}
/// `NewGRFClass::classes`, which `Classes()` and `Get` read in place.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_roadstop_class_classes()
-> *mut NewGRFClass<crate::newgrf_roadstop::RoadStopSpec> {
    NewGRFClass::classes()
}
/// `NewGRFClass::GetClassCount`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_roadstop_class_count() -> u32 {
    NewGRFClass::<crate::newgrf_roadstop::RoadStopSpec>::get_class_count()
}
/// `NewGRFClass::GetUIClassCount`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_roadstop_class_ui_count() -> u32 {
    NewGRFClass::<crate::newgrf_roadstop::RoadStopSpec>::get_ui_class_count()
}
/// `NewGRFClass::Specs` of the C++ class whose `Index()` is `class`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_roadstop_class_specs(
    class: u16,
) -> *const *mut crate::newgrf_roadstop::RoadStopSpec {
    NewGRFClass::at(usize::from(class)).specs().0
}
/// `NewGRFClass::GetSpecCount` of the C++ class whose `Index()` is `class`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_roadstop_class_spec_count(class: u16) -> u32 {
    NewGRFClass::<crate::newgrf_roadstop::RoadStopSpec>::at(usize::from(class)).get_spec_count()
}
/// `NewGRFClass::GetUISpecCount` of the C++ class whose `Index()` is `class`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_roadstop_class_ui_spec_count(class: u16) -> u32 {
    NewGRFClass::<crate::newgrf_roadstop::RoadStopSpec>::at(usize::from(class)).get_ui_spec_count()
}
/// `NewGRFClass::GetSpec` of the C++ class whose `Index()` is `class`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_roadstop_class_spec(
    class: u16,
    index: u32,
) -> *const crate::newgrf_roadstop::RoadStopSpec {
    NewGRFClass::at(usize::from(class)).get_spec(index)
}
/// `NewGRFClass::GetByGrf`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_roadstop_class_by_grf(
    grfid: u32,
    local_id: u16,
) -> *const crate::newgrf_roadstop::RoadStopSpec {
    NewGRFClass::get_by_grf(grfid, local_id).spec
}

/// `NewGRFClass::Reset`.
/// # Safety
/// `s` is the process-lifetime class table.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_airport_class_reset(
    s: *const Services<crate::station_cmd::AirportSpec>,
) {
    // SAFETY: The caller's table contract.
    unsafe { NewGRFClass::reset_native(s) };
}
/// `NewGRFClass::Allocate`, with the facade's `Tmax`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_airport_class_allocate(global_id: u32, tmax: u16) -> u16 {
    NewGRFClass::<crate::station_cmd::AirportSpec>::allocate(
        global_id,
        crate::newgrf_airport::AirportClassID::from_index(tmax),
    )
    .index()
}
/// `NewGRFClass::classes`, which `Classes()` and `Get` read in place.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_airport_class_classes()
-> *mut NewGRFClass<crate::station_cmd::AirportSpec> {
    NewGRFClass::classes()
}
/// `NewGRFClass::GetClassCount`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_airport_class_count() -> u32 {
    NewGRFClass::<crate::station_cmd::AirportSpec>::get_class_count()
}
/// `NewGRFClass::GetUIClassCount`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_airport_class_ui_count() -> u32 {
    NewGRFClass::<crate::station_cmd::AirportSpec>::get_ui_class_count()
}
/// `NewGRFClass::Specs` of the C++ class whose `Index()` is `class`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_airport_class_specs(
    class: u16,
) -> *const *mut crate::station_cmd::AirportSpec {
    NewGRFClass::at(usize::from(class)).specs().0
}
/// `NewGRFClass::GetSpecCount` of the C++ class whose `Index()` is `class`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_airport_class_spec_count(class: u16) -> u32 {
    NewGRFClass::<crate::station_cmd::AirportSpec>::at(usize::from(class)).get_spec_count()
}
/// `NewGRFClass::GetSpec` of the C++ class whose `Index()` is `class`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_airport_class_spec(
    class: u16,
    index: u32,
) -> *const crate::station_cmd::AirportSpec {
    NewGRFClass::at(usize::from(class)).get_spec(index)
}

/// `NewGRFClass::Reset`.
/// # Safety
/// `s` is the process-lifetime class table.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_object_class_reset(
    s: *const Services<crate::objects::ObjectSpec>,
) {
    // SAFETY: The caller's table contract.
    unsafe { NewGRFClass::reset_native(s) };
}
/// `NewGRFClass::Allocate`, with the facade's `Tmax`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_object_class_allocate(global_id: u32, tmax: u16) -> u16 {
    NewGRFClass::<crate::objects::ObjectSpec>::allocate(
        global_id,
        crate::newgrf_object::ObjectClassID::from_index(tmax),
    )
    .index()
}
/// `NewGRFClass::Assign`.
/// # Safety
/// `spec` is a live native spec.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_object_class_assign(spec: *mut crate::objects::ObjectSpec) {
    // SAFETY: The caller's spec contract.
    unsafe { NewGRFClass::assign(spec) };
}
/// `NewGRFClass::classes`, which `Classes()` and `Get` read in place.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_object_class_classes() -> *mut NewGRFClass<crate::objects::ObjectSpec>
{
    NewGRFClass::classes()
}
/// `NewGRFClass::GetClassCount`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_object_class_count() -> u32 {
    NewGRFClass::<crate::objects::ObjectSpec>::get_class_count()
}
/// `NewGRFClass::GetUIClassCount`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_object_class_ui_count() -> u32 {
    NewGRFClass::<crate::objects::ObjectSpec>::get_ui_class_count()
}
/// `NewGRFClass::Specs` of the C++ class whose `Index()` is `class`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_object_class_specs(
    class: u16,
) -> *const *mut crate::objects::ObjectSpec {
    NewGRFClass::at(usize::from(class)).specs().0
}
/// `NewGRFClass::GetSpecCount` of the C++ class whose `Index()` is `class`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_object_class_spec_count(class: u16) -> u32 {
    NewGRFClass::<crate::objects::ObjectSpec>::at(usize::from(class)).get_spec_count()
}
/// `NewGRFClass::GetUISpecCount` of the C++ class whose `Index()` is `class`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_object_class_ui_spec_count(class: u16) -> u32 {
    NewGRFClass::<crate::objects::ObjectSpec>::at(usize::from(class)).get_ui_spec_count()
}
/// `NewGRFClass::GetSpec` of the C++ class whose `Index()` is `class`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_object_class_spec(
    class: u16,
    index: u32,
) -> *const crate::objects::ObjectSpec {
    NewGRFClass::at(usize::from(class)).get_spec(index)
}
/// `NewGRFClass::GetByGrf`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_object_class_by_grf(
    grfid: u32,
    local_id: u16,
) -> *const crate::objects::ObjectSpec {
    NewGRFClass::get_by_grf(grfid, local_id).spec
}

crate::abi::layouts! {
    fn abi_layout;
    "StationClass" ["station_service"] => NewGRFClass<crate::newgrf_station::StationSpec> { global_id, name, index };
    "RoadStopClass" ["station_service"] => NewGRFClass<crate::newgrf_roadstop::RoadStopSpec> { global_id, name, index };
    "AirportClass" ["station_service"] => NewGRFClass<crate::station_cmd::AirportSpec> { global_id, name, index };
    "ObjectClass" ["station_service"] => NewGRFClass<crate::objects::ObjectSpec> { global_id, name, index };
    "OpenTTDAirportClassServices" ["station_service"] => Services<crate::station_cmd::AirportSpec> { class_index, set_index, object, shared };
    "OpenTTDObjectClassServices" ["station_service"] => Services<crate::objects::ObjectSpec> { class_index, set_index, object, shared };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::newgrf_airport::{AirportClass, AirportClassID};
    use crate::newgrf_object::{ObjectClass, ObjectClassID};
    use crate::station_cmd::AirportSpec;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU32, Ordering};

    static FAILED_ASSERTIONS: AtomicU32 = AtomicU32::new(0);
    extern "C" fn record_assertion(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
        FAILED_ASSERTIONS.fetch_add(1, Ordering::Relaxed);
    }

    /// The indices `set_index` stores, in order.
    static SET_INDEX: Mutex<Vec<u16>> = Mutex::new(Vec::new());
    /// A stand-in spec: the `class_index` member the class leaves read, and the views the
    /// object eligibility leaf reports.
    struct StandIn {
        class_index: u16,
        views: u8,
    }
    #[allow(unsafe_code)]
    unsafe extern "C" fn class_index<T>(spec: *const T) -> u16 {
        // SAFETY: Every spec the tests pass is a live `StandIn`.
        unsafe { (*spec.cast::<StandIn>()).class_index }
    }
    extern "C" fn set_index<T>(_: *mut T, index: u16) {
        SET_INDEX.lock().unwrap().push(index);
    }
    fn services<T>(object: *const crate::objects::ObjectServices) -> &'static Services<T> {
        Box::leak(Box::new(Services {
            class_index: class_index::<T>,
            set_index: set_index::<T>,
            object,
            shared: ptr::null(),
        }))
    }

    /// `NewGRFClass::Get` asserts `class_index < classes.size()`, for the default classes and
    /// for any other lookup, and an assertion-free build goes on to index past the end. The
    /// kept C++ class test sees only lookups that pass.
    #[test]
    #[allow(unsafe_code)] // The object registry's reset, with a table of only its leaves.
    fn get_makes_the_original_bound_assertion() {
        if crate::services_assert::isolate_test_check(
            "newgrf_class::tests::get_makes_the_original_bound_assertion",
            record_assertion,
        ) {
            return;
        }
        // SAFETY: The table lives for the process; `ObjectClass::InsertDefaults` reads none
        // of its leaves.
        unsafe { ObjectClass::reset_native(services(ptr::null())) };
        // ObjectClass::InsertDefaults looks up both default classes.
        assert_eq!(FAILED_ASSERTIONS.load(Ordering::Relaxed), 0);
        let count = u16::try_from(ObjectClass::get_class_count()).unwrap();
        assert_eq!(count, 2);
        ObjectClass::get(ObjectClassID::from_underlying(count - 1));
        assert_eq!(FAILED_ASSERTIONS.load(Ordering::Relaxed), 0);
        ObjectClass::get(ObjectClassID::from_underlying(count));
        assert_eq!(FAILED_ASSERTIONS.load(Ordering::Relaxed), 1);
    }

    /// Exit code and marker of `two_failures`, which ends the process at the second failed
    /// assertion.
    const SECOND_FAILURE_CODE: i32 = 87;
    const SECOND_FAILURE_MARKER: &str = "newgrf_class test: second failed assertion";
    extern "C" fn two_failures(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
        if FAILED_ASSERTIONS.fetch_add(1, Ordering::Relaxed) == 1 {
            eprintln!("{SECOND_FAILURE_MARKER}");
            std::process::exit(SECOND_FAILURE_CODE);
        }
    }

    /// `NewGRFClass::Assign` asserts the spec's class index against the class count, and then
    /// `Get` asserts it again. Under a policy that returns from the first failure and ends the
    /// process at the second, a spec whose class index is the count ends at `Get`'s
    /// assertion, before the class is indexed or anything is stored. Without either
    /// assertion, the body goes on to insert the spec and the test fails; the class past the
    /// count is a real record that the registry no longer counts, so that path reads only
    /// initialised storage.
    #[test]
    #[allow(unsafe_code)] // A live stand-in spec that only the class leaves receive.
    fn assign_of_a_class_index_past_the_classes_fails_both_assertions() {
        if crate::services_assert::isolate_test_ends(
            "newgrf_class::tests::assign_of_a_class_index_past_the_classes_fails_both_assertions",
            SECOND_FAILURE_CODE,
            SECOND_FAILURE_MARKER,
        ) {
            return;
        }
        crate::services_assert::bind_test_check(two_failures);
        // SAFETY: The table lives for the process; `AirportClass::InsertDefaults` reads none
        // of its leaves.
        unsafe { AirportClass::reset_native(services(ptr::null())) };
        let count = AirportClass::get_class_count() as usize;
        // A fifth class, which the registry then stops counting without dropping it.
        AirportClass::allocate(u32::from_be_bytes(*b"PAST"), AirportClassID::APC_MAX);
        let registry = <AirportSpec as ClassSpec>::registry();
        // SAFETY: Both vectors hold `count + 1` initialised elements; the last stays in place.
        unsafe {
            (*registry).classes.set_len(count);
            (*registry).members.set_len(count);
        }
        let mut spec = StandIn {
            class_index: u16::try_from(count).unwrap(),
            views: 0,
        };
        // SAFETY: `spec` is live; the second failed assertion ends the process.
        unsafe { AirportClass::assign((&raw mut spec).cast::<AirportSpec>()) };
        unreachable!("Assign returned past its failed assertions");
    }

    /// `NewGRFClass::Assign` of a spec with a valid class index inserts it into that class:
    /// the spec's index is its position, and `IsUIAvailable`, always true for an airport,
    /// counts it for the user.
    #[test]
    #[allow(unsafe_code)] // Live stand-in specs that only the class leaves receive.
    fn assign_inserts_into_the_spec_class_and_counts_it_for_the_ui() {
        if crate::services_assert::isolate_test_check(
            "newgrf_class::tests::assign_inserts_into_the_spec_class_and_counts_it_for_the_ui",
            record_assertion,
        ) {
            return;
        }
        // SAFETY: The table lives for the process; `AirportClass::InsertDefaults` reads none
        // of its leaves.
        unsafe { AirportClass::reset_native(services(ptr::null())) };
        // AirportClass::InsertDefaults allocates four classes and inserts no spec.
        assert_eq!(AirportClass::get_class_count(), 4);
        assert_eq!(AirportClass::get_ui_class_count(), 0);
        let mut first = StandIn {
            class_index: 1,
            views: 0,
        };
        let mut second = StandIn {
            class_index: 1,
            views: 0,
        };
        // SAFETY: Both specs are live through the test.
        unsafe {
            AirportClass::assign((&raw mut first).cast());
            AirportClass::assign((&raw mut second).cast());
        }
        assert_eq!(*SET_INDEX.lock().unwrap(), [0, 1]);
        let class = AirportClass::get(AirportClassID::from_underlying(1));
        assert_eq!(class.get_spec_count(), 2);
        assert_eq!(class.get_ui_spec_count(), 2);
        assert_eq!(class.get_spec(1), (&raw const second).cast());
        assert_eq!(class.get_spec(2), ptr::null());
        assert_eq!(AirportClass::get_ui_class_count(), 1);
        assert_eq!(FAILED_ASSERTIONS.load(Ordering::Relaxed), 0);
    }

    /// `&spec->views` of a stand-in.
    #[allow(unsafe_code)]
    extern "C" fn views(spec: *const crate::objects::ObjectSpec) -> *const u8 {
        // SAFETY: Every spec the test passes is a live `StandIn`.
        unsafe { ptr::addr_of!((*spec.cast::<StandIn>()).views) }
    }
    /// `&spec->climate` of a stand-in: every climate.
    extern "C" fn climate(
        _: *const crate::objects::ObjectSpec,
    ) -> *const crate::landscape_type::LandscapeTypes {
        static CLIMATE: crate::landscape_type::LandscapeTypes =
            crate::landscape_type::LandscapeTypes::from_base(u8::MAX);
        &raw const CLIMATE
    }
    /// `&spec->flags` of a stand-in: no flags.
    extern "C" fn flags(
        _: *const crate::objects::ObjectSpec,
    ) -> *const crate::newgrf_object::ObjectFlags {
        static FLAGS: crate::newgrf_object::ObjectFlags =
            crate::newgrf_object::ObjectFlags::from_base(0);
        &raw const FLAGS
    }

    /// `ObjectClass::IsUIAvailable` is `GetSpec(index)->IsEverAvailable()`: `Assign` inserts
    /// both specs into their class, and counts for the user only the one that will be
    /// available, here the one with views in a game that is not being generated.
    #[test]
    #[allow(unsafe_code)] // Live stand-in specs that only the class and eligibility leaves receive.
    fn object_assign_counts_only_an_ever_available_spec_for_the_ui() {
        if crate::services_assert::isolate_test_check(
            "newgrf_class::tests::object_assign_counts_only_an_ever_available_spec_for_the_ui",
            record_assertion,
        ) {
            return;
        }
        // A temperate game that is not being generated, outside the editor.
        let landscape = Box::leak(Box::new(0_u8));
        let settings = crate::settings_type::SettingAddresses {
            landscape,
            ..crate::settings_type::SettingAddresses::NULL
        };
        let mut shared = crate::test_tables::SHARED;
        shared.settings = Box::leak(Box::new(settings));
        let shared: &'static crate::services::Services = Box::leak(Box::new(shared));
        let mut objects = crate::test_tables::OBJECTS;
        objects.shared = shared;
        objects.views = views;
        objects.climate = climate;
        objects.flags = flags;
        let objects: &'static crate::objects::ObjectServices = Box::leak(Box::new(objects));
        // SAFETY: The table lives for the process; `ObjectClass::InsertDefaults` reads none
        // of its leaves.
        unsafe { ObjectClass::reset_native(services(objects)) };
        let mut shown = StandIn {
            class_index: 1,
            views: 1,
        };
        let mut hidden = StandIn {
            class_index: 1,
            views: 0,
        };
        // SAFETY: Both specs are live through the test.
        unsafe {
            ObjectClass::assign((&raw mut hidden).cast());
            ObjectClass::assign((&raw mut shown).cast());
        }
        assert_eq!(*SET_INDEX.lock().unwrap(), [0, 1]);
        let class = ObjectClass::get(ObjectClassID::from_underlying(1));
        assert_eq!(class.get_spec_count(), 2);
        assert_eq!(class.get_ui_spec_count(), 1);
        assert_eq!(class.get_spec(1), (&raw const shown).cast());
        assert_eq!(ObjectClass::get_ui_class_count(), 1);
        assert_eq!(FAILED_ASSERTIONS.load(Ordering::Relaxed), 0);
    }
}
