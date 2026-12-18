/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `newgrf_text.cpp`'s `TranslateTTDPatchCodes` and its helper `UnmappedChoiceList`. Text is
//! bytes, including surrogate UTF-8 and embedded NULs.
use super::{Services, get_language_map};
use crate::consumer;
use crate::control_codes::{
    SCC_BIGFONT, SCC_BLACK, SCC_BLUE, SCC_BROWN, SCC_BUS, SCC_CHECKMARK, SCC_CITY, SCC_CREAM,
    SCC_CROSS, SCC_DKBLUE, SCC_DKGREEN, SCC_DOWN_ARROW, SCC_GENDER_INDEX, SCC_GOLD, SCC_GRAY,
    SCC_GREEN, SCC_LORRY, SCC_LTBLUE, SCC_LTBROWN, SCC_NEWGRF_DISCARD_WORD,
    SCC_NEWGRF_PRINT_BYTE_HEX, SCC_NEWGRF_PRINT_DWORD_DATE_LONG, SCC_NEWGRF_PRINT_DWORD_FORCE,
    SCC_NEWGRF_PRINT_DWORD_HEX, SCC_NEWGRF_PRINT_DWORD_SIGNED, SCC_NEWGRF_PRINT_QWORD_CURRENCY,
    SCC_NEWGRF_PRINT_QWORD_HEX, SCC_NEWGRF_PRINT_WORD_DATE_LONG, SCC_NEWGRF_PRINT_WORD_HEX,
    SCC_NEWGRF_PRINT_WORD_STATION_NAME, SCC_NEWGRF_PRINT_WORD_VOLUME_LONG,
    SCC_NEWGRF_PRINT_WORD_WEIGHT_LONG, SCC_NEWGRF_PUSH_WORD, SCC_NEWGRF_ROTATE_TOP_4_WORDS,
    SCC_NEWGRF_STRINL, SCC_ORANGE, SCC_PLANE, SCC_POP_COLOUR, SCC_PURPLE, SCC_PUSH_COLOUR, SCC_RED,
    SCC_RIGHT_ARROW, SCC_SET_CASE, SCC_SHIP, SCC_SILVER, SCC_SMALL_DOWN_ARROW, SCC_SMALL_UP_ARROW,
    SCC_SUPERSCRIPT_M1, SCC_TINYFONT, SCC_TOWN, SCC_TRAIN, SCC_UP_ARROW, SCC_WHITE, SCC_YELLOW,
    StringControlCode,
};
use crate::debug::{debug, grf_msg};
use crate::math::{clamp_to_u8, clamp_to_u16};
use crate::newgrf_stringmapping::map_grf_string_id;
use crate::newgrf_text_type::LanguageMap;
use crate::newgrf_text_type::{GRFStringID, NFO_UTF8_IDENTIFIER};
use crate::services_assert::native_assert;
use crate::string_func::is_valid_char;
use crate::string_type::CharSetFilter;
use crate::table::strings::LANGUAGE_MAX_PLURAL_FORMS;
use crate::utf8;
use std::collections::BTreeMap;

/// `StringBuilder::PutUtf8`: append UTF-8 char.
fn put_utf8(builder: &mut Vec<u8>, c: u32) {
    let encoded = utf8::encode(c);
    builder.extend_from_slice(&encoded.bytes[..encoded.length]);
}

/// `StringConsumer` over the string to translate, with the operations the translation uses.
struct StringConsumer<'a> {
    src: &'a [u8],
}
impl StringConsumer<'_> {
    /// `AnyBytesLeft`: check whether any bytes left to read.
    fn any_bytes_left(&self) -> bool {
        !self.src.is_empty()
    }

    /// `Skip`: discard some bytes. If there are not enough bytes, the error is logged and the
    /// consumer moves to the end.
    fn skip(&mut self, len: usize) {
        let bounds = consumer::bound(self.src.len(), 0, len);
        if bounds.shortfall != 0 {
            debug!(
                misc,
                0, "Source buffer too short: {} > {}", len, bounds.length
            );
        }
        self.src = &self.src[bounds.position..];
    }

    /// `ReadUint8`: read binary uint8, and advance reader; zero if not enough data.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "PeekUint8's one little-endian byte"
    )]
    fn read_uint8(&mut self) -> u8 {
        let value = consumer::little_endian(self.src, 1);
        self.skip_uint8(); // always advance
        value.value_bits as u8
    }

    /// `ReadUint16LE`: read binary uint16 using little endian, and advance reader; zero if not
    /// enough data.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "PeekUint16LE's two little-endian bytes"
    )]
    fn read_uint16_le(&mut self) -> u16 {
        let value = consumer::little_endian(self.src, 2);
        self.skip(2); // always advance
        value.value_bits as u16
    }

    /// `SkipUint8`: skip binary uint8.
    fn skip_uint8(&mut self) {
        self.skip(1);
    }

    /// `ReadUtf8If`: check whether the next UTF-8 char matches `c`, and skip it.
    fn read_utf8_if(&mut self, c: u32) -> bool {
        let len = consumer::read_utf8_if(self.src, c);
        self.src = &self.src[len..];
        len != 0
    }

    /// `TryReadUtf8`: try to read a UTF-8 character, and then advance reader.
    fn try_read_utf8(&mut self) -> Option<u32> {
        let decoded = utf8::decode(self.src);
        if decoded.length == 0 {
            return None;
        }
        self.skip(decoded.length);
        Some(decoded.codepoint)
    }
}

/// Helper structure for mapping choice lists.
struct UnmappedChoiceList {
    /// The type of choice list.
    r#type: StringControlCode,
    /// The offset for the plural/gender form.
    offset: i32,
    /// Mapping of `NewGRF` supplied ID to the different strings in the choice list.
    strings: BTreeMap<i32, Vec<u8>>,
}

impl UnmappedChoiceList {
    /// Initialise the mapping.
    fn new(r#type: StringControlCode, offset: i32) -> Self {
        Self {
            r#type,
            offset,
            strings: BTreeMap::new(),
        }
    }

    /// Flush this choice list into the destination string.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        clippy::cast_sign_loss,
        reason = "the original's PutUint8 of an int, its int count of a uint and ClampTo of a size_t"
    )]
    fn flush(&mut self, s: &Services, lm: Option<&LanguageMap>, dest: &mut Vec<u8>) {
        if let std::collections::btree_map::Entry::Vacant(entry) = self.strings.entry(0) {
            // In case of a (broken) NewGRF without a default,
            // assume an empty string.
            grf_msg!(1, "choice list misses default value");
            entry.insert(Vec::new());
        }

        let builder = dest;

        let Some(lm) = lm else {
            // In case there is no mapping, just ignore everything but the default.
            // A probable cause for this happening is when the language file has
            // been removed by the user and as such no mapping could be made.
            builder.extend_from_slice(&self.strings[&0]);
            return;
        };

        put_utf8(builder, self.r#type.codepoint());

        if self.r#type == StringControlCode::SCC_SWITCH_CASE {
            // Format for case switch:
            // <NUM CASES> <CASE1> <LEN1> <STRING1> <CASE2> <LEN2> <STRING2> <CASE3> <LEN3> <STRING3> <LENDEFAULT> <STRINGDEFAULT>
            // Each LEN is printed using 2 bytes in little endian order.

            // "<NUM CASES>"
            let mut count = 0;
            for i in 0..s.num_cases() {
                // Count the ones we have a mapped string for.
                if self
                    .strings
                    .contains_key(&lm.get_reverse_mapping(i32::from(i), false))
                {
                    count += 1;
                }
            }
            builder.push(count as u8);

            let add_case = |builder: &mut Vec<u8>, str: &[u8]| {
                // "<LENn>"
                let len = clamp_to_u16(str.len() as i64);
                builder
                    .extend_from_slice(&crate::builder::little_endian(u64::from(len)).bytes[..2]);

                // "<STRINGn>"
                builder.extend_from_slice(&str[..usize::from(len)]);
            };

            for i in 0..s.num_cases() {
                // Resolve the string we're looking for.
                let idx = lm.get_reverse_mapping(i32::from(i), false);
                let Some(str) = self.strings.get(&idx) else {
                    continue;
                };

                // "<CASEn>"
                builder.push(i + 1);

                add_case(builder, str);
            }

            // "<STRINGDEFAULT>"
            add_case(builder, &self.strings[&0]);
        } else {
            if self.r#type == StringControlCode::SCC_PLURAL_LIST {
                builder.push(lm.plural_form as u8);
            }

            // Format for choice list:
            // <OFFSET> <NUM CHOICES> <LENs> <STRINGs>

            // "<OFFSET>"
            builder.push((self.offset - 0x80) as u8);

            // "<NUM CHOICES>"
            let count = (if self.r#type == StringControlCode::SCC_GENDER_LIST {
                u32::from(s.num_genders())
            } else {
                LANGUAGE_MAX_PLURAL_FORMS
            }) as i32;
            builder.push(count as u8);

            // "<LENs>"
            for i in 0..count {
                let idx = if self.r#type == StringControlCode::SCC_GENDER_LIST {
                    lm.get_reverse_mapping(i, true)
                } else {
                    i + 1
                };
                let str = &self.strings[if self.strings.contains_key(&idx) {
                    &idx
                } else {
                    &0
                }];
                let len = str.len();
                if len > usize::from(u8::MAX) {
                    grf_msg!(1, "choice list string is too long");
                }
                builder.push(clamp_to_u8(len as i64));
            }

            // "<STRINGs>"
            for i in 0..count {
                let idx = if self.r#type == StringControlCode::SCC_GENDER_LIST {
                    lm.get_reverse_mapping(i, true)
                } else {
                    i + 1
                };
                let str = &self.strings[if self.strings.contains_key(&idx) {
                    &idx
                } else {
                    &0
                }];
                let len = clamp_to_u8(str.len() as i64);
                builder.extend_from_slice(&str[..usize::from(len)]);
            }
        }
    }
}

/// A string the original's `builder` appends to: `dest`, or a choice list's string. The
/// original's `StringBuilder` and `dest_c` refer into a list's map, which Rust cannot hold
/// across the map's mutation, so they name the string by its list and its index.
#[derive(Clone, Copy)]
enum Destination {
    /// `dest`, the translated string.
    Dest,
    /// `mapping_pg->strings[index]`.
    MappingPg(i32),
    /// `mapping_c->strings[index]`.
    MappingC(i32),
}

/// `dest`, the two choice lists `mapping_pg` and `mapping_c`, and the string `builder` appends
/// to.
struct Strings {
    dest: Vec<u8>,
    mapping_pg: Option<UnmappedChoiceList>,
    mapping_c: Option<UnmappedChoiceList>,
    builder: Destination,
}

impl Strings {
    /// The string `destination` names. A list's string is one the original inserted when it
    /// pointed the builder or `dest_c` at it, in a list that is still engaged.
    fn get(&mut self, destination: Destination) -> &mut Vec<u8> {
        match destination {
            Destination::Dest => &mut self.dest,
            Destination::MappingPg(index) => self
                .mapping_pg
                .as_mut()
                .expect("MappingPg destination requires active mapping_pg")
                .strings
                .get_mut(&index)
                .expect("MappingPg index was inserted when selected"),
            Destination::MappingC(index) => self
                .mapping_c
                .as_mut()
                .expect("MappingC destination requires active mapping_c")
                .strings
                .get_mut(&index)
                .expect("MappingC index was inserted when selected"),
        }
    }

    /// `builder.PutUtf8(c)`.
    fn put_utf8(&mut self, c: u32) {
        put_utf8(self.get(self.builder), c);
    }

    /// `builder.PutChar(c)`.
    fn put_char(&mut self, c: u8) {
        self.get(self.builder).push(c);
    }
}

/// `TranslateTTDPatchCodes`: translate `TTDPatch` string codes into something `OpenTTD` can
/// handle (better).
#[allow(
    clippy::too_many_lines,
    reason = "the original's switch over every TTDPatch string code"
)]
#[allow(
    clippy::cast_sign_loss,
    reason = "the original's PutUtf8 of the non-negative int mapped"
)]
pub(crate) fn translate_ttdpatch_codes(
    s: &Services,
    grfid: u32,
    language_id: u8,
    allow_newlines: bool,
    str: &[u8],
    byte80: StringControlCode,
) -> Vec<u8> {
    // Empty input string? Nothing to do here.
    if str.is_empty() {
        return Vec::new();
    }

    let mut consumer = StringConsumer { src: str };

    // Is this an unicode string?
    let unicode = consumer.read_utf8_if(NFO_UTF8_IDENTIFIER);

    // Helper variable for a possible (string) mapping of plural/gender and cases.
    let mut builder = Strings {
        dest: Vec::new(),
        mapping_pg: None,
        mapping_c: None,
        builder: Destination::Dest,
    };
    let mut dest_c: Option<i32> = None;

    'string_end: while consumer.any_bytes_left() {
        let mut c;
        if let Some(u) = if unicode {
            consumer.try_read_utf8()
        } else {
            None
        } {
            c = u;
            // 'Magic' range of control codes.
            if (0xE000..=0xE0FF).contains(&c) {
                c -= 0xE000;
            } else if c >= 0x20 {
                if !is_valid_char(c, CharSetFilter::CS_ALPHANUMERAL) {
                    c = u32::from(b'?');
                }
                builder.put_utf8(c);
                continue;
            }
        } else {
            c = u32::from(consumer.read_uint8()); // read as unsigned, otherwise integer promotion breaks it
        }
        native_assert!(c <= 0xFF);
        if c == 0 {
            break;
        }

        match c {
            0x01 => {
                consumer.skip_uint8();
                builder.put_char(b' ');
            }
            0x0A => {}
            0x0D => {
                if allow_newlines {
                    builder.put_char(0x0A);
                } else {
                    grf_msg!(1, "Detected newline in string that does not allow one");
                }
            }
            0x0E => builder.put_utf8(SCC_TINYFONT),
            0x0F => builder.put_utf8(SCC_BIGFONT),
            0x1F => {
                consumer.skip_uint8();
                consumer.skip_uint8();
                builder.put_char(b' ');
            }
            0x7B..=0x7F => builder.put_utf8(SCC_NEWGRF_PRINT_DWORD_SIGNED + c - 0x7B),
            0x80 => builder.put_utf8(byte80.codepoint()),
            0x81 => {
                let string = consumer.read_uint16_le();
                builder.put_utf8(SCC_NEWGRF_STRINL);
                builder.put_utf8(
                    map_grf_string_id(grfid, GRFStringID::from_base(u32::from(string))).base(),
                );
            }
            0x82..=0x84 => builder.put_utf8(SCC_NEWGRF_PRINT_WORD_DATE_LONG + c - 0x82),
            0x85 => builder.put_utf8(SCC_NEWGRF_DISCARD_WORD),
            0x86 => builder.put_utf8(SCC_NEWGRF_ROTATE_TOP_4_WORDS),
            0x87 => builder.put_utf8(SCC_NEWGRF_PRINT_WORD_VOLUME_LONG),
            0x88 => builder.put_utf8(SCC_BLUE),
            0x89 => builder.put_utf8(SCC_SILVER),
            0x8A => builder.put_utf8(SCC_GOLD),
            0x8B => builder.put_utf8(SCC_RED),
            0x8C => builder.put_utf8(SCC_PURPLE),
            0x8D => builder.put_utf8(SCC_LTBROWN),
            0x8E => builder.put_utf8(SCC_ORANGE),
            0x8F => builder.put_utf8(SCC_GREEN),
            0x90 => builder.put_utf8(SCC_YELLOW),
            0x91 => builder.put_utf8(SCC_DKGREEN),
            0x92 => builder.put_utf8(SCC_CREAM),
            0x93 => builder.put_utf8(SCC_BROWN),
            0x94 => builder.put_utf8(SCC_WHITE),
            0x95 => builder.put_utf8(SCC_LTBLUE),
            0x96 => builder.put_utf8(SCC_GRAY),
            0x97 => builder.put_utf8(SCC_DKBLUE),
            0x98 => builder.put_utf8(SCC_BLACK),
            0x9A => {
                let code = consumer.read_uint8();
                match code {
                    0x00 => break 'string_end,
                    0x01 => builder.put_utf8(SCC_NEWGRF_PRINT_QWORD_CURRENCY),
                    // 0x02: ignore next colour byte is not supported. It works on the final
                    // string and as such hooks into the string drawing routine. At that
                    // point many things already happened, such as splitting up of strings
                    // when drawn over multiple lines or right-to-left translations, which
                    // make the behaviour peculiar, e.g. only happening at specific width
                    // of windows. Or we need to add another pass over the string to just
                    // support this. As such it is not implemented in OpenTTD.
                    0x03 => {
                        let tmp = consumer.read_uint16_le();
                        builder.put_utf8(SCC_NEWGRF_PUSH_WORD);
                        builder.put_utf8(u32::from(tmp));
                    }
                    0x06 => builder.put_utf8(SCC_NEWGRF_PRINT_BYTE_HEX),
                    0x07 => builder.put_utf8(SCC_NEWGRF_PRINT_WORD_HEX),
                    0x08 => builder.put_utf8(SCC_NEWGRF_PRINT_DWORD_HEX),
                    // 0x09, 0x0A are TTDPatch internal use only string codes.
                    0x0B => builder.put_utf8(SCC_NEWGRF_PRINT_QWORD_HEX),
                    0x0C => builder.put_utf8(SCC_NEWGRF_PRINT_WORD_STATION_NAME),
                    0x0D => builder.put_utf8(SCC_NEWGRF_PRINT_WORD_WEIGHT_LONG),
                    0x0E | 0x0F => {
                        let lm = get_language_map(grfid, language_id);
                        let index = i32::from(consumer.read_uint8());
                        let mapped = lm.map_or(-1, |lm| lm.get_mapping(index, code == 0x0E));
                        if mapped >= 0 {
                            builder.put_utf8(if code == 0x0E {
                                SCC_GENDER_INDEX
                            } else {
                                SCC_SET_CASE
                            });
                            builder.put_utf8(if code == 0x0E { mapped } else { mapped + 1 } as u32);
                        }
                    }

                    0x10 | 0x11 => {
                        if builder.mapping_pg.is_none() && builder.mapping_c.is_none() {
                            if code == 0x10 {
                                consumer.skip_uint8(); // Skip the index
                            }
                            grf_msg!(
                                1,
                                "choice list {} marker found when not expected",
                                if code == 0x10 { "next" } else { "default" }
                            );
                        } else {
                            let pg = builder.mapping_pg.is_some();
                            let mapping = if pg {
                                &mut builder.mapping_pg
                            } else {
                                &mut builder.mapping_c
                            }
                            .as_mut()
                            .expect("at least one choice list is active in else branch");
                            let index = if code == 0x10 {
                                i32::from(consumer.read_uint8())
                            } else {
                                0
                            };
                            match mapping.strings.entry(index) {
                                std::collections::btree_map::Entry::Occupied(_) => {
                                    grf_msg!(1, "duplicate choice list string, ignoring");
                                }
                                std::collections::btree_map::Entry::Vacant(entry) => {
                                    entry.insert(Vec::new());
                                    builder.builder = if pg {
                                        Destination::MappingPg(index)
                                    } else {
                                        Destination::MappingC(index)
                                    };
                                    if !pg {
                                        dest_c = Some(index);
                                    }
                                }
                            }
                        }
                    }

                    0x12 => {
                        if builder.mapping_pg.is_none() && builder.mapping_c.is_none() {
                            grf_msg!(1, "choice list end marker found when not expected");
                        } else {
                            let pg = builder.mapping_pg.is_some();
                            let new_dest = match dest_c {
                                Some(index) if pg => Destination::MappingC(index),
                                _ => Destination::Dest,
                            };
                            // The list leaves its option before it flushes: `new_dest` is
                            // never in the list being flushed.
                            let mut mapping = if pg {
                                builder.mapping_pg.take()
                            } else {
                                builder.mapping_c.take()
                            }
                            .expect("at least one choice list is active in else branch");
                            // Now we can start flushing everything and clean everything up.
                            mapping.flush(
                                s,
                                get_language_map(grfid, language_id),
                                builder.get(new_dest),
                            );
                            if !pg {
                                dest_c = None;
                            }

                            builder.builder = new_dest;
                        }
                    }

                    0x13..=0x15 => {
                        let pg = builder.mapping_pg.is_some();
                        let mapping = if code == 0x14 {
                            &mut builder.mapping_c
                        } else {
                            &mut builder.mapping_pg
                        };
                        // Case mapping can have nested plural/gender mapping. Otherwise nesting is invalid.
                        if mapping.is_some() || pg {
                            grf_msg!(
                                1,
                                "choice lists can't be stacked, it's going to get messy now..."
                            );
                            if code != 0x14 {
                                consumer.skip_uint8();
                            }
                        } else {
                            const MP: [StringControlCode; 3] = [
                                StringControlCode::SCC_GENDER_LIST,
                                StringControlCode::SCC_SWITCH_CASE,
                                StringControlCode::SCC_PLURAL_LIST,
                            ];
                            *mapping = Some(UnmappedChoiceList::new(
                                MP[usize::from(code - 0x13)],
                                if code == 0x14 {
                                    0
                                } else {
                                    i32::from(consumer.read_uint8())
                                },
                            ));
                        }
                    }

                    0x16..=0x1E => {
                        builder.put_utf8(SCC_NEWGRF_PRINT_DWORD_DATE_LONG + u32::from(code) - 0x16);
                    }

                    0x1F => builder.put_utf8(SCC_PUSH_COLOUR),
                    0x20 => builder.put_utf8(SCC_POP_COLOUR),

                    0x21 => builder.put_utf8(SCC_NEWGRF_PRINT_DWORD_FORCE),

                    _ => grf_msg!(1, "missing handler for extended format code"),
                }
            }

            0x9B => builder.put_utf8(SCC_TOWN),
            0x9C => builder.put_utf8(SCC_CITY),
            0x9E => builder.put_utf8(0x20AC), // Euro
            0x9F => builder.put_utf8(0x0178), // Y with diaeresis
            0xA0 => builder.put_utf8(SCC_UP_ARROW),
            0xAA => builder.put_utf8(SCC_DOWN_ARROW),
            0xAC => builder.put_utf8(SCC_CHECKMARK),
            0xAD => builder.put_utf8(SCC_CROSS),
            0xAF => builder.put_utf8(SCC_RIGHT_ARROW),
            0xB4 => builder.put_utf8(SCC_TRAIN),
            0xB5 => builder.put_utf8(SCC_LORRY),
            0xB6 => builder.put_utf8(SCC_BUS),
            0xB7 => builder.put_utf8(SCC_PLANE),
            0xB8 => builder.put_utf8(SCC_SHIP),
            0xB9 => builder.put_utf8(SCC_SUPERSCRIPT_M1),
            0xBC => builder.put_utf8(SCC_SMALL_UP_ARROW),
            0xBD => builder.put_utf8(SCC_SMALL_DOWN_ARROW),
            _ => {
                // Validate any unhandled character
                if !is_valid_char(c, CharSetFilter::CS_ALPHANUMERAL) {
                    c = u32::from(b'?');
                }
                builder.put_utf8(c);
            }
        }
    }

    if builder.mapping_pg.is_some() || builder.mapping_c.is_some() {
        grf_msg!(1, "choice list was incomplete, the whole list is ignored");
    }

    builder.dest
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    /// `GrfMsg` severities and texts recorded on this thread since the last call.
    fn messages() -> Vec<(i32, Vec<u8>)> {
        crate::debug::tests::take()
            .into_iter()
            .map(|(_, level, text)| (level, text))
            .collect()
    }
    extern "C" fn two() -> u8 {
        2
    }
    pub(crate) fn services() -> Services {
        Services {
            num_cases: two,
            num_genders: two,
        }
    }
    /// File 123's maps of language 1: genders 7 and 6 are `OpenTTD`'s 0 and 1, and case 8 is
    /// `OpenTTD`'s 1 forward while the reverse mapping finds 9 for `OpenTTD`'s 1 and 8 for its
    /// 0, the multi-map the original keeps; the plural form is 3.
    fn language_file() -> crate::newgrf::GRFFile {
        use crate::industrytype::NativeVec;
        use crate::newgrf_text_type::LanguageMapping;
        let mapping = |newgrf_id, openttd_id| LanguageMapping {
            newgrf_id,
            openttd_id,
        };
        let mut file = crate::newgrf::GRFFile::new();
        file.grfid = 123;
        file.language_map = NativeVec::from_vec(vec![crate::newgrf::GRFFileLanguageMapping {
            first: 1,
            second: LanguageMap {
                gender_map: NativeVec::from_vec(vec![mapping(7, 0), mapping(6, 1)]),
                case_map: NativeVec::from_vec(vec![mapping(9, 1), mapping(8, 1), mapping(8, 0)]),
                plural_form: 3,
            },
        }]);
        file
    }
    #[test]
    fn byte_unicode_and_choice_semantics() {
        let _files = crate::newgrf::testing::install(vec![language_file()], 1);
        let services = services();
        let cases: &[(&[u8], u8, bool, &[u8])] = &[
            (b"a\x00ignored", 1, true, b"a"),
            (b"\x81\x01", 1, false, b"\xee\x81\xb4\x01"),
            (b"\x9a\x13\x80\x9a\x11D\x9a\x11ignored\x9a\x12", 99, false, b"Dignored"),
            (b"\x9a\x13\x80\x9a\x10\x07M\x9a\x12", 99, false, b""),
            (b"\x01X\x1fYZ\x0a\x0d\x0e\x0f\x80\x9e\x9f", 1, true, b"  \n\xee\x80\x85\xee\x80\x86\x7f\xe2\x82\xac\xc5\xb8"),
            (b"\xc3\x9e\xe2\x82\xac\xee\x82\x80\xff\xed\xa0\x80", 1, false, b"\xe2\x82\xac\x7f\xc3\xbf\xed\xa0\x80"),
            (b"\xc3\x9e\xee\x87\x80\x9e", 1, false, b"?\xe2\x82\xac"),
            (b"before\x9a\x00after", 1, false, b"before"),
            (b"\x9a\x03\x00\x00", 1, false, b"\xee\x81\xb1\x00"),
            (b"\x9a\x0e\x07\x9a\x0f\x08\x9a\x0e\x04", 1, false, b"\xee\x80\xbe\x00\xee\x81\x80\x02"),
            (b"\x9a\x13\x80\x9a\x11D\x9a\x10\x07M\x9a\x12", 1, false, b"\xee\x80\xbd\x00\x02\x01\x01MD"),
            (b"\x9a\x13\x80\x9a\x11D\x9a\x10\x07M\x9a\x12", 99, false, b"D"),
            (b"\x9a\x14\x9a\x11D\x9a\x10\x08C\x9a\x12", 1, false, b"\xee\x81\x81\x01\x01\x01\x00C\x01\x00D"),
            (b"\x9a\x15\x82\x9a\x11D\x9a\x10\x01A\x9a\x12", 1, false, b"\xee\x80\xbc\x03\x02\x05\x01\x01\x01\x01\x01ADDDD"),
            (b"\x9a\x14\x9a\x11D\x9a\x10\x08C\x9a\x15\x80\x9a\x11p0\x9a\x10\x01p1\x9a\x12\x9a\x12", 1, false, b"\xee\x81\x81\x01\x01\x16\x00C\xee\x80\xbc\x03\x00\x05\x02\x02\x02\x02\x02p1p0p0p0p0\x01\x00D"),
            (b"out\x9a\x14\x9a\x11lost", 1, false, b"out"),
        ];
        for &(input, language, newlines, expected) in cases {
            assert_eq!(
                translate_ttdpatch_codes(
                    &services,
                    123,
                    language,
                    newlines,
                    input,
                    StringControlCode::from_underlying(0x7f)
                ),
                expected,
                "input {input:?}"
            );
        }
        let mut saturated = b"\x9a\x13\x80\x9a\x11".to_vec();
        saturated.extend_from_slice(&[b'D'; 256]);
        saturated.extend_from_slice(b"\x9a\x12");
        let mut expected = b"\xee\x80\xbd\x00\x02\xff\xff".to_vec();
        expected.extend_from_slice(&[b'D'; 510]);
        assert_eq!(
            translate_ttdpatch_codes(
                &services,
                123,
                1,
                false,
                &saturated,
                StringControlCode::from_underlying(0)
            ),
            expected
        );
        messages();
        assert_eq!(
            translate_ttdpatch_codes(
                &services,
                123,
                1,
                false,
                b"a\x0d\x9a\x10\x07\x9a\x12\x9a\x22\x01",
                StringControlCode::from_underlying(0)
            ),
            b"a "
        );
        assert_eq!(
            messages(),
            [
                (
                    1,
                    b"Detected newline in string that does not allow one".to_vec()
                ),
                (
                    1,
                    b"choice list next marker found when not expected".to_vec()
                ),
                (
                    1,
                    b"choice list end marker found when not expected".to_vec()
                ),
                (1, b"missing handler for extended format code".to_vec()),
                (0, b"Source buffer too short: 1 > 0".to_vec()),
            ]
        );
    }
}
