"""
Script to scan the OpenTTD's script API for functions that miss checks for the
function being called from the right mode (deity or company mode).

A function is considered dangerous when it runs a command or reads the script's
company:
- in C++ (src/script/api/*.cpp), when it calls either ScriptObject::Command or
  ScriptObject::GetCompany;
- in Rust (rust/openttd-kernels/src/script_*.rs), when it writes a CommandPlan or
  calls script_host::get_company.

When one of the mode enforcement macros from script_error.hpp, i.e. EnforceDeityMode,
EnforceCompanyModeValid or EnforceDeityOrCompanyModeValid, are called in the function,
then we consider that the function has mode enforcement. In Rust that is one of their
counterparts from script_error.rs, or a helper named enforce_* that calls one.

A dangerous Rust function without enforcement makes its callers dangerous instead, up to
the C++ function that calls its export: a helper may leave the check to all its callers.

Any dangerous function for which no enforcement is found are emitted as errors, and so
is a scan that finds too few dangerous functions to have read the whole API. The scan
relies on rustfmt's layout: an item ends at the first closing brace in its own column.
"""

import re
import sys
from pathlib import Path
from typing import NamedTuple

CPP_SOURCES = "src/script/api/*.cpp"
RUST_SOURCES = "rust/openttd-kernels/src"

# The fewest dangerous functions with enforcement a scan of the whole API finds. The
# original has 181. When a port moves some to where this script does not look, teach the
# script to look there instead of lowering this.
MINIMUM_CHECKED = 170

# Skip a number of files that yield only false positives
CPP_SKIPPED = ("script_object.cpp", "script_companymode.cpp", "script_controller.cpp", "script_game.cpp")
RUST_SKIPPED = ("script_object", "script_companymode", "script_host")

CPP_ENFORCEMENT = re.compile(
    r"\t(EnforceDeityMode|EnforceCompanyModeValid|EnforceCompanyModeValid_Void|EnforceDeityOrCompanyModeValid|EnforceDeityOrCompanyModeValid_Void)\("
)
CPP_DANGEROUS = re.compile(r"ScriptObject::Command|ScriptObject::GetCompany")

RUST_ENFORCEMENT = {"enforce_deity_mode", "enforce_company_mode_valid", "enforce_deity_or_company_mode_valid"}
RUST_DANGEROUS = re.compile(r"plan\s*\.write(_with_callback)?\(|\bscript_host::get_company\(\)")
RUST_COMMENT = re.compile(r"//.*|/\*(?s:.*?)\*/")
# An item only tests see: one line, a declaration up to its semicolon, or up to its closing brace.
RUST_TEST_ITEM = re.compile(
    r"^( *)#\[cfg\(test\)\] *\n(?:\1#\[.*\] *\n)*"
    r"(?:.*[;},] *$|\1(?:pub(?:\(\w+\))? )?(?:use|static|const(?! fn)) (?s:.*?); *$|(?s:.*?)^\1\}.*$)",
    re.MULTILINE,
)
# The names a file takes from another file of the API, in one use declaration.
RUST_IMPORT = re.compile(r"\buse crate::(script_\w+)::(\{(?s:.*?)\}|\w+);")
# A function's indentation, name, and text up to its closing brace.
RUST_FUNCTION = re.compile(
    r"^( *)(?:pub(?:\(\w+\))? )?(?:const )?(?:unsafe )?(?:extern \"C\" )?fn (\w+)"
    r"(.*[;}] *$|(?s:.*?)^\1\} *$)",
    re.MULTILINE,
)


class RustFunction(NamedTuple):
    path: Path
    module: str
    name: str
    body: str
    imports: frozenset


class CppFunction(NamedTuple):
    path: Path
    name: str
    enforced: bool
    dangerous: bool
    body: str


def cpp_functions(root):
    """The functions of the C++ API, each up to the line with only a closing bracket."""
    for path in sorted(root.glob(CPP_SOURCES)):
        if path.name in CPP_SKIPPED:
            continue
        name, body = "", []
        for line in path.read_text().splitlines():
            # Line does not start with a tab and have <word>::<word>. That looks like the begin of a function.
            if re.match(r"^[^\t].*\w::\w", line):
                name, body = line.replace("/* static */ ", ""), []
                continue
            body.append(line)
            if line == "}":
                yield CppFunction(
                    path.relative_to(root),
                    name,
                    any(CPP_ENFORCEMENT.match(text) for text in body),
                    any(CPP_DANGEROUS.search(text) for text in body),
                    "\n".join(body),
                )
                body = []


def rust_functions(root):
    """The functions of the ported API outside its tests."""
    sources = root / RUST_SOURCES
    for path in sorted([*sources.glob("script_*.rs"), *sources.glob("script_*/**/*.rs")]):
        module = path.relative_to(sources).parts[0].removesuffix(".rs")
        if module in RUST_SKIPPED or path.name.endswith("tests.rs"):
            continue
        text = RUST_TEST_ITEM.sub("", RUST_COMMENT.sub("", path.read_text()))
        imports = frozenset(
            (source, name) for source, names in RUST_IMPORT.findall(text) for name in re.findall(r"\w+", names)
        )
        for match in RUST_FUNCTION.finditer(text):
            yield RustFunction(path.relative_to(root), module, match[2], match[3], imports)


def rust_enforced(functions):
    """The functions that call an enforcement function, or a helper enforce_* that does."""
    names = {None: set(RUST_ENFORCEMENT)}
    while True:
        enforced = {
            function
            for function in functions
            if any(re.search(rf"\b{name}\(", function.body) for name in names[None] | names.get(function.module, set()))
        }
        # A helper is known in its own module only, so no other module's namesake counts.
        helpers = {None: set(RUST_ENFORCEMENT)}
        for function in enforced:
            if function.name.startswith("enforce_"):
                helpers.setdefault(function.module, set()).add(function.name)
        if helpers == names:
            return enforced
        names = helpers


def rust_callers(function, functions):
    """The functions that name this one: by its module's path, or alone in its module or where it is imported."""
    path = re.compile(rf"\b{function.module}::{function.name}\b")
    alone = re.compile(rf"\b{function.name}\b")
    return [
        other
        for other in functions
        if other is not function
        and (
            alone.search(other.body)
            if other.module == function.module or (function.module, function.name) in other.imports
            else path.search(other.body)
        )
    ]


def check(root):
    """The errors, and the number of dangerous functions found with enforcement."""
    errors = []
    checked = set()
    cpp = list(cpp_functions(root))
    rust = list(rust_functions(root))

    for function in cpp:
        if function.dangerous:
            if function.enforced:
                checked.add(function)
            else:
                errors.append(f"{function.path}: {function.name}")

    enforced = rust_enforced(rust)
    pending = [function for function in rust if RUST_DANGEROUS.search(function.body)]
    seen = set(pending)
    while pending:
        function = pending.pop()
        if function in enforced:
            checked.add(function)
            continue
        callers = rust_callers(function, rust)
        native = [
            other
            for other in cpp
            if function.name.startswith("openttd_rust_") and re.search(rf"\b{function.name}\b", other.body)
        ]
        checked.update(other for other in native if other.enforced)
        errors.extend(
            f"{other.path}: {other.name} (calls {function.name})" for other in native if not other.enforced
        )
        # Without a caller to hold the check, or with one this scan cannot see, the function must.
        if not callers and not native:
            errors.append(f"{function.path}: {function.name}")
        pending.extend(other for other in callers if other not in seen)
        seen.update(callers)

    return sorted(set(errors)), len(checked)


def main():
    errors, checked = check(Path("."))

    if errors:
        print("Mode enforcement was expected in the following files/functions:")
        print("\n".join(errors))
        sys.exit(1)

    if checked < MINIMUM_CHECKED:
        print(f"Only {checked} functions that need mode enforcement were found, expected at least {MINIMUM_CHECKED}")
        sys.exit(1)

    print(f"OK ({checked} functions)")


if __name__ == "__main__":
    main()
