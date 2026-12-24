/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Clone-name suffix policy with platform-long parsing.
use super::CommonServices;
use crate::services::ByteSpan;
use crate::vehicle::VehicleRef;
use std::ffi::c_long;
use std::io::Write;
/// `CloneVehicleName`: clone the custom name of a vehicle, adding or
/// incrementing a number.
///
/// # Safety
/// Live source/destination vehicles and immutable services. Native parsing runs
/// the original `from_chars<long>`/assert protocol; no owner borrow spans it.
pub(super) unsafe fn clone_name(
    s: &CommonServices,
    parse: extern "C" fn(ByteSpan) -> c_long,
    source: VehicleRef,
    destination: VehicleRef,
) {
    let name = source.name();
    let mut buf = Vec::new();
    /* Find the position of the first digit in the last group of digits. */
    let mut position = name.size;
    {
        let bytes = if name.size == 0 {
            &[]
        } else {
            // SAFETY: Source name remains live and unmodified until it is copied.
            unsafe { std::slice::from_raw_parts(name.data, name.size) }
        };
        /* The design of UTF-8 lets this work simply without having to check
         * for UTF-8 sequences. */
        while position > 0 && bytes[position - 1].is_ascii_digit() {
            position -= 1;
        }
        buf.extend_from_slice(&bytes[..position]);
    }
    /* Format buffer and determine starting number. */
    let mut padding = 0_u8;
    let mut number: c_long;
    if position == name.size {
        /* No digit at the end, so start at number 2. */
        buf.push(b' ');
        number = 2;
    } else {
        /* Found digits, parse them and start at the next number. */
        padding = name.size.wrapping_sub(position) as u8;
        let suffix = ByteSpan {
            // SAFETY: Position lies within the live source-name byte span.
            data: unsafe { name.data.add(position) },
            size: name.size - position,
        };
        number = parse(suffix).wrapping_add(1);
    }
    /* Check if this name is already taken. */
    for _ in 0..1000 {
        let mut new_name = buf.clone();
        write!(
            &mut new_name,
            "{number:0width$}",
            width = usize::from(padding)
        )
        .expect("writing formatted bytes to Vec cannot fail");
        // No reference to the name survives its observation or assignment.
        let proposed = ByteSpan {
            data: new_name.as_ptr(),
            size: new_name.len(),
        };
        /* Check the name is unique. */
        if unsafe { super::unique_name(s.base, proposed) } {
            destination.set_name(proposed);
            break;
        }
        number = number.wrapping_add(1);
    }
    /* All done. If we didn't find a name, it'll just use its default. */
}
