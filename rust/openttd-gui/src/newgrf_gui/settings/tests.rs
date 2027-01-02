/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Pure available-list state checks for `NewGRFWindow` pointer retirement across rescans.
//!
//! No scenario can trigger `avail_sel != nullptr` across a rescan against `OpenTTD` 15.3 without
//! hitting the original's heap-address reuse UB in `BuildAvailables` (`find_index` matching a
//! freed pointer on glibc and leaving `WID_NS_ADD` enabled after `OnNewGRFsScanned`).

use super::{available_at, clear_available_selection, retire_available_pointers};
use crate::newgrf_gui::GrfConfigRef;
use openttd_kernels::gui_api::{GUIList, WindowCell};
use std::cell::Cell;

/// `retire_available_pointers` drops stale `_all_grfs` pointers and flags a rebuild while keeping
/// numeric `avail_pos` untouched, `available_at` returns `None` while cleared or out of bounds,
/// and `clear_available_selection` resets `avail_sel` and `avail_pos`.
#[test]
fn rescan_retires_available_pointers_without_dereferencing_and_bounds_checks_lookup() {
    // Non-null sentinel pointer (never dereferenced, proving retirement does not read through
    // stale `_all_grfs` pointers).
    let avail_ref = GrfConfigRef::new(std::ptr::dangling_mut()).expect("dangling_mut is non-null");
    let avails = WindowCell::new(GUIList::new());
    avails.with_mut(|list| list.push(avail_ref));
    let avail_sel = Cell::new(Some(avail_ref));
    let avail_pos = Cell::new(2);

    assert_eq!(available_at(&avails, 0), Some(avail_ref));
    assert_eq!(available_at(&avails, 1), None);
    assert_eq!(available_at(&avails, -1), None);

    // Pre-scan retirement drops pointers and requests rebuild while keeping `avail_pos`.
    retire_available_pointers(&avails, &avail_sel);
    assert_eq!(avail_sel.get(), None);
    assert!(avails.with(|a| a.is_empty() && a.need_rebuild()));
    assert_eq!(avail_pos.get(), 2);

    // Mid-scan lookup on the cleared list returns `None` without panicking.
    assert_eq!(available_at(&avails, 0), None);
    assert_eq!(available_at(&avails, 2), None);

    // Post-scan cleanup clears both selection fields and flags rebuild anew (after `build_availables`
    // consumed the pre-scan rebuild flag).
    avails.with_mut(GUIList::rebuild_done);
    assert!(!avails.with(GUIList::need_rebuild));
    avail_sel.set(Some(avail_ref));
    clear_available_selection(&avails, &avail_sel, &avail_pos);
    assert_eq!(avail_sel.get(), None);
    assert_eq!(avail_pos.get(), -1);
    assert!(avails.with(GUIList::need_rebuild));
}
