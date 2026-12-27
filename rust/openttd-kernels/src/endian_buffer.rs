/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Endian-aware buffer writer and reader (`misc/endian_buffer.hpp`), for the arguments of the
//! commands Rust posts and reads.
//!
//! A command's argument struct holds the parameters of its procedure (`CommandTraits<cmd>::Args`)
//! in the original's order, and [`command_args!`](crate::endian_buffer::command_args) gives it
//! [`PackCommand`] and [`UnpackCommand`]. What the original's templates do for each argument is
//! stated once for its type, by [`CommandArg`] and [`ReadArg`].

use crate::cargo_type::CargoArray;
use crate::command_type::Commands;
use crate::network_type::ClientID;
use crate::string_type::StringValidationSettings;
use crate::string_validation::make_valid;
use crate::strings_type::EncodedStr;
use crate::tile_type::TileIndex;

/// The destination an [`EndianBufferWriter`] appends to: the original's `Tcont`, written
/// through its back-insert iterator.
pub(crate) trait Destination {
    /// Append `bytes` at the end.
    fn append(&mut self, bytes: &[u8]);
}

impl Destination for Vec<u8> {
    fn append(&mut self, bytes: &[u8]) {
        self.extend_from_slice(bytes);
    }
}

/// `EndianBufferWriter<Tcont>`: endian-aware buffer adapter that always writes values in little
/// endian order.
pub(crate) struct EndianBufferWriter<D: Destination = Vec<u8>> {
    /// The destination buffer.
    buffer: D,
}

impl EndianBufferWriter {
    /// `EndianBufferWriter::FromValue(data)`: the buffer `write` fills.
    pub(crate) fn from_value(write: impl FnOnce(&mut Self)) -> Vec<u8> {
        let mut writer = Self { buffer: Vec::new() };
        write(&mut writer);
        writer.buffer
    }
}

impl<D: Destination> EndianBufferWriter<D> {
    /// `EndianBufferWriter(Tcont &container)`: a writer appending to `buffer`.
    pub(crate) fn new(buffer: D) -> Self {
        Self { buffer }
    }

    /// `operator <<(std::string_view data)` with its `Write`: write overload for string
    /// values. Each byte, then a `'\0'`.
    pub(crate) fn write_string(&mut self, value: &[u8]) {
        self.buffer.append(value);
        self.buffer.append(&[0]);
    }
}

/// `EndianBufferReader`: endian-aware buffer adapter that always reads values in little endian
/// order. A read past the end of the buffer yields the type's empty value.
pub(crate) struct EndianBufferReader<'a> {
    /// Reference to storage buffer.
    buffer: &'a [u8],
    /// Current read position.
    read_pos: usize,
}

impl<'a> EndianBufferReader<'a> {
    pub(crate) fn new(buffer: &'a [u8]) -> Self {
        Self {
            buffer,
            read_pos: 0,
        }
    }

    /// The fundamental `Read` of a value of `N` bytes: a value that would pass the end of the
    /// buffer reads as zero, and the position stays.
    fn read_bytes<const N: usize>(&mut self) -> [u8; N] {
        let mut value = [0; N];
        if self.read_pos + N > self.buffer.len() {
            return value;
        }
        value.copy_from_slice(&self.buffer[self.read_pos..self.read_pos + N]);
        self.read_pos += N;
        value
    }

    /// `operator >>(T &data)` with the fundamental `Read` of a one-byte value, or of an enum
    /// or a `ConvertibleThroughBase` over one, through its base.
    pub(crate) fn read_u8(&mut self) -> u8 {
        u8::from_le_bytes(self.read_bytes())
    }

    /// `operator >>(std::string &data)` with `ReadStr`: read overload for string data. The
    /// bytes up to a `'\0'`, which is consumed, or to the end of the buffer.
    pub(crate) fn read_str(&mut self) -> &'a [u8] {
        let start = self.read_pos;
        let mut end = start;
        while self.read_pos < self.buffer.len() {
            let ch = self.read_u8();
            if ch == 0 {
                break;
            }
            end = self.read_pos;
        }
        &self.buffer[start..end]
    }
}

/// The type of a command's parameter, or of a value its result tuple holds.
pub(crate) trait CommandArg {
    /// The most bytes a value packs to; `None` for a string, whose size has no limit.
    const MAX_SIZE: Option<usize>;

    /// `EndianBufferWriter::operator <<` of the type.
    fn write<D: Destination>(&self, w: &mut EndianBufferWriter<D>);

    /// Where `InternalPost` shows the message of a command whose first argument this is: at
    /// the argument itself if it is a `TileIndex`, and otherwise at tile 0.
    fn tile(&self) -> TileIndex {
        TileIndex::from_base(0)
    }

    /// `SetClientIdHelper`, of `command_func.h` and of `network_command.cpp`: helper to
    /// process a single `ClientID` argument, which `edit` changes. No other type calls it.
    fn edit_client_id(&mut self, _edit: &impl Fn(&mut ClientID)) {}

    /// `ClientIdIsSet`: check if a `ClientID` argument is set to a valid value.
    fn client_id_is_set(&self) -> bool {
        true
    }

    /// `SanitizeSingleStringHelper`, then `operator <<`: validate a single string argument
    /// coming from network. Only a `std::string` differs from [`CommandArg::write`].
    fn write_sanitized<D: Destination>(
        &self,
        w: &mut EndianBufferWriter<D>,
        _settings: StringValidationSettings,
    ) {
        self.write(w);
    }

    /// `ExtractAdditionalMoney` of a command whose first result after the `CommandCost` this
    /// is: the value itself if it is a `Money`, and otherwise nothing.
    fn additional_money(&self) -> i64 {
        0
    }
}

/// The reading half of a [`CommandArg`].
pub(crate) trait ReadArg<'a>: CommandArg {
    /// The original type's name. An integer has one name for all its aliases, which are one
    /// type to the compiler, and `Money`, an `i64` here, has the name of `int64_t`.
    const TYPE: &'static str;

    /// `EndianBufferReader::operator >>` of the type.
    fn read(r: &mut EndianBufferReader<'a>) -> Self;
}

/// [`CommandArg`] of integers: the fundamental `Write` and `Read`.
macro_rules! integer_args {
    ($($int:ty => $name:literal $(, $additional_money:ident)?;)+) => {$(
        impl CommandArg for $int {
            const MAX_SIZE: Option<usize> = Some(size_of::<Self>());
            fn write<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
                w.buffer.append(&self.to_le_bytes());
            }
            $(fn $additional_money(&self) -> i64 {
                *self
            })?
        }
        impl ReadArg<'_> for $int {
            const TYPE: &'static str = $name;
            fn read(r: &mut EndianBufferReader<'_>) -> Self {
                Self::from_le_bytes(r.read_bytes())
            }
        }
    )+};
}
integer_args! {
    i16 => "int16_t";
    i32 => "int32_t";
    i64 => "int64_t", additional_money;
    u8 => "uint8_t";
    u16 => "uint16_t";
    u32 => "uint32_t";
    u64 => "uint64_t";
}

/// [`CommandArg`] of enums and of `ConvertibleThroughBase` types, which pack through their
/// base. A type has its original's name, unless `=>` gives another.
macro_rules! wrapped_args {
    ($to:ident, $from:ident: $($module:ident::$name:ident $(=> $original:literal)?;)+) => {$(
        impl CommandArg for crate::$module::$name {
            const MAX_SIZE: Option<usize> = Some(size_of::<Self>());
            fn write<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
                self.$to().write(w);
            }
        }
        impl ReadArg<'_> for crate::$module::$name {
            const TYPE: &'static str = wrapped_args!(@name $name $($original)?);
            fn read(r: &mut EndianBufferReader<'_>) -> Self {
                Self::$from(ReadArg::read(r))
            }
        }
    )+};
    (@name $name:ident) => { stringify!($name) };
    (@name $name:ident $original:literal) => { $original };
}
wrapped_args! { to_underlying, from_underlying:
    cargotype::TownAcceptanceEffect;
    company_type::CompanyAllowListCtrlAction;
    company_type::CompanyCtrlAction;
    company_type::CompanyRemoveReason;
    direction_type::Axis;
    direction_type::DiagDirection;
    economy_type::ExpensesType;
    gfx_type::Colours;
    goal_type::GoalQuestionType;
    goal_type::GoalType;
    group::GroupFlag;
    group_cmd::AlterGroupMode;
    league_type::LinkType;
    livery::LiveryScheme;
    map_type::LevelMode;
    misc_cmd::LoanCommand;
    newgrf_roadstop::RoadStopClassID;
    newgrf_station::StationClassID;
    news_type::NewsType;
    openttd::PauseMode;
    order_type::CloneOptions;
    order_type::ModifyOrderFlags;
    order_type::ModifyTimetableFlags;
    rail_type::RailType;
    road_type::DisallowedRoadDirections;
    road_type::RoadBits;
    road_type::RoadType;
    signal_type::SignalType;
    signal_type::SignalVariant;
    slope_type::Slope;
    source_type::SourceType;
    station_type::RoadStopType;
    story_base::StoryPageElementType;
    town::TownAction;
    town_type::TownLayout;
    town_type::TownSize;
    track_type::Track;
    transport_type::TransportType;
    vehicle_type::VehicleType;
    vehiclelist::VehicleListType;
    viewport_type::ViewportScrollTarget;
    water_map::WaterClass;
}
wrapped_args! { base, from_base:
    cargo_type::CargoType => "uint8_t";
    company_type::CompanyID;
    depot_type::DepotID;
    engine_type::EngineID;
    goal_type::GoalID;
    group_type::GroupID;
    industry::IndustryControlFlags;
    industry_type::IndustryID;
    industry_type::IndustryType => "uint8_t";
    league_type::LeagueTableElementID;
    league_type::LeagueTableID;
    object_type::ObjectType => "uint16_t";
    order_type::VehicleOrderID => "uint8_t";
    signs_type::SignID;
    source_type::SourceID => "uint16_t";
    station_type::StationID;
    story_type::StoryPageElementID;
    story_type::StoryPageID;
    timer_game_calendar::CalendarDate => "TimerGameCalendar::Date";
    town_type::TownExpandModes;
    town_type::TownID;
    vehicle_type::DepotCommandFlags;
    vehicle_type::VehicleID;
}

impl CommandArg for bool {
    const MAX_SIZE: Option<usize> = Some(1);
    fn write<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
        u8::from(*self).write(w);
    }
}
impl ReadArg<'_> for bool {
    const TYPE: &'static str = "bool";
    fn read(r: &mut EndianBufferReader<'_>) -> Self {
        u8::read(r) != 0
    }
}

impl CommandArg for TileIndex {
    const MAX_SIZE: Option<usize> = Some(size_of::<Self>());
    fn write<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
        self.base().write(w);
    }
    fn tile(&self) -> TileIndex {
        *self
    }
}
impl ReadArg<'_> for TileIndex {
    const TYPE: &'static str = "TileIndex";
    fn read(r: &mut EndianBufferReader<'_>) -> Self {
        Self::from_base(ReadArg::read(r))
    }
}

impl CommandArg for ClientID {
    const MAX_SIZE: Option<usize> = Some(size_of::<Self>());
    fn write<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
        self.to_underlying().write(w);
    }
    fn edit_client_id(&mut self, edit: &impl Fn(&mut ClientID)) {
        edit(self);
    }
    fn client_id_is_set(&self) -> bool {
        *self != Self::INVALID_CLIENT_ID
    }
}
impl ReadArg<'_> for ClientID {
    const TYPE: &'static str = "ClientID";
    fn read(r: &mut EndianBufferReader<'_>) -> Self {
        Self::from_underlying(ReadArg::read(r))
    }
}

/// A `std::string`. An `EncodedString` is an [`EncodedStr`]: the network cleans the control
/// codes out of the first alone.
impl CommandArg for &[u8] {
    const MAX_SIZE: Option<usize> = None;
    fn write<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
        w.write_string(self);
    }
    fn write_sanitized<D: Destination>(
        &self,
        w: &mut EndianBufferWriter<D>,
        settings: StringValidationSettings,
    ) {
        w.write_string(&make_valid(self, settings));
    }
}
impl<'a> ReadArg<'a> for &'a [u8] {
    const TYPE: &'static str = "std::string";
    fn read(r: &mut EndianBufferReader<'a>) -> Self {
        r.read_str()
    }
}

impl CommandArg for EncodedStr<'_> {
    const MAX_SIZE: Option<usize> = None;
    fn write<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
        w.write_string(self.0);
    }
}
impl<'a> ReadArg<'a> for EncodedStr<'a> {
    const TYPE: &'static str = "EncodedString";
    fn read(r: &mut EndianBufferReader<'a>) -> Self {
        Self(r.read_str())
    }
}

/// The operators `vehicle_cmd.h` gives a `CargoArray`: each amount in turn.
impl CommandArg for CargoArray {
    const MAX_SIZE: Option<usize> = Some(size_of::<Self>());
    fn write<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
        for amt in self {
            amt.write(w);
        }
    }
}
impl ReadArg<'_> for CargoArray {
    const TYPE: &'static str = "CargoArray";
    fn read(r: &mut EndianBufferReader<'_>) -> Self {
        std::array::from_fn(|_| ReadArg::read(r))
    }
}

/// A command's argument struct, packed as the command's argument tuple. Written by
/// [`command_args!`].
pub(crate) trait PackCommand {
    /// The command.
    const CMD: Commands;

    /// `CommandFlag::Location`: the command has implicit location argument.
    const LOCATION: bool;

    /// The most bytes the arguments pack to; `None` if one of them is a string.
    const MAX_SIZE: Option<usize>;

    /// `CommandTraits<cmd>::RetTypes`: what the procedure returns after its `CommandCost`.
    type Results: CommandResults;

    /// `EndianBufferWriter::operator <<(const std::tuple<Targs...> &data)`: each parameter in
    /// the command's order.
    fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>);

    /// `SanitizeStringsHelper`, then [`PackCommand::pack`]: each `std::string` validated.
    fn pack_sanitized<D: Destination>(
        &self,
        w: &mut EndianBufferWriter<D>,
        settings: StringValidationSettings,
    );

    /// The first argument, where it is a `TileIndex`, and otherwise tile 0.
    fn tile(&self) -> TileIndex;

    /// `SetClientIds`: `edit` each `ClientID` argument.
    fn edit_client_ids(&mut self, edit: &impl Fn(&mut ClientID));

    /// `AllClientIdsSet`: check if all `ClientID` arguments are set to valid values.
    fn all_client_ids_set(&self) -> bool;
}

/// `SetClientIdHelper` of `command_func.h`: set an invalid `ClientID` to the proper value.
pub(crate) fn set_client_id(data: &mut ClientID) {
    if *data == ClientID::INVALID_CLIENT_ID {
        *data = ClientID::CLIENT_ID_SERVER;
    }
}

/// `EndianBufferWriter::FromValue(args)`: the packed arguments of a command.
pub(crate) fn packed<A: PackCommand>(args: &A) -> Vec<u8> {
    EndianBufferWriter::from_value(|w| args.pack(w))
}

/// The reading half of a [`PackCommand`]. Written by [`command_args!`].
pub(crate) trait UnpackCommand<'a>: PackCommand + Sized {
    /// The struct's name, which is the original procedure's.
    #[cfg(test)]
    const NAME: &'static str;

    /// The names of the parameters.
    #[cfg(test)]
    const FIELDS: &'static [&'static str];

    /// The original types of the parameters.
    const TYPES: &'static [&'static str];

    /// `EndianBufferReader::ToValue<CommandTraits<cmd>::Args>`.
    fn unpack(r: &mut EndianBufferReader<'a>) -> Self;
}

/// A command's result tuple, without the `CommandCost`.
pub(crate) trait CommandResults: Sized {
    /// The original types of the values.
    const TYPES: &'static [&'static str];

    /// The bytes the values pack to.
    const SIZE: usize;

    /// The values read from their bytes.
    fn read(r: &mut EndianBufferReader<'_>) -> Self;

    /// Write the values: `EndianBufferWriter::FromValue(RemoveFirstTupleElement(res))`.
    fn write<D: Destination>(&self, w: &mut EndianBufferWriter<D>);

    /// `ExtractAdditionalMoney`: if the second result element is of type `Money`, this is the
    /// additional cash required for the command.
    fn additional_money(&self) -> i64;

    /// The values of `Tret{}`, all of them zero.
    fn empty() -> Self {
        Self::read(&mut EndianBufferReader::new(&[]))
    }
}

/// The bytes a value of `T` packs to; a string has no fixed size and is no result.
const fn fixed_size<T: CommandArg>() -> usize {
    T::MAX_SIZE.expect("no command returns a string")
}

impl CommandResults for () {
    const TYPES: &'static [&'static str] = &[];
    const SIZE: usize = 0;
    fn read(_r: &mut EndianBufferReader<'_>) -> Self {}
    fn write<D: Destination>(&self, _w: &mut EndianBufferWriter<D>) {}
    fn additional_money(&self) -> i64 {
        0
    }
}

/// [`CommandResults`] of the tuples of `$value` types.
macro_rules! command_results {
    ($(($first:ident $first_at:tt $(, $value:ident $at:tt)*);)+) => {$(
        impl<$first: for<'r> ReadArg<'r> $(, $value: for<'r> ReadArg<'r>)*> CommandResults
            for ($first, $($value,)*)
        {
            const TYPES: &'static [&'static str] =
                &[<$first as ReadArg<'static>>::TYPE $(, <$value as ReadArg<'static>>::TYPE)*];
            const SIZE: usize = fixed_size::<$first>() $(+ fixed_size::<$value>())*;
            fn read(r: &mut EndianBufferReader<'_>) -> Self {
                ($first::read(r), $($value::read(r),)*)
            }
            fn write<Buffer: Destination>(&self, w: &mut EndianBufferWriter<Buffer>) {
                self.$first_at.write(w);
                $(self.$at.write(w);)*
            }
            fn additional_money(&self) -> i64 {
                self.$first_at.additional_money()
            }
        }
    )+};
}
command_results! {
    (A 0);
    (A 0, B 1);
    (A 0, B 1, C 2);
    (A 0, B 1, C 2, D 3);
}

/// [`PackCommand`] and [`UnpackCommand`] for the argument struct of a command:
///
/// ```text
/// command_args!(CMD_X: CmdX { field, ... });
/// command_args!(CMD_X: for<'a> CmdX<&'a [u8]> { field, ... }, location -> (ResultType,));
/// ```
///
/// The fields are the struct's, in the order of the command's parameters. `location` stands
/// for `CommandFlag::Location`, and the tuple for the results after the `CommandCost`.
macro_rules! command_args {
    ($cmd:ident: for<$a:lifetime> $args:ty { $($field:ident),+ $(,)? }
        $(, $location:ident)? $(-> $results:ty)?) => {
        $crate::endian_buffer::command_args!(@impl [<$a>] $a $cmd: $args { $($field),+ }
            [$($location)?] [$($results)?]);
    };
    ($cmd:ident: $args:ty { $($field:ident),+ $(,)? }
        $(, $location:ident)? $(-> $results:ty)?) => {
        $crate::endian_buffer::command_args!(@impl [] '_ $cmd: $args { $($field),+ }
            [$($location)?] [$($results)?]);
    };
    (@impl [$($generics:tt)*] $a:lifetime $cmd:ident: $args:ty { $first:ident $(, $field:ident)* }
        [$($location:ident)?] [$($results:ty)?]) => {
        impl $($generics)* $crate::endian_buffer::PackCommand for $args {
            const CMD: $crate::command_type::Commands = $crate::command_type::Commands::$cmd;
            const LOCATION: bool = $crate::endian_buffer::command_args!(@location $($location)?);
            const MAX_SIZE: Option<usize> = {
                let size = $crate::endian_buffer::max_size(|args: &$args| &args.$first, Some(0));
                $(let size = $crate::endian_buffer::max_size(|args: &$args| &args.$field, size);)*
                size
            };
            type Results = $crate::endian_buffer::command_args!(@results $($results)?);
            fn pack<D: $crate::endian_buffer::Destination>(
                &self,
                w: &mut $crate::endian_buffer::EndianBufferWriter<D>,
            ) {
                $crate::endian_buffer::CommandArg::write(&self.$first, w);
                $($crate::endian_buffer::CommandArg::write(&self.$field, w);)*
            }
            fn pack_sanitized<D: $crate::endian_buffer::Destination>(
                &self,
                w: &mut $crate::endian_buffer::EndianBufferWriter<D>,
                settings: $crate::string_type::StringValidationSettings,
            ) {
                $crate::endian_buffer::CommandArg::write_sanitized(&self.$first, w, settings);
                $($crate::endian_buffer::CommandArg::write_sanitized(&self.$field, w, settings);)*
            }
            fn tile(&self) -> $crate::tile_type::TileIndex {
                $crate::endian_buffer::CommandArg::tile(&self.$first)
            }
            fn edit_client_ids(&mut self, edit: &impl Fn(&mut $crate::network_type::ClientID)) {
                $crate::endian_buffer::CommandArg::edit_client_id(&mut self.$first, edit);
                $($crate::endian_buffer::CommandArg::edit_client_id(&mut self.$field, edit);)*
            }
            fn all_client_ids_set(&self) -> bool {
                $crate::endian_buffer::CommandArg::client_id_is_set(&self.$first)
                    $(&& $crate::endian_buffer::CommandArg::client_id_is_set(&self.$field))*
            }
        }
        impl $($generics)* $crate::endian_buffer::UnpackCommand<$a> for $args {
            #[cfg(test)]
            const NAME: &'static str = stringify!($args);
            #[cfg(test)]
            const FIELDS: &'static [&'static str] =
                &[stringify!($first) $(, stringify!($field))*];
            const TYPES: &'static [&'static str] = &[
                $crate::endian_buffer::type_of(|args: &$args| &args.$first)
                $(, $crate::endian_buffer::type_of(|args: &$args| &args.$field))*
            ];
            fn unpack(r: &mut $crate::endian_buffer::EndianBufferReader<$a>) -> Self {
                let $first = $crate::endian_buffer::ReadArg::read(r);
                $(let $field = $crate::endian_buffer::ReadArg::read(r);)*
                Self { $first $(, $field)* }
            }
        }
    };
    (@location) => { false };
    (@location location) => { true };
    (@results) => { () };
    (@results $results:ty) => { $results };
}
pub(crate) use command_args;

/// `size` with the most bytes of the argument `field` returns added; `None` stands for no
/// limit. The function serves its type alone and is not called.
pub(crate) const fn max_size<C, T: CommandArg>(
    _field: fn(&C) -> &T,
    size: Option<usize>,
) -> Option<usize> {
    match (size, T::MAX_SIZE) {
        (Some(size), Some(argument)) => Some(size + argument),
        _ => None,
    }
}

/// The original type of the argument `field` returns, as [`max_size`] takes it.
pub(crate) const fn type_of<'a, C, T: ReadArg<'a>>(_field: fn(&C) -> &T) -> &'static str {
    T::TYPE
}

#[cfg(test)]
mod command_tests;

#[cfg(test)]
mod tests {
    use super::{CommandArg, EndianBufferReader, EndianBufferWriter};

    /// The reader returns what the writer wrote, then zero and the empty string past the end;
    /// a string stops at a NUL or at the end of the buffer.
    #[test]
    fn reader_returns_what_the_writer_wrote_and_empty_values_past_the_end() {
        let written = EndianBufferWriter::from_value(|w| {
            0xA5_u8.write(w);
            w.write_string(b"key\xFF");
            w.write_string(b"");
        });
        let mut reader = EndianBufferReader::new(&written);
        assert_eq!(reader.read_u8(), 0xA5);
        assert_eq!(reader.read_str(), b"key\xFF");
        assert_eq!(reader.read_str(), b"");
        assert_eq!(reader.read_u8(), 0);
        assert_eq!(reader.read_str(), b"");

        let mut unterminated = EndianBufferReader::new(b"\x02ab");
        assert_eq!(unterminated.read_u8(), 2);
        assert_eq!(unterminated.read_str(), b"ab");
        assert_eq!(unterminated.read_str(), b"");
        assert_eq!(EndianBufferReader::new(b"").read_u8(), 0);
    }

    /// A string writes each of its bytes, embedded zeros and high bytes included, then one
    /// zero, after what was written before it, as `misc/endian_buffer.hpp`'s string `Write`.
    #[test]
    fn strings_write_each_byte_then_a_zero() {
        assert_eq!(
            EndianBufferWriter::from_value(|w| {
                w.write_string(b"");
            }),
            [0]
        );
        assert_eq!(
            EndianBufferWriter::from_value(|w| {
                w.write_string(b"a\xFF\0b");
            }),
            [b'a', 0xFF, 0, b'b', 0]
        );
        assert_eq!(
            EndianBufferWriter::from_value(|w| {
                0_u8.write(w);
                w.write_string(b"key");
                w.write_string(b"");
            }),
            [0, b'k', b'e', b'y', 0, 0]
        );
    }
}
