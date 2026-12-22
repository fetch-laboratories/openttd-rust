/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Command handling for depots (`depot_cmd.cpp`).
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::depot_base::{DepotRef, iterate_depots};
use crate::depot_type::{DepotID, MAX_LENGTH_DEPOT_NAME_CHARS};
use crate::map_func::World;
use crate::services::{
    ByteSpan, CommandCost, CommandCostServices, CommandServices, Cost, Services as Shared,
};
use crate::table::strings::STR_ERROR_NAME_MUST_BE_UNIQUE;
use crate::vehicle_gui::get_window_class_for_vehicle_type;
use crate::vehiclelist::{VehicleListIdentifier, VehicleListType};
use crate::window_func::{set_window_classes_dirty, set_window_dirty};
use crate::window_type::{WindowClass, WindowNumber};

crate::abi::service_table! {
    fn abi_service_table;
    /// The command services `CmdRenameDepot` calls.
    "OpenTTDDepotServices" ["depot"] => pub struct Services {
        /// The shared command checks.
        pub command: &'static CommandServices = &crate::test_tables::COMMANDS,
        /// The `CommandCost` leaves.
        pub costs: &'static CommandCostServices = &crate::test_tables::COMMAND_COSTS,
        /// The shared service table.
        pub shared: &'static Shared = &crate::test_tables::SHARED,
    }
}

/// `CmdRenameDepot`'s arguments.
#[derive(Clone, Copy)]
struct CmdRenameDepot {
    /// Id of depot.
    depot_id: DepotID,
    /// The new name or an empty string when resetting to the default.
    text: ByteSpan,
}

/// `IsUniqueDepotName`: check whether the given name is globally unique amongst depots.
fn is_unique_depot_name(name: ByteSpan) -> bool {
    for d in iterate_depots() {
        let d_name = d.name();
        if d_name.size != 0 && d_name.same_bytes(name) {
            return false;
        }
    }

    true
}

/// `CmdRenameDepot`: rename a depot.
fn cmd_rename_depot(s: &Services, out: Cost<'_>, flags: DoCommandFlags, args: CmdRenameDepot) {
    let Some(d) = DepotRef::get_if_valid(args.depot_id) else {
        return crate::command_func::cmd_error(out);
    };

    out.tile_ownership(s.command, d.xy());
    if out.failed() {
        return;
    }

    let reset = args.text.size == 0;

    if !reset {
        if (s.shared.utf8_length)(args.text.data, args.text.size) >= MAX_LENGTH_DEPOT_NAME_CHARS {
            return crate::command_func::cmd_error(out);
        }
        if !is_unique_depot_name(args.text) {
            return out.error(STR_ERROR_NAME_MUST_BE_UNIQUE);
        }
    }

    if flags.test(DoCommandFlag::Execute) {
        let world = World::new(s.shared);
        if reset {
            d.set_name(ByteSpan::EMPTY);
            crate::town::make_default_name(&world, d);
        } else {
            d.set_name(args.text);
        }

        /* Update the orders and depot */
        set_window_classes_dirty(WindowClass::WC_VEHICLE_ORDERS);
        set_window_dirty(WindowClass::WC_VEHICLE_DEPOT, WindowNumber::from(d.xy()));

        /* Update the depot list */
        let vt = world.get_depot_vehicle_type(d.xy());
        set_window_dirty(
            get_window_class_for_vehicle_type(vt),
            VehicleListIdentifier {
                r#type: VehicleListType::VL_DEPOT_LIST,
                vtype: vt,
                company: world.owner(d.xy()),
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
    use crate::depot_base::DepotRef;
    use crate::depot_base::fixture::TestDepots;
    use crate::depot_type::DepotID;
    use crate::map_func::{BaseTileLayout, ExtendedTileLayout, TileTypeAllocation};
    use crate::services::{ByteSpan, CommandCost, Cost};
    use crate::tile_type::{TileIndex, TileType};
    use crate::window_func::testing::{Effect, observe, take};
    use crate::window_type::{WindowClass, WindowNumber};
    use std::cell::{Cell, RefCell};

    /// The depot's tile, its owner and its ID.
    const XY: u32 = 1;
    const OWNER: u8 = 7;
    const ID: DepotID = DepotID::from_base(5);

    thread_local! {
        /// The depot's name and number at each window call, and the cost calls, in order.
        static CALLS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
        static COMPANY: Cell<*const crate::company::Services> = const { Cell::new(std::ptr::null()) };
    }
    fn call(text: String) {
        CALLS.with(|c| c.borrow_mut().push(text));
    }
    /// The stored name and number of the depot.
    #[expect(unsafe_code, reason = "reads the live depot's name")]
    fn state() -> String {
        let d = DepotRef::get(ID);
        // SAFETY: The live depot's name.
        let name = unsafe { d.name().bytes() };
        format!("{} {}", String::from_utf8_lossy(name), d.town_cn())
    }
    extern "C" fn no_towns() -> usize {
        0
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
        call("zero".into());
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
                town_count: no_towns,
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
            ..Services::TEST_TABLE
        }))
    }
    const COSTS: crate::services::CommandCostServices = crate::services::CommandCostServices {
        success: crate::test_tables::const_true1,
        zero,
        ..crate::test_tables::COMMAND_COSTS
    };

    /// `CmdRenameDepot` with `DoCommandFlag::Execute` assigns the name, or clears it and makes
    /// the default name, which takes the town's lowest free number, then dirties the orders
    /// windows, the depot's window and its depot list, in the original's order; without it, it makes no write and no window call. The
    /// depot list's window number is the original's `VehicleListIdentifier(VL_DEPOT_LIST,
    /// VEH_ROAD, OWNER, ID).ToWindowNumber()`: `OWNER << 28 | VEH_ROAD << 26 | VL_DEPOT_LIST <<
    /// 23 | ID`.
    #[test]
    fn rename_depot_dirties_the_orders_depot_and_depot_list_windows_in_order() {
        let _lock = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let s = services();
        let depots = TestDepots::new();
        let d = depots.add_at(ID.base(), |d| d.xy = TileIndex::from_base(XY));
        observe(Some(|_| call(state())));
        let text = b"Depot";
        let named = ByteSpan::of(text);
        let reset = ByteSpan::EMPTY;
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
        for (text, written) in [(named, "Depot 9"), (reset, " 0")] {
            take();
            CALLS.with(|c| c.borrow_mut().clear());
            d.set_name(ByteSpan::EMPTY);
            d.set_town_cn(9);
            let args = CmdRenameDepot { depot_id: ID, text };
            cmd_rename_depot(s, Cost(out, &COSTS), DoCommandFlags::from_base(0), args);
            assert_eq!(take(), []);
            assert_eq!(CALLS.with(RefCell::take), ["zero", "zero"]);
            assert_eq!(state(), " 9");
            let execute = DoCommandFlags::from_element(DoCommandFlag::Execute);
            cmd_rename_depot(s, Cost(out, &COSTS), execute, args);
            assert_eq!(take(), expected);
            assert_eq!(
                CALLS.with(RefCell::take),
                ["zero", written, written, written, "zero"]
            );
        }
        observe(None);
    }
}
