/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Layout declarations drive Rust metadata and generated native probes/visitors.
//! Each component invokes `layouts!`, `shared_records!` or `service_table!` in its own module;
//! no file lists them.

macro_rules! layouts {
    (fn $function:ident; $( $cpp:literal [$group:literal] => $type:ty {
        $($field:tt $(=> $alias:ident)?),* $(,)?
    } $(width $width:ident : $width_type:ty)?; )*) => {
        pub(crate) fn $function(name: &str, item: usize) -> usize {
            match name {
                $($cpp => [
                    std::mem::size_of::<$type>(),
                    std::mem::align_of::<$type>(),
                    $(std::mem::offset_of!($type, $field),)*
                    $({
                        let _: fn(&$type) -> &$width_type = |value| &value.$width;
                        std::mem::size_of::<$width_type>()
                    },)?
                ].get(item).copied().unwrap_or(usize::MAX),)*
                _ => usize::MAX,
            }
        }
    };
}
pub(crate) use layouts;

/// Records and unions both languages access in place. `tools/generate-abi.py` emits each C++
/// declaration from this field list; the layout lists size, alignment, then each
/// field's offset and size. Field types are primitives, transparent newtypes of
/// primitives, fixed arrays of those, same-group shared records, extern-C callback pointers, or raw pointers
/// (`c_void` targets stay `void *`). Callback fields use the includer's
/// `OPENTTD_RUST_CALL` from `call_ffi.h`, just as quoted native types are declared
/// by their owning header. A fixed array, nested or not, becomes a C array
/// suffix whose bound is the dimension's last path segment (`T name[N]`).
/// Opaque pointer fields use `=> class` to match a native class; `=> struct` and
/// untagged opaque pointers declare native structs. `=> "Type"` names a native
/// field type the includer declares, such as a typed bitset or a `std::array`
/// from `<array>`, which every record header includes, with any C array bounds
/// as a `[N]` suffix. A record may take one type parameter with a default
/// (`Name<T = Default>`), which fields name as their type; the declaration and the layout are
/// those of the default.
macro_rules! shared_records {
    (fn $function:ident; $( $(#[$meta:meta])* $cpp:literal [$group:literal] => pub $kind:ident $name:ident $(<$param:ident = $default:ty>)? {
        $($(#[$field_meta:meta])* pub $field:ident : $type:ty $(=> $pointee_tag:tt)?),* $(,)?
    } )*) => {
        $(
            $(#[$meta])*
            #[repr(C)]
            pub $kind $name $(<$param = $default>)? {
                $($(#[$field_meta])* pub $field: $type,)*
            }
        )*
        pub(crate) fn $function(name: &str, item: usize) -> usize {
            match name {
                $($cpp => {
                    $(type $param = $default;)?
                    [
                        std::mem::size_of::<$name>(),
                        std::mem::align_of::<$name>(),
                        $(std::mem::offset_of!($name, $field), std::mem::size_of::<$type>(),)*
                    ]
                }.get(item).copied().unwrap_or(usize::MAX),)*
                _ => usize::MAX,
            }
        }
    };
}
pub(crate) use shared_records;

/// State that `$name`, a `#[repr(C)]` struct of the same module, starts with `$field`, the
/// `shared_records!` record C++ declares: Rust alone knows what follows it. In the generated
/// tables and records a pointer to `$name` is a pointer to that record.
macro_rules! declared_prefix {
    ($name:ident { $field:ident : $record:ident }) => {
        const _: () = {
            // An array of the offset's length has the type of an empty one only at offset zero.
            let _: [(); 0] = [(); std::mem::offset_of!($name, $field)];
            let _: fn(&$name) -> &$record = |value| &value.$field;
        };
    };
}
pub(crate) use declared_prefix;

/// Default test-table value for a `service_table!` field without an explicit `= expr`.
///
/// Using a trait rather than token-matching `$type` keeps `service_table!` at O(1) macro depth
/// and handles type aliases, named callback parameters and trailing commas directly.
#[cfg(test)]
pub(crate) trait ServiceTableDefault {
    const DEFAULT: Self;
}

#[cfg(test)]
macro_rules! impl_fn_service_table_default {
    ($stub:ident; $($arg:ident),*) => {
        impl<$($arg,)* R> ServiceTableDefault for extern "C" fn($($arg),*) -> R {
            const DEFAULT: Self = crate::test_tables::$stub;
        }
        impl<$($arg,)* R> ServiceTableDefault for unsafe extern "C" fn($($arg),*) -> R {
            const DEFAULT: Self = crate::test_tables::$stub;
        }
    };
}

#[cfg(test)]
impl_fn_service_table_default!(unreachable0;);
#[cfg(test)]
impl_fn_service_table_default!(unreachable1; A);
#[cfg(test)]
impl_fn_service_table_default!(unreachable2; A, B);
#[cfg(test)]
impl_fn_service_table_default!(unreachable3; A, B, C);
#[cfg(test)]
impl_fn_service_table_default!(unreachable4; A, B, C, D);
#[cfg(test)]
impl_fn_service_table_default!(unreachable5; A, B, C, D, E);
#[cfg(test)]
impl_fn_service_table_default!(unreachable6; A, B, C, D, E, F);
#[cfg(test)]
impl_fn_service_table_default!(unreachable7; A, B, C, D, E, F, G);
#[cfg(test)]
impl_fn_service_table_default!(unreachable8; A, B, C, D, E, F, G, H);
#[cfg(test)]
impl_fn_service_table_default!(unreachable9; A, B, C, D, E, F, G, H, I);

#[cfg(test)]
impl<T> ServiceTableDefault for *const T {
    const DEFAULT: Self = std::ptr::null();
}

#[cfg(test)]
impl<T> ServiceTableDefault for *mut T {
    const DEFAULT: Self = std::ptr::null_mut();
}

#[cfg(test)]
impl<T> ServiceTableDefault for Option<T> {
    const DEFAULT: Self = None;
}

#[cfg(test)]
impl ServiceTableDefault for bool {
    const DEFAULT: Self = false;
}

#[cfg(test)]
macro_rules! impl_int_service_table_default {
    ($($ty:ty),* $(,)?) => {
        $(
            impl ServiceTableDefault for $ty {
                const DEFAULT: Self = 0;
            }
        )*
    };
}

#[cfg(test)]
impl_int_service_table_default!(u8, u16, u32, u64, usize, i8, i16, i32, i64, isize);

/// Expand to a field's explicit `TEST_TABLE` default or `<$type as ServiceTableDefault>::DEFAULT`.
#[cfg(test)]
macro_rules! service_table_default {
    ($type:ty, $default:expr) => {
        $default
    };
    ($type:ty) => {
        <$type as $crate::abi::ServiceTableDefault>::DEFAULT
    };
}
#[cfg(test)]
pub(crate) use service_table_default;

/// Service tables filled by native C++ and read by Rust. `tools/generate-abi.py` emits each C++
/// declaration and completeness probe from this field list; the layout lists size, alignment,
/// then each field's offset and size. Under `#[cfg(test)]`, each table also defines `TEST_TABLE`,
/// initializing each field from its explicit `= expr` default or `service_table_default!($type)`.
macro_rules! service_table {
    (fn $function:ident; $( $(#[$meta:meta])* $cpp:literal [$group:literal] => pub struct $name:ident {
        $($(#[$field_meta:meta])* pub $field:ident : $type:ty $(=> $pointee_tag:tt)? $(= $default:expr)?),* $(,)?
    } )*) => {
        $(
            $(#[$meta])*
            #[repr(C)]
            pub struct $name {
                $($(#[$field_meta])* pub $field: $type,)*
            }
            impl std::fmt::Debug for $name {
                fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                    f.debug_struct(stringify!($name)).finish_non_exhaustive()
                }
            }
            #[cfg(test)]
            impl $name {
                /// This table with every field at its explicit default or `service_table_default!`.
                pub(crate) const TEST_TABLE: Self = Self {
                    $($field: $crate::abi::service_table_default!($type $(, $default)?),)*
                };
            }
            // The defaults build, also for a table whose tests set every field themselves.
            #[cfg(test)]
            const _: $name = $name::TEST_TABLE;
        )*
        pub(crate) fn $function(name: &str, item: usize) -> usize {
            match name {
                $($cpp => [
                    std::mem::size_of::<$name>(),
                    std::mem::align_of::<$name>(),
                    $(std::mem::offset_of!($name, $field), std::mem::size_of::<$type>(),)*
                ].get(item).copied().unwrap_or(usize::MAX),)*
                _ => usize::MAX,
            }
        }
    };
}
pub(crate) use service_table;

/// Look up `name` in every module that invokes `layouts!`, `shared_records!` or `service_table!`;
/// `build.rs` lists them.
fn layout(name: &str, item: usize) -> usize {
    for layout in include!(concat!(env!("OUT_DIR"), "/abi_layouts.rs")) {
        let value = layout(name, item);
        if value != usize::MAX {
            return value;
        }
    }
    usize::MAX
}

/// `src/tests/abi_layout.hpp`'s query: the size, alignment or a field offset of a native type
/// by name, or `usize::MAX` for an unknown name or item.
///
/// # Safety
/// `name` is a live NUL-terminated C string for the call.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "an export that reads its C string")]
pub unsafe extern "C" fn openttd_rust_abi_layout_named(
    name: *const std::ffi::c_char,
    item: usize,
) -> usize {
    // SAFETY: The C-string contract of this function.
    let name = unsafe { std::ffi::CStr::from_ptr(name) };
    name.to_str().map_or(usize::MAX, |name| layout(name, item))
}

#[cfg(test)]
mod tests {
    use std::hint::black_box;

    #[test]
    fn service_table_defaults_cover_callbacks_pointers_option_bool_and_ints() {
        const F0: extern "C" fn() = service_table_default!(extern "C" fn());
        const F0_RET: extern "C" fn() -> bool = service_table_default!(extern "C" fn() -> bool);
        const F1: extern "C" fn(u8) = service_table_default!(extern "C" fn(u8));
        const F2: extern "C" fn(u8, u16) -> bool =
            service_table_default!(extern "C" fn(a: u8, b: u16) -> bool);
        const F3: extern "C" fn(u8, u8, u8) = service_table_default!(extern "C" fn(u8, u8, u8));
        const F4: extern "C" fn(u8, u8, u8, u8) =
            service_table_default!(extern "C" fn(u8, u8, u8, u8));
        const F5: extern "C" fn(u8, u8, u8, u8, u8) =
            service_table_default!(extern "C" fn(u8, u8, u8, u8, u8));
        const F6: extern "C" fn(u8, u8, u8, u8, u8, u8) =
            service_table_default!(extern "C" fn(u8, u8, u8, u8, u8, u8));
        const F7: extern "C" fn(u8, u8, u8, u8, u8, u8, u8) =
            service_table_default!(extern "C" fn(u8, u8, u8, u8, u8, u8, u8));
        const F8: extern "C" fn(u8, u8, u8, u8, u8, u8, u8, u8) =
            service_table_default!(extern "C" fn(u8, u8, u8, u8, u8, u8, u8, u8));
        const F9: extern "C" fn(u8, u8, u8, u8, u8, u8, u8, u8, u8) =
            service_table_default!(extern "C" fn(u8, u8, u8, u8, u8, u8, u8, u8, u8));
        const FU: unsafe extern "C" fn(u8, u16) -> u32 =
            service_table_default!(unsafe extern "C" fn(u8, u16) -> u32);
        const CP: *const u8 = service_table_default!(*const u8);
        const MP: *mut u8 = service_table_default!(*mut u8);
        const OPT: Option<u8> = service_table_default!(Option<u8>);
        const B: bool = service_table_default!(bool);
        const U8: u8 = service_table_default!(u8);
        const U16: u16 = service_table_default!(u16);
        const U32: u32 = service_table_default!(u32);
        const U64: u64 = service_table_default!(u64);
        const USIZE: usize = service_table_default!(usize);
        const I8: i8 = service_table_default!(i8);
        const I16: i16 = service_table_default!(i16);
        const I32: i32 = service_table_default!(i32);
        const I64: i64 = service_table_default!(i64);
        const ISIZE: isize = service_table_default!(isize);

        for ptr in [
            F0 as *const (),
            F0_RET as *const (),
            F1 as *const (),
            F2 as *const (),
            F3 as *const (),
            F4 as *const (),
            F5 as *const (),
            F6 as *const (),
            F7 as *const (),
            F8 as *const (),
            F9 as *const (),
            FU as *const (),
        ] {
            assert!(!black_box(ptr).is_null());
        }
        assert!(black_box(std::ptr::fn_addr_eq(
            F0,
            crate::test_tables::unreachable0::<()> as extern "C" fn(),
        )));
        assert!(black_box(std::ptr::fn_addr_eq(
            F8,
            crate::test_tables::unreachable8::<u8, u8, u8, u8, u8, u8, u8, u8, ()>
                as extern "C" fn(u8, u8, u8, u8, u8, u8, u8, u8),
        )));
        assert!(black_box(std::ptr::fn_addr_eq(
            F9,
            crate::test_tables::unreachable9::<u8, u8, u8, u8, u8, u8, u8, u8, u8, ()>
                as extern "C" fn(u8, u8, u8, u8, u8, u8, u8, u8, u8),
        )));
        assert!(black_box(std::ptr::fn_addr_eq(
            FU,
            crate::test_tables::unreachable2::<u8, u16, u32>
                as unsafe extern "C" fn(u8, u16) -> u32,
        )));
        assert!(black_box(CP).is_null());
        assert!(black_box(MP).is_null());
        assert_eq!(black_box(OPT), None);
        assert!(!black_box(B));
        assert_eq!(black_box(U8), 0);
        assert_eq!(black_box(U16), 0);
        assert_eq!(black_box(U32), 0);
        assert_eq!(black_box(U64), 0);
        assert_eq!(black_box(USIZE), 0);
        assert_eq!(black_box(I8), 0);
        assert_eq!(black_box(I16), 0);
        assert_eq!(black_box(I32), 0);
        assert_eq!(black_box(I64), 0);
        assert_eq!(black_box(ISIZE), 0);
    }
}
