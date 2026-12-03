import assert from "node:assert/strict";
import { test } from "node:test";
import { BluetoothTransport, crc16, encodeFrame, FrameDecoder, MESSAGE, Radio, SerialTransport } from "./link.mjs";

const text = new TextEncoder();
const version = [1, 240, 1, 5, ...text.encode("0.9.9"), 0xc3, 6];

class FakeTransport {
  kind = "usb";
  label = "Fixture";
  baud = 115200;
  received = [];
  decode = new FrameDecoder();

  async write(bytes) {
    for (const request of this.decode.push(bytes)) {
      this.received.push(request);
      const send = (type, data, sequence = request.sequence) => {
        const frame = encodeFrame(type, sequence, data);
        for (let i = 0; i < frame.length; i += 4) this.onData(frame.subarray(i, i + 4));
      };
      const answer = (data) => send(request.type | 0x80, data);
      if (this.handle?.(request, answer)) continue;
      if (request.type === MESSAGE.HELLO) answer([0, ...(this.hello ?? version)]);
      else if (request.type === MESSAGE.UI) answer([0, 1, 0xc3]);
      else if (request.type === MESSAGE.MORE) answer([0, 0, 0xa9]);
      else if (request.type === MESSAGE.STREAM) {
        send(MESSAGE.EVENT, [5, 42]);
        send(MESSAGE.STREAM_MORE | 0x80, [0, 1, 0xc3]);
        send(MESSAGE.STREAM | 0x80, [0, 0, 0xa9], (request.sequence + 1) & 0xff);
      } else answer([0, 0]);
    }
  }

  async setBaud(baud) { this.baud = baud; }
  async close() {}
}

test("Link framing checks a fixed wire vector, fragmentation, corruption, and the payload bound", () => {
  assert.equal(crc16(text.encode("123456789")), 0x29b1);
  const key = encodeFrame(MESSAGE.KEY, 1, [6, 0]);
  assert.equal(Buffer.from(key).toString("hex"), "0430010603bf3500");
  const damaged = key.slice();
  damaged[2] ^= 8;
  const parser = new FrameDecoder();
  assert.deepEqual(parser.push(damaged), []);
  assert.equal(parser.badFrames, 1);
  assert.deepEqual(parser.push(key.subarray(0, 4)), []);
  assert.deepEqual(parser.push(key.subarray(4)), [{ type: MESSAGE.KEY, sequence: 1, payload: Uint8Array.of(6, 0) }]);
  assert.equal(parser.push(encodeFrame(3, 42, new Uint8Array(240)))[0].payload.length, 240);
  assert.throws(() => encodeFrame(3, 42, new Uint8Array(241)), RangeError);
});

test("Radio serialises key batches and streams, decodes split UTF-8, and resumes subscriptions after baud change", async () => {
  const transport = new FakeTransport();
  const radio = new Radio(transport);
  const seen = [];
  radio.onEvent = (payload) => seen.push(Array.from(payload));
  const identity = await radio.start();
  assert.deepEqual([identity.version, identity.build, identity.bench, identity.unofficial, identity.lineCommands], ["0.9.9", "tx+dry", true, true, true]);
  const [, screen] = await Promise.all([radio.keys("MENU 0 2 7"), radio.uiText()]);
  assert.equal(screen, "é");
  assert.deepEqual(seen, [[5, 42]]);
  assert.deepEqual(transport.received.map(frame => frame.type), [1, 0x30, 0x30, 0x30, 0x30, 0x19]);
  assert.deepEqual(transport.received.slice(1, 5).map(frame => frame.payload[0]), [6, 17, 11, 18]);
  await radio.ok(MESSAGE.SUBSCRIBE, [12, 5, 3]);
  assert.equal(transport.received.at(-1).sequence, (transport.received.at(-2).sequence + 2) & 0xff);
  await radio.setBaud(230400);
  assert.equal(radio.baud, 230400);
  assert.deepEqual(transport.received.slice(-3).map(frame => frame.type), [MESSAGE.BAUD, MESSAGE.HELLO, MESSAGE.SUBSCRIBE]);
  assert.deepEqual(transport.received.at(-1).payload, Uint8Array.of(12, 5, 2));
  await radio.close();
  await assert.rejects(radio.uiText(), /disconnected/);
});

test("SerialTransport releases both stream locks and reopens the same selected device", async () => {
  const port = {
    async open({ baudRate }) {
      this.rates = [...this.rates ?? [], baudRate];
      this.readable = new ReadableStream({ start: (controller) => { this.input = controller; } });
      this.writable = new WritableStream();
    },
    async close() {
      assert.equal(this.readable.locked, false);
      assert.equal(this.writable.locked, false);
    },
  };
  await port.open({ baudRate: 115200 });
  const transport = new SerialTransport(port);
  transport.onClose = () => assert.fail("Baud change must not report a disconnect");
  await transport.setBaud(230400);
  assert.deepEqual(port.rates, [115200, 230400]);
  await transport.close();
});

test("Bluetooth sends only the negotiated FF31 unlock, accepts fragmented acknowledgement, and uses ATT-safe writes", async () => {
  const events = new EventTarget();
  const data = new EventTarget();
  data.startNotifications = data.stopNotifications = async () => {};
  const writes = [];
  data.writeValueWithoutResponse = async (part) => { writes.push(part.length); };
  const control = {
    async writeValueWithResponse(bytes) {
      assert.equal(bytes.length, 20);
      assert.deepEqual([...bytes.slice(0, 5)], [63, 63, 63, 63, 2]);
      for (const chunk of [Uint8Array.of(33, 33), Uint8Array.of(33, 33, ...new Uint8Array(16))]) {
        data.value = new DataView(chunk.buffer);
        data.dispatchEvent(new Event("characteristicvaluechanged"));
      }
    },
  };
  events.gatt = { connected: true, connect: async () => events.gatt, disconnect: () => {},
    getPrimaryService: async () => ({ getCharacteristic: async (uuid) => uuid === 0xffe1 ? data : control }) };
  const transport = new BluetoothTransport(events);
  await transport.open();
  await transport.write(new Uint8Array(46));
  assert.deepEqual(writes, [20, 20, 6]);
  assert.ok(await transport.prepareFast());
  assert.ok(await transport.unlockFast());
  await transport.close();
});

test("A selected Bluetooth device reconnects without the chooser and confirms short writes when supported", async () => {
  const device = new EventTarget();
  const data = new EventTarget();
  const writes = [];
  let connects = 0;
  data.properties = { write: true, writeWithoutResponse: true };
  data.startNotifications = data.stopNotifications = async () => {};
  data.writeValueWithResponse = async (part) => writes.push(["confirmed", part.length]);
  data.writeValueWithoutResponse = async (part) => writes.push(["unconfirmed", part.length]);
  device.gatt = {
    connected: false,
    async connect() { this.connected = true; connects++; return this; },
    disconnect() { this.connected = false; },
    getPrimaryService: async () => ({ getCharacteristic: async () => data }),
  };
  const first = await Radio.connectBluetooth(device);
  assert.equal(first.bluetoothDevice, device);
  await first.close();
  const next = await Radio.connectBluetooth(first.bluetoothDevice);
  assert.equal(connects, 2);
  await Promise.all([next.transport.write(new Uint8Array(25)), next.transport.write(new Uint8Array(8))]);
  assert.deepEqual(writes, [["unconfirmed", 20], ["unconfirmed", 5], ["confirmed", 8]]);
  await next.close();
});

test("Bluetooth fast mode proves the negotiated rate and only asks the user for the PIN once", async () => {
  const transport = new FakeTransport();
  transport.kind = "ble";
  transport.baud = 9600;
  transport.hello = version.slice();
  transport.hello[2] = 0;
  transport.prepareFast = async () => true;
  transport.unlockFast = async () => {
    assert.equal(transport.received.at(-1).type, MESSAGE.BAUD);
    assert.deepEqual(transport.received.at(-1).payload, Uint8Array.of(0, 0xc2, 1, 0));
    return true;
  };
  const radio = new Radio(transport);
  let promptCount = 0;
  const info = await radio.start({ pin: async () => { promptCount++; return "2468"; }, fast: true });
  assert.equal(info.baud, 115200);
  assert.equal(info.baudVerified, true);
  assert.equal(info.speedStatus, "negotiated");
  assert.equal(info.transport, "ble");
  assert.equal(promptCount, 1);
  assert.deepEqual(transport.received.map(frame => frame.type), [MESSAGE.HELLO, MESSAGE.AUTH, MESSAGE.BAUD, MESSAGE.HELLO, MESSAGE.AUTH]);
  assert.equal(await radio.uiText(), "é");
  assert.deepEqual(transport.received.slice(-2).map(frame => frame.type), [MESSAGE.UI, MESSAGE.MORE]);
  await radio.close();
});

test("Bluetooth can control the radio at its normal pace when FF31 is unavailable", async () => {
  const transport = new FakeTransport();
  transport.kind = "ble";
  transport.baud = 9600;
  transport.prepareFast = async () => false;
  const radio = new Radio(transport);
  const info = await radio.start({ fast: true });
  assert.equal(info.baud, 9600);
  assert.equal(info.baudVerified, false);
  assert.equal(info.speedStatus, "unknown");
  assert.equal(await radio.uiText(), "é");
  assert.deepEqual(transport.received.map(frame => frame.type), [MESSAGE.HELLO, MESSAGE.UI, MESSAGE.MORE]);
  await radio.close();
});

test("A missing fast unlock acknowledgement allows HELLO and physical baud readback", async () => {
  const transport = new FakeTransport();
  transport.kind = "ble";
  transport.baud = 9600;
  transport.prepareFast = async () => true;
  transport.unlockFast = async () => false;
  const radio = new Radio(transport);
  const info = await radio.start({ fast: true });
  assert.deepEqual(transport.received.map(frame => frame.type), [MESSAGE.HELLO, MESSAGE.BAUD, MESSAGE.HELLO]);
  assert.equal(info.speedStatus, "unknown");
  assert.equal(info.baudVerified, false);

  let reportedBaud = 115200;
  transport.handle = (request, answer) => {
    if (request.type === MESSAGE.CMD) {
      assert.deepEqual(request.payload, text.encode("bt stat"));
      answer([0, 1]);
      return true;
    }
    if (request.type === MESSAGE.MORE) {
      answer([0, 0, ...text.encode(`  bt: USART1 ${reportedBaud} baud, module on (PB9 high)\n`)]);
      return true;
    }
    return false;
  };
  assert.equal(await radio.verifyBaud(), info);
  assert.equal(info.speedStatus, "reported");
  assert.equal(info.baudVerified, true);
  assert.equal(radio.baud, 115200);
  reportedBaud = 9600;
  assert.equal((await radio.verifyBaud()).baud, 9600);
  assert.equal(radio.baud, 9600);
  await radio.close();
});

test("Bluetooth startup recovers when the fast HELLO fails during the radio's rate trial", async () => {
  const transport = new FakeTransport();
  transport.kind = "ble";
  transport.baud = 9600;
  transport.prepareFast = async () => true;
  let unlockAt;
  transport.unlockFast = async () => { unlockAt = Date.now(); return true; };
  transport.handle = (request) => request.type === MESSAGE.HELLO && Date.now() - unlockAt < 3000;
  const radio = new Radio(transport);
  const info = await radio.start({ fast: true });
  assert.deepEqual(transport.received.map(frame => frame.type), [MESSAGE.HELLO, MESSAGE.BAUD, MESSAGE.HELLO, MESSAGE.HELLO]);
  assert.equal(info.baudVerified, false);
  assert.equal(info.speedStatus, "unknown");
  await radio.close();
});

test("A timed-out BLE reply with no delimiter does not consume the next reply", async () => {
  const transport = new FakeTransport();
  transport.kind = "ble";
  const radio = new Radio(transport);
  const send = transport.write.bind(transport);
  transport.write = async () => {
    transport.onData(encodeFrame(MESSAGE.UI | 0x80, 1, [0, 0, 65]).subarray(0, -1));
  };
  await assert.rejects(radio.ok(MESSAGE.UI, [2], { timeout: 30 }), /No answer/);
  transport.write = send;
  assert.equal(await radio.uiText(), "é");
  await radio.close();
});

test("A lost BLE UI first page is retried once, while lost continuations and key replies are not replayed", async () => {
  const transport = new FakeTransport();
  transport.kind = "ble";
  const radio = new Radio(transport);
  transport.handle = (request) => request.type === MESSAGE.UI && transport.received.length === 1;
  assert.equal(await radio.uiText(2), "\u00e9");
  assert.deepEqual(transport.received.map(frame => frame.type), [MESSAGE.UI, MESSAGE.UI, MESSAGE.MORE]);
  assert.deepEqual(transport.received[1].payload, Uint8Array.of(2));
  assert.notEqual(transport.received[0].sequence, transport.received[1].sequence);

  transport.handle = (request) => request.type === MESSAGE.MORE || request.type === MESSAGE.KEY;
  await assert.rejects(radio.uiText(2), /No answer.*0x32/);
  await assert.rejects(radio.ok(MESSAGE.KEY, [6, 2], { timeout: 30 }), /No answer.*0x30/);
  assert.deepEqual(transport.received.slice(3).map(frame => frame.type), [MESSAGE.UI, MESSAGE.MORE, MESSAGE.KEY]);
  await radio.close();
});
