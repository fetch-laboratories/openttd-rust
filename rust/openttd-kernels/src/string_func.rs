/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Shared helpers from `string_func.h`.

/// `GetEnv`: the environment variable, and nothing when it is empty.
#[cfg(unix)]
pub(crate) fn get_env(variable: &str) -> Option<Vec<u8>> {
    let value = crate::stdio::fs2ottd(&std::env::var_os(variable)?);
    (!value.is_empty()).then_some(value)
}

/// `IsPrintable`, including surrogate and sprite codepoints.
pub fn is_printable(codepoint: u32) -> bool {
    codepoint >= 0x20
        && !(crate::control_codes::SCC_CONTROL_START..=crate::control_codes::SCC_CONTROL_END)
            .contains(&codepoint)
}

/// `IsValidChar`: only allow certain keys. You can define the filter to be used. This makes
/// sure no invalid keys can get into an editbox, like BELL.
pub fn is_valid_char(key: u32, afilter: crate::string_type::CharSetFilter) -> bool {
    use crate::string_type::CharSetFilter;
    match afilter {
        CharSetFilter::CS_ALPHANUMERAL => is_printable(key),
        CharSetFilter::CS_NUMERAL => (u32::from(b'0')..=u32::from(b'9')).contains(&key),
        CharSetFilter::CS_NUMERAL_SPACE => {
            (u32::from(b'0')..=u32::from(b'9')).contains(&key) || key == u32::from(b' ')
        }
        CharSetFilter::CS_NUMERAL_SIGNED => {
            (u32::from(b'0')..=u32::from(b'9')).contains(&key) || key == u32::from(b'-')
        }
        CharSetFilter::CS_ALPHA => {
            is_printable(key) && !(u32::from(b'0')..=u32::from(b'9')).contains(&key)
        }
        CharSetFilter::CS_HEXADECIMAL => {
            (u32::from(b'0')..=u32::from(b'9')).contains(&key)
                || (u32::from(b'a')..=u32::from(b'f')).contains(&key)
                || (u32::from(b'A')..=u32::from(b'F')).contains(&key)
        }
        _ => crate::services_assert::not_reached(),
    }
}
