"""Console `setting` lines that no save can confirm (#1240).

The runner confirms each console `setting` line in the first periodic save's
`PATS` chunk. A setting the original marks `SettingFlag::NotInSave` is in no
save, so its line could only be confirmed by chance: a scenario sets it through
its `settings`, which `write_config` puts in `openttd.cfg` before the game
starts.
"""

import functools
import re
from collections.abc import Iterable
from pathlib import Path

from .configuration import configuration
from .models import Scenario

SECTION = re.compile(r"^\[([^\]]+)\]\s*$", re.M)
NOT_IN_SAVE = "SettingFlag::NotInSave"


@functools.cache
def saved_settings(tables: Path) -> dict[str, bool]:
    """Each setting's full name in the original's tables, and whether a save
    holds it.

    An entry's full name is its `name`, else its `var`, as `GetSettingFromName`
    (`src/settings.cpp`) first matches them. It is not saved when its `flags`,
    or the table's `[defaults]` where it gives none, name `NotInSave`: the test
    `GetSettingsDesc` (`src/saveload/settings_sl.cpp`) applies. A name that
    several entries share is saved only when each of them is.
    """
    found: dict[str, bool] = {}
    for path in sorted(tables.glob("*.ini")):
        parts = SECTION.split(path.read_text())
        defaults: dict[str, str] = {}
        for header, body in zip(parts[1::2], parts[2::2], strict=True):
            fields = {
                key.strip(): value.strip()
                for key, separator, value in (
                    line.partition("=") for line in body.splitlines()
                )
                if separator and not key.lstrip().startswith(";")
            }
            if header == "defaults":
                defaults = fields
            elif header.startswith("SDT"):
                name = fields.get("name", "").strip('"') or fields["var"]
                saved = NOT_IN_SAVE not in fields.get(
                    "flags", defaults.get("flags", "")
                )
                found[name] = found.get(name, True) and saved
    return found


def unsaved_lines(
    console: Iterable[str], tables: Path | None = None
) -> list[tuple[str, str]]:
    """Each console `setting` line no save holds, with why.

    The harness does not resolve the original's unique short form of a name,
    so a name that is no entry's full name is refused too.
    """
    lines = [line for line in console if line.split()[:1] == ["setting"]]
    if not lines:
        return []
    folder = tables or configuration().reference / "src/table/settings"
    saved = saved_settings(folder)
    if not saved:
        raise RuntimeError(f"no settings tables in {folder}")
    refused = []
    for line in lines:
        name = line.split()[1] if len(line.split()) > 1 else ""
        if name not in saved:
            refused.append((line, "names no setting in full"))
        elif not saved[name]:
            refused.append((line, "sets a setting no save holds (NotInSave)"))
    return refused


def refuse_unsaved(scenario: Scenario, tables: Path | None = None) -> None:
    """Raise before a game starts whose console sets a setting no save holds."""
    refused = unsaved_lines(scenario.get("console", []), tables)
    if refused:
        line, why = refused[0]
        raise RuntimeError(
            f"{scenario.get('name', 'scenario')}: console line {line!r} {why}:"
            " set it through the scenario's settings"
        )
