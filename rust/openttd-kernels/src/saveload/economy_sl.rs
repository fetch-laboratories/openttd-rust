/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `economy_sl.cpp`: code handling saving and loading of economy data. `ECMY`'s table
//! addresses `_economy`, a Rust static (`company.rs`), and the industry builder's daily
//! change counter, which the builder `_industry_builder` holds for the process; the builder
//! is resolved once per entry. `CAPY`'s rows are the payment pool's records
//! (`cargo_payment.rs`), which its table addresses in place between codec calls.
#![deny(unsafe_code)]

use super::chunks::RustChunkHandler;
use super::descriptor::{
    SaveLoad, SaveLoadCompat, slc_null, slc_var, sle_condvar, sle_ref, sle_var, sleg_condvar,
};
use super::header::{sl_compat_table_header, sl_table_header};
use super::object::sl_object;
use super::{
    ChunkType, OpenTTDSaveLoadServices, SLRefType, SaveLoadVersion, Status, VarType, VarTypes,
    copy_null, corrupt, iterate_array, set_array_index, shared_services, version_before,
};
use crate::cargo_payment::{CARGO_PAYMENT_POOL, CargoPayment};
use crate::cargo_type::CargoType;
use crate::company::Economy;
use crate::economy_type::CargoPaymentID;
use crate::raw_field::read_field;
use std::mem::offset_of;

/// `_cargopayment_desc`.
static CARGOPAYMENT_DESC: [SaveLoad; 4] = [
    sle_ref(
        b"front",
        offset_of!(CargoPayment, front),
        SLRefType::REF_VEHICLE_RECORD,
    ),
    sle_var(
        b"route_profit",
        offset_of!(CargoPayment, route_profit),
        VarTypes::SLE_INT64,
    ),
    sle_var(
        b"visual_profit",
        offset_of!(CargoPayment, visual_profit),
        VarTypes::SLE_INT64,
    ),
    sle_condvar(
        b"visual_transfer",
        offset_of!(CargoPayment, visual_transfer),
        VarTypes::SLE_INT64,
        SaveLoadVersion::SLV_181,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
];

/// Original field order for `_cargopayment_desc`.
static CARGOPAYMENT_SL_COMPAT: [SaveLoadCompat; 4] = [
    slc_var(b"front"),
    slc_var(b"route_profit"),
    slc_var(b"visual_profit"),
    slc_var(b"visual_transfer"),
];

/// `CAPYChunkHandler`.
pub(super) struct CapyChunkHandler;

/// The chunk of the cargo payments.
pub(super) static CAPY: CapyChunkHandler = CapyChunkHandler;

impl RustChunkHandler for CapyChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"CAPY")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_TABLE
    }

    #[expect(unsafe_code, reason = "reads each live payment's index")]
    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        sl_table_header(services, &CARGOPAYMENT_DESC)?;

        for cp in CARGO_PAYMENT_POOL.iter() {
            set_array_index(read_field!(cp, index).base());
            sl_object(services, cp.cast(), &CARGOPAYMENT_DESC)?;
        }
        Ok(())
    }

    #[expect(
        clippy::cast_sign_loss,
        reason = "CargoPaymentID(index) converts the int to uint32_t"
    )]
    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let slt = sl_compat_table_header(services, &CARGOPAYMENT_DESC, &CARGOPAYMENT_SL_COMPAT)?;

        loop {
            let index = iterate_array(services)?;
            if index == -1 {
                break;
            }
            let cp = CARGO_PAYMENT_POOL
                .allocate_at(CargoPaymentID::from_base(index as u32), CargoPayment::new)
                .map_err(corrupt)?;
            sl_object(services, cp.cast(), &slt)?;
        }
        Ok(())
    }

    fn fix_pointers(&self, services: &OpenTTDSaveLoadServices) -> Status {
        for cp in CARGO_PAYMENT_POOL.iter() {
            sl_object(services, cp.cast(), &CARGOPAYMENT_DESC)?;
        }
        Ok(())
    }
}

/// Prices in pre 126 savegames.
pub(super) struct PricChunkHandler;

/// The chunk of the old prices.
pub(super) static PRIC: PricChunkHandler = PricChunkHandler;

impl RustChunkHandler for PricChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"PRIC")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_READONLY
    }

    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        /* Old games store 49 base prices, very old games store them as int32_t */
        let vt = if version_before(SaveLoadVersion::SLV_65) {
            VarTypes::SLE_FILE_I32
        } else {
            VarTypes::SLE_FILE_I64
        };
        skip_values(services, 49, vt)
    }
}

/// `SlCopy(nullptr, count, vt | SLE_VAR_NULL)`, then `SlCopy(nullptr, count, SLE_FILE_U16 |
/// SLE_VAR_NULL)`: skip `count` values of `vt` and `count` of `SLE_FILE_U16`.
fn skip_values(services: &OpenTTDSaveLoadServices, count: usize, vt: VarTypes) -> Status {
    copy_null(
        services,
        count,
        VarType::from(vt.or(VarTypes::SLE_VAR_NULL)),
    )?;
    copy_null(
        services,
        count,
        VarType::from(VarTypes::SLE_FILE_U16.or(VarTypes::SLE_VAR_NULL)),
    )
}

/// Cargo payment rates in pre 126 savegames.
pub(super) struct CaprChunkHandler;

/// The chunk of the old cargo payment rates.
pub(super) static CAPR: CaprChunkHandler = CaprChunkHandler;

impl RustChunkHandler for CaprChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"CAPR")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_READONLY
    }

    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let num_cargo = if version_before(SaveLoadVersion::SLV_55) {
            12
        } else if version_before(SaveLoadVersion::SLV_EXTEND_CARGOTYPES) {
            32
        } else {
            usize::from(CargoType::NUM_CARGO.base())
        };
        let vt = if version_before(SaveLoadVersion::SLV_65) {
            VarTypes::SLE_FILE_I32
        } else {
            VarTypes::SLE_FILE_I64
        };
        skip_values(services, num_cargo, vt)
    }
}

/// `_economy_desc`, whose last entry addresses `counter`, the builder's daily change
/// counter.
fn economy_desc(counter: *mut u32) -> [SaveLoad; 10] {
    [
        sle_condvar(
            b"old_max_loan_unround",
            offset_of!(Economy, old_max_loan_unround),
            VarTypes::SLE_FILE_I32.or(VarTypes::SLE_VAR_I64),
            SaveLoadVersion::SL_MIN_VERSION,
            SaveLoadVersion::SLV_65,
        ),
        sle_condvar(
            b"old_max_loan_unround",
            offset_of!(Economy, old_max_loan_unround),
            VarTypes::SLE_INT64,
            SaveLoadVersion::SLV_65,
            SaveLoadVersion::SLV_126,
        ),
        sle_condvar(
            b"old_max_loan_unround_fract",
            offset_of!(Economy, old_max_loan_unround_fract),
            VarTypes::SLE_UINT16,
            SaveLoadVersion::SLV_70,
            SaveLoadVersion::SLV_126,
        ),
        sle_condvar(
            b"inflation_prices",
            offset_of!(Economy, inflation_prices),
            VarTypes::SLE_UINT64,
            SaveLoadVersion::SLV_126,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sle_condvar(
            b"inflation_payment",
            offset_of!(Economy, inflation_payment),
            VarTypes::SLE_UINT64,
            SaveLoadVersion::SLV_126,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sle_var(b"fluct", offset_of!(Economy, fluct), VarTypes::SLE_INT16),
        sle_var(
            b"interest_rate",
            offset_of!(Economy, interest_rate),
            VarTypes::SLE_UINT8,
        ),
        sle_var(
            b"infl_amount",
            offset_of!(Economy, infl_amount),
            VarTypes::SLE_UINT8,
        ),
        sle_var(
            b"infl_amount_pr",
            offset_of!(Economy, infl_amount_pr),
            VarTypes::SLE_UINT8,
        ),
        sleg_condvar(
            b"industry_daily_change_counter",
            counter.cast(),
            VarTypes::SLE_UINT32,
            SaveLoadVersion::SLV_102,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
    ]
}

/// Original field order for `_economy_desc`.
static ECONOMY_SL_COMPAT: [SaveLoadCompat; 11] = [
    slc_null(4, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_65),
    slc_null(8, SaveLoadVersion::SLV_65, SaveLoadVersion::SLV_144),
    slc_var(b"old_max_loan_unround"),
    slc_var(b"old_max_loan_unround_fract"),
    slc_var(b"inflation_prices"),
    slc_var(b"inflation_payment"),
    slc_var(b"fluct"),
    slc_var(b"interest_rate"),
    slc_var(b"infl_amount"),
    slc_var(b"infl_amount_pr"),
    slc_var(b"industry_daily_change_counter"),
];

/// Economy variables.
pub(super) struct EcmyChunkHandler;

/// The chunk of the economy.
pub(super) static ECMY: EcmyChunkHandler = EcmyChunkHandler;

/// The industry builder, which `_industry_builder` holds for the process and the economy
/// chunk reaches through the sprite groups' binding of `RustIndustryBuilderState()`.
#[allow(
    unsafe_code,
    reason = "the native builder leaf and the builder it returns, live for the process"
)]
impl EcmyChunkHandler {
    /// `RustIndustryBuilderState()`.
    fn industry_builder(services: &OpenTTDSaveLoadServices) -> *mut crate::industry::Builder {
        // SAFETY: The shared table's process-lifetime sprite group table and its native leaf.
        unsafe { (shared_services(services).sprite_groups().industry_builder)() }
    }

    /// `StartupIndustryDailyChanges(init_counter)`.
    fn startup_industry_daily_changes(
        services: &OpenTTDSaveLoadServices,
        builder: *mut crate::industry::Builder,
        init_counter: bool,
    ) {
        let shared = shared_services(services);
        // SAFETY: The live builder `_industry_builder` holds; the map is allocated.
        unsafe {
            crate::industry::startup_industry_daily_changes(
                builder,
                shared.map().log_x + shared.map_log_y(),
                init_counter,
            );
        }
    }
}

impl RustChunkHandler for EcmyChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"ECMY")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_TABLE
    }

    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let builder = Self::industry_builder(services);
        let economy_desc = economy_desc(crate::industry::daily_counter(builder));
        sl_table_header(services, &economy_desc)?;

        set_array_index(0);
        sl_object(services, crate::company::economy().cast(), &economy_desc)
    }

    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let builder = Self::industry_builder(services);
        let economy_desc = economy_desc(crate::industry::daily_counter(builder));
        let slt = sl_compat_table_header(services, &economy_desc, &ECONOMY_SL_COMPAT)?;

        if !version_before(SaveLoadVersion::SLV_RIFF_TO_ARRAY) && iterate_array(services)? == -1 {
            return Ok(());
        }
        sl_object(services, crate::company::economy().cast(), &slt)?;
        if !version_before(SaveLoadVersion::SLV_RIFF_TO_ARRAY) && iterate_array(services)? != -1 {
            return Err(corrupt("Too many ECMY entries"));
        }

        // old savegames will need to be initialized
        Self::startup_industry_daily_changes(
            services,
            builder,
            version_before(SaveLoadVersion::SLV_102),
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::chunks::RustChunkHandler;
    use super::super::test_codec::{
        CH_RIFF, CH_SPARSE_TABLE, CH_TABLE, FILE_I16, FILE_U32, TestCodec, array, field, gamma,
    };
    use super::super::{SL_STATUS_CORRUPT, SaveLoadVersion};
    use super::{CAPR, CAPY, CARGO_PAYMENT_POOL, ECMY, PRIC};
    use crate::raw_field::read_field;

    /// A `CH_RIFF` chunk holding `length` bytes, then one byte past the chunk.
    fn riff(length: usize) -> Vec<u8> {
        let mut bytes = vec![
            CH_RIFF,
            (length >> 16) as u8,
            (length >> 8) as u8,
            length as u8,
        ];
        bytes.resize(4 + length, 0);
        bytes.push(0xFF);
        bytes
    }

    /// `PRIC` reads 49 prices of 4 bytes before `SLV_65` and of 8 from it, then 49 of 2;
    /// `CAPR` reads 12 rates before `SLV_55`, 32 before `SLV_EXTEND_CARGOTYPES` and
    /// `NUM_CARGO` (64) from it, each of 4 or 8 bytes by `SLV_65`, then as many of 2. A chunk
    /// of exactly that size loads and the reader stops at its last byte.
    #[test]
    fn old_price_chunks_consume_their_versioned_size() {
        for (version, prices, rates) in [
            (54, 49 * 6, 12 * 6),
            (55, 49 * 6, 32 * 6),
            (64, 49 * 6, 32 * 6),
            (65, 49 * 10, 32 * 10),
            (198, 49 * 10, 32 * 10),
            (199, 49 * 10, 64 * 10),
        ] {
            let codec = TestCodec::new(SaveLoadVersion(version));
            let handlers: [(&'static dyn RustChunkHandler, usize); 2] =
                [(&PRIC, prices), (&CAPR, rates)];
            for (handler, length) in handlers {
                let loaded = codec.load(handler, &riff(length));
                assert_eq!(loaded.status, Ok(()), "version {version}");
                assert_eq!(loaded.unread, 1, "version {version}");
            }
        }
    }

    /// From `SLV_RIFF_TO_ARRAY` the economy table holds one row; a second is corrupt, after
    /// the first is loaded.
    #[test]
    fn economy_rejects_a_second_row() {
        let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
        let header = [field(FILE_I16, b"fluct"), vec![0]].concat();
        let fluct = crate::company::economy_fluct();
        let loaded = codec.load(
            &ECMY,
            &array(CH_TABLE, Some(&header), &[&[0x01, 0x02], &[0x03, 0x04]]),
        );
        assert_eq!(loaded.status, Err(SL_STATUS_CORRUPT));
        assert_eq!(loaded.error, b"Too many ECMY entries");
        assert_eq!(crate::company::economy_fluct(), 0x0102);
        // A single row restores the economy's fluctuation.
        let restore = codec.load(
            &ECMY,
            &array(CH_TABLE, Some(&header), &[&fluct.to_be_bytes()]),
        );
        assert_eq!(restore.status, Ok(()));
        assert_eq!(crate::company::economy_fluct(), fluct);
    }

    /// `CAPY` loads each row at its index, `front` as its reference number until pointer fixing.
    /// It refuses an index at `CargoPaymentID::End`, a negative index other than -1 (reported as
    /// its unsigned value) and a repeated index with the pool's messages, and keeps the rows
    /// loaded before.
    #[test]
    #[expect(unsafe_code, reason = "reads the pool's live payments")]
    fn capy_rejects_out_of_range_and_repeated_indices() {
        /// `SLE_FILE_I64`, the file type of the money members.
        const FILE_I64: u8 = 7;
        let _lock = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        assert_eq!(CARGO_PAYMENT_POOL.num_items(), 0);
        let header = [
            field(FILE_U32, b"front"),
            field(FILE_I64, b"route_profit"),
            field(FILE_I64, b"visual_profit"),
            field(FILE_I64, b"visual_transfer"),
            vec![0],
        ]
        .concat();
        let row = |index: u32, front: u32| {
            let money = [-3_i64, 4, -5].map(i64::to_be_bytes).concat();
            [gamma(index as usize), front.to_be_bytes().to_vec(), money].concat()
        };
        for (index, error) in [
            (70, None),
            (
                0x000F_F000,
                Some("CargoPayment index 1044480 out of range (1044480)"),
            ),
            (
                0x8000_0005,
                Some("CargoPayment index 2147483653 out of range (1044480)"),
            ),
            (3, Some("CargoPayment index 3 already in use")),
        ] {
            let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
            let rows = [row(3, 17), row(index, 18)];
            let rows: Vec<&[u8]> = rows.iter().map(Vec::as_slice).collect();
            let loaded = codec.load(&CAPY, &array(CH_SPARSE_TABLE, Some(&header), &rows));
            assert_eq!(loaded.error, error.unwrap_or("").as_bytes());
            assert_eq!(
                loaded.status,
                error.map_or(Ok(()), |_| Err(SL_STATUS_CORRUPT))
            );
            let payments: Vec<_> = CARGO_PAYMENT_POOL
                .iter()
                .map(|cp| {
                    (
                        read_field!(cp, index).base(),
                        read_field!(cp, front).addr(),
                        [
                            read_field!(cp, route_profit),
                            read_field!(cp, visual_profit),
                            read_field!(cp, visual_transfer),
                        ],
                    )
                })
                .collect();
            let mut expected = vec![(3, 17, [-3, 4, -5])];
            if error.is_none() {
                expected.push((index, 18, [-3, 4, -5]));
            }
            assert_eq!(payments, expected, "index {index}");
            CARGO_PAYMENT_POOL.clean();
        }
    }
}
