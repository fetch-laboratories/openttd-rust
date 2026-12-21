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

#[cfg(test)]
mod tests {
    use super::{
        openttd_rust_crypto_hash_file, openttd_rust_crypto_hash_uid, openttd_rust_crypto_wipe,
    };
    use crate::crypto::Hash;
    use std::ffi::c_void;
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

    #[test]
    #[expect(
        unsafe_code,
        reason = "test exercises `openttd_rust_crypto_hash_file` with C callbacks and an uninitialized output buffer"
    )]
    fn hash_file_export_writes_full_digest_into_uninit_output() {
        struct Reader<'a> {
            data: &'a [u8],
            offset: usize,
            eof: bool,
        }

        #[expect(
            unsafe_code,
            reason = "C test callback reading its live `Reader` state pointer"
        )]
        unsafe extern "C" fn eof_cb(ctx: *mut c_void) -> u8 {
            // SAFETY: `ctx` points to the live `Reader` in `hash_file_export_writes_full_digest_into_uninit_output`.
            u8::from(unsafe { &*ctx.cast::<Reader<'_>>() }.eof)
        }

        #[expect(
            unsafe_code,
            reason = "C test callback copying into the caller-provided chunk buffer"
        )]
        unsafe extern "C" fn read_cb(ctx: *mut c_void, dst: *mut u8, cap: usize) -> usize {
            // SAFETY: `ctx` points exclusively to the live `Reader` for this synchronous callback.
            let reader = unsafe { &mut *ctx.cast::<Reader<'_>>() };
            let remaining = reader.data.len() - reader.offset;
            let count = cap.min(remaining);
            if count > 0 {
                // SAFETY: `dst` is writable for `cap >= count` bytes and disjoint from `reader.data`.
                unsafe {
                    ptr::copy_nonoverlapping(reader.data.as_ptr().add(reader.offset), dst, count);
                }
                reader.offset += count;
            } else {
                reader.eof = true;
            }
            count
        }

        let payload: Vec<u8> = (0..2048_usize)
            .map(|i| u8::try_from(i % 251).expect("remainder mod 251 fits in u8"))
            .collect();
        let mut reader = Reader {
            data: &payload,
            offset: 0,
            eof: false,
        };
        let mut out = MaybeUninit::<[u8; 32]>::uninit();

        // SAFETY: `out` is writable for 32 bytes, `reader` is live for the call, and `eof_cb` /
        // `read_cb` uphold the synchronous nonthrowing callback contract.
        unsafe {
            openttd_rust_crypto_hash_file(
                out.as_mut_ptr().cast::<u8>(),
                (&raw mut reader).cast::<c_void>(),
                eof_cb,
                read_cb,
            );
        }
        // SAFETY: `openttd_rust_crypto_hash_file` initialized all 32 bytes of `out`.
        let actual = unsafe { out.assume_init() };

        let mut expected = [0_u8; 32];
        let mut hash = Hash::new(32);
        hash.update(&payload);
        hash.finish(&mut expected);
        assert_eq!(actual, expected);
    }
}
