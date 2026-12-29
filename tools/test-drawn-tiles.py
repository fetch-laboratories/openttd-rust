#!/usr/bin/env python3
"""Tests for the drawn scenes: their saves, and the checks that keep them from proving nothing."""

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from simulation import drawing, drawn_tiles, savegame


class DrawnTiles(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.data = savegame.uncompressed(drawn_tiles.SAVE.read_bytes())
        cls.chunks = savegame.parse_save(cls.data)
        cls.sight = drawn_tiles.SCENES["draw-tiles-road-desert"]

    def build(self) -> drawn_tiles.Scene:
        return drawn_tiles.build(self.chunks, self.sight.parts, self.sight.seed)

    def test_map_arrays_replace_only_raw_chunks_of_their_size(self) -> None:
        old = self.chunks["MAP5"]["raw"]
        new = bytes(255 - byte for byte in old)
        after = savegame.parse_save(savegame.set_map_arrays(self.data, {"MAP5": new}))
        self.assertEqual(after["MAP5"]["raw"], new)
        for cid in set(self.chunks) - {"MAP5"}:
            self.assertEqual(after[cid], self.chunks[cid], cid)
        for arrays in ({"MAP5": new[1:]}, {"MAP5": new + b"\0"}, {"DEPT": b""}):
            with self.assertRaisesRegex(RuntimeError, "is not a raw chunk"):
                savegame.set_map_arrays(self.data, arrays)

    def test_a_scene_is_the_same_each_time_and_keeps_the_land_around_it(self) -> None:
        arrays = self.build().arrays()
        self.assertEqual(arrays, self.build().arrays())
        for cid, size in drawn_tiles.ARRAYS.values():
            old, new = self.chunks[cid]["raw"], arrays[cid]
            for tile in range(len(old) // size):
                y, x = divmod(tile, drawn_tiles.WIDTH)
                if y not in drawn_tiles.ROWS or x not in drawn_tiles.COLUMNS:
                    at = slice(tile * size, tile * size + size)
                    self.assertEqual(old[at], new[at], (cid, x, y))

    def test_the_census_names_a_case_that_a_scene_lacks(self) -> None:
        scene = self.build()
        drawn_tiles.census(scene, self.sight.claims)
        lost = ("road tunnel", "tram", 2)
        for y in drawn_tiles.ROWS:
            for x in drawn_tiles.COLUMNS:
                tile = y * drawn_tiles.WIDTH + x
                if lost in drawn_tiles.cases(scene, tile):
                    scene.put(tile, drawn_tiles.GRASS_LAND)
        with self.assertRaisesRegex(
            RuntimeError, r"1 of 12 .*'road tunnel', 'tram', 2"
        ):
            drawn_tiles.census(scene, self.sight.claims)

    def check(self, exit_save: bytes, width: int) -> None:
        """`check` of a candidate whose image equals the reference's."""
        with tempfile.TemporaryDirectory() as folder:
            before, after = Path(folder, "scene.sav"), Path(folder, "exit.sav")
            before.write_bytes(self.data)
            after.write_bytes(exit_save)
            scenario = {"name": "draw-tiles-road-desert", "save": str(before)}
            run = {"dir": Path(folder), "log": [], "snapshots": [after]}
            result = {"plain_image": {"width": width}, "differences": []}
            with patch.object(drawing, "check_images"):
                drawn_tiles.check(scenario, run, "plain", "candidate", result)

    def test_a_changed_map_or_the_image_of_another_one_fails(self) -> None:
        width = (drawn_tiles.WIDTH - 2) * 64 + 1
        self.check(self.data, width)
        array = bytearray(self.chunks["M3LO"]["raw"])
        array[-1] ^= 1
        changed = savegame.set_map_arrays(self.data, {"M3LO": array})
        with self.assertRaisesRegex(RuntimeError, "the game changed M3LO"):
            self.check(changed, width)
        with self.assertRaisesRegex(RuntimeError, "not of the whole map"):
            self.check(self.data, (256 - 2) * 64 + 1)


if __name__ == "__main__":
    unittest.main()
