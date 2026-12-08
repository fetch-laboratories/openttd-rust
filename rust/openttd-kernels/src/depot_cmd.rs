/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Command handling for depots (`depot_cmd.cpp`).
//!
//! `Depot` stays a native pool record (#638): this module reaches it through its pool's
//! leaves. A `*mut Depot` a leaf returns names a live record for the synchronous command,
//! serialized by the game-state mutex, and the leaves that take one read or write only that
//! record.
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::depot_type::{Depot, DepotID, MAX_LENGTH_DEPOT_NAME_CHARS};
use crate::map_func::World;
use crate::services::{
    ByteSpan, CommandCost, CommandCostServices, CommandServices, Cost, Services as Shared,
};
use crate::table::strings::STR_ERROR_NAME_MUST_BE_UNIQUE;
use crate::tile_type::TileIndex;
use crate::vehicle_gui::get_window_class_for_vehicle_type;
use crate::vehiclelist::{VehicleListIdentifier, VehicleListType};
use crate::window_func::{set_window_classes_dirty, set_window_dirty};
use crate::window_type::{WindowClass, WindowNumber};

/// The leaves of the native depot pool and the command services `CmdRenameDepot` calls.
#[repr(C)]
pub struct Services {
    /// The shared service table.
    pub shared: &'static Shared,
    /// The shared command checks.
    pub command: &'static CommandServices,
    /// The `CommandCost` leaves.
    pub costs: &'static CommandCostServices,
    /// Canonical `MakeDefaultName<Depot>` leaf, shared by every depot type.
    pub rail: &'static crate::rail_cmd::RailCommandServices,
    /// `Depot::GetIfValid`.
    pub depot: extern "C" fn(DepotID) -> *mut Depot,
    /// `Depot::Get`, with its native assertion on an invalid index.
    pub get: extern "C" fn(DepotID) -> *mut Depot,
    /// `Depot::GetPoolSize`.
    pub pool_size: extern "C" fn() -> u32,
    /// `Depot::xy`, as its base tile index.
    pub xy: extern "C" fn(*const Depot) -> u32,
    /// `Depot::name`.
    pub name: extern "C" fn(*const Depot) -> ByteSpan,
    /// `Depot::name = text`.
    pub set_name: extern "C" fn(*mut Depot, ByteSpan),
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDDepotServices" ["probe"] => Services { shared, command, costs, rail, depot, get, pool_size, xy, name, set_name };
}

/// `CmdRenameDepot`'s arguments.
#[derive(Clone, Copy)]
struct CmdRenameDepot {
    /// Id of depot.
    depot_id: DepotID,
    /// The new name or an empty string when resetting to the default.
    text: ByteSpan,
}

impl Services {
    /// `d->xy`.
    fn xy(&self, d: *const Depot) -> TileIndex {
        TileIndex((self.xy)(d))
    }
}

/// `IsUniqueDepotName`: check whether the given name is globally unique amongst depots.
fn is_unique_depot_name(s: &Services, name: ByteSpan) -> bool {
    for index in (0..=u16::MAX).take((s.pool_size)() as usize) {
        let d = (s.depot)(DepotID(index));
        if d.is_null() {
            continue;
        }
        let d_name = (s.name)(d);
        if d_name.size != 0 && d_name.same_bytes(name) {
            return false;
        }
    }

    true
}

/// `CmdRenameDepot`: rename a depot.
fn cmd_rename_depot(s: &Services, out: Cost<'_>, flags: DoCommandFlags, args: CmdRenameDepot) {
    let d = (s.depot)(args.depot_id);
    if d.is_null() {
        return crate::command_func::cmd_error(out);
    }

    out.tile_ownership(s.command, s.xy(d).0);
    if !out.ok() {
        return;
    }

    let reset = args.text.size == 0;

    if !reset {
        if (s.shared.utf8_length)(args.text.data, args.text.size) >= MAX_LENGTH_DEPOT_NAME_CHARS {
            return crate::command_func::cmd_error(out);
        }
        if !is_unique_depot_name(s, args.text) {
            return out.error(STR_ERROR_NAME_MUST_BE_UNIQUE.0);
        }
    }

    if flags.test(DoCommandFlag::Execute) {
        if reset {
            (s.set_name)(d, args.text);
            (s.rail.depot_name)(args.depot_id.0);
        } else {
            (s.set_name)(d, args.text);
        }

        /* Update the orders and depot */
        set_window_classes_dirty(WindowClass::WC_VEHICLE_ORDERS);
        set_window_dirty(WindowClass::WC_VEHICLE_DEPOT, WindowNumber::from(s.xy(d)));

        /* Update the depot list */
        let world = World::new(s.shared);
        let vt = world.get_depot_vehicle_type(s.xy(d));
        set_window_dirty(
            get_window_class_for_vehicle_type(vt),
            VehicleListIdentifier {
                r#type: VehicleListType::VL_DEPOT_LIST,
                vtype: vt,
                company: world.owner(s.xy(d)),
                index: u32::from(args.depot_id.0),
            }
            .to_window_number(),
        );
    }
    out.zero();
}

/// `CmdRenameDepot`'s native entry, over its positional arguments.
///
/// # Safety
/// The services, the native output and the borrowed text stay live for the synchronous
/// entry.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_depot_rename(
    s: &Services,
    out: *mut CommandCost,
    flags: u16,
    depot_id: DepotID,
    text: ByteSpan,
) {
    cmd_rename_depot(
        s,
        Cost(out, s.costs),
        DoCommandFlags(flags),
        CmdRenameDepot { depot_id, text },
    );
}
