"""The readback's infeasible drawing edges must not hide normal display stack use."""
import unittest

import stackcheck


class ReadbackPaths(unittest.TestCase):
    def setUp(self):
        self.funcs = {
            0: {"name": "ui_root", "frame": 1, "calls": {1}},
            1: {"name": "3App12render_texts", "frame": 2, "calls": {3}},
            2: {"name": "3App6render", "frame": 4, "calls": {3}},
            3: {"name": "6canvas8band_out", "frame": 100, "calls": {4}},
            4: {"name": "leaf", "frame": 8, "calls": set()},
        }

    def test_offscreen_readback_does_not_allocate_a_pixel_band(self):
        self.assertEqual(stackcheck.deepest(self.funcs, 0, not_under=stackcheck.NOT_UNDER), (3, [0, 1]))

    def test_display_still_counts_the_same_band(self):
        self.funcs[0]["calls"] = {2}
        self.assertEqual(stackcheck.deepest(self.funcs, 0, not_under=stackcheck.NOT_UNDER), (113, [0, 2, 3, 4]))

    def test_shared_ui_root_keeps_display_path_after_readback(self):
        self.funcs[0]["calls"] = {1, 2}
        self.assertEqual(stackcheck.deepest(self.funcs, 0, not_under=stackcheck.NOT_UNDER), (113, [0, 2, 3, 4]))

    def test_fresh_prologue_is_counted_even_if_it_returns_for_offscreen(self):
        self.funcs[1]["calls"] = {5}
        self.funcs[5] = {"name": "6canvas5fresh", "frame": 200, "calls": {3}}
        self.assertEqual(stackcheck.deepest(self.funcs, 0, not_under=stackcheck.NOT_UNDER), (203, [0, 1, 5]))


if __name__ == "__main__":
    unittest.main()
