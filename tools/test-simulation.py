#!/usr/bin/env python3
"""Exercise simulation determinism, runtime isolation and semantic speed reports."""

import contextlib
import dataclasses
import datetime
import fcntl
import gzip
import hashlib
import inspect
import io
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import tarfile
import tempfile
import threading
import time
import unittest
import unittest.mock
import zlib
from collections.abc import Callable, Sequence
from concurrent.futures import ThreadPoolExecutor
from dataclasses import replace
from functools import partial
from pathlib import Path
from types import ModuleType, SimpleNamespace
from typing import Any, cast
from unittest.mock import patch

from code_lines import without_comments
from simulation import (
    aircraft,
    community_ai,
    configuration,
    console_settings,
    downloads,
    engines,
    gui,
    ledger,
    memcheck,
    newgrf_drawing,
    newgrf_loading,
    platform_subset,
    reference_counts,
    reference_stops,
    registry,
    roads,
    runtime,
    sanitizers,
    savegame,
    scenario_runner,
    session,
    worlds,
)
from simulation import (
    cli as simulation_cli,
)
from simulation import core as simulate
from simulation import (
    game as game_module,
)
from simulation import instructions as ir
from simulation import models as simulate_models
from simulation.instructions import SPEED_BUDGETS, speed_budget

import migration

simulate.scenario_modules()


class SimulationDeterminismTests(unittest.TestCase):
    def test_save_comparison_distinguishes_non_minimal_gamma(self) -> None:
        g = simulate.gamma
        header = b"\x0a" + g(1) + b"s" + b"\x00"  # One SLE_FILE_STRING field "s".

        def save(element_length: bytes, body: bytes) -> bytes:
            chunk = b"TEST\x03" + g(len(header) + 1) + header
            return b"OTTN\0\0\0\0" + chunk + element_length + body + b"\x00" * 5

        body = g(2) + b"ab"
        minimal = simulate.parse_save(save(g(len(body) + 1), body))["TEST"]
        for name, element_length, element, expected in (
            (
                "element length",
                b"\x80" + g(len(body) + 1),
                body,
                ("", "gamma encoding", 0, 1),
            ),
            (
                "string length",
                g(len(body) + 2),
                b"\x80\x02ab",
                ("0", "encoding", "026162", "80026162"),
            ),
        ):
            candidate = simulate.parse_save(save(element_length, element))["TEST"]
            stats = cast(simulate.Stats, {"elements": 0, "masked": {}})
            with self.subTest(name):
                self.assertEqual(
                    list(simulate.compare_chunk("TEST", minimal, candidate, stats)),
                    [expected],
                )
        stats = cast(simulate.Stats, {"elements": 0, "masked": {}})
        self.assertEqual(
            list(simulate.compare_chunk("TEST", minimal, minimal, stats)), []
        )

    def test_save_comparison_reports_chunk_order_and_duplicates(self) -> None:
        def riff(cid: bytes, body: bytes) -> bytes:
            return cid + b"\x00" + len(body).to_bytes(3, "big") + body

        first, second = riff(b"AAAA", b"\x01"), riff(b"BBBB", b"\x02")

        def save(*chunks: bytes) -> bytes:
            return b"OTTN\0\0\0\0" + b"".join(chunks) + b"\0\0\0\0"

        with tempfile.TemporaryDirectory() as folder:
            ref_path = Path(folder) / "reference.sav"
            ref_path.write_bytes(save(first, second))
            for name, chunks, candidate in (
                ("reordered", (second, first), "BBBB AAAA"),
                ("duplicated", (first, second, second), "AAAA BBBB BBBB"),
                ("same", (first, second), None),
            ):
                cand_path = Path(folder) / f"{name}.sav"
                cand_path.write_bytes(save(*chunks))
                stats = cast(simulate.Stats, {"chunks": 0, "elements": 0, "masked": {}})
                records = savegame.compare_saves(ref_path, cand_path, stats=stats)
                with self.subTest(name):
                    order = [r for r in records if r["field"] == "chunk order"]
                    if candidate is None:
                        self.assertEqual(records, [])
                    else:
                        self.assertEqual(
                            [(r["reference"], r["candidate"]) for r in order],
                            [(repr("AAAA BBBB"), repr(candidate))],
                        )

    def test_townname_observations_require_every_style(self) -> None:
        lines = [
            "LOADING townname first styles 1",
            "LOADING townname first style 0 35414E54 0 true 41",
            "LOADING townname first style 1 00000000 8384 false 28",
        ]
        self.assertEqual(newgrf_loading.townname_observations(lines, ("first",)), lines)
        for index in range(len(lines)):
            with self.subTest(missing=index), self.assertRaises(RuntimeError):
                newgrf_loading.townname_observations(
                    lines[:index] + lines[index + 1 :], ("first",)
                )

    def test_unnamed_fixture_runs_and_named_river_diagnostics(self) -> None:
        # Unnamed preparation dicts run no family hooks, while registered
        # scenarios run their owning module's hooks.
        generated = dict(kind="generate", seed=86, map_log2=7, land_generator=1)
        cases = (
            (generated, []),
            (dict(kind="save", save="fixture.sav"), []),
            (dict(generated, name="generate-river-search"), ["-d", "yapf=3"]),
        )
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            # A tracked save whose viewport is on its map launches as it is.
            shutil.copy(
                migration.ROOT / "migration/saves/road-crossing.sav",
                root / "fixture.sav",
            )
            for scenario, diagnostics in cases:
                with (
                    self.subTest(scenario=scenario),
                    patch.object(
                        game_module, "game_slot", return_value=contextlib.nullcontext()
                    ),
                    patch.object(game_module.subprocess, "run") as launch,
                ):
                    launch.return_value.returncode = 0
                    run = simulate.run_game(
                        cast(simulate.Scenario, dict(scenario, ticks=1)),
                        root / "openttd",
                        root,
                        root / "run",
                        10,
                        {},
                        False,
                    )
                    self.assertEqual(run["exit"], 0)
                    options = [
                        run["command"][index - 1 : index + 1]
                        for index, arg in enumerate(run["command"])
                        if arg == "yapf=3"
                    ]
                    self.assertEqual(options, [diagnostics] if diagnostics else [])
                    launch.assert_called_once()

    def test_unnamed_controller_inputs_install_their_ai(self) -> None:
        cases = (
            (
                {"aircraft_controller_setup": True},
                "aircraft-controller-ai",
                "aircraft-controller",
                "main.nut",
                'AIRCRAFT_ACTION <- "none";',
                ["-d", "script=2"],
                lambda sc, plan: aircraft.configure_setup(
                    cast(aircraft.Scenario, sc), plan
                ),
            ),
            (
                {"road_setup": "flooding"},
                "road-scenario-ai",
                "road-crossing",
                "setup.nut",
                'ROAD_SETUP <- "flooding";',
                [],
                lambda sc, plan: roads.install(cast(roads.Scenario, sc), plan["dir"]),
            ),
        )
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for keys, source, installed, main, parameter, diagnostics, apply in cases:
                with self.subTest(source=source):
                    source_dir = simulate.ROOT / "tools" / source
                    run_dir = root / installed
                    scenario = cast(
                        simulate.Scenario,
                        dict(
                            kind="generate",
                            seed=86,
                            map_log2=7,
                            land_generator=1,
                            ticks=1,
                            scenario_ai=str(source_dir),
                            **keys,
                        ),
                    )
                    plan = simulate.prepare_game(
                        scenario,
                        root / "openttd",
                        root,
                        run_dir,
                        10,
                        {},
                        False,
                    )
                    ai = run_dir / "ai" / installed
                    # Without SHARED_HOOKS, unnamed setups receive no implicit hooks.
                    self.assertFalse(ai.exists())
                    self.assertNotIn("-d", plan["command"])
                    apply(scenario, plan)
                    self.assertEqual(
                        (ai / "main.nut").read_bytes(), (source_dir / main).read_bytes()
                    )
                    self.assertIn(parameter, (ai / "parameters.nut").read_text())
                    self.assertEqual(
                        [
                            list(pair)
                            for pair in zip(
                                plan["command"], plan["command"][1:], strict=False
                            )
                            if pair[0] == "-d"
                        ],
                        [diagnostics] if diagnostics else [],
                    )

    def test_each_requested_selector_must_match_before_any_run(self) -> None:
        stderr = io.StringIO()
        with (
            patch.object(
                simulation_cli, "scenario_list", return_value=[{"name": "valid"}]
            ),
            patch.object(sys, "argv", ["simulate.py", "valid", "misspelled", "--list"]),
            contextlib.redirect_stderr(stderr),
        ):
            with self.assertRaises(SystemExit) as error:
                simulate.main()
        self.assertEqual(error.exception.code, 2)
        self.assertIn("misspelled", stderr.getvalue())

    def test_the_memory_check_names_default_scenarios_once(self) -> None:
        """A renamed scenario would stop the whole run at its selection (#1533)."""
        default = {scenario["name"] for scenario in simulate.scenario_list(False)}
        for file, least in (("memory-check.txt", 100), ("memcheck.txt", 10)):
            with self.subTest(file):
                path = simulate.ROOT / "tools/simulation" / file
                lines = path.read_text().splitlines()
                names = [line for line in lines if not line.startswith("#")]
                self.assertGreaterEqual(len(names), least)
                self.assertEqual(len(names), len(set(names)))
                self.assertEqual(set(names) - default, set())

    def test_exact_and_substring_selectors_preserve_selection(self) -> None:
        output = io.StringIO()
        with (
            patch.object(
                simulation_cli,
                "scenario_list",
                return_value=[
                    {"name": "valid"},
                    {"name": "valid-extended"},
                    {"name": "other-test"},
                ],
            ),
            patch.object(sys, "argv", ["simulate.py", "other", "valid", "--list"]),
            contextlib.redirect_stdout(output),
        ):
            self.assertEqual(simulate.main(), 0)
        self.assertEqual(output.getvalue().splitlines(), ["other-test", "valid"])

    def test_write_config_preserves_newgrf_order_and_updates_keys_in_place(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as directory:
            run_dir = Path(directory)
            scenario = cast(
                simulate.Scenario,
                {
                    "kind": "generate",
                    "map_log2": 7,
                    "land_generator": 1,
                    "settings": {
                        "difficulty": {"disasters": "false", "max_loan": 1000000},
                        "newgrf": {
                            "firs.tar/firs.grf": "",
                            "iron-horse.tar/iron-horse.grf": "1 2",
                            "jppo.tar/jppo.grf": "",
                        },
                    },
                },
            )
            game_module.write_config(scenario, run_dir, run_dir)
            text = (run_dir / "openttd.cfg").read_text()
        sections: dict[str, list[str]] = {}
        current = ""
        for line in text.splitlines():
            if line.startswith("[") and line.endswith("]"):
                current = line[1:-1]
                sections.setdefault(current, [])
            elif line.strip():
                sections[current].append(line)
        self.assertEqual(
            sections["newgrf"],
            [
                "firs.tar/firs.grf = ",
                "iron-horse.tar/iron-horse.grf = 1 2",
                "jppo.tar/jppo.grf = ",
            ],
        )
        self.assertEqual(
            [line for line in sections["difficulty"] if line.startswith("disasters")],
            ["disasters = false"],
        )
        self.assertEqual(
            game_module.set_option("[misc]", "misc", "a = 1"), "[misc]\na = 1\n"
        )

    def test_end_mismatch_compares_exits_and_full_logs_without_retry(self) -> None:
        calls: list[Path]
        compared: list[Path]
        calls, compared = [], []

        def run(
            scenario: simulate.Scenario,
            binary: Path,
            build: Path,
            folder: Path,
            *args: object,
            **kwargs: object,
        ) -> dict[str, Any]:
            calls.append(folder)
            return {
                "exit": 0,
                "seconds": 0,
                "snapshots": (
                    [folder / "save/autosave/dmp_cmds_extra.sav"]
                    if folder.name == "candidate"
                    else []
                )
                + [folder / "save/autosave/exit.sav"],
                "log": ["same", "extra"] if folder.name == "candidate" else ["same"],
                "trace": ["cmd: 1"]
                + ["warning: town cache mismatch: town 1"]
                * (folder.name == "candidate"),
                "stdout": b"",
            }

        with (
            patch.object(registry, "scenario_modules", return_value=[]),
            patch.object(scenario_runner, "run_game", side_effect=run),
            patch.object(
                scenario_runner,
                "save_moment",
                side_effect=lambda p: (1, 0, 2 if "candidate" in p.parts else 1),
            ),
            patch.object(
                scenario_runner,
                "compare_saves",
                side_effect=lambda a, b, *args: compared.append(a) or [],
            ),
        ):
            result = simulate.run_scenario(
                cast(
                    simulate.Scenario,
                    {"name": "strict", "short_checkpoint": True, "ticks": 2},
                ),
                cast(dict[str, Path], {"reference": None, "candidate": None}),
                cast(dict[str, Path], {"reference": None, "candidate": None}),
                Path("unused"),
                20,
                10,
                {},
            )
        self.assertFalse(result["passed"])
        self.assertEqual(len(calls), 4)
        self.assertEqual(len(compared), 2)
        self.assertEqual(len(result["problems"]), 4)
        self.assertEqual(
            [d["snapshot"] for d in result["differences"]],
            ["snapshots/trace", "snapshots/log", "plain/trace", "plain/log"],
        )

    # Two logs of the original at `-d desync=3`, with their folders replaced by `{run}`:
    # `water-commands`, and the capture of `stations-commands-resolver-reload`.
    WATER_LOG = """\
[2026-12-28 08:15:29] new_map: 00000000
[2026-12-28 08:15:29] save: 00000000; 00; dmp_cmds_00000000_00000000.sav
[2026-12-28 08:15:29] load: opntitle.dat
[2026-12-28 08:15:29] load: {run}/migration/saves/water-structures.sav
[2026-12-28 08:15:29] cmd: 000ae5d1; 48; ff; 00000047; 00000000; 0100 (CmdPause)
[2026-12-28 08:15:29] warning: infrastructure cache mismatch: company 1
[2026-12-28 08:15:29] save: 000ae5d1; 49; exit.sav
"""
    STATION_LOG = """\
[2026-12-28 08:17:14] load: {run}/input/reference/stations.sav
[2026-12-28 08:17:14] warning: discarding persistent storage changes: Feature 22, GrfID 39395352, Tile 5825
[2026-12-28 08:17:14] cmd: 000ae5df; 24; ff; 00000047; 00000000; 0100 (CmdPause)
"""

    def traced(self, text: str) -> list[str]:
        with tempfile.TemporaryDirectory() as directory:
            run = Path(directory)
            self.assertEqual(game_module.trace_lines(run), [])
            log = run / "save/autosave/commands-out.log"
            log.parent.mkdir(parents=True)
            log.write_text(text.replace("{run}", directory))
            return game_module.trace_lines(run)

    def test_the_command_log_is_read_whole_but_for_what_differs_by_run(self) -> None:
        warning = "warning: infrastructure cache mismatch: company 1"
        trace = self.traced(self.WATER_LOG)
        self.assertEqual(
            trace,
            [
                "new_map: 00000000",
                "save: 00000000; 00; dmp_cmds_00000000_00000000.sav",
                "load: opntitle.dat",
                "load: water-structures.sav",
                "cmd: 000ae5d1; 48; ff; 00000047; 00000000; 0100 (CmdPause)",
                warning,
                "save: 000ae5d1; 49; exit.sav",
            ],
        )
        self.assertEqual(game_module.cache_warnings(trace), [warning])
        lost = self.WATER_LOG.replace(f"[2026-12-28 08:15:29] {warning}\n", "")
        self.assertNotEqual(self.traced(lost), trace)

    def test_two_games_without_a_command_log_are_no_match(self) -> None:
        run = {"exit": 0, "trace": []}
        runs = cast(Any, dict.fromkeys(simulate.ROLES, run))
        self.assertEqual(
            scenario_runner.failures("snapshots", True, runs),
            [f"snapshots: {role} has no command log" for role in simulate.ROLES],
        )
        self.assertEqual(scenario_runner.failures("plain", False, runs), [])
        logged = cast(Any, dict.fromkeys(simulate.ROLES, run | {"trace": ["cmd: 1"]}))
        self.assertEqual(scenario_runner.failures("snapshots", True, logged), [])

    def test_gameless_scenario_needs_no_command_log(self) -> None:
        """`gui-bootstrap` ends at the graphics prompt before a game starts (#1624)."""

        def run(
            scenario: simulate.Scenario,
            binary: Path,
            build: Path,
            folder: Path,
            *args: object,
            **kwargs: object,
        ) -> dict[str, Any]:
            return {
                "exit": 0,
                "seconds": 0,
                "snapshots": [],
                "log": ["same"],
                "trace": [],
                "stdout": b"",
            }

        nothing = cast(dict[str, Path], dict.fromkeys(simulate.ROLES))
        with (
            patch.object(registry, "scenario_modules", return_value=[]),
            patch.object(scenario_runner, "run_game", side_effect=run),
        ):
            for gameless, expected in ((True, True), (False, False)):
                with self.subTest(gameless=gameless):
                    scenario = {
                        "name": "bootstrap",
                        "short_checkpoint": True,
                        "saveless": True,
                        "ticks": 1,
                        **({"gameless": True} if gameless else {}),
                    }
                    result = simulate.run_scenario(
                        cast(simulate.Scenario, scenario),
                        nothing,
                        nothing,
                        Path("unused"),
                        20,
                        10,
                        {},
                    )
                    self.assertEqual(result["passed"], expected, result["problems"])
                    if not gameless:
                        self.assertEqual(
                            result["problems"],
                            [
                                f"snapshots: {role} has no command log"
                                for role in simulate.ROLES
                            ],
                        )

    def test_session_capture_mode_checks_desync_command_logs(self) -> None:
        """Real OpenTTD 15.3 `session-lifecycle` and `water-commands` desync traces
        exercise missing logs, trace mismatches, and CANDIDATE_BOTH cache warnings."""
        # Verbatim `SESSION state` lines and `-d desync=3` trace excerpt from OpenTTD 15.3 `session-lifecycle`.
        real_checks = (
            "clock-exception",
            "script-exception",
            "scan-request",
            "scan-busy",
            "scan-reentry",
            "scan-replacement",
            "missing-load",
            "partial-load",
            "landscaping-live-rates",
            "configured-dimensions-differ",
            "configured-dimensions-generated",
            "new-settings",
            "current-settings",
            "editor-owner",
            "heightmap-new-settings",
            *session.SETTING_CHECKS,
        )
        real_log = [
            "SESSION state before-normal 1 0 0 730846 44 0 730846 44 298286 1058554203 1542617746 0 18334461238609585427 0 0",
            "SESSION state normal 1 0 0 730846 45 0 730846 45 298287 2943575791 1335727562 14680064 11623240663163862082 0 0",
            "SESSION state paused 1 0 1 730846 45 0 730846 45 298287 2943575791 1335727562 29360128 11623240663163862082 0 0",
            "SESSION state modal-paused 1 0 1 730846 45 0 730846 45 298287 2943575791 1335727562 29360128 11623240663163862082 0 0",
            "SESSION state modal 1 0 0 730846 45 0 730846 45 298287 2943575791 1335727562 29360128 11623240663163862082 0 0",
            "SESSION state before-editor 2 0 0 712223 0 0 712223 0 0 1074815794 4023459891 0 8287007480390330501 16 16",
            "SESSION state editor 2 0 0 712223 0 0 712223 0 0 1074815794 4023459891 0 8287007480390330501 16 16",
            *(f"SESSION check {name} true" for name in real_checks),
        ]
        real_trace = (
            "load: opntitle.dat",
            "load: input-viewport.sav",
            "save: 000b26de; 2d; {states}/normal.sav",
            "warning: discarding persistent storage changes: Feature 255, GrfID 00000000, Tile 4294967295",
            "cmd: 000ade1f; 00; ff; 00000047; 00000000; 0001 (CmdPause)",
            "save: 000b2575; 02; exit.sav",
        )
        water_trace = self.traced(self.WATER_LOG)
        scenario = cast(
            session.Scenario,
            {"name": "session-lifecycle", "session": True, "witnesses": False},
        )
        executables: dict[str, Path] = {role: Path(role) for role in simulate.ROLES}

        def run_case(
            traces_by_role: dict[str, Sequence[str]],
            env: dict[str, str],
        ) -> None:
            with tempfile.TemporaryDirectory() as directory:
                folder = Path(directory)

                def fake_run_game(
                    setup: simulate.Scenario,
                    binary: Path,
                    build: Path,
                    run_dir: Path,
                    *args: object,
                ) -> dict[str, Any]:
                    role = run_dir.parent.name
                    states = folder / role / "states-desync"
                    return {
                        "exit": 0,
                        "log": list(real_log),
                        "trace": [
                            line.replace("{states}", str(states))
                            for line in traces_by_role[role]
                        ],
                    }

                job = simulate.Job(executables, executables, folder, 10, env)
                with (
                    patch.object(session.core, "run_game", side_effect=fake_run_game),
                    patch.object(session, "compare_state"),
                ):
                    session.capture_mode(scenario, executables, job, folder, True)

        # Equal real traces (normalizing per-role states dir and ignoring benign
        # discarded-storage warning) pass even under CANDIDATE_BOTH=1.
        run_case(
            {"reference": real_trace, "candidate": real_trace},
            {simulate_models.CANDIDATE_BOTH: "1"},
        )
        # (a) Missing command log in desync mode fails.
        with self.assertRaisesRegex(
            RuntimeError, "desync: candidate session capture has no command log"
        ):
            run_case({"reference": real_trace, "candidate": ()}, {})
        # (b) Differing command logs between reference and candidate fail.
        with self.assertRaisesRegex(
            RuntimeError, "desync: actual session command logs differ"
        ):
            run_case(
                {
                    "reference": real_trace,
                    "candidate": [
                        line for line in real_trace if "(CmdPause)" not in line
                    ],
                },
                {},
            )
        # (c) Identical real cache warning passes pair comparison when CANDIDATE_BOTH
        # is unset, and fails when CANDIDATE_BOTH=1.
        run_case({"reference": water_trace, "candidate": water_trace}, {})
        with self.assertRaisesRegex(
            RuntimeError,
            "desync: reference session capture logged "
            "'warning: infrastructure cache mismatch: company 1'",
        ):
            run_case(
                {"reference": water_trace, "candidate": water_trace},
                {simulate_models.CANDIDATE_BOTH: "1"},
            )

    def test_an_input_named_after_its_game_compares(self) -> None:
        # Of `companies-competitor-reload`.
        line = "[2026-12-28 09:46:27] load: {run}/input/reload-input-candidate.sav\n"
        self.assertEqual(
            self.traced(line), self.traced(line.replace("candidate", "reference"))
        )

    def test_discarded_storages_compare_in_any_order(self) -> None:
        trace = self.traced(self.STATION_LOG)
        self.assertEqual(trace[0], "load: stations.sav")
        self.assertEqual(game_module.cache_warnings(trace), [])
        first = self.STATION_LOG.splitlines(keepends=True)[1]
        other = first.replace("Tile 5825", "Tile 3019")
        both = [
            self.STATION_LOG.replace(first, a + b)
            for a, b in ((first, other), (other, first))
        ]
        self.assertEqual(self.traced(both[0]), self.traced(both[1]))

    def test_a_failed_game_is_reported_by_its_exit_and_its_checks_are_skipped(
        self,
    ) -> None:
        checked: list[str] = []

        def check(
            scenario: simulate.Scenario,
            run: dict[str, Any],
            mode: str,
            role: str,
            _: object,
        ) -> None:
            checked.append(role)
            run["snapshots"][-1]

        def failed(
            _: object, run: dict[str, Any], mode: str, role: str, result: dict[str, Any]
        ) -> None:
            result["notes"].append(f"{mode}: {role} said why")

        for saves, problems in (
            # The game saved, then failed as it shut down: both ended together.
            (["exit.sav"], ["snapshots: candidate exited with 139"]),
            (
                [],
                [
                    "snapshots: candidate exited with 139",
                    "snapshots: an exit save is missing",
                ],
            ),
        ):

            def run(
                scenario: object,
                binary: object,
                build: object,
                folder: Path,
                *args: object,
                saves: list[str] = saves,
                **kwargs: object,
            ) -> dict[str, Any]:
                failed = folder.name == "candidate"
                return {
                    "exit": 139 if failed else 0,
                    "seconds": 0,
                    "snapshots": [
                        folder / name for name in (saves if failed else ["exit.sav"])
                    ],
                    "log": [],
                    "trace": ["save: exit.sav"],
                    "stdout": b"",
                }

            checked.clear()
            with (
                self.subTest(saves=saves),
                patch.object(registry, "scenario_modules", return_value=[]),
                patch.object(
                    scenario_runner,
                    "hook_modules",
                    lambda _, hook: [SimpleNamespace(check=check, failed=failed)],
                ),
                patch.object(scenario_runner, "run_game", side_effect=run),
                patch.object(scenario_runner, "save_moment", return_value=(1, 0, 74)),
                patch.object(scenario_runner, "compare_saves", return_value=[]),
            ):
                nothing = cast(dict[str, Path], dict.fromkeys(simulate.ROLES))
                scenario = {"name": "fails", "short_checkpoint": True, "ticks": 2}
                result = simulate.run_scenario(
                    cast(simulate.Scenario, scenario),
                    nothing,
                    nothing,
                    Path("unused"),
                    20,
                    10,
                    {},
                )
            self.assertFalse(result["passed"])
            found = [p for p in result["problems"] if p.startswith("snapshots: ")]
            self.assertEqual(found, problems)
            self.assertEqual(checked, ["reference"] * 2)
            self.assertEqual(
                result["notes"],
                ["snapshots: candidate said why", "plain: candidate said why"],
            )

    def test_scenario_modes_skips_redundant_and_prepare_only_runs(self) -> None:
        cases: tuple[tuple[dict[str, Any], int, tuple[tuple[str, bool], ...]], ...] = (
            ({"name": "prep", "ticks": 200, "prepare_only": True}, 0, ()),
            (
                {"name": "draw", "ticks": 1, "short_checkpoint": True, "draw": True},
                0,
                (("plain", False),),
            ),
            (
                {"name": "gui", "ticks": 1, "short_checkpoint": True, "gui": "x"},
                0,
                (("snapshots", True),),
            ),
            (
                {"name": "one", "ticks": 1, "short_checkpoint": True},
                0,
                (("snapshots", True),),
            ),
            (
                {"name": "threaded", "ticks": 0, "snapshot_minimum": 1},
                0,
                (("snapshots", True), ("plain", False)),
            ),
            (
                {"name": "multi", "ticks": 74, "short_checkpoint": True},
                0,
                (("snapshots", True), ("plain", False)),
            ),
            (
                {"name": "bench", "ticks": 1, "short_checkpoint": True, "draw": True},
                2,
                (("plain", False), ("plain", False)),
            ),
        )
        for scenario, reps, expected in cases:
            with self.subTest(name=scenario["name"], reps=reps):
                self.assertEqual(
                    scenario_runner.scenario_modes(
                        cast(simulate.Scenario, scenario), reps
                    ),
                    expected,
                )

    def test_every_prepare_hook_takes_the_job(self) -> None:
        # `prepare_scenario` calls the hooks through a cast, so ty checks none.
        found = 0
        for module in simulate.scenario_modules():
            if prepare := getattr(module, "prepare", None):
                found += 1
                with self.subTest(module=module.__name__):
                    names = list(inspect.signature(prepare).parameters)
                    self.assertEqual(names, ["scenario", "job", "result"])
        self.assertGreater(found, 0)

    @unittest.skipUnless(sys.platform == "linux", "Linux child resource policy")
    def test_launcher_denies_threads_without_changing_parent_limit(self) -> None:
        import resource

        before = resource.getrlimit(resource.RLIMIT_NPROC)
        result = subprocess.run(
            [
                sys.executable,
                str(simulate.ROOT / "tools/simulation/game_launcher.py"),
                sys.executable,
                "-c",
                "import resource, _thread; print(resource.getrlimit(resource.RLIMIT_NPROC)); "
                "\ntry: _thread.start_new_thread(lambda: None, ())"
                "\nexcept RuntimeError: print('denied')",
            ],
            capture_output=True,
            text=True,
        )
        self.assertEqual(resource.getrlimit(resource.RLIMIT_NPROC), before)
        if os.geteuid() == 0:
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("did not prevent threads", result.stderr)
        else:
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(result.stdout.splitlines(), ["(0, 0)", "denied"])

    @unittest.skipUnless(sys.platform == "linux", "Linux child resource policy")
    def test_a_game_that_logs_without_end_dies(self) -> None:
        if os.geteuid() == 0:
            self.skipTest("the launcher refuses to run as root")
        from simulation import game_launcher

        launcher = str(simulate.ROOT / "tools/simulation/game_launcher.py")
        limit = game_launcher.LARGEST_FILE
        for size, code in ((limit, 0), (limit + 1, -signal.SIGXFSZ)):
            # A hole takes no disk space.
            dd = f"dd if=/dev/zero bs=1 count=1 seek={size - 1} conv=notrunc"
            with self.subTest(size=size), tempfile.TemporaryFile() as log:
                command = [sys.executable, launcher, *dd.split()]
                result = subprocess.run(command, stdout=log, stderr=subprocess.PIPE)
                self.assertEqual(result.returncode, code, result.stderr)


class SimulationRuntimeTests(unittest.TestCase):
    def exercise(
        self,
        *,
        custom: bool = False,
        self_compare: bool = False,
        passed: bool = True,
        crash: bool = False,
    ) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "tools").mkdir()
            (root / "head").write_text("initial-checkout")
            (root / "status").write_text(" M tracked-file")
            # A tiny driver fixture supplies paths; actual simulation
            # main(), runtime copying and executable launches stay exercised.
            (root / "tools/migration.py").write_text(
                "from contextlib import nullcontext\n"
                "from pathlib import Path\n"
                "ROOT = Path(__file__).resolve().parents[1]\n"
                "LOCAL = COMMON_LOCAL = ROOT / '.local'\n"
                "REFERENCE = ROOT / 'reference-source'\n"
                "REFERENCE_BUILD = ROOT / 'reference'\n"
                "CANDIDATE_BUILD = ROOT / 'build-rust'\n"
                "SANITIZE = False\n"
                "def reference_lock(shared=False): return nullcontext()\n"
                "def environment(): return {}\n"
                "def git(*args):\n"
                "    return (ROOT / ('head' if args[0] == 'rev-parse' else 'status')).read_text()\n"
            )
            driver = ModuleType("fixture_driver")
            driver.__file__ = str(root / "tools/migration.py")
            exec((root / "tools/migration.py").read_text(), vars(driver))
            ai_initial: dict[str, str] = {}
            for folder in ("town-name-observer", "tree-scenario-ai"):
                ai = root / "tools" / folder
                ai.mkdir()
                (ai / "main.nut").write_text(f"{folder}-before")
                ai_initial[folder] = hashlib.sha256(
                    (ai / "main.nut").read_bytes()
                ).hexdigest()
            originals: dict[str, Path]
            assets: dict[str, Path]
            originals, assets = {}, {}
            for role in ("reference", "candidate"):
                if role == "candidate" and self_compare:
                    continue
                build = root / (
                    "reference"
                    if role == "reference"
                    else "custom-build"
                    if custom
                    else "build-rust"
                )
                (build / "lang").mkdir(parents=True)
                asset = root / f"{role}-asset"
                asset.write_text(f"{role}-data-before")
                (build / "lang/linked-data").symlink_to(Path("../..") / asset.name)
                (build / "lang/missing-data").symlink_to("absent-relative-target")
                binary = build / ("openttd" if role == "reference" else "openttd-rust")
                binary.write_text(f"print('{role}-before')\n")
                originals[role], assets[role] = binary, asset

            invocations: list[str] = []

            def run(
                scenario: simulate.Scenario,
                binaries: dict[str, Path],
                builds: dict[str, Path],
                *args: object,
            ) -> dict[str, Any]:
                for role in ("reference", "candidate"):
                    original_role = "reference" if self_compare else role
                    output = subprocess.check_output(
                        [sys.executable, binaries[role]], text=True
                    ).strip()
                    self.assertEqual(output, f"{original_role}-before")
                    self.assertEqual(
                        (builds[role] / "lang/linked-data").read_text(),
                        f"{original_role}-data-before",
                    )
                    self.assertFalse((builds[role] / "lang/missing-data").exists())
                folder = (
                    "town-name-observer"
                    if "town_seeds" in scenario
                    else "tree-scenario-ai"
                )
                self.assertEqual(
                    (Path(scenario["scenario_ai"]) / "main.nut").read_text(),
                    f"{folder}-before",
                )
                if crash:
                    raise RuntimeError("scenario failed unexpectedly")
                invocations.append(scenario["name"])
                if len(invocations) == 1:
                    for role, binary in originals.items():
                        replacement = binary.with_suffix(".new")
                        replacement.write_text(f"print('{role}-after')\n")
                        replacement.replace(binary)
                        assets[role].write_text(f"{role}-data-after")
                    for folder in ai_initial:
                        (root / "tools" / folder / "main.nut").write_text(
                            f"{folder}-after"
                        )
                    (root / "head").write_text("later-checkout")
                    (root / "status").write_text("")
                return {
                    "scenario": scenario["name"],
                    "plain_speed": {
                        "median_candidate_reference_ratio": 1.0,
                        "budget": speed_budget("generate-tgp-256-1", 1.0),
                    },
                    "passed": passed,
                    "snapshots": 1,
                    "stats": {"chunks": 1, "elements": 1, "masked": {}},
                    "differences": [],
                    "problems": [],
                }

            argv = ["simulate.py", "--jobs", "1"]
            if self_compare:
                argv += ["--self", "--candidate", str(root / "missing")]
            elif custom:
                argv += ["--candidate", str(originals["candidate"])]
            with (
                patch.object(simulation_cli, "ROOT", root),
                patch.object(
                    simulation_cli,
                    "scenario_list",
                    return_value=[
                        {"name": "a", "town_seeds": True},
                        {"name": "b", "trees": "commands"},
                    ],
                ),
                patch.object(simulation_cli, "run_scenario", side_effect=run),
                patch.object(sys, "argv", argv),
                patch.object(configuration, "_current", configuration.configuration()),
                contextlib.redirect_stdout(io.StringIO()),
            ):
                if crash:
                    with self.assertRaisesRegex(RuntimeError, "scenario failed"):
                        simulate.main(driver)
                    run = cast(Any, next((root / ".local/simulation").iterdir()))
                    self.assertFalse((run / "reference-runtime").exists())
                    self.assertFalse((run / "candidate-runtime").exists())
                    self.assertFalse((run / "report.json").exists())
                    return
                self.assertEqual(simulate.main(driver), 0 if passed else 1)
            report_path = next((root / ".local/simulation").glob("*/report.json"))
            report = json.loads(report_path.read_text())
            self.assertEqual(report["passed"], passed)
            self.assertEqual(invocations, ["a", "b"])
            self.assertEqual(report["candidate_commit"], "initial-checkout")
            self.assertEqual(report["candidate_status"], " M tracked-file")
            for folder in ai_initial:
                frozen = report_path.parent / "scenario-ai" / folder
                self.assertEqual((frozen / "main.nut").read_text(), f"{folder}-before")
            for role in ("reference", "candidate"):
                self.assertFalse((report_path.parent / f"{role}-runtime").exists())

    def test_default_candidate_survives_rebuild(self) -> None:
        self.exercise()

    def test_custom_candidate_uses_its_own_frozen_runtime(self) -> None:
        self.exercise(custom=True)

    def test_reference_self_needs_no_candidate(self) -> None:
        self.exercise(self_compare=True)

    def test_failed_runs_remove_runtimes_and_preserve_results(self) -> None:
        self.exercise(passed=False)

    def test_unexpected_worker_failure_removes_runtimes(self) -> None:
        self.exercise(crash=True)

    def test_fixture_preparation_removes_runtimes_on_pass_and_fail(self) -> None:
        from simulation import aircraft, ships

        for module, name, arguments in (
            (aircraft, "prepare_aircraft_save", ["--prepare-aircraft-save"]),
            (ships, "prepare_water_save", ["--prepare-water-save", "ferry"]),
        ):
            for crash in (False, True):
                with self.subTest(preparation=name, crash=crash):
                    with tempfile.TemporaryDirectory() as directory:
                        root = Path(directory)
                        (root / "tools").mkdir()
                        (root / "tools/migration.py").write_text(
                            "from pathlib import Path\n"
                            "LOCAL = COMMON_LOCAL = Path(__file__).resolve().parents[1] / '.local'\n"
                            "SANITIZE = False\n"
                            "REFERENCE = REFERENCE_BUILD = CANDIDATE_BUILD = LOCAL\n"
                        )

                        driver = ModuleType("fixture_driver")
                        driver.__file__ = str(root / "tools/migration.py")
                        exec((root / "tools/migration.py").read_text(), vars(driver))

                        def prepare(*args: object, crash: bool = crash) -> None:
                            out = cast(Path, args[-2])
                            (out / "reference-runtime").mkdir()
                            (out / "fixture.log").write_text("retained output")
                            if crash:
                                raise RuntimeError("fixture preparation failed")

                        with (
                            patch.object(simulation_cli, "ROOT", root),
                            patch.object(
                                simulation_cli,
                                "scenario_list",
                                return_value=[{"name": "a"}],
                            ),
                            patch.object(module, name, side_effect=prepare),
                            patch.object(sys, "argv", ["simulate.py", *arguments]),
                        ):
                            if crash:
                                with self.assertRaisesRegex(
                                    RuntimeError, "preparation failed"
                                ):
                                    simulate.main(driver)
                            else:
                                self.assertEqual(simulate.main(driver), 0)
                        run = next((root / ".local/simulation").iterdir())
                        self.assertFalse((run / "reference-runtime").exists())
                        self.assertEqual(
                            (run / "fixture.log").read_text(), "retained output"
                        )

    def test_pruning_keeps_newest_ten_completed_runs_and_active_outputs(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            completed: list[Path] = []
            for day in range(1, 14):
                run = root / f"202601{day:02}T000000Z-123"
                (run / "failing-scenario").mkdir(parents=True)
                (run / "report.json").write_text('{"passed": false}')
                (run / "failing-scenario/output.log").write_text("failure evidence")
                completed.append(run)
            active = root / "20250101T000000Z-456"
            (active / "candidate-runtime").mkdir(parents=True)
            (active / "report.json.tmp").write_text("unpublished")
            simulate.prune_simulation_runs(root)
            self.assertEqual(set(root.iterdir()), set(completed[3:] + [active]))
            self.assertTrue((active / "candidate-runtime").is_dir())
            for run in completed[3:]:
                self.assertEqual(
                    (run / "failing-scenario/output.log").read_text(),
                    "failure evidence",
                )


class Cut(BaseException):
    """A kill from outside while a scenario runs."""


class Stopped(Exception):
    """`continuation.stop`, which would end the process, in-process."""


class ContinuedRunTests(unittest.TestCase):
    """`tools/simulate.py --run-dir`, the whole-set members' continued run (#893)."""

    SCENARIOS = [
        {"name": "a"},
        {"name": "b"},
        {"name": "c", "trees": "commands"},
        {"name": "d"},
        {"name": "e"},
    ]

    def setUp(self) -> None:
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        root = self.root = Path(scratch.name)
        (root / "tools").mkdir()
        (root / "tools/migration.py").write_text(
            "from contextlib import nullcontext\n"
            "from pathlib import Path\n"
            "ROOT = Path(__file__).resolve().parents[1]\n"
            "LOCAL = COMMON_LOCAL = ROOT / '.local'\n"
            "REFERENCE = ROOT / 'reference-source'\n"
            "REFERENCE_BUILD = ROOT / 'reference'\n"
            "CANDIDATE_BUILD = ROOT / 'build-rust'\n"
            "SANITIZE = False\n"
            "def reference_lock(shared=False): return nullcontext()\n"
            "def candidate_lock(build, shared=False): return nullcontext()\n"
            "def environment(): return {}\n"
            "def git(*args): return 'commit' if args[0] == 'rev-parse' else ''\n"
        )
        self.driver = ModuleType("fixture_driver")
        self.driver.__file__ = str(root / "tools/migration.py")
        exec((root / "tools/migration.py").read_text(), vars(self.driver))
        (root / "tools/tree-scenario-ai").mkdir()
        (root / "tools/tree-scenario-ai/main.nut").write_text("ai")
        self.binaries = {}
        for role, build, name in (
            ("reference", "reference", "openttd"),
            ("candidate", "build-rust", "openttd-rust"),
        ):
            (root / build / "lang").mkdir(parents=True)
            (root / build / "lang/english.lng").write_text(f"{role} text")
            self.binaries[role] = root / build / name
            self.binaries[role].write_text(f"{role} game")
        self.run_dir = root / ".local/simulation/20261211T000000Z-simulate-soak"
        self.ran: list[str] = []
        self.cut_at: int | None = None
        self.dead = False
        self.during: Any = None

    def scenario(self, scenario: simulate.Scenario, *args: object) -> dict[str, Any]:
        out = cast(Path, args[2])
        if self.dead:  # the process was killed: queued scenarios never start
            raise Cut
        self.ran.append(scenario["name"])
        (out / scenario["name"]).mkdir()
        if "trees" in scenario:
            self.assertEqual(
                (Path(scenario["scenario_ai"]) / "main.nut").read_text(), "ai"
            )
        if self.during is not None:
            self.during()
        if len(self.ran) == self.cut_at:
            self.dead = True
            raise Cut
        passed = scenario["name"] != "d"
        return {
            "scenario": scenario["name"],
            "plain_speed": {"median_candidate_reference_ratio": None},
            "passed": passed,
            "snapshots": 1,
            "stats": {"chunks": 1, "elements": 1, "masked": {}},
            "differences": [],
            "problems": [] if passed else ["end moments differ"],
            "seconds": 1.0,
        }

    def main(
        self,
        *arguments: str,
        scenarios: Sequence[dict[str, Any]] | None = None,
        run_dir: Path | None = None,
    ) -> tuple[int, str]:
        output = io.StringIO()
        argv = [
            "simulate.py",
            "--jobs",
            "1",
            f"--run-dir={run_dir or self.run_dir}",
            *arguments,
        ]
        with (
            patch.object(simulation_cli, "ROOT", self.root),
            patch.object(
                simulation_cli,
                "scenario_list",
                return_value=[dict(s) for s in scenarios or self.SCENARIOS],
            ),
            patch.object(simulation_cli, "run_scenario", side_effect=self.scenario),
            patch.object(sys, "argv", argv),
            patch.object(configuration, "_current", configuration.configuration()),
            # In-process, the child must not lead the test runner's group.
            patch.object(simulation_cli.continuation, "own_group"),
            contextlib.redirect_stdout(output),
        ):
            code = simulate.main(self.driver)
        return code, output.getvalue()

    def cut_after_two(self) -> dict[str, bytes]:
        self.cut_at = 3
        with self.assertRaises(Cut):
            self.main()
        self.cut_at, self.dead = None, False
        return self.files()

    def files(self) -> dict[str, bytes]:
        return {
            str(path.relative_to(self.run_dir)): path.read_bytes()
            for path in sorted(self.run_dir.rglob("*"))
            if path.is_file() and path.name != "run.lock"
        }

    def test_a_continued_run_reports_what_an_uncut_run_reports(self) -> None:
        uncut = self.root / ".local/simulation/uncut"
        self.assertEqual(self.main(run_dir=uncut)[0], 1)
        first = json.loads((uncut / "report.json").read_text())
        self.assertFalse((uncut / "results").exists())
        self.ran.clear()
        self.cut_after_two()
        self.assertEqual(
            sorted(p.name for p in (self.run_dir / "results").iterdir()),
            ["a.json", "b.json"],
        )
        self.assertEqual(self.main()[0], 1)
        second = json.loads((self.run_dir / "report.json").read_text())
        self.assertEqual(self.ran, ["a", "b", "c", "c", "d", "e"])
        self.assertEqual((first["calls"], second["calls"]), (1, 2))
        for report in (first, second):
            for key in ("started_at", "seconds", "calls"):
                del report[key]
        self.assertEqual(first, second)
        self.assertFalse((self.run_dir / "results").exists())
        self.assertFalse((self.run_dir / "candidate-runtime").exists())

    def test_a_held_run_directory_refuses_and_changes_nothing(self) -> None:
        kept = self.cut_after_two()
        with (self.run_dir / "run.lock").open("a+b") as handle:
            fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
            code, output = self.main()
        self.assertEqual(code, 2)
        self.assertIn("Continue refused: another process holds", output)
        self.assertEqual(self.files(), kept)
        self.assertEqual(self.ran, ["a", "b", "c"])

    def test_another_build_option_or_list_refuses_and_keeps_the_results(self) -> None:
        self.cut_after_two()
        results = {p.name: p.read_bytes() for p in (self.run_dir / "results").iterdir()}
        asset = self.root / "build-rust/lang/english.lng"

        def replace(path: Path, text: str) -> Callable[[], object]:
            before = path.read_text()
            path.write_text(text)
            return lambda: path.write_text(before)

        cases: list[tuple[str, Any, tuple[str, ...], Any]] = [
            (
                "candidate build",
                lambda: replace(self.binaries["candidate"], "rebuilt"),
                (),
                None,
            ),
            ("candidate build", lambda: replace(asset, "new text"), (), None),
            ("options", lambda: lambda: None, ("--timeout", "5"), None),
            ("scenarios", lambda: lambda: None, (), self.SCENARIOS[:4]),
        ]
        for field_name, change, arguments, scenarios in cases:
            with self.subTest(field_name, arguments=arguments):
                # A killed call's copy stays until a call passes the checks.
                leftover = self.run_dir / "reference-runtime/leftover"
                leftover.parent.mkdir(exist_ok=True)
                leftover.write_text("from the killed call")
                undo = change()
                try:
                    code, output = self.main(*arguments, scenarios=scenarios)
                finally:
                    undo()
                self.assertEqual(code, 2)
                self.assertIn(f"Continue refused: {field_name}", output)
                self.assertTrue(leftover.exists())
                self.assertFalse(list(self.run_dir.glob(".staging-*")))
                self.assertEqual(
                    {
                        p.name: p.read_bytes()
                        for p in (self.run_dir / "results").iterdir()
                    },
                    results,
                )
                self.assertEqual(self.ran, ["a", "b", "c"])
        from simulation import continuation

        def relink() -> None:
            continuation.native_inputs(self.root / "reference")
            self.binaries["reference"].write_text("rebuilt by another worktree")
            continuation.native_inputs(self.root / "reference")

        lines: list[str] = []

        def stop(line: str) -> None:
            lines.append(line)
            raise Stopped

        self.during = relink
        with patch.object(continuation, "stop", stop), self.assertRaises(Stopped):
            self.main()
        self.assertTrue(lines[0].startswith("Continue refused: link input"), lines)
        self.assertEqual(
            {p.name: p.read_bytes() for p in (self.run_dir / "results").iterdir()},
            results,
        )

    def test_candidate_alone_runs_reports_and_continues_as_its_own_mode(self) -> None:
        """#1533: such a scenario was not compared, so no line calls it equal."""
        pairs: list[object] = []

        def alone(
            pair: object, scenario: simulate.Scenario, *args: object
        ) -> dict[str, Any]:
            result = self.scenario(scenario, *args)
            pairs.append(pair)
            failures = [] if result["passed"] else ["plain: candidate exited with 1"]
            record = {
                "failures": failures,
                "warnings": [],
                "unprepared": [],
                "reports": [],
            }
            return result | {"candidate_alone": record}

        with (
            patch.object(self.driver, "SANITIZE", True),
            patch.object(simulation_cli.candidate_alone, "run", alone),
        ):
            self.cut_at = 3
            with self.assertRaises(Cut):
                self.main("--candidate-alone")
            self.cut_at, self.dead = None, False
            code, output = self.main()
            self.assertEqual((code, len(pairs)), (2, 2))
            self.assertIn("Continue refused: options", output)
            code, output = self.main("--candidate-alone")
        self.assertEqual((code, len(pairs)), (1, 5))
        self.assertIs(cast(partial[object], pairs[0]).func, reference_stops.run)
        self.assertIn("0/5 scenarios equal, 4 clean with the candidate alone", output)
        self.assertEqual(output.count("not compared with the original"), 2)
        report = json.loads((self.run_dir / "report.json").read_text())
        self.assertEqual(report["mode"], "candidate-alone")

    def test_memcheck_runs_reports_and_continues_as_its_own_mode(self) -> None:
        """#1533: the ordinary candidate alone, each game under Valgrind."""
        calls: list[tuple[object, bool]] = []

        def alone(
            pair: object, scenario: simulate.Scenario, *args: object
        ) -> dict[str, Any]:
            result = self.scenario(scenario, *args)
            calls.append((pair, configuration.configuration().memcheck))
            record = {"failures": [], "warnings": [], "unprepared": [], "reports": []}
            return result | {"candidate_alone": record}

        with (
            patch.object(simulation_cli.memcheck, "installed", return_value=True),
            patch.object(simulation_cli.candidate_alone, "run", alone),
        ):
            self.cut_at = 3
            with self.assertRaises(Cut):
                self.main("--memcheck")
            self.cut_at, self.dead = None, False
            code, output = self.main()
            self.assertEqual((code, len(calls)), (2, 2))
            self.assertIn("Continue refused: options", output)
            self.main("--memcheck")
        self.assertEqual(calls, [(None, True)] * 5)
        report = json.loads((self.run_dir / "report.json").read_text())
        self.assertEqual(report["mode"], "memcheck")

    def link_refusal(self, during: Callable[[], None]) -> list[str]:
        from simulation import continuation

        lines: list[str] = []

        def stop(line: str) -> None:
            lines.append(line)
            raise Stopped

        self.during = during
        with patch.object(continuation, "stop", stop), self.assertRaises(Stopped):
            self.main()
        return lines

    def test_a_rebuild_before_the_first_link_refuses(self) -> None:
        """Review finding 5: the first link compares with the frozen copy."""
        from simulation import continuation

        def rebuilt() -> None:
            self.binaries["reference"].write_text("rebuilt after the copy")
            continuation.native_inputs(self.root / "reference")

        lines = self.link_refusal(rebuilt)
        self.assertTrue(lines[0].startswith("Continue refused: link input"), lines)
        self.assertIn("reference/openttd", lines[0])

    def test_a_changed_support_archive_refuses_with_the_game_unchanged(self) -> None:
        """Review finding 5: an adapter's native-test archive is an input."""
        from simulation import continuation

        archive = self.root / "build-rust/support/libopenttd_gui.a"
        archive.parent.mkdir()
        archive.write_bytes(b"support")

        def changed() -> None:
            # Between the capture with the runtime copies and the first link.
            archive.write_bytes(b"support rebuilt")
            continuation.native_inputs(self.root / "build-rust")

        with patch.object(migration, "rust_test_archive", return_value=archive):
            lines = self.link_refusal(changed)
            self.assertIn(str(archive), lines[0])
            # A later call captures it again and refuses before any change.
            self.during = None
            kept = self.files()
            code, output = self.main()
        self.assertEqual(code, 2)
        self.assertIn(f"Continue refused: link input {archive}", output)
        self.assertEqual(self.files(), kept)

    def test_a_changed_object_database_or_header_refuses_with_the_game_unchanged(
        self,
    ) -> None:
        """#1221: what an adapter links or compiles against from the live tree is
        an input, not only the game and the Rust archives."""
        from simulation import console_adapter, continuation

        tree = self.root / "build-rust"
        (tree / "build.ninja").write_text("rules")
        objects = tree / "CMakeFiles/openttd_lib.dir/src"
        objects.mkdir(parents=True)
        (objects / "station_cmd.cpp.o").write_bytes(b"object")
        (tree / "compile_commands.json").write_text("[]")
        (tree / "generated-abi").mkdir()
        (tree / "generated-abi/abi-record-probe.h").write_text("struct P {};")
        line = [
            "c++",
            "-o",
            "openttd-rust",
            "CMakeFiles/openttd_lib.dir/src/station_cmd.cpp.o",
            "/usr/lib/x86_64-linux-gnu/libz.a",
            "-lpng",
        ]
        changed = (
            objects / "station_cmd.cpp.o",
            tree / "compile_commands.json",
            tree / "generated-abi/abi-record-probe.h",
        )
        for path in changed:
            with self.subTest(path=path.name):
                shutil.rmtree(self.run_dir, ignore_errors=True)
                continuation.DIGESTS.clear()

                def change(path: Path = path) -> None:
                    path.write_bytes(path.read_bytes() + b" rebuilt")
                    continuation.native_inputs(tree)

                with patch.object(console_adapter, "link_line", return_value=line):
                    inputs = continuation.link_inputs(tree)
                    self.assertNotIn(Path("/usr/lib/x86_64-linux-gnu/libz.a"), inputs)
                    lines = self.link_refusal(change)
                self.assertTrue(
                    lines[0].startswith("Continue refused: link input"), lines
                )
                self.assertIn(str(path.resolve()), lines[0])

    def test_a_sanitized_run_records_the_ordinary_tree_for_its_probes(self) -> None:
        """#1241: a probe links the ordinary candidate tree in a sanitized
        run; a second call finds that tree's inputs in the record."""
        from simulation import continuation

        sanitized = self.root / "build-rust-sanitized"
        (sanitized / "lang").mkdir(parents=True)
        (sanitized / "lang/english.lng").write_text("candidate text")
        (sanitized / "openttd-rust").write_text("sanitized game")
        vars(self.driver).update(SANITIZE=True, CANDIDATE_BUILD=sanitized)
        ordinary = self.root / "build-rust"
        self.cut_after_two()
        record = json.loads((self.run_dir / "run.json").read_text())
        self.assertIn(str((ordinary / "openttd-rust").resolve()), record["links"])
        self.during = lambda: continuation.native_inputs(ordinary)
        self.assertEqual(self.main()[0], 1)
        self.assertEqual(
            json.loads((self.run_dir / "report.json").read_text())["calls"], 2
        )
        self.assertEqual(self.ran, ["a", "b", "c", "c", "d", "e"])

    def test_an_unfinished_version_1_record_is_refused_by_its_version(self) -> None:
        kept = self.cut_after_two()
        record = json.loads((self.run_dir / "run.json").read_text())
        (self.run_dir / "run.json").write_text(json.dumps(dict(record, version=1)))
        code, output = self.main()
        self.assertEqual(code, 2)
        self.assertIn(
            "Continue refused: record version: recorded 1, this code reads 2", output
        )
        kept["run.json"] = (self.run_dir / "run.json").read_bytes()
        self.assertEqual(self.files(), kept)

    def test_windows_imports_the_scenarios_without_unix_modules(self) -> None:
        """`simulate.py platform` imports every scenario module on Windows, which has
        none of these modules (#1481)."""
        missing = "fcntl grp pty pwd readline resource syslog termios".split()
        code = (
            f"import sys; sys.modules.update(dict.fromkeys({missing!r})); "
            f"sys.path.insert(0, {str(Path(__file__).resolve().parent)!r}); "
            "import simulation.reference_counts; from simulation import platform_subset; "
            "platform_subset.core.scenario_list(False)"
        )
        imported = subprocess.run(
            [sys.executable, "-c", code], capture_output=True, text=True, check=False
        )
        self.assertEqual(imported.returncode, 0, imported.stderr)

    def test_a_published_run_runs_nothing_and_reports_again(self) -> None:
        self.assertEqual(self.main()[0], 1)
        self.ran.clear()
        code, output = self.main()
        self.assertEqual(code, 1)
        self.assertIn(f"Report: {self.run_dir / 'report.json'}", output)
        self.assertEqual(self.ran, [])

    def test_the_deadline_stops_the_call(self) -> None:
        from simulation import continuation

        lines: list[str] = []
        stopped = threading.Event()

        def stop(line: str) -> None:
            lines.append(line)
            stopped.set()

        watched: list[tuple[continuation.RunDirectory, float]] = []
        watch = continuation.RunDirectory.watch

        def wait() -> None:
            """The deadline passes while b runs and a's result is saved."""
            if len(self.ran) == 2:
                [(run, deadline)] = watched
                limit = time.monotonic() + 60
                while len(run.done()) < 1 and time.monotonic() < limit:
                    time.sleep(0.01)
                watch(run, deadline)
                self.assertTrue(stopped.wait(60))

        self.during = wait
        with (
            patch.object(continuation, "stop", stop),
            patch.object(
                continuation.RunDirectory,
                "watch",
                lambda run, deadline: watched.append((run, deadline)),
            ),
        ):
            self.main(f"--deadline={time.time():.3f}")
        self.assertEqual(lines, ["Unfinished: 4 scenarios"])

    def test_run_dir_refuses_profiles_benchmarks_and_fixtures(self) -> None:
        for arguments in (
            ("--instructions",),
            ("--pass-count", "--candidate-sha256", "x", "a"),
            ("--benchmark", "2"),
            ("--prepare-water-save", "ferry"),
            ("--prepare-aircraft-save",),
        ):
            with self.subTest(arguments=arguments):
                errors = io.StringIO()
                with contextlib.redirect_stderr(errors), self.assertRaises(SystemExit):
                    self.main(*arguments)
                self.assertIn("--run-dir takes no", errors.getvalue())
        errors = io.StringIO()
        with (
            patch.object(sys, "argv", ["simulate.py", "--deadline", "1"]),
            contextlib.redirect_stderr(errors),
            self.assertRaises(SystemExit),
        ):
            simulate.main(self.driver)
        self.assertIn("--deadline applies only with --run-dir", errors.getvalue())
        self.assertFalse(self.run_dir.exists())

    def test_pruning_keeps_a_continued_run(self) -> None:
        root = self.root / "runs"
        continued = root / "20250101T000000Z-simulate-soak"
        continued.mkdir(parents=True)
        (continued / "report.json").write_text("{}")
        (continued / "run.json").write_text("{}")
        for day in range(1, 12):
            run = root / f"202601{day:02}T000000Z-1"
            run.mkdir()
            (run / "report.json").write_text("{}")
        simulate.prune_simulation_runs(root)
        self.assertTrue(continued.is_dir())
        self.assertEqual(len(list(root.iterdir())), 11)


class ReferenceCountTests(unittest.TestCase):
    """A reference count is served once two measurements agree (#1213)."""

    IDENTITY = {"compatible": "reference-identity", "executable": "e"}

    def setUp(self) -> None:
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        self.common = self.root / "common"
        for patcher in (
            patch.object(migration, "COMMON_LOCAL", self.common),
            patch.object(ir, "identity", return_value=self.IDENTITY),
            patch.object(ir, "select_valgrind", return_value=Path("valgrind")),
            patch.object(ir, "profiled", return_value=["profiled"]),
        ):
            patcher.start()
            self.addCleanup(patcher.stop)
        key = ir.digest(self.IDENTITY)
        self.cache = self.common / "instruction-cache" / f"{key}.json"
        self.entry = self.common / "instruction-counts" / f"{key}.json"

    def prepare(self) -> tuple[bool, dict[str, simulate.Run]]:
        runs = {}
        for role in ("reference", "candidate"):
            folder = self.root / role
            folder.mkdir(exist_ok=True)
            command, info = ir.prepare(
                cast(simulate.Scenario, {"name": "speed"}),
                [role],
                Path(role),
                folder,
                folder,
                {},
                role == "reference",
            )
            runs[role] = cast(simulate.Run, {"dir": folder, "instructions": info})
            if role == "reference":
                profiled = command == ["profiled"]
        return profiled, runs

    def finish(self, runs: dict[str, simulate.Run], measured: int) -> dict[str, Any]:
        def count(path: Path) -> int:
            return measured if path.parent.name == "reference" else 2000

        clean = dict(scenario="speed", differences=[], problems=[])
        with patch.object(ir, "count", side_effect=count):
            return ir.finish(
                cast(dict[simulate.Role, simulate.Run], runs),
                cast(simulate.Result, clean),
            )

    def profile(self, measured: int) -> tuple[bool, dict[str, Any]]:
        profiled, runs = self.prepare()
        record = self.finish(runs, measured)
        self.assert_base_readable()
        return profiled, record["reference"]

    def assert_base_readable(self) -> None:
        """The shared integer an older checkout reads stays absent or one count."""
        if self.cache.exists():
            value = json.loads(self.cache.read_text())
            self.assertIs(type(value), int)
            self.assertGreater(value, 0)

    def test_an_entry_is_served_once_two_counts_agree(self) -> None:
        profiled, reference = self.profile(1000)
        self.assertTrue(profiled)
        self.assertEqual(
            (reference["Ir"], reference["reference_measurements"]), (1000, 1)
        )
        self.assertEqual(json.loads(self.cache.read_text()), 1000)
        line = simulation_cli.speed_summary(
            {
                "plain_speed": {"median_candidate_reference_ratio": None},
                "instruction_speed": {"reference": reference},
            },
            False,
        )
        self.assertIn("reference Ir unconfirmed", line)
        profiled, reference = self.profile(1001)
        self.assertTrue(profiled)
        self.assertEqual(reference["agreed"], [1000, 1001])
        self.assertEqual(reference["Ir"], 1000)
        profiled, reference = self.profile(5)
        self.assertFalse(profiled)
        self.assertEqual(
            (reference["Ir"], reference["reference_measurements"]), (1000, 2)
        )
        self.assertEqual(json.loads(self.entry.read_text()), [1000, 1001])

    def test_a_base_integer_is_the_first_count(self) -> None:
        self.cache.parent.mkdir(parents=True)
        self.cache.write_text("500")
        profiled, reference = self.profile(501)
        self.assertTrue(profiled)
        self.assertEqual(json.loads(self.entry.read_text()), [500, 501])
        self.assertEqual(reference["Ir"], 500)

    def test_counts_that_disagree_raise_until_a_third_agrees(self) -> None:
        self.profile(1000)
        profiled, runs = self.prepare()
        self.assertTrue(profiled)
        with self.assertRaisesRegex(ValueError, r"\[1000, 1100\]"):
            self.finish(runs, 1100)
        self.assertEqual(json.loads(self.entry.read_text()), [1000, 1100])
        self.assertEqual(json.loads(self.cache.read_text()), 1000)
        _, reference = self.profile(1099)
        self.assertEqual(reference["agreed"], [1100, 1099])
        self.assertEqual(json.loads(self.cache.read_text()), 1100)
        profiled, reference = self.profile(1)
        self.assertFalse(profiled)
        self.assertEqual(reference["Ir"], 1100)

    def test_a_profile_records_what_changed_its_identity(self) -> None:
        from simulation import reference_counts as counts

        library = {"/lib/libc.so.6": "c1"}

        def identity(*args: object) -> dict[str, Any]:
            details = cast(dict[str, Any], args[7])
            details.update(
                executable=(str(args[1]), "exe"),
                inputs={},
                library_digests=dict(library),
                configuration="-O2",
                machine="x86_64",
                tool=("valgrind",),
                scenario={},
            )
            return {"compatible": library["/lib/libc.so.6"], "executable": "e"}

        with patch.object(ir, "identity", side_effect=identity):
            _, runs = self.prepare()
            first = self.finish(runs, 1000)
            library["/lib/libc.so.6"] = "c2"
            _, runs = self.prepare()
            with patch.object(
                counts, "package", side_effect=lambda path: f"{path} (libc6 2)"
            ):
                second = self.finish(runs, 1000)
        self.assertEqual(
            first["identity_change"],
            {"reference": counts.NOT_RECORDED, "candidate": counts.NOT_RECORDED},
        )
        self.assertEqual(
            second["identity_change"]["reference"],
            ["library /lib/libc.so.6 (libc6 2)"],
        )

    def test_an_executable_only_change_is_named_for_its_role(self) -> None:
        """Review finding 11: the reference's compatible digest holds no
        executable, so each role's own identity is compared."""

        executables = {"reference": "exe1", "candidate": "cand"}

        def identity(*args: object) -> dict[str, Any]:
            role = "reference" if args[6] else "candidate"
            cast(dict[str, Any], args[7]).update(
                executable=(str(args[1]), executables[role]),
                inputs={},
                library_digests={},
                configuration="-O2",
                machine="x86_64",
                tool=("valgrind",),
                scenario={},
            )
            return {**self.IDENTITY, "executable": executables[role]}

        with patch.object(ir, "identity", side_effect=identity):
            _, runs = self.prepare()
            self.finish(runs, 1000)
            executables["reference"] = "exe2"
            _, runs = self.prepare()
            changed = self.finish(runs, 1000)["identity_change"]
        self.assertEqual(changed["reference"], ["executable reference"])

    def test_a_served_count_repairs_the_shared_integer(self) -> None:
        """Review finding 12: a cut between the entry and the integer."""
        self.entry.parent.mkdir(parents=True)
        self.entry.write_text("[1000, 1100, 1099]")
        self.cache.parent.mkdir(parents=True)
        self.cache.write_text("1000")
        profiled, reference = self.profile(1)
        self.assertFalse(profiled)
        self.assertEqual(reference["Ir"], 1100)
        self.assertEqual(json.loads(self.cache.read_text()), 1100)

    def test_two_profiles_that_overlap_each_add_their_count(self) -> None:
        _, first = self.prepare()
        _, second = self.prepare()
        self.finish(first, 1000)
        self.finish(second, 1001)
        self.assertEqual(json.loads(self.entry.read_text()), [1000, 1001])


class IdentityHistoryTests(unittest.TestCase):
    """A changed identity names what changed it, for either role (#1213)."""

    def test_the_identity_and_key_of_a_fixed_input_are_base_s(self) -> None:
        # Taken from base's instructions.identity on this input, whose paths are
        # relative or fixed so no scratch folder name enters a digest: no
        # anchor moves.
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.addCleanup(os.chdir, os.getcwd())
        os.chdir(scratch.name)
        build, run, tools = Path("build"), Path("run"), Path("tools")
        for folder in (build, run, tools, build / "lang"):
            folder.mkdir(parents=True)
        binary = build / "openttd"
        binary.write_bytes(b"game")
        (build / "lang/english.lng").write_bytes(b"text")
        (run / "openttd.cfg").write_bytes(b"cfg")
        valgrind = tools / "valgrind"
        valgrind.write_bytes(b"dispatcher")
        for name in ("callgrind-test", "vgpreload_core-test.so"):
            (tools / name).write_bytes(b"tool")
        (build / "instruction-build.json").write_text(
            json.dumps(
                dict(
                    settings="CMAKE_CXX_FLAGS:STRING=-O2\n",
                    executable=ir.digest(b"game"),
                )
            )
        )

        def output(command: list[str], **kwargs: object) -> str:
            return "/dev/null (0x1)" if command[0] == "ldd" else "tool-v1"

        details = cast(ir.IdentityDetails, {})
        with (
            patch.object(ir.subprocess, "check_output", side_effect=output),
            patch.object(ir.platform, "machine", return_value="x86_64"),
        ):
            measured = ir.identity(
                cast(simulate.Scenario, dict(kind="generate", ticks=1, seed=3)),
                binary,
                build,
                run,
                {"VALGRIND_LIB": "tools"},
                valgrind,
                True,
                details,
            )
        self.assertEqual(
            measured,
            {
                "compatible": "3e3b34d3844ebe2b876fd834b4a708fcc262422d70ae8130827fa29c870c8e9d",
                "executable": "6ca5cab77e702c787b4c14b3d3bf26bad43da606be6eed04ab0b9720120ae081",
            },
        )
        self.assertEqual(
            ir.digest(measured),
            "08cd60daf8b024a131c6cc042a23c16444bdf2073313a6c176888119f8615701",
        )
        self.assertEqual(details["library_digests"], {"/dev/null": ir.digest(b"")})
        self.assertEqual(details["executable"], (str(binary), measured["executable"]))

    def details(self, **changes: object) -> dict[str, Any]:
        """One role's identity details, as `instructions.identity` fills them."""
        base: dict[str, Any] = dict(
            executable=("/run/reference-runtime/openttd", "exe"),
            inputs={"lang/english.lng": "text", "libraries": ["z1"]},
            library_digests={"/lib/libz.so.1": "z1"},
            configuration="-O2",
            machine="x86_64",
            tool=("valgrind",),
            scenario={"seed": 1},
        )
        return base | changes

    def components(self, **changes: object) -> reference_counts.Components:
        from simulation import reference_counts as counts

        return counts.components(self.details(**changes))

    def test_a_changed_library_names_its_package_through_its_real_path(self) -> None:
        from simulation import reference_counts as counts

        with tempfile.TemporaryDirectory() as directory:
            target = Path(directory) / "libz.so.1.3"
            target.write_bytes(b"z")
            link = Path(directory) / "libz.so.1"
            link.symlink_to(target)

            def query(command: list[str], **kwargs: object) -> SimpleNamespace:
                if command[1] == "-S" and command[2] == str(target):
                    return SimpleNamespace(
                        returncode=0, stdout=f"zlib1g:amd64: {target}\n"
                    )
                if command[1] == "-W" and command[-1] == "zlib1g:amd64":
                    return SimpleNamespace(returncode=0, stdout="1:1.3")
                return SimpleNamespace(returncode=1, stdout="")

            history = Path(directory) / "components/speed.json"
            first = {"reference": self.components(), "candidate": self.components()}
            with patch.object(counts.subprocess, "run", side_effect=query):
                self.assertEqual(
                    counts.record(
                        history, {"reference": "r1", "candidate": "c1"}, "a1", first
                    ),
                    {
                        "reference": counts.NOT_RECORDED,
                        "candidate": counts.NOT_RECORDED,
                    },
                )
                libraries = {str(link): "z2"}
                changed = {
                    "reference": self.components(library_digests=libraries),
                    "candidate": self.components(),
                }
                found = counts.record(
                    history, {"reference": "r2", "candidate": "c2"}, "a2", changed
                )
            self.assertCountEqual(
                found["reference"],
                ["library /lib/libz.so.1", f"library {link} (zlib1g:amd64 1:1.3)"],
            )
            self.assertEqual(found["candidate"], [])
            with patch.object(counts.subprocess, "run", side_effect=OSError):
                self.assertEqual(counts.package(str(link)), str(link))

    def test_tuple_scenario_fields_do_not_report_false_scenario_change(self) -> None:
        from simulation import reference_counts as counts

        with tempfile.TemporaryDirectory() as directory:
            history = Path(directory) / "components/rail.json"
            scenario = {"vehicle_heads": ((1, 2), (3, 4)), "crossing_tiles": (10, 20)}
            first = {
                "reference": self.components(scenario=scenario),
                "candidate": self.components(scenario=scenario),
            }
            counts.record(history, {"reference": "r1", "candidate": "c1"}, "a1", first)
            second = {
                "reference": self.components(scenario=scenario),
                "candidate": self.components(
                    executable=("/tmp/candidate-2", "exe2"), scenario=scenario
                ),
            }
            found = counts.record(
                history, {"reference": "r1", "candidate": "c2"}, "a1", second
            )
            self.assertEqual(found, {"candidate": ["executable /tmp/candidate-2"]})

    def test_speed_prepare_names_the_change_since_the_anchor(self) -> None:
        from simulation import reference_counts as counts

        with tempfile.TemporaryDirectory() as directory:
            history = Path(directory) / "speed.json"
            self.assertEqual(
                counts.anchor_lines(history, "anchor", {}),
                ["  No profile's components are recorded; mismatch cause is unknown."],
            )
            anchored = {"reference": self.components(), "candidate": self.components()}
            # speed prepare passes each role's identity details.
            counts.record(
                history, {"reference": "r", "candidate": "c"}, "anchor", anchored
            )
            settings = {
                "reference": self.details(),
                "candidate": self.details(configuration="-O3"),
            }
            lines = counts.anchor_lines(history, "anchor", settings)
            self.assertEqual(
                lines,
                ["  Changed since the anchor's profile:", "    candidate: settings"],
            )
            executable = {
                "reference": self.details(executable=("/other/openttd", "exe2")),
                "candidate": self.details(),
            }
            lines = counts.anchor_lines(history, "anchor", executable)
            self.assertEqual(lines[1:], ["    reference: executable /other/openttd"])
            lines = counts.anchor_lines(history, "older-anchor", settings)
            self.assertIn("anchor's components are not recorded", lines[0])
            self.assertIn("last profile", lines[0])
            self.assertEqual(lines[1:], ["    candidate: settings"])


class SimulationSpeedTests(unittest.TestCase):
    def test_candidate_entries_follow_the_binary(self) -> None:
        # A frozen candidate built before an entry's rename profiles its earlier name.
        with tempfile.TemporaryDirectory() as directory:
            binary = Path(directory) / "openttd"
            for data, expected in (
                (b"7session15state_game_loop 8genworld15_generate_world", None),
                (b"7session15state_game_loop 8genworld15__generate_world", None),
                (
                    b"openttd_rust_session_state_loop_abi 8genworld8generate",
                    (ir.LEGACY_STATE_LOOP, ir.LEGACY_GENERATE),
                ),
            ):
                binary.write_bytes(data)
                with self.subTest(data=data):
                    self.assertEqual(
                        ir.candidate_entries(binary), expected or ir.CANDIDATE_ENTRIES
                    )

    def test_candidate_profile_entries_name_rust_functions(self) -> None:
        # A renamed export toggles no collection, so every profile reports zero loop Ir.
        source = simulate.ROOT / "rust/openttd-kernels/src"
        for entry in (*ir.CANDIDATE_ENTRIES, ir.CANDIDATE_DRAW_ENTRY):
            *module, name = entry.split("::")
            module = module[1:] if module[:1] == ["openttd_kernels"] else module
            files = (
                [source.joinpath(*module).with_suffix(".rs")]
                if module
                else sorted(source.rglob("*.rs"))
            )
            functions: set[str] = set()
            for path in files:
                if not path.is_file():
                    continue
                text = path.read_text()
                if name not in text:
                    continue
                text = without_comments(text, str(path), strings=True)
                depth = 0
                for token in re.finditer(r"[{}]|\bfn\s+(\w+)\s*[<(]", text):
                    if token[0] == "{":
                        depth += 1
                    elif token[0] == "}":
                        depth -= 1
                    elif depth == 0:
                        functions.add(token[1])
            with self.subTest(entry=entry):
                self.assertIn(name, functions, f"no Rust module function for {entry}")

    def test_record_and_fixed_ceilings(self) -> None:
        from math import inf, nextafter

        for name, ceiling in (("play-test", 1.6), ("generate-test", 1.3)):
            with self.subTest(name=name), patch.dict(SPEED_BUDGETS, {name: 1.25}):
                report = cast(ir.SpeedBudget, speed_budget(name, 1.4375))
                self.assertEqual(report["quiet_pass_mean"], 1.25)
                self.assertEqual(report["record"], 1.25)
                self.assertAlmostEqual(report["change_percent"], 15.0)
                self.assertEqual(report["ceiling"], ceiling)
                self.assertTrue(
                    cast(
                        ir.SpeedBudget, speed_budget(name, ceiling, anchor_ratio=1.25)
                    )["within_ceiling"]
                )
                self.assertFalse(
                    cast(
                        ir.SpeedBudget,
                        speed_budget(name, nextafter(ceiling, inf), anchor_ratio=1.25),
                    )["within_ceiling"]
                )
                self.assertTrue(
                    cast(
                        ir.SpeedBudget,
                        speed_budget(name, 0.95 * ceiling, anchor_ratio=1.25),
                    )["near_ceiling"]
                )
                self.assertFalse(
                    cast(
                        ir.SpeedBudget,
                        speed_budget(
                            name, nextafter(0.95 * ceiling, 0), anchor_ratio=1.25
                        ),
                    )["near_ceiling"]
                )
                self.assertLess(
                    cast(ir.SpeedBudget, speed_budget(name, 0.9))["change_percent"], 0
                )
                self.assertIsNone(speed_budget(name, None))
                self.assertTrue(
                    cast(ir.SpeedBudget, speed_budget(name, 2.0))["within_ceiling"]
                )  # A single wall ratio cannot breach the record.
        self.assertIsNone(speed_budget("unrecorded", 1.0))

    def test_three_pass_record_drives_decisions(self) -> None:
        from simulation.instructions import SPEED_ANCHORS, SPEED_PASS, budget

        name = "play-padhattan-ridge-2016-manual"
        ratios = next(
            ratios for scenario, ratios, _, _ in SPEED_PASS if scenario == name
        )
        # The record restarts on a new host; decisions use the passes it has.
        self.assertIn(len(ratios), (1, 2, 3))
        self.assertAlmostEqual(sum(ratios) / len(ratios), SPEED_BUDGETS[name])
        anchor = SPEED_ANCHORS[name]["anchor"]
        record = cast(
            ir.SpeedAnchor, {"anchor": anchor, "integrated": {"Ir": anchor["Ir"]}}
        )
        # A mean distinct from the latest pass shows which one each figure uses.
        mean = anchor["ratio"] - 0.05
        with patch.dict(SPEED_BUDGETS, {name: mean}):
            report = budget(
                name,
                {"Ir": anchor["Ir"] * 1.001, "identity": anchor["identity"]},
                record,
            )
        self.assertAlmostEqual(report["projected_ratio"], anchor["ratio"] * 1.002)
        self.assertAlmostEqual(report["record"], mean * 1.002)
        self.assertEqual(report["near_ceiling"], report["record"] >= 1.52)
        self.assertTrue(report["within_ceiling"])
        self.assertEqual(report["band"], 1.52)

    def exercise(
        self, *, instructions: bool = False, **failure: bool | int
    ) -> tuple[simulate.Result, int, Any]:
        with tempfile.TemporaryDirectory() as directory:
            out = Path(directory)
            scenario = cast(simulate.Scenario, {"name": "speed", "ticks": 74})
            runs: list[dict[str, Any]] = [
                {
                    "exit": failure.get("exit_code", 0),
                    "dir": out,
                    "instructions": dict(
                        identity={"compatible": role},
                        cached=None if failure else 42,
                        cache=out / "cache",
                    ),
                    "seconds": seconds,
                    "command": [role],
                    "snapshots": [out / role / "exit.sav"],
                    "log": [role] if failure.get("log") else [],
                    "trace": [],
                    "stdout": b"",
                }
                for role, seconds in (("reference", 1.0), ("candidate", 2.0))
            ]
            if instructions:
                identity = {"compatible": "reference"}
                cache = out / "instruction-cache" / f"{ir.digest(identity)}.json"
                cache.parent.mkdir()
                cache.write_text("42")
                # Two agreeing counts serve the reference (#1213).
                counts = out / "instruction-counts" / cache.name
                counts.parent.mkdir()
                counts.write_text("[42, 42]")
                with (
                    patch.object(migration, "COMMON_LOCAL", out),
                    patch.object(ir, "identity", return_value=identity),
                ):
                    command, runs[0]["instructions"] = ir.prepare(
                        scenario,
                        ["reference"],
                        Path("reference"),
                        out,
                        out,
                        {"VALGRIND_LIB": "/unused"},
                        True,
                    )
                self.assertEqual(command, ["reference"])  # Actual reference cache hit.
            with (
                patch.object(registry, "scenario_modules", return_value=()),
                patch.object(scenario_runner, "run_game", side_effect=runs * 3) as game,
                patch.object(
                    scenario_runner,
                    "save_moment",
                    side_effect=[(1, 0, 74), (1, 0, 75)] * 3
                    if failure.get("moment")
                    else None,
                    return_value=(1, 0, 74),
                ),
                patch.object(
                    scenario_runner,
                    "compare_saves",
                    return_value=[{"field": "world"}]
                    if failure.get("difference")
                    else [],
                ),
            ):
                result = simulate.run_scenario(
                    scenario,
                    cast(
                        dict[str, Path],
                        {role: role for role in ("reference", "candidate")},
                    ),
                    {role: out for role in ("reference", "candidate")},
                    out,
                    1,
                    10,
                    {},
                    benchmark_repetitions=3,
                    instructions=instructions,
                )
            if instructions and failure:
                self.assertNotIn("instruction_speed", result)
                self.assertRegex(result["problems"][-1], "semantically unequal")
                self.assertEqual(cache.read_text(), "42")
            return result, game.call_count, game.call_args_list

    def test_speed_ratio_needs_matching_semantic_pairs(self) -> None:
        result, _, _ = self.exercise(instructions=True)
        self.assertEqual(result["plain_speed"]["samples"], [])
        self.assertEqual(result["instruction_speed"]["reference"]["Ir"], 42)
        result, calls, locks = self.exercise()
        self.assertTrue(result["passed"])
        self.assertEqual(calls, 6)
        self.assertTrue(all(call.kwargs == {"isolate": True} for call in locks))
        self.assertEqual(len(result["plain_speed"]["samples"]), 3)
        self.assertEqual(result["plain_speed"]["median_candidate_reference_ratio"], 2.0)
        for failure in cast(
            tuple[dict[str, Any], ...], ({"difference": True}, {"exit_code": 1})
        ):
            with self.subTest(**failure):
                result, calls, _ = self.exercise(**failure)
                self.assertFalse(result["passed"])
                self.assertEqual(calls, 2)  # Preserve the first failing repetition.
                self.assertIsNone(
                    result["plain_speed"]["median_candidate_reference_ratio"]
                )
        for failure in cast(
            tuple[dict[str, Any], ...],
            (
                {"difference": True},
                {"exit_code": 1},
                {"log": True},
                {"moment": True},
            ),
        ):
            with self.subTest(instructions=True, **failure):
                result, calls, _ = self.exercise(instructions=True, **failure)
                self.assertFalse(result["passed"])
                self.assertEqual(calls, 2)


class InstructionSpeedTests(unittest.TestCase):
    def test_fixed_anchor_cumulative_projection_and_replacement(self) -> None:
        anchor: dict[str, Any] = dict(
            head="quiet", ratio=1.2314, Ir=100, identity={"compatible": "same"}
        )
        record: dict[str, Any] = dict(
            anchor=anchor, integrated=dict(head="base", Ir=100)
        )
        measurement: dict[str, Any] = dict(Ir=100, identity={"compatible": "same"})
        for step in range(1, 4):
            measurement["Ir"] = 100 * 1.04**step
            report = ir.budget("play-test", measurement, cast(ir.SpeedAnchor, record))
            record["integrated"] = dict(head=str(step), Ir=measurement["Ir"])
        self.assertAlmostEqual(report["projected_ratio"], 1.5389150592)
        self.assertTrue(report["within_ceiling"])
        self.assertEqual(anchor["Ir"], 100)
        self.assertEqual(ir.projection(cast(ir.Anchor, anchor), 90), 1.2314)
        record["anchor"] = dict(anchor, ratio=1.1, Ir=measurement["Ir"])
        report = ir.budget("play-test", measurement, cast(ir.SpeedAnchor, record))
        self.assertEqual(report["projected_ratio"], 1.1)
        incompatible = dict(measurement, identity={"compatible": "other"})
        with self.assertRaises(ValueError):
            ir.budget("play-test", incompatible, cast(ir.SpeedAnchor, record))

    def test_real_nested_scope_extraction_identity_and_semantic_rejection(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source, binary, run = root / "probe.cpp", root / "openttd", root / "run"
            run.mkdir()
            (root / "CMakeCache.txt").write_text("settings")
            source.write_text(
                "volatile int n; void StateGameLoop_LinkGraphPauseControl(){for(int i=0;i<10000;i++)n=n+1;}\n"
                "void StateGameLoop(){StateGameLoop_LinkGraphPauseControl();}\n"
                "void _GenerateWorld(){for(int i=0;i<20000;i++)n=n+1;}\n"
                'extern "C" void fixture_state_loop(){StateGameLoop();}\n'
                'extern "C" void fixture_generate_world(){_GenerateWorld();}\n'
            )
            obj = root / "probe.o"
            subprocess.run(
                ["g++", "-g", "-O0", "-c", str(source), "-o", str(obj)], check=True
            )
            rust = root / "probe.rs"
            rust.write_text(
                'unsafe extern "C" {fn fixture_state_loop(); fn fixture_generate_world();}\n'
                "pub mod session {#[inline(never)] pub fn state_game_loop(){unsafe{super::fixture_state_loop();}}}\n"
                "pub mod genworld {#[inline(never)] pub fn _generate_world(){unsafe{super::fixture_generate_world();}}}\n"
                "fn main(){genworld::_generate_world(); session::state_game_loop();}\n"
            )
            subprocess.run(
                [
                    "rustc",
                    "--edition=2024",
                    "--crate-name=openttd_kernels",
                    "-g",
                    "-Copt-level=0",
                    "-Clink-arg=" + str(obj),
                    str(rust),
                    "-o",
                    str(binary),
                ],
                env=migration.environment(),
                check=True,
            )
            scenario = cast(
                simulate.Scenario, dict(kind="save", ticks=1, save=str(source))
            )
            env = dict(
                migration.environment(), VALGRIND_OPTS="--toggle-collect=StateGameLoop*"
            )
            ir.record_build(root, root, "reference", env)
            context = binary, root, run, env
            candidate = root / "build-rust"
            candidate.mkdir()
            shutil.copy2(binary, candidate / "openttd-rust")
            shutil.copy2(root / "instruction-build.json", candidate)

            # Adapter copies exercise export stripping without another compiler fixture.
            def adapter(build: Path, folder: Path, env: dict[str, str]) -> Path:
                folder.mkdir()
                return Path(shutil.copy2(binary, folder / "adapter"))

            with contextlib.ExitStack() as stack:
                stack.enter_context(patch.object(simulate, "ROOT", root))
                stack.enter_context(patch.object(migration, "REFERENCE_BUILD", root))
                for module in simulate.scenario_modules():
                    if hasattr(module, "adapter"):
                        stack.enter_context(patch.object(module, "adapter", adapter))
                runtime.export(root / "bundle", migration)
            counts: list[int] = []
            scenario["name"] = next(iter(SPEED_BUDGETS))

            def collect(
                case: simulate.Scenario,
                binaries: dict[str, Path],
                builds: dict[str, Path],
                out: Path,
                *args: object,
            ) -> None:
                self.assertTrue(args[-1])
                frozen = binaries["candidate"]
                context = frozen, builds["candidate"], run, env
                for reference in (True, False):
                    for kind in ("save", "generate"):
                        case = cast(simulate.Scenario, dict(scenario, kind=kind))
                        command, info = ir.prepare(
                            case, [str(frozen)], *context, reference
                        )
                        subprocess.run(command, env=env, check=True)
                        counts.append(ir.count(run / "callgrind.out"))
                        (run / "callgrind.out").unlink()
                        (run / "callgrind.log").unlink()
                _rewrite_unlinked(frozen, frozen.read_bytes() + b"changed")
                with self.assertRaisesRegex(ValueError, "stale instruction build"):
                    ir.prepare(case, [str(frozen)], *context, False)
                (builds["candidate"] / "instruction-build.json").unlink()
                with self.assertRaises(FileNotFoundError):
                    ir.prepare(case, [str(frozen)], *context, False)
                shutil.rmtree(out)
                raise RuntimeError("collected frozen profiles")

            # The scenario borrows an anchored name, which this fixture never matches.
            cli = [
                "sim",
                "--instructions",
                "--stale-anchor",
                f"--frozen-runtimes={root / 'bundle'}",
            ]
            with (
                patch.object(simulation_cli, "scenario_list", return_value=[scenario]),
                patch.object(simulation_cli, "run_scenario", side_effect=collect),
                patch.object(sys, "argv", cli),
                self.assertRaisesRegex(RuntimeError, "collected frozen profiles"),
            ):
                simulate.main()
            # Wildcard nested toggle loses this work.
            for play, generation in (counts[:2], counts[2:]):
                self.assertGreater(play, 50000)
                self.assertGreater(generation, play * 2)
            command, _ = ir.prepare(scenario, [str(binary)], *context, False)
            baseline = ir.identity(scenario, *context, Path(command[0]))
            candidate_identity = ir.identity(
                scenario, *context, Path(command[0]), reference=False
            )
            self.assertEqual(baseline["compatible"], candidate_identity["compatible"])
            self.assertNotEqual(ir.flags(scenario), ir.flags(scenario, reference=False))
            self.assertEqual(
                candidate_identity["entries"], ir.flags(scenario, reference=False)
            )
            (root / ".cargo").mkdir()
            for field, value in (("ticks", 2), ("console", ["unpause"])):
                changed = ir.identity(
                    cast(simulate.Scenario, dict(scenario, **{field: value})),
                    *context,
                    Path(command[0]),
                )
                self.assertNotEqual(baseline, changed)
            # Worktree paths in CMake bookkeeping must not change the identity.
            (root / "regression").mkdir()
            bookkeeping = root / "regression/CTestTestfile.cmake"
            bookkeeping.write_text("/worktree-a")
            previous = ir.identity(scenario, *context, Path(command[0]))
            bookkeeping.write_text("/worktree-b")
            self.assertEqual(
                previous, ir.identity(scenario, *context, Path(command[0]))
            )
            for name in (
                "probe.cpp",
                "CMakeCache.txt",
                ".cargo/config.toml",
                "run/script",
                "regression/main.nut",
            ):
                previous = ir.identity(scenario, *context, Path(command[0]))
                with (root / name).open("ab") as asset:
                    asset.write(b"changed")
                ir.record_build(root, root, "reference", env)
                current = ir.identity(scenario, *context, Path(command[0]))
                self.assertNotEqual(previous, current)
            with binary.open("ab") as asset:
                asset.write(b"changed")
            with self.assertRaisesRegex(ValueError, "stale instruction build"):
                ir.identity(scenario, *context, Path(command[0]))
            ir.record_build(root, root, "reference", env)
            refreshed = ir.identity(scenario, *context, Path(command[0]))
            self.assertEqual(current["compatible"], refreshed["compatible"])
            self.assertNotEqual(current["executable"], refreshed["executable"])
            tools = root / "valgrind-tools"
            tools.mkdir()
            for path in Path(env["VALGRIND_LIB"]).glob("memcheck-*"):
                (tools / path.name).symlink_to(path)
            context = binary, root, run, dict(env, VALGRIND_LIB=str(tools))
            for name in ("callgrind-test", "vgpreload_core-test.so"):
                (tools / name).write_bytes(b"original")
            for name in ("callgrind-test", "vgpreload_core-test.so"):
                previous = ir.identity(scenario, *context, Path(command[0]))
                (tools / name).write_bytes(b"changed")
                self.assertNotEqual(
                    previous, ir.identity(scenario, *context, Path(command[0]))
                )
            (tools / "vgpreload_core-test.so").unlink()
            with self.assertRaisesRegex(ValueError, "incomplete selected Valgrind"):
                ir.identity(scenario, *context, Path(command[0]))
            profile = run / "callgrind.out"
            good = "desc: Trigger: Program termination\nevents: Dr Ir\nsummary: 999 999\ntotals: 2 42\n"
            profile.write_text(good)
            self.assertEqual(ir.count(profile), 42)
            for bad in (
                "",
                good.replace("2 42", "2 0"),
                good.replace("2 42", "oops"),
                good.replace("Ir", "Dw"),
                good.replace("Program termination", "Client Request"),
            ):
                profile.write_text(bad)
                with self.assertRaises(ValueError):
                    ir.count(profile)
            profile.unlink()
            with self.assertRaises(FileNotFoundError):
                ir.count(profile)
            for key in ("differences", "problems"):
                failure = dict(differences=[], problems=[])
                failure[key] = ["failure"]
                with self.assertRaises(ValueError):
                    # Reject before extraction/cache writes.
                    ir.finish({}, cast(simulate.Result, failure))

    def test_reference_cache_write_stays_within_the_cache_disk(self) -> None:
        rename = Path.replace

        def same_disk(source: Path, target: Path) -> Path:
            if Path(source).parent != Path(target).parent:
                raise OSError(18, "Invalid cross-device link")
            return rename(source, target)

        with tempfile.TemporaryDirectory() as directory:
            run, cache = Path(directory) / "simulation", Path(directory) / "cache"
            run.mkdir()
            runs = {
                role: {
                    "dir": run,
                    "instructions": dict(
                        identity={"compatible": role},
                        cached=None if role == "reference" else 50,
                        cache=cache / "k",
                        counts=Path(directory) / "counts/k",
                    ),
                }
                for role in ("reference", "candidate")
            }
            clean = dict(differences=[], problems=[])
            with (
                patch.object(Path, "replace", autospec=True, side_effect=same_disk),
                patch.object(ir, "count", return_value=40),
            ):
                self.assertEqual(
                    ir.finish(
                        cast(dict[simulate.Role, simulate.Run], runs),
                        cast(simulate.Result, clean),
                    )["Ir_ratio"],
                    1.25,
                )
            self.assertEqual(json.loads((cache / "k").read_text()), 40)
            self.assertEqual([path.name for path in cache.iterdir()], ["k"])

    def test_main_checkout_and_worktree_record_one_settings_identity(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            main, worktree = Path(directory) / "clone", Path(directory) / "wt"
            shared = main / ".local"
            recorded = []
            for source in (main, worktree):
                build = source / "build-rust"
                build.mkdir(parents=True)
                (build / "openttd").write_bytes(b"game")
                (build / "CMakeCache.txt").write_text(
                    f"{shared}/deps/lib;{source}/src;{build}/x;{shared}/cargo\n"
                )
                with patch.object(migration, "COMMON_LOCAL", shared):
                    ir.record_build(build, source, "reference", {"CARGO_HOME": "-"})
                recorded.append((build / "instruction-build.json").read_text())
            self.assertEqual(recorded[0], recorded[1])
            settings = json.loads(recorded[0])["settings"]
            self.assertIn(f"{shared}/deps/lib;<source>/src;<build>/x;", settings)

    def test_rust_only_cache_keeps_anchored_compatible_spelling(self) -> None:
        anchored = (
            "GITCOMMAND:FILEPATH=/usr/bin/git\n\n//Global directory\n"
            "OPTION_PACKAGE_DEPENDENCIES:BOOL=OFF\n\n" + ir.RUST_OPTION + "//Survey\n"
            "//Details about finding Freetype\nFIND_PACKAGE_MESSAGE_DETAILS_Freetype:INTERNAL=[f]\n"
            "//Details about finding ICU\nGITCOMMAND-ADVANCED:INTERNAL=1\n"
            "//Test HAVE\n"
        )
        rust_only = (
            "GITCOMMAND:FILEPATH=/usr/bin/git\n\n"
            "//Git command line client\nGIT_EXECUTABLE:FILEPATH=/usr/bin/git\n\n"
            "//Global directory\nOPTION_PACKAGE_DEPENDENCIES:BOOL=OFF\n\n//Survey\n"
            "//Details about finding Freetype\nFIND_PACKAGE_MESSAGE_DETAILS_Freetype:INTERNAL=[f]\n"
            "//Details about finding Git\nFIND_PACKAGE_MESSAGE_DETAILS_Git:INTERNAL=[/usr/bin/git][v2()]\n"
            "//Details about finding ICU\nGITCOMMAND-ADVANCED:INTERNAL=1\n"
            "//ADVANCED property for variable: GIT_EXECUTABLE\nGIT_EXECUTABLE-ADVANCED:INTERNAL=1\n"
            "//Test HAVE\n"
        )
        self.assertEqual(ir.anchored_cache(anchored), anchored)
        self.assertEqual(ir.anchored_cache(rust_only), anchored)
        with tempfile.TemporaryDirectory() as directory:
            build = Path(directory)
            for name, text in (
                ("CMakeCache.txt", rust_only),
                ("rust-build-configuration.txt", "c"),
                ("rust-toolchain.txt", "t"),
                ("openttd-rust", "game"),
            ):
                (build / name).write_text(text)
            with (
                patch.object(ir, "verify_debug"),
                patch.object(migration, "rust_archive"),
            ):
                ir.record_build(build, build, "candidate", {"CARGO_HOME": "-"})
                settings = json.loads((build / "instruction-build.json").read_text())
            self.assertTrue(settings["settings"].startswith(anchored + "ct"))

    def test_only_a_separate_test_archive_keeps_the_anchored_cache(self) -> None:
        """#1348: CMake wraps an option's help over several comment lines."""
        before = "//Survey\nOPTION_PACKAGE_DEPENDENCIES:BOOL=OFF\n\n" + ir.RUST_OPTION
        after = "//Survey-key\nOPTION_SURVEY_KEY:BOOL=OFF\n\n"
        for help_text in ("//One archive\n", "//One\n// archive\n"):
            entry = f"{help_text}{migration.SHARED_TEST_ARCHIVE}:BOOL="
            separate = f"{before}{entry}OFF\n\n{after}"
            shared = f"{before}{entry}ON\n\n{after}"
            self.assertEqual(ir.anchored_cache(separate), before + after)
            self.assertEqual(ir.anchored_cache(shared), shared)

    def test_candidate_record_build_tracks_only_root_profile_tables(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            build = root / "build"
            build.mkdir()
            for name, text in (
                ("CMakeCache.txt", "CMAKE_BUILD_TYPE:STRING=Release\n"),
                ("rust-build-configuration.txt", "cfg\n"),
                ("rust-toolchain.txt", "1.99.0\n"),
                ("openttd-rust", "game"),
            ):
                (build / name).write_text(text)
            manifest = root / "Cargo.toml"
            manifest.write_text(
                '[workspace]\nmembers = ["rust/a"]\n'
                '[profile.release]\npanic = "abort"\noverflow-checks = true\n'
            )

            def recorded() -> str:
                with (
                    patch.object(ir, "verify_debug"),
                    patch.object(migration, "rust_archive"),
                ):
                    ir.record_build(build, root, "candidate", {"CARGO_HOME": "-"})
                return json.loads((build / "instruction-build.json").read_text())[
                    "settings"
                ]

            base = recorded()
            # Adding a dependency, workspace member, or [profile.test] leaves settings unchanged.
            manifest.write_text(
                '[workspace]\nmembers = ["rust/a", "rust/b"]\n'
                '[workspace.dependencies]\nfoo = "=1.0.0"\n'
                '[profile.test]\nopt-level = 1\ndebug = "line-tables-only"\n'
                '[profile.release]\noverflow-checks = true\npanic = "abort"\n'
            )
            extra = root / "rust/b"
            extra.mkdir(parents=True)
            (extra / "Cargo.toml").write_text('[package]\nname = "b"\n')
            self.assertEqual(recorded(), base)
            # Changing a [profile.release] key changes the settings identity.
            manifest.write_text(
                '[workspace]\nmembers = ["rust/a", "rust/b"]\n'
                '[profile.release]\noverflow-checks = false\npanic = "abort"\n'
            )
            self.assertNotEqual(recorded(), base)

    def test_reference_record_build_without_manifest_keeps_base_settings_string(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source, build = root / "ref", root / "build"
            source.mkdir()
            build.mkdir()
            (build / "CMakeCache.txt").write_text("CMAKE_BUILD_TYPE:STRING=Release\n")
            (build / "openttd").write_bytes(b"game")
            ir.record_build(build, source, "reference", {"CARGO_HOME": "-"})
            settings = json.loads((build / "instruction-build.json").read_text())[
                "settings"
            ]
            self.assertEqual(settings, "CMAKE_BUILD_TYPE:STRING=Release\n[]")

    def test_exit_status_record_in_run_folder_leaves_identity_unchanged(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            build, run, tools = (root / name for name in ("build", "run", "tools"))
            for folder in (build, run, tools):
                folder.mkdir()
            binary = build / "openttd"
            binary.write_bytes(b"game")
            (build / "CMakeCache.txt").write_text("CMAKE_BUILD_TYPE:STRING=Release\n")
            valgrind = tools / "valgrind"
            valgrind.write_bytes(b"dispatcher")
            for name in ("callgrind-test", "vgpreload_core-test.so"):
                (tools / name).write_bytes(b"tool")
            env = dict(os.environ, VALGRIND_LIB=str(tools), CARGO_HOME="-")
            ir.record_build(build, root, "reference", env)
            scenario = cast(simulate.Scenario, dict(kind="generate", ticks=1))
            with patch.object(
                ir.subprocess,
                "check_output",
                side_effect=lambda cmd, **_: (
                    "valgrind-3.26.0\n" if "--version" in cmd else ""
                ),
            ):
                base = ir.identity(scenario, binary, build, run, env, valgrind)
                (run / "exit-status.json").write_text(
                    '{"exit": null, "build": "/run-a"}'
                )
                with_null = ir.identity(scenario, binary, build, run, env, valgrind)
                (run / "exit-status.json").write_text('{"exit": 0, "build": "/run-b"}')
                with_zero = ir.identity(scenario, binary, build, run, env, valgrind)
            self.assertEqual(base, with_null)
            self.assertEqual(base, with_zero)

    def test_pkg_config_scratch_keeps_real_build_inputs_distinct(self) -> None:
        settings = (
            "CMAKE_CXX_COMPILER:FILEPATH=/usr/bin/c++\n"
            "CMAKE_CXX_FLAGS:STRING=-O2\n"
            "CURL_LIBRARY_RELEASE:FILEPATH=/usr/lib/libcurl.so\n"
            "CURL_PREFIX:INTERNAL=/usr\n"
            "FIND_PACKAGE_MESSAGE_DETAILS_CURL:INTERNAL=[libcurl][8.5]\n"
            "prefix_result:INTERNAL=AsynchDNS;GSS-API;HSTS;HTTP2;HTTPS-proxy;IDN;"
            "IPv6;Kerberos;Largefile;NTLM;PSL;SPNEGO;SSL;TLS-SRP;UnixSockets;alt-svc;"
            "brotli;libz;threadsafe;zstd\n"
        )
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            build, run, tools = (root / name for name in ("build", "run", "tools"))
            for folder in (build, run, tools):
                folder.mkdir()
            binary = build / "openttd-rust"
            binary.write_bytes(b"game")
            valgrind = tools / "valgrind"
            valgrind.write_bytes(b"dispatcher")
            for name in ("callgrind-test", "vgpreload_core-test.so"):
                (tools / name).write_bytes(b"tool")
            metadata = build / "instruction-build.json"
            library = root / "libcurl.so"
            library.write_bytes(b"runtime library")
            env = {"VALGRIND_LIB": str(tools)}
            scenario = cast(simulate.Scenario, dict(kind="generate", ticks=1))

            def measured(
                text: str,
                reference: bool = False,
                details: ir.IdentityDetails | None = None,
            ) -> dict[str, Any]:
                metadata.write_text(
                    json.dumps(dict(settings=text, executable=ir.digest(b"game")))
                )
                return ir.identity(
                    scenario, binary, build, run, env, valgrind, reference, details
                )

            def output(command: list[str], **kwargs: object) -> str:
                return f"{library} (0x123)" if command[0] == "ldd" else "tool-v1"

            with patch.object(ir.subprocess, "check_output", side_effect=output):
                anchored = measured(settings)
                details = cast(ir.IdentityDetails, {})
                self.assertEqual(measured(settings, details=details), anchored)
                self.assertEqual(details["tool"][:2], (str(valgrind), "tool-v1"))
                self.assertEqual(
                    details["tool_files"],
                    [
                        str(tools / name)
                        for name in ("callgrind-test", "vgpreload_core-test.so")
                    ],
                )
                self.assertEqual(details["configuration"], settings)
                changed = cast(ir.IdentityDetails, {})
                measured(settings.replace("-O2", "-O3"), details=changed)
                self.assertIn("CMAKE_CXX_FLAGS:STRING=-O3", changed["configuration"])
                self.assertNotEqual(changed["configuration"], details["configuration"])
                self.assertEqual(
                    measured(settings, True)["compatible"], anchored["compatible"]
                )
                drifted = settings.replace(ir.ANCHORED_PREFIX_RESULT, "/usr")
                self.assertEqual(measured(drifted), anchored)
                self.assertNotEqual(measured(drifted, True), measured(settings, True))
                for before, after in (
                    ("/usr/bin/c++", "/usr/bin/clang++"),
                    ("-O2", "-O3"),
                    ("/usr/lib/libcurl.so", "/other/libcurl.so"),
                    ("CURL_PREFIX:INTERNAL=/usr", "CURL_PREFIX:INTERNAL=/other"),
                    ("[8.5]", "[8.6]"),
                    ("prefix_result:INTERNAL", "prefix_result:STRING"),
                ):
                    with self.subTest(input=before):
                        self.assertNotEqual(
                            measured(drifted.replace(before, after)), anchored
                        )
                for name in ("callgrind-test", "vgpreload_core-test.so"):
                    path = tools / name
                    path.write_bytes(b"different tool")
                    self.assertNotEqual(measured(drifted), anchored)
                    path.write_bytes(b"tool")
                library.write_bytes(b"changed runtime library")
                self.assertNotEqual(measured(drifted), anchored)
                library.write_bytes(b"runtime library")
                (run / "script").write_text("changed input")
                self.assertNotEqual(measured(drifted), anchored)
                (run / "script").unlink()
                with patch.object(
                    ir.subprocess, "check_output", return_value="tool-v2"
                ):
                    self.assertNotEqual(measured(drifted), anchored)
                binary.write_bytes(b"changed executable")
                with self.assertRaisesRegex(ValueError, "stale instruction build"):
                    measured(drifted)

    def test_effective_compiled_debug_rejects_overrides_and_stripping(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            # The empty table stops Cargo from looking for a workspace above it (#1528).
            (root / "Cargo.toml").write_text(
                '[workspace]\n[package]\nname="openttd-kernels"\nversion="0.0.0"\nedition="2024"\n'
                '[lib]\npath="lib.rs"\ncrate-type=["staticlib"]\n'
            )
            (root / "lib.rs").write_text(
                "use std::{cell::RefCell, collections::BTreeMap};\n"
                '#[unsafe(no_mangle)] #[inline(never)] pub extern "C" fn probe(x: u32)->usize {\n'
                "let map = RefCell::new(BTreeMap::new());\n"
                "for i in 0..x { map.borrow_mut().insert(i, i as usize); }\n"
                "*map.borrow().get(&x.wrapping_sub(1)).unwrap_or(&0) }"
            )
            for flags in (
                "",
                "-Cdebuginfo=0",
                "-Cdebuginfo=1",
                "-Cdebuginfo=2",
                "-Cstrip=debuginfo",
            ):
                # A `migration.py env` shell exports the driver's target folder;
                # the archive must land where this test reads it (#1138). The
                # decoy stands in for that export, which Quick does not set.
                with patch.dict(os.environ, CARGO_TARGET_DIR=str(root / "driver")):
                    inherited = migration.environment()
                env = dict(
                    inherited,
                    CARGO_PROFILE_RELEASE_DEBUG="line-tables-only",
                    CARGO_TARGET_DIR=str(root / "target"),
                    RUSTFLAGS=flags,
                )
                subprocess.run(
                    ["cargo", "build", "--release", "--offline"],
                    cwd=root,
                    env=env,
                    check=True,
                    capture_output=True,
                )
                archive = root / "target/release/libopenttd_kernels.a"
                if flags.startswith("-Cdebuginfo="):
                    with self.assertRaisesRegex(
                        ValueError, "effective line-tables-only", msg=flags
                    ):
                        ir.verify_debug(archive)
                else:
                    ir.verify_debug(archive)

    def test_reused_build_restores_captured_release_debug(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            build = Path(directory)
            (build / "build.ninja").touch()
            (build / "CMakeCache.txt").write_text(
                f"CMAKE_HOME_DIRECTORY:PATH={build}\nRUST_TARGET:STRING=x86_64-unknown-linux-gnu\n"
            )
            configuration = build / "rust-build-configuration.txt"
            profile_env = {"CARGO_PROFILE_RELEASE_DEBUG": "line-tables-only"}
            configured = migration.configured_as
            for effective, expected in (("line-tables-only", True), ("<unset>", False)):
                configuration.write_text(f"CARGO_PROFILE_RELEASE_DEBUG={effective}\n")
                self.assertEqual(configured(build, build, [], profile_env), expected)
                self.assertEqual(configured(build, build, [], {}), not expected)


class SpeedPassTests(unittest.TestCase):
    def test_preparation_diagnoses_anchor_before_games(self) -> None:
        from simulation import speed

        name = "play-test"
        identities = {name: {"candidate": {"compatible": "current"}}}
        fields = cast(
            ir.IdentityDetails,
            dict(
                configuration="CMAKE_CXX_COMPILER:FILEPATH=/usr/bin/g++\nCMAKE_CXX_FLAGS:STRING=-O3\n",
                tool=(
                    "/selected/valgrind",
                    "valgrind-3.22",
                    "dispatcher-hash",
                    ["core-hash"],
                ),
                tool_files=["/selected/vgpreload_core-test.so"],
            ),
        )
        with tempfile.TemporaryDirectory() as directory:
            out = Path(directory)

            def copy_runtime(
                build: Path, binary: Path, target: Path, **kwargs: object
            ) -> None:
                target.mkdir()
                (target / "instruction-build.json").write_text("{}")

            def prepare_inputs(
                out: Path,
                runtimes: speed.Runtimes,
                details: dict[str, dict[str, ir.IdentityDetails]],
            ) -> tuple[list[simulate.Scenario], dict[str, dict[str, Any]]]:
                details[name] = {"candidate": fields}
                return [], identities

            with (
                patch.object(migration, "COMMON_LOCAL", out / "common"),
                patch.object(migration, "git", side_effect=["head", ""]),
                patch.object(
                    migration, "reference_lock", return_value=contextlib.nullcontext()
                ),
                patch.object(speed.core, "copy_runtime", side_effect=copy_runtime),
                patch.object(speed.core, "adapter_modules", return_value=[]),
                patch.object(speed, "prepare_inputs", side_effect=prepare_inputs),
                patch.object(
                    ir,
                    "SPEED_ANCHORS",
                    {name: {"anchor": {"identity": {"compatible": "anchor"}}}},
                ),
                patch.object(speed.core, "run_game") as game,
                contextlib.redirect_stdout(io.StringIO()) as printed,
            ):
                self.assertEqual(speed.prepare(out, None, migration), 0)
                profile = out / "report.json"
                for passed, results in ((False, [{}]), (True, [])):
                    profile.write_text(
                        json.dumps(
                            dict(
                                results=results, passed=passed, candidate_commit="head"
                            )
                        )
                    )
                    with (
                        patch.object(migration, "git", side_effect=["head", ""]),
                        self.assertRaisesRegex(SystemExit, "not a passing profile"),
                    ):
                        speed.prepare(out / f"refused-{passed}", profile, migration)
            game.assert_not_called()
            self.assertIn("current current, anchor anchor", printed.getvalue())
            self.assertIn("before profiling", printed.getvalue())
            for diagnostic in (
                "mismatch cause is unknown",
                "/selected/valgrind",
                "reported version=valgrind-3.22",
                "/selected/vgpreload_core-test.so: sha256=core-hash",
                "CMAKE_CXX_COMPILER:FILEPATH=/usr/bin/g++",
                "CMAKE_CXX_FLAGS:STRING=-O3",
            ):
                self.assertIn(diagnostic, printed.getvalue())
            self.assertEqual(
                json.loads((out / "manifest.json").read_text())["identity_details"][
                    name
                ]["candidate"]["configuration"],
                fields["configuration"],
            )
            self.assertEqual(
                json.loads((out / "manifest.json").read_text())["runtime_identities"],
                identities,
            )

    def test_collection_prepares_before_hold_and_compares_after_release(self) -> None:
        from simulation import speed

        events: list[str | tuple[str, str]]
        held, events = False, []

        class Hold:
            def __init__(self, log: Path) -> None:
                pass

            def start(self) -> None:
                nonlocal held
                held = True
                events.append("start")

            def release(self) -> None:
                nonlocal held
                held = False
                events.append("release")

        def prepare(
            scenario: simulate.Scenario,
            binary: str,
            build: str,
            folder: Path,
            *args: object,
            **kwargs: object,
        ) -> dict[str, Any]:
            self.assertFalse(held)
            return {"dir": folder, "role": binary, "scenario": scenario["name"]}

        def execute(plan: dict[str, Any]) -> dict[str, Any]:
            self.assertTrue(held)
            events.append((plan["scenario"], plan["role"]))
            return plan

        def read(run: dict[str, Any]) -> dict[str, Any]:
            self.assertFalse(held)
            return dict(
                run,
                exit=0,
                seconds=2 if run["role"] == "candidate" else 1,
                snapshots=[run["dir"] / "save/autosave/exit.sav"],
                log=["SAME"],
                trace=[],
                stdout=b"",
                command=[],
            )

        compared: list[Path] = []

        def compare(reference: Path, candidate: Path, *args: object) -> list[Any]:
            self.assertFalse(held)
            self.assertEqual(reference.parts[:-4], candidate.parts[:-4])
            compared.append(reference)
            return []

        scenarios = cast(
            list[simulate.Scenario],
            [{"name": f"play-{i}", "ticks": 1} for i in range(6)],
        )
        with (
            tempfile.TemporaryDirectory() as directory,
            patch.object(speed, "Hold", Hold),
            patch.object(registry, "scenario_modules", return_value=[]),
            patch.object(simulate, "prepare_game", side_effect=prepare),
            patch.object(simulate, "execute_game", side_effect=execute),
            patch.object(simulate, "read_game", side_effect=read),
            patch.object(scenario_runner, "save_moment", return_value=(1, 0, 74)),
            patch.object(scenario_runner, "compare_saves", side_effect=compare),
        ):
            out = Path(directory)
            roles = cast(dict[str, Path], {role: role for role in speed.ROLES})
            speed.collect_games(out, scenarios, roles, roles, {})
            self.assertEqual(
                events,
                ["start"]
                + [
                    (scenario["name"], role)
                    for group in range(4)
                    for scenario in scenarios
                    for pair in range(3)
                    for role in (
                        ("candidate", "reference")
                        if (group + pair) % 2
                        else ("reference", "candidate")
                    )
                ]
                + ["release"],
            )
            self.assertEqual(len(compared), 72)
            for group in range(4):
                results = json.loads((out / f"group-{group}.json").read_text())[
                    "results"
                ]
                self.assertTrue(all(result["passed"] for result in results))
                self.assertTrue(
                    all(
                        result["plain_speed"]["median_candidate_reference_ratio"] == 2
                        for result in results
                    )
                )

    def test_a_stale_anchor_stops_a_profile_before_its_games(self) -> None:
        """#1324: two profiles ran every game before the anchor guard failed them."""
        from simulation import speed

        def fields(library: str) -> dict[str, Any]:
            return dict(
                executable=("/tmp/game", "exe"),
                inputs={},
                library_digests={"/lib/libtest-a.so": library},
                configuration="same",
                machine="x86_64",
                tool=("valgrind",),
                scenario={},
            )

        names = list(ir.SPEED_ANCHORS)[:3]
        checked: list[str] = []
        broken = False

        def prepare_inputs(
            out: Path,
            runtimes: speed.Runtimes,
            details: dict[str, dict[str, Any]],
            scenarios: list[simulate.Scenario],
        ) -> tuple[list[simulate.Scenario], dict[str, dict[str, Any]]]:
            out.mkdir()
            if broken:
                raise RuntimeError("different base graphics")
            identities = {}
            for scenario in scenarios:
                name = scenario["name"]
                checked.append(name)
                anchor = ir.SPEED_ANCHORS[name]["anchor"]["identity"]["compatible"]
                stale = name != names[2]
                details[name] = {
                    "reference": fields("new" if stale else "old"),
                    "candidate": fields("old"),
                }
                identities[name] = {
                    "candidate": {"compatible": "now" if stale else anchor}
                }
            return scenarios, identities

        def main(*arguments: str) -> str:
            printed = io.StringIO()
            with (
                patch.object(
                    sys, "argv", ["simulate.py", "--instructions", *arguments]
                ),
                contextlib.redirect_stdout(printed),
                self.assertRaises(SystemExit) as stopped,
            ):
                simulate.main()
            return str(stopped.exception.code)

        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for name in names:
                anchor = ir.SPEED_ANCHORS[name]["anchor"]["identity"]["compatible"]
                reference_counts.record(
                    reference_counts.history_path(root, name),
                    {"reference": "r", "candidate": "c"},
                    anchor,
                    {
                        role: reference_counts.components(fields("old"))
                        for role in simulate.ROLES
                    },
                )
            listed = [{"name": name, "kind": "play"} for name in names]
            with (
                patch.object(migration, "LOCAL", root),
                patch.object(migration, "COMMON_LOCAL", root),
                patch.object(migration, "environment", return_value={}),
                patch.object(simulation_cli, "scenario_list", return_value=listed),
                patch.object(simulation_cli, "scenario_modules", return_value=[]),
                patch.object(
                    simulation_cli, "runtime_copies", return_value=({}, {}, {})
                ),
                patch.object(simulation_cli, "run_scenario") as game,
                patch.object(speed, "prepare_inputs", side_effect=prepare_inputs),
            ):
                report = main()
                game.assert_not_called()
                self.assertEqual(checked, names)
                self.assertEqual(list((root / "simulation").iterdir()), [])
                broken = True
                unprepared = main(names[2])
                game.assert_not_called()
                self.assertEqual(list((root / "simulation").iterdir()), [])
                broken = False
                game.side_effect = RuntimeError("a game ran")
                for arguments in ([names[2]], ["--stale-anchor", names[0]]):
                    with (
                        self.subTest(arguments),
                        patch.object(
                            sys, "argv", ["simulate.py", "--instructions", *arguments]
                        ),
                        self.assertRaisesRegex(RuntimeError, "a game ran"),
                    ):
                        simulate.main()
                    # Two runs of one process in one second share a name.
                    shutil.rmtree(root / "simulation")
        self.assertIn(
            f"{names[2]}: harness error: RuntimeError: different base graphics",
            unprepared.splitlines(),
        )
        self.assertNotIn("anchors are stale", unprepared)
        lines = report.splitlines()
        # The two that changed alike are listed once, the matching one not at all.
        self.assertIn(f"{names[0]}, {names[1]}:", lines)
        self.assertEqual(
            [line for line in lines if "libtest-a" in line],
            ["    reference: library /lib/libtest-a.so"],
        )
        self.assertNotIn(names[2], report)
        self.assertIn("--stale-anchor", report)
        self.assertIn("quiet speed pass", report)

    def test_collection_rejects_changed_profile_and_runtime_before_hold(self) -> None:
        from simulation import speed

        with tempfile.TemporaryDirectory() as directory:
            out = Path(directory)
            profile = out / "profile.json"
            profile.write_text("original profile")
            manifest = dict(
                head="head",
                profile=str(profile),
                profile_sha256=ir.digest(profile.read_bytes()),
                ld_library_path="libs",
                runtime_identities={"play-a": "original"},
            )
            (out / "manifest.json").write_text(json.dumps(manifest))
            for changed in ("profile", "runtime"):
                profile.write_text(
                    "changed" if changed == "profile" else "original profile"
                )
                with (
                    self.subTest(changed=changed),
                    patch.object(migration, "git", side_effect=["head", ""]),
                    patch.object(
                        migration,
                        "environment",
                        return_value={"LD_LIBRARY_PATH": "libs"},
                    ),
                    patch.object(
                        speed,
                        "prepare_inputs",
                        return_value=([], {"play-a": "changed"}),
                    ),
                    patch.object(migration, "COMMON_LOCAL", out),
                    patch.object(speed, "collect_games") as games,
                    self.assertRaisesRegex(SystemExit, "changed after preparation"),
                ):
                    speed.collect(out, migration)
                games.assert_not_called()

    def test_collection_refuses_an_already_collected_bundle(self) -> None:
        from simulation import speed

        with tempfile.TemporaryDirectory() as directory:
            out = Path(directory)
            profile = out / "profile.json"
            profile.write_text("profile")
            manifest = dict(
                head="head",
                profile=str(profile),
                profile_sha256=ir.digest(profile.read_bytes()),
                ld_library_path="",
                runtime_identities={},
            )
            (out / "manifest.json").write_text(json.dumps(manifest))
            (out / "observations.jsonl").write_text('{"unheld": {"1": "cc1plus"}}\n')
            with (
                patch.object(migration, "git", side_effect=["head", ""]),
                patch.object(speed, "collect_games") as games,
                self.assertRaisesRegex(SystemExit, "already collected"),
            ):
                speed.collect(out, migration)
            games.assert_not_called()

    def test_preparation_identities_match_each_profiled_role(self) -> None:
        from simulation import speed

        calls: list[tuple[str, bool]] = []

        def prepare(
            scenario: simulate.Scenario,
            command: list[str],
            binary: str,
            build: str,
            folder: Path,
            env: dict[str, str],
            reference: bool,
            details: ir.IdentityDetails | None = None,
        ) -> tuple[list[str], ir.StocktakeRecord]:
            calls.append((binary, reference))
            # As instructions.prepare: details are collected always.
            found = details if details is not None else cast(ir.IdentityDetails, {})
            found["configuration"] = binary
            identity: dict[str, Any] = {"compatible": binary, "executable": binary}
            if not reference:
                identity["entries"] = ["candidate"]
            unused = Path("unused")
            return command, ir.StocktakeRecord(
                identity=identity,
                cached=None,
                cache=unused,
                counts=unused,
                details=found,
            )

        scenario = {"name": "play-a", "kind": "play", "seed": 1, "ticks": 1}
        roles = cast(dict[str, Path], {role: role for role in speed.ROLES})
        diagnostics: dict[str, dict[str, ir.IdentityDetails]] = {}
        with (
            tempfile.TemporaryDirectory() as directory,
            patch.object(speed, "speed_scenarios", return_value=[scenario]),
            patch.object(registry, "scenario_modules", return_value=[]),
            patch.object(simulate, "prepare_scenario", return_value=scenario),
            patch.object(simulate, "prepare_run_dir"),
            patch.object(speed.instructions, "prepare", side_effect=prepare),
        ):
            _, identities = speed.prepare_inputs(
                Path(directory), speed.Runtimes(roles, roles, {})
            )
            _, diagnosed = speed.prepare_inputs(
                Path(directory), speed.Runtimes(roles, roles, {}), diagnostics
            )
        self.assertEqual(diagnosed, identities)
        self.assertEqual(
            diagnostics["play-a"]["candidate"]["configuration"], "candidate"
        )
        self.assertEqual(
            diagnostics["play-a"]["reference"]["configuration"], "reference"
        )
        self.assertEqual(
            sorted(calls), [("candidate", False)] * 2 + [("reference", True)] * 2
        )
        self.assertNotIn("entries", identities["play-a"]["reference"])
        self.assertEqual(identities["play-a"]["candidate"]["entries"], ["candidate"])

    def test_hold_scans_before_start_returns_and_resumes_on_observer_error(
        self,
    ) -> None:
        from simulation import speed

        with (
            tempfile.TemporaryDirectory() as directory,
            patch.object(speed.os, "kill") as kill,
        ):
            hold = speed.Hold(Path(directory) / "observations.jsonl")

            def scan(*args: object) -> dict[str, Any]:
                if not hold.stopped:
                    hold.stopped.add(123)
                    return {}
                raise OSError("observation failed")

            with patch.object(hold, "scan", side_effect=scan):
                hold.start()
                self.assertEqual(hold.stopped, {123})
                with self.assertRaisesRegex(RuntimeError, "observation failed"):
                    hold.release()
            kill.assert_called_once_with(123, speed.signal.SIGCONT)

    @unittest.skipUnless(sys.platform == "linux", "Linux process states")
    def test_a_stop_from_outside_releases_the_held_processes(self) -> None:
        """The real collector, whose first timed game never ends, holds one
        harmless process; the stop must leave that process running."""
        code = (
            "import signal, sys, time\n"
            "signal.signal(signal.SIGHUP, signal.SIG_DFL)  # nohup's is kept\n"
            "from pathlib import Path\n"
            "from simulation import core, speed\n"
            "held = int(sys.argv[2])\n"
            "real = speed.processes\n"
            "speed.processes = lambda: {\n"
            "    pid: dict(row, comm='cc1' if pid == held else 'other')\n"
            "    for pid, row in real().items()\n"
            "}\n"
            "core.prepare_game = lambda *args, **kwargs: None\n"
            "def play(plan):\n"
            "    print('playing', flush=True)\n"
            "    time.sleep(600)\n"
            "core.execute_game = play\n"
            "roles = {role: Path(role) for role in speed.ROLES}\n"
            "speed.collect_games(Path(sys.argv[1]), [{'name': 'a'}], roles, roles, {})\n"
        )

        def stopped(pid: int, expected: bool) -> bool:
            """Whether the process gets there; a signal takes a moment to act."""
            limit = time.monotonic() + 60
            while time.monotonic() < limit:
                stat = Path(f"/proc/{pid}/stat").read_text()
                if (stat[stat.rindex(")") + 2] == "T") == expected:
                    return True
                time.sleep(0.01)
            return False

        for number in (signal.SIGTERM, signal.SIGHUP):
            with (
                self.subTest(signal=number),
                tempfile.TemporaryDirectory() as directory,
                subprocess.Popen(["sleep", "600"]) as held,
                subprocess.Popen(
                    [sys.executable, "-c", code, directory, str(held.pid)],
                    env=dict(os.environ, PYTHONPATH=str(Path(__file__).parent)),
                    stdout=subprocess.PIPE,
                    text=True,
                ) as collector,
            ):
                try:
                    assert collector.stdout is not None
                    self.assertEqual(collector.stdout.readline(), "playing\n")
                    self.assertTrue(stopped(held.pid, True))
                    collector.send_signal(number)
                    self.assertEqual(collector.wait(60), 128 + number)
                    self.assertIn("Released 1 held", collector.stdout.read())
                    self.assertTrue(stopped(held.pid, False))
                finally:
                    collector.kill()
                    held.kill()

    def test_anchor_is_median_of_group_medians(self) -> None:
        from simulation import speed

        names = ["play-a", "generate-b"]
        groups = ([1.0, 1.25], [2.0, 1.5], [3.0, 1.75], [4.0, 2.0])
        with tempfile.TemporaryDirectory() as directory:
            out = Path(directory)
            profile = out / "profile.json"
            results = [
                {"scenario": name, "instruction_speed": {"candidate": {"Ir": 10 + i}}}
                for i, name in enumerate(names)
            ]
            profile.write_text(json.dumps({"results": results}))
            manifest = {
                "head": "0123456789abcdef",
                "profile": str(profile),
                "identities": {name: name + "-id" for name in names},
            }
            (out / "observations.jsonl").write_text(
                json.dumps({"load": [0.5, 0, 0], "unheld": [], "overlap": {}}) + "\n"
            )

            def write(group: int, ratios: list[float], passed: bool = True) -> None:
                results = [
                    {
                        "scenario": name,
                        "passed": passed,
                        "plain_speed": {
                            "samples": [{}] * speed.PAIRS,
                            "median_candidate_reference_ratio": ratio,
                        },
                    }
                    for name, ratio in zip(names, ratios, strict=True)
                ]
                path = out / f"group-{group}.json"
                path.write_text(json.dumps({"results": results}))

            for group, ratios in enumerate(groups):
                write(group, ratios)
            with (
                contextlib.redirect_stdout(io.StringIO()) as printed,
                patch.object(
                    ir,
                    "SPEED_PASS",
                    (
                        ("play-a", (0.8, 0.9, 1.0), 1, "old"),
                        ("generate-b", (0.1, 0.2, 0.3), 1, "old"),
                    ),
                ),
            ):
                speed.summarize(out, manifest, names, len(groups))
            rows = json.loads((out / "anchors.json").read_text())["rows"]
            self.assertEqual(
                rows,
                [
                    ["play-a", 2.5, 10, "play-a-id"],
                    ["generate-b", 1.625, 11, "generate-b-id"],
                ],
            )
            self.assertIn(
                '    ("play-a", (0.9, 1.0, 2.5), 10, "play-a-id"),', printed.getvalue()
            )
            self.assertIn(
                '    ("generate-b", (0.2, 0.3, 1.625), 11, "generate-b-id"),',
                printed.getvalue(),
            )
            for incomplete in (3, len(groups)):
                with self.subTest(groups=incomplete), self.assertRaises(SystemExit):
                    write(3, groups[3], passed=incomplete == 3)
                    speed.summarize(out, manifest, names, incomplete)
            write(3, groups[3])
            (out / "observations.jsonl").write_text(
                json.dumps(
                    {"load": [0, 0, 0], "unheld": {"123": "ninja"}, "overlap": {}}
                )
                + "\n"
            )
            with self.assertRaisesRegex(SystemExit, "no anchors"):
                speed.summarize(out, manifest, names, len(groups))

            for comm, preexisting, parent, ticks, state, rejected in (
                ("cc1plus", False, 1, 200, "R", True),
                ("cc1plus", False, 1, 200, "T", True),
                ("cc1plus", False, 1, 200, "Z", True),
                ("cc1plus", False, 1, 0, "T", False),
                ("cc1plus", True, 1, 0, "T", False),
                ("cc1plus", True, 1, 1, "T", True),
                ("unrelated", True, 1, 200, "R", False),
                ("openttd", False, os.getpid(), 200, "R", False),
                ("openttd", False, os.getpid(), 200, "Z", False),
            ):
                with self.subTest(
                    comm=comm, preexisting=preexisting, parent=parent, state=state
                ):
                    log = out / "observations.jsonl"
                    log.unlink()
                    (out / "anchors.json").unlink(missing_ok=True)
                    row = dict(
                        comm=comm, state="R", parent=parent, uid=os.getuid(), ticks=0
                    )
                    hold = speed.Hold(log)
                    hold.hz = 100
                    with (
                        patch.object(speed, "processes") as processes,
                        patch.object(speed.os, "kill") as kill,
                    ):
                        processes.return_value = {123: row} if preexisting else {}
                        before = hold.scan({}, 1, True)
                        processes.return_value = {
                            123: dict(row, ticks=ticks, state=state)
                        }
                        before = hold.scan(before, 2)
                        processes.return_value = {}
                        hold.scan(before, 2)
                        hold.release()
                    entries = [
                        json.loads(line) for line in log.read_text().splitlines()
                    ]
                    self.assertFalse(any(entry["unheld"] for entry in entries))
                    if comm == "unrelated":
                        self.assertEqual(entries[1]["busy"]["123"], [comm, 1.0, False])
                    if comm == "cc1plus":
                        self.assertEqual(
                            kill.call_args_list,
                            [
                                unittest.mock.call(123, speed.signal.SIGSTOP),
                                unittest.mock.call(123, speed.signal.SIGCONT),
                            ]
                            if preexisting or state == "R"
                            else [],
                        )
                    with contextlib.redirect_stdout(io.StringIO()) as printed:
                        if rejected:
                            with self.assertRaisesRegex(SystemExit, "no anchors"):
                                speed.summarize(out, manifest, names, len(groups))
                            self.assertFalse((out / "anchors.json").exists())
                            self.assertEqual(printed.getvalue(), "")
                        else:
                            self.assertEqual(
                                speed.summarize(out, manifest, names, len(groups)), 0
                            )


PROFILE = "desc: Trigger: Program termination\nevents: Ir\ntotals: {}\n"


class PassCountTests(unittest.TestCase):
    """`simulate --pass-count` counts the candidate of any named scenario with
    the stocktake's options and no anchor (#1145 item 1)."""

    def setUp(self) -> None:
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.out = Path(scratch.name)
        valgrind = self.out / "valgrind/usr/bin/valgrind.bin"
        valgrind.parent.mkdir(parents=True)
        valgrind.touch()
        self.valgrind = str(valgrind)
        self.binaries: dict[str, Path] = {
            role: self.out / "bin" / role for role in simulate.ROLES
        }
        self.binaries["candidate"].parent.mkdir()
        for role, binary in self.binaries.items():
            binary.write_text(role)
        (self.out / "instruction-build.json").write_text(
            json.dumps(dict(settings="", executable=ir.digest(b"candidate")))
        )
        self.commands: dict[str, list[str]] = {}
        self.executed: list[str] = []
        self.differences: list[dict[str, str]] = []
        self.totals = {"reference": "40", "candidate": "50"}
        for target, name, value in (
            (migration, "COMMON_LOCAL", self.out),
            (game_module, "prepare_run_dir", unittest.mock.Mock()),
            (game_module, "sanitized", lambda: False),
            (game_module, "hook_modules", self.hooks),
            (registry, "scenario_modules", lambda: []),
            (scenario_runner, "save_moment", lambda path: (1, 0, 74)),
            (scenario_runner, "compare_saves", lambda *args: self.differences),
            (game_module, "execute_game", self.execute),
            (game_module, "read_game", self.read),
        ):
            patcher = patch.object(target, name, value)
            patcher.start()
            self.addCleanup(patcher.stop)

    def hooks(self, scenario: simulate.Scenario, hook: str) -> list[Any]:
        """A preparation hook that launches a game, as the protocol adapters do."""

        def prepare(
            scenario: simulate.Scenario, job: simulate.Job, result: simulate.Result
        ) -> simulate.Scenario:
            game_module.run_game(
                scenario,
                job.binaries["candidate"],
                self.out,
                self.out / "preparation",
                10,
                {},
                False,
            )
            return scenario

        return [SimpleNamespace(prepare=prepare)] if hook == "prepare" else []

    def execute(self, plan: simulate.Plan) -> simulate.Executed:
        """The game run_game launches: its prepared command, a recorded profile."""
        run_dir = plan["dir"]
        self.commands[run_dir.name] = plan["command"]
        self.executed.append(run_dir.name)
        if "--tool=callgrind" in plan["command"]:
            total = self.totals[run_dir.name]
            run_dir.mkdir(parents=True, exist_ok=True)
            (run_dir / "callgrind.out").write_text(
                PROFILE.format(total) if total else ""
            )
        return simulate.Executed(
            exit=0,
            dir=run_dir,
            instructions=plan["instructions"],
            seconds=1.0,
            command=plan["command"],
        )

    def read(self, executed: simulate.Executed) -> simulate.Run:
        return simulate.Run(
            **executed,
            snapshots=[executed["dir"] / "exit.sav"],
            log=[],
            trace=[],
            stdout=b"",
            sanitizer=None,
        )

    def count(
        self,
        name: str,
        mode: ir.Profiling,
        *,
        prepared: bool = True,
        executables: dict[str, Path] | None = None,
    ) -> simulate.Result:
        scenario = cast(
            simulate.Scenario, {"name": name, "kind": "play", "seed": 1, "ticks": 74}
        )
        if executables is not None:
            scenario["executables"] = executables
        return simulate.run_scenario(
            scenario,
            self.binaries,
            {role: self.out for role in simulate.ROLES},
            self.out / "runs",
            20,
            10,
            {"OPENTTD_WITNESS": "1"},
            instructions=mode,
            prepared=prepared,
        )

    def test_a_scenario_outside_the_speed_set_is_counted_without_identity(self) -> None:
        self.assertNotIn("roads-commands-tram", ir.PROFILED)
        with (
            patch.object(ir, "identity", side_effect=AssertionError("identity")),
            patch.object(ir, "budget", side_effect=AssertionError("budget")),
        ):
            result = self.count("roads-commands-tram", ir.Profiling.PASS_COUNT)
        self.assertTrue(result["passed"], result["problems"])
        profile = self.out / "runs/roads-commands-tram/plain/candidate/callgrind.out"
        self.assertEqual(
            result["instruction_speed"],
            {"candidate": {"Ir": 50, "profile": str(profile)}},
        )
        self.assertTrue(profile.is_file())  # Kept for the brief's attribution.
        self.assertEqual(result["plain_speed"]["samples"], [])

    def test_a_relinked_scenario_executable_is_counted(self) -> None:
        """A command scenario runs its adapter's console binary, which no
        instruction build records (roads-commands-tram)."""
        relinked: dict[str, Path] = {
            role: self.out / "adapter" / role for role in simulate.ROLES
        }
        result = self.count(
            "roads-commands-tram", ir.Profiling.PASS_COUNT, executables=relinked
        )
        self.assertTrue(result["passed"], result["problems"])
        self.assertEqual(result["instruction_speed"]["candidate"]["Ir"], 50)
        candidate = self.commands["candidate"]
        self.assertEqual(candidate[0], self.valgrind)
        self.assertIn(str(relinked["candidate"]), candidate)

    def test_an_anchor_mismatch_fails_only_the_stocktake(self) -> None:
        name = next(iter(ir.SPEED_ANCHORS))
        identity = {"compatible": "elsewhere", "executable": "x"}
        with patch.object(ir, "identity", return_value=identity):
            counted = self.count(name, ir.Profiling.PASS_COUNT)
            stocktake = self.count(name, ir.Profiling.STOCKTAKE)
        self.assertTrue(counted["passed"], counted["problems"])
        self.assertEqual(counted["instruction_speed"]["candidate"]["Ir"], 50)
        self.assertFalse(stocktake["passed"])
        self.assertRegex(stocktake["problems"][-1], "anchor identity mismatch")
        # The guard fails the stocktake but keeps what it measured.
        self.assertEqual(stocktake["instruction_speed"]["candidate"]["Ir"], 50)
        self.assertEqual(stocktake["instruction_speed"]["reference"]["Ir"], 40)
        self.assertNotIn("budget", stocktake["instruction_speed"])

    def test_a_stale_anchor_run_projects_only_matching_scenarios(self) -> None:
        stale, matching = list(ir.SPEED_ANCHORS)[:2]
        identity = {"compatible": "elsewhere", "executable": "x"}
        anchor = ir.SPEED_ANCHORS[matching]
        anchored = dict(
            anchor["anchor"],
            identity={"compatible": ir.digest(["elsewhere", identity])},
        )
        with (
            patch.object(ir, "identity", return_value=identity),
            patch.dict(
                ir.SPEED_ANCHORS,
                {matching: cast(ir.SpeedAnchor, dict(anchor, anchor=anchored))},
            ),
        ):
            results = {
                name: self.count(name, ir.Profiling.STALE_ANCHOR)
                for name in (stale, matching)
            }
        for name, result in results.items():
            with self.subTest(name):
                self.assertTrue(result["passed"], result["problems"])
                measured = result["instruction_speed"]
                self.assertEqual(measured["candidate"]["Ir"], 50)
                self.assertEqual(measured["reference"]["Ir"], 40)
                self.assertEqual("budget" in measured, name == matching)
                self.assertEqual("stale_anchor" in measured, name == stale)

    def test_an_unequal_pair_or_an_unusable_profile_is_not_counted(self) -> None:
        for case in ("difference", "incomplete", "zero"):
            with self.subTest(case):
                self.differences[:] = (
                    [dict(chunk="", element="", field="", reference="", candidate="")]
                    if case == "difference"
                    else []
                )
                self.totals["candidate"] = {"incomplete": "", "zero": "0"}.get(
                    case, "50"
                )
                result = self.count("roads-commands-tram", ir.Profiling.PASS_COUNT)
                self.assertFalse(result["passed"])
                self.assertNotIn("instruction_speed", result)
                self.assertRegex(
                    result["problems"][-1],
                    "not a pass count" if case == "difference" else "callgrind|Ir",
                )

    def test_only_the_final_candidate_runs_under_callgrind(self) -> None:
        scenario = cast(simulate.Scenario, {"kind": "play"})
        result = self.count(
            "roads-commands-tram", ir.Profiling.PASS_COUNT, prepared=False
        )
        self.assertTrue(result["passed"], result["problems"])
        candidate, reference = self.commands["candidate"], self.commands["reference"]
        folder = self.out / "runs/roads-commands-tram/plain/candidate"
        self.assertEqual(
            candidate[: len(ir.flags(scenario, reference=False)) + 3],
            [
                self.valgrind,
                *ir.flags(scenario, reference=False),
                f"--callgrind-out-file={folder / 'callgrind.out'}",
                f"--log-file={folder / 'callgrind.log'}",
            ],
        )
        self.assertEqual(reference[0], str(self.binaries["reference"]))
        for command in (candidate, reference):
            self.assertEqual(command[-2:], ["-r", "64x64"])
            self.assertNotIn("-d", command[command.index("-vnull:ticks=74") :])
        # The adapter's preparation game ran first, unprofiled; the final
        # candidate was the only game under Callgrind.
        self.assertEqual(self.executed, ["preparation", "reference", "candidate"])
        preparation = self.commands["preparation"]
        self.assertEqual(preparation[0], str(self.binaries["candidate"]))
        self.assertNotIn("-r", preparation)
        self.assertEqual(
            [name for name in self.executed if self.valgrind in self.commands[name]],
            ["candidate"],
        )


class PassCountOptionTests(unittest.TestCase):
    def test_a_candidate_replaced_after_its_build_is_refused(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            candidate = Path(directory) / "openttd-rust"
            candidate.write_bytes(b"built")
            parser = simulation_cli.argument_parser()
            args = parser.parse_args(
                ["--pass-count", "--candidate-sha256", ir.digest(b"built"), "NAME"]
            )
            simulation_cli.check_counted_build(args, candidate, parser)
            candidate.write_bytes(b"a later build")
            errors = io.StringIO()
            with contextlib.redirect_stderr(errors), self.assertRaises(SystemExit):
                simulation_cli.check_counted_build(args, candidate, parser)
            self.assertIn("another build replaced it", errors.getvalue())
            ordinary = parser.parse_args(["NAME"])
            simulation_cli.check_counted_build(ordinary, candidate, parser)

    def test_the_child_refuses_what_a_pass_count_cannot_count(self) -> None:
        def child(*argv: str) -> tuple[int, str, str]:
            output, errors = io.StringIO(), io.StringIO()
            with (
                patch.object(sys, "argv", ["simulate.py", *argv]),
                patch.object(simulation_cli, "run_simulation") as run,
                contextlib.redirect_stdout(output),
                contextlib.redirect_stderr(errors),
            ):
                try:
                    code = simulate.main()
                except SystemExit as exit:
                    code = cast(int, exit.code)
            run.assert_not_called()
            return code, output.getvalue(), errors.getvalue()

        sha = ("--candidate-sha256", "0" * 64)
        self.assertEqual(
            child("--pass-count", *sha, "--list", "roads-commands-tram")[:2],
            (0, "roads-commands-tram\n"),
        )
        for argv in (["--pass-count"], list(sha)):
            code, _, errors = child(*argv, "--list", "roads-commands-tram")
            self.assertEqual(code, 2)
            self.assertIn("through python3 tools/migration.py simulate", errors)
        code, _, errors = child("--instructions", "--list", "roads-commands-tram")
        self.assertEqual(code, 2)
        self.assertIn("no scenario matches", errors)
        code, _, errors = child("--stale-anchor", "--list")
        self.assertEqual(code, 2)
        self.assertIn("--stale-anchor requires --instructions", errors)
        for option in (
            ["--instructions"],
            ["--benchmark", "1", "--jobs", "1"],
            ["--soak"],
            ["--self"],
            ["--candidate", "openttd-rust"],
            ["--frozen-runtimes", "bundle"],
            ["--prepare-water-save", "ferry"],
            ["--prepare-aircraft-save"],
        ):
            with self.subTest(option):
                code, _, errors = child("--pass-count", *option, "roads-commands-tram")
                self.assertEqual(code, 2)
                self.assertIn("--pass-count counts this checkout's candidate", errors)


class DrawingWorkloadTests(unittest.TestCase):
    def test_drawing_ratio_has_no_speed_ceiling(self) -> None:
        from simulation import drawing

        self.assertIsNone(ir.speed_budget(drawing.NAME, 1.4))
        self.assertIsNone(ir.speed_budget(drawing.NAME, 1.4, 1.2, 1.1))
        anchor = dict(ratio=1.1, Ir=100, identity={"compatible": "drawing"})
        report = ir.budget(
            drawing.NAME,
            dict(Ir=110, identity=anchor["identity"]),
            cast(ir.SpeedAnchor, dict(anchor=anchor, integrated=dict(Ir=100))),
        )
        self.assertEqual(set(report), {"projected_ratio"})
        self.assertAlmostEqual(report["projected_ratio"], 1.32)

    def test_profiled_launch_counts_drawing_in_both_builds(self) -> None:
        from simulation import drawing

        (scenario,) = (
            s for s in simulate.scenario_list(False) if s["name"] == drawing.NAME
        )
        self.assertIn(scenario["name"], ir.PROFILED)
        for reference, entry in (
            (True, ir.DRAW_ENTRY),
            (False, ir.CANDIDATE_DRAW_ENTRY),
        ):
            self.assertEqual(
                ir.flags(scenario, reference)[-1], f"--toggle-collect={entry}"
            )
        with tempfile.TemporaryDirectory() as directory:
            # A candidate built before the port draws in C++.
            binary = Path(directory) / "openttd"
            binary.write_bytes(b"_Z14ViewportDoDrawRK8Viewportiiii")
            self.assertEqual(ir.candidate_draw_entry(binary), ir.DRAW_ENTRY)
            plan = simulate.prepare_game(
                scenario, Path("openttd"), Path(directory), Path(directory) / "run", 1
            )
        command = plan["command"]
        self.assertNotIn("-vnull:ticks=1", command)
        self.assertIn("-vsdl:no_threads", command)
        self.assertEqual(command[command.index("-b") + 1], drawing.BLITTER)
        self.assertEqual(plan["env"]["SDL_VIDEODRIVER"], "dummy")

    def test_each_scenario_names_and_requires_its_own_blitter(self) -> None:
        from simulation import drawing

        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for scenario in drawing.scenarios(False):
                name = scenario["name"]
                blitter = name.removeprefix("draw-")
                if name == drawing.NAME:
                    blitter = drawing.BLITTER
                self.assertEqual(
                    drawing.game_args(scenario), ["-b", blitter, "-d", "driver=1"]
                )
                message = "dbg: [driver:1] Successfully loaded blitter '{}'\n"
                (root / "stderr.log").write_text(message.format(blitter))
                drawing.check_blitter(root, blitter)
                for other in ("", message.format("null")):
                    (root / "stderr.log").write_text(other)
                    with self.assertRaisesRegex(RuntimeError, "no message"):
                        drawing.check_blitter(root, blitter)

    def test_images_compare_byte_for_byte_and_require_equal_graphics(self) -> None:
        from simulation import drawing

        scenario = dict(draw=True, name=drawing.NAME)
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for role in ("reference", "candidate"):
                (root / role / "baseset").mkdir(parents=True)
                (root / role / "baseset/opengfx.grf").write_bytes(b"gfx")
                (root / role / "screenshot").mkdir()
                loaded = f"Successfully loaded blitter '{drawing.BLITTER}'"
                (root / role / "stderr.log").write_text(f"dbg: [driver:1] {loaded}\n")
            builds = {role: root / role for role in ("reference", "candidate")}
            save = simulate.ROOT / "migration/saves/padhattan-ridge-1996.sav"
            job = simulate.Job({}, builds, root, 1, {})
            prepared = drawing.prepare(
                dict(scenario, name="draw", save=str(save)), job, {}
            )
            self.assertNotIn("GLOG", simulate.read_save(Path(prepared["save"])))
            (root / "candidate/baseset/opengfx.grf").write_bytes(b"other")
            with self.assertRaisesRegex(RuntimeError, "base graphics differ"):
                drawing.prepare(scenario, job, {})
            header = bytes(18) + (3).to_bytes(4, "little") + (2).to_bytes(4, "little")
            for candidate, equal in ((b"same", True), (b"diff", False)):
                result: dict[str, Any] = dict(differences=[])
                for role, body in (("reference", b"same"), ("candidate", candidate)):
                    image = root / role / "screenshot/drawing.bmp"
                    image.write_bytes(header + body)
                    drawing.check(
                        scenario, dict(dir=root / role), "plain", role, result
                    )
                self.assertEqual(result["plain_image"]["width"], 3)
                self.assertEqual(result["plain_image"]["height"], 2)
                self.assertEqual(not result["differences"], equal)
                self.assertEqual(image.exists(), not equal)
            self.assertEqual(result["differences"][0]["element"], "26")
            # `coverage` hands the one reference run to both roles.
            result = dict(differences=[])
            for role in ("reference", "candidate"):
                run = dict(dir=root / "reference")
                drawing.check(scenario, run, "plain", role, result)
            self.assertEqual(result["differences"], [])
            self.assertFalse((root / "reference/screenshot/drawing.bmp").exists())
            image.unlink()
            with self.assertRaisesRegex(RuntimeError, "candidate wrote screenshots"):
                drawing.check(
                    scenario, dict(dir=root / "candidate"), "plain", "candidate", {}
                )


class GuiTests(unittest.TestCase):
    """The report of the input-driven scenarios, from records written by hand."""

    STEPS = (
        gui.click("list: open the first town", 3, 1),
        gui.unseen(gui.key("list: go right", "right")),
    )
    # The marks of a whole script: loaded, approach, click, key, closed.
    MARKS = ((0, 1), (30, 2), (32, 3), (46, 5), (57, 7))

    def setUp(self) -> None:
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        script = gui.Script("32bpp-simple", self.STEPS, ("CmdPause",))
        patched = patch.dict(gui.SCRIPTS, {"gui-test": script})
        patched.start()
        self.addCleanup(patched.stop)

    def run_recheck_case(
        self,
        roles: dict[str, dict[str, Any]],
        *,
        save_diffs: Callable[[Path, Path, int, object], list[dict[str, Any]]]
        | None = None,
    ) -> tuple[dict[str, Any], list[str]]:
        scenario = cast(
            simulate.Scenario,
            {
                "name": "gui-test",
                "gui": "gui-test",
                "ticks": 0,
                "short_checkpoint": True,
            },
        )
        binaries = {"reference": Path("/ref"), "candidate": Path("/cand")}
        builds = {"reference": Path("/ref-build"), "candidate": Path("/cand-build")}
        calls: list[str] = []
        case_dir = self.root / f"case-{len(list(self.root.iterdir()))}"

        def fake_run(
            _scenario: object,
            _binary: object,
            _build: object,
            folder: Path,
            *_args: object,
            **_kwargs: object,
        ) -> dict[str, Any]:
            calls.append(folder.name)
            spec = roles[folder.name]
            code = spec.get("exit", 0)
            built = self.game(
                str(folder.relative_to(self.root)),
                spec["frames"],
                settings=spec.get("settings", "zoom = 1"),
            )
            built["exit"] = code
            built["seconds"] = 0.25
            built["snapshots"] = [folder / "exit.sav"] if code == 0 else []
            built["stdout"] = spec.get("stdout", "")
            built["trace"] = game_module.trace_lines(built["dir"])
            if "log" in spec:
                built["log"] = spec["log"]
            if code != 0:
                (folder / gui.EXIT_STATUS).write_text(json.dumps({"exit": code}))
            if "sanitizer" in spec:
                built["sanitizer"] = spec["sanitizer"]
            return built

        compare_fn = save_diffs or (lambda *_args: [])
        with (
            patch.object(scenario_runner, "hook_modules", lambda _, h: [gui]),
            patch.object(scenario_runner, "save_moment", return_value=(1, 0, 74)),
            patch.object(scenario_runner, "compare_saves", side_effect=compare_fn),
        ):
            result = scenario_runner.run_scenario(
                scenario,
                binaries,
                builds,
                case_dir,
                20,
                10,
                {},
                game_runner=cast(Any, fake_run),
                prepared=True,
            )
        return cast(dict[str, Any], result), calls

    def test_gui_reference_recheck_recovers_original_frame_flake(self) -> None:
        other = (self.FRAMES[0], (33, 3, {2: [6]}))

        # Passing run: no extra original run is started.
        ok, calls = self.run_recheck_case(
            {"reference": {"frames": self.FRAMES}, "candidate": {"frames": self.FRAMES}}
        )
        self.assertTrue(ok["passed"])
        self.assertEqual(calls, ["reference", "candidate"])
        self.assertEqual(ok["notes"], [])

        # Original flakes in frames alone and candidate matches the second original run.
        recovered, calls = self.run_recheck_case(
            {
                "reference": {"frames": other},
                "candidate": {"frames": self.FRAMES},
                "reference-recheck": {"frames": self.FRAMES},
            }
        )
        self.assertTrue(recovered["passed"])
        self.assertEqual(calls, ["reference", "candidate", "reference-recheck"])
        self.assertEqual(recovered["gui_reference_retries"], 1)
        self.assertIn("src/gfx_layout_icu.cpp:438", recovered["notes"][0])
        from simulation import cli as sim_cli

        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            sim_cli.print_result(
                recovered, cast(Any, SimpleNamespace(pass_count=0, limit=20))
            )
        self.assertIn(
            "note: snapshots: original's own two runs differed", buf.getvalue()
        )

        # Sanitizer findings from the second original run are still preserved.
        from simulation.sanitizers import Findings

        ref_uaf = Findings({"uaf": "AddressSanitizer: heap-use-after-free"})
        with_san, _ = self.run_recheck_case(
            {
                "reference": {"frames": other},
                "candidate": {"frames": self.FRAMES, "sanitizer": Findings()},
                "reference-recheck": {"frames": self.FRAMES, "sanitizer": ref_uaf},
            }
        )
        self.assertTrue(with_san["passed"])
        self.assertEqual(with_san["gui_reference_retries"], 1)
        self.assertEqual(with_san["sanitizer"]["reference_only"], ["uaf"])

    def test_gui_reference_recheck_fails_on_real_or_non_frame_diffs(self) -> None:
        other = (self.FRAMES[0], (33, 3, {2: [6]}))
        third = (self.FRAMES[0], (33, 3, {2: [7]}))

        # Consistent original + differing candidate: fails with no own-two-games note.
        port_bug, calls = self.run_recheck_case(
            {
                "reference": {"frames": self.FRAMES},
                "candidate": {"frames": other},
                "reference-recheck": {"frames": self.FRAMES},
            }
        )
        self.assertFalse(port_bug["passed"])
        self.assertEqual(calls, ["reference", "candidate", "reference-recheck"])
        self.assertNotIn("own two games", " ".join(port_bug["problems"]))

        # Original flakes in frames, but candidate still disagrees with the second run.
        both_differ, _ = self.run_recheck_case(
            {
                "reference": {"frames": other},
                "candidate": {"frames": third},
                "reference-recheck": {"frames": self.FRAMES},
            }
        )
        self.assertFalse(both_differ["passed"])
        self.assertIn(
            "the original's own two games differ in frames",
            both_differ["problems"][-1],
        )

        # Original flakes in configuration: never auto-recovered even if second matches.
        config_flake, _ = self.run_recheck_case(
            {
                "reference": {"frames": self.FRAMES, "settings": "zoom = 2"},
                "candidate": {"frames": self.FRAMES, "settings": "zoom = 1"},
                "reference-recheck": {"frames": self.FRAMES, "settings": "zoom = 1"},
            }
        )
        self.assertFalse(config_flake["passed"])
        self.assertIn(
            "the original's own two games differ in configuration",
            config_flake["problems"][-1],
        )

        # Second original run crashes: fails and never recovers.
        crashed, _ = self.run_recheck_case(
            {
                "reference": {"frames": other},
                "candidate": {"frames": self.FRAMES},
                "reference-recheck": {"frames": self.FRAMES, "exit": 139},
            }
        )
        self.assertFalse(crashed["passed"])
        self.assertEqual(crashed["notes"], [])

    def test_gui_reference_recheck_keeps_initial_save_and_log_diffs(self) -> None:
        other = (self.FRAMES[0], (33, 3, {2: [6]}))

        # Initial reference has a save-state diff even though the rerun matches frames.
        def first_ref_save_diff(
            ref_save: Path, _cand_save: Path, _limit: int, _stats: object
        ) -> list[dict[str, Any]]:
            if ref_save.parent.name == "reference":
                return [
                    {
                        "chunk": "PATS",
                        "element": "0",
                        "field": "economy.found_town",
                        "reference": 0,
                        "candidate": 1,
                    }
                ]
            return []

        save_diverged, _ = self.run_recheck_case(
            {
                "reference": {"frames": other},
                "candidate": {"frames": self.FRAMES},
                "reference-recheck": {"frames": self.FRAMES},
            },
            save_diffs=first_ref_save_diff,
        )
        self.assertFalse(save_diverged["passed"])
        self.assertEqual(save_diverged["differences"][0]["field"], "economy.found_town")

        # Initial reference has a log diff even though the rerun matches frames and log.
        log_diverged, _ = self.run_recheck_case(
            {
                "reference": {"frames": other, "log": ["first ref log"]},
                "candidate": {"frames": self.FRAMES, "log": ["candidate log"]},
                "reference-recheck": {
                    "frames": self.FRAMES,
                    "log": ["candidate log"],
                },
            }
        )
        self.assertFalse(log_diverged["passed"])
        self.assertEqual(log_diverged["differences"][0]["snapshot"], "snapshots/log")

    def game(
        self,
        role: str,
        frames: Sequence[tuple[int, int, dict[int, list[int]]]],
        *,
        marks: Sequence[tuple[int, int]] = MARKS,
        commands: Sequence[str] = ("cmd: 0; 1 (CmdPause)",),
        settings: str = "zoom = 1",
    ) -> dict[str, Any]:
        """A run whose window has 4 by 2 pixels; a frame names its runs by their start."""
        folder = self.root / role
        (folder / "save/autosave").mkdir(parents=True, exist_ok=True)
        entries = [(turn, [gui.STEP, turn, mark]) for turn, mark in marks]
        for turn, mark, runs in frames:
            words = [w for at, run in runs.items() for w in (at, len(run), *run)]
            frame = [gui.FRAME, turn, mark, 4, 2, len(words), *words]
            entries.append((turn, frame))
        entries.sort(key=lambda entry: entry[0])
        (folder / gui.RECORD).write_bytes(
            b"".join(w.to_bytes(4, "little") for _, words in entries for w in words)
        )
        (folder / "save/autosave/commands-out.log").write_text(
            f"[now] load: {folder}\n" + "".join(f"[now] {c}\n" for c in commands)
        )
        (folder / "openttd.cfg").write_text(
            f"[version]\nversion_string = {role}\nversion_number = {role}\n{settings}\n"
        )
        (folder / "exit-status.json").write_text(json.dumps({"exit": 0}))
        loaded = "dbg: [driver:1] Successfully loaded blitter '32bpp-simple'\n"
        (folder / "stderr.log").write_text(loaded)
        return {"dir": folder, "exit": 0, "log": ["the last words"]}

    FRAMES = ((1, 1, {0: [9] * 8}), (33, 3, {2: [5]}))

    def problems(
        self, run: dict[str, Any], hook: str = "check", mode: str = "snapshots"
    ) -> list[str]:
        result: dict[str, Any] = {"problems": []}
        scenario = {"gui": "gui-test"}
        getattr(gui, hook)(scenario, run, mode, run["dir"].name, result)
        return result["problems"]

    def test_equal_games_pass_though_the_build_and_the_folders_differ(self) -> None:
        self.assertEqual(self.problems(self.game("reference", self.FRAMES)), [])
        self.assertEqual(self.problems(self.game("candidate", self.FRAMES)), [])

    def test_a_different_frame_names_its_step_rectangle_and_image(self) -> None:
        self.game("reference", self.FRAMES)
        found = self.problems(
            self.game("candidate", (self.FRAMES[0], (33, 3, {2: [5, 7], 6: [1]})))
        )
        self.assertEqual(len(found), 2)
        self.assertIn(
            'snapshots/frames: step 1 "list: open the first town" (click 3,1), '
            "1 rounds after it began (round 33): 2 pixels differ in x 2-3, y 0-1 -> ",
            found[0],
        )
        self.assertIn("equal in both games: commands, configuration", found[1])
        image = (self.root / "step-1.png").read_bytes()
        width, height = (int.from_bytes(image[i : i + 4], "big") for i in (16, 20))
        self.assertEqual((width, height), (3 * 4 + 2 * 4, 2))
        at = image.index(b"IDAT")
        size = int.from_bytes(image[at - 4 : at], "big")
        row = zlib.decompress(image[at + 4 : at + 4 + size])[1 : 1 + 3 * width]
        colours = [int.from_bytes(row[i : i + 3], "big") for i in range(0, len(row), 3)]
        white, red = 0xFFFFFF, 0xFF0000
        self.assertEqual(colours[:4], [9, 9, 5, 9])
        self.assertEqual(colours[4:12], [white] * 4 + [9, 9, 5, 7])
        self.assertEqual(colours[12:], [white] * 4 + [2, 2, 1, red])

    def test_a_frame_that_is_missing_or_late_is_found(self) -> None:
        self.game("reference", self.FRAMES)
        for frames in (self.FRAMES[:1], (self.FRAMES[0], (35, 3, {2: [5]}))):
            found = self.problems(self.game("candidate", frames))
            self.assertIn("(round 33): 1 pixels differ in x 2-2, y 0-0", found[0])

    def test_commands_and_settings_are_reported_with_what_is_equal(self) -> None:
        self.game("reference", self.FRAMES)
        found = self.problems(
            self.game(
                "candidate",
                self.FRAMES,
                commands=["cmd: 0; 2 (CmdPause)"],
                settings="zoom = 2",
            )
        )
        self.assertEqual(
            found,
            [
                "snapshots/commands: line 1: 'cmd: 0; 1 (CmdPause)' -> "
                "'cmd: 0; 2 (CmdPause)'",
                "snapshots/configuration: line 2: 'openttd.cfg: zoom = 1' -> "
                "'openttd.cfg: zoom = 2'",
                "snapshots: equal in both games: frames, complaints",
            ],
        )

    def test_the_mode_without_a_command_log_claims_nothing_about_commands(self) -> None:
        self.game("reference", self.FRAMES)
        run = self.game("candidate", self.FRAMES, settings="zoom = 2")
        self.assertEqual(
            self.problems(run, mode="plain")[1:],
            ["plain: equal in both games: frames, complaints"],
        )

    def test_what_the_games_say_of_a_newgrf_is_compared(self) -> None:
        runs = [self.game(role, self.FRAMES) for role in ("reference", "candidate")]
        said = "[{}] dbg: [grf:0] Callback 0x15C returned 0x401\n"
        for second, run in enumerate(runs):
            with (run["dir"] / "stderr.log").open("a") as log:
                log.write(said.format(second))
        self.assertEqual(self.problems(runs[1]), [])
        self.game("candidate", self.FRAMES)
        found = self.problems(runs[1])
        self.assertIn("snapshots/complaints: line 1: '[grf:0] Callback", found[0])

    def test_what_the_original_must_write_and_say_is_required(self) -> None:
        run = self.game("reference", self.FRAMES)
        (run["dir"] / "favs.cfg").write_text("[fav_houses]\n1|2\n[fav_objects]\n")
        script = dataclasses.replace(
            gui.SCRIPTS["gui-test"],
            favourites=("objects", "houses"),
            complaints=("0x401",),
        )
        with patch.dict(gui.SCRIPTS, {"gui-test": script}):
            found = self.problems(run)
        self.assertIn("wrote the groups ('houses', 'objects') to favs.cfg", found[0])
        self.assertIn("the original did not say '0x401'", found[1])

    def test_the_games_may_write_their_configuration(self) -> None:
        written: dict[str, Any] = {**gui.scenarios(False)[0]}
        for scenario in (written, {}):
            chosen = {**scenario, "kind": "generate", "seed": 1, "ticks": 1}
            chosen |= {"map_log2": 6, "land_generator": 0, "preload": ""}
            plan = simulate.prepare_game(
                cast(simulate.Scenario, chosen),
                Path("game"),
                self.root,
                self.root / "run",
                1,
            )
            self.assertEqual("-x" in plan["command"], "save_config" not in chosen)

    def test_an_input_that_reaches_nothing_in_the_original_fails(self) -> None:
        # The mouse's own frame, on its way there, is not the click's effect.
        frames = (self.FRAMES[0], (31, 2, {2: [5]}))
        found = self.problems(
            self.game("reference", frames, marks=self.MARKS[:-1], commands=())
        )
        self.assertEqual(len(found), 3)
        self.assertIn(
            'step 1 "list: open the first town" (click 3,1) changed', found[0]
        )
        self.assertIn('ended in step 2 "list: go right" (key right)', found[1])
        self.assertIn("the original sent no CmdPause", found[2])

    def test_a_game_that_stops_is_reported_with_its_step_and_last_screen(self) -> None:
        run = self.game("candidate", self.FRAMES, marks=self.MARKS[:4])
        record = run["dir"] / gui.RECORD
        # The entry being written when the game stopped is cut short.
        record.write_bytes(record.read_bytes()[:-5])
        (found,) = self.problems(run, "failed")
        self.assertIn('candidate ended in step 1 "list: open the first town"', found)
        self.assertIn("its log ends 'the last words'", found)
        self.assertTrue((self.root / "candidate-last.png").is_file())
        # Input comes before the first frame of a round.
        (self.root / "candidate-last.png").unlink()
        start = self.game("candidate", (), marks=self.MARKS[:1])
        (found,) = self.problems(start, "failed")
        self.assertIn('step 0 "the save is loaded" (enter), before it drew', found)
        self.assertIn("its log ends 'the last words'", found)
        self.assertFalse((self.root / "candidate-last.png").exists())
        for remove in (lambda: record.write_bytes(b""), record.unlink):
            remove()
            (found,) = self.problems(run, "failed")
            self.assertIn("candidate ended before it asked for input", found)
            self.assertIn("its log ends 'the last words'", found)
        # The candidate is compared with no original that stopped.
        self.game("reference", self.FRAMES[:1])
        (self.root / "reference/exit-status.json").write_text('{"exit": 1}')
        self.assertEqual(self.problems(self.game("candidate", self.FRAMES)), [])

    def test_the_library_is_loaded_into_the_game_alone(self) -> None:
        launcher = simulate.ROOT / "tools/simulation/game_launcher.py"
        code = "import os; print(os.environ.get('LD_PRELOAD'), 'OPENTTD_HARNESS_PRELOAD' in os.environ)"
        for library in ("", "/none.so"):
            env = {**os.environ, "OPENTTD_HARNESS_PRELOAD": library}
            env.pop("LD_PRELOAD", None)
            ran = subprocess.run(
                [sys.executable, str(launcher), sys.executable, "-c", code],
                env=env,
                capture_output=True,
                text=True,
                check=True,
            )
            self.assertEqual(ran.stdout.split(), [library or "None", "False"])
            self.assertEqual("/none.so" in ran.stderr, bool(library))


class LoadErrorTests(unittest.TestCase):
    def test_a_stream_only_one_game_accepts_is_a_recorded_departure(self) -> None:
        """Neither game's save or recovery is read: there is no pair to compare."""
        from simulation import load_errors

        stream = load_errors.Stream("odd", Path("odd.sav"), lambda data: data)
        for loads in (("rejected: x", "loaded"), ("loaded", "rejected: x")):
            by_role = dict(zip(simulate.ROLES, loads, strict=True))
            with (
                self.subTest(loads=loads),
                tempfile.TemporaryDirectory() as directory,
                patch.object(load_errors, "uncompressed", return_value=b"save"),
                patch.object(load_errors, "load_check", return_value=("ok", "")),
                patch.object(
                    load_errors,
                    "load",
                    side_effect=lambda game, *_: {"role": game, "log": []},
                ),
                patch.object(
                    load_errors,
                    "load_outcome",
                    side_effect=lambda run, by_role=by_role: by_role[run["role"]],
                ),
                patch.object(load_errors, "accepted", side_effect=AssertionError),
                patch.object(load_errors, "recovered", side_effect=AssertionError),
            ):
                games = cast(Any, {role: role for role in simulate.ROLES})
                original, problems = load_errors.run_stream(
                    stream, games, Path(directory)
                )
            self.assertEqual(original.load, loads[0])
            self.assertIn(loads[1], problems[0])


class ValgrindTests(unittest.TestCase):
    def test_a_missing_valgrind_or_tool_is_named(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            host = root / "bin/valgrind"
            with patch.object(migration, "COMMON_LOCAL", root / "local"):
                for found, reason in (
                    (None, "valgrind is not installed"),
                    (str(host), "has no Callgrind tool"),
                ):
                    with (
                        patch.object(ir.shutil, "which", return_value=found),
                        self.assertRaisesRegex(RuntimeError, reason),
                    ):
                        ir.select_valgrind({})
                (root / "lib/valgrind").mkdir(parents=True)
                (root / "lib/valgrind/callgrind-amd64-linux").touch()
                env: dict[str, str] = {}
                with patch.object(ir.shutil, "which", return_value=str(host)):
                    self.assertEqual(ir.select_valgrind(env), host)
                self.assertEqual(env["VALGRIND_LIB"], str(root / "lib/valgrind"))


class PlatformSubsetTests(unittest.TestCase):
    def test_generation_requires_no_jobs_before_and_after_initialization(self) -> None:
        for recalc_time, jobs in (
            (0, {}),
            (18000, {}),
            (18000, {0: {"join_date": 999999}}),
        ):
            with (
                self.subTest(recalc_time=recalc_time, jobs=jobs),
                patch.object(platform_subset.core, "read_save", return_value={}),
                patch.object(
                    platform_subset.core,
                    "rows",
                    side_effect=lambda _state, chunk, recalc_time=recalc_time, jobs=jobs: (
                        {
                            "PATS": {0: {"linkgraph.recalc_time": recalc_time}},
                            "DATE": {0: {"economy_date": 0}},
                            "LGRJ": jobs,
                        }[chunk]
                    ),
                ),
            ):
                case = cast(
                    platform_subset.Scenario, {"kind": "generate", "ticks": 56388}
                )
                run = cast(simulate.Run, {"snapshots": [Path("checkpoint.sav")]})
                if jobs:
                    with self.assertRaisesRegex(ValueError, "unexpectedly has"):
                        platform_subset.check_no_join(case, run)
                else:
                    platform_subset.check_no_join(case, run)

    def test_prepared_inputs_are_identical_and_reject_a_due_join(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            first = platform_subset.scenarios(root / "one")
            second = platform_subset.scenarios(root / "two")
            for a, b in zip(first, second, strict=True):
                self.assertEqual(a["ticks"], 56388)
                self.assertEqual(a["settings"]["gui"]["threaded_saves"], "false")
                if a["kind"] != "save":
                    continue
                source = Path(a["save"])
                self.assertEqual(source.read_bytes(), Path(b["save"]).read_bytes())
                platform_subset.check_no_join(
                    a, cast(simulate.Run, {"snapshots": [source]})
                )
                jobs = simulate.rows(source, "LGRJ")
                target = root / "due.sav"
                simulate.patch(
                    source,
                    target,
                    {"LGRJ": {next(iter(jobs)): {"join_date": a["platform_end_date"]}}},
                )
                with self.assertRaisesRegex(ValueError, "join due"):
                    platform_subset.check_no_join(
                        a, cast(simulate.Run, {"snapshots": [target]})
                    )

    def test_stored_capture_requires_every_record_and_snapshot(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            value = platform_subset.identity()
            for name in platform_subset.NAMES:
                for mode, _ in platform_subset.MODES:
                    key = f"{name}/{mode}"
                    folder = root / "captures" / key
                    (folder / "save/autosave").mkdir(parents=True)
                    (folder / "stdout.log").write_bytes(b"")
                    (folder / "stderr.log").write_bytes(b"")
                    (folder / "save/autosave/exit.sav").write_bytes(b"snapshot")
                    value["captures"][key] = {
                        "exit": 0,
                        "seconds": 1.0,
                        "command": [],
                        "snapshots": ["exit.sav"],
                    }
            manifest = root / "bundle.json"
            manifest.write_text(json.dumps(value))
            self.assertEqual(platform_subset.load_bundle(root), value)
            first = next(iter(value["captures"]))
            (root / "captures" / first / "save/autosave/exit.sav").unlink()
            with self.assertRaisesRegex(ValueError, "Missing or failed"):
                platform_subset.load_bundle(root)
            value["captures"].pop(first)
            manifest.write_text(json.dumps(value))
            with self.assertRaisesRegex(ValueError, "omitted"):
                platform_subset.load_bundle(root)


def community_package(archive: bytes, name: str = "fixture") -> community_ai.Package:
    return community_ai.Package(
        name=name,
        version="1",
        kind="newgrf",
        uid="12345678",
        md5="1" * 32,
        sha256=hashlib.sha256(archive).hexdigest(),
        license="test",
        file=f"12345678-{name}-1.tar.gz",
    )


class CommunityInputTests(unittest.TestCase):
    def test_download_and_cached_archive_hashes_are_required(self) -> None:
        payload = gzip.compress(b"pinned package bytes")
        package = community_package(payload)
        self.assertEqual(
            package.url,
            f"https://bananas-cdn.openttd.org/newgrf/12345678/{'1' * 32}/{package.file}",
        )
        with tempfile.TemporaryDirectory() as directory:
            cache = Path(directory) / "community"
            archive = cache / "newgrf" / package.file
            with patch.object(community_ai, "CACHE", cache):
                with (
                    patch.object(
                        downloads, "download", lambda _, path: path.write_bytes(b"bad")
                    ),
                    self.assertRaisesRegex(RuntimeError, "download hash mismatch"),
                ):
                    community_ai.fetch([package])
                self.assertFalse(archive.exists())
                with patch.object(
                    downloads,
                    "download",
                    side_effect=lambda _, path: path.write_bytes(payload),
                ) as curl:
                    for _ in range(2):
                        (tar,) = community_ai.fetch([package]).values()
                    self.assertEqual(tar.read_bytes(), b"pinned package bytes")
                    self.assertEqual(curl.call_count, 1)
                    archive.write_bytes(b"corrupt")
                    with self.assertRaisesRegex(
                        RuntimeError, "cached input hash mismatch"
                    ):
                        community_ai.fetch([package])

    def test_installed_archives_stay_out_of_the_evidence(self) -> None:
        import ci_native

        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            tar = root / "fixture.tar"
            tar.write_bytes(b"third-party input")
            package = community_package(b"")
            run = root / ".local/simulation/run/world/plain/reference"
            run.mkdir(parents=True)
            with (
                patch.object(community_ai, "fetch", return_value={package: tar}),
                patch.object(community_ai, "packages", return_value=(package,)),
            ):
                community_ai.install([package.name], run)
            self.assertEqual(len(list(run.rglob("*.tar"))), 4)
            (run / "stderr.log").write_text("scenario failed")
            (run / "exit.sav").write_bytes(b"save metadata")
            (run / "step-3.png").write_bytes(b"both games' screens")
            evidence = root / "evidence"
            with patch.object(ci_native, "ROOT", root):
                ci_native.collect_evidence(evidence)
            self.assertEqual(
                sorted(p.name for p in evidence.rglob("*") if p.is_file()),
                ["exit.sav", "stderr.log", "step-3.png"],
            )

    def test_game_library_folder_and_duplicate_non_library_rejection(self) -> None:
        self.assertEqual(community_ai.SCRIPT_FOLDERS["game-library"], "game/library")
        lib_v1 = replace(
            community_package(b"v1", "SharedLib"),
            kind="game-library",
            version="1",
            file="1-v1.tar.gz",
        )
        lib_v2 = replace(
            community_package(b"v2", "SharedLib"),
            kind="game-library",
            version="2",
            file="1-v2.tar.gz",
        )
        ai_a = replace(
            community_package(b"a", "Bot"), kind="ai", version="1", file="2-a.tar.gz"
        )
        ai_dup = replace(
            community_package(b"b", "Bot"), kind="ai", version="2", file="2-b.tar.gz"
        )
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            tars = {}
            for pkg in (lib_v1, lib_v2, ai_a):
                t = root / pkg.tar
                t.write_bytes(b"tar")
                tars[pkg] = t
            run = root / "run"
            run.mkdir()
            with (
                patch.object(
                    community_ai, "packages", return_value=(lib_v1, lib_v2, ai_a)
                ),
                patch.object(community_ai, "fetch", return_value=tars),
            ):
                self.assertEqual(community_ai.named(["Bot"]), [ai_a, lib_v1, lib_v2])
                community_ai.install(["Bot"], run)
            self.assertTrue((run / "ai" / ai_a.tar).is_file())
            self.assertTrue((run / "game/library" / lib_v1.tar).is_file())
            self.assertTrue((run / "game/library" / lib_v2.tar).is_file())
        with (
            patch.object(community_ai, "packages", return_value=(ai_a, ai_dup)),
            self.assertRaisesRegex(
                ValueError, "duplicate non-library package name: Bot"
            ),
        ):
            community_ai.named(["Bot"])


class LedgerTests(unittest.TestCase):
    """The owner's save of 2000 holds income, deliveries, moving vehicles and a won
    subsidy; the one of 2006 continues the same game."""

    SAVES = tuple(
        simulate.ROOT / f"migration/saves/padhattan-ridge-{year}.sav"
        for year in (2000, 2006)
    )

    def test_what_the_input_already_holds_is_no_event(self) -> None:
        self.assertEqual(ledger.ledger([self.SAVES[0]] * 3, [], []), {})

    def test_what_happens_between_two_saves_is_counted(self) -> None:
        happened = ledger.ledger(
            self.SAVES,
            [
                "cmd: 000b1d9c; 00; 02; 00000001; 00000000; AABB (CmdBuildVehicle)",
                "cmd: 000b1d9c; 00; 02; 00000001; 00000000; AABB (CmdPlaceSign)",
                "cmdf: 000b1d9c; 00; 02; 00000001; 00000000; AABB (CmdBuildVehicle)",
            ],
            ["dbg: [script:2] [0] [P] WORLD road ok", "[P] WORLD rail failed: no site"],
        )
        self.assertEqual(happened["command/2/BuildVehicle"], 1)
        self.assertEqual(happened["action_command/2/BuildVehicle"], 1)
        self.assertEqual(happened["command/2/PlaceSign"], 1)
        self.assertNotIn("action_command/2/PlaceSign", happened)
        self.assertEqual(happened["work/road"], 1)
        self.assertNotIn("work/rail", happened)
        for event in ("moved/0/ship", "moved/helicopter", "called/roadveh"):
            self.assertGreater(happened[event], 0, event)
        self.assertGreater(happened["days"], 5 * 365)

    def test_ledger_delta_accounting(self) -> None:
        def make_state(**overrides: object) -> ledger.State:
            base: dict[str, object] = {
                "vehicles": [],
                "companies": {},
                "towns": {},
                "industries": {},
                "stations": {},
                "subsidies": {},
                "jobs": set(),
                "shares": {},
                "day": 730485,
                "quarter": (2000, 0),
                "railtypes": ["RAIL"],
                "tile_types": {"raw": bytes(16)},
                "scripts": {},
            }
            state = SimpleNamespace(**(base | overrides))
            state.railtype = lambda _tile: "RAIL"
            return cast(ledger.State, state)

        def truck(x: int, bd: int, serviced: int) -> dict[str, int]:
            return {
                "type": 1,
                "roadveh[0]/common[0]/subtype": ledger.FRONT,
                "roadveh[0]/common[0]/vehstatus": 0,
                "roadveh[0]/common[0]/owner": 0,
                "roadveh[0]/common[0]/x_pos": x,
                "roadveh[0]/common[0]/y_pos": 0,
                "roadveh[0]/common[0]/tile": 0,
                "roadveh[0]/common[0]/breakdowns_since_last_service": bd,
                "roadveh[0]/common[0]/date_of_last_service": serviced,
                "roadveh[0]/common[0]/last_station_visited": 0,
            }

        # StationFacility bitmask constants from src/station_type.h.
        train_bit, bus_stop, ghost_bit, waypoint_bit = 1 << 0, 1 << 2, 1 << 6, 1 << 7
        old = make_state(
            vehicles=[
                (1, truck(10, bd=2, serviced=100)),
                (2, truck(20, bd=1, serviced=100)),
                (3, truck(30, bd=3, serviced=100)),
            ],
            shares={1: -50, 2: 0, 3: 10},
            stations={1: {"facilities": bus_stop}},
            subsidies={
                0: {
                    "cargo_type": 0,
                    "src_type": 0,
                    "src": 1,
                    "dst_type": 0,
                    "dst": 2,
                    "awarded": ledger.NOBODY,
                }
            },
            companies={
                0: {
                    "cur_economy[0]/delivered_cargo": (100,),
                    "cur_economy[0]/income": 1000,
                    "old_economy[0]/delivered_cargo": (100,),
                    "old_economy[0]/income": 1000,
                }
            },
            quarter=(2000, 0),
        )
        new = make_state(
            vehicles=[
                (1, truck(11, bd=2, serviced=100)),  # pre-existing unchanged
                (2, truck(21, bd=2, serviced=100)),  # new breakdown
                (3, truck(31, bd=1, serviced=120)),  # serviced, then broke down
            ],
            shares={1: 0, 2: 25, 3: 10},  # -50->0 ignored, 0->25 counted
            stations={
                1: {"facilities": bus_stop},
                2: {"facilities": 0},  # demolished empty ghost station ignored
                3: {"facilities": ghost_bit},  # STATION_FACILITY_GHOST ignored
                4: {"facilities": waypoint_bit | train_bit},  # rail waypoint ignored
                5: {"facilities": bus_stop},  # real new station counted
            },
            subsidies={
                0: {
                    "cargo_type": 0,
                    "src_type": 0,
                    "src": 1,
                    "dst_type": 0,
                    "dst": 2,
                    "awarded": 0,
                },
                # Newer unawarded duplicate on the same route must not hide slot 0.
                1: {
                    "cargo_type": 0,
                    "src_type": 0,
                    "src": 1,
                    "dst_type": 0,
                    "dst": 2,
                    "awarded": ledger.NOBODY,
                },
            },
            companies={
                0: {
                    "cur_economy[0]/delivered_cargo": (50,),
                    "cur_economy[0]/income": 500,
                    # Identical to old.old_economy[0]; quarter change still detected,
                    # and closed < cur clamps at 0 instead of going negative.
                    "old_economy[0]/delivered_cargo": (100,),
                    "old_economy[0]/income": 1000,
                }
            },
            quarter=(2000, 1),
        )
        events: ledger.Counter[str] = ledger.Counter()
        seen: dict[str, set[Any]] = ledger.defaultdict(set)
        ledger.step(events, seen, old, new)
        self.assertEqual(seen["broken_down/roadveh"], {2, 3})
        self.assertEqual(events["transferred"], 1)
        self.assertEqual(events["station_built"], 1)
        self.assertEqual(len(seen["subsidy_won"]), 1)
        self.assertEqual(len(seen["subsidy_offered"]), 1)
        self.assertEqual(events["delivered/0/0"], 50)
        self.assertEqual(events["income/0"], 500)
        # Quarter-close clamp: old cur_economy > closed old_economy must not subtract.
        clamped_cargo, clamped_income = ledger.delivered(
            {"cur_economy[0]/delivered_cargo": (80,), "cur_economy[0]/income": 400},
            {
                "cur_economy[0]/delivered_cargo": (10,),
                "cur_economy[0]/income": 50,
                "old_economy[0]/delivered_cargo": (60,),
                "old_economy[0]/income": 300,
            },
            turned=True,
        )
        self.assertEqual(dict(clamped_cargo), {0: 10})
        self.assertEqual(clamped_income, 50)
        self.assertEqual(ledger.economy_quarter(360 * 10 + 89, wallclock=True), (10, 0))
        self.assertEqual(ledger.economy_quarter(360 * 10 + 90, wallclock=True), (10, 1))
        self.assertEqual(
            ledger.economy_quarter(datetime.date(2000, 3, 31).toordinal() + 365, False),
            (2000, 0),
        )
        self.assertEqual(
            ledger.economy_quarter(datetime.date(2000, 4, 1).toordinal() + 365, False),
            (2000, 1),
        )

    def test_action_commands_allowlist_on_captured_traces(self) -> None:
        """Verbatim OpenTTD 15.3 `commands-out.log` lines from `world-everything` and
        `world-busy-grown`: gameplay-mutating commands count in `action_command/*`,
        while cosmetic/bookkeeping/UI commands remain in `command/*` only."""
        cosmetic = [
            "cmd: 000b383e; 14; 00; 0000003c; 00000000; 840500002336352055686C20436F616C20547275636B00 (CmdRenameVehicle)",
            "cmd: 000b65aa; 02; 00; 0000003e; 00000000; 4F6E65206F662045766572797468696E6700 (CmdRenameCompany)",
            "cmd: 000b65aa; 03; 00; 0000003f; 00000000; 412E2054657374657200 (CmdRenamePresident)",
            "cmd: 000b3838; 44; 03; 00000038; 00000000; 02204E000000000000 (CmdDecreaseLoan)",
            "cmd: 000b383e; 03; 12; 0000004f; 00000000; 1500EE808033351EEE8080311EEE8080371EEE8082311EEE8080361EEE8082341EEE808033611EEE80831EEE808033631EEE808031391EEE808261313500 (CmdTownSetText)",
            "cmd: 000b383e; 2f; 12; 00000061; 00000000; 0500EE808031641EEE80823500 (CmdSetGoalProgress)",
            "cmd: 000b3838; 06; 12; 0000008f; 00000000; 0000A907000000000000EE808032381EEE808237613900 (CmdUpdateLeagueTableElementScore)",
        ]
        gameplay = [
            "cmd: 000b3839; 22; 03; 00000018; 00000000; 4A5000004A510000000100000101 (CmdBuildLongRoad)",
            "cmd: 000b65ad; 34; 00; 00000022; 00000000; 642D00006A010100FFFFFFFF (CmdBuildVehicle)",
            "cmd: 000b65ad; 35; 00; 0000002e; 00000000; 080000000021000C00FE00000000FFFF (CmdInsertOrder)",
            "cmd: 000b3838; 20; 03; 00000025; 00000000; 2A0400000000000000000000 (CmdSendVehicleToDepot)",
            "cmd: 000b3838; 18; 03; 00000023; 00000000; C10400000000FFFFFFFF (CmdSellVehicle)",
            "cmd: 000b383e; 0c; 00; 00000077; 00000000; BE0400003806000001 (CmdCloneVehicle)",
            "cmd: 000b383e; 02; 12; 0000004d; 00000000; 1500FFFF (CmdTownGrowthRate)",
            "cmd: 000b383e; 15; 12; 00000050; 00000000; 0C000100000003 (CmdExpandTown)",
            "cmd: 000b65e7; 36; 12; 00000031; 00000000; 330005 (CmdIndustrySetFlags)",
        ]
        failed = [
            "cmdf: 000b65ac; 17; 00; 00000018; 00000000; 481E0000481C0000000100010001 (CmdBuildLongRoad)",
            "cmdf: 000b65bf; 12; 00; 00000076; 00000000; FDFF1900FFFF00 (CmdSetAutoReplace)",
        ]
        found = ledger.commands([*cosmetic, *gameplay, *failed])
        for key in (
            "command/0/RenameVehicle",
            "command/0/RenameCompany",
            "command/0/RenamePresident",
            "command/3/DecreaseLoan",
            "command/18/TownSetText",
            "command/18/SetGoalProgress",
            "command/18/UpdateLeagueTableElementScore",
        ):
            self.assertEqual(found[key], 1, key)
        actions = {k: v for k, v in found.items() if k.startswith("action_command/")}
        self.assertEqual(
            actions,
            {
                "action_command/3/BuildLongRoad": 1,
                "action_command/0/BuildVehicle": 1,
                "action_command/0/InsertOrder": 1,
                "action_command/3/SendVehicleToDepot": 1,
                "action_command/3/SellVehicle": 1,
                "action_command/0/CloneVehicle": 1,
                "action_command/18/TownGrowthRate": 1,
                "action_command/18/ExpandTown": 1,
                "action_command/18/IndustrySetFlags": 1,
            },
        )
        self.assertNotIn("command/0/BuildLongRoad", found)
        self.assertNotIn("command/0/SetAutoReplace", found)

    def test_ledger_orders_periodic_and_monthly_snapshots_chronologically(self) -> None:
        """Periodic desync dumps (`dmp_cmds_<hex>_<hex>.sav`) sort before monthly saves
        (`dmp_cmds_month_<NNN>.sav`) by filename; ledger must order by saved game moment."""
        chronological = [
            simulate.ROOT / f"migration/saves/padhattan-ridge-{year}.sav"
            for year in (2000, 2006, 2016)
        ]
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            periodic_later = root / "dmp_cmds_000b3158_000005c8.sav"
            monthly_earlier = root / "dmp_cmds_month_002.sav"
            exit_last = root / "exit.sav"
            shutil.copy(chronological[1], periodic_later)
            shutil.copy(chronological[0], monthly_earlier)
            shutil.copy(chronological[2], exit_last)
            by_filename = [*sorted(root.glob("dmp_cmds_*.sav")), exit_last]
            self.assertEqual(
                [p.name for p in by_filename],
                [
                    "dmp_cmds_000b3158_000005c8.sav",
                    "dmp_cmds_month_002.sav",
                    "exit.sav",
                ],
            )
            self.assertEqual(
                ledger.ledger(by_filename, [], []),
                ledger.ledger(chronological, [], []),
            )

    def test_a_broken_promise_is_named(self) -> None:
        promises = {"moved/*/train": 3, "subsidy_won": 1}
        happened = {"moved/0/train": 1, "moved/1/train": 2, "moved/1/ship": 9}
        self.assertEqual(
            worlds.broken(promises, happened), ["promised 1 subsidy_won, had 0"]
        )


class WorldTests(unittest.TestCase):
    """What `worlds.check` asks of the original besides its promises."""

    SAVE = worlds.grown_save("busy-grown")

    def test_every_month_up_to_the_exit_save_needs_its_save(self) -> None:
        date = worlds.calendar(simulate.save_moment(self.SAVE)[0])
        start = datetime.date(date.year - 1, 12, 31)
        names = [f"dmp_cmds_month_{month:03}.sav" for month in range(2, date.month + 2)]
        with tempfile.TemporaryDirectory() as directory:
            exit_save = Path(directory) / "exit.sav"
            shutil.copy(self.SAVE, exit_save)
            saves = [Path(directory) / name for name in names]
            self.assertEqual(worlds.unsaved(start, [*saves, exit_save]), [])
            self.assertEqual(
                worlds.unsaved(start, [*saves[:-1], exit_save]),
                [f"no monthly save {names[-1]}"],
            )
            self.assertTrue(worlds.unsaved(start, [exit_save]))
        self.assertEqual(worlds.unsaved(start, []), ["no snapshots saved"])

    def test_install_generates_autoexec_game_start_and_soak_month_scripts(
        self,
    ) -> None:
        soak = worlds.scenarios(soak=True)
        self.assertEqual(len(soak), len(worlds.WORLDS))
        for item in soak:
            name = item["world"]
            world = worlds.WORLDS[name]
            start = (
                worlds.calendar(simulate.save_moment(Path(item["save"]))[0])
                if "save" in item
                else datetime.date(world.start, 1, 1)
            )
            end = start + datetime.timedelta(
                days=item["ticks"] // simulate.TICKS_PER_DAY
            )
            months = 12 * (end.year - start.year) + end.month - start.month
            with (
                self.subTest(world=name),
                tempfile.TemporaryDirectory() as directory,
                patch.object(worlds, "install_content"),
            ):
                run_dir = Path(directory)
                worlds.install(item, run_dir)
                self.assertIn(
                    "console.log", (run_dir / "scripts/autoexec.scr").read_text()
                )
                self.assertIn(
                    "exec month-001.scr",
                    (run_dir / "scripts/game_start.scr").read_text(),
                )
                scripts = {p.name for p in run_dir.glob("month-*.scr")}
                for month in range(1, months + 2):
                    self.assertIn(f"month-{month:03}.scr", scripts)
                saves = [
                    run_dir / f"dmp_cmds_month_{month:03}.sav"
                    for month in range(2, months + 2)
                ]
                exit_save = run_dir / "exit.sav"
                with patch.object(
                    simulate,
                    "save_moment",
                    return_value=(end.toordinal() + 365, 0, 0),
                ):
                    self.assertEqual(worlds.unsaved(start, [*saves, exit_save]), [])

    def test_a_world_without_its_command_log_fails_in_both_modes(self) -> None:
        scenario = {"world": "busy-grown", "save": str(self.SAVE)}
        with tempfile.TemporaryDirectory() as directory:
            exit_save = Path(directory) / "exit.sav"
            shutil.copy(self.SAVE, exit_save)
            for mode in ("snapshots", "plain"):
                run = cast(Any, {"snapshots": [exit_save], "trace": [], "log": []})
                result = cast(Any, {"problems": [], "findings": {}})
                worlds.check(scenario, run, mode, "reference", result)
                self.assertIn(f"{mode}: no command log", result["problems"])

    def test_snapshots_mode_enforces_checked_promises(self) -> None:
        scenario = {"world": "everything-modern"}
        for happened, expect_missing in (
            ({"work/crossing": 1}, True),
            (dict(worlds.WORLDS["everything-modern"].checked_promises), False),
        ):
            with (
                self.subTest(expect_missing=expect_missing),
                tempfile.TemporaryDirectory() as directory,
                patch.object(worlds, "newgrf_problems", return_value=[]),
                patch.object(worlds, "unsaved", return_value=[]),
                patch.object(worlds, "ledger", return_value=happened),
            ):
                run = cast(
                    Any,
                    {
                        "dir": Path(directory),
                        "snapshots": [self.SAVE],
                        "trace": ["cmd: 0"],
                        "log": [],
                    },
                )
                result = cast(Any, {"problems": [], "stats": simulate.empty_stats()})
                worlds.check(scenario, run, "snapshots", "reference", result)
                if expect_missing:
                    self.assertIn("promised 1 work/convert, had 0", result["problems"])
                    self.assertIn("promised 1 work/replace, had 0", result["problems"])
                    self.assertIn("promised 1 work/restart, had 0", result["problems"])
                else:
                    self.assertEqual(result["problems"], [])

    def test_candidate_role_checks_console_and_newgrf_health_without_promises(
        self,
    ) -> None:
        """Candidate-only console/script/NewGRF errors must fail `worlds.check`, while
        ledger promises and trace presence stay on the reference role."""
        scenario = {"world": "busy-grown", "save": str(self.SAVE)}
        for mode in ("snapshots", "plain"):
            with (
                self.subTest(mode=mode),
                tempfile.TemporaryDirectory() as directory,
            ):
                run_dir = Path(directory)
                (run_dir / "scripts").mkdir()
                (run_dir / "scripts/autoexec.scr").write_text('script "console.log"\n')
                run = cast(
                    Any,
                    {"dir": run_dir, "snapshots": [self.SAVE], "trace": [], "log": []},
                )
                # Missing console.log fails candidate.
                missing = cast(Any, {"problems": [], "stats": simulate.empty_stats()})
                worlds.check(scenario, run, mode, "candidate", missing)
                self.assertEqual(
                    missing["problems"],
                    [f"{mode}: candidate: no console log written by autoexec.scr"],
                )
                # Clean console.log passes candidate even with empty trace/no ledger promises.
                (run_dir / "console.log").write_text(
                    "Console log output started to '<run>/console.log'.\n"
                    "Console log file closed.\n"
                )
                clean = cast(Any, {"problems": [], "stats": simulate.empty_stats()})
                worlds.check(scenario, run, mode, "candidate", clean)
                self.assertEqual(clean["problems"], [])
                # Candidate-only console AI + fatal NewGRF errors are both caught.
                (run_dir / "console.log").write_text(
                    "Console log output started to '<run>/console.log'.\n"
                    "Failed to load the specified AI.\n"
                    'The NewGRF "Interpreter fixture" has returned a fatal error: '
                    "fatal-fixture.tar/fatal-fixture/error-fatal-valid.grf is designed to be used with TestSwitch\n"
                    "Console log file closed.\n"
                )
                bad = cast(Any, {"problems": [], "stats": simulate.empty_stats()})
                worlds.check(scenario, run, mode, "candidate", bad)
                self.assertEqual(
                    bad["problems"][0],
                    f"{mode}: candidate: script failed: Failed to load the specified AI.",
                )
                self.assertIn(
                    f"{mode}: candidate: newgrf error: ",
                    bad["problems"][1],
                )

    def test_a_replaced_script_or_work_failure_is_a_death(self) -> None:
        # Real OpenTTD 15.3 log lines: `world-busy-grown` without its scripts, and a
        # `WorldTycoon` work failure line.
        for bad in (
            "dbg: [script:0] The savegame has an AI by the name 'SqualoAI', version 15 which is no longer available.",
            "dbg: [script:2] [0] [P] WORLD advertise failed: advertise (ERR_PRECONDITION_FAILED)",
        ):
            with self.subTest(line=bad):
                run = cast(Any, {"log": ["dbg: [script:4] [0] [I] going on", bad]})
                self.assertEqual(worlds.deaths(run), [f"script failed: {bad}"])
        ok = cast(Any, {"log": ["dbg: [script:2] [0] [P] WORLD advertise ok"]})
        self.assertEqual(worlds.deaths(ok), [])

    def test_ngrf_health_check_and_captured_console_errors(self) -> None:
        """Committed saves and verbatim OpenTTD 15.3 (14ec60f248) console.log from a
        1-tick run with an Action B fatal GRF and `start_ai "MissingTestAI"`."""
        captured_console = (
            "Console log output started to '<run>/console.log'.\n"
            "Failed to load the specified AI.\n"
            'The NewGRF "Interpreter fixture" has returned a fatal error: '
            "fatal-fixture.tar/fatal-fixture/error-fatal-valid.grf is designed to be used with TestSwitch\n"
            "Console log file closed.\n"
        )
        busy = worlds.WORLDS["busy-grown"]
        modern = worlds.WORLDS["modern-grown"]
        self.assertEqual(
            worlds.newgrf_problems(
                busy, cast(Any, {"log": [], "snapshots": [self.SAVE]})
            ),
            [],
        )
        self.assertEqual(
            worlds.newgrf_problems(
                modern,
                cast(
                    Any, {"log": [], "snapshots": [worlds.grown_save("modern-grown")]}
                ),
            ),
            [],
        )
        # busy-grown has zero NGRF entries, so it must fail modern-grown's 10-GRF check.
        wrong = worlds.newgrf_problems(
            modern, cast(Any, {"log": [], "snapshots": [self.SAVE]})
        )
        self.assertEqual(len(wrong), 1)
        self.assertIn("differ from expected", wrong[0])
        with tempfile.TemporaryDirectory() as directory:
            run_dir = Path(directory)
            (run_dir / "scripts").mkdir()
            (run_dir / "scripts/autoexec.scr").write_text('script "console.log"\n')
            run = cast(Any, {"dir": run_dir, "log": [], "snapshots": [self.SAVE]})
            self.assertEqual(
                worlds.console_problems(run),
                ["no console log written by autoexec.scr"],
            )
            self.assertEqual(worlds.deaths(run), [])
            self.assertEqual(worlds.newgrf_problems(busy, run), [])
            (run_dir / "console.log").write_text(captured_console)
            self.assertEqual(worlds.console_problems(run), [])
            self.assertEqual(
                worlds.deaths(run),
                ["script failed: Failed to load the specified AI."],
            )
            (grf_err,) = worlds.newgrf_problems(busy, run)
            self.assertIn("has returned a fatal error:", grf_err)

    def test_live_openttd_console_capture_detects_fatal_grf_and_missing_ai(
        self,
    ) -> None:
        """Run the pinned OpenTTD 15.3 binary in a temp dir (no committed synthetic
        save) and verify autoexec.scr console capture catches console-only errors."""
        binary = migration.REFERENCE_BUILD.resolve() / "openttd"
        if not binary.is_file():
            self.skipTest("the reference build is absent")
        grf_bytes = newgrf_loading.grf(
            [
                newgrf_loading.info(b"FT01"),
                bytes((0x0B, 0x03, 0x7F, 0x02)) + b"TestSwitch\x00",
            ],
            2,
        )
        pinned = community_ai.Package(
            name="Fatal Fixture",
            version="1",
            kind="newgrf",
            uid="46543031",
            md5=newgrf_drawing.md5sum(grf_bytes).hex(),
            sha256="0" * 64,
            license="GPL v2",
            file="fatal-fixture.tar.gz",
            grf="fatal-fixture/error-fatal-valid.grf",
        )
        fixture_world = worlds.World(
            climate="temperate",
            start=1950,
            seed=1,
            months=1,
            ai={"MissingTestAI": ""},
            newgrf={"Fatal Fixture": ""},
        )
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            tar_path = root / "fatal-fixture.tar"
            with tarfile.open(tar_path, "w") as tf:
                info = tarfile.TarInfo("fatal-fixture/error-fatal-valid.grf")
                info.size = len(grf_bytes)
                tf.addfile(info, io.BytesIO(grf_bytes))
            with (
                patch.object(
                    community_ai,
                    "packages",
                    return_value=(*community_ai.packages(), pinned),
                ),
                patch.object(community_ai, "named", return_value=[pinned]),
                patch.object(community_ai, "fetch", return_value={pinned: tar_path}),
            ):
                sc = worlds.scenario("fatal-test", fixture_world, 1)
                sc["ticks"] = 1
                sc["content"] = ["Fatal Fixture"]
                run_dir = root / "run"
                plan = simulate.prepare_game(
                    sc,
                    binary,
                    binary.parent,
                    run_dir,
                    60,
                    migration.environment(),
                    False,
                )
                worlds.install(sc, plan["dir"])
                live = simulate.read_game(simulate.execute_game(plan))
                self.assertEqual(live["exit"], 0)
                self.assertEqual(live["log"], [])
                self.assertEqual(worlds.console_problems(live), [])
                self.assertEqual(
                    worlds.deaths(live),
                    ["script failed: Failed to load the specified AI."],
                )
                (live_grf,) = worlds.newgrf_problems(fixture_world, live)
                self.assertIn("has returned a fatal error:", live_grf)
                self.assertIn("error-fatal-valid.grf", live_grf)
                # Removing console.log proves NGRF + stderr alone missed both errors.
                (run_dir / "console.log").unlink()
                self.assertEqual(
                    worlds.console_problems(live),
                    ["no console log written by autoexec.scr"],
                )
                self.assertEqual(worlds.deaths(live), [])
                self.assertEqual(worlds.newgrf_problems(fixture_world, live), [])

    def test_ingredients_include_order_grf_member_and_own_scripts(self) -> None:
        world = worlds.WORLDS["modern-grown"]
        same = worlds.ingredients("modern-grown", world)
        for ordered in ("ai", "newgrf"):
            turned = dict(reversed(getattr(world, ordered).items()))
            other = dataclasses.replace(world, **{ordered: turned})
            self.assertNotEqual(worlds.ingredients("modern-grown", other), same)
        longer = dataclasses.replace(world, months=world.months + 1)
        self.assertEqual(worlds.ingredients("modern-grown", longer), same)
        changed_pkgs = tuple(
            replace(p, grf="alt.grf") if p.name == "FIRS Industries 5" else p
            for p in community_ai.packages()
        )
        with patch.object(community_ai, "packages", return_value=changed_pkgs):
            self.assertNotEqual(worlds.ingredients("modern-grown", world), same)
        ev = worlds.WORLDS["everything"]
        ev_same = worlds.ingredients("everything", ev)
        with patch.object(
            worlds,
            "own_script_hashes",
            return_value={"WorldTycoon": [["main.nut", "0" * 64]]},
        ):
            self.assertNotEqual(worlds.ingredients("everything", ev), ev_same)

    def test_draw_world_modern_and_audition_verify_grown_save_records(self) -> None:
        drawn = next(
            s
            for s in newgrf_drawing.scenarios(False)
            if s["name"] == newgrf_drawing.WORLD
        )
        with (
            patch.object(
                community_ai,
                "verify_grown_save_manifest",
                wraps=community_ai.verify_grown_save_manifest,
            ) as verify_manifest,
            patch.object(community_ai, "packages", return_value=()),
            self.assertRaisesRegex(RuntimeError, "unpinned"),
        ):
            newgrf_drawing.prepare(drawn, cast(Any, None), {})
        verify_manifest.assert_called_once_with(newgrf_drawing.GROWN)
        with (
            patch.object(
                community_ai.hashlib,
                "sha256",
                return_value=SimpleNamespace(hexdigest=lambda: "0" * 64),
            ),
            self.assertRaisesRegex(RuntimeError, "differs from its record"),
        ):
            newgrf_drawing.prepare(drawn, cast(Any, None), {})
        reloaded = worlds.reload_scenario("busy-grown", worlds.WORLDS["busy-grown"], 6)
        self.assertEqual(reloaded["kind"], "save")
        self.assertEqual(reloaded["save"], str(worlds.grown_save("busy-grown")))
        self.assertEqual(reloaded["settings"], {})
        self.assertEqual(reloaded["start_scripts"], ["exec month-001.scr"])
        fresh = worlds.reload_scenario("temperate", worlds.WORLDS["temperate"], 6)
        self.assertEqual(fresh["kind"], "generate")
        with (
            patch.object(sys, "argv", ["worlds.py", "audition", "busy-grown"]),
            patch.object(worlds, "ingredients", return_value="stale-digest"),
            self.assertRaisesRegex(RuntimeError, "changed since its save was grown"),
        ):
            worlds.main()


class InputViewportTests(unittest.TestCase):
    """#1216: every launched save's main viewport is inside its map."""

    SAVES = migration.ROOT / "migration/saves"
    SCREENS = (game_module.DEFAULT_SCREEN, ir.PROFILED_SCREEN)

    @staticmethod
    def unpacked(path: Path) -> savegame.Chunks:
        data = path.read_bytes()
        if data[:4] == b"OTTX":
            data = b"OTTN" + data[4:8] + savegame.lzma.decompress(data[8:])
        return savegame.parse_save(data, path.name)

    @staticmethod
    def view(chunks: savegame.Chunks) -> savegame.Row:
        chunk = chunks["VIEW"]
        return cast(
            savegame.Row, savegame.decode_element(chunk, chunk["elements"][0][1])
        )

    def test_off_map_saves_are_copied_with_only_their_viewport_moved(self) -> None:
        expected = {
            "padhattan-ridge-1996.sav": ((-8424, 1140), (-5608, 2548)),
            "padhattan-ridge-2000.sav": ((-10840, 2348), (-8024, 3756)),
            "padhattan-ridge-2016.sav": ((-10080, 1968), (-7264, 3376)),
        }
        with tempfile.TemporaryDirectory() as directory:
            for name, points in expected.items():
                source = self.unpacked(self.SAVES / name)
                for screen, point in zip(self.SCREENS, points, strict=True):
                    with self.subTest(save=name, screen=screen):
                        target = Path(directory) / f"{name}-{screen[0]}.sav"
                        copy = savegame.viewport_input(
                            self.SAVES / name, target, screen
                        )
                        self.assertEqual(copy, target)
                        written = savegame.read_save(copy)
                        view = self.view(written)
                        self.assertEqual((view["x"], view["y"]), point)
                        self.assertEqual(view["zoom"], self.view(source)["zoom"])
                        data = (self.SAVES / name).read_bytes()
                        unpacked = (
                            b"OTTN" + data[4:8] + savegame.lzma.decompress(data[8:])
                        )
                        self.assertEqual(set(written), set(source))
                        for cid in set(source) - {"VIEW"}:
                            begin, end = source[cid]["span"]
                            after = written[cid]["span"]
                            self.assertEqual(
                                unpacked[begin:end],
                                copy.read_bytes()[slice(*after)],
                                cid,
                            )

    def test_a_copy_is_its_own_input(self) -> None:
        # The function on its own output returns it: the written point is in the box.
        with tempfile.TemporaryDirectory() as directory:
            for name in ("1996", "2000", "2016"):
                for screen in self.SCREENS:
                    with self.subTest(save=name, screen=screen):
                        copy = Path(directory) / f"{name}-{screen[0]}.sav"
                        source = self.SAVES / f"padhattan-ridge-{name}.sav"
                        savegame.viewport_input(source, copy, screen)
                        again = Path(directory) / "again.sav"
                        self.assertEqual(
                            savegame.viewport_input(copy, again, screen), copy
                        )
                        self.assertFalse(again.exists())

    def test_on_map_saves_launch_as_they_are(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            target = Path(directory) / "copy.sav"
            # The original's two regression saves; stationlist's (version 211)
            # predates table chunks and is read by its untabled layout.
            regression = migration.ROOT / "regression"
            for source in (
                self.SAVES / "padhattan-ridge-2006.sav",
                self.SAVES / "road-crossing.sav",
                regression / "stationlist/test.sav",
                regression / "regression/test.sav",
            ):
                for screen in self.SCREENS:
                    with self.subTest(save=source, screen=screen):
                        self.assertEqual(
                            savegame.viewport_input(source, target, screen), source
                        )
                        self.assertFalse(target.exists())

    def test_prepare_game_launches_under_memcheck_only_when_asked(self) -> None:
        save = str(self.SAVES / "padhattan-ridge-2006.sav")
        scenario = cast(
            simulate.Scenario,
            {"name": "small", "kind": "save", "save": save, "ticks": 1},
        )
        for asked in (False, True):
            with (
                self.subTest(memcheck=asked),
                tempfile.TemporaryDirectory() as directory,
                patch.object(
                    configuration,
                    "_current",
                    replace(configuration.configuration(), memcheck=asked),
                ),
            ):
                root = Path(directory)
                run_dir = root / "small/candidate"
                plan = game_module.prepare_game(
                    scenario, root / "openttd-rust", root, run_dir, 10, {}, False
                )
                start = memcheck.command(run_dir) if asked else []
                self.assertEqual(
                    plan["command"][: len(start) + 1],
                    [*start, str(root / "openttd-rust")],
                )

    def test_prepare_game_launches_the_copy_and_identity_sees_it(self) -> None:
        def prepared(root: Path, name: str) -> tuple[simulate.Scenario, Any]:
            scenario = cast(
                simulate.Scenario,
                {
                    "name": "viewport",
                    "kind": "save",
                    "save": str(self.SAVES / name),
                    "ticks": 1,
                },
            )
            given = dict(scenario)
            with patch.object(game_module, "prepare_role"):
                plan = game_module.prepare_game(
                    scenario,
                    root / "openttd",
                    root,
                    root / name / "reference",
                    10,
                    {},
                    False,
                    instructions=True,
                )
            self.assertEqual(scenario, given)
            return scenario, plan

        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            scenario, plan = prepared(root, "padhattan-ridge-2000.sav")
            command = plan["command"]
            copy = plan["dir"] / "input-viewport.sav"
            self.assertEqual(command[command.index("-g") + 1], str(copy))
            view = self.view(savegame.read_save(copy))
            self.assertEqual((view["x"], view["y"]), (-8024, 3756))
            _, inside = prepared(root, "padhattan-ridge-2006.sav")
            self.assertEqual(
                inside["command"][inside["command"].index("-g") + 1],
                str(self.SAVES / "padhattan-ridge-2006.sav"),
            )
            with patch.object(game_module, "viewport_input", lambda s, t, r: s):
                _, base = prepared(root, "padhattan-ridge-1996.sav")
            # Identity's environment: a recorded build, an executable and Valgrind.
            binary = root / "openttd"
            binary.write_bytes(b"game")
            (root / "instruction-build.json").write_text(
                json.dumps({"executable": ir.digest(b"game"), "settings": {}})
            )
            lib = root / "valgrind-lib"
            lib.mkdir()
            for name in ("callgrind-amd64-linux", "vgpreload_core-amd64-linux.so"):
                (lib / name).write_bytes(name.encode())
            valgrind = root / "valgrind"
            valgrind.write_bytes(b"valgrind")
            env = {"VALGRIND_LIB": str(lib)}
            with patch.object(ir.subprocess, "check_output", return_value=""):
                digests = [
                    ir.identity(scenario, binary, root, folder, env, valgrind)[
                        "compatible"
                    ]
                    for folder in (plan["dir"], inside["dir"], base["dir"])
                ]
            self.assertNotEqual(digests[0], digests[1])
            self.assertEqual(digests[1], digests[2])

    def test_speed_preparation_sees_the_copy_the_profile_launched(self) -> None:
        # speed prepare must find the identity a profile recorded for an off-map
        # save, whose run folder holds the copy prepare_game launches (#1238).
        from simulation import speed

        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            build = root / "build"
            build.mkdir()
            binary = build / "openttd"
            binary.write_bytes(b"game")
            (build / "instruction-build.json").write_text(
                json.dumps({"executable": ir.digest(b"game"), "settings": ""})
            )
            lib = root / "valgrind-lib"
            lib.mkdir()
            for name in ("callgrind-amd64-linux", "vgpreload_core-amd64-linux.so"):
                (lib / name).write_bytes(name.encode())
            valgrind = root / "valgrind"
            valgrind.write_bytes(b"valgrind")
            env = {"VALGRIND_LIB": str(lib)}
            scenario = cast(
                simulate.Scenario,
                {
                    "name": "viewport",
                    "kind": "save",
                    "save": str(self.SAVES / "padhattan-ridge-2000.sav"),
                    "ticks": 1,
                },
            )
            roles = {role: binary for role in speed.ROLES}
            builds = {role: build for role in speed.ROLES}
            with (
                patch.object(ir.subprocess, "check_output", return_value=""),
                patch.object(ir, "select_valgrind", return_value=valgrind),
                patch.object(ir.reference_counts, "served", return_value=None),
                patch.object(speed, "speed_scenarios", return_value=[scenario]),
                patch.object(registry, "scenario_modules", return_value=[]),
                patch.object(simulate, "prepare_scenario", return_value=scenario),
            ):
                _, identities = speed.prepare_inputs(
                    root / "speed", speed.Runtimes(roles, builds, env)
                )
                # The stocktake's plain launch of each role (run_scenario).
                profiled = {
                    role: game_module.prepare_game(
                        cast(simulate.Scenario, dict(scenario, witnesses=False)),
                        binary,
                        build,
                        root / "profile" / role,
                        10,
                        env,
                        False,
                        instructions=True,
                    )
                    for role in speed.ROLES
                }
            for role, plan in profiled.items():
                with self.subTest(role=role):
                    self.assertTrue((plan["dir"] / "input-viewport.sav").exists(), role)
                    recorded = dict(ir.stocktake_record(plan)["identity"])
                    if role == "candidate":
                        # Combined with the reference's, as instructions.finish does.
                        recorded["compatible"] = ir.digest(
                            [
                                recorded["compatible"],
                                identities["viewport"]["reference"],
                            ]
                        )
                    self.assertEqual(identities["viewport"][role], recorded)

    def test_unreadable_saves_are_refused_naming_them(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source = root / "unknown.sav"
            source.write_bytes(
                b"OTTQ" + (self.SAVES / "road-crossing.sav").read_bytes()[4:]
            )
            with self.assertRaisesRegex(
                RuntimeError, "unknown.sav.*neither OTTX, OTTZ nor OTTN"
            ):
                savegame.viewport_input(source, root / "copy.sav", (640, 480))
            data = savegame.uncompressed(
                (self.SAVES / "road-crossing.sav").read_bytes()
            )
            chunks = savegame.parse_save(data)
            begin, end = chunks["MAPH"]["span"]
            short = root / "short-heights.sav"
            short.write_bytes(data[:begin] + b"MAPH\0\0\0\x01\x05" + data[end:])
            begin, end = chunks["VIEW"]["span"]
            renamed = root / "renamed-view.sav"
            view = data[begin:end].replace(b"\x05\x01x", b"\x05\x01q", 1)
            renamed.write_bytes(data[:begin] + view + data[end:])
            begin, end = chunks["VIEW"]["span"]
            header = data[begin:end].find(b"\x05\x01x")
            array_x = root / "array-x.sav"
            view = bytearray(data[begin:end])
            view[header] = 0x15  # SLE_FILE_I32 with a length: x becomes an array.
            # The element (length 10, nine bytes, then the end) gains a count of 1.
            view[-11:] = b"\x0b\x01" + view[-10:-1] + b"\0"
            array_x.write_bytes(data[:begin] + bytes(view) + data[end:])
            begin, end = chunks["MAPS"]["span"]
            empty = bytearray(data)
            maps = data[begin:end].replace(
                savegame.struct.pack(">II", 256, 256), bytes(8), 1
            )
            empty[begin:end] = maps
            begin, end = savegame.parse_save(bytes(empty))["MAPH"]["span"]
            empty[begin:end] = b"MAPH\0\0\0\0"
            zero = root / "zero-area.sav"
            zero.write_bytes(bytes(empty))
            for path, cause in (
                (array_x, "array-x.sav: VIEW, MAPS or PATS lacks an integer field"),
                (zero, "zero-area.sav: MAPH holds 0 heights for 0x0"),
                (short, "short-heights.sav: MAPH holds 1 heights for 256x256"),
                (
                    renamed,
                    "renamed-view.sav: VIEW, MAPS or PATS lacks an integer field",
                ),
            ):
                with (
                    self.subTest(save=path.name),
                    self.assertRaisesRegex(RuntimeError, cause),
                ):
                    savegame.viewport_input(path, root / "copy.sav", (640, 480))
            self.assertFalse((root / "copy.sav").exists())

    def test_saves_before_table_chunks_are_read_by_their_layout(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            legacy = self.unpacked(
                regression := migration.ROOT / "regression/stationlist/test.sav"
            )
            packed = regression.read_bytes()
            unpacked = b"OTTN" + packed[4:8] + savegame.lzma.decompress(packed[8:])
            begin = legacy["VIEW"]["span"][0] + 8  # Id, type and 24-bit length.
            off_map = root / "legacy-off-map.sav"
            off_map.write_bytes(
                unpacked[:begin]
                + (-60000).to_bytes(4, "big", signed=True)
                + unpacked[begin + 4 :]
            )
            # Version 294: VIEW and MAPS as one CH_ARRAY element each, untabled.
            arrays = bytearray(unpacked)
            arrays[4:6] = (294).to_bytes(2, "big")
            # The later chunk first keeps the earlier one's span valid.
            for cid in sorted(("MAPS", "VIEW"), key=lambda c: -legacy[c]["span"][0]):
                begin, end = legacy[cid]["span"]
                raw = legacy[cid]["raw"]
                array = (
                    cid.encode() + b"\x01" + savegame.gamma(len(raw) + 1) + raw + b"\0"
                )
                arrays[begin:end] = array
            version_294 = root / "version-294.sav"
            version_294.write_bytes(arrays)
            self.assertEqual(
                savegame.viewport_input(version_294, root / "copy.sav", (640, 480)),
                version_294,
            )
            with self.assertRaisesRegex(
                RuntimeError, "legacy-off-map.sav: a save from before table chunks"
            ):
                savegame.viewport_input(off_map, root / "copy.sav", (640, 480))
            self.assertFalse((root / "copy.sav").exists())

    def test_normalize_refuses_another_container_before_writing(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source = root / "unknown.sav"
            source.write_bytes(b"OTTQ" + bytes(20))
            with self.assertRaisesRegex(
                savegame.Corrupt, "unknown.sav is neither OTTX, OTTZ nor OTTN"
            ):
                savegame.normalize(source, root / "out")
            self.assertFalse((root / "out").exists())

    def test_other_screens_are_refused(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            scenario = {"name": "viewport", "kind": "save", "ticks": 1}
            scenario["save"] = str(self.SAVES / "road-crossing.sav")
            # The game's parser reads `-r` in each of these; `-d r` is not one.
            self.assertFalse(
                game_module.sets_resolution(["-d", "r", "-g", "x-r.sav", "-dr=1"])
            )
            for args in (
                ["-r", "800x600"],
                ["-r800x600"],
                ["-xr64x64"],
                ["-Q", "-x", "-r", "1x1"],
            ):
                hook = SimpleNamespace(game_args=lambda _scenario, args=args: args)
                with (
                    self.subTest(args=args),
                    patch.object(
                        game_module,
                        "hook_modules",
                        side_effect=lambda _s, kind, hook=hook: (
                            [hook] if kind == "game_args" else []
                        ),
                    ),
                    self.assertRaisesRegex(RuntimeError, "viewport sets a resolution"),
                ):
                    game_module.prepare_game(
                        cast(simulate.Scenario, scenario),
                        root / "openttd",
                        root,
                        root / "run",
                        10,
                    )
            configured = dict(scenario, settings={"misc": {"resolution": "800,600"}})
            with self.assertRaisesRegex(RuntimeError, "viewport sets a resolution"):
                game_module.prepare_game(
                    cast(simulate.Scenario, configured),
                    root / "openttd",
                    root,
                    root / "run",
                    10,
                )


class ConsoleSettingTests(unittest.TestCase):
    """A console `setting` line no save holds is refused before any game (#1240)."""

    # setUp replaces it; the scenario inventory test reads the real list.
    SCENARIO_MODULES = staticmethod(registry.scenario_modules)

    TABLES = {
        "gui_settings.ini": (
            "[defaults]\nflags    =\n\n[SDTC_BOOL]\nvar      = gui.smooth_scroll\n"
            "flags    = SettingFlag::NotInSave, SettingFlag::NoNetworkSync\n"
        ),
        "world_settings.ini": (
            "[templates]\nSDT_VAR = SDT_VAR($var, $flags)\n[defaults]\nflags    =\n"
            "[SDT_VAR]\nvar      = game_creation.map_x\n"
            "flags    = SettingFlag::NotInSave, SettingFlag::NoNetworkSync\n"
            "[SDT_BOOL]\nvar      = difficulty.disasters\n"
        ),
        "currency_settings.ini": (
            "[defaults]\nflags    = SettingFlag::NotInSave, SettingFlag::NoNetworkSync\n"
            "[SDT_VAR]\nvar      = rate\n"
        ),
        "company_settings.ini": (
            "[defaults]\nflags    = SettingFlag::PerCompany\n"
            "[SDT_BOOL]\nvar      = engine_renew\n"
        ),
        "misc_settings.ini": (
            "[defaults]\nflags    = SettingFlag::NotInSave\n"
            '[SDTG_OMANY]\nname     = ""savegame_format""\nvar      = _savegame_format\n'
        ),
    }

    def setUp(self) -> None:
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.out = Path(scratch.name)
        self.tables = self.out / "reference/src/table/settings"
        self.tables.mkdir(parents=True)
        for name, text in self.TABLES.items():
            (self.tables / name).write_text(text)
        self.periodic = True
        self.launched: list[str] = []
        for target, name, value in (
            (
                console_settings,
                "configuration",
                lambda: SimpleNamespace(reference=self.out / "reference"),
            ),
            (game_module, "sanitized", lambda: False),
            (game_module, "hook_modules", self.hooks),
            (registry, "scenario_modules", lambda: []),
            (scenario_runner, "save_moment", lambda path: (1, 0, 74)),
            (scenario_runner, "compare_saves", lambda *args: []),
            (
                scenario_runner,
                "read_save",
                lambda path: {"PATS": {"elements": [(0, b"")]}},
            ),
            (scenario_runner, "decode_element", lambda chunk, element: {}),
            (game_module, "execute_game", self.execute),
            (game_module, "read_game", self.read),
        ):
            patcher = patch.object(target, name, value)
            patcher.start()
            self.addCleanup(patcher.stop)
        self.prepare_console: list[str] | None = None

    def hooks(self, scenario: simulate.Scenario, hook: str) -> list[Any]:
        """A preparation hook that launches a game with its own console."""

        def prepare(
            scenario: simulate.Scenario, job: simulate.Job, result: simulate.Result
        ) -> simulate.Scenario:
            if self.prepare_console is not None:
                game_module.run_game(
                    cast(
                        simulate.Scenario, dict(scenario, console=self.prepare_console)
                    ),
                    job.binaries["reference"],
                    self.out,
                    self.out / "preparation",
                    10,
                    {},
                    False,
                )
            return scenario

        return [SimpleNamespace(prepare=prepare)] if hook == "prepare" else []

    def execute(self, plan: simulate.Plan) -> simulate.Executed:
        self.launched.append(plan["dir"].name)
        return simulate.Executed(
            exit=0,
            dir=plan["dir"],
            instructions=None,
            seconds=1.0,
            command=plan["command"],
        )

    def read(self, executed: simulate.Executed) -> simulate.Run:
        folder = executed["dir"]
        periodic = [folder / "dmp_cmds_1.sav"] if self.periodic else []
        return simulate.Run(
            **executed,
            snapshots=[*periodic, folder / "exit.sav"],
            log=[],
            trace=["save: exit.sav"],
            stdout=b"",
            sanitizer=None,
        )

    def run_lines(self, console: list[str], *, preparation: bool) -> simulate.Result:
        if preparation:
            self.prepare_console, console = console, []
        else:
            self.prepare_console = None
        scenario = {
            "name": "console",
            "kind": "play",
            "seed": 1,
            "ticks": 74,
            "short_checkpoint": True,
            "console": console,
        }
        return simulate.run_scenario(
            cast(simulate.Scenario, scenario),
            {role: self.out / "bin" / role for role in simulate.ROLES},
            {role: self.out for role in simulate.ROLES},
            self.out / "runs",
            20,
            10,
            {},
        )

    def test_an_unsaved_or_unknown_setting_is_refused_before_any_game(self) -> None:
        for line, why in (
            ("setting game_creation.map_x 9", "sets a setting no save's PATS holds"),
            ("setting gui.smooth_scroll 0", "sets a setting no save's PATS holds"),
            ("setting rate 2", "sets a setting no save's PATS holds"),
            ("setting savegame_format none", "sets a setting no save's PATS holds"),
            ("setting engine_renew 1", "sets a setting no save's PATS holds"),
            ('"setting" gui.smooth_scroll 0', "sets a setting no save's PATS holds"),
            ("set_ting gui.smooth_scroll 0", "sets a setting no save's PATS holds"),
            ("setting disasters 1", "names no setting in full"),
            ("setting difficulty.unknown 1", "names no setting in full"),
        ):
            for periodic, preparation in (
                (True, False),
                (False, False),
                (True, True),
            ):
                self.periodic = periodic
                self.launched.clear()
                with self.subTest(
                    line=line, periodic=periodic, preparation=preparation
                ):
                    result = self.run_lines([line], preparation=preparation)
                    self.assertFalse(result["passed"])
                    self.assertEqual(
                        result["problems"],
                        [
                            "harness error: RuntimeError: console: console line"
                            f" {line!r} {why}:"
                            " set it through the scenario's settings"
                        ],
                    )
                    self.assertEqual(self.launched, [])

    def test_a_saved_setting_missing_from_the_save_still_fails(self) -> None:
        result = self.run_lines(["setting difficulty.disasters 1"], preparation=False)
        self.assertFalse(result["passed"])
        self.assertIn(
            "reference: difficulty.disasters is None, not 1, in dmp_cmds_1.sav",
            result["problems"],
        )
        self.assertEqual(len(self.launched), 4)

    def test_a_setting_is_checked_in_the_exit_save_without_a_periodic_one(
        self,
    ) -> None:
        self.periodic = False
        for saved, problems in (
            (1, []),
            (
                0,
                [
                    f"{role}: difficulty.disasters is 0, not 1, in exit.sav"
                    for role in simulate.ROLES
                ],
            ),
        ):
            with (
                self.subTest(saved=saved),
                patch.object(
                    scenario_runner,
                    "decode_element",
                    lambda chunk, element, saved=saved: {"difficulty.disasters": saved},
                ),
            ):
                result = self.run_lines(
                    ["setting difficulty.disasters 1"], preparation=False
                )
                self.assertEqual(result["problems"], problems)

    def test_the_tables_give_each_entry_its_full_name_and_flag(self) -> None:
        self.assertEqual(
            console_settings.saved_settings(self.tables),
            {
                "gui.smooth_scroll": False,
                "game_creation.map_x": False,
                "difficulty.disasters": True,
                "rate": False,
                "savegame_format": False,
                "engine_renew": False,
            },
        )

    def test_each_console_setting_of_the_scenarios_is_saved(self) -> None:
        """Each scenario's console, as the scenario list gives it, sets only
        settings the pinned original saves in `PATS`. Lines a preparation hook
        writes are refused at their game's launch, which the tests above
        exercise in a preparation game."""
        tables = migration.REFERENCE / "src/table/settings"
        if not tables.is_dir():
            self.skipTest("the reference worktree is absent")
        with patch.object(registry, "scenario_modules", self.SCENARIO_MODULES):
            scenarios = registry.scenario_list(soak=True)
        consoles = [(s["name"], s.get("console", [])) for s in scenarios]
        lines = [
            line
            for _, console in consoles
            for line in console
            if console_settings.setting_line(line)
        ]
        self.assertTrue(lines)
        for name, console in consoles:
            with self.subTest(scenario=name):
                self.assertEqual(console_settings.unsaved_lines(console, tables), [])

    def test_a_saved_setting_in_a_preparation_game_launches(self) -> None:
        self.prepare_console = None
        result = self.run_lines(["setting difficulty.disasters 1"], preparation=True)
        self.assertIn("preparation", self.launched)
        self.assertNotIn("harness error", "\n".join(result["problems"]))

    def test_definition_reload_sets_smooth_scroll_in_the_configuration(self) -> None:
        scenario = cast(
            simulate.Scenario,
            {"name": "engines-types-definitions", "settings": {"gui": {"x": "1"}}},
        )
        run = {
            "exit": 0,
            "log": ["ENGINE types-case definitions-built true"],
            "snapshots": [self.out / "exit.sav"],
        }
        built: list[simulate.Scenario] = []

        def capture(build: Callable[[str], simulate.Scenario], *args: object) -> object:
            built.extend(build(role) for role in simulate.ROLES)
            return {role: run for role in simulate.ROLES}

        with (
            patch.object(simulate.Job, "capture_pair", side_effect=capture),
            patch.object(engines, "compare_pair", return_value=[]),
        ):
            reload = engines.definition_reload(
                cast(engines.Scenario, scenario),
                {},
                simulate.Job({}, {}, self.out, 10, {}),
                self.out,
                cast(simulate.Result, {}),
            )
        for each in [*built, reload]:
            self.assertEqual(
                each["settings"], {"gui": {"x": "1", "smooth_scroll": "false"}}
            )
            self.assertFalse(
                [line for line in each["console"] if line.startswith("setting gui.")]
            )
            console_settings.refuse_unsaved(each)


class SanitizedLaunchTests(unittest.TestCase):
    """#1241: sanitized games' stack, protocol games' options and the Rust
    evidence tests' build."""

    @unittest.skipUnless(sys.platform == "linux", "Linux child resource policy")
    def test_the_launcher_raises_a_sanitized_games_stack(self) -> None:
        import resource

        _, hard = resource.getrlimit(resource.RLIMIT_STACK)
        before = resource.getrlimit(resource.RLIMIT_STACK)
        wanted = 1 << 30 if hard == resource.RLIM_INFINITY else min(1 << 30, hard)
        for options, expected in (
            ({"ASAN_OPTIONS": "detect_leaks=0"}, wanted),
            ({}, before[0]),
        ):
            env = {k: v for k, v in os.environ.items() if k != "ASAN_OPTIONS"} | options
            with self.subTest(options=options):
                result = subprocess.run(
                    [
                        sys.executable,
                        str(simulate.ROOT / "tools/simulation/game_launcher.py"),
                        sys.executable,
                        "-c",
                        "import resource; print(resource.getrlimit(resource.RLIMIT_STACK)[0])",
                    ],
                    capture_output=True,
                    text=True,
                    env=env,
                    check=False,
                )
                if os.geteuid() == 0:
                    self.skipTest("the launcher refuses to run as root")
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(int(result.stdout), expected)
        self.assertEqual(resource.getrlimit(resource.RLIMIT_STACK), before)

    def popen(self, environments: list[dict[str, str]]) -> Callable[..., Any]:
        def start(command: list[str], **options: object) -> SimpleNamespace:
            environments.append(cast(dict[str, str], options["env"]))
            return SimpleNamespace(stdout=io.StringIO(""))

        return start

    def test_protocol_games_turn_leak_detection_off_when_sanitized(self) -> None:
        from simulation import admin_protocol, network_protocol

        with tempfile.TemporaryDirectory() as scratch:
            out = Path(scratch)
            for sanitize in (True, False):
                environments: list[dict[str, str]] = []
                with (
                    self.subTest(sanitize=sanitize),
                    patch.object(game_module, "sanitized", return_value=sanitize),
                    patch.object(subprocess, "Popen", self.popen(environments)),
                    patch.object(
                        network_protocol.core,
                        "rows",
                        return_value=[{"tick_counter": 1}],
                    ),
                ):
                    folder = out / f"admin-{sanitize}"
                    folder.mkdir()
                    admin_protocol.launch(out / "openttd", folder, [], 10, {})
                    peer = network_protocol.start(
                        out / "openttd",
                        out / f"client-{sanitize}",
                        out / "source.sav",
                        "127.0.0.1",
                        1,
                        "client",
                        10,
                        {},
                    )
                    # It writes its log to the folder, which goes at the end.
                    peer.reader.join()
                    self.assertEqual(len(environments), 2)
                    for env in environments:
                        if sanitize:
                            self.assertIn("detect_leaks=0", env["ASAN_OPTIONS"])
                        else:
                            self.assertNotIn("ASAN_OPTIONS", env)


ASAN_STOP = """=================================================================
==75306==ERROR: AddressSanitizer: stack-use-after-scope on address 0x73ec7f538984 at pc 0x5848240ea3b3 bp 0x7fff7cfea500 sp 0x7fff7cfea4f0
READ of size 2 at 0x73ec7f538984 thread T0
    #0 0x5848240ea3b2 in OrthogonalTileIterator::OrthogonalTileIterator(OrthogonalTileArea const&) ../reference/openttd/src/tilearea_type.h:179
    #1 0x584828c574e2 in OrthogonalTileArea::begin() const ../reference/openttd/src/tilearea.cpp:155
    #2 0x584828fd65f2 in PlaceTreeGroupAroundTile(StrongType::Typedef<unsigned int, TileIndexTag, StrongType::Compare, StrongType::Integer, StrongType::Compatible<int>, StrongType::Compatible<long> >, TreeType, unsigned int, unsigned int, bool) ../reference/openttd/src/tree_cmd.cpp:455
    #3 0x5848295edffe in PlaceTreeProc(StrongType::Typedef<unsigned int, TileIndexTag>) ../reference/openttd/src/tree_gui.cpp:137
"""
ASSERTION_STOP = (
    "  Crash:\n    Reason: Assertion failed at line 164 of"
    " ../reference/openttd/src/core/pool_type.hpp: index < this->first_unused\n"
)


# No scenario's recorded stop is an ASan report now, so the tests record this one.
ASAN_RECORD = sanitizers.ReferenceStop(
    site="PlaceTreeGroupAroundTile (src/tree_cmd.cpp)",
    reason="a range for over an area returned by reference from an ended temporary",
    kind="stack-use-after-scope",
    function="PlaceTreeGroupAroundTile",
    exit=1,
)


PREPARE_RUN_DIR = game_module.prepare_run_dir
WRITE_CONFIG = game_module.write_config


class ReferenceStopTests(unittest.TestCase):
    """#1241: a sanitized reference its own memory error stops is a recorded
    reference stop, and the candidate then runs the scenario in both roles.
    The proofs are copied from #893's kept logs."""

    def setUp(self) -> None:
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        records = patch.dict(
            sanitizers.REFERENCE_STOPS,
            {"asan-stop": ASAN_RECORD, "asan-stop-reload": ASAN_RECORD},
        )
        records.start()
        self.addCleanup(records.stop)
        self.out = Path(scratch.name)
        self.binaries: dict[str, Path] = {
            role: self.out / "bin" / role for role in simulate.ROLES
        }
        self.builds: dict[str, Path] = {
            role: self.out / f"{role}-runtime" for role in simulate.ROLES
        }
        for build in self.builds.values():
            build.mkdir()
        # Where the reference stops ("final", "preparation" or None), with
        # which proof and status, and the faults of the other games.
        self.stop: str | None = "final"
        self.proof = "asan"
        # None gives each stop's own exit.
        self.proof_status: int | str | None = None
        self.candidate_fault: str | None = None
        self.second_fault: str | None = None
        self.preparation = False
        self.reference_fails_final = False
        for target, name, value in (
            (reference_stops, "sanitized", lambda: True),
            (game_module, "sanitized", lambda: False),
            (game_module, "hook_modules", self.hooks),
            (scenario_runner, "hook_modules", self.hooks),
            (registry, "scenario_modules", lambda: []),
            (scenario_runner, "save_moment", lambda path: (1, 0, 74)),
            (scenario_runner, "compare_saves", lambda *args: []),
            (game_module.subprocess, "run", self.game),
            (game_module, "prepare_run_dir", self.prepare_run_dir),
            (game_module, "write_config", self.write_config),
            (game_module, "read_game", self.read),
        ):
            patcher = patch.object(target, name, value)
            patcher.start()
            self.addCleanup(patcher.stop)

    def hooks(self, scenario: simulate.Scenario, hook: str) -> list[Any]:
        def prepare(
            scenario: simulate.Scenario, job: simulate.Job, result: simulate.Result
        ) -> simulate.Scenario:
            if self.preparation:
                runs = job.capture_pair(
                    scenario, job.binaries, job.out / scenario["name"] / "input"
                )
                if any(run["exit"] for run in runs.values()):
                    raise RuntimeError("missing landscape command output")
            return scenario

        def check(
            scenario: simulate.Scenario,
            run: simulate.Run,
            mode: str,
            role: str,
            result: simulate.Result,
        ) -> None:
            game_module.branch_witnesses(scenario, run, role, "stop", ["branch"])

        module = SimpleNamespace(prepare=prepare, check=check)
        return [module] if hasattr(module, hook) else []

    def game(
        self, command: list[str], **options: object
    ) -> subprocess.CompletedProcess[str]:
        """One game: its exit status and files, by its role, stage and pass."""
        out = cast(io.BufferedWriter, options["stdout"])
        folder = Path(out.name).parent
        env = cast(dict[str, str], options["env"])
        role = Path(command[2]).name
        stage = "preparation" if "input" in folder.parts else "final"
        if simulate_models.CANDIDATE_BOTH in env:
            code = self.second_game(folder, stage)
        elif role == "reference":
            code = self.reference_game(folder, stage, out)
        else:
            code = self.candidate_game(folder)
        if "OPENTTD_WITNESS" in env and self.second_fault != "counter":
            (folder / "branch-witnesses.json").write_text('{"stop.branch": 1}')
        return subprocess.CompletedProcess(command, code)

    @staticmethod
    def report(folder: Path, name: str, text: str) -> None:
        (folder / "sanitizer").mkdir(exist_ok=True)
        (folder / "sanitizer" / name).write_text(text)

    def reference_game(self, folder: Path, stage: str, out: io.BufferedWriter) -> int:
        """The first pass's reference: it stops where the record says."""
        if stage != self.stop:
            return int(stage == "final" and self.reference_fails_final)
        if self.proof == "asan":
            self.report(folder, "report.75306", ASAN_STOP)
        elif self.proof == "assertion":
            out.write(ASSERTION_STOP.encode())
        if self.proof_status == "timeout":
            # The harness kills the game with its proof already written.
            raise subprocess.TimeoutExpired("openttd", 10)
        if self.proof_status is None:
            return sanitizers.REFERENCE_STOPS[self.name].exit
        return int(self.proof_status)

    def candidate_game(self, folder: Path) -> int:
        """The first pass's candidate, clean unless a fault is set."""
        if self.candidate_fault == "report":
            self.report(folder, "report.1", "==1==ERROR: x")
        if self.candidate_fault == "launch":
            raise OSError("exec format error")
        return int(self.candidate_fault == "exit")

    def second_game(self, folder: Path, stage: str) -> int:
        """A second-pass game: the candidate, in either role."""
        if self.second_fault == f"report {stage}":
            self.report(folder, "report.2", "==2==ERROR: y")
        return int(self.second_fault == "exit" and stage == "final")

    def candidate_setup(self, build: Path, fault: str) -> None:
        """A first-pass candidate game whose setup fails at `fault`."""
        if self.candidate_fault == fault and build == self.builds["candidate"]:
            raise RuntimeError(f"candidate {fault} failed")

    def prepare_run_dir(
        self, scenario: simulate.Scenario, build: Path, run_dir: Path
    ) -> None:
        if "reference-stops" not in run_dir.parts:
            self.candidate_setup(build, "folder")
        PREPARE_RUN_DIR(scenario, build, run_dir)

    def write_config(
        self, scenario: simulate.Scenario, build: Path, run_dir: Path
    ) -> None:
        if "reference-stops" not in run_dir.parts:
            self.candidate_setup(build, "config")
        WRITE_CONFIG(scenario, build, run_dir)

    def read(self, executed: simulate.Executed) -> simulate.Run:
        folder = executed["dir"]
        desync = self.second_fault == "desync" and "reference-stops" in folder.parts
        trace = ["save: exit.sav"]
        if desync:
            trace.append("warning: infrastructure cache mismatch: company 1")
        return simulate.Run(
            **executed,
            snapshots=[folder / "exit.sav"],
            log=[],
            trace=trace,
            stdout=b"",
            sanitizer=None,
        )

    def run_stop(self, name: str = "asan-stop") -> simulate.Result:
        self.name = name
        scenario = {
            "name": name,
            "kind": "play",
            "seed": 1,
            "ticks": 74,
            "short_checkpoint": True,
        }
        with contextlib.redirect_stdout(io.StringIO()):
            return reference_stops.run(
                scenario_runner.run_scenario,
                cast(simulate.Scenario, scenario),
                self.binaries,
                self.builds,
                self.out / "runs",
                20,
                10,
                {},
            )

    def test_a_proven_stop_runs_the_candidate_in_both_roles(self) -> None:
        for name, proof, preparation in (
            ("asan-stop", "asan", False),
            ("asan-stop-reload", "asan", True),
            ("town-data-import", "assertion", False),
        ):
            with self.subTest(name=name):
                self.proof, self.preparation = proof, preparation
                self.stop = "preparation" if preparation else "final"
                result = self.run_stop(name)
                self.assertTrue(result["passed"], result["problems"])
                self.assertEqual(
                    result["reference_stop"],
                    {
                        "site": sanitizers.REFERENCE_STOPS[name].site,
                        "reason": sanitizers.REFERENCE_STOPS[name].reason,
                    },
                )
                self.assertFalse((self.out / "runs" / name).exists())
                self.assertFalse((self.out / "runs/reference-stops" / name).exists())

    def failed(self, *contains: str) -> None:
        result = self.run_stop()
        self.assertFalse(result["passed"])
        self.assertNotIn("reference_stop", result)
        shown = "\n".join(result["problems"])
        for text in contains:
            self.assertIn(text, shown)

    def test_a_stop_without_its_proof_or_beside_a_failed_candidate_fails(self) -> None:
        # The proof's own game ended well; the reference failed elsewhere.
        self.proof_status, self.stop, self.preparation = 0, "preparation", True
        self.reference_fails_final = True
        self.failed("not proven", "reference exited with 1")
        self.stop, self.preparation, self.reference_fails_final = "final", False, False
        self.proof_status, self.proof = None, "none"
        self.failed("not proven", "reference exited with 1")
        self.proof = "asan"
        # The harness's timeout and an outside kill are not the recorded stop.
        self.proof_status = "timeout"
        self.failed("not proven", "reference exited with timeout")
        self.proof_status = -9
        self.failed("not proven", "reference exited with -9")
        self.proof_status = None
        for fault, shown in (
            ("exit", "candidate game snapshots/candidate exited with 1"),
            ("report", "candidate game snapshots/candidate left report.1"),
            (
                "launch",
                "candidate game snapshots/candidate did not complete its launch",
            ),
            (
                "config",
                "candidate game snapshots/candidate did not complete its launch",
            ),
            ("folder", "no candidate game ran beside snapshots/reference"),
        ):
            with self.subTest(fault=fault):
                self.candidate_fault = fault
                # The second pass would pass, but the first pass decides.
                self.failed(shown)

    def test_a_stop_that_did_not_occur_is_stale(self) -> None:
        self.stop = None
        self.failed("did not occur: the record is stale")

    def test_the_second_pass_must_be_clean(self) -> None:
        for fault, shown in (
            ("report final", "sanitizer report snapshots/candidate/sanitizer/report.2"),
            (
                "report preparation",
                "sanitizer report input/reference/capture/sanitizer",
            ),
            ("exit", "snapshots: candidate exited with 1"),
            ("desync", "logged 'warning: infrastructure cache mismatch: company 1'"),
            ("counter", "candidate wrote no branch-witnesses.json"),
        ):
            with self.subTest(fault=fault):
                self.second_fault = fault
                self.preparation = fault == "report preparation"
                result = self.run_stop()
                self.assertFalse(result["passed"])
                self.assertIn("reference_stop", result)
                self.assertIn(shown, "\n".join(result["problems"]))

    def test_the_second_pass_links_both_adapters_from_the_candidate_tree(self) -> None:
        from simulation import console_adapter

        linked: list[Path] = []
        trees = {
            "REFERENCE_BUILD": self.out / "ref",
            "CANDIDATE_BUILD": self.out / "cand",
        }

        def build(native: Path, target: Path, env: dict[str, str]) -> Path:
            linked.append(native)
            target.mkdir(parents=True)
            (target / "openttd-towns").write_text(native.name)
            return target / "openttd-towns"

        same: dict[str, Path] = {
            role: self.binaries["candidate"] for role in simulate.ROLES
        }
        with (
            patch.object(migration, "REFERENCE_BUILD", trees["REFERENCE_BUILD"]),
            patch.object(migration, "CANDIDATE_BUILD", trees["CANDIDATE_BUILD"]),
            patch.object(
                migration, "reference_lock", lambda shared: contextlib.nullcontext()
            ),
            patch.object(
                migration,
                "candidate_lock",
                lambda tree, shared: contextlib.nullcontext(),
            ),
        ):
            for env, expected in (
                ({simulate_models.CANDIDATE_BOTH: "1"}, [trees["CANDIDATE_BUILD"]] * 2),
                ({}, [trees["REFERENCE_BUILD"]] * 2),
            ):
                linked.clear()
                run = self.out / f"run-{len(env)}"
                builds: dict[str, Path] = {
                    role: run / f"{role}-runtime" for role in simulate.ROLES
                }
                console_adapter.prepared_console(
                    "towns", build, same, builds, run / "scenario", env
                )
                self.assertEqual(linked, expected)

    def test_the_summary_counts_reference_stops_apart(self) -> None:
        result = {"passed": True, "snapshots": 1, "scenario": "a"}
        stopped = dict(
            result, scenario="b", reference_stop={"site": "S", "reason": "r"}
        )
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            simulation_cli.summary(
                {"results": [result, stopped], "seconds": 1, "passed": True}, self.out
            )
        self.assertIn(
            "Simulation: 1/2 scenarios equal, 1 reference stops", output.getvalue()
        )
        self.assertEqual(
            simulation_cli.sanitizer_summary([result, stopped])["reference_stops"],
            {"S": ["b"]},
        )


class RunAdapterTests(unittest.TestCase):
    """A run builds each adapter once, however many scenarios need it."""

    def setUp(self) -> None:
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.out = Path(directory.name)
        self.builds: dict[str, Path] = {
            role: self.out / f"{role}-runtime" for role in simulate.ROLES
        }
        self.binaries: dict[str, Path] = {
            role: build / "game" for role, build in self.builds.items()
        }
        self.linked: list[str] = []
        for name in ("reference", "candidate"):
            tree = self.out / f"native-{name}"
            self.enterContext(
                patch.object(migration, f"{name.upper()}_BUILD", tree),
            )
            self.enterContext(
                patch.object(
                    migration, f"{name}_lock", lambda *_, **__: contextlib.nullcontext()
                )
            )

    def build(self, native: Path, folder: Path, env: dict[str, str]) -> Path:
        self.linked.append(native.name)
        folder.mkdir(parents=True)
        binary = folder / "openttd-towns"
        binary.write_text(f"{native.name} {len(self.linked)}")
        if "FAIL" in env:
            raise subprocess.CalledProcessError(1, "link")
        return binary

    def prepare(self, scenario: str, env: dict[str, str] | None = None) -> list[str]:
        from simulation import console_adapter

        executables = console_adapter.prepared_console(
            "towns",
            self.build,
            self.binaries,
            self.builds,
            self.out / scenario / "input",
            env or {},
        )
        for role, executable in executables.items():
            self.assertEqual(
                executable, self.out / scenario / "input" / role / "openttd-towns"
            )
        return [executable.read_text() for executable in executables.values()]

    def test_a_second_scenario_takes_the_first_ones_adapters(self) -> None:
        first = self.prepare("one")
        self.assertEqual(first, ["native-reference 1", "native-candidate 2"])
        # A passed scenario's folder is removed while others still run.
        shutil.rmtree(self.out / "one")
        self.assertEqual(self.prepare("two"), first)
        self.assertEqual(self.linked, ["native-reference", "native-candidate"])

    def test_the_original_against_itself_builds_one(self) -> None:
        self.builds["candidate"] = self.builds["reference"]
        self.binaries["candidate"] = self.binaries["reference"]
        self.assertEqual(self.prepare("one"), ["native-reference 1"] * 2)

    def test_scenarios_at_once_wait_for_one_build(self) -> None:
        together = threading.Barrier(4)
        build = self.build

        def slow(native: Path, folder: Path, env: dict[str, str]) -> Path:
            time.sleep(0.05)
            return build(native, folder, env)

        def scenario(number: int) -> list[str]:
            together.wait(30)
            return self.prepare(f"scenario-{number}")

        with (
            patch.object(self, "build", slow),
            ThreadPoolExecutor(4) as pool,
        ):
            found = list(pool.map(scenario, range(4)))
        self.assertEqual(len(self.linked), 2)
        self.assertEqual(found, [found[0]] * 4)

    def test_a_failed_build_leaves_no_adapter(self) -> None:
        for _ in range(2):  # The next scenario tries again and fails too.
            with self.assertRaises(subprocess.CalledProcessError):
                self.prepare("one", {"FAIL": "1"})
        self.assertEqual(self.linked, ["native-reference"] * 2)
        self.assertEqual(
            self.prepare("two"), ["native-reference 3", "native-candidate 4"]
        )


class RuntimeStagingTests(unittest.TestCase):
    def test_link_or_copy_hardlinks_and_falls_back_on_oserror(self) -> None:
        import errno

        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source = root / "source.bin"
            source.write_bytes(b"immutable")
            target = root / "target.bin"

            returned = game_module.link_or_copy(source, target)
            self.assertEqual(returned, str(target))
            self.assertTrue(os.path.samefile(source, target))

            # Calling again when already hardlinked preserves the inode without relinking.
            with patch.object(
                os, "link", side_effect=AssertionError("os.link should not run")
            ):
                game_module.link_or_copy(source, target)
            self.assertTrue(os.path.samefile(source, target))

            # Symlink sources resolve to the target file, matching shutil.copy2.
            symlink = root / "link.bin"
            symlink.symlink_to(source)
            from_symlink = root / "from-symlink.bin"
            game_module.link_or_copy(symlink, from_symlink)
            self.assertFalse(from_symlink.is_symlink())
            self.assertTrue(os.path.samefile(source, from_symlink))

            # Existing dangling symlink at destination is cleanly replaced.
            dangling = root / "dangling.bin"
            dangling.symlink_to(root / "missing.bin")
            game_module.link_or_copy(source, dangling)
            self.assertFalse(dangling.is_symlink())
            self.assertTrue(os.path.samefile(source, dangling))

            # Cross-device / permission OSError falls back to shutil.copy2.
            fallback = root / "fallback.bin"
            fallback.write_bytes(b"old")
            with patch.object(
                os, "link", side_effect=OSError(errno.EXDEV, "cross-device link")
            ):
                game_module.link_or_copy(source, fallback)
            self.assertEqual(fallback.read_bytes(), b"immutable")
            self.assertFalse(os.path.samefile(source, fallback))

    def test_copy_runtime_hardlink_flag_and_prepared_adapter(self) -> None:
        import errno

        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            build = root / "build"
            (build / "lang").mkdir(parents=True)
            binary = build / "openttd-rust"
            binary.write_bytes(b"binary")
            meta = build / "instruction-build.json"
            meta.write_text("{}")
            lng = build / "lang/english.lng"
            lng.write_bytes(b"lang")

            copied = root / "copied"
            game_module.copy_runtime(build, binary, copied)
            self.assertFalse(os.path.samefile(binary, copied / binary.name))
            self.assertFalse(os.path.samefile(meta, copied / "instruction-build.json"))
            self.assertFalse(os.path.samefile(lng, copied / "lang/english.lng"))

            linked = root / "linked"
            game_module.copy_runtime(build, binary, linked, hardlink=True)
            self.assertTrue(os.path.samefile(binary, linked / binary.name))
            self.assertTrue(os.path.samefile(meta, linked / "instruction-build.json"))
            self.assertTrue(os.path.samefile(lng, linked / "lang/english.lng"))

            adapter_src = root / "bundle/fleet/openttd-fleet"
            adapter_src.parent.mkdir(parents=True)
            adapter_src.write_bytes(b"adapter")
            adapter_dst = runtime.prepared_adapter(
                "fleet", "reference", {"reference": root / "bundle"}, root / "out"
            )
            assert adapter_dst is not None
            self.assertTrue(os.path.samefile(adapter_src, adapter_dst))

            with patch.object(
                os, "link", side_effect=OSError(errno.EXDEV, "cross-device link")
            ):
                fallback_dst = runtime.prepared_adapter(
                    "fleet",
                    "reference",
                    {"reference": root / "bundle"},
                    root / "out-fallback",
                )
            assert fallback_dst is not None
            self.assertEqual(fallback_dst.read_bytes(), b"adapter")
            self.assertFalse(os.path.samefile(adapter_src, fallback_dst))

    def test_a_frozen_bundle_is_staged_whole_by_hard_links(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            bundle = root / "bundle"
            adapters = [
                module.__name__.rsplit(".", 1)[1]
                for module in registry.adapter_modules()
            ]
            for role, exe_name in (
                ("reference", "openttd"),
                ("candidate", "openttd-rust"),
            ):
                src_dir = bundle / f"{role}-runtime"
                (src_dir / "lang").mkdir(parents=True)
                (src_dir / exe_name).write_bytes(f"{role}-bin".encode())
                (src_dir / "lang/english.lng").write_bytes(b"lang")
                for name in adapters:
                    (src_dir / name).mkdir()
                    (src_dir / name / f"openttd-{name}").write_bytes(name.encode())

            parser = simulation_cli.argument_parser()
            args = parser.parse_args(["--frozen-runtimes", str(bundle)])
            out = root / "out"
            out.mkdir()
            builds, binaries, _ = simulation_cli.runtime_copies(
                args, migration, parser, out
            )
            for role, exe_name in (
                ("reference", "openttd"),
                ("candidate", "openttd-rust"),
            ):
                src_dir = bundle / f"{role}-runtime"
                self.assertTrue(os.path.samefile(src_dir / exe_name, binaries[role]))
                for name in adapters:
                    adapter = f"{name}/openttd-{name}"
                    self.assertTrue(
                        os.path.samefile(src_dir / adapter, builds[role] / adapter)
                    )


def _rewrite_unlinked(path: Path, data: bytes) -> None:
    path.unlink()
    path.write_bytes(data)


class LandscapeControlComparisonTests(unittest.TestCase):
    def test_landscape_reload_prepare_rejects_control_log_difference(self) -> None:
        from simulation import landscape as landscape_module

        names = (
            "raise lower recursive level-test level-exec terraform-limit level-limit "
            "clear-test clear-exec clear-limit clear-cash level-cash object-two-pass "
            "partial-clear object-remove editor edge void too-high bridge-build "
            "bridge-damage bridge-remove tunnel-build tunnel-damage tunnel-remove "
            "occupied-clear occupied-limit final"
        ).split()
        base_log = [f"LANDSCAPE {name} 0 0 0 100 1" for name in names]
        base_log += [f"LANDSCAPE extra-{i} 0 0 0 0 0" for i in range(10)]
        base_log.append("LANDSCAPE editor-restored true")
        altered_log = [
            "LANDSCAPE level-test 0 0 0 999 1"
            if line.startswith("LANDSCAPE level-test ")
            else line
            for line in base_log
        ]

        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp)
            save = out / "in.sav"
            save.write_bytes(b"same")

            class FakeJob:
                def __init__(self, root: Path) -> None:
                    self.out = root

                def prepared_console(self, *_args: object) -> dict[str, Path]:
                    return {"reference": save, "candidate": save}

                def counts_witnesses(self) -> bool:
                    return False

                def capture_pair(
                    self,
                    _spec: object,
                    _bins: object,
                    folder: Path,
                    *_args: object,
                    **_kwargs: object,
                ) -> dict[str, dict[str, Any]]:
                    for role in ("reference", "candidate"):
                        target = folder / role / "landscape.sav"
                        target.parent.mkdir(parents=True, exist_ok=True)
                        target.write_bytes(b"identical-save")
                    return {
                        "reference": {"exit": 0, "log": base_log},
                        "candidate": {"exit": 0, "log": altered_log},
                    }

            scenario: dict[str, Any] = {
                "name": "landscape-commands-reload",
                "landscape_commands": "reload",
                "save": str(save),
            }
            with (
                patch.object(
                    landscape_module.core,
                    "normalize",
                    return_value=(save, {"normalized": True}),
                ),
                patch.object(landscape_module, "branch_witnesses"),
                patch.object(landscape_module.core, "compare_pair", return_value=[]),
            ):
                with self.assertRaisesRegex(
                    RuntimeError, "landscape control output differs"
                ):
                    landscape_module.prepare(
                        cast(Any, scenario),
                        cast(Any, FakeJob(out)),
                        cast(Any, {"findings": {}}),
                    )

    def test_capture_pair_enforces_candidate_witnesses_and_desync(self) -> None:
        """Reload preparation wires candidate witnesses and desync through capture_pair."""
        from simulation import roads as roads_module
        from simulation import stations as stations_module

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            ref_bin = root / "ref-openttd"
            cand_bin = root / "cand-openttd"
            save = root / "input.sav"
            ref_bin.write_text("")
            cand_bin.write_text("")
            save.write_bytes(b"OTTN")
            job = simulate.Job(
                {"reference": ref_bin, "candidate": cand_bin},
                {"reference": root, "candidate": root},
                root / "out",
                10,
                {},
            )
            self.assertTrue(job.counts_witnesses())
            self.assertFalse(
                simulate.Job(
                    {"reference": ref_bin, "candidate": cand_bin},
                    {"reference": root, "candidate": root},
                    root / "out",
                    10,
                    {},
                    benchmark=True,
                ).counts_witnesses()
            )
            seen: list[tuple[str, bool, bool]] = []

            def fake_run(
                scenario: dict[str, object],
                executable: Path,
                _build: Path,
                run_dir: Path,
                _timeout: int,
                _env: dict[str, str],
                desync: bool,
            ) -> dict[str, object]:
                role = "candidate" if executable == cand_bin else "reference"
                seen.append((role, bool(scenario.get("witnesses")), desync))
                run_dir.mkdir(parents=True, exist_ok=True)
                (run_dir.parent / "stations.sav").write_bytes(b"OTTN")
                return {
                    "dir": run_dir,
                    "exit": 0,
                    "log": [
                        "STCMD complete",
                        "STCMD resolver-roots false ordered purchase default",
                        "STCMD resolver-parent-towns false station tile",
                        "STCMD resolver-lifecycle false test execute reuse full partial clear",
                        "ROADCMD rng 0",
                    ],
                    "snapshots": [save],
                }

            # stations.prepare_commands for road-stops-reload must enable desync and
            # candidate witnesses and fail when candidate writes no branch-witnesses.json.
            station_scenario: dict[str, Any] = {
                "name": "stations-commands-road-stops-reload",
                "station_commands": "road-stops-reload",
                "save": str(save),
                "ticks": 1,
            }
            with (
                patch.object(stations_module, "read_save", return_value={}),
                patch.object(
                    simulate.Job,
                    "prepared_console",
                    return_value={"reference": ref_bin, "candidate": cand_bin},
                ),
                patch.object(game_module, "run_game", side_effect=fake_run),
            ):
                with self.assertRaisesRegex(RuntimeError, "branch-witnesses.json"):
                    stations_module.prepare_commands(
                        cast(Any, station_scenario),
                        job,
                        cast(Any, {"findings": {}, "problems": [], "stats": {}}),
                    )
            self.assertEqual(
                seen,
                [("reference", False, True), ("candidate", True, True)],
            )

            # roads.prepare for roads-commands-reload must wire candidate witnesses.
            seen.clear()
            road_scenario: dict[str, Any] = {
                "name": "roads-commands-reload",
                "road_commands": "reload",
                "save": str(save),
                "ticks": 74,
                "executables": {"reference": ref_bin, "candidate": cand_bin},
            }
            with (
                patch.object(
                    roads_module.signals,
                    "prepare",
                    return_value={**road_scenario, "signals": "road-commands"},
                ),
                patch.object(game_module, "run_game", side_effect=fake_run),
            ):
                with self.assertRaisesRegex(RuntimeError, "branch-witnesses.json"):
                    roads_module.prepare(
                        cast(Any, road_scenario),
                        job,
                        cast(Any, {"findings": {}, "problems": [], "stats": {}}),
                    )
            self.assertEqual(
                seen,
                [("reference", False, False), ("candidate", True, False)],
            )


if __name__ == "__main__":
    unittest.main()
