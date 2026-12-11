/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Inline direction helpers from `direction_func.h`.
//! A failed header precondition calls the native assertion handler. The caller
//! supplies it lazily; valid inputs cross no boundary and asserts-off keeps the
//! original computation. No Rust debug/release assertion setting is consulted.
use crate::direction_type::{Axis, DiagDirDiff, DiagDirection, DiagDirections, DirDiff, Direction};

/// `IsValidDiagDirection`: checks if an integer value is a valid `DiagDirection`.
pub const fn is_valid_diag_direction(d: DiagDirection) -> bool {
    d.to_underlying() < DiagDirection::DIAGDIR_END.to_underlying()
}
/// `IsValidDirection`: checks if an integer value is a valid `Direction`.
pub const fn is_valid_direction(d: Direction) -> bool {
    d.to_underlying() < Direction::DIR_END.to_underlying()
}
/// `IsValidAxis`: checks if an integer value is a valid `Axis`.
pub const fn is_valid_axis(d: Axis) -> bool {
    d.to_underlying() < Axis::AXIS_END.to_underlying()
}
/// `IsDiagonalDirection`: checks if a given `Direction` is diagonal.
pub fn is_diagonal_direction(dir: Direction, check: impl Fn(bool)) -> bool {
    if !is_valid_direction(dir) {
        check(false);
    }
    (dir.to_underlying() & 1) != 0
}
/// `ReverseDir`: return the reverse of a direction.
pub fn reverse_dir(d: Direction, check: impl Fn(bool)) -> Direction {
    if !is_valid_direction(d) {
        check(false);
    }
    Direction::from_underlying(4 ^ d.to_underlying())
}
/// `DirDifference`: calculate the difference between two directions; how the
/// second direction drifts of the first one.
pub fn dir_difference(d0: Direction, d1: Direction, check: impl Fn(bool)) -> DirDiff {
    if !is_valid_direction(d0) {
        check(false);
    }
    if !is_valid_direction(d1) {
        check(false);
    }
    /* Cast to uint so compiler can use bitmask. If the difference is negative
     * and we used int instead of uint, further "+ 8" would have to be added. */
    DirDiff::from_underlying(
        (u32::from(d0.to_underlying()).wrapping_sub(u32::from(d1.to_underlying())) % 8) as u8,
    )
}
/// `ChangeDirDiff`: applies two differences together.
///
/// This function adds two differences together and returns the resulting
/// difference. So adding two `DIRDIFF_REVERSE` together results in the
/// `DIRDIFF_SAME` difference.
pub const fn change_dir_diff(d: DirDiff, delta: DirDiff) -> DirDiff {
    /* Cast to uint so compiler can use bitmask. Result can never be negative. */
    DirDiff::from_underlying(((d.to_underlying() as u32 + delta.to_underlying() as u32) % 8) as u8)
}
/// `ChangeDir`: change a direction by a given difference.
///
/// This functions returns a new direction of the given direction
/// which is rotated by the given difference.
pub fn change_dir(d: Direction, delta: DirDiff, check: impl Fn(bool)) -> Direction {
    if !is_valid_direction(d) {
        check(false);
    }
    /* Cast to uint so compiler can use bitmask. Result can never be negative. */
    Direction::from_underlying(
        ((u32::from(d.to_underlying()) + u32::from(delta.to_underlying())) % 8) as u8,
    )
}
/// `ReverseDiagDir`: returns the reverse direction of the given `DiagDirection`.
pub fn reverse_diag_dir(d: DiagDirection, check: impl Fn(bool)) -> DiagDirection {
    if !is_valid_diag_direction(d) {
        check(false);
    }
    DiagDirection::from_underlying(2 ^ d.to_underlying())
}
/// `ChangeDiagDir`: applies a difference on a `DiagDirection`.
///
/// This function applies a difference on a `DiagDirection` and returns
/// the new `DiagDirection`.
pub fn change_diag_dir(
    d: DiagDirection,
    delta: DiagDirDiff,
    check: impl Fn(bool),
) -> DiagDirection {
    if !is_valid_diag_direction(d) {
        check(false);
    }
    /* Cast to uint so compiler can use bitmask. Result can never be negative. */
    DiagDirection::from_underlying(
        ((u32::from(d.to_underlying()) + u32::from(delta.to_underlying())) % 4) as u8,
    )
}
/// `DiagDirDifference`: calculate the difference between two `DiagDirection` values; how
/// the second direction drifts of the first one.
pub fn diag_dir_difference(
    d0: DiagDirection,
    d1: DiagDirection,
    check: impl Fn(bool),
) -> DiagDirDiff {
    if !is_valid_diag_direction(d0) {
        check(false);
    }
    if !is_valid_diag_direction(d1) {
        check(false);
    }
    /* Cast to uint so compiler can use bitmask. Result can never be negative. */
    DiagDirDiff::from_underlying(
        (u32::from(d0.to_underlying()).wrapping_sub(u32::from(d1.to_underlying())) % 4) as u8,
    )
}
/// `DirToDiagDir`: convert a `Direction` to a `DiagDirection`.
///
/// This function can be used to convert the 8-way `Direction` to
/// the 4-way `DiagDirection`. If the direction cannot be mapped its
/// "rounded clockwise". So `DIR_N` becomes `DIAGDIR_NE`.
pub fn dir_to_diag_dir(dir: Direction, check: impl Fn(bool)) -> DiagDirection {
    if !is_valid_direction(dir) {
        check(false);
    }
    DiagDirection::from_underlying(dir.to_underlying() >> 1)
}
/// `DiagDirToDir`: convert a `DiagDirection` to a `Direction`.
///
/// This function can be used to convert the 4-way `DiagDirection`
/// to the 8-way `Direction`. As 4-way are less than 8-way not all
/// possible directions can be calculated.
pub fn diag_dir_to_dir(dir: DiagDirection, check: impl Fn(bool)) -> Direction {
    if !is_valid_diag_direction(dir) {
        check(false);
    }
    Direction::from_underlying(dir.to_underlying().wrapping_mul(2).wrapping_add(1))
}
/// `XYNSToDiagDir`: convert an axis and a flag for north/south into a `DiagDirection`.
/// `ns` is north (0) or south (1).
#[allow(
    clippy::cast_possible_truncation,
    reason = "XYNSToDiagDir's (DiagDirection) cast of the promoted uint"
)]
pub fn xyns_to_diag_dir(xy: Axis, ns: u32, check: impl Fn(bool)) -> DiagDirection {
    if !is_valid_axis(xy) {
        check(false);
    }
    // `(DiagDirection)(xy * 3 ^ ns * 2)`, in the promoted `uint`.
    DiagDirection::from_underlying(
        (u32::from(xy.to_underlying()).wrapping_mul(3) ^ ns.wrapping_mul(2)) as u8,
    )
}
/// `OtherAxis`: select the other axis as provided.
///
/// This is basically the not-operator for the axis.
pub fn other_axis(a: Axis, check: impl Fn(bool)) -> Axis {
    if !is_valid_axis(a) {
        check(false);
    }
    Axis::from_underlying(a.to_underlying() ^ 1)
}
/// `DiagDirToAxis`: convert a `DiagDirection` to the axis.
///
/// This function returns the axis which belongs to the given
/// `DiagDirection`. The axis X belongs to the `DiagDirection`
/// north-east and south-west.
pub fn diag_dir_to_axis(d: DiagDirection, check: impl Fn(bool)) -> Axis {
    if !is_valid_diag_direction(d) {
        check(false);
    }
    Axis::from_underlying(d.to_underlying() & 1)
}
/// `AxisToDiagDir`: converts an `Axis` to a `DiagDirection`.
///
/// This function returns the `DiagDirection` which
/// belongs to the axis. As 2 directions are mapped to an axis
/// this function returns the one which points to south,
/// either south-west (on X axis) or south-east (on Y axis).
pub fn axis_to_diag_dir(a: Axis, check: impl Fn(bool)) -> DiagDirection {
    if !is_valid_axis(a) {
        check(false);
    }
    DiagDirection::from_underlying(2_u8.wrapping_sub(a.to_underlying()))
}
/// `AxisToDiagDirs`: converts an `Axis` to `DiagDirections`.
///
/// This function returns both `DiagDirections` which
/// belong to the axis.
pub fn axis_to_diag_dirs(a: Axis, check: impl Fn(bool)) -> DiagDirections {
    if !is_valid_axis(a) {
        check(false);
    }
    if a == Axis::AXIS_X {
        DiagDirections::from_element(DiagDirection::DIAGDIR_NE)
            | DiagDirections::from_element(DiagDirection::DIAGDIR_SW)
    } else {
        DiagDirections::from_element(DiagDirection::DIAGDIR_SE)
            | DiagDirections::from_element(DiagDirection::DIAGDIR_NW)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn diag_dir_difference_over_every_valid_pair() {
        // direction_func.h: how the second direction drifts of the first one,
        // DIAGDIRDIFF_SAME, _90RIGHT, _REVERSE or _90LEFT.
        let expected = [[0, 3, 2, 1], [1, 0, 3, 2], [2, 1, 0, 3], [3, 2, 1, 0]];
        for d0 in 0..4_u8 {
            for d1 in 0..4_u8 {
                assert_eq!(
                    diag_dir_difference(
                        DiagDirection::from_underlying(d0),
                        DiagDirection::from_underlying(d1),
                        |ok| assert!(ok)
                    ),
                    DiagDirDiff::from_underlying(expected[usize::from(d0)][usize::from(d1)]),
                    "DiagDirDifference({d0}, {d1})"
                );
            }
        }
        assert_eq!(
            diag_dir_difference(
                DiagDirection::DIAGDIR_NE,
                DiagDirection::DIAGDIR_SE,
                |ok| assert!(ok)
            ),
            DiagDirDiff::DIAGDIRDIFF_90LEFT
        );
    }

    #[test]
    fn native_assertion_policy_keeps_asserts_off_arithmetic() {
        let failures = Cell::new(0);
        let disabled = |ok: bool| {
            assert!(!ok);
            failures.set(failures.get() + 1);
        };
        assert_eq!(
            diag_dir_to_axis(DiagDirection::from_underlying(4), disabled),
            Axis::from_underlying(0)
        );
        assert_eq!(
            axis_to_diag_dir(Axis::from_underlying(3), disabled),
            DiagDirection::from_underlying(255)
        );
        assert_eq!(
            reverse_diag_dir(DiagDirection::from_underlying(4), disabled),
            DiagDirection::from_underlying(6)
        );
        assert_eq!(
            dir_to_diag_dir(Direction::from_underlying(8), disabled),
            DiagDirection::from_underlying(4)
        );
        assert_eq!(
            diag_dir_to_dir(DiagDirection::from_underlying(255), disabled),
            Direction::from_underlying(255)
        );
        assert_eq!(
            reverse_dir(Direction::from_underlying(8), disabled),
            Direction::from_underlying(12)
        );
        assert_eq!(failures.get(), 6);
    }
}
