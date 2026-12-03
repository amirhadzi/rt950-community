import assert from "node:assert/strict";
import test from "node:test";
import { AudioCapture, AudioMonitor, decodeMuLaw } from "./audio.mjs";
import { MESSAGE } from "./link.mjs";

function payload(sequence, { silence = false, slot = 1, flags = 1 } = {}) {
  const p = new Uint8Array(silence ? 4 : 196);
  p.set([sequence & 255, sequence >>> 8, slot, flags]);
  p.fill(0x80, 4);
  return p;
}

test("G.711 expands to the firmware's signed PCM values", () => {
  assert.deepEqual([...decodeMuLaw(Uint8Array.of(0, 0x80, 0x7f, 0xff, 0xfe, 0x7e))], [-32124, 32124, 0, 0, 8, -8]);
});

test("capture tracks wrapped and lost frames and encodes an interoperable mono WAV", () => {
  const capture = new AudioCapture(2);
  assert.equal(capture.wavBytes(), null);
  capture.accept(payload(0xffff));
  assert.equal(capture.stats.source, "Slot B");
  capture.accept(payload(0));
  assert.equal(capture.accept(payload(0)), null);
  capture.accept(payload(2, { silence: true }));
  capture.accept(Uint8Array.of(3));
  const stats = capture.stats;
  const samples = 192 * (2 + 1 + 62);
  assert.equal(stats.source, "Quiet");
  assert.equal(stats.blocks, 2);
  assert.equal(stats.keepalives, 1);
  assert.equal(stats.lost, 1);
  assert.equal(stats.invalid, 1);
  assert.equal(stats.durationSeconds, samples / 12000);
  const wav = capture.wavBytes();
  const view = new DataView(wav.buffer);
  const ascii = (start, length) => new TextDecoder().decode(wav.subarray(start, start + length));
  assert.equal(ascii(0, 4), "RIFF");
  assert.equal(ascii(8, 8), "WAVEfmt ");
  assert.equal(ascii(36, 4), "data");
  assert.equal(view.getUint32(4, true), wav.length - 8);
  assert.equal(view.getUint16(20, true), 1);
  assert.equal(view.getUint16(22, true), 1);
  assert.equal(view.getUint32(24, true), 12000);
  assert.equal(view.getUint16(34, true), 16);
  assert.equal(view.getUint32(40, true), samples * 2);
  assert.equal(view.getInt16(44, true), 32124);
  assert.equal(view.getInt16(44 + 192 * 4, true), 0);
});

test("a full recording keeps counting and decoding live blocks", () => {
  const capture = new AudioCapture(0.001);
  capture.accept(payload(1));
  assert.equal(capture.accept(payload(2)).length, 192);
  assert.equal(capture.stats.captureFull, true);
  assert.equal(capture.stats.blocks, 2);
  assert.equal(capture.wavBytes().length, 44 + 24);
});

function simulatedRadio() {
  const sent = [];
  const context = {
    currentTime: 1,
    destination: {},
    async resume() { sent.push("resume"); },
    async close() { sent.push("close"); },
    createBuffer(channels, samples, rate) {
      assert.equal(channels, 1);
      assert.equal(rate, 12000);
      return { duration: samples / rate, getChannelData: () => new Float32Array(samples) };
    },
    createBufferSource() {
      return { start: (time) => sent.push(["play", time]), connect() {}, disconnect() {} };
    },
  };
  const radio = {
    kind: "usb", identity: { caps: 2 }, baud: 115200, onAudio: null,
    async setBaud(baud) { sent.push(["baud", baud]); this.baud = baud; },
    async ok(message, arg) {
      assert.equal(message, MESSAGE.AUDIO);
      sent.push(["audio", arg[0]]);
      return Uint8Array.of(0xe0, 0x2e, 192, 0);
    },
  };
  return { radio, context, sent };
}

test("monitor negotiates the required USB rate, plays samples, then restores the session", async () => {
  const { radio, context, sent } = simulatedRadio();
  let forwarded = 0;
  const onAudio = () => forwarded++;
  radio.onAudio = onAudio;
  const monitor = new AudioMonitor(radio, { contextFactory: () => context });
  try {
    await monitor.start();
    assert.equal(monitor.stats.active, true);
    assert.deepEqual(sent, ["resume", ["baud", 230400], ["audio", 1]]);
    radio.onAudio(MESSAGE.AUDIO_DATA, payload(1));
    radio.onAudio(MESSAGE.AUDIO_RAW, payload(2));
    assert.equal(forwarded, 2);
    assert.equal(monitor.stats.blocks, 1);
    assert.deepEqual(sent.at(-1), ["play", 1.04]);
    assert.ok(monitor.wavBytes());
    await monitor.stop();
    assert.equal(monitor.stats.active, false);
    assert.equal(radio.onAudio, onAudio);
    assert.deepEqual(sent.slice(-3), [["audio", 0], ["baud", 115200], "close"]);
  } finally {
    await monitor.dispose();
  }
});

test("Bluetooth refuses monitoring before allocating audio resources", async () => {
  const { radio, sent } = simulatedRadio();
  radio.kind = "bluetooth";
  const monitor = new AudioMonitor(radio, { contextFactory() { throw new Error("should not allocate"); } });
  await assert.rejects(monitor.start(), /requires the radio's USB link/);
  assert.deepEqual(sent, []);
});

test("stopping while the start response is outstanding still stops firmware audio", async () => {
  const { radio, context, sent } = simulatedRadio();
  let acknowledge;
  const realOk = radio.ok;
  radio.ok = (message, arg) => arg[0] ? new Promise((resolve) => { acknowledge = resolve; }) : realOk(message, arg);
  const monitor = new AudioMonitor(radio, { contextFactory: () => context });
  const start = monitor.start();
  await new Promise((resolve) => setImmediate(resolve));
  const stop = monitor.stop();
  acknowledge(Uint8Array.of(0xe0, 0x2e, 192, 0));
  await Promise.all([start, stop]);
  assert.equal(monitor.stats.state, "idle");
  assert.deepEqual(sent, ["resume", ["baud", 230400], ["audio", 0], ["baud", 115200], "close"]);
});
