/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `3rdparty/md5/md5.h`: the MD5 checksum of a file. `openttd-crypto` holds the function.

use crate::stdio::FileHandle;

/// `MD5_HASH_BYTES`.
pub(crate) const MD5_HASH_BYTES: usize = 16;

/// `MD5Hash`: the bytes of an MD5 checksum.
pub(crate) type MD5Hash = [u8; MD5_HASH_BYTES];

/// `Md5` over at most `size` bytes of the file, from its position on.
pub(crate) fn md5_of_file(file: &mut FileHandle, size: usize) -> MD5Hash {
    openttd_crypto::calculate_md5(size, |block| file.read(block))
}
