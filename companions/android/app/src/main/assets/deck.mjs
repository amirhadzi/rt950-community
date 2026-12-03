import {connect,selectPhoto,saveFile} from './native.mjs';
import {DemoRadio} from './shared/demo.mjs';
import {MESSAGE} from './shared/link.mjs';
import {parseUi,parseCompactUi,parseEvent,parseLogPage,readPagerStatus,pagerStatusLines,pagerEventProtocol} from './shared/data.mjs';
import {UPLOAD_CAP,slots,download,upload,rgb565} from './pictures.mjs';

const $ = id => document.getElementById(id);
const node = (tag,text,cls) => { const n=document.createElement(tag); if(text!=null)n.textContent=text; if(cls)n.className=cls; return n; };
let radio=null, info=null, busy=false, page='radio', state=null, slotList=[], photo=false, transfer=null, following=false;
let nextPage=0xffffffff, events=new Map(), timer, renewed=0, imageSlot=0, reader='';
let poll=null, pollVersion=0;
const demo=()=> info?.transport==='demo';
function note(text,error=false) { clearTimeout(timer); $('notice').textContent=text; $('notice').className=error?'error':''; $('notice').hidden=!text; timer=setTimeout(()=>$('notice').hidden=true,error?9000:4000); }
function buttons() {
  const locked=!radio || busy;
  document.querySelectorAll('[data-link],[data-dec]').forEach(b=>b.disabled=locked);
  $('connect').disabled=$('demo').disabled=busy;
  $('connect').hidden=!!radio && !demo(); $('demo').hidden=!!radio;
  $('disconnect').hidden=!radio; $('disconnect').disabled=busy && !transfer;
  $('fastOption').hidden=!!radio; $('fast').disabled=busy;
  $('pick').disabled=busy; $('upload').disabled=locked||!photo||!(info?.caps & UPLOAD_CAP);
  $('uploadHint').textContent=!radio?'Connect the radio to upload a picture.':demo()?'The demo gallery contains a sample picture.':info.caps & UPLOAD_CAP?'Upload replaces the radio’s outgoing picture.':'This radio needs the Bluetooth SSTV firmware update to accept photos.';
  $('send').disabled=locked || demo() || info?.build==='receive';
  $('stopTx').disabled=locked || demo(); $('older').disabled=locked || nextPage==null;
  $('live').textContent=following?'Pause live':'Follow live';
  $('export').disabled=!events.size;
  for (const b of document.querySelectorAll('#cards button,#gallery button')) b.disabled=locked;
}
function go(name) {
  page=name; for(const p of document.querySelectorAll('.page')) p.hidden=p.id!==name;
  for(const b of document.querySelectorAll('nav button')) { if(b.dataset.page===name)b.setAttribute('aria-current','page'); else b.removeAttribute('aria-current'); }
  window.scrollTo(0,0);
}
for(const b of document.querySelectorAll('nav button')) b.onclick=()=>go(b.dataset.page);
async function action(fn) {
  if(busy)return;
  busy=true;buttons();
  try { await poll; await fn(); } catch(e) { note(e.message || String(e),true); }
  finally { busy=false;buttons(); }
}
function dialog(title,text,label,pin=false) {
  const el=$('prompt'); $('promptTitle').textContent=title; $('promptText').textContent=text; $('approve').textContent=label;
  const field=$('pin'); field.hidden=!pin; field.required=pin; field.pattern=pin?'[0-9]{4,6}':'.*'; field.value='';
  return new Promise(resolve=>{ el.returnValue='cancel';
    el.addEventListener('close',()=>{const result=el.returnValue==='ok'?(pin?field.value:true):null;field.value='';resolve(result);},{once:true});
    el.showModal(); if(pin)field.focus();
  });
}
function row(where,tag,title,meta,button,fn) {
  const r=node('div',null,'item'); if(tag)r.append(node('span',tag,'slotTag '+tag.toLowerCase()));
  const words=node('div',null,'grow');words.append(node('strong',title),node('div',meta,'meta'));r.append(words);
  if(button){const b=node('button',button);b.onclick=()=>action(fn);r.append(b);}
  where.append(r);
}
function drawReceiver() {
  const cards=state?.cards??[], current=cards.find(c=>c.active)??cards[0];
  $('slotName').textContent=current?'VFO '+current.slot:'VFO —'; $('mode').textContent=current?.mode??(radio?'LINK':'NO LINK');
  $('frequency').textContent=current?.freq?Number(current.freq).toFixed(5):'—.—————';
  const n=Number(current?.meter)||0;
  $('meter').replaceChildren(...Array.from({length:20},(_,i)=>node('i',null,i<n?'on':'')));
  $('meter').setAttribute('aria-label','Signal strength '+n+' of 20');
  $('cards').replaceChildren();
  for(const [index,slot] of Array.from('ABC').entries()){
    const card=cards.find(c=>c.slot===slot);
    row($('cards'),slot,card?.freq?Number(card.freq).toFixed(5)+' MHz':'— MHz',
        card?[card.head,card.mode,card.state].filter(Boolean).join(' · '):'Awaiting radio',card && !card.active?'Select':'',async()=>{
          if(demo())radio.active=index; else await radio.ok(0x16,Uint8Array.of(index,64)); await receiver();
        });
  }
}
async function receiver() {
  const r=radio;if(!r)return;
  const fresh=demo()?parseUi(await r.uiText(0)):parseCompactUi(await r.uiText(2),await r.ok(MESSAGE.STATE));
  if(r!==radio)return;
  if(!demo() || fresh.cards.length || !state)state=fresh;
  drawReceiver();
}
function reset() {
  pollVersion++; transfer?.abort(); radio=null;info=null;state=null;following=false;reader='';
  slotList=[];events=new Map();nextPage=0xffffffff;$('status').className='status';$('status').textContent='OFFLINE';
  $('identity').textContent='Enable Bluetooth on the radio with MENU 0 9 2 1.';
  $('textRead').textContent='Select a decoder to start.';$('sstvState').textContent='Open the receiver to decode pictures on the active radio slot.';
  drawPagerStatus(null);
  $('received').hidden=$('savePng').hidden=true;drawReceiver();drawGallery();drawLog();buttons();
}
async function start(isDemo) {
  const old=radio;if(old){reset();await old.close();}
  const r=isDemo?new DemoRadio():await connect();
  try {
    const identity=await r.start({fast:$('fast').checked,pin:()=>dialog('Radio PIN','Enter the PIN configured on the RT-950 Pro.','Connect',true)});
    radio=r;info=identity;
    r.onDisconnect=err=>{if(r===radio){reset();note(err.message,true);}};
    r.onEvent=data=>{if(r!==radio)return;try{const evt=parseEvent(data);if(evt.kind==='log'){keep([evt.event]);drawLog();}}catch(e){note(e.message,true);}};
    $('status').className='status '+(isDemo?'demo':'live');$('status').textContent=isDemo?'DEMO':'BLE LINK';
    $('identity').textContent=isDemo?'Simulated RT-950 Pro · sample data':identity.version+' · '+identity.build+' · Bluetooth LE'+(identity.speedStatus==='negotiated'?' · 115200 baud':'');
    await receiver(); if(isDemo){slotList=await slots(r);drawGallery(); await readLog(true);}
  } catch(e) { if(r===radio)reset();await r.close().catch(()=>{});throw e; }
}
$('connect').onclick=()=>action(()=>start(false));$('demo').onclick=()=>action(()=>start(true));
$('disconnect').onclick=async()=>{if(transfer)transfer.abort();const r=radio;reset();await r?.close();};
$('tuneForm').onsubmit=e=>{e.preventDefault();action(async()=>{
  const value=$('tuneFreq').value.trim();const active='ABC'.indexOf(state?.state.active??'');
  if(!radio || !/^[0-9]{1,4}(\.[0-9]{1,5})?$/.test(value)||+value<=0||active<0)throw Error('Enter a valid frequency in MHz.');
  const frequency=Math.round(+value*100000);
  if(demo())radio.slots[active]=frequency;
  else {const cmd=Uint8Array.of(active,33,0,0,0,0);new DataView(cmd.buffer).setUint32(2,frequency,true);await radio.ok(0x16,cmd);}
  await receiver();
});};
function drawGallery(){
  $('gallery').replaceChildren();const source=$('source'),previous=source.value;source.replaceChildren(new Option('Callsign test card','card'));
  if(!slotList.length)$('gallery').append(node('p',radio?'Read slots to load the radio gallery.':'Connect or try the demo to browse pictures.','empty'));
  slotList.forEach((pic,i)=>{
    const name=i?'Receive '+i:'Send slot';
    row($('gallery'),null,name,pic?[pic.name||pic.mode,(pic.lines??0)+' rows',pic.complete?'Complete':'Partial'].join(' · '):'Empty',pic?.lines?'Download':'',()=>getPicture(i));
    if(pic?.lines)source.add(new Option(name+' · '+(pic.name||pic.mode),String(i)));
  });
  if([...source.options].some(o=>o.value===previous))source.value=previous;
}
async function loadSlots(){const r=radio;const list=await slots(r);if(r===radio){slotList=list;drawGallery();}}
$('refreshSlots').onclick=()=>action(loadSlots);
async function openScreen(keys,expected){
  const r=radio;
  await r.press('BACK','long');await r.keys(keys);
  const ui=parseUi(await r.uiText(0));if(ui.screen?.id?.toLowerCase()!==expected)throw Error('Radio did not open '+expected+'. Check the handset screen.');
  return ui;
}
function sstvFields(ui){const f=ui.details.find(v=>v.kind==='sstv')?.fields;if(!f)throw Error('Radio did not report an SSTV screen.');return f;}
function showSstv(f){$('sstvState').textContent=f.tx?'Sending '+f.tx+' · frame '+f.frame:f.rx?'Receiving '+f.rx+' · '+f.rx_lines+' rows':f.page==='send'?'Ready to send '+f.send:'SSTV receiver open · '+(f.forced||'Auto VIS');}
$('listen').onclick=()=>action(async()=>{const ui=await openScreen('MENU 0 3 7','sstv');showSstv(sstvFields(ui));await loadSlots();});
async function duringTransfer(fn) {
  const ac=new AbortController();transfer=ac;$('transfer').hidden=false;globalThis.DeckHost?.awake(true);
  const progress=(phase,n,total)=>{if(transfer!==ac)return;$('progressText').textContent=phase+' · '+Math.floor(n*100/total)+'%';$('progress').max=total;$('progress').value=n;};
  progress('Starting',0,1);
  try{await fn(progress,ac.signal);}finally{transfer=null;$('transfer').hidden=true;globalThis.DeckHost?.awake(false);}
}
$('cancel').onclick=()=>transfer?.abort();
async function getPicture(i){const r=radio;await duringTransfer(async(p,s)=>{
  const {rgba,info:pic}=await download(r,i,p,s);if(r!==radio||s.aborted)return;
  const c=$('received');c.width=pic.width;c.height=pic.lines;c.getContext('2d').putImageData(new ImageData(rgba,c.width,c.height),0,0);
  imageSlot=i;c.hidden=$('savePng').hidden=false;note('Picture downloaded.');
});}
$('savePng').onclick=()=>action(async()=>{const blob=await new Promise(resolve=>$('received').toBlob(resolve,'image/png'));await saveFile(blob,'rt950-sstv-'+imageSlot+'.png');note('PNG saved.');});
async function displayPhoto(url){const image=new Image();image.src=url;await image.decode();const c=$('photo'),ctx=c.getContext('2d');
  const k=Math.min(c.width/image.width,c.height/image.height),w=image.width*k,h=image.height*k;ctx.fillStyle='#000';ctx.fillRect(0,0,c.width,c.height);
  ctx.drawImage(image,(c.width-w)/2,(c.height-h)/2,w,h);c.hidden=false;$('photoHint').hidden=true;photo=true;buttons();
}
$('pick').onclick=()=>globalThis.DeckHost?action(async()=>displayPhoto('data:image/png;base64,'+await selectPhoto())):$('file').click();
$('file').onchange=()=>action(async()=>{const f=$('file').files[0];if(!f)return;const u=URL.createObjectURL(f);try{await displayPhoto(u);}finally{URL.revokeObjectURL(u);$('file').value='';}});
$('upload').onclick=()=>action(async()=>{
  const r=radio;if(!await dialog('Replace the send picture?','The upload overwrites the outgoing slot. The three receive slots keep their pictures.','Upload picture')||r!==radio)return;
  const bytes=rgb565($('photo').getContext('2d').getImageData(0,0,320,256).data);
  await duringTransfer((p,s)=>upload(r,bytes,'Radio Deck',p,s));await loadSlots();$('source').value='0';note('Radio verified the picture. Ready to send.');
});

async function sstvNow(r){return sstvFields(parseUi(await r.uiText(0)));}
$('send').onclick=()=>action(async()=>{
  const r=radio, src=$('source').value, mode=$('txMode').value;
  let f=sstvFields(await openScreen('MENU 0 3 7','sstv'));
  for(let k=0;k<5 && String(f.view)!==src;k++){await r.press('RIGHT');f=await sstvNow(r);}
  if(String(f.view)!==src||f.page!=='main'||f.tx||f.rx)throw Error('Selected picture is unavailable or radio is busy.');
  await r.press('MENU');f=await sstvNow(r);
  for(let k=0;k<4 && f.page==='send' && f.send!==mode;k++){await r.press('RIGHT');f=await sstvNow(r);}
  if(f.page!=='send'||f.send!==mode)throw Error('Radio did not confirm the send mode.');
  await receiver();const active=state?.cards.find(c=>c.active);
  const details=$('source').selectedOptions[0].text+' · '+mode+' · '+(active?.slot||'?')+' '+(active?.freq||'?')+' MHz dial. Check the handset TX settings.';
  if(!await dialog('Transmit SSTV?',details,'Transmit')||radio!==r){if(radio===r)await r.press('BACK');return;}
  const current=await sstvNow(r);await receiver();
  const live=state?.cards.find(c=>c.active);
  if(current.page!=='send'||String(current.view)!==src||current.send!==mode||live?.slot!==active?.slot||live?.freq!==active?.freq)throw Error('Radio state changed. Review the transmission again.');
  await r.press('MENU');showSstv(await sstvNow(r));note('Send requested. Check radio status.');
});
$('stopTx').onclick=()=>action(async()=>{const r=radio;const f=await sstvNow(r);if(!f.tx)throw Error('The radio reports no active SSTV transmission.');await r.press('BACK');showSstv(await sstvNow(r));});
function showDecoder(ui){
  if(reader==='HF'){
    if(ui.screen?.id?.toLowerCase()!=='hf'){reader='';$('textRead').textContent='Open HF on the handset, choose USB or LSB, then select the decoder in HF options.';return;}
    const rows=ui.details.filter(v=>v.kind==='hf_decoder');
    const mode=rows.find(v=>v.fields.mode)?.fields.mode;
    $('textRead').textContent=rows.filter(v=>v.fields.text).map(v=>v.fields.text).join('\n') || (mode?mode+' · Waiting for HF text…':'Select PSK31 or RTTY in the handset HF options.');
    return;
  }
  if(ui.screen?.id?.toLowerCase()!=='signals'){reader='';$('textRead').textContent='The handset left the Signals screen.';return;}
  const lines=reader==='Morse'?ui.morse.map(v=>v.text):ui.details.filter(v=>v.kind==='text').map(v=>v.args[0]);
  $('textRead').textContent=ui.signals?.enabled===0?'Receiver unavailable. Select an active VHF/UHF FM or NFM slot.':lines.length?lines.join('\n'):reader+' · Waiting for decoded text…';
}
$('hf').onclick=()=>action(async()=>{reader='HF';showDecoder(parseUi(await radio.uiText(0)));});
$('leaveReader').onclick=()=>action(async()=>{
  const ui=parseUi(await radio.uiText(0));
  if(ui.screen?.id?.toLowerCase()==='signals')await radio.press('BACK');
  reader='';$('textRead').textContent='Select a decoder to start.';
});
for(const b of document.querySelectorAll('[data-dec]'))b.onclick=()=>action(async()=>{
  const mode=b.dataset.dec;
  if(demo()&&mode!=='Morse'){reader=mode;$('textRead').textContent=mode+' · Demo\nCQ CQ DE N0CALL';return;}
  await openScreen('MENU 0 3 9','signals');await radio.keys(mode==='PSK31'?'5 5':mode==='RTTY'?'5':'STAR');
  const ui=parseUi(await radio.uiText(0));
  if(mode!=='Morse'&&ui.signals?.mode!==mode)throw Error('This firmware did not start '+mode+'.');
  reader=mode;showDecoder(ui);
});
async function command(text){
  if(!info?.lineCommands)throw Error('This setting requires the line-command firmware build.');
  const answer=await radio.command(text);if(/(^|\n)\s*(?:error|unknown|invalid|refused|not allowed|!)/i.test(answer))throw Error(answer.trim());
}
$('pagerOn').onclick=()=>action(async()=>{
  if(demo())throw Error('Pager configuration requires a connected radio.');
  const mode=$('pagerMode').value, freq=$('pagerFreq').value.trim();
  if(!/^\d{3}(\.\d{1,5})?$/.test(freq)||+freq<136||+freq>520)throw Error('Enter a pager frequency between 136 and 520 MHz.');
  drawPagerStatus(null);
  await command('set 0 4 2 6 '+(mode==='FLEX'?'FLEX':'POCSAG'));
  if(mode!=='FLEX')await command('set 0 4 2 5 '+mode);
  await command('set 0 4 2 3 '+freq);await command('set 0 4 2 2 On');
  await follow(true);await readLog(true);$('filter').value='Pager';drawLog();go('log');note('Pager configured on slot C.');
});
$('pagerOff').onclick=()=>action(async()=>{await command('set 0 4 2 2 Off');drawPagerStatus(null);note('Pager stopped.');});
function drawPagerStatus(status) {
  $('pagerStatus').textContent=pagerStatusLines(status).join('\n');
}
$('pagerRefresh').onclick=()=>action(async()=>{
  const current=radio;
  if(!current)return;
  const status=await readPagerStatus(current);
  if(current===radio)drawPagerStatus(status);
});
function keep(items){for(const e of items)events.set(e.seq,e);if(events.size>1000)events=new Map([...events].sort((a,b)=>b[0]-a[0]).slice(0,1000));}
function visibleEvents(){return [...events.values()].filter(e=>$('filter').value==='All decoders'||e.src===$('filter').value).sort((a,b)=>b.seq-a.seq);}
function drawLog(){
  const root=$('events');root.replaceChildren();const visible=visibleEvents();
  for(const e of visible){const protocol=pagerEventProtocol(e);const meta=protocol?protocol+' · '+e.x+' baud · capcode '+e.id:e.src;
    row(root,null,e.text||e.name||'(no text)',[meta,'#'+e.seq,e.freq?(e.freq/100000).toFixed(5)+' MHz':''].filter(Boolean).join(' · '));}
  if(!visible.length)root.append(node('p',following?'Listening for decoded events…':'No matching events loaded.','empty'));$('export').disabled=!visible.length;
}
async function readLog(first){
  const r=radio;const req=new Uint8Array(5);new DataView(req.buffer).setUint32(0,first?0xffffffff:nextPage,true);req[4]=6;
  const p=parseLogPage(await r.ok(MESSAGE.LOG_READ,req));if(r!==radio)return;
  if(first&&nextPage===0xffffffff||!first)nextPage=p.next;keep(p.events);drawLog();
}
async function follow(on,renew=false){const r=radio;const a=await r.ok(MESSAGE.SUBSCRIBE,Uint8Array.of(on?8:0,0,renew?1:0));if(r===radio){following=on&&!!(a[0]&8);renewed=Date.now();}}
$('live').onclick=()=>action(async()=>{await follow(!following);if(following)await readLog(true);drawLog();});
$('latest').onclick=()=>action(()=>readLog(true));$('older').onclick=()=>action(()=>readLog(false));$('filter').onchange=drawLog;
$('export').onclick=()=>action(()=>saveFile(new Blob([JSON.stringify(visibleEvents(),null,2)],{type:'application/json'}),'rt950-events.json'));
setInterval(()=>{
  if(busy||poll||!radio||demo()||document.hidden)return;
  const r=radio,v=pollVersion;
  poll=(async()=>{if(following && Date.now()-renewed>4500)await follow(true,true);
    if(r!==radio || v!==pollVersion)return;
    if(page==='radio')await receiver();
    else if(page==='decoders' && reader)showDecoder(parseUi(await r.uiText(0)));
    else if(page==='sstv'){const ui=parseUi(await r.uiText(0)),f=ui.details.find(v=>v.kind==='sstv');if(f)showSstv(f.fields);}
  })().catch(e=>{if(r===radio)note(e.message,true);}).finally(()=>{poll=null;});
},3000);
reset();
