/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Native facade for key buffers and UID hashes.
//!
//! Fixed inputs hold initialized 32-byte keys/random bytes.
//! Read and wipe byte spans hold initialized bytes and may be null only when empty.
//! Fixed outputs (32-byte public keys, 16-byte UID digests) are writable (potentially
//! uninitialized) storage disjoint from inputs.
//! Panics abort; no exception may cross a Rust frame.

use super::{generate_uid_hash, public_key};
use crate::services::{ffi_slice, ffi_slice_mut};
use openttd_crypto::Zeroize;
use std::ptr;

/// `crypto_x25519_public_key`.
#[expect(
    unsafe_code,
    reason = "C ABI facade reading initialized secret-key bytes and writing a potentially uninitialized 32-byte output buffer."
)]
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn openttd_rust_crypto_public_key(out: *mut u8, secret: *const u8) {
    // SAFETY: Caller guarantees `secret` points to 32 initialized readable bytes.
    let key = public_key(unsafe { &*secret.cast::<[u8; 32]>() });
    // SAFETY: Caller guarantees `out` is writable for 32 bytes and disjoint from `secret`.
    unsafe {
        ptr::copy_nonoverlapping(key.as_ptr(), out, key.len());
    }
}

/// `crypto_wipe`.
#[expect(
    unsafe_code,
    reason = "C ABI facade borrowing an initialized writable byte span to wipe it in place."
)]
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn openttd_rust_crypto_wipe(data: *mut u8, length: usize) {
    // SAFETY: Caller guarantees `data` is exclusively accessible and initialized for `length`
    // bytes (null only when `length == 0`, which `ffi_slice_mut` handles without dereferencing).
    unsafe { ffi_slice_mut(data, length) }.zeroize();
}

/// `GenerateUid`'s digest (`misc.cpp`): the 16-byte `BLAKE2b` hash of the 32 random
/// bytes, then the coding string.
#[expect(
    unsafe_code,
    reason = "C ABI facade reading initialized UID inputs and writing a potentially uninitialized 16-byte digest."
)]
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn openttd_rust_crypto_hash_uid(
    out: *mut u8,
    random: *const u8,
    text: *const u8,
    length: usize,
) {
    let mut digest = [0_u8; 16];
    // SAFETY: Caller guarantees `random` points to 32 initialized readable bytes.
    let random = unsafe { &*random.cast::<[u8; 32]>() };
    // SAFETY: Caller guarantees `text`/`length` is an initialized readable span (null only if empty).
    let text = unsafe { ffi_slice(text, length) };
    generate_uid_hash(&mut digest, random, text);
    // SAFETY: Caller guarantees `out` is writable (potentially uninitialized) for 16 bytes and
    // disjoint from `random` and `text`.
    unsafe {
        ptr::copy_nonoverlapping(digest.as_ptr(), out, digest.len());
    }
}

#[cfg(test)]
mod tests {
    use super::{openttd_rust_crypto_hash_uid, openttd_rust_crypto_wipe};
    use crate::crypto::Hash;
    use std::mem::MaybeUninit;
    use std::ptr;

    #[test]
    #[expect(
        unsafe_code,
        reason = "test exercises the raw-pointer `openttd_rust_crypto_wipe` export directly"
    )]
    fn wipe_export_zeroes_buffer_and_accepts_null_empty_span() {
        let mut buf = [0x5A_u8; 32];
        // SAFETY: `buf` is exclusively accessible and initialized for `buf.len()` bytes.
        unsafe { openttd_rust_crypto_wipe(buf.as_mut_ptr(), buf.len()) };
        assert_eq!(buf, [0_u8; 32]);

        // SAFETY: Null pointer is permitted by the export contract when `length == 0`.
        unsafe { openttd_rust_crypto_wipe(ptr::null_mut(), 0) };
    }

    #[test]
    #[expect(
        unsafe_code,
        reason = "test exercises `openttd_rust_crypto_hash_uid` with an uninitialized output buffer"
    )]
    fn hash_uid_export_writes_full_digest_into_uninit_output() {
        let random: [u8; 32] = std::array::from_fn(|i| u8::try_from(i).expect("index fits in u8"));
        let text = b"12345OpenTTD Savegame ID";
        let mut out = MaybeUninit::<[u8; 16]>::uninit();

        // SAFETY: `out` is writable for 16 bytes and disjoint from `random` and `text`, both
        // initialized for their lengths.
        unsafe {
            openttd_rust_crypto_hash_uid(
                out.as_mut_ptr().cast::<u8>(),
                random.as_ptr(),
                text.as_ptr(),
                text.len(),
            );
        }
        // SAFETY: `openttd_rust_crypto_hash_uid` initialized all 16 bytes of `out`.
        let actual = unsafe { out.assume_init() };

        let mut expected = [0_u8; 16];
        let mut hash = Hash::new(16);
        hash.update(&random);
        hash.update(text);
        hash.finish(&mut expected);
        assert_eq!(actual, expected);

        let mut empty_out = MaybeUninit::<[u8; 16]>::uninit();
        // SAFETY: `empty_out` is writable for 16 bytes, `random` is initialized, and null `text`
        // is permitted when `length == 0`.
        unsafe {
            openttd_rust_crypto_hash_uid(
                empty_out.as_mut_ptr().cast::<u8>(),
                random.as_ptr(),
                ptr::null(),
                0,
            );
        }
        // SAFETY: `openttd_rust_crypto_hash_uid` initialized all 16 bytes of `empty_out`.
        let actual_empty = unsafe { empty_out.assume_init() };
        let mut expected_empty = [0_u8; 16];
        let mut hash = Hash::new(16);
        hash.update(&random);
        hash.finish(&mut expected_empty);
        assert_eq!(actual_empty, expected_empty);
    }
}
