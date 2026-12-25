"""Giant screenshots, one per blitter: rendered image and Ir under ViewportDoDraw (#566).

The null video driver forces the null blitter and never drains the main-thread
queue `screenshot` posts to, so the paused save is drawn through SDL's headless
dummy video driver instead, without game threads and with an explicit blitter.

A giant screenshot sets `_screen_disable_anim`, so the animated blitters draw here
through their parents; `40bpp-anim` needs OpenGL and has no scenario.
"""

import hashlib
from pathlib import Path
from typing import Any

from .core import ROOT, normalize

Scenario = dict[str, Any]

NAME = "draw-padhattan-ridge-1996-giant"
BLITTER = "32bpp-optimized"
# Every blitter that draws without OpenGL, by scenario name. NAME is a speed anchor, whose
# identity covers its name and every key of its scenario: neither may change, so the blitter
# is no key.
BLITTERS = {
    NAME: BLITTER,
    **{
        f"draw-{blitter}": blitter
        for blitter in (
            "8bpp-optimized",
            "8bpp-simple",
            "32bpp-anim",
            "32bpp-simple",
            "32bpp-sse2",
            "32bpp-sse2-anim",
            "32bpp-sse4",
            "32bpp-sse4-anim",
            "32bpp-ssse3",
        )
    },
}


def scenarios(soak: bool) -> list[Scenario]:
    # The save stays paused: `exit` writes the exit save, then the same draw
    # tick drains the queued screenshot before the main loop ends.
    return [
        {
            "name": name,
            "kind": "save",
            "draw": True,
            "save": str(ROOT / "migration/saves/padhattan-ridge-1996.sav"),
            "settings": {"misc": {"screenshot_format": "bmp"}},
            "console": ["screenshot giant drawing", "exit"],
            "video": "-vsdl:no_threads",
            "ticks": 1,
            "short_checkpoint": True,
        }
        for name in BLITTERS
    ]


def game_args(scenario: Scenario) -> list[str]:
    # The driver messages name the blitter that `check_blitter` expects.
    if not scenario.get("draw"):
        return []
    return ["-b", BLITTERS[scenario["name"]], "-d", "driver=1"]


def game_environment(scenario: Scenario) -> dict[str, str]:
    return {"SDL_VIDEODRIVER": "dummy"} if scenario.get("draw") else {}


def tree_digest(folder: Path) -> list[tuple[str, str]]:
    files = sorted(p for p in folder.rglob("*") if p.is_file())
    return [(str(p.relative_to(folder)), file_digest(p)) for p in files]


def file_digest(path: Path) -> str:
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def prepare(
    scenario: Scenario,
    binaries: dict[str, Path],
    builds: dict[str, Path],
    out: Path,
    timeout: int,
    env: dict[str, str],
    result: dict[str, Any],
) -> Scenario:
    """Load a save without GLOG history, which would make only the candidate append
    a load-revision event; both roles must draw with identical base graphics."""
    if scenario.get("draw"):
        sets = [tree_digest(builds[role] / "baseset") for role in builds]
        if not sets[0] or sets[0] != sets[-1]:
            raise RuntimeError("reference and candidate base graphics differ")
        save, _ = normalize(Path(scenario["save"]), out / scenario["name"] / "source")
        scenario = dict(scenario, save=str(save))
    return scenario


def image(run: dict[str, Any], mode: str, role: str) -> Path:
    images = sorted((run["dir"] / "screenshot").glob("*.bmp"))
    if [p.name for p in images] != ["drawing.bmp"]:
        raise RuntimeError(f"{mode}: {role} wrote screenshots {images}")
    return images[0]


def check_blitter(scenario: Scenario, run: dict[str, Any]) -> None:
    """The name comes from the blitter object: the registry's kind and the class that C++
    constructs for it must agree, which equal images of two blitters cannot show."""
    expected = f"Successfully loaded blitter '{BLITTERS[scenario['name']]}'"
    if expected not in (run["dir"] / "stderr.log").read_text(errors="replace"):
        raise RuntimeError(f"{scenario['name']}: no message {expected!r}")


def check(
    scenario: Scenario,
    run: dict[str, Any],
    mode: str,
    role: str,
    result: dict[str, Any],
) -> None:
    """Compare the candidate's image with the sibling reference run's, byte for byte."""
    if not scenario.get("draw"):
        return
    check_blitter(scenario, run)
    path = image(run, mode, role)
    if role == "reference":
        return
    reference = image(dict(dir=run["dir"].parent / "reference"), mode, "reference")
    a, b = reference.read_bytes(), path.read_bytes()
    width, height = (int.from_bytes(a[i : i + 4], "little") for i in (18, 22))
    result[f"{mode}_image"] = dict(
        width=width, height=height, bytes=len(a), sha256=hashlib.sha256(a).hexdigest()
    )
    if a != b:
        index = next(
            (i for i, (x, y) in enumerate(zip(a, b, strict=False)) if x != y),
            min(len(a), len(b)),
        )
        result["differences"].append(
            {
                "snapshot": f"{mode}/drawing.bmp",
                "chunk": "",
                "element": str(index),
                "field": "byte",
                "reference": f"{len(a)} bytes",
                "candidate": f"{len(b)} bytes",
            }
        )
        return  # Failing runs keep both images.
    # Coverage hands the reference run to both roles, so they share one image.
    reference.unlink()
    path.unlink(missing_ok=True)
