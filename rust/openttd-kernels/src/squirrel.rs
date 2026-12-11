/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `SQObjectType`, `SQVM`, the scalar typedefs and `SQ_ERROR` from `3rdparty/squirrel/include/squirrel.h`.

/// `SQInteger`: the VM's integer, `squirrel.h`'s `int64_t` typedef.
pub type SQInteger = i64;
/// `SQBool`: the VM's boolean, a full-width `SQUnsignedInteger`.
pub type SQBool = u64;
/// `SQTrue`.
#[allow(non_upper_case_globals, reason = "squirrel.h's SQTrue")]
pub const SQTrue: SQBool = 1;
/// `SQ_ERROR`.
pub const SQ_ERROR: SQInteger = -1;

/// `SQVM`, which native code passes as `HSQUIRRELVM`; Rust names it in camel case.
#[repr(C)]
pub struct SqVm {
    _private: [u8; 0],
}

/// The type of a Squirrel object, as `sq_gettype` returns it.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SQObjectType(u32);
crate::enum_type::impl_underlying!(SQObjectType, u32; from_underlying);

impl SQObjectType {
    /// `_RT_NULL | SQOBJECT_CANBEFALSE`.
    pub const OT_NULL: Self = Self(0x0100_0001);
    /// `_RT_INTEGER | SQOBJECT_NUMERIC | SQOBJECT_CANBEFALSE`.
    pub const OT_INTEGER: Self = Self(0x0500_0002);
    /// `_RT_BOOL | SQOBJECT_CANBEFALSE`.
    pub const OT_BOOL: Self = Self(0x0100_0008);
    /// `_RT_STRING | SQOBJECT_REF_COUNTED`.
    pub const OT_STRING: Self = Self(0x0800_0010);
    /// `_RT_TABLE | SQOBJECT_REF_COUNTED | SQOBJECT_DELEGABLE`.
    pub const OT_TABLE: Self = Self(0x0a00_0020);
    /// `_RT_ARRAY | SQOBJECT_REF_COUNTED`.
    pub const OT_ARRAY: Self = Self(0x0800_0040);
    /// `_RT_CLOSURE | SQOBJECT_REF_COUNTED`.
    pub const OT_CLOSURE: Self = Self(0x0800_0100);
    /// `_RT_NATIVECLOSURE | SQOBJECT_REF_COUNTED`.
    pub const OT_NATIVECLOSURE: Self = Self(0x0800_0200);
}
