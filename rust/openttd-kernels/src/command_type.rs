/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `command_type.h` command identifiers, flags, types, pause levels and `CommandCost`.
//! `services.cpp` asserts every enum value; `abi-layout-command_cost.inc` pins `CommandCost`
//! and `EncodedMessage`.
use crate::company_type::{CompanyID, Owner};
use crate::economy_type::ExpensesType;
use crate::industrytype::NativeVec;
use crate::services::CommandServices;
use crate::services_assert::native_assert;
use crate::strings_type::{EncodedBytes, EncodedString, INLINE_CAPACITY, StringID};
use crate::tile_type::TileIndex;

crate::abi::shared_records! {
    fn abi_record;
    /// Rust-owned `EncodedString` storage preserving libstdc++'s 15-byte SSO.
    ///
    /// Delegates heap ownership to private-field `NativeVec<u8>`: when `heap` is empty
    /// (`capacity == 0`), `inline_bytes[..inline_len]` holds up to 15 bytes with zero
    /// allocation; longer messages live in `heap` via `from_vec`/`into_vec`.
    #[derive(Debug)]
    "OpenTTDEncodedMessage" ["command_cost"] => pub struct EncodedMessage {
        /// Heap buffer for messages > 15 bytes (private-field `NativeVec<u8>` prevents safe-Rust forging).
        pub heap: NativeVec<u8> => "RustVector<uint8_t>",
        /// Inline buffer for up to 15 bytes (`strings_type::INLINE_CAPACITY`).
        pub inline_bytes: [u8; 15],
        /// Inline byte length (`0..=15` when inline; `0` when stored in `heap`).
        pub inline_len: u8,
    }
    /// Common return value for all commands (`CommandCost`). Wraps the cost and
    /// a possible error message/state together.
    #[derive(Debug)]
    "OpenTTDCommandCost" ["command_cost"] => pub struct CommandCost {
        /// The cost of this action.
        pub cost: i64,
        /// Encoded error message, used if the error message includes parameters.
        pub encoded_message: EncodedMessage,
        /// Warning message for when success is unset.
        pub message: StringID,
        /// Additional warning message for when success is unset.
        pub extra_message: StringID,
        /// The type of expense as shown on the finances view.
        pub expense_type: ExpensesType,
        /// Originator owner of error.
        pub owner: Owner,
        /// Whether the command went fine up to this moment.
        pub success: bool,
    }
}

impl Default for EncodedMessage {
    fn default() -> Self {
        Self::new()
    }
}

impl EncodedMessage {
    /// An empty encoded message with no heap allocation.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            heap: NativeVec::new(),
            inline_bytes: [0; INLINE_CAPACITY],
            inline_len: 0,
        }
    }

    /// Take ownership of an [`EncodedString`], preserving inline storage (`<= 15` bytes)
    /// and transferring longer heap allocations without copying.
    #[must_use]
    pub(crate) fn from_encoded_string(msg: EncodedString) -> Self {
        match msg.into_bytes() {
            EncodedBytes::Inline { length, bytes } => {
                let len = length.min(INLINE_CAPACITY);
                Self {
                    heap: NativeVec::new(),
                    inline_bytes: bytes,
                    inline_len: u8::try_from(len).expect("INLINE_CAPACITY fits in u8"),
                }
            }
            EncodedBytes::Heap(vec) => {
                if vec.len() <= INLINE_CAPACITY {
                    let mut inline_bytes = [0; INLINE_CAPACITY];
                    inline_bytes[..vec.len()].copy_from_slice(&vec);
                    Self {
                        heap: NativeVec::new(),
                        inline_bytes,
                        inline_len: u8::try_from(vec.len()).expect("INLINE_CAPACITY fits in u8"),
                    }
                } else {
                    Self {
                        heap: NativeVec::from_vec(vec),
                        inline_bytes: [0; INLINE_CAPACITY],
                        inline_len: 0,
                    }
                }
            }
        }
    }

    /// Move the stored bytes back into an [`EncodedString`] with zero copies.
    #[must_use]
    pub(crate) fn into_encoded_string(self) -> EncodedString {
        if self.heap.is_empty() {
            let length = usize::from(self.inline_len).min(INLINE_CAPACITY);
            EncodedString::from_encoded(EncodedBytes::Inline {
                length,
                bytes: self.inline_bytes,
            })
        } else {
            EncodedString::from_encoded(EncodedBytes::Heap(self.heap.into_vec()))
        }
    }

    /// The stored encoded bytes.
    #[must_use]
    pub fn as_slice(&self) -> &[u8] {
        if self.heap.is_empty() {
            &self.inline_bytes[..usize::from(self.inline_len).min(INLINE_CAPACITY)]
        } else {
            self.heap.as_slice()
        }
    }
}

impl Default for CommandCost {
    fn default() -> Self {
        Self::new()
    }
}

impl CommandCost {
    /// `CommandCost()`: creates a command cost return with no cost and no error.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            cost: 0,
            encoded_message: EncodedMessage::new(),
            message: StringID::INVALID_STRING_ID,
            extra_message: StringID::INVALID_STRING_ID,
            expense_type: ExpensesType::INVALID_EXPENSES,
            owner: Owner::Invalid,
            success: true,
        }
    }

    /// Reset to `CommandCost()`: a successful result of no cost.
    pub(crate) fn zero(&mut self) {
        *self = Self::new();
    }

    /// `CommandCost(msg)`: a failed command return value with one error message string.
    pub(crate) fn error(&mut self, msg: StringID) {
        *self = Self {
            message: msg,
            success: false,
            ..Self::new()
        };
    }

    /// `CommandCost(msg, extra_msg)`: a failed command return value with two error message strings.
    pub(crate) fn error_extra(&mut self, msg: StringID, extra_msg: StringID) {
        *self = Self {
            message: msg,
            extra_message: extra_msg,
            success: false,
            ..Self::new()
        };
    }

    /// `CommandCost(ex_t, cst)`: a command return value with the given start cost and expense type.
    pub(crate) fn expense_money(&mut self, expense: ExpensesType, money: i64) {
        *self = Self {
            cost: money,
            expense_type: expense,
            ..Self::new()
        };
    }

    /// `CommandCost(EXPENSES_CONSTRUCTION, money)`.
    pub(crate) fn set(&mut self, money: i64) {
        self.expense_money(ExpensesType::EXPENSES_CONSTRUCTION, money);
    }

    /// `success ? CommandCost() : CMD_ERROR`.
    pub(crate) fn succeed_if(&mut self, success: bool) {
        if success {
            self.zero();
        } else {
            crate::command_func::cmd_error(self);
        }
    }

    /// `AddCost(const Money &cost)`: adds the given cost to the cost of the command.
    pub(crate) fn add_cost(&mut self, cost: i64) {
        crate::overflowsafe_type::add_i64(&mut self.cost, cost);
    }

    /// `AddCost(CommandCost &&ret)`: adds the cost of `other` to this cost and takes
    /// its error message and encoded message when this cost had succeeded and `other` failed.
    pub(crate) fn add_cost_from(&mut self, other: &mut Self) {
        self.add_cost(other.cost);
        if self.success && !other.success {
            self.message = other.message;
            self.encoded_message = std::mem::take(&mut other.encoded_message);
            self.success = false;
        }
    }

    /// `CommandCost &operator=(CommandCost &&other)`: move every field of `other` into this result.
    pub(crate) fn take(&mut self, other: &mut Self) {
        self.cost = other.cost;
        self.encoded_message = std::mem::take(&mut other.encoded_message);
        self.message = other.message;
        self.extra_message = other.extra_message;
        self.expense_type = other.expense_type;
        self.owner = other.owner;
        self.success = other.success;
    }

    /// `MakeError(message)`: makes this `CommandCost` behave like an error command.
    pub(crate) fn make_error(&mut self, message: StringID) {
        native_assert!(message != StringID::INVALID_STRING_ID);
        self.success = false;
        self.message = message;
        self.extra_message = StringID::INVALID_STRING_ID;
    }

    /// `SetErrorOwner(owner)`: set the 'owner' (the originator) of this error message.
    ///
    /// This is used to show a company owner's face if you attempt an action on something
    /// owned by another company.
    pub(crate) fn set_error_owner(&mut self, owner: Owner) {
        self.owner = owner;
    }

    /// `SetEncodedMessage(EncodedString &&message)`: set the encoded message string.
    ///
    /// If set, this is used by the error message window instead of the error `StringID`,
    /// to allow more information to be displayed to the local player. Do not set an
    /// encoded message if the error is not for the local player, as it will never be seen.
    pub(crate) fn set_encoded_message(&mut self, message: EncodedString) {
        self.encoded_message = EncodedMessage::from_encoded_string(message);
    }

    /// The stored encoded error message bytes.
    #[must_use]
    pub fn encoded_message(&self) -> &[u8] {
        self.encoded_message.as_slice()
    }

    /// `std::move(GetEncodedMessage())`: take the encoded error message, leaving none behind.
    pub(crate) fn take_encoded_message(&mut self) -> EncodedString {
        std::mem::take(&mut self.encoded_message).into_encoded_string()
    }

    /// `Succeeded()`: did this command succeed?
    #[must_use]
    pub const fn succeeded(&self) -> bool {
        self.success
    }

    /// `Failed()`: did this command fail?
    #[must_use]
    pub const fn failed(&self) -> bool {
        !self.success
    }

    /// `GetCost()`: the costs as made up to this moment.
    #[must_use]
    pub const fn get_cost(&self) -> i64 {
        self.cost
    }

    /// `GetExpensesType()`: the expense type of the cost.
    #[must_use]
    pub const fn get_expenses_type(&self) -> ExpensesType {
        self.expense_type
    }

    /// `GetErrorOwner()`: the originator owner for this error.
    #[must_use]
    pub const fn get_error_owner(&self) -> CompanyID {
        self.owner
    }

    /// `GetErrorMessage()`: the error message of a command, or `INVALID_STRING_ID` if succeeded.
    #[must_use]
    pub const fn get_error_message(&self) -> StringID {
        if self.success {
            return StringID::INVALID_STRING_ID;
        }
        self.message
    }

    /// `GetExtraErrorMessage()`: the extra error message of a command, or `INVALID_STRING_ID` if succeeded.
    #[must_use]
    pub const fn get_extra_error_message(&self) -> StringID {
        if self.success {
            return StringID::INVALID_STRING_ID;
        }
        self.extra_message
    }

    /// `CheckTileOwnership(tile)`.
    #[expect(
        unsafe_code,
        reason = "dereferences the company table the command table returns"
    )]
    pub(crate) fn tile_ownership(&mut self, command: &CommandServices, tile: TileIndex) {
        // SAFETY: `command.company` returns the process-lifetime company table.
        let company = unsafe { &*(command.company)() };
        crate::company::check_tile_ownership(company, self, tile);
    }
}

/// Native `DoCommandFlag`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DoCommandFlag(u8);

impl DoCommandFlag {
    /// execute the given command
    pub const Execute: Self = Self(0);
    /// don't allow building on structures
    pub const Auto: Self = Self(1);
    /// query cost only,  don't build.
    pub const QueryCost: Self = Self(2);
    /// don't allow building on water
    pub const NoWater: Self = Self(3);
    /// town rating does not disallow you from building
    pub const NoTestTownRating: Self = Self(4);
    /// company bankrupts, skip money check, skip vehicle on tile check in some cases
    pub const Bankrupt: Self = Self(5);
    /// autoreplace/autorenew is in progress, this shall disable vehicle limits when building, and ignore certain restrictions when undoing things (like vehicle attach callback)
    pub const AutoReplace: Self = Self(6);
    /// when autoreplace/autorenew is in progress, this shall prevent truncating the amount of cargo in the vehicle to prevent testing the command to remove cargo
    pub const NoCargoCapacityCheck: Self = Self(7);
    /// allow this command also on `MP_VOID` tiles
    pub const AllTiles: Self = Self(8);
    /// do not change town rating
    pub const NoModifyTownRating: Self = Self(9);
    /// do not only remove the object on the tile, but also clear any water left on it
    pub const ForceClearTile: Self = Self(10);
}

/// Native `CommandFlag`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CommandFlag(u8);

impl CommandFlag {
    /// the command can only be initiated by the server
    pub const Server: Self = Self(0);
    /// the command may be initiated by a spectator
    pub const Spectator: Self = Self(1);
    /// the command cannot be executed in a multiplayer game; single-player only
    pub const Offline: Self = Self(2);
    /// set the `DoCommandFlag::Auto` flag on this command
    pub const Auto: Self = Self(3);
    /// allow this command also on `MP_VOID` tiles
    pub const AllTiles: Self = Self(4);
    /// the command's output may differ between test and execute due to town rating changes etc.
    pub const NoTest: Self = Self(5);
    /// set the `DoCommandFlag::NoWater` flag on this command
    pub const NoWater: Self = Self(6);
    /// set p2 with the `ClientID` of the sending client.
    pub const ClientID: Self = Self(7);
    /// the command may be executed by `COMPANY_DEITY`
    pub const Deity: Self = Self(8);
    /// the command's string may contain control strings
    pub const StrCtrl: Self = Self(9);
    /// the command is never estimated.
    pub const NoEst: Self = Self(10);
    /// the command has implicit location argument.
    pub const Location: Self = Self(11);
}

/// Native `CommandType`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CommandType(u8);
crate::enum_type::impl_underlying!(CommandType, u8);

impl CommandType {
    /// Construction and destruction of objects on the map.
    pub const LandscapeConstruction: Self = Self(0);
    /// Construction, modification (incl. refit) and destruction of vehicles.
    pub const VehicleConstruction: Self = Self(1);
    /// Management of money, i.e. loans.
    pub const MoneyManagement: Self = Self(2);
    /// Stopping, starting, sending to depot, turning around, replace orders etc.
    pub const VehicleManagement: Self = Self(3);
    /// Modifications to route management (orders, groups, etc).
    pub const RouteManagement: Self = Self(4);
    /// Renaming stuff, changing company colours, placing signs, etc.
    pub const OtherManagement: Self = Self(5);
    /// Changing settings related to a company.
    pub const CompanySetting: Self = Self(6);
    /// Pausing/removing companies/server settings.
    pub const ServerSetting: Self = Self(7);
    /// A cheat of some sorts.
    pub const Cheat: Self = Self(8);
    /// End marker.
    pub const End: Self = Self(9);
}

/// Native `DoCommandFlags`, retaining every underlying `u16` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DoCommandFlags(u16);
crate::strong_typedef_type::impl_base!(DoCommandFlags, u16);

crate::base_bitset_type::impl_enum_bitset!(
    DoCommandFlags, DoCommandFlag, u16;
    EMPTY, from_element, test, set, reset, with, any
);

/// Native `CommandFlags`, retaining every underlying `u16` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CommandFlags(u16);
crate::strong_typedef_type::impl_base!(CommandFlags, u16; #[cfg(test)] base);

crate::base_bitset_type::impl_enum_bitset!(
    CommandFlags, CommandFlag, u16;
    EMPTY, from_element, test, set, with, any
);

/// Native `Commands`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Commands(u8);
crate::enum_type::impl_underlying!(Commands, u8);

impl Commands {
    /// build a rail track
    pub const CMD_BUILD_RAILROAD_TRACK: Self = Self(0);
    /// remove a rail track
    pub const CMD_REMOVE_RAILROAD_TRACK: Self = Self(1);
    /// build a single rail track
    pub const CMD_BUILD_SINGLE_RAIL: Self = Self(2);
    /// remove a single rail track
    pub const CMD_REMOVE_SINGLE_RAIL: Self = Self(3);
    /// demolish a tile
    pub const CMD_LANDSCAPE_CLEAR: Self = Self(4);
    /// build a bridge
    pub const CMD_BUILD_BRIDGE: Self = Self(5);
    /// build a rail station
    pub const CMD_BUILD_RAIL_STATION: Self = Self(6);
    /// build a train depot
    pub const CMD_BUILD_TRAIN_DEPOT: Self = Self(7);
    /// build a signal
    pub const CMD_BUILD_SINGLE_SIGNAL: Self = Self(8);
    /// remove a signal
    pub const CMD_REMOVE_SINGLE_SIGNAL: Self = Self(9);
    /// terraform a tile
    pub const CMD_TERRAFORM_LAND: Self = Self(10);
    /// build an object
    pub const CMD_BUILD_OBJECT: Self = Self(11);
    /// build an area of objects
    pub const CMD_BUILD_OBJECT_AREA: Self = Self(12);
    /// build a tunnel
    pub const CMD_BUILD_TUNNEL: Self = Self(13);
    /// remove a (rectangle of) tiles from a rail station
    pub const CMD_REMOVE_FROM_RAIL_STATION: Self = Self(14);
    /// convert a rail type
    pub const CMD_CONVERT_RAIL: Self = Self(15);
    /// build a waypoint
    pub const CMD_BUILD_RAIL_WAYPOINT: Self = Self(16);
    /// rename a waypoint
    pub const CMD_RENAME_WAYPOINT: Self = Self(17);
    /// move a waypoint name
    pub const CMD_MOVE_WAYPOINT_NAME: Self = Self(18);
    /// remove a (rectangle of) tiles from a rail waypoint
    pub const CMD_REMOVE_FROM_RAIL_WAYPOINT: Self = Self(19);
    /// build a road waypoint
    pub const CMD_BUILD_ROAD_WAYPOINT: Self = Self(20);
    /// remove a (rectangle of) tiles from a road waypoint
    pub const CMD_REMOVE_FROM_ROAD_WAYPOINT: Self = Self(21);
    /// build a road stop
    pub const CMD_BUILD_ROAD_STOP: Self = Self(22);
    /// remove a road stop
    pub const CMD_REMOVE_ROAD_STOP: Self = Self(23);
    /// build a complete road (not a "half" one)
    pub const CMD_BUILD_LONG_ROAD: Self = Self(24);
    /// remove a complete road (not a "half" one)
    pub const CMD_REMOVE_LONG_ROAD: Self = Self(25);
    /// build a "half" road
    pub const CMD_BUILD_ROAD: Self = Self(26);
    /// build a road depot
    pub const CMD_BUILD_ROAD_DEPOT: Self = Self(27);
    /// convert a road type
    pub const CMD_CONVERT_ROAD: Self = Self(28);
    /// build an airport
    pub const CMD_BUILD_AIRPORT: Self = Self(29);
    /// build a dock
    pub const CMD_BUILD_DOCK: Self = Self(30);
    /// build a ship depot
    pub const CMD_BUILD_SHIP_DEPOT: Self = Self(31);
    /// build a buoy
    pub const CMD_BUILD_BUOY: Self = Self(32);
    /// plant a tree
    pub const CMD_PLANT_TREE: Self = Self(33);
    /// build a vehicle
    pub const CMD_BUILD_VEHICLE: Self = Self(34);
    /// sell a vehicle
    pub const CMD_SELL_VEHICLE: Self = Self(35);
    /// refit the cargo space of a vehicle
    pub const CMD_REFIT_VEHICLE: Self = Self(36);
    /// send a vehicle to a depot
    pub const CMD_SEND_VEHICLE_TO_DEPOT: Self = Self(37);
    /// hide or unhide a vehicle in the build vehicle and autoreplace GUIs
    pub const CMD_SET_VEHICLE_VISIBILITY: Self = Self(38);
    /// move a rail vehicle (in the depot)
    pub const CMD_MOVE_RAIL_VEHICLE: Self = Self(39);
    /// proceed a train to pass a red signal
    pub const CMD_FORCE_TRAIN_PROCEED: Self = Self(40);
    /// turn a train around
    pub const CMD_REVERSE_TRAIN_DIRECTION: Self = Self(41);
    /// clear the order backup of a given user/tile
    pub const CMD_CLEAR_ORDER_BACKUP: Self = Self(42);
    /// modify an order (like set full-load)
    pub const CMD_MODIFY_ORDER: Self = Self(43);
    /// skip an order to the next of specific one
    pub const CMD_SKIP_TO_ORDER: Self = Self(44);
    /// delete an order
    pub const CMD_DELETE_ORDER: Self = Self(45);
    /// insert a new order
    pub const CMD_INSERT_ORDER: Self = Self(46);
    /// change the server interval of a vehicle
    pub const CMD_CHANGE_SERVICE_INT: Self = Self(47);
    /// build a new industry
    pub const CMD_BUILD_INDUSTRY: Self = Self(48);
    /// change industry control flags
    pub const CMD_INDUSTRY_SET_FLAGS: Self = Self(49);
    /// change industry exclusive consumer/supplier
    pub const CMD_INDUSTRY_SET_EXCLUSIVITY: Self = Self(50);
    /// change additional text for the industry
    pub const CMD_INDUSTRY_SET_TEXT: Self = Self(51);
    /// change industry production
    pub const CMD_INDUSTRY_SET_PRODUCTION: Self = Self(52);
    /// set the manager's face of the company
    pub const CMD_SET_COMPANY_MANAGER_FACE: Self = Self(53);
    /// set the colour of the company
    pub const CMD_SET_COMPANY_COLOUR: Self = Self(54);
    /// increase the loan from the bank
    pub const CMD_INCREASE_LOAN: Self = Self(55);
    /// decrease the loan from the bank
    pub const CMD_DECREASE_LOAN: Self = Self(56);
    /// sets the max loan for the company
    pub const CMD_SET_COMPANY_MAX_LOAN: Self = Self(57);
    /// confirm the preview of an engine
    pub const CMD_WANT_ENGINE_PREVIEW: Self = Self(58);
    /// control availability of the engine for companies
    pub const CMD_ENGINE_CTRL: Self = Self(59);
    /// rename a whole vehicle
    pub const CMD_RENAME_VEHICLE: Self = Self(60);
    /// rename a engine (in the engine list)
    pub const CMD_RENAME_ENGINE: Self = Self(61);
    /// change the company name
    pub const CMD_RENAME_COMPANY: Self = Self(62);
    /// change the president name
    pub const CMD_RENAME_PRESIDENT: Self = Self(63);
    /// rename a station
    pub const CMD_RENAME_STATION: Self = Self(64);
    /// move a station name
    pub const CMD_MOVE_STATION_NAME: Self = Self(65);
    /// rename a depot
    pub const CMD_RENAME_DEPOT: Self = Self(66);
    /// place a sign
    pub const CMD_PLACE_SIGN: Self = Self(67);
    /// rename a sign
    pub const CMD_RENAME_SIGN: Self = Self(68);
    /// move a sign
    pub const CMD_MOVE_SIGN: Self = Self(69);
    /// turn a road vehicle around
    pub const CMD_TURN_ROADVEH: Self = Self(70);
    /// pause the game
    pub const CMD_PAUSE: Self = Self(71);
    /// buy a company which is bankrupt
    pub const CMD_BUY_COMPANY: Self = Self(72);
    /// found a town
    pub const CMD_FOUND_TOWN: Self = Self(73);
    /// rename a town
    pub const CMD_RENAME_TOWN: Self = Self(74);
    /// do a action from the town detail window (like advertises or bribe)
    pub const CMD_DO_TOWN_ACTION: Self = Self(75);
    /// set the goal of a cargo for a town
    pub const CMD_TOWN_CARGO_GOAL: Self = Self(76);
    /// set the town growth rate
    pub const CMD_TOWN_GROWTH_RATE: Self = Self(77);
    /// set rating of a company in a town
    pub const CMD_TOWN_RATING: Self = Self(78);
    /// set the custom text of a town
    pub const CMD_TOWN_SET_TEXT: Self = Self(79);
    /// expand a town
    pub const CMD_EXPAND_TOWN: Self = Self(80);
    /// delete a town
    pub const CMD_DELETE_TOWN: Self = Self(81);
    /// place a house
    pub const CMD_PLACE_HOUSE: Self = Self(82);
    /// change the refit information of an order (for "goto depot" )
    pub const CMD_ORDER_REFIT: Self = Self(83);
    /// clone (and share) an order
    pub const CMD_CLONE_ORDER: Self = Self(84);
    /// clear an area
    pub const CMD_CLEAR_AREA: Self = Self(85);
    /// do the money cheat
    pub const CMD_MONEY_CHEAT: Self = Self(86);
    /// change bank balance to charge costs or give money from a GS
    pub const CMD_CHANGE_BANK_BALANCE: Self = Self(87);
    /// build a canal
    pub const CMD_BUILD_CANAL: Self = Self(88);
    /// create a new subsidy
    pub const CMD_CREATE_SUBSIDY: Self = Self(89);
    /// used in multiplayer to create a new companies etc.
    pub const CMD_COMPANY_CTRL: Self = Self(90);
    /// Used in multiplayer to add/remove a client's public key to/from the company's allow list.
    pub const CMD_COMPANY_ALLOW_LIST_CTRL: Self = Self(91);
    /// create a custom news message
    pub const CMD_CUSTOM_NEWS_ITEM: Self = Self(92);
    /// create a new goal
    pub const CMD_CREATE_GOAL: Self = Self(93);
    /// remove a goal
    pub const CMD_REMOVE_GOAL: Self = Self(94);
    /// update goal destination of a goal
    pub const CMD_SET_GOAL_DESTINATION: Self = Self(95);
    /// update goal text of a goal
    pub const CMD_SET_GOAL_TEXT: Self = Self(96);
    /// update goal progress text of a goal
    pub const CMD_SET_GOAL_PROGRESS: Self = Self(97);
    /// update goal completed status of a goal
    pub const CMD_SET_GOAL_COMPLETED: Self = Self(98);
    /// ask a goal related question
    pub const CMD_GOAL_QUESTION: Self = Self(99);
    /// answer(s) to `CMD_GOAL_QUESTION`
    pub const CMD_GOAL_QUESTION_ANSWER: Self = Self(100);
    /// create a new story page
    pub const CMD_CREATE_STORY_PAGE: Self = Self(101);
    /// create a new story page element
    pub const CMD_CREATE_STORY_PAGE_ELEMENT: Self = Self(102);
    /// update a story page element
    pub const CMD_UPDATE_STORY_PAGE_ELEMENT: Self = Self(103);
    /// update title of a story page
    pub const CMD_SET_STORY_PAGE_TITLE: Self = Self(104);
    /// update date of a story page
    pub const CMD_SET_STORY_PAGE_DATE: Self = Self(105);
    /// show a story page
    pub const CMD_SHOW_STORY_PAGE: Self = Self(106);
    /// remove a story page
    pub const CMD_REMOVE_STORY_PAGE: Self = Self(107);
    /// remove a story page element
    pub const CMD_REMOVE_STORY_PAGE_ELEMENT: Self = Self(108);
    /// scroll main viewport of players
    pub const CMD_SCROLL_VIEWPORT: Self = Self(109);
    /// selection via story page button
    pub const CMD_STORY_PAGE_BUTTON: Self = Self(110);
    /// level land
    pub const CMD_LEVEL_LAND: Self = Self(111);
    /// build a lock
    pub const CMD_BUILD_LOCK: Self = Self(112);
    /// add signals along a track (by dragging)
    pub const CMD_BUILD_SIGNAL_TRACK: Self = Self(113);
    /// remove signals along a track (by dragging)
    pub const CMD_REMOVE_SIGNAL_TRACK: Self = Self(114);
    /// give money to another company
    pub const CMD_GIVE_MONEY: Self = Self(115);
    /// change a setting
    pub const CMD_CHANGE_SETTING: Self = Self(116);
    /// change a company setting
    pub const CMD_CHANGE_COMPANY_SETTING: Self = Self(117);
    /// set an autoreplace entry
    pub const CMD_SET_AUTOREPLACE: Self = Self(118);
    /// clone a vehicle
    pub const CMD_CLONE_VEHICLE: Self = Self(119);
    /// start or stop a vehicle
    pub const CMD_START_STOP_VEHICLE: Self = Self(120);
    /// start/stop all vehicles (in a depot)
    pub const CMD_MASS_START_STOP: Self = Self(121);
    /// replace/renew a vehicle while it is in a depot
    pub const CMD_AUTOREPLACE_VEHICLE: Self = Self(122);
    /// sell all vehicles which are in a given depot
    pub const CMD_DEPOT_SELL_ALL_VEHICLES: Self = Self(123);
    /// force the autoreplace to take action in a given depot
    pub const CMD_DEPOT_MASS_AUTOREPLACE: Self = Self(124);
    /// create a new group
    pub const CMD_CREATE_GROUP: Self = Self(125);
    /// delete a group
    pub const CMD_DELETE_GROUP: Self = Self(126);
    /// alter a group
    pub const CMD_ALTER_GROUP: Self = Self(127);
    /// add a vehicle to a group
    pub const CMD_ADD_VEHICLE_GROUP: Self = Self(128);
    /// add all other shared vehicles to a group which are missing
    pub const CMD_ADD_SHARED_VEHICLE_GROUP: Self = Self(129);
    /// remove all vehicles from a group
    pub const CMD_REMOVE_ALL_VEHICLES_GROUP: Self = Self(130);
    /// set/clear a flag for a group
    pub const CMD_SET_GROUP_FLAG: Self = Self(131);
    /// set the livery for a group
    pub const CMD_SET_GROUP_LIVERY: Self = Self(132);
    /// move an order
    pub const CMD_MOVE_ORDER: Self = Self(133);
    /// change the timetable for a vehicle
    pub const CMD_CHANGE_TIMETABLE: Self = Self(134);
    /// change the timetable for all orders of a vehicle
    pub const CMD_BULK_CHANGE_TIMETABLE: Self = Self(135);
    /// set the vehicle on time feature (timetable)
    pub const CMD_SET_VEHICLE_ON_TIME: Self = Self(136);
    /// autofill the timetable
    pub const CMD_AUTOFILL_TIMETABLE: Self = Self(137);
    /// set the date that a timetable should start
    pub const CMD_SET_TIMETABLE_START: Self = Self(138);
    /// open/close an airport to incoming aircraft
    pub const CMD_OPEN_CLOSE_AIRPORT: Self = Self(139);
    /// create a new league table
    pub const CMD_CREATE_LEAGUE_TABLE: Self = Self(140);
    /// create a new element in a league table
    pub const CMD_CREATE_LEAGUE_TABLE_ELEMENT: Self = Self(141);
    /// update the data fields of a league table element
    pub const CMD_UPDATE_LEAGUE_TABLE_ELEMENT_DATA: Self = Self(142);
    /// update the score of a league table element
    pub const CMD_UPDATE_LEAGUE_TABLE_ELEMENT_SCORE: Self = Self(143);
    /// remove a league table element
    pub const CMD_REMOVE_LEAGUE_TABLE_ELEMENT: Self = Self(144);
    /// Must ALWAYS be on the end of this list!! (period)
    pub const CMD_END: Self = Self(145);
}

/// Native `CommandPauseLevel`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CommandPauseLevel(u8);
crate::enum_type::impl_underlying!(CommandPauseLevel, u8; #[cfg(test)] to_underlying, from_underlying);

impl CommandPauseLevel {
    /// No user actions may be executed.
    pub const NoActions: Self = Self(0);
    /// No construction actions may be executed.
    pub const NoConstruction: Self = Self(1);
    /// No landscaping actions may be executed.
    pub const NoLandscaping: Self = Self(2);
    /// All actions may be executed.
    pub const AllActions: Self = Self(3);
}

crate::base_bitset_type::impl_bitset_ops!(DoCommandFlags);
crate::base_bitset_type::impl_bitset_ops!(CommandFlags);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::company_func::set_current_company;
    use crate::control_codes::{SCC_ENCODED_INTERNAL, SCC_ENCODED_NUMERIC, SCC_RECORD_SEPARATOR};
    use crate::strings_func::get_encoded_string;
    use crate::strings_type::StringParameterData::Integer;
    use crate::table::strings::{
        STR_ERROR_NOT_ENOUGH_CASH_REQUIRES_CURRENCY, STR_ERROR_OWNED_BY, STR_ERROR_SITE_UNSUITABLE,
    };
    use std::cell::Cell;

    fn encoded_of(bytes: &[u8]) -> EncodedString {
        if bytes.len() <= INLINE_CAPACITY {
            let mut inline = [0_u8; INLINE_CAPACITY];
            inline[..bytes.len()].copy_from_slice(bytes);
            EncodedString::from_encoded(EncodedBytes::Inline {
                length: bytes.len(),
                bytes: inline,
            })
        } else {
            EncodedString::from_encoded(EncodedBytes::Heap(bytes.to_vec()))
        }
    }

    #[test]
    fn command_cost_constructors_and_accessors() {
        let mut c = CommandCost::new();
        assert!(c.succeeded());
        assert!(!c.failed());
        assert_eq!(c.get_cost(), 0);
        assert_eq!(c.get_expenses_type(), ExpensesType::INVALID_EXPENSES);
        assert_eq!(c.get_error_owner(), Owner::Invalid);
        assert_eq!(c.get_error_message(), StringID::INVALID_STRING_ID);
        assert_eq!(c.get_extra_error_message(), StringID::INVALID_STRING_ID);
        assert_eq!(c.encoded_message(), []);

        c.expense_money(ExpensesType::EXPENSES_CONSTRUCTION, 42);
        assert!(c.succeeded());
        assert_eq!(c.get_cost(), 42);
        assert_eq!(c.get_expenses_type(), ExpensesType::EXPENSES_CONSTRUCTION);

        c.error(STR_ERROR_SITE_UNSUITABLE);
        assert!(c.failed());
        assert_eq!(c.get_cost(), 0);
        assert_eq!(c.get_expenses_type(), ExpensesType::INVALID_EXPENSES);
        assert_eq!(c.get_error_message(), STR_ERROR_SITE_UNSUITABLE);
        assert_eq!(c.get_extra_error_message(), StringID::INVALID_STRING_ID);

        c.error_extra(STR_ERROR_SITE_UNSUITABLE, STR_ERROR_OWNED_BY);
        assert!(c.failed());
        assert_eq!(c.get_error_message(), STR_ERROR_SITE_UNSUITABLE);
        assert_eq!(c.get_extra_error_message(), STR_ERROR_OWNED_BY);

        c.zero();
        assert!(c.succeeded());
        assert_eq!(c.get_cost(), 0);
        assert_eq!(c.get_error_message(), StringID::INVALID_STRING_ID);
        assert_eq!(c.get_extra_error_message(), StringID::INVALID_STRING_ID);

        // `GetErrorMessage` and `GetExtraErrorMessage` return INVALID_STRING_ID when succeeded.
        c.message = STR_ERROR_SITE_UNSUITABLE;
        c.extra_message = STR_ERROR_OWNED_BY;
        assert_eq!(c.get_error_message(), StringID::INVALID_STRING_ID);
        assert_eq!(c.get_extra_error_message(), StringID::INVALID_STRING_ID);
    }

    #[test]
    fn add_cost_saturates_at_i64_bounds() {
        let mut c = CommandCost::new();
        c.add_cost(i64::MAX - 5);
        c.add_cost(10);
        assert_eq!(c.get_cost(), i64::MAX);

        c.zero();
        c.add_cost(i64::MIN + 5);
        c.add_cost(-10);
        assert_eq!(c.get_cost(), i64::MIN);
    }

    #[test]
    fn add_cost_from_preserves_first_error_and_leaves_metadata_untouched() {
        let mut dst = CommandCost::new();
        dst.expense_money(ExpensesType::EXPENSES_CONSTRUCTION, 100);
        dst.set_error_owner(Owner::from_base(2));

        let mut src = CommandCost::new();
        src.expense_money(ExpensesType::EXPENSES_OTHER, 50);
        src.make_error(STR_ERROR_SITE_UNSUITABLE);
        src.extra_message = STR_ERROR_OWNED_BY;
        src.set_error_owner(Owner::from_base(4));
        src.set_encoded_message(encoded_of(b"first-error"));

        dst.add_cost_from(&mut src);
        assert!(dst.failed());
        assert_eq!(dst.get_cost(), 150);
        assert_eq!(dst.get_error_message(), STR_ERROR_SITE_UNSUITABLE);
        assert_eq!(dst.encoded_message(), b"first-error");
        assert_eq!(src.encoded_message(), []);
        // `AddCost(CommandCost &&)` leaves expense_type, owner, and extra_message untouched.
        assert_eq!(dst.get_expenses_type(), ExpensesType::EXPENSES_CONSTRUCTION);
        assert_eq!(dst.get_error_owner(), Owner::from_base(2));
        assert_eq!(dst.get_extra_error_message(), StringID::INVALID_STRING_ID);

        // A second failing cost still adds its money but never overwrites the first error.
        let mut second = CommandCost::new();
        second.expense_money(ExpensesType::EXPENSES_OTHER, 25);
        second.make_error(STR_ERROR_OWNED_BY);
        second.set_encoded_message(encoded_of(b"second-error"));

        dst.add_cost_from(&mut second);
        assert_eq!(dst.get_cost(), 175);
        assert_eq!(dst.get_error_message(), STR_ERROR_SITE_UNSUITABLE);
        assert_eq!(dst.encoded_message(), b"first-error");
        assert_eq!(second.encoded_message(), b"second-error");
    }

    #[test]
    fn take_moves_encoded_message_and_copies_scalars() {
        let mut src = CommandCost::new();
        src.expense_money(ExpensesType::EXPENSES_OTHER, 77);
        src.error_extra(STR_ERROR_SITE_UNSUITABLE, STR_ERROR_OWNED_BY);
        src.add_cost(77);
        src.expense_type = ExpensesType::EXPENSES_OTHER;
        src.set_error_owner(Owner::from_base(3));
        src.set_encoded_message(encoded_of(b"moved-payload"));

        let mut dst = CommandCost::new();
        dst.take(&mut src);
        assert!(dst.failed());
        assert_eq!(dst.get_cost(), 77);
        assert_eq!(dst.get_expenses_type(), ExpensesType::EXPENSES_OTHER);
        assert_eq!(dst.get_error_owner(), Owner::from_base(3));
        assert_eq!(dst.get_error_message(), STR_ERROR_SITE_UNSUITABLE);
        assert_eq!(dst.get_extra_error_message(), STR_ERROR_OWNED_BY);
        assert_eq!(dst.encoded_message(), b"moved-payload");
        assert_eq!(src.encoded_message(), []);
    }

    #[test]
    fn make_error_preserves_fields_and_clears_extra_message() {
        let mut c = CommandCost::new();
        c.expense_money(ExpensesType::EXPENSES_TRAIN_RUN, 99);
        c.set_error_owner(Owner::from_base(5));
        c.set_encoded_message(encoded_of(b"keep-me"));
        c.extra_message = STR_ERROR_OWNED_BY;

        c.make_error(STR_ERROR_SITE_UNSUITABLE);
        assert!(c.failed());
        assert_eq!(c.get_cost(), 99);
        assert_eq!(c.get_expenses_type(), ExpensesType::EXPENSES_TRAIN_RUN);
        assert_eq!(c.get_error_owner(), Owner::from_base(5));
        assert_eq!(c.encoded_message(), b"keep-me");
        assert_eq!(c.get_error_message(), STR_ERROR_SITE_UNSUITABLE);
        assert_eq!(c.get_extra_error_message(), StringID::INVALID_STRING_ID);
    }

    #[test]
    fn command_cost_with_param_encodes_only_for_local_company() {
        #[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
        thread_local! {
            static LOCAL: Cell<u8> = const { Cell::new(0) };
        }
        extern "C" fn local_company() -> u8 {
            LOCAL.get()
        }
        let shared = crate::services::Services {
            local_company,
            ..crate::test_tables::SHARED
        };
        set_current_company(CompanyID::from_base(2));

        LOCAL.set(2);
        let mut local_cost = CommandCost::new();
        crate::command::command_cost_with_param(
            &shared,
            &mut local_cost,
            STR_ERROR_NOT_ENOUGH_CASH_REQUIRES_CURRENCY,
            21,
        );
        let expected =
            get_encoded_string(STR_ERROR_NOT_ENOUGH_CASH_REQUIRES_CURRENCY, &[Integer(21)]);
        assert!(local_cost.failed());
        assert_eq!(
            local_cost.get_error_message(),
            STR_ERROR_NOT_ENOUGH_CASH_REQUIRES_CURRENCY
        );
        assert_eq!(local_cost.encoded_message(), expected.as_bytes());

        LOCAL.set(0);
        let mut remote_cost = CommandCost::new();
        crate::command::command_cost_with_param(
            &shared,
            &mut remote_cost,
            STR_ERROR_NOT_ENOUGH_CASH_REQUIRES_CURRENCY,
            21,
        );
        assert!(remote_cost.failed());
        assert_eq!(
            remote_cost.get_error_message(),
            STR_ERROR_NOT_ENOUGH_CASH_REQUIRES_CURRENCY
        );
        assert_eq!(remote_cost.encoded_message(), []);
    }

    #[test]
    fn encoded_message_sso_inline_zero_alloc_parity() {
        extern "C" fn local_company_2() -> u8 {
            2
        }

        // Real 12-byte local cash error for 21: constructing and moving through
        // `command_cost_with_param` -> `add_cost_from` -> `take` -> `take_encoded_message`
        // performs zero global heap allocations.
        let mut cash_expected = Vec::new();
        let mut buf = [0_u8; 4];
        cash_expected.extend_from_slice(
            char::from_u32(SCC_ENCODED_INTERNAL)
                .unwrap()
                .encode_utf8(&mut buf)
                .as_bytes(),
        );
        cash_expected.extend_from_slice(
            format!("{:x}", STR_ERROR_NOT_ENOUGH_CASH_REQUIRES_CURRENCY.base()).as_bytes(),
        );
        cash_expected.extend_from_slice(
            char::from_u32(SCC_RECORD_SEPARATOR)
                .unwrap()
                .encode_utf8(&mut buf)
                .as_bytes(),
        );
        cash_expected.extend_from_slice(
            char::from_u32(SCC_ENCODED_NUMERIC)
                .unwrap()
                .encode_utf8(&mut buf)
                .as_bytes(),
        );
        cash_expected.extend_from_slice(b"15");
        assert!(cash_expected.len() <= INLINE_CAPACITY);

        let shared = crate::services::Services {
            local_company: local_company_2,
            ..crate::test_tables::SHARED
        };
        set_current_company(CompanyID::from_base(2));

        let (allocs, taken) = crate::test_alloc::allocations_during(|| {
            let mut a = CommandCost::new();
            crate::command::command_cost_with_param(
                &shared,
                &mut a,
                STR_ERROR_NOT_ENOUGH_CASH_REQUIRES_CURRENCY,
                21,
            );
            assert!(a.encoded_message.heap.is_empty());
            assert_eq!(a.encoded_message(), cash_expected.as_slice());

            let mut b = CommandCost::new();
            b.add_cost_from(&mut a);
            assert!(b.encoded_message.heap.is_empty());
            assert_eq!(b.encoded_message(), cash_expected.as_slice());

            let mut c = CommandCost::new();
            c.take(&mut b);
            assert!(c.encoded_message.heap.is_empty());
            assert_eq!(c.encoded_message(), cash_expected.as_slice());

            let taken = c.take_encoded_message();
            assert!(c.encoded_message.heap.is_empty());
            assert_eq!(c.encoded_message(), []);
            taken
        });
        assert_eq!(allocs, 0);
        assert_eq!(taken.as_bytes(), cash_expected.as_slice());

        // <= 15-byte inline samples (empty and 15-byte boundary) perform zero allocations
        // across set -> add_cost_from -> take -> take_encoded_message.
        for sample in [&b""[..], b"123456789012345"] {
            let (allocs, taken) = crate::test_alloc::allocations_during(|| {
                let mut a = CommandCost::new();
                a.error(STR_ERROR_SITE_UNSUITABLE);
                a.set_encoded_message(encoded_of(sample));
                assert!(a.encoded_message.heap.is_empty());
                assert_eq!(a.encoded_message(), sample);

                let mut b = CommandCost::new();
                b.add_cost_from(&mut a);
                assert!(b.encoded_message.heap.is_empty());
                assert_eq!(b.encoded_message(), sample);

                let mut c = CommandCost::new();
                c.take(&mut b);
                assert!(c.encoded_message.heap.is_empty());
                assert_eq!(c.encoded_message(), sample);

                let taken = c.take_encoded_message();
                assert!(c.encoded_message.heap.is_empty());
                assert_eq!(c.encoded_message(), []);
                taken
            });
            assert_eq!(allocs, 0);
            assert_eq!(taken.as_bytes(), sample);
        }
    }

    #[test]
    fn encoded_message_sso_heap_move_and_drop_parity() {
        // >= 16-byte messages keep the exact Vec allocation pointer with zero additional
        // allocations across every move, and free that allocation once on drop.
        for sample in [
            &b"0123456789abcdef"[..],
            &b"0123456789abcdef0123456789abcdef"[..],
        ] {
            let vec = sample.to_vec();
            let original_ptr = vec.as_ptr();
            let msg = EncodedString::from_encoded(EncodedBytes::Heap(vec));

            let (allocs, taken) = crate::test_alloc::allocations_during(|| {
                let mut a = CommandCost::new();
                a.error(STR_ERROR_SITE_UNSUITABLE);
                a.set_encoded_message(msg);
                assert_eq!(a.encoded_message.heap.as_ptr(), original_ptr);

                let mut b = CommandCost::new();
                b.add_cost_from(&mut a);
                assert_eq!(b.encoded_message.heap.as_ptr(), original_ptr);
                assert!(a.encoded_message.heap.is_empty());

                let mut c = CommandCost::new();
                c.take(&mut b);
                assert_eq!(c.encoded_message.heap.as_ptr(), original_ptr);
                assert!(b.encoded_message.heap.is_empty());

                let taken = c.take_encoded_message();
                assert!(c.encoded_message.heap.is_empty());
                taken
            });
            assert_eq!(allocs, 0);
            assert_eq!(taken.as_bytes().as_ptr(), original_ptr);
            assert_eq!(taken.as_bytes(), sample);
            assert_eq!(
                crate::test_alloc::frees_during(original_ptr, || drop(taken)),
                1
            );

            // Dropping a heap-backed CommandCost directly frees the buffer once.
            let drop_vec = sample.to_vec();
            let drop_ptr = drop_vec.as_ptr();
            let mut held = CommandCost::new();
            held.set_encoded_message(EncodedString::from_encoded(EncodedBytes::Heap(drop_vec)));
            assert_eq!(held.encoded_message.heap.as_ptr(), drop_ptr);
            assert_eq!(crate::test_alloc::frees_during(drop_ptr, || drop(held)), 1);
        }
    }
}
