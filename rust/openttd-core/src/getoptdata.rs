/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Library for parsing command-line options (`misc/getoptdata.h`/`.cpp`).

/// Flags of an option.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OptionDataType(u8);

impl OptionDataType {
    /// A plain option (no value attached to it).
    pub const ODF_NO_VALUE: Self = Self(0);
    /// An option with a value.
    pub const ODF_HAS_VALUE: Self = Self(1);
    /// An option with an optional value.
    pub const ODF_OPTIONAL_VALUE: Self = Self(2);
}

/// Data of an option.
#[derive(Clone, Copy, Debug)]
pub struct OptionData {
    /// The type of option.
    pub r#type: OptionDataType,
    /// Unique identification of this option data, often the same as `shortname`.
    pub id: u8,
    /// Short option letter if available, else use `\0`.
    pub shortname: u8,
    /// Long option name including '-'/'--' prefix, leave empty if not available.
    pub longname: &'static [u8],
}

/// What [`GetOptData::get_opt`] found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GetOpt {
    /// The option with this [`OptionData::id`].
    Option(u8),
    /// `-1`: no options left.
    End,
    /// `-2`: an unknown option, or one without its value.
    Error,
}

/// Data storage for parsing command line options.
#[derive(Debug)]
pub struct GetOptData<'a, A> {
    /// Remaining command line arguments.
    pub arguments: &'a [A],
    /// Command line option descriptions.
    options: &'a [OptionData],
    /// Option value, if available (else empty).
    pub opt: &'a [u8],
    /// Next call to [`Self::get_opt`] should start here (in the middle of an argument).
    cont: &'a [u8],
}

impl<'a, A: AsRef<[u8]>> GetOptData<'a, A> {
    /// Constructor of the data store, over the command line arguments, excluding the program
    /// name, and the command line option descriptions.
    #[must_use]
    pub const fn new(arguments: &'a [A], options: &'a [OptionData]) -> Self {
        Self {
            arguments,
            options,
            opt: b"",
            cont: b"",
        }
    }

    /// `GetOpt()`: find the next option.
    pub fn get_opt(&mut self) -> GetOpt {
        let options = self.options;
        let mut s = self.cont;
        if s.is_empty() {
            let Some((first, rest)) = self.arguments.split_first() else {
                return GetOpt::End; // No arguments left -> finished.
            };

            s = first.as_ref();
            let Some(short) = s.strip_prefix(b"-") else {
                return GetOpt::End; // No leading '-' -> not an option -> finished.
            };

            self.arguments = rest;

            /* Is it a long option? */
            for option in options {
                if option.longname == s {
                    // Long options always use the entire argument.
                    self.cont = b"";
                    return self.get_opt_value(option);
                }
            }

            s = short; // Skip leading '-'.
        }

        /* Is it a short option? */
        if let Some((&letter, cont)) = s.split_first() {
            for option in options {
                if option.shortname != 0 && letter == option.shortname {
                    self.cont = cont;
                    return self.get_opt_value(option);
                }
            }
        }

        GetOpt::Error // No other ways to interpret the text -> error.
    }

    /// `GetOpt(option)`: the option, with its value in [`Self::opt`].
    fn get_opt_value(&mut self, option: &OptionData) -> GetOpt {
        self.opt = b"";
        if option.r#type == OptionDataType::ODF_NO_VALUE {
            return GetOpt::Option(option.id);
        }

        if !self.cont.is_empty() {
            // Remainder of the argument is the option value.
            self.opt = self.cont;
            self.cont = b"";
            return GetOpt::Option(option.id);
        }
        let Some((next, rest)) = self.arguments.split_first() else {
            /* No more arguments, either return an error or a value-less option. */
            return if option.r#type == OptionDataType::ODF_HAS_VALUE {
                GetOpt::Error
            } else {
                GetOpt::Option(option.id)
            };
        };

        let next = next.as_ref();
        /* Next argument looks like another option, let's not return it as option value. */
        if option.r#type == OptionDataType::ODF_OPTIONAL_VALUE && next.first() == Some(&b'-') {
            return GetOpt::Option(option.id);
        }

        self.opt = next; // Next argument is the option value.
        self.arguments = rest;
        GetOpt::Option(option.id)
    }
}

#[cfg(test)]
mod tests {
    use super::{GetOpt, GetOptData, OptionData, OptionDataType};

    /// An optional value is the rest of the argument or the next argument, unless that looks
    /// like another option. strgen has no such option, so no comparison reaches it.
    #[test]
    fn optional_value_is_not_the_next_option() {
        let options = [OptionData {
            r#type: OptionDataType::ODF_OPTIONAL_VALUE,
            id: b'd',
            shortname: b'd',
            longname: b"",
        }];
        let arguments: [&[u8]; 5] = [b"-d1", b"-d", b"2", b"-d", b"-d"];
        let mut mgo = GetOptData::new(&arguments, &options);
        for value in [&b"1"[..], b"2", b"", b""] {
            assert_eq!(mgo.get_opt(), GetOpt::Option(b'd'));
            assert_eq!(mgo.opt, value);
        }
        assert_eq!(mgo.get_opt(), GetOpt::End);
    }
}
