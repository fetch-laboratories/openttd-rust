/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `core/flatset_type.hpp`: the operations of `FlatSet`, a flat set that uses a sorted vector for
//! storage, over the vector that holds the keys.

/// `FlatSet::insert`: insert a key into the set, if it does not already exist. Returns whether it
/// was inserted.
pub fn insert<T: Ord>(data: &mut Vec<T>, key: T) -> bool {
    let Err(at) = data.binary_search(&key) else {
        return false;
    };
    data.insert(at, key);
    true
}

/// `FlatSet::contains`: test if a key exists in the set.
pub(crate) fn contains<T: Ord>(data: &[T], key: &T) -> bool {
    data.binary_search(key).is_ok()
}
