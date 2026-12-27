/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! What no scenario reaches of the server's clients: the cleaning of companies, the restart of the
//! map, the limits of a unique name, and chat to a destination that no console command sends.

use super::*;
use crate::command_type::Commands;
use crate::gfx_type::Colours;
use crate::network_base::testing::client;
use crate::network_internal::testing::{installed, shown};
use crate::news_func::testing::{Effect, take};
use crate::palette_func::ColourShade;
use crate::test_kit::{TestCompanies, leak, valid_companies};
use crate::test_tables as tt;
use std::cell::{Cell, RefCell};

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    static SOCKETS: Cell<&'static [Cell<GameSocket>]> = const { Cell::new(&[]) };
    /// The chat packets that the server queued: the receiver's ID and the packet behind its size.
    static SENT: RefCell<Vec<(u32, Vec<u8>)>> = const { RefCell::new(Vec::new()) };
    static ADMINS: Cell<usize> = const { Cell::new(0) };
    /// The frequencies of the updates that the admins got.
    static UPDATES: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static LOCAL_COMPANY: Cell<u8> = const { Cell::new(CompanyID::COMPANY_SPECTATOR.base()) };
}

const COMPANY: fn(u8) -> CompanyID = CompanyID::from_base;

#[expect(unsafe_code, reason = "borrows the test's leaked table")]
extern "C" fn company() -> *const crate::company::Services {
    extern "C" fn local_company() -> u8 {
        LOCAL_COMPANY.get()
    }
    extern "C" fn set_local_company_id(company: u8) {
        LOCAL_COMPANY.set(company);
    }
    /// The table that the context of a command names, which no command here calls.
    extern "C" fn road_commands() -> *const crate::road_cmd::RoadCommandServices {
        leak(crate::road_cmd::RoadCommandServices::TEST_TABLE)
    }
    // SAFETY: The identity table that `valid_companies` installed.
    let identity = unsafe { &*crate::test_kit::company_identity() };
    let shared = leak(crate::services::Services {
        company_identity: crate::test_kit::company_identity,
        local_company,
        map: crate::map_func::fixture::statics(),
        road_commands,
        set_local_company_id,
        ..tt::SHARED
    });
    leak(crate::company::Services {
        finance: leak(crate::company::FinanceServices {
            networking: tt::const_true0,
            pool: identity.pool,
        }),
        identity,
        network_server: tt::const_true0,
        shared,
        ..tt::COMPANY
    })
}

#[expect(unsafe_code, reason = "reads the test's leaked tables and packets")]
extern "C" fn next_client(from: usize, client: *mut crate::network_command::Client) -> bool {
    let Some(socket) = SOCKETS.get().get(from) else {
        return false;
    };
    // SAFETY: The caller's live out-parameter.
    unsafe {
        client.write(crate::network_command::Client {
            socket: socket.as_ptr(),
            index: from,
        });
    };
    true
}
extern "C" fn network() -> &'static crate::network_frame::Services {
    extern "C" fn client_id(cs: *mut GameSocket) -> u32 {
        socket::info(cs).unwrap().client_id().to_underlying()
    }
    extern "C" fn admin_chat(_: u8, _: u8, _: u32, _: ByteSpan, _: i64, _: bool) {
        ADMINS.set(ADMINS.get() + 1);
    }
    extern "C" fn admin_update(frequency: u8) {
        UPDATES.with_borrow_mut(|updates| updates.push(frequency));
    }
    leak(crate::network_frame::Services {
        command: network_command(),
        connection: leak(crate::network_connection::Services {
            admin_chat,
            admin_update,
            ..tt::NETWORK_CONNECTION
        }),
        dispatch: leak(crate::network_dispatch::Services {
            client_id,
            ..tt::NETWORK_DISPATCH
        }),
        tcp: leak(crate::network_tcp::Services {
            packet_enqueue,
            ..crate::network_tcp::Services::TEST_TABLE
        }),
        ..tt::NETWORK_FRAME
    })
}
/// The socket's `tcp` is the address of its own record.
#[expect(unsafe_code, reason = "reads the test's leaked tables and packets")]
extern "C" fn packet_enqueue(
    tcp: *mut crate::network_tcp::NetworkTCPSocketHandler,
    p: *mut PacketState,
) {
    let receiver = socket::info(tcp.cast()).unwrap().client_id();
    // SAFETY: The live packet the sender passes.
    let packet = unsafe { std::slice::from_raw_parts((*p).data, (*p).size) }[2..].to_vec();
    SENT.with_borrow_mut(|sent| sent.push((receiver.to_underlying(), packet)));
}
#[expect(unsafe_code, reason = "reads the test's leaked tables and packets")]
extern "C" fn network_command() -> &'static crate::network_command::Services {
    leak(crate::network_command::Services {
        // SAFETY: Leaked by `company`.
        company: unsafe { &*company() },
        network,
        next_client,
        ..tt::NETWORK_COMMAND
    })
}
#[expect(unsafe_code, reason = "reads the test's leaked tables and packets")]
extern "C" fn command() -> &'static crate::services::CommandServices {
    // SAFETY: Leaked by `company`.
    let company_table = unsafe { &*company() };
    leak(crate::services::CommandServices {
        command_flags,
        command_type,
        command_valid: tt::const_true1,
        company,
        cost: &crate::test_kit::FAKE_COMMAND_COSTS,
        finance: company_table.finance,
        landscape_commands,
        shared: company_table.shared,
        ..tt::COMMANDS
    })
}
/// The tables that a command's change of tile owners names, which no command here makes.
extern "C" fn landscape_commands() -> *const crate::landscape_cmd::LandscapeServices {
    leak(crate::landscape_cmd::LandscapeServices {
        tile_procs: leak(crate::landscape_cmd::TileServices {
            owners: leak(crate::tile_owner::Services::TEST_TABLE),
            ..tt::LANDSCAPE_TILES
        }),
        ..tt::LANDSCAPE
    })
}
/// `CMD_COMPANY_CTRL`'s traits (`company_cmd.h`).
extern "C" fn command_flags(_: u8) -> u16 {
    use crate::command_type::{CommandFlag, CommandFlags};
    [
        CommandFlag::Spectator,
        CommandFlag::ClientID,
        CommandFlag::NoEst,
    ]
    .into_iter()
    .fold(CommandFlags::from_base(0), |flags, flag| {
        flags.with(CommandFlags::from_element(flag))
    })
    .base()
}
extern "C" fn command_type(_: u8) -> u8 {
    crate::command_type::CommandType::ServerSetting.to_underlying()
}

/// The tables of a server with these companies, whose sockets [`SOCKETS`] lists.
fn server(ids: &[u8]) -> &'static mut TestCompanies {
    crate::map_func::fixture::install(6, 4096, 4096, true, |_, _| {});
    let companies = valid_companies(ids);
    installed();
    take();
    crate::command_post::bind(leak(crate::command_post::Services {
        command,
        network: network_command,
        ..tt::COMMAND_POST
    }));
    companies
}

/// The active sockets of clients 2 and up, with these names and companies.
#[expect(unsafe_code, reason = "stores to the test's own sockets")]
fn connect(clients: &[(&[u8], CompanyID)]) {
    let sockets: Vec<_> = (2..)
        .zip(clients)
        .map(|(id, &(name, playas))| {
            let mut cs = GameSocket {
                status: ClientStatus::STATUS_ACTIVE.0,
                ..socket::test_socket()
            };
            socket::set_info(&raw mut cs, client(id, name, playas));
            Cell::new(cs)
        })
        .collect();
    let sockets: &[Cell<GameSocket>] = Vec::leak(sockets);
    for cs in sockets {
        crate::raw_field::write_field!(cs.as_ptr(), tcp, cs.as_ptr().cast());
    }
    SOCKETS.set(sockets);
}

/// The lines on the console, and nothing else.
fn console() -> Vec<String> {
    take()
        .into_iter()
        .map(|effect| match effect {
            Effect::IConsolePrint(_, line) => String::from_utf8(line).unwrap(),
            other => panic!("{other:?}"),
        })
        .collect()
}

/// A company without a client counts a month at each cleaning, and is closed once its count passes
/// a limit: twice in one pass where it passes both. A company with a client starts again at zero,
/// and one of a computer is left alone. The count saturates.
#[test]
fn companies_without_clients_are_cleaned() {
    const EMPTY: u8 = 0;
    const VEHICLES: u8 = 1;
    const PLAYED: u8 = 2;
    const COMPUTER: u8 = 3;
    let companies = server(&[EMPTY, VEHICLES, PLAYED, COMPUTER]);
    let company = |id| CompanyRef::get(companies.identity(&tt::COMPANY_IDENTITY), COMPANY(id));
    company(VEHICLES)
        .group_all(VehicleType::VEH_SHIP)
        .set_num_vehicle(1);
    company(COMPUTER).set_is_ai(true);
    client(1, b"server", CompanyID::COMPANY_SPECTATOR);
    client(2, b"player", COMPANY(PLAYED));
    let network = &settings_client().network;
    let months = || [EMPTY, VEHICLES, PLAYED, COMPUTER].map(|id| company(id).months_empty());
    let set = |value| {
        for id in [EMPTY, VEHICLES, PLAYED, COMPUTER] {
            company(id).set_months_empty(value);
        }
    };

    set(5);
    network.autoclean_companies.set(false);
    network_auto_clean_companies();
    assert_eq!(months(), [5, 5, 5, 5]);

    network.autoclean_companies.set(true);
    network.autoclean_protected.set(0);
    network.autoclean_novehicles.set(0);
    network_auto_clean_companies();
    assert_eq!(months(), [6, 6, 0, 5]);
    assert_eq!(console(), [""; 0]);

    // The count is at the limit, and then one past it.
    network.autoclean_protected.set(7);
    network.autoclean_novehicles.set(7);
    network_auto_clean_companies();
    assert_eq!(console(), [""; 0]);
    network_auto_clean_companies();
    assert_eq!(
        console(),
        [
            "Auto-cleaned company #1.",
            "Auto-cleaned company #1 with no vehicles.",
            "Auto-cleaned company #2.",
        ]
    );
    let posted = crate::network_command::tests::take_local_commands();
    let closes = |id: u8| {
        // `CCA_DELETE`, the company, `CRR_AUTOCLEAN`, and the server's ID, which posting puts in
        // the place of `INVALID_CLIENT_ID`.
        (Commands::CMD_COMPANY_CTRL, vec![2, id, 1, 1, 0, 0, 0])
    };
    assert_eq!(posted, [closes(EMPTY), closes(EMPTY), closes(VEHICLES)]);

    network.autoclean_protected.set(0);
    network.autoclean_novehicles.set(0);
    set(u8::MAX - 1);
    network_auto_clean_companies();
    network_auto_clean_companies();
    assert_eq!(months(), [u8::MAX, u8::MAX, 0, u8::MAX - 1]);
}

/// The registered timers of the economy's clock, each at its own boundary: the admins hear of the
/// day, the week, the month, the quarter and the year. A month start that also starts a quarter
/// cleans the companies twice. A client's game does none of it.
#[test]
fn the_clocks_run_the_registered_timers() {
    use crate::timer_game_economy::{EconomyYear, convert_ymd_to_date, elapsed, set_date};
    #[expect(unsafe_code, reason = "borrows the test's leaked table")]
    extern "C" fn is_client() -> *const crate::company::Services {
        // SAFETY: Leaked by `company`.
        let table = unsafe { &*company() };
        leak(crate::company::Services {
            network_server: tt::const_false0,
            ..*table
        })
    }
    extern "C" fn client_command() -> &'static crate::services::CommandServices {
        leak(crate::services::CommandServices {
            company: is_client,
            ..*command()
        })
    }
    let companies = server(&[0]);
    let company = CompanyRef::get(companies.identity(&tt::COMPANY_IDENTITY), COMPANY(0));
    client(1, b"server", CompanyID::COMPANY_SPECTATOR);
    let network = &settings_client().network;
    network.autoclean_companies.set(true);
    network.autoclean_protected.set(0);
    network.autoclean_novehicles.set(0);
    crate::session::set_game_mode(crate::openttd::GameMode::GM_NORMAL);
    openttd_rust_network_register_timers();
    let clocks = crate::timer_game_common::ClockServices {
        graphs: std::ptr::null(),
        scheduler: std::ptr::null(),
        shared: std::ptr::null(),
    };
    // The updates and the months that are counted on the day that starts here.
    let started = |year: i32, month, day| {
        let date = convert_ymd_to_date(EconomyYear::from_base(year), month, day);
        set_date(date - 1, 0);
        crate::timer_game_common::set_economy_date_fract(73);
        company.set_months_empty(0);
        assert!(elapsed(&clocks, 1, std::ptr::null_mut()));
        assert_eq!(crate::timer_game_common::economy_date(), date);
        (UPDATES.take(), company.months_empty())
    };

    // The week starts on the days whose number leaves 3 when divided by 7.
    assert_eq!(started(1950, 0, 1), (vec![1, 3, 4, 5], 2));
    assert_eq!(started(1950, 1, 1), (vec![1, 3], 1));
    assert_eq!(started(1950, 3, 1), (vec![1, 3, 4], 2));
    let weeks: Vec<_> = (2..9).map(|day| started(1950, 0, day)).collect();
    assert_eq!(
        weeks.iter().filter(|day| **day == (vec![1, 2], 0)).count(),
        1
    );
    assert_eq!(weeks.iter().filter(|day| **day == (vec![1], 0)).count(), 6);

    crate::command_post::bind(leak(crate::command_post::Services {
        command: client_command,
        network: network_command,
        ..tt::COMMAND_POST
    }));
    assert_eq!(started(1950, 0, 1), (Vec::new(), 0));
}

/// The restart loads a game or scenario again, makes the map of a heightmap anew and otherwise a
/// new one, with a new seed; by the year from the set one on, and never where it is 0.
#[test]
fn a_restart_follows_the_loaded_file_and_the_year() {
    use crate::fileio_type::{FiosType, SaveLoadOperation};
    server(&[]);
    let settings = &settings_client().network;
    let seed = &crate::settings_type::settings_newgame()
        .game_creation
        .generation_seed;
    let year = crate::timer_game_calendar::CalendarYear::from_base;
    let restarted = || {
        crate::session::set_switch_mode(SwitchMode::SM_NONE);
        seed.set(7);
        calendar_yearly(std::ptr::null(), std::ptr::null_mut());
        let mode = crate::session::switch_mode();
        let new_seed = if mode == SwitchMode::SM_NONE {
            7
        } else {
            crate::genworld::GENERATE_NEW_SEED
        };
        assert_eq!(seed.get(), new_seed);
        mode
    };

    crate::timer_game_common::set_calendar_year(year(2000));
    settings.restart_game_year.set(year(0));
    assert_eq!(restarted(), SwitchMode::SM_NONE);
    settings.restart_game_year.set(year(2001));
    assert_eq!(restarted(), SwitchMode::SM_NONE);
    settings.restart_game_year.set(year(2000));
    let new_game = SwitchMode::SM_NEWGAME;
    assert_eq!(restarted(), new_game);
    for (r#abstract, mode) in [
        (AbstractFileType::FT_SAVEGAME, SwitchMode::SM_LOAD_GAME),
        (AbstractFileType::FT_SCENARIO, SwitchMode::SM_LOAD_GAME),
        (
            AbstractFileType::FT_HEIGHTMAP,
            SwitchMode::SM_START_HEIGHTMAP,
        ),
    ] {
        crate::saveload::control::file_to_saveload(|file| {
            file.set_mode(
                FiosType {
                    r#abstract,
                    ..FiosType::FIOS_TYPE_FILE
                },
                SaveLoadOperation::SLO_LOAD,
            );
        });
        assert_eq!(restarted(), mode, "{abstract:?}");
    }
}

/// The restart by hours counts from its last reset: a change of the setting keeps the time that has
/// passed, and 0 hours stop the count.
#[test]
fn a_restart_by_hours_keeps_the_time_unless_it_is_reset() {
    server(&[]);
    crate::session::set_pause_mode(crate::openttd::PauseModes::default());
    let hours = &settings_client().network.restart_hours;
    let restarted = |hours: i64| {
        crate::session::set_switch_mode(SwitchMode::SM_NONE);
        assert!(timer_game_realtime::elapsed(
            hours * MILLISECONDS_PER_HOUR,
            std::ptr::null_mut()
        ));
        crate::session::switch_mode() != SwitchMode::SM_NONE
    };
    NETWORK_RESTART_MAP_TIMER.register();

    assert!(!restarted(100));
    hours.set(4);
    change_network_restart_time(true);
    assert!(!restarted(3));
    hours.set(5);
    change_network_restart_time(false);
    assert!(!restarted(1));
    assert!(restarted(1));
    assert!(!restarted(4));
    change_network_restart_time(true);
    assert!(!restarted(4));
    assert!(restarted(1));
    hours.set(0);
    change_network_restart_time(false);
    assert!(!restarted(100));
}

/// A used name gets the first free number. A name that has no room for one is refused with the text
/// that did not fit, and so is one after 255 used numbers.
#[test]
fn a_used_name_gets_a_number_that_fits() {
    let used = |name: &[u8]| {
        client(9, name, CompanyID::COMPANY_SPECTATOR);
    };
    let unique = |name: &[u8]| {
        let mut name = name.to_vec();
        let unique = network_make_client_name_unique(&mut name);
        (unique, String::from_utf8(name).unwrap())
    };
    used(b"name");
    used(b"name #1");
    assert_eq!(unique(b"other"), (true, "other".into()));
    assert_eq!(unique(b"name"), (true, "name #2".into()));

    // With " #1" the text has 24 bytes, and 25 with its NUL; then one byte more.
    let fits = [b'a'; NETWORK_CLIENT_NAME_LENGTH - 4];
    used(&fits);
    assert_eq!(
        unique(&fits),
        (true, format!("{} #1", "a".repeat(fits.len())))
    );
    let long = [b'b'; NETWORK_CLIENT_NAME_LENGTH - 3];
    used(&long);
    assert_eq!(
        unique(&long),
        (false, format!("{} #1", "b".repeat(long.len())))
    );

    crate::network_base::NETWORK_CLIENT_INFO_POOL.clean();
    used(b"name");
    for number in 1..MAX_CLIENTS {
        used(format!("name #{number}").as_bytes());
    }
    // The last number is tried by no further round, though it is free.
    assert_eq!(unique(b"name"), (false, "name #255".into()));
}

/// `SetLocalCompany` for the local company alone, a message for each member, whose company is then
/// the spectators, and the current company as before.
#[test]
#[expect(unsafe_code, reason = "borrows the test's leaked table")]
fn the_clients_of_a_company_become_spectators() {
    let companies = server(&[0, 1]);
    // `SetLocalCompany` walks the vehicles.
    let (groups, _) = tt::groups_over_one_vehicle(crate::sprites::PAL_NONE);
    crate::test_kit::set_company_identity(leak(crate::company_identity::Services {
        groups,
        ..*companies.identity(&tt::COMPANY_IDENTITY)
    }));
    let first = client(1, b"first", COMPANY(1));
    let other = client(2, b"other", COMPANY(0));
    let second = client(3, b"second", COMPANY(1));
    crate::company_func::set_current_company(COMPANY(1));
    LOCAL_COMPANY.set(1);
    take();
    // SAFETY: Leaked by `company`.
    crate::network_client::network_clients_to_spectators(unsafe { &*company() }, COMPANY(1));
    let left = |name: &[u8]| {
        shown(
            CC_DEFAULT.to_underlying(),
            crate::table::strings::STR_NETWORK_MESSAGE_CLIENT_COMPANY_SPECTATE,
            name,
        )
    };
    assert_eq!(take(), [left(b"first"), left(b"second")].concat());
    assert_eq!(
        [first, other, second].map(ClientInfoRef::client_playas),
        [
            CompanyID::COMPANY_SPECTATOR,
            COMPANY(0),
            CompanyID::COMPANY_SPECTATOR
        ]
    );
    assert_eq!(crate::company_func::current_company(), COMPANY(1));
    assert_eq!(LOCAL_COMPANY.get(), CompanyID::COMPANY_SPECTATOR.base());

    // Another company's clients leave the local company as it is.
    LOCAL_COMPANY.set(1);
    // SAFETY: Leaked by `company`.
    crate::network_client::network_clients_to_spectators(unsafe { &*company() }, COMPANY(0));
    assert_eq!(LOCAL_COMPANY.get(), 1);
}

/// An unknown destination type is a broadcast. A team destination is the low byte of the number
/// for the clients, and the whole number for the server's own company; a client's own copy carries
/// the ID of the last member of the company.
#[test]
fn chat_keeps_the_original_destinations() {
    server(&[1]);
    // The text of each company has the pixel of its number, and that of a spectator, which is
    // white, 255.
    let pale_green = Colours::COLOUR_PALE_GREEN;
    crate::company_identity::set_company_colour(COMPANY(1), pale_green);
    for (colour, pixel) in [(pale_green, 1), (Colours::COLOUR_WHITE, 255)] {
        crate::palette::openttd_rust_set_colour_gradient(colour, ColourShade::SHADE_NORMAL, pixel);
    }
    let own = client(1, b"server", COMPANY(1));
    connect(&[
        (b"a", COMPANY(1)),
        (b"b", COMPANY(1)),
        (b"c", CompanyID::COMPANY_SPECTATOR),
    ]);
    let say = |desttype, dest, from_id| {
        take();
        ADMINS.set(0);
        network_server_send_chat(
            NetworkAction::NETWORK_ACTION_CHAT_COMPANY,
            desttype,
            dest,
            b"hi",
            ClientID::from_underlying(from_id),
            -2,
            false,
        );
        (SENT.take(), take(), ADMINS.get())
    };
    let chat = |receiver: u32, client_id: u8, self_send: u8| {
        let mut packet = vec![32, 4, client_id, 0, 0, 0, self_send];
        packet.extend(b"hi\0");
        packet.extend((-2_i64).to_le_bytes());
        (receiver, packet)
    };
    let text = |company: u16, name: &[u8]| {
        shown(
            0x100 | company, // `TC_IS_PALETTE_COLOUR`
            crate::table::strings::STR_NETWORK_CHAT_COMPANY,
            &[name, b",hi"].concat(),
        )
    };
    let team = DestType::DESTTYPE_TEAM;

    assert_eq!(
        say(DestType::from_underlying(9), 0, 2),
        (
            vec![chat(2, 2, 0), chat(3, 2, 0), chat(4, 2, 0)],
            text(1, b"a"),
            1
        )
    );
    assert_eq!(
        say(team, 1, 4),
        (
            // The server is a member too, and the last one that is found.
            vec![chat(2, 4, 0), chat(3, 4, 0), chat(4, 1, 1)],
            text(255, b"c"),
            0
        )
    );
    assert_eq!(
        say(team, 256 + 1, 4),
        (
            vec![chat(2, 4, 0), chat(3, 4, 0), chat(4, 3, 1)],
            Vec::new(),
            0
        )
    );
    own.set_client_playas(CompanyID::COMPANY_SPECTATOR);
    assert_eq!(
        say(team, 1, 2),
        (vec![chat(2, 2, 0), chat(3, 2, 0)], Vec::new(), 0)
    );
}
