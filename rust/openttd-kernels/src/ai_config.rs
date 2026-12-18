/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `ai_config.cpp`: the configurations of the AIs, and the slots that own them.
//!
//! The slots are the original's `_settings_newgame.script_config.ai`,
//! `_settings_game.script_config.ai` and each company's `Company::ai_config`. A running
//! slot is filled only for a live company: `AI::StartNew` and the `AIPL` load fill it for a
//! valid company, and `Company::~Company` releases it as its last statement, where the
//! member was destroyed. The records and their contract are `script_config`'s; every entry
//! runs under the game-state mutex or at startup.

use crate::company_type::{CompanyID, MAX_COMPANIES};
use crate::game_state::GameState;
use crate::openttd::GameMode;
use crate::script_config::{ScriptConfig, ScriptSettingSource, Slot, reset_slot};
use crate::script_info::ScriptInfoKind;
use crate::services_assert::native_assert;

/// The AI slots of one `ScriptConfigSettings`: the settings per company.
struct Slots([Slot; MAX_COMPANIES as usize]);

/// The owners of every AI configuration.
struct Configs {
    /// `_settings_newgame.script_config.ai`.
    newgame: Slots,
    /// `_settings_game.script_config.ai`.
    game: Slots,
    /// `Company::ai_config` of each company: the configuration of its running AI.
    running: Slots,
}

/// The AI configurations; the module's contract.
static CONFIGS: GameState<Configs> = GameState::new(Configs {
    newgame: Slots([Slot::EMPTY; MAX_COMPANIES as usize]),
    game: Slots([Slot::EMPTY; MAX_COMPANIES as usize]),
    running: Slots([Slot::EMPTY; MAX_COMPANIES as usize]),
});

/// The AI configurations.
///
/// # Safety
/// The module's contract: the borrow ends within the entry, before any native call.
#[expect(unsafe_code, reason = "the process-wide slots")]
unsafe fn configs() -> &'static mut Configs {
    // SAFETY: The caller's contract.
    unsafe { &mut *CONFIGS.get() }
}

/// The slot of `company` in the settings `source` names: `_settings_newgame` for
/// `SSS_FORCE_NEWGAME`, `_settings_game` otherwise.
fn settings_slot(
    configs: &mut Configs,
    company: CompanyID,
    source: ScriptSettingSource,
) -> &mut Slot {
    let slots = if source == ScriptSettingSource::SSS_FORCE_NEWGAME {
        &mut configs.newgame
    } else {
        &mut configs.game
    };
    &mut slots.0[usize::from(company.base())]
}

/// `AIConfig::GetConfig`: get the config of a company.
#[expect(unsafe_code, reason = "the process-wide slots")]
pub(crate) fn get_config(company: CompanyID, source: ScriptSettingSource) -> *mut ScriptConfig {
    native_assert!(company < MAX_COMPANIES);

    let mut source = source;
    if source == ScriptSettingSource::SSS_DEFAULT
        && crate::session::game_mode() == GameMode::GM_MENU
    {
        source = ScriptSettingSource::SSS_FORCE_NEWGAME;
    }

    // SAFETY: The module's contract; the borrow ends with the entry.
    let configs = unsafe { configs() };
    if source == ScriptSettingSource::SSS_DEFAULT {
        // A filled running slot belongs to a valid company: `Company::GetIfValid(company)`
        // and its `ai_config` in one.
        let config = configs.running.0[usize::from(company.base())].get();
        if !config.is_null() {
            return config;
        }
    }

    settings_slot(configs, company, source).get_or_create(ScriptInfoKind::AI_INFO)
}

/// `AIConfig::GetConfig` for C++ callers.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_ai_config_get(company: CompanyID, source: u8) -> *mut ScriptConfig {
    get_config(company, ScriptSettingSource::from_base(source))
}

/// `Company::Get(company)->ai_config.get()`: the configuration of the company's running
/// AI, or null.
#[expect(unsafe_code, reason = "the exported symbol and the process-wide slots")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_ai_config_running(company: CompanyID) -> *mut ScriptConfig {
    running(company)
}

/// `Company::Get(company)->ai_config.get()`: the running AI's configuration, or null.
#[expect(unsafe_code, reason = "the process-wide slots")]
fn running(company: CompanyID) -> *mut ScriptConfig {
    // SAFETY: The module's contract; the borrow ends with the read.
    unsafe { configs() }.running.0[usize::from(company.base())].get()
}

/// `AI::StartNew`'s configuration: the running one, or else a new one copied from the
/// current game's, which `GetConfig` creates if there is none.
#[expect(unsafe_code, reason = "the exported symbol and the process-wide slots")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_ai_config_start(company: CompanyID) -> *mut ScriptConfig {
    let config = running(company);
    if !config.is_null() {
        return config;
    }
    let source = get_config(company, ScriptSettingSource::SSS_FORCE_GAME);
    // SAFETY: The module's contract; `source` is a live record of another slot, and the
    // borrows end with the copy.
    unsafe {
        let copy = (*source).copy();
        configs().running.0[usize::from(company.base())].set(copy)
    }
}

/// `c->ai_config.reset()`: release the running configuration, from `AI::Stop` and
/// `Company::~Company`.
#[expect(unsafe_code, reason = "the exported symbol and the process-wide slots")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_ai_config_release(company: CompanyID) {
    // SAFETY: The module's contract; the release frees load data through a callback that
    // reaches no configuration.
    unsafe { configs() }.running.0[usize::from(company.base())].reset();
}

/// `Company::Get(index)->ai_config = std::make_unique<AIConfig>()`: the `AIPL` load's new
/// running configuration.
#[expect(unsafe_code, reason = "the exported symbol and the process-wide slots")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_ai_config_load_running(company: CompanyID) -> *mut ScriptConfig {
    // SAFETY: As `openttd_rust_ai_config_release`.
    unsafe { configs() }.running.0[usize::from(company.base())]
        .set(ScriptConfig::new(ScriptInfoKind::AI_INFO))
}

/// `std::swap(GetGameSettings().script_config.ai[a], GetGameSettings().script_config.ai[b])`:
/// the configuration window's move buttons. The records keep their addresses.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_ai_config_swap(a: CompanyID, b: CompanyID) {
    swap(a, b);
}

/// `std::swap` of the AI slots of `a` and `b` in `GetGameSettings()`: the new game's in the
/// menu, the current game's otherwise.
#[expect(unsafe_code, reason = "the process-wide slots")]
fn swap(a: CompanyID, b: CompanyID) {
    // SAFETY: The module's contract; the borrow ends with the swap.
    let configs = unsafe { configs() };
    let slots = if crate::session::game_mode() == GameMode::GM_MENU {
        &mut configs.newgame
    } else {
        &mut configs.game
    };
    slots.0.swap(usize::from(a.base()), usize::from(b.base()));
}

/// The settings slots of `AI::ResetConfig` for `company`: the current game's, forced to the
/// exact version, then the new game's.
#[expect(unsafe_code, reason = "the exported symbol and the process-wide slots")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_ai_config_reset_settings(company: CompanyID) {
    /* Check for both newgame as current game if we can reload the AIInfo inside
     *  the AIConfig. If not, remove the AI from the list (which will assign
     *  a random new AI on reload). */
    // SAFETY: The module's contract; each borrow ends with its slot's reset, which calls
    // only the scanner lookup, `Debug` and a load-data release.
    let game = unsafe { &configs().game.0[usize::from(company.base())] };
    reset_slot(game, true);
    // SAFETY: As above.
    let newgame = unsafe { &configs().newgame.0[usize::from(company.base())] };
    reset_slot(newgame, false);
}

/// The configuration part of `AI::Uninitialize(false)`: reset both settings' slots of each
/// company.
#[expect(unsafe_code, reason = "the exported symbol and the process-wide slots")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_ai_config_reset_all() {
    let mut c = CompanyID::Begin;
    while c < MAX_COMPANIES {
        // SAFETY: As `openttd_rust_ai_config_release`.
        let configs = unsafe { configs() };
        configs.game.0[usize::from(c.base())].reset();
        configs.newgame.0[usize::from(c.base())].reset();
        c.increment();
    }
}

/// The AI part of `_settings_game = _settings_newgame`: copy every new-game slot that holds
/// a configuration.
#[expect(unsafe_code, reason = "the process-wide slots")]
pub(crate) fn publish_newgame() {
    // SAFETY: The module's contract; the copies call nothing.
    let configs = unsafe { configs() };
    for (target, source) in configs.game.0.iter_mut().zip(&configs.newgame.0) {
        target.copy_from(source);
    }
}

/// `_settings_game.script_config.ai[c].reset()` of `MakeNewgameSettingsLive`.
#[expect(unsafe_code, reason = "the process-wide slots")]
pub(crate) fn reset_game(company: CompanyID) {
    // SAFETY: As `openttd_rust_ai_config_release`.
    unsafe { configs() }.game.0[usize::from(company.base())].reset();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Empty every AI slot.
    fn clear() {
        openttd_rust_ai_config_reset_all();
        let mut c = CompanyID::Begin;
        while c < MAX_COMPANIES {
            openttd_rust_ai_config_release(c);
            c.increment();
        }
    }

    /// The company of index `n`.
    fn c(n: u8) -> CompanyID {
        CompanyID::from_base(n)
    }

    /// `get_config` with the session in `mode`.
    fn get_in(
        mode: GameMode,
        company: CompanyID,
        source: ScriptSettingSource,
    ) -> *mut ScriptConfig {
        let saved = crate::session::game_mode();
        crate::session::set_game_mode(mode);
        let config = get_config(company, source);
        crate::session::set_game_mode(saved);
        config
    }

    /// `swap` in `mode`.
    fn swap_in(mode: GameMode, a: u8, b: u8) {
        let saved = crate::session::game_mode();
        crate::session::set_game_mode(mode);
        swap(c(a), c(b));
        crate::session::set_game_mode(saved);
    }

    /// Test 5: the default source reads the new-game slot in the menu, and otherwise the
    /// running slot, then the current game's; a forced source ignores the running slot; an
    /// empty slot is created on first use and kept.
    #[test]
    #[expect(unsafe_code, reason = "reads the slots' live records")]
    fn get_config_picks_the_slot_and_creates_it() {
        const DEFAULT: ScriptSettingSource = ScriptSettingSource::SSS_DEFAULT;
        const NEWGAME: ScriptSettingSource = ScriptSettingSource::SSS_FORCE_NEWGAME;
        const GAME: ScriptSettingSource = ScriptSettingSource::SSS_FORCE_GAME;
        let _statics = crate::script_config::tests::statics();
        clear();

        let newgame = get_in(GameMode::GM_MENU, c(3), DEFAULT);
        assert!(!newgame.is_null());
        // SAFETY: The slot's live record.
        let record = unsafe { &*newgame };
        assert_eq!(record.kind, ScriptInfoKind::AI_INFO);
        assert_eq!(record.version, -1);
        assert!(record.info.is_null());
        assert_eq!(
            get_in(GameMode::GM_NORMAL, c(3), NEWGAME),
            newgame,
            "created once"
        );
        let game = get_in(GameMode::GM_NORMAL, c(3), DEFAULT);
        assert_ne!(game, newgame);
        assert_eq!(get_in(GameMode::GM_MENU, c(3), GAME), game);

        let running = openttd_rust_ai_config_load_running(c(3));
        assert_eq!(openttd_rust_ai_config_running(c(3)), running);
        assert_eq!(
            get_in(GameMode::GM_NORMAL, c(3), DEFAULT),
            running,
            "the running AI's"
        );
        assert_eq!(
            get_in(GameMode::GM_MENU, c(3), DEFAULT),
            newgame,
            "not in the menu"
        );
        assert_eq!(
            get_in(GameMode::GM_NORMAL, c(3), GAME),
            game,
            "not when forced"
        );
        assert!(openttd_rust_ai_config_running(c(4)).is_null());
        assert_eq!(
            openttd_rust_ai_config_start(c(3)),
            running,
            "a running config is kept"
        );
        openttd_rust_ai_config_release(c(3));
        assert!(openttd_rust_ai_config_running(c(3)).is_null());
        assert_eq!(get_in(GameMode::GM_NORMAL, c(3), DEFAULT), game);

        let started = openttd_rust_ai_config_start(c(5));
        assert_ne!(
            started,
            get_in(GameMode::GM_NORMAL, c(5), GAME),
            "a copy of the game's"
        );
        assert_eq!(get_in(GameMode::GM_NORMAL, c(5), DEFAULT), started);
        clear();
    }

    /// Test 4: the move buttons swap two slots of the new-game settings in the menu and of
    /// the current game's otherwise, and the records keep their addresses.
    #[test]
    fn swap_moves_the_records_between_slots() {
        const NEWGAME: ScriptSettingSource = ScriptSettingSource::SSS_FORCE_NEWGAME;
        const GAME: ScriptSettingSource = ScriptSettingSource::SSS_FORCE_GAME;
        let _statics = crate::script_config::tests::statics();
        clear();
        let get = |company, source| get_in(GameMode::GM_NORMAL, c(company), source);
        let (new1, new2) = (get(1, NEWGAME), get(2, NEWGAME));
        let (game1, game2) = (get(1, GAME), get(2, GAME));

        swap_in(GameMode::GM_MENU, 1, 2);
        assert_eq!((get(1, NEWGAME), get(2, NEWGAME)), (new2, new1));
        assert_eq!((get(1, GAME), get(2, GAME)), (game1, game2));

        swap_in(GameMode::GM_NORMAL, 2, 1);
        assert_eq!((get(1, GAME), get(2, GAME)), (game2, game1));
        assert_eq!((get(1, NEWGAME), get(2, NEWGAME)), (new2, new1));

        // An empty slot swaps too: the record moves and the empty slot is created anew.
        swap_in(GameMode::GM_NORMAL, 2, 7);
        assert_eq!(get(7, GAME), game1);
        let created = get(2, GAME);
        assert!(!created.is_null());
        assert_ne!(created, game1);
        clear();
    }
}
