/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Native facade for key buffers, UID hashes, file hashes and plugin signature checks.
//!
//! Fixed inputs hold initialized 32-byte keys/random bytes and 64-byte signatures.
//! Read and wipe byte spans hold initialized bytes and may be null only when empty.
//! Fixed outputs (32-byte public keys, 16-byte UID digests, 32-byte file digests)
//! are writable (potentially uninitialized) storage disjoint from inputs.
//! File callbacks are synchronous, nonthrowing, and retain no pointers.
//! Panics abort; no exception may cross a Rust frame.

use super::{calculate_hash_v1, ed25519_check, generate_uid_hash, public_key};
use crate::services::{ffi_slice, ffi_slice_mut};
use openttd_crypto::Zeroize;
use std::{ffi::c_void, ptr};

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

/// `crypto_ed25519_check`, for `ValidateSignature` (`signature.cpp`).
#[expect(
    unsafe_code,
    reason = "C ABI facade borrowing initialized signature, public key, and message buffers."
)]
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn openttd_rust_crypto_check(
    signature: *const u8,
    public: *const u8,
    message: *const u8,
    length: usize,
) -> u8 {
    // SAFETY: Caller guarantees `signature` points to 64 initialized readable bytes.
    let signature = unsafe { &*signature.cast::<[u8; 64]>() };
    // SAFETY: Caller guarantees `public` points to 32 initialized readable bytes.
    let public = unsafe { &*public.cast::<[u8; 32]>() };
    // SAFETY: Caller guarantees `message`/`length` is an initialized readable span (null only if empty).
    let message = unsafe { ffi_slice(message, length) };
    u8::from(ed25519_check(signature, public, message))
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

/// `CalculateHashV1` (`signature.cpp`): calculate the 32-byte blake2b hash of a
/// file, read through `feof` and `fread`.
#[expect(
    unsafe_code,
    reason = "C ABI facade invoking native `feof`/`fread` callbacks and writing a potentially uninitialized 32-byte digest."
)]
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn openttd_rust_crypto_hash_file(
    out: *mut u8,
    file: *mut c_void,
    eof: unsafe extern "C" fn(*mut c_void) -> u8,
    read: unsafe extern "C" fn(*mut c_void, *mut u8, usize) -> usize,
) {
    let mut digest = [0_u8; 32];
    calculate_hash_v1(
        &mut digest,
        // SAFETY: Caller guarantees `eof` is synchronous, nonthrowing, retains no pointers, and
        // accepts `file` for the duration of this call.
        || unsafe { eof(file) != 0 },
        |buf| {
            // SAFETY: Caller guarantees `read` is synchronous, nonthrowing, retains no pointers,
            // writes at most `buf.len()` bytes into `buf`, and returns the byte count written.
            unsafe { read(file, buf.as_mut_ptr(), buf.len()) }
        },
    );
    // SAFETY: Caller guarantees `out` is writable (potentially uninitialized) for 32 bytes and
    // disjoint from native callback state.
    unsafe {
        ptr::copy_nonoverlapping(digest.as_ptr(), out, digest.len());
    }
}
