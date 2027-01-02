/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Native mutation of Rust-owned name and encoded-string bytes. Views expire on
//! assignment; accesses are serialized by the game-state mutex.
use crate::industrytype::NativeVec;
use crate::services::ByteSpan;
use std::cell::Cell;

/// `std::string{text}`: a copy of `text`'s bytes.
///
/// # Safety
/// `text` is readable for its length, and may be null only when empty.
#[expect(unsafe_code, reason = "copies a raw source span")]
pub(crate) unsafe fn copy(text: ByteSpan) -> NativeVec<u8> {
    // SAFETY: The caller's contract; the borrow ends with the copy.
    NativeVec::from_vec(unsafe { text.bytes() }.to_vec())
}

/// The bytes of a string in its cell: a span live until the next assignment.
#[expect(
    unsafe_code,
    reason = "reads the address and length of a string that C++ shares"
)]
#[must_use]
pub const fn span(bytes: &Cell<NativeVec<u8>>) -> ByteSpan {
    // SAFETY: The cell holds a live vector; two field-sized loads.
    let (data, size) = unsafe { NativeVec::raw_parts(bytes.as_ptr()) };
    ByteSpan { data, size }
}

/// `std::string::operator=`: replace the bytes with a copy of `text`, which may alias them, in
/// the storage there is when it fits. `text` stays a raw span, so no Rust borrow of the bytes
/// is live when they change.
///
/// # Safety
/// `bytes` is live Rust-owned storage; accesses hold the game-state mutex or
/// serialized startup/load. Assignment invalidates old views. `text` is readable for its
/// length, and may be null only when empty.
#[expect(
    unsafe_code,
    reason = "`std::string::operator=` on a record C++ reaches by pointer: copies the raw source span and stores through the raw destination."
)]
pub(crate) unsafe fn assign(bytes: *mut NativeVec<u8>, text: ByteSpan) {
    // SAFETY: The caller's contract: `bytes` is live, serialized storage, no view of it is held
    // across the store, and `text` is readable.
    unsafe { NativeVec::assign(bytes, text.data, text.size) };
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

/// Drop a Rust-owned byte vector in place, resetting it to empty (`capacity == 0`).
///
/// # Safety
/// `bytes` is live Rust-owned storage, serialized and unaliased.
#[expect(
    unsafe_code,
    reason = "C ABI export (`#[unsafe(no_mangle)]`) freeing a live `NativeVec<u8>` in place"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_owned_bytes_drop(bytes: *mut NativeVec<u8>) {
    // SAFETY: The caller's contract: `bytes` is live, serialized, unaliased storage.
    drop(unsafe { std::mem::take(&mut *bytes) });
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

    /// As `std::string`, an assignment that fits keeps the storage, one of an empty text
    /// included, and a longer one takes new storage.
    #[test]
    #[expect(unsafe_code, reason = "assigns live storage from live spans")]
    fn assignment_that_fits_keeps_the_storage() {
        let mut bytes = NativeVec::from_vec(vec![b'x'; 200]);
        let storage = bytes.as_mut_ptr();
        let texts = [vec![b'a'; 150], Vec::new(), vec![b'b'; 200]];
        for text in &texts {
            // SAFETY: `bytes` is live and `text` is a live slice outside it.
            unsafe { assign(&raw mut bytes, ByteSpan::of(text)) };
            assert_eq!(bytes.as_slice(), text.as_slice());
            assert_eq!(bytes.as_mut_ptr(), storage);
        }
        let longer = vec![b'c'; 201];
        // SAFETY: As above.
        unsafe { assign(&raw mut bytes, ByteSpan::of(&longer)) };
        assert_eq!(bytes.as_slice(), longer.as_slice());
    }
}
