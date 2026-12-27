"""Scenario families and their explicitly shared hooks."""

import functools
from types import ModuleType
from typing import Literal

from .configuration import configuration
from .models import Scenario


def scenario_modules() -> tuple[ModuleType, ...]:
    """Families in scenario-list order; import after shared core initialization."""
    from . import (
        admin_protocol,
        aircraft,
        base_sets,
        cargo_storage,
        clocks,
        commands,
        community_ai,
        community_newgrf,
        companies,
        console,
        console_commands,
        content_protocol,
        crash_log,
        disasters,
        drawing,
        drawing_primitives,
        drawn_bridges,
        drawn_houses,
        drawn_tiles,
        drivers,
        economy,
        effects,
        engines,
        file_lists,
        files,
        fleet,
        fonts,
        gamelog,
        generated,
        gui,
        industries,
        ini_files,
        landscape,
        legacy_saves,
        load_errors,
        network_protocol,
        newgrf_drawing,
        newgrf_loading,
        newgrf_sets,
        objectives,
        objects,
        old_saves,
        orders,
        play_saves,
        rails,
        roads,
        save_formats,
        screenshots,
        script_discovery,
        script_host,
        script_infrastructure,
        session,
        setting_console,
        ships,
        signals,
        signs,
        sound,
        sprite_cache,
        startup,
        stations,
        strings,
        towns,
        trees,
        vehicles,
        widget_layout,
    )

    return (
        generated,
        landscape,
        objects,
        objectives,
        signs,
        play_saves,
        legacy_saves,
        old_saves,
        load_errors,
        save_formats,
        files,
        fonts,
        file_lists,
        base_sets,
        startup,
        gamelog,
        ini_files,
        strings,
        sound,
        community_ai,
        community_newgrf,
        towns,
        trees,
        effects,
        engines,
        newgrf_loading,
        sprite_cache,
        drawing_primitives,
        widget_layout,
        network_protocol,
        content_protocol,
        admin_protocol,
        crash_log,
        screenshots,
        newgrf_sets,
        fleet,
        rails,
        ships,
        signals,
        aircraft,
        disasters,
        economy,
        clocks,
        session,
        setting_console,
        roads,
        companies,
        commands,
        script_host,
        script_discovery,
        script_infrastructure,
        console,
        console_commands,
        drivers,
        stations,
        industries,
        cargo_storage,
        orders,
        vehicles,
        drawing,
        newgrf_drawing,
        drawn_bridges,
        drawn_tiles,
        drawn_houses,
        gui,
    )


def adapter_modules() -> list[ModuleType]:
    """Families whose console adapter relinks the game; runtime bundles carry each."""
    return [module for module in scenario_modules() if hasattr(module, "adapter")]


def probe_modules() -> list[ModuleType]:
    """Families that compile a probe while a scenario runs, each through its
    ``probes(build, folder, env)``, which builds them all and runs none; preflight's
    compile check calls it (#1104)."""
    return [module for module in scenario_modules() if hasattr(module, "probes")]


Hook = Literal["install", "prepare", "game_args", "game_environment", "check", "failed"]

# Hooks that also act on other families' scenarios. Each runs for every
# scenario and gates on the scenario's own keys; every other hook runs only for
# the scenarios its module defines.
SHARED_HOOKS: dict[str, tuple[Hook, ...]] = {
    # objects-generation-* owners
    "generated": ("prepare", "check"),
    # roads-flooding witnesses
    "landscape": ("check",),
    # play-padhattan-ridge-2000-* road witnesses from rails
    "play_saves": ("check",),
    # engine inputs of economy, fleet and stations; candidate engine crossings
    "engines": ("game_environment", "prepare", "check"),
    # unnamed controller setup inputs; disaster and play-save witnesses
    "aircraft": ("install", "game_args", "check"),
    # cargo storage, industry and station economies; engine monitors
    "economy": ("prepare", "check"),
    # industry-company-* companies
    "companies": ("install", "prepare", "check"),
    # unnamed reference road-construction inputs
    "roads": ("install",),
    # vehicle witnesses of aircraft, effects, fleet, play saves, rails, roads, ships
    "vehicles": ("check",),
}


@functools.cache
def _owners(modules: tuple[ModuleType, ...]) -> dict[str, ModuleType]:
    return {
        scenario["name"]: module
        for soak in (False, True)
        for module in modules
        for scenario in module.scenarios(soak)
    }


def hook_modules(scenario: Scenario, hook: Hook) -> list[ModuleType]:
    """Modules whose `hook` runs for this scenario, in scenario-list order: the
    module defining it and the SHARED_HOOKS entries."""
    modules = tuple(scenario_modules())
    owner = _owners(modules).get(scenario.get("name", ""))
    return [
        module
        for module in modules
        if hasattr(module, hook)
        and (
            module is owner
            or hook in SHARED_HOOKS.get(module.__name__.rsplit(".", 1)[1], ())
        )
    ]


def sanitized() -> bool:
    """Whether the driver's --sanitize selected the ASan and UBSan trees (#505)."""
    return configuration().sanitize


def scenario_list(soak: bool) -> list[Scenario]:
    return [
        scenario for module in scenario_modules() for scenario in module.scenarios(soak)
    ]
