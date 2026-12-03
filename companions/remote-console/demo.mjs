import { SSTV } from './data.mjs';

const repeaters = [
  ['DEMO1', 43317500, 43477500, 825, 3000],
  ['DEMO2', 14567500, 14507500, 770, 21000],
  ['DEMO3', 43312500, 43472500, 825, 25000],
];

const routes = new Map([
  ['MENU 0 2 7', 'Repeaters'], ['MENU 0 3 9', 'Signals'], ['MENU 0 6 2', 'GPS'],
  ['MENU 0 3 7', 'Sstv'], ['MENU 0 3 1 6', 'Scope'], ['MENU 0 3 2', 'Counter'],
  ['MENU 0 3 5', 'ToneSearch'], ['MENU 0 3 8', 'Acars'], ['MENU 0 4 1', 'Log'],
]);
const labels = { Repeaters: 'Repeater finder', GPS: 'GPS position', Sstv: 'Slow-scan TV', Scope: 'Band scope', ToneSearch: 'Tone search', Log: 'Event log' };

function sampleLog() {
  const name = new TextEncoder().encode('G0DEMO');
  const text = new TextEncoder().encode('Example APRS status');
  const bytes = new Uint8Array(7 + 23 + 2 + name.length + text.length);
  const data = new DataView(bytes.buffer);
  data.setUint32(0, 1, true);
  data.setUint16(4, 1, true);
  bytes[6] = 1;
  data.setUint32(7, 1, true);
  data.setUint32(11, 12, true);
  bytes[16] = 1;
  data.setUint32(18, 14480000, true);
  bytes[30] = name.length;
  bytes.set(name, 31);
  bytes[31 + name.length] = text.length;
  bytes.set(text, 32 + name.length);
  return bytes;
}

export class DemoRadio {
  page = 'Home';
  signal = 'levels';
  active = 0;
  selection = 0;
  trail = [];
  cleared = false;
  slots = [14546250, 43350000, 14480000];
  tones = [0, 0, 0];
  stats = { rxBytes: 0, txBytes: 0, frames: 0, badFrames: 0 };
  onEvent = null;
  onDisconnect = null;

  async start() { return { transport: 'demo', version: 1, build: 'Demo', bench: true, authorized: true }; }

  async press(key, mode = 'short') {
    if (key === 'BACK') { this.page = 'Home'; this.trail = []; return; }
    if (key === 'SLOT') { this.active = (this.active + 1) % this.slots.length; return; }
    if (key === 'UP' || key === 'DOWN') { await this.knob(key === 'UP' ? -1 : 1); return; }
    if (key === 'HASH') { if (this.page === 'Repeaters') this.selection = 0; else this.cleared = true; return; }
    if (this.page === 'GPS' && ['RIGHT', 'LEFT'].includes(key)) { this.signal = this.signal === 'sky' ? 'position' : 'sky'; return; }
    if (this.page === 'Signals' && key === 'STAR') { this.signal = this.signal === 'morse' ? 'levels' : 'morse'; this.cleared = false; return; }
    if (this.page === 'Signals' && key === 'MENU') { this.signal = this.signal === 'pulses' ? 'levels' : 'pulses'; this.cleared = false; return; }
    if (this.page === 'Repeaters' && key === 'MENU') {
      const [, rx, , tone] = repeaters[this.selection];
      this.slots[this.active] = rx;
      this.tones[this.active] = tone;
      this.page = 'Home';
      return;
    }
    if (this.page === 'Home' && key === 'MENU') {
      this.page = 'Menu';
      this.trail = ['MENU', ...(mode === 'long' ? ['0'] : [])];
      return;
    }
    if (this.page === 'Menu' && /^\d$/.test(key)) {
      this.trail.push(key);
      const target = routes.get(this.trail.join(' '));
      if (target) { this.page = target; this.signal = 'levels'; this.cleared = false; }
    }
  }

  async keys(seq) {
    for (const word of seq.split(' ')) {
      const [key, mode] = word.split(':');
      await this.press(key, mode);
    }
  }

  async knob(steps) {
    if (this.page === 'Repeaters') this.selection = Math.max(0, Math.min(repeaters.length - 1, this.selection + steps));
  }

  async uiText(what = 0) {
    const lines = [`screen ${this.page} "${labels[this.page] ?? this.page}" title="${this.page}"`,
      `state active=${'ABC'[this.active]} keyed=- mode=off`, 'bar gps=fix bt=0 battery=78 dry=1 clock=18:42'];
    const cards = this.slots.map((freq, slot) => `card ${'ABC'[slot]} active=${Number(this.active === slot)} head="VFO ${slot === 1 ? 'UHF' : 'VHF'}" state="${slot === 0 ? 'RX' : 'idle'}" freq=${(freq / 100000).toFixed(5)} mode=NFM tone="${this.tones[slot] ? `TX ${this.tones[slot] / 10} Hz` : 'Off'}" meter=${slot === 0 ? 6 : 1} name=""`);
    if (what === 3) {
      lines.push('t 0,0,240,320,1082', `t 7,8,226,15,1,9fda,-,"${labels[this.page] ?? this.page}"`);
      if (this.page === 'Home') this.slots.forEach((freq, slot) => lines.push(`t 10,${54 + slot * 70},220,25,1,ffff,-,"${'ABC'[slot]}  ${(freq / 100000).toFixed(5)} MHz"`));
      else lines.push('t 8,50,224,15,1,ffff,-,"Example panel readback"');
    } else if (this.page === 'Home') {
      lines.push(...cards.slice(0, 2), `${cards[2]} holder=pager kind=pager pages=0`,
        'flexstage primary_fiw=4 calibrated_frames=2 read=0 idle=0 unreadable=0 bad_words=0 lost_entries=0 rejected=0 scope=attempts');
    }
    else if (this.page === 'Repeaters') repeaters.forEach(([name, rx, tx, tone, metres], i) => lines.push(`repeater ${name} rx10=${rx} tx10=${tx} tone=${tone} m=${metres} sel=${Number(i === this.selection)}`));
    else if (this.page === 'Signals') {
      if (this.signal === 'pulses') {
        lines.push('signals page=pulses ready=1 sample_us=1000 min_us=3000');
        if (!this.cleared) lines.push('pulses n=42 other=2 on_us=5000,10000 gap_us=5000,5000', 'pattern=width');
      } else if (this.signal === 'morse') {
        lines.push(`signals page=morse n=${this.cleared ? 0 : 1} hz=650 key=0`);
        if (!this.cleared) lines.push('over ago=9 wpm=15 hz=650 "DEMO1"');
      } else {
        lines.push(`signals page=levels n=${this.cleared ? 0 : 2} floor=-106 now=-94 every=0`);
        if (!this.cleared) lines.push('burst ago=3 ms=482 dbm=-71', 'burst ago=13 ms=216 dbm=-83');
      }
    } else if (this.page === 'GPS') {
      lines.push('gps fix=3d sats=9');
      if (this.signal === 'sky') lines.push('sat GPS prn=10 el=38 az=119 snr=34 used=1', 'sat BDS prn=16 el=60 az=216 snr=27 used=1');
    } else if (this.page === 'Sstv') lines.push('sstv view=1 page=main slot="rx" mode="Robot 36" lines=24 complete=1');
    else if (this.page === 'Menu') lines.push(`row 0 "Main menu" "${this.trail.slice(1).join(' ')}" sel`);
    else lines.push(`row 1 "${labels[this.page] ?? this.page}" "Demo screen" sel`);
    lines.push('hints "Back" "Exit" "OK" "Select"');
    return `${lines.join('\n')}\n`;
  }

  async ok(type, payload = new Uint8Array()) {
    if (type === 0x50) return new Uint8Array([8, 0]);
    if (type === 0x40) return payload[0] === 0xff && payload[1] === 0xff ? sampleLog() : new Uint8Array(7);
    if (type !== 0x61) throw new Error('That request is unavailable in demo mode');
    const address = new DataView(payload.buffer, payload.byteOffset, payload.byteLength).getUint32(1, true);
    const offset = address - SSTV.base - SSTV.slotSize;
    const bytes = new Uint8Array(payload[5]).fill(0xff);
    const data = new DataView(bytes.buffer);
    if (offset === 0) {
      bytes.fill(0);
      bytes.set(new TextEncoder().encode('SSTV'));
      bytes.set([1, 1, 8, 0], 4);
      data.setUint16(8, SSTV.width, true);
      data.setUint16(10, 24, true);
      data.setUint32(16, 14550000, true);
      bytes.set(new TextEncoder().encode('Demo test card'), 20);
      data.setUint32(36, 1, true);
    } else if (offset >= SSTV.pixelOffset && offset < SSTV.pixelOffset + 24 * SSTV.width * 2) {
      const colours = [0x1cb5, 0x354a, 0x56d2, 0xeea9, 0xd30e, 0xfb66, 0x7bf5, 0x10c6];
      for (let i = 0; i < bytes.length; i += 2) {
        const pixel = (offset - SSTV.pixelOffset + i) / 2;
        data.setUint16(i, colours[Math.floor((pixel % SSTV.width) / 40)], true);
      }
    }
    return bytes;
  }

  async close() {}
}
