/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Command handling for depots (`depot_cmd.cpp`).
use crate::command::PostedCommand;
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::depot_base::{DepotRef, iterate_depots};
use crate::depot_type::{DepotID, MAX_LENGTH_DEPOT_NAME_CHARS};
use crate::endian_buffer::command_args;
use crate::map_func::World;
use crate::services::{ByteSpan, CommandCostServices, CommandServices, Cost, Services as Shared};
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
#[derive(Clone, Copy, Debug)]
pub struct CmdRenameDepot<T = ByteSpan> {
    /// Id of depot.
    pub depot_id: DepotID,
    /// The new name or an empty string when resetting to the default.
    pub text: T,
}

command_args!(CMD_RENAME_DEPOT: for<'a> CmdRenameDepot<&'a [u8]> { depot_id, text });

impl PostedCommand for CmdRenameDepot<&[u8]> {
    fn proc(&self, out: Cost<'_>, flags: DoCommandFlags) -> Self::Results {
        cmd_rename_depot(
            (crate::command_post::services().depots)(),
            out,
            flags,
            CmdRenameDepot {
                depot_id: self.depot_id,
                text: ByteSpan::of(self.text),
            },
        );
    }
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
        if args.text.utf8_string_length() >= MAX_LENGTH_DEPOT_NAME_CHARS {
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

#[cfg(test)]
mod tests {
    use super::{CmdRenameDepot, Services, cmd_rename_depot};
    use crate::command_type::{DoCommandFlag, DoCommandFlags};
    use crate::depot_base::DepotRef;
    use crate::depot_base::fixture::TestDepots;
    use crate::depot_type::DepotID;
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
        crate::company_func::set_current_company(crate::company_type::CompanyID::from_base(OWNER));
        crate::map_func::fixture::install(1, 4, 4, true, |base, _| {
            let tile = &mut base[XY as usize];
            tile.r#type = TileType::MP_ROAD.to_underlying() << 4;
            (tile.m1, tile.m5) = (OWNER, 0x80);
        });
        let shared: &'static crate::services::Services =
            Box::leak(Box::new(crate::services::Services {
                map: crate::map_func::fixture::statics(),
                local_company,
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

    /// Helper: place the four depots (two road, one rail, one foreign road) on the test map.
    fn place_rename_depot_tiles(shared: &crate::services::Services) {
        use crate::company_type::Owner;
        use crate::direction_type::DiagDirection;
        use crate::rail_type::RailType;
        use crate::road_type::RoadType;

        let world = crate::map_func::World::new(shared);
        for (tile, owner, id) in [(XY, OWNER, 1_u16), (2, OWNER, 2), (4, OWNER + 1, 4)] {
            world.make_road_depot(
                TileIndex::from_base(tile),
                Owner::from_base(owner),
                DepotID::from_base(id),
                DiagDirection::DIAGDIR_NE,
                RoadType::ROADTYPE_ROAD,
            );
        }
        world.make_rail_depot(
            TileIndex::from_base(3),
            Owner::from_base(OWNER),
            DepotID::from_base(3),
            DiagDirection::DIAGDIR_NE,
            RailType::RAILTYPE_RAIL,
        );
    }

    /// `CmdRenameDepot` rejects invalid IDs, foreign-owned tiles, 32-char UTF-8 names and
    /// duplicate custom names; accepts 31-char UTF-8 names; and on empty-name reset frees the
    /// custom name for reuse while taking the lowest free `town_cn` among same-type depots of
    /// the same town.
    #[test]
    #[expect(unsafe_code, reason = "reads the test depots' live names")]
    fn rename_depot_validates_owner_length_uniqueness_and_reset_numbering() {
        use crate::map_func::fixture::TestMap;
        use crate::table::strings::STR_ERROR_NAME_MUST_BE_UNIQUE;
        use crate::test_kit::{FAKE_COMMAND_COSTS, FakeCost, leak};
        use crate::town::record::fixture::TestTowns;

        crate::type_registry::reset_types();
        crate::company_func::set_current_company(crate::company_type::CompanyID::from_base(OWNER));
        let map = TestMap::new(4, 4).with_shared(|sh| sh.local_company = local_company);
        let shared = leak(*map.shared());
        COMPANY.with(|c| {
            c.set(leak(crate::company::Services {
                shared,
                ..crate::test_tables::COMPANY
            }));
        });
        let s = leak(Services {
            shared,
            command: leak(crate::services::CommandServices {
                company,
                ..crate::test_tables::COMMANDS
            }),
            ..Services::TEST_TABLE
        });
        place_rename_depot_tiles(s.shared);
        let towns = TestTowns::new();
        let town = towns.add_at(0, |t| t.xy = TileIndex::from_base(1));
        crate::town::spatial::rebuild_town_kdtree(shared);
        let depots = TestDepots::new();
        let d1 = depots.add_at(1, |d| {
            d.xy = TileIndex::from_base(XY);
            d.town = town;
            d.town_cn = 5;
        });
        let d2 = depots.add_at(2, |d| {
            d.xy = TileIndex::from_base(2);
            d.town = town;
            d.town_cn = 0;
        });
        let _rail = depots.add_at(3, |d| {
            d.xy = TileIndex::from_base(3);
            d.town = town;
            d.town_cn = 1;
        });
        let foreign = depots.add_at(4, |d| {
            d.xy = TileIndex::from_base(4);
            d.town = town;
            d.town_cn = 9;
        });
        let run = |id: DepotID, text: &str| {
            let out = FakeCost::new();
            cmd_rename_depot(
                s,
                Cost(out.as_ptr(), &FAKE_COMMAND_COSTS),
                DoCommandFlags::from_element(DoCommandFlag::Execute),
                CmdRenameDepot {
                    depot_id: id,
                    text: ByteSpan::of(text.as_bytes()),
                },
            );
            out.state()
        };

        assert!(!run(DepotID::from_base(99), "Missing").succeeded());
        assert!(!run(foreign.index(), "Foreign").succeeded());
        assert_eq!(foreign.name().size, 0);

        let ok31 = "é".repeat(31);
        let bad32 = "é".repeat(32);
        assert!(!run(d1.index(), &bad32).succeeded());
        assert!(run(d1.index(), &ok31).succeeded());
        // SAFETY: The live depot's name.
        assert_eq!(unsafe { d1.name().bytes() }, ok31.as_bytes());
        assert!(!run(d1.index(), &bad32).succeeded());

        // Duplicate name rejected for both another depot and the same depot.
        let dup_other = run(d2.index(), &ok31);
        assert!(!dup_other.succeeded());
        assert_eq!(dup_other.error, STR_ERROR_NAME_MUST_BE_UNIQUE);
        let dup_self = run(d1.index(), &ok31);
        assert!(!dup_self.succeeded());
        assert_eq!(dup_self.error, STR_ERROR_NAME_MUST_BE_UNIQUE);

        // Reset frees custom name and takes lowest free road town_cn (1; rail depot's 1 ignored).
        assert!(run(d1.index(), "").succeeded());
        assert_eq!((d1.name().size, d1.town_cn()), (0, 1));
        assert!(run(d2.index(), &ok31).succeeded());
        // `MakeDefaultName` still respects d2's town_cn=0 while d2 belongs to the town;
        // once d2 no longer belongs to this town, resetting d1 reclaims town_cn = 0.
        assert!(run(d1.index(), "").succeeded());
        assert_eq!((d1.name().size, d1.town_cn()), (0, 1));
        d2.set_town(std::ptr::null_mut());
        assert!(run(d1.index(), "").succeeded());
        assert_eq!((d1.name().size, d1.town_cn()), (0, 0));
    }
}
