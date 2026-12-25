"""Executable replacement registration for retiring native evidence (#736).

Each migration/evidence-replacements/*.json is a list of per-file records:
{"retires": ["source:src/tests/example.cpp", "ctest:original test name"],
 "oracle": "Pinned original inputs, trace provenance and retained observations",
 "observations": {"named behavior": ["rust:lib:module::tests::case",
                                       "scenario:default-scenario-name"]}}

An optional "platform" registers the record's Rust checks only where the
original evidence was captured: "linux" for observations the original probe could
make only there (for example glibc locale behaviour), "64-bit" for oracles whose
size_t-dependent outputs were captured on a 64-bit original.

Use rust:<lib or auto-discovered integration target>:<exact test name>.
A case:DRIVER: LINE identity retires part of a comparison that keeps running: LINE
is the summary line harness-inventory.json recorded before the transfer.
Every observation needs a destination. Review establishes that these names carry
all original observations; registration establishes that they actually execute.
No manifest is needed until a component transfers evidence.
"""

import argparse
import itertools
import json
import os
import re
import subprocess
import sys
import time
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


PLATFORMS = {
    "linux": 'CMAKE_SYSTEM_NAME STREQUAL "Linux"',
    "64-bit": "CMAKE_SIZEOF_VOID_P EQUAL 8",
}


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


def rust_selector(check: str, root: Path = ROOT) -> list[str]:
    parts = check.split(":", 2)
    if (
        len(parts) != 3
        or parts[0] != "rust"
        or not re.fullmatch(r"[A-Za-z_]\w*(?:::[A-Za-z_]\w*)*", parts[2])
    ):
        raise ValueError(f"invalid Rust replacement: {check}")
    target, name = parts[1:]
    if target == "lib":
        return ["--lib", name]
    if not re.fullmatch(r"[\w-]+", target) or not any(
        path.is_file()
        for path in (
            root / f"rust/openttd-kernels/tests/{target}.rs",
            root / f"rust/openttd-kernels/tests/{target}/main.rs",
        )
    ):
        raise ValueError(f"missing auto-discovered Rust test target: {target}")
    return ["--test", target, name]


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

    Reads text alone, by the indents that `cargo fmt` gives: CTest runs Cargo for each
    check, so it finds a name that matches nothing only after the native build (#1411)."""
    _, target, name = check.split(":", 2)
    *modules, function = name.split("::")
    crate = root / "rust/openttd-kernels"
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
            rust_selector(check, root)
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
    # Reference CTest verification runs before simulation: its replacement must
    # be a registered Rust CTest, not a promise to run a scenario later.
    for record in records:
        if any(item.startswith("ctest:") for item in record["retires"]) and any(
            not any(check.startswith("rust:") for check in checks)
            for checks in record["observations"].values()
        ):
            found.append("reference CTest observations require Rust CTest replacements")
    return found


def missing(retired: Sequence[str], records: Sequence[Replacement]) -> list[str]:
    registered = {item for record in records for item in record["retires"]}
    return [
        f"missing replacement contract: {item}"
        for item in retired
        if item not in registered
    ]


def ctest_name(check: str) -> str:
    return f"evidence-{check}"


def ctest_errors(
    reference: set[str], candidate: set[str], records: Sequence[Replacement]
) -> list[str]:
    """Accept a missing reference name only when all its Rust checks ran in CTest."""
    found = []
    for name in sorted(reference - candidate):
        matches = [record for record in records if f"ctest:{name}" in record["retires"]]
        if (
            not matches
            or any(
                not any(check.startswith("rust:") for check in checks)
                for record in matches
                for checks in record["observations"].values()
            )
            or any(
                ctest_name(check) not in candidate
                for record in matches
                for check in destinations([record])
                if check.startswith("rust:")
            )
        ):
            found.append(
                f"Candidate removed reference test without executable replacement: {name}"
            )
    return found


def cargo_test(
    root: Path, cargo: str, target_dir: Path | None
) -> tuple[list[str], dict[str, str]]:
    """The Cargo command and environment that build and run the Rust checks. A
    CARGO_TARGET_DIR already set wins over target_dir.

    Cargo reads the dependencies' sources from CARGO_HOME, and compiles all of
    them again when that has changed. A `ctest` started outside the driver's
    environment shares the target folder with the driver's Cargo runs, so without
    the driver's homes each rebuilt what the other had, under doc tests that hold
    no lock (#1411)."""
    import migration

    env = os.environ.copy()
    driver = migration.environment()
    env |= {k: driver[k] for k in ("CARGO_HOME", "RUSTUP_HOME") if k in driver}
    env.setdefault("CARGO_TARGET_DIR", str(target_dir or root / "build-rust/cargo"))
    sanitized: list[str] = []
    if "RUSTFLAGS" in env:
        # A sanitized run's flags: build as its Cargo tests do, reusing them.
        if env["RUSTFLAGS"] == migration.RUST_SANITIZER_FLAGS:
            sanitized = migration.sanitized_cargo_options()
            env |= migration.SANITIZED_TEST_ENVIRONMENT
    command = [
        cargo,
        "test",
        "--manifest-path",
        str(root / "Cargo.toml"),
        "--locked",
        "-p",
        "openttd-kernels",
        *sanitized,
    ]
    return command, env


def build_rust(
    root: Path = ROOT, cargo: str = "cargo", target_dir: Path | None = None
) -> None:
    """Build every test executable run_rust runs, so no CTest limit covers the build."""
    command, env = cargo_test(root, cargo, target_dir)
    start = time.monotonic()
    result = subprocess.run([*command, "--no-run"], cwd=root, env=env)
    print(f"Rust test build took {time.monotonic() - start:.1f} s", flush=True)
    if result.returncode:
        sys.exit(result.returncode)


def run_rust(
    check: str, root: Path = ROOT, cargo: str = "cargo", target_dir: Path | None = None
) -> None:
    """Cargo succeeds with zero matches; require an exact, nonempty test run."""
    command, env = cargo_test(root, cargo, target_dir)
    result = subprocess.run(
        [*command, *rust_selector(check, root), "--", "--exact"],
        cwd=root,
        env=env,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
    )
    print(result.stdout, end="", flush=True)
    if result.returncode or not re.search(
        r"test result: ok\. [1-9]\d* passed; 0 failed; 0 ignored;", result.stdout
    ):
        raise RuntimeError(f"Rust replacement failed or ran no tests: {check}")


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
    for check in sorted(destinations(records)):
        if not check.startswith("rust:"):
            continue
        # A check is platform-limited only when every record naming it shares
        # one platform.
        platforms = {
            record.get("platform")
            for record in records
            if check in destinations([record])
        }
        only = next(iter(platforms)) if len(platforms) == 1 else None
        condition = PLATFORMS[only] if only else None
        if condition:
            lines.append(f"if({condition})")
        lines.append(
            f"add_test(NAME {quote(ctest_name(check))} COMMAND "
            '"${Python3_EXECUTABLE}" "${CMAKE_SOURCE_DIR}/tools/evidence_replacements.py" '
            '--cargo "${CARGO_EXECUTABLE}" --target-dir "${CMAKE_BINARY_DIR}/cargo" '
            f"--run-rust {quote(check)})"
        )
        lines.append(
            f"set_tests_properties({quote(ctest_name(check))} PROPERTIES RUN_SERIAL TRUE)"
        )
        if condition:
            lines.append("endif()")
    return "\n".join(lines) + "\n"


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    choice = parser.add_mutually_exclusive_group(required=True)
    choice.add_argument("--cmake", type=Path)
    choice.add_argument("--run-rust")
    choice.add_argument(
        "--build-rust",
        action="store_true",
        help="build the Rust checks' test executables without running them",
    )
    parser.add_argument("--cargo", default="cargo")
    parser.add_argument("--target-dir", type=Path)
    args = parser.parse_args()
    if args.run_rust:
        run_rust(args.run_rust, cargo=args.cargo, target_dir=args.target_dir)
    elif args.build_rust:
        build_rust(cargo=args.cargo, target_dir=args.target_dir)
    else:
        records = load()
        # Configuring does not import the simulation runtime: Quick CI validates
        # default scenario membership against the live harness.
        found = errors(records, None)
        if found:
            sys.exit("\n".join(found))
        args.cmake.write_text(cmake(records))


if __name__ == "__main__":
    main()
