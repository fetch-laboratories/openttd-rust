/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Types and functions related to the internal workings of formatting `OpenTTD`'s strings
//! (`strings_internal.h`).

use crate::control_codes::{SCC_CONTROL_END, SCC_CONTROL_START};
use crate::encoded::Descriptor;
use crate::services_assert::native_assert;
use crate::strings_type::StringParameterData;
use std::marker::PhantomData;

/// `StringParameter` over text that its owner keeps: the record that C++ fills for a call, with
/// the control code to interpret it with.
///
/// Contract: the descriptor's tag is 0, 1 or 2, and with tag 2 its bytes are live, readable and
/// unchanged for `'t`.
#[repr(transparent)]
pub struct StringParameter<'t> {
    descriptor: Descriptor,
    text: PhantomData<&'t [u8]>,
}

impl<'t> StringParameter<'t> {
    /// `StringParameter::data`: the data of the parameter.
    #[expect(
        unsafe_code,
        reason = "a view of the bytes the descriptor names (the type's contract)"
    )]
    pub(crate) fn data(&self) -> StringParameterData<'t> {
        match self.descriptor.kind {
            0 => StringParameterData::Empty,
            1 => StringParameterData::Integer(self.descriptor.value),
            // SAFETY: The type's contract.
            _ => StringParameterData::String(unsafe {
                crate::services::ffi_slice(self.descriptor.bytes, self.descriptor.length)
            }),
        }
    }
}

impl std::fmt::Debug for StringParameter<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("StringParameter")
            .field(&self.data())
            .finish()
    }
}

impl<'t> From<StringParameterData<'t>> for StringParameter<'t> {
    fn from(data: StringParameterData<'t>) -> Self {
        Self {
            descriptor: crate::strings_func::descriptor(data),
            text: PhantomData,
        }
    }
}

/// The `std::out_of_range` of a parameter that is missing or of the wrong kind, with its text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct OutOfRange(pub(crate) &'static str);

/// The parameters of a string and the position in them. A sub-range borrows the parameters of its
/// parent, so the types that an inner string gives them stay.
pub(crate) struct StringParameters<'a, 't> {
    /// Array with the actual parameters.
    parameters: &'a mut [StringParameter<'t>],
    /// Current offset in the parameters span.
    offset: usize,
    /// The type of the next data that is retrieved.
    next_type: u32,
}

impl<'a, 't> StringParameters<'a, 't> {
    /// `StringParameters(parameters)`.
    pub(crate) fn new(parameters: &'a mut [StringParameter<'t>]) -> Self {
        Self {
            parameters,
            offset: 0,
            next_type: 0,
        }
    }

    /// `StringParameters(parent, size)`: a new instance that references the next `size` parameters
    /// of this one.
    pub(crate) fn next_parameters(&mut self, size: usize) -> StringParameters<'_, 't> {
        StringParameters::new(&mut self.parameters[self.offset..][..size])
    }

    /// `GetNextParameterReference`: get the next parameter from our parameters. This updates the
    /// offset, so the next time this is called the next parameter will be read.
    fn get_next_parameter_data(&mut self) -> Result<StringParameterData<'t>, OutOfRange> {
        native_assert!(
            self.next_type == 0
                || (SCC_CONTROL_START <= self.next_type && self.next_type <= SCC_CONTROL_END)
        );
        let Some(param) = self.parameters.get_mut(self.offset) else {
            return Err(OutOfRange("Trying to read invalid string parameter"));
        };

        self.offset += 1;
        let next_type = std::mem::take(&mut self.next_type);
        if param.descriptor.r#type != 0 && param.descriptor.r#type != next_type {
            return Err(OutOfRange(
                "Trying to read string parameter with wrong type",
            ));
        }
        param.descriptor.r#type = next_type;
        Ok(param.data())
    }

    /// `SetTypeOfNextParameter`.
    pub(crate) fn set_type_of_next_parameter(&mut self, r#type: u32) {
        self.next_type = r#type;
    }

    /// `GetOffset`: get the current offset, so it can be backed up for certain processing steps, or
    /// be used to offset the argument index within sub strings.
    pub(crate) fn get_offset(&self) -> usize {
        self.offset
    }

    /// `SetOffset`: set the offset within the string from where to return the next result.
    pub(crate) fn set_offset(&mut self, offset: usize) {
        /*
         * The offset must be fewer than the number of parameters when it is
         * being set. Unless restoring a backup, then the original value is
         * correct as well as long as the offset was not changed. In other
         * words, when the offset was already at the end of the parameters and
         * the string did not consume any parameters.
         */
        native_assert!(offset < self.parameters.len() || self.offset == offset);
        self.offset = offset;
    }

    /// `AdvanceOffset`: advance the offset within the string from where to return the next result.
    pub(crate) fn advance_offset(&mut self, advance: usize) {
        self.offset += advance;
        native_assert!(self.offset <= self.parameters.len());
    }

    /// `GetNextParameter`: get the next parameter from our parameters. This updates the offset, so
    /// the next time this is called the next parameter will be read.
    pub(crate) fn get_next_parameter(&mut self) -> Result<u64, OutOfRange> {
        match self.get_next_parameter_data()? {
            StringParameterData::Empty => Err(OutOfRange(
                "Attempt to read uninitialised parameter as integer",
            )),
            StringParameterData::Integer(arg) => Ok(arg),
            StringParameterData::String(_) => {
                Err(OutOfRange("Attempt to read string parameter as integer"))
            }
        }
    }

    /// `GetNextParameterString`: get the next string parameter from our parameters. This updates the
    /// offset, so the next time this is called the next parameter will be read.
    pub(crate) fn get_next_parameter_string(&mut self) -> Result<&'t [u8], OutOfRange> {
        match self.get_next_parameter_data()? {
            StringParameterData::Empty => Err(OutOfRange(
                "Attempt to read uninitialised parameter as string",
            )),
            StringParameterData::Integer(_) => {
                Err(OutOfRange("Attempt to read integer parameter as string"))
            }
            StringParameterData::String(arg) => Ok(arg),
        }
    }

    /// `GetRemainingParameters(offset)`: get a new instance of `StringParameters` that is a "range"
    /// into the remaining existing parameters from the given offset. The offset in the parent is not
    /// updated.
    pub(crate) fn get_remaining_parameters(&mut self, offset: usize) -> StringParameters<'_, 't> {
        StringParameters::new(&mut self.parameters[offset..])
    }

    /// `GetDataLeft`: return the amount of elements which can still be read.
    pub(crate) fn get_data_left(&self) -> usize {
        self.parameters.len().wrapping_sub(self.offset)
    }

    /// `GetNumParameters`: return the number of parameters.
    pub(crate) fn get_num_parameters(&self) -> usize {
        self.parameters.len()
    }

    /// `GetTypeAtOffset`: get the type of a specific element.
    pub(crate) fn get_type_at_offset(&self, offset: usize) -> u32 {
        native_assert!(offset < self.parameters.len());
        self.parameters[offset].descriptor.r#type
    }

    /// `GetParam`.
    pub(crate) fn get_param(&self, n: usize) -> StringParameterData<'t> {
        native_assert!(n < self.parameters.len());
        self.parameters[n].data()
    }
}
