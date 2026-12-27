"""Executable replacement registration for retiring native evidence (#736).

Each migration/evidence-replacements/*.json is a list of per-file records:
{"retires": ["source:src/tests/example.cpp", "ctest:original test name"],
 "oracle": "Pinned original inputs, trace provenance and retained observations",
 "observations": {"named behavior": ["rust:lib:module::tests::case",
                                       "scenario:default-scenario-name"]}}

An optional "platform" says where the original evidence was captured: "linux" for
observations the original probe could make only there (for example glibc locale
behaviour), "64-bit" for oracles whose size_t-dependent outputs were captured on a
64-bit original. The Rust tests carry their own `cfg`.

Use rust:<lib or auto-discovered integration target>:<exact test name>.
A case:DRIVER: LINE identity retires part of a comparison that keeps running: LINE
is the summary line harness-inventory.json recorded before the transfer.
Every observation needs a destination. Review establishes that these names carry
all original observations; `errors` establishes that each is a test that is not
ignored, and `cargo test --workspace` runs every such test once.
No manifest is needed until a component transfers evidence.
"""

import argparse
import itertools
import json
import re
import sys
from collections.abc import Sequence
from pathlib import Path
from typing import NotRequired, TypedDict

ROOT = Path(__file__).resolve().parents[1]
MANIFESTS = "migration/evidence-replacements/*.json"
NATIVE_SUFFIXES = {".cpp", ".cc", ".cxx", ".h", ".hpp", ".inc"}


class Replacement(TypedDict):
    retires: list[str]
    oracle: str
    observations: dict[str, list[str]]
    platform: NotRequired[str]


PLATFORMS = frozenset({"linux", "64-bit"})
# Original CTest cases deleted without a replacement, since no change to our code
# could fail them.
DROPPED_CASES = frozenset(
    {
        # Compares constants of an enum the test itself declares with a fixed type.
        "EnumOverOptimisation_BoundsCheck",
    }
)


def load(root: Path = ROOT) -> list[Replacement]:
    records: list[Replacement] = []
    for path in sorted(root.glob(MANIFESTS)):
        value = json.loads(path.read_text())
        if not isinstance(value, list) or not value:
            raise ValueError(f"{path.name}: expected nonempty replacement records")
        for record in value:
            if (
                not isinstance(record, dict)
                or set(record) - {"platform"} != {"retires", "oracle", "observations"}
                or record.get("platform", "linux") not in PLATFORMS
                or not isinstance(record["retires"], list)
                or not record["retires"]
                or not all(isinstance(item, str) for item in record["retires"])
                or not isinstance(record["oracle"], str)
                or not record["oracle"].strip()
                or not isinstance(record["observations"], dict)
                or not record["observations"]
            ):
                raise ValueError(f"{path.name}: incomplete replacement contract")
            for name, checks in record["observations"].items():
                if (
                    not name.strip()
                    or not isinstance(checks, list)
                    or not checks
                    or not all(isinstance(check, str) for check in checks)
                ):
                    raise ValueError(f"{path.name}: empty observation {name!r}")
            records.append(record)
    return records


def destinations(records: Sequence[Replacement]) -> set[str]:
    return {
        check
        for record in records
        for checks in record["observations"].values()
        for check in checks
    }


def check_rust_name(check: str, root: Path = ROOT) -> None:
    """Raise unless the check names one test of the library or of a Cargo test target."""
    parts = check.split(":", 2)
    if (
        len(parts) != 3
        or parts[0] != "rust"
        or not re.fullmatch(r"[A-Za-z_]\w*(?:::[A-Za-z_]\w*)*", parts[2])
    ):
        raise ValueError(f"invalid Rust replacement: {check}")
    target = parts[1]
    if target == "lib":
        return
    if not re.fullmatch(r"[\w-]+", target) or not any(
        path.is_file()
        for path in (
            root / f"rust/openttd-kernels/tests/{target}.rs",
            root / f"rust/openttd-kernels/tests/{target}/main.rs",
        )
    ):
        raise ValueError(f"missing auto-discovered Rust test target: {target}")


PUBLIC = r"(?:pub(?:\([^)]*\))? )?"


def module_line(lines: list[str], indent: str, name: str) -> tuple[int, str] | None:
    """Where a module is declared at this indent, and whether its body follows (`{`) or
    is in another file (`;`)."""
    for number, line in enumerate(lines):
        if f"mod {name}" in line and (
            end := re.match(rf"{indent}{PUBLIC}mod {name}\s*([;{{])", line)
        ):
            return number, end[1]
    return None


def runs_as_test(lines: list[str], indent: str, name: str) -> bool:
    """Whether a function of this name at this indent is a test that is not ignored."""
    for number, line in enumerate(lines):
        if not line.startswith(indent) or f"fn {name}(" not in line:
            continue
        if not re.match(rf"{PUBLIC}fn {name}\(", line[len(indent) :]):
            continue
        above = number
        while above and not re.fullmatch(r"|.*[;{}]", lines[above - 1].strip()):
            above -= 1
        attributes = "\n".join(lines[above:number])
        if "#[test]" in attributes and "#[ignore" not in attributes:
            return True
    return False


def has_test(check: str, root: Path) -> bool:
    """Whether the sources hold the test a check names, and not as an ignored one.

    Reads text alone, by the indents that `cargo fmt` gives, so a name that matches
    nothing fails before anything is built (#1411)."""
    _, target, name = check.split(":", 2)
    *modules, function = name.split("::")
    crates = ("openttd-kernels", "openttd-gui")
    return any(
        crate_has_test(root / "rust" / crate, target, modules, function)
        for crate in crates
    )


def crate_has_test(crate: Path, target: str, modules: list[str], function: str) -> bool:
    """Whether a target of one crate holds the test."""
    file = crate / ("src/lib.rs" if target == "lib" else f"tests/{target}.rs")
    if not file.is_file():
        file = crate / f"tests/{target}/main.rs"
    if not file.is_file():
        return False
    # Where the files of the current module's own modules are.
    folder = file.parent
    lines, indent = file.read_text(encoding="utf-8").splitlines(), ""
    for module in modules:
        declared = module_line(lines, indent, module)
        if declared is None:
            return False
        number, end = declared
        if end == "{":
            # `mod name {}` closes on its own line.
            rest = [] if lines[number].endswith("}") else lines[number + 1 :]
            body = itertools.takewhile(f"{indent}}}".__ne__, rest)
            lines, indent = list(body), indent + "    "
            folder /= module
            continue
        path = re.fullmatch(r'\s*#\[path = "([^"]+)"\]', lines[number - 1])
        if path:
            file = file.parent / path[1]
            folder = file.parent
        else:
            file, folder = folder / f"{module}.rs", folder / module
            if not file.is_file():
                file = folder / "mod.rs"
        if not file.is_file():
            return False
        lines, indent = file.read_text(encoding="utf-8").splitlines(), ""
    return runs_as_test(lines, indent, function)


def destination_errors(
    check: str, default: Sequence[str] | None, root: Path
) -> list[str]:
    if check.startswith("scenario:"):
        scenario = check.removeprefix("scenario:")
        if not scenario.strip() or (default is not None and scenario not in default):
            return [f"replacement is not a default harness scenario: {check}"]
    else:
        try:
            check_rust_name(check, root)
        except ValueError as error:
            return [str(error)]
        if not has_test(check, root):
            return [f"no such Rust test, or an ignored one: {check}"]
    return []


def errors(
    records: Sequence[Replacement],
    default: Sequence[str] | None,
    root: Path | None = None,
) -> list[str]:
    root = ROOT if root is None else root
    found = []
    owners: set[str] = set()
    for record in records:
        for retired in record["retires"]:
            if not re.fullmatch(
                r"(?:source|target|ctest|case|comparison|scenario):.+", retired
            ):
                found.append(f"invalid retired evidence identity: {retired}")
            if retired in owners:
                found.append(f"duplicate replacement owner: {retired}")
            owners.add(retired)
            # CMake drops every retired source from its target, so a partial
            # transfer that names a kept file would silently stop building
            # its remaining cases; partial transfers retire ctest: names.
            if (
                retired.startswith("source:")
                and (root / retired.removeprefix("source:")).exists()
            ):
                found.append(f"retired source still exists: {retired}")
    for check in sorted(destinations(records)):
        found.extend(destination_errors(check, default, root))
    # A reference CTest case is replaced by a Rust test, not by a scenario that a
    # later job runs.
    for record in records:
        if any(item.startswith("ctest:") for item in record["retires"]) and any(
            not any(check.startswith("rust:") for check in checks)
            for checks in record["observations"].values()
        ):
            found.append("reference CTest observations require Rust test replacements")
    return found


def missing(retired: Sequence[str], records: Sequence[Replacement]) -> list[str]:
    registered = {item for record in records for item in record["retires"]}
    return [
        f"missing replacement contract: {item}"
        for item in retired
        if item not in registered
    ]


def ctest_errors(
    reference: set[str], candidate: set[str], records: Sequence[Replacement]
) -> list[str]:
    """Accept a missing reference name only when each observation has a Rust test;
    `errors` has checked that those tests exist."""
    found = []
    for name in sorted(reference - candidate - DROPPED_CASES):
        matches = [record for record in records if f"ctest:{name}" in record["retires"]]
        if not matches or any(
            not any(check.startswith("rust:") for check in checks)
            for record in matches
            for checks in record["observations"].values()
        ):
            found.append(
                f"Candidate removed reference test without executable replacement: {name}"
            )
    return found


def cmake(records: Sequence[Replacement]) -> str:
    lines = ["# Generated by tools/evidence_replacements.py; do not edit."]

    # Bracket quoting preserves CTest names without interpreting CMake syntax.
    def quote(value: str) -> str:
        if "]=]" in value:
            raise ValueError(f"unsupported CMake delimiter in {value!r}")
        return f"[=[{value}]=]"

    sources = sorted(
        {
            item.removeprefix("source:")
            for record in records
            for item in record["retires"]
            if item.startswith("source:")
        }
    )
    lines.append("set(EVIDENCE_RETIRED_SOURCES " + " ".join(map(quote, sources)) + ")")
    return "\n".join(lines) + "\n"


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cmake", type=Path, required=True)
    args = parser.parse_args()
    records = load()
    # Configuring does not import the simulation runtime: Quick CI validates
    # default scenario membership against the live harness.
    found = errors(records, None)
    if found:
        sys.exit("\n".join(found))
    args.cmake.write_text(cmake(records))


if __name__ == "__main__":
    main()
