#!/usr/bin/env python3
"""Exercise instruction speed accounting, reference counts, and speed passes."""

import contextlib
import io
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import unittest
import unittest.mock
from pathlib import Path
from types import SimpleNamespace
from typing import Any, cast
from unittest.mock import patch

from code_lines import without_comments
from simulation import (
    cli as simulation_cli,
)
from simulation import core as simulate
from simulation import (
    game as game_module,
)
from simulation import instructions as ir
from simulation import (
    reference_counts,
    registry,
    runtime,
    scenario_runner,
)
from simulation.instructions import SPEED_BUDGETS, speed_budget

import migration

simulate.scenario_modules()


def _rewrite_unlinked(path: Path, data: bytes) -> None:
    path.unlink()
    path.write_bytes(data)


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

    @staticmethod
    def _build_nested_scope_probe(root: Path) -> tuple[Path, Path, Path]:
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
        return source, binary, run

    def _collect_frozen_probe_counts(
        self,
        scenario: simulate.Scenario,
        context: tuple[Path, Path, Path, dict[str, str]],
    ) -> list[int]:
        binary, root, run, env = context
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

        def collect(
            case: simulate.Scenario,
            binaries: dict[str, Path],
            builds: dict[str, Path],
            out: Path,
            *args: object,
        ) -> None:
            self.assertTrue(args[-1])
            frozen = binaries["candidate"]
            frozen_context = frozen, builds["candidate"], run, env
            for reference in (True, False):
                for kind in ("save", "generate"):
                    case = cast(simulate.Scenario, dict(scenario, kind=kind))
                    command, _ = ir.prepare(
                        case, [str(frozen)], *frozen_context, reference
                    )
                    subprocess.run(command, env=env, check=True)
                    counts.append(ir.count(run / "callgrind.out"))
                    (run / "callgrind.out").unlink()
                    (run / "callgrind.log").unlink()
            _rewrite_unlinked(frozen, frozen.read_bytes() + b"changed")
            with self.assertRaisesRegex(ValueError, "stale instruction build"):
                ir.prepare(case, [str(frozen)], *frozen_context, False)
            (builds["candidate"] / "instruction-build.json").unlink()
            with self.assertRaises(FileNotFoundError):
                ir.prepare(case, [str(frozen)], *frozen_context, False)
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
        return counts

    def _assert_identity_tracking(
        self,
        scenario: simulate.Scenario,
        context: tuple[Path, Path, Path, dict[str, str]],
        valgrind: Path,
    ) -> None:
        binary, root, run, env = context
        baseline = ir.identity(scenario, *context, valgrind)
        candidate_identity = ir.identity(scenario, *context, valgrind, reference=False)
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
                valgrind,
            )
            self.assertNotEqual(baseline, changed)
        # Worktree paths in CMake bookkeeping must not change the identity.
        (root / "regression").mkdir()
        bookkeeping = root / "regression/CTestTestfile.cmake"
        bookkeeping.write_text("/worktree-a")
        previous = ir.identity(scenario, *context, valgrind)
        bookkeeping.write_text("/worktree-b")
        self.assertEqual(previous, ir.identity(scenario, *context, valgrind))
        for name in (
            "probe.cpp",
            "CMakeCache.txt",
            ".cargo/config.toml",
            "run/script",
            "regression/main.nut",
        ):
            previous = ir.identity(scenario, *context, valgrind)
            with (root / name).open("ab") as asset:
                asset.write(b"changed")
            ir.record_build(root, root, "reference", env)
            current = ir.identity(scenario, *context, valgrind)
            self.assertNotEqual(previous, current)
        with binary.open("ab") as asset:
            asset.write(b"changed")
        with self.assertRaisesRegex(ValueError, "stale instruction build"):
            ir.identity(scenario, *context, valgrind)
        ir.record_build(root, root, "reference", env)
        refreshed = ir.identity(scenario, *context, valgrind)
        self.assertEqual(current["compatible"], refreshed["compatible"])
        self.assertNotEqual(current["executable"], refreshed["executable"])

    def _assert_valgrind_tool_identity(
        self,
        scenario: simulate.Scenario,
        context: tuple[Path, Path, Path, dict[str, str]],
        valgrind: Path,
    ) -> None:
        binary, root, run, env = context
        tools = root / "valgrind-tools"
        tools.mkdir()
        for path in Path(env["VALGRIND_LIB"]).glob("memcheck-*"):
            (tools / path.name).symlink_to(path)
        tool_context = binary, root, run, dict(env, VALGRIND_LIB=str(tools))
        for name in ("callgrind-test", "vgpreload_core-test.so"):
            (tools / name).write_bytes(b"original")
        for name in ("callgrind-test", "vgpreload_core-test.so"):
            previous = ir.identity(scenario, *tool_context, valgrind)
            (tools / name).write_bytes(b"changed")
            self.assertNotEqual(
                previous, ir.identity(scenario, *tool_context, valgrind)
            )
        (tools / "vgpreload_core-test.so").unlink()
        with self.assertRaisesRegex(ValueError, "incomplete selected Valgrind"):
            ir.identity(scenario, *tool_context, valgrind)

    def _assert_profile_and_semantic_rejections(self, run: Path) -> None:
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

    def test_real_nested_scope_extraction_identity_and_semantic_rejection(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source, binary, run = self._build_nested_scope_probe(root)
            scenario = cast(
                simulate.Scenario,
                dict(
                    name=next(iter(SPEED_BUDGETS)),
                    kind="save",
                    ticks=1,
                    save=str(source),
                ),
            )
            env = dict(
                migration.environment(), VALGRIND_OPTS="--toggle-collect=StateGameLoop*"
            )
            ir.record_build(root, root, "reference", env)
            context = binary, root, run, env
            counts = self._collect_frozen_probe_counts(scenario, context)
            # Wildcard nested toggle loses this work.
            for play, generation in (counts[:2], counts[2:]):
                self.assertGreater(play, 50000)
                self.assertGreater(generation, play * 2)
            command, _ = ir.prepare(scenario, [str(binary)], *context, False)
            valgrind = Path(command[0])
            self._assert_identity_tracking(scenario, context, valgrind)
            self._assert_valgrind_tool_identity(scenario, context, valgrind)
            self._assert_profile_and_semantic_rejections(run)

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
            *args: object, details: ir.IdentityDetails | None = None
        ) -> tuple[list[str], ir.StocktakeRecord]:
            command = cast(list[str], args[1])
            binary = cast(str, args[2])
            reference = cast(bool, args[6])
            raw_details = args[7] if len(args) > 7 else details
            calls.append((binary, reference))
            # As instructions.prepare: details are collected always.
            found = (
                cast(ir.IdentityDetails, raw_details)
                if raw_details is not None
                else cast(ir.IdentityDetails, {})
            )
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

    @unittest.skipUnless(sys.platform == "linux", "Linux /proc task signal masks")
    def test_hold_blocks_stop_signals_on_watch_thread(self) -> None:
        """Stop signals must land on the main thread, never the watch or
        benchmark watchdog threads (#1742)."""
        from simulation import speed

        def blocked_mask(tid: int) -> int:
            status = Path(f"/proc/self/task/{tid}/status").read_text()
            match = re.search(r"^SigBlk:\s*([0-9a-fA-F]+)$", status, re.M)
            assert match is not None
            return int(match.group(1), 16)

        with tempfile.TemporaryDirectory() as directory:
            hold = speed.Hold(Path(directory) / "observations.jsonl")
            before_main = signal.pthread_sigmask(signal.SIG_BLOCK, ())
            with patch.object(hold, "scan", return_value={}):
                hold.start()
                try:
                    self.assertEqual(
                        signal.pthread_sigmask(signal.SIG_BLOCK, ()), before_main
                    )
                    assert hold.thread is not None
                    assert hold.thread.native_id is not None
                    watch_mask = blocked_mask(hold.thread.native_id)
                    for sig in (*speed.STOPS, signal.SIGINT):
                        self.assertTrue(
                            watch_mask & (1 << (int(sig) - 1)),
                            f"watch thread did not block {sig.name}",
                        )
                finally:
                    hold.release()

            # Real benchmark_run() watchdog must also block stop signals.
            existing = {entry.name for entry in Path("/proc/self/task").iterdir()}
            probe = (
                "import os, re, sys, time\n"
                "from pathlib import Path\n"
                "known = set(sys.argv[1:])\n"
                "tasks = Path(f'/proc/{os.getppid()}/task')\n"
                "limit = time.monotonic() + 10\n"
                "while time.monotonic() < limit:\n"
                "    extra = [p for p in tasks.iterdir() if p.name not in known]\n"
                "    if extra:\n"
                "        status = (extra[0] / 'status').read_text()\n"
                "        match = re.search(r'^SigBlk:\\s*([0-9a-fA-F]+)$', status, re.M)\n"
                "        assert match is not None\n"
                "        print(match.group(1), flush=True)\n"
                "        sys.exit(0)\n"
                "    time.sleep(0.005)\n"
                "sys.exit(1)\n"
            )
            out = Path(directory) / "watchdog.out"
            with out.open("wb") as handle:
                completed = game_module.benchmark_run(
                    [sys.executable, "-c", probe, *sorted(existing)],
                    timeout=30,
                    cwd=Path(directory),
                    env=os.environ,
                    stdout=handle,
                    stderr=subprocess.STDOUT,
                )
            self.assertEqual(completed.returncode, 0, out.read_text())
            self.assertEqual(signal.pthread_sigmask(signal.SIG_BLOCK, ()), before_main)
            watchdog_mask = int(out.read_text().strip(), 16)
            for sig in (*speed.STOPS, signal.SIGINT):
                self.assertTrue(
                    watchdog_mask & (1 << (int(sig) - 1)),
                    f"benchmark watchdog did not block {sig.name}",
                )

    @unittest.skipUnless(sys.platform == "linux", "Linux process states")
    def test_a_stop_from_outside_releases_the_held_processes(self) -> None:
        """The real collector, whose first timed game never ends, holds one
        harmless process; the stop must leave that process running."""
        code = (
            "import os, signal, sys\n"
            "signal.signal(signal.SIGHUP, signal.SIG_DFL)  # nohup's is kept\n"
            "from pathlib import Path\n"
            "from simulation import core, game, speed\n"
            "held = int(sys.argv[2])\n"
            "real = speed.processes\n"
            "speed.processes = lambda: {\n"
            "    pid: dict(row, comm='cc1' if pid == held else 'other')\n"
            "    for pid, row in real().items()\n"
            "}\n"
            "core.prepare_game = lambda *args, **kwargs: None\n"
            "def play(plan):\n"
            "    game.benchmark_run(\n"
            "        [sys.executable, '-c', \"import time; print('playing', flush=True); time.sleep(600)\"],\n"
            "        timeout=600,\n"
            "        cwd=Path(sys.argv[1]),\n"
            "        env=os.environ,\n"
            "        stdout=sys.stdout,\n"
            "        stderr=sys.stderr,\n"
            "    )\n"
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

    def _assert_hold_rejection_cases(
        self, out: Path, manifest: dict[str, Any], group_count: int
    ) -> None:
        from simulation import speed

        names = list(manifest["identities"])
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
                    processes.return_value = {123: dict(row, ticks=ticks, state=state)}
                    before = hold.scan(before, 2)
                    processes.return_value = {}
                    hold.scan(before, 2)
                    hold.release()
                entries = [json.loads(line) for line in log.read_text().splitlines()]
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
                            speed.summarize(out, manifest, names, group_count)
                        self.assertFalse((out / "anchors.json").exists())
                        self.assertEqual(printed.getvalue(), "")
                    else:
                        self.assertEqual(
                            speed.summarize(out, manifest, names, group_count), 0
                        )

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
            self._assert_hold_rejection_cases(out, manifest, len(groups))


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
        self.assertNotIn("rail-service-switch", ir.PROFILED)
        with (
            patch.object(ir, "identity", side_effect=AssertionError("identity")),
            patch.object(ir, "budget", side_effect=AssertionError("budget")),
        ):
            result = self.count("rail-service-switch", ir.Profiling.PASS_COUNT)
        self.assertTrue(result["passed"], result["problems"])
        profile = self.out / "runs/rail-service-switch/plain/candidate/callgrind.out"
        self.assertEqual(
            result["instruction_speed"],
            {"candidate": {"Ir": 50, "profile": str(profile)}},
        )
        self.assertTrue(profile.is_file())  # Kept for the brief's attribution.
        self.assertEqual(result["plain_speed"]["samples"], [])

    def test_a_relinked_scenario_executable_is_counted(self) -> None:
        """An injected relinked executable (for a command scenario whose adapter
        binary no instruction build records) is still counted."""
        relinked: dict[str, Path] = {
            role: self.out / "adapter" / role for role in simulate.ROLES
        }
        result = self.count(
            "rail-service-switch", ir.Profiling.PASS_COUNT, executables=relinked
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
                result = self.count("rail-service-switch", ir.Profiling.PASS_COUNT)
                self.assertFalse(result["passed"])
                self.assertNotIn("instruction_speed", result)
                self.assertRegex(
                    result["problems"][-1],
                    "not a pass count" if case == "difference" else "callgrind|Ir",
                )

    def test_only_the_final_candidate_runs_under_callgrind(self) -> None:
        scenario = cast(simulate.Scenario, {"kind": "play"})
        result = self.count(
            "rail-service-switch", ir.Profiling.PASS_COUNT, prepared=False
        )
        self.assertTrue(result["passed"], result["problems"])
        candidate, reference = self.commands["candidate"], self.commands["reference"]
        folder = self.out / "runs/rail-service-switch/plain/candidate"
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
            child("--pass-count", *sha, "--list", "rail-service-switch")[:2],
            (0, "rail-service-switch\n"),
        )
        for argv in (["--pass-count"], list(sha)):
            code, _, errors = child(*argv, "--list", "rail-service-switch")
            self.assertEqual(code, 2)
            self.assertIn("through python3 tools/migration.py simulate", errors)
        code, _, errors = child("--instructions", "--list", "rail-service-switch")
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
                code, _, errors = child("--pass-count", *option, "rail-service-switch")
                self.assertEqual(code, 2)
                self.assertIn("--pass-count counts this checkout's candidate", errors)


if __name__ == "__main__":
    unittest.main()
