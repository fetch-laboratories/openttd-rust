#!/usr/bin/env python3
"""Exercise simulation determinism, runtime isolation, and core harness behavior."""

import contextlib
import fcntl
import hashlib
import inspect
import io
import json
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
import unittest
import unittest.mock
from collections.abc import Callable, Sequence
from concurrent.futures import ThreadPoolExecutor
from functools import partial
from pathlib import Path
from types import ModuleType, SimpleNamespace
from typing import Any, cast
from unittest.mock import patch

import validation_execution
from simulation import (
    aircraft,
    configuration,
    console_settings,
    engines,
    load_errors,
    network_protocol,
    newgrf_loading,
    reference_stops,
    registry,
    roads,
    runtime,
    savegame,
    scenario_runner,
    session,
)
from simulation import (
    cli as simulation_cli,
)
from simulation import core as simulate
from simulation import (
    game as game_module,
)
from simulation import models as simulate_models
from simulation.instructions import speed_budget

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

    @staticmethod
    def _capture_builder_plan(builder: Callable[[], object]) -> simulate.Plan:
        class CapturedPlan(BaseException):
            def __init__(self, plan: simulate.Plan) -> None:
                self.plan = plan

        def stop(plan: simulate.Plan) -> simulate.Executed:
            raise CapturedPlan(plan)

        with patch.object(simulate, "execute_game", side_effect=stop):
            try:
                builder()
            except CapturedPlan as caught:
                return caught.plan
        raise AssertionError("builder did not reach execute_game")

    def test_unnamed_controller_inputs_install_their_ai(self) -> None:
        def debug_pairs(plan: simulate.Plan) -> list[list[str]]:
            return [
                list(pair)
                for pair in zip(plan["command"], plan["command"][1:], strict=False)
                if pair[0] == "-d"
            ]

        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            ref_build = root / "ref-build"
            ref_build.mkdir()
            binary = ref_build / "openttd"
            binary.write_bytes(b"ref")
            fake_migration = cast(
                ModuleType,
                SimpleNamespace(
                    REFERENCE_BUILD=ref_build,
                    reference_lock=lambda shared=True: contextlib.nullcontext(),
                    environment=dict,
                ),
            )
            # Without SHARED_HOOKS, unnamed prepare_game installs no AI or -d args.
            bare_dir = root / "bare"
            bare_plan = simulate.prepare_game(
                cast(
                    simulate.Scenario,
                    dict(
                        kind="generate",
                        seed=86,
                        map_log2=7,
                        land_generator=1,
                        ticks=1,
                        aircraft_controller_setup=True,
                        road_setup="flooding",
                        scenario_ai=str(simulate.ROOT / "tools/road-scenario-ai"),
                    ),
                ),
                binary,
                ref_build,
                bare_dir,
                10,
                {},
                False,
            )
            self.assertFalse((bare_dir / "ai").exists())
            self.assertEqual(debug_pairs(bare_plan), [])

            # Production builder: aircraft.prepare (unnamed controller setup game).
            job = simulate.Job(
                {"reference": binary, "candidate": binary},
                {"reference": ref_build, "candidate": ref_build},
                root / "aircraft-ctrl",
                10,
                {},
            )
            ctrl = cast(
                aircraft.Scenario,
                {
                    "name": "aircraft-controller-crash",
                    "kind": "save",
                    "aircraft_control": "crash",
                    "ticks": 1,
                    "scenario_ai": str(simulate.ROOT / "tools/aircraft-controller-ai"),
                },
            )
            ctrl_plan = self._capture_builder_plan(
                lambda: aircraft.prepare(ctrl, job, cast(simulate.Result, {}))
            )
            ai = ctrl_plan["dir"] / "ai/aircraft-controller"
            self.assertEqual(
                (ai / "main.nut").read_bytes(),
                (simulate.ROOT / "tools/aircraft-controller-ai/main.nut").read_bytes(),
            )
            self.assertIn(
                'AIRCRAFT_ACTION <- "none";', (ai / "parameters.nut").read_text()
            )
            self.assertEqual(debug_pairs(ctrl_plan), [["-d", "script=2"]])

            # Production builder: aircraft.prepare_aircraft_save.
            out_air = root / "aircraft-save"
            out_air.mkdir()
            air_plan = self._capture_builder_plan(
                lambda: aircraft.prepare_aircraft_save(fake_migration, out_air, 10)
            )
            self.assertEqual(
                (out_air / "reference-runtime/ai/aircraft-setup/main.nut").read_bytes(),
                (simulate.ROOT / "tools/aircraft-scenario-ai/main.nut").read_bytes(),
            )
            self.assertEqual(debug_pairs(air_plan), [["-d", "script=2"]])

            # Production builder: roads.prepare_crossing ("flooding").
            out_road = root / "road-crossing"
            out_road.mkdir()
            with patch.object(roads.continuation, "native_inputs"):
                road_plan = self._capture_builder_plan(
                    lambda: roads.prepare_crossing(fake_migration, out_road, "flooding")
                )
            road_ai = road_plan["dir"] / "ai/road-crossing"
            self.assertEqual(
                (road_ai / "main.nut").read_bytes(),
                (simulate.ROOT / "tools/road-scenario-ai/setup.nut").read_bytes(),
            )
            self.assertIn(
                'ROAD_SETUP <- "flooding";', (road_ai / "parameters.nut").read_text()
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

    def one_run(
        self, *arguments: str, load_check: bool = False
    ) -> tuple[int, str, list[str]]:
        """A run in its own new directory where every game is a real child that
        hangs, with `load_check` in load_errors' own launch; its exit code, output
        and the folders of the games that ended. Game slots are exclusive, as
        Windows has them."""
        launched: list[str] = []
        sleeper = self.root / "sleeper"
        sleeper.write_text("#!/bin/sh\nexec sleep 60\n")
        sleeper.chmod(0o755)

        def hang(
            scenario: simulate.Scenario,
            _binary: Path,
            build: Path,
            run_dir: Path,
            *_: object,
            **__: object,
        ) -> simulate.Run:
            if load_check:
                own = load_errors.Game(sleeper, build, cast(int, 0.2), {})
                try:
                    load_errors.load_check(own, self.root / "a.sav", run_dir)
                except subprocess.TimeoutExpired:
                    launched.append(run_dir.relative_to(self.root).as_posix())
                    raise
            run_dir.mkdir(parents=True)
            plan = {
                "command": [],
                "dir": run_dir,
                "build": build,
                "env": dict(os.environ),
                "timeout": 0.2,
                "isolate": True,
                "native_threads": True,
                "instructions": None,
            }
            done = game_module.execute_game(cast(simulate.Plan, plan))
            launched.append(run_dir.relative_to(self.root).as_posix())
            return cast(simulate.Run, {**done, "snapshots": [], "trace": [], "log": []})

        # Two runs of one process in one second would share a directory.
        shutil.rmtree(self.root / ".local/simulation", ignore_errors=True)

        def exclusive(
            path: Path, *, shared: bool, label: str
        ) -> contextlib.AbstractContextManager[None]:
            alone = path.name == "game.lock"
            return validation_execution.file_lock(
                path, shared=shared and not alone, label=label
            )

        def sleeping(command: list[str], _folder: Path) -> list[str]:
            return command or [str(sleeper)]

        output = io.StringIO()
        scenarios = [{"name": name, "ticks": 1} for name in "abc"]
        with (
            patch.object(simulation_cli, "ROOT", self.root),
            patch.object(simulation_cli, "scenario_list", return_value=scenarios),
            patch.object(scenario_runner, "run_game", hang),
            patch.object(simulation_cli.candidate_alone, "run_game", hang),
            patch.object(simulation_cli.memcheck, "installed", return_value=True),
            patch.object(game_module, "memcheck_command", sleeping),
            patch.object(game_module, "GAME_LOCK", self.root / "game.lock"),
            patch.object(game_module, "file_lock", exclusive),
            patch.object(simulate, "write_config"),
            patch.object(sys, "argv", ["simulate.py", *arguments]),
            patch.object(configuration, "_current", configuration.configuration()),
            contextlib.redirect_stdout(output),
        ):
            code = simulate.main(self.driver)
        return code, output.getvalue(), launched

    def test_a_local_run_starts_no_game_after_a_hung_one(self) -> None:
        """Ten hung scenarios held a build slot for two hours (#1612, #1604)."""
        self.addCleanup(game_module.HANG_STOP.reset, False)
        one = ["--jobs", "1"]
        for arguments, load_check, seconds in (
            (one, False, 600),
            (one, True, 600),
            ([*one, "--memcheck"], False, 1200),
            # The second worker waits for the slot while the first game hangs.
            (["--jobs", "2"], False, 600),
        ):
            with self.subTest(arguments=arguments, load_check=load_check):
                code, output, launched = self.one_run(*arguments, load_check=load_check)
                self.assertEqual((code, len(launched)), (1, 1), output)
                self.assertIn(f"ran into its limit of {seconds} s", output)
                left = "b, c" if arguments[1] == "1" else "c"
                self.assertIn(f"scenarios not run after it: {left}\n", output)

    def test_the_limit_of_a_game_follows_the_kind_of_run(self) -> None:
        for arguments, sanitize, seconds in (
            ([], False, 600),
            ([], True, 1200),
            (["--soak"], False, 1200),
            (["--soak", "--timeout", "7200"], False, 7200),
        ):
            with self.subTest(arguments=arguments, sanitize=sanitize):
                args = simulation_cli.argument_parser().parse_args(arguments)
                self.assertEqual(simulation_cli.game_seconds(args, sanitize), seconds)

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
                return {
                    "dir": run_dir,
                    "exit": 0,
                    "log": [
                        "ROADCMD rng 0",
                    ],
                    "snapshots": [save],
                }

            # capture_pair with desync=True must wire candidate witnesses and desync.
            capture_scenario: dict[str, Any] = {
                "name": "capture-pair-desync",
                "save": str(save),
                "ticks": 1,
            }
            with patch.object(game_module, "run_game", side_effect=fake_run):
                runs = job.capture_pair(
                    lambda _role: cast(Any, capture_scenario),
                    {"reference": ref_bin, "candidate": cand_bin},
                    root / "out" / "capture",
                    desync=True,
                )
            self.assertEqual(
                seen,
                [("reference", False, True), ("candidate", True, True)],
            )
            with self.assertRaisesRegex(RuntimeError, "branch-witnesses.json"):
                simulate.branch_witnesses(
                    cast(
                        Any, {**capture_scenario, "witnesses": job.counts_witnesses()}
                    ),
                    cast(Any, runs["candidate"]),
                    "candidate",
                    "station",
                    ["stale_restrict"],
                )


class CoordinatorProtocolWatchTests(unittest.TestCase):
    """Scoped fail-fast accept, STUN setup watches, and bounded collision retry (#1719)."""

    # Independently captured OpenTTD 15.3 reference outputs:
    # - Negative STUN_RESULT packets from `client_no_stun` in CI run 53087590120
    #   (`coordinator-protocol-observations.json`, token="nostun", AF_INET6=10 / AF_INET=2).
    CAPTURED_STUN_FAIL_V6 = bytes.fromhex("0d066e6f7374756e000a00")
    CAPTURED_STUN_FAIL_V4 = bytes.fromhex("0d066e6f7374756e000200")
    # - Bind and refusal diagnostics captured directly from pinned OpenTTD 15.3 (`build-reference/openttd`).
    CAPTURED_BIND_V4 = "[2027-01-01 05:15:28] dbg: [net:0] Could not bind socket on 127.0.0.1:59285 (IPv4): Address already in use"
    CAPTURED_BIND_V6 = "[2027-01-01 05:15:28] dbg: [net:0] Could not bind socket on [::1]:53145 (IPv6): Address already in use"
    CAPTURED_BIND_EACCES = "[2027-01-01 05:15:37] dbg: [net:0] Could not bind socket on 127.0.0.1:1 (IPv4): Permission denied"
    # - Direct-connect refusal triplet captured directly from pinned OpenTTD 15.3
    #   (`build-reference/openttd -D -d net=9` receiving `GC_DIRECT_CONNECT(direct, 1)` to a refusing port).
    CAPTURED_DIRECT_REFUSAL = (
        "[2027-01-01 05:31:39] dbg: [net:9] Coordinator::Receive_GC_DIRECT_CONNECT(direct, 1, 127.0.0.1, 46125)",
        "[2027-01-01 05:31:39] dbg: [net:1] Could not connect to 127.0.0.1:46125 (IPv4): Connection refused",
        "[2027-01-01 05:31:39] dbg: [net:9] Coordinator::SendConnectFailure(direct, 1)",
    )
    CAPTURED_EARLY_EXIT_DRIVER = "Error: No such video driver: nonexistent-driver"
    CAPTURED_EARLY_EXIT_LOAD = "[2027-01-01 05:24:27] dbg: [net:0] Loading requested map failed; closing server."

    @staticmethod
    def fake_peer() -> network_protocol.Peer:
        return cast(
            network_protocol.Peer,
            SimpleNamespace(
                condition=threading.Condition(),
                received=[],
                lines=[],
                ended=False,
                process=SimpleNamespace(poll=lambda: None),
            ),
        )

    @staticmethod
    def frame(payload: bytes) -> bytes:
        import struct

        return struct.pack("<H", len(payload) + 2) + payload

    def test_delayed_expected_refusal_does_not_abort_healthy_stun_setup(self) -> None:
        import socket

        from simulation import coordinator_protocol as cp

        network = cp.Network()
        gc_a, gc_b = socket.socketpair()
        peer = self.fake_peer()
        try:
            gc = cp.Connection("server/first", gc_a)

            def drive() -> None:
                # Drain GC_STUN_REQUEST from gc_b.
                gc_b.settimeout(2.0)
                gc_b.recv(4096)
                # Delayed stderr line from an earlier expected refusal (e.g. refused, 7).
                with peer.condition:
                    peer.received.append(
                        "[2027-01-01 04:24:50] dbg: [net:9] Coordinator::SendConnectFailure(refused, 7)"
                    )
                    peer.condition.notify_all()
                time.sleep(0.05)
                s6 = socket.create_connection(("::1", cp.port_of(network.stun6)))
                s4 = socket.create_connection(("127.0.0.1", cp.port_of(network.stun4)))
                try:
                    s6.sendall(self.frame(cp.u8(cp.SERCLI_STUN)))
                    s4.sendall(self.frame(cp.u8(cp.SERCLI_STUN)))
                    # Captured positive STUN_RESULT packets for token "stun" (CI run 53087590120).
                    gc_b.sendall(
                        self.frame(bytes.fromhex("0d067374756e000a01"))
                        + self.frame(bytes.fromhex("0d067374756e000201"))
                    )
                    time.sleep(0.1)
                finally:
                    s6.close()
                    s4.close()

            t = threading.Thread(target=drive, daemon=True)
            t.start()
            stun6, stun4 = network.stun_request(gc, "stun", "server", peer=peer)
            t.join(2.0)
            self.assertEqual(stun6.label, "server/stun6")
            self.assertEqual(stun4.label, "server/stun4")
            # Happy path never reveals peer.lines (#1705 prefix invariant).
            self.assertEqual(peer.lines, [])
        finally:
            gc_a.close()
            gc_b.close()
            network.close()

    def test_live_and_prebuffered_negative_stun_result_abort_immediately(self) -> None:
        import socket

        from simulation import coordinator_protocol as cp

        # Live negative STUN_RESULT (independently captured OpenTTD 15.3 bytes) while waiting on stun6.
        network = cp.Network()
        gc_a, gc_b = socket.socketpair()
        try:
            gc = cp.Connection("server/first", gc_a)

            def fail_live() -> None:
                gc_b.settimeout(2.0)
                gc_b.recv(4096)
                time.sleep(0.03)
                gc_b.sendall(self.frame(self.CAPTURED_STUN_FAIL_V6))

            t = threading.Thread(target=fail_live, daemon=True)
            t.start()
            started = time.monotonic()
            with self.assertRaises(cp.ConnectFailure):
                network.stun_request(gc, "nostun", "server")
            self.assertLess(time.monotonic() - started, 2.0)
            t.join(2.0)
        finally:
            gc_a.close()
            gc_b.close()
            network.close()

        # Pre-buffered negative STUN_RESULT (captured OpenTTD 15.3 bytes) already in gc.packets[gc.taken:].
        network = cp.Network()
        gc_a, gc_b = socket.socketpair()
        try:
            gc = cp.Connection("server/first", gc_a)
            gc.packets.append(self.CAPTURED_STUN_FAIL_V4)
            started = time.monotonic()
            with self.assertRaises(cp.ConnectFailure):
                network.accept(
                    network.stun4,
                    "server/stun4",
                    cp.AcceptWatch(
                        gc=gc,
                        failure_packet=cp.stun_result(
                            "nostun", socket.AF_INET, succeeded=False
                        ),
                    ),
                )
            self.assertLess(time.monotonic() - started, 1.0)
        finally:
            gc_a.close()
            gc_b.close()
            network.close()

    def test_connect_failed_waits_for_bind_line_and_classifies_only_matching_collision(
        self,
    ) -> None:
        import socket

        from simulation import coordinator_protocol as cp

        for label, endpoint, bind_line, expect_collision in (
            ("ipv4-collision", ("127.0.0.1", 59285), self.CAPTURED_BIND_V4, True),
            ("ipv6-collision", ("::1", 53145), self.CAPTURED_BIND_V6, True),
            # Prefix port 5928 must not match captured bind error on port 59285.
            ("wrong-port", ("127.0.0.1", 5928), self.CAPTURED_BIND_V4, False),
            ("other-error", ("127.0.0.1", 1), self.CAPTURED_BIND_EACCES, False),
        ):
            with self.subTest(label=label):
                network = cp.Network()
                gc_a, gc_b = socket.socketpair()
                peer = self.fake_peer()
                try:
                    gc = cp.Connection("server/first", gc_a)

                    def send_failure(
                        line: str = bind_line,
                        sock: socket.socket = gc_b,
                        target: network_protocol.Peer = peer,
                    ) -> None:
                        time.sleep(0.02)
                        # CONNECT_FAILED arrives over TCP before stderr catches up.
                        sock.sendall(self.frame(cp.failure("stun", 1)))
                        time.sleep(0.04)
                        with target.condition:
                            target.received.append(line)
                            target.received.append(
                                "[2027-01-01 04:24:50] dbg: [net:9] Coordinator::SendConnectFailure(stun, 1)"
                            )
                            target.condition.notify_all()

                    t = threading.Thread(target=send_failure, daemon=True)
                    t.start()
                    with self.assertRaises(cp.ConnectFailure) as raised:
                        network.accept(
                            network.game,
                            "server/reused",
                            cp.AcceptWatch(gc=gc, peer=peer, log_start=0).for_attempt(
                                "stun", 1, endpoint
                            ),
                        )
                    t.join(2.0)
                    self.assertEqual(
                        isinstance(raised.exception, cp.PortCollision),
                        expect_collision,
                    )
                    self.assertIn(bind_line, str(raised.exception))
                    self.assertEqual(peer.lines, [])
                finally:
                    gc_a.close()
                    gc_b.close()
                    network.close()

    def test_earlier_client_all_collision_cannot_excuse_later_stun_failure(
        self,
    ) -> None:
        from simulation import coordinator_protocol as cp

        log = [
            self.CAPTURED_BIND_V6,
            "[2027-01-01 04:24:50] dbg: [net:9] Coordinator::SendConnectFailure(all, 2)",
            "[2027-01-01 04:24:50] dbg: [net:9] Stun::OnConnect(): family=10",
            "[2027-01-01 04:24:50] dbg: [net:9] Coordinator::SendConnectFailure(stun, 1)",
        ]
        self.assertFalse(
            cp.bind_collision_in_lines(
                log, "stun", 1, ("::1", 53145), bounded_from_end=True
            )
        )
        log_matching = [
            *log[:-1],
            self.CAPTURED_BIND_V6,
            "[2027-01-01 04:24:50] dbg: [net:9] Coordinator::SendConnectFailure(stun, 1)",
        ]
        self.assertTrue(
            cp.bind_collision_in_lines(
                log_matching, "stun", 1, ("::1", 53145), bounded_from_end=True
            )
        )

    def test_peer_early_exit_unblocks_network_accept_and_revision_masking(
        self,
    ) -> None:
        from simulation import content_protocol as content
        from simulation import coordinator_protocol as cp

        # Peer-side early exit unblocks Network.accept immediately.
        network = cp.Network()
        try:
            peer = self.fake_peer()

            def exit_peer() -> None:
                with peer.condition:
                    peer.ended = True
                    peer.condition.notify_all()

            threading.Timer(0.03, exit_peer).start()
            started = time.monotonic()
            with self.assertRaises(cp.ConnectFailure):
                network.accept(
                    network.coordinator, "server/first", cp.AcceptWatch(peer=peer)
                )
            self.assertLess(time.monotonic() - started, 1.0)
        finally:
            network.close()

        # Revision masking keeps SERVER_UPDATE and SERVER_GAME_INFO equal across builds
        # while preserving NST_GRFID_MD5_NAME before `<revision>`.
        ref_info = content.GameInfo(7, revision=b"15.3").encode()
        cand_info = content.GameInfo(7, revision=b"20270102-rust-g0123456789").encode()
        ref_update = cp.packet_line(
            cp.u8(cp.SERVER_UPDATE) + cp.u8(6) + ref_info, "server/first"
        )
        cand_update = cp.packet_line(
            cp.u8(cp.SERVER_UPDATE) + cp.u8(6) + cand_info, "server/first"
        )
        self.assertEqual(ref_update, cand_update)
        self.assertIn("<revision>", ref_update)
        self.assertEqual(
            ref_update[len("3 06" + "07") + 16 :][:2],
            f"{cp.NST_GRFID_MD5_NAME:02x}",
        )
        self.assertEqual(
            cp.packet_line(cp.u8(cp.SERVER_GAME_INFO) + ref_info, "server/direct"),
            cp.packet_line(cp.u8(cp.SERVER_GAME_INFO) + cand_info, "server/direct"),
        )
        join_connect = cp.u8(cp.CLIENT_CONNECT) + cp.u8(6) + cp.text("+served")
        self.assertEqual(
            cp.packet_line(join_connect, "joiner"),
            f"{cp.CLIENT_CONNECT} {join_connect[1:].hex()}",
        )

    def test_retry_bounds_fresh_folders_and_cleanup_gate(self) -> None:
        from simulation import coordinator_protocol as cp

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seen_folders: list[str] = []

            def flaky_serve(
                _binary: Path, folder: Path, _timeout: int, _env: dict[str, str]
            ) -> dict[str, Any]:
                seen_folders.append(folder.name)
                if len(seen_folders) < 2:
                    raise cp.PortCollision("collision")
                return {"server": {}, "joiner": {}}

            with patch.object(cp, "_serve_once", side_effect=flaky_serve):
                result = cp.serve(root / "bin", root / "sess", 10, {})
            self.assertEqual(seen_folders, ["attempt-0", "attempt-1"])
            self.assertIn("server", result)

            # Plain ConnectFailure is never retried.
            seen_folders.clear()

            def non_collision(*_args: object) -> dict[str, Any]:
                seen_folders.append("called")
                raise cp.ConnectFailure("broken")

            with (
                patch.object(cp, "_serve_once", side_effect=non_collision),
                self.assertRaises(cp.ConnectFailure),
            ):
                cp.serve(root / "bin", root / "sess2", 10, {})
            self.assertEqual(seen_folders, ["called"])

            # Cleanup failure inside _serve_once raises StepExpired and prevents retry.
            seen_folders.clear()

            def stuck_cleanup(_peers: object) -> list[str]:
                return ["peer still running"]

            with (
                patch.object(cp.core, "game_slot", contextlib.nullcontext),
                patch.object(
                    cp,
                    "start_server",
                    side_effect=cp.PortCollision("collision"),
                ),
                patch.object(cp, "clean_up", side_effect=stuck_cleanup),
                self.assertRaisesRegex(cp.StepExpired, "cleanup: peer still running"),
            ):
                cp.serve(root / "bin", root / "sess3", 10, {})


class NetPreloadIntegrationTests(unittest.TestCase):
    """Exercise the built `libopenttd_net_preload.so` exports under `LD_PRELOAD`."""

    @unittest.skipUnless(sys.platform == "linux", "LD_PRELOAD test is Linux-only")
    def test_built_preload_shifted_clock_timeout_and_game_thread_ordering(self) -> None:
        import struct

        from simulation import preload

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            so_path = preload.library(
                preload.NET_PRELOAD_SOURCE,
                "openttd_net_preload",
                root / "preload",
                dict(os.environ),
            )
            clock_file = root / "clock.bin"
            # Shift CLOCK_MONOTONIC by +10 s so any Condvar/user-clock leak would
            # stretch the 2 s resolver timeout past 10 s instead of expiring at ~2 s.
            clock_file.write_bytes(struct.pack("<q", 10))
            env = {
                **os.environ,
                "LD_PRELOAD": str(so_path),
                "OPENTTD_NET_LOOPBACK": "1",
                "OPENTTD_NET_CLOCK_FILE": str(clock_file),
            }

            expiry_script = """
import ctypes, json, socket, threading

class TimeSpec(ctypes.Structure):
    _fields_ = [("tv_sec", ctypes.c_long), ("tv_nsec", ctypes.c_long)]

libc = ctypes.CDLL(None)
libc.pthread_self.restype = ctypes.c_ulong
libc.pthread_setname_np.argtypes = [ctypes.c_ulong, ctypes.c_char_p]
libc.clock_gettime.argtypes = [ctypes.c_int, ctypes.POINTER(TimeSpec)]

game_ready = threading.Event()
stop_game = threading.Event()

def game_worker():
    libc.pthread_setname_np(libc.pthread_self(), b"ottd:game")
    game_ready.set()
    stop_game.wait()

gt = threading.Thread(target=game_worker)
gt.start()
game_ready.wait()

ts = TimeSpec()
assert libc.clock_gettime(1, ctypes.byref(ts)) == 0
shifted = ts.tv_sec + ts.tv_nsec / 1e9

hosts = []
def resolver_worker():
    libc.pthread_setname_np(libc.pthread_self(), b"ottd:resolve")
    infos = socket.getaddrinfo("localhost", 80, socket.AF_UNSPEC, socket.SOCK_STREAM)
    hosts.extend(info[4][0] for info in infos)

rt = threading.Thread(target=resolver_worker)
rt.start()
rt.join()
stop_game.set()
gt.join()
print(json.dumps({"shifted": shifted, "hosts": hosts}))
"""
            started = time.monotonic()
            proc = subprocess.run(
                [sys.executable, "-c", expiry_script],
                env=env,
                capture_output=True,
                text=True,
                timeout=15,
                check=True,
            )
            elapsed = time.monotonic() - started
            data = json.loads(proc.stdout)
            # Clock interposition shifted CLOCK_MONOTONIC by +10 s, yet the resolver
            # expired on the unshifted kernel 2 s deadline (not ~12 s).
            self.assertGreaterEqual(data["shifted"] - started, 8.0)
            self.assertGreaterEqual(elapsed, 1.8)
            self.assertLess(elapsed, 4.5)
            self.assertIn("RESOLVE expired", proc.stderr)
            self.assertEqual(data["hosts"], ["::1", "127.0.0.1"])

            ordering_script = """
import ctypes, json, socket, threading, time

class TimeSpec(ctypes.Structure):
    _fields_ = [("tv_sec", ctypes.c_long), ("tv_nsec", ctypes.c_long)]

libc = ctypes.CDLL(None)
libc.pthread_self.restype = ctypes.c_ulong
libc.pthread_setname_np.argtypes = [ctypes.c_ulong, ctypes.c_char_p]
libc.clock_gettime.argtypes = [ctypes.c_int, ctypes.POINTER(TimeSpec)]

game_ready = threading.Event()
turn_now = threading.Event()
resolver_started = threading.Event()
resolver_done = threading.Event()
hosts = []

def game_worker():
    libc.pthread_setname_np(libc.pthread_self(), b"ottd:game")
    game_ready.set()
    turn_now.wait()
    ts = TimeSpec()
    while not resolver_done.is_set():
        assert libc.clock_gettime(1, ctypes.byref(ts)) == 0
        time.sleep(0.01)

def resolver_worker():
    libc.pthread_setname_np(libc.pthread_self(), b"ottd:resolve")
    resolver_started.set()
    infos = socket.getaddrinfo("localhost", 80, socket.AF_UNSPEC, socket.SOCK_STREAM)
    hosts.extend(info[4][0] for info in infos)
    resolver_done.set()

gt = threading.Thread(target=game_worker)
gt.start()
game_ready.wait()

rt = threading.Thread(target=resolver_worker)
rt.start()
resolver_started.wait()

# Display/main thread reads CLOCK_MONOTONIC repeatedly while ottd:game is idle;
# it must NOT release the resolver barrier.
ts = TimeSpec()
for _ in range(12):
    assert libc.clock_gettime(1, ctypes.byref(ts)) == 0
    time.sleep(0.02)
released_by_display = resolver_done.is_set()

# Now let ottd:game take a single clock_gettime turn; resolver must release at once.
turn_now.set()
released_by_game = resolver_done.wait(1.0)
gt.join()
rt.join()
print(json.dumps({
    "released_by_display": released_by_display,
    "released_by_game": released_by_game,
    "hosts": hosts,
}))
"""
            proc2 = subprocess.run(
                [sys.executable, "-c", ordering_script],
                env=env,
                capture_output=True,
                text=True,
                timeout=15,
                check=True,
            )
            data2 = json.loads(proc2.stdout)
            self.assertFalse(data2["released_by_display"])
            self.assertTrue(data2["released_by_game"])
            self.assertEqual(data2["hosts"], ["::1", "127.0.0.1"])
            self.assertIn("RESOLVE ordered", proc2.stderr)
            self.assertNotIn("RESOLVE expired", proc2.stderr)

    @unittest.skipUnless(sys.platform == "linux", "LD_PRELOAD test is Linux-only")
    def test_built_preload_lifecycle_sync_and_sdl_control_hooks(self) -> None:
        from simulation import preload

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            so_path = preload.library(
                preload.NET_PRELOAD_SOURCE,
                "openttd_net_preload",
                root / "preload",
                dict(os.environ),
            )
            # 1. Thread-name logging, save-thread hold + exact pthread_join marker, and
            #    server live-tick hold armed by flushed commands-out.log.
            hold_dir = root / "server"
            (hold_dir / "save/autosave").mkdir(parents=True)
            (hold_dir / "hold-save").touch()
            (hold_dir / "hold-ticks").touch()
            for fifo in ("save-1-release", "tick-1-release", "tick-2-release"):
                os.mkfifo(hold_dir / fifo)

            server_script = """
import ctypes, os, pathlib, threading, time

libc = ctypes.CDLL(None)
libc.pthread_self.restype = ctypes.c_ulong
libc.pthread_setname_np.argtypes = [ctypes.c_ulong, ctypes.c_char_p]
libc.pthread_create.argtypes = [
    ctypes.POINTER(ctypes.c_ulong), ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p
]
libc.pthread_join.argtypes = [ctypes.c_ulong, ctypes.POINTER(ctypes.c_void_p)]
libc.fwrite.argtypes = [ctypes.c_void_p, ctypes.c_size_t, ctypes.c_size_t, ctypes.c_void_p]
libc.fwrite.restype = ctypes.c_size_t
stderr_p = ctypes.c_void_p.in_dll(libc, "stderr")

HOLD_DIR = pathlib.Path(os.environ["OPENTTD_NET_HOLD_SAVE_DIR"])
joining = threading.Event()

@ctypes.CFUNCTYPE(ctypes.c_void_p, ctypes.c_void_p)
def save_worker(_arg):
    libc.pthread_setname_np(libc.pthread_self(), b"ottd:savegame")
    return None

tid = ctypes.c_ulong(0)
assert libc.pthread_create(ctypes.byref(tid), None, save_worker, None) == 0

def release_fifos():
    joining.wait(5.0)
    time.sleep(0.1)
    with open(HOLD_DIR / "save-1-release", "w") as f:
        f.write("release\\n")
    with open(HOLD_DIR / "tick-1-release", "w") as f:
        f.write("release\\n")
    with open(HOLD_DIR / "tick-2-release", "w") as f:
        f.write("release\\n")

rel = threading.Thread(target=release_fifos, daemon=True)
rel.start()
# Wait until save_worker has removed hold-save (so HELD_SAVE_THREAD is set) before pthread_join.
while (HOLD_DIR / "hold-save").exists():
    time.sleep(0.01)
joining.set()
assert libc.pthread_join(tid, None) == 0

def emit(line: bytes):
    libc.fwrite(line, 1, len(line), stderr_p)

# Pre-unpause SendSync (captured OpenTTD 15.3 format) must not arm holds.
REAL_SEND_SYNC = "[2027-01-02 13:59:54] dbg: [net:9] client[2] SendSync(), frame_counter=45, sync_seed_1=1058554203\\n"
for cid in (2, 3):
    emit(REAL_SEND_SYNC.replace("client[2]", f"client[{cid}]").encode())
# Flush real captured OpenTTD commands-out.log unpause entry and emit 9 live frames (46..54).
(HOLD_DIR / "save/autosave/commands-out.log").write_text(
    "[2027-01-02 13:59:01] cmd: 000b26de; 2c; ff; 00000047; 00000000; 0100 (CmdPause)\\n"
    "[2027-01-02 13:59:03] cmd: 000b26de; 2c; ff; 00000047; 00000000; 0000 (CmdPause)\\n"
    "[2027-01-02 13:59:03] msg: 000b26de; 2c; \\u200e*** Game unpaused (manual)\\n"
)
for frame in range(46, 55):
    for cid in (2, 3):
        emit(
            REAL_SEND_SYNC.replace("client[2]", f"client[{cid}]")
            .replace("frame_counter=45", f"frame_counter={frame}")
            .encode()
        )
rel.join(5.0)
assert not rel.is_alive()
"""
            proc_server = subprocess.run(
                [sys.executable, "-c", server_script],
                env={
                    **os.environ,
                    "LD_PRELOAD": str(so_path),
                    "OPENTTD_NET_LOG_THREADS": "1",
                    "OPENTTD_NET_HOLD_SAVE_DIR": str(hold_dir),
                    "OPENTTD_NET_HOLD_TICKS_DIR": str(hold_dir),
                },
                capture_output=True,
                text=True,
                timeout=15,
                check=True,
            )
            self.assertIn("THREAD506 started ottd:savegame", proc_server.stderr)
            self.assertIn("NET574 save held", proc_server.stderr)
            self.assertIn("NET574 save awaited", proc_server.stderr)
            self.assertIn("NET574 held 49", proc_server.stderr)
            self.assertIn("NET574 held 54", proc_server.stderr)

            # 2. Client sync turn-completion (ignoring partial probe reads) + SDL console/password/fast-forward.
            cmd_file = root / "sdl-cmd.txt"
            client_script = """
import ctypes, json, os, pathlib, socket, struct

libc = ctypes.CDLL(None)
libc.pthread_self.restype = ctypes.c_ulong
libc.pthread_setname_np.argtypes = [ctypes.c_ulong, ctypes.c_char_p]
libc.fwrite.argtypes = [ctypes.c_void_p, ctypes.c_size_t, ctypes.c_size_t, ctypes.c_void_p]
libc.fwrite.restype = ctypes.c_size_t
libc.select.argtypes = [ctypes.c_int, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p]
libc.select.restype = ctypes.c_int
stderr_p = ctypes.c_void_p.in_dll(libc, "stderr")

libc.pthread_setname_np(libc.pthread_self(), b"ottd:game")

a, b = socket.socketpair()
a.setblocking(False)
b.setblocking(False)
fd = a.fileno()

def fdset(with_fd: bool):
    buf = bytearray(128)
    if with_fd:
        buf[fd // 8] |= 1 << (fd % 8)
    return (ctypes.c_char * 128).from_buffer(buf)

def emit(line: bytes):
    libc.fwrite(line, 1, len(line), stderr_p)

tv = struct.pack("ll", 0, 0)
# Verbatim lines captured from pinned OpenTTD 15.3 with `-d net=9,desync=1`.
REAL_RECV_SYNC = "[2027-01-02 13:59:54] dbg: [net:9] Client::Receive_SERVER_SYNC(): sync_frame=45, sync_seed_1=1058554203\\n"
REAL_RECV_MOVE = "[2027-01-02 14:00:31] dbg: [net:9] Client::Receive_SERVER_MOVE(): client_id=2, company_id=255\\n"
emit(REAL_RECV_SYNC.encode())

# First select emits NET574 synced 45 and enters WaitProbe(45).
r1, w1 = fdset(True), fdset(True)
assert libc.select(fd + 1, ctypes.byref(r1), ctypes.byref(w1), None, tv) >= 1
# Deliver only 1 byte of the probe packet across two select() turns (short TCP read):
# must NOT emit NET574 confirmed 45 before the complete probe sentinel is handled.
b.sendall(b"\\x05")
r2, w2 = fdset(True), fdset(True)
assert libc.select(fd + 1, ctypes.byref(r2), ctypes.byref(w2), None, tv) >= 1
assert a.recv(1) == b"\\x05"
r3, w3 = fdset(True), fdset(True)
assert libc.select(fd + 1, ctypes.byref(r3), ctypes.byref(w3), None, tv) >= 1
# Send remaining bytes and run Receive_SERVER_MOVE sentinel for wrong tag (44): still not confirmed.
b.sendall(b"rest")
assert a.recv(4) == b"rest"
emit(REAL_RECV_MOVE.replace("client_id=2", f"client_id={0x57400000 | 44}").encode())
r4, w4 = fdset(True), fdset(True)
assert libc.select(fd + 1, ctypes.byref(r4), ctypes.byref(w4), None, tv) >= 1
emit(b"PROBE_PARTIAL_DONE\\n")
# Complete probe FRAME(46) + sentinel SERVER_MOVE(0x5740002d, 255) handled on game thread.
emit(REAL_RECV_MOVE.replace("client_id=2", f"client_id={0x57400000 | 45}").encode())
# Next game-thread select after GameLoop(46) emits NET574 confirmed 45.
r5, w5 = fdset(True), fdset(True)
assert libc.select(fd + 1, ctypes.byref(r5), ctypes.byref(w5), None, tv) >= 1
a.close()
b.close()

# SDL fast-forward keyboard state & console/password event injection.
preload_cdll = ctypes.CDLL(None)
preload_cdll.SDL_GetKeyboardState.argtypes = [ctypes.POINTER(ctypes.c_int)]
preload_cdll.SDL_GetKeyboardState.restype = ctypes.POINTER(ctypes.c_uint8)
preload_cdll.SDL_PollEvent.argtypes = [ctypes.c_void_p]
preload_cdll.SDL_PollEvent.restype = ctypes.c_int
preload_cdll.SDL_StartTextInput.argtypes = []
preload_cdll.SDL_StopTextInput.argtypes = []

nkeys = ctypes.c_int(0)
keys = preload_cdll.SDL_GetKeyboardState(ctypes.byref(nkeys))
assert nkeys.value == 512 and keys[43] == 1 and keys[42] == 0

cmd_path = pathlib.Path(os.environ["OPENTTD_NET_SDL_CMD_FILE"])
cmd_path.write_text("1 console say hi\\n")
ev = (ctypes.c_uint8 * 56)()
types = []
while preload_cdll.SDL_PollEvent(ctypes.byref(ev)):
    types.append(struct.unpack_from("<I", bytes(ev), 0)[0])
# Password waits until SDL_StartTextInput() marks TEXT_INPUT_ACTIVE.
cmd_path.write_text("2 password secret\\n")
assert preload_cdll.SDL_PollEvent(ctypes.byref(ev)) == 0
preload_cdll.SDL_StartTextInput()
pw_types = []
while preload_cdll.SDL_PollEvent(ctypes.byref(ev)):
    pw_types.append(struct.unpack_from("<I", bytes(ev), 0)[0])
preload_cdll.SDL_StopTextInput()
print(json.dumps({"types": types, "pw_types": pw_types}))
"""
            sdl_stub_rs = root / "sdl_stub.rs"
            sdl_stub_rs.write_text(
                '#[unsafe(no_mangle)] pub extern "C" fn SDL_StartTextInput() {}\n'
                '#[unsafe(no_mangle)] pub extern "C" fn SDL_StopTextInput() {}\n'
                '#[unsafe(no_mangle)] pub extern "C" fn SDL_PollEvent(_: *mut u8) -> i32 { 0 }\n'
                '#[unsafe(no_mangle)] pub extern "C" fn SDL_GetKeyboardState(_: *mut i32) -> *const u8 {\n'
                "    std::ptr::null()\n"
                "}\n",
                encoding="utf-8",
            )
            sdl_stub_so = preload.library(
                sdl_stub_rs,
                "sdl_stub",
                root / "sdl-stub",
                dict(os.environ),
            )
            proc_client = subprocess.run(
                [sys.executable, "-c", client_script],
                env={
                    **os.environ,
                    "LD_PRELOAD": f"{so_path}:{sdl_stub_so}",
                    "OPENTTD_NET_CLIENT_SYNC_LOG": "1",
                    "OPENTTD_NET_SDL_CMD_FILE": str(cmd_file),
                    "OPENTTD_NET_FAST_FORWARD": "1",
                },
                capture_output=True,
                text=True,
                timeout=15,
                check=True,
            )
            self.assertEqual(proc_client.stderr.count("NET574 synced 45"), 1)
            self.assertEqual(proc_client.stderr.count("NET574 confirmed 45"), 1)
            self.assertLess(
                proc_client.stderr.index("PROBE_PARTIAL_DONE"),
                proc_client.stderr.index("NET574 confirmed 45"),
            )
            self.assertIn("NET574 action 1", proc_client.stderr)
            self.assertIn("NET574 action 2", proc_client.stderr)
            ev_data = json.loads(proc_client.stdout)
            # Console batch: GRAVE (0x300), TEXTINPUT (0x303), RETURN (0x300), GRAVE (0x300).
            self.assertEqual(ev_data["types"], [0x300, 0x303, 0x300, 0x300])
            # Password batch: TEXTINPUT (0x303), RETURN (0x300).
            self.assertEqual(ev_data["pw_types"], [0x303, 0x300])

    def test_content_protocol_dedicated_port_binds_dedicated_host_tcp_and_udp(
        self,
    ) -> None:
        import socket

        from simulation import content_protocol as content

        port = content._free_dedicated_port()
        with (
            socket.socket(socket.AF_INET, socket.SOCK_STREAM) as tcp,
            socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as udp,
        ):
            tcp.bind((content.DEDICATED_HOST, port))
            udp.bind((content.DEDICATED_HOST, port))
        self.assertNotEqual(content.DEDICATED_HOST, "127.0.0.1")

        # Deterministic check that a port already in `avoid` (e.g. `ctx.ports`) is skipped.
        real_socket = socket.socket
        collided = False

        class _CollidingOnce(real_socket):
            def getsockname(self) -> tuple[str, int]:
                nonlocal collided
                host, sock_port = super().getsockname()[:2]
                if self.type == socket.SOCK_STREAM and not collided:
                    collided = True
                    return (host, 54321)
                return (host, int(sock_port))

        with patch.object(content.socket, "socket", _CollidingOnce):
            picked = content._free_dedicated_port({54321})
        self.assertTrue(collided)
        self.assertNotEqual(picked, 54321)


if __name__ == "__main__":
    unittest.main()
