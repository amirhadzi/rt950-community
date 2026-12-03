import assert from "node:assert/strict";
import test from "node:test";
import { parseUi, parseCompactUi, parseLogPage, parseEvent, parseSstvHeader, rgb565ToRgba, rgb565ToCss, LiveView, SSTV } from "./data.mjs";

test("structured UI keeps radio display strings and identifies the selected row", () => {
  const ui = parseUi(String.raw`screen Home "Home" title="RT-950 Pro"
state active=B keyed=- dark=0
bar gps=fix battery=80 dry=1 clock=07:15
card A active=0 head="Memory 004" name="Tower \"north\" path \\ 01" rssi=-82 freq="433.32500"
row 0 "Edit" "0012" grey
row 2 "Mode" "NFM" sel dot
help "Settings" "Long press for options"
hints "MENU" "OK" "BACK" "Back"`);
  assert.deepEqual(ui.screen, { id: "Home", name: "Home", title: "RT-950 Pro" });
  assert.equal(ui.state.active, "B");
  assert.equal(ui.bar.battery, 80);
  assert.equal(ui.cards[0].name, 'Tower "north" path \\ 01');
  assert.equal(ui.cards[0].freq, "433.32500");
  assert.equal(ui.cards[0].rssi, -82);
  assert.equal(ui.rows[0].value, "0012");
  assert.equal(ui.rows[0].grey, true);
  assert.equal(ui.selected.num, 2);
  assert.equal(ui.selected.dot, true);
  assert.deepEqual(ui.hints, [["MENU", "OK"], ["BACK", "Back"]]);
  assert.equal(ui.details[0].args[1], "Long press for options");
});

test("structured firmware additions expose repeater results, pulse patterns, levels and Morse", () => {
  const repeaters = parseUi(`screen Repeaters "Repeater finder" title="Repeater"\r\nrepeater DEMO1 rx10=43332500 tx10=43492500 tone=825 m=0 sel=1\r\n`);
  assert.deepEqual(repeaters.repeaters[0], { name: "DEMO1", rx10: 43332500, tx10: 43492500, tone: 825, m: 0, sel: 1, selected: true });
  assert.equal(parseUi("Waiting for a position").repeaterStatus, "Waiting for a position");
  const pulse = parseUi("signals page=pulses ready=1 sample_us=1000 min_us=3000\npulses n=4 other=0 on_us=5000,10000 gap_us=11000,0\npattern=Variable width");
  assert.equal(pulse.signals.sample_us, 1000);
  assert.deepEqual(pulse.pulses.on_us, [5000, 10000]);
  assert.equal(pulse.pulses.pattern, "Variable width");
  assert.equal(parseUi("signals page=levels floor=-110\nburst ago=1 ms=170 dbm=-82").bursts[0].dbm, -82);
  assert.equal(parseUi('signals page=morse n=1 hz=550 key=0\nover ago=2 wpm=12 hz=550 "CQ CQ"').morse[0].text, "CQ CQ");
});

test("canvas readback parses drawing order, bounds, RGB565 and escaped text", () => {
  const ui = parseUi(String.raw`t 0,8,240,20,0700 4,8,10,8,ffff,o -1,9,181,11,2,07e0,-,"Select \"DEMO1\"" 8,20,4,5,5,f800,0000,"A"`);
  assert.deepEqual(ui.texts.map(item => item.kind), ["fill", "icon", "text", "text"]);
  assert.deepEqual(ui.texts[2], { kind: "text", x: -1, y: 9, width: 181, height: 11, font: 2, fg: 0x07e0, bg: null, text: 'Select "DEMO1"' });
  assert.equal(ui.texts[3].bg, 0);
  assert.equal(rgb565ToCss(ui.texts[3].fg), "rgb(255 0 0)");
});

test("compact status alone reports the screen and slots without inventing metadata", () => {
  const status = "st scr=Repeaters act=B keyed=- remote=0 mode=off A=RX_muted/12 B=-/0 C=heard/32 xb=0\r\n";
  const ui = parseCompactUi(status);
  assert.deepEqual(ui.screen, { id: "Repeaters", name: "Repeater finder", title: "Repeater finder" });
  assert.deepEqual(ui.state, { active: "B", keyed: "-", remote: 0, mode: "off" });
  assert.deepEqual(ui.bar, {});
  assert.deepEqual(ui.cards, [
    { slot: "A", active: 0, state: "RX muted", meter: 12 },
    { slot: "B", active: 1, state: "idle", meter: 0 },
    { slot: "C", active: 0, state: "heard", meter: 20 },
  ]);
  assert.deepEqual(ui.repeaters, []);
  assert.deepEqual(parseCompactUi(status, new Uint8Array(102)), ui);
  assert.deepEqual(parseCompactUi(status, new Uint8Array(103).fill(2)), ui);
});

test("compact status can be enriched with a version-one little-endian STATE record", () => {
  const padded = Buffer.alloc(110);
  const bytes = padded.subarray(3, 106);
  bytes.set([1, 0, 0x0f, 63, 0xfc, 0x1c, 1, 9]);
  const slots = [
    { at: 16, flags: 5, channel: 33, hz10: 14652000, mode: 1, power: 2, signal: -88, name: "Café" },
    { at: 45, flags: 16, channel: 65535, hz10: 14480000, mode: 0, power: 0, signal: -32768, name: "" },
    { at: 74, flags: 34, channel: 65535, hz10: 10050000, mode: 6, power: 1, signal: -76, name: "Local FM" },
  ];
  for (const { at, flags, channel, hz10, mode, power, signal, name } of slots) {
    bytes[at] = flags;
    bytes.writeUInt16LE(channel, at + 1);
    bytes.writeUInt16LE(65535, at + 3);
    bytes.writeUInt32LE(hz10, at + 5);
    bytes.set([mode, power], at + 9);
    bytes.writeInt16LE(signal, at + 11);
    bytes.write(name, at + 13);
  }
  const status = "st scr=Home act=B keyed=SAT remote=1 mode=sat A=RX/13 B=-/0 C=scanning/4 xb=0";
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.length);
  const ui = parseCompactUi(status, view);
  assert.equal(ui.state.active, "B"); // A slower STATE refresh can disagree with the latest compact status.
  assert.equal(ui.state.keyed, "SAT");
  assert.deepEqual(ui.bar, { lock: 1, dry: 1, low: 1, battery: 63, mv: 7420, gps: "searching", sats: 9 });
  assert.deepEqual(ui.cards[0], {
    slot: "A", active: 0, head: "Café", name: "Café", kind: "slot", channel: 33, freq: "146.52000", mode: "NFM",
    power: "High", rssi: -88, rx: 1, scan: 0, state: "RX", meter: 13,
  });
  assert.equal(ui.cards[1].head, "APRS");
  assert.equal(ui.cards[1].rssi, null);
  assert.equal(ui.cards[1].channel, null);
  assert.equal(ui.cards[2].kind, "broadcast");
  assert.equal(ui.cards[2].mode, "WFM");
  assert.equal(ui.cards[2].scan, 1);
});

function record() {
  const b = Buffer.alloc(23 + 8 + 2 + 2 + 3);
  b.writeUInt32LE(0x12345678, 0);
  b.writeUInt32LE(0xffffffff, 4);
  b[8] = 7;
  b[9] = 2;
  b[10] = 3;
  b.writeUInt32LE(14582500, 11);
  b.writeUInt32LE(999, 15);
  b.writeUInt16LE(35, 19);
  b.writeUInt16LE(17, 21);
  b.writeInt32LE(518250000, 23);
  b.writeInt32LE(-1250000, 27);
  b.set([2, 82, 88, 3, 72, 73, 33], 31);
  return b;
}

test("historical and live log events share the same wire decoder", () => {
  const raw = record();
  const body = Buffer.concat([Buffer.from([0x78, 0x56, 0x34, 0x12, 2, 0, 1]), raw]);
  const view = new DataView(body.buffer, body.byteOffset, body.byteLength);
  const page = parseLogPage(view);
  assert.equal(page.kept, 2);
  assert.equal(page.top, 0x12345678);
  assert.equal(page.next, page.top);
  const event = { seq: page.top, ago_s: null, src: "GPS", slot: 2, unread: true, freq: 14582500, id: 999, x: 35, y: 17, pos: [51.825, -0.125], name: "RX", text: "HI!" };
  assert.deepEqual(page.events, [event]);
  assert.deepEqual(parseEvent(Buffer.concat([Buffer.of(5), raw])), { kind: "log", event });
  assert.equal(parseEvent(Buffer.of(4, 0, 1)).kind, "ui");
  assert.equal(parseLogPage(new Uint8Array(7)).next, null);
  assert.throws(() => parseLogPage(view.buffer.slice(view.byteOffset, view.byteOffset + view.byteLength - 1)), /Truncated/);
});

test("SSTV validates the wire header and converts little-endian RGB565 to RGBA", () => {
  const header = Buffer.alloc(SSTV.headerSize, 0xff);
  assert.equal(parseSstvHeader(header), null);
  header.write("SSTV");
  header.set([1, 1, 8, 0], 4);
  header.writeUInt16LE(320, 8);
  header.writeUInt16LE(240, 10);
  header.writeUInt32LE(1796198400, 12);
  header.writeUInt32LE(14450000, 16);
  header.write("Picture", 20);
  header.writeUInt32LE(21, 36);
  assert.deepEqual(parseSstvHeader(header), { kind: "received", mode: "Robot 36", vis: 8, complete: true, lines: 240, width: 320, freq: 144.5, name: "Picture", seq: 21, utc: 1796198400 });
  header.writeUInt16LE(0xffff, 10);
  header[7] = 1;
  assert.equal(parseSstvHeader(header).lines, null);
  assert.equal(parseSstvHeader(header).complete, false);
  header.writeUInt16LE(SSTV.maxLines + 1, 10);
  assert.throws(() => parseSstvHeader(header), /Unsupported/);
  assert.deepEqual([...rgb565ToRgba(Uint8Array.of(0, 248, 224, 7, 31, 0, 255, 255))], [255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255]);
  assert.throws(() => rgb565ToRgba(Uint8Array.of(0)), /two bytes/);
});

function liveFrame(seq, flags, lines, ops) {
  const header = Buffer.from([seq, flags, 0, 0, lines.length]);
  let hash = 0x811c9dc5;
  for (const byte of Buffer.from(lines.join("\n") + "\n")) hash = Math.imul(hash ^ byte, 0x01000193);
  header.writeUInt16LE(hash & 0xffff, 2);
  return Buffer.concat([header, Buffer.from(ops)]);
}

test("Live View decodes a split snapshot and checked value-only token changes across wraparound", () => {
  const view = new LiveView();
  const lines = ['screen Home "Radio · home" title="Home"', "state active=A"];
  const first = [22, ...Buffer.from('Home "Radio · home'), 23, ...Buffer.from('Home"')];
  assert.equal(view.apply(liveFrame(254, 3, lines, [0, first.length, ...first])), true);
  assert.equal(view.complete, false);
  assert.equal(view.text(), "");
  const second = [...Buffer.from("state"), 7, 65];
  assert.equal(view.apply(liveFrame(255, 0, lines, [1, second.length, ...second])), true);
  assert.equal(view.complete, true);
  assert.equal(parseUi(view.text()).screen.name, "Radio · home");
  lines[1] = "state active=B";
  assert.equal(view.apply(liveFrame(0, 0, lines, [129, 1, 129, 1, 66])), true);
  assert.equal(parseUi(view.text()).state.active, "B");
  lines[1] += " dark=1";
  const patch = Buffer.from("dark=1");
  assert.equal(view.apply(liveFrame(1, 0, lines, [65, 3, 1, 2, patch.length, ...patch])), true);
  assert.equal(parseUi(view.text()).state.dark, 1);
  assert.equal(view.apply(liveFrame(3, 0, lines, [])), false);
  assert.equal(view.complete, false);
  assert.equal(view.apply(liveFrame(4, 1, [lines[0]], [0, first.length, ...first])), true);
  const corrupt = liveFrame(5, 0, [lines[0]], []);
  corrupt[2] ^= 1;
  assert.equal(view.apply(corrupt), false);
});
