import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';
import { readFile } from 'node:fs/promises';
import { closeServer, evaluate, port, withPage } from './measure-input-text.mjs';

const hosts = { dom: 'mikui.html', reference: 'viewer-reference/index.html', gpu: 'webgpu.html' };
const rows = JSON.parse(await readFile(new URL('./viewer-drawer-rows.json', import.meta.url)));
const debug = "import('./pkg-canvas/shadcn_parity.js').then(m => JSON.parse(m.debug_drawers()))";
const surfaces = '[data-slot=drawer-popup],[data-slot=dialog-content],dialog[data-mikui-floating-view]';
async function verify(cdp, host) {
  const gpu = host === 'gpu';
  const ref = host === 'reference';
  const read = expression => evaluate(cdp, expression, { awaitPromise: true });
  const point = (type, x, y, buttons = 0) => cdp.send('Input.dispatchMouseEvent',
    { type, x, y, button:'left', buttons, clickCount:1 });
  const settle = () => delay(ref ? 580 : 125);
  async function size(width, height=900) {
    // The page hears of its new size later than the browser takes it: a click
    // before that goes to where a control was.
    await read(`window.sized = innerWidth===${width} && innerHeight===${height} ? null : new Promise(done =>
      addEventListener('resize', () => requestAnimationFrame(() => requestAnimationFrame(done)), {once:true})); 0`);
    await cdp.send('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor:1, mobile:false});
    await read('window.sized?.then(() => 0)');
    await settle();
  }
  async function click(target) {
    assert.ok(target,host+' missing control');
    const {x,y} = target;
    await point('mouseMoved',x,y);
    await point('mousePressed',x,y,1);
    await point('mouseReleased',x,y);
    await settle();
  }
  async function dragUp(target, distance, touch=false) {
    assert.ok(target,host+' missing drag target');
    const {x,y}=target;
    if (touch) {
      await cdp.send('Emulation.setTouchEmulationEnabled', {enabled:true, maxTouchPoints:1});
      try {
        await cdp.send('Input.dispatchTouchEvent', {type:'touchStart',touchPoints:[{x,y,id:1}]});
        for(let i=1;i<=12;i++) {
          await cdp.send('Input.dispatchTouchEvent', {type:'touchMove',touchPoints:[{x,y:y-distance*i/12,id:1}]});
        }
        await cdp.send('Input.dispatchTouchEvent', {type:'touchEnd',touchPoints:[]});
      } finally {
        await cdp.send('Emulation.setTouchEmulationEnabled', {enabled:false});
      }
    } else {
      await point('mousePressed',x,y,1);
      for(let i=1;i<=12;i++) await point('mouseMoved',x,y-distance*i/12,1);
      await point('mouseReleased',x,y-distance);
    }
    await settle();
  }
  async function key(key, windowsVirtualKeyCode) {
    for(const type of ['keyDown','keyUp']) {
      await cdp.send('Input.dispatchKeyEvent',{type,key,code:key,windowsVirtualKeyCode,text:key==="Enter" && type==="keyDown" ? "\r" : ""});
    }
    await settle();
  }
  async function state() {
    if(gpu) return read(debug);
    return read(`(() => {
      const shown = el => el.getClientRects().length && getComputedStyle(el).visibility !== 'hidden';
      const layers = [...document.querySelectorAll('${surfaces}')].filter(shown);
      const controls = [...document.querySelectorAll('button, input:not([type=radio]), [role=radio]')].filter(shown).map(el=>{
        const {x,y,width,height}=el.getBoundingClientRect();
        const layer=layers.indexOf(el.closest('${surfaces}'));
        return {name: el.getAttribute('role')==='radio' ? 'radio' : el.textContent.trim() || el.value,
          selected:el.getAttribute('aria-checked')==='true',layer:layer<0?null:layer, x:x+width/2,y:y+height/2};
      });
      return {layers: layers.map(el => el.getBoundingClientRect().toJSON()), controls};
    })()`);
  }
  const visible = async count => {
    let current;
    for (let i=0;i<24;i++) {
      current=await state();
      if(current.layers.length===count) return current;
      await delay(50);
    }
    assert.fail(host+' expected '+count+' layers, got '+JSON.stringify(current));
  };
  async function open(id) {
    const index = rows.findIndex(row=>row.id===id);
    const current=await visible(0);
    const triggers=current.controls.filter(c=>c.layer===null);
    assert.equal(triggers.length,7,host+' '+JSON.stringify(triggers));
    await click(triggers[index]);
    return (await visible(1)).layers[0];
  }
  async function action(name, depth=1) {
    const current=await visible(depth);
    const button=current.controls.find(c=>c.layer===depth-1 && c.name===name);
    assert.ok(button,host+' missing '+name+' '+JSON.stringify(current));
    await click(button);
  }
  const escape = async (count=0) => {
    await key('Escape',27);
    await visible(count);
  };
  await size(360);
  const demo = await open('demo');
  assert.ok(demo.width>=340 && demo.y>0,host+' mobile demo '+JSON.stringify(demo));
  async function options(selected) {
    const choices=(await visible(1)).controls.filter(c=>c.layer===0 &&
      (gpu ? /^(Standard delivery|[56]:[03]0 PM)/.test(c.name) : c.name==='radio'));
    assert.equal(choices.length,5,host+' delivery choices '+JSON.stringify(await state()));
    assert.deepEqual(choices.map(c=>c.selected),choices.map((_,i)=>i===selected),host+' selected choice');
    return choices;
  }
  if(host==='dom') {
    // The accent belongs inside the outer theme scope. A dark theme switch
    // must not replace the panel's primary token with the page default.
    for(const value of ['dark','light']) {
      await read("window.postMessage({type:'theme',value:'"+value+"'},'*')");
      await settle();
      const colors=await read(`(() => {
        const token=el=>getComputedStyle(el).getPropertyValue('--primary').trim();
        return [token(document.querySelector('dialog[open]')),token(document.body)];
      })()`);
      assert.ok(colors[0] && colors[0]!==colors[1],host+' accent '+value);
    }
  }
  await click((await options(0))[1]);
  await options(1);
  await key('ArrowDown',40);
  await options(2);
  await action('Cancel');
  await visible(0);
  if(!gpu) assert.equal(await read('document.activeElement.textContent.trim()'),'Open Drawer',host+' focus return');
  await key('Enter',13);
  await options(2);
  await escape();
  await visible(0);
  if(gpu) {
    const scrollOffset=()=>read("import('./pkg-canvas/shadcn_parity.js').then(m=>m.debug_scroll_offset_sum())");
    await size(360,420);
    const short=await open('demo');
    const start=(await options(2)).find(choice=>choice.selected);
    const before=await scrollOffset();
    await dragUp(start,92,true);
    assert.ok(await scrollOffset()>before+12,host+' touch pans the overflowing delivery choices');
    assert.equal((await visible(1)).layers[0].height,short.height,host+' touch pan preserves the layer extent');
    await options(2);
    await escape();
    await size(360);
  }
  const side=await open('sides');
  assert.ok(side.x < 32 && side.width < 360 && side.height>800,host+' left');
  await click({x:350,y:80});
  await visible(0);
  await open('swipe-handle');
  await escape();
  await open('nested');
  for(const [index,name] of ['Open Nested Drawer','Open Third Drawer','Open Fourth Drawer'].entries()) {
    await action(name,index+1);
    await visible(index+2);
  }
  for(const n of [3,2,1,0]) await escape(n);
  const right=await open('non-modal');
  assert.ok(right.x>0 && right.height>800,host+' right');
  await click({x:10,y:15});
  await visible(1);
  await action('Close');
  await visible(0);
  const compact=await open('snap-points');
  if(gpu) {
    const close=(await visible(1)).controls.find(c=>c.layer===0 && c.name==='Close');
    for(const touch of [false,true]) {
      await dragUp(close,100,touch);
      assert.equal((await visible(1)).layers[0].height,compact.height,
        host+' drag from Close preserves the snap point ('+(touch?'touch':'mouse')+')');
    }
  }
  if(!ref) {
    await dragUp({x:compact.x+compact.width/2,y:compact.y+18},144);
    const expanded=(await visible(1)).layers[0];
    assert.ok(expanded.height>compact.height,host+' snap '+JSON.stringify({compact,expanded}));
  }
  await escape();
  const responsive=await open('dialog');
  assert.ok(responsive.width>=340 && responsive.y>0,host+' responsive');
  const profile=await state();
  assert.ok(profile.controls.some(c=>c.name==='shadcn@example.com'),host+' profile '+JSON.stringify(profile));
  await escape();
  await size(920);
  const centered=await open('dialog');
  assert.ok(centered.x>100 && centered.y>50 && centered.width<600,host+' centered');
  await escape();
  const wide=await open('demo');
  assert.ok(wide.x>400 && wide.height>800,host+' desktop '+JSON.stringify(wide));
  await action('Confirm Delivery Time');
  await visible(0);
  console.log('Verified Drawer',host);
}

try {
  for (const host of process.argv.length>2 ? process.argv.slice(2) : Object.keys(hosts)) {
    await withPage(`http://127.0.0.1:${port}/${hosts[host]}?component=drawer`,cdp=>verify(cdp,host));
  }
} finally {
  closeServer();
}
