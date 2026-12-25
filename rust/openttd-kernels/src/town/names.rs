/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Town names (`townname.cpp`): generation, validation and retry policy. `strings.rs`
//! formats the built-in names.
use super::founding::observed;
use super::{TOWN_POOL, Town};
use crate::industrytype::NativeVec;
use crate::services::{ByteSpan, Services};
use crate::strings::{append_string, uncaught};
use crate::strings_internal::OutOfRange;
use crate::strings_type::{StringID, StringParameterData::Integer};
use crate::town_type::MAX_LENGTH_TOWN_NAME_CHARS;
use crate::townname_type::TownNameParams;
use crate::witness as w;

/// Read a `ByteSpan` as a byte slice.
///
/// # Safety
/// Input bytes live for the synchronous call; empty native spans may be null.
pub(super) unsafe fn bytes<'a>(value: ByteSpan) -> &'a [u8] {
    // SAFETY: Producer guarantees readable bytes and full byte count.
    unsafe { value.bytes() }
}
/// `Town::name`: the town's custom name, empty when it has none.
/// # Safety
/// The town is live. The returned view lasts until its next name mutation or destruction.
pub(crate) unsafe fn town_name(t: *const Town) -> ByteSpan {
    // SAFETY: The caller's contract.
    ByteSpan::of(unsafe { &(*t).name })
}
/// `t->name = text`: set the town's custom name.
/// # Safety
/// The owner is live and exclusively mutable; input bytes are readable for this call and may alias the current name.
pub(crate) unsafe fn set_town_name(state: *mut Town, text: ByteSpan) {
    w::hit(w::TOWN_NAME_SET);
    // SAFETY: The caller's contract; the assignment allows a view of this same name.
    unsafe { NativeVec::assign(&raw mut (*state).name, text.data, text.size) };
}
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_town_names_new() -> *mut crate::townname_type::TownNames {
    Box::into_raw(Box::default())
}
/// # Safety
/// The pointer is a live scratch allocation returned by `names_new`, consumed exactly once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_names_destroy(
    names: *mut crate::townname_type::TownNames,
) {
    // SAFETY: Exactly one destruction of the native facade's owned scratch.
    unsafe {
        drop(Box::from_raw(names));
    }
}
/// # Safety
/// The scratch allocation is exclusively owned for this call and input bytes remain readable until copied.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_names_insert(
    names: *mut crate::townname_type::TownNames,
    text: ByteSpan,
) {
    // SAFETY: Native facade owns call-local scratch; input survives this copy.
    unsafe {
        (*names).insert(bytes(text).to_vec());
    }
}
/// # Safety
/// The scratch allocation is live and exclusively owned for this synchronous call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_names_clear(
    names: *mut crate::townname_type::TownNames,
) {
    // SAFETY: Native facade supplies its exclusively owned invocation scratch.
    unsafe {
        (*names).clear();
    }
}
/// Verifies this custom name is unique. Only custom names are checked
/// (`town_cmd.cpp::IsUniqueTownName`). Return true if the name is unique.
pub(super) unsafe fn is_unique_town_name(name: ByteSpan) -> bool {
    // SAFETY: Each live town's name is read while nothing changes it; `name` is readable.
    TOWN_POOL.iter().all(|t| unsafe {
        let custom = bytes(town_name(t));
        custom.is_empty() || custom != bytes(name)
    })
}
/// `townname.cpp::GetTownName`: fills `builder` with specified town name. `townnameparts` is the
/// 'Encoded' town name.
#[expect(
    unsafe_code,
    reason = "reads the town-name list under the game-state mutex"
)]
fn append_town_name(
    builder: &mut Vec<u8>,
    par: &TownNameParams,
    townnameparts: u32,
) -> Result<(), OutOfRange> {
    if par.grfid == 0 {
        return observed!(append_string(
            builder,
            StringID::from_base(u32::from(par.r#type)),
            [Integer(u64::from(townnameparts))]
        ));
    }

    // SAFETY: The caller holds the game-state mutex, which serializes the town-name list.
    unsafe {
        crate::newgrf_townname::grf_town_name_generate(
            &mut |part| builder.extend_from_slice(part),
            par.grfid,
            par.r#type,
            townnameparts,
        );
    }
    Ok(())
}
/// `townname.cpp::GetTownName`: get the town name for the given parameters and parts.
fn get_town_name(par: &TownNameParams, townnameparts: u32) -> Vec<u8> {
    let mut result = Vec::new();
    uncaught(append_town_name(&mut result, par, townnameparts));
    result
}
/// `townname.cpp::GetTownName`: fills `builder` with the generated name of the given town.
/// # Safety
/// `t` is a live town.
#[expect(unsafe_code, reason = "field loads of the live town")]
pub(crate) unsafe fn append_town_name_of(
    builder: &mut Vec<u8>,
    t: *const Town,
) -> Result<(), OutOfRange> {
    // SAFETY: The caller's contract; the borrow ends before the generator runs.
    let (par, townnameparts) = unsafe { (TownNameParams::from_town(&*t), (*t).townnameparts) };
    append_town_name(builder, &par, townnameparts)
}
/// `townname.cpp::GetTownName`: the generated name of the given town.
/// # Safety
/// `t` is a live town.
#[expect(unsafe_code, reason = "names the live town")]
pub(super) unsafe fn get_town_name_of(t: *const Town) -> Vec<u8> {
    let mut result = Vec::new();
    // SAFETY: The caller's contract.
    uncaught(unsafe { append_town_name_of(&mut result, t) });
    result
}

/// `GetTownName(t)` for C++: append the name to `result`, a `std::string`.
///
/// # Safety
/// `t` is a live town and `result` a live `std::string`.
#[expect(unsafe_code, reason = "an export over the live town and the result")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_get_town_name(t: *const Town, result: *mut std::ffi::c_void) {
    // SAFETY: This function's contract.
    unsafe { crate::string_services::append(result, &get_town_name_of(t)) };
}

/// `GetTownName(par, townnameparts)` for C++: append the name to `result`, a `std::string`.
///
/// # Safety
/// `par` is readable and `result` a live `std::string`.
#[expect(
    unsafe_code,
    reason = "an export over the caller's parameters and result"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_get_town_name_with_params(
    par: *const TownNameParams,
    townnameparts: u32,
    result: *mut std::ffi::c_void,
) {
    // SAFETY: This function's contract.
    unsafe { crate::string_services::append(result, &get_town_name(&*par, townnameparts)) };
}

/// Verifies the town name is valid and unique (`townname.cpp::VerifyTownName`).
/// `seed` holds the random bits; `names`, when present, checks a generated name's
/// uniqueness against the set. Return true iff the name is valid and unique.
pub(super) unsafe fn verify_town_name(
    s: &Services,
    seed: u32,
    params: *const TownNameParams,
    names: *mut crate::townname_type::TownNames,
) -> bool {
    // SAFETY: The caller's live parameters.
    let candidate = get_town_name(unsafe { &*params }, seed);
    // Check size and width.
    if observed!((s.utf8_length)(candidate.as_ptr(), candidate.len()))
        >= MAX_LENGTH_TOWN_NAME_CHARS as usize
    {
        return false;
    }
    if !names.is_null() {
        // SAFETY: Invocation-local scratch. Like std::set::find, rejected names
        // allocate no additional buffer; an accepted name alone becomes owned.
        unsafe {
            if (*names).contains(&candidate) {
                return false;
            }
            (*names).insert(candidate);
        }
        return true;
    }
    for t in TOWN_POOL.iter() {
        // We cannot just compare the numbers: several numbers may map to one name.
        // SAFETY: A live town; the view of its custom name ends with the comparison, and none is
        // held across the generator.
        let duplicate = unsafe {
            if (*t).name.is_empty() {
                get_town_name_of(t) == candidate
            } else {
                bytes(town_name(t)) == candidate
            }
        };
        if duplicate {
            w::hit(w::TOWN_NAME_DUPLICATE);
            return false;
        }
    }
    true
}
/// Generates valid town name (`townname.cpp::GenerateTownName`).
/// If a name is generated, it is stored in `result`; `names`, when present, checks
/// its uniqueness against the set. Return true iff a name was generated.
pub(crate) unsafe fn generate_town_name(
    s: &Services,
    random: *mut crate::random_func::Randomizer,
    result: *mut u32,
    params: *const crate::townname_type::TownNameParams,
    names: *mut crate::townname_type::TownNames,
) -> bool {
    // Do not set the number of tries too low: once names run out, we try this
    // loop only once before stopping town generation. Do not set it too high
    // either: checking all the other towns can take considerable time (10000
    // is too much).
    for _ in 0..1000 {
        // SAFETY: The caller's live randomizer, which nothing else draws from during the call.
        let seed = unsafe { &mut *random }.next();
        // SAFETY: Call-local scratch; successful seeds alone update output.
        if unsafe { verify_town_name(s, seed, params, names) } {
            unsafe {
                result.write(seed);
            }
            return true;
        }
        w::hit(w::TOWN_NAME_RETRY);
    }
    w::hit(w::TOWN_NAME_EXHAUSTED);
    false
}

/// # Safety
/// The table and parameters remain live. Optional scratch is exclusively owned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_verify_name_abi(
    s: *const Services,
    seed: u32,
    params: *const crate::townname_type::TownNameParams,
    names: *mut crate::townname_type::TownNames,
) -> u8 {
    // SAFETY: This function's contract.
    u8::from(unsafe { verify_town_name(&*s, seed, params, names) })
}
/// # Safety
/// The table, Randomizer and output remain live and writable as applicable. Optional scratch is exclusive; rejected seeds leave output untouched.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_generate_name_abi(
    s: *const Services,
    random: *mut crate::random_func::Randomizer,
    result: *mut u32,
    params: *const crate::townname_type::TownNameParams,
    names: *mut crate::townname_type::TownNames,
) -> u8 {
    // SAFETY: This function's contract.
    u8::from(unsafe { generate_town_name(&*s, random, result, params, names) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::town_type::TownID;
    #[test]
    fn canonical_name_retains_all_bytes_and_self_assignment() {
        let mut owner = super::super::record::fixture::town(TownID::from_base(0));
        let input: Vec<u8> = (0..=255).collect();
        unsafe {
            set_town_name(
                &raw mut owner,
                ByteSpan {
                    data: input.as_ptr(),
                    size: input.len(),
                },
            );
            let view = town_name(&raw const owner);
            assert_eq!(bytes(view), input);
            set_town_name(&raw mut owner, view);
            assert_eq!(bytes(town_name(&raw const owner)), input);
            set_town_name(
                &raw mut owner,
                ByteSpan {
                    data: std::ptr::null(),
                    size: 0,
                },
            );
            assert!(owner.name.is_empty());
        }
    }
}
