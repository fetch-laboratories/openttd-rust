/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `OverrideManagerBase` of `newgrf_commons.cpp`, the `GetID` and `AddEntityID` of the
//! managers that override them, and the six managers of the game.
//!
//! Each manager is a process-wide static over fixed arrays of its own, built at compile time
//! with what the original's constructor leaves, so a C++ static initialiser may read it before
//! `main`. C++ reads the records in place through the generated declaration and the references
//! of `newgrf_commons.h`; the addresses never change. The game-state mutex serializes every
//! access. No reference to a manager is live across a `CheckValidNewID`, and every other entry
//! ends its references before it returns. An index into an array is in bounds as the
//! original's is.
use crate::airport::{AirportTypes, INVALID_AIRPORTTILE, NEW_AIRPORTTILE_OFFSET, NUM_AIRPORTTILES};
use crate::game_state::GameState;
use crate::house::{INVALID_HOUSE_ID, NEW_HOUSE_OFFSET, NUM_HOUSES};
use crate::industry_type::{IndustryGfx, IndustryType};
use crate::industrytype::NativeSpan;
use crate::object_type::ObjectType;
use crate::services_assert::native_assert;

crate::abi::shared_records! {
    fn abi_record;
    /// Maps an entity id stored on the map to a GRF file.
    /// Entities are objects used ingame (houses, industries, industry tiles) for which we need to
    /// correlate the ids from the grf files with the ones in the the savegames themselves.
    /// An array of `EntityIDMapping` structs is saved with the savegame so that those GRFs can be
    /// loaded in a different order, or removed safely. The index in the array is the entity's ID
    /// stored on the map.
    ///
    /// The substitute ID is the ID of an original entity that should be used instead if the GRF
    /// containing the new entity is not available.
    #[derive(Clone, Copy, Default)]
    "EntityIDMapping" ["override_manager"] => pub struct EntityIDMapping {
        /// The GRF ID of the file the entity belongs to
        pub grfid: u32,
        /// The entity ID within the GRF file
        pub entity_id: u16,
        /// The (original) entity ID to use if this GRF is not available
        pub substitute_id: u16,
    }
    /// `OverrideManagerBase`, over arrays the manager's static owns.
    "OverrideManagerBase" ["override_manager"] => pub struct OverrideManagerBase {
        /// The local ID that overrides each original entity.
        pub entity_overrides: NativeSpan<u16> => "std::span<uint16_t>",
        /// The GRF ID of each override.
        pub grfid_overrides: NativeSpan<u32> => "std::span<uint32_t>",
        /// what is the length of the original entity's array of specs
        pub max_offset: u16,
        /// what is the amount of entities, old and new summed
        pub max_entities: u16,
        /// ID used to detected invalid entities
        pub invalid_id: u16,
        /// The GRF entity of each ID.
        pub mappings: NativeSpan<EntityIDMapping> => "std::span<EntityIDMapping>",
    }
}

/// The arrays of one manager, as `OverrideManagerBase::OverrideManagerBase` leaves them.
struct Storage<const OFFSET: usize, const MAXIMUM: usize> {
    entity_overrides: GameState<[u16; OFFSET]>,
    grfid_overrides: GameState<[u32; OFFSET]>,
    mappings: GameState<[EntityIDMapping; MAXIMUM]>,
}
impl<const OFFSET: usize, const MAXIMUM: usize> Storage<OFFSET, MAXIMUM> {
    const fn new(invalid: u16) -> Self {
        const UNMAPPED: EntityIDMapping = EntityIDMapping {
            grfid: 0,
            entity_id: 0,
            substitute_id: 0,
        };
        Self {
            entity_overrides: GameState::new([invalid; OFFSET]),
            grfid_overrides: GameState::new([0; OFFSET]),
            mappings: GameState::new([UNMAPPED; MAXIMUM]),
        }
    }

    /// `OverrideManagerBase::OverrideManagerBase`: constructor of generic class. `OFFSET` is
    /// the end of original data for this entity, i.e. houses = 110; `MAXIMUM` the number of
    /// entities this manager can deal with, i.e. houses = 512; and `invalid` the ID used to
    /// identify an invalid entity id.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the uint16_t sizes of OverrideManagerBase, which each static widens to its array bounds"
    )]
    const fn manager(&'static self, invalid: u16) -> GameState<OverrideManagerBase> {
        GameState::new(OverrideManagerBase {
            entity_overrides: NativeSpan::of_mut(self.entity_overrides.get().cast(), OFFSET),
            grfid_overrides: NativeSpan::of_mut(self.grfid_overrides.get().cast(), OFFSET),
            max_offset: OFFSET as u16,
            max_entities: MAXIMUM as u16,
            invalid_id: invalid,
            mappings: NativeSpan::of_mut(self.mappings.get().cast(), MAXIMUM),
        })
    }
}

impl OverrideManagerBase {
    /// A manager over arrays the test leaks: `OverrideManagerBase::OverrideManagerBase`.
    #[cfg(test)]
    pub(crate) fn new(offset: u16, maximum: u16, invalid: u16) -> Self {
        fn array<T: Clone>(value: T, len: u16) -> NativeSpan<T> {
            let array = vec![value; usize::from(len)].leak();
            NativeSpan::of_mut(array.as_mut_ptr(), array.len())
        }
        Self {
            entity_overrides: array(invalid, offset),
            grfid_overrides: array(0, offset),
            max_offset: offset,
            max_entities: maximum,
            invalid_id: invalid,
            mappings: array(EntityIDMapping::default(), maximum),
        }
    }

    /// `max_offset`.
    pub(crate) fn max_offset(&self) -> u16 {
        self.max_offset
    }
    /// `max_entities`.
    pub(crate) fn max_entities(&self) -> u16 {
        self.max_entities
    }
    /// `invalid_id`.
    pub(crate) fn invalid_id(&self) -> u16 {
        self.invalid_id
    }
    /// `entity_overrides[i]`, for an `i` below `max_offset`.
    #[expect(
        unsafe_code,
        reason = "raw-pointer indexing matching the original arrays under the module's contract"
    )]
    pub(crate) fn entity_overrides(&self, i: u16) -> u16 {
        // SAFETY: The module's contract; `i` is in bounds, as the original's index is.
        unsafe { *self.entity_overrides.data.add(usize::from(i)) }
    }
    /// Store `entity_overrides[i]`, for an `i` below `max_offset`.
    #[expect(
        unsafe_code,
        reason = "raw-pointer indexing matching the original arrays under the module's contract"
    )]
    pub(crate) fn set_entity_overrides(&mut self, i: u16, local_id: u16) {
        // SAFETY: As for `entity_overrides`.
        unsafe { *self.entity_overrides.as_mut_ptr().add(usize::from(i)) = local_id };
    }
    /// `grfid_overrides[i]`, for an `i` below `max_offset`.
    #[expect(
        unsafe_code,
        reason = "raw-pointer indexing matching the original arrays under the module's contract"
    )]
    pub(crate) fn grfid_overrides(&self, i: u16) -> u32 {
        // SAFETY: As for `entity_overrides`.
        unsafe { *self.grfid_overrides.data.add(usize::from(i)) }
    }
    /// Store `grfid_overrides[i]`, for an `i` below `max_offset`.
    #[expect(
        unsafe_code,
        reason = "raw-pointer indexing matching the original arrays under the module's contract"
    )]
    pub(crate) fn set_grfid_overrides(&mut self, i: u16, grfid: u32) {
        // SAFETY: As for `entity_overrides`.
        unsafe { *self.grfid_overrides.as_mut_ptr().add(usize::from(i)) = grfid };
    }
    /// `&mappings[id]`, for an `id` below `max_entities`, whose fields a caller reads and
    /// writes in place.
    pub(crate) fn mappings(&mut self, id: u16) -> *mut EntityIDMapping {
        self.mappings.as_mut_ptr().wrapping_add(usize::from(id))
    }

    /// `OverrideManagerBase::CheckValidNewID`, which `HouseOverrideManager`,
    /// `IndustryOverrideManager` and `AirportOverrideManager` inherit.
    pub(crate) fn check_valid_new_id(_testid: u16) -> bool {
        true
    }

    /// `OverrideManagerBase::Add`: since the entity IDs defined by the GRF file does not
    /// necessarily correlate to those used by the game, the IDs used for overriding old
    /// entities must be translated when the entity spec is set. `local_id` is the ID in the
    /// grf file, `grfid` the ID of the grf file and `entity_type` the original entity type.
    #[expect(
        unsafe_code,
        reason = "raw-pointer indexing matching the original arrays under the module's contract"
    )]
    pub(crate) fn add(&mut self, local_id: u16, grfid: u32, entity_type: u32) {
        native_assert!(entity_type < u32::from(self.max_offset));
        let entity_type = entity_type as usize;
        let (entities, grfids) = (
            self.entity_overrides.as_mut_ptr(),
            self.grfid_overrides.as_mut_ptr(),
        );
        // SAFETY: The module's contract; the asserted `entity_type` is in bounds, and a build
        // without assertions indexes as the original's arrays do.
        unsafe {
            /* An override can be set only once */
            if *entities.add(entity_type) != self.invalid_id {
                return;
            }
            *entities.add(entity_type) = local_id;
            *grfids.add(entity_type) = grfid;
        }
    }

    /// `OverrideManagerBase::ResetMapping`: resets the mapping, which is used while
    /// initializing game.
    #[expect(
        unsafe_code,
        reason = "raw-pointer indexing matching the original arrays under the module's contract"
    )]
    pub(crate) fn reset_mapping(&mut self) {
        let mappings = self.mappings.as_mut_ptr();
        for id in 0..self.mappings.len {
            // SAFETY: The module's contract; `id` is in bounds.
            unsafe { *mappings.add(id) = EntityIDMapping::default() };
        }
    }

    /// `OverrideManagerBase::ResetOverride`: resets the override, which is used while
    /// initializing game.
    #[expect(
        unsafe_code,
        reason = "raw-pointer indexing matching the original arrays under the module's contract"
    )]
    pub(crate) fn reset_override(&mut self) {
        let (entities, grfids) = (
            self.entity_overrides.as_mut_ptr(),
            self.grfid_overrides.as_mut_ptr(),
        );
        for i in 0..self.entity_overrides.len {
            // SAFETY: The module's contract; `i` is in bounds.
            unsafe { *entities.add(i) = self.invalid_id };
        }
        for i in 0..self.grfid_overrides.len {
            // SAFETY: As above.
            unsafe { *grfids.add(i) = 0 };
        }
    }

    /// `OverrideManagerBase::GetID`: return the ID (if ever available) of a previously
    /// inserted entity. `grf_local_id` is the ID of this entity within the grfID and `grfid`
    /// the ID of the grf file. Returns the ID of the candidate, or the invalid flag item ID.
    #[expect(
        unsafe_code,
        reason = "raw-pointer indexing matching the original arrays under the module's contract"
    )]
    pub(crate) fn get_id(&self, grf_local_id: u16, grfid: u32) -> u16 {
        for id in 0..self.max_entities {
            let map = self.mappings.data.wrapping_add(usize::from(id));
            // SAFETY: The module's contract; `id` is below `max_entities`.
            if unsafe { (*map).entity_id } == grf_local_id && unsafe { (*map).grfid } == grfid {
                return id;
            }
        }

        self.invalid_id
    }

    /// `IndustryOverrideManager::GetID`: return the ID (if ever available) of a previously
    /// inserted entity. `grf_local_id` is the ID of this entity within the grfID and `grfid`
    /// the ID of the grf file. Returns the ID of the candidate, or the invalid flag item ID.
    pub(crate) fn industry_get_id(&self, grf_local_id: u16, grfid: u32) -> u16 {
        let id = self.get_id(grf_local_id, grfid);
        if id != self.invalid_id {
            return id;
        }

        /* No mapping found, try the overrides */
        for id in 0..self.max_offset {
            if self.entity_overrides(id) == grf_local_id && self.grfid_overrides(id) == grfid {
                return id;
            }
        }

        self.invalid_id
    }

    /// `OverrideManagerBase::GetGRFID`: gives the GRFID of the file the entity belongs to.
    #[expect(
        unsafe_code,
        reason = "raw-pointer indexing matching the original arrays under the module's contract"
    )]
    pub(crate) fn get_grfid(&self, entity_id: u16) -> u32 {
        // SAFETY: The module's contract; `entity_id` is below `max_entities`.
        unsafe { (*self.mappings.data.add(usize::from(entity_id))).grfid }
    }

    /// `OverrideManagerBase::GetSubstituteID`: gives the substitute of the entity, as
    /// specified by the grf file.
    #[expect(
        unsafe_code,
        reason = "raw-pointer indexing matching the original arrays under the module's contract"
    )]
    pub(crate) fn get_substitute_id(&self, entity_id: u16) -> u16 {
        // SAFETY: As for `get_grfid`.
        unsafe { (*self.mappings.data.add(usize::from(entity_id))).substitute_id }
    }
}

/// `OverrideManagerBase::AddEntityID`: reserves a place in the mapping array for an entity to
/// be installed. `grf_local_id` is an arbitrary id given by the grf's author, also known as
/// setid; `grfid` is the id of the grf file itself; `substitute_id` is the original entity
/// from which data is copied for the new one. `id` is the manager's `GetID(grf_local_id,
/// grfid)` and `check_valid_new_id` its `CheckValidNewID`. Returns the proper usable slot id,
/// or the invalid marker if none is found.
/// # Safety
/// `manager` is a live manager; no reference to it is live.
#[expect(
    unsafe_code,
    reason = "raw manager pointer access avoids holding references across CheckValidNewID"
)]
unsafe fn add_entity_id(
    manager: *mut OverrideManagerBase,
    grf_local_id: u16,
    grfid: u32,
    substitute_id: u16,
    id: u16,
    mut check_valid_new_id: impl FnMut(u16) -> bool,
) -> u16 {
    /* Look to see if this entity has already been added. This is done
     * separately from the loop below in case a GRF has been deleted, and there
     * are any gaps in the array.
     */
    // SAFETY: The caller's contract; each access below ends before the check runs.
    if id != unsafe { (*manager).invalid_id } {
        return id;
    }

    /* This entity hasn't been defined before, so give it an ID now. */
    // SAFETY: The caller's contract, for each access to the manager and its mapping below.
    let mut id = unsafe { (*manager).max_offset };
    // SAFETY: As above.
    while id < unsafe { (*manager).max_entities } {
        // SAFETY: As above; the reference ends before the check runs.
        let map = unsafe { (*manager).mappings(id) };

        // SAFETY: As above; no reference to the manager is live across the check.
        if check_valid_new_id(id)
            && unsafe { (*map).entity_id } == 0
            && unsafe { (*map).grfid } == 0
        {
            // SAFETY: As above.
            unsafe {
                (*map).entity_id = grf_local_id;
                (*map).grfid = grfid;
                (*map).substitute_id = substitute_id;
            }
            return id;
        }
        id += 1;
    }

    // SAFETY: As above.
    unsafe { (*manager).invalid_id }
}

/// `AddEntityID` of `_house_mngr`: `HouseOverrideManager` inherits
/// `OverrideManagerBase::AddEntityID`, `GetID` and `CheckValidNewID`.
/// # Safety
/// `manager` is a live manager; no reference to it is live.
#[expect(
    unsafe_code,
    reason = "raw manager pointer access under the caller's no-live-reference contract"
)]
pub(crate) unsafe fn house_add_entity_id(
    manager: *mut OverrideManagerBase,
    grf_local_id: u16,
    grfid: u32,
    substitute_id: u16,
) -> u16 {
    // SAFETY: The caller's contract.
    unsafe {
        let id = (*manager).get_id(grf_local_id, grfid);
        add_entity_id(
            manager,
            grf_local_id,
            grfid,
            substitute_id,
            id,
            OverrideManagerBase::check_valid_new_id,
        )
    }
}

/// `AddEntityID` of `_object_mngr`: `ObjectOverrideManager` inherits
/// `OverrideManagerBase::AddEntityID` and `GetID`, and its `CheckValidNewID` refuses ID 0xFF.
/// # Safety
/// `manager` is a live manager; no reference to it is live.
#[expect(
    unsafe_code,
    reason = "raw manager pointer access under the caller's no-live-reference contract"
)]
pub(crate) unsafe fn object_add_entity_id(
    manager: *mut OverrideManagerBase,
    grf_local_id: u16,
    grfid: u32,
    substitute_id: u16,
) -> u16 {
    // SAFETY: The caller's contract.
    unsafe {
        let id = (*manager).get_id(grf_local_id, grfid);
        add_entity_id(manager, grf_local_id, grfid, substitute_id, id, |testid| {
            testid != 0xFF
        })
    }
}

/// `AddEntityID` of `_airport_mngr`: `AirportOverrideManager` inherits
/// `OverrideManagerBase::AddEntityID`, `GetID` and `CheckValidNewID`.
/// # Safety
/// `manager` is a live manager; no reference to it is live.
#[expect(
    unsafe_code,
    reason = "raw manager pointer access under the caller's no-live-reference contract"
)]
pub(crate) unsafe fn airport_add_entity_id(
    manager: *mut OverrideManagerBase,
    grf_local_id: u16,
    grfid: u32,
    substitute_id: u16,
) -> u16 {
    // SAFETY: The caller's contract.
    unsafe {
        let id = (*manager).get_id(grf_local_id, grfid);
        add_entity_id(
            manager,
            grf_local_id,
            grfid,
            substitute_id,
            id,
            OverrideManagerBase::check_valid_new_id,
        )
    }
}

/// `AddEntityID` of `_airporttile_mngr`: `AirportTileOverrideManager` inherits
/// `OverrideManagerBase::AddEntityID` and `GetID`, with its own `CheckValidNewID`.
/// # Safety
/// `manager` is a live manager; no reference to it is live.
#[expect(
    unsafe_code,
    reason = "raw manager pointer access under the caller's no-live-reference contract"
)]
pub(crate) unsafe fn airport_tile_add_entity_id(
    manager: *mut OverrideManagerBase,
    grf_local_id: u16,
    grfid: u32,
    substitute_id: u16,
) -> u16 {
    // SAFETY: The caller's contract.
    unsafe {
        let id = (*manager).get_id(grf_local_id, grfid);
        add_entity_id(
            manager,
            grf_local_id,
            grfid,
            substitute_id,
            id,
            crate::newgrf_commons::airport_tile_check_valid_new_id,
        )
    }
}

/// `AddEntityID` of `_industile_mngr`: `IndustryTileOverrideManager` inherits
/// `OverrideManagerBase::AddEntityID` and `GetID`, with its own `CheckValidNewID`.
/// # Safety
/// `manager` is a live manager; no reference to it is live.
#[expect(
    unsafe_code,
    reason = "raw manager pointer access under the caller's no-live-reference contract"
)]
pub(crate) unsafe fn industry_tile_add_entity_id(
    manager: *mut OverrideManagerBase,
    grf_local_id: u16,
    grfid: u32,
    substitute_id: u16,
) -> u16 {
    // SAFETY: The caller's contract.
    unsafe {
        let id = (*manager).get_id(grf_local_id, grfid);
        add_entity_id(
            manager,
            grf_local_id,
            grfid,
            substitute_id,
            id,
            crate::newgrf_commons::industry_tile_check_valid_new_id,
        )
    }
}

static HOUSE_ARRAYS: Storage<{ NEW_HOUSE_OFFSET as usize }, { NUM_HOUSES as usize }> =
    Storage::new(INVALID_HOUSE_ID);
/// `_house_mngr`.
static HOUSE_MNGR: GameState<OverrideManagerBase> = HOUSE_ARRAYS.manager(INVALID_HOUSE_ID);

/* Since the industry IDs defined by the GRF file don't necessarily correlate
 * to those used by the game, the IDs used for overriding old industries must be
 * translated when the idustry spec is set. */
static INDUSTRY_ARRAYS: Storage<
    { IndustryType::NEW_INDUSTRYOFFSET.base() as usize },
    { IndustryType::NUM_INDUSTRYTYPES.base() as usize },
> = Storage::new(IndustryType::IT_INVALID.base() as u16);
/// `_industry_mngr`.
static INDUSTRY_MNGR: GameState<OverrideManagerBase> =
    INDUSTRY_ARRAYS.manager(IndustryType::IT_INVALID.base() as u16);

static INDUSTILE_ARRAYS: Storage<
    { IndustryGfx::NEW_INDUSTRYTILEOFFSET.base() as usize },
    { IndustryGfx::NUM_INDUSTRYTILES.base() as usize },
> = Storage::new(IndustryGfx::INVALID_INDUSTRYTILE.base());
/// `_industile_mngr`.
static INDUSTILE_MNGR: GameState<OverrideManagerBase> =
    INDUSTILE_ARRAYS.manager(IndustryGfx::INVALID_INDUSTRYTILE.base());

static AIRPORT_ARRAYS: Storage<
    { AirportTypes::NEW_AIRPORT_OFFSET.to_underlying() as usize },
    { AirportTypes::NUM_AIRPORTS.to_underlying() as usize },
> = Storage::new(AirportTypes::AT_INVALID.to_underlying() as u16);
/// `_airport_mngr`.
static AIRPORT_MNGR: GameState<OverrideManagerBase> =
    AIRPORT_ARRAYS.manager(AirportTypes::AT_INVALID.to_underlying() as u16);

static AIRPORTTILE_ARRAYS: Storage<
    { NEW_AIRPORTTILE_OFFSET as usize },
    { NUM_AIRPORTTILES as usize },
> = Storage::new(INVALID_AIRPORTTILE);
/// `_airporttile_mngr`.
static AIRPORTTILE_MNGR: GameState<OverrideManagerBase> =
    AIRPORTTILE_ARRAYS.manager(INVALID_AIRPORTTILE);

static OBJECT_ARRAYS: Storage<
    { ObjectType::NEW_OBJECT_OFFSET.base() as usize },
    { ObjectType::NUM_OBJECTS.base() as usize },
> = Storage::new(ObjectType::INVALID_OBJECT_TYPE.base());
/// `_object_mngr`.
static OBJECT_MNGR: GameState<OverrideManagerBase> =
    OBJECT_ARRAYS.manager(ObjectType::INVALID_OBJECT_TYPE.base());

/// `_house_mngr`.
pub(crate) fn house_mngr() -> *mut OverrideManagerBase {
    HOUSE_MNGR.get()
}
/// `_industry_mngr`.
pub(crate) fn industry_mngr() -> *mut OverrideManagerBase {
    INDUSTRY_MNGR.get()
}
/// `_industile_mngr`.
pub(crate) fn industile_mngr() -> *mut OverrideManagerBase {
    INDUSTILE_MNGR.get()
}
/// `_airport_mngr`.
pub(crate) fn airport_mngr() -> *mut OverrideManagerBase {
    AIRPORT_MNGR.get()
}
/// `_airporttile_mngr`.
pub(crate) fn airporttile_mngr() -> *mut OverrideManagerBase {
    AIRPORTTILE_MNGR.get()
}
/// `_object_mngr`.
pub(crate) fn object_mngr() -> *mut OverrideManagerBase {
    OBJECT_MNGR.get()
}
/// `_house_mngr`, for C++'s reference (`newgrf_commons.h`).
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_house_mngr() -> *mut OverrideManagerBase {
    house_mngr()
}
/// `_industry_mngr`, for C++'s reference (`newgrf_commons.h`).
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_industry_mngr() -> *mut OverrideManagerBase {
    industry_mngr()
}
/// `_industile_mngr`, for C++'s reference (`newgrf_commons.h`).
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_industile_mngr() -> *mut OverrideManagerBase {
    industile_mngr()
}
/// `_airport_mngr`, for C++'s reference (`newgrf_commons.h`).
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_airport_mngr() -> *mut OverrideManagerBase {
    airport_mngr()
}
/// `_airporttile_mngr`, for C++'s reference (`newgrf_commons.h`).
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_airporttile_mngr() -> *mut OverrideManagerBase {
    airporttile_mngr()
}
/// `_object_mngr`, for C++'s reference (`newgrf_commons.h`).
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_object_mngr() -> *mut OverrideManagerBase {
    object_mngr()
}
/// `OverrideManagerBase::Add`.
/// # Safety
/// `manager` is a live manager.
#[expect(unsafe_code, reason = "export operating on the manager C++ names")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_override_add(
    manager: *mut OverrideManagerBase,
    local_id: u16,
    grfid: u32,
    entity_type: u32,
) {
    // SAFETY: The caller's contract.
    unsafe { (*manager).add(local_id, grfid, entity_type) };
}
/// `OverrideManagerBase::ResetMapping`.
/// # Safety
/// `manager` is a live manager.
#[expect(unsafe_code, reason = "export operating on the manager C++ names")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_override_reset_mapping(manager: *mut OverrideManagerBase) {
    // SAFETY: The caller's contract.
    unsafe { (*manager).reset_mapping() };
}
/// `OverrideManagerBase::GetID`.
/// # Safety
/// `manager` is a live manager.
#[expect(unsafe_code, reason = "export operating on the manager C++ names")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_override_get(
    manager: *const OverrideManagerBase,
    grf_local_id: u16,
    grfid: u32,
) -> u16 {
    // SAFETY: The caller's contract.
    unsafe { (*manager).get_id(grf_local_id, grfid) }
}
/// `IndustryOverrideManager::GetID`.
/// # Safety
/// `manager` is a live manager.
#[expect(unsafe_code, reason = "export operating on the manager C++ names")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_industry_definition_id(
    manager: *const OverrideManagerBase,
    grf_local_id: u16,
    grfid: u32,
) -> u16 {
    // SAFETY: The caller's contract.
    unsafe { (*manager).industry_get_id(grf_local_id, grfid) }
}
/// The test fixture of the six managers: tests run on parallel threads, so every test that
/// reads or changes a manager holds [`fixture::Managers`], which starts from the constructed
/// managers and restores their previous contents when dropped.
#[cfg(test)]
pub(crate) mod fixture {
    use super::{EntityIDMapping, OverrideManagerBase};
    use std::sync::{Mutex, MutexGuard, PoisonError};

    static LOCK: Mutex<()> = Mutex::new(());

    type Saved = (Vec<u16>, Vec<u32>, Vec<EntityIDMapping>);

    /// The managers' previous contents, which come back on drop.
    pub(crate) struct Managers {
        saved: Vec<Saved>,
        _lock: MutexGuard<'static, ()>,
    }

    fn managers() -> [*mut OverrideManagerBase; 6] {
        [
            super::house_mngr(),
            super::industry_mngr(),
            super::industile_mngr(),
            super::airport_mngr(),
            super::airporttile_mngr(),
            super::object_mngr(),
        ]
    }

    #[expect(unsafe_code, reason = "the managers' arrays under the fixture's lock")]
    impl Managers {
        /// Reset every manager to what its constructor leaves.
        pub(crate) fn install() -> Self {
            let lock = LOCK.lock().unwrap_or_else(PoisonError::into_inner);
            let saved = managers()
                .map(|manager| {
                    // SAFETY: The lock serializes every test access to the managers.
                    unsafe {
                        let manager = &mut *manager;
                        let saved = (
                            manager.entity_overrides.as_slice().to_vec(),
                            manager.grfid_overrides.as_slice().to_vec(),
                            manager.mappings.as_slice().to_vec(),
                        );
                        manager.reset_mapping();
                        manager.reset_override();
                        saved
                    }
                })
                .into();
            Self { saved, _lock: lock }
        }
    }

    #[expect(unsafe_code, reason = "the managers' arrays under the fixture's lock")]
    impl Drop for Managers {
        fn drop(&mut self) {
            for (manager, (entities, grfids, mappings)) in managers().into_iter().zip(&self.saved) {
                // SAFETY: As in `install`; each copy has its array's length.
                unsafe {
                    let manager = &mut *manager;
                    manager
                        .entity_overrides
                        .as_mut_ptr()
                        .copy_from_nonoverlapping(entities.as_ptr(), entities.len());
                    manager
                        .grfid_overrides
                        .as_mut_ptr()
                        .copy_from_nonoverlapping(grfids.as_ptr(), grfids.len());
                    manager
                        .mappings
                        .as_mut_ptr()
                        .copy_from_nonoverlapping(mappings.as_ptr(), mappings.len());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    static FAILED_ASSERTIONS: AtomicU32 = AtomicU32::new(0);
    extern "C" fn record_assertion(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
        FAILED_ASSERTIONS.fetch_add(1, Ordering::Relaxed);
    }

    /// `OverrideManagerBase::Add` asserts `entity_type < max_offset` before its first read;
    /// an entity type of `max_offset` ends there, with no store.
    #[test]
    fn add_of_the_max_offset_ends_at_its_assertion() {
        if crate::services_assert::isolate_test_exit(
            "override_manager::tests::add_of_the_max_offset_ends_at_its_assertion",
        ) {
            return;
        }
        let mut manager = OverrideManagerBase::new(3, 10, 0xFF);
        manager.add(7, 123, 3);
        unreachable!("Add returned past its failed assertion");
    }

    /// `OverrideManagerBase::Add` of an original entity type stores the override once: an
    /// override can be set only once, so a second `Add` of the type changes nothing.
    #[test]
    fn add_stores_an_override_only_once() {
        if crate::services_assert::isolate_test_check(
            "override_manager::tests::add_stores_an_override_only_once",
            record_assertion,
        ) {
            return;
        }
        let mut manager = OverrideManagerBase::new(3, 10, 0xFF);
        manager.add(7, 123, 2);
        manager.add(8, 456, 2);
        assert_eq!(
            (manager.entity_overrides(2), manager.grfid_overrides(2)),
            (7, 123)
        );
        for i in 0..2 {
            assert_eq!(
                (manager.entity_overrides(i), manager.grfid_overrides(i)),
                (0xFF, 0)
            );
        }
        assert_eq!(FAILED_ASSERTIONS.load(Ordering::Relaxed), 0);
    }

    /// The resets and searches of `OverrideManagerBase` (`newgrf_commons.cpp`): `ResetMapping`
    /// clears the mappings and leaves the overrides `Add` made, and `ResetOverride` sets every
    /// override to the invalid ID and leaves the mappings. `IndustryOverrideManager::GetID`
    /// falls back to the overrides, which `OverrideManagerBase::GetID` does not search.
    #[test]
    #[expect(unsafe_code, reason = "the test's own manager")]
    fn resets_clear_one_table_and_the_industry_search_reads_both() {
        let mut manager = OverrideManagerBase::new(2, 6, 99);
        // SAFETY: The live manager; each ID is below its maximum.
        unsafe {
            *manager.mappings(2) = EntityIDMapping {
                grfid: 17,
                entity_id: 5,
                substitute_id: 1,
            };
            *manager.mappings(4) = EntityIDMapping {
                grfid: 17,
                entity_id: 6,
                substitute_id: 0,
            };
        }
        assert_eq!(
            (manager.get_grfid(2), manager.get_substitute_id(2)),
            (17, 1)
        );
        assert_eq!((manager.get_id(5, 17), manager.get_id(6, 17)), (2, 4));

        manager.add(5, 17, 0);
        manager.add(6, 18, 1);
        assert_eq!(manager.entity_overrides(0), 5);
        // A mapping comes before an override; only the industry search finds an override.
        assert_eq!(manager.industry_get_id(5, 17), 2);
        assert_eq!(
            (manager.get_id(6, 18), manager.industry_get_id(6, 18)),
            (99, 1)
        );

        manager.reset_override();
        for id in 0..2 {
            assert_eq!(
                (manager.entity_overrides(id), manager.grfid_overrides(id)),
                (99, 0)
            );
        }
        assert_eq!(
            (manager.get_id(5, 17), manager.industry_get_id(6, 18)),
            (2, 99)
        );

        manager.add(5, 17, 0);
        manager.reset_mapping();
        assert_eq!(manager.get_id(5, 17), 99);
        assert_eq!((manager.get_grfid(2), manager.get_substitute_id(2)), (0, 0));
        assert_eq!(
            (manager.entity_overrides(0), manager.grfid_overrides(0)),
            (5, 17)
        );
        assert_eq!(manager.industry_get_id(5, 17), 0);
    }

    /// `OverrideManagerBase::AddEntityID` returns the ID `GetID` found, and otherwise takes the
    /// first ID from the offset whose mapping is free and that `CheckValidNewID` accepts,
    /// storing the local ID, GRF ID and substitute there; with none left it returns the invalid
    /// ID. The industry tile manager's `CheckValidNewID` refuses the water tile, 0xFF.
    #[test]
    #[expect(unsafe_code, reason = "the test's own managers")]
    fn add_entity_id_reuses_skips_refused_ids_and_stores_the_mapping() {
        let mut manager = OverrideManagerBase::new(2, 6, 99);
        let m = &raw mut manager;
        let add = |local: u16, substitute: u16| {
            // SAFETY: `m` is the live manager and no reference to it is live during the call.
            unsafe {
                let id = (*m).get_id(local, 17);
                add_entity_id(
                    m,
                    local,
                    17,
                    substitute,
                    if local == 42 { 1 } else { id },
                    |id| id != 3,
                )
            }
        };
        assert_eq!(add(5, 1), 2);
        assert_eq!(add(6, 0), 4);
        assert_eq!(add(5, 0), 2);
        assert_eq!(add(42, 0), 1);
        assert_eq!(add(7, 0), 5);
        assert_eq!(add(8, 0), 99);
        // SAFETY: The live manager; ID 2 is below its maximum.
        let map = unsafe { &*manager.mappings(2) };
        assert_eq!((map.grfid, map.entity_id, map.substitute_id), (17, 5, 1));
        let mut water = OverrideManagerBase::new(254, 257, 512);
        // SAFETY: The live manager, no reference to which is live during the calls.
        let ids = unsafe {
            [
                industry_tile_add_entity_id(&raw mut water, 1, 17, 0),
                industry_tile_add_entity_id(&raw mut water, 2, 17, 0),
            ]
        };
        assert_eq!(ids, [254, 256]);
    }
}
