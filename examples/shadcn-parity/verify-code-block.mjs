import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { setTimeout as delay } from 'node:timers/promises';
import { closeServer, evaluate, port, withPage } from './measure-input-text.mjs';

const rows = JSON.parse(await readFile(new URL('./viewer-code-block-rows.json', import.meta.url), 'utf8'));
const height = rows.reduce((total,row) => total + row.height, 0);
const origin = 'http://127.0.0.1:' + port;
const readGpu = "import('./pkg-canvas/shadcn_parity.js').then(m=>JSON.parse(m.debug_code_blocks()))";
const bounds = Object.fromEntries(rows.map((row,i) => {
  const top = rows.slice(0,i).reduce((sum,r)=>sum+r.height,0);
  return [row.id, { top, bottom: top + row.height }];
}));

async function verify(cdp,gpu) {
  const read = expression => evaluate(cdp,expression,{awaitPromise:true});
  await cdp.send('Emulation.setDeviceMetricsOverride',{width:320,height,deviceScaleFactor:1,mobile:false});
  await delay(500);
  if (!gpu) {
    const titles = await read(`Array.from(document.querySelectorAll('[data-slot=code-block-title]'),
      el => getComputedStyle(el).userSelect)`);
    assert.ok(titles.length > 0 && titles.every(value => value !== 'none'), 'Code Block titles remain selectable');
  }
  async function blocks(id) {
    const {top,bottom}=bounds[id];
    if (gpu) return (await read(readGpu)).filter(b=>b.y >= top && b.y < bottom);
    return read(`Array.from(document.querySelectorAll('[data-example="${id}"] [data-slot=code-block]'))
      .filter(el=>el.offsetHeight).map(el=>{
        const {y,width,height}=el.getBoundingClientRect();
        const pre=el.querySelector('pre');
        return {y,width,height,wrap:pre.dataset.wrap==='true',lines:pre.querySelectorAll('[data-slot=code-block-line]').length,
          start:Number(pre.querySelector('[data-line]')?.dataset.line),scroll:[pre.scrollLeft,pre.scrollTop],
          controls:Array.from(el.querySelectorAll('button'),b=>{
            const {x,y,width,height}=b.getBoundingClientRect();
            const name=b.getAttribute('aria-label')||b.textContent;
            return {x:x+width/2,y:y+height/2,action:name.startsWith('Show')?'Expand':name.split(' ')[0]};
          })};
      })`);
  }
  async function click(id,action) {
    const [block]=await blocks(id);
    const target=block.controls.find(t=>t.action===action);
    assert.ok(target,id+' '+action);
    for(const type of ['mouseMoved','mousePressed','mouseReleased']){
      await cdp.send('Input.dispatchMouseEvent',{type,button:'left',clickCount:1,x:target.x,y:target.y});
    }
    await delay(250);
  }
  for(const {id} of rows){
    const panels=await blocks(id);
    assert.ok(panels.length,id);
    for(const panel of panels) {
      assert.ok(panel.y+panel.height<=bounds[id].bottom+1,id+' bottom '+(panel.y+panel.height)+' > '+bounds[id].bottom);
      assert.ok(panel.width<=304.5,id+' width');
      assert.ok(panel.lines>0,id+' source');
    }
  }
  assert.equal((await blocks('start-line'))[0].start,995);
  assert.deepEqual((await blocks('wrap')).map(b=>b.wrap),[false,true]);
  await cdp.send('Browser.grantPermissions', {
    origin, permissions: ['clipboardReadWrite', 'clipboardSanitizedWrite'],
  });
  await click('demo','Copy');
  assert.match(await read('navigator.clipboard.readText()'), /^import \{ streamText \} from "ai"/);
  await click('demo','Wrap');
  assert.equal((await blocks('demo'))[0].wrap,true);
  await click('demo','Wrap');
  const getHeight=async id=>(await blocks(id))[0].height;
  for(const id of ['show-more','show-more-scroll']){
    const initial=await getHeight(id);
    await click(id,'Expand');
    const expanded=await getHeight(id);
    assert.ok(expanded>initial+(id==='show-more'?300:90),id+' height '+expanded);
    await click(id,'Expand');
    assert.equal(await getHeight(id),initial);
  }
  const [log]=await blocks('height');
  await cdp.send('Input.dispatchMouseEvent',{type:'mouseWheel',x:120,y:log.y+110,deltaX:0,deltaY:90});
  await delay(250);
  assert.ok((await blocks('height'))[0].scroll[1]>0,'Scroll long log');
  const [last]=await blocks('markdown');
  await click('markdown','Replay');
  const [replay]=await blocks('markdown');
  assert.ok(gpu?replay.revealed!=null:replay.lines<last.lines,'Replay last example');
  console.log('Verified Code Block',gpu?'WebGPU':'DOM');
}
try {
  for(const host of ['mikui.html','webgpu.html']){
    await withPage(origin+'/'+host+'?component=code-block',cdp=>verify(cdp,host==='webgpu.html'));
  }
} finally {
  closeServer();
}
