/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Values from `network/core/config.h`, and `config.cpp`: configuration of the connection strings
//! for network stuff using environment variables.

use crate::string_func::get_env;
use std::ffi::c_void;

/// `NetworkCoordinatorConnectionString`: get the connection string for the game coordinator from
/// the environment variable `OTTD_COORDINATOR_CS`, or when it has not been set a hard coded default
/// DNS hostname of the production server.
pub(crate) fn network_coordinator_connection_string() -> Vec<u8> {
    get_env("OTTD_COORDINATOR_CS").unwrap_or_else(|| b"coordinator.openttd.org".to_vec())
}

/// `NetworkStunConnectionString`: get the connection string for the STUN server from the
/// environment variable `OTTD_STUN_CS`, or when it has not been set a hard coded default DNS
/// hostname of the production server.
pub(crate) fn network_stun_connection_string() -> Vec<u8> {
    get_env("OTTD_STUN_CS").unwrap_or_else(|| b"stun.openttd.org".to_vec())
}

/// `NetworkContentServerConnectionString`: get the connection string for the content server from
/// the environment variable `OTTD_CONTENT_SERVER_CS`, or when it has not been set a hard coded
/// default DNS hostname of the production server.
pub(crate) fn network_content_server_connection_string() -> Vec<u8> {
    get_env("OTTD_CONTENT_SERVER_CS").unwrap_or_else(|| b"content.openttd.org".to_vec())
}

/// `NetworkContentMirrorUriString`: get the URI string for the content mirror from the environment
/// variable `OTTD_CONTENT_MIRROR_URI`, or when it has not been set a hard coded URI of the
/// production server.
pub(crate) fn network_content_mirror_uri_string() -> Vec<u8> {
    get_env("OTTD_CONTENT_MIRROR_URI")
        .unwrap_or_else(|| b"https://binaries.openttd.org/bananas".to_vec())
}

/// `NetworkSurveyUriString`: get the URI string for the survey from the environment variable
/// `OTTD_SURVEY_URI`, or when it has not been set a hard coded URI of the production server.
fn network_survey_uri_string() -> Vec<u8> {
    get_env("OTTD_SURVEY_URI")
        .unwrap_or_else(|| b"https://survey-participate.openttd.org/".to_vec())
}

/// `NetworkSurveyUriString` for C++, appended to `text`.
///
/// # Safety
/// `text` is a live `std::string` that nothing else uses for the call.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub unsafe extern "C" fn openttd_rust_network_survey_uri_string(text: *mut c_void) {
    // SAFETY: The caller's contract.
    unsafe { crate::string_services::append(text, &network_survey_uri_string()) };
}

/// Link with more details & privacy statement of the survey (`NETWORK_SURVEY_DETAILS_LINK`).
pub const NETWORK_SURVEY_DETAILS_LINK: &[u8] = b"https://survey.openttd.org/participate";

/// Maximum number of GRFs that can be sent.
///
/// This prevents `SERVER_INFO` from exceeding `TCP_MTU` (32767): its game info occupies 142 bytes
/// plus at most 100 per `NewGRF`, allowing roughly 326. Round down to 255 to avoid an odd limit.
/// Raising it also requires considering the uint8 `NetworkGameInfo` GRF count.
pub const NETWORK_MAX_GRF_COUNT: u32 = 255;

/// The default port of the Game Coordinator server (TCP) (`NETWORK_COORDINATOR_SERVER_PORT`).
pub const NETWORK_COORDINATOR_SERVER_PORT: u16 = 3976;
/// The default port of the STUN server (TCP) (`NETWORK_STUN_SERVER_PORT`).
pub const NETWORK_STUN_SERVER_PORT: u16 = 3975;
/// The default port of the TURN server (TCP) (`NETWORK_TURN_SERVER_PORT`).
pub const NETWORK_TURN_SERVER_PORT: u16 = 3974;
/// The default port of the game server (TCP & UDP) (`NETWORK_DEFAULT_PORT`).
pub const NETWORK_DEFAULT_PORT: u16 = 3979;
/// The default port of the content server (TCP) (`NETWORK_CONTENT_SERVER_PORT`).
pub const NETWORK_CONTENT_SERVER_PORT: u16 = 3978;
/// The default port for admin network (`NETWORK_ADMIN_PORT`).
pub const NETWORK_ADMIN_PORT: u16 = 3977;
/// What version of the admin network do we use? (`NETWORK_GAME_ADMIN_VERSION`).
pub const NETWORK_GAME_ADMIN_VERSION: u8 = 3;
/// The maximum length of the server name and map name, in bytes including '\0'
/// (`NETWORK_NAME_LENGTH`).
pub const NETWORK_NAME_LENGTH: usize = 80;
/// The maximum length of the host name, in bytes including '\0' (`NETWORK_HOSTNAME_LENGTH`).
pub const NETWORK_HOSTNAME_LENGTH: usize = 80;
/// The maximum length of the host name + port, in bytes including '\0'. The extra six is ":" + port
/// number (with a max of 65536) (`NETWORK_HOSTNAME_PORT_LENGTH`).
pub const NETWORK_HOSTNAME_PORT_LENGTH: usize = 80 + 6;

/// Revision string capacity, including its NUL.
pub const NETWORK_REVISION_LENGTH: usize = 33;
/// The maximum length of the password, in bytes including '\0' (`NETWORK_PASSWORD_LENGTH`).
pub const NETWORK_PASSWORD_LENGTH: usize = 33;
/// The maximum length of the error detail, in bytes including '\0'
/// (`NETWORK_ERROR_DETAIL_LENGTH`).
pub const NETWORK_ERROR_DETAIL_LENGTH: usize = 100;
/// The maximum length of the invite code, in bytes including '\0'
/// (`NETWORK_INVITE_CODE_LENGTH`).
pub const NETWORK_INVITE_CODE_LENGTH: usize = 64;
/// The maximum length of the invite code secret, in bytes including '\0'
/// (`NETWORK_INVITE_CODE_SECRET_LENGTH`).
pub const NETWORK_INVITE_CODE_SECRET_LENGTH: usize = 80;
/// The maximum length of a token, in bytes including '\0' (`NETWORK_TOKEN_LENGTH`).
pub const NETWORK_TOKEN_LENGTH: usize = 64;
/// The maximum length of the hexadecimal encoded secret keys, in bytes including '\0'
/// (`NETWORK_SECRET_KEY_LENGTH`).
pub const NETWORK_SECRET_KEY_LENGTH: usize = 32 * 2 + 1;
/// Client name capacity, including its NUL.
pub const NETWORK_CLIENT_NAME_LENGTH: usize = 25;

/// The maximum length of a rconsole command, in bytes including '\0' (`NETWORK_RCONCOMMAND_LENGTH`).
pub const NETWORK_RCONCOMMAND_LENGTH: usize = 500;

/// Chat string capacity, including its NUL.
pub const NETWORK_CHAT_LENGTH: usize = 900;
/// The maximum length of a receiving gamescript json string, in bytes including '\0'
/// (`NETWORK_GAMESCRIPT_JSON_LENGTH`).
pub const NETWORK_GAMESCRIPT_JSON_LENGTH: usize = 9000;
/// The maximum length of a content's filename, in bytes including '\0'.
pub const NETWORK_CONTENT_FILENAME_LENGTH: usize = 48;
/// The maximum length of a content's name, in bytes including '\0'.
pub const NETWORK_CONTENT_NAME_LENGTH: usize = 32;
/// The maximum length of a content's version, in bytes including '\0'.
pub const NETWORK_CONTENT_VERSION_LENGTH: usize = 16;
/// The maximum length of a content's url, in bytes including '\0'.
pub const NETWORK_CONTENT_URL_LENGTH: usize = 96;
/// The maximum length of a content's description, in bytes including '\0'.
pub const NETWORK_CONTENT_DESC_LENGTH: usize = 512;
/// The maximum length of a content's tag, in bytes including '\0'.
pub const NETWORK_CONTENT_TAG_LENGTH: usize = 32;

/// What version of game-info do we use? (`NETWORK_GAME_INFO_VERSION`)
pub const NETWORK_GAME_INFO_VERSION: u8 = 7;
/// What version of game-coordinator-protocol do we use? (`NETWORK_COORDINATOR_VERSION`)
pub const NETWORK_COORDINATOR_VERSION: u8 = 6;
/// Maximum length of the name of a GRF, in bytes including '\0' (`NETWORK_GRF_NAME_LENGTH`).
pub const NETWORK_GRF_NAME_LENGTH: usize = 80;

/// Number of bytes we can pack in a single UDP packet (`UDP_MTU`).
pub const UDP_MTU: usize = 1460;
/// Number of bytes in a single packet for backward compatibility (`COMPAT_MTU`).
pub const COMPAT_MTU: usize = 1460;
/* Technically a TCP packet could be 64 KiB, but the high bit is reserved for
 * significantly larger packets in the future, using a strategy like UTF-8.
 *
 * Packets up to 32 KiB have the high bit clear:
 * 00000000 00000000 0bbbbbbb aaaaaaaa -> aaaaaaaa 0bbbbbbb
 * Send_uint16(GB(size, 0, 15))
 *
 * Up to 1 GiB, the first uint16_t has a high bit set to request the next uint16_t:
 * 00dddddd cccccccc bbbbbbbb aaaaaaaa -> cccccccc 10dddddd aaaaaaaa bbbbbbbb
 * Send_uint16(GB(size, 16, 14) | 0b10 << 14)
 * Send_uint16(GB(size, 0, 16))
 */
/// Number of bytes in a single TCP packet (`TCP_MTU`).
pub const TCP_MTU: usize = 32767;

#[cfg(test)]
mod tests {
    use super::{
        network_content_mirror_uri_string, network_content_server_connection_string,
        network_coordinator_connection_string, network_stun_connection_string,
        network_survey_uri_string,
    };

    /// Set a variable of this process, or remove it.
    #[cfg(unix)]
    #[expect(unsafe_code, reason = "changes this test process's environment")]
    fn set(variable: &str, value: Option<&str>) {
        // SAFETY: The test's process runs no other thread that reads the environment.
        unsafe {
            match value {
                Some(value) => std::env::set_var(variable, value),
                None => std::env::remove_var(variable),
            }
        }
    }

    /// Set a variable of this process, or remove it: in the C library, whose own copy of the
    /// environment `getenv` reads. An empty value removes it as well.
    #[cfg(windows)]
    #[expect(unsafe_code, reason = "changes this test process's environment")]
    fn set(variable: &str, value: Option<&str>) {
        use std::ffi::{CString, c_char, c_int};
        unsafe extern "C" {
            fn _putenv_s(variable: *const c_char, value: *const c_char) -> c_int;
        }
        let [variable, value] =
            [variable, value.unwrap_or("")].map(|text| CString::new(text).expect("no NUL"));
        // SAFETY: Both strings end in a NUL, and the C library copies them.
        assert_eq!(unsafe { _putenv_s(variable.as_ptr(), value.as_ptr()) }, 0);
    }

    /// A variable, the function that reads it, and the original's default.
    type Name = (&'static str, fn() -> Vec<u8>, &'static str);

    /// Each name comes from its own variable on every call, and an empty variable counts as none.
    /// The defaults are the production servers', which nothing here contacts.
    #[test]
    fn server_names_come_from_the_environment_or_are_the_originals() {
        let names: [Name; 5] = [
            (
                "OTTD_COORDINATOR_CS",
                network_coordinator_connection_string,
                "coordinator.openttd.org",
            ),
            (
                "OTTD_STUN_CS",
                network_stun_connection_string,
                "stun.openttd.org",
            ),
            (
                "OTTD_CONTENT_SERVER_CS",
                network_content_server_connection_string,
                "content.openttd.org",
            ),
            (
                "OTTD_CONTENT_MIRROR_URI",
                network_content_mirror_uri_string,
                "https://binaries.openttd.org/bananas",
            ),
            (
                "OTTD_SURVEY_URI",
                network_survey_uri_string,
                "https://survey-participate.openttd.org/",
            ),
        ];
        for (variable, name, default) in names {
            let value = format!("127.0.0.1:{}", variable.len());
            set(variable, Some(&value));
            assert_eq!(name(), value.as_bytes(), "{variable}");
            for none in [Some(""), None] {
                set(variable, none);
                assert_eq!(name(), default.as_bytes(), "{variable}");
            }
        }
    }
}
