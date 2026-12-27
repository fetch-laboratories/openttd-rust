/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Functionality for `NewGRF` badges (`newgrf_badge.cpp`): the badge records, `_badges` and
//! the badge resolver.
//!
//! The badges are elements of `_badges.specs`, a vector Rust owns and C++ reads in place. A
//! badge pointer is live until the badges are reset or [`get_or_create_badge`] grows the
//! vector, which moves every badge: no caller keeps one across either, and every access is a
//! field-sized load or store through the pointer, with no Rust reference across a call. The
//! statics are reached under the game-state mutex, as every caller (the loader, the resolvers
//! and the windows) holds it.
use crate::flatset_type;
use crate::game_state::GameState;
use crate::industrytype::NativeVec;
use crate::newgrf::{GRFFile, GrfSpecFeature, GrfSpecFeatures};
use crate::newgrf_badge_type::{BadgeClassID, BadgeFlag, BadgeFlags, BadgeID};
use crate::newgrf_callbacks::CallbackID;
use crate::newgrf_specs::BadgeSpan;
use crate::newgrf_spritegroup::{
    ResolverClass, ResolverObject, ResolverScopes, ScopeClass, ScopeData, ScopeResolver,
    SpriteGroup, VarSpriteGroupScope,
};
use crate::raw_field::{read_field, record_accessors, write_field};
use crate::services_assert::native_assert;
use crate::stringfilter_type::StringFilter;
use crate::strings_func::get_string;
use crate::strings_type::StringID;
use crate::table::strings::STR_NULL;
use crate::timer_game_calendar::CalendarDate;
use std::cmp::Ordering;
use std::ptr::NonNull;

/// Separator to identify badge classes from a label.
const BADGE_CLASS_SEPARATOR: u8 = b'/';

crate::abi::shared_records! {
    fn abi_record;
    /// An entry of `VariableGRFFileProps<GrfSpecFeature>::spritegroups`, the original's
    /// `std::vector<std::pair<GrfSpecFeature, const SpriteGroup *>>`, kept sorted by feature.
    #[derive(Clone, Copy, Debug)]
    "OpenTTDBadgeSpriteGroup" ["newgrf_badge"] => pub struct BadgeSpriteGroup {
        /// The feature.
        pub first: GrfSpecFeature => "GrfSpecFeature",
        /// The sprite group of the feature.
        pub second: *const SpriteGroup => "const SpriteGroup *",
    }
    /// `VariableGRFFileProps<GrfSpecFeature>`: sprite information of a badge.
    #[derive(Debug)]
    "OpenTTDBadgeGRFProps" ["newgrf_badge"] => pub struct BadgeGRFProps {
        /// Id defined by the grf file for this entity.
        pub local_id: u16,
        /// Grfid that introduced this entity.
        pub grfid: u32,
        /// Grf file that introduced this entity.
        pub grffile: *const GRFFile => "const GRFFile *",
        /// The sprite groups, sorted by feature.
        pub spritegroups: NativeVec<BadgeSpriteGroup> => "RustVector<OpenTTDBadgeSpriteGroup>",
    }
    /// `Badge`.
    #[derive(Debug)]
    "Badge" ["newgrf_badge"] => pub struct Badge {
        /// Label of badge.
        pub label: NativeVec<u8> => "RustVector<uint8_t>",
        /// Index assigned to badge.
        pub index: BadgeID => "BadgeID",
        /// Index of class this badge belongs to.
        pub class_index: BadgeClassID => "BadgeClassID",
        /// Display flags
        pub flags: BadgeFlags => "BadgeFlags",
        /// Short name.
        pub name: StringID => "StringID",
        /// Bitmask of which features use this badge.
        pub features: GrfSpecFeatures => "GrfSpecFeatures",
        /// Sprite information.
        pub grf_prop: BadgeGRFProps => "OpenTTDBadgeGRFProps",
    }
    /// `PalSpriteID`, as `GetBadgeSprite` returns it to C++.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    "OpenTTDBadgeSprite" ["newgrf_badge"] => pub struct BadgeSprite {
        /// The sprite to draw, or 0.
        pub sprite: u32 => "SpriteID",
        /// The palette to draw it with.
        pub pal: u32 => "PaletteID",
    }
    /// `BadgeTextFilter`: the badges whose name matches a text. A C++ window reads it in place
    /// and frees it by an export.
    #[derive(Debug)]
    "OpenTTDBadgeTextFilter" ["newgrf_badge"] => pub struct BadgeTextFilter {
        /// The badges, sorted.
        pub badges: NativeVec<BadgeID> => "RustVector<BadgeID>",
    }
}

/// A `const Badge *` for the windows: a badge that is live until the badges are reset or another
/// one is created, which no window outlasts with one in its hand.
#[derive(Clone, Copy, Debug)]
pub struct BadgeRef(NonNull<Badge>);

impl BadgeRef {
    /// `GetBadge`: get a badge if it exists.
    #[must_use]
    pub fn get(index: BadgeID) -> Option<Self> {
        NonNull::new(get_badge(index)).map(Self)
    }

    /// `GetClassBadge`: get the badge for a badge class index, if it is present.
    #[must_use]
    pub fn get_class_badge(class_index: BadgeClassID) -> Option<Self> {
        NonNull::new(get_class_badge(class_index)).map(Self)
    }

    /// `*GetClassBadge(class_index)`, of a class that a badge or a list names.
    ///
    /// # Panics
    /// There is no such class.
    #[must_use]
    pub fn of_class(class_index: BadgeClassID) -> Self {
        Self::get_class_badge(class_index).expect("every class has its badge")
    }

    /// The address of the badge.
    const fn as_ptr(self) -> *const Badge {
        self.0.as_ptr()
    }

    record_accessors! {
        self => self.0.as_ptr();
        /// Index assigned to badge.
        @public get index: BadgeID;
        /// Index of class this badge belongs to.
        @public get class_index: BadgeClassID;
        /// Display flags
        @public get flags: BadgeFlags;
        /// Short name.
        @public get name: StringID;
        /// Bitmask of which features use this badge.
        @public get features: GrfSpecFeatures;
    }

    /// Run `f` on the label of the badge. `f` creates no badge.
    #[expect(unsafe_code, reason = "a borrow of the live badge's label")]
    pub(crate) fn with_label<R>(self, f: impl FnOnce(&[u8]) -> R) -> R {
        // SAFETY: The module's contract: the badge is live, and so is its label during `f`.
        f(unsafe { &(*self.as_ptr()).label }.as_slice())
    }

    /// The order of the labels of two badges.
    pub(crate) fn cmp_label(self, other: Self) -> Ordering {
        self.with_label(|a| other.with_label(|b| a.cmp(b)))
    }
}

impl Badge {
    /// `Badge(label, index, class_index)`.
    fn new(label: &[u8], index: BadgeID, class_index: BadgeClassID) -> Self {
        Self {
            label: NativeVec::from_vec(label.to_vec()),
            index,
            class_index,
            flags: BadgeFlags::EMPTY,
            name: StringID::from_base(0),
            features: GrfSpecFeatures::EMPTY,
            grf_prop: BadgeGRFProps {
                local_id: 0,
                grfid: 0,
                grffile: std::ptr::null(),
                spritegroups: NativeVec::new(),
            },
        }
    }
}

impl crate::newgrf_commons::VariableGRFFilePropsEntry for BadgeSpriteGroup {
    type Key = GrfSpecFeature;
    fn key(self) -> GrfSpecFeature {
        self.first
    }
    fn group(self) -> *const SpriteGroup {
        self.second
    }
    fn new(key: GrfSpecFeature, group: *const SpriteGroup) -> Self {
        Self {
            first: key,
            second: group,
        }
    }
}

impl BadgeGRFProps {
    /// `badge->grf_prop`: the address of the props of the live badge `badge`.
    #[expect(unsafe_code, reason = "the address of a member of the live badge")]
    pub(crate) fn of(badge: *mut Badge) -> *mut Self {
        // SAFETY: The module's contract: the badge is live; this takes its member's address
        // and reads nothing.
        unsafe { std::ptr::addr_of_mut!((*badge).grf_prop) }
    }

    /// `VariableGRFFileProps::GetSpriteGroup` of the live props at `props`.
    #[expect(
        unsafe_code,
        reason = "a borrow of the live props' vector for one lookup"
    )]
    fn get_sprite_group(props: *const Self, feature: GrfSpecFeature) -> *const SpriteGroup {
        // SAFETY: The module's contract; the borrow ends with the lookup, which makes no call.
        let spritegroups = unsafe { &*std::ptr::addr_of!((*props).spritegroups) };
        crate::newgrf_commons::variable_props_get_sprite_group(spritegroups.as_slice(), feature)
    }

    /// `VariableGRFFileProps::SetSpriteGroup` of the live props at `props`.
    #[expect(unsafe_code, reason = "the live props' vector, edited in place")]
    pub(crate) fn set_sprite_group(
        props: *mut Self,
        feature: GrfSpecFeature,
        group: *const SpriteGroup,
    ) {
        // SAFETY: The module's contract; nothing else borrows the vector during the edit,
        // which makes no call.
        unsafe { &mut *std::ptr::addr_of_mut!((*props).spritegroups) }.edit(|spritegroups| {
            crate::newgrf_commons::variable_props_set_sprite_group(spritegroups, feature, group);
        });
    }

    /// `GRFFilePropsBase::SetGRFFile`: set the `NewGRF` file, and its grfid, associated with
    /// the props at `props`.
    #[expect(unsafe_code, reason = "the addresses of the live props' members")]
    pub(crate) fn set_grf_file(props: *mut Self, grffile: *const GRFFile) {
        // SAFETY: The module's contract: the props and the loader's file are live, and
        // nothing else borrows the props.
        unsafe {
            crate::newgrf_commons::set_grf_file(
                &raw mut (*props).grffile,
                &raw mut (*props).grfid,
                grffile,
            );
        }
    }
}

/// `_badges.classes`: list of known badge classes.
static CLASSES: GameState<NativeVec<BadgeID>> = GameState::new(NativeVec::new());
/// `_badges.specs`: list of known badges.
static SPECS: GameState<NativeVec<Badge>> = GameState::new(NativeVec::new());

/// The base and length of `_badges.specs`.
#[expect(unsafe_code, reason = "reads the serialized vector's base and length")]
fn specs() -> (*mut Badge, usize) {
    // SAFETY: The module's contract; the borrow ends with this statement.
    let specs = unsafe { &mut *SPECS.get() };
    (specs.as_mut_ptr(), specs.len())
}

/// `GetBadges().size()`.
pub(crate) fn badges_size() -> usize {
    specs().1
}

/// `&_badges.specs[index]`, for an `index` below [`badges_size`].
fn badge_at(index: usize) -> *mut Badge {
    specs().0.wrapping_add(index)
}

/// `std::ranges::find(_badges.specs, label, &Badge::label)`: the index of the badge with
/// `label`, or the vector's size.
#[expect(
    unsafe_code,
    reason = "a borrow of each live badge's label for one comparison"
)]
fn find_badge(label: &[u8]) -> usize {
    let (base, len) = specs();
    for index in 0..len {
        // SAFETY: The badge is live; the borrow ends with the comparison, which makes no call.
        if unsafe { (*std::ptr::addr_of!((*base.add(index)).label)).as_slice() } == label {
            return index;
        }
    }
    len
}

/// `GetOrCreateBadgeClass`: assign a `BadgeClassID` to the given badge `index`, new or
/// existing.
#[expect(unsafe_code, reason = "the serialized class vector")]
#[expect(
    clippy::cast_possible_truncation,
    reason = "static_cast<BadgeClassID>(std::distance(...)), the uint32_t ID"
)]
fn get_or_create_badge_class(index: BadgeID) -> BadgeClassID {
    // SAFETY: The module's contract; the borrow ends with this body, which makes no call.
    let classes = unsafe { &mut *CLASSES.get() };
    let it = if let Some(it) = classes.as_slice().iter().position(|&c| c == index) {
        it
    } else {
        let it = classes.len();
        classes.insert(it, index);
        it
    };
    BadgeClassID::from_base(it as u32)
}

/// `ResetBadges`: reset badges to the default state.
#[expect(unsafe_code, reason = "the serialized vectors")]
pub(crate) fn reset_badges() {
    // `_badges = {}`: the classes are assigned before the specs, in declaration order.
    // SAFETY: The module's contract; no badge pointer outlives a reset.
    unsafe {
        *CLASSES.get() = NativeVec::new();
        *SPECS.get() = NativeVec::new();
    }
}

/// `GetOrCreateBadge`: register a badge label and return its badge. The badge is live until
/// the next call that can create a badge: the call may grow `_badges.specs` and move every
/// badge.
#[expect(unsafe_code, reason = "the serialized badge vector")]
#[expect(
    clippy::cast_possible_truncation,
    reason = "BadgeID(std::distance(...)), the uint32_t ID"
)]
pub(crate) fn get_or_create_badge(label: &[u8]) -> *mut Badge {
    // Check if the label exists.
    let mut it = find_badge(label);
    if it != badges_size() {
        return badge_at(it);
    }

    // Extract class.
    let sep = label.iter().position(|&c| c == BADGE_CLASS_SEPARATOR);
    let mut class_index = None;
    if let Some(sep) = sep {
        // There is a separator, find (and create if necessary) the class label.
        class_index = Some(read_field!(get_or_create_badge(&label[..sep]), class_index));
        it = badges_size();
    }

    let index = BadgeID::from_base(it as u32);
    let class_index = match class_index {
        Some(class_index) => class_index,
        // There is no separator, so this badge is a class badge.
        None => get_or_create_badge_class(index),
    };

    // SAFETY: The module's contract; the borrow ends with the insertion, which makes no call.
    let specs = unsafe { &mut *SPECS.get() };
    specs.insert(it, Badge::new(label, index, class_index));
    badge_at(it)
}

/// `GetBadge`: get a badge if it exists, or null. The original's callers that found the index
/// in a file's badge map dereference the result untested.
pub(crate) fn get_badge(index: BadgeID) -> *mut Badge {
    if index.base() as usize >= badges_size() {
        return std::ptr::null_mut();
    }
    badge_at(index.base() as usize)
}

/// `GetBadgeByLabel`: get a badge by label if it exists, or null.
pub(crate) fn get_badge_by_label(label: &[u8]) -> *mut Badge {
    let it = find_badge(label);
    if it == badges_size() {
        return std::ptr::null_mut();
    }
    badge_at(it)
}

/// `GetClassBadge`: get the badge for a badge class index, or null if not present.
#[expect(unsafe_code, reason = "a load from the serialized class vector")]
pub(crate) fn get_class_badge(class_index: BadgeClassID) -> *mut Badge {
    // SAFETY: The module's contract; the borrow ends with the load.
    let classes = unsafe { &*CLASSES.get() };
    if class_index.base() as usize >= classes.len() {
        return std::ptr::null_mut();
    }
    get_badge(classes.as_slice()[class_index.base() as usize])
}

/// `GetBadges`: the known badges, each found when it is reached.
pub fn badges() -> impl Iterator<Item = BadgeRef> {
    let badge = |index| (index < badges_size()).then(|| badge_at(index));
    (0..).map_while(move |index| badge(index).and_then(NonNull::new).map(BadgeRef))
}

/// `GetClassBadges`: the badge of each known class, found when it is reached.
pub(crate) fn class_badges() -> impl Iterator<Item = BadgeRef> {
    (0..).map_while(|index| BadgeRef::get_class_badge(BadgeClassID::from_base(index)))
}

/// `UsedBadgeClasses`: create a list of used badge classes for a feature.
#[must_use]
pub fn used_badge_classes(feature: GrfSpecFeature) -> Vec<BadgeClassID> {
    let mut classes: Vec<_> = class_badges()
        .filter(|class_badge| class_badge.features().test(feature))
        .collect();
    classes.sort_by(|&a, &b| a.cmp_label(b));
    classes.into_iter().map(BadgeRef::class_index).collect()
}

impl BadgeTextFilter {
    /// Construct a badge text filter for a feature.
    #[must_use]
    pub fn new(filter: &mut StringFilter, feature: GrfSpecFeature) -> Self {
        let mut matching = Vec::new();

        /* Do not filter if the filter text box is empty */
        if !filter.is_empty() {
            /* Pre-build list of badges that match by string. */
            for badge in badges() {
                if badge.name() == STR_NULL {
                    continue;
                }
                if !badge.features().test(feature) {
                    continue;
                }

                filter.reset_state();
                filter.add_line(&get_string(badge.name(), []));
                if !filter.get_state() {
                    continue;
                }

                flatset_type::insert(&mut matching, badge.index());
            }
        }

        Self {
            badges: NativeVec::from_vec(matching),
        }
    }

    /// `Filter`: test if any of the given badges matches the filtered badge list.
    #[must_use]
    pub fn filter(&self, badges: BadgeSpan) -> bool {
        let mut badges = badges.iter();
        badges.any(|badge| flatset_type::contains(&self.badges, &badge))
    }
}

/// `GetBadgeVariableResult`: the result of variable 0x7A, whether `badges` holds the badge
/// `grffile`'s badge list maps `parameter` to, or `UINT_MAX` past the list.
pub(crate) fn get_badge_variable_result(
    grffile: crate::newgrf::GRFFileRef<'_>,
    badges: &[BadgeID],
    parameter: u32,
) -> u32 {
    let parameter = parameter as usize;
    if parameter >= grffile.badge_list_size() {
        return u32::MAX;
    }
    let index = grffile.badge_list(parameter);
    u32::from(badges.contains(&index))
}

/// `MarkBadgeSeen`: mark a badge as seen (used) by a feature.
#[expect(unsafe_code, reason = "field-sized accesses of the live badge")]
pub(crate) fn mark_badge_seen(index: BadgeID, feature: GrfSpecFeature) {
    let b = get_badge(index);
    native_assert!(!b.is_null());
    let mut features = read_field!(b, features);
    features.set(feature);
    write_field!(b, features, features);
}

/// `AppendCopyableBadgeList`: append copyable badges from `src` onto `dst`, the list of
/// feature `feature`. Badges must exist and be marked with the Copy flag.
#[expect(unsafe_code, reason = "field-sized accesses of the live badges")]
pub(crate) fn append_copyable_badge_list(
    dst: &mut Vec<BadgeID>,
    src: &[BadgeID],
    feature: GrfSpecFeature,
) {
    for &index in src {
        // Is badge already present?
        if dst.contains(&index) {
            continue;
        }

        // Is badge copyable?
        let badge = get_badge(index);
        if badge.is_null() {
            continue;
        }
        if !read_field!(badge, flags).test(BadgeFlag::Copy) {
            continue;
        }

        dst.push(index);
        let mut features = read_field!(badge, features);
        features.set(feature);
        write_field!(badge, features, features);
    }
}

/// `ApplyBadgeFeaturesToClassBadges`: apply features from all badges to their badge classes.
#[expect(unsafe_code, reason = "field-sized accesses of the live badges")]
pub(crate) fn apply_badge_features_to_class_badges() {
    for index in 0..badges_size() {
        let badge = badge_at(index);
        let class_badge = get_class_badge(read_field!(badge, class_index));
        native_assert!(!class_badge.is_null());
        let mut features = read_field!(class_badge, features);
        features.set_all(read_field!(badge, features));
        write_field!(class_badge, features, features);
        if read_field!(badge, name) != STR_NULL {
            let flags = read_field!(class_badge, flags);
            write_field!(
                class_badge,
                flags,
                flags.with(BadgeFlags::from_element(BadgeFlag::HasText))
            );
        }
    }
}

/// `BadgeScopeResolver`: resolver for a badge scope. It holds the badge's index: a callback
/// chain cannot create a badge, but the index needs no argument about it.
#[derive(Debug)]
pub struct BadgeScopeResolver {
    /// The badge to resolve.
    index: BadgeID,
    /// Introduction date of entity.
    introduction_date: Option<CalendarDate>,
}

/// `BadgeScopeResolver::GetVariable`.
///
/// # Safety
/// `scope` is the evaluating object's live scope state, and `available` is writable.
#[expect(unsafe_code, reason = "the evaluating object's scope state and flag")]
#[expect(
    clippy::cast_sign_loss,
    reason = "the uint32_t result of the int32_t date's base"
)]
pub(crate) unsafe fn get_variable(
    scope: *const BadgeScopeResolver,
    variable: u8,
    available: *mut bool,
) -> u32 {
    if variable == 0x40 {
        // SAFETY: The caller's contract.
        if let Some(date) = unsafe { (*scope).introduction_date } {
            return date.base() as u32;
        }
        return crate::timer_game_common::calendar_date().base() as u32;
    }

    // SAFETY: The caller's contract.
    unsafe { available.write(false) };
    u32::MAX
}

/// `BadgeResolverObject::GetScope`: the self scope for `VSG_SCOPE_SELF`, and the base class's
/// scope for the others.
pub(crate) fn get_scope(
    scope: VarSpriteGroupScope,
    self_scope: ScopeResolver,
    default_scope: ScopeResolver,
) -> ScopeResolver {
    if scope == VarSpriteGroupScope::VSG_SCOPE_SELF {
        self_scope
    } else {
        default_scope
    }
}

/// `BadgeResolverObject::GetDebugID`: the index of the badge of the scope `scope`.
///
/// # Safety
/// As [`get_variable`].
#[expect(unsafe_code, reason = "the evaluating object's scope state")]
pub(crate) unsafe fn get_debug_id(scope: *const BadgeScopeResolver) -> u32 {
    // SAFETY: The caller's contract.
    unsafe { (*scope).index }.base()
}

/// `BadgeResolverObject`: resolver of badges.
struct BadgeResolverObject {
    /// The base resolver.
    base: ResolverObject,
    /// The self scope's state.
    self_scope: BadgeScopeResolver,
}

impl BadgeResolverObject {
    /// Constructor of the badge resolver: `badge` is the badge being resolved, `feature` the
    /// GRF feature being used and `introduction_date` the optional introduction date of the
    /// entity, with the original's default callback and parameters.
    #[expect(
        unsafe_code,
        reason = "field-sized loads of the live badge and its props' address"
    )]
    fn new(
        badge: *const Badge,
        feature: GrfSpecFeature,
        introduction_date: Option<CalendarDate>,
    ) -> Self {
        let base = ResolverObject::new(
            read_field!(badge, grf_prop.grffile),
            CallbackID::CBID_NO_CALLBACK,
            0,
            0,
        );
        let mut object = Self {
            base,
            self_scope: BadgeScopeResolver {
                index: read_field!(badge, index),
                introduction_date,
            },
        };
        native_assert!(feature <= GrfSpecFeature::GSF_END);
        // SAFETY: The module's contract: the badge is live; this takes its member's address.
        let props = unsafe { std::ptr::addr_of!((*badge).grf_prop) };
        object.base.root_spritegroup = crate::newgrf_commons::get_first_sprite_group_of(
            [feature, GrfSpecFeature::GSF_DEFAULT],
            |key| BadgeGRFProps::get_sprite_group(props, key),
        );
        object
    }

    /// The base record, with the scopes of a badge object bound.
    fn bind(&mut self) -> *mut ResolverObject {
        let mut scopes = ResolverScopes::of(ResolverClass::BADGE, std::ptr::null_mut());
        scopes.self_scope = ScopeResolver::new(
            ScopeClass::BADGE,
            ScopeData {
                badge: &raw const self.self_scope,
            },
        );
        self.base.scopes = scopes;
        &raw mut self.base
    }
}

/// `GetBadgeSprite`: get sprite for the given badge, from `feature`'s sprite group, with the
/// item's `introduction_date` if it has one.
///
/// `remap` is the palette remap to use if the flag is company-coloured. The sprite is 0 if not
/// available.
#[expect(unsafe_code, reason = "the frame's own record")]
#[must_use]
pub fn get_badge_sprite(
    shared: &crate::services::Services,
    badge: BadgeRef,
    feature: GrfSpecFeature,
    introduction_date: Option<CalendarDate>,
    remap: crate::gfx_type::PaletteID,
) -> BadgeSprite {
    let s = shared.sprite_groups();
    let mut object = BadgeResolverObject::new(badge.as_ptr(), feature, introduction_date);
    let ro = object.bind();
    // SAFETY: The record is this frame's, and the badge's file and groups are live.
    let group = unsafe { ResolverObject::resolve_result_sprite_group(s, ro) };
    if group.is_null() || crate::newgrf_spritegroup::result_num_sprites(group) == 0 {
        return BadgeSprite {
            sprite: 0,
            pal: crate::sprites::PAL_NONE,
        };
    }

    let pal = if badge.flags().test(BadgeFlag::UseCompanyColour) {
        remap
    } else {
        crate::sprites::PAL_NONE
    };

    BadgeSprite {
        sprite: crate::newgrf_spritegroup::result_sprite(group),
        pal,
    }
}

/// `GetBadgeSprite`, for the facade the badge windows call. `has_date` says whether the item
/// has an introduction date, `date`.
///
/// # Safety
/// `shared` is the shared table and `badge` a live badge.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_badge_sprite(
    shared: *const crate::services::Services,
    badge: *const Badge,
    feature: u8,
    has_date: u8,
    date: i32,
    remap: u32,
) -> BadgeSprite {
    get_badge_sprite(
        // SAFETY: The caller's contract.
        unsafe { &*shared },
        BadgeRef(NonNull::new(badge.cast_mut()).expect("C++ passes a badge")),
        GrfSpecFeature::from_underlying(feature),
        (has_date != 0).then(|| CalendarDate::from_base(date)),
        remap,
    )
}

/// `BadgeTextFilter::BadgeTextFilter(filter, feature)`, of a record that holds nothing.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_badge_text_filter_make(
    text_filter: &mut BadgeTextFilter,
    filter: &mut StringFilter,
    feature: GrfSpecFeature,
) {
    *text_filter = BadgeTextFilter::new(filter, feature);
}

/// `~BadgeTextFilter`: free the list.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_badge_text_filter_destroy(text_filter: &mut BadgeTextFilter) {
    text_filter.badges = NativeVec::new();
}

/// `BadgeTextFilter::Filter`.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_badge_text_filter_filter(
    text_filter: &BadgeTextFilter,
    badges: BadgeSpan,
) -> u8 {
    text_filter.filter(badges).into()
}

/// `&_badges.specs`, which C++ reads in place.
#[expect(unsafe_code, reason = "export of the process-wide vector's address")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_badge_specs() -> *mut NativeVec<Badge> {
    SPECS.get()
}

/// `&_badges.classes`, which C++ reads in place.
#[expect(unsafe_code, reason = "export of the process-wide vector's address")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_badge_classes() -> *mut NativeVec<BadgeID> {
    CLASSES.get()
}

/// `GetOrCreateBadge(label).index`, for the fixtures that create badges (#736).
///
/// # Safety
/// `label` holds `size` live bytes.
#[expect(unsafe_code, reason = "export over the caller's bytes")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_badge_get_or_create(label: *const u8, size: usize) -> u32 {
    let label = if size == 0 {
        &[][..]
    } else {
        // SAFETY: The caller's contract.
        unsafe { std::slice::from_raw_parts(label, size) }
    };
    read_field!(get_or_create_badge(label), index).base()
}

/// Test support: the badges a test fills.
#[cfg(test)]
pub(crate) mod testing {
    use super::{badge_at, badges_size, get_or_create_badge, reset_badges};
    use crate::newgrf::GrfSpecFeatures;
    use crate::raw_field::read_field;

    /// Reset the badges and create `count` class badges, labelled by their index in decimal,
    /// so that badge `i` has index `i`.
    pub(crate) fn fill(count: u32) {
        reset_badges();
        for i in 0..count {
            get_or_create_badge(i.to_string().as_bytes());
        }
    }

    /// The index and features of each badge used by a feature, in index order.
    #[expect(unsafe_code, reason = "field-sized loads of the test's live badges")]
    pub(crate) fn seen() -> Vec<(u32, GrfSpecFeatures)> {
        (0..badges_size())
            .map(badge_at)
            .filter(|&b| read_field!(b, features) != GrfSpecFeatures::EMPTY)
            .map(|b| (read_field!(b, index).base(), read_field!(b, features)))
            .collect()
    }
}

#[cfg(test)]
mod tests;
