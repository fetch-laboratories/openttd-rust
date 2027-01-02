#!/usr/bin/env python3
"""Exercise drawing workloads, GUI reports, and input viewport clamping."""

import contextlib
import dataclasses
import io
import json
import os
import subprocess
import sys
import tempfile
import unittest
import unittest.mock
import zlib
from collections.abc import Callable, Sequence
from pathlib import Path
from types import SimpleNamespace
from typing import Any, cast
from unittest.mock import patch

from simulation import core as simulate
from simulation import (
    game as game_module,
)
from simulation import (
    gui,
    registry,
    savegame,
    scenario_runner,
)
from simulation import instructions as ir

import migration

simulate.scenario_modules()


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
                expected_debug = (
                    "driver=1,sprite=3"
                    if name == drawing.EVICTION_SCENARIO
                    else "driver=1"
                )
                self.assertEqual(
                    drawing.game_args(scenario), ["-b", blitter, "-d", expected_debug]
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
        (folder / gui.gui_network.TRAFFIC).write_text("")
        (folder / gui.CALLS).write_text("".join(f"{line}\n" for line in self.CALLS))
        return {"dir": folder, "exit": 0, "log": ["the last words"]}

    FRAMES = ((1, 1, {0: [9] * 8}), (33, 3, {2: [5]}))
    # What the original wrote to `gui-calls.txt` in `gui-drawing`.
    CALLS = (
        '0 0 SDL_SetHint "SDL_APP_NAME" "OpenTTD"',
        '0 0 SDL_CreateWindow "OpenTTD 15.3" 192 72 640 480 0x24',
        "0 0 SDL_SetWindowIcon window 32x32",
        "0 0 SDL_StopTextInput",
        "0 0 SDL_ShowCursor 0",
        "0 1 SDL_SetRelativeMouseMode 0",
    )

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

    # The lines of a real log of `gui-opengl-8bpp`: the first blitter is probed for.
    CHOSEN = (
        "[2026-01-01 00:00:00] dbg: [driver:1] Successfully probed blitter '8bpp-optimized'\n"
        "[2026-01-01 00:00:00] dbg: [driver:1] Switching blitter from '8bpp-optimized' to "
        "'40bpp-anim'... \n"
        "[2026-01-01 00:00:00] dbg: [driver:1] Successfully loaded blitter '40bpp-anim'\n"
    )

    def test_a_game_that_chooses_its_blitters_must_take_the_named_ones(self) -> None:
        script = gui.SCRIPTS["gui-test"]
        run = self.game("reference", self.FRAMES)
        (run["dir"] / "stderr.log").write_text(self.CHOSEN)
        for chooses, passes in (
            (("8bpp-optimized", "40bpp-anim"), True),
            (("40bpp-anim", "8bpp-optimized"), False),
            (("8bpp-optimized", "40bpp-anim", "8bpp-optimized"), False),
        ):
            choosing = dataclasses.replace(script, chooses=chooses)
            with patch.dict(gui.SCRIPTS, {"gui-test": choosing}):
                scenario = cast(gui.Scenario, {"gui": "gui-test"})
                self.assertNotIn("-b", gui.game_args(scenario))
                if passes:
                    self.assertEqual(self.problems(run), [])
                    continue
                with self.assertRaisesRegex(RuntimeError, "took the blitters"):
                    self.problems(run)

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
                "snapshots: equal in both games: frames, complaints, calls",
            ],
        )

    def write_calls(self, run: dict[str, Any], lines: Sequence[str]) -> None:
        (run["dir"] / gui.CALLS).write_text("".join(f"{line}\n" for line in lines))

    def test_sdl_calls_are_compared_with_the_title_revision_masked(self) -> None:
        runs = [self.game(role, self.FRAMES) for role in ("reference", "candidate")]
        # A different OpenTTD revision in the captured window caption still matches.
        self.write_calls(
            runs[1],
            (
                self.CALLS[0],
                self.CALLS[1].replace("15.3", "20270101-rust-g12345678"),
                *self.CALLS[2:],
            ),
        )
        self.assertEqual(self.problems(runs[1]), [])
        # A different SDL argument fails.
        self.write_calls(
            runs[1],
            (
                *self.CALLS[:4],
                self.CALLS[4].replace("SDL_ShowCursor 0", "SDL_ShowCursor 1"),
                *self.CALLS[5:],
            ),
        )
        self.assertEqual(
            self.problems(runs[1])[0],
            "snapshots/calls: line 5: '0 0 SDL_ShowCursor 0' -> '0 0 SDL_ShowCursor 1'",
        )

    # What the original did in `gui-server-list`, and at the end of `gui-server-list-sorting`.
    TRAFFIC = (
        "34 5 4001 connected",
        "36 5 4001 030007",
        "44 5 4001 closed",
        "650 21 127.0.0.1:4010 refused",
        "2261 61 192.0.2.255:3979 030000",
    )

    def networked(self, *sends: str) -> contextlib.AbstractContextManager[Any]:
        """The test's script with a peer, and with what the original must send besides."""
        script = gui.SCRIPTS["gui-test"]
        listen = gui.Step("the peers listen", "listen", (), ("listen 4001 4001",), 1)
        steps = (gui.unseen(listen), *script.steps)
        changed = dataclasses.replace(script, steps=steps, networked=True, sends=sends)
        return patch.dict(gui.SCRIPTS, {"gui-test": changed})

    def write_traffic(self, run: dict[str, Any], lines: Sequence[str]) -> None:
        path = run["dir"] / gui.gui_network.TRAFFIC
        path.write_text("".join(f"{line}\n" for line in lines))

    def test_the_packets_of_a_networked_script_are_compared(self) -> None:
        runs = [self.game(role, self.FRAMES) for role in ("reference", "candidate")]
        self.write_traffic(runs[0], self.TRAFFIC)
        self.write_traffic(runs[1], self.TRAFFIC[:1] + self.TRAFFIC[2:])
        # Without peers there is nothing to compare.
        self.assertEqual(self.problems(runs[1]), [])
        with self.networked():
            self.assertEqual(
                self.problems(runs[1])[0],
                "snapshots/packets: line 2: '36 5 4001 030007' -> '44 5 4001 closed'",
            )
            self.write_traffic(runs[1], self.TRAFFIC)
            self.assertEqual(self.problems(runs[1]), [])

    def test_what_the_original_must_send_is_required(self) -> None:
        run = self.game("reference", self.FRAMES)
        silent = "the original sent nothing to 4001"
        search = "192.0.2.255:3979 030000"
        unlike = f"the original did nothing like {search!r} on the network"
        with self.networked(search):
            for left_out, missing in (
                (set(), set()),
                ({1}, {silent}),
                ({4}, {unlike}),
                ({0, 1, 2, 3, 4}, {silent, unlike}),
            ):
                kept = [x for i, x in enumerate(self.TRAFFIC) if i not in left_out]
                self.write_traffic(run, kept)
                found = gui.original_problems("gui-test", run["dir"], "plain")
                network = {
                    problem for problem in found if problem.startswith("the original")
                }
                self.assertEqual(network, missing)
            (run["dir"] / gui.gui_network.TRAFFIC).unlink()
            with self.assertRaises(FileNotFoundError):
                gui.original_problems("gui-test", run["dir"], "plain")

    def test_joined_peer_requires_traffic_and_allow_list_round_trips(self) -> None:
        # `joined` alone does not count as the original sending traffic to a peer.
        self.assertEqual(
            gui.gui_network.unasked(["10 2 guest joined"], ["guest"], ()),
            ["the original sent nothing to guest"],
        )
        self.assertEqual(
            gui.gui_network.unasked(
                ["10 2 guest joined", "12 2 guest 03000a"], ["guest"], ()
            ),
            [],
        )
        # `set_allow_list` replaces `allow_list` on named companies without touching others.
        raw = savegame.uncompressed(gui.COMPANIES_SAVE.read_bytes())
        key = gui.gui_network.Admission.GUEST_KEY
        patched = savegame.set_allow_list(raw, {0: (key,), 1: (key,)})
        chunks = savegame.parse_save(patched)
        rows = savegame.rows(chunks, "PLYR")
        self.assertEqual(rows[0]["allow_list[0]/key"], key)
        self.assertEqual(rows[1]["allow_list[0]/key"], key)
        # Replacing a non-empty allow list shrinks or changes it cleanly.
        cleared = savegame.set_allow_list(patched, {0: ()})
        cleared_rows = savegame.rows(savegame.parse_save(cleared), "PLYR")
        self.assertNotIn("allow_list[0]/key", cleared_rows[0])
        self.assertEqual(cleared_rows[1]["allow_list[0]/key"], key)

    def test_the_mode_without_a_command_log_claims_nothing_about_commands(self) -> None:
        self.game("reference", self.FRAMES)
        run = self.game("candidate", self.FRAMES, settings="zoom = 2")
        self.assertEqual(
            self.problems(run, mode="plain")[1:],
            ["plain: equal in both games: frames, complaints, calls"],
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

    def test_file_mtimes_pins_staged_files_and_extra_saves(self) -> None:
        script = gui.Script(
            "32bpp-optimized",
            (),
            files={"save/plain.sav": b"data"},
            extra_saves={"save/patched.sav": {}},
            file_mtimes={
                "save/plain.sav": 1_700_000_123,
                "save/patched.sav": 1_700_000_456,
            },
        )
        run_dir = self.root / "staged"
        run_dir.mkdir()
        gui._install_staged_files(script, run_dir)
        self.assertEqual(
            int((run_dir / "save/plain.sav").stat().st_mtime), 1_700_000_123
        )
        self.assertEqual(
            int((run_dir / "save/patched.sav").stat().st_mtime), 1_700_000_456
        )

    def test_exported_files_detects_missing_and_differing_outputs(self) -> None:
        from simulation import heightmap_files

        def png_with_software(pixel: int, revision: bytes) -> bytes:
            text = b"Software\0" + revision
            chunk = heightmap_files.png_chunk(b"tEXt", text)
            return heightmap_files.Image(2, 2, 8, 0, [[pixel, pixel]] * 2).file(
                before=chunk
            )

        script = gui.Script(
            "32bpp-optimized", (), exported_files=("scenario/heightmap/UNNAMED.png",)
        )
        ref = self.root / "ref"
        cand = self.root / "cand"
        for folder, rev in ((ref, "15.3"), (cand, "20270101-rust")):
            (folder / "scenario/heightmap").mkdir(parents=True)
            (folder / gui.CALLS).write_text(
                f'0 0 SDL_CreateWindow "OpenTTD {rev}" 0 0 640 480 0x24\n'
            )
        self.assertEqual(
            gui._exported_file_problems(script, ref),
            ["the original did not write scenario/heightmap/UNNAMED.png"],
        )
        ref_png = ref / "scenario/heightmap/UNNAMED.png"
        cand_png = cand / "scenario/heightmap/UNNAMED.png"
        ref_png.write_bytes(png_with_software(10, b"15.3"))
        self.assertEqual(gui._exported_file_problems(script, ref), [])
        self.assertEqual(
            gui.exported_file_problem(script.exported_files, ref, cand),
            "scenario/heightmap/UNNAMED.png: True -> False",
        )
        # Different valid build revisions pass when pixel/image data matches.
        cand_png.write_bytes(png_with_software(10, b"20270101-rust"))
        self.assertIsNone(gui.exported_file_problem(script.exported_files, ref, cand))
        # A genuine pixel difference fails even with valid revisions.
        cand_png.write_bytes(png_with_software(20, b"20270101-rust"))
        self.assertIn(
            "bytes differ",
            gui.exported_file_problem(script.exported_files, ref, cand) or "",
        )
        # A Software chunk naming the wrong revision fails validation.
        cand_png.write_bytes(png_with_software(10, b"wrong-rev"))
        self.assertIn(
            "Software",
            gui.exported_file_problem(script.exported_files, ref, cand) or "",
        )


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

    def test_lazy_steps_defers_guest_script_construction(self) -> None:
        calls = 0

        def build() -> tuple[gui.Step, ...]:
            nonlocal calls
            calls += 1
            return (gui.pause("one", 1), gui.pause("two", 2))

        lazy = gui.LazySteps(build)
        self.assertEqual(calls, 0)
        self.assertEqual(len(lazy), 2)
        self.assertEqual(calls, 1)
        self.assertEqual(lazy[0].label, "one")
        self.assertEqual(len(lazy[:1]), 1)
        self.assertEqual(calls, 1)
        for name in ("gui-client-list-guest", "gui-chat", "gui-chat-right-to-left"):
            steps = gui.SCRIPTS[name].steps
            self.assertIsInstance(steps, gui.LazySteps)
            self.assertGreater(len(steps), 5)


if __name__ == "__main__":
    unittest.main()
