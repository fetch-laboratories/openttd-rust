/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `core/backup_type.hpp`: the class for backupping variables and making sure they are restored
//! later, for the variables Rust backs up with it: `_current_company` and `_cur_dpi`.
//!
//! A body that no exception leaves saves, sets and restores the company with plain calls
//! instead.
#![deny(unsafe_code)]

use crate::company_func::{current_company, set_current_company};
use crate::company_type::CompanyID;
use crate::debug::debug;
use crate::gfx_func::screen::replace_cur_dpi;
use crate::gfx_type::DrawPixelInfo;
use crate::services_assert::native_assert;
use std::panic::Location;

/// `Backup<CompanyID> cur_company(_current_company, ...)`. Dropped while still valid, as when
/// an exception unwinds, it prints the original's line at `Debug(misc, 0)` with its own site,
/// then restores.
#[derive(Debug)]
pub struct CompanyBackup {
    /// The backed-up value.
    original_value: CompanyID,
    /// The construction's source location.
    location: &'static Location<'static>,
    /// Whether the backup still restores.
    valid: bool,
}

impl CompanyBackup {
    /// `Backup(original)`: backup variable.
    #[track_caller]
    pub(crate) fn new() -> Self {
        Self {
            original_value: current_company(),
            location: Location::caller(),
            valid: true,
        }
    }

    /// `Backup(original, new_value)`: backup variable and switch to new value.
    #[track_caller]
    #[must_use]
    pub fn with(new_value: CompanyID) -> Self {
        let backup = Self::new();
        set_current_company(new_value);
        backup
    }

    /// `Change`: change the value of the variable while it is backed up.
    pub(crate) fn change(&self, new_value: CompanyID) {
        native_assert!(self.valid);
        set_current_company(new_value);
    }

    /// `Revert`: revert the variable to its original value, but do not mark it restored.
    fn revert(&self) {
        native_assert!(self.valid);
        set_current_company(self.original_value);
    }

    /// `Verify`: check whether the variable is currently equals the backup.
    pub(crate) fn verify(&self) -> bool {
        native_assert!(self.valid);
        self.original_value == current_company()
    }

    /// `IsValid`: checks whether the variable was already restored. Returns `true` while the
    /// backup is still to be trashed or restored.
    pub(crate) fn is_valid(&self) -> bool {
        self.valid
    }

    /// `Trash`: trash the backup. The variable shall not be restored anymore.
    pub(crate) fn trash(&mut self) {
        native_assert!(self.valid);
        self.valid = false;
    }

    /// `Restore`: restore the variable.
    pub fn restore(mut self) {
        self.restore_in_place();
    }

    /// `Restore` on a borrowed backup, for [`Drop`].
    fn restore_in_place(&mut self) {
        self.revert();
        self.trash();
    }
}

impl Drop for CompanyBackup {
    /// `~Backup`: check whether the variable was restored on object destruction.
    fn drop(&mut self) {
        /* Check whether restoration was done */
        if self.valid {
            /* We cannot assert here, as missing restoration is 'normal' when exceptions are
             * thrown. Exceptions are especially used to abort world generation. */
            debug!(
                misc,
                0,
                "{}:{}: Backed-up value was not restored!",
                self.location.file(),
                self.location.line()
            );
            self.restore_in_place();
        }
    }
}

/// `AutoRestoreBackup<DrawPixelInfo *>` of `_cur_dpi`: restores it when it goes out of scope.
#[must_use]
pub(crate) struct CurDpiBackup {
    /// The backed-up value.
    original_value: *mut DrawPixelInfo,
}

impl CurDpiBackup {
    /// `AutoRestoreBackup(_cur_dpi, new_value)`: backup variable and switch to new value, a record
    /// that outlives the backup.
    pub(crate) fn with(new_value: *mut DrawPixelInfo) -> Self {
        Self {
            original_value: replace_cur_dpi(new_value),
        }
    }
}

/// Draw to `dpi` instead of `*_cur_dpi` as long as `draw` runs.
pub fn with_cur_dpi(mut dpi: DrawPixelInfo, draw: impl FnOnce()) {
    let _dpi_backup = CurDpiBackup::with(&raw mut dpi);
    draw();
}

impl Drop for CurDpiBackup {
    fn drop(&mut self) {
        replace_cur_dpi(self.original_value);
    }
}
