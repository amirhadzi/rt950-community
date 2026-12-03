import { MESSAGE } from "./link.mjs";

const AUDIO_CAPABILITY = 2;
const MIN_AUDIO_BAUD = 230400;
const RATE = 12000;
const BLOCK = 192;
const MAX_RECORDING_SECONDS = 300;
const RENEW_INTERVAL = 3000;

export function decodeMuLaw(codes) {
  const pcm = new Int16Array(codes.length);
  for (let i = 0; i < codes.length; i++) {
    const value = ~codes[i] & 255;
    const magnitude = (((value & 15) << 3) + 132) << ((value >> 4) & 7);
    pcm[i] = value & 128 ? 132 - magnitude : magnitude - 132;
  }
  return pcm;
}

function pcmWave(samples) {
  const bytes = new Uint8Array(44 + samples.length * 2);
  const view = new DataView(bytes.buffer);
  const writeTag = (offset, tag) => {
    for (let i = 0; i < tag.length; i++) bytes[offset + i] = tag.charCodeAt(i);
  };
  writeTag(0, "RIFF");
  view.setUint32(4, bytes.length - 8, true);
  writeTag(8, "WAVEfmt ");
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true); // Linear PCM.
  view.setUint16(22, 1, true); // Mono.
  view.setUint32(24, RATE, true);
  view.setUint32(28, RATE * 2, true);
  view.setUint16(32, 2, true);
  view.setUint16(34, 16, true);
  writeTag(36, "data");
  view.setUint32(40, bytes.length - 44, true);
  for (let i = 0; i < samples.length; i++) view.setInt16(44 + i * 2, samples[i], true);
  return bytes;
}

export class AudioCapture {
  #pcm;
  #written = 0;
  #sequence = null;
  #blocks = 0;
  #keepalives = 0;
  #lost = 0;
  #invalid = 0;
  #source = "Quiet";

  constructor(limitSeconds = MAX_RECORDING_SECONDS) {
    if (!(limitSeconds > 0 && limitSeconds <= MAX_RECORDING_SECONDS)) throw new RangeError("Invalid audio capture length");
    this.#pcm = new Int16Array(Math.ceil(RATE * limitSeconds));
  }

  #reserve(length) {
    const start = this.#written;
    this.#written = Math.min(this.#pcm.length, start + length);
    return this.#pcm.subarray(start, this.#written);
  }

  accept(payload) {
    if (payload.length !== 4 && payload.length !== BLOCK + 4) {
      this.#invalid++;
      return null;
    }
    const sequence = payload[0] | (payload[1] << 8);
    if (this.#sequence !== null) {
      const step = (sequence - this.#sequence) & 0xffff;
      if (step === 0 || step > 0x7fff) return null;
      this.#lost += step - 1;
      this.#reserve((step - 1) * BLOCK); // Replace missing wire blocks with silence.
    }
    this.#sequence = sequence;
    if (payload.length === 4) {
      this.#keepalives++;
      this.#source = "Quiet";
      // Ferrite sends an empty frame after this many silent blocks (roughly one second).
      this.#reserve(Math.floor(RATE / BLOCK) * BLOCK);
      return null;
    }
    const [, , slot, flags] = payload;
    this.#source = flags & 4 ? "HF" : flags & 2 ? "Broadcast" : slot < 3 ? `Slot ${"ABC"[slot]}` : "Receiver";
    this.#blocks++;
    const pcm = decodeMuLaw(payload.subarray(4));
    const destination = this.#reserve(pcm.length);
    destination.set(pcm.subarray(0, destination.length));
    return pcm;
  }

  get stats() {
    return {
      rate: RATE, blockSize: BLOCK, source: this.#source, blocks: this.#blocks,
      keepalives: this.#keepalives, lost: this.#lost, invalid: this.#invalid,
      durationSeconds: this.#written / RATE, captureFull: this.#written === this.#pcm.length,
    };
  }

  wavBytes() {
    return this.#written ? pcmWave(this.#pcm.subarray(0, this.#written)) : null;
  }
}

export class AudioMonitor {
  #session = null;
  #capture = null;
  #state = "idle";
  #disposed = false;

  constructor(radio, { onUpdate = () => {}, onError = () => {}, contextFactory = () => new AudioContext() } = {}) {
    this.radio = radio;
    this.onUpdate = onUpdate;
    this.onError = onError;
    this.contextFactory = contextFactory;
  }

  get stats() {
    return { state: this.#state, active: this.#state === "listening", ...this.#capture?.stats };
  }

  wavBytes() { return this.#capture?.wavBytes() ?? null; }

  async start() {
    if (this.#disposed) throw new Error("Audio monitor has been closed");
    if (this.#session) throw new Error("Audio is already starting or listening");
    if (this.radio.kind !== "usb" || !(this.radio.identity?.caps & AUDIO_CAPABILITY)) {
      throw new Error("Live receive audio requires the radio's USB link");
    }
    // Create and resume within the user gesture, before network or serial awaits.
    const context = this.contextFactory();
    const session = { context, originalBaud: this.radio.baud, nextTime: 0, lastUpdate: 0 };
    this.#session = session;
    this.#state = "starting";
    session.started = this.#begin(session);
    this.onUpdate(this.stats);
    return session.started;
  }

  async #begin(session) {
    try {
      await session.context.resume();
      if (this.#session !== session || this.#state !== "starting") return;
      if (this.radio.baud < MIN_AUDIO_BAUD) await this.radio.setBaud(MIN_AUDIO_BAUD);
      if (this.#session !== session || this.#state !== "starting") return;
      if (this.radio.baud < MIN_AUDIO_BAUD) throw new Error("USB needs 230400 baud for the audio stream");

      session.capture = new AudioCapture();
      session.previousHook = this.radio.onAudio;
      session.hook = (type, payload) => {
        if (type === MESSAGE.AUDIO_DATA) this.#receive(session, payload);
        session.previousHook?.(type, payload);
      };
      this.radio.onAudio = session.hook;
      session.requested = true;
      const reply = await this.radio.ok(MESSAGE.AUDIO, Uint8Array.of(1));
      if (this.#session !== session || this.#state !== "starting") return;
      const [rateLow, rateHigh, blockLow, blockHigh] = reply;
      if ((rateLow | rateHigh << 8) !== RATE || (blockLow | blockHigh << 8) !== BLOCK) {
        throw new Error("This radio returned an unsupported receive audio format");
      }
      this.#capture = session.capture;
      this.#state = "listening";
      session.timer = setInterval(() => this.#renew(session), RENEW_INTERVAL);
      this.onUpdate(this.stats);
    } catch (error) {
      if (this.#session === session) {
        try { await this.#end(session); } catch (stopError) { this.onError(stopError); }
      }
      throw error;
    }
  }

  #receive(session, payload) {
    if (this.#session !== session || this.#state === "stopping") return;
    const pcm = session.capture.accept(payload);
    const { context } = session;
    const now = context.currentTime;
    if (this.#state === "listening" && pcm && session.nextTime < now + 0.25) {
      if (session.nextTime < now) session.nextTime = now + 0.04;
      const buffer = context.createBuffer(1, pcm.length, RATE);
      const channel = buffer.getChannelData(0);
      for (let i = 0; i < channel.length; i++) channel[i] = pcm[i] / 32768;
      const playback = context.createBufferSource();
      playback.buffer = buffer;
      playback.connect(context.destination);
      playback.onended = () => playback.disconnect();
      playback.start(session.nextTime);
      session.nextTime += buffer.duration;
    }
    const at = performance.now();
    if (this.#state === "listening" && at - session.lastUpdate >= 200) {
      session.lastUpdate = at;
      this.onUpdate(this.stats);
    }
  }

  async #renew(session) {
    if (this.#state !== "listening" || this.#session !== session || session.renewing) return;
    session.renewing = true;
    try {
      await this.radio.ok(MESSAGE.AUDIO, Uint8Array.of(1));
    } catch (error) {
      if (this.#session === session && this.#state === "listening") {
        this.onError(error);
        await this.stop().catch(this.onError);
      }
    } finally {
      session.renewing = false;
    }
  }

  async #end(session) {
    try {
      if (session.requested) await this.radio.ok(MESSAGE.AUDIO, Uint8Array.of(0));
    } finally {
      try {
        if (this.#session === session && this.radio.baud !== session.originalBaud) {
          await this.radio.setBaud(session.originalBaud);
        }
      } finally {
        if (this.#session === session) await this.#release(session);
      }
    }
  }

  async #release(session) {
    clearInterval(session.timer);
    if (session.hook && this.radio.onAudio === session.hook) this.radio.onAudio = session.previousHook;
    this.#session = null;
    this.#state = "idle";
    try {
      await session.context.close();
    } finally {
      this.onUpdate(this.stats);
    }
  }

  stop() {
    const session = this.#session;
    if (!session) return Promise.resolve();
    if (session.stopping) return session.stopping;
    this.#state = "stopping";
    clearInterval(session.timer);
    session.stopping = session.started.catch(() => {}).then(() => {
      if (this.#session === session) return this.#end(session);
    });
    this.onUpdate(this.stats);
    return session.stopping;
  }

  // For a disconnected radio. Normal stop sends AUDIO 0 and restores the original USB rate.
  dispose() {
    this.#disposed = true;
    const session = this.#session;
    return session ? this.#release(session) : Promise.resolve();
  }
}
