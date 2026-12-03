import {MESSAGE,RadioTimeout} from './shared/link.mjs';
import {SSTV,parseSstvHeader,rgb565ToRgba} from './shared/data.mjs';

export const UPLOAD = 0x65, UPLOAD_CAP = 8;
const block = 64;
const sectors = SSTV.slotSize / 4096;
const pixelBytes = SSTV.width * SSTV.maxLines * 2;
export function crc32(bytes) {
  let crc = -1;
  for (const b of bytes) {
    crc ^= b;
    for (let i=0; i<8; i++) crc = (crc >>> 1) ^ (crc & 1 ? 0xedb88320 : 0);
  }
  return (~crc) >>> 0;
}
export function rgb565(rgba) {
  if (rgba.length !== pixelBytes * 2) throw new Error('Expected a 320 × 256 picture.');
  const bytes = new Uint8Array(pixelBytes);
  const words = new DataView(bytes.buffer);
  for (let i=0; i<rgba.length; i+=4) {
    const word = (rgba[i] >> 3) << 11 | (rgba[i+1] >> 2) << 5 | (rgba[i+2] >> 3);
    words.setUint16(i / 2, word, true);
  }
  return bytes;
}
function address(slot) {
  if (!Number.isInteger(slot) || slot < 0 || slot >= SSTV.slotCount) throw new Error('Unknown picture slot.');
  return SSTV.base + slot * SSTV.slotSize;
}
async function read(radio, at, n) {
  const payload = new Uint8Array(6);
  new DataView(payload.buffer).setUint32(1, at, true); payload[5] = n;
  const bytes = await radio.ok(MESSAGE.DATA_READ,payload);
  if (bytes.length !== n) throw new Error('Short SSTV read.');
  return bytes;
}
export async function slots(radio) {
  const result=[];
  for (let i=0; i<SSTV.slotCount; i++) result.push(parseSstvHeader(await read(radio,address(i),SSTV.headerSize)));
  return result;
}
export async function download(radio, slot, progress, signal) {
  const base = address(slot), start = await read(radio,base,SSTV.headerSize);
  const info = parseSstvHeader(start);
  if (!info?.lines) throw new Error('No stored rows in this picture.');
  const bytes = new Uint8Array(info.width * info.lines * 2);
  for (let at=0; at<bytes.length; at+=SSTV.chunkSize) {
    check(signal);
    const chunk = await read(radio, base+SSTV.pixelOffset+at, Math.min(bytes.length-at,SSTV.chunkSize));
    bytes.set(chunk,at); progress('Downloading',at+chunk.length,bytes.length);
  }
  const end = await read(radio,base,SSTV.headerSize);
  if (!start.every((value,i)=>value===end[i])) throw new Error('Radio changed this slot during download. Try again.');
  return {info, rgba:rgb565ToRgba(bytes)};
}
function check(signal) { if (signal?.aborted) throw new Error('Transfer cancelled.'); }
export async function upload(radio, pixels, title, progress, signal) {
  if (!(radio.identity?.caps & UPLOAD_CAP)) throw new Error('This firmware needs the Bluetooth SSTV update.');
  if (pixels.length !== pixelBytes) throw new Error('Incorrect picture size.');
  check(signal);
  await radio.ok(UPLOAD, Uint8Array.of(0));
  try {
    const last = sectors + pixels.length / block;
    for (let step=1; step<last; step++) {
      check(signal);
      const erase = step < sectors;
      const frame = new Uint8Array(erase ? 3 : 3+block);
      frame.set([1,step&255,step>>8]);
      if (!erase) {
        const at=(step-sectors)*block;
        frame.set(pixels.subarray(at,at+block),3);
      }
      try { await radio.ok(UPLOAD,frame); }
      catch (error) { if (!(error instanceof RadioTimeout)) throw error; await radio.ok(UPLOAD,frame); }
      progress(erase ? 'Preparing slot' : 'Uploading',step,last);
    }
    check(signal);
    const crc = crc32(pixels);
    const name = new TextEncoder().encode(title.replace(/[^ -~]/g,'_').slice(0,16));
    const finish = new Uint8Array(5+name.length);
    finish[0]=2; new DataView(finish.buffer).setUint32(1,crc,true); finish.set(name,5);
    try { await radio.ok(UPLOAD,finish,{timeout:7000}); }
    catch (error) { if (!(error instanceof RadioTimeout)) throw error; }
    const info = parseSstvHeader(await read(radio,address(0),SSTV.headerSize));
    if (info?.kind !== 'to send' || info.lines !== SSTV.maxLines || !info.complete || info.seq !== crc) throw new Error('Radio did not confirm the completed picture.');
    progress('Verified',last,last);
  } catch (error) {
    await radio.ok(UPLOAD,Uint8Array.of(3),{busy:0,timeout:700}).catch(()=>{});
    throw error;
  }
}
