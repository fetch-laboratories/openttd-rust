/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Native facade for key buffers.
//!
//! Fixed inputs hold initialized 32-byte keys.
//! Read and wipe byte spans hold initialized bytes and may be null only when empty.
//! Fixed outputs (32-byte public keys) are writable (potentially
//! uninitialized) storage disjoint from inputs.
//! Panics abort; no exception may cross a Rust frame.

use super::public_key;
use crate::services::ffi_slice_mut;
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

#[cfg(test)]
mod tests {
    use super::openttd_rust_crypto_wipe;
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
}
