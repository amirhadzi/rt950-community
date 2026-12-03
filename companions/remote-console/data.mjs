// Ferrite LINK-19 screen readback, LINK-42 event records and layout-3 SSTV slots.

const decoder = new TextDecoder();
const LOG_SOURCES = ["APRS", "Pager", "SAME", "DSC", "AIS", "DTMF", "Selcall", "GPS"];
const REPEATER_STATUS = new Set(["Repeater database empty", "Waiting for a position", "No repeaters nearby"]);

function unquote(wire) {
  return wire.slice(1, -1).replace(/\\(.)/gs, "$1");
}

function parseUiLine(line) {
  const tokens = /([^\s"=]+)=("(?:[^"\\]|\\.)*"|[^\s"]*)|("(?:[^"\\]|\\.)*"|[^\s"]+)/g;
  const args = [];
  const fields = Object.create(null);
  for (const [, key, wire, arg] of line.matchAll(tokens)) {
    if (key === undefined) {
      args.push(arg.startsWith('"') ? unquote(arg) : arg);
    } else {
      // Quoted values are display strings, so preserve leading or trailing zeroes.
      fields[key] = wire.startsWith('"') ? unquote(wire) : /^-?\d+$/.test(wire) ? Number(wire) : wire;
    }
  }
  return { kind: args.shift() ?? "", args, fields };
}

function drawnItems(line) {
  // Each command is surrounded by whitespace, which can also occur inside the quoted text.
  const commands = /\s(-?\d+),(-?\d+),(\d+),(\d+),(?:(\d+),([0-9a-f]{4}),(-|[0-9a-f]{4}),("(?:[^"\\]|\\.)*")|([0-9a-f]{4})(,o)?)(?=\s|$)/gi;
  return Array.from(line.matchAll(commands), ([, x, y, width, height, font, fg, bg, label, color, icon]) => {
    const box = { x: Number(x), y: Number(y), width: Number(width), height: Number(height) };
    if (label !== undefined) {
      return { ...box, kind: "text", font: Number(font), fg: parseInt(fg, 16), bg: bg === "-" ? null : parseInt(bg, 16), text: unquote(label) };
    }
    return { ...box, kind: icon ? "icon" : "fill", color: parseInt(color, 16) };
  });
}

function pair(values) {
  const widths = String(values ?? "").split(",");
  return widths.length === 2 && widths.every(width => /^\d+$/.test(width)) ? widths.map(Number) : [];
}

function emptyUi(lines) {
  return {
    lines, screen: null, state: {}, bar: {}, cards: [], rows: [], hints: [],
    repeaters: [], repeaterStatus: null, signals: null, pulses: null, morse: [], bursts: [], texts: [],
    details: [], toast: null, popup: null, selected: null,
  };
}

export function parseUi(text) {
  const ui = emptyUi(text.split(/\r?\n/).filter(Boolean));
  let pattern = null;
  for (const line of ui.lines) {
    if (line.startsWith("t ")) {
      ui.texts.push(...drawnItems(line));
      continue;
    }
    if (line.startsWith("pattern=")) {
      pattern = line.slice("pattern=".length);
      continue;
    }
    if (REPEATER_STATUS.has(line)) {
      ui.repeaterStatus = line;
      continue;
    }
    const { kind, args, fields } = parseUiLine(line);
    switch (kind) {
      case "screen":
        ui.screen = { ...fields, id: args[0] ?? "", name: args[1] ?? args[0] ?? "" };
        break;
      case "state":
      case "bar":
        ui[kind] = fields;
        break;
      case "toast":
      case "popup":
        ui[kind] = { head: args[0] ?? "", body: args[1] ?? "" };
        break;
      case "card":
        ui.cards.push({ ...fields, slot: args[0] ?? "" });
        break;
      case "row": {
        const num = /^\d+$/.test(args[0]) ? Number(args.shift()) : null;
        const [name = "", value = "", ...flags] = args;
        const row = { ...fields, num, name, value, selected: flags.includes("sel"), dot: flags.includes("dot"), grey: flags.includes("grey") };
        ui.rows.push(row);
        if (row.selected) ui.selected = row;
        break;
      }
      case "hints":
        for (let i = 0; i + 1 < args.length; i += 2) ui.hints.push([args[i], args[i + 1]]);
        break;
      case "repeater":
        ui.repeaters.push({ ...fields, name: args[0] ?? "", selected: fields.sel === 1 });
        break;
      case "signals":
        ui.signals = fields;
        break;
      case "pulses":
        ui.pulses = { ...fields, on_us: pair(fields.on_us), gap_us: pair(fields.gap_us) };
        break;
      case "over":
        ui.morse.push({ ...fields, text: args[0] ?? "" });
        break;
      case "burst":
        ui.bursts.push(fields);
        break;
      default:
        ui.details.push({ kind, args, fields, line });
    }
  }
  if (ui.pulses) ui.pulses.pattern = pattern;
  return ui;
}

function pagerCount(value) {
  return /^\d+$/.test(value ?? "") && Number.isSafeInteger(Number(value)) ? Number(value) : null;
}

export function parsePagerStatus(text) {
  const ui = parseUi(text);
  if (!ui.screen) return { state: "gap" };
  const slot = ui.cards.find(card => card.slot === "C" && (card.holder === "pager" || card.kind === "pager"));
  const flex = ui.details.find(item => item.kind === "flexstage" && item.fields.scope === "attempts")?.fields;
  const quality = ui.screen.id === "RxQuality" ? ui.rows.find(row => row.name === "Pager FIFO" || row.name === "Pager ADC") : null;
  const count = name => pagerCount(ui.rows.find(row => row.name === name)?.value);
  const fifo = quality?.name === "Pager FIFO";
  const status = {
    frequency: slot?.freq ?? null,
    accepted: pagerCount(slot?.pages),
    fifoSyncs: fifo ? count("Syncs total") : null,
    flexHeaders: quality?.name === "Pager ADC" ? count("Headers total") : null,
    queued: quality ? count("Queued cand.") : null,
    dropped: quality ? count("Queue drops") : null,
    primaryFiw: pagerCount(flex?.primary_fiw),
    calibrated: pagerCount(flex?.calibrated_frames),
  };
  return { ...status, state: Object.values(status).some(value => value != null) ? "observed" : "unavailable" };
}

export async function readPagerStatus(radio) {
  try {
    return parsePagerStatus(await radio.uiText(0));
  } catch {
    return { state: "gap" };
  }
}

export function pagerStatusLines(status) {
  if (!status) return ["Refresh to read pager status from the radio."];
  if (status.state === "gap") return ["Pager status read interrupted. Refresh to retry."];
  if (status.state === "unavailable") return ["No pager counters exposed on this screen. Open Home or Reception quality on the radio and refresh."];
  const entries = [
    ["Pager slot C MHz", status.frequency], ["Accepted pages since boot", status.accepted],
    ["POCSAG FIFO syncs", status.fifoSyncs], ["FLEX audio headers", status.flexHeaders],
    ["Queued candidates", status.queued], ["Queue drops", status.dropped],
    ["FLEX primary FIW attempts", status.primaryFiw], ["Calibrated FLEX frame attempts", status.calibrated],
  ];
  return [...entries.filter(([, value]) => value != null).map(([label, value]) => `${label}  ${value}`),
    "Open the event log for stored pager messages."];
}

const SCREEN_NAMES = new Map([
  ["Repeaters", "Repeater finder"], ["Scope", "Band scope"], ["Counter", "Frequency counter"],
  ["Log", "Event log"], ["Sstv", "Slow-scan TV"], ["Acars", "ACARS"],
  ["Gps", "GPS position"], ["Hf", "HF"], ["Aprs", "APRS"], ["Sat", "Satellite"],
]);
const SLOT_MODES = ["FM", "NFM", "AM", "USB", "LSB", "CW", "WFM", "NAM"];
const SLOT_POWER = ["Low", "Mid", "High"];
const RADIO_LENGTH = 16;
const SLOT_LENGTH = 29;
const SLOT_NAMES = "ABC";
const NO_CHANNEL = 0xffff;
const NO_SIGNAL = -32768;
const METER_SEGMENTS = 20;

function slotMetadata(bytes, wire, at) {
  const flags = bytes[at];
  const number = wire.getUint16(at + 1, true);
  const freq10 = wire.getUint32(at + 5, true);
  const signal = wire.getInt16(at + 11, true);
  const nameBytes = bytes.subarray(at + 13, at + SLOT_LENGTH);
  const terminator = nameBytes.indexOf(0);
  const name = decoder.decode(terminator === -1 ? nameBytes : nameBytes.subarray(0, terminator));
  const kind = flags & 32 ? "broadcast" : flags & 16 ? "aprs" : "slot";
  const channel = (flags & 1) && number !== NO_CHANNEL ? number : null;
  const head = name || (kind === "broadcast" ? "Broadcast" : kind === "aprs" ? "APRS" : channel === null ? "VFO" : `Memory ${channel + 1}`);
  return {
    head, name, kind, channel, freq: freq10 ? (freq10 / 100000).toFixed(5) : null,
    mode: SLOT_MODES[bytes[at + 9]] ?? null,
    power: SLOT_POWER[bytes[at + 10]] ?? null,
    rssi: signal === NO_SIGNAL ? null : signal,
    rx: Number(Boolean(flags & 4)), scan: Number(Boolean(flags & 2)),
  };
}

// UI what=2 fits one LINK-19 frame. STATE (LINK-67) supplies the display data absent from that status.
export function parseCompactUi(statusText, stateBytes) {
  const line = statusText.split(/\r?\n/).map(item => item.trim()).find(item => item.startsWith("st "));
  const ui = emptyUi(line ? [line] : []);
  const fields = line ? parseUiLine(line).fields : {};
  if (typeof fields.scr === "string" && fields.scr) {
    const id = fields.scr;
    const name = SCREEN_NAMES.get(id) ?? id.replace(/([a-z])([A-Z])/g, "$1 $2");
    ui.screen = { id, name, title: name };
  }
  if (/^[ABC]$/.test(fields.act)) ui.state.active = fields.act;
  for (const field of ["keyed", "remote", "mode"]) {
    if (fields[field] !== undefined) ui.state[field] = fields[field];
  }

  const bytes = stateBytes == null ? null : asBytes(stateBytes);
  const wire = bytes?.length >= RADIO_LENGTH + SLOT_NAMES.length * SLOT_LENGTH && bytes[0] === 1
    ? new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength) : null;
  if (wire) {
    if (ui.state.active === undefined && bytes[1] < SLOT_NAMES.length) ui.state.active = SLOT_NAMES[bytes[1]];
    const flags = bytes[2];
    ui.state.tx = Number(Boolean(flags & 1));
    ui.state.locked = ui.bar.lock = Number(Boolean(flags & 4));
    ui.bar.dry = Number(Boolean(flags & 2));
    ui.bar.low = Number(Boolean(flags & 8));
    ui.bar.battery = bytes[3];
    ui.bar.mv = wire.getUint16(4, true);
    ui.bar.gps = ["off", "searching", "fix"][bytes[6]];
    ui.bar.sats = bytes[7];
  }

  for (let index = 0; index < SLOT_NAMES.length; index++) {
    const slot = SLOT_NAMES[index];
    const status = /^([^/]+)\/(-?\d+)$/.exec(fields[slot]);
    if (!status && !wire) continue;
    const card = { slot, active: Number(slot === ui.state.active) };
    if (wire) Object.assign(card, slotMetadata(bytes, wire, RADIO_LENGTH + SLOT_LENGTH * index));
    if (status) {
      card.state = status[1] === "-" ? "idle" : status[1].replaceAll("_", " ");
      card.meter = Math.max(0, Math.min(METER_SEGMENTS, Number(status[2])));
    }
    ui.cards.push(card);
  }
  return ui;
}

function asBytes(input) {
  if (ArrayBuffer.isView(input)) return new Uint8Array(input.buffer, input.byteOffset, input.byteLength);
  if (input instanceof ArrayBuffer) return new Uint8Array(input);
  throw new TypeError("Expected bytes from the radio");
}

function need(bytes, length) {
  if (bytes.length < length) throw new RangeError("Truncated radio data");
}

class Cursor {
  constructor(input) {
    this.bytes = asBytes(input);
    this.view = new DataView(this.bytes.buffer, this.bytes.byteOffset, this.bytes.byteLength);
    this.offset = 0;
  }

  take(size) {
    need(this.bytes, this.offset + size);
    const at = this.offset;
    this.offset += size;
    return at;
  }

  u8() { return this.view.getUint8(this.take(1)); }
  u16() { return this.view.getUint16(this.take(2), true); }
  u32() { return this.view.getUint32(this.take(4), true); }
  i32() { return this.view.getInt32(this.take(4), true); }

  text() {
    const size = this.u8();
    const at = this.take(size);
    return decoder.decode(this.bytes.subarray(at, at + size));
  }
}

function logRecord(read) {
  const seq = read.u32();
  const age = read.u32();
  const source = read.u8();
  const slot = read.u8();
  const flags = read.u8();
  const freq = read.u32();
  const id = read.u32();
  const x = read.u16();
  const y = read.u16();
  const pos = flags & 2 ? [read.i32() / 1e7, read.i32() / 1e7] : null;
  return {
    seq, ago_s: age === 0xffffffff ? null : age, src: LOG_SOURCES[source] ?? source, slot,
    unread: Boolean(flags & 1), freq, id, x, y, pos, name: read.text(), text: read.text(),
  };
}

export function parseLogPage(body) {
  const read = new Cursor(body);
  const top = read.u32();
  const kept = read.u16();
  const count = read.u8();
  const events = Array.from({ length: count }, () => logRecord(read));
  return { top, kept, events, next: events.at(-1)?.seq ?? null };
}

export function parseEvent(input) {
  const payload = asBytes(input);
  need(payload, 1);
  const code = payload[0];
  const body = payload.subarray(1);
  if (code === 5) return { kind: "log", event: logRecord(new Cursor(body)) };
  if (code === 4) return { kind: "ui", body };
  return { kind: "other", code, body };
}

export function pagerEventProtocol(event) {
  if (event.src !== "Pager" || event.slot !== 2) return null;
  if (event.x === 1600) return "FLEX";
  return event.x === 1200 || event.x === 2400 ? "POCSAG" : null;
}

export const LIVE_VIEW_VERSION = 1;
const LIVE_DICTIONARY = [
  "row ", '" "', " sel", " dot", " grey", "card ", " active=", ' head="', '" state="', ' freq="',
  ' name="', '" mode="', '" tone="', '" shift="', '" power="', '" s="S', '" meter=', " rx=", " scan=",
  " kind=slot", 'hints "', "screen ", '" title="', "bar lock=", " watch=", " inbox=", " battery=",
  " clock=", "state dark=", " keyed=", 'qmenu "',
];

function liveString(read) {
  const size = read.u8();
  const start = read.take(size);
  let wire = "";
  for (const byte of read.bytes.subarray(start, start + size)) {
    wire += LIVE_DICTIONARY[byte - 1] ?? String.fromCharCode(byte);
  }
  return wire;
}

function liveTokens(wire) {
  const tokens = [];
  let start = 0;
  let quoted = false;
  for (let i = 0; i < wire.length; i++) {
    if (quoted && wire[i] === "\\") i++;
    else if (wire[i] === '"') quoted = !quoted;
    else if (wire[i] === " " && !quoted) {
      tokens.push(wire.slice(start, i));
      start = i + 1;
    }
  }
  tokens.push(wire.slice(start));
  return tokens;
}

function liveCheck(lines) {
  let hash = 0x811c9dc5;
  for (const line of lines) {
    for (let i = 0; i < line.length; i++) hash = Math.imul(hash ^ line.charCodeAt(i), 0x01000193);
    hash = Math.imul(hash ^ 10, 0x01000193);
  }
  return hash & 0xffff;
}

// LINK-47. Preserve wire bytes until verification; radio text may contain UTF-8.
export class LiveView {
  constructor() { this.reset(); }

  reset() {
    this.lines = [];
    this.seq = null;
    this.complete = false;
  }

  apply(body) {
    try {
      const read = new Cursor(body);
      const seq = read.u8();
      const flags = read.u8();
      const check = read.u16();
      const count = read.u8();
      const full = flags & 1;
      const more = flags & 2;
      if ((flags & ~3) || count > 48 || (!full && (this.seq === null || seq !== ((this.seq + 1) & 255)))) {
        throw new Error("Live View sequence requires a fresh snapshot");
      }
      const lines = Array.from({ length: count }, (_, i) => full ? "" : this.lines[i] ?? "");
      while (read.offset < read.bytes.length) {
        const op = read.u8();
        const index = op & 63;
        const type = op >>> 6;
        if (index >= count || type === 3) throw new Error("Invalid Live View operation");
        if (type === 0) {
          lines[index] = liveString(read);
          continue;
        }
        const old = liveTokens(lines[index]);
        const size = type === 2 ? old.length : read.u8();
        const changed = read.u8();
        const tokens = Array.from({ length: size }, (_, i) => old[i] ?? "");
        for (let i = 0; i < changed; i++) {
          const tag = read.u8();
          const tokenIndex = tag & 127;
          if (tokenIndex >= size) throw new Error("Invalid Live View token index");
          const value = liveString(read);
          const key = tag & 128 ? /^([^"=]+)=/.exec(tokens[tokenIndex])?.[0] ?? "" : "";
          tokens[tokenIndex] = key + value;
        }
        lines[index] = tokens.join(" ");
      }
      if (!more && liveCheck(lines) !== check) throw new Error("Invalid Live View checksum");
      this.lines = lines;
      this.seq = seq;
      this.complete = !more;
      return true;
    } catch {
      this.reset();
      return false;
    }
  }

  text() {
    if (!this.complete || !this.lines.length) return "";
    return decoder.decode(Uint8Array.from(`${this.lines.join("\n")}\n`, char => char.charCodeAt(0)));
  }
}

export const SSTV = Object.freeze({
  base: 0x15d000, slotCount: 4, slotSize: 41 * 4096, headerSize: 64,
  pixelOffset: 4096, width: 320, maxLines: 256, chunkSize: 232,
});
const SSTV_MODES = new Map([[0, "Unknown"], [8, "Robot 36"], [44, "Martin M1"], [60, "Scottie S1"], [95, "PD120"], [99, "PD90"]]);

export function parseSstvHeader(input) {
  const bytes = asBytes(input);
  need(bytes, SSTV.headerSize);
  if (decoder.decode(bytes.subarray(0, 4)) !== "SSTV") return null;
  const header = new DataView(bytes.buffer, bytes.byteOffset, SSTV.headerSize);
  const kind = bytes[5];
  const vis = bytes[6];
  const width = header.getUint16(8, true);
  const lines = header.getUint16(10, true);
  if (bytes[4] !== 1 || (kind !== 1 && kind !== 2) || width !== SSTV.width || (lines !== 0xffff && lines > SSTV.maxLines)) {
    throw new Error("Unsupported SSTV picture header");
  }
  const name = bytes.subarray(20, 36);
  const end = name.findIndex(byte => byte === 0 || byte === 0xff);
  const freq10 = header.getUint32(16, true);
  return {
    kind: kind === 1 ? "received" : "to send", mode: SSTV_MODES.get(vis) ?? `VIS ${vis}`, vis,
    complete: !(bytes[7] & 1), lines: lines === 0xffff ? null : lines, width,
    freq: freq10 ? freq10 / 100000 : null, name: decoder.decode(end === -1 ? name : name.subarray(0, end)),
    seq: header.getUint32(36, true), utc: header.getUint32(12, true),
  };
}

function red(pixel) { const level = (pixel >>> 11) & 31; return (level << 3) | (level >>> 2); }
function green(pixel) { const level = (pixel >>> 5) & 63; return (level << 2) | (level >>> 4); }
function blue(pixel) { const level = pixel & 31; return (level << 3) | (level >>> 2); }

export function rgb565ToCss(pixel) {
  return `rgb(${red(pixel)} ${green(pixel)} ${blue(pixel)})`;
}

export function rgb565ToRgba(input) {
  const bytes = asBytes(input);
  if (bytes.length % 2 !== 0) throw new RangeError("An RGB565 pixel needs two bytes");
  const rgba = new Uint8ClampedArray(bytes.length * 2);
  for (let i = 0; i < bytes.length; i += 2) {
    const pixel = bytes[i] | (bytes[i + 1] << 8);
    rgba[i * 2] = red(pixel);
    rgba[i * 2 + 1] = green(pixel);
    rgba[i * 2 + 2] = blue(pixel);
    rgba[i * 2 + 3] = 255;
  }
  return rgba;
}
