#!/usr/bin/env python3
"""Regression checks for the crash-log-survey scenario's masks."""

import json
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from simulation import crash_log

GAMELOG = (
    "    Revision text changed to {}, savegame version 362, {}modified,"
    " _openttd_newgrf_version = {}"
)


def log(**changes: object) -> str:
    """A small log in the layout the game writes, with sorted keys."""
    record = {
        "date": "2000-01-01 00:00:00 (UTC)",
        "game": {"gamelog": ["start", GAMELOG.format("15.3", "not ", "0x1f")]},
        "info": {
            "compiler": {"extra": "a", "name": "GCC"},
            "openttd": {"bits": 64, "version": {"content": "15.3", "hash": "1"}},
        },
        "stacktrace": ["a [0x1]", "b"],
        "timers": {"date": "1"},
        **changes,
    }
    return json.dumps(record, indent=4, sort_keys=True)


class Masks(unittest.TestCase):
    def test_values_that_name_the_build_or_the_moment_are_cut(self) -> None:
        other = log(
            date="2001-01-01 00:00:00 (UTC)",
            game={"gamelog": ["start", GAMELOG.format("g1", "", "0x2")]},
            info={
                "compiler": {"extra": "b", "name": "GCC", "version": "1"},
                "openttd": {"bits": 64, "version": {"content": "15.3", "hash": "2"}},
            },
            stacktrace=["c"],
        )
        self.assertNotEqual(other, log())
        self.assertEqual(crash_log.masked(other), crash_log.masked(log()))

    def test_every_other_value_and_the_layout_are_kept(self) -> None:
        for changes in (
            {"timers": {"date": "2"}},
            {"game": {"gamelog": ["other"]}},
            {"zeal": []},
        ):
            with self.subTest(changes=changes):
                self.assertNotEqual(
                    crash_log.masked(log(**changes)), crash_log.masked(log())
                )
        flat = "\n".join(line.replace(": ", ":") for line in log().splitlines())
        self.assertNotEqual(crash_log.masked(flat), crash_log.masked(log()))


if __name__ == "__main__":
    unittest.main()
