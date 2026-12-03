import {Radio,BluetoothTransport} from './shared/link.mjs';

let counter = 0;
const pending = new Map();
let active;
function request(call) {
  const id = ++counter;
  return new Promise((resolve,reject) => {
    pending.set(id, {resolve,reject});
    try { call(id); } catch (error) { pending.delete(id); reject(error); }
  });
}
function settle(id, value, error) {
  const entry = pending.get(id);
  if (!entry) return;
  pending.delete(id);
  if (error) entry.reject(new Error(error)); else entry.resolve(value);
}
export function encode64(bytes) {
  let bin = '';
  for (let at = 0; at < bytes.length; at += 8192) bin += String.fromCharCode(...bytes.subarray(at, at + 8192));
  return btoa(bin);
}
globalThis.deckEvent = (type,id,value) => {
  if (type === 'bytes' && id === active?.id) {
    const bytes=Uint8Array.from(atob(value), char=>char.charCodeAt(0));
    if(active.unlockBytes)active.unlockBytes(bytes);else active.onData?.(bytes);
  }
  else if (type === 'closed' && id === active?.id) {
    const transport = active;
    active = null; settle(id, null, value);
    transport.onClose?.(new Error(value));
  } else if (type === 'error') settle(id, null, value);
  else if (['open','written','file'].includes(type)) settle(id,value);
};

class NativeTransport {
  baud = 9600;
  kind = 'ble';
  label = 'RT-950 Pro Bluetooth';
  writes = Promise.resolve();
  write(bytes, control=false) {
    const sent=this.writes.then(()=>{
      if(active!==this)throw new Error('Radio disconnected.');
      return request(id=>DeckHost.write(this.id,id,encode64(bytes),control));
    });
    this.writes=sent.catch(()=>{});
    return sent;
  }
  prepareFast() { return this.fastAvailable; }
  unlockFast() { return BluetoothTransport.prototype.unlockFast.call(this); }
  control = {writeValueWithResponse: bytes=>this.write(bytes,true)};
  async close() {
    if (active === this) active = null;
    DeckHost.close(this.id);
  }
}
export async function connect() {
  if (!globalThis.DeckHost) return Radio.connectBluetooth();
  const link = new NativeTransport();
  active = link;
  link.fastAvailable = await request(id => { link.id = id; DeckHost.open(id); }) === 'fast';
  return new Radio(link);
}
export const selectPhoto = () => request(id => DeckHost.photo(id));
export async function saveFile(blob, name) {
  if (globalThis.DeckHost) {
    const data = encode64(new Uint8Array(await blob.arrayBuffer()));
    await request(id => DeckHost.save(id, name, blob.type, data));
  } else {
    const url=URL.createObjectURL(blob);
    const a=document.createElement('a'); a.href=url; a.download=name; a.click();
    setTimeout(() => URL.revokeObjectURL(url), 3000);
  }
}
