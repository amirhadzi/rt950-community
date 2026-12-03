// RT-950 Pro Link v1, as implemented in ferrite-core/src/link.rs.
export const MESSAGE = Object.freeze({
  HELLO: 0x01, INFO: 0x02, AUTH: 0x04,
  BEGIN: 0x13, END: 0x14, STREAM: 0x19, STREAM_MORE: 0x1a, BAUD: 0x20,
  KEY: 0x30, CMD: 0x31, MORE: 0x32, UI: 0x33, STATE: 0x34, TUNE: 0x35,
  LOG_READ: 0x40, SUBSCRIBE: 0x50, EVENT: 0x51, HEARD: 0x52, MSGS: 0x53,
  AUDIO: 0x56, AUDIO_DATA: 0x57, AUDIO_RAW: 0x58, DATA_READ: 0x61, DATA_WRITE: 0x62,
});

const ANSWER = 0x80;
const MAX_PAYLOAD = 240;
const MAX_ENCODED = MAX_PAYLOAD + 5;
const BLE_SERVICE = 0xffe0;
const BLE_DATA = 0xffe1;
const BLE_CONTROL_SERVICE = 0xff30;
const BLE_CONTROL = 0xff31;
const FAST_BAUD = 115200;
const SLOW_BAUD = 9600;
const CABLE_RATES = [115200, 230400, 460800, 921600];
const QUIET_MS = 5000;
const EMPTY = new Uint8Array();

const KEYS = Object.freeze({
  SIDE1: 0, SIDE2: 1, VM: 2, SLOT: 3, LEFT: 4, RIGHT: 5, MENU: 6, OK: 6,
  UP: 7, DOWN: 8, BACK: 9, 1: 10, 2: 11, 3: 12, STAR: 13, 4: 14, 5: 15,
  6: 16, 0: 17, 7: 18, 8: 19, 9: 20, HASH: 21, "*": 13, "#": 21,
});
const KEY_ACTION = Object.freeze({ up: 0, down: 1, short: 2, long: 3 });
const STATUS = ["OK", "Bad frame", "Unknown command", "Bad argument", "Refused", "PIN required",
  "Waiting for approval", "Radio is busy", "Not found", "Invalid", "Cancelled"];
const BUILD = ["receive", "tx", "tx-dry", "tx+dry"];
const encoder = new TextEncoder();
const decoder = new TextDecoder();
const delay = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

export function crc16(bytes) {
  let crc = 0xffff;
  for (const byte of bytes) {
    crc ^= byte << 8;
    for (let bit = 0; bit < 8; bit++) {
      crc = ((crc << 1) ^ (crc & 0x8000 ? 0x1021 : 0)) & 0xffff;
    }
  }
  return crc;
}

export function encodeFrame(type, sequence, payload = EMPTY) {
  if (payload.length > MAX_PAYLOAD) throw new RangeError("Radio payload exceeds 240 bytes");
  const body = new Uint8Array(payload.length + 4);
  body.set([type, sequence]);
  body.set(payload, 2);
  new DataView(body.buffer).setUint16(body.length - 2, crc16(body.subarray(0, -2)), true);

  // All supported Link frames are shorter than a 254-byte COBS run.
  const wire = new Uint8Array(body.length + 2);
  let marker = 0;
  let cursor = 1;
  for (const byte of body) {
    if (byte) wire[cursor++] = byte;
    else {
      wire[marker] = cursor - marker;
      marker = cursor++;
    }
  }
  wire[marker] = cursor - marker;
  return wire;
}

function decodeFrame(encoded) {
  const body = new Uint8Array(encoded.length);
  let size = 0;
  for (let cursor = 0; cursor < encoded.length;) {
    const code = encoded[cursor];
    if (!code || cursor + code > encoded.length) return null;
    const end = cursor + code;
    body.set(encoded.subarray(cursor + 1, end), size);
    size += code - 1;
    cursor = end;
    if (code < 0xff && cursor < encoded.length) body[size++] = 0;
  }
  if (size < 4 || size > MAX_PAYLOAD + 4) return null;
  const expected = body[size - 2] | body[size - 1] << 8;
  if (crc16(body.subarray(0, size - 2)) !== expected) return null;
  return { type: body[0], sequence: body[1], payload: body.slice(2, size - 2) };
}

export class FrameDecoder {
  #buffer = new Uint8Array(MAX_ENCODED);
  #length = 0;
  #overflow = false;
  badFrames = 0;

  reset() {
    this.#length = 0;
    this.#overflow = false;
  }

  push(bytes) {
    const frames = [];
    for (const byte of bytes) {
      if (byte === 0) {
        if (this.#overflow) this.badFrames++;
        else if (this.#length) {
          const frame = decodeFrame(this.#buffer.subarray(0, this.#length));
          if (frame) frames.push(frame);
          else this.badFrames++;
        }
        this.reset();
      } else if (this.#length < this.#buffer.length) {
        this.#buffer[this.#length++] = byte;
      } else this.#overflow = true;
    }
    return frames;
  }
}

export class RadioError extends Error {
  constructor(status, payload) {
    super(status === 9 && payload.length ? decoder.decode(payload) : STATUS[status] ?? `Radio status ${status}`);
    this.status = status;
  }
}

export class RadioTimeout extends Error {
  constructor(type) {
    super(`No answer to radio command 0x${type.toString(16)}`);
    this.type = type;
  }
}

export class SerialTransport {
  kind = "usb";
  label = "USB serial";
  baud = FAST_BAUD;

  static async connect() {
    if (!globalThis.navigator?.serial) throw new Error("Web Serial is unavailable. Open this app in desktop Chrome.");
    const port = await navigator.serial.requestPort();
    await port.open({ baudRate: FAST_BAUD, bufferSize: 4096 });
    try {
      return new SerialTransport(port);
    } catch (error) {
      await port.close().catch(() => {});
      throw error;
    }
  }

  constructor(port) {
    this.port = port;
    this.attach();
  }

  attach() {
    this.reader = this.port.readable.getReader();
    this.writer = this.port.writable.getWriter();
    this.reading = this.read();
  }

  async read() {
    try {
      for (;;) {
        const { value, done } = await this.reader.read();
        if (done) break;
        this.onData?.(value);
      }
      if (!this.releasing) this.onClose?.(new Error("USB serial disconnected"));
    } catch (error) {
      if (!this.releasing) this.onClose?.(error);
    } finally {
      this.reader.releaseLock();
    }
  }

  write(bytes) { return this.writer.write(bytes); }

  async release() {
    if (!this.writer) return;
    await this.reader.cancel().catch(() => {});
    await this.reading;
    await this.writer.abort().catch(() => {});
    this.writer.releaseLock();
    this.writer = null;
    await this.port.close();
  }

  stop() {
    this.releasing ??= this.release().finally(() => { this.releasing = null; });
    return this.releasing;
  }

  async setBaud(baud) {
    await this.stop();
    if (this.closing) throw new Error("USB serial closed");
    await this.port.open({ baudRate: baud, bufferSize: 4096 });
    if (this.closing) {
      await this.port.close();
      throw new Error("USB serial closed");
    }
    this.baud = baud;
    this.attach();
  }

  async close() {
    this.closing = true;
    await this.stop().catch(() => {});
  }
}

export class BluetoothTransport {
  #writes = Promise.resolve();
  kind = "ble";
  baud = SLOW_BAUD;

  static async connect(device) {
    if (!device) {
      if (!globalThis.navigator?.bluetooth) throw new Error("Web Bluetooth is unavailable. Open this app in desktop Chrome.");
      device = await navigator.bluetooth.requestDevice({
        filters: [{ services: [BLE_SERVICE] }], optionalServices: [BLE_CONTROL_SERVICE],
      });
    }
    const transport = new BluetoothTransport(device);
    try {
      await transport.open();
      return transport;
    } catch (error) {
      await transport.close();
      throw error;
    }
  }

  constructor(device) {
    this.device = device;
    this.label = device.name || "Bluetooth radio";
    this.disconnected = () => this.onClose?.(new Error("Bluetooth disconnected"));
    this.notification = ({ target }) => {
      const { buffer, byteOffset, byteLength } = target.value;
      const bytes = new Uint8Array(buffer, byteOffset, byteLength);
      if (this.unlockBytes) this.unlockBytes(bytes);
      else this.onData?.(bytes);
    };
  }

  async open() {
    this.device.addEventListener("gattserverdisconnected", this.disconnected);
    this.server = await this.device.gatt.connect();
    this.service = await this.server.getPrimaryService(BLE_SERVICE);
    this.data = await this.service.getCharacteristic(BLE_DATA);
    this.data.addEventListener("characteristicvaluechanged", this.notification);
    await this.data.startNotifications();
  }

  write(bytes) {
    const sent = this.#writes.then(() => this.#writeChunks(bytes));
    this.#writes = sent.catch(() => {});
    return sent;
  }

  async #writeChunks(bytes) {
    // The BT513 accepts default ATT-sized chunks. GATT connection speed and UART rate are separate.
    const withResponse = this.data.properties?.write && typeof this.data.writeValueWithResponse === "function";
    const withoutResponse = this.data.properties?.writeWithoutResponse !== false && typeof this.data.writeValueWithoutResponse === "function";
    if (!withResponse && !withoutResponse) throw new Error("Bluetooth data characteristic is not writable");
    for (let offset = 0; offset < bytes.length; offset += 20) {
      if (this.closing) throw new Error("Bluetooth disconnected");
      const chunk = bytes.subarray(offset, offset + 20);
      if (withResponse && (bytes.length <= 20 || !withoutResponse)) await this.data.writeValueWithResponse(chunk);
      else await this.data.writeValueWithoutResponse(chunk);
      await delay(25);
    }
  }

  async prepareFast() {
    try {
      this.control = await this.service.getCharacteristic(BLE_CONTROL).catch(async () => {
        const controlService = await this.server.getPrimaryService(BLE_CONTROL_SERVICE);
        return controlService.getCharacteristic(BLE_CONTROL);
      });
      return this.control.properties?.write !== false && typeof this.control.writeValueWithResponse === "function";
    } catch {
      return false;
    }
  }

  async unlockFast() {
    // The only module control command this app issues. See firmware LINK-25.1.
    const command = new Uint8Array(20);
    command.set([0x3f, 0x3f, 0x3f, 0x3f, 0x02]);
    crypto.getRandomValues(command.subarray(5));
    let timer;
    const response = new Promise((resolve) => {
      const ack = new Uint8Array(20);
      let count = 0;
      this.unlockBytes = (bytes) => {
        for (const byte of bytes) {
          if (count >= ack.length) continue;
          if (count < 4 && byte !== 0x21) count = 0;
          if (count >= 4 || byte === 0x21) ack[count++] = byte;
        }
        if (count === ack.length) resolve(true);
      };
      timer = setTimeout(() => resolve(false), 1500);
    });
    try {
      await this.control.writeValueWithResponse(command);
      return await response;
    } finally {
      clearTimeout(timer);
      this.unlockBytes = null;
    }
  }

  async close() {
    if (this.closing) return;
    this.closing = true;
    this.device.removeEventListener("gattserverdisconnected", this.disconnected);
    if (this.data) {
      this.data.removeEventListener("characteristicvaluechanged", this.notification);
      await this.data.stopNotifications().catch(() => {});
    }
    if (this.device.gatt.connected) this.device.gatt.disconnect();
  }
}

export class Radio {
  #queue = Promise.resolve();
  #sequence = 0;
  #pending = null;
  #lastSend = -Infinity;
  #closed = false;
  #decoder = new FrameDecoder();
  #subscription = null;

  onEvent = null;
  onAudio = null;
  onDisconnect = null;
  stats = { rxBytes: 0, txBytes: 0, frames: 0, badFrames: 0 };

  static async connectUSB() { return new Radio(await SerialTransport.connect()); }
  static async connectBluetooth(device) { return new Radio(await BluetoothTransport.connect(device)); }

  get kind() { return this.transport.kind; }
  get baud() { return this.transport.baud; }
  get bluetoothDevice() { return this.kind === "ble" ? this.transport.device : null; }

  constructor(transport) {
    this.transport = transport;
    transport.onData = (bytes) => this.#receive(bytes);
    transport.onClose = (error) => {
      this.#disconnect(error);
      void transport.close().catch(() => {});
    };
  }

  #run(fn) {
    const result = this.#queue.then(() => {
      if (this.#closed) throw new Error("Radio disconnected");
      return fn();
    });
    this.#queue = result.catch(() => {});
    return result;
  }

  #disconnect(error) {
    if (this.#closed) return;
    this.#closed = true;
    this.#pending?.fail(error);
    this.onDisconnect?.(error);
  }

  async close() {
    this.#disconnect(new Error("Radio disconnected"));
    await this.transport.close();
  }

  #receive(bytes) {
    this.stats.rxBytes += bytes.length;
    const frames = this.#decoder.push(bytes);
    this.stats.badFrames = this.#decoder.badFrames;
    this.stats.frames += frames.length;
    for (const { type, sequence, payload } of frames) {
      if (type === MESSAGE.EVENT) this.onEvent?.(payload, sequence);
      else if (type === MESSAGE.AUDIO_DATA || type === MESSAGE.AUDIO_RAW) this.onAudio?.(type, payload);
      else this.#pending?.receive(type, sequence, payload);
    }
  }

  async #write(bytes) {
    if (this.#closed) throw new Error("Radio disconnected");
    this.stats.txBytes += bytes.length;
    await this.transport.write(bytes);
    this.#lastSend = Date.now();
  }

  #exchange(type, payload, stream = false, timeout = this.kind === "ble" ? 6500 : 2500) {
    const sequence = this.#sequence = (this.#sequence + 1) & 0xff;
    const wire = encodeFrame(type, sequence, payload);
    return new Promise((resolve, reject) => {
      let timer;
      let expected = sequence;
      const chunks = [];
      const settle = (callback, value) => {
        if (this.#pending !== pending) return;
        clearTimeout(timer);
        this.#pending = null;
        callback(value);
      };
      const fail = (error) => settle(reject, error);
      const arm = () => {
        clearTimeout(timer);
        timer = setTimeout(() => {
          // The final BLE notification may have been lost along with its delimiter.
          if (this.kind === "ble") this.#decoder.reset();
          fail(new RadioTimeout(type));
        }, timeout);
      };
      const pending = {
        fail,
        receive: (reply, seq, bytes) => {
          const more = reply === (MESSAGE.STREAM_MORE | ANSWER);
          if (reply !== (type | ANSWER) && !(stream && more)) return;
          if (stream && seq !== expected) return fail(new Error("A radio stream frame was lost"));
          if (seq !== expected) return;
          if (!bytes.length) return fail(new Error("Empty radio response"));
          const status = bytes[0];
          const data = bytes.subarray(1);
          if (!stream) return settle(resolve, { status, data });
          this.#sequence = seq;
          if (status) return fail(new RadioError(status, data));
          chunks.push(data);
          if (!more) return settle(resolve, chunks);
          if (chunks.length > 4096) return fail(new Error("Radio stream exceeds its frame limit"));
          expected = (expected + 1) & 0xff;
          arm();
        },
      };
      this.#pending = pending;
      arm();
      const bytes = Date.now() - this.#lastSend >= QUIET_MS ? Uint8Array.of(0, ...wire) : wire;
      this.#write(bytes).catch(fail);
    });
  }

  async #ok(type, payload = EMPTY, { busy = 3000, timeout } = {}) {
    const deadline = Date.now() + busy;
    for (;;) {
      const { status, data } = await this.#exchange(type, payload, false, timeout);
      if (!status) return data;
      if (status !== 7 || Date.now() >= deadline) throw new RadioError(status, data);
      await delay(70);
    }
  }

  ok(type, payload = EMPTY, options) {
    return this.#run(async () => {
      const data = await this.#ok(type, payload, options);
      if (type === MESSAGE.SUBSCRIBE) {
        this.#subscription = payload[0] ? Uint8Array.of(payload[0], payload[1] ?? 0, (payload[2] ?? 0) & ~1) : null;
      }
      return data;
    });
  }

  stream(type, payload = EMPTY) {
    return this.#run(() => this.#exchange(MESSAGE.STREAM, Uint8Array.of(type, ...payload), true));
  }

  async #hello(pin, timeout) {
    const reply = await this.#ok(MESSAGE.HELLO, Uint8Array.of(1, 0, 0, 0, 0, 0, 0, 0, 0, ...encoder.encode("RT-950 remote")), { timeout });
    if (reply[0] !== 1) throw new Error(`Unsupported radio protocol ${reply[0] ?? "response"}`);
    const versionEnd = 4 + reply[3];
    if (reply.length < versionEnd + 2) throw new Error("Incomplete radio identification");
    if (!reply[2]) {
      const value = typeof pin === "function" ? await pin() : pin;
      if (!value) throw new Error("Bluetooth session needs the radio PIN");
      await this.#ok(MESSAGE.AUTH, encoder.encode(value), { busy: 0 });
    }
    const build = reply[versionEnd];
    return {
      protocol: reply[0], maxPayload: reply[1], authorized: true,
      version: decoder.decode(reply.subarray(4, versionEnd)),
      build: BUILD[build & 0x3f] ?? "unknown", bench: Boolean(build & 0x80), unofficial: Boolean(build & 0x40),
      caps: reply[versionEnd + 1], lineCommands: Boolean(reply[versionEnd + 1] & 4),
    };
  }

  async #helloWithRetry(pin) {
    try {
      return await this.#hello(pin, this.kind === "ble" ? 2500 : undefined);
    } catch (error) {
      if (this.kind !== "ble" || !(error instanceof RadioTimeout) || error.type !== MESSAGE.HELLO) throw error;
      // A radio left at the other module rate can consume the first HELLO while switching over.
      await this.#write(Uint8Array.of(0));
      return this.#hello(pin);
    }
  }

  async #fast(pin) {
    if (!await this.transport.prepareFast?.()) return null;
    const rate = new Uint8Array(4);
    new DataView(rate.buffer).setUint32(0, FAST_BAUD, true);
    let recovery = Date.now() + 3400;
    try {
      const { status } = await this.#exchange(MESSAGE.BAUD, rate, false, 2500);
      if (status) return null;
      recovery = Date.now() + 3400;
      await delay(150); // Let the BAUD response leave the radio before changing the module's UART.
      const acknowledged = await this.transport.unlockFast();
      this.#decoder.reset();
      // The module may have switched even if its acknowledgement was lost in a notification.
      const hello = await this.#hello(pin, 1800);
      if (acknowledged) this.transport.baud = FAST_BAUD;
      return { hello, negotiated: acknowledged };
    } catch (error) {
      if (this.#closed) throw error;
    }
    // The radio falls back after three seconds without a HELLO or on a framing error.
    await delay(Math.max(0, recovery - Date.now()));
    this.#decoder.reset();
    await this.#write(Uint8Array.of(0));
    return { hello: await this.#helloWithRetry(pin), negotiated: false };
  }

  start({ pin, fast = false } = {}) {
    return this.#run(async () => {
      let pinValue = typeof pin === "function" ? null : pin;
      const getPin = async () => pinValue ??= await pin?.();
      await this.#write(Uint8Array.of(3)); // Release the terminal when the cable is in auto mode.
      await delay(300);
      this.#decoder.reset();
      await this.#write(Uint8Array.of(0));
      let hello = await this.#helloWithRetry(getPin);
      const result = fast && this.kind === "ble" ? await this.#fast(getPin) : null;
      hello = result?.hello ?? hello;
      const speedStatus = this.kind === "usb" ? "usb" : result?.negotiated ? "negotiated" : "unknown";
      this.identity = {
        ...hello, baud: this.baud, speedStatus, baudVerified: speedStatus !== "unknown",
        transport: this.kind, label: this.transport.label,
      };
      return this.identity;
    });
  }

  verifyBaud() {
    return this.#run(async () => {
      if (this.kind === "usb") return this.identity;
      if (!this.identity?.bench || !this.identity.lineCommands) return null;
      const options = { busy: 0, timeout: 1800 };
      const status = await this.#more(await this.#ok(MESSAGE.CMD, encoder.encode("bt stat"), options), options, 4);
      const baud = Number(status.match(/^\s*bt: USART1 (9600|115200) baud, module on\b/m)?.[1]);
      if (!baud) return null;
      this.transport.baud = baud;
      Object.assign(this.identity, { baud, speedStatus: "reported", baudVerified: true });
      return this.identity;
    });
  }

  setBaud(baud) {
    return this.#run(async () => {
      if (this.kind !== "usb" || !CABLE_RATES.includes(baud)) throw new Error("Unsupported USB serial baud rate");
      if (baud === this.baud) return baud;
      const rate = new Uint8Array(4);
      new DataView(rate.buffer).setUint32(0, baud, true);
      await this.#ok(MESSAGE.BAUD, rate);
      const requested = Date.now();
      try {
        await delay(50);
        await this.transport.setBaud(baud);
        this.#decoder.reset();
        await this.#write(Uint8Array.of(0));
        await this.#hello(null, 1900);
      } catch (error) {
        if (this.#closed) throw error;
        // Without a HELLO the firmware returns to 115200 in three seconds.
        await delay(Math.max(0, 3300 - (Date.now() - requested)));
        await this.transport.setBaud(FAST_BAUD);
        this.#decoder.reset();
        await this.#write(Uint8Array.of(0));
        await this.#hello(null);
        if (this.identity) this.identity.baud = this.baud;
        if (this.#subscription) await this.#ok(MESSAGE.SUBSCRIBE, this.#subscription);
        throw new Error(`Radio returned to ${FAST_BAUD} baud after the speed change`, { cause: error });
      }
      if (this.identity) this.identity.baud = this.baud;
      if (this.#subscription) await this.#ok(MESSAGE.SUBSCRIBE, this.#subscription);
      return baud;
    });
  }

  async #press(name, mode = "short") {
    const number = KEYS[String(name).toUpperCase()];
    if (!Number.isInteger(number) || !Object.hasOwn(KEY_ACTION, mode)) throw new Error(`Unsupported radio key ${name}:${mode}`);
    await this.#ok(MESSAGE.KEY, Uint8Array.of(number, KEY_ACTION[mode]));
    if (mode === "long") await delay(800);
  }

  press(name, mode) { return this.#run(() => this.#press(name, mode)); }

  keys(sequence) {
    return this.#run(async () => {
      for (const word of sequence.trim().split(/\s+/)) {
        const [name, mode] = word.split(":");
        await this.#press(name, mode);
      }
    });
  }

  knob(steps) {
    if (!Number.isSafeInteger(steps)) return Promise.reject(new RangeError("Knob steps must be a whole number"));
    return this.#run(async () => {
      while (steps) {
        const count = Math.max(-20, Math.min(20, steps));
        await this.#ok(MESSAGE.KEY, Uint8Array.of(0x81, count & 0xff));
        steps -= count;
      }
    });
  }

  #text(chunks) {
    // A UTF-8 character can straddle two pages.
    const utf8 = new TextDecoder();
    let result = "";
    for (const chunk of chunks) result += utf8.decode(chunk.subarray(1), { stream: true });
    return result + utf8.decode();
  }

  async #more(first, options, pageLimit = 500) {
    const pages = [first];
    const deadline = Date.now() + 45000;
    while (pages.at(-1)[0]) {
      if (pages.length >= pageLimit || Date.now() >= deadline) throw new Error("Radio readback exceeded its page limit");
      if (pages.at(-1).length === 1) await delay(60);
      pages.push(await this.#ok(MESSAGE.MORE, EMPTY, options));
    }
    return this.#text(pages);
  }

  uiText(what = 0) {
    return this.#run(async () => {
      // Wait for each BLE page before requesting the next one so the module can drain its notifications.
      const input = Uint8Array.of(what);
      if (this.kind === "ble") {
        const options = what === 2 ? { timeout: 1800 } : undefined;
        let first;
        try {
          first = await this.#ok(MESSAGE.UI, input, options);
        } catch (error) {
          if (!(error instanceof RadioTimeout) || error.type !== MESSAGE.UI) throw error;
          // UI starts a fresh readback. MORE advances its cursor and cannot be replayed.
          await this.#write(Uint8Array.of(0));
          first = await this.#ok(MESSAGE.UI, input, options);
        }
        return this.#more(first, options);
      }
      try {
        return this.#text(await this.#exchange(MESSAGE.STREAM, Uint8Array.of(MESSAGE.UI, ...input), true));
      } catch (error) {
        if (!(error instanceof RadioError) || error.status !== 2) throw error;
        return this.#more(await this.#ok(MESSAGE.UI, input));
      }
    });
  }

  command(value) {
    return this.#run(async () => this.#more(await this.#ok(MESSAGE.CMD, encoder.encode(value))));
  }
}
