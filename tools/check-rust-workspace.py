#!/usr/bin/env python3
"""Verify Rust workspace hygiene, dependency inheritance, glob re-exports and feature powersets.

Implements the workspace checks from Microsoft's Pragmatic Rust Guidelines (ADR 0058):
- M-CARGO-WORKSPACE & M-CRATES-IN-WORKSPACE: every crate under `rust/` is a workspace member
  with `publish = false`, `[lints] workspace = true`, workspace-inherited metadata, and
  dependencies declared in root `[workspace.dependencies]` (with `default-features = false` and
  exact `=` pins on external crates).
- M-STATIC-VERIFICATION (unused deps): every crate dependency is referenced by its sources.
- M-NO-GLOB-REEXPORTS: no `pub use ...::*` glob re-exports in non-test Rust sources.
- M-FEATURES-ADDITIVE (`--feature-powerset`): every feature combination of every member crate
  compiles cleanly under `cargo check --locked`.
"""

import argparse
import itertools
import re
import subprocess
import tomllib
from dataclasses import dataclass
from pathlib import Path
from typing import Any

from code_lines import without_comments

import migration

ROOT = Path(__file__).resolve().parents[1]
GLOB_REEXPORT = re.compile(r"(?m)^\s*pub(?:\s*\([^)]*\))?\s+use\s+[^;]*\*[^;]*;")
DEPENDENCY_SECTIONS = ("dependencies", "build-dependencies", "dev-dependencies")
INHERITED_PACKAGE_FIELDS = ("edition", "rust-version", "license")


@dataclass(frozen=True)
class CrateInfo:
    name: str
    rel_dir: str
    manifest: dict[str, Any]


def load_toml(path: Path) -> dict[str, Any]:
    return tomllib.loads(path.read_text(encoding="utf-8"))


def check_workspace_dependencies(ws_deps: dict[str, Any]) -> list[str]:
    errors: list[str] = []
    for dep_name, spec in sorted(ws_deps.items()):
        if not isinstance(spec, dict):
            errors.append(
                f"Cargo.toml: [workspace.dependencies].{dep_name} must be a table"
            )
            continue
        if "path" in spec:
            continue
        version = spec.get("version")
        if not isinstance(version, str) or not version.startswith("="):
            errors.append(
                f"Cargo.toml: external workspace dependency {dep_name!r} must use an exact '=x.y.z' pin"
            )
        if spec.get("default-features") is not False:
            errors.append(
                f"Cargo.toml: external workspace dependency {dep_name!r} must set default-features = false"
            )
    return errors


def check_workspace_manifest(
    root: Path, workspace: dict[str, Any]
) -> tuple[list[str], list[CrateInfo]]:
    errors: list[str] = []
    members = workspace.get("members", [])
    member_set = set(members)
    discovered = sorted(
        str(p.parent.relative_to(root).as_posix())
        for p in (root / "rust").glob("*/Cargo.toml")
    )
    errors.extend(
        f"{rel}/Cargo.toml is not listed in [workspace.members]"
        for rel in discovered
        if rel not in member_set
    )
    errors.extend(
        f"workspace member {rel} has no Cargo.toml"
        for rel in members
        if not (root / rel / "Cargo.toml").is_file()
    )
    errors.extend(check_workspace_dependencies(workspace.get("dependencies", {})))

    crates: list[CrateInfo] = []
    for rel in members:
        manifest_path = root / rel / "Cargo.toml"
        if not manifest_path.is_file():
            continue
        manifest = load_toml(manifest_path)
        name = str(manifest.get("package", {}).get("name", rel))
        crates.append(CrateInfo(name=name, rel_dir=rel, manifest=manifest))
    return errors, crates


def check_member_manifest(crate: CrateInfo, ws_deps: dict[str, Any]) -> list[str]:
    errors: list[str] = []
    manifest_rel = f"{crate.rel_dir}/Cargo.toml"
    pkg = crate.manifest.get("package", {})
    if pkg.get("publish") is not False:
        errors.append(f"{manifest_rel}: package.publish must be false")
    for field in INHERITED_PACKAGE_FIELDS:
        val = pkg.get(field)
        if not isinstance(val, dict) or val.get("workspace") is not True:
            errors.append(
                f"{manifest_rel}: package.{field} must inherit workspace = true"
            )
    lints = crate.manifest.get("lints")
    if not isinstance(lints, dict) or lints.get("workspace") is not True:
        errors.append(f"{manifest_rel}: [lints] must set workspace = true")

    for section in DEPENDENCY_SECTIONS:
        deps = crate.manifest.get(section, {})
        if not isinstance(deps, dict):
            continue
        for dep_name, spec in sorted(deps.items()):
            if not isinstance(spec, dict) or spec.get("workspace") is not True:
                errors.append(
                    f"{manifest_rel}: [{section}].{dep_name} must inherit workspace = true"
                )
            elif dep_name not in ws_deps:
                errors.append(
                    f"{manifest_rel}: [{section}].{dep_name} missing from root [workspace.dependencies]"
                )
    return errors


def crate_source_corpus(crate_dir: Path, include_build: bool) -> str:
    parts: list[str] = []
    src_dir = crate_dir / "src"
    if src_dir.is_dir():
        for path in sorted(src_dir.rglob("*.rs")):
            parts.append(without_comments(path.read_text(encoding="utf-8"), str(path)))
    tests_dir = crate_dir / "tests"
    if tests_dir.is_dir():
        for path in sorted(tests_dir.rglob("*.rs")):
            parts.append(without_comments(path.read_text(encoding="utf-8"), str(path)))
    if include_build:
        build_rs = crate_dir / "build.rs"
        if build_rs.is_file():
            parts.append(
                without_comments(build_rs.read_text(encoding="utf-8"), str(build_rs))
            )
    return "\n".join(parts)


def check_unused_dependencies(root: Path, crate: CrateInfo) -> list[str]:
    errors: list[str] = []
    crate_dir = root / crate.rel_dir
    src_corpus = crate_source_corpus(crate_dir, include_build=False)
    build_rs = crate_dir / "build.rs"
    build_corpus = (
        without_comments(build_rs.read_text(encoding="utf-8"), str(build_rs))
        if build_rs.is_file()
        else ""
    )
    for section, corpus in (
        ("dependencies", src_corpus),
        ("dev-dependencies", src_corpus),
        ("build-dependencies", build_corpus),
    ):
        deps = crate.manifest.get(section, {})
        if not isinstance(deps, dict):
            continue
        for dep_name in sorted(deps):
            ident = dep_name.replace("-", "_")
            if not re.search(rf"\b{re.escape(ident)}\b", corpus):
                errors.append(
                    f"{crate.rel_dir}/Cargo.toml: unused dependency {dep_name!r} in [{section}]"
                )
    return errors


def check_glob_reexports(root: Path, crate: CrateInfo) -> list[str]:
    errors: list[str] = []
    src_dir = root / crate.rel_dir / "src"
    if not src_dir.is_dir():
        return errors
    for path in sorted(src_dir.rglob("*.rs")):
        rel = path.relative_to(root).as_posix()
        text = path.read_text(encoding="utf-8")
        clean = without_comments(text, rel, strings=True)
        for match in GLOB_REEXPORT.finditer(clean):
            line = clean[: match.start()].count("\n") + 1
            errors.append(
                f"{rel}:{line}: glob re-export is forbidden (M-NO-GLOB-REEXPORTS); list exported items explicitly"
            )
    return errors


def check_feature_powerset(root: Path, crates: list[CrateInfo]) -> list[str]:
    errors: list[str] = []
    env = migration.driver_environment()
    for crate in crates:
        features = sorted(crate.manifest.get("features", {}).keys())
        if not features:
            continue
        for size in range(len(features) + 1):
            for combo in itertools.combinations(features, size):
                cmd = [
                    "cargo",
                    "check",
                    "--package",
                    crate.name,
                    "--locked",
                    "--no-default-features",
                ]
                if combo:
                    cmd.extend(["--features", ",".join(combo)])
                label = ",".join(combo) or "<none>"
                result = subprocess.run(
                    cmd, cwd=root, env=env, capture_output=True, text=True
                )
                if result.returncode != 0:
                    errors.append(
                        f"{crate.name} failed feature combination [{label}]:\n"
                        + result.stderr[-2000:]
                    )
    return errors


def check_all(root: Path, *, feature_powerset: bool = False) -> list[str]:
    cargo_toml = root / "Cargo.toml"
    workspace = load_toml(cargo_toml).get("workspace", {})
    ws_deps = workspace.get("dependencies", {})
    errors, crates = check_workspace_manifest(root, workspace)
    for crate in crates:
        errors.extend(check_member_manifest(crate, ws_deps))
        errors.extend(check_unused_dependencies(root, crate))
        errors.extend(check_glob_reexports(root, crate))
    if feature_powerset and not errors:
        errors.extend(check_feature_powerset(root, crates))
    return errors


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--feature-powerset",
        action="store_true",
        help="run cargo check over every combination of each workspace crate's features",
    )
    args = parser.parse_args()
    errors = check_all(ROOT, feature_powerset=args.feature_powerset)
    for error in errors:
        print(error)
    print(f"Rust workspace checks: {len(errors)} errors")
    return int(bool(errors))


if __name__ == "__main__":
    raise SystemExit(main())
