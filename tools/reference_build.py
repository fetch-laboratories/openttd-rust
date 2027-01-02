"""Whether a game's build has nothing left to do: the shared build of the pinned
original (#1411) or a worktree's candidate (#1727).

A reference build that finds it so needs the reference lock only shared, beside the
preflights that compile against that build for minutes; games that are all built take
no build slot. Nothing here writes to the build or to the checkout.

`ninja -n` alone cannot answer. The original's `find_version` step names an output it
never makes, so Ninja plans that step and all that follows from it each time, and gives
no other reason those later steps may have. The candidate's CMake globs add a second
such step, which re-checks the globbed folders and touches its stamp only when they
changed. So Ninja reads a copy of the build file in which those steps are done, and
each runs apart, into a scratch folder: a different result would rebuild the game.
"""

import os
import re
import shutil
import subprocess
import tempfile
from collections.abc import Sequence
from pathlib import Path

VERSION = "generated/rev.cpp"
VERSION_CHANGED = f"{VERSION} would change"
STAMP = "CMakeFiles/find_version"
STEP = re.compile(
    rf"^build {re.escape(STAMP)} {re.escape(VERSION)} \|[^\n]*: CUSTOM_COMMAND *\n"
    r"((?:  [^\n]*\n)+)",
    re.M,
)
COMMAND = re.compile(r"^  COMMAND = (.*)$", re.M)
IDLE = "ninja: no work to do."
# CMake's step for globs with CONFIGURE_DEPENDS, and the script it runs.
GLOBS = re.compile(
    r"^build (\S+/CMakeFiles/cmake\.verify_globs): VERIFY_GLOBS\b[^\n]*\n"
    r"((?:  [^\n]*\n)*)",
    re.M,
)
GLOB_SCRIPT = "CMakeFiles/VerifyGlobs.cmake"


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
        text = text[: steps[0].start()] + done + text[steps[0].end() :]
        text, reason = globs_done(build, text, scratch)
        if reason:
            return reason
        manifest = scratch / "build.ninja"
        manifest.write_text(text)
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
            return VERSION_CHANGED
    return None


def globs_done(build: Path, text: str, scratch: Path) -> tuple[str, str | None]:
    """The build file with its glob step done, and why that step would rerun CMake,
    or None. A build file without globs is returned as it is."""
    globs = list(GLOBS.finditer(text))
    if len(globs) > 1:
        return text, "build.ninja has more than one glob step"
    if not globs:
        return text, None
    stamp = f"build {globs[0][1]}: phony\n"
    done = text[: globs[0].start()] + stamp + text[globs[0].end() :]
    return done, globs_changed(build, globs[0][1], scratch)


def globs_changed(build: Path, stamp: str, scratch: Path) -> str | None:
    """Why CMake's glob step would rerun CMake, or None. Its script touches the stamp
    when a glob found other files; the copy that runs here touches a scratch path."""
    script = (build / GLOB_SCRIPT).read_text()
    if stamp not in script:
        return f"{GLOB_SCRIPT} has no stamp of the known form"
    touched = scratch / "verify_globs"
    touched.touch()
    os.utime(touched, (0, 0))
    copy = scratch / "VerifyGlobs.cmake"
    copy.write_text(script.replace(stamp, str(touched)))
    cmake = next(
        line.split("=", 1)[1]
        for line in (build / "CMakeCache.txt").read_text().splitlines()
        if line.startswith("CMAKE_COMMAND:")
    )
    ran = subprocess.run(
        [cmake, "-P", str(copy)], capture_output=True, text=True, check=False
    )
    if ran.returncode:
        return f"{GLOB_SCRIPT} failed"
    if touched.stat().st_mtime_ns:
        return "a CMake glob would find other files"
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
