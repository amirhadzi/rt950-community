import test,{after} from 'node:test';
import assert from 'node:assert/strict';
import {mkdtemp,mkdir,copyFile,rm} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {pathToFileURL} from 'node:url';

const folder=await mkdtemp(join(tmpdir(),'rt950-deck-test-'));
await mkdir(join(folder,'shared'));
for(const name of ['link','data','demo'])await copyFile(new URL('../../remote-console/'+name+'.mjs',import.meta.url),join(folder,'shared',name+'.mjs'));
await copyFile(new URL('../app/src/main/assets/pictures.mjs',import.meta.url),join(folder,'pictures.mjs'));
const {upload,download,rgb565,crc32}=await import(pathToFileURL(join(folder,'pictures.mjs')));
const {RadioTimeout}=await import(pathToFileURL(join(folder,'shared/link.mjs')));
const {DemoRadio}=await import(pathToFileURL(join(folder,'shared/demo.mjs')));
await copyFile(new URL('../app/src/main/assets/native.mjs',import.meta.url),join(folder,'native.mjs'));
const native=await import(pathToFileURL(join(folder,'native.mjs')));
const {encodeFrame,FrameDecoder}=await import(pathToFileURL(join(folder,'shared/link.mjs')));
after(()=>rm(folder,{recursive:true,force:true}));

class PictureRadio {
  identity={caps:8};
  flash=new Uint8Array(41*4096).fill(0x37);
  next=0;
  requests=0;
  async ok(type,p){
    this.requests++;
    if(type===0x61){
      const addr=new DataView(p.buffer).getUint32(1,true)-0x15d000;
      return this.flash.slice(addr,addr+p[5]);
    }
    assert.equal(type,0x65);
    if(p[0]===0){this.flash.fill(255,0,4096);this.next=1;return;}
    if(p[0]===3){this.next=0;return;}
    if(p[0]===1){
      const n=p[1]|p[2]<<8;
      if(n===this.next-1)return;
      assert.equal(n,this.next++);
      if(n<41){assert.equal(p.length,3);this.flash.fill(255,n*4096,(n+1)*4096);}
      else {assert.equal(p.length,67);this.flash.set(p.subarray(3),4096+(n-41)*64);}
      if(n===42)throw new RadioTimeout(type);
      return;
    }
    assert.equal(p[0],2);assert.equal(this.next,2601);
    const crc=new DataView(p.buffer).getUint32(1,true);
    assert.equal(crc,crc32(this.flash.subarray(4096)));
    const d=new DataView(this.flash.buffer);this.flash.set([83,83,84,86,1,2,0,254]);d.setUint16(8,320,true);
    d.setUint16(10,256,true);this.flash.fill(0,20,36);this.flash.set(p.subarray(5),20);d.setUint32(36,crc,true);
    if(this.corrupt)d.setUint32(36,crc^123,true);
    throw new RadioTimeout(type); // committed on the handset, final reply lost
  }
}

test('standard CRC-32 and little-endian RGB565',()=>{
  assert.equal(crc32(new TextEncoder().encode('123456789')),0xcbf43926);
  const pixels=new Uint8Array(320*256*4);pixels.set([255,0,0,255,0,255,0,255,0,0,255,255]);
  assert.deepEqual([...rgb565(pixels).slice(0,6)],[0,248,224,7,31,0]);
});
test('full 320 × 256 upload and download survive lost data and commit replies',async()=>{
  const r=new PictureRadio(), bytes=new Uint8Array(320*256*2).fill(0xf8);
  await upload(r,bytes,'Demo card',()=>{});
  const {info,rgba}=await download(r,0,()=>{});
  assert.equal(info.name,'Demo card');assert.equal(info.seq,crc32(bytes));assert.equal(rgba.length,320*256*4);
  assert.deepEqual(r.flash.subarray(4096),bytes);
});
test('old firmware never receives writes and a cancelled upload has no valid picture',async()=>{
  const r=new PictureRadio(), ac=new AbortController(),bytes=new Uint8Array(320*256*2);
  r.identity.caps=0;await assert.rejects(upload(r,bytes,'photo',()=>{}),/firmware/);assert.equal(r.requests,0);
  r.identity.caps=8;await assert.rejects(upload(r,bytes,'photo',()=>ac.abort(),ac.signal),/cancelled/);
  assert.equal(r.next,0);assert.deepEqual([...r.flash.slice(0,4)],[255,255,255,255]);
});
test('verification failure and an overwritten receive slot both reject the transfer',async()=>{
  const r=new PictureRadio();r.corrupt=true;
  await assert.rejects(upload(r,new Uint8Array(320*256*2),'photo',()=>{}),/confirm/);
  const demo=new DemoRadio(),real=demo.ok.bind(demo);let reads=0;
  demo.ok=async(t,p)=>{const buf=await real(t,p);if(p[5]===64&&++reads===2)buf[36]^=1;return buf;};
  await assert.rejects(download(demo,1,()=>{}),/changed/);
});

test('native bridge handshakes, authenticates, and queues writes even when notifications arrive before Android acknowledges a write',async()=>{
  const decoder=new FrameDecoder(),commands=[];
  let inFlight=false,closed=false;
  globalThis.DeckHost={
    open(id){queueMicrotask(()=>globalThis.deckEvent('open',id,''));},
    close(){closed=true;},
    write(id,request,data,control){
      assert.equal(control,false);assert.equal(inFlight,false);inFlight=true;
      for(const frame of decoder.push(Buffer.from(data,'base64'))){
        const t=frame.type;commands.push(t);
        let result;
        if(t===1)result=[1,240,0,3,48,46,49,0x81,12,3,3];
        else if(t===4){assert.equal(new TextDecoder().decode(frame.payload),'1234');result=[];}
        else result=[0x12];
        const reply=encodeFrame(t|128,frame.sequence,Uint8Array.of(0,...result));
        for(let n=0;n<reply.length;n+=7)globalThis.deckEvent('bytes',id,Buffer.from(reply.subarray(n,n+7)).toString('base64'));
      }
      setTimeout(()=>{inFlight=false;globalThis.deckEvent('written',request,'');},2);
    }
  };
  try{
    const radio=await native.connect();
    const hello=await radio.start({pin:()=>Promise.resolve('1234')});
    assert.equal(hello.caps,12);assert.equal(hello.transport,'ble');
    const [a,b]=await Promise.all([radio.ok(2),radio.ok(2)]);
    assert.deepEqual([...a,...b],[0x12,0x12]);assert.deepEqual(commands,[1,4,2,2]);
    await radio.close();assert.equal(closed,true);
  }finally{delete globalThis.DeckHost;}
});
