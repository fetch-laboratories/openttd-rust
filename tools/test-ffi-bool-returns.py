#!/usr/bin/env python3
"""Tell unsafe C bool returns and scoped enum parameters from their safe forms."""

import importlib.util
import unittest
from pathlib import Path

spec = importlib.util.spec_from_file_location(
    "ffi_bool_returns", Path(__file__).with_name("ffi-bool-returns.py")
)
assert spec and spec.loader
checker = importlib.util.module_from_spec(spec)
spec.loader.exec_module(checker)


class BoolReturnTests(unittest.TestCase):
    def check(self, source: str) -> list[str]:
        return checker.violations({"entry.rs": source})

    def test_bool_and_byte_definitions_are_distinguished(self) -> None:
        for result, failures in (("bool", 1), ("u8", 0)):
            with self.subTest(result=result):
                source = f'pub unsafe extern "C" fn entry(x: bool) -> {result} {{ x.into() }}'
                self.assertEqual(len(self.check(source)), failures)

    def test_callbacks_alias_chains_and_nested_parameters(self) -> None:
        source = """type Truth = bool;
type Result = Truth;
unsafe extern "C" fn callback<T>(x: extern "C" fn(bool) -> bool) -> Result { x(true) }
"""
        self.assertEqual(len(self.check(source)), 1)
        self.assertEqual(
            len(
                checker.violations(
                    {
                        "types.rs": "type Truth = bool;",
                        "entry.rs": 'extern "C" fn entry() -> types::Truth { true }',
                    }
                )
            ),
            1,
        )

    def test_equivalent_c_abi_and_return_type_spellings(self) -> None:
        for abi in ('extern "C"', "extern"):
            for result, failures in (("bool", 1), ("u8", 0)):
                for spelling in (
                    result,
                    f"({result})",
                    f"((::core::primitive::{result}))",
                ):
                    with self.subTest(abi=abi, spelling=spelling):
                        source = f"{abi} fn entry() -> {spelling} {{ false.into() }}"
                        self.assertEqual(len(self.check(source)), failures)

    def test_parenthesized_aliases_and_renamed_imports(self) -> None:
        for result, failures in (("bool", 1), ("u8", 0)):
            for binding in (
                f"type Truth = ((::core::primitive::{result}));",
                f"use core::primitive::{result} as Truth;",
            ):
                with self.subTest(binding=binding):
                    source = (
                        binding + '\nextern "C" fn entry() -> Truth { false.into() }'
                    )
                    self.assertEqual(len(self.check(source)), failures)

    def test_file_test_modules_are_mocks(self) -> None:
        mock = 'extern "C" fn belongs() -> bool { true }'
        for parent, child, declaration, failures in (
            (
                "a/industry.rs",
                "a/industry/evidence.rs",
                "#[cfg(test)]\nmod evidence;",
                0,
            ),
            ("a/lib.rs", "a/evidence.rs", "#[cfg(test)] mod evidence;", 0),
            (
                "a/lib.rs",
                "a/evidence.rs",
                '#[cfg(any(test, feature = "test-kit"))]\npub mod evidence;',
                0,
            ),
            (
                "a/lib.rs",
                "a/evidence.rs",
                '#[cfg(any(test, feature = "zlib"))]\nmod evidence;',
                1,
            ),
            ("a/industry.rs", "a/industry/evidence.rs", "mod evidence;", 1),
            ("a/industry.rs", "a/evidence.rs", "#[cfg(test)]\nmod evidence;", 1),
        ):
            with self.subTest(parent=parent, child=child, declaration=declaration):
                found = checker.violations({parent: declaration, child: mock})
                self.assertEqual(len(found), failures)

    def test_declarations_parameters_out_pointers_and_comments_are_allowed(
        self,
    ) -> None:
        self.assertEqual(
            self.check("""unsafe extern "C" { fn imported() -> bool; }
extern "C" fn store(input: bool, output: *mut bool) {}
fn rust_bool() -> bool { true }
// extern "C" fn comment() -> bool { false }
const TEXT: &str = "extern \\"C\\" fn string() -> bool { false }";
"""),
            [],
        )

    def test_transparent_wrappers_follow_the_field_return_abi(self) -> None:
        for scalar, failures in (("bool", 1), ("u8", 0)):
            for field in ("(pub Scalar);", "{ pub value: Scalar, }"):
                with self.subTest(scalar=scalar, field=field):
                    files = {
                        "types.rs": f"""type Scalar = ({scalar});
#[repr(transparent)]
#[derive(Clone, Copy)]
pub struct Flag {field}
#[repr(transparent)]
pub(crate) struct Outer(pub(crate) Flag);
type Result = Outer;
""",
                        "entry.rs": 'extern "C" fn entry() -> types::Result { todo!() }',
                    }
                    self.assertEqual(len(checker.violations(files)), failures)
        self.assertEqual(
            self.check('struct Flag(bool); extern "C" fn entry() -> Flag { todo!() }'),
            [],
        )

    def test_macro_definitions_and_return_type_arguments(self) -> None:
        self.assertEqual(
            len(
                self.check("""macro_rules! entry {
    ($name:ident) => { extern "C" fn $name() -> bool { false } };
}""")
            ),
            1,
        )
        self.assertEqual(
            len(
                self.check("""macro_rules! entry {
    ($name:ident, $ret:ty) => { extern "C" fn $name() -> $ret { 0 } };
}
entry!(test => bool);
""")
            ),
            1,
        )

    def test_rust_only_service_mocks_are_excluded(self) -> None:
        self.assertEqual(
            self.check("""#[cfg(test)]
mod tests {
    extern "C" fn mock() -> bool { true }
}
#[cfg(test)]
extern "C" fn fixture() -> bool { true }
"""),
            [],
        )


class ScopedEnumParameterTests(unittest.TestCase):
    ENUMS = """enum class Kind : uint8_t { A, B };
enum class Signed : std::int16_t;
enum class Wide : uint32_t { A };
enum class Plain { A };
enum Unscoped : uint8_t { U };
using Alias = Kind;
"""

    def check(self, source: str, path: str = "src/entry.h") -> list[str]:
        return checker.scoped_enum_parameters({"src/types.h": self.ENUMS, path: source})

    def test_exports_take_the_base_integer(self) -> None:
        for parameter, failures in (
            ("Kind kind", 1),
            ("Kind", 1),
            ("const ::Kind kind", 1),
            ("Owner::Signed", 1),
            ("Alias kind", 1),
            ("uint8_t kind", 0),
            ("Kind *kind", 0),
            ("const Kind &kind", 0),
            ("Wide wide", 0),
            ("Plain plain", 0),
            ("Unscoped unscoped", 0),
        ):
            for source in (
                f'extern "C" {{\nvoid openttd_rust_f(int, {parameter});\n}}',
                f'extern "C" void openttd_rust_f({parameter}, int);',
            ):
                with self.subTest(source=source):
                    self.assertEqual(len(self.check(source)), failures)

    def test_callbacks_in_both_directions(self) -> None:
        for path, source, failures in (
            ("src/rust/a_table.h", "struct T { void (*visit)(void *, Kind); };", 1),
            ("generated-abi/a.h", "struct T { void (*visit)(Kind) noexcept; };", 1),
            ("src/a.h", "using F = void (OPENTTD_RUST_CALL *)(Kind);", 1),
            ("src/a.h", 'extern "C" void openttd_rust_f(void (*visit)(Kind));', 1),
            ("src/a.cpp", 'extern "C" void openttd_cpp_f(Kind kind) { g(kind); }', 1),
            ("src/rust/a_table.h", "struct T { void (*visit)(uint8_t); };", 0),
            ("src/a.h", "using Internal = void (*)(Kind);", 0),
        ):
            with self.subTest(source=source):
                self.assertEqual(len(self.check(source, path)), failures)

    def test_named_function_types_that_the_boundary_uses(self) -> None:
        for alias in (
            "using F = void({}) noexcept;",
            "using F = void (*)({});",
            "typedef void F({});",
            "typedef void (*F)({});",
            "using G = void({}); using F = G *;",
        ):
            for use, parameter, failures in (
                ('extern "C" void openttd_rust_f(F *visit);', "int, Kind kind", 1),
                ('extern "C" { extern F openttd_rust_f; }', "Kind", 1),
                ('extern "C" void openttd_rust_f(F *visit);', "uint8_t kind", 0),
                ("void Internal(F *visit);", "Kind kind", 0),
            ):
                source = f"{alias.format(parameter)}\n{use}"
                with self.subTest(source=source):
                    self.assertEqual(len(self.check(source)), failures)
        header = {"src/types.h": self.ENUMS + "using F = void(Kind);"}
        table = {"src/rust/a_table.h": "struct T { F *visit; };"}
        self.assertEqual(len(checker.scoped_enum_parameters(header | table)), 1)
        self.assertEqual(checker.scoped_enum_parameters(header), [])

    def test_cpp_functions_calls_and_comments_are_allowed(self) -> None:
        self.assertEqual(
            self.check("""inline void F(Kind kind) { openttd_rust_f(to_underlying(kind)); }
extern "C" {
/* void openttd_rust_g(Kind kind); */
void openttd_rust_f(uint8_t kind); // not a Kind
extern "C++" inline void G(Kind kind) { openttd_rust_f(to_underlying(kind)); }
extern "C++" void H(Kind kind);
static_assert(sizeof(Kind) == alignof(Kind));
inline void I() { openttd_rust_f(to_underlying(Kind::A)); }
}
extern "C" void __real__Z1F4Kind(Kind kind);
extern "C" void __wrap__Z1F4Kind(Kind kind) { __real__Z1F4Kind(kind); }
"""),
            [],
        )

    def test_a_violation_names_its_line(self) -> None:
        found = self.check('extern "C" {\nvoid f();\nvoid g(Kind kind);\n}')
        self.assertEqual(len(found), 1)
        self.assertTrue(found[0].startswith("src/entry.h:3: "), found)


if __name__ == "__main__":
    unittest.main()
