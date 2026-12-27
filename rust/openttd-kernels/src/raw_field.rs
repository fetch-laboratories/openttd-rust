/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Raw field access for records that C++ also views. A using module states once that its
//! record pointers are live and serialized for the access; each access copies one field
//! and creates no reference.

/// Copy the field at `path` (such as `old[i].income`) of the record `$ptr` points to.
macro_rules! read_field {
    ($ptr:expr, $($field:ident $([$index:expr])*).+) => {
        // SAFETY: The using module's contract keeps the record live and serialized; the
        // read copies one field and creates no reference.
        unsafe { ::std::ptr::addr_of!((*$ptr).$($field $([$index])*).+).read() }
    };
}
/// Evaluate `$value`, then store it in the field at `path`, in assignment order. The old
/// value is overwritten, not dropped.
macro_rules! write_field {
    ($ptr:expr, $($field:ident $([$index:expr])*).+, $value:expr) => {{
        let value = $value;
        // SAFETY: The using module's contract keeps the record live, serialized and
        // writable; the store creates no reference.
        unsafe { ::std::ptr::addr_of_mut!((*$ptr).$($field $([$index])*).+).write(value) }
    }};
}
/// A reader and a store per named record field, each named after the original member and each
/// one field-sized load or store in place at the caller's observation point. Every plain field
/// accessor is a row here; one with logic of its own is a function beside the rows.
///
/// The first line gives the record. In a handle type's `impl` it names the receiver and the
/// pointer the handle holds; among a module's functions, the parameter and its record type:
///
/// ```ignore
/// impl EngineRef {
///     record_accessors! {
///         self => self.0.as_ptr();
///         /// `Engine::flags`: flags of the engine.
///         both flags, set_flags: EngineFlags as base;
///     }
/// }
/// record_accessors! {
///     st: BaseStation => st, members;
///     get index: StationID;
/// }
/// ```
///
/// A path after the pointer (`members`, `members.airport`) leads to the fields. A row is `get`
/// for a field Rust only reads, `set` for one it only stores, or `both`, and is `pub(crate)`
/// unless `@private` or `@public` precedes it, the latter for `gui_api.rs`. `as base` and
/// `as underlying` convert between the accessor's type and the integer the record stores. Doc
/// lines go to the reader, or to a `set` row's store.
macro_rules! record_accessors {
    (@rows $get:tt $set:tt $ptr:expr, $prefix:tt;
        $($(#[$doc:meta])* $(@$scope:ident)? $kind:ident $field:ident $(, $setter:ident)?:
            $type:ty $(as $conversion:ident)?;)*
    ) => {
        $($crate::raw_field::record_accessors!(
            @$kind [$($scope)?] [$(#[$doc])*] $get $set $ptr, $prefix
            $field $(, $setter)?: $type, [$($conversion)?]
        );)*
    };
    (@from [] $type:ty, $stored:expr) => { $stored };
    (@from [base] $type:ty, $stored:expr) => { <$type>::from_base($stored) };
    (@from [underlying] $type:ty, $stored:expr) => { <$type>::from_underlying($stored) };
    (@to [] $value:expr) => { $value };
    (@to [base] $value:expr) => { $value.base() };
    (@to [underlying] $value:expr) => { $value.to_underlying() };
    // A row's visibility: `pub(crate)`, or what `@public` or `@private` says.
    (@$kind:ident [] $($rest:tt)*) => {
        $crate::raw_field::record_accessors!(@$kind {pub(crate)} $($rest)*);
    };
    (@$kind:ident [public] $($rest:tt)*) => {
        $crate::raw_field::record_accessors!(@$kind {pub} $($rest)*);
    };
    (@$kind:ident [private] $($rest:tt)*) => {
        $crate::raw_field::record_accessors!(@$kind {} $($rest)*);
    };
    (@both $vis:tt $doc:tt $get:tt $set:tt $ptr:expr, $prefix:tt
        $field:ident, $setter:ident: $type:ty, $conversion:tt
    ) => {
        $crate::raw_field::record_accessors!(
            @get $vis $doc $get $set $ptr, $prefix $field: $type, $conversion
        );
        $crate::raw_field::record_accessors!(
            @set $vis [#[doc = concat!("Store `", stringify!($field), "`.")]] $get $set
            $ptr, $prefix $field, $setter: $type, $conversion
        );
    };
    (@get {$($vis:tt)*} [$($doc:tt)*] ($($record:tt)*) $set:tt $ptr:expr, [$($prefix:tt)*]
        $field:ident: $type:ty, $conversion:tt
    ) => {
        $($doc)*
        #[inline]
        #[expect(
            unsafe_code,
            reason = "a field-sized load of the live record, under the using module's contract"
        )]
        $($vis)* fn $field($($record)*) -> $type {
            $crate::raw_field::record_accessors!(
                @from $conversion $type,
                $crate::raw_field::read_field!($ptr, $($prefix)* $field)
            )
        }
    };
    (@set {$($vis:tt)*} [$($doc:tt)*] $get:tt ($($record:tt)*) $ptr:expr, [$($prefix:tt)*]
        $field:ident, $setter:ident: $type:ty, $conversion:tt
    ) => {
        $($doc)*
        #[inline]
        #[expect(
            unsafe_code,
            reason = "a field-sized store to the live record, under the using module's contract"
        )]
        $($vis)* fn $setter($($record)*, value: $type) {
            $crate::raw_field::write_field!(
                $ptr,
                $($prefix)* $field,
                $crate::raw_field::record_accessors!(@to $conversion value)
            );
        }
    };
    ($self:ident => $ptr:expr $(, $($prefix:ident).+)?; $($rows:tt)*) => {
        $crate::raw_field::record_accessors!(
            @rows ($self) ($self) $ptr, [$($($prefix .)+)?]; $($rows)*
        );
    };
    ($record:ident: $type:ty => $ptr:expr $(, $($prefix:ident).+)?; $($rows:tt)*) => {
        $crate::raw_field::record_accessors!(
            @rows ($record: *const $type) ($record: *mut $type) $ptr,
            [$($($prefix .)+)?]; $($rows)*
        );
    };
}
pub(crate) use {read_field, record_accessors, write_field};
