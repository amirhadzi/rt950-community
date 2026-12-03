import test from 'node:test';
import assert from 'node:assert/strict';
import { DemoRadio } from './demo.mjs';
import { pagerEventProtocol, pagerStatusLines, parseEvent, parsePagerStatus, readPagerStatus } from './data.mjs';

const screen = 'screen RxQuality "Reception quality" title="RX quality"';

test('FLEX framing and queued candidates never imply an accepted page', () => {
  const quality = parsePagerStatus([
    screen,
    'row 1 "Pager ADC" "Boot 28 s"',
    'row 4 "Headers total" "3"',
    'row 5 "Queued cand." "2"',
    'row 6 "Queue drops" "1"',
    'flexstage primary_fiw=3 calibrated_frames=2 scope=attempts',
  ].join('\n'));
  assert.equal(quality.accepted, null);
  assert.equal(quality.flexHeaders, 3);
  assert.equal(quality.queued, 2);
  assert.equal(quality.dropped, 1);
  assert.equal(quality.primaryFiw, 3);
  assert.equal(quality.calibrated, 2);
  assert.ok(!pagerStatusLines(quality).some(line => line.startsWith('Accepted pages')));
});

test('FIFO syncs and retained pages remain separate; reported zero is preserved', () => {
  const fifo = parsePagerStatus([
    screen, 'row 1 "Pager FIFO" "Boot 28 s"',
    'row 4 "Syncs total" "7"', 'row 5 "Queued cand." "1"', 'row 6 "Queue drops" "0"',
  ].join('\n'));
  assert.equal(fifo.fifoSyncs, 7);
  assert.equal(fifo.dropped, 0);
  assert.equal(fifo.accepted, null);
  const home = parsePagerStatus('screen Home "Home"\ncard C freq=145.48750 holder=pager pages=0 kind=pager');
  assert.equal(home.frequency, '145.48750');
  assert.equal(home.accepted, 0);
  assert.ok(pagerStatusLines(home).includes('Accepted pages since boot  0'));
  assert.equal(parsePagerStatus('screen Home "Home"\ncard C kind=slot').state, 'unavailable');
});

test('refresh uses only full UI readback and distinguishes a dropped response from quiet reception', async () => {
  const fixture = new DemoRadio();
  const requests = [];
  const radio = { uiText: what => { requests.push(what); return fixture.uiText(what); } };
  const status = await readPagerStatus(radio);
  assert.deepEqual(requests, [0]);
  assert.equal(status.state, 'observed');
  assert.equal(status.accepted, 0);
  const retry = await readPagerStatus({ uiText: async () => { throw new Error('Bluetooth disconnected'); } });
  assert.deepEqual(retry, { state: 'gap' });
  assert.deepEqual(parsePagerStatus('truncated'), { state: 'gap' });
  assert.ok(pagerStatusLines(retry)[0].includes('interrupted'));
  assert.equal(parsePagerStatus(`${screen}\nrow 1 "Pager FIFO" "Boot 28 s"\nrow 4 "Syncs total" "-"`).state, 'unavailable');
});

function syntheticPagerEvent(baud, slot = 2, source = 1) {
  const body = new TextEncoder().encode('Synthetic page');
  const frame = new Uint8Array(1 + 23 + 2 + body.length);
  const view = new DataView(frame.buffer);
  frame[0] = 5; // Link EVENT, log record.
  view.setUint32(1, 12, true);
  frame[9] = source;
  frame[10] = slot;
  view.setUint16(20, baud, true);
  frame[25] = body.length;
  frame.set(body, 26);
  return parseEvent(frame).event;
}

test('accepted log records identify the two pager protocols independently of status counters', () => {
  const pocsag = syntheticPagerEvent(1200);
  const flex = syntheticPagerEvent(1600);
  assert.equal(pocsag.text, 'Synthetic page');
  assert.equal(pagerEventProtocol(pocsag), 'POCSAG');
  assert.equal(pagerEventProtocol(syntheticPagerEvent(2400)), 'POCSAG');
  assert.equal(pagerEventProtocol(flex), 'FLEX');
  assert.equal(pagerEventProtocol(syntheticPagerEvent(1600, 1)), null);
  assert.equal(pagerEventProtocol(syntheticPagerEvent(2400, 2, 0)), null);
  assert.equal(pagerEventProtocol(syntheticPagerEvent(0)), null);
});
