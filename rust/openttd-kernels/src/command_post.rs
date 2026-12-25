/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The tables of the commands' procedures, bound once for the process: a caller of
//! [`crate::command::PostedCommand`] has none to pass.
//!
//! The native table binds before `main`. It has a getter for each table that no other table
//! names; the functions below give every table a procedure reads. Tables live for the process.
use crate::company::Services as Company;
use crate::game_state::ServiceSlot;
use crate::services::CommandServices;

crate::abi::service_table! {
    fn abi_service_table;
    /// The getters of the tables. A getter constructs its table at its first call, so the
    /// binding constructs none.
    "OpenTTDCommandPostServices" ["command_post"] => pub struct Services {
        /// The command table.
        pub(crate) command: extern "C" fn() -> &'static CommandServices,
        /// The depot table.
        pub(crate) depots: extern "C" fn() -> &'static crate::depot_cmd::Services,
        /// The network command table, for `NetworkSendCommand`.
        pub(crate) network: extern "C" fn() -> &'static crate::network_command::Services,
        /// The session table.
        pub(crate) session: extern "C" fn() -> &'static crate::session::Services,
        /// The sign table.
        pub(crate) signs: extern "C" fn() -> &'static crate::signs_cmd::Services,
        /// The vehicle clone table, which names the other vehicle tables.
        pub(crate) vehicle_clone: extern "C" fn() -> &'static crate::vehicle_transactions::clone::Services,
    }
}

/// The bound table; the native table binds before `main`, and a test may rebind it.
static SERVICES: ServiceSlot<Services> = ServiceSlot::null();

/// Bind the native table during static initialization.
///
/// # Safety
/// `services` lives for the process.
#[expect(
    unsafe_code,
    reason = "the binding export and its process-lifetime pointer contract"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_command_post_bind(services: *const Services) {
    // SAFETY: This function's contract.
    bind(unsafe { &*services });
}

/// Bind `services` for the process, in place of any earlier binding.
pub(crate) fn bind(services: &'static Services) {
    SERVICES.exchange(services);
}

/// Bind `services` until the returned guard drops.
#[cfg(test)]
pub(crate) fn bind_for_test(
    services: &'static Services,
) -> crate::game_state::ServiceGuard<Services> {
    SERVICES.guard(services)
}

/// Bind `services` for the process where no test has bound a table: for a fixture that other
/// fixtures build on.
#[cfg(test)]
#[expect(unsafe_code, reason = "reads the process-wide slot")]
pub(crate) fn bind_if_unbound(services: &'static Services) {
    // SAFETY: A pointer-sized load of the slot.
    if unsafe { *SERVICES.get() }.is_null() {
        bind(services);
    }
}

/// The bound table; a call before the native table binds aborts.
#[expect(unsafe_code, reason = "reads the process-wide slot")]
pub(crate) fn services() -> &'static Services {
    // SAFETY: The slot holds null or a table that lives for the process; bindings run before
    // `main` or under the game-state mutex.
    let table = unsafe { *SERVICES.get() };
    if table.is_null() {
        std::process::abort();
    }
    // SAFETY: As above.
    unsafe { &*table }
}

/// The table another table names.
#[expect(unsafe_code, reason = "tables name one another by pointer")]
fn named<T>(table: *const T) -> &'static T {
    // SAFETY: The callers below pass what a bound table names: a table that lives for the
    // process.
    unsafe { &*table }
}

/// The command table.
pub(crate) fn command() -> &'static CommandServices {
    (services().command)()
}

/// The shared table.
pub(crate) fn shared() -> &'static crate::services::Services {
    command().shared
}

/// The company table.
pub(crate) fn company() -> &'static Company {
    named((command().company)())
}

/// The company identity table.
pub(crate) fn identity() -> &'static crate::company_identity::Services {
    company().identity
}

/// The engine table.
pub(crate) fn engines() -> &'static crate::engine::Services {
    named((company().engines)())
}

/// The table of the goals, story pages and leagues.
pub(crate) fn objectives() -> &'static crate::objectives::Services {
    (company().objectives)()
}

/// The settings table.
pub(crate) fn settings() -> &'static crate::settings_table::Services {
    (company().settings)()
}

/// The landscape command table.
pub(crate) fn landscape() -> &'static crate::landscape_cmd::LandscapeServices {
    named((command().landscape_commands)())
}

/// The tables of the landscape's tile procedures.
pub(crate) fn tile_procs() -> &'static crate::landscape_cmd::TileServices {
    named(landscape().tile_procs)
}

/// The tables of the tile owners: rail, stations, water, objects, industries, tunnels and
/// bridges.
pub(crate) fn tile_owners() -> &'static crate::tile_owner::Services {
    named(tile_procs().owners)
}

/// The road command table.
pub(crate) fn roads() -> &'static crate::road_cmd::RoadCommandServices {
    named((shared().road_commands)())
}

/// The town command table.
pub(crate) fn town_commands() -> &'static crate::town::commands::CommandServices {
    named((town_founding().commands)())
}

/// The town founding table.
pub(crate) fn town_founding() -> &'static crate::town::founding::FoundingServices {
    named(world().town)
}

/// The subsidy table.
pub(crate) fn subsidies() -> &'static crate::subsidy::Services {
    named(town_commands().subsidies)
}

/// The vehicle construction table.
pub(crate) fn vehicle_build() -> &'static crate::vehicle_transactions::build::Services {
    (services().vehicle_clone)().build
}

/// The table the vehicle commands share, with the orders and the autoreplace rules.
pub(crate) fn vehicles() -> &'static crate::vehicle_transactions::CommonServices {
    vehicle_build().refit.common
}

/// The group table.
pub(crate) fn groups() -> &'static crate::fleet::GroupServices {
    vehicles().base.groups
}

/// `_network_own_client_id`.
pub(crate) fn own_client_id() -> crate::network_type::ClientID {
    crate::network_client::own_client_id(named((services().session)().network).client)
}

/// The world generation table.
pub(crate) fn world() -> &'static crate::genworld::WorldServices {
    named(((services().session)().world)())
}

/// `_networking`: are we in networking mode?
pub(crate) fn networking() -> bool {
    (company().finance.networking)()
}

/// `_network_server`: does this client host the network game?
pub(crate) fn network_server() -> bool {
    (company().network_server)()
}
