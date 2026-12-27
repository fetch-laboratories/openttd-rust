/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! What a field of a `service_table!` holds in the tables of tests.

/// Default test-table value for a `service_table!` field without an explicit `= expr`.
///
/// Using a trait rather than token-matching `$type` keeps `service_table!` at O(1) macro depth
/// and handles type aliases, named callback parameters and trailing commas directly.
pub(crate) trait ServiceTableDefault {
    const DEFAULT: Self;
}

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

impl_fn_service_table_default!(unreachable0;);
impl_fn_service_table_default!(unreachable1; A);
impl_fn_service_table_default!(unreachable2; A, B);
impl_fn_service_table_default!(unreachable3; A, B, C);
impl_fn_service_table_default!(unreachable4; A, B, C, D);
impl_fn_service_table_default!(unreachable5; A, B, C, D, E);
impl_fn_service_table_default!(unreachable6; A, B, C, D, E, F);
impl_fn_service_table_default!(unreachable7; A, B, C, D, E, F, G);
impl_fn_service_table_default!(unreachable8; A, B, C, D, E, F, G, H);
impl_fn_service_table_default!(unreachable9; A, B, C, D, E, F, G, H, I);

impl<T> ServiceTableDefault for *const T {
    const DEFAULT: Self = std::ptr::null();
}

impl<T> ServiceTableDefault for *mut T {
    const DEFAULT: Self = std::ptr::null_mut();
}

impl<T> ServiceTableDefault for Option<T> {
    const DEFAULT: Self = None;
}

impl ServiceTableDefault for bool {
    const DEFAULT: Self = false;
}

macro_rules! impl_int_service_table_default {
    ($($ty:ty),* $(,)?) => {
        $(
            impl ServiceTableDefault for $ty {
                const DEFAULT: Self = 0;
            }
        )*
    };
}

impl_int_service_table_default!(u8, u16, u32, u64, usize, i8, i16, i32, i64, isize);

/// Expand to a field's explicit `TEST_TABLE` default or `<$type as ServiceTableDefault>::DEFAULT`.
macro_rules! service_table_default {
    ($type:ty, $default:expr) => {
        $default
    };
    ($type:ty) => {
        <$type as $crate::abi::ServiceTableDefault>::DEFAULT
    };
}
pub(crate) use service_table_default;
