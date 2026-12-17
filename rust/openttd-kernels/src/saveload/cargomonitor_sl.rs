/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `cargomonitor_sl.cpp`: code handling saving and loading of cargo monitoring. The two maps
//! are Rust's (`cargomonitor.rs`); a row is staged in a local [`TempStorage`] the table
//! addresses, and each map is read or written only between codec calls.
#![deny(unsafe_code)]

use super::chunks::RustChunkHandler;
use super::descriptor::{SaveLoad, SaveLoadCompat, slc_var, sle_var};
use super::header::{sl_compat_table_header, sl_table_header};
use super::object::sl_object;
use super::{
    ChunkType, OpenTTDSaveLoadServices, SaveLoadVersion, Status, VarTypes, iterate_array,
    set_array_index, version_before,
};
use crate::bitmath_func::{clr_bit, gb, sb};
use crate::cargomonitor::{self, CargoMonitorID};
use crate::company_type::Owner;
use std::mem::offset_of;

/// Temporary storage of cargo monitoring data for loading or saving it.
#[repr(C)]
struct TempStorage {
    number: CargoMonitorID,
    amount: u32,
}

impl TempStorage {
    /// The storage the handlers read into and write from.
    fn new() -> Self {
        Self {
            number: CargoMonitorID::from_base(0),
            amount: 0,
        }
    }
}

/// Description of the [`TempStorage`] structure for the purpose of load and save.
static CARGOMONITOR_PAIR_DESC: [SaveLoad; 2] = [
    sle_var(
        b"number",
        offset_of!(TempStorage, number),
        VarTypes::SLE_UINT32,
    ),
    sle_var(
        b"amount",
        offset_of!(TempStorage, amount),
        VarTypes::SLE_UINT32,
    ),
];

/// Original field order for `_cargomonitor_pair_desc`.
static CARGOMONITOR_PAIR_SL_COMPAT: [SaveLoadCompat; 2] = [slc_var(b"number"), slc_var(b"amount")];

/// `FixupCargoMonitor`.
fn fixup_cargo_monitor(number: CargoMonitorID) -> CargoMonitorID {
    let mut number = number.base();
    /* Between SLV_EXTEND_CARGOTYPES and SLV_FIX_CARGO_MONITOR, the
     * CargoMonitorID structure had insufficient packing for more
     * than 32 cargo types. Here we have to shuffle bits to account
     * for the change.
     * Company moved from bits 24-31 to 25-28.
     * Cargo type increased from bits 19-23 to 19-24.
     */
    let company = gb(number, 24, 4);
    sb(&mut number, 25, 4, company);
    sb(&mut number, 29, 3, 0);
    clr_bit(&mut number, 24);
    CargoMonitorID::from_base(number)
}

/// One monitoring map's chunk: `_cargo_deliveries` for `CMDL`, `_cargo_pickups` for `CMPU`.
pub(super) struct CargoMonitorChunkHandler {
    id: &'static [u8; 4],
    /// The map's entry after a key, or its first.
    next: fn(Option<CargoMonitorID>) -> Option<(CargoMonitorID, u32)>,
    /// `map.insert(storage)`.
    insert: fn(CargoMonitorID, u32),
    /// `ClearCargo*Monitoring()`.
    clear: fn(crate::company_type::CompanyID),
}

/// `_cargo_deliveries` monitoring map.
pub(super) static CMDL: CargoMonitorChunkHandler = CargoMonitorChunkHandler {
    id: b"CMDL",
    next: cargomonitor::next_delivery,
    insert: cargomonitor::insert_delivery,
    clear: cargomonitor::clear_cargo_delivery_monitoring,
};

/// `_cargo_pickups` monitoring map.
pub(super) static CMPU: CargoMonitorChunkHandler = CargoMonitorChunkHandler {
    id: b"CMPU",
    next: cargomonitor::next_pickup,
    insert: cargomonitor::insert_pickup,
    clear: cargomonitor::clear_cargo_pickup_monitoring,
};

impl RustChunkHandler for CargoMonitorChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*self.id)
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_TABLE
    }

    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        sl_table_header(services, &CARGOMONITOR_PAIR_DESC)?;

        let mut storage = TempStorage::new();

        let mut i = 0;
        let mut after = None;
        while let Some((number, amount)) = (self.next)(after) {
            (storage.number, storage.amount) = (number, amount);
            set_array_index(i);
            sl_object(services, (&raw mut storage).cast(), &CARGOMONITOR_PAIR_DESC)?;
            after = Some(number);
            i += 1;
        }
        Ok(())
    }

    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let slt = sl_compat_table_header(
            services,
            &CARGOMONITOR_PAIR_DESC,
            &CARGOMONITOR_PAIR_SL_COMPAT,
        )?;

        let mut storage = TempStorage::new();
        let fix = version_before(SaveLoadVersion::SLV_FIX_CARGO_MONITOR);

        (self.clear)(Owner::INVALID_OWNER);
        loop {
            if iterate_array(services)? < 0 {
                break;
            }
            sl_object(services, (&raw mut storage).cast(), &slt)?;

            if fix {
                storage.number = fixup_cargo_monitor(storage.number);
            }

            (self.insert)(storage.number, storage.amount);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_codec::{
        CH_ARRAY, CH_TABLE, FILE_I32, FILE_U32, TestCodec, array, field,
    };
    use super::super::{SL_STATUS_CORRUPT, SaveLoadVersion};
    use super::{CMDL, CMPU, CargoMonitorChunkHandler};
    use crate::cargomonitor::{self, CargoMonitorID};

    /// The rows of `handler`'s map, in key order.
    fn rows(handler: &CargoMonitorChunkHandler) -> Vec<(u32, u32)> {
        let mut rows = Vec::new();
        let mut after = None;
        while let Some((number, amount)) = (handler.next)(after) {
            rows.push((number.base(), amount));
            after = Some(number);
        }
        rows
    }

    /// A row of the pair table: number, then amount.
    fn row(number: u32, amount: u32) -> Vec<u8> {
        [number.to_be_bytes(), amount.to_be_bytes()].concat()
    }

    /// The three malformed or duplicate inputs `cargomonitor-console.inc` gave both maps:
    /// a field of the wrong type fails before the map is cleared; a row cut short fails after
    /// the complete first row is inserted; a duplicate key keeps the first amount.
    #[test]
    fn monitor_chunks_reject_and_keep_rows_as_the_original() {
        let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
        for handler in [&CMDL, &CMPU] {
            let header = [
                field(FILE_U32, b"number"),
                field(FILE_U32, b"amount"),
                vec![0],
            ]
            .concat();
            let bad_header = [
                field(FILE_I32, b"number"),
                field(FILE_U32, b"amount"),
                vec![0],
            ]
            .concat();

            (handler.clear)(crate::company_type::Owner::INVALID_OWNER);
            (handler.insert)(CargoMonitorID::from_base(7), 17);
            let loaded = codec.load(handler, &array(CH_TABLE, Some(&bad_header), &[&row(1, 11)]));
            assert_eq!(loaded.status, Err(SL_STATUS_CORRUPT));
            assert_eq!(loaded.error, b"Field type is different than expected");
            assert_eq!(rows(handler), [(7, 17)]);

            let mut partial = array(CH_TABLE, Some(&header), &[&row(1, 11)]);
            partial.pop();
            partial.extend([9, 0, 0, 0, 2]);
            let loaded = codec.load(handler, &partial);
            assert_eq!(loaded.status, Err(SL_STATUS_CORRUPT));
            assert_eq!(loaded.error, b"Unexpected end of chunk");
            assert_eq!(rows(handler), [(1, 11)]);

            let loaded = codec.load(
                handler,
                &array(CH_TABLE, Some(&header), &[&row(1, 11), &row(1, 99)]),
            );
            assert_eq!(loaded.status, Ok(()));
            assert_eq!(loaded.unread, 0);
            assert_eq!(rows(handler), [(1, 11)]);
            (handler.clear)(crate::company_type::Owner::INVALID_OWNER);
        }
    }

    /// Between `SLV_EXTEND_CARGOTYPES` and `SLV_FIX_CARGO_MONITOR` the company moves from bits
    /// 24-27 to 25-28 and bits 24 and 29-31 clear; from `SLV_FIX_CARGO_MONITOR` the number is
    /// kept.
    #[test]
    fn monitor_numbers_are_repacked_before_the_fix() {
        // Company 0xB in bits 24-27 becomes 0xB in bits 25-28: 0x0B -> 0x16 in the top byte.
        for (version, expected) in [(200, 0x1612_3456), (207, 0x0B12_3456)] {
            let codec = TestCodec::new(SaveLoadVersion(version));
            cargomonitor::clear_cargo_delivery_monitoring(
                crate::company_type::Owner::INVALID_OWNER,
            );
            let loaded = codec.load(&CMDL, &array(CH_ARRAY, None, &[&row(0x0B12_3456, 3)]));
            assert_eq!(loaded.status, Ok(()));
            assert_eq!(rows(&CMDL), [(expected, 3)]);
            cargomonitor::clear_cargo_delivery_monitoring(
                crate::company_type::Owner::INVALID_OWNER,
            );
        }
    }
}
