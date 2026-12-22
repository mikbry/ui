// Submit the actual viewer form via pointer and keyboard on each surface.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {setTimeout as delay} from 'node:timers/promises';
import {closeServer, evaluate, port, withPage} from './measure-input-text.mjs';

const rows = JSON.parse(readFileSync(new URL('./viewer-input-rows.json', import.meta.url)));
const height = rows.reduce((sum,row) => sum + row.height, 16);
const top = rows.slice(0,rows.findIndex(row => row.id === 'form')).reduce((n,row) => n + row.height,0);

async function verify(cdp, host) {
  const gpu = host === 'gpu';
  const read = expression => evaluate(cdp,expression,{awaitPromise:true});
  await cdp.send('Emulation.setDeviceMetricsOverride',{width:400,height,deviceScaleFactor:1,mobile:false});
  await delay(240);
  const controls = () => gpu
    ? read("import('./pkg-canvas/shadcn_parity.js').then(m=>JSON.parse(m.debug_example_controls()))")
    : read(`[...document.querySelectorAll('form input, form button')].map(e=>({
        ...e.getBoundingClientRect().toJSON(),id:e.id,label:e.textContent.trim(),focused:e===document.activeElement
      }))`);
  if (!gpu) await read(`window.submissions=[]; document.getElementById('form-name').form
    .addEventListener('submit',e=>window.submissions.push(e.submitter.textContent.trim()))`);
  async function click(id) {
    const rect = (await controls()).find(r=>r.y>=top && (r.id===id || r.label===id));
    assert.ok(rect,host+' missing '+id);
    for (const type of ['mousePressed','mouseReleased']) {
      await cdp.send('Input.dispatchMouseEvent',{type, x:rect.x+rect.width/2, y:rect.y+rect.height/2, button:'left',clickCount:1});
    }
  }
  async function press(key) {
    const enter = key === 'Enter';
    for (const type of ['keyDown','keyUp']) {
      await cdp.send('Input.dispatchKeyEvent',{type,key,code:enter ? 'Enter' : 'Key'+key.toUpperCase(),
        windowsVirtualKeyCode:enter ? 13 : key.toUpperCase().charCodeAt(0),
        text:type==='keyDown' ? (enter ? '\r' : key) : undefined});
    }
  }
  async function focus(id) {
    for(let i=0;i<20;i++) {
      if ((await controls()).some(e=>e.id===id && e.focused)) return;
      await delay(40);
    }
    assert.fail(host+' expected focus on '+id);
  }
  const url = await read('location.href');
  await click('Submit');
  await focus('form-name');
  await press('m');
  await click('form-email');
  await press('x');
  await click('form-address');
  await press('Enter');
  await focus('form-email');
  await press('@');
  await press('a');
  if (!gpu) assert.deepEqual(await read('window.submissions'),[]);
  await click('Cancel');
  await click('Submit');
  await delay(100);
  if (!gpu) assert.deepEqual(await read('window.submissions'),['Submit']);
  await click('form-address');
  await press('Enter');
  await delay(100);
  assert.equal(await read('location.href'),url);
  if (!gpu) assert.deepEqual(await read('window.submissions'),['Submit','Submit']);
  else await focus('form-address');
  console.log('Verified Input form',host);
}

try {
  for (const [host,path] of Object.entries({dom:'mikui.html',reference:'viewer-reference/index.html',gpu:'webgpu.html'})) {
    if (process.env.VIEWER_HOST && host!==process.env.VIEWER_HOST) continue;
    await withPage(`http://127.0.0.1:${port}/${path}?component=input`,cdp=>verify(cdp,host));
  }
} finally { closeServer(); }
