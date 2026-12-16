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
    pub depot: extern "C" fn(u16) -> *mut Depot,
    /// `Depot::Get`, with its native assertion on an invalid index.
    pub get: extern "C" fn(u16) -> *mut Depot,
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
    /// `Depot::GetIfValid(index)`.
    pub(crate) fn get_if_valid(&self, index: DepotID) -> *mut Depot {
        (self.depot)(index.base())
    }
    /// `Depot::Get(index)`.
    pub(crate) fn get(&self, index: DepotID) -> *mut Depot {
        (self.get)(index.base())
    }
    /// `d->xy`.
    pub(crate) fn xy(&self, d: *const Depot) -> TileIndex {
        TileIndex::from_base((self.xy)(d))
    }
}

/// `IsUniqueDepotName`: check whether the given name is globally unique amongst depots.
fn is_unique_depot_name(s: &Services, name: ByteSpan) -> bool {
    for index in (0..=u16::MAX).take((s.pool_size)() as usize) {
        let d = s.get_if_valid(DepotID::from_base(index));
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
    let d = s.get_if_valid(args.depot_id);
    if d.is_null() {
        return crate::command_func::cmd_error(out);
    }

    out.tile_ownership(s.command, s.xy(d));
    if out.failed() {
        return;
    }

    let reset = args.text.size == 0;

    if !reset {
        if (s.shared.utf8_length)(args.text.data, args.text.size) >= MAX_LENGTH_DEPOT_NAME_CHARS {
            return crate::command_func::cmd_error(out);
        }
        if !is_unique_depot_name(s, args.text) {
            return out.error(STR_ERROR_NAME_MUST_BE_UNIQUE);
        }
    }

    if flags.test(DoCommandFlag::Execute) {
        if reset {
            (s.set_name)(d, args.text);
            (s.rail.depot_name)(d);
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
                index: u32::from(args.depot_id.base()),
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
    depot_id: u16,
    text: ByteSpan,
) {
    cmd_rename_depot(
        s,
        Cost(out, s.costs),
        DoCommandFlags::from_base(flags),
        CmdRenameDepot {
            depot_id: DepotID::from_base(depot_id),
            text,
        },
    );
}

#[cfg(test)]
mod tests {
    use super::{CmdRenameDepot, Services, cmd_rename_depot};
    use crate::command_type::{DoCommandFlag, DoCommandFlags};
    use crate::depot_type::{Depot, DepotID};
    use crate::map_func::{BaseTileLayout, ExtendedTileLayout, TileTypeAllocation};
    use crate::services::{ByteSpan, CommandCost, Cost};
    use crate::tile_type::TileType;
    use crate::window_func::testing::{Effect, take};
    use crate::window_type::{WindowClass, WindowNumber};
    use std::cell::{Cell, RefCell};

    /// The depot's tile, its owner and its ID.
    const XY: u32 = 1;
    const OWNER: u8 = 7;
    const ID: DepotID = DepotID::from_base(5);

    thread_local! {
        static DEPOT: Cell<u8> = const { Cell::new(0) };
        /// The calls of the depot's leaves and the cost, in order.
        static CALLS: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
        static COMPANY: Cell<*const crate::company::Services> = const { Cell::new(std::ptr::null()) };
    }
    fn call(name: &'static str) {
        CALLS.with(|c| c.borrow_mut().push(name));
    }
    fn depot_ptr() -> *mut Depot {
        DEPOT.with(Cell::as_ptr).cast()
    }
    extern "C" fn depot(id: u16) -> *mut Depot {
        assert_eq!(id, ID.base());
        depot_ptr()
    }
    extern "C" fn pool_size() -> u32 {
        u32::from(ID.base()) + 1
    }
    extern "C" fn other_depots(id: u16) -> *mut Depot {
        if id == ID.base() {
            depot_ptr()
        } else {
            std::ptr::null_mut()
        }
    }
    extern "C" fn xy(d: *const Depot) -> u32 {
        assert_eq!(d, depot_ptr().cast_const());
        XY
    }
    extern "C" fn name(_: *const Depot) -> ByteSpan {
        ByteSpan {
            data: std::ptr::null(),
            size: 0,
        }
    }
    extern "C" fn set_name(_: *mut Depot, _: ByteSpan) {
        call("set_name");
    }
    extern "C" fn depot_name(d: *mut Depot) {
        assert_eq!(d, depot_ptr());
        call("MakeDefaultName");
    }
    extern "C" fn utf8_length(_: *const u8, size: usize) -> usize {
        size
    }
    extern "C" fn current_company() -> u8 {
        OWNER
    }
    extern "C" fn local_company() -> u8 {
        0
    }
    extern "C" fn company() -> *const crate::company::Services {
        COMPANY.with(Cell::get)
    }
    extern "C" fn zero(_: *mut CommandCost) {
        call("zero");
    }
    extern "C" fn success(_: *const CommandCost) -> bool {
        true
    }

    /// A depot table of test doubles over a map whose tile `XY` is a road depot of company
    /// `OWNER` (`MP_ROAD`, `RoadTileType::Depot` in m5 bits 6..7, the owner in m1).
    fn services() -> &'static Services {
        let base: Box<[BaseTileLayout]> = (0..4)
            .map(|i| BaseTileLayout {
                kind: if i == XY {
                    TileType::MP_ROAD.to_underlying() << 4
                } else {
                    0
                },
                height: 0,
                m2: 0,
                m1: if i == XY { OWNER } else { 0 },
                m3: 0,
                m4: 0,
                m5: if i == XY { 0x80 } else { 0 },
            })
            .collect();
        let extended: Box<[ExtendedTileLayout]> = (0..4)
            .map(|_| ExtendedTileLayout {
                m6: 0,
                m7: 0,
                m8: 0,
            })
            .collect();
        crate::map_func::fixture::set(
            TileTypeAllocation {
                base: Box::into_raw(base).cast::<BaseTileLayout>(),
                extended: Box::into_raw(extended).cast::<ExtendedTileLayout>(),
                count: 4,
                assertions: true,
            },
            1,
        );
        let shared: &'static crate::services::Services =
            Box::leak(Box::new(crate::services::Services {
                map: crate::map_func::fixture::statics(),
                current_company,
                local_company,
                utf8_length,
                ..crate::test_tables::SHARED
            }));
        COMPANY.with(|c| {
            c.set(Box::leak(Box::new(crate::company::Services {
                shared,
                ..crate::test_tables::COMPANY
            })));
        });
        Box::leak(Box::new(Services {
            shared,
            command: Box::leak(Box::new(crate::services::CommandServices {
                company,
                ..crate::test_tables::COMMANDS
            })),
            costs: Box::leak(Box::new(crate::services::CommandCostServices {
                success,
                zero,
                ..crate::test_tables::COMMAND_COSTS
            })),
            rail: Box::leak(Box::new(crate::rail_cmd::RailCommandServices {
                depot_name,
                ..crate::test_tables::RAIL_COMMANDS
            })),
            depot,
            get: depot,
            pool_size,
            xy,
            name,
            set_name,
        }))
    }

    /// `CmdRenameDepot` with `DoCommandFlag::Execute` assigns the name, or clears it and makes
    /// the default name, then dirties the orders windows, the depot's window and its depot
    /// list, in the original's order; without it, it makes no write and no window call. The
    /// depot list's window number is the original's `VehicleListIdentifier(VL_DEPOT_LIST,
    /// VEH_ROAD, OWNER, ID).ToWindowNumber()`: `OWNER << 28 | VEH_ROAD << 26 | VL_DEPOT_LIST <<
    /// 23 | ID`.
    #[test]
    fn rename_depot_dirties_the_orders_depot_and_depot_list_windows_in_order() {
        let s = services();
        let s = &Services {
            depot: other_depots,
            ..*s
        };
        let text = b"Depot";
        let named = ByteSpan {
            data: text.as_ptr(),
            size: text.len(),
        };
        let reset = ByteSpan {
            data: std::ptr::null(),
            size: 0,
        };
        let list = WindowNumber::from_base(7 << 28 | 1 << 26 | 3 << 23 | 5);
        let expected = [
            Effect::SetWindowClassesDirty(WindowClass::WC_VEHICLE_ORDERS),
            Effect::SetWindowDirty(
                WindowClass::WC_VEHICLE_DEPOT,
                WindowNumber::from_base(XY.cast_signed()),
            ),
            Effect::SetWindowDirty(WindowClass::WC_ROADVEH_LIST, list),
        ];
        let out = std::ptr::null_mut::<CommandCost>();
        for (text, writes) in [
            (named, vec!["zero", "set_name", "zero"]),
            (reset, vec!["zero", "set_name", "MakeDefaultName", "zero"]),
        ] {
            take();
            CALLS.with(|c| c.borrow_mut().clear());
            let args = CmdRenameDepot { depot_id: ID, text };
            cmd_rename_depot(s, Cost(out, s.costs), DoCommandFlags::from_base(0), args);
            assert_eq!(take(), []);
            assert_eq!(CALLS.with(RefCell::take), ["zero", "zero"]);
            let execute = DoCommandFlags::from_element(DoCommandFlag::Execute);
            cmd_rename_depot(s, Cost(out, s.costs), execute, args);
            assert_eq!(take(), expected);
            assert_eq!(CALLS.with(RefCell::take), writes);
        }
    }
}
