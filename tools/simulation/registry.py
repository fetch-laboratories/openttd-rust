"""Scenario families and their module hooks."""

import functools
import importlib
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
        clocks,
        commands,
        companies,
        console,
        console_commands,
        content_protocol,
        coordinator_protocol,
        crash_log,
        disasters,
        drawing,
        drawing_primitives,
        drawn_bridges,
        drawn_houses,
        drawn_industries,
        drawn_stations,
        drawn_tiles,
        drivers,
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
        load_errors,
        network_protocol,
        newgrf_drawing,
        newgrf_loading,
        newgrf_sets,
        objectives,
        objects,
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
        widget_layout,
        worlds,
    )

    return (
        worlds,
        generated,
        landscape,
        objects,
        objectives,
        signs,
        play_saves,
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
        towns,
        trees,
        engines,
        newgrf_loading,
        sprite_cache,
        drawing_primitives,
        widget_layout,
        network_protocol,
        content_protocol,
        admin_protocol,
        coordinator_protocol,
        crash_log,
        screenshots,
        newgrf_sets,
        fleet,
        rails,
        ships,
        signals,
        aircraft,
        disasters,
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
        orders,
        drawing,
        newgrf_drawing,
        drawn_bridges,
        drawn_tiles,
        drawn_houses,
        drawn_industries,
        drawn_stations,
        gui,
    )


def adapter_modules() -> list[ModuleType]:
    """Families whose console adapter relinks the game; runtime bundles carry each."""
    return [module for module in scenario_modules() if hasattr(module, "adapter")]


def adapter_module(name: str) -> ModuleType:
    """Import one adapter family without loading every other scenario module (#1798)."""
    module = importlib.import_module(f"{__package__}.{name}")
    if not hasattr(module, "adapter"):
        raise ValueError(f"{__package__}.{name} defines no adapter()")
    return module


def probe_modules() -> list[ModuleType]:
    """Families that compile a probe while a scenario runs, each through its
    ``probes(build, folder, env)``, which builds them all and runs none; preflight's
    compile check calls it (#1104)."""
    return [module for module in scenario_modules() if hasattr(module, "probes")]


def probe_module(name: str) -> ModuleType:
    """Import one probe family without loading every other scenario module (#1798)."""
    module = importlib.import_module(f"{__package__}.{name}")
    if not hasattr(module, "probes"):
        raise ValueError(f"{__package__}.{name} defines no probes()")
    return module


Hook = Literal["install", "prepare", "game_args", "game_environment", "check", "failed"]


@functools.cache
def _owners(modules: tuple[ModuleType, ...]) -> dict[str, ModuleType]:
    return {
        scenario["name"]: module
        for soak in (False, True)
        for module in modules
        for scenario in module.scenarios(soak)
    }


def hook_modules(scenario: Scenario, hook: Hook) -> list[ModuleType]:
    """The module defining `scenario` when it implements `hook`, else empty."""
    owner = _owners(tuple(scenario_modules())).get(scenario.get("name", ""))
    return [owner] if owner is not None and hasattr(owner, hook) else []


def sanitized() -> bool:
    """Whether the driver's --sanitize selected the ASan and UBSan trees (#505)."""
    return configuration().sanitize


def scenario_list(soak: bool) -> list[Scenario]:
    return [
        scenario for module in scenario_modules() for scenario in module.scenarios(soak)
    ]
