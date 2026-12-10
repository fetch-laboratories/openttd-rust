/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Layout declarations drive Rust metadata and generated native probes/visitors.
//! Each component invokes `layouts!` in its own module; no file lists them.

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
/// as a `[N]` suffix.
macro_rules! shared_records {
    (fn $function:ident; $( $(#[$meta:meta])* $cpp:literal [$group:literal] => pub $kind:ident $name:ident {
        $($(#[$field_meta:meta])* pub $field:ident : $type:ty $(=> $pointee_tag:tt)?),* $(,)?
    } )*) => {
        $(
            $(#[$meta])*
            #[repr(C)]
            pub $kind $name {
                $($(#[$field_meta])* pub $field: $type,)*
            }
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
pub(crate) use shared_records;

/// Look up `name` in every module that invokes `layouts!` or `shared_records!`;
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
