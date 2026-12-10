/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Canonical native invariant check, following the native build assertion policy.
//!
//! `SHARED` holds null or a process-lifetime shared table whose `map` points to valid map
//! statics with an initialized `assertions` flag at every read; a fixture that rebinds or
//! writes those statics does so on the thread that reads them, or before any reader runs.
//! `CHECK` holds only functions of the one `extern "C" fn(bool)` signature.

use std::sync::atomic::{AtomicPtr, Ordering};

extern "C" fn unbound(_: bool) {
    std::process::abort();
}
static SHARED: AtomicPtr<crate::services::Services> = AtomicPtr::new(std::ptr::null_mut());
static CHECK: AtomicPtr<()> = AtomicPtr::new(unbound as *mut ());

/// Bind the native invariant policy before game/tool entries. A null shared
/// pointer replaces only the assertion callback, preserving the fatal binding.
///
/// # Safety
/// A non-null `shared` points to a process-lifetime shared table whose `map` points to
/// valid map statics with an initialized `assertions` flag at every later read, and the
/// caller serializes any write to them against those reads (the native train fixture
/// rebinds on its own thread).
#[allow(
    unsafe_code,
    reason = "Native export taking the process-lifetime shared table by pointer"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_assert_bind(
    check: extern "C" fn(bool),
    shared: *const crate::services::Services,
) {
    // SAFETY: this function's contract: a non-null `shared` is a process-lifetime shared
    // table meeting the module contract on its map statics.
    match unsafe { shared.as_ref() } {
        // SAFETY: as above.
        Some(shared) => unsafe { bind(check, shared) },
        None => bind_check(check),
    }
}

/// Bind the native invariant policy: `shared`, then `check`.
///
/// # Safety
/// `shared.map` points to valid map statics whose `assertions` flag is initialized at
/// every later read, and any write to them is serialized against those reads, as the
/// module contract requires of `SHARED`.
#[allow(
    unsafe_code,
    reason = "Publishes a table whose raw map pointer every later assert_with reads"
)]
unsafe fn bind(check: extern "C" fn(bool), shared: &'static crate::services::Services) {
    SHARED.store(std::ptr::from_ref(shared).cast_mut(), Ordering::Release);
    bind_check(check);
}

/// Replace only the assertion callback, preserving the fatal binding.
fn bind_check(check: extern "C" fn(bool)) {
    CHECK.store(check as *mut (), Ordering::Release);
}

/// `RustAssertCondition`; this leaf does not mutate Rust state.
#[allow(
    unsafe_code,
    reason = "Calls the bound function, stored type-erased in CHECK"
)]
pub extern "C" fn check(condition: bool) {
    // SAFETY: the module contract: `CHECK` holds only functions of this signature.
    let check: extern "C" fn(bool) = unsafe { std::mem::transmute(CHECK.load(Ordering::Acquire)) };
    check(condition);
}

/// `assert(condition)` on the process-wide native policy, for a header helper's `check`
/// where the caller holds no table: only a failed condition crosses to the policy.
#[inline]
pub(crate) fn native_check(condition: bool) {
    if !condition {
        check(false);
    }
}

/// `assert(condition)`: evaluate `condition` only where the native build asserts,
/// and report a failure through `check`. Before the shared table is bound (tests
/// and tools that bind only the callback) the condition is evaluated.
#[allow(
    unsafe_code,
    reason = "Reads the assertion policy from the map statics of the bound shared table"
)]
pub(crate) fn assert_with(condition: impl FnOnce() -> bool) {
    let shared = SHARED.load(Ordering::Acquire);
    // SAFETY: the module contract: a non-null `SHARED` is a process-lifetime shared
    // table whose map statics are valid, initialized and not written concurrently.
    if (shared.is_null() || unsafe { (*(*shared).map).assertions }) && !condition() {
        check(false);
    }
}

/// The canonical native `NOT_REACHED` operation, independent of assertion policy.
#[allow(unsafe_code, reason = "Calls a slot of the bound shared table")]
pub(crate) fn not_reached() -> ! {
    let shared = SHARED.load(Ordering::Acquire);
    if !shared.is_null() {
        // SAFETY: the module contract: a non-null `SHARED` is the process-lifetime shared table.
        (unsafe { &*shared }.not_reached)();
    }
    std::process::abort()
}

/// The native `std::bad_variant_access` that `std::get` throws on a variant holding
/// another alternative. Nothing catches it, so the game terminates with that reason.
#[allow(unsafe_code, reason = "Calls a slot of the bound shared table")]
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
/// process-wide policy only where it is set: no other test thread exists there,
/// so no other test reads the tables the binding publishes.
#[cfg(test)]
pub(crate) const ISOLATED_CHILD: &str = "OPENTTD_ASSERT_ISOLATED_CHILD";

/// Panic, before any binding, unless this process is an isolating spawn's child.
#[cfg(test)]
fn require_isolated_child() {
    assert!(
        std::env::var_os(ISOLATED_CHILD).is_some(),
        "a test binds the native assertion policy outside an isolated child process"
    );
}

/// Replace only the assertion callback for a Rust test; retain fatal dispatch.
#[cfg(test)]
pub(crate) fn bind_test_check(check: extern "C" fn(bool)) {
    require_isolated_child();
    bind_check(check);
}

/// Bind the assertion callback and the shared table for a Rust test. The binding
/// retains `shared` for the rest of the process, so it takes a process-lifetime table,
/// and every later `assert_with` reads `shared.map`, so the binder refuses a null map.
///
/// # Safety
/// `shared.map` points to valid map statics whose `assertions` flag is initialized at
/// every assertion through the child process's last, and the test serializes any write
/// to them against those reads.
#[cfg(test)]
#[allow(
    unsafe_code,
    reason = "The caller keeps the table's map statics live through every assertion"
)]
pub(crate) unsafe fn bind_test_policy(
    check: extern "C" fn(bool),
    shared: &'static crate::services::Services,
) {
    require_isolated_child();
    assert!(
        !shared.map.is_null(),
        "a test binds a shared table with no map statics"
    );
    // SAFETY: this function's contract is `bind`'s.
    unsafe { bind(check, shared) };
}

/// Bind `check` and a test shared table whose `NOT_REACHED` service is `not_reached` and whose
/// map statics hold `assertions`: with it false, `assert_with` evaluates nothing, a Rust test's
/// view of a build without assertions. The table and its statics are leaked for the rest of
/// the process.
#[cfg(test)]
#[allow(
    unsafe_code,
    reason = "Copies this thread's map statics into a leaked table that is never written"
)]
pub(crate) fn bind_test_table(
    check: extern "C" fn(bool),
    not_reached: extern "C" fn(),
    assertions: bool,
) {
    let on = crate::map_func::fixture::statics();
    // SAFETY: This thread's fixture statics live for the thread.
    let statics = unsafe {
        crate::map_func::MapStatics {
            base: (*on).base,
            extended: (*on).extended,
            size: (*on).size,
            log_x: (*on).log_x,
            log_y: (*on).log_y,
            assertions,
        }
    };
    let shared = Box::leak(Box::new(crate::services::Services {
        map: Box::leak(Box::new(statics)),
        not_reached,
        ..crate::test_tables::SHARED
    }));
    // SAFETY: The leaked statics are never written, so every read sees `assertions` set.
    unsafe { bind_test_policy(check, shared) };
}

/// Run a test with its native assertion policy in a separate process, so binding
/// cannot race with parallel tests that deliberately replace the process-wide policy.
/// Return true in the parent after the child has run and passed exactly one test;
/// the child binds `check` and returns false to execute the existing test body.
/// libtest exits successfully when `name` matches no test, so the parent also
/// reads the child's summary: a renamed test must fail, not pass having run nothing.
#[cfg(test)]
pub(crate) fn isolate_test_check(name: &str, check: extern "C" fn(bool)) -> bool {
    const CHILD: &str = "OPENTTD_ASSERT_TEST_CHILD";
    if std::env::var(CHILD).ok().as_deref() == Some(name) {
        bind_test_check(check);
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
extern "C" fn exit_on_failure(condition: bool) {
    if !condition {
        eprintln!("{ASSERT_EXIT_MARKER}");
        std::process::exit(ASSERT_EXIT_CODE);
    }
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

/// [`isolate_test_exit`], also requiring the child's standard error to hold `marker` exactly
/// once, before the policy's marker: an observation the body makes on its way to the
/// assertion, such as the one random draw that precedes it.
#[cfg(test)]
pub(crate) fn isolate_test_exit_after(name: &str, marker: &str) -> bool {
    const CHILD: &str = "OPENTTD_ASSERT_EXIT_TEST_CHILD";
    if std::env::var(CHILD).ok().as_deref() == Some(name) {
        bind_test_check(exit_on_failure);
        return false;
    }
    let (status, stdout, stderr) = run_isolated_child(CHILD, name);
    let before = stderr.find(ASSERT_EXIT_MARKER).map(|end| &stderr[..end]);
    assert!(
        status.code() == Some(ASSERT_EXIT_CODE)
            && stdout.contains("running 1 test")
            && before.is_some_and(|before| before.matches(marker).count() == 1)
            && stderr.matches(marker).count() == 1,
        "isolated native assertion test {name} did not observe {marker:?} once and then end \
         at a failed native assertion: {status:?}\n{stdout}{stderr}",
    );
    true
}

/// Run a test in a separate process that the test body itself ends, with
/// `std::process::exit(code)` after writing `marker` to standard error, at an observation
/// point inside the code under test. Require the child to start the named test and end
/// that way. Return true in the parent; the child, which binds nothing, returns false to
/// execute the test body.
#[cfg(test)]
pub(crate) fn isolate_test_ends(name: &str, code: i32, marker: &str) -> bool {
    const CHILD: &str = "OPENTTD_ENDING_TEST_CHILD";
    if std::env::var(CHILD).ok().as_deref() == Some(name) {
        return false;
    }
    let (status, stdout, stderr) = run_isolated_child(CHILD, name);
    assert!(
        status.code() == Some(code) && stdout.contains("running 1 test") && stderr.contains(marker),
        "isolated test {name} did not run and end with code {code} after {marker:?}: \
         {status:?}\n{stdout}{stderr}",
    );
    true
}

/// Run the one test `name` in a child of this test binary, with `variable` naming it, and
/// return its status and output. A child that does not end within a minute is killed.
#[cfg(test)]
fn run_isolated_child(variable: &str, name: &str) -> (std::process::ExitStatus, String, String) {
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name, "--test-threads", "1", "--nocapture"])
        .env(variable, name)
        .env(ISOLATED_CHILD, "1")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    // A body that returns from the failed assertion may never end: kill it.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while child.try_wait().unwrap().is_none() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let _ = child.kill();
    let output = child.wait_with_output().unwrap();
    (
        output.status,
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

#[cfg(test)]
mod tests {
    extern "C" fn unused_check(_: bool) {}

    /// The parent test process has no marker, so the binder panics before binding.
    #[test]
    #[should_panic(expected = "outside an isolated child process")]
    fn binding_the_check_in_the_parent_process_panics() {
        super::bind_test_check(unused_check);
    }

    #[test]
    #[should_panic(expected = "outside an isolated child process")]
    #[allow(unsafe_code, reason = "Calls the unsafe test binder")]
    fn binding_the_policy_in_the_parent_process_panics() {
        // SAFETY: The guard panics before anything is bound.
        unsafe {
            super::bind_test_policy(
                unused_check,
                Box::leak(Box::new(crate::test_tables::SHARED)),
            );
        }
    }

    #[test]
    #[should_panic(expected = "did not run and pass exactly one test")]
    fn isolating_a_name_that_matches_no_test_fails() {
        super::isolate_test_check("services_assert::tests::no_such_test", unused_check);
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
        if super::isolate_test_exit(
            "services_assert::tests::isolating_an_exit_for_a_test_that_makes_no_assertion_fails",
        ) {
            return;
        }
        std::process::exit(super::ASSERT_EXIT_CODE);
    }
}
