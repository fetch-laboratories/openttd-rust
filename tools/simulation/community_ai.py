"""Other people's scripts and add-ons, pinned by version and checksum.

`migration/community-ai/packages.json` names each package of OpenTTD's online content
service that a scenario plays with. Nothing of them is committed or uploaded (ADR 0015):
`fetch` downloads the archives into `.local/community-ai`, checks each SHA-256 and
unpacks the gzip layer once; a run links the `.tar` files, which the game reads as the
content service delivers them.

    python3 -m tools.simulation.community_ai fetch
"""

import argparse
import functools
import gzip
import hashlib
import json
import shutil
from collections.abc import Iterable, Sequence
from dataclasses import dataclass
from pathlib import Path
from typing import Any

from . import core
from .downloads import fetch_pinned
from .game import link_or_copy

INPUTS = core.ROOT / "migration/community-ai"
CACHE = core.ROOT / ".local/community-ai"
# This project's own scripts: their folder under tools/, named for the kind of script.
OWN_SCRIPTS = {"WorldTycoon": "world-tycoon-ai", "WorldDirector": "world-director-game"}
# Where both builds look for the personal files of a run, whose HOME is its folder.
PERSONAL_FOLDERS = (
    ".openttd",
    ".openttd-rust",
    "xdg-data/openttd",
    "xdg-data/openttd-rust",
)
# A script's folder is searched beside the configuration, a NewGRF's in the personal folders.
SCRIPT_FOLDERS = {
    "ai": "ai",
    "ai-library": "ai/library",
    "game-script": "game",
    "game-library": "game/library",
}


@dataclass(frozen=True)
class Package:
    """One archive of the content service."""

    name: str
    version: str
    kind: str
    uid: str
    md5: str
    sha256: str
    license: str
    file: str
    # The one add-on file in a NewGRF's archive.
    grf: str = ""

    @property
    def url(self) -> str:
        return f"https://bananas-cdn.openttd.org/{self.kind}/{self.uid}/{self.md5}/{self.file}"

    @property
    def tar(self) -> str:
        return self.file.removesuffix(".gz")


@functools.cache
def packages() -> tuple[Package, ...]:
    return tuple(
        Package(**row) for row in json.loads((INPUTS / "packages.json").read_text())
    )


def fetch(wanted: Iterable[Package] | None = None) -> dict[Package, Path]:
    """The unpacked archive of each package; a damaged cached one fails."""
    CACHE.mkdir(parents=True, exist_ok=True)
    paths = {}
    with core.file_lock(CACHE / "download.lock", label="community inputs"):
        for package in packages() if wanted is None else wanted:
            # An AI library and a game library can share a file name.
            archive = CACHE / package.kind / package.file
            archive.parent.mkdir(exist_ok=True)
            fetch_pinned(package.url, package.sha256, archive)
            tar = CACHE / "unpacked" / package.sha256 / package.tar
            if not tar.is_file():
                tar.parent.mkdir(parents=True, exist_ok=True)
                fresh = tar.with_suffix(".part")
                fresh.write_bytes(gzip.decompress(archive.read_bytes()))
                fresh.replace(tar)
            paths[package] = tar
    return paths


def named(names: Iterable[str]) -> list[Package]:
    """The packages of these names, and every script library."""
    known: dict[str, Package] = {}
    libraries: list[Package] = []
    for package in packages():
        if package.kind.endswith("-library"):
            libraries.append(package)
            continue
        if package.name in known:
            raise ValueError(f"duplicate non-library package name: {package.name}")
        known[package.name] = package
    return [*(known[name] for name in names), *libraries]


def member(name: str) -> str:
    """The file of a NewGRF, as the game names it. This reads the pin alone: listing
    the scenarios needs no download."""
    (package,) = (p for p in packages() if p.name == name and p.grf)
    return f"{package.tar}/{package.grf}"


def install(names: Iterable[str], run_dir: Path) -> None:
    """Link the named packages, and the libraries, where a run's game searches them."""
    wanted = named(names)
    paths = fetch(wanted)
    for package in wanted:
        folders = (
            [f"{personal}/newgrf" for personal in PERSONAL_FOLDERS]
            if package.kind == "newgrf"
            else [SCRIPT_FOLDERS[package.kind]]
        )
        for folder in folders:
            (run_dir / folder).mkdir(parents=True, exist_ok=True)
            link_or_copy(paths[package], run_dir / folder / package.tar)


def install_content(content: Sequence[str], run_dir: Path) -> None:
    """The scripts and add-ons of these names, where a run's game searches them."""
    install([name for name in content if name not in OWN_SCRIPTS], run_dir)
    for name in OWN_SCRIPTS.keys() & set(content):
        folder = OWN_SCRIPTS[name]
        shutil.copytree(
            core.ROOT / "tools" / folder, run_dir / folder.rsplit("-", 1)[1] / folder
        )


def grown_save(name: str) -> Path:
    return core.ROOT / f"migration/saves/world-{name}.sav"


def _save_script_names(chunks: core.Chunks, path: Path) -> list[str]:
    known = {
        package.name for package in packages() if package.kind in ("ai", "game-script")
    } | OWN_SCRIPTS.keys()
    found: list[str] = []
    for cid in ("AIPL", "GSDT"):
        if cid not in chunks:
            continue
        for _, body in chunks[cid]["elements"]:
            reader = core.Reader(body)
            name = reader.take(reader.gamma()).decode()
            if not name:
                continue
            if name not in known:
                raise RuntimeError(f"{path.name}: unpinned {cid} script {name!r}")
            if name not in found:
                found.append(name)
    return found


def _save_newgrf_names(chunks: core.Chunks, path: Path) -> list[str]:
    if "NGRF" not in chunks:
        return []
    by_grf = {
        (
            f"{package.tar}/{package.grf}".lower(),
            bytes.fromhex(package.md5),
        ): package.name
        for package in packages()
        if package.grf
    }
    found: list[str] = []
    for _, row in sorted(core.rows(chunks, "NGRF").items()):
        filename = str(row["filename"])
        md5 = bytes(row["ident.md5sum"])
        name = by_grf.get((filename.lower(), md5))
        if name is None:
            raise RuntimeError(
                f"{path.name}: unpinned or mismatched NewGRF {filename!r} ({md5.hex()})"
            )
        if name not in found:
            found.append(name)
    return found


def save_content(path: Path) -> list[str]:
    """Pinned script and NewGRF package names required by `path`."""
    chunks = core.read_save(path)
    return _save_script_names(chunks, path) + _save_newgrf_names(chunks, path)


def verify_grown_save_manifest(
    name: str, source_sha256: str | None = None
) -> dict[str, Any]:
    """Verify a grown save's manifest hash and pinned package integrity."""
    path = grown_save(name)
    recorded = json.loads(path.with_suffix(".json").read_text())
    actual = source_sha256 or hashlib.sha256(path.read_bytes()).hexdigest()
    if actual != recorded["sha256"]:
        raise RuntimeError(f"the save of world {name} differs from its record")
    content = save_content(path)
    if "content" in recorded and list(recorded["content"]) != content:
        raise RuntimeError(
            f"the save of world {name} content differs from its manifest"
        )
    return recorded


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("fetch",))
    parser.parse_args()
    print(f"Validated {len(fetch())} community input packages")


if __name__ == "__main__":
    main()
