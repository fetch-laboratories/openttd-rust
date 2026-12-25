/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Object traversal from `saveload.cpp`: `SlCalcObjLength`, `SlCalcObjMemberLength`,
//! `SlObjectMember` and `SlObject`.
//!
//! A table is native or Rust ([`View`]); both arms read the same scalar members, and differ
//! in how a struct member's handler runs. Only a Rust table has list and vector members. A
//! native struct member's `SaveLoadHandler` runs in a named native frame; no codec state is
//! borrowed across it, since the handler reenters the codec through `SlObject`. A Rust
//! table's struct member runs its Rust handler ([`descriptor::StructHandler`]) under the same rule.
//! `SlSkipHandler`, the handler a header gives a struct the code does not know, runs in Rust
//! for both arms.

#![deny(unsafe_code)]
use super::descriptor::{self, Handler, Member, SaveLoad, Table, View};
use super::{
    NeedLength, OpenTTDRustSaveLoadStatus, OpenTTDSaveLoadServices, SaveLoadAction, SaveLoadType,
    SaveLoadVersion, Status, VarType, VarTypes, action, array, calc_array_len, calc_conv_file_len,
    calc_ref_len, calc_std_string_len, containers, gamma_length, get_struct_list_length, mem_type,
    native, need_length, not_reached, read_value, save_load_conv, save_load_ref, set_length,
    set_struct_list_length, shared, skip_bytes, std_string, version_before, write_byte,
};
use crate::bitmath_func::gb;
use crate::industrytype::NativeVec;
use crate::services_assert::native_assert;
use std::ffi::c_void;

/// `SlCalcStdStringLen` of a Rust table's string, whose address names a `Vec<u8>`.
#[expect(
    unsafe_code,
    reason = "a Rust table's string address names a `Vec<u8>` (descriptor storage rule)"
)]
fn rust_string_len(ptr: *const Vec<u8>) -> usize {
    // SAFETY: A Rust table's `SL_STDSTR` address names a live `Vec<u8>` that the codec alone
    // reaches for the call.
    unsafe { super::calc_rust_string_len(ptr) }
}

/// `SlStdString` of a Rust table's string, whose address names a `Vec<u8>`.
#[expect(
    unsafe_code,
    reason = "a Rust table's string address names a `Vec<u8>` (descriptor storage rule)"
)]
pub(super) fn rust_string(
    services: &OpenTTDSaveLoadServices,
    ptr: *mut Vec<u8>,
    conv: VarType,
) -> Status {
    // SAFETY: As `rust_string_len`.
    unsafe { super::rust_string(services, ptr, conv) }
}

/// `SlCalcStdStringLen` of a Rust-owned string that a native table names.
#[expect(unsafe_code, reason = "a field-sized load of the string's length")]
fn owned_string_len(ptr: *const NativeVec<u8>) -> usize {
    // SAFETY: An `SL_RUSTSTR` address names a live string that the codec alone reaches.
    let (_, len) = unsafe { NativeVec::raw_parts(ptr) };
    len + gamma_length(len) as usize
}

/// `SlStdString` of a Rust-owned string that a native table names. The text is taken out for the
/// call and put back whatever its status, so a failed read leaves the string it had resized.
#[expect(unsafe_code, reason = "takes and stores the string the address names")]
fn owned_string(
    services: &OpenTTDSaveLoadServices,
    ptr: *mut NativeVec<u8>,
    conv: VarType,
) -> Status {
    // A null-variable has no address; its text is skipped.
    if mem_type(conv) == VarTypes::SLE_VAR_NULL {
        return rust_string(services, std::ptr::null_mut(), conv);
    }
    // SAFETY: As `owned_string_len`; each access ends before the codec's call.
    let mut text = unsafe { std::mem::take(&mut *ptr) }.into_vec();
    let status = rust_string(services, &raw mut text, conv);
    // SAFETY: As above.
    unsafe { *ptr = NativeVec::from_vec(text) };
    status
}

/// `SlCalcObjLength`: calculate the size of an object.
fn calc_obj_length(
    services: &OpenTTDSaveLoadServices,
    object: *mut c_void,
    slt: View<'_>,
) -> Result<usize, OpenTTDRustSaveLoadStatus> {
    let mut length: usize = 0;

    // Need to determine the length and write a length tag.
    for member in slt.entries(services) {
        length = length.wrapping_add(calc_obj_member_length(services, object, member)?);
    }
    Ok(length)
}

/// `SlCalcObjMemberLength`: the saved size of one member of `object`.
fn calc_obj_member_length(
    services: &OpenTTDSaveLoadServices,
    object: *mut c_void,
    member: Member<'_>,
) -> Result<usize, OpenTTDRustSaveLoadStatus> {
    let sld = member.sld();
    native_assert!(action() == SaveLoadAction::SLA_SAVE);

    if !descriptor::is_object_valid_in_savegame(sld) {
        return Ok(0);
    }

    // No native table has a list or vector member.
    let rust = matches!(member, Member::Rust(_));
    Ok(match sld.cmd() {
        SaveLoadType::SL_VAR => usize::from(calc_conv_file_len(services, sld.conv())?),
        SaveLoadType::SL_REF => calc_ref_len(),
        SaveLoadType::SL_ARR => calc_array_len(services, usize::from(sld.length()), sld.conv())?,
        SaveLoadType::SL_REFLIST if rust => containers::calc_ref_list_len(
            services,
            descriptor::variable_address(object, sld),
            sld.conv(),
        )?,
        SaveLoadType::SL_REFVECTOR if rust => containers::calc_ref_vector_len(
            services,
            descriptor::variable_address(object, sld),
            sld.conv(),
        )?,
        SaveLoadType::SL_VECTOR if rust => containers::calc_vector_len(
            services,
            descriptor::variable_address(object, sld),
            sld.conv(),
        )?,
        SaveLoadType::SL_STDSTR => {
            let ptr = descriptor::variable_address(object, sld);
            match member {
                Member::Native(_) => calc_std_string_len(services, ptr),
                Member::Rust(_) => rust_string_len(ptr.cast()),
            }
        }
        SaveLoadType::SL_RUSTSTR => {
            owned_string_len(descriptor::variable_address(object, sld).cast())
        }
        SaveLoadType::SL_SAVEBYTE => 1, // a byte is logically of size 1
        // `uint8_t * uint16_t` cannot overflow the `int` it is computed in.
        SaveLoadType::SL_NULL => {
            usize::from(calc_conv_file_len(services, sld.conv())?) * usize::from(sld.length())
        }

        SaveLoadType::SL_STRUCT | SaveLoadType::SL_STRUCTLIST => {
            let (old_need_length, old_obj_len) = shared(|s| (s.need_length, s.obj_len));

            shared(|s| {
                s.need_length = NeedLength::NL_CALCLENGTH.0;
                s.obj_len = 0;
            });

            // Pretend that we are saving to collect the object size. Other means are
            // difficult, as we don't know the length of the list we are about to store.
            handler_save(services, member, object)?;
            let mut length = shared(|s| s.obj_len);

            shared(|s| {
                s.obj_len = old_obj_len;
                s.need_length = old_need_length;
            });

            if sld.cmd() == SaveLoadType::SL_STRUCT {
                length = length.wrapping_add(gamma_length(1) as usize);
            }

            length
        }

        _ => not_reached(services),
    })
}

/// `sld.handler->Save(object)`. `SlSkipHandler::Save` is `NOT_REACHED`.
fn handler_save(
    services: &OpenTTDSaveLoadServices,
    member: Member<'_>,
    object: *mut c_void,
) -> Status {
    match member {
        Member::Native(sld) => native((services.handler_save)(sld.0, object)),
        Member::Rust(SaveLoad {
            handler: Handler::Rust(handler),
            ..
        }) => handler.save(services, object),
        Member::Rust(_) => not_reached(services),
    }
}

/// `sld.handler->Load(object)`, and `LoadCheck`, which `SlSkipHandler` makes the same.
fn handler_load(
    services: &OpenTTDSaveLoadServices,
    member: Member<'_>,
    object: *mut c_void,
    check: bool,
) -> Status {
    match member {
        Member::Native(sld) if !member.is_skip() => native(if check {
            (services.handler_load_check)(sld.0, object)
        } else {
            (services.handler_load)(sld.0, object)
        }),
        Member::Rust(SaveLoad {
            handler: Handler::Rust(handler),
            ..
        }) => {
            if check {
                handler.load_check(services, object)
            } else {
                handler.load(services, object)
            }
        }
        _ => skip_load(services, member, object),
    }
}

/// `sld.handler->FixPointers(object)`. `SlSkipHandler` keeps the base's empty `FixPointers`.
fn handler_fix_pointers(
    services: &OpenTTDSaveLoadServices,
    member: Member<'_>,
    object: *mut c_void,
) -> Status {
    match member {
        Member::Native(sld) => native((services.handler_fix_pointers)(sld.0, object)),
        Member::Rust(SaveLoad {
            handler: Handler::Rust(handler),
            ..
        }) => handler.fix_pointers(services, object),
        Member::Rust(_) => Ok(()),
    }
}

/// `SlSkipHandler::Load`: skip each element of the struct list with the load description
/// the header built.
fn skip_load(
    services: &OpenTTDSaveLoadServices,
    member: Member<'_>,
    object: *mut c_void,
) -> Status {
    let mut length = get_struct_list_length(services, u32::MAX as usize)?;
    while length > 0 {
        self::object(services, object, load_description(services, member))?;
        length -= 1;
    }
    Ok(())
}

/// `SaveLoadHandler::GetLoadDescription` of a struct member's handler.
fn load_description<'a>(services: &OpenTTDSaveLoadServices, member: Member<'a>) -> View<'a> {
    match member {
        Member::Native(sld) => {
            let mut table = Table {
                data: std::ptr::null(),
                count: 0,
            };
            (services.handler_load_description)(sld.0, &raw mut table);
            View::Native(table)
        }
        Member::Rust(sld) => match &sld.handler {
            Handler::Skip(handler) => {
                let description = handler.load_description.get();
                native_assert!(description.is_some());
                View::Rust(description.map_or(&[], Vec::as_slice))
            }
            Handler::Rust(handler) => View::Rust(handler.load_description().get()),
            Handler::None => not_reached(services),
        },
    }
}

/// `SlObjectMember`: save, load or fix one member of `object`.
fn object_member(
    services: &OpenTTDSaveLoadServices,
    object: *mut c_void,
    member: Member<'_>,
) -> Status {
    let sld = member.sld();
    if !descriptor::is_object_valid_in_savegame(sld) {
        return Ok(());
    }

    let conv: VarType = gb(sld.conv(), 0, 8);
    match sld.cmd() {
        SaveLoadType::SL_VAR
        | SaveLoadType::SL_REF
        | SaveLoadType::SL_ARR
        | SaveLoadType::SL_REFLIST
        | SaveLoadType::SL_REFVECTOR
        | SaveLoadType::SL_VECTOR
        | SaveLoadType::SL_RUSTSTR
        | SaveLoadType::SL_STDSTR => {
            let ptr = descriptor::variable_address(object, sld);
            // No native table has a list or vector member.
            let rust = matches!(member, Member::Rust(_));

            match sld.cmd() {
                SaveLoadType::SL_VAR => save_load_conv(services, ptr, conv)?,
                SaveLoadType::SL_REF => save_load_ref(services, ptr, conv)?,
                SaveLoadType::SL_ARR => array(services, ptr, usize::from(sld.length()), conv)?,
                SaveLoadType::SL_REFLIST if rust => containers::ref_list(services, ptr, conv)?,
                SaveLoadType::SL_REFVECTOR if rust => containers::ref_vector(services, ptr, conv)?,
                SaveLoadType::SL_VECTOR if rust => containers::vector(services, ptr, conv)?,
                SaveLoadType::SL_STDSTR if rust => rust_string(services, ptr.cast(), sld.conv())?,
                SaveLoadType::SL_STDSTR => std_string(services, ptr, sld.conv())?,
                SaveLoadType::SL_RUSTSTR => owned_string(services, ptr.cast(), sld.conv())?,
                _ => not_reached(services),
            }
        }

        // SL_SAVEBYTE writes a value to the savegame to identify the type of an object. When
        // loading, the value is read explicitly with SlReadByte() to determine which object
        // description to use.
        SaveLoadType::SL_SAVEBYTE => {
            let ptr = descriptor::variable_address(object, sld);

            match action() {
                SaveLoadAction::SLA_SAVE => {
                    write_byte(
                        read_value(services, ptr, VarType::from(VarTypes::SLE_VAR_U8)) as u8,
                    );
                }
                SaveLoadAction::SLA_LOAD_CHECK
                | SaveLoadAction::SLA_LOAD
                | SaveLoadAction::SLA_PTRS
                | SaveLoadAction::SLA_NULL => {}
                _ => not_reached(services),
            }
        }

        SaveLoadType::SL_NULL => {
            native_assert!(mem_type(sld.conv()) == VarTypes::SLE_VAR_NULL);

            match action() {
                SaveLoadAction::SLA_LOAD_CHECK | SaveLoadAction::SLA_LOAD => {
                    let length = usize::from(calc_conv_file_len(services, sld.conv())?)
                        * usize::from(sld.length());
                    skip_bytes(services, length)?;
                }
                SaveLoadAction::SLA_SAVE => {
                    let mut i: i32 = 0;
                    while i < i32::from(calc_conv_file_len(services, sld.conv())?)
                        * i32::from(sld.length())
                    {
                        write_byte(0);
                        i += 1;
                    }
                }
                SaveLoadAction::SLA_PTRS | SaveLoadAction::SLA_NULL => {}
                _ => not_reached(services),
            }
        }

        SaveLoadType::SL_STRUCT | SaveLoadType::SL_STRUCTLIST => match action() {
            SaveLoadAction::SLA_SAVE => {
                if sld.cmd() == SaveLoadType::SL_STRUCT {
                    // Store in the savegame if this struct was written or not.
                    let length = calc_obj_member_length(services, object, member)?;
                    set_struct_list_length(
                        services,
                        usize::from(length > gamma_length(1) as usize),
                    );
                }
                handler_save(services, member, object)?;
            }

            SaveLoadAction::SLA_LOAD_CHECK => {
                if sld.cmd() == SaveLoadType::SL_STRUCT
                    && !version_before(SaveLoadVersion::SLV_SAVELOAD_LIST_LENGTH)
                {
                    get_struct_list_length(services, 1)?;
                }
                handler_load(services, member, object, true)?;
            }

            SaveLoadAction::SLA_LOAD => {
                if sld.cmd() == SaveLoadType::SL_STRUCT
                    && !version_before(SaveLoadVersion::SLV_SAVELOAD_LIST_LENGTH)
                {
                    get_struct_list_length(services, 1)?;
                }
                handler_load(services, member, object, false)?;
            }

            SaveLoadAction::SLA_PTRS => handler_fix_pointers(services, member, object)?,

            SaveLoadAction::SLA_NULL => {}
            _ => not_reached(services),
        },

        _ => not_reached(services),
    }
    Ok(())
}

/// `SlObject`: main `SaveLoad` function for `object` and its table `slt`.
pub(super) fn object(
    services: &OpenTTDSaveLoadServices,
    object: *mut c_void,
    slt: View<'_>,
) -> Status {
    // Automatically calculate the length?
    if need_length() != NeedLength::NL_NONE {
        let length = calc_obj_length(services, object, slt)?;
        set_length(services, length);
        if need_length() == NeedLength::NL_CALCLENGTH {
            return Ok(());
        }
    }

    for member in slt.entries(services) {
        object_member(services, object, member)?;
    }
    Ok(())
}

/// `SlObject` over a Rust table: `object` is the address the table's members are relative to,
/// null for a table of globals.
pub(crate) fn sl_object(
    services: &OpenTTDSaveLoadServices,
    object: *mut c_void,
    slt: &[descriptor::SaveLoad],
) -> Status {
    self::object(services, object, View::Rust(slt))
}

#[cfg(test)]
mod tests {
    use super::super::chunks::RustChunkHandler;
    use super::super::descriptor::{SaveLoad, sleg_condsstr};
    use super::super::header::sl_table_header;
    use super::super::test_codec::{TestCodec, gamma};
    use super::super::{
        ChunkType, OpenTTDSaveLoadServices, SL_STATUS_CORRUPT, SL_STATUS_NATIVE, SaveLoadAction,
        SaveLoadType, SaveLoadVersion, Status, VarType, VarTypes, corrupt, iterate_array,
        set_array_index,
    };
    use super::sl_object;
    use crate::game_state::GameState;
    use crate::industrytype::NativeVec;
    use std::sync::Mutex;

    /// The string the probe chunk saves and loads.
    static STRING: GameState<Vec<u8>> = GameState::new(Vec::new());

    /// The inputs the encoded-fix replay saw.
    static REPLAYED: Mutex<Vec<Vec<u8>>> = Mutex::new(Vec::new());

    /// One string field, `SLE_STR` with `flags`, at `string`.
    fn table(string: *mut Vec<u8>, flags: VarTypes) -> [SaveLoad; 1] {
        [sleg_condsstr(
            b"s",
            string,
            VarTypes::SLE_STR.or(flags),
            SaveLoadVersion::SL_MIN_VERSION,
            SaveLoadVersion::SL_MAX_VERSION,
        )]
    }

    /// A table chunk of one row holding [`STRING`].
    struct Probe;
    static PROBE: Probe = Probe;
    impl RustChunkHandler for Probe {
        fn id(&self) -> u32 {
            u32::from_be_bytes(*b"TEST")
        }
        fn r#type(&self) -> ChunkType {
            ChunkType::CH_TABLE
        }
        fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
            let slt = table(STRING.get(), VarTypes(0));
            sl_table_header(services, &slt)?;
            set_array_index(0);
            sl_object(services, std::ptr::null_mut(), &slt)
        }
        fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
            let slt = sl_table_header(services, &table(STRING.get(), VarTypes(0)))?;
            if iterate_array(services)? == -1 {
                return Ok(());
            }
            sl_object(services, std::ptr::null_mut(), &slt)?;
            if iterate_array(services)? != -1 {
                return Err(corrupt("Too many TEST entries"));
            }
            Ok(())
        }
    }

    /// Load one string field from `bytes` into `string` with `flags`.
    fn load(codec: &TestCodec, string: &mut Vec<u8>, flags: VarTypes, bytes: &[u8]) -> Status {
        let services = OpenTTDSaveLoadServices {
            replay_encoded: record_replay,
            ..codec.services()
        };
        TestCodec::read_with(&services, SaveLoadAction::SLA_LOAD, bytes, |services| {
            sl_object(services, std::ptr::null_mut(), &table(string, flags))
        })
        .status
    }

    #[expect(
        unsafe_code,
        reason = "the probe's statics, in a process with one test"
    )]
    extern "C" fn record_replay(
        input: *const u8,
        length: usize,
        _: *const crate::encoded::View,
        _: *const crate::encoded::Diagnostic,
    ) -> bool {
        // SAFETY: The codec passes the input's live bytes.
        let input = unsafe { crate::game_state::ffi_slice(input, length) };
        REPLAYED.lock().unwrap().push(input.to_vec());
        true
    }

    /// A saved string is its gamma length and its bytes, and loads back unchanged.
    #[test]
    #[expect(
        unsafe_code,
        reason = "the probe's statics, in a process with one test"
    )]
    fn rust_string_saves_and_loads() {
        let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
        // SAFETY: The process runs one test; no borrow of the probe's string is live.
        unsafe { *STRING.get() = b"Hello".to_vec() };
        let (status, bytes) = codec.save(&PROBE);
        assert_eq!(status, Ok(()));
        let row = [gamma(5), b"Hello".to_vec()].concat();
        assert_eq!(bytes[bytes.len() - row.len() - 1..bytes.len() - 1], row);
        // SAFETY: As above.
        unsafe { *STRING.get() = Vec::new() };
        let loaded = codec.load(&PROBE, &bytes[4..]);
        assert_eq!(loaded.status, Ok(()));
        // SAFETY: As above.
        assert_eq!(unsafe { &*STRING.get() }, b"Hello");
        // SAFETY: As above.
        unsafe { *STRING.get() = Vec::new() };
    }

    /// The string is resized before it is read, so a stream that ends inside it leaves the
    /// new length. `StrMakeValidInPlace` replaces an unprintable character with a question
    /// mark and drops a byte that is no UTF-8 encoding.
    #[test]
    fn rust_string_resizes_before_reading_and_is_made_valid() {
        let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
        let mut string = b"x".to_vec();
        let status = load(
            &codec,
            &mut string,
            VarTypes(0),
            &[gamma(5).as_slice(), b"ab"].concat(),
        );
        assert_eq!(status, Err(SL_STATUS_CORRUPT));
        assert_eq!(string.len(), 5);
        assert_eq!(&string[..2], b"ab");

        let status = load(
            &codec,
            &mut string,
            VarTypes(0),
            &[gamma(4).as_slice(), b"a\x01b\xFF"].concat(),
        );
        assert_eq!(status, Ok(()));
        assert_eq!(string, b"a?b");
    }

    /// The Rust-owned string that [`OwnedProbe`] saves.
    static OWNED: GameState<NativeVec<u8>> = GameState::new(NativeVec::new());

    /// One field of a Rust-owned string at `string`, as the settings table describes it, or with
    /// no address the null-variable of its field.
    fn owned_table(string: Option<*mut NativeVec<u8>>) -> [SaveLoad; 1] {
        let mut slt = table(string.unwrap_or_default().cast(), VarTypes(0));
        slt[0].base.cmd = SaveLoadType::SL_RUSTSTR;
        if string.is_none() {
            slt[0].base.conv = VarType::from(VarTypes::SLE_FILE_STRING.or(VarTypes::SLE_VAR_NULL));
            slt[0].base.address_proc = None;
        }
        slt
    }

    /// [`Probe`] of [`OWNED`].
    struct OwnedProbe;
    impl RustChunkHandler for OwnedProbe {
        fn id(&self) -> u32 {
            PROBE.id()
        }
        fn r#type(&self) -> ChunkType {
            PROBE.r#type()
        }
        fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
            let slt = owned_table(Some(OWNED.get()));
            sl_table_header(services, &slt)?;
            set_array_index(0);
            sl_object(services, std::ptr::null_mut(), &slt)
        }
        fn load(&self, _: &OpenTTDSaveLoadServices) -> Status {
            unreachable!("the test loads the row itself")
        }
    }

    /// `SL_RUSTSTR` saves and loads a Rust-owned string as `SL_STDSTR` does a `std::string`: the
    /// loaded text is made valid, a stream that ends inside it leaves a string of the new length,
    /// and a null-variable's text is skipped without an address.
    #[test]
    #[expect(
        unsafe_code,
        reason = "the probe's statics, in a process with one test"
    )]
    fn an_owned_string_follows_the_std_string_codec() {
        static HANDLER: OwnedProbe = OwnedProbe;
        let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
        let read = |string: Option<&mut NativeVec<u8>>, bytes: &[u8]| {
            let slt = owned_table(string.map(std::ptr::from_mut));
            TestCodec::read_with(
                &codec.services(),
                SaveLoadAction::SLA_LOAD,
                bytes,
                |services| sl_object(services, std::ptr::null_mut(), &slt),
            )
            .status
        };

        // SAFETY: As the zeroed string below; the process runs one test, and no borrow of the
        // probe's string is live.
        unsafe { *OWNED.get() = std::mem::zeroed() };
        let (status, bytes) = codec.save(&HANDLER);
        assert_eq!(status, Ok(()));
        assert_eq!(bytes[bytes.len() - 2..bytes.len() - 1], gamma(0));
        // SAFETY: As above.
        unsafe { *OWNED.get() = NativeVec::from_vec(b"\xC2\xA0.".to_vec()) };
        let (status, bytes) = codec.save(&HANDLER);
        assert_eq!(status, Ok(()));
        let row = [gamma(3), b"\xC2\xA0.".to_vec()].concat();
        assert_eq!(bytes[bytes.len() - row.len() - 1..bytes.len() - 1], row);
        // SAFETY: As above.
        assert_eq!(unsafe { &*OWNED.get() }.as_slice(), b"\xC2\xA0.");

        // The settings' strings start as zeroes, without an address.
        // SAFETY: A vector of no elements and no capacity never uses its address.
        let mut string: NativeVec<u8> = unsafe { std::mem::zeroed() };
        assert!((&mut *string).is_empty());
        assert_eq!(
            read(Some(&mut string), &[gamma(0).as_slice()].concat()),
            Ok(())
        );
        assert!(string.is_empty());
        assert_eq!(read(Some(&mut string), &row), Ok(()));
        assert_eq!(string.as_slice(), b"\xC2\xA0.");
        let invalid = [gamma(4).as_slice(), b"a\x01b\xFF"].concat();
        assert_eq!(read(Some(&mut string), &invalid), Ok(()));
        assert_eq!(string.as_slice(), b"a?b");
        let short = [gamma(5).as_slice(), b"ab"].concat();
        assert_eq!(read(Some(&mut string), &short), Err(SL_STATUS_CORRUPT));
        assert_eq!((string.len(), &string[..2]), (5, b"ab".as_slice()));

        assert_eq!(read(None, &row), Ok(()));
    }

    /// A length the native `std::string` check refuses returns its throw before the string
    /// is resized or a byte of it read.
    #[test]
    fn rust_string_length_goes_through_the_native_check() {
        /// Refuses the fixture's decoded length, 3, alone.
        extern "C" fn refuse(length: usize) -> bool {
            length != 3
        }
        let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
        let services = OpenTTDSaveLoadServices {
            string_length_check: refuse,
            ..codec.services()
        };
        let mut string = b"x".to_vec();
        let loaded = TestCodec::read_with(
            &services,
            SaveLoadAction::SLA_LOAD,
            &[gamma(3).as_slice(), b"abc"].concat(),
            |services| {
                sl_object(
                    services,
                    std::ptr::null_mut(),
                    &table(&raw mut string, VarTypes(0)),
                )
            },
        );
        assert_eq!(loaded.status, Err(SL_STATUS_NATIVE));
        assert_eq!(loaded.unread, 3);
        assert_eq!(string, b"x");
    }

    /// An encoded negative parameter is rewritten as its 64-bit hex form before
    /// `SLV_FIX_SCC_ENCODED_NEGATIVE`, after the replay saw it, and kept from that version.
    #[test]
    fn rust_string_fixes_negative_parameters_before_their_version() {
        let compose = |parts: &[&str]| parts.concat().into_bytes();
        let c = |codepoint: u32| char::from_u32(codepoint).unwrap().to_string();
        let (encoded, separator, numeric) = (
            c(crate::control_codes::SCC_ENCODED),
            c(crate::control_codes::SCC_RECORD_SEPARATOR),
            c(crate::control_codes::SCC_ENCODED_NUMERIC),
        );
        let negative = compose(&[&encoded, "777", &separator, &numeric, "-1"]);
        let positive = compose(&[&encoded, "777", &separator, &numeric, "ffffffffffffffff"]);
        let input = [gamma(negative.len()).as_slice(), &negative].concat();
        for (version, expected) in [(352, &positive), (353, &negative)] {
            let codec = TestCodec::new(SaveLoadVersion(version));
            REPLAYED.lock().unwrap().clear();
            let mut string = Vec::new();
            let status = load(&codec, &mut string, VarTypes::SLF_ALLOW_CONTROL, &input);
            assert_eq!(status, Ok(()), "version {version}");
            assert_eq!(&string, expected, "version {version}");
            let replayed = std::mem::take(&mut *REPLAYED.lock().unwrap());
            assert_eq!(
                replayed,
                if version == 352 {
                    vec![negative.clone()]
                } else {
                    vec![]
                },
                "version {version}"
            );
        }
    }

    /// An `SLF_ALLOW_CONTROL` string before `SLV_169` gets the old encoded fix: the old
    /// string code becomes `SCC_ENCODED`, after the native replay saw the bytes as read.
    #[test]
    fn rust_string_gets_the_encoded_fix() {
        let codec = TestCodec::new(SaveLoadVersion(168));
        REPLAYED.lock().unwrap().clear();
        let input = "\u{E028}777".as_bytes();
        let mut string = Vec::new();
        let status = load(
            &codec,
            &mut string,
            VarTypes::SLF_ALLOW_CONTROL,
            &[gamma(input.len()).as_slice(), input].concat(),
        );
        assert_eq!(status, Ok(()));
        assert_eq!(string, "\u{E000}777".as_bytes());
        let replayed = std::mem::take(&mut *REPLAYED.lock().unwrap());
        assert_eq!(replayed.first().map(Vec::as_slice), Some(input));
    }
}
