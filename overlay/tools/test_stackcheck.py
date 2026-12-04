"""The readback's infeasible drawing edges must not hide normal display stack use."""
import unittest
from pathlib import Path
import re
from types import SimpleNamespace
from unittest.mock import patch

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


class RecordedRecursion(unittest.TestCase):
    def test_remote_unkey_can_only_dispatch_key_up(self):
        funcs = {
            0: {"name": "3App8key_down", "frame": 80, "calls": {1}},
            1: {"name": "3App12remote_unkey", "frame": 28, "calls": {2}},
            2: {"name": "3App5press", "frame": 24, "calls": {0, 3}},
            3: {"name": "3App6key_up", "frame": 60, "calls": set()},
        }
        self.assertEqual(stackcheck.deepest(funcs, 0), (192, [0, 1, 2, 3]))
        funcs[0]["calls"] = set()
        self.assertEqual(stackcheck.deepest(funcs, 2), (104, [2, 0]))

    def test_depth_limit_matches_the_recording_constructor(self):
        source = (Path(__file__).resolve().parents[1] / "crates/ferrite-ui/src/canvas.rs").read_text()
        value = int(re.search(r"const REC_MAX_DEPTH: u8 = (\d+);", source).group(1))
        self.assertEqual(stackcheck.REC_MAX_DEPTH, value)
        self.assertEqual(stackcheck.RECURSION_LIMITS["6canvas6replay"], value + 1)
        self.assertEqual(stackcheck.RECURSION_LIMITS["2Rd2op"], value + 1)

    def test_replay_context_and_nested_self_calls_are_all_counted(self):
        funcs = {
            0: {"name": "6canvas5fresh", "frame": 10, "calls": {1}},
            1: {"name": "6canvas6replay", "frame": 20, "calls": {1, 2, 4}},
            2: {"name": "6canvas8band_rec", "frame": 100, "calls": {3}},
            3: {"name": "6canvas5bands", "frame": 30, "calls": {1}},
            4: {"name": "text", "frame": 50, "calls": set()},
        }
        for reverse in (False, True):
            for f in funcs.values():
                f["calls"] = sorted(f["calls"], reverse=reverse)
            depth, path = stackcheck.deepest(funcs, 0, not_under=stackcheck.NOT_UNDER)
            self.assertEqual(depth, 290)
            self.assertEqual(path.count(1), 5)
            self.assertEqual(path.count(2), 1)

    def test_parser_counts_outer_plus_four_nested_invocations(self):
        funcs = {0: {"name": "canvas2Rd2op", "frame": 88, "calls": {0, 1}},
                 1: {"name": "read", "frame": 8, "calls": set()}}
        depth, path = stackcheck.deepest(funcs, 0)
        self.assertEqual(depth, 448)
        self.assertEqual(path.count(0), 5)

    def test_unknown_cycle_is_an_error(self):
        funcs = {0: {"name": "unknown", "frame": 8, "calls": {0}}}
        with self.assertRaisesRegex(ValueError, "unbounded call cycle"):
            stackcheck.deepest(funcs, 0)

    def test_console_and_decimal_grouping_have_source_backed_limits(self):
        for name, frame, count in (("4Term7console", 440, 2), ("7screens4info7grouped", 20, 4)):
            funcs = {0: {"name": name, "frame": frame, "calls": {0}}}
            depth, path = stackcheck.deepest(funcs, 0)
            self.assertEqual(depth, frame * count)
            self.assertEqual(len(path), count)

    def test_drawing_normalization_and_outline_limits(self):
        for name, count in (("3gfx3Gfx4fill", 2), ("3gfx3Gfx6fill_r", 2),
                            ("7ComposeNtB8_4View6render", 2), ("3LogNtB7_4View6render", 2),
                            ("5AcarsNtB7_4View6render", 3)):
            funcs = {0: {"name": name, "frame": 16, "calls": {0}}}
            depth, path = stackcheck.deepest(funcs, 0)
            self.assertEqual(depth, 16 * count)
            self.assertEqual(len(path), count)

    def test_self_edges_need_a_link_or_an_unrestored_frame(self):
        disassembly = """00001000 <recursive>:
    1000:\tpush\t{r4, lr}
    1002:\tbl\t1000 <recursive>
    1006:\tbmi.n\t2000 <loop>
00002000 <loop>:
    2000:\tnop\t
    2002:\tb.w\t2000 <loop>
00003000 <conditional_loop>:
    3000:\tpush\t{r4, lr}
    3002:\tbls.w\t3000 <conditional_loop>
    3004:\tbeq.w\t2000 <loop>
00004000 <tail>:
    4000:\tpush\t{r4, lr}
    4002:\tpop\t{r4, lr}
    4004:\tb.w\t4000 <tail>
00005000 <indexed_stack>:
    5000:\tstr.w\tr8, [sp, #-4]!
    5004:\tldr.w\tr8, [sp], #4
    5008:\tb.w\t5000 <indexed_stack>
"""
        symbols = "\n".join(f"1: {a:08x} {size} FUNC LOCAL DEFAULT 1 f{a}" for a, size in
                            ((0x1001, 6), (0x2001, 6), (0x3001, 8), (0x4001, 8), (0x5001, 12)))
        with patch.object(stackcheck.subprocess, "run", side_effect=[SimpleNamespace(stdout=symbols), SimpleNamespace(stdout=disassembly)]):
            funcs = stackcheck.functions("unused")
        self.assertEqual(funcs[0x1000]["calls"], {0x1000})
        self.assertEqual(funcs[0x2000]["calls"], set())
        self.assertEqual(funcs[0x3000]["calls"], {0x2000, 0x3000})
        self.assertEqual(funcs[0x4000]["calls"], set())
        self.assertEqual(funcs[0x5000]["calls"], set())
        self.assertEqual(funcs[0x5000]["frame"], 4)

    def test_missing_function_extent_fails_closed(self):
        with self.assertRaisesRegex(ValueError, "function extent"):
            stackcheck.deepest({0: {"name": "unknown", "end": None, "frame": 0, "calls": set()}}, 0)

    def test_tail_epilogue_cannot_be_entered_partway_through(self):
        for branch, target, grows in (("beq", 0x6008, True), ("beq", 0x6006, True),
                                      ("cbz", 0x6006, True), ("beq", 0x6004, False)):
            operand = ("r0, " if branch == "cbz" else "") + f"{target:x} <tail+offset>"
            disassembly = f"""00006000 <tail>:
    6000:\tpush\t{{r4, r5, r6, lr}}
    6002:\t{branch}\t{operand}
    6004:\tpop\t{{r4, r5}}
    6006:\tpop\t{{r6, lr}}
    6008:\tb.w\t6000 <tail>
"""
            symbols = "1: 00006001 12 FUNC LOCAL DEFAULT 1 tail"
            with patch.object(stackcheck.subprocess, "run", side_effect=[SimpleNamespace(stdout=symbols), SimpleNamespace(stdout=disassembly)]):
                funcs = stackcheck.functions("unused")
            self.assertEqual(0x6000 in funcs[0x6000]["calls"], grows, (branch, target))

    def test_conditional_post_index_is_not_a_proven_restore(self):
        disassembly = """00006000 <tail>:
    6000:\tstr.w\tr8, [sp, #-4]!
    6004:\tldreq.w\tr8, [sp], #4
    6008:\tb.w\t6000 <tail>
"""
        symbols = "1: 00006001 12 FUNC LOCAL DEFAULT 1 tail"
        with patch.object(stackcheck.subprocess, "run", side_effect=[SimpleNamespace(stdout=symbols), SimpleNamespace(stdout=disassembly)]):
            funcs = stackcheck.functions("unused")
        self.assertEqual(funcs[0x6000]["calls"], {0x6000})

    def test_later_function_branch_into_self_tail_is_not_missed(self):
        disassembly = """00006000 <tail>:
    6000:\tpush\t{r4, lr}
    6002:\tpop\t{r4, lr}
    6004:\tb.w\t6000 <tail>
00007000 <other>:
    7000:\tb.w\t6004 <tail+0x4>
"""
        symbols = "1: 00006001 8 FUNC LOCAL DEFAULT 1 tail\n2: 00007001 4 FUNC LOCAL DEFAULT 1 other"
        with patch.object(stackcheck.subprocess, "run", side_effect=[SimpleNamespace(stdout=symbols), SimpleNamespace(stdout=disassembly)]):
            funcs = stackcheck.functions("unused")
        self.assertEqual(funcs[0x6000]["calls"], {0x6000})


if __name__ == "__main__":
    unittest.main()
