/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Signature validation routines (`signature.cpp`).
//!
//! The original catches the exceptions of the parser alone. A file whose values have other
//! types than the schema's ends the game, as [`Value::at`] and [`Value::string`] do.

use crate::byte_strings::{array_as_hex, hex_as_array};
use crate::crypto::{calculate_hash_v1, ed25519_check};
use crate::debug::{Bytes, debug};
use crate::fileio_func::{PATHSEPCHAR, fio_fopen_file};
use crate::fileio_type::Subdirectory;
use crate::json::{self, Value};
use crate::services_assert::native_assert;
use crate::stdio::{fs2ottd, ottd2fs};

/// `_public_keys_v1`: the public keys used for signature validation.
const PUBLIC_KEYS_V1: [[u8; 32]; 1] = [
    /* 2024-01-20 - Public key for Social Integration Plugins. */
    [
        0xed, 0x5d, 0x57, 0x47, 0x21, 0x99, 0x8b, 0x02, 0xdf, 0x6e, 0x3d, 0x69, 0xe1, 0x87, 0xca,
        0xd0, 0x0e, 0x88, 0xc3, 0xe2, 0xb2, 0xa6, 0x7b, 0xc0, 0x42, 0xc8, 0xd6, 0x4b, 0x65, 0xe6,
        0x48, 0xf7,
    ],
];

/// The parts of `text` before and after its first `$`.
fn split_version(text: &[u8]) -> Option<(&[u8], &[u8])> {
    let pos = text.iter().position(|&c| c == b'$')?;
    Some((&text[..pos], &text[pos + 1..]))
}

/// `CalculateHashV1`: the 32-byte blake2b hash of a file, hex-encoded; empty when the file
/// cannot be opened.
fn calculate_file_hash_v1(filename: &[u8]) -> Vec<u8> {
    let Some(f) = fio_fopen_file(filename, b"rb", Subdirectory::NO_DIRECTORY, None) else {
        return Vec::new();
    };

    let f = std::cell::RefCell::new(f);
    let mut digest = [0; 32];
    calculate_hash_v1(
        &mut digest,
        || f.borrow().eof(),
        |buffer| f.borrow_mut().read(buffer),
    );
    array_as_hex(&digest)
}

/// `ValidateChecksum`: whether the checksum of the file `filename` is the same as the expected
/// one.
fn validate_checksum(filename: &[u8], checksum: &[u8]) -> bool {
    /* Checksums are "<version>$<hash>". Split out the version. */
    let parts = split_version(checksum);
    native_assert!(parts.is_some()); // Already validated by ValidateSchema().
    let (version, hash) = parts.unwrap_or((checksum, checksum));

    /* Calculate the checksum over the file. */
    let calculated_hash = if version == b"1" {
        calculate_file_hash_v1(filename)
    } else {
        debug!(
            misc,
            0,
            "Failed to validate signature: unknown checksum version: {}",
            Bytes(filename)
        );
        return false;
    };

    /* Validate the checksum is the same. */
    if calculated_hash.is_empty() {
        debug!(
            misc,
            0,
            "Failed to validate signature: couldn't calculate checksum for: {}",
            Bytes(filename)
        );
        return false;
    }
    if calculated_hash != hash {
        debug!(
            misc,
            0,
            "Failed to validate signature: checksum mismatch for: {}",
            Bytes(filename)
        );
        return false;
    }

    true
}

/// `ValidateSignature`: whether `signature` is valid for this set of files, with one of the
/// `public_keys`. `filename` is the name of the signatures file (for error-reporting).
fn validate_signature(
    signature: &[u8],
    files: &Value,
    filename: &[u8],
    public_keys: &[[u8; 32]],
) -> bool {
    /* Signatures are "<version>$<signature>". Split out the version. */
    let parts = split_version(signature);
    native_assert!(parts.is_some()); // Already validated by ValidateSchema().
    let (version, sig_value) = parts.unwrap_or((signature, signature));

    /* Create the message we are going to validate. */
    let message = files
        .dump(-1)
        .expect("the parser accepts no string that is not UTF-8");

    /* Validate the signature. */
    if version == b"1" {
        let mut sig = [0; 64];
        if sig_value.len() != 128 || !hex_as_array(sig_value, &mut sig) {
            debug!(
                misc,
                0,
                "Failed to validate signature: invalid signature: {}",
                Bytes(filename)
            );
            return false;
        }

        for pk_value in public_keys {
            /* Check if the message is valid with this public key. */
            if ed25519_check(&sig, pk_value, &message) {
                return true;
            }
        }

        debug!(
            misc,
            0,
            "Failed to validate signature: signature validation failed: {}",
            Bytes(filename)
        );
        false
    } else {
        debug!(
            misc,
            0,
            "Failed to validate signature: unknown signature version: {}",
            Bytes(filename)
        );
        false
    }
}

/// `ValidateSchema`: whether the signatures file complies with the JSON schema.
fn validate_schema(signatures: &Value, filename: &[u8]) -> bool {
    if signatures.at("files").is_null() {
        debug!(
            misc,
            0,
            "Failed to validate signature: no files found: {}",
            Bytes(filename)
        );
        return false;
    }

    if signatures.at("signature").is_null() {
        debug!(
            misc,
            0,
            "Failed to validate signature: no signature found: {}",
            Bytes(filename)
        );
        return false;
    }

    for signature in signatures.at("files").iter() {
        if signature.at("filename").is_null() || signature.at("checksum").is_null() {
            debug!(
                misc,
                0,
                "Failed to validate signature: invalid entry in files: {}",
                Bytes(filename)
            );
            return false;
        }

        let sig_filename = signature.at("filename").string();
        let sig_checksum = signature.at("checksum").string();

        if sig_filename.is_empty() || sig_checksum.is_empty() {
            debug!(
                misc,
                0,
                "Failed to validate signature: invalid entry in files: {}",
                Bytes(filename)
            );
            return false;
        }

        if split_version(sig_checksum).is_none() {
            debug!(
                misc,
                0,
                "Failed to validate signature: invalid checksum format: {}",
                Bytes(filename)
            );
            return false;
        }
    }

    if split_version(signatures.at("signature").string()).is_none() {
        debug!(
            misc,
            0,
            "Failed to validate signature: invalid signature format: {}",
            Bytes(filename)
        );
        return false;
    }

    true
}

/// `_ValidateSignatureFile` with the keys to accept.
fn validate_signature_file_with(filename: &[u8], public_keys: &[[u8; 32]]) -> bool {
    let mut filesize = 0;
    let no_directory = Subdirectory::NO_DIRECTORY;
    let Some(mut f) = fio_fopen_file(filename, b"rb", no_directory, Some(&mut filesize)) else {
        debug!(
            misc,
            0,
            "Failed to validate signature: file not found: {}",
            Bytes(filename)
        );
        return false;
    };

    let Some(text) = f.read_text(filesize) else {
        debug!(
            misc,
            0,
            "Failed to validate signature: failed to read file: {}",
            Bytes(filename)
        );
        return false;
    };

    let Some(signatures) = json::parse(&text) else {
        debug!(
            misc,
            0,
            "Failed to validate signature: not a valid JSON file: {}",
            Bytes(filename)
        );
        return false;
    };

    /*
     * The JSON file should look like:
     *
     *   {
     *     "files": [
     *       {
     *         "checksum": "version$hash"
     *         "filename": "filename",
     *       },
     *       ...
     *     ],
     *     "signature": "version$signature"
     *   }
     *
     * The signature is a signed message of the content of "files", dumped as
     * JSON without spaces / newlines, keys in the order as indicated above.
     */

    if !validate_schema(&signatures, filename) {
        return false;
    }

    let files = signatures.at("files");
    let signature = signatures.at("signature").string();
    if !validate_signature(signature, files, filename, public_keys) {
        return false;
    }

    let path = ottd2fs(filename);
    let dirname = path
        .parent()
        .map_or_else(Vec::new, |parent| fs2ottd(parent.as_os_str()));

    for signature in files.iter() {
        let mut sig_filename = dirname.clone();
        sig_filename.push(PATHSEPCHAR);
        sig_filename.extend_from_slice(signature.at("filename").string());
        let sig_checksum = signature.at("checksum").string();

        if !validate_checksum(&sig_filename, sig_checksum) {
            return false;
        }
    }

    true
}

/// `ValidateSignatureFile`: whether the files that the signature file mentions passed
/// validation: its signatures match the files in question.
///
/// `allow_invalid` tells whether the build defines `ALLOW_INVALID_SIGNATURE`: this function
/// then always returns true (but will still report any errors in the console).
pub(crate) fn validate_signature_file(filename: &[u8], allow_invalid: bool) -> bool {
    validate_signature_file_with(filename, &PUBLIC_KEYS_V1) || allow_invalid
}

#[cfg(test)]
mod tests;
