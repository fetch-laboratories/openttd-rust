/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Handling of the in-game console (`console_internal.h`, `console.cpp`): the registry of its
//! commands and aliases, its log file, where its output is redirected to, and the native table.
//! `console_func.rs` has the functions used outside of the console code.
//!
//! The table is bound once for the process, before `main`. Every state here is game state: the
//! game-state mutex or startup serializes it. A service may print, run a command or register
//! one, so no borrow of the registry or of the log file spans a call.

use crate::console_type::{CC_ERROR, CC_INFO};
use crate::debug::{Bytes, get_log_prefix};
use crate::game_state::{GameState, ServiceSlot};
use crate::network_type::{AdminID, ClientID};
use crate::news_func::Sink;
use crate::services::ByteSpan;
use crate::stdio::{self, FileHandle};
use crate::timer_game_common::ConsoleException;
use std::collections::BTreeMap;
use std::ffi::c_void;

/// `ICON_CMDLN_SIZE`: maximum length of a typed in command.
pub(crate) const ICON_CMDLN_SIZE: usize = 1024;

/// Return values of console hooks ([`IConsoleHook`]).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConsoleHookResult(u8);
impl ConsoleHookResult {
    /// Allow command execution.
    pub const CHR_ALLOW: Self = Self(0);
    /// Disallow command execution.
    pub const CHR_DISALLOW: Self = Self(1);
    /// Hide the existence of the command.
    pub const CHR_HIDE: Self = Self(2);
}

/// `IConsoleHook *`: a hook, whose argument is whether to tell why it disallows.
pub type IConsoleHook = extern "C" fn(bool) -> ConsoleHookResult;

/// A command stopped on a native exception, which the caller's [`ConsoleException`] slot holds:
/// everything that called it returns without doing more, up to the C++ frame that rethrows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Threw;

/// `IConsoleCmdProc *`: the process executed when a command is typed.
#[derive(Clone, Copy)]
pub(crate) enum IConsoleCmdProc {
    /// A process in Rust: whether it succeeded.
    Rust(fn(&[&[u8]]) -> bool),
    /// A process in Rust that runs commands itself, for which it gets the slot of the exception.
    RustCaller(fn(&[&[u8]], *mut ConsoleException) -> Result<bool, Threw>),
    /// The C++ function, by its address.
    Native(*const c_void),
}

impl IConsoleCmdProc {
    /// Call the process.
    pub(crate) fn call(
        self,
        argv: &[&[u8]],
        exception: *mut ConsoleException,
    ) -> Result<bool, Threw> {
        match self {
            Self::Rust(proc) => Ok(proc(argv)),
            Self::RustCaller(proc) => proc(argv, exception),
            Self::Native(proc) => {
                let argv: Vec<ByteSpan> = argv.iter().map(|arg| ByteSpan::of(arg)).collect();
                match (services().run_command)(proc, argv.as_ptr(), argv.len(), exception.cast()) {
                    0 => Ok(false),
                    1 => Ok(true),
                    _ => Err(Threw),
                }
            }
        }
    }
}

/// `IConsoleCmd`: commands are commands, or functions. They get executed once and any effect they
/// produce are carried out. The arguments to the commands are given to them, each input word
/// separated by a double-quote (") is an argument. If you want to handle multiple words as one,
/// enclose them in double-quotes eg. `say "hello everybody"`.
#[derive(Clone)]
pub(crate) struct IConsoleCmd {
    /// name of command
    pub(crate) name: Vec<u8>,
    /// process executed when command is typed
    pub(crate) proc: IConsoleCmdProc,
    /// any special trigger action that needs executing
    pub(crate) hook: Option<IConsoleHook>,
}

/// `IConsoleAlias`: aliases are like shortcuts for complex functions, variable assignments, etc.
/// You can use a simple alias to rename a longer command (eg `set` for `setting` for example),
/// or concatenate more commands into one (eg. `ng` for `load %A; unpause; debug_level 5`).
/// Aliases can parse the arguments given to them in the command line.
/// - `%A - %Z` substitute arguments 1 t/m 26
/// - `%+` lists all parameters keeping them separated
/// - `%!` also lists all parameters but presenting them to the aliased command as one argument
/// - `;` allows for combining commands (see example `ng`)
#[derive(Clone)]
pub(crate) struct IConsoleAlias {
    /// name of the alias
    pub(crate) name: Vec<u8>,
    /// command(s) that is/are being aliased
    pub(crate) cmdline: Vec<u8>,
}

/// `IConsole::Commands()`: the commands by their names without underscores.
static COMMANDS: GameState<BTreeMap<Vec<u8>, IConsoleCmd>> = GameState::new(BTreeMap::new());
/// `IConsole::Aliases()`: the aliases by their names without underscores.
static ALIASES: GameState<BTreeMap<Vec<u8>, IConsoleAlias>> = GameState::new(BTreeMap::new());

/// Use `IConsole::Commands()` in place; `use_list` calls nothing.
#[expect(unsafe_code, reason = "a borrow of the serialized registry")]
fn with_commands<R>(use_list: impl FnOnce(&mut BTreeMap<Vec<u8>, IConsoleCmd>) -> R) -> R {
    // SAFETY: The module's contract; the borrow ends with `use_list`.
    use_list(unsafe { &mut *COMMANDS.get() })
}

/// Use `IConsole::Aliases()` in place, as [`with_commands`].
#[expect(unsafe_code, reason = "a borrow of the serialized registry")]
fn with_aliases<R>(use_list: impl FnOnce(&mut BTreeMap<Vec<u8>, IConsoleAlias>) -> R) -> R {
    // SAFETY: As `with_commands`.
    use_list(unsafe { &mut *ALIASES.get() })
}

/// `RemoveUnderscores`: creates a copy of a string with underscores removed from it.
fn remove_underscores(name: &[u8]) -> Vec<u8> {
    name.iter().copied().filter(|&c| c != b'_').collect()
}

/// `IConsole::CmdRegister`: register a new command to be used in the console. `name` is the name
/// of the command that will be used, `proc` the function that will be called upon execution of
/// command.
pub(crate) fn cmd_register(name: &[u8], proc: IConsoleCmdProc, hook: Option<IConsoleHook>) {
    with_commands(|commands| {
        commands
            .entry(remove_underscores(name))
            .or_insert_with(|| IConsoleCmd {
                name: name.to_vec(),
                proc,
                hook,
            });
    });
}

/// `IConsole::CmdGet`: find the command pointed to by its string, and return what `read` takes
/// from it, or `None` on failure.
pub(crate) fn cmd_get<R>(name: &[u8], read: impl FnOnce(&IConsoleCmd) -> R) -> Option<R> {
    with_commands(|commands| commands.get(&remove_underscores(name)).map(read))
}

/// `IConsole::AliasRegister`: register a an alias for an already existing command in the console.
/// `name` is the name of the alias that will be used, `cmd` the name of the command that `name`
/// will be alias of.
pub(crate) fn alias_register(name: &[u8], cmd: &[u8]) {
    let inserted = with_aliases(|aliases| {
        let mut inserted = false;
        aliases.entry(remove_underscores(name)).or_insert_with(|| {
            inserted = true;
            IConsoleAlias {
                name: name.to_vec(),
                cmdline: cmd.to_vec(),
            }
        });
        inserted
    });
    if !inserted {
        crate::console_func::iconsole_print!(
            CC_ERROR,
            "An alias with the name '{}' already exists.",
            Bytes(name)
        );
    }
}

/// `IConsole::AliasGet`: find the alias pointed to by its string, and return what `access` takes
/// from it, or `None` on failure.
pub(crate) fn alias_get<R>(name: &[u8], access: impl FnOnce(&mut IConsoleAlias) -> R) -> Option<R> {
    with_aliases(|aliases| aliases.get_mut(&remove_underscores(name)).map(access))
}

/// The commands in the order of `IConsole::Commands()`, copied for a loop that prints them or
/// asks their hooks.
pub(crate) fn commands() -> Vec<IConsoleCmd> {
    with_commands(|commands| commands.values().cloned().collect())
}

/// The aliases in the order of `IConsole::Aliases()`, as [`commands`].
pub(crate) fn aliases() -> Vec<IConsoleAlias> {
    with_aliases(|aliases| aliases.values().cloned().collect())
}

/// `_iconsole_output_file`.
static ICONSOLE_OUTPUT_FILE: GameState<Option<FileHandle>> = GameState::new(None);

/// `_iconsole_output_file = file`, which closes the file it had; whether there is one now.
#[expect(unsafe_code, reason = "a store to the serialized static")]
pub(crate) fn set_iconsole_output_file(file: Option<FileHandle>) -> bool {
    let open = file.is_some();
    // SAFETY: The module's contract; no borrow of the static is live.
    drop(unsafe { ICONSOLE_OUTPUT_FILE.get().replace(file) });
    open
}

/// `_iconsole_output_file`'s `FILE *`, if it has a value.
#[expect(unsafe_code, reason = "a load from the serialized static")]
fn iconsole_output_file() -> Option<*mut c_void> {
    // SAFETY: The module's contract; the borrow ends with the load.
    unsafe { (*ICONSOLE_OUTPUT_FILE.get()).as_ref() }.map(FileHandle::as_ptr)
}

/// `IConsoleWriteToLogFile`.
pub(crate) fn iconsole_write_to_log_file(string: &[u8]) {
    if let Some(file) = iconsole_output_file() {
        // if there is an console output file ... also print it there
        let mut line = get_log_prefix(false).into_bytes();
        line.extend_from_slice(string);
        line.push(b'\n');
        if !stdio::print(file, &line) {
            set_iconsole_output_file(None);
            crate::console_func::iconsole_print(
                CC_ERROR,
                b"Cannot write to console log file; closing the log file.",
            );
        }
    }
}

/// `CloseConsoleLogIfActive`: whether there was a log file to close.
pub(crate) fn close_console_log_if_active() -> bool {
    if iconsole_output_file().is_some() {
        crate::console_func::iconsole_print(CC_INFO, b"Console log file closed.");
        set_iconsole_output_file(None);
        return true;
    }

    false
}

/// `_redirect_console_to_client`: if not invalid, redirect the console output to a client. C++
/// reads and writes it in place.
#[unsafe(export_name = "_redirect_console_to_client")]
#[expect(unsafe_code, reason = "a static C++ uses by its symbol")]
static REDIRECT_CONSOLE_TO_CLIENT: GameState<ClientID> =
    GameState::new(ClientID::INVALID_CLIENT_ID);

/// `_redirect_console_to_admin`: redirection of the (remote) console to the admin. C++ reads and
/// writes it in place.
#[unsafe(export_name = "_redirect_console_to_admin")]
#[expect(unsafe_code, reason = "a static C++ uses by its symbol")]
static REDIRECT_CONSOLE_TO_ADMIN: GameState<AdminID> = GameState::new(AdminID::Invalid);

/// `_redirect_console_to_client`.
#[expect(unsafe_code, reason = "a load from the serialized static")]
pub(crate) fn redirect_console_to_client() -> ClientID {
    // SAFETY: The module's contract; one load.
    unsafe { REDIRECT_CONSOLE_TO_CLIENT.get().read() }
}

/// `_redirect_console_to_admin`.
#[expect(unsafe_code, reason = "a load from the serialized static")]
pub(crate) fn redirect_console_to_admin() -> AdminID {
    // SAFETY: The module's contract; one load.
    unsafe { REDIRECT_CONSOLE_TO_ADMIN.get().read() }
}

/// Redirect the console's output to nowhere.
#[expect(unsafe_code, reason = "stores to the serialized statics")]
pub(crate) fn reset_redirects() {
    // SAFETY: The module's contract; two stores.
    unsafe {
        REDIRECT_CONSOLE_TO_CLIENT
            .get()
            .write(ClientID::INVALID_CLIENT_ID);
        REDIRECT_CONSOLE_TO_ADMIN.get().write(AdminID::Invalid);
    }
}

crate::abi::service_table! {
    fn abi_service_table;
    /// What the console, debug output and the `NewGRF` profiler reach in C++.
    "OpenTTDConsoleServices" ["console"] => pub struct Services {
        /// `NetworkAdminConsole(origin, string)`.
        pub admin_console: extern "C" fn(ByteSpan, ByteSpan),
        /// Whether an active admin has automatic updates of `ADMIN_UPDATE_CONSOLE`: the loop of
        /// `DebugReconsiderSendRemoteMessages`.
        pub admin_console_updates: extern "C" fn() -> bool,
        /// `IConsoleClearBuffer()`.
        pub clear_buffer: extern "C" fn(),
        /// `IConsoleClose()`.
        pub close: extern "C" fn(),
        /// `DoZoomInOutWindow(how, w)`.
        pub do_zoom_in_out_window: extern "C" fn(u8, *mut crate::window_func::Window),
        /// `IConsoleGUIFree`.
        pub gui_free: extern "C" fn(),
        /// `IConsoleGUIInit`.
        pub gui_init: extern "C" fn(),
        /// `IConsoleGUIPrint(colour_code, string)`.
        pub gui_print: extern "C" fn(u16, ByteSpan),
        /// `IsValidConsoleColour(c)`, which only an assertion asks.
        pub is_valid_console_colour: extern "C" fn(u16) -> bool,
        /// `MakeScreenshot(t, name, width, height)`.
        pub make_screenshot: extern "C" fn(u8, ByteSpan, u32, u32),
        /// `_network_dedicated`.
        pub network_dedicated: *const bool,
        /// `SlErrorCorrupt(msg)`, whose exception goes to the slot, a [`ConsoleException`].
        pub raise_corrupt: extern "C" fn(ByteSpan, *mut c_void),
        /// `proc(argv)` of a C++ command: 0 for false, 1 for true, and 2 when it threw, with the
        /// exception in the slot, a [`ConsoleException`].
        pub run_command:
            extern "C" fn(*const c_void, *const ByteSpan, usize, *mut c_void) -> u8,
        /// `SaveOrLoad(filename, SLO_SAVE, DFT_GAME_FILE, sb)`.
        pub save_or_load: extern "C" fn(ByteSpan, u8) -> u8,
        /// `NetworkServerSendAdminRcon(admin_index, colour_code, string)`.
        pub server_send_admin_rcon: extern "C" fn(u8, u16, ByteSpan),
        /// `NetworkServerSendRcon(client_id, colour_code, string)`.
        pub server_send_rcon: extern "C" fn(u32, u16, ByteSpan),
        /// `_file_to_saveload.Set(item)`.
        pub set_file_to_saveload: extern "C" fn(*const crate::fios::FiosItem),
        /// The shared table, for the settings and the tick counter.
        pub shared: *const crate::services::Services,
        /// `StartNewGameWithoutGUI(seed)`.
        pub start_new_game_without_gui: extern "C" fn(u32),
        /// `IConsoleStdLibRegister`: the commands that are C++'s.
        pub std_lib_register: extern "C" fn(),
    }
}

impl Services {
    /// The shared table.
    #[expect(unsafe_code, reason = "the process-lifetime shared table")]
    pub(crate) fn shared(&self) -> &crate::services::Services {
        // SAFETY: The table links the process-lifetime shared table.
        unsafe { &*self.shared }
    }

    /// `_network_dedicated`.
    #[expect(unsafe_code, reason = "a load of the process-wide variable")]
    pub(crate) fn network_dedicated(&self) -> bool {
        // SAFETY: The table links the process-wide variable; one load.
        unsafe { self.network_dedicated.read() }
    }
}

/// The bound table; the native table binds before `main`, and a test binds its own.
static SERVICES: ServiceSlot<Services> = ServiceSlot::null();

/// Bind `services`, a table of a test's own.
#[cfg(test)]
pub(crate) fn bind(services: &'static Services) {
    SERVICES.exchange(services);
}

/// The bound table; a call before the native table binds aborts.
#[expect(unsafe_code, reason = "reads the process-wide slot")]
pub(crate) fn services() -> &'static Services {
    // SAFETY: The slot holds null or a table that lives for the process; it is bound before
    // `main`.
    let table = unsafe { *SERVICES.get() };
    if table.is_null() {
        std::process::abort();
    }
    // SAFETY: As above.
    unsafe { &*table }
}

/// Bind the native table during static initialization.
///
/// # Safety
/// `services` lives for the process.
#[expect(
    unsafe_code,
    reason = "the binding export and its process-lifetime pointer contract"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_console_bind(services: *const Services) {
    // The caller's contract: the table lives for the process.
    SERVICES.exchange(services);
}

/// `IConsole::CmdRegister` for C++.
///
/// # Safety
/// `name` views live bytes, and `proc` is an `IConsoleCmdProc *`.
#[expect(unsafe_code, reason = "export over the caller's live bytes")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_console_cmd_register(
    name: ByteSpan,
    proc: *const c_void,
    hook: Option<IConsoleHook>,
) {
    // SAFETY: This function's contract.
    let name = unsafe { name.bytes() };
    cmd_register(name, IConsoleCmdProc::Native(proc), hook);
}

/// The names of the commands, then of the aliases, that start with `query`, each in the order of
/// its list: what `ConsoleAutoCompletion::GetSuggestions` suggests. `sink` takes each of them.
///
/// # Safety
/// `query` views live bytes, and `sink` reaches nothing of the console.
#[expect(
    unsafe_code,
    reason = "export over the caller's live bytes and the serialized registry"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_console_suggestions(
    query: ByteSpan,
    sink: Sink,
    target: *mut c_void,
) {
    // SAFETY: This function's contract.
    let query = unsafe { query.bytes() };
    let suggest = |name: &[u8]| {
        if name.starts_with(query) {
            sink(target, name.as_ptr(), name.len());
        }
    };
    // SAFETY: The module's contract; `sink` starts no borrow of the registry, and these end here.
    let (commands, aliases) = unsafe { (&*COMMANDS.get(), &*ALIASES.get()) };
    for command in commands.values() {
        suggest(&command.name);
    }
    for alias in aliases.values() {
        suggest(&alias.name);
    }
}

/// `CloseConsoleLogIfActive` for the Windows crash handler.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_console_close_log() -> u8 {
    u8::from(close_console_log_if_active())
}
