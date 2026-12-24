/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `company_manager_face.h` and the face functions of `company_cmd.cpp`: the face variables'
//! bit helpers, the face styles and the face codes.
//!
//! The styles are the constant table `table/company_face.rs`, whose variables and labels live
//! for the process: a face and every copy of it, in either language, may keep a view of its
//! label. A face an entry takes is live and borrowed for that synchronous call, and nothing
//! here calls out while it is.
use crate::bitmath_func::{SetBitIterator, gb, has_bit, sb};
use crate::company_type::CompanyManagerFace;
use crate::consumer::{find, find_char_not_in};
use crate::gfx_type::SpriteID;
use crate::random_func::Randomizer;
use crate::services::ByteSpan;
use crate::services_assert::native_assert;
use crate::strings_type::StringID;
use crate::table::company_face::ORIGINAL_FACES;
use openttd_core::byte_strings::WHITESPACE_NO_NEWLINE;

/// `FaceVarType`, retaining every underlying byte.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FaceVarType(u8);

#[allow(
    non_upper_case_globals,
    reason = "The `FaceVarType` enumerators' names."
)]
impl FaceVarType {
    /// Native `FaceVarType::Sprite`.
    pub const Sprite: Self = Self(0);
    /// Native `FaceVarType::Palette`.
    pub const Palette: Self = Self(1);
    /// Native `FaceVarType::Toggle`.
    pub const Toggle: Self = Self(2);
}

crate::abi::shared_records! {
    fn abi_record;
    /// The `std::pair<uint64_t, uint64_t>` alternative of a toggle variable's `data`.
    #[derive(Clone, Copy, Debug)]
    "OpenTTDFaceVarToggle" ["company_face"] => pub struct FaceVarToggle {
        /// The variables a cleared toggle bit makes inactive.
        pub off: u64,
        /// The variables a set toggle bit makes inactive.
        pub on: u64,
    }
    /// `FaceVar::data`: a member for each alternative of the original's variant, of which the
    /// variable's `type` selects one; the others are zero.
    #[derive(Clone, Copy, Debug)]
    "OpenTTDFaceVarData" ["company_face"] => pub struct FaceVarData {
        /// `FaceVarType::Sprite`: the first sprite.
        pub first_sprite: SpriteID => "SpriteID",
        /// `FaceVarType::Palette`: the variables the palette affects.
        pub affected_vars: u64,
        /// `FaceVarType::Toggle`: the variables the toggle makes inactive.
        pub toggle: FaceVarToggle,
    }
    /// Information about the valid values of `CompanyManagerFace` bitgroups as well as the
    /// sprites to draw.
    #[derive(Clone, Copy, Debug)]
    "FaceVar" ["company_face"] => pub struct FaceVar {
        /// Which alternative of `data` the variable uses.
        pub r#type: FaceVarType => "FaceVarType",
        /// Position in UI.
        pub position: u8,
        /// Offset in bits into the `CompanyManagerFace`.
        pub offset: u8,
        /// Number of bits used in the `CompanyManagerFace`.
        pub length: u8,
        /// The number of valid values.
        pub valid_values: u8,
        /// The sprite, palette or toggle data.
        pub data: FaceVarData,
        /// Name of the variable in the UI, `STR_NULL` for one it does not show.
        pub name: StringID => "StringID",
    }
    /// `FaceVars`, a `std::span<const FaceVar>` of a style in the constant table.
    #[derive(Clone, Copy, Debug)]
    "OpenTTDFaceVars" ["company_face"] => pub struct FaceVars {
        /// The first variable.
        pub data: *const FaceVar,
        /// The number of variables.
        pub size: usize,
    }
}

impl FaceVars {
    /// The span over `vars`.
    fn of(vars: &'static [FaceVar]) -> Self {
        Self {
            data: vars.as_ptr(),
            size: vars.len(),
        }
    }
    /// The variables.
    #[expect(unsafe_code, reason = "a slice over a style of the constant table")]
    fn vars(self) -> &'static [FaceVar] {
        // SAFETY: Native code passes back a span `openttd_rust_face_vars` returned, or an
        // empty one.
        unsafe { crate::game_state::ffi_slice(self.data, self.size) }
    }
}

/// A face style's label and variables.
pub(crate) struct FaceSpec {
    /// The label a face code and a save name the style by.
    pub(crate) label: &'static [u8],
    /// The style's variables.
    pub(crate) face_vars: &'static [FaceVar],
}

/// `GetNumCompanyManagerFaceStyles`: the number of company manager face styles.
#[expect(
    clippy::cast_possible_truncation,
    reason = "`static_cast<uint>` of the `size_t` count, which is four"
)]
pub(crate) fn get_num_company_manager_face_styles() -> u32 {
    ORIGINAL_FACES.len() as u32
}

/// `GetCompanyManagerFaceSpec`: the definition of the company manager face style
/// `style_index`, or `None` for an unknown one.
pub(crate) fn get_company_manager_face_spec(style_index: u32) -> Option<&'static FaceSpec> {
    ORIGINAL_FACES.get(style_index as usize)
}

/// `FindCompanyManagerFaceLabel`: the index of the company manager face style `label` names.
pub(crate) fn find_company_manager_face_label(label: &[u8]) -> Option<u32> {
    (0..)
        .zip(&ORIGINAL_FACES)
        .find_map(|(style, spec)| (spec.label == label).then_some(style))
}

/// `GetCompanyManagerFaceVars`: the face variables of a face style, none for an unknown one.
pub(crate) fn get_company_manager_face_vars(style: u32) -> &'static [FaceVar] {
    get_company_manager_face_spec(style).map_or(&[], |spec| spec.face_vars)
}

impl FaceVar {
    /// Gets the company manager's face bits. Returns the requested bits.
    fn get_bits(&self, cmf: &CompanyManagerFace) -> u32 {
        gb(cmf.bits, self.offset, self.length)
    }

    /// Sets the company manager's face bits to `val`.
    pub(crate) fn set_bits(&self, cmf: &mut CompanyManagerFace, val: u32) {
        sb(&mut cmf.bits, self.offset, self.length, val);
    }

    /// Increase/Decrease the company manager's face variable by the given amount. The value
    /// wraps around to stay in the valid range.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "`FaceVar::ChangeBits` holds the value in an `int8_t`, narrowing each `int` result, and `SetBits` converts it to its `uint` parameter."
    )]
    fn change_bits(&self, cmf: &mut CompanyManagerFace, amount: i8) {
        let mut val = (self.get_bits(cmf) as i8).wrapping_add(amount); // the new value for the cmfv

        // scales the new value to the correct scope
        while val < 0 {
            val = (i32::from(val) + i32::from(self.valid_values)) as i8;
        }
        val = (i32::from(val) % i32::from(self.valid_values)) as i8;

        self.set_bits(cmf, val as u32); // save the new value
    }

    /// Checks whether the company manager's face bits have a valid range. Returns true if and
    /// only if the bits are valid.
    fn is_valid(&self, cmf: &CompanyManagerFace) -> bool {
        self.get_bits(cmf) < u32::from(self.valid_values)
    }

    /// Scales a company manager's face bits variable to the correct scope.
    /// Precondition: `val < (1U << length)`, i.e. `val` has a value of 0..2^(bits used for this
    /// variable)-1. Returns the scaled value.
    pub(crate) fn scale_bits(&self, val: u32) -> u32 {
        native_assert!(val < 1u32.wrapping_shl(u32::from(self.length)));
        val.wrapping_mul(u32::from(self.valid_values))
            .wrapping_shr(u32::from(self.length))
    }
}

/// Get a bitmask of currently active face variables.
/// Face variables can be inactive due to toggles in the face variables.
/// Returns the currently active face variables for the face.
fn get_active_face_vars(cmf: &CompanyManagerFace, vars: &[FaceVar]) -> u64 {
    let mut active_vars = (1u64 << vars.len()) - 1;

    for var in vars {
        if var.r#type != FaceVarType::Toggle {
            continue;
        }
        let FaceVarToggle { off, on } = var.data.toggle;
        active_vars &= !if has_bit(cmf.bits, var.offset) {
            on
        } else {
            off
        };
    }

    active_vars
}

/// The currently active ones of `vars`, in order.
fn active_vars(
    cmf: &CompanyManagerFace,
    vars: &'static [FaceVar],
) -> impl Iterator<Item = &'static FaceVar> + use<> {
    SetBitIterator::new(get_active_face_vars(cmf, vars)).map(|var| &vars[usize::from(var)])
}

/// Checks whether a company manager's face is a valid encoding. Unused bits are not
/// enforced to be 0. Returns true if and only if the face is valid.
pub(crate) fn is_valid_company_manager_face(cmf: &CompanyManagerFace) -> bool {
    if cmf.style >= get_num_company_manager_face_styles() {
        return false;
    }

    // Test if each enabled part is valid.
    active_vars(cmf, get_company_manager_face_vars(cmf.style)).all(|var| var.is_valid(cmf))
}

/// Scales all company manager's face bits to the correct scope. `cmf` is the company
/// manager's face to write the bits to.
fn scale_all_company_manager_face_bits(cmf: &mut CompanyManagerFace, vars: &'static [FaceVar]) {
    for var in active_vars(cmf, vars) {
        var.change_bits(cmf, 0);
    }
}

/// Make a random new face without changing the face style. `cmf` is the company manager's
/// face to write the bits to, `vars` the face variables and `randomizer` the source of
/// random to use for creating the manager face.
fn randomise_company_manager_face_bits(
    cmf: &mut CompanyManagerFace,
    vars: &'static [FaceVar],
    randomizer: &mut Randomizer,
) {
    cmf.bits = randomizer.next();
    scale_all_company_manager_face_bits(cmf, vars);
}

/// Set a company face style. Changes both the style index and the label.
pub(crate) fn set_company_manager_face_style(cmf: &mut CompanyManagerFace, style: u32) {
    let spec = get_company_manager_face_spec(style);
    native_assert!(spec.is_some());

    cmf.style = style;
    cmf.style_label = ByteSpan::of(spec.expect("a face style in the table").label);
}

/// Completely randomise a company manager face, including style.
/// Note: the randomizer passed should be appropriate for server-side or client-side usage.
pub(crate) fn randomise_company_manager_face(
    cmf: &mut CompanyManagerFace,
    randomizer: &mut Randomizer,
) {
    let style = randomizer.next_limited(get_num_company_manager_face_styles());
    set_company_manager_face_style(cmf, style);
    randomise_company_manager_face_bits(cmf, get_company_manager_face_vars(cmf.style), randomizer);
}

/// Mask company manager face bits to ensure they are all within range.
/// Note: does not update the `CompanyManagerFace` itself. Unused bits are cleared.
/// Returns the masked face bits.
fn mask_company_manager_face_bits(cmf: &CompanyManagerFace, vars: &'static [FaceVar]) -> u32 {
    let mut face = CompanyManagerFace::default();

    for var in active_vars(cmf, vars) {
        var.set_bits(&mut face, var.get_bits(cmf));
    }

    face.bits
}

/// `consumer.TryReadIntegerBase<uint32_t>(10, true)`: the value and the bytes after it.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a parse of width 32 returns a zero-extended `uint32_t`"
)]
fn read_clamped(src: &[u8]) -> Option<(u32, &[u8])> {
    let result = crate::integer::parse(src, 10, 32, false, true);
    (result.length > 0).then(|| (result.value_bits as u32, &src[result.length..]))
}

/// `SkipUntilCharNotIn(WHITESPACE_NO_NEWLINE)`: the bytes from the first that is no blank.
fn skip_blanks(src: &[u8]) -> &[u8] {
    src.get(find_char_not_in(src, WHITESPACE_NO_NEWLINE)..)
        .unwrap_or(&[])
}

/// Parse a face code into a company manager face, or `None` if it could not be parsed.
pub(crate) fn parse_company_manager_face_code(str: &[u8]) -> Option<CompanyManagerFace> {
    if str.is_empty() {
        return None;
    }

    let mut cmf = CompanyManagerFace::default();
    let colon = find(str, b":");
    if colon == usize::MAX {
        /* No ':' included, treat as numeric-only. This allows old-style codes to be entered. */
        // `ParseInteger(str, 10, true)`, which allows blanks around the number.
        let (bits, rest) = read_clamped(skip_blanks(str))?;
        if !skip_blanks(rest).is_empty() {
            return None;
        }

        /* Old codes use bits 0..1 to represent face style. These map directly to the default face styles. */
        set_company_manager_face_style(&mut cmf, gb(bits, 0, 2));
        cmf.bits = bits;
    } else {
        let label = &str[..colon];

        /* Read numeric part and ensure it's valid. */
        let (bits, rest) = read_clamped(&str[colon + 1..])?;
        if !rest.is_empty() {
            return None;
        }

        /* Ensure style label is valid. */
        let style = find_company_manager_face_label(label)?;

        set_company_manager_face_style(&mut cmf, style);
        cmf.bits = bits;
    }

    /* Force the face bits to be valid. */
    let vars = get_company_manager_face_vars(cmf.style);
    scale_all_company_manager_face_bits(&mut cmf, vars);
    cmf.bits = mask_company_manager_face_bits(&cmf, vars);

    Some(cmf)
}

/// `FaceVar::GetBits`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
pub extern "C" fn openttd_rust_face_get_bits(var: &FaceVar, cmf: &CompanyManagerFace) -> u32 {
    var.get_bits(cmf)
}

/// `FaceVar::ChangeBits`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
pub extern "C" fn openttd_rust_face_change_bits(
    var: &FaceVar,
    cmf: &mut CompanyManagerFace,
    amount: i8,
) {
    var.change_bits(cmf, amount);
}

/// `GetNumCompanyManagerFaceStyles`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
pub extern "C" fn openttd_rust_face_count() -> u32 {
    get_num_company_manager_face_styles()
}

/// `GetCompanyManagerFaceVars`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
pub extern "C" fn openttd_rust_face_vars(style: u32) -> FaceVars {
    FaceVars::of(get_company_manager_face_vars(style))
}

/// `GetActiveFaceVars`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
pub extern "C" fn openttd_rust_face_active(cmf: &CompanyManagerFace, vars: FaceVars) -> u64 {
    get_active_face_vars(cmf, vars.vars())
}

/// `ScaleAllCompanyManagerFaceBits`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
pub extern "C" fn openttd_rust_face_scale(cmf: &mut CompanyManagerFace, vars: FaceVars) {
    scale_all_company_manager_face_bits(cmf, vars.vars());
}

/// `RandomiseCompanyManagerFaceBits`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
pub extern "C" fn openttd_rust_face_random_bits(
    cmf: &mut CompanyManagerFace,
    vars: FaceVars,
    randomizer: &mut Randomizer,
) {
    randomise_company_manager_face_bits(cmf, vars.vars(), randomizer);
}

/// `SetCompanyManagerFaceStyle`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
pub extern "C" fn openttd_rust_face_style(cmf: &mut CompanyManagerFace, style: u32) {
    set_company_manager_face_style(cmf, style);
}

/// `RandomiseCompanyManagerFace`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
pub extern "C" fn openttd_rust_face_random(
    cmf: &mut CompanyManagerFace,
    randomizer: &mut Randomizer,
) {
    randomise_company_manager_face(cmf, randomizer);
}

/// `MaskCompanyManagerFaceBits`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
pub extern "C" fn openttd_rust_face_mask(cmf: &CompanyManagerFace, vars: FaceVars) -> u32 {
    mask_company_manager_face_bits(cmf, vars.vars())
}

/// `ParseCompanyManagerFaceCode`: whether `str` parsed, into `cmf`.
///
/// # Safety
/// `str` is readable for its length.
#[unsafe(no_mangle)]
#[expect(
    unsafe_code,
    reason = "exports an unmangled C ABI symbol and reads the caller's bytes"
)]
pub unsafe extern "C" fn openttd_rust_face_parse_code(
    str: ByteSpan,
    cmf: &mut CompanyManagerFace,
) -> u8 {
    // SAFETY: The caller's contract.
    let parsed = parse_company_manager_face_code(unsafe { str.bytes() });
    if let Some(face) = parsed {
        *cmf = face;
    }
    u8::from(parsed.is_some())
}

#[cfg(test)]
mod tests;
