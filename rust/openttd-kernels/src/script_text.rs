/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Class that handles all text related functions (`script/api/script_text.cpp`): the
//! parameters of a `ScriptText` and their encoding into an `EncodedString`.
//!
//! [`ScriptTextOwner`] owns a text's string and parameter tree. The native `ScriptText`, which the
//! Squirrel VM creates and reference-counts, holds one pointer to its owner from the
//! constructor, where the string is set, to its destructor, which frees it. The native
//! methods that read the Squirrel stack (the constructor, `_SetParam`, `SetParam`,
//! `AddParam`, `_set`, `SetPadParameterCount`) stay native and store through the exports
//! below. A parameter that is a text holds a counted reference to the child's native object,
//! through `script_object`'s shared binding, and the child's owner, which lives as long as
//! that reference does.
//!
//! Contract: every entry runs with the game-state mutex held, on a live owner. A store takes
//! its old value out of the vector and ends that borrow before releasing it: `Release` can
//! delete the old child, whose destructor frees its owner and releases its own parameters.
//! The encoder holds shared borrows of the tree while it writes the script log; the log's
//! window invalidation cannot reach a text.
//!
//! [`TextInput`] is what a wrapper hands Rust for its `Text *`: the raw bytes of a `RawText`,
//! the owner of a `ScriptText`, or nothing for a null pointer. [`encode`] dispatches on it.

use crate::control_codes::{
    SCC_ENCODED, SCC_ENCODED_NUMERIC, SCC_ENCODED_STRING, SCC_RECORD_SEPARATOR,
};
use crate::game_state::GameState;
use crate::game_text::{self, GameStrings, ParamType, StringParam};
use crate::news_func::Sink;
use crate::script_host::ScriptObject;
use crate::script_log;
use crate::script_object::{self, FatalError};
use crate::services::ByteSpan;
use crate::string_type::{StringValidationSetting, StringValidationSettings};
use crate::string_validation;
use crate::strings_type::{EncodedBytes, EncodedString, StringIndexInTab, StringParameterData};
use std::ffi::c_void;

/// `ScriptText::Param`: a parameter of a text.
#[derive(Debug)]
enum Param {
    /// `std::monostate`: no value.
    None,
    /// `SQInteger`.
    Integer(i64),
    /// `std::string`.
    String(Vec<u8>),
    /// `ScriptTextRef`.
    Text(TextRef),
}

/// `ScriptTextRef`: a counted reference to a child text. It holds one reference to the
/// child's native object, which keeps the child's owner alive, and releases it when dropped.
#[derive(Debug)]
struct TextRef {
    /// The child's native object, whose count this reference holds.
    object: *mut ScriptObject,
    /// The child's owner.
    owner: *const ScriptTextOwner,
}

impl TextRef {
    /// `ScriptTextRef(value)`: take a reference to `object`.
    fn new(object: *mut ScriptObject, owner: *const ScriptTextOwner) -> Self {
        script_object::add_ref(object);
        Self { object, owner }
    }

    /// The child's owner.
    #[expect(
        unsafe_code,
        reason = "the child's owner, which this reference keeps alive"
    )]
    fn text(&self) -> &ScriptTextOwner {
        // SAFETY: The module's contract: the reference keeps the child's native object, and
        // so its owner, alive.
        unsafe { &*self.owner }
    }
}

impl Drop for TextRef {
    /// `~ScriptObjectRef`: release the reference.
    fn drop(&mut self) {
        script_object::release(self.object);
    }
}

/// The owner of a `ScriptText`: its string and its parameters.
#[derive(Debug)]
pub struct ScriptTextOwner {
    /// `ScriptText::string`.
    string: StringIndexInTab,
    /// `ScriptText::param`.
    param: Vec<Param>,
}

/// `ScriptText::pad_parameter_count`: pad parameters for relaxed string validation.
static PAD_PARAMETER_COUNT: GameState<i32> = GameState::new(0);

/// `ScriptText::pad_parameter_count`.
#[expect(unsafe_code, reason = "the process-wide count")]
fn pad_parameter_count() -> i32 {
    // SAFETY: The module's contract: entries are serialized.
    unsafe { *PAD_PARAMETER_COUNT.get() }
}

/// `ScriptText::pad_parameter_count = count`.
#[expect(unsafe_code, reason = "the process-wide count")]
fn set_pad_parameter_count(count: i32) {
    // SAFETY: The module's contract: entries are serialized.
    unsafe { *PAD_PARAMETER_COUNT.get() = count };
}

impl ScriptTextOwner {
    /// A text of `string` without parameters.
    fn new(string: StringIndexInTab) -> Self {
        Self {
            string,
            param: Vec::new(),
        }
    }

    /// `_SetParam`'s resize: `if (static_cast<size_t>(parameter) >= std::size(this->param))
    /// this->param.resize(parameter + 1)`.
    #[expect(
        clippy::cast_sign_loss,
        reason = "_SetParam's static_cast<size_t>(parameter) and resize(parameter + 1)"
    )]
    fn grow(&mut self, parameter: i32) {
        if parameter as usize >= self.param.len() {
            self.param
                .resize_with(parameter.wrapping_add(1) as usize, || Param::None);
        }
    }

    /// `this->param[parameter] = value`, returning the old value for its release.
    #[expect(clippy::cast_sign_loss, reason = "_SetParam's this->param[parameter]")]
    fn store(&mut self, parameter: i32, value: Param) -> Param {
        std::mem::replace(&mut self.param[parameter as usize], value)
    }
}

/// `this->param[parameter] = value` on the owner at `owner`: the borrow of the owner ends
/// before the old value is released.
///
/// # Safety
/// The module's contract: `owner` is live.
#[expect(unsafe_code, reason = "stores through the owner the native text holds")]
unsafe fn store(owner: *mut ScriptTextOwner, parameter: i32, value: Param) {
    // SAFETY: The caller's contract; the borrow ends with the store.
    let old = unsafe { (*owner).store(parameter, value) };
    drop(old);
}

/// `ScriptText::_FillParamList`'s `ParamCheck`: a parameter in the flattened list, with
/// whether it was encoded and the command it was first encoded for.
struct ParamCheck<'a> {
    /// The string whose parameter this is.
    owner: StringIndexInTab,
    /// The index of the parameter in its string.
    idx: i32,
    /// The parameter; `None` is the padding's shared empty parameter.
    param: Option<&'a Param>,
    /// Whether the parameter has been encoded.
    used: bool,
    /// The command the parameter was first asked for.
    cmd: &'static [u8],
}

impl<'a> ParamCheck<'a> {
    fn new(owner: StringIndexInTab, idx: i32, param: Option<&'a Param>) -> Self {
        Self {
            owner,
            idx,
            param,
            used: false,
            cmd: b"",
        }
    }

    /// The parameter, the padding's being empty.
    fn param(&self) -> &'a Param {
        self.param.unwrap_or(&Param::None)
    }

    /// `ParamCheck::Encode`: write the parameter, once.
    fn encode(&mut self, builder: &mut EncodedBytes, cmd: &'static [u8]) {
        if self.cmd.is_empty() {
            self.cmd = cmd;
        }
        if self.used {
            return;
        }

        put_utf8(builder, SCC_RECORD_SEPARATOR);
        match self.param() {
            Param::None => {}
            Param::String(value) => {
                put_utf8(builder, SCC_ENCODED_STRING);
                string_validation::make_valid_into(value, ENCODE_SETTINGS, |bytes| {
                    builder.extend_from_slice(bytes);
                });
            }
            Param::Integer(value) => {
                put_utf8(builder, SCC_ENCODED_NUMERIC);
                /* Sign-extend the value, then store as unsigned */
                put_hex(builder, value.cast_unsigned());
            }
            Param::Text(value) => {
                put_utf8(builder, SCC_ENCODED);
                put_hex(builder, u64::from(value.text().string.base()));
            }
        }
        self.used = true;
    }
}

/// The settings `ParamCheck::Encode` validates a string parameter with.
const ENCODE_SETTINGS: StringValidationSettings =
    StringValidationSettings::from_element(StringValidationSetting::ReplaceWithQuestionMark)
        .with(StringValidationSettings::from_element(
            StringValidationSetting::AllowNewline,
        ))
        .with(StringValidationSettings::from_element(
            StringValidationSetting::ReplaceTabCrNlWithSpace,
        ));

/// `StringBuilder::PutUtf8`.
fn put_utf8(builder: &mut EncodedBytes, codepoint: u32) {
    let encoded = crate::utf8::encode(codepoint);
    builder.extend_from_slice(&encoded.bytes[..encoded.length]);
}

/// `StringBuilder::PutIntegerBase(value, 16)`: lower-case hex digits without padding.
fn put_hex(builder: &mut EncodedBytes, value: u64) {
    let formatted = crate::builder::integer(value, false, 16);
    builder.extend_from_slice(&formatted.bytes[..formatted.length]);
}

/// A message of the encoder, built as the original's `fmt::format` builds it.
struct Message(Vec<u8>);
impl Message {
    fn new() -> Self {
        Self(Vec::new())
    }
    fn bytes(mut self, bytes: &[u8]) -> Self {
        self.0.extend_from_slice(bytes);
        self
    }
    fn number(mut self, value: i32) -> Self {
        self.0.extend_from_slice(value.to_string().as_bytes());
        self
    }
}

/// What a parameter's encoding left: the original's `throw 1` and `throw
/// Script_FatalError`, the one caught per parameter, the other leaving the encoder.
enum Thrown {
    /// `throw nb`.
    Count(i32),
    /// `throw Script_FatalError(message)`.
    Fatal(FatalError),
}

/// Whether a parameter's arm ran to its end or took the original's `continue`.
enum Flow {
    /// `param_count += cur_param.consumes` follows.
    Done,
    /// `continue`: the arm has counted.
    Continue,
}

impl ScriptTextOwner {
    /// `static_cast<int>(std::size(this->param))`.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        reason = "_FillParamList's static_cast<int>(std::size(this->param))"
    )]
    fn param_count(&self) -> i32 {
        self.param.len() as i32
    }

    /// `ScriptText::_FillParamList`: the depth-first list of every parameter of this text and
    /// the texts it holds, padded at the top level.
    fn fill_param_list<'a>(
        &'a self,
        strings: &GameStrings,
        params: &mut Vec<ParamCheck<'a>>,
        seen_texts: &mut Vec<*const Self>,
    ) -> Result<(), FatalError> {
        if seen_texts.contains(&std::ptr::from_ref(self)) {
            return Err(FatalError(
                Message::new()
                    .bytes(strings.name(self.string))
                    .bytes(b": Circular reference detected")
                    .0,
            ));
        }
        seen_texts.push(self);

        for (idx, p) in (0..).zip(&self.param) {
            params.push(ParamCheck::new(self.string, idx, Some(p)));
            let Param::Text(text) = p else { continue };
            text.text().fill_param_list(strings, params, seen_texts)?;
        }

        seen_texts.pop();

        /* Fill with dummy parameters to match old FormatString() compatibility behaviour. */
        let pad_parameter_count = pad_parameter_count();
        if seen_texts.is_empty() && pad_parameter_count > 0 {
            for idx in self.param_count()..pad_parameter_count {
                params.push(ParamCheck::new(
                    StringIndexInTab::from_base(u32::MAX),
                    idx,
                    None,
                ));
            }
        }
        Ok(())
    }

    /// `ScriptText::_GetEncodedText`: encode this text's string and the parameters its
    /// commands consume from `args`.
    fn encode_into(
        &self,
        strings: &GameStrings,
        builder: &mut EncodedBytes,
        param_count: &mut i32,
        args: &mut [ParamCheck<'_>],
        first: bool,
    ) -> Result<(), FatalError> {
        let name = strings.name(self.string);

        if first {
            put_utf8(builder, SCC_ENCODED);
            put_hex(builder, u64::from(self.string.base()));
        }

        let params = strings.params(self.string);

        let mut cx = Encoding {
            strings,
            string: self.string,
            name,
            builder,
            param_count,
            args,
            idx: 0,
        };
        for cur_param in params {
            match cx.encode_param(cur_param) {
                Ok(Flow::Done) => *cx.param_count += i32::from(cur_param.consumes),
                Ok(Flow::Continue) => {}
                Err(Thrown::Count(nb)) => {
                    *cx.param_count += nb;
                    script_log::warning(
                        &Message::new()
                            .bytes(name)
                            .bytes(b"(")
                            .number(*cx.param_count)
                            .bytes(b"): Invalid parameter")
                            .0,
                    );
                }
                Err(Thrown::Fatal(error)) => return Err(error),
            }
        }
        Ok(())
    }
}

/// An `int` converted to `size_t`, as `skip_args(cur_param.consumes - 1)` converts it.
#[expect(
    clippy::cast_sign_loss,
    reason = "skip_args(cur_param.consumes - 1) converts the int to size_t"
)]
fn size_t(value: i32) -> usize {
    value as usize
}

/// The locals of one `_GetEncodedText` call.
struct Encoding<'b, 'p> {
    /// The game strings of this encoding.
    strings: &'b GameStrings,
    /// `this->string`.
    string: StringIndexInTab,
    /// `GetGameStringName(this->string)`.
    name: &'b [u8],
    /// The output.
    builder: &'b mut EncodedBytes,
    /// The caller's parameter count.
    param_count: &'b mut i32,
    /// The parameters this text may consume.
    args: &'b mut [ParamCheck<'p>],
    /// The next of `args`.
    idx: usize,
}

impl Encoding<'_, '_> {
    /// `name(param_count + 1)`, the start of each message.
    fn at(&self, offset: i32) -> Message {
        Message::new()
            .bytes(self.name)
            .bytes(b"(")
            .number(*self.param_count + offset + 1)
            .bytes(b")")
    }

    /// `get_next_arg`: the index of the next parameter in `args`, warning when it belongs to
    /// another string.
    fn get_next_arg(&mut self) -> Result<usize, FatalError> {
        if self.idx >= self.args.len() {
            return Err(FatalError(self.at(0).bytes(b": Not enough parameters").0));
        }
        let pc = self.idx;
        self.idx += 1;
        let (owner, idx) = (self.args[pc].owner, self.args[pc].idx);
        if owner != self.string {
            script_log::warning(
                &self
                    .at(0)
                    .bytes(b": Consumes ")
                    .bytes(self.strings.name(owner))
                    .bytes(b"(")
                    .number(idx + 1)
                    .bytes(b")")
                    .0,
            );
        }
        Ok(pc)
    }

    /// `skip_args`.
    fn skip_args(&mut self, nb: usize) {
        self.idx = self.idx.wrapping_add(nb);
    }

    /// One parameter of the string: the body of the original's `try`.
    fn encode_param(&mut self, cur_param: &StringParam) -> Result<Flow, Thrown> {
        let cmd = cur_param.cmd;
        let consumes = i32::from(cur_param.consumes);
        match cur_param.r#type {
            ParamType::UNUSED => self.skip_args(usize::from(cur_param.consumes)),

            ParamType::RAW_STRING => {
                let p = self.get_next_arg().map_err(Thrown::Fatal)?;
                let p = &mut self.args[p];
                p.encode(self.builder, cmd);
                if p.cmd != cmd {
                    return Err(Thrown::Count(1));
                }
                if !matches!(p.param(), Param::String(_)) {
                    script_log::error(&self.expects(cmd, b"} expects a raw string").0);
                }
            }

            ParamType::STRING => {
                let p = self.get_next_arg().map_err(Thrown::Fatal)?;
                let p = &mut self.args[p];
                p.encode(self.builder, cmd);
                if p.cmd != cmd {
                    return Err(Thrown::Count(1));
                }
                let Param::Text(reference) = p.param() else {
                    script_log::error(&self.expects(cmd, b"} expects a GSText").0);
                    *self.param_count += 1;
                    return Ok(Flow::Continue);
                };
                let mut count = 0;
                let child = reference.text();
                child
                    .encode_into(
                        self.strings,
                        self.builder,
                        &mut count,
                        &mut self.args[self.idx..],
                        false,
                    )
                    .map_err(Thrown::Fatal)?;
                count += 1;
                if count != consumes {
                    script_log::warning(
                        &self
                            .expects(cmd, b"} expects ")
                            .number(consumes - 1)
                            .bytes(b" to be consumed, but ")
                            .bytes(self.strings.name(child.string))
                            .bytes(b" consumes ")
                            .number(count - 1)
                            .0,
                    );
                    /* Fill missing params if needed. */
                    for _ in count..consumes {
                        put_utf8(self.builder, SCC_RECORD_SEPARATOR);
                    }
                }
                self.skip_args(size_t(consumes - 1));
            }

            _ => {
                for i in 0..consumes {
                    let p = self.get_next_arg().map_err(Thrown::Fatal)?;
                    let p = &mut self.args[p];
                    p.encode(self.builder, if i == 0 { cmd } else { b"" });
                    if i == 0 && p.cmd != cmd {
                        return Err(Thrown::Count(1));
                    }
                    if !matches!(p.param(), Param::Integer(_)) {
                        script_log::error(
                            &self
                                .at(i)
                                .bytes(b": {")
                                .bytes(cmd)
                                .bytes(b"} expects an integer")
                                .0,
                        );
                    }
                }
            }
        }
        Ok(Flow::Done)
    }

    /// `name(param_count + 1): {cmd` and the rest of an expectation.
    fn expects(&self, cmd: &[u8], rest: &[u8]) -> Message {
        self.at(0).bytes(b": {").bytes(cmd).bytes(rest)
    }
}

/// `ScriptText::GetEncodedText`: the encoded string of `text` and its parameters, or the
/// fatal error the original throws. Log lines written before a fatal error stay written.
pub(crate) fn get_encoded_text(text: &ScriptTextOwner) -> Result<EncodedString, FatalError> {
    game_text::with_current(|strings| {
        let mut seen_texts = Vec::new();
        let mut params = Vec::new();
        let mut param_count = 0;
        let mut result = EncodedBytes::default();
        text.fill_param_list(strings, &mut params, &mut seen_texts)?;
        text.encode_into(strings, &mut result, &mut param_count, &mut params, true)?;
        Ok(EncodedString::from_encoded(result))
    })
}

crate::abi::shared_records! {
    fn abi_record;
    /// A wrapper's `Text *` as `Text::GetTextInput` gives it: the bytes of a `RawText`, the
    /// owner of a `ScriptText`, or neither (both null) for a null pointer.
    "OpenTTDScriptTextInput" ["script_text"] => pub struct TextInput {
        /// `RawText::text`, live for the wrapper's call; its data is never null.
        pub raw: ByteSpan => "OpenTTDByteSpan",
        /// The `ScriptText`'s owner ([`ScriptTextOwner`]), or null.
        pub owner: *const std::ffi::c_void,
    }
}

impl TextInput {
    /// `text == nullptr`.
    pub(crate) fn is_null(&self) -> bool {
        self.owner.is_null() && self.raw.data.is_null()
    }
}

/// `text->GetEncodedText()` of a non-null `Text *`: `RawText`'s `GetEncodedString` or
/// [`get_encoded_text`].
#[expect(unsafe_code, reason = "the text the wrapper's caller holds")]
pub(crate) fn encode(text: &TextInput) -> Result<EncodedString, FatalError> {
    if text.owner.is_null() {
        // SAFETY: The wrapper's `ScriptObjectRef` keeps the `RawText` alive for the call.
        let raw = unsafe { crate::game_state::ffi_slice(text.raw.data, text.raw.size) };
        return Ok(crate::strings_func::get_encoded_string(
            crate::table::strings::STR_JUST_RAW_STRING,
            &[StringParameterData::String(raw)],
        ));
    }
    // SAFETY: As above, for the `ScriptText` that holds the owner.
    get_encoded_text(unsafe { &*text.owner.cast::<ScriptTextOwner>() })
}

/// `text != nullptr ? text->GetEncodedText() : EncodedString{}`: an optional text's
/// encoding, empty for a null pointer.
pub(crate) fn encode_optional(text: &TextInput) -> Result<EncodedString, FatalError> {
    if text.is_null() {
        Ok(EncodedString::default())
    } else {
        encode(text)
    }
}

/// `new ScriptText`'s owner, in the constructor where the string is set.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_text_new(string: u32) -> *mut ScriptTextOwner {
    Box::into_raw(Box::new(ScriptTextOwner::new(StringIndexInTab::from_base(
        string,
    ))))
}

/// `~ScriptText`: free the owner, releasing its parameters in index order.
///
/// # Safety
/// `owner` came from [`openttd_rust_script_text_new`] and is not used again.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_text_free(owner: *mut ScriptTextOwner) {
    // SAFETY: This function's contract.
    drop(unsafe { Box::from_raw(owner) });
}

/// `_SetParam`'s resize before its `switch`.
///
/// # Safety
/// The module's contract: `owner` is live.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_text_grow(
    owner: *mut ScriptTextOwner,
    parameter: i32,
) {
    // SAFETY: This function's contract; the borrow ends with the resize.
    unsafe { (*owner).grow(parameter) };
}

/// `_SetParam`'s `OT_NULL` arm: `this->param[parameter] = {}`.
///
/// # Safety
/// The module's contract: `owner` is live and holds the parameter.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_text_set_null(
    owner: *mut ScriptTextOwner,
    parameter: i32,
) {
    // SAFETY: This function's contract.
    unsafe { store(owner, parameter, Param::None) };
}

/// `_SetParam`'s `OT_INTEGER` arm: `this->param[parameter] = value`.
///
/// # Safety
/// As [`openttd_rust_script_text_set_null`].
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_text_set_integer(
    owner: *mut ScriptTextOwner,
    parameter: i32,
    value: i64,
) {
    // SAFETY: This function's contract.
    unsafe { store(owner, parameter, Param::Integer(value)) };
}

/// `_SetParam`'s `OT_STRING` arm: `this->param[parameter] = StrMakeValid(view)`.
///
/// # Safety
/// As [`openttd_rust_script_text_set_null`]; `view` is readable for the call.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_text_set_string(
    owner: *mut ScriptTextOwner,
    parameter: i32,
    view: ByteSpan,
) {
    // SAFETY: This function's contract.
    let view = unsafe { crate::game_state::ffi_slice(view.data, view.size) };
    let value = string_validation::str_make_valid(view);
    // SAFETY: This function's contract.
    unsafe { store(owner, parameter, Param::String(value)) };
}

/// `_SetParam`'s `OT_INSTANCE` arm: `this->param[parameter] = ScriptTextRef(value)`, the new
/// reference taken before the store and the old one released after it.
///
/// # Safety
/// As [`openttd_rust_script_text_set_null`]; `value` is the live native text that holds
/// `value_owner`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_text_set_text(
    owner: *mut ScriptTextOwner,
    parameter: i32,
    value: *mut ScriptObject,
    value_owner: *const ScriptTextOwner,
) {
    let reference = TextRef::new(value, value_owner);
    // SAFETY: This function's contract.
    unsafe { store(owner, parameter, Param::Text(reference)) };
}

/// `std::size(this->param)`, for `AddParam`.
///
/// # Safety
/// The module's contract: `owner` is live.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_text_param_count(
    owner: *const ScriptTextOwner,
) -> usize {
    // SAFETY: This function's contract.
    unsafe { (*owner).param.len() }
}

/// `SetPadParameterCount`'s stores to `ScriptText::pad_parameter_count`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_text_set_pad_parameter_count(count: i32) {
    set_pad_parameter_count(count);
}

/// `ScriptText::GetEncodedText` for its native callers: 1 with the encoded string written to
/// `sink`, or 0 with the fatal error's message written there, for the caller to throw.
///
/// # Safety
/// The module's contract: `owner` is live; `sink` appends to `target` during the call.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_text_get_encoded_text(
    owner: *const ScriptTextOwner,
    sink: Sink,
    target: *mut c_void,
) -> u8 {
    // SAFETY: This function's contract.
    match get_encoded_text(unsafe { &*owner }) {
        Ok(encoded) => {
            let bytes = encoded.as_bytes();
            sink(target, bytes.as_ptr(), bytes.len());
            1
        }
        Err(FatalError(message)) => {
            sink(target, message.as_ptr(), message.len());
            0
        }
    }
}

#[cfg(test)]
mod tests;
