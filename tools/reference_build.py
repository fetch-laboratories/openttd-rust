"""Whether the shared build of the pinned original has nothing left to do (#1411).

A build that finds it so needs the reference lock only shared, beside the preflights
that compile against that build for minutes. Nothing here writes to the build or to
the checkout.

`ninja -n` alone cannot answer. The original's `find_version` step names an output it
never makes, so Ninja plans that step and all that follows from it each time, and gives
no other reason those later steps may have. So Ninja reads a copy of the build file in
which that step is done, and the step runs apart, into a scratch folder: a different
result would rebuild the game.
"""

import os
import re
import shutil
import subprocess
import tempfile
from collections.abc import Sequence
from pathlib import Path

VERSION = "generated/rev.cpp"
STAMP = "CMakeFiles/find_version"
STEP = re.compile(
    rf"^build {re.escape(STAMP)} {re.escape(VERSION)} \|[^\n]*: CUSTOM_COMMAND *\n"
    r"((?:  [^\n]*\n)+)",
    re.M,
)
COMMAND = re.compile(r"^  COMMAND = (.*)$", re.M)
IDLE = "ninja: no work to do."


def outdated(
    build: Path, source: Path, ninja: str, targets: Sequence[str]
) -> str | None:
    """Why `ninja TARGETS` in `build` would do something, or None. No target means the
    default ones. Whatever this does not recognise is a reason too."""
    text = (build / "build.ninja").read_text()
    steps = list(STEP.finditer(text))
    command = COMMAND.search(steps[0][1]) if len(steps) == 1 else None
    if command is None:
        return "build.ninja has no version step of the known form"
    if not (build / VERSION).is_file():
        return f"no {VERSION}"
    with tempfile.TemporaryDirectory() as directory:
        scratch = Path(directory)
        done = f"build {STAMP}: phony {VERSION}\n"
        manifest = scratch / "build.ninja"
        manifest.write_text(text[: steps[0].start()] + done + text[steps[0].end() :])
        for wanted in (["build.ninja"], list(targets)):
            planned = subprocess.run(
                [ninja, "-C", str(build), "-f", str(manifest), "-n", *wanted],
                capture_output=True,
                text=True,
                check=False,
            )
            lines = (planned.stdout + planned.stderr).strip().splitlines()
            if planned.returncode or not lines or lines[-1] != IDLE:
                return lines[-1] if lines else "ninja said nothing"
        made = version(build, source, command[1].replace("$$", "$"), scratch)
        if made != (build / VERSION).read_bytes():
            return f"{VERSION} would change"
    return None


def version(build: Path, source: Path, command: str, scratch: Path) -> bytes | None:
    """What the version step makes now, or None if it fails. It refreshes Git's index,
    here a copy."""
    given = f"BINARY_DIR={build}"
    if given not in command:
        return None
    index = subprocess.check_output(
        ["git", "rev-parse", "--path-format=absolute", "--git-path", "index"],
        cwd=source,
        text=True,
    ).strip()
    shutil.copy2(index, scratch / "index")
    ran = subprocess.run(
        ["sh", "-c", command.replace(given, f"BINARY_DIR={scratch}")],
        env=os.environ | {"GIT_INDEX_FILE": str(scratch / "index")},
        capture_output=True,
        check=False,
    )
    made = scratch / VERSION
    return made.read_bytes() if ran.returncode == 0 and made.is_file() else None
