/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Handling of printing debug messages (`debug.h`, `debug.cpp`) and `GrfMsg` from `newgrf.h`.
//!
//! The levels are statics that C++'s `Debug` macro reads in place, as [`debug!`] does here: it
//! formats only when the level passes, so arguments are evaluated where the original evaluates
//! them. Rust `format_args!` matches `fmt` for the specifiers in use on unsigned integers,
//! `bool` and ASCII text. Native bytes, such as file names and `{:c}` arguments, go through
//! [`Bytes`] and [`Char`], which keep every byte.
//!
//! Any thread prints. A level is one atomic, whose loads race with console writes exactly as the
//! original's do; the queue of remote messages is behind a mutex, and only the game loop's thread
//! drains it.
use crate::console_type::CC_DEBUG;
use crate::fileio_func::fio_fopen_file;
use crate::fileio_type::Subdirectory;
use crate::local_time::DateTime;
use crate::network_admin::update_frequency;
use crate::services::ByteSpan;
use crate::settings_type::settings_client;
use crate::stdio::{self, FileHandle};
use crate::tcp_admin::{AdminUpdateFrequency, AdminUpdateType};
use openttd_core::string_consumer::StringConsumer;
use std::ffi::c_int;
use std::fmt::{self, Write as _};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError, RwLock};

/// One element of `_debug_levels`.
struct DebugLevel {
    /// The facility's name.
    name: &'static str,
    /// Its level.
    level: &'static AtomicI32,
}

/// Declare the debug levels, in the order of `_debug_levels`.
macro_rules! debug_levels {
    ($($name:ident $level:ident $symbol:literal;)*) => {
        $(
            #[doc = concat!("`", $symbol, "`, which C++ reads in place.")]
            #[unsafe(export_name = $symbol)]
            #[expect(unsafe_code, reason = "a static C++ reads by its symbol")]
            static $level: AtomicI32 = AtomicI32::new(0);
        )*
        /// The level of each category, by the name `Debug` gives it.
        #[derive(Debug)]
        pub struct Levels {
            $(
                #[doc = concat!("`", $symbol, "`.")]
                pub $name: &'static AtomicI32,
            )*
        }
        /// The one [`Levels`].
        const LEVELS: Levels = Levels { $($name: &$level,)* };
        /// `_debug_levels`.
        static DEBUG_LEVELS: &[DebugLevel] = &[
            $(DebugLevel { name: stringify!($name), level: LEVELS.$name },)*
        ];
    };
}
debug_levels! {
    driver DEBUG_DRIVER_LEVEL "_debug_driver_level";
    grf DEBUG_GRF_LEVEL "_debug_grf_level";
    map DEBUG_MAP_LEVEL "_debug_map_level";
    misc DEBUG_MISC_LEVEL "_debug_misc_level";
    net DEBUG_NET_LEVEL "_debug_net_level";
    sprite DEBUG_SPRITE_LEVEL "_debug_sprite_level";
    oldloader DEBUG_OLDLOADER_LEVEL "_debug_oldloader_level";
    yapf DEBUG_YAPF_LEVEL "_debug_yapf_level";
    fontcache DEBUG_FONTCACHE_LEVEL "_debug_fontcache_level";
    script DEBUG_SCRIPT_LEVEL "_debug_script_level";
    sl DEBUG_SL_LEVEL "_debug_sl_level";
    gamelog DEBUG_GAMELOG_LEVEL "_debug_gamelog_level";
    desync DEBUG_DESYNC_LEVEL "_debug_desync_level";
    console DEBUG_CONSOLE_LEVEL "_debug_console_level";
}

/// Current `_debug_<category>_level`, loaded at the macro's observation point.
#[inline]
pub fn level(category: fn(&Levels) -> &'static AtomicI32) -> c_int {
    category(&LEVELS).load(Ordering::Relaxed)
}

/// Bytes at or above 0x80 from [`Bytes`] and [`Char`] travel through `fmt` as these
/// private-use scalars and leave the sink as the original byte. Format strings and other
/// arguments are ASCII, so they never contain them.
const ESCAPE: u32 = 0xF700;

fn escape(byte: u8) -> char {
    if byte < 0x80 {
        char::from(byte)
    } else {
        char::from_u32(ESCAPE + u32::from(byte)).unwrap_or(char::REPLACEMENT_CHARACTER)
    }
}

/// Native bytes formatted with `{}`, kept as they are, such as `std::string` file names.
pub(crate) struct Bytes<'a>(pub &'a [u8]);
impl fmt::Display for Bytes<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0
            .iter()
            .try_for_each(|&byte| f.write_char(escape(byte)))
    }
}

/// An integer formatted with `fmt`'s `{:c}`: its low byte, as `char` conversion keeps it.
pub(crate) struct Char(pub u8);
impl fmt::Display for Char {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_char(escape(self.0))
    }
}

/// A signed integer formatted with `fmt`'s `{:x}`: a minus sign before the magnitude's digits,
/// with zero padding after the sign, where Rust's `{:x}` writes the two's complement.
pub(crate) struct SignedHex(pub i32);
impl fmt::LowerHex for SignedHex {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut digits = [0u8; 8];
        let mut magnitude = self.0.unsigned_abs();
        let mut start = digits.len();
        loop {
            start -= 1;
            digits[start] = b"0123456789abcdef"[(magnitude % 16) as usize];
            magnitude /= 16;
            if magnitude == 0 {
                break;
            }
        }
        // The digits are ASCII.
        let digits = std::str::from_utf8(&digits[start..]).unwrap_or_default();
        f.pad_integral(self.0 >= 0, "", digits)
    }
}

struct MessageBytes(Vec<u8>);
impl fmt::Write for MessageBytes {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for c in s.chars() {
            match u32::from(c).checked_sub(ESCAPE) {
                Some(byte @ 0x80..=0xFF) => self.0.push(byte.to_le_bytes()[0]),
                _ => self
                    .0
                    .extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes()),
            }
        }
        Ok(())
    }
}

/// The message bytes `fmt::format` would produce.
pub(crate) fn format(args: fmt::Arguments<'_>) -> Vec<u8> {
    let mut sink = MessageBytes(Vec::new());
    // Neither the sink nor any argument's `Display` reports an error.
    let _ = sink.write_fmt(args);
    sink.0
}

/// `QueuedDebugItem`: element in the queue of debug messages that have to be passed to either
/// `NetworkAdminConsole` or `IConsolePrint`.
struct QueuedDebugItem {
    /// The used debug level.
    level: &'static [u8],
    /// The actual formatted message.
    message: Vec<u8>,
}

/// The queues of [`QueuedDebugItem`]s.
struct RemoteConsole {
    /// `_debug_remote_console_queue`: queue for debug messages to be passed to
    /// `NetworkAdminConsole` or `IConsolePrint`.
    queue: Vec<QueuedDebugItem>,
    /// `_debug_remote_console_queue_spare`: spare queue to swap with `queue`.
    spare: Vec<QueuedDebugItem>,
}

/// `_debug_remote_console`: whether we need to send data to either `NetworkAdminConsole` or
/// `IConsolePrint`.
static DEBUG_REMOTE_CONSOLE: AtomicBool = AtomicBool::new(false);
/// `_debug_remote_console_mutex` with what it guards.
static DEBUG_REMOTE_CONSOLE_QUEUES: Mutex<RemoteConsole> = Mutex::new(RemoteConsole {
    queue: Vec::new(),
    spare: Vec::new(),
});

/// `std::lock_guard`. A panic aborts, so no lock is ever poisoned.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `commands-out.log`, or what became of its one opening.
static COMMANDS_OUT: OnceLock<Option<Mutex<FileHandle>>> = OnceLock::new();

/// The type of [`debug_print`].
pub type DebugPrint = extern "C" fn(category: ByteSpan, level: c_int, message: ByteSpan);

/// The function that prints every debug line. A test replaces it to read the lines.
static DEBUG_PRINT: RwLock<DebugPrint> = RwLock::new(debug_print);

/// Replace the function that prints every debug line, and return the one it replaces.
#[cfg(any(test, feature = "native-test-support"))]
pub(crate) fn exchange_debug_print(print: DebugPrint) -> DebugPrint {
    let mut current = DEBUG_PRINT.write().unwrap_or_else(PoisonError::into_inner);
    std::mem::replace(&mut current, print)
}

/// Pass a debug line to [`DEBUG_PRINT`]'s function.
fn print_line(category: ByteSpan, level: c_int, message: &[u8]) {
    let print = *DEBUG_PRINT.read().unwrap_or_else(PoisonError::into_inner);
    print(category, level, ByteSpan::of(message));
}

/// `DebugPrint(category, level, message)`: internal function for outputting the debug line.
/// `category` views a string of the program, which the queue keeps.
#[expect(unsafe_code, reason = "reads the caller's live bytes")]
extern "C" fn debug_print(category: ByteSpan, level: c_int, message: ByteSpan) {
    // SAFETY: Every caller passes a category that lives for the process and a message that lives
    // for the call.
    let (category, message): (&'static [u8], &[u8]) =
        unsafe { (category.bytes(), message.bytes()) };
    let mut line = get_log_prefix(true).into_bytes();
    if category == b"desync" && level != 0 {
        let file = COMMANDS_OUT.get_or_init(|| {
            fio_fopen_file(b"commands-out.log", b"wb", Subdirectory::AUTOSAVE_DIR, None)
                .map(Mutex::new)
        });
        let Some(file) = file else { return };
        let file = lock(file);

        line.extend_from_slice(message);
        line.push(b'\n');
        stdio::print(file.as_ptr(), &line);
        stdio::flush_file(file.as_ptr());
    } else {
        line.extend(format(format_args!(
            "dbg: [{}:{}] {}\n",
            Bytes(category),
            level,
            Bytes(message)
        )));
        stdio::print(stdio::stderr(), &line);

        if DEBUG_REMOTE_CONSOLE.load(Ordering::SeqCst) {
            // Only add to the queue when there is at least one consumer of the data.
            lock(&DEBUG_REMOTE_CONSOLE_QUEUES)
                .queue
                .push(QueuedDebugItem {
                    level: category,
                    message: message.to_vec(),
                });
        }
    }
}

/// `DebugPrint(category, level, fmt::format(...))`.
pub fn print(category: &'static str, level: c_int, args: fmt::Arguments<'_>) {
    print_line(ByteSpan::of(category.as_bytes()), level, &format(args));
}

/// `GrfMsgI(severity, fmt::format(...))`: `Debug` function dedicated to newGRF debugging
/// messages. Function is essentially the same as `Debug(grf, severity, ...)` with the addition of
/// `file:line` information when parsing grf files.
/// NOTE: for the above reason(s) `GrfMsg` should ONLY be used for loading/parsing grf files, not
/// for runtime debug messages as there is no file information available during that time.
#[expect(
    unsafe_code,
    reason = "loads from the loader's `_cur_gps` and its config"
)]
pub(crate) fn grf_msg_print(severity: c_int, args: fmt::Arguments<'_>) {
    let msg = format(args);
    let config = crate::newgrf_loading::cur_grfconfig();
    if config.is_null() {
        debug!(grf, severity, "{}", Bytes(&msg));
    } else {
        // SAFETY: A file is loading, so its config is live; `_cur_gps` is a static that only this
        // thread uses. The borrow of the name ends with the line's text.
        let line = unsafe {
            format(format_args!(
                "[{}:{}] {}",
                Bytes(&(*config).filename),
                (*crate::newgrf_loading::cur_gps()).nfo_line,
                Bytes(&msg)
            ))
        };
        debug!(grf, severity, "{}", Bytes(&line));
    }
}

/// `Debug(category, level, format, ...)`: level 0 always prints.
#[macro_export]
macro_rules! debug {
    ($category:ident, $level:expr, $($arg:tt)+) => {{
        let level: ::std::ffi::c_int = $level;
        if level == 0 || $crate::gui_api::debug_level(|s| s.$category) >= level {
            $crate::gui_api::debug_print(stringify!($category), level, format_args!($($arg)+));
        }
    }};
}
pub use debug;

/// `GrfMsg(severity, format, ...)`: gated on `_debug_grf_level` like `Debug(grf, ...)`.
macro_rules! grf_msg {
    ($severity:expr, $($arg:tt)+) => {{
        let severity: ::std::ffi::c_int = $severity;
        if severity == 0 || $crate::debug::level(|s| s.grf) >= severity {
            $crate::debug::grf_msg_print(severity, format_args!($($arg)+));
        }
    }};
}
pub(crate) use grf_msg;

/// `DumpDebugFacilityNames`: dump the available debug facility names in the help text.
pub(crate) fn dump_debug_facility_names() -> String {
    let names: Vec<&str> = DEBUG_LEVELS.iter().map(|level| level.name).collect();
    format!("List of debug facility names:\n{}\n\n", names.join(", "))
}

/// `SetDebugString`: set debugging levels by parsing the text in `s`. For setting individual
/// levels a string like `net=3,grf=6` should be used. If the string starts with a number, the
/// number is used as global debugging level. `error_func` takes the text of a parse error.
pub(crate) fn set_debug_string(s: &[u8], error_func: impl FnOnce(&[u8])) {
    const LOWERCASE_LETTERS: &[u8] = b"abcdefghijklmnopqrstuvwxyz";
    const LOWERCASE_LETTERS_AND_DIGITS: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";

    let mut consumer = StringConsumer::new(s);

    /* Store planned changes into map during parse */
    let mut new_levels = vec![None; DEBUG_LEVELS.len()];

    /* Global debugging level? */
    if let Some(level) = consumer.try_read_integer_base::<c_int>(10) {
        new_levels.fill(Some(level));
    }

    /* Individual levels */
    while consumer.any_bytes_left() {
        consumer.skip_until_char_in(LOWERCASE_LETTERS);
        if !consumer.any_bytes_left() {
            break;
        }

        /* Find the level by name. */
        let key = consumer.read_until_char_not_in(LOWERCASE_LETTERS);
        let Some(it) = DEBUG_LEVELS
            .iter()
            .position(|level| level.name.as_bytes() == key)
        else {
            error_func(&format(format_args!(
                "Unknown debug level '{}'",
                Bytes(key)
            )));
            return;
        };

        /* Do not skip lowercase letters, so 'net misc=2' won't be resolved
         * to setting 'net=2' and leaving misc untouched. */
        consumer.skip_until_char_in(LOWERCASE_LETTERS_AND_DIGITS);
        let Some(level) = consumer.try_read_integer_base::<c_int>(10) else {
            error_func(&format(format_args!(
                "Level for '{}' must be a valid integer.",
                Bytes(key)
            )));
            return;
        };

        new_levels[it] = Some(level);
    }

    /* Apply the changes after parse is successful */
    for (debug_level, new_level) in DEBUG_LEVELS.iter().zip(new_levels) {
        if let Some(level) = new_level {
            debug_level.level.store(level, Ordering::Relaxed);
        }
    }
}

/// `GetDebugString`: print out the current debug-level. Just return a string with the values of
/// all the debug categories.
pub(crate) fn get_debug_string() -> String {
    let levels: Vec<String> = DEBUG_LEVELS
        .iter()
        .map(|debug_level| {
            format!(
                "{}={}",
                debug_level.name,
                debug_level.level.load(Ordering::Relaxed)
            )
        })
        .collect();
    levels.join(", ")
}

/// `GetLogPrefix`: get the prefix for logs. If `show_date_in_logs` or `force` is enabled it
/// returns the date, otherwise it returns an empty string.
pub(crate) fn get_log_prefix(force: bool) -> String {
    if force || settings_client().gui.show_date_in_logs.get() {
        format!("[{}] ", DateTime::local().date_and_time())
    } else {
        String::new()
    }
}

/// `DebugSendRemoteMessages`: send the queued `Debug` messages to either `NetworkAdminConsole` or
/// `IConsolePrint` from the `GameLoop` thread to prevent concurrent accesses to both the
/// `NetworkAdmin`'s packet queue as well as `IConsolePrint`'s buffers.
///
/// This is to be called from the `GameLoop` thread.
pub(crate) fn debug_send_remote_messages() {
    if !DEBUG_REMOTE_CONSOLE.load(Ordering::SeqCst) {
        return;
    }

    let mut items = {
        let mut queues = lock(&DEBUG_REMOTE_CONSOLE_QUEUES);
        let spare = std::mem::take(&mut queues.spare);
        std::mem::replace(&mut queues.queue, spare)
    };

    /* The lock is free here: both consumers may print debug messages of their own. */
    for item in &items {
        crate::network_admin::network_admin_console(item.level, &item.message);
        if settings_client().gui.developer.get() >= 2 {
            crate::console_func::iconsole_print!(
                CC_DEBUG,
                "dbg: [{}] {}",
                Bytes(item.level),
                Bytes(&item.message)
            );
        }
    }

    items.clear();
    lock(&DEBUG_REMOTE_CONSOLE_QUEUES).spare = items;
}

/// `DebugReconsiderSendRemoteMessages`: reconsider whether we need to send debug messages to
/// either `NetworkAdminConsole` or `IConsolePrint`. The former is when they have enabled console
/// handling whereas the latter depends on the `gui.developer` setting's value.
///
/// This is to be called from the `GameLoop` thread.
pub(crate) fn debug_reconsider_send_remote_messages() {
    let enable = settings_client().gui.developer.get() >= 2
        || crate::network_admin::iterate_active().any(|admin| {
            update_frequency(admin, AdminUpdateType::ADMIN_UPDATE_CONSOLE)
                .test(AdminUpdateFrequency::Automatic)
        });

    DEBUG_REMOTE_CONSOLE.store(enable, Ordering::SeqCst);
}

/* Exports for the C++ functions of debug.h. */

/// `DebugPrint`.
///
/// # Safety
/// `category` views bytes that live for the process, `message` live bytes.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live bytes")]
pub unsafe extern "C" fn openttd_rust_debug_print(
    category: ByteSpan,
    level: c_int,
    message: ByteSpan,
) {
    // SAFETY: This function's contract.
    print_line(category, level, unsafe { message.bytes() });
}

#[cfg(test)]
pub(crate) mod tests {
    use super::{
        Bytes, Char, DEBUG_DESYNC_LEVEL, DEBUG_FONTCACHE_LEVEL, DEBUG_GRF_LEVEL, DEBUG_LEVELS,
        DEBUG_MISC_LEVEL, DEBUG_NET_LEVEL, DEBUG_REMOTE_CONSOLE, DEBUG_SPRITE_LEVEL, SignedHex,
        debug_print, exchange_debug_print, format,
    };
    use crate::services::ByteSpan;
    use std::cell::RefCell;
    use std::ffi::c_int;
    use std::sync::Once;
    use std::sync::atomic::Ordering;

    /// Sees each message as it is made.
    type Observer = fn(&[u8]);
    thread_local! {
        static LINES: RefCell<Vec<(String, c_int, Vec<u8>)>> = const { RefCell::new(Vec::new()) };
        static OBSERVER: std::cell::Cell<Option<Observer>> = const { std::cell::Cell::new(None) };
        /// The packets that an admin's socket queued.
        static SENT: RefCell<Vec<Vec<u8>>> = const { RefCell::new(Vec::new()) };
    }
    extern "C" fn record(category: ByteSpan, level: c_int, message: ByteSpan) {
        let category = crate::news_func::testing::bytes(category);
        let message = crate::news_func::testing::bytes(message);
        if let Some(observe) = OBSERVER.get() {
            observe(&message);
        }
        LINES.with(|l| {
            l.borrow_mut()
                .push((String::from_utf8(category).unwrap(), level, message));
        });
    }
    /// Call `observe` with each message this thread records as it is made, so a test can order it
    /// against its other recorders; `None` stops.
    pub(crate) fn observe(observe: Option<Observer>) {
        OBSERVER.set(observe);
    }
    /// Record this process's debug lines from the first call on, at the levels desync 2, grf 5,
    /// misc 0, net 9 and others 1; return and clear this thread's recorded lines.
    pub(crate) fn take() -> Vec<(String, c_int, Vec<u8>)> {
        static BIND: Once = Once::new();
        BIND.call_once(|| {
            exchange_debug_print(record);
            for level in DEBUG_LEVELS {
                level.level.store(1, Ordering::Relaxed);
            }
            DEBUG_DESYNC_LEVEL.store(2, Ordering::Relaxed);
            DEBUG_GRF_LEVEL.store(5, Ordering::Relaxed);
            DEBUG_MISC_LEVEL.store(0, Ordering::Relaxed);
            DEBUG_NET_LEVEL.store(9, Ordering::Relaxed);
        });
        LINES.with(|l| std::mem::take(&mut *l.borrow_mut()))
    }

    /// `_debug_desync_level = level`, after the first [`take`].
    pub(crate) fn set_desync_level(level: c_int) {
        DEBUG_DESYNC_LEVEL.store(level, Ordering::Relaxed);
    }

    /// `_debug_sprite_level = level`, after the first [`take`].
    pub(crate) fn set_sprite_level(level: c_int) {
        DEBUG_SPRITE_LEVEL.store(level, Ordering::Relaxed);
    }

    /// `_debug_fontcache_level = level`, after the first [`take`].
    pub(crate) fn set_fontcache_level(level: c_int) {
        DEBUG_FONTCACHE_LEVEL.store(level, Ordering::Relaxed);
    }

    #[test]
    fn level_gate_matches_debug_and_grf_msg_macros() {
        take();
        set_sprite_level(0);
        set_fontcache_level(0);
        let mut evaluated = 0;
        let mut arg = || {
            evaluated += 1;
            evaluated
        };
        super::debug!(misc, 0, "always {}", arg());
        super::debug!(misc, 1, "hidden {}", arg());
        super::debug!(grf, 5, "at level");
        super::debug!(grf, 6, "above level {}", arg());
        super::debug!(net, 9, "net");
        super::grf_msg!(0, "grf zero");
        super::grf_msg!(5, "grf five {}", arg());
        super::grf_msg!(6, "grf six {}", arg());
        // Arguments of suppressed messages are not evaluated, as in the native macros.
        assert_eq!(evaluated, 2);
        let line = |category: &str, level: c_int, text: &str| {
            (category.to_owned(), level, text.as_bytes().to_vec())
        };
        assert_eq!(
            take(),
            [
                line("misc", 0, "always 1"),
                line("grf", 5, "at level"),
                line("net", 9, "net"),
                line("grf", 0, "grf zero"),
                line("grf", 5, "grf five 2"),
            ]
        );
    }

    /// A line printed on another thread reaches the consumers of the thread that drains the
    /// queue, once: the queue belongs to the process.
    #[test]
    fn a_line_of_another_thread_is_drained_here() {
        use crate::network_tcp::{NetworkTCPSocketHandler, testing};
        use crate::tcp_admin::{AdminUpdateFrequencies, AdminUpdateFrequency, AdminUpdateType};
        #[expect(unsafe_code, reason = "reads the packet of the test")]
        fn record_sent(_: *mut NetworkTCPSocketHandler, event: &testing::Event<'_>) {
            if let testing::Event::Queued(p) = event {
                // SAFETY: The live packet's initialized bytes, behind its size.
                let packet = unsafe { std::slice::from_raw_parts(p.data, p.size) }[2..].to_vec();
                SENT.with_borrow_mut(|sent| sent.push(packet));
            }
        }
        crate::news_func::testing::take();
        crate::network_admin::testing::admin(&[(
            AdminUpdateType::ADMIN_UPDATE_CONSOLE,
            AdminUpdateFrequencies::from_element(AdminUpdateFrequency::Automatic),
        )]);
        testing::observe(record_sent);
        DEBUG_REMOTE_CONSOLE.store(true, Ordering::SeqCst);
        std::thread::spawn(|| debug_print(ByteSpan::of(b"net"), 3, ByteSpan::of(b"from afar")))
            .join()
            .unwrap();
        super::debug_send_remote_messages();
        super::debug_send_remote_messages();
        // `ADMIN_PACKET_SERVER_CONSOLE`, the origin and the text.
        assert_eq!(SENT.take(), [b"\x79net\0from afar\0"]);
    }

    #[test]
    fn specifiers_match_fmt() {
        // Expected text is `fmt::format` of the same values.
        let cases: [(Vec<u8>, &[u8]); 18] = [
            (format(format_args!("{}", 0u8)), b"0"),
            (format(format_args!("{}", u32::MAX)), b"4294967295"),
            (format(format_args!("{}", -5i32)), b"-5"),
            (format(format_args!("{}", true)), b"true"),
            (format(format_args!("{:X}", 0xABu8)), b"AB"),
            (format(format_args!("{:x}", 0xABCDu32)), b"abcd"),
            (format(format_args!("{:02X}", 0x7u8)), b"07"),
            (format(format_args!("{:02X}", 0x1234u16)), b"1234"),
            (format(format_args!("{:04X}", 0xBEu32)), b"00BE"),
            (
                format(format_args!("{:08X}", 0x0102_0304u32.swap_bytes())),
                b"04030201",
            ),
            (format(format_args!("{:08x}", 0xDEADu32)), b"0000dead"),
            (
                format(format_args!("{:08x}", SignedHex(0xBEEF))),
                b"0000beef",
            ),
            (format(format_args!("{:08x}", SignedHex(0))), b"00000000"),
            (
                format(format_args!("{:08x}", SignedHex(-0x1A))),
                b"-000001a",
            ),
            (
                format(format_args!("{:08x}", SignedHex(i32::MIN))),
                b"-80000000",
            ),
            (
                format(format_args!(
                    "{}{}{}{}",
                    Char(b'A'),
                    Char(0),
                    Char(0xE9),
                    Char(0x7F)
                )),
                b"A\0\xE9\x7F",
            ),
            (
                format(format_args!("'{}'", Bytes(b"caf\xC3\xA9 \xFF\xEF\x9C\x80"))),
                b"'caf\xC3\xA9 \xFF\xEF\x9C\x80'",
            ),
            (format(format_args!("{} {}", "text", Bytes(b""))), b"text "),
        ];
        for (actual, expected) in cases {
            assert_eq!(actual, expected);
        }
    }
}
