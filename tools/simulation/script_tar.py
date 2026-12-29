"""Tars of fixture scripts, the same bytes in every run."""

import shutil
import tarfile
from pathlib import Path


def pack(folder: Path) -> None:
    """Replace the script in `folder` by a tar beside it, from which the game loads it."""
    with tarfile.open(
        folder.with_name(f"{folder.name}.tar"), "w", format=tarfile.USTAR_FORMAT
    ) as tar:
        for path in sorted(path for path in folder.rglob("*") if path.is_file()):
            entry = tar.gettarinfo(
                path, f"{folder.name}/{path.relative_to(folder).as_posix()}"
            )
            entry.mtime = 0
            entry.uid = entry.gid = 0
            entry.uname = entry.gname = ""
            with path.open("rb") as data:
                tar.addfile(entry, data)
    shutil.rmtree(folder)
