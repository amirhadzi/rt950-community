#!/usr/bin/env python3
"""The main stack's use by the tasks, estimated from a firmware ELF (ferrite#73, SAFE-8.3).

    python3 tools/stackcheck.py [target/thumbv7em-none-eabihf/release/ferrite] [-v]

Every task and handler runs on the one main stack, and the interrupt executors' tasks (Radio, DSP, input) add
their stack to whatever they preempt: the UI task's deepest draw among it. Since 0.9.6 the statics have grown by
18 KB (SSTV, ACARS) and the stack's room fell from 49 KB to 31 KB, so the interrupt tasks' share is budgeted here.

Each function's frame is read from its prologue (push, vpush, sub sp) and followed through its direct calls (bl,
b.w); calls through pointers (a `dyn Panel`, a closure) are not, so a sum is a floor for those and, for paths that
never run together, a ceiling. It prints each task's deepest path and the stack's room, and fails (exit 1) when:
  - the DSP task's path on every block of audio (no decoder or stream being changed) passes DSP_STEADY_MAX;
  - the DSP task's path while APRS's decoder is put in or taken out passes DSP_AFSK_SET_MAX.
-v prints each path's functions.

--nested adds the interrupt levels up (the review of Nov 29, 2026): every NVIC level preempts the ones below it
at any depth, all on the one stack, so the worst case is the UI task's deepest path plus each level's (Radio 7,
DSP 6 with a decoder being set up, input and the audio DMA 5, the time driver 4, the UARTs 3), an exception
frame per level, against the room less a margin; it fails when the sum is over. The image build runs this check.
It remains a static estimate with an indirect-call margin, not a substitute for physical stack high-water
measurements while receiving, changing modes and exercising the UI.
"""
import os, re, subprocess, sys

ELF = "target/thumbv7em-none-eabihf/release/ferrite"
# The DSP task's interrupt preempts the UI task at any depth (ferrite#73): its share is kept small.
DSP_STEADY_MAX = 6 * 1024
DSP_AFSK_SET_MAX = 8 * 1024
# The tasks' poll functions (mangled names contain these): reached only through task pointers, so named here.
TASKS = {
    "ui": "5tasks2ui11___task_task26___task_task_inner_function0E4poll",
    "dsp": "5tasks3dsp11___task_task26___task_task_inner_function0E4poll",
    "radio": "5tasks5radio11___task_task26___task_task_inner_function0E4poll",
    "input": "5tasks5input11___task_task26___task_task_inner_function0E4poll",
}
# Paths that run only when a decoder or the PC's audio stream is changed, or for SSTV, ACARS and DSC alone.
DSP_RARE = ["7Decoder3set", "8set_sstv", "9set_acars", "7set_dsc", "8set_afsk", "6Stream3set", "9push_sstv", "10push_acars", "8push_dsc", "10push_morse"]

# --nested: the handlers on each NVIC level (firmware/src/main.rs: PRIO_*; hal::uart 3, hal::audio 5,
# afskbk 4), lowest priority first; each level's worst is its deepest handler, the executors' with their task.
LEVELS = [
    ("7 Radio task", [("9radio_irq", "radio")]),
    ("6 DSP task, a decoder set up", [("7dsp_irq", "dsp")]),
    ("5 input task, audio DMA", [("9input_irq", "input"), ("7adc_dma", None), ("7dac_dma", None)]),
    ("4 time driver, afsk edge", [("4tmr3", None), ("4tmr5", None)]),
    ("3 UARTs", [("6usart1", None), ("6usart3", None), ("5uart4", None)]),
]
# An exception entry with the FPU's state: 26 words, plus 4 bytes to align the stack to 8.
EXC_FRAME = 108
# SAFE-8.3's floor (64 B, never to be used) plus calls through pointers the walk doesn't follow below a path: the
# largest frames reached only that way are about 850 B (SatData::look, the terminal's sink), so 1 KB.
NESTED_MARGIN = 64 + 1024
# Drawing paths that never run inside one another: a band's or a recording's drawing is offscreen or recorded, so
# `region` never sends bands from inside one (canvas.rs: `region`, `Band::offscreen`, `Rec::rec`); `fresh`'s
# recording replays into `band_rec` only after its drawing. Without these the UI's sum counts three 3.75 KB
# buffers on one path that holds at most two.
BANDS = ("6canvas8band_out", "6canvas9band_over", "6canvas8band_rec", "6canvas5fresh")
# App::render_texts has one firmware caller: uistate::line_all's Listener. That panel's offscreen()
# always returns true (crates/ferrite-app/src/uistate.rs); canvas::direct forwards it through Band.
# region/over therefore draw through the listener; their pixel-band and recorded-replay functions are not entered.
# Do not exclude fresh itself: if a future text path calls it, its prologue still reserves its recording buffer.
# Keep this exclusion under that entry point only; ordinary display drawing still includes its buffers.
# Revisit this invariant if another firmware caller of render_texts is added (the other callers are tests).
NOT_UNDER = {"6canvas5fresh": BANDS[:2], "3App12render_texts": BANDS[:3], **{b: BANDS for b in BANDS[:3]}}
# remote.rs: remote_unkey takes the remote state, then calls press(..., false).
# press therefore calls key_up, never key_down. Unlike drawing exclusions this
# argument context holds for every caller/task, including the unrestricted report.
CALL_CONTEXT = {"3App12remote_unkey": ("3App8key_down",)}

# canvas::Rec rejects a fifth nested OP_BAND (REC_MAX_DEPTH = 4). The outer
# invocation plus four nested records gives at most five simultaneous frames
# of each parser/replayer. Raw recording bytes are produced only by canvas's
# structured helpers; they are not external input. Keep this bound paired with
# the source invariant and its depth/fallback tests, not with particular screens.
REC_MAX_DEPTH = 4
RECURSION_LIMITS = {"6canvas6replay": REC_MAX_DEPTH + 1, "2Rd2op": REC_MAX_DEPTH + 1,
                    # term.rs: Con::Start changes to Run before its sole self-call.
                    "4Term7console": 2,
                    # info.rs: u32 n is divided by 1000 before each self-call.
                    "7screens4info7grouped": 4,
                    # gfx.rs: the child uses BLACK, which is never outlined;
                    # frame/frame_r only fill thin sides and cannot restart it.
                    "3gfx3Gfx4fill": 2, "3gfx3Gfx6fill_r": 2,
                    # msgs.rs: resolved() removes UNSET/idempotently fixes flags.
                    "7ComposeNtB8_4View6render": 2,
                    # log.rs: selection correction picks an existing row.
                    "3LogNtB7_4View6render": 2,
                    # acars.rs: resolve UNCHECKED, then correct hidden selection.
                    "5AcarsNtB7_4View6render": 3}

HDR = re.compile(r"^([0-9a-f]+) <(.+)>:$")
BRANCHES = {"b", "beq", "bne", "bcs", "bhs", "bcc", "blo", "bmi", "bpl", "bvs", "bvc", "bhi", "bls", "bge", "blt", "bgt", "ble"}
CONDITIONS = {b[1:] for b in BRANCHES if b != "b"}


def regs(args):
    m = re.search(r"\{(.*)\}", args)
    if not m:
        return 0, False
    n = 0
    for r in m.group(1).split(","):
        r = r.strip()
        if "-" in r:
            a, b = r.split("-")
            n += int(b[1:]) - int(a[1:]) + 1
        else:
            n += 1
    return n, "d" in m.group(1)


def functions(elf):
    symbols = subprocess.run(["arm-none-eabi-readelf", "-Ws", elf], capture_output=True, text=True, check=True).stdout
    sizes = {}
    for line in symbols.splitlines():
        fields = line.split()
        if len(fields) >= 8 and fields[3] == "FUNC" and fields[6] != "UND":
            size = int(fields[2], 0) if fields[2].startswith("0x") else int(fields[2])
            if size:
                sizes.setdefault(int(fields[1], 16) & ~1, set()).add(size)
    bounds = {a: a + next(iter(v)) for a, v in sizes.items() if len(v) == 1}
    out = subprocess.run(["arm-none-eabi-objdump", "-d", "--no-show-raw-insn", elf], capture_output=True, text=True, check=True).stdout
    funcs, cur, restored, restore_start = {}, None, 0, None
    direct_entries = set()
    for line in out.splitlines():
        m = HDR.match(line)
        if m:
            a = int(m.group(1), 16)
            cur = {"name": m.group(2), "addr": a, "frame": 0, "calls": set(), "self_grows": False, "self_tails": [], "end": bounds.get(a)}
            funcs[cur["addr"]] = cur
            restored = 0
            restore_start = None
            continue
        address = re.match(r"\s*([0-9a-f]+):", line)
        if cur is not None and address and cur["end"] is not None and int(address[1], 16) >= cur["end"]:
            continue  # proven linker fill outside the ELF STT_FUNC extent
        parts = line.split("\t")
        if cur is None or len(parts) < 2:
            continue
        ins, args = parts[1].strip(), parts[2].strip() if len(parts) > 2 else ""
        base = ins.split(".")[0]
        linked = base in ("bl", "blx") or any(base == call + cond for call in ("bl", "blx") for cond in CONDITIONS)
        restore = 0
        if base in ("pop", "ldmia", "ldmfd") and (base == "pop" or args.startswith("sp!")):
            restore = 4 * regs(args)[0]
        elif base == "vpop":
            n, d = regs(args)
            restore = (8 if d else 4) * n
        elif base == "add" and re.match(r"sp, (sp, )?#", args):
            restore = int(re.search(r"#(\d+)", args).group(1))
        elif base in ("ldr", "str", "ldrd", "strd", "ldrb", "strb", "ldrh", "strh", "ldrsb", "ldrsh") and re.search(r"\[sp\], #(\d+)", args):
            restore = int(re.search(r"\[sp\], #(\d+)", args).group(1))
        if ins.startswith("push") or ins.startswith("stmdb") and args.startswith("sp!"):
            cur["frame"] += 4 * regs(args)[0]
        elif ins.startswith("vpush"):
            n, d = regs(args)
            cur["frame"] += (8 if d else 4) * n
        elif ins.startswith("sub") and re.match(r"sp, (sp, )?#", args):
            cur["frame"] += int(re.search(r"#(\d+)", args).group(1))
        elif re.search(r"\[sp, #-(\d+)\]!", args):
            cur["frame"] += int(re.search(r"\[sp, #-(\d+)\]!", args).group(1))
        elif linked or base in BRANCHES or base in ("cbz", "cbnz"):
            m2 = re.search(r"(?:^|,\s*)([0-9a-f]+) <", args)
            if m2:
                target = int(m2.group(1), 16)
                cur["calls"].add(target)
                direct_entries.add(target)
                if target == cur["addr"]:
                    if linked:
                        cur["self_grows"] = True
                    else:
                        cur["self_tails"].append((restore_start, int(address[1], 16), restored))
        if restore:
            if restored == 0:
                restore_start = int(address[1], 16)
            restored += restore
        else:
            restored, restore_start = 0, None
    for f in funcs.values():
        for start, tail, restored in f["self_tails"]:
            # A byte total is insufficient if another direct branch can enter
            # after the first restore, including directly at the self-tail.
            # Targets at the first restore execute the complete epilogue.
            complete = start is not None and restored == f["frame"]
            if f["frame"] and (not complete or any(start < t <= tail for t in direct_entries)):
                f["self_grows"] = True
        # Keep linked calls and self branches without a complete immediately
        # preceding unconditional epilogue with no alternate entry partway in.
        # Only proven restored tails/zero-frame loops vanish.
        f["calls"] = {t for t in f["calls"] if t in funcs and (t != f["addr"] or f["self_grows"])}
    return funcs


def deepest(funcs, root, skip=(), not_under=None):
    """The deepest path from `root`, leaving out `skip`; `not_under`: names left out below a function named so."""
    memo, onpath = {}, set()
    limits = tuple(RECURSION_LIMITS.items())
    contexts = {**CALL_CONTEXT, **(not_under or {})}

    def go(a, under, counts):
        if "end" in funcs[a] and funcs[a]["end"] is None:
            raise ValueError("missing or ambiguous ELF function extent at " + funcs[a]["name"])
        for k, v in contexts.items():
            if k in funcs[a]["name"]:
                under = under | frozenset(v)
        key = (a, under, counts)
        if key in memo:
            return memo[key]
        for i, (name, limit) in enumerate(limits):
            if name in funcs[a]["name"]:
                if counts[i] == limit:
                    return 0, []
                counts = counts[:i] + (counts[i] + 1,) + counts[i + 1:]
        if key in onpath:
            raise ValueError("unbounded call cycle at " + funcs[a]["name"])
        onpath.add(key)
        best = (0, [])
        for t in sorted(funcs[a]["calls"], key=lambda t: funcs[t]["name"]):
            if any(s in funcs[t]["name"] for s in skip) or any(s in funcs[t]["name"] for s in under):
                continue
            d = go(t, under, counts)
            if d[0] > best[0]:
                best = d
        onpath.remove(key)
        memo[key] = (funcs[a]["frame"] + best[0], [a] + best[1])
        return memo[key]

    return go(root, frozenset(), (0,) * len(limits))


def short(name):
    name = re.sub(r"Cs[0-9A-Za-z]{11}_", "", name)
    return name if len(name) < 100 else "..." + name[-97:]


def handler(funcs, suffix):
    """A handler function by the end of its mangled name (`7ferrite` + `suffix`), if the image has it."""
    hits = [a for a, f in funcs.items() if re.search(r"7ferrite" + suffix + r"$", f["name"])]
    return hits[0] if hits else None


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("-")]
    verbose = "-v" in sys.argv
    nested = "--nested" in sys.argv
    elf = args[0] if args else ELF
    funcs = functions(elf)
    syms = subprocess.run(["arm-none-eabi-nm", elf], capture_output=True, text=True, check=True).stdout
    end = next(int(l.split()[0], 16) for l in syms.splitlines() if l.endswith(" _stack_end"))
    top = next(int(l.split()[0], 16) for l in syms.splitlines() if l.endswith(" _stack_start"))
    root = {}
    for k, pat in TASKS.items():
        hits = [a for a, f in funcs.items() if pat in f["name"]]
        if not hits:
            print(f"stackcheck: no {k} task in {elf}", file=sys.stderr)
            return 1
        root[k] = hits[0]
    fail = []

    def show(label, d, path):
        print(f"  {label:34s} {d:6d} B")
        if verbose:
            for a in path:
                print(f"      {funcs[a]['frame']:6d}  {short(funcs[a]['name'])}")

    print(f"stack room {top - end} B (statics end 0x{end:08x})")
    for k in ("ui", "radio", "input"):
        d, p = deepest(funcs, root[k])
        show(f"{k} task, deepest", d, p)
    steady = deepest(funcs, root["dsp"], DSP_RARE)
    show("dsp task, every block", *steady)
    afsk = deepest(funcs, root["dsp"], [s for s in DSP_RARE if s not in ("7Decoder3set", "8set_afsk")])
    show("dsp task, APRS decoder in or out", *afsk)
    show("dsp task, deepest (SSTV's decoder in)", *deepest(funcs, root["dsp"]))
    if steady[0] > DSP_STEADY_MAX:
        fail.append(f"the DSP task's path on every block is {steady[0]} B (at most {DSP_STEADY_MAX})")
    if afsk[0] > DSP_AFSK_SET_MAX:
        fail.append(f"the DSP task's path putting APRS's decoder in is {afsk[0]} B (at most {DSP_AFSK_SET_MAX})")
    if nested:
        print("nested interrupt levels (--nested):")
        ui = deepest(funcs, root["ui"], not_under=NOT_UNDER)
        rt = [a for a, f in funcs.items() if f["name"] == "main"] + [a for a in [handler(funcs, "18___cortex_m_rt_main")] if a is not None]
        base = sum(funcs[a]["frame"] for a in rt) + 16  # main, its loop and the thread executor's poll
        show("thread: main + UI task", base + ui[0], ui[1])
        total, levels = base + ui[0], 0
        for label, hs in LEVELS:
            best = (0, [])
            for suffix, task in hs:
                h = handler(funcs, suffix)
                if h is None:
                    continue
                d = deepest(funcs, h)
                if task:
                    t = deepest(funcs, root[task])
                    d = (d[0] + t[0], d[1] + t[1])
                best = max(best, d, key=lambda x: x[0])
            if best[0]:
                show(label, best[0], best[1])
                total += best[0]
                levels += 1
        frames = levels * EXC_FRAME
        room = top - end - NESTED_MARGIN
        print(f"  {'exception frames':34s} {frames:6d} B ({levels} x {EXC_FRAME})")
        print(f"  {'sum':34s} {total + frames:6d} B of {room} B (room {top - end} less a margin of {NESTED_MARGIN}): {room - total - frames:+d} B")
        calm = total - deepest(funcs, root["dsp"])[0] + steady[0]
        print(f"  {'sum, no decoder being set up':34s} {calm + frames:6d} B: {room - calm - frames:+d} B")
        if total + frames > room:
            fail.append(f"the nested worst case is {total + frames} B, over the {room} B the stack has")
    for f in fail:
        print("stackcheck: " + f, file=sys.stderr)
    print("stackcheck: " + ("FAIL" if fail else "ok"))
    return 1 if fail else 0


if __name__ == "__main__":
    os.chdir(os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
    sys.exit(main())
