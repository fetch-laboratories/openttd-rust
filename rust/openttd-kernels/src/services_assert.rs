/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Canonical native invariant check, following the native build assertion policy.
//!
//! A Rust site asserts with [`native_assert!`] or [`native_check!`], the forms of the
//! original's `assert`. Only a failure crosses to C++, as the site's own predicate text,
//! file and line, and the bound native entry applies the build's policy to it: the
//! `AssertFailedError` report, the C library's assertion failure or nothing.
//!
//! Whether a site evaluates its predicate is the build's choice, as the original's `assert`
//! is: [`asserting`] is the `native-assert` feature, which the build enables exactly where
//! the game's C++ asserts.
//!
//! `SHARED` holds null or a process-lifetime shared table. The game reads it for the
//! `not_reached` and `bad_variant_access` slots, and through [`shared`] where a string is
//! formatted, whose callers have no table to pass. Rust unit tests also read [`asserting`]
//! from its `map`, which there points to valid map statics with an initialized
//! `assertions` flag at every read; a test that rebinds or writes those statics does so on
//! the thread that reads them, or before any reader runs.
//! `FAILED` holds only functions of the one [`Failed`] signature.

use std::sync::atomic::{AtomicPtr, Ordering};

/// The native entry of a failed assertion: the predicate's text and the file, each as
/// pointer and length, and the line. It returns where the build's policy continues.
///
/// # Safety
/// Each pointer addresses its length of initialized bytes, readable for the call; `report`
/// passes the `static` text of a [`Site`] or of a caller's `Location`. An entry may require
/// nothing more of its arguments (no terminating NUL, no lifetime past the call). A binder
/// that publishes a `Failed` it is given relies on its caller for that, so only the native
/// export does; a safe test binder takes a [`Check`], which can require nothing at all.
pub type Failed = unsafe extern "C" fn(*const u8, usize, *const u8, usize, u32);
/// A failure entry a Rust test binds: a safe function, which reads none of its arguments'
/// bytes, or reads them only as safe code can.
#[cfg(test)]
pub(crate) type Check = extern "C" fn(*const u8, usize, *const u8, usize, u32);
/// The native `NOT_REACHED` at a Rust site: the file as pointer and length, and the line.
pub type NotReached = extern "C" fn(*const u8, usize, u32);

/// The site of one assertion: its predicate as the compiler renders it, its file and line.
#[derive(Debug)]
pub struct Site {
    /// `stringify!` of the predicate.
    pub expression: &'static str,
    /// `file!()` of the site.
    pub file: &'static str,
    /// `line!()` of the site.
    pub line: u32,
}

extern "C" fn unbound(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
    std::process::abort();
}
static SHARED: AtomicPtr<crate::services::Services> = AtomicPtr::new(std::ptr::null_mut());
static FAILED: AtomicPtr<()> = AtomicPtr::new(unbound as *mut ());

/// Bind the native invariant policy before game/tool entries. A null shared
/// pointer replaces only the failure entry, preserving the fatal binding.
///
/// # Safety
/// A non-null `shared` points to a process-lifetime shared table, as the module contract
/// requires of `SHARED`.
#[allow(
    unsafe_code,
    reason = "Native export taking the process-lifetime shared table by pointer"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_assert_bind(
    failed: Failed,
    shared: *const crate::services::Services,
) {
    // SAFETY: this function's contract: a non-null `shared` is a process-lifetime shared
    // table.
    match unsafe { shared.as_ref() } {
        // SAFETY: as above.
        Some(shared) => unsafe { bind(failed, shared) },
        None => bind_failed(failed),
    }
}

/// Bind the native invariant policy: `shared`, then `failed`.
///
/// # Safety
/// Under Rust unit tests, `shared.map` points to valid map statics whose `assertions` flag
/// is initialized at every later read, and any write to them is serialized against those
/// reads, as the module contract requires of `SHARED`.
#[allow(
    unsafe_code,
    reason = "Publishes a table whose raw map pointer a unit test's asserting() reads"
)]
unsafe fn bind(failed: Failed, shared: &'static crate::services::Services) {
    // SAFETY: This function's contract is `publish_shared`'s.
    unsafe { publish_shared(shared) };
    bind_failed(failed);
}

/// Publish `shared` as the process's shared table, leaving the failure entry.
///
/// # Safety
/// As [`bind`]'s.
#[allow(
    unsafe_code,
    reason = "Publishes a table whose raw map pointer a unit test's asserting() reads"
)]
pub(crate) unsafe fn publish_shared(shared: &'static crate::services::Services) {
    SHARED.store(std::ptr::from_ref(shared).cast_mut(), Ordering::Release);
}

/// Replace only the failure entry, preserving the fatal binding.
fn bind_failed(failed: Failed) {
    FAILED.store(failed as *mut (), Ordering::Release);
}

/// Cross one failure to the bound native entry; this leaf does not mutate Rust state.
#[allow(
    unsafe_code,
    reason = "Calls the bound function, stored type-erased in FAILED"
)]
fn report(expression: &str, file: &str, line: u32) {
    // SAFETY: the module contract: `FAILED` holds only functions of this signature.
    let failed: Failed = unsafe { std::mem::transmute(FAILED.load(Ordering::Acquire)) };
    // SAFETY: `Failed`'s contract: each span is the whole of a live `&str`.
    unsafe {
        failed(
            expression.as_ptr(),
            expression.len(),
            file.as_ptr(),
            file.len(),
            line,
        );
    }
}

/// The failure of the assertion at `site`, handed to the native policy.
#[cold]
#[inline(never)]
pub fn failed(site: &'static Site) {
    report(site.expression, site.file, site.line);
}

/// The failure of `expression` at a caller's `location`, for a `#[track_caller]` helper
/// whose site is the code that required it.
#[cold]
#[inline(never)]
pub(crate) fn failed_at(
    expression: &'static str,
    location: &'static std::panic::Location<'static>,
) {
    report(expression, location.file(), location.line());
}

/// Whether the native build evaluates an `assert`'s predicate, `!NDEBUG || WITH_ASSERT`.
///
/// It is a build-time choice. The build enables `native-assert` exactly for `OPTION_USE_ASSERTS`,
/// and `src/rust/services.cpp` refuses a game whose C++ policy differs from it.
#[cfg(not(any(test, feature = "test-kit")))]
#[inline]
#[must_use]
pub const fn asserting() -> bool {
    cfg!(feature = "native-assert")
}

/// Rust unit tests project either build's policy: the bound map statics' flag, or true
/// before the shared table is bound (tests that bind only the failure entry).
#[cfg(any(test, feature = "test-kit"))]
#[expect(
    unsafe_code,
    reason = "Reads the assertion policy from the map statics of the bound shared table"
)]
pub fn asserting() -> bool {
    let shared = SHARED.load(Ordering::Acquire);
    // SAFETY: the module contract: a non-null `SHARED` is a process-lifetime shared
    // table whose map statics are valid, initialized and not written concurrently.
    shared.is_null() || unsafe { (*(*shared).map).assertions }
}

/// The `static` [`Site`] of an assertion of `$predicate` at the macro's call.
#[macro_export]
#[doc(hidden)]
macro_rules! assertion_site {
    ($predicate:expr $(,)?) => {{
        static SITE: $crate::services_assert::Site = $crate::services_assert::Site {
            expression: stringify!($predicate),
            file: file!(),
            line: line!(),
        };
        &SITE
    }};
}
pub use assertion_site;

/// The original's `assert(EXPR)`: `EXPR` is evaluated only where the native build
/// asserts, and a failure crosses with this site.
/// - `native_assert!(EXPR)` follows the build's policy, [`asserting`];
/// - `native_assert!(POLICY => EXPR)` reads a policy the body already holds, such as a
///   map reader's or a table's `assertions` flag.
#[macro_export]
macro_rules! native_assert {
    ($policy:expr => $predicate:expr $(,)?) => {
        if $policy && !($predicate) {
            $crate::services_assert::failed($crate::services_assert::assertion_site!($predicate));
        }
    };
    ($predicate:expr $(,)?) => {
        if $crate::services_assert::asserting() && !($predicate) {
            $crate::services_assert::failed($crate::services_assert::assertion_site!($predicate));
        }
    };
}
pub use native_assert;

/// An `assert(EXPR)` whose predicate the Rust evaluates in every build: only a failure
/// crosses, with this site, and the native entry applies the build's policy to it.
/// - `native_check!(EXPR)` crosses on every failure;
/// - `native_check!(in READER, EXPR)` is a map reader's check: it yields `None` where the
///   reader does not report, so that the caller probes or retries.
macro_rules! native_check {
    (in $reader:expr, $predicate:expr $(,)?) => {
        $reader.report(
            $predicate,
            $crate::services_assert::assertion_site!($predicate),
        )
    };
    ($predicate:expr $(,)?) => {
        if !($predicate) {
            $crate::services_assert::failed($crate::services_assert::assertion_site!($predicate));
        }
    };
}
pub(crate) use native_check;

/// The shared table, for a body that no table reaches as a parameter, such as string formatting.
///
/// # Panics
/// The table is not bound, which the game does before `main`.
#[expect(unsafe_code, reason = "a reference to the bound shared table")]
pub fn shared() -> &'static crate::services::Services {
    let shared = SHARED.load(Ordering::Acquire);
    // SAFETY: the module contract: a non-null `SHARED` is the process-lifetime shared table.
    unsafe { shared.as_ref() }.expect("the game binds the shared table before main")
}

/// Whether a test has bound a shared table.
#[cfg(test)]
pub(crate) fn is_shared_bound() -> bool {
    !SHARED.load(Ordering::Acquire).is_null()
}

/// The canonical native `NOT_REACHED` operation, independent of assertion policy, reporting
/// its caller's file and line.
#[allow(unsafe_code, reason = "Calls a slot of the bound shared table")]
#[cold]
#[inline(never)]
#[track_caller]
pub fn not_reached() -> ! {
    let location = std::panic::Location::caller();
    let shared = SHARED.load(Ordering::Acquire);
    if !shared.is_null() {
        // SAFETY: the module contract: a non-null `SHARED` is the process-lifetime shared table.
        (unsafe { &*shared }.not_reached)(
            location.file().as_ptr(),
            location.file().len(),
            location.line(),
        );
    }
    std::process::abort()
}

/// Call a table's own `NOT_REACHED` slot with its caller's file and line, for a body that
/// reaches the slot of the table it was given rather than the process-wide one.
#[cold]
#[inline(never)]
#[track_caller]
pub(crate) fn not_reached_through(slot: NotReached) {
    let location = std::panic::Location::caller();
    slot(
        location.file().as_ptr(),
        location.file().len(),
        location.line(),
    );
}

/// The native `std::bad_variant_access` that `std::get` throws on a variant holding
/// another alternative. Nothing catches it, so the game terminates with that reason.
#[allow(unsafe_code, reason = "Calls a slot of the bound shared table")]
#[cold]
#[inline(never)]
pub(crate) fn bad_variant_access() -> ! {
    let shared = SHARED.load(Ordering::Acquire);
    if !shared.is_null() {
        // SAFETY: the module contract: a non-null `SHARED` is the process-lifetime shared table.
        (unsafe { &*shared }.bad_variant_access)();
    }
    std::process::abort()
}

/// The environment variable an isolating spawn sets on its child, beside the
/// `--exact` argument and the one test name it passes. A test binds the
/// process-wide policy only where it or [`ISOLATED_BY_RUNNER`] is set: no other test thread exists there,
/// so no other test reads the tables the binding publishes.
#[cfg(any(test, feature = "test-kit"))]
pub(crate) const ISOLATED_CHILD: &str = "OPENTTD_ASSERT_ISOLATED_CHILD";

/// The environment variable `tools/test_processes.py`, Cargo's test runner, sets on a process
/// that runs one test. A test binds the policy there in place, with no child of its own.
#[cfg(any(test, feature = "test-kit"))]
const ISOLATED_BY_RUNNER: &str = "OPENTTD_TEST_PROCESS_ISOLATED";

/// Whether the test runner gave this process one test to run.
#[cfg(any(test, feature = "test-kit"))]
fn isolated_by_runner() -> bool {
    std::env::var_os(ISOLATED_BY_RUNNER).is_some()
}

/// Panic, before any binding, unless this process runs one test: the runner's, or an
/// isolating spawn's child.
#[cfg(any(test, feature = "test-kit"))]
fn require_isolated_child() {
    assert!(
        isolated_by_runner() || std::env::var_os(ISOLATED_CHILD).is_some(),
        "a test binds the native assertion policy outside an isolated child process"
    );
}

/// The running test's path, which libtest names it by, from a function item declared in its
/// body: the item's type name without the crate and the item itself.
#[cfg(test)]
pub(crate) fn test_name<T>(_: T) -> &'static str {
    let name = std::any::type_name::<T>();
    let (_crate, path) = name.split_once("::").expect("a path in this crate");
    path.rsplit_once("::").expect("an item of the test").0
}

/// Give a test the process it needs, as its first statement: `isolate_test!(HELPER, ARGUMENTS)`
/// calls the `isolate_test_*` function `HELPER` with the test's own name, and returns from the
/// test where a child ran its body.
#[cfg(test)]
macro_rules! isolate_test {
    ($helper:ident $(, $argument:expr)* $(,)?) => {{
        fn item() {}
        let name = $crate::services_assert::test_name(item);
        if $crate::services_assert::$helper(name $(, $argument)*) {
            return;
        }
    }};
}
#[cfg(test)]
pub(crate) use isolate_test;

/// Replace only the failure entry for a Rust test; retain fatal dispatch.
#[cfg(test)]
pub(crate) fn bind_test_check(failed: Check) {
    require_isolated_child();
    bind_failed(failed);
}

/// [`bind_test_check`] of [`record`], whose reads need [`Failed`]'s contract.
///
/// # Safety
/// `failed` requires nothing of its arguments beyond [`Failed`]'s contract, which `report`
/// meets.
#[cfg(test)]
#[allow(
    unsafe_code,
    reason = "publishes an entry whose caller vouches for its contract"
)]
unsafe fn bind_test_failed(failed: Failed) {
    require_isolated_child();
    bind_failed(failed);
}

/// One failed assertion as the native entry received it.
#[cfg(test)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Failure {
    /// The predicate's text.
    pub(crate) expression: String,
    /// The site's file.
    pub(crate) file: String,
    /// The site's line.
    pub(crate) line: u32,
}

/// The failures [`record`] has received in this process, in order.
#[cfg(test)]
static FAILURES: std::sync::Mutex<Vec<Failure>> = std::sync::Mutex::new(Vec::new());

/// A failure entry that records each failure and returns, as a build whose policy
/// continues. Bound in a process where the test is the only one running.
///
/// # Safety
/// [`Failed`]'s contract: each pointer addresses its length of initialized bytes.
#[cfg(test)]
#[allow(
    unsafe_code,
    reason = "Reads the text the failing site passes by pointer"
)]
pub(crate) unsafe extern "C" fn record(
    expression: *const u8,
    expression_length: usize,
    file: *const u8,
    file_length: usize,
    line: u32,
) {
    // SAFETY: this function's contract.
    let text = |data, length| unsafe {
        String::from_utf8_lossy(std::slice::from_raw_parts(data, length)).into_owned()
    };
    FAILURES.lock().unwrap().push(Failure {
        expression: text(expression, expression_length),
        file: text(file, file_length),
        line,
    });
}

/// The failures [`record`] has received so far, in order.
#[cfg(test)]
pub(crate) fn failures() -> Vec<Failure> {
    FAILURES.lock().unwrap().clone()
}

/// The number of failures [`record`] has received so far.
#[cfg(test)]
pub(crate) fn failure_count() -> usize {
    FAILURES.lock().unwrap().len()
}

/// The number of failures [`record`] has received since the last call, which forgets them.
#[cfg(test)]
pub(crate) fn take_failure_count() -> usize {
    std::mem::take(&mut *FAILURES.lock().unwrap()).len()
}

/// Forget the failures [`record`] has received.
#[cfg(test)]
pub(crate) fn clear_failures() {
    FAILURES.lock().unwrap().clear();
}

/// Run a test in a process of its own that binds [`record`]; see [`isolate_test_check`].
#[cfg(test)]
#[allow(
    unsafe_code,
    reason = "binds `record`, which reads the text it is passed"
)]
pub(crate) fn isolate_test_record(name: &str) -> bool {
    // SAFETY: `record` reads each span as `Failed`'s contract allows, and nothing more.
    isolate_test_with(name, || unsafe { bind_test_failed(record) })
}

/// Bind the assertion callback and the shared table for a Rust test. The binding
/// retains `shared` for the rest of the process, so it takes a process-lifetime table,
/// and every later `assert_with` reads `shared.map`, so the binder refuses a null map.
///
/// # Safety
/// `failed` requires nothing of its arguments beyond [`Failed`]'s contract. `shared.map`
/// points to valid map statics whose `assertions` flag is initialized at every assertion
/// through the child process's last, and the test serializes any write to them against
/// those reads.
#[cfg(test)]
#[allow(
    unsafe_code,
    reason = "The caller keeps the table's map statics live through every assertion"
)]
pub(crate) unsafe fn bind_test_policy(failed: Failed, shared: &'static crate::services::Services) {
    require_isolated_child();
    assert!(
        !shared.map.is_null(),
        "a test binds a shared table with no map statics"
    );
    // SAFETY: this function's contract is `bind`'s.
    unsafe { bind(failed, shared) };
}

/// Bind a test shared table whose `NOT_REACHED` service is `not_reached` and whose map statics
/// hold `assertions`: with it false, `native_assert!` evaluates nothing, a Rust test's view of
/// a build without assertions. The failure entry stays as the isolating spawn bound it. The
/// table and its statics are leaked for the rest of the process.
#[cfg(test)]
pub(crate) fn bind_test_table(not_reached: NotReached, assertions: bool) {
    let table = crate::services::Services {
        not_reached,
        ..crate::test_tables::SHARED
    };
    bind_test_services(&table, assertions);
}

/// [`bind_test_table`] with every service of `table` but its map statics.
#[cfg(any(test, feature = "test-kit"))]
#[expect(
    unsafe_code,
    reason = "Copies this thread's map statics into a leaked table that is never written"
)]
pub fn bind_test_services(table: &crate::services::Services, assertions: bool) {
    // SAFETY: This thread's fixture statics live for the thread.
    #[cfg(test)]
    let statics = unsafe { crate::map_func::fixture::statics().read() };
    // A test of another crate has no map.
    #[cfg(not(test))]
    let statics = crate::map::MapStorage::EMPTY;
    let statics = crate::map::MapStorage {
        assertions,
        ..statics
    };
    let shared = Box::leak(Box::new(crate::services::Services {
        map: Box::leak(Box::new(statics)),
        ..*table
    }));
    require_isolated_child();
    // SAFETY: The leaked statics are never written, so every read sees `assertions` set.
    unsafe { publish_shared(shared) };
}

/// Run a test with its native assertion policy in a process of its own, so binding
/// cannot race with parallel tests that deliberately replace the process-wide policy.
/// A process the test runner gave this one test binds `failed` and returns false to
/// execute the test body. In any other, such as a test binary run by hand, a child does
/// that, and this returns true in the parent after it has run and passed exactly one test.
/// libtest exits successfully when `name` matches no test, so the parent also
/// reads the child's summary: a renamed test must fail, not pass having run nothing.
#[cfg(test)]
pub(crate) fn isolate_test_check(name: &str, failed: Check) -> bool {
    isolate_test_with(name, || bind_test_check(failed))
}

/// [`isolate_test_check`], whose own process runs `bind`.
#[cfg(test)]
fn isolate_test_with(name: &str, bind: impl FnOnce()) -> bool {
    const CHILD: &str = "OPENTTD_ASSERT_TEST_CHILD";
    if isolated_by_runner() || std::env::var(CHILD).ok().as_deref() == Some(name) {
        bind();
        return false;
    }
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name])
        .env(CHILD, name)
        .env(ISOLATED_CHILD, "1")
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains("test result: ok. 1 passed;"),
        "isolated native assertion test {name} did not run and pass exactly one test\n\
         {stdout}{}",
        String::from_utf8_lossy(&output.stderr)
    );
    true
}

/// Exit code of `isolate_test_exit`'s child after a failed native assertion.
#[cfg(test)]
const ASSERT_EXIT_CODE: i32 = 86;
/// What the exiting assertion policy writes before it ends the child.
#[cfg(test)]
const ASSERT_EXIT_MARKER: &str = "openttd-rust test: native assertion failed";

#[cfg(test)]
extern "C" fn exit_on_failure(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
    eprintln!("{ASSERT_EXIT_MARKER}");
    std::process::exit(ASSERT_EXIT_CODE);
}

/// Run a test in a separate process whose native assertion policy ends the
/// process at the first failed assertion, and require the child to start the
/// named test and end through that policy: with its exit code, after writing its
/// marker. A body that cannot continue past a failed assertion is observed this
/// way without returning into it. Return true in the parent; the child binds the
/// policy and returns false to execute the test body.
#[cfg(test)]
pub(crate) fn isolate_test_exit(name: &str) -> bool {
    const CHILD: &str = "OPENTTD_ASSERT_EXIT_TEST_CHILD";
    if std::env::var(CHILD).ok().as_deref() == Some(name) {
        bind_test_check(exit_on_failure);
        return false;
    }
    let (status, stdout, stderr) = run_isolated_child(CHILD, name);
    assert!(
        status.code() == Some(ASSERT_EXIT_CODE)
            && stdout.contains("running 1 test")
            && stderr.contains(ASSERT_EXIT_MARKER),
        "isolated native assertion test {name} did not run and end at a failed native \
         assertion: {status:?}\n{stdout}{stderr}",
    );
    true
}

/// [`exit_on_failure`], first writing the number of draws from `_random` before the failure.
#[cfg(test)]
extern "C" fn exit_with_draws(
    expression: *const u8,
    expression_length: usize,
    file: *const u8,
    file_length: usize,
    line: u32,
) {
    eprintln!(
        "{}",
        draws_marker(crate::random_func::testing::GAME.taken())
    );
    exit_on_failure(expression, expression_length, file, file_length, line);
}
#[cfg(test)]
fn draws_marker(draws: u32) -> String {
    format!("openttd-rust test: {draws} draws before the failure")
}

/// [`isolate_test_exit`], also requiring the body to have taken `draws` draws from `_random`
/// on its way to the assertion.
#[cfg(test)]
pub(crate) fn isolate_test_exit_after_draws(name: &str, draws: u32) -> bool {
    const CHILD: &str = "OPENTTD_ASSERT_EXIT_TEST_CHILD";
    if std::env::var(CHILD).ok().as_deref() == Some(name) {
        bind_test_check(exit_with_draws);
        return false;
    }
    let (status, stdout, stderr) = run_isolated_child(CHILD, name);
    let marker = draws_marker(draws);
    assert!(
        status.code() == Some(ASSERT_EXIT_CODE)
            && stdout.contains("running 1 test")
            && stderr.contains(&marker)
            && stderr.contains(ASSERT_EXIT_MARKER),
        "isolated native assertion test {name} did not take {draws} draws and then end at a \
         failed native assertion: {status:?}\n{stdout}{stderr}",
    );
    true
}

/// Run a test in a separate process that the test body itself ends, with
/// `std::process::exit(code)`, checking standard error with `check`. Require the child to start
/// the named test and end that way. Return true in the parent; the child, which binds nothing,
/// returns false to execute the test body.
#[cfg(test)]
pub(crate) fn isolate_test_ends_matching(name: &str, code: i32, check: impl FnOnce(&str)) -> bool {
    const CHILD: &str = "OPENTTD_ENDING_TEST_CHILD";
    if std::env::var(CHILD).ok().as_deref() == Some(name) {
        return false;
    }
    let (status, stdout, stderr) = run_isolated_child(CHILD, name);
    assert!(
        status.code() == Some(code) && stdout.contains("running 1 test"),
        "isolated test {name} did not run and end with code {code}: \
         {status:?}\n{stdout}{stderr}",
    );
    check(&stderr);
    true
}

/// Run a test in a separate process that the test body itself ends, with
/// `std::process::exit(code)` after writing `marker` to standard error, at an observation
/// point inside the code under test. Require the child to start the named test and end
/// that way. Return true in the parent; the child, which binds nothing, returns false to
/// execute the test body.
#[cfg(test)]
pub(crate) fn isolate_test_ends(name: &str, code: i32, marker: &str) -> bool {
    isolate_test_ends_matching(name, code, |stderr| {
        assert!(
            stderr.contains(marker),
            "isolated test {name} did not write {marker:?} before ending with code {code}:\n{stderr}",
        );
    })
}

/// Run a test in a separate process that must end at [`crate::error_func::terminate`] with the
/// text `what`. Return true in the parent; the child, which binds nothing, returns false to
/// execute the test body.
#[cfg(test)]
pub(crate) fn isolate_test_terminates(name: &str, what: &str) -> bool {
    isolate_test_aborts(name, &format!("what():  {what}\n"))
}

/// Run a test in a separate process that must end the program itself after writing `message` to
/// standard error. Return true in the parent; the child, which binds nothing, returns false to
/// execute the test body.
#[cfg(test)]
pub(crate) fn isolate_test_aborts(name: &str, message: &str) -> bool {
    const CHILD: &str = "OPENTTD_TERMINATING_TEST_CHILD";
    if std::env::var(CHILD).ok().as_deref() == Some(name) {
        return false;
    }
    let (status, stdout, stderr) = run_isolated_child(CHILD, name);
    #[cfg(unix)]
    let aborted = std::os::unix::process::ExitStatusExt::signal(&status) == Some(6); // SIGABRT
    #[cfg(not(unix))]
    let aborted = !status.success();
    assert!(
        aborted && stdout.contains("running 1 test") && stderr.contains(message),
        "isolated test {name} did not run and terminate with {message:?}: \
         {status:?}\n{stdout}{stderr}",
    );
    true
}

/// Exit code of `isolate_test_not_reached`'s child at the native `NOT_REACHED`.
#[cfg(test)]
const NOT_REACHED_EXIT_CODE: i32 = 87;

/// What the exiting `NOT_REACHED` writes before it ends the child, after `failures` failed
/// native assertions.
#[cfg(test)]
fn not_reached_marker(failures: usize) -> String {
    format!("openttd-rust test: native NOT_REACHED after {failures} failed assertions")
}

#[cfg(test)]
extern "C" fn exit_at_not_reached(_: *const u8, _: usize, _: u32) {
    eprintln!("{}", not_reached_marker(failure_count()));
    std::process::exit(NOT_REACHED_EXIT_CODE);
}

/// Run a test in a separate process that must end at the process-wide [`not_reached`], after
/// exactly `failures` failed native assertions. Return true in the parent; the child binds
/// [`record`] and the exiting `NOT_REACHED`, and returns false to execute the test body.
#[cfg(test)]
#[expect(
    unsafe_code,
    reason = "binds `record`, which reads the text it is passed"
)]
pub(crate) fn isolate_test_not_reached(name: &str, failures: usize) -> bool {
    if isolate_test_ends(name, NOT_REACHED_EXIT_CODE, &not_reached_marker(failures)) {
        return true;
    }
    // SAFETY: `record` reads each span as `Failed`'s contract allows, and nothing more.
    unsafe { bind_test_failed(record) };
    bind_test_table(exit_at_not_reached, true);
    false
}

/// Run the one test `name` in a child of this test binary, with `variable` naming it, and
/// return its status and output. A child that does not end within a minute is killed, and fails.
/// The child's temporary directory is this process's to delete, since a child that ends by
/// design drops nothing.
#[cfg(test)]
fn run_isolated_child(variable: &str, name: &str) -> (std::process::ExitStatus, String, String) {
    let temporary = crate::test_kit::TestDir::new();
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name, "--test-threads", "1", "--nocapture"])
        .env(variable, name)
        .env(ISOLATED_CHILD, "1")
        // `std::env::temp_dir` reads the first on Unix and the others on Windows.
        .envs(["TMPDIR", "TMP", "TEMP"].map(|variable| (variable, temporary.path())))
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    // A body that returns from the failed assertion may never end: kill it.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while child.try_wait().unwrap().is_none() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let ended = child.try_wait().unwrap().is_some();
    let _ = child.kill();
    let output = child.wait_with_output().unwrap();
    assert!(
        ended,
        "isolated test {name} did not end within a minute:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    (
        output.status,
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

#[cfg(test)]
mod tests {
    extern "C" fn unused_check(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {}

    /// Run the test `name` again as a test binary run by hand does, without the runner's mark.
    /// True in the caller, after that run passed; false in it.
    fn without_the_runner(name: &str) -> bool {
        if !super::isolated_by_runner() {
            return false;
        }
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name])
            .env_remove(super::ISOLATED_BY_RUNNER)
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && stdout.contains("test result: ok. 1 passed;"),
            "{stdout}{}",
            String::from_utf8_lossy(&output.stderr)
        );
        true
    }

    /// `body` panics with a message that contains `expected`.
    fn assert_panics(expected: &str, body: impl FnOnce()) {
        let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(body))
            .expect_err("the body panics");
        let message = panic
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| panic.downcast_ref::<&str>().copied());
        assert!(
            message.is_some_and(|message| message.contains(expected)),
            "{message:?}"
        );
    }

    /// A process that neither the runner nor an isolating spawn marked may run several tests,
    /// so the binders panic before binding.
    #[test]
    #[expect(unsafe_code, reason = "Calls the unsafe test binder")]
    fn binding_in_a_process_of_several_tests_panics() {
        if without_the_runner(
            "services_assert::tests::binding_in_a_process_of_several_tests_panics",
        ) {
            return;
        }
        let refusal = "outside an isolated child process";
        assert_panics(refusal, || super::bind_test_check(unused_check));
        // SAFETY: The guard panics before anything is bound.
        assert_panics(refusal, || unsafe {
            super::bind_test_policy(
                unused_check,
                Box::leak(Box::new(crate::test_tables::SHARED)),
            );
        });
    }

    #[test]
    fn isolating_a_name_that_matches_no_test_fails() {
        if without_the_runner("services_assert::tests::isolating_a_name_that_matches_no_test_fails")
        {
            return;
        }
        assert_panics("did not run and pass exactly one test", || {
            super::isolate_test_check("services_assert::tests::no_such_test", unused_check);
        });
    }

    /// Without the runner's mark a test still gets a process of its own: the recorder is bound
    /// in a child, whose failure count its caller does not see.
    #[test]
    fn a_test_run_by_hand_binds_in_a_child() {
        let name = "services_assert::tests::a_test_run_by_hand_binds_in_a_child";
        if without_the_runner(name) {
            return;
        }
        if super::isolate_test_record(name) {
            assert!(std::env::var_os(super::ISOLATED_CHILD).is_none());
            assert_eq!(super::failure_count(), 0);
            return;
        }
        assert!(std::env::var_os(super::ISOLATED_CHILD).is_some());
        native_check!(super::failure_count() == 1);
        assert_eq!(super::failure_count(), 1);
    }

    /// A child that ends by design drops nothing: its directory goes with its parent's (#1599).
    #[test]
    fn the_directory_of_a_child_that_ends_is_deleted() {
        const CHILD: &str = "OPENTTD_DIRECTORY_TEST_CHILD";
        let name = "services_assert::tests::the_directory_of_a_child_that_ends_is_deleted";
        if std::env::var(CHILD).is_ok_and(|child| child == name) {
            let directory = crate::test_kit::TestDir::new();
            directory.write("file", b"");
            eprintln!("directory={}", directory.path().display());
            std::process::exit(3);
        }
        let (status, _, stderr) = super::run_isolated_child(CHILD, name);
        assert_eq!(status.code(), Some(3), "{stderr}");
        let path = stderr
            .lines()
            .find_map(|line| line.strip_prefix("directory="))
            .expect("the child's directory");
        assert!(!std::path::Path::new(path).exists(), "{path}");
    }

    #[test]
    #[should_panic(expected = "did not run and end at a failed native assertion")]
    fn isolating_an_exit_for_a_name_that_matches_no_test_fails() {
        super::isolate_test_exit("services_assert::tests::no_such_test");
    }

    /// A child that ends without a failed assertion fails the parent, whatever
    /// its exit code.
    #[test]
    #[should_panic(expected = "did not run and end at a failed native assertion")]
    fn isolating_an_exit_for_a_test_that_makes_no_assertion_fails() {
        isolate_test!(isolate_test_exit);
        std::process::exit(super::ASSERT_EXIT_CODE);
    }

    /// The `NOT_REACHED` stand-in of the located test: it writes the length of the file name
    /// and the line it was given, without reading the name, then ends the child. The
    /// script-road pair observes the name itself through the native sink.
    extern "C" fn write_not_reached(_: *const u8, file_length: usize, line: u32) {
        eprintln!("NOT_REACHED at a file name of {file_length} bytes, line {line}");
        std::process::exit(NOT_REACHED_EXIT);
    }
    const NOT_REACHED_EXIT: i32 = 89;
    extern "C" fn unused_not_reached(_: *const u8, _: usize, _: u32) {
        std::process::abort();
    }

    /// Test 1 (#997): a failed `native_assert!` hands the entry the text of its own
    /// predicate, its own file and its own line.
    #[test]
    fn a_failed_native_assert_reports_its_own_text_file_and_line() {
        isolate_test!(isolate_test_record);
        let (one, two) = (1, 2);
        let line = line!() + 1;
        native_assert!(one + 1 == two + 1);
        assert_eq!(
            super::failures(),
            vec![super::Failure {
                expression: String::from("one + 1 == two + 1"),
                file: String::from(file!()),
                line,
            }]
        );
    }

    /// Test 2: with the policy off, `native_assert!` evaluates no predicate, in either arm,
    /// and reports nothing.
    #[test]
    fn native_assert_evaluates_nothing_with_the_policy_off() {
        isolate_test!(isolate_test_record);
        super::bind_test_table(unused_not_reached, false);
        let evaluated = std::cell::Cell::new(0);
        let fails = || {
            evaluated.set(evaluated.get() + 1);
            false
        };
        native_assert!(fails());
        native_assert!(false => fails());
        assert_eq!((evaluated.get(), super::failure_count()), (0, 0));
        super::bind_test_table(unused_not_reached, true);
        native_assert!(fails());
        native_assert!(true => fails());
        assert_eq!((evaluated.get(), super::failure_count()), (2, 2));
    }

    /// Test 3: `native_check!` evaluates its predicate with the policy off, and only a failure
    /// crosses to the entry.
    #[test]
    fn native_check_evaluates_with_the_policy_off_and_crosses_only_on_failure() {
        isolate_test!(isolate_test_record);
        super::bind_test_table(unused_not_reached, false);
        let evaluated = std::cell::Cell::new(0);
        let holds = |value| {
            evaluated.set(evaluated.get() + 1);
            value
        };
        native_check!(holds(true));
        assert_eq!((evaluated.get(), super::failure_count()), (1, 0));
        native_check!(holds(false));
        assert_eq!((evaluated.get(), super::failure_count()), (2, 1));
        assert_eq!(super::failures()[0].expression, "holds(false)");
    }

    /// Test 4: a header helper that lost its closure reports its own file and predicate, not
    /// its caller's: `ReverseTrackdir` asserts `IsValidTrackdirForRoadVehicle(trackdir)`.
    #[test]
    fn a_header_helper_reports_its_own_site() {
        isolate_test!(isolate_test_record);
        let _ = crate::track_func::reverse_trackdir(crate::track_type::Trackdir::INVALID_TRACKDIR);
        let failures = super::failures();
        assert_eq!(failures.len(), 1);
        assert!(failures[0].file.ends_with("track_func.rs"), "{failures:?}");
        assert_eq!(
            failures[0].expression,
            "is_valid_trackdir_for_road_vehicle(trackdir)"
        );
    }

    /// Test 5: the gated form. `native_assert!(POLICY => EXPR)` does not evaluate with the
    /// gate off, and crosses with the gate on.
    #[test]
    fn gated_form_evaluates_only_under_its_gate() {
        isolate_test!(isolate_test_record);
        let evaluated = std::cell::Cell::new(0);
        let fails = || {
            evaluated.set(evaluated.get() + 1);
            false
        };
        native_assert!(false => fails());
        assert_eq!((evaluated.get(), super::failure_count()), (0, 0));
        native_assert!(true => fails());
        assert_eq!((evaluated.get(), super::failure_count()), (1, 1));
    }

    /// `NOT_REACHED` reports its Rust caller's file and line to the bound slot (#997).
    #[test]
    fn not_reached_reports_its_caller() {
        const CALL_LINE: u32 = line!() + 7;
        let marker = format!(
            "NOT_REACHED at a file name of {} bytes, line {CALL_LINE}",
            file!().len()
        );
        isolate_test!(isolate_test_ends, NOT_REACHED_EXIT, &marker);
        super::bind_test_table(write_not_reached, true);
        super::not_reached();
    }
}
