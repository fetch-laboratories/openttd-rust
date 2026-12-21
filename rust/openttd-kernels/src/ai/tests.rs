//! Tests of the AI core against expectations written from `ai_core.cpp`, for what no
//! scenario reaches: the tick mask and the collection tick, a raise in a VM frame, the save of
//! a missing instance, pause on a dedicated server, the release order and the event guards.
//!
//! The leaves are `script_instance`'s recording table; the company table is this module's
//! fixture, whose companies are handles the leaves never dereference.

use std::cell::{Cell, RefCell};
use std::sync::MutexGuard;

use super::*;
use crate::company_type::OpenTTDCompany;
use crate::framerate_type::testing::Effect as Measured;
use crate::script_instance::tests::{COMPANIES, Call, WORLD, bind, raise, take};

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    pub(crate) static NETWORKING: Cell<bool> = const { Cell::new(false) };
    pub(crate) static SERVER: Cell<bool> = const { Cell::new(false) };
    static DEDICATED: Cell<bool> = const { Cell::new(false) };
    pub(crate) static CURRENT: Cell<u8> = const { Cell::new(0x10) };
    /// Each valid company's `is_ai`, by index.
    static VALID: RefCell<[Option<bool>; 15]> = const { RefCell::new([None; 15]) };
    static MULTIPLAYER: Cell<bool> = const { Cell::new(false) };
    static SPEED: Cell<u8> = const { Cell::new(4) };
}

/// The handle of company `index`.
fn handle(index: u8) -> *mut OpenTTDCompany {
    std::ptr::without_provenance_mut(usize::from(index) + 1)
}
/// The index of a handle.
#[expect(
    clippy::cast_possible_truncation,
    reason = "handles are built from indices"
)]
fn index_of(c: *mut OpenTTDCompany) -> u8 {
    (c as usize - 1) as u8
}

extern "C" fn networking() -> bool {
    NETWORKING.get()
}
extern "C" fn network_server() -> bool {
    SERVER.get()
}
extern "C" fn dedicated() -> bool {
    DEDICATED.get()
}
extern "C" fn current_company() -> u8 {
    CURRENT.get()
}
extern "C" fn set_current_company(c: u8) {
    CURRENT.set(c);
}
extern "C" fn company_if_valid(c: CompanyID) -> *mut OpenTTDCompany {
    let valid = VALID.with(|v| v.borrow().get(usize::from(c.base())).copied().flatten());
    if valid.is_some() {
        handle(c.base())
    } else {
        std::ptr::null_mut()
    }
}
extern "C" fn company_valid(c: u8) -> bool {
    !company_if_valid(CompanyID::from_base(c)).is_null()
}
extern "C" fn is_ai(c: *mut OpenTTDCompany) -> bool {
    VALID.with(|v| v.borrow()[usize::from(index_of(c))] == Some(true))
}
extern "C" fn index(c: *mut OpenTTDCompany) -> CompanyID {
    CompanyID::from_base(index_of(c))
}
#[expect(
    clippy::cast_possible_truncation,
    reason = "the fixture's pool has 15 slots"
)]
extern "C" fn next_company(from: u32) -> *mut OpenTTDCompany {
    VALID.with(|v| {
        v.borrow()
            .iter()
            .enumerate()
            .skip(from as usize)
            .find(|(_, c)| c.is_some())
            .map_or(std::ptr::null_mut(), |(i, _)| handle(i as u8))
    })
}

/// The info of `company`'s running AI, or null.
#[expect(unsafe_code, reason = "reads the process-wide core")]
fn info(company: CompanyID) -> *mut Info {
    // SAFETY: The module's contract, serialized by the fixture's lock.
    unsafe { (*slot(company)).info }
}

use crate::test_kit::leak;

/// The fixture: the lock, the recording tables bound, and this thread's company and world
/// tables installed, with no companies, offline, at competitor speed 4.
pub(crate) struct Fixture {
    _lock: MutexGuard<'static, ()>,
}
impl Fixture {
    pub(crate) fn new() -> Self {
        let lock = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        crate::news_func::testing::take();
        crate::window_func::testing::take();
        bind();
        let settings = leak(crate::settings_type::SettingAddresses {
            ai_in_multiplayer: MULTIPLAYER.with(Cell::as_ptr).cast_const(),
            competitor_speed: SPEED.with(Cell::as_ptr).cast_const(),
            script_max_opcode_till_suspend: &10_000,
            ..crate::settings_type::SettingAddresses::NULL
        });
        let companies = leak(crate::company::Services {
            finance: leak(crate::company::FinanceServices {
                set_current_company,
                networking,
                ..crate::test_tables::FINANCE
            }),
            identity: leak(crate::company_identity::Services {
                company_if_valid,
                index,
                is_ai,
                next_company,
                ..crate::test_tables::COMPANY_IDENTITY
            }),
            shared: leak(crate::services::Services {
                settings,
                company_valid,
                current_company,
                ..crate::test_tables::SHARED
            }),
            network_server,
            ..crate::test_tables::COMPANY
        });
        let world = leak(crate::genworld::WorldServices {
            dedicated,
            ..crate::test_tables::WORLD
        });
        COMPANIES.with(|c| *c.borrow_mut() = companies);
        WORLD.with(|w| *w.borrow_mut() = world);
        NETWORKING.set(false);
        SERVER.set(false);
        DEDICATED.set(false);
        CURRENT.set(0x10);
        VALID.with(|v| *v.borrow_mut() = [None; 15]);
        MULTIPLAYER.set(false);
        SPEED.set(4);
        crate::script_instance::tests::POOL_SIZE.set(15);
        take();
        Self { _lock: lock }
    }
}
impl Drop for Fixture {
    #[expect(unsafe_code, reason = "resets the core's counter")]
    fn drop(&mut self) {
        let mut c = CompanyID::Begin;
        while c < MAX_COMPANIES {
            openttd_rust_ai_release(c);
            c.increment();
        }
        // SAFETY: The module's contract, serialized by the lock.
        unsafe { (*CORE.get()).frame_counter = 0 };
        COMPANIES.with(|c| *c.borrow_mut() = std::ptr::null());
        crate::script_instance::tests::POOL_SIZE.set(0);
        WORLD.with(|w| *w.borrow_mut() = std::ptr::null());
        take();
    }
}

/// Make company `index` valid, an AI or not; an AI gets a running instance's host.
#[expect(unsafe_code, reason = "stores the host in the core")]
pub(crate) fn company(index: u8, ai: bool) -> *mut Host {
    VALID.with(|v| v.borrow_mut()[usize::from(index)] = Some(ai));
    if !ai {
        return std::ptr::null_mut();
    }
    let host = crate::script_instance::tests::test_host();
    // SAFETY: The module's contract, serialized by the fixture's lock.
    unsafe { (*slot(CompanyID::from_base(index))).instance = host };
    host
}

/// Test 3: the tick mask of each competitor speed, the collection tick of a company, and no
/// leaf for a company that is not an AI.
#[test]
#[expect(unsafe_code, reason = "sets the core's counter and a host's fields")]
fn game_loop_runs_each_ai_by_the_speed_mask_and_collects_in_turn() {
    let _fixture = Fixture::new();
    let host = company(2, true);
    company(3, false);
    for speed in 0..=4_u8 {
        SPEED.set(speed);
        // SAFETY: Serialized by the fixture.
        unsafe { (*CORE.get()).frame_counter = 0 };
        let mut ticks = Vec::new();
        for _ in 0..32 {
            assert_eq!(game_loop(std::ptr::null_mut()), Ok(()));
            if take().contains(&"game_loop") {
                // SAFETY: Serialized by the fixture.
                ticks.push(unsafe { (*CORE.get()).frame_counter });
            }
        }
        // The counter is incremented before the mask is applied: ticks 1 to 32 run when
        // `counter & ((1 << (4 - speed)) - 1)` is zero.
        let step = 1_u32 << (4 - speed);
        let expected: Vec<u32> = (1..=32).filter(|t| t % step == 0).collect();
        assert_eq!(ticks, expected, "speed {speed}");
        assert_eq!(CURRENT.get(), 0x10, "restored");
    }

    // Each tick measures the AI company's element around its frame and marks the human
    // company's element inactive, in company order.
    crate::framerate_type::testing::take();
    take();
    assert_eq!(game_loop(std::ptr::null_mut()), Ok(()));
    let effects = crate::framerate_type::testing::take();
    assert_eq!(
        effects,
        [
            Measured::MeasurerBegin(PerformanceElement::ai(CompanyID::from_base(2))),
            Measured::MeasurerEnd(PerformanceElement::ai(CompanyID::from_base(2))),
            Measured::MeasurerSetInactive(PerformanceElement::ai(CompanyID::from_base(3))),
        ]
    );
    assert_eq!(
        calls(),
        [Call("game_loop", host as usize)],
        "company 2's instance"
    );

    // Counter 0x200 is a collection tick of company 2, but only a started, live script
    // collects; 0x300 would be company 3's. Company 5 is a second live AI, which ticks
    // after company 2 and never collects on company 2's tick.
    let other = company(5, true);
    // SAFETY: The test's live host.
    unsafe { (*other).is_started = true };
    SPEED.set(4);
    for (started, dead, collects) in [
        (false, false, false),
        (true, true, false),
        (true, false, true),
    ] {
        // SAFETY: Serialized by the fixture.
        unsafe { (*CORE.get()).frame_counter = 0x1FF };
        // SAFETY: The test's live host.
        unsafe { (*host).is_started = started };
        // SAFETY: As above.
        unsafe { (*host).is_dead = dead };
        assert_eq!(game_loop(std::ptr::null_mut()), Ok(()));
        let mut expected = vec![Call("game_loop", host as usize)];
        if collects {
            expected.push(Call("collect_garbage", host as usize));
        }
        expected.push(Call("game_loop", other as usize));
        assert_eq!(calls(), expected, "started {started}, dead {dead}");
    }
    // Counter 0x300 collects company 3, which is not an AI: nothing runs for it.
    // SAFETY: As above.
    unsafe { (*CORE.get()).frame_counter = 0x2FF };
    assert_eq!(game_loop(std::ptr::null_mut()), Ok(()));
    assert_eq!(
        calls(),
        [
            Call("game_loop", host as usize),
            Call("game_loop", other as usize)
        ]
    );
    // Counter 0x500 collects company 5, after its own frame.
    // SAFETY: As above.
    unsafe { (*CORE.get()).frame_counter = 0x4FF };
    assert_eq!(game_loop(std::ptr::null_mut()), Ok(()));
    assert_eq!(
        calls(),
        [
            Call("game_loop", host as usize),
            Call("game_loop", other as usize),
            Call("collect_garbage", other as usize),
        ]
    );

    // A network client runs nothing and counts nothing; so does a server without AIs in
    // multiplayer.
    NETWORKING.set(true);
    SERVER.set(true);
    // SAFETY: As above.
    let before = unsafe { (*CORE.get()).frame_counter };
    assert_eq!(game_loop(std::ptr::null_mut()), Ok(()));
    // SAFETY: As above.
    assert_eq!(unsafe { (*CORE.get()).frame_counter }, before);
    MULTIPLAYER.set(true);
    assert_eq!(game_loop(std::ptr::null_mut()), Ok(()));
    assert_eq!(take(), ["game_loop", "game_loop"]);
}

/// This thread's recorded leaf calls with their instances, cleared.
fn calls() -> Vec<Call> {
    crate::script_instance::tests::CALLS.with(|c| c.borrow_mut().drain(..).collect())
}

/// Test 5: a raise in `ai_initialize` returns before `LoadOnStack`, restores the current
/// company, and leaves the slot holding the instance and the info and the configuration its
/// load data; a raise in the tick returns before the next company's tick.
#[test]
#[expect(unsafe_code, reason = "reads the core and the running configuration")]
fn a_raised_frame_returns_at_once_and_keeps_the_state() {
    let _fixture = Fixture::new();
    company(4, false);
    VALID.with(|v| v.borrow_mut()[4] = Some(true));
    let config = crate::ai_config::start(CompanyID::from_base(4));
    let info =
        crate::script_config::tests::settings_script(40, ScriptInfoKind::AI_INFO, b"Raiser", 1);
    // SAFETY: The running configuration, live until the release.
    unsafe { (*config).info = info };
    crate::script_instance::tests::FREED.with(|f| f.borrow_mut().clear());
    // SAFETY: As above.
    unsafe { (*config).set_to_load_data(Some(crate::script_instance::tests::script_data(0x40))) };
    // SAFETY: As above.
    let data = unsafe { (*config).to_load_data };
    raise("ai_initialize");
    CURRENT.set(7);
    assert_eq!(
        start_new(std::ptr::null_mut(), CompanyID::from_base(4)),
        Err(Raised)
    );
    assert_eq!(take(), ["ai_new", "ai_initialize"]);
    assert_eq!(CURRENT.get(), 7, "the backup restores on the raise");
    assert!(!instance(CompanyID::from_base(4)).is_null());
    assert_eq!(self::info(CompanyID::from_base(4)), info);
    // SAFETY: As above.
    assert_eq!(unsafe { (*config).info }, info);
    // SAFETY: As above.
    let kept = unsafe { (*config).to_load_data };
    assert_eq!(kept, data, "the load data stays");
    assert_eq!(crate::script_config::tests::freed(), [0; 0]);

    // The tick of company 4 raises: company 5's does not run.
    company(5, true);
    raise("game_loop");
    assert_eq!(game_loop(std::ptr::null_mut()), Err(Raised));
    assert_eq!(take(), ["game_loop"]);
    assert_eq!(CURRENT.get(), 7);
    openttd_rust_ai_release(CompanyID::from_base(4));
    assert_eq!(
        crate::script_config::tests::freed(),
        [0x40],
        "the release frees the load data"
    );
    crate::script_config::tests::free_info_record(info);
}

/// Test 4: a running AI whose script the rescan lost is stopped, its slot's settings reset,
/// and a random AI from the registry started in its place; one whose script was found keeps
/// running with the info relinked.
#[test]
#[expect(
    unsafe_code,
    reason = "builds the running configuration and reads the core"
)]
fn reset_config_restarts_a_lost_running_ai_with_a_random_pick() {
    let _fixture = Fixture::new();
    let saved_mode = crate::session::game_mode();
    crate::session::set_game_mode(crate::openttd::GameMode::GM_NORMAL);
    let lost = CompanyID::from_base(2);
    let kept = CompanyID::from_base(3);
    let old_host = company(2, true);
    company(3, true);
    let gone =
        crate::script_config::tests::settings_script(50, ScriptInfoKind::AI_INFO, b"Gone", 1);
    let stays =
        crate::script_config::tests::settings_script(51, ScriptInfoKind::AI_INFO, b"Stays", 1);
    let fresh =
        crate::script_config::tests::settings_script(52, ScriptInfoKind::AI_INFO, b"Fresh", 1);
    // SAFETY: The test's live records.
    unsafe { (*fresh).use_as_random = true };
    let registry = crate::script_config::tests::registry(ScriptInfoKind::AI_INFO, &[stays, fresh]);
    for (c, info, name) in [
        (lost, gone, &b"Gone"[..]),
        (kept, std::ptr::null_mut(), b"Stays"),
    ] {
        let config = crate::ai_config::start(c);
        // SAFETY: The running configuration, live until the release.
        unsafe { (*config).name = crate::industrytype::NativeVec::from_vec(name.to_vec()) };
        // SAFETY: As above.
        unsafe { (*config).version = 1 };
        // SAFETY: As above.
        unsafe { (*config).info = info };
        set_info(c, info);
    }
    crate::script_instance::tests::on_delete(Some(|| {
        // `AI::Stop` empties the slot, then deletes the instance.
        assert!(instance(CompanyID::from_base(2)).is_null());
    }));
    assert_eq!(reset_config(std::ptr::null_mut()), Ok(()));
    crate::script_instance::tests::on_delete(None);
    let calls =
        crate::script_instance::tests::CALLS.with(|c| c.borrow_mut().drain(..).collect::<Vec<_>>());
    let names: Vec<_> = calls.iter().map(|c| c.0).collect();
    assert_eq!(
        names,
        [
            "instance_delete",
            "ai_new",
            "ai_initialize",
            "load_on_stack"
        ]
    );
    assert_eq!(
        calls[0].1, old_host as usize,
        "the lost AI's instance goes first"
    );
    assert_eq!(info(lost), fresh, "the random pick runs in its place");
    // SAFETY: The new running configuration.
    let name = unsafe { (*crate::ai_config::running(lost)).name.to_vec() };
    assert_eq!(name, b"Fresh");
    assert_eq!(info(kept), stays, "the found script is relinked");
    assert_eq!(CURRENT.get(), 0x10);
    openttd_rust_ai_release(lost);
    openttd_rust_ai_release(kept);
    crate::script_config::tests::free(registry, &[stays, fresh]);
    crate::script_config::tests::free_info_record(gone);
    crate::session::set_game_mode(saved_mode);
}

/// Test 6: a client, and a server without an instance, save the empty data, one zero byte;
/// a server with an instance runs its `Save` frame, which writes nothing here.
#[test]
fn save_without_an_instance_or_as_a_client_is_empty() {
    let _fixture = Fixture::new();
    let codec = crate::saveload::test_codec::TestCodec::new(
        crate::saveload::SaveLoadVersion::SAVEGAME_VERSION,
    );
    let save = |company| codec.write(|services| save(services, CompanyID::from_base(company)));
    company(1, false);
    assert_eq!(save(1), (Ok(()), vec![0]));
    assert_eq!(take(), [""; 0]);
    company(1, true);
    NETWORKING.set(true);
    assert_eq!(save(1), (Ok(()), vec![0]));
    assert_eq!(take(), [""; 0]);
    SERVER.set(true);
    CURRENT.set(9);
    assert_eq!(save(1), (Ok(()), vec![]));
    assert_eq!(take(), ["save"]);
    assert_eq!(CURRENT.get(), 9);
}

/// Test 6b: under `SlAutolength`, a raise in the `Save` frame returns the codec's native
/// status at once: nothing after the save in the procedure runs, the second pass does not
/// start and the backup restores the current company.
#[test]
fn a_raised_save_frame_ends_the_autolength_block() {
    let _fixture = Fixture::new();
    let codec = crate::saveload::test_codec::TestCodec::new(
        crate::saveload::SaveLoadVersion::SAVEGAME_VERSION,
    );
    company(1, true);
    SERVER.set(true);
    CURRENT.set(9);
    raise("save");
    let mut passes = 0;
    let mut after = false;
    let (status, bytes) = codec.write(|services| {
        crate::saveload::autolength(services, || {
            passes += 1;
            save(services, CompanyID::from_base(1))?;
            after = true;
            Ok(())
        })
    });
    assert_eq!(status, Err(SL_STATUS_NATIVE));
    assert_eq!((passes, after), (1, false));
    assert_eq!(bytes, Vec::<u8>::new());
    assert_eq!(take(), ["save"]);
    assert_eq!(CURRENT.get(), 9);
}

/// Test 7: pause suspends then marks the script paused, except on a dedicated server;
/// unpause and the paused read act on the field.
#[test]
fn pause_unpause_and_the_paused_read() {
    let _fixture = Fixture::new();
    company(6, true);
    let c = CompanyID::from_base(6);
    DEDICATED.set(true);
    pause(c);
    assert_eq!(take(), [""; 0]);
    assert!(!is_paused(c));
    DEDICATED.set(false);
    pause(c);
    assert_eq!(take(), ["decrease_ops"]);
    assert!(is_paused(c));
    unpause(c);
    assert!(!is_paused(c));
    assert_eq!(CURRENT.get(), 0x10, "each restores the current company");
}

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    static SEEN: Cell<(bool, bool)> = const { Cell::new((false, false)) };
}

/// Test 8: the company's release frees the configuration, then the info, then the instance;
/// the editor's release deletes the instance only.
#[test]
fn release_frees_config_info_then_instance() {
    let _fixture = Fixture::new();
    let c = CompanyID::from_base(8);
    company(8, true);
    crate::ai_config::start(c);
    set_info(c, std::ptr::without_provenance_mut(64));
    crate::script_instance::tests::on_delete(Some(|| {
        let c = CompanyID::from_base(8);
        SEEN.set((crate::ai_config::running(c).is_null(), info(c).is_null()));
    }));
    openttd_rust_ai_release(c);
    crate::script_instance::tests::on_delete(None);
    assert_eq!(take(), ["instance_delete"]);
    assert_eq!(SEEN.get(), (true, true));
    assert!(instance(c).is_null());

    company(8, true);
    crate::ai_config::start(c);
    set_info(c, std::ptr::without_provenance_mut(64));
    openttd_rust_ai_instance_release(c);
    assert_eq!(take(), ["instance_delete"]);
    assert!(instance(c).is_null());
    assert!(!info(c).is_null());
    assert!(!crate::ai_config::running(c).is_null());
    crate::ai_config::release(c);
    set_info(c, std::ptr::null_mut());
}

/// Test 9: a client and a company that is not an AI queue nothing; a broadcast queues the
/// one event for every AI but the skipped company.
#[test]
#[expect(unsafe_code, reason = "pops the test hosts' queues")]
fn events_are_queued_after_the_guards() {
    let _fixture = Fixture::new();
    let hosts = [company(0, true), company(1, true), company(2, true)];
    company(3, false);
    let event = crate::script_event_types::ScriptEvent::company_new(CompanyID::from_base(9));
    // SAFETY: The test hosts are live until the fixture drops.
    let pop = |host| unsafe { crate::script_host::openttd_rust_script_event_pop(host) };
    let references = crate::news_func::testing::take_references;
    references();

    NETWORKING.set(true);
    new_event(CompanyID::from_base(0), &event);
    assert!(pop(hosts[0]).is_null(), "a client ignores events");
    NETWORKING.set(false);
    new_event(CompanyID::from_base(3), &event);
    new_event(CompanyID::from_base(5), &event);
    assert_eq!(
        references(),
        (0, 3),
        "each undelivered event is released, never referenced"
    );

    broadcast_new_event(&event, CompanyID::from_base(1));
    let queued = pop(hosts[0]);
    assert!(!queued.is_null());
    assert!(pop(hosts[1]).is_null(), "the skipped company");
    assert_eq!(pop(hosts[2]), queued, "one event for all");
    assert!(pop(hosts[0]).is_null());
    assert_eq!(
        references(),
        (2, 1),
        "a reference for each queue, then the creator's release"
    );
    let created = crate::news_func::testing::take()
        .iter()
        .filter(|e| matches!(e, crate::news_func::testing::Effect::ScriptEventNew(_)))
        .count();
    assert_eq!(created, 4, "each entry creates its event first");
    assert_eq!(CURRENT.get(), 0x10);
}
