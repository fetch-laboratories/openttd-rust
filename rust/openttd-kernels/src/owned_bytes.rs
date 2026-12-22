/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Native mutation of Rust-owned name and encoded-string bytes. Views expire on
//! assignment; accesses are serialized by the game-state mutex.
use crate::industrytype::NativeVec;
use crate::services::ByteSpan;

/// `std::string{text}`: a copy of `text`'s bytes.
///
/// # Safety
/// `text` is readable for its length, and may be null only when empty.
#[expect(unsafe_code, reason = "copies a raw source span")]
pub(crate) unsafe fn copy(text: ByteSpan) -> NativeVec<u8> {
    // SAFETY: The caller's contract; the borrow ends with the copy.
    NativeVec::from_vec(unsafe { text.bytes() }.to_vec())
}

/// `std::string::operator=`: replace the bytes with a copy of `text`, which may alias the
/// existing allocation. `text` stays a raw span, so no Rust borrow of the old allocation is
/// live when it is dropped; the copy is complete before the replacement.
///
/// # Safety
/// `bytes` is live Rust-owned storage; accesses hold the game-state mutex or
/// serialized startup/load. Assignment invalidates old views. `text` is readable for its
/// length, and may be null only when empty.
#[allow(
    unsafe_code,
    reason = "`std::string::operator=` on a record C++ reaches by pointer: copies the raw source span and stores through the raw destination."
)]
pub(crate) unsafe fn assign(bytes: *mut NativeVec<u8>, text: ByteSpan) {
    // SAFETY: The caller's contract; the copy is complete before the drop.
    let value = unsafe { copy(text) };
    // SAFETY: The caller's contract: `bytes` is live, serialized storage, and no view of it
    // is held across the store.
    unsafe { *bytes = value };
}

/// [`assign`] for C++.
///
/// # Safety
/// As [`assign`].
#[allow(
    unsafe_code,
    reason = "A C ABI export (`#[unsafe(no_mangle)]`) for `RustBytesAssign`, whose callers meet `assign`'s contract."
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_owned_bytes_assign(
    bytes: *mut NativeVec<u8>,
    text: ByteSpan,
) {
    // SAFETY: The caller meets `assign`'s contract, which is this export's.
    unsafe { assign(bytes, text) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[allow(
        unsafe_code,
        reason = "Calls the export as C++ does, with spans into the storage it assigns."
    )]
    fn assignment_preserves_bytes_and_copies_aliased_sources_before_drop() {
        let mut bytes = NativeVec::from_vec(vec![0xff, 0, 0x80, b'A']);
        for (offset, count, expected) in [
            (0, 4, &[0xff, 0, 0x80, b'A'][..]),
            (1, 2, &[0, 0x80][..]),
            (0, 0, &[][..]),
        ] {
            // SAFETY: `offset` is at most the buffer's length of four.
            let source = unsafe { bytes.as_mut_ptr().add(offset) };
            // SAFETY: `bytes` is live and the span lies inside it, which `assign` allows.
            unsafe {
                openttd_rust_owned_bytes_assign(
                    &raw mut bytes,
                    ByteSpan {
                        data: source,
                        size: count,
                    },
                );
            }
            assert_eq!(bytes.as_slice(), expected);
        }
        // SAFETY: `bytes` is live and an empty span may be null.
        unsafe {
            openttd_rust_owned_bytes_assign(&raw mut bytes, ByteSpan::EMPTY);
        };
        assert!(bytes.is_empty());
    }
}
