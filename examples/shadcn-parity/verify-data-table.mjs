import assert from 'node:assert/strict';
import {setTimeout as delay} from 'node:timers/promises';
import {closeServer, evaluate, port, withPage} from './measure-input-text.mjs';

function readTable() {
  const panel=document.querySelector('[data-example="demo"]');
  const center=el=>{
    const {x,y,width,height}=el.getBoundingClientRect();
    return {x:x+width/2,y:y+height/2};
  };
  return {
    filter:center(panel.querySelector('input:not([type=checkbox])')),
    sort:center(panel.querySelector('thead button:not([role=checkbox])')),
    summary:panel.innerText,
    rows:Array.from(panel.querySelectorAll('tbody tr')).filter(row=>row.offsetHeight&&row.cells.length>1).map(row=>({
      key:row.cells[2].innerText.trim().toLowerCase(),
      select:center(row.querySelector('[role=checkbox],input[type=checkbox]')),
      action:center(row.querySelector('button:not([role=checkbox])')),
    })),
  };
}

async function verify(cdp,host){
  const read=()=>evaluate(cdp,host==='gpu'
    ? "import('./pkg-canvas/shadcn_parity.js').then(m=>JSON.parse(m.debug_data_tables())[0])"
    : '('+readTable+')()', {awaitPromise:true});
  async function typeText(text) {
    for(const key of text) for (const type of ['keyDown','keyUp']) {
      await cdp.send('Input.dispatchKeyEvent',{type,key,code:key,windowsVirtualKeyCode:key.toUpperCase().charCodeAt(0),
        text:type==='keyDown'?key:undefined});
    }
  }
  async function click(point) {
    for(const type of ['mouseMoved','mousePressed','mouseReleased']){
      await cdp.send('Input.dispatchMouseEvent',{type,button:'left',clickCount:1,...point});
    }
    await delay(240);
  }
  await cdp.send('Emulation.setDeviceMetricsOverride',{width:700,height:1080,deviceScaleFactor:1,mobile:false});
  await delay(500);
  const initial=await read();
  assert.equal(initial.rows.length,5,host);
  assert.match(initial.rows[0].key,/ken99/);
  await click(initial.rows[0].select);
  assert.match((await read()).summary,/1 of 5/);
  await click(initial.sort);
  let state=await read();
  assert.match(state.rows[0].key,/abe45/);
  await click(state.sort);
  state=await read();
  assert.match(state.rows[0].key,/silas22/);
  await click(state.filter);
  await typeText('ken99');
  await delay(380);
  state=await read();
  assert.equal(state.rows.length,1,host+' filter');
  assert.match(state.summary,/1 of 1/);
  await typeText('x');
  await delay(350);
  assert.equal((await read()).rows.length,0,host+' empty');
  console.log('Verified Data Table',host);
}
try {
  for(const [host,path] of Object.entries({dom:'mikui.html',reference:'viewer-reference/index.html',gpu:'webgpu.html'})){
    await withPage('http://127.0.0.1:'+port+'/'+path+'?component=data-table',cdp=>verify(cdp,host));
  }
} finally {
  closeServer();
}
