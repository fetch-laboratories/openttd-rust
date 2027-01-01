/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Opt-in survey part of the network protocol (`network/network_survey.{cpp,h}`): builds the
//! JSON payload for previews and transmissions and sends it through [`crate::http::connect`].

use crate::debug::debug;
use crate::error_func::terminate_thrown;
use crate::http::{self, HttpCallback};
use crate::json::Value;
use crate::local_time::DateTime;
use crate::network_config::{NETWORK_SURVEY_VERSION, network_survey_uri_string};
use crate::services::Services;
use crate::settings_type::{ParticipateSurvey, settings_client};
use crate::survey;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

/// Compile-time survey key (`OPTION_SURVEY_KEY`), or empty when unset.
const SURVEY_KEY: &str = env!("OPENTTD_SURVEY_KEY");

/// `NetworkSurveyHandler::Reason`: why the survey is generated or transmitted.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Reason(u8);

impl Reason {
    /// User is previewing the survey result.
    pub(crate) const PREVIEW: Self = Self(0);
    /// User is leaving the game (but not exiting the application).
    pub(crate) const LEAVE: Self = Self(1);
    /// User is exiting the application.
    pub(crate) const EXIT: Self = Self(2);
    /// Game crashed.
    pub(crate) const CRASH: Self = Self(3);

    /// `SurveyReasonToString`: the text of each `NetworkSurveyHandler::Reason`.
    #[must_use]
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::LEAVE => "leave",
            Self::EXIT => "exit",
            Self::CRASH => "crash",
            _ => "preview",
        }
    }
}

/// Value of the JSON `"key"` field for a compile-time `key` and preview flag.
#[must_use]
fn survey_key_for_payload(key: &str, for_preview: bool) -> &str {
    if key.is_empty() {
        ""
    } else if for_preview {
        // We censor the key to avoid people trying to be "clever" and use it to send their own surveys.
        "(redacted)"
    } else {
        key
    }
}

/// Whether the survey has been transmitted (`NetworkSurveyHandler::transmitted`).
/// Once set to `true` it stays latched for the process, matching the original.
static TRANSMITTED: AtomicBool = AtomicBool::new(false);
/// Mutex for [`TRANSMITTED_CV`] (`NetworkSurveyHandler::mutex`).
static TRANSMIT_MUTEX: Mutex<()> = Mutex::new(());
/// Condition variable to inform changes to [`TRANSMITTED`] (`NetworkSurveyHandler::transmitted_cv`).
static TRANSMITTED_CV: Condvar = Condvar::new();

/// `HTTPCallback` for the survey connection (`NetworkSurveyHandler`).
struct SurveyHttpCallback;

impl HttpCallback for SurveyHttpCallback {
    fn on_failure(&self) {
        debug!(net, 1, "Survey: failed to send survey results");
        TRANSMITTED.store(true, Ordering::SeqCst);
        TRANSMITTED_CV.notify_all();
    }

    fn on_receive_data(&self, data: Option<&[u8]>) {
        if data.is_none() {
            debug!(net, 1, "Survey: survey results sent");
            TRANSMITTED.store(true, Ordering::SeqCst);
            TRANSMITTED_CV.notify_all();
        }
    }

    fn is_cancelled(&self) -> bool {
        false
    }
}

/// `NetworkSurveyHandler::CreatePayload`: create the JSON payload for the survey.
///
/// `for_preview` indents the result with 4 spaces and redacts any non-empty survey key.
pub(crate) fn create_payload(shared: &Services, reason: Reason, for_preview: bool) -> Vec<u8> {
    let mut root = Value::Null;

    root.set("schema", u32::from(NETWORK_SURVEY_VERSION).into());
    root.set("reason", reason.as_str().into());
    let date = format!("{} (UTC)", DateTime::utc().date_and_time());
    root.set("date", date.into());
    root.set(
        "key",
        survey_key_for_payload(SURVEY_KEY, for_preview).into(),
    );

    if let Some(session) = root.member(b"session") {
        survey::survey_game_session(session);
    }

    if let Some(info) = root.member(b"info") {
        if let Some(os) = info.member(b"os") {
            survey::survey_os(os);
        }
        if let Some(openttd) = info.member(b"openttd") {
            survey::survey_openttd(openttd, shared);
        }
        if let Some(configuration) = info.member(b"configuration") {
            survey::survey_configuration(configuration);
        }
        if let Some(font) = info.member(b"font") {
            survey::survey_font(font);
        }
        if let Some(compiler) = info.member(b"compiler") {
            survey::survey_compiler(compiler);
        }
        if let Some(libraries) = info.member(b"libraries") {
            survey::survey_libraries(libraries);
        }
        if let Some(plugins) = info.member(b"plugins") {
            survey::survey_plugins(plugins);
        }
    }

    if let Some(game) = root.member(b"game") {
        if let Some(timers) = game.member(b"timers") {
            survey::survey_timers(timers);
        }
        if let Some(companies) = game.member(b"companies") {
            survey::survey_companies(companies, shared);
        }
        if let Some(settings) = game.member(b"settings") {
            survey::survey_settings(settings, false);
        }
        if let Some(grfs) = game.member(b"grfs") {
            survey::survey_grfs(grfs);
        }
        if let Some(game_script) = game.member(b"game_script") {
            survey::survey_game_script(game_script);
        }
    }

    // For preview, we indent with 4 whitespaces to make things more readable.
    let indent = if for_preview { 4 } else { -1 };
    match root.dump(indent) {
        Ok(text) => text,
        Err(error) => terminate_thrown("JsonError", &error.to_string()),
    }
}

/// `_survey.CreatePayload(Reason::PREVIEW, true)` for `ShowSurveyResultTextfileWindow`.
#[must_use]
pub fn create_payload_preview() -> Vec<u8> {
    create_payload(crate::services_assert::shared(), Reason::PREVIEW, true)
}

/// `NetworkSurveyHandler::Transmit`: transmit the survey if the user opted in.
///
/// When `blocking` is `true`, pumps the network background loop for up to 2 seconds waiting for
/// the HTTP transfer to finish.
pub(crate) fn transmit(shared: &Services, reason: Reason, blocking: bool) {
    if settings_client().network.participate_survey.get() != ParticipateSurvey::PS_YES {
        debug!(
            net,
            5, "Survey: user is not participating in survey; skipping survey"
        );
        return;
    }

    debug!(net, 1, "Survey: sending survey results");
    let uri = network_survey_uri_string();
    let payload = create_payload(shared, reason, false);
    http::connect(&uri, Box::new(SurveyHttpCallback), payload);

    if blocking {
        let mut lock = TRANSMIT_MUTEX
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        // Block no longer than 2 seconds. If we failed to send the survey in that time, so be it.
        let end = Instant::now() + Duration::from_secs(2);

        while !TRANSMITTED.load(Ordering::SeqCst) && Instant::now() < end {
            crate::session::run_network_background_loop();
            let (guard, _) = TRANSMITTED_CV
                .wait_timeout(lock, Duration::from_millis(30))
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            lock = guard;
        }
    }
}

/// `_survey.Transmit(reason, blocking)` for `content_protocol-console.cpp` (#736).
#[unsafe(no_mangle)]
#[expect(
    unsafe_code,
    reason = "an export for the kept content-protocol fixture"
)]
pub extern "C" fn openttd_rust_network_survey_transmit(reason: u8, blocking: bool) {
    transmit(crate::services_assert::shared(), Reason(reason), blocking);
}

#[cfg(test)]
mod tests {
    use super::{Reason, survey_key_for_payload};

    #[test]
    fn reason_strings_match_original() {
        assert_eq!(Reason::PREVIEW.as_str(), "preview");
        assert_eq!(Reason::LEAVE.as_str(), "leave");
        assert_eq!(Reason::EXIT.as_str(), "exit");
        assert_eq!(Reason::CRASH.as_str(), "crash");
        assert_eq!(Reason(99).as_str(), "preview");
    }

    #[test]
    fn survey_key_redacts_only_non_empty_key_in_preview() {
        assert_eq!(survey_key_for_payload("", false), "");
        assert_eq!(survey_key_for_payload("", true), "");
        assert_eq!(survey_key_for_payload("secret-key", false), "secret-key");
        assert_eq!(survey_key_for_payload("secret-key", true), "(redacted)");
    }
}
