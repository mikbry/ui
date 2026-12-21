import assert from 'node:assert/strict';
import {setTimeout as delay} from 'node:timers/promises';
import {closeServer, evaluate, port, withPage} from './measure-input-text.mjs';

const hosts = {dom:'mikui.html', reference:'viewer-reference/index.html', gpu:'webgpu.html'};
const titles = ['No Projects Yet','Cloud Storage Empty','No Notifications','User Offline','No Team Members','404 - Not Found','لا توجد مشاريع بعد'];
const actions = ['Create Project','Import Project','Upload Files','Refresh','Leave Message','Invite Members','إنشاء مشروع','استيراد مشروع'];
const links = ['Learn More','Contact support','تعرف على المزيد'];

async function verify(cdp, host) {
  const gpu = host === 'gpu';
  const read = expression => evaluate(cdp, expression, {awaitPromise:true});
  async function elements() {
    return read(gpu
      ? "import('./pkg-canvas/shadcn_parity.js').then(m=>JSON.parse(m.debug_example_elements()))"
      : `[...document.querySelectorAll('[data-slot=empty] :is([data-slot=empty-title],button,a,img,input)')].map(e=>{
          const {x,y,width,height}=e.getBoundingClientRect();
          const kind = e.matches('img') ? 'image' : e.matches('input') ? 'input' : e.matches('button,a') ? 'button' : 'text';
          return {kind,text:kind==='input' ? e.value : e.textContent.trim(),x,y,width,height};
        })`);
  }
  async function key(key,windowsVirtualKeyCode) {
    for(const type of ['keyDown','keyUp']) {
      await cdp.send('Input.dispatchKeyEvent',{type,key,code:key,windowsVirtualKeyCode,
        text: type==='keyDown' && key.length===1 ? key : undefined});
    }
  }
  async function click(e) {
    const x=e.x+e.width/2, y=e.y+e.height/2;
    for(const type of ['mousePressed','mouseReleased']) {
      await cdp.send('Input.dispatchMouseEvent',{type,x,y,clickCount:1,button:'left'});
    }
    await delay(80);
  }
  for(const width of [840,320]) {
    await cdp.send('Emulation.setDeviceMetricsOverride',{width,height:2920,deviceScaleFactor:1,mobile:false});
    await delay(450);
    const all=await elements();
    for(const label of [...titles,...actions,...links]) {
      const match=all.find(e=>e.text===label);
      assert.ok(match,host+' missing '+label);
      assert.ok(match.width>0 && match.height>0 && match.x>=-1 && match.x+match.width<=width+1,host+' outside frame '+JSON.stringify(match));
    }
    assert.equal(all.filter(e=>e.kind==='image' && Math.abs(e.width-48)<1).length,4,host+' avatar sizes');
    if (!gpu) {
      const tiles=await read(`[...document.querySelectorAll('[data-slot=empty] [data-variant=icon]')]
        .map(tile=>[tile.offsetWidth,tile.offsetHeight])`);
      assert.deepEqual(tiles,Array(4).fill([32,32]),host+' icon tile dimensions');
    }
    const destinations=await read(gpu
      ? `[...document.querySelectorAll('[data-mikui-canvas-link]')].map(e=>[e.getAttribute('aria-label'),e.getAttribute('href')])`
      : `[...document.querySelectorAll('[data-slot=empty] a')].map(e=>[e.textContent.trim(),e.getAttribute('href')])`);
    for(const label of links) assert.ok(destinations.some(([name,href])=>name===label && href?.endsWith('#')), host+' missing link '+label);
    if(width===840) continue;
    const field=all.find(e=>e.kind==='input');
    assert.ok(field?.width>80 && field.height>0,host+' usable editor '+JSON.stringify(field));
    await click(field);
    for(const ch of 'page') await key(ch,ch.toUpperCase().charCodeAt(0));
    await delay(120);
    assert.equal((await elements()).find(e=>e.kind==='input')?.text,'page',host+' editable search');
    await key('Tab',9);
    await delay(120);
    const focus = await read(gpu
      ? "import('./pkg-canvas/shadcn_parity.js').then(m=>m.debug_focused_control())"
      : 'document.activeElement.textContent.trim()');
    assert.ok(focus.endsWith('Contact support'),host+' focus skips passive shortcut and reaches support: '+focus.slice(0,80));
    await click(all.find(e=>e.text==='Create Project'));
    // Canvas pointer activation may leave keyboard focus outside the tab cycle.
    if (gpu) {
      const current = () => read("import('./pkg-canvas/shadcn_parity.js').then(m=>m.debug_focused_control())");
      if (await current() !== 'Button: Create Project') {
        await key('Tab',9);
        await delay(120);
        assert.equal(await current(),'Button: Create Project');
      }
    }
    await key('Tab',9);
    await delay(120);
    const next = await read(gpu
      ? "import('./pkg-canvas/shadcn_parity.js').then(m=>m.debug_focused_control())"
      : 'document.activeElement.textContent.trim()');
    assert.ok(next.endsWith('Import Project'),host+' action order '+next.slice(0,80));
  }
  console.log('Verified Empty',host);
}

try {
  for(const host of process.argv.length>2 ? process.argv.slice(2) : Object.keys(hosts)) {
    await withPage('http://127.0.0.1:'+port+'/'+hosts[host]+'?component=empty',cdp=>verify(cdp,host));
    await withPage('http://127.0.0.1:'+port+'/'+hosts[host]+'?component=empty&lang=he&theme=dark',async cdp=>{
      await cdp.send('Emulation.setDeviceMetricsOverride',{width:360,height:2920,deviceScaleFactor:1,mobile:false});
      await delay(450);
      const hebrew = await evaluate(cdp, host==='gpu'
        ? "import('./pkg-canvas/shadcn_parity.js').then(m=>JSON.parse(m.debug_example_elements()).some(e=>e.text==='אין פרויקטים עדיין'))"
        : "document.body.textContent.includes('אין פרויקטים עדיין')", {awaitPromise:true});
      assert.ok(hebrew,host+' Hebrew dark preview');
    });
  }
} finally {closeServer();}
