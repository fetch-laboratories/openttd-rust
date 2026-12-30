"""play saves scenario evidence."""

from . import core
from .core import (
    ROOT,
    SNAPSHOT_TICKS,
    TICKS_PER_DAY,
    branch_witnesses,
)

# Road networks built by LLM players in OpenTTD 15.1 (migration/saves/README.md),
# loaded with their scripts dropped.
PLAY_SAVES = (
    "opus-55-167-002",
    "grok-159-001",
)
# Console commands run from scripts/game_start.scr after loading; the saves were
# written paused. cargodist uses short link graph intervals so jobs recur often.
DISTRIBUTIONS = {
    "manual": ["unpause"],
    "cargodist": [
        "setting linkgraph.distribution_pax 2",
        "setting linkgraph.distribution_mail 2",
        "setting linkgraph.distribution_default 1",
        "setting linkgraph.recalc_interval 4",
        "setting linkgraph.recalc_time 16",
        "unpause",
    ],
}


def scenarios(soak: bool) -> list[core.Scenario]:
    years = 6 if soak else 2
    return [
        {
            "name": f"play-{save}-manual",
            "kind": "save",
            "console": DISTRIBUTIONS["manual"],
            "save": str(ROOT / "migration/saves" / f"{save}.sav"),
            "ticks": years * 365 * TICKS_PER_DAY + SNAPSHOT_TICKS,
        }
        for save in PLAY_SAVES
    ]


def counted_road_save(scenario: core.Scenario) -> bool:
    return any(
        scenario.get("name", "").startswith(f"play-{save}-")
        for save in (*PLAY_SAVES, "padhattan-ridge-2000")
    )


def check_road_witnesses(
    scenario: core.Scenario,
    run: core.Run,
    mode: core.Mode,
    role: core.Role,
    result: core.Result,
) -> None:
    if not counted_road_save(scenario):
        return
    # `services` may be 0: an ordinary road tick calls no C++ since its sounds are Rust's.
    counts = branch_witnesses(scenario, run, role, "road", ("ticks", "entries"))
    if counts is None:
        return
    crossings = counts["services"] + counts["visitors"]
    density = crossings / counts["ticks"]
    core.findings(result)[f"{mode}_{role}_road_crossings"] = dict(
        counts,
        services_and_visitors_per_tick=density,
        controller_entries_per_tick=counts["entries"] / counts["ticks"],
        observed_controller_crossings_per_tick=(crossings + counts["entries"])
        / counts["ticks"],
    )
    # Plain mode budgets 13 outgoing services plus visitor callbacks per tick.
    # Snapshot desync checks additionally rebuild/check caches; their calls and
    # selected controller ingress are reported separately.
    if (
        mode == "plain"
        and scenario["name"] == "play-padhattan-ridge-2000-manual"
        and density > 13
    ):
        raise RuntimeError(f"road boundary exceeds 13 crossings/tick: {density:.3f}")


def check(
    scenario: core.Scenario,
    run: core.Run,
    mode: core.Mode,
    role: core.Role,
    result: core.Result,
) -> None:
    check_road_witnesses(scenario, run, mode, role, result)
    from . import aircraft

    aircraft.check_boundary(scenario, run, mode, role, result)
