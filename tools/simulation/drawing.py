"""Viewport and giant screenshots, one per blitter: rendered image and Ir under ViewportDoDraw (#566).

The null video driver forces the null blitter and never drains the main-thread
queue `screenshot` posts to, so the paused save is drawn through SDL's headless
dummy video driver instead, without game threads and with an explicit blitter.

A giant screenshot sets `_screen_disable_anim`, which makes animated 32bpp
blitters delegate to their non-animated parents, so the animated 32bpp
scenarios (`draw-32bpp-sse2-anim`, `draw-32bpp-sse4-anim`) capture the viewport
instead to keep `_screen_disable_anim` false and exercise their real animated
draw paths; `8bpp-optimized` is covered by `drawn_*`, `32bpp-anim` by `gui.py`,
and `40bpp-anim` needs OpenGL and has no scenario.
"""

import hashlib
from collections.abc import Mapping
from pathlib import Path
from typing import Any

from . import core
from .core import ROOT, normalize

Scenario = dict[str, Any]

NAME = "draw-padhattan-ridge-1996-giant"
BLITTER = "32bpp-optimized"
# Blitters not already covered by other pixel-comparing families (`8bpp-optimized` in
# `drawn_*`, `32bpp-anim` in `gui.py`) or requiring OpenGL (`40bpp-anim`), by scenario
# name. NAME is a speed anchor, whose identity covers its name and every key of its
# scenario: neither may change, so the blitter is no key.
BLITTERS = {
    NAME: BLITTER,
    **{
        f"draw-{blitter}": blitter
        for blitter in (
            "8bpp-simple",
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
    # Animated 32bpp blitters use `viewport no_con` rather than `giant` because
    # `giant` sets `_screen_disable_anim`, bypassing their animated draw paths.
    return [
        {
            "name": name,
            "kind": "save",
            "draw": True,
            "save": str(ROOT / "migration/saves/padhattan-ridge-1996.sav"),
            "settings": {"misc": {"screenshot_format": "bmp"}},
            "console": [
                "screenshot viewport no_con drawing"
                if blitter.endswith("-anim")
                else "screenshot giant drawing",
                "exit",
            ],
            "video": "-vsdl:no_threads",
            "ticks": 1,
            "short_checkpoint": True,
        }
        for name, blitter in BLITTERS.items()
    ]


def game_args(scenario: Scenario) -> list[str]:
    return arguments(BLITTERS[scenario["name"]]) if scenario.get("draw") else []


def arguments(blitter: str) -> list[str]:
    # The driver messages name the blitter that `check_blitter` expects.
    return ["-b", blitter, "-d", "driver=1"]


def game_environment(scenario: Scenario) -> dict[str, str]:
    return {"SDL_VIDEODRIVER": "dummy"} if scenario.get("draw") else {}


def tree_digest(folder: Path) -> list[tuple[str, str]]:
    files = sorted(p for p in folder.rglob("*") if p.is_file())
    return [(str(p.relative_to(folder)), file_digest(p)) for p in files]


def file_digest(path: Path) -> str:
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def check_base_graphics(job: core.Job) -> None:
    """Both roles must draw with identical base graphics."""
    sets = [tree_digest(job.builds[role] / "baseset") for role in job.builds]
    if not sets[0] or sets[0] != sets[-1]:
        raise RuntimeError("reference and candidate base graphics differ")


def comparable_save(scenario: Mapping[str, Any], job: core.Job) -> Path:
    """Copy a save without GLOG history, which would make only the candidate append
    a load-revision event."""
    check_base_graphics(job)
    save, _ = normalize(Path(scenario["save"]), job.out / scenario["name"] / "source")
    return save


def prepare(scenario: Scenario, job: core.Job, result: dict[str, Any]) -> Scenario:
    if scenario.get("draw"):
        scenario = dict(scenario, save=str(comparable_save(scenario, job)))
    return scenario


def image(run: dict[str, Any], mode: str, role: str) -> Path:
    images = sorted((run["dir"] / "screenshot").glob("*.bmp"))
    if [p.name for p in images] != ["drawing.bmp"]:
        raise RuntimeError(f"{mode}: {role} wrote screenshots {images}")
    return images[0]


def check_blitter(run_dir: Path, blitter: str) -> None:
    """The name comes from the blitter object: the registry's kind and the class that C++
    constructs for it must agree, which equal images of two blitters cannot show."""
    expected = f"Successfully loaded blitter '{blitter}'"
    if expected not in (run_dir / "stderr.log").read_text(errors="replace"):
        raise RuntimeError(f"{run_dir}: no message {expected!r}")


def check(
    scenario: Scenario,
    run: dict[str, Any],
    mode: str,
    role: str,
    result: dict[str, Any],
) -> None:
    if scenario.get("draw"):
        check_images(run, mode, role, result, BLITTERS[scenario["name"]])


def check_images(
    run: dict[str, Any], mode: str, role: str, result: dict[str, Any], blitter: str
) -> None:
    """Compare the candidate's image with the sibling reference run's, byte for byte."""
    check_blitter(run["dir"], blitter)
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
