import { MESSAGE, Radio, RadioTimeout } from './link.mjs';
import { parseUi, parseCompactUi, parseLogPage, parseEvent, parseSstvHeader, rgb565ToCss, rgb565ToRgba, SSTV, readPagerStatus, pagerStatusLines, pagerEventProtocol } from './data.mjs';
import { DemoRadio } from './demo.mjs';
import { AudioMonitor } from './audio.mjs';

const $ = id => document.getElementById(id);
function element(tag, text, className) {
  const node = document.createElement(tag);
  if (text !== undefined) node.textContent = text;
  if (className) node.className = className;
  return node;
}
function button(text, onClick, className, disabled = false) {
  const node = element('button', text, className);
  node.type = 'button';
  node.disabled = disabled;
  node.addEventListener('click', onClick);
  return node;
}
function actions(...buttons) {
  const row = element('div', undefined, 'actions');
  row.append(...buttons);
  return row;
}
function pairs(items) {
  const list = element('dl', undefined, 'data-pairs');
  for (const [name, value] of items) list.append(element('dt', name), element('dd', value));
  return list;
}
function table(columns, rows) {
  const wrap = element('div', undefined, 'table-wrap');
  const grid = element('table');
  const head = grid.createTHead().insertRow();
  for (const col of columns) head.append(element('th', col));
  const body = grid.createTBody();
  for (const { cells, selected } of rows) {
    const row = body.insertRow();
    if (selected) row.className = 'selected';
    for (const value of cells) {
      const cell = row.insertCell();
      if (value instanceof Node) cell.append(value);
      else cell.textContent = value ?? '—';
    }
  }
  wrap.append(grid);
  return wrap;
}
const empty = message => element('p', message, 'empty');
const valueOrDash = value => value ?? '—';
const slotLabel = i => 'ABC'[i] ?? '—';
const toMHz = value => Number.isFinite(value) ? (value / 100000).toFixed(5) : '—';
const uiFrequency = value => Number.isFinite(Number(value)) && value !== '' && value != null ? Number(value).toFixed(5) : '—';
const wait = ms => new Promise(resolve => setTimeout(resolve, ms));
const sameBytes = (left, right) => left.length === right.length && left.every((byte, i) => byte === right[i]);

const tools = [
  { id: 'home', label: 'Receiver', screen: 'Home', info: 'VFO slots' },
  { id: 'signal', label: 'Signals', screen: 'Signals', keys: 'MENU 0 3 9', info: 'RF level and burst readings' },
  { id: 'repeaters', label: 'Repeater finder', screen: 'Repeaters', keys: 'MENU 0 2 7', info: 'Offline directory · nearest first' },
  { id: 'log', label: 'Decode log', screen: 'Log', info: 'Events decoded by the firmware' },
  { id: 'pager', label: 'Pager status', info: 'Receiver counters' },
  { id: 'sstv', label: 'SSTV', screen: 'Sstv', keys: 'MENU 0 3 7', info: 'Stored pictures and receiver' },
  { id: 'gps', label: 'GPS', screen: 'Gps', keys: 'MENU 0 6 2', info: 'Radio position and satellites' },
  { id: 'scope', label: 'Band scope', screen: 'Scope', keys: 'MENU 0 3 1 6', info: 'Firmware span and marker' },
  { id: 'counter', label: 'Frequency counter', screen: 'Counter', keys: 'MENU 0 3 2', info: 'Firmware frequency measurement' },
  { id: 'tone', label: 'Tone search', screen: 'ToneSearch', keys: 'MENU 0 3 5', info: 'CTCSS and DCS detection' },
  { id: 'acars', label: 'ACARS', screen: 'Acars', keys: 'MENU 0 3 8', info: 'Aircraft messages decoded by the radio' },
];
let radio = null;
let connection = null;
let lastBluetoothDevice = null;
let ui = parseUi('');
let cards = [];
let tool = tools[0];
let drawn = null;
let drawMode = false;
let busy = false;
let reading = null;
let noticeTimeout;
let logEvents = new Map();
let logBefore = 0xffffffff;
let logMore = true;
let logFollow = false;
let pagerStatus = null;
let lastRenewal = 0;
let pictures;
let preview;
let lastRate;
let lastPoll = 0;
let failedPolls = 0;
let monitor = null;
let imageTransfer = null;

function showNotice(message, error = false) {
  const box = $('notice');
  box.textContent = message;
  box.classList.toggle('error', error);
  box.hidden = false;
  clearTimeout(noticeTimeout);
  noticeTimeout = setTimeout(() => { box.hidden = true; }, error ? 10000 : 4500);
}

function renderLinkRate() {
  const rate = connection?.baud ? `${connection.baud.toLocaleString()} baud` : '-';
  $('speed').textContent = connection?.transport === 'ble' && connection.baudVerified === false ? 'Unverified' : rate;
}

function displayConnection(label, mode) {
  const state = $('connection-state');
  state.textContent = label;
  state.dataset.mode = mode;
  $('usb').hidden = mode === 'live';
  $('ble').hidden = mode === 'live';
  $('reconnect').hidden = mode === 'live' || !lastBluetoothDevice;
  $('disconnect').hidden = mode !== 'live';
  const kind = connection?.transport;
  $('transport').textContent = kind === 'ble' ? 'BLE' : kind === 'usb' ? 'USB' : kind === 'demo' ? 'Demo' : '—';
  $('screen-mode').hidden = kind !== 'ble';
  renderLinkRate();
  $('device-detail').textContent = kind === 'demo' ? 'Simulated radio · no hardware connected' : connection ? `${connection.version} · ${connection.build}${connection.bench ? ' bench' : ''}` : 'Radio controls and decoders';
}

function resetData() {
  ui = parseUi(''); cards = []; tool = tools[0]; drawn = null; drawMode = false;
  logEvents = new Map(); logBefore = 0xffffffff; logMore = true; logFollow = false; lastRenewal = 0;
  pagerStatus = null;
  pictures = undefined; preview = undefined; lastRate = undefined; lastPoll = 0;
  failedPolls = 0;
  $('full-screen').checked = false;
  imageTransfer = null;
  $('throughput').textContent = '—';
}

function askPin() {
  const dialog = $('pin-dialog');
  const input = $('pin');
  dialog.returnValue = '';
  input.value = '';
  return new Promise(resolve => {
    dialog.addEventListener('close', () => {
      const pin = dialog.returnValue === 'connect' ? input.value : null;
      input.value = '';
      resolve(pin);
    }, { once: true });
    dialog.showModal();
    input.focus();
  });
}

function enterRadio(next, info) {
  resetData();
  radio = next;
  connection = info;
  next.onDisconnect = () => {
    if (radio !== next) return;
    monitor?.dispose().catch(() => {});
    monitor = null;
    radio = null;
    connection = null;
    if (ui.screen) failedPolls = Math.max(1, failedPolls);
    displayConnection('Disconnected', 'offline');
    render();
    showNotice('Radio connection lost.', true);
    next.close().catch(() => {});
  };
  next.onEvent = payload => {
    if (radio !== next) return;
    try {
      const event = parseEvent(payload);
      if (event.kind === 'log') {
        addEvents([event.event]);
        if (tool.id === 'log' && !busy) renderDetail();
      }
    } catch (error) { showNotice(error.message, true); }
  };
  displayConnection(info.transport === 'demo' ? 'Demo mode' : 'Connected', info.transport === 'demo' ? 'demo' : 'live');
  render();
}

async function connect(kind, device) {
  if (busy) return;
  busy = true;
  setButtons();
  displayConnection('Connecting…', 'connecting');
  let next;
  try {
    // The chooser needs the original click's user activation.
    next = kind === 'usb' ? await Radio.connectUSB() : await Radio.connectBluetooth(device);
    if (next.bluetoothDevice) lastBluetoothDevice = next.bluetoothDevice;
    const info = await next.start({ pin: askPin, fast: $('fast').checked });
    await reading;
    const reconnecting = Boolean(device);
    const previousLog = logEvents;
    const follow = logFollow;
    await radio?.close();
    enterRadio(next, info);
    if (reconnecting) logEvents = previousLog;
    await snapshot(next);
    if (reconnecting && follow) await setLogFollow(next, true);
    if (kind === 'bluetooth' && !info.baudVerified) {
      await next.verifyBaud().catch(() => null);
      if (next === radio) renderLinkRate();
    }
  } catch (error) {
    if (next !== radio || !next) {
      await next?.close().catch(() => {});
      const demo = connection?.transport === 'demo';
      displayConnection(demo ? 'Demo mode' : 'Disconnected', demo ? 'demo' : 'offline');
    }
    const unavailable = kind === 'usb' ? 'Open this page in desktop Chrome and close any other app using the programming cable.' : 'Enable Bluetooth on the radio and use Chrome’s device picker.';
    const message = next && next === radio ? error.message : `${error.message} ${unavailable}`;
    showNotice(error.name === 'NotFoundError' ? 'Connection cancelled.' : message, true);
  } finally { busy = false; setButtons(); }
}

async function runDemo() {
  if (busy) return;
  busy = true;
  try {
    await reading;
    await radio?.close();
    const next = new DemoRadio();
    enterRadio(next, await next.start());
    await snapshot(next);
  } finally { busy = false; setButtons(); }
}

async function run(action, { sync = true } = {}) {
  if (!radio || busy) return;
  const current = radio;
  busy = true;
  setButtons();
  try {
    await reading;
    if (current !== radio) return;
    await action(current);
    if (sync && current === radio) await snapshot(current);
  } catch (error) { showNotice(error.message, true); }
  finally { busy = false; setButtons(); }
}

function setButtons() {
  $('usb').disabled = $('ble').disabled = $('demo').disabled = $('reconnect').disabled = busy;
  $('full-screen').disabled = busy;
  for (const id of ['home', 'back', 'ok', 'refresh', 'slot', 'vm', 'up', 'down', 'left', 'right', 'side1', 'side2', 'knob-down', 'knob-up']) {
    $(id).disabled = !radio || busy;
  }
  for (const item of document.querySelectorAll('#keypad button, #tools button')) item.disabled = !radio || busy;
}

async function readScreen(current) {
  if (current.kind !== 'ble') return parseUi(await current.uiText(0));
  if ($('full-screen').checked) {
    try { return parseUi(await current.uiText(0)); }
    catch (error) {
      if (!(error instanceof RadioTimeout)) throw error;
      $('full-screen').checked = drawMode = false;
      drawn = null;
      showNotice('Full screen read timed out. Showing live radio status.');
    }
  }
  const status = await current.uiText(2);
  const record = await current.ok(MESSAGE.STATE, undefined, { timeout: 1800, busy: 800 }).catch(() => undefined);
  return { ...parseCompactUi(status, record), compact: true };
}

async function snapshot(current) {
  let next;
  try {
    next = await readScreen(current);
    if (!next.screen) throw new Error('The radio returned no screen data');
  } catch (error) {
    if (current === radio) {
      failedPolls++;
      lastPoll = performance.now();
      showScreenState();
    }
    throw error;
  }
  if (current !== radio) return;
  failedPolls = 0;
  ui = next;
  if (ui.compact || ui.cards.length) cards = ui.cards;
  const found = tools.find(item => item.screen?.toLowerCase() === ui.screen.id.toLowerCase());
  if (found && !['log', 'pager'].includes(tool.id)) tool = found;
  if (drawMode) {
    try { drawn = parseUi(await current.uiText(3)); }
    catch (error) { drawn = null; drawMode = false; showNotice(error.message, true); }
  }
  lastPoll = performance.now();
  render();
}

async function openTool(item) {
  return run(async current => {
    tool = item;
    if (item.id === 'pager') { await refreshPager(current); return; }
    if (item.id === 'log') {
      await readLog(current, true);
      await setLogFollow(current, true);
      render();
      return;
    }
    await current.press('BACK', 'long');
    if (item.keys) await current.keys(item.keys);
    if (item.id === 'sstv') await listPictures(current);
  }, { sync: item.id !== 'pager' });
}

async function pressKey(key, alwaysLong = false) {
  return run(async current => {
    if (key === 'HASH') {
      const live = current.kind === 'ble' ? parseCompactUi(await current.uiText(2)) : parseUi(await current.uiText(0));
      if (!live.screen || /crossband|xb/i.test(live.screen.id) || live.state.mode === 'xb') throw new Error('Check the radio screen before using #. Operate crossband transmit controls on the radio.');
    }
    if (tool.id === 'log' && key === 'BACK') tool = tools[0];
    const long = alwaysLong || $('hold').checked;
    $('hold').checked = false;
    await current.press(key, long ? 'long' : 'short');
  });
}

function render() {
  for (const item of $('tools').children) {
    item.classList.toggle('active', item.dataset.id === tool.id);
    if (item.dataset.id === tool.id) item.setAttribute('aria-current', 'page');
    else item.removeAttribute('aria-current');
  }
  renderScreen();
  renderDetail();
  updateThroughput();
  setButtons();
}

function showScreenState() {
  const label = ui.screen?.name ?? (radio ? 'Reading screen' : 'Disconnected');
  $('screen-name').textContent = failedPolls && ui.screen ? `Last screen · ${label}` : ui.compact ? `${label} · Live status` : label;
}

function renderScreen() {
  const screen = $('screen');
  showScreenState();
  screen.replaceChildren();
  if (!ui.screen) {
    screen.append(empty(radio ? 'Waiting for screen data from the radio.' : 'Connect a radio to read its screen.'));
    return;
  }
  if (drawMode && drawn?.texts.length) {
    screen.append(drawScreen(drawn.texts));
    return;
  }
  const bar = element('div', undefined, 'lcd-bar');
  bar.append(element('span', `${ui.bar.clock ?? '—'} · Slot ${ui.state.active ?? '—'}`), element('span', `GPS ${ui.bar.gps ?? '—'}${ui.bar.battery != null ? ` · ${ui.bar.battery}%` : ''}`));
  screen.append(bar);
  for (const card of ui.cards) {
    const pane = element('div', undefined, `lcd-card${card.active ? ' active' : ''}`);
    pane.dataset.slot = card.slot;
    const title = element('div', undefined, 'lcd-title');
    title.append(element('span', card.slot, 'slot-tag'), element('small', card.head || card.name || ''), element('small', card.state ?? '', 'lcd-rx'));
    const frequency = element('div', undefined, 'lcd-frequency');
    frequency.append(element('strong', uiFrequency(card.freq)), element('small', ' MHz'));
    pane.append(title, frequency, element('small', [card.mode, card.tone, card.shift].filter(Boolean).join(' · ')));
    screen.append(pane);
  }
  for (const row of ui.rows) screen.append(lcdRow(`${row.num != null ? `${row.num} ` : ''}${row.name}`, row.value, row.selected));
  for (const row of ui.repeaters) screen.append(lcdRow(row.name, `${toMHz(row.rx10)} MHz`, row.selected));
  if (ui.repeaterStatus) screen.append(element('p', ui.repeaterStatus, 'lcd-text'));
  if (ui.signals) {
    screen.append(lcdRow('Signals', ui.signals.page, false));
    if (ui.pulses) screen.append(lcdRow(`${ui.pulses.n} pulses`, ui.pulses.pattern || 'Unclassified', false));
    if (ui.signals.now != null) screen.append(lcdRow('Level', `${ui.signals.now} dBm`, false));
    for (const over of ui.morse) screen.append(lcdRow(over.text, `${over.wpm} WPM`, false));
  }
  if (ui.popup || ui.toast) {
    const note = ui.popup ?? ui.toast;
    screen.append(element('p', `${note.head} ${note.body}`.trim(), 'lcd-text'));
  }
  const detailLines = ui.details.filter(item => !['audio', 'decode'].includes(item.kind));
  if (detailLines.length) {
    const text = detailLines.map(item => item.line).slice(0, 12).join('\n');
    screen.append(element('pre', text, 'lcd-text'));
  }
  if (ui.hints.length) screen.append(element('div', ui.hints.map(([a, b]) => `${a} ${b}`).join(' · '), 'lcd-hints'));
}

function lcdRow(name, value, selected) {
  const row = element('div', undefined, `lcd-row${selected ? ' active' : ''}`);
  row.append(element('span', name), element('span', value));
  return row;
}

function drawScreen(items) {
  const canvas = element('canvas', undefined, 'lcd-canvas');
  canvas.width = 240;
  canvas.height = 320;
  canvas.setAttribute('aria-label', 'Firmware-drawn radio screen');
  const ctx = canvas.getContext('2d');
  ctx.fillStyle = '#152025';
  ctx.fillRect(0, 0, 240, 320);
  ctx.textBaseline = 'middle';
  for (const item of items) {
    if (item.kind === 'text') {
      if (item.bg != null) {
        ctx.fillStyle = rgb565ToCss(item.bg);
        ctx.fillRect(item.x, item.y, item.width, item.height);
      }
      ctx.fillStyle = rgb565ToCss(item.fg);
      ctx.font = `${Math.max(6, Math.min(30, item.height - 2))}px monospace`;
      ctx.fillText(item.text, item.x, item.y + item.height / 2, item.width);
    } else {
      ctx.fillStyle = rgb565ToCss(item.color);
      ctx.fillRect(item.x, item.y, item.width, item.height);
    }
  }
  return canvas;
}

function renderDetail() {
  const body = $('detail-body');
  if (body.contains(document.activeElement) && !busy && !imageTransfer) return;
  $('detail-title').textContent = tool.label;
  $('detail-subtitle').textContent = tool.info;
  body.replaceChildren();
  if (!radio) { body.append(empty('Connect by USB or Bluetooth to control the radio.')); return; }
  if (tool.id === 'home') renderReceiver(body);
  else if (tool.id === 'signal') renderSignals(body);
  else if (tool.id === 'repeaters') renderRepeaters(body);
  else if (tool.id === 'log') renderLog(body);
  else if (tool.id === 'pager') renderPager(body);
  else if (tool.id === 'sstv') renderPictures(body);
  else if (tool.id === 'gps') renderGps(body);
  else renderFirmwareTool(body);
  const options = actions(button(drawMode ? 'Use structured screen' : 'Draw firmware screen', () => run(async current => {
    drawMode = !drawMode;
    if (drawMode && current.kind === 'ble') $('full-screen').checked = true;
  }), 'small subtle'));
  if (ui.compact && !['home', 'log', 'pager', 'sstv'].includes(tool.id)) body.append(element('p', 'Enable full screen to read tool details.', 'muted'));
  body.append(options);
}

function renderReceiver(body) {
  if (!cards.length) body.append(empty('Open Home to read the receiver slots.'));
  else {
    const grid = element('div', undefined, 'slot-grid');
    for (const card of cards) {
      const active = card.slot === ui.state.active;
      const item = element('div', undefined, `slot-card${active ? ' active' : ''}`);
      item.dataset.slot = card.slot;
      const title = element('div', undefined, 'slot-mini');
      const tag = element('span', card.slot, 'slot-tag');
      tag.setAttribute('aria-label', `Slot ${card.slot}`);
      title.append(tag, element('span', card.state ?? ''));
      const meter = element('progress', undefined, 'progress');
      meter.max = 20;
      meter.value = Number(card.meter) || 0;
      meter.setAttribute('aria-label', `Slot ${card.slot} signal level`);
      item.append(title, element('strong', uiFrequency(card.freq)), element('div', [card.mode, card.tone].filter(Boolean).join(' · '), 'muted'), meter);
      grid.append(item);
    }
    body.append(grid);
  }
  body.append(pairs([['Active slot', valueOrDash(ui.state.active)], ['GPS', valueOrDash(ui.bar.gps)],
    ['Battery', ui.bar.battery == null ? '—' : `${ui.bar.battery}%`], ['Dry TX', ui.bar.dry == null ? '—' : ui.bar.dry ? 'On' : 'Off']]));
  const capture = monitor?.stats;
  const usb = connection.transport === 'usb';
  body.append(element('h3', 'Receive audio'));
  const audioStat = element('p', usb ? (capture?.active ? 'USB audio is running.' : 'Listen to the radio or save mono audio as WAV.') : 'Connect by USB for live receiver audio.', 'muted');
  audioStat.id = 'audio-stat';
  body.append(audioStat, actions(button(capture?.active ? 'Stop audio' : 'Start audio', toggleAudio, 'small', !usb),
    button('Save WAV', () => {
      const bytes = monitor?.wavBytes();
      if (bytes) download(new Blob([bytes], { type: 'audio/wav' }), 'rt950-receive.wav');
    }, 'small', !capture?.blocks)));
  paintAudio(capture);
}

function paintAudio(stats) {
  const label = $('audio-stat');
  if (!label || !stats?.blocks) return;
  label.textContent = `${Math.round(stats.durationSeconds)} s captured · ${stats.lost} lost blocks${stats.captureFull ? ' · WAV limit reached' : ''}`;
}

function toggleAudio() {
  return run(async current => {
    if (monitor?.stats.active) await monitor.stop();
    else {
      monitor ??= new AudioMonitor(current, { onUpdate: paintAudio, onError: error => showNotice(error.message, true) });
      await monitor.start();
    }
    $('speed').textContent = `${current.baud.toLocaleString()} baud`;
    render();
  }, { sync: false });
}

function renderSignals(body) {
  const signal = ui.signals;
  body.append(actions(...[['levels', 'RF levels'], ['pulses', 'Pulse analyser'], ['morse', 'Morse']].map(([key, label]) =>
    button(label, () => selectSignal(key), `small${signal?.page === key ? ' active' : ''}`)),
  button('Clear', () => pressKey('HASH'), 'small subtle', !signal)));
  if (!signal) { body.append(empty('Open Signals on the radio.')); return; }
  if (signal.page === 'levels') {
    body.append(pairs([['Level', `${signal.now} dBm`], ['Noise floor', `${signal.floor} dBm`],
      ['Burst interval', signal.every ? `${signal.every} ms` : '—']]));
    body.append(ui.bursts.length ? table(['Age', 'Duration', 'Peak'], ui.bursts.map(row => ({ cells: [`${row.ago} s`, `${row.ms} ms`, `${row.dbm} dBm`] }))) : empty('No bursts captured.'));
  } else if (signal.page === 'pulses') {
    const pulse = ui.pulses;
    const widths = values => values?.length ? values.map(value => (value / 1000).toFixed(1)).join(' / ') + ' ms' : '—';
    body.append(pairs([['Sampler', signal.ready ? 'Ready' : 'Waiting'], ['Sample period', `${signal.sample_us / 1000} ms`],
      ['Minimum pulse', `${signal.min_us / 1000} ms`], ['Class', pulse?.pattern ?? '—'], ['Pulses', pulse?.n ?? '—'],
      ['Pulse widths', widths(pulse?.on_us)], ['Gap widths', widths(pulse?.gap_us)]]));
  } else {
    body.append(pairs([['Tone', signal.hz ? `${signal.hz} Hz` : '—'], ['Key', signal.key ? 'Down' : 'Up']]));
    body.append(ui.morse.length ? table(['Message', 'Speed', 'Tone'], ui.morse.map(row => ({ cells: [row.text, `${row.wpm} WPM`, `${row.hz} Hz`] }))) : empty('No Morse messages captured.'));
  }
}

function selectSignal(page) {
  return run(async current => {
    const live = parseUi(await current.uiText(0));
    const from = live.signals?.page;
    if (from === page) return;
    if (!from) { await current.press('BACK', 'long'); await current.keys('MENU 0 3 9'); }
    else if (from === 'morse') await current.press('STAR');
    else if (from === 'pulses') await current.press('MENU');
    if (page !== 'levels') await current.press(page === 'pulses' ? 'MENU' : 'STAR');
  });
}

function toneText(word) {
  if (!word) return 'Carrier';
  if (word & 0x8000) return `DCS ${(word & 0x1ff).toString(8).padStart(3, '0')}${word & 0x4000 ? 'I' : 'N'}`;
  return `${(word / 10).toFixed(1)} Hz`;
}

function renderRepeaters(body) {
  const selected = ui.repeaters.find(row => row.selected);
  body.append(actions(button('Refresh position', () => pressKey('HASH'), 'small', ui.screen?.id !== 'Repeaters'),
    button('Tune selected', () => run(async current => {
      const latest = parseUi(await current.uiText(0)).repeaters.find(row => row.selected);
      if (!latest || latest.name !== selected.name || latest.rx10 !== selected.rx10 || latest.tx10 !== selected.tx10) {
        throw new Error('The radio’s selected repeater changed. Refresh it before tuning.');
      }
      await current.press('MENU');
    }), 'small primary', !selected)));
  if (!ui.repeaters.length) { body.append(empty(ui.repeaterStatus ?? 'Open the finder to check for nearby repeaters.')); return; }
  body.append(table(['Repeater', 'Distance', 'RX MHz', 'Offset', 'Tone'], ui.repeaters.map((row, i) => {
    const shift = (row.tx10 - row.rx10) / 100000;
    return { selected: row.selected, cells: [button(row.name, () => run(async current => {
      const latest = parseUi(await current.uiText(0)).repeaters;
      const from = latest.findIndex(item => item.selected);
      if (from < 0 || latest[i]?.name !== row.name || latest[i]?.rx10 !== row.rx10) throw new Error('The repeater list changed. Refresh it before selecting.');
      if (from !== i) await current.knob(i - from);
    }), 'small subtle'), `${(row.m / 1000).toFixed(1)} km`, toMHz(row.rx10), `${shift > 0 ? '+' : ''}${shift.toFixed(3)}`, toneText(row.tone)] };
  })));
}

function addEvents(events) {
  for (const event of events) logEvents.set(event.seq, event);
  if (logEvents.size > 500) {
    const keep = [...logEvents.keys()].sort((a, b) => b - a).slice(0, 500);
    logEvents = new Map(keep.map(seq => [seq, logEvents.get(seq)]));
  }
}

async function readLog(current, first = false) {
  const request = new Uint8Array(5);
  new DataView(request.buffer).setUint32(0, first ? 0xffffffff : logBefore, true);
  request[4] = 6;
  const { events, next } = parseLogPage(await current.ok(MESSAGE.LOG_READ, request));
  addEvents(events);
  if (!events.length) logMore = false;
  else if (!first || logBefore === 0xffffffff) { logMore = true; logBefore = next; }
}

async function setLogFollow(current, following) {
  const reply = await current.ok(MESSAGE.SUBSCRIBE, Uint8Array.of(following ? 8 : 0));
  logFollow = Boolean(reply[0] & 8);
  lastRenewal = performance.now();
}

function renderLog(body) {
  const events = [...logEvents.values()].sort((a, b) => b.seq - a.seq);
  body.append(actions(button(logFollow ? 'Pause live log' : 'Follow live log', () => run(async current => { await setLogFollow(current, !logFollow); render(); }, { sync: false }), 'small primary'),
    button('Read latest', () => run(async current => { await readLog(current, true); render(); }, { sync: false }), 'small'),
    button('Load older', () => run(async current => { await readLog(current); render(); }, { sync: false }), 'small', !logMore || !events.length),
    button('Export JSON', () => download(new Blob([JSON.stringify(events, null, 2)], { type: 'application/json' }), 'rt950-decode-log.json'), 'small', !events.length)));
  if (!events.length) { body.append(empty(logFollow ? 'Waiting for decoded events.' : 'No decoded events in the radio log.')); return; }
  body.append(table(['Event', 'Slot', 'MHz', 'Decoded text'], events.map(event => ({
    cells: [`${pagerEventProtocol(event) ?? event.src} · #${event.seq}`, slotLabel(event.slot), toMHz(event.freq), [event.name, event.text].filter(Boolean).join(' · ')],
  }))));
}

async function refreshPager(current) {
  const next = await readPagerStatus(current);
  if (current !== radio) return;
  pagerStatus = next;
  render();
}

function renderPager(body) {
  body.append(actions(button('Refresh pager status', () => run(refreshPager, { sync: false }), 'small primary')));
  const result = element('div');
  result.setAttribute('role', 'status');
  for (const line of pagerStatusLines(pagerStatus)) result.append(element('p', line));
  body.append(result);
}

function slotAddress(slot) { return SSTV.base + SSTV.slotSize * slot; }
async function readFlash(current, address, length) {
  const request = new Uint8Array(6);
  const view = new DataView(request.buffer);
  view.setUint32(1, address, true);
  request[5] = length;
  const bytes = await current.ok(MESSAGE.DATA_READ, request, { busy: 4000 });
  if (bytes.length !== length) throw new Error('The radio returned an incomplete SSTV block.');
  return bytes;
}

async function listPictures(current) {
  const next = [];
  for (let slot = 0; slot < SSTV.slotCount; slot++) {
    const header = await readFlash(current, slotAddress(slot), SSTV.headerSize);
    next.push(parseSstvHeader(header));
  }
  pictures = next;
}

async function fetchPicture(slot) {
  return run(async current => {
    const address = slotAddress(slot);
    const start = await readFlash(current, address, SSTV.headerSize);
    const info = parseSstvHeader(start);
    if (!info?.lines) throw new Error('This SSTV slot has no stored picture lines.');
    const pixels = new Uint8Array(info.width * info.lines * 2);
    imageTransfer = { slot, at: 0, total: pixels.length, cancel: false };
    renderDetail();
    try {
      for (let at = 0; at < pixels.length; at += SSTV.chunkSize) {
        if (imageTransfer.cancel || current !== radio) return;
        const block = await readFlash(current, address + SSTV.pixelOffset + at, Math.min(SSTV.chunkSize, pixels.length - at));
        pixels.set(block, at);
        imageTransfer.at = at + block.length;
        const bar = $('image-progress');
        if (bar) bar.value = imageTransfer.at;
        if (logFollow && performance.now() - lastRenewal > 7000) await renewLog(current);
      }
      if (!sameBytes(start, await readFlash(current, address, SSTV.headerSize))) throw new Error('This SSTV slot changed during transfer. Refresh the slots and try again.');
      preview = { slot, info, pixels };
    } finally { imageTransfer = null; render(); }
  }, { sync: false });
}

function renderPictures(body) {
  body.append(actions(button('Refresh slots', () => run(async current => { await listPictures(current); render(); }, { sync: false }), 'small', Boolean(imageTransfer))));
  if (pictures) body.append(table(['Slot', 'Picture', 'Lines', 'Transfer'], pictures.map((pic, slot) => ({ cells: [String(slot), pic?.name || pic?.mode || 'Empty', pic?.lines ?? '—',
    button('Open', () => fetchPicture(slot), 'small', !pic?.lines || Boolean(imageTransfer))] }))));
  else body.append(empty('Read the radio’s image slots to see stored pictures.'));
  if (imageTransfer) {
    const progress = element('progress', undefined, 'progress');
    progress.id = 'image-progress'; progress.max = imageTransfer.total; progress.value = imageTransfer.at;
    progress.setAttribute('aria-label', `Downloading SSTV image from slot ${imageTransfer.slot}`);
    body.append(progress, actions(button('Cancel transfer', () => { if (imageTransfer) imageTransfer.cancel = true; }, 'small')));
  } else if (preview) {
    const canvas = element('canvas', undefined, 'preview-image');
    canvas.width = preview.info.width; canvas.height = preview.info.lines;
    canvas.getContext('2d').putImageData(new ImageData(rgb565ToRgba(preview.pixels), canvas.width, canvas.height), 0, 0);
    canvas.setAttribute('aria-label', `SSTV picture from slot ${preview.slot}`);
    const name = `rt950-sstv-${preview.slot}.png`;
    body.append(canvas, actions(button('Save PNG', () => canvas.toBlob(blob => { if (blob) download(blob, name); }), 'small primary')));
  }
}

function download(blob, name) {
  const url = URL.createObjectURL(blob);
  const link = element('a');
  link.href = url; link.download = name; link.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

function renderGps(body) {
  const satellites = ui.details.filter(line => line.kind === 'sat' && ['GPS', 'BDS'].includes(line.args[0]));
  body.append(actions(button('Position / satellites', () => pressKey('RIGHT'), 'small', ui.screen?.id?.toLowerCase() !== 'gps')));
  body.append(pairs([['GNSS', valueOrDash(ui.bar.gps)]]));
  if (satellites.length) body.append(table(['System', 'PRN', 'Elevation', 'Azimuth', 'SNR'], satellites.map(({ fields, args }) => ({
    cells: [args[0], fields.prn, `${fields.el}°`, `${fields.az}°`, fields.snr], selected: Boolean(fields.used),
  }))));
  else renderFirmwareTool(body);
}

function renderFirmwareTool(body) {
  const lines = ui.details.filter(item => !['audio', 'decode'].includes(item.kind));
  if (lines.length) body.append(element('pre', lines.map(item => item.line).join('\n'), 'lcd-text'));
  else if (ui.rows.length) body.append(table(['Setting', 'Value'], ui.rows.map(row => ({ cells: [row.name, row.value], selected: row.selected }))));
  else body.append(empty('Use the radio keypad to navigate this tool.'));
}

async function renewLog(current) {
  lastRenewal = performance.now();
  const reply = await current.ok(MESSAGE.SUBSCRIBE, Uint8Array.of(8, 0, 1));
  logFollow = Boolean(reply[0] & 8);
}

function updateThroughput() {
  if (!radio || connection.transport === 'demo') return;
  const now = performance.now();
  const bytes = radio.stats.rxBytes;
  if (lastRate && now - lastRate.time < 950) return;
  if (lastRate) {
    const rate = (bytes - lastRate.bytes) * 1000 / (now - lastRate.time);
    $('throughput').textContent = `${rate > 999 ? `${(rate / 1000).toFixed(1)} kB/s` : `${Math.round(rate)} B/s`}`;
    $('throughput').title = `${radio.stats.frames} frames · ${radio.stats.badFrames} invalid`;
  }
  lastRate = { time: now, bytes };
}

async function disconnect() {
  if (busy || !radio) return;
  const current = radio;
  busy = true;
  try {
    await reading;
    if (monitor?.stats.active) await monitor.stop();
    await monitor?.dispose();
  } catch (error) { showNotice(error.message, true); }
  finally {
    monitor = null;
    radio = null;
    connection = null;
    await current.close().catch(error => showNotice(error.message, true));
    busy = false;
    resetData();
    displayConnection('Disconnected', 'offline');
    render();
  }
}

for (const item of tools) {
  const node = button(item.label, () => openTool(item));
  node.dataset.id = item.id;
  $('tools').append(node);
}
for (const key of ['1', '2', '3', '4', '5', '6', '7', '8', '9', 'STAR', '0', 'HASH']) {
  $('keypad').append(button(key === 'STAR' ? '*' : key === 'HASH' ? '#' : key, () => pressKey(key)));
}
for (const [id, key] of Object.entries({ back: 'BACK', ok: 'MENU', slot: 'SLOT', vm: 'VM', up: 'UP', down: 'DOWN', left: 'LEFT', right: 'RIGHT', side1: 'SIDE1', side2: 'SIDE2' })) {
  $(id).addEventListener('click', () => pressKey(key));
}
$('home').addEventListener('click', () => openTool(tools[0]));
$('refresh').addEventListener('click', () => run(async () => {}));
$('full-screen').addEventListener('change', () => run(async () => {
  if (!$('full-screen').checked) drawMode = false;
}));
$('knob-down').addEventListener('click', () => run(current => current.knob(-1)));
$('knob-up').addEventListener('click', () => run(current => current.knob(1)));
$('usb').addEventListener('click', () => connect('usb'));
$('ble').addEventListener('click', () => connect('bluetooth'));
$('reconnect').addEventListener('click', () => connect('bluetooth', lastBluetoothDevice));
$('demo').addEventListener('click', () => { if (connection?.transport === 'demo' || !radio) runDemo(); });
$('disconnect').addEventListener('click', disconnect);

setInterval(() => {
  const current = radio;
  if (!current || connection.transport === 'demo' || document.hidden) return;
  updateThroughput();
  if (busy || reading) return;
  const now = performance.now();
  const interval = connection.transport === 'ble' ? 2600 + 2400 * Math.min(failedPolls, 3) : 1050;
  const refresh = now - lastPoll >= interval;
  const renew = logFollow && now - lastRenewal > 5000;
  if (!refresh && !renew) return;
  reading = (async () => {
    try {
      if (renew) {
        await renewLog(current).catch(error => {
          if (current === radio) showNotice(`Live log renewal failed. ${error.message}`, true);
        });
      }
      if (refresh && current === radio) await snapshot(current);
    } catch (error) {
      lastPoll = performance.now();
      if (current === radio) showNotice(error.message, true);
    } finally { reading = null; }
  })();
}, 450);

runDemo().catch(error => showNotice(error.message, true));
if (navigator.bluetooth?.getDevices) {
  navigator.bluetooth.getDevices().then(devices => {
    const radios = devices.filter(device => device.name === 'walkie-talkie');
    if (radios.length !== 1 || lastBluetoothDevice) return;
    lastBluetoothDevice = radios[0];
    $('reconnect').hidden = connection?.transport === 'ble' || connection?.transport === 'usb';
  }).catch(() => {});
}
