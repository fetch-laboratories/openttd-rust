/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `network/core/network_game_info.h` and `.cpp`: convert [`NetworkGameInfo`] to a packet and back.
//!
//! Safety contract: the game-state mutex serializes every access to this module's statics and to
//! a [`NetworkGameInfo`]. A pointer a caller passes names a live record
//! or packet. No borrow of the server's own info spans a call that leaves this module, except of
//! the packet writers and the readers of the configs, which reach none. Each `SAFETY` line below
//! cites this contract.
//!
//! The game info has several revisions which we still need to support on the wire. The table below
//! shows the version and size for each field of the serialized [`NetworkGameInfo`].
//!
//! ```text
//! Version: Bytes:  Description:
//!   all      1       the version of this packet's structure
//!
//!   7+       8       amount of ticks this game has been running unpaused.
//!
//!   6+       1       type of storage for the NewGRFs below:
//!                      0 = NewGRF ID and MD5 checksum.
//!                          Used as default for version 5 and below, and for
//!                          later game updates to the Game Coordinator.
//!                      1 = NewGRF ID, MD5 checksum and name.
//!                          Used for direct requests and the first game
//!                          update to Game Coordinator.
//!                      2 = Index in NewGRF lookup table.
//!                          Used for sending server listing from the Game
//!                          Coordinator to the clients.
//!
//!   5+       4       version number of the Game Script (-1 is case none is selected).
//!   5+       var     string with the name of the Game Script.
//!
//!   4+       1       number of GRFs attached (n).
//!   4+       n * var identifiers for GRF files. Consists of:
//!                    Note: the 'vN' refers to packet version and 'type'
//!                    refers to the v6+ type of storage for the NewGRFs.
//!                     - 4 byte variable with the GRF ID.
//!                       For v4, v5, and v6+ in case of type 0 and/or type 1.
//!                     - 16 bytes with the MD5 checksum of the GRF.
//!                       For v4, v5, and v6+ in case of type 0 and/or type 1.
//!                     - string with name of NewGRF.
//!                       For v6+ in case of type 1.
//!                     - 4 byte lookup table index.
//!                       For v6+ in case of type 2.
//!
//!   3+       4       current calendar date in days since 1-1-0 (DMY)
//!   3+       4       calendar start date in days since 1-1-0 (DMY)
//!
//!   2+       1       maximum number of companies allowed on the server
//!   2+       1       number of companies on the server
//!   2+       1       maximum number of spectators allowed on the server
//!
//!   1+       var     string with the name of the server
//!   1+       var     string with the revision of the server
//!   1 - 5    1       the language run on the server
//!                    (0 = any, 1 = English, 2 = German, 3 = French)
//!   1+       1       whether the server uses a password (0 = no, 1 = yes)
//!   1+       1       maximum number of clients allowed on the server
//!   1+       1       number of clients on the server
//!   1+       1       number of spectators on the server
//!   1 & 2    2       current game date in days since 1-1-1920 (DMY)
//!   1 & 2    2       game introduction date in days since 1-1-1920 (DMY)
//!   1 - 5    var     string with the name of the map
//!   1+       2       width of the map in tiles
//!   1+       2       height of the map in tiles
//!   1+       1       type of map:
//!                    (0 = temperate, 1 = arctic, 2 = desert, 3 = toyland)
//!   1+       1       whether the server is dedicated (0 = no, 1 = yes)
//! ```

use crate::debug::{Bytes, debug};
use crate::game_state::GameState;
use crate::industrytype::NativeVec;
use crate::landscape_type::{LandscapeType, NUM_LANDSCAPE};
use crate::map_func::World;
use crate::math::clamp;
use crate::network_config::{
    NETWORK_GAME_INFO_VERSION, NETWORK_GRF_NAME_LENGTH, NETWORK_NAME_LENGTH,
    NETWORK_REVISION_LENGTH,
};
use crate::network_frame::{Services as FrameServices, packet_recv_text};
use crate::newgrf_config::{
    self, FindGRFConfigMode, GRFConfig, GRFConfigFlag, GRFConfigList, GRFIdentifier, GRFStatus,
};
use crate::packet::{self, State as Packet};
use crate::raw_field::{read_field, write_field};
use crate::rev::RevisionVariables;
use crate::services::Services;
use crate::services_assert::native_assert;
use crate::settings_type::{settings_client, settings_game};
use crate::strings_func::get_string;
use crate::table::strings::STR_CONFIG_ERROR_INVALID_GRF_UNKNOWN;
use crate::timer_game_calendar::{CalendarDate, CalendarTime, convert_ymd_to_date};
use crate::timer_game_common::calendar_date;
use crate::timer_game_tick::{DAY_TICKS, tick_counter};
use std::collections::BTreeMap;
use std::sync::OnceLock;

/// How many hex digits of the git hash to include in network revision string. Determined as 10 hex
/// digits + 2 characters for -g/-u/-m prefix.
const GITHASH_SUFFIX_LEN: usize = 12;

/// `NewGRFSerializationType`: the different types/ways a `NewGRF` can be serialized in the
/// `GameInfo` since version 6.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct NewGRFSerializationType(u8);

impl NewGRFSerializationType {
    /// Unique GRF ID and MD5 checksum.
    const NST_GRFID_MD5: Self = Self(0);
    /// Unique GRF ID, MD5 checksum and name.
    const NST_GRFID_MD5_NAME: Self = Self(1);
    /// Unique ID into a lookup table that is sent before.
    const NST_LOOKUP_ID: Self = Self(2);
    /// The end of the list (period).
    const NST_END: Self = Self(3);
}

/// Client compatibility with a game server (`version_compatible` and `compatible`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameCompatibility {
    /// Server revision is incompatible with our client.
    Incompatible,
    /// Server revision matches, but one or more `NewGRF`s are missing.
    MissingNewGRFs,
    /// Server revision and all `NewGRF`s match.
    Compatible,
}

impl GameCompatibility {
    /// Whether the server's revision matches our client (`version_compatible`).
    #[must_use]
    pub const fn version_compatible(self) -> bool {
        !matches!(self, Self::Incompatible)
    }

    /// Whether both the server's revision and its `NewGRF`s match our client (`compatible`).
    #[must_use]
    pub const fn is_compatible(self) -> bool {
        matches!(self, Self::Compatible)
    }
}

/// `NetworkGameInfo`: the game information that is sent from the server to the clients, with
/// extra information only required at the client side. `NetworkServerGameInfo`, the server's
/// own, is the same record, whose compatibility field nothing reads.
pub struct NetworkGameInfo {
    /// List of `NewGRF` files used
    pub grfconfig: GRFConfigList,
    /// When the game started.
    pub calendar_start: CalendarDate,
    /// Current calendar date.
    pub calendar_date: CalendarDate,
    /// Amount of ticks the game has been running unpaused.
    pub ticks_playing: u64,
    /// Map width
    pub map_width: u16,
    /// Map height
    pub map_height: u16,
    /// Server name
    pub server_name: NativeVec<u8>,
    /// The version number the server is using (e.g.: 'r304' or 0.5.0)
    pub server_revision: NativeVec<u8>,
    /// Is this a dedicated server?
    pub dedicated: bool,
    /// Is this server passworded?
    pub use_password: bool,
    /// Current count of clients on server
    pub clients_on: u8,
    /// Max clients allowed on server
    pub clients_max: u8,
    /// How many started companies do we have
    pub companies_on: u8,
    /// Max companies allowed on server
    pub companies_max: u8,
    /// How many spectators do we have?
    pub spectators_on: u8,
    /// The used landscape
    pub landscape: LandscapeType,
    /// Version of the gamescript.
    pub gamescript_version: i32,
    /// Name of the gamescript.
    pub gamescript_name: NativeVec<u8>,
    /// Revision and `NewGRF` compatibility with our client.
    pub compatibility: GameCompatibility,
}

impl NetworkGameInfo {
    /// `NetworkGameInfo{}`.
    pub(crate) const fn new() -> Self {
        Self {
            grfconfig: GRFConfigList::new(),
            calendar_start: CalendarDate::from_base(0),
            calendar_date: CalendarDate::from_base(0),
            ticks_playing: 0,
            map_width: 0,
            map_height: 0,
            server_name: NativeVec::new(),
            server_revision: NativeVec::new(),
            dedicated: false,
            use_password: false,
            clients_on: 0,
            clients_max: 0,
            companies_on: 0,
            companies_max: 0,
            spectators_on: 0,
            landscape: LandscapeType::Temperate,
            gamescript_version: 0,
            gamescript_name: NativeVec::new(),
            compatibility: GameCompatibility::Incompatible,
        }
    }
}

impl Drop for NetworkGameInfo {
    /// The list owns its configs.
    fn drop(&mut self) {
        newgrf_config::clear_grf_config_list(&raw mut self.grfconfig);
    }
}

/// `NamedGRFIdentifier`: container to hold the GRF identifier (GRF ID + MD5 checksum) and the name
/// associated with that `NewGRF`.
#[derive(Clone, Debug)]
pub(crate) struct NamedGRFIdentifier {
    /// The unique identifier of the `NewGRF`.
    ident: GRFIdentifier,
    /// The name of the `NewGRF`.
    name: Vec<u8>,
}

impl NamedGRFIdentifier {
    pub(crate) const fn new() -> Self {
        Self {
            ident: GRFIdentifier::new(),
            name: Vec::new(),
        }
    }
}

/// `_network_game_info`: information about our game.
static NETWORK_GAME_INFO: GameState<NetworkGameInfo> = GameState::new(NetworkGameInfo::new());

/// `GameInfoNewGRFLookupTable`: lookup table for the `GameInfo` in case of `NST_LOOKUP_ID`.
pub(crate) type NewGRFLookupTable = BTreeMap<u32, NamedGRFIdentifier>;

/// `_network_game_info = {}`.
#[expect(unsafe_code, reason = "replaces the process-wide info")]
pub(crate) fn reset_network_game_info() {
    // SAFETY: The module's contract; the old info's drop reaches no other state.
    unsafe { *NETWORK_GAME_INFO.get() = NetworkGameInfo::new() };
}

/// `_network_game_info.clients_on`.
#[expect(unsafe_code, reason = "a field-sized load of the process-wide info")]
pub(crate) fn clients_on() -> u8 {
    read_field!(NETWORK_GAME_INFO.get(), clients_on)
}

/// `_network_game_info.clients_on = clients_on`.
#[expect(unsafe_code, reason = "a field-sized store of the process-wide info")]
pub(crate) fn set_clients_on(clients_on: u8) {
    write_field!(NETWORK_GAME_INFO.get(), clients_on, clients_on);
}

/// `text.find_last_of('-')`.
fn last_dash(text: &[u8]) -> Option<usize> {
    text.iter().rposition(|&byte| byte == b'-')
}

/// The body of `GetNetworkRevisionString`'s first call. The prefixes `dbg_seed-` and `dbg_sync-`
/// of a developer's `RANDOM_DEBUG` build are left out, as such a build is (`network_frame.rs`).
fn make_network_revision(rev: &RevisionVariables) -> Vec<u8> {
    /* Just a standard build. */
    let mut network_revision = rev.revision().to_vec();
    if rev.revision_tagged != 0 {
        /* Tagged; do not mangle further, though ensure it's not too long. */
        if network_revision.len() >= NETWORK_REVISION_LENGTH {
            network_revision.truncate(NETWORK_REVISION_LENGTH - 1);
        }
    } else {
        /* Not tagged; add the githash suffix while ensuring the string does not become too long. */
        native_assert!(rev.revision_modified < 3);
        let mut githash_suffix = vec![b'-', b"gum"[usize::from(rev.revision_modified)]];
        githash_suffix.extend_from_slice(rev.revision_hash());
        githash_suffix.truncate(GITHASH_SUFFIX_LEN);

        /* Where did the hash start in the original string? Overwrite from that position, unless that would create a too long string. */
        let mut hash_end = last_dash(&network_revision).unwrap_or(network_revision.len());
        if hash_end + githash_suffix.len() >= NETWORK_REVISION_LENGTH {
            hash_end = NETWORK_REVISION_LENGTH - githash_suffix.len() - 1;
        }

        /* Replace the git hash in revision string. */
        network_revision.truncate(hash_end);
        network_revision.extend_from_slice(&githash_suffix);
    }
    // The size does not include the terminator, the constant does, hence strictly less than.
    native_assert!(network_revision.len() < NETWORK_REVISION_LENGTH);
    debug!(
        net,
        3,
        "Network revision name: {}",
        Bytes(&network_revision)
    );
    network_revision
}

/// `GetNetworkRevisionString`: get the network version string used by this build. The returned
/// string is guaranteed to be at most `NETWORK_REVISION_LENGTH` bytes including '\0' terminator.
pub(crate) fn get_network_revision_string(s: &Services) -> &'static [u8] {
    static NETWORK_REVISION: OnceLock<Vec<u8>> = OnceLock::new();
    NETWORK_REVISION.get_or_init(|| make_network_revision(crate::rev::revision(s)))
}

/// `ExtractNetworkRevisionHash`: extract the git hash from the revision string, which is formatted
/// as DATE-BRANCH-GITHASH.
fn extract_network_revision_hash(revision_string: &[u8]) -> &[u8] {
    last_dash(revision_string).map_or(&[], |index| &revision_string[index..])
}

/// `IsNetworkCompatibleVersion`: checks whether the given version string is compatible with our
/// version. First tries to match the full string, if that fails, attempts to compare just git
/// hashes.
pub(crate) fn is_network_compatible_version(s: &Services, other: &[u8]) -> bool {
    is_compatible_with(
        get_network_revision_string(s),
        crate::rev::revision(s).revision_tagged != 0,
        other,
    )
}

/// `IsNetworkCompatibleVersion` of a build whose revision string is `our_revision`.
fn is_compatible_with(our_revision: &[u8], tagged: bool, other: &[u8]) -> bool {
    if our_revision == other {
        return true;
    }

    /* If this version is tagged, then the revision string must be a complete match,
     * since there is no git hash suffix in it.
     * This is needed to avoid situations like "1.9.0-beta1" comparing equal to "2.0.0-beta1".  */
    if tagged {
        return false;
    }

    /* One of the versions is for some sort of debugging, but not both. */
    for prefix in [b"dbg_seed", b"dbg_sync"] {
        if other.starts_with(prefix) != our_revision.starts_with(prefix) {
            return false;
        }
    }

    let hash1 = extract_network_revision_hash(our_revision);
    let hash2 = extract_network_revision_hash(other);
    hash1 == hash2
}

/// `CheckGameCompatibility`: check if an game entry is compatible with our client.
///
/// # Safety
/// `ngi` is live, and nothing borrows it.
#[expect(unsafe_code, reason = "reaches the fields of a live info")]
pub(crate) unsafe fn check_game_compatibility(s: &Services, ngi: *mut NetworkGameInfo) {
    // SAFETY: The caller's contract, and the module's: the list's elements are live configs. Each
    // borrow is of one field, and nothing changes that field meanwhile.
    unsafe {
        /* Check if we are allowed on this server based on the revision-check. */
        if !is_network_compatible_version(s, &(*ngi).server_revision) {
            (*ngi).compatibility = GameCompatibility::Incompatible;
            return;
        }
        /* Check if we have all the GRFs on the client-system too. */
        let missing = (*ngi)
            .grfconfig
            .iter()
            .any(|&c| (*c).status == GRFStatus::GCS_NOT_FOUND);
        (*ngi).compatibility = if missing {
            GameCompatibility::MissingNewGRFs
        } else {
            GameCompatibility::Compatible
        };
    }
}

/// `FillStaticNetworkServerGameInfo`: fill the server's info with the static content, or things
/// that are so static they can be updated on request from a settings change. `dedicated` is
/// `_network_dedicated`.
#[expect(unsafe_code, reason = "writes the process-wide info")]
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original stores the map's size in a `uint16_t`"
)]
pub(crate) fn fill_static_network_server_game_info(s: &Services, dedicated: bool) {
    let revision = get_network_revision_string(s);
    // SAFETY: The module's contract; nothing below reaches the info but through this borrow.
    let info = unsafe { &mut *NETWORK_GAME_INFO.get() };
    let network = &settings_client().network;
    info.use_password = crate::owned_bytes::span(&network.server_password).size != 0;
    info.calendar_start =
        convert_ymd_to_date(settings_game().game_creation.starting_year.get(), 0, 1);
    info.clients_max = network.max_clients.get();
    info.companies_max = network.max_companies.get();
    let map = World::new(s);
    info.map_width = map.dimensions.size_x() as u16;
    info.map_height = map.size_y() as u16;
    info.landscape = settings_game().game_creation.landscape.get();
    info.dedicated = dedicated;
    newgrf_config::copy_grf_config_list(&raw mut info.grfconfig, newgrf_config::grfconfig(), false);

    // SAFETY: The setting's bytes are live, and another object's.
    unsafe {
        crate::owned_bytes::assign(
            &raw mut info.server_name,
            crate::owned_bytes::span(&network.server_name),
        );
    }
    info.server_revision = NativeVec::from_vec(revision.to_vec());
}

/// `GetCurrentNetworkServerGameInfo`: update the server's info with its latest information.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's cast of the number of companies"
)]
#[expect(unsafe_code, reason = "field-sized stores to the process-wide info")]
fn get_current_network_server_game_info(f: &FrameServices) -> *const NetworkGameInfo {
    let info = NETWORK_GAME_INFO.get();
    /* These variables are updated inside _network_game_info as if they are global variables:
     *  - clients_on
     *  - invite_code
     * These don't need to be updated manually here.
     */
    write_field!(
        info,
        companies_on,
        crate::company_base::get_num_items(f.command.company) as u8
    );
    write_field!(
        info,
        spectators_on,
        crate::network_internal::network_spectator_count()
    );
    write_field!(info, calendar_date, calendar_date());
    write_field!(info, ticks_playing, tick_counter());
    info
}

/// `HandleIncomingNetworkGameInfoGRFConfig`: function that is called for every `GRFConfig` that is
/// read when receiving a `NetworkGameInfo`. Only grfid and md5sum are set, the rest is zero. This
/// function must set all appropriate fields. This GRF is later appended to the grfconfig list of
/// the `NetworkGameInfo`. `name` is the name of the `NewGRF`, empty when unknown.
#[expect(unsafe_code, reason = "reads a scanned config")]
fn handle_incoming_network_game_info_grf_config(config: &mut GRFConfig, name: &[u8]) {
    /* Find the matching GRF file */
    let f = newgrf_config::find_grf_config(
        config.ident.grfid,
        FindGRFConfigMode::FGCM_EXACT,
        Some(&config.ident.md5sum),
        0,
    );
    // SAFETY: The module's contract: a found config is a live one of `_all_grfs`, which nothing
    // here changes.
    if let Some(f) = unsafe { f.as_ref() } {
        config.filename.clone_from(&f.filename);
        config.name.assign(&f.name);
        config.info.assign(&f.info);
        config.url.assign(&f.url);
    } else {
        let unknown;
        let name = if name.is_empty() {
            unknown = get_string(STR_CONFIG_ERROR_INVALID_GRF_UNKNOWN, []);
            &unknown
        } else {
            name
        };
        crate::newgrf_text::add_default_grf_text_to_wrapper(&mut config.name, name);
        config.status = GRFStatus::GCS_NOT_FOUND;
    }
    config.flags.set(GRFConfigFlag::Copy);
}

/// `SerializeNetworkGameInfo(p, GetCurrentNetworkServerGameInfo(), send_newgrf_names)`: serializes
/// the server's current info to the packet.
#[expect(unsafe_code, reason = "reads the process-wide info and its configs")]
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original sends the number of GRFs as a `uint8_t`"
)]
pub(crate) fn serialize_current_network_game_info(
    f: &FrameServices,
    p: &mut Packet,
    send_newgrf_names: bool,
) {
    // SAFETY: The module's contract; the writers of the packet do not reach the info.
    let info = unsafe { &*get_current_network_server_game_info(f) };
    p.send_uint8(NETWORK_GAME_INFO_VERSION);

    /*
     *              Please observe the order.
     * The parts must be read in the same order as they are sent!
     */

    /* Update the documentation of this module on changes
     * to the NetworkGameInfo wire-protocol! */

    /* NETWORK_GAME_INFO_VERSION = 7 */
    p.send_uint64(info.ticks_playing);

    /* NETWORK_GAME_INFO_VERSION = 6 */
    let newgrf_serialisation = if send_newgrf_names {
        NewGRFSerializationType::NST_GRFID_MD5_NAME
    } else {
        NewGRFSerializationType::NST_GRFID_MD5
    };
    p.send_uint8(newgrf_serialisation.0);

    /* NETWORK_GAME_INFO_VERSION = 5 */
    // SAFETY: The selected script's info is live while it is selected.
    let game_info = unsafe { crate::game::get_info().as_ref() };
    p.send_uint32(game_info.map_or(-1, |info| info.version).cast_unsigned());
    p.send_string(game_info.map_or(&[], |info| info.name.as_slice()));

    /* NETWORK_GAME_INFO_VERSION = 4 */
    {
        /* Only send the GRF Identification (GRF_ID and MD5 checksum) of
         * the GRFs that are needed, i.e. the ones that the server has
         * selected in the NewGRF GUI and not the ones that are used due
         * to the fact that they are in [newgrf-static] in openttd.cfg */
        let needed = || {
            info.grfconfig
                .iter()
                // SAFETY: The module's contract: the list's elements are live configs.
                .map(|&c| unsafe { &*c })
                .filter(|c| !c.flags.test(GRFConfigFlag::Static))
        };
        p.send_uint8(needed().count() as u8); // Send number of GRFs

        /* Send actual GRF Identifications */
        for c in needed() {
            serialize_grf_identifier(p, &c.ident);
            if send_newgrf_names {
                // SAFETY: The name lives as long as the config, which nothing changes.
                p.send_string(unsafe { c.get_name().bytes() });
            }
        }
    }

    /* NETWORK_GAME_INFO_VERSION = 3 */
    p.send_uint32(info.calendar_date.base().cast_unsigned());
    p.send_uint32(info.calendar_start.base().cast_unsigned());

    /* NETWORK_GAME_INFO_VERSION = 2 */
    p.send_uint8(info.companies_max);
    p.send_uint8(info.companies_on);
    p.send_uint8(info.clients_max); // Used to be max-spectators

    /* NETWORK_GAME_INFO_VERSION = 1 */
    p.send_string(&info.server_name);
    p.send_string(&info.server_revision);
    p.send_bool(info.use_password);
    p.send_uint8(info.clients_max);
    p.send_uint8(info.clients_on);
    p.send_uint8(info.spectators_on);
    p.send_uint16(info.map_width);
    p.send_uint16(info.map_height);
    p.send_uint8(info.landscape.to_underlying());
    p.send_bool(info.dedicated);
}

/// `TimerGameCalendar::Date{Clamp(p.Recv_uint32(), 0, CalendarTime::MAX_DATE.base())}`. The mixed
/// arguments select the `int` overload of `Clamp`, so a value past `INT32_MAX` is negative there
/// and becomes 0.
///
/// # Safety
/// `p` is a live packet that nothing borrows.
#[expect(unsafe_code, reason = "reads a live packet")]
unsafe fn recv_date(p: *mut Packet) -> CalendarDate {
    // SAFETY: The caller's contract.
    let date = unsafe { packet::recv_uint32(p) }.cast_signed();
    CalendarDate::from_base(clamp(date, 0, CalendarTime::MAX_DATE.base()))
}

/// `DeserializeNetworkGameInfo`: deserializes the `NetworkGameInfo` from the packet.
/// `newgrf_lookup_table` holds the `NewGRF`s that the sender may name by their index, if it is given.
///
/// # Safety
/// `p` is a live packet that nothing borrows, under the contract of [`deserialize_grf_identifier`].
/// `info` is live, and nothing borrows it.
#[expect(unsafe_code, reason = "reads a live packet")]
pub(crate) unsafe fn deserialize_network_game_info(
    p: *mut Packet,
    info: *mut NetworkGameInfo,
    newgrf_lookup_table: Option<&NewGRFLookupTable>,
) {
    // SAFETY: The caller's contract, which every read of the packet below cites.
    let game_info_version = unsafe { packet::recv_uint8(p) };
    let mut newgrf_serialisation = NewGRFSerializationType::NST_GRFID_MD5;

    /*
     *              Please observe the order.
     * The parts must be read in the same order as they are sent!
     */

    /* Update the documentation of this module on changes
     * to the NetworkGameInfo wire-protocol! */

    if (1..=7).contains(&game_info_version) {
        if game_info_version >= 7 {
            // SAFETY: As above.
            unsafe { (*info).ticks_playing = packet::recv_uint64(p) };
        }

        if game_info_version >= 6 {
            // SAFETY: As above.
            newgrf_serialisation = NewGRFSerializationType(unsafe { packet::recv_uint8(p) });
            if newgrf_serialisation >= NewGRFSerializationType::NST_END {
                return;
            }
        }

        if game_info_version >= 5 {
            // SAFETY: As above.
            unsafe { (*info).gamescript_version = packet::recv_uint32(p).cast_signed() };
            // SAFETY: As above.
            unsafe {
                let gamescript_name = packet_recv_text(p, NETWORK_NAME_LENGTH);
                (*info).gamescript_name = NativeVec::from_vec(gamescript_name);
            }
        }

        if game_info_version >= 4 {
            /* Ensure that the maximum number of NewGRFs and the field in the network
             * protocol are matched to each other. If that is not the case anymore a
             * check must be added to ensure the received data is still valid. */
            const _: () = assert!(u8::MAX as u32 == crate::network_config::NETWORK_MAX_GRF_COUNT);
            // SAFETY: As above.
            let num_grfs = unsafe { packet::recv_uint8(p) };

            // SAFETY: As above; no reference is formed.
            let dst = unsafe { &raw mut (*info).grfconfig };
            for _ in 0..num_grfs {
                let mut grf = NamedGRFIdentifier::new();
                match newgrf_serialisation {
                    NewGRFSerializationType::NST_GRFID_MD5 => {
                        // SAFETY: As above.
                        unsafe { deserialize_grf_identifier(p, &mut grf.ident) };
                    }

                    NewGRFSerializationType::NST_GRFID_MD5_NAME => {
                        // SAFETY: As above.
                        unsafe { deserialize_grf_identifier_with_name(p, &mut grf) };
                    }

                    NewGRFSerializationType::NST_LOOKUP_ID => {
                        let Some(newgrf_lookup_table) = newgrf_lookup_table else {
                            return;
                        };
                        // SAFETY: As above.
                        let index = unsafe { packet::recv_uint32(p) };
                        let Some(it) = newgrf_lookup_table.get(&index) else {
                            return;
                        };
                        grf.clone_from(it);
                    }

                    _ => crate::services_assert::not_reached(),
                }

                let mut c = GRFConfig::new(NativeVec::new());
                c.ident = grf.ident;
                handle_incoming_network_game_info_grf_config(&mut c, &grf.name);

                /* Append GRFConfig to the list */
                let end = newgrf_config::list_len(dst);
                newgrf_config::insert_grf_config(dst, end, newgrf_config::new_config(c));
            }
        }

        if game_info_version >= 3 {
            // SAFETY: As above.
            unsafe { (*info).calendar_date = recv_date(p) };
            // SAFETY: As above.
            unsafe { (*info).calendar_start = recv_date(p) };
        }

        // SAFETY: As above.
        unsafe { deserialize_oldest_fields(p, info, game_info_version) };
    }

    /* For older servers, estimate the ticks running based on the calendar date. */
    if game_info_version < 7 {
        // SAFETY: As above.
        unsafe {
            let days = ((*info).calendar_date.base() - (*info).calendar_start.base()).max(0);
            (*info).ticks_playing =
                u64::from(days.cast_unsigned()) * u64::from(DAY_TICKS.cast_unsigned());
        }
    }
}

/// The fields of the first two versions, in `DeserializeNetworkGameInfo`'s order.
///
/// # Safety
/// As [`deserialize_network_game_info`].
#[expect(unsafe_code, reason = "reads a live packet")]
unsafe fn deserialize_oldest_fields(
    p: *mut Packet,
    info: *mut NetworkGameInfo,
    game_info_version: u8,
) {
    // SAFETY: The caller's contract.
    unsafe {
        if game_info_version >= 2 {
            (*info).companies_max = packet::recv_uint8(p);
            (*info).companies_on = packet::recv_uint8(p);
            packet::recv_uint8(p); // Used to contain max-spectators.
        }

        (*info).server_name = NativeVec::from_vec(packet_recv_text(p, NETWORK_NAME_LENGTH));
        (*info).server_revision = NativeVec::from_vec(packet_recv_text(p, NETWORK_REVISION_LENGTH));
        if game_info_version < 6 {
            packet::recv_uint8(p); // Used to contain server-lang.
        }
        (*info).use_password = packet::recv_bool(p);
        (*info).clients_max = packet::recv_uint8(p);
        (*info).clients_on = packet::recv_uint8(p);
        (*info).spectators_on = packet::recv_uint8(p);
        if game_info_version < 3 {
            // 16 bits dates got scrapped and are read earlier
            const START: CalendarDate = CalendarTime::DAYS_TILL_ORIGINAL_BASE_YEAR;
            (*info).calendar_date = START + i32::from(packet::recv_uint16(p));
            (*info).calendar_start = START + i32::from(packet::recv_uint16(p));
        }
        if game_info_version < 6 {
            while packet::recv_uint8(p) != 0 {} // Used to contain the map-name.
        }
        (*info).map_width = packet::recv_uint16(p);
        (*info).map_height = packet::recv_uint16(p);
        (*info).landscape = LandscapeType::from_underlying(packet::recv_uint8(p));
        (*info).dedicated = packet::recv_bool(p);

        if (*info).landscape.to_underlying() >= NUM_LANDSCAPE {
            (*info).landscape = LandscapeType::Temperate;
        }
    }
}

/// `SerializeGRFIdentifier`: serializes the `GRFIdentifier` (GRF ID and MD5 checksum) to the
/// packet. `p` is the packet to write the data to and `grf` the `GRFIdentifier` to serialize.
pub(crate) fn serialize_grf_identifier(p: &mut Packet, grf: &GRFIdentifier) {
    p.send_uint32(grf.grfid);
    p.send_bytes(&grf.md5sum);
}

/// `DeserializeGRFIdentifier`: deserializes the `GRFIdentifier` (GRF ID and MD5 checksum) from
/// the packet `p` to `grf`.
///
/// # Safety
/// `p` is a live packet that nothing borrows. As in the original, which checks no length before
/// `Recv_bytes`, the packet after the GRF ID read has either no bytes left or at least the
/// checksum's (#41).
#[expect(
    unsafe_code,
    reason = "The packet's receive operations take its raw native record."
)]
pub(crate) unsafe fn deserialize_grf_identifier(p: *mut Packet, grf: &mut GRFIdentifier) {
    // SAFETY: The caller's contract, which keeps `recv_bytes`'s precondition: after the GRF ID
    // read, a nonempty source holds the checksum's bytes (#41).
    unsafe {
        grf.grfid = packet::recv_uint32(p);
        (*p).recv_bytes(&mut grf.md5sum);
    }
}

/// `DeserializeGRFIdentifierWithName`: deserializes the `NamedGRFIdentifier` (GRF ID, MD5 checksum
/// and name) from the packet `p` to `grf`.
///
/// # Safety
/// As [`deserialize_grf_identifier`].
#[expect(unsafe_code, reason = "reads a live packet")]
pub(crate) unsafe fn deserialize_grf_identifier_with_name(
    p: *mut Packet,
    grf: &mut NamedGRFIdentifier,
) {
    // SAFETY: The caller's contract.
    unsafe {
        deserialize_grf_identifier(p, &mut grf.ident);
        grf.name = packet_recv_text(p, NETWORK_GRF_NAME_LENGTH);
    }
}

#[cfg(test)]
mod tests;
