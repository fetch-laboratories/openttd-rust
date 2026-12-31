#!/usr/bin/env python3
"""Generate or check rust/THIRD_PARTY_NOTICES.txt from locked Cargo metadata."""

from __future__ import annotations

import argparse
import difflib
import hashlib
import json
import re
import subprocess
import sys
from dataclasses import dataclass
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[1]
NOTICES_PATH = ROOT / "rust/THIRD_PARTY_NOTICES.txt"
BANNER = "=" * 72
PREAMBLE = (
    "Third-party notices for the pinned Rust dependencies.\n\n"
    "For dual MIT/Apache packages, the MIT option is reproduced below."
)
# The hand-written credits and licences of Monocypher and Breakpad, which only the notices file holds.
# Restore it from Git history if it is lost; change this digest with its text.
MANUAL_SHA256 = "45dc7e1fb5ba6f4f8a6259507d446998596e7b714908bd2159496ab88518a3fc"
CRATE_HEADER = re.compile(r"^[A-Za-z0-9_-]+-\d+\.\d+\.\d+(?:[-+][A-Za-z0-9._-]+)?$")


@dataclass(frozen=True)
class PackageNotice:
    """Resolved third-party license text for one pinned Cargo package."""

    header: str
    license_expr: str
    body: str


def cargo_metadata(root: Path) -> dict[str, Any]:
    """Load locked Cargo metadata using the repository's pinned toolchain environment."""
    sys.path.insert(0, str(ROOT / "tools"))
    import migration

    env = migration.environment()
    output = subprocess.check_output(
        ["cargo", "metadata", "--locked", "--format-version", "1"],
        cwd=root,
        env=env,
        text=True,
    )
    return json.loads(output)


def find_named_file(directory: Path, candidates: tuple[str, ...]) -> Path | None:
    """Return the first existing file matching one of `candidates` (case-insensitive)."""
    entries = {
        entry.name.upper(): entry for entry in directory.iterdir() if entry.is_file()
    }
    for name in candidates:
        if found := entries.get(name.upper()):
            return found
    return None


def select_license_files(
    package_dir: Path, license_expr: str, license_file: str | None
) -> list[Path]:
    """Choose the license file(s) to reproduce for one external Cargo crate."""
    if license_file:
        explicit = package_dir / license_file
        if explicit.is_file():
            return [explicit]
    expr_upper = license_expr.upper()
    primary: Path | None = None
    if "MIT" in expr_upper:
        primary = find_named_file(
            package_dir,
            ("LICENSE-MIT", "LICENSE-MIT.txt", "LICENSE-MIT.md", "MIT-LICENSE"),
        )
    if primary is None:
        primary = find_named_file(
            package_dir,
            (
                "LICENSE",
                "LICENSE.txt",
                "LICENSE.md",
                "LICENCE",
                "LICENCE.txt",
                "LICENSE-BSD",
                "LICENSE-BSD-3",
                "LICENSE-BSD-2",
                "LICENSE-APACHE",
                "LICENSE-APACHE.txt",
                "COPYING",
            ),
        )
    if primary is None:
        raise FileNotFoundError(
            f"no license file found in {package_dir} (license={license_expr!r})"
        )
    selected = [primary]
    if "UNICODE" in expr_upper:
        unicode_file = find_named_file(
            package_dir, ("LICENSE-UNICODE", "LICENSE-UNICODE.txt")
        )
        if unicode_file is not None and unicode_file not in selected:
            selected.append(unicode_file)
    copyright_file = find_named_file(
        package_dir, ("COPYRIGHT", "COPYRIGHT.txt", "COPYRIGHT.md")
    )
    if copyright_file is not None and copyright_file not in selected:
        selected.append(copyright_file)
    return selected


def read_notice_body(paths: list[Path]) -> str:
    """Read and normalize one or more license texts into a single section body."""
    parts = []
    for path in paths:
        raw = path.read_text(encoding="utf-8", errors="replace").replace("\r\n", "\n")
        cleaned = "\n".join(line.rstrip() for line in raw.splitlines()).strip("\n")
        if cleaned:
            parts.append(cleaned)
    return "\n\n".join(parts)


def collect_packages(metadata: dict[str, Any]) -> list[PackageNotice]:
    """Build sorted notices for every external (non-workspace) Cargo package."""
    notices: list[PackageNotice] = []
    seen: set[str] = set()
    for pkg in metadata.get("packages", []):
        if pkg.get("source") is None:
            continue
        header = f"{pkg['name']}-{pkg['version']}"
        if header in seen:
            continue
        seen.add(header)
        pkg_dir = Path(pkg["manifest_path"]).parent
        license_expr = pkg.get("license") or ""
        files = select_license_files(pkg_dir, license_expr, pkg.get("license_file"))
        notices.append(PackageNotice(header, license_expr, read_notice_body(files)))
    return sorted(notices, key=lambda item: item.header)


def extract_manual_tail(existing_text: str) -> str:
    """Preserve non-Cargo attribution sections (Monocypher and Breakpad) at the end of the file."""
    lines = existing_text.splitlines()
    for index in range(len(lines) - 2):
        if lines[index] == BANNER and lines[index + 2] == BANNER:
            title = lines[index + 1].strip()
            if title and not CRATE_HEADER.match(title):
                return "\n".join(lines[index:]).strip("\n")
    return ""


def render_notices(packages: list[PackageNotice], manual_tail: str = "") -> str:
    """Render the complete rust/THIRD_PARTY_NOTICES.txt text."""
    sections = [PREAMBLE]
    for pkg in packages:
        sections.append(f"{BANNER}\n{pkg.header}\n{BANNER}\n\n{pkg.body}")
    if manual_tail.strip():
        sections.append(manual_tail.strip("\n"))
    return "\n\n\n".join(sections) + "\n"


def check_or_write(root: Path, notices_path: Path, write: bool) -> int:
    """Regenerate or verify `notices_path` against `root`'s locked Cargo dependencies."""
    existing = (
        notices_path.read_text(encoding="utf-8") if notices_path.is_file() else ""
    )
    manual_tail = extract_manual_tail(existing)
    if hashlib.sha256(manual_tail.encode()).hexdigest() != MANUAL_SHA256:
        print(
            f"{notices_path.name}: the hand-written sections at its end are "
            "missing or changed; restore it from Git history",
            file=sys.stderr,
        )
        return 1
    packages = collect_packages(cargo_metadata(root))
    expected = render_notices(packages, manual_tail)
    if write:
        notices_path.write_text(expected, encoding="utf-8")
        print(f"Wrote {notices_path.relative_to(root)} ({len(packages)} crates)")
        return 0
    if existing == expected:
        print(f"Third-party notices: {len(packages)} crates match {notices_path.name}")
        return 0
    diff = difflib.unified_diff(
        existing.splitlines(keepends=True),
        expected.splitlines(keepends=True),
        fromfile=str(notices_path),
        tofile="generated",
        n=2,
    )
    sys.stdout.writelines(list(diff)[:80])
    print(
        "\nrust/THIRD_PARTY_NOTICES.txt is out of date; "
        "run `python3 tools/update-third-party-notices.py --write`.",
        file=sys.stderr,
    )
    return 1


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument(
        "--check",
        action="store_true",
        help="verify rust/THIRD_PARTY_NOTICES.txt matches locked Cargo dependencies (default)",
    )
    mode.add_argument(
        "--write",
        action="store_true",
        help="rewrite rust/THIRD_PARTY_NOTICES.txt from locked Cargo dependencies",
    )
    parser.add_argument("--root", type=Path, default=ROOT)
    parser.add_argument("--notices", type=Path, default=None)
    args = parser.parse_args(argv)
    notices = args.notices or (args.root / "rust/THIRD_PARTY_NOTICES.txt")
    return check_or_write(args.root, notices, write=args.write)


if __name__ == "__main__":
    raise SystemExit(main())
