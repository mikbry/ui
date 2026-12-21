// Real browser targets, including the native link plane over WebGPU.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { setTimeout as delay } from 'node:timers/promises';
import { closeServer, evaluate, port, withPage } from './measure-input-text.mjs';

const hosts = {dom:'mikui.html', gpu:'webgpu.html', reference:'viewer-reference/index.html'};
const rows = JSON.parse(readFileSync(new URL('./viewer-item-rows.json', import.meta.url)));
let height = 0;
for (const row of rows) {
  row.top = height;
  height += row.height;
}
const names = ['shadcn', 'maxleiter', 'evilrabbit'];
const labels = {
  demo:['Basic Item', 'Your profile has been verified.'],
  variant:['Default Variant', 'Outline Variant', 'Muted Variant'],
  size:['Default Size', 'Small Size', 'Extra Small Size'],
  icon:['Security Alert'], avatar:['Evil Rabbit', 'No Team Members'],
  image:['Midnight City Lights', 'Coffee Shop Conversations', 'Digital Rain', '3:45', '4:05', '3:30'],
  group:names.map(name=>name+'@vercel.com'),
  header:['v0-1.5-sm','v0-1.5-lg','v0-2.0-mini'],
  link:['Visit our documentation', 'External resource'],
  dropdown:['Select'],
};

async function verify(cdp, host, language) {
  const gpu = host === 'gpu';
  const read = expression => evaluate(cdp, expression, {awaitPromise:true});
  const api = name => read(`import('./pkg-canvas/shadcn_parity.js').then(m=>JSON.parse(m.${name}()))`);
  const title = {en:'Basic Item',ar:'عنصر أساسي',he:'פריט בסיסי'}[language];
  const where = id => JSON.stringify(`:is(.sample-id-${id},[data-example="${id}"])`);
  const settle = () => read('new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(()=>done(true))))');
  const until = async (probe, test, message) => {
    let result;
    for (let i=0;i<45;i++) {
      result = await probe();
      if (test(result)) return result;
      await delay(50);
    }
    assert.fail(host+' '+message+' '+JSON.stringify(result));
  };
  const links = () => read(`[...document.querySelectorAll('a[href="#"]')].map(a=>({
    ...a.getBoundingClientRect().toJSON(), name:a.getAttribute('aria-label')||a.textContent.trim(),
    target:a.target,rel:a.rel,focused:document.activeElement===a
  })).sort((a,b)=>a.y-b.y)`);
  const point = async ({x,y,width,height}) => {
    const center = {x:x+width/2,y:y+height/2};
    for (const type of ['mouseMoved','mousePressed','mouseReleased']) {
      await cdp.send('Input.dispatchMouseEvent',{type,...center,button:'left',clickCount:1});
    }
  };
  async function key(key,code,modifiers=0) {
    for (const type of ['keyDown','keyUp']) {
      await cdp.send('Input.dispatchKeyEvent',{type,key,code:key,windowsVirtualKeyCode:code,modifiers,
        text: type==='keyDown' && key==='Enter'?'\r':undefined});
    }
  }
  for (const width of language==='ar' ? [840,700,320,400] : [400]) {
    await cdp.send('Emulation.setDeviceMetricsOverride',{width,height:height+24,deviceScaleFactor:1,mobile:false});
    await settle();
    const anchors = await until(links,list=>list.length===7 && list.every(a=>a.width>0 && a.x>=-1 && a.x+a.width<=width+1),'native links');
    assert.ok(anchors[4].name.includes(labels.link[0]));
    assert.ok(anchors[5].name.includes(labels.link[1]));
    assert.deepEqual(anchors.map(a=>a.target),['','','','','','_blank','']);
    assert.equal(anchors[5].rel,'noopener noreferrer');
    const elements = gpu ? await api('debug_example_elements') : [];
    for (const {id, top, height:size} of rows) {
      const expected = id==='rtl' ? [title] : labels[id];
      let state;
      if (gpu) {
        const parts = elements.filter(el=>el.y>=top && el.y<top+size);
        state = {text:parts.map(el=>el.text).join(' '),
          descriptions:parts.filter(el=>el.kind==='text' && !expected.includes(el.text)),
          images:parts.filter(el=>el.kind==='image'),
          title:parts.find(el=>el.text===title), action:parts.find(el=>el.kind==='button')};
      } else {
        state = await read(`(async()=>{
          const row = document.querySelector(${where(id)});
          const images = [...row.querySelectorAll('img')].filter(e=>e.getBoundingClientRect().width);
          await Promise.all(images.map(img=>img.decode()));
          const rect = el=>el?.getBoundingClientRect().toJSON();
          return {text:row.textContent,images:images.map(rect),
            descriptions:[...row.querySelectorAll('[data-slot=item-description]')].map(rect),
            title:rect(row.querySelector('[data-slot=item-title],.mikui-item-title')),
            action:rect(row.querySelector('button')),items:[...row.querySelectorAll('[data-slot=item]')].map(rect).filter(r=>r.width>0)};
        })()`);
        if (host==='dom' && id==='image') {
          const linksInList = await read(`document.querySelector(${where(id)}).querySelectorAll('[role=list] > [role=listitem] > a[href="#"]').length`);
          assert.equal(linksInList,3,'each song belongs to a list item and keeps its native anchor');
          const hiddenBands = await read(`(()=>{
            const wrapper = document.querySelector(${where(id)}).querySelector('[role=listitem]');
            return ['base','sm','md'].map(band=>{
              const key = 'data-mikui-hide-'+band;
              wrapper.setAttribute(key,'');
              const hidden = getComputedStyle(wrapper).display==='none';
              wrapper.removeAttribute(key);
              return hidden;
            });
          })()`);
          assert.deepEqual(hiddenBands,[width<640,width>=640 && width<768,width>=768],'responsive wrapper at '+width);
        }
        assert.equal(state.items.length,id==='dropdown'?0:id==='image'?3:expected.length+(id==='rtl'?1:0),host+' '+id+' item count');
      }
      for (const label of expected) assert.ok(state.text.includes(label),host+' '+id+' missing '+label+' in '+state.text);
      if (['header','image','group'].includes(id)) assert.equal(state.images.length,3,host+' '+id+' images');
      if (id==='header') {
        assert.equal(state.descriptions.length,3,host+' model descriptions');
        for (const text of state.descriptions) {
          assert.ok(text.height>0 && text.height<=42.5,host+' two-line limit '+JSON.stringify(text));
        }
      }
      if (id==='avatar') assert.equal(state.images.length,width<640 ? 2 : 4,host+' responsive portraits at '+width);
      for (const part of [...(state.items??[]), ...state.images]) {
        assert.ok(part.x>=-1 && part.x+part.width<=width+1 && part.y>=top-1 && part.y+part.height<=top+size+1,
          host+' '+id+' '+width+' '+JSON.stringify(part));
      }
      if (id==='rtl') assert.equal(state.title.x<state.action.x,language==='en',host+' '+language+' order');
    }
  }
  if (language!=='ar') return;
  // Suppress external navigation only after the browser has dispatched a real activation.
  await read(`window.activations=[];document.addEventListener('click',e=>{
    const a=e.target.closest('a[href]'); if(!a)return;
    e.preventDefault(); window.activations.push([e.isTrusted,a.target]);
  },true)`);
  await point((await links())[4]);
  await key('Tab',9);
  await until(links,a=>a[5]?.focused,'Tab between neighboring links');
  await key('Enter',13);
  assert.deepEqual(await read('window.activations'),[[true,''],[true,'_blank']]);

  const menu = async () => {
    if (gpu) {
      const {controls} = await api('debug_dropdown_menus');
      const elements = await api('debug_example_elements');
      return {text:elements.map(e=>e.text).join(' '), controls:controls.map(c=>({
        ...c,x:c.x-c.width/2,y:c.y-c.height/2
      }))};
    }
    return read(`(()=>{
      const trigger=document.querySelector(${where('dropdown')}).querySelector('button');
      const items=[...document.querySelectorAll('[role=menuitem]')].filter(e=>e.getBoundingClientRect().width && !e.closest('[hidden],[data-ending-style]'));
      return {text:items.map(el=>el.textContent).join(' '),controls:[trigger,...items].map((e,i)=>({
        ...e.getBoundingClientRect().toJSON(), layer:i?0:null,
        focused:e===document.activeElement||e.hasAttribute('data-highlighted')
      }))};
    })()`);
  };
  const opened = async () => {
    await until(menu,m=>m.controls.length===4 && names.every(name=>m.text.includes(name+'@vercel.com')),'three menu rows');
    if (host === 'reference') await delay(200); // Let Base UI finish animating and moving focus.
  };
  const closed = () => until(menu,m=>m.controls.length===1 && m.controls[0].focused,'focus return');
  await point((await menu()).controls[0]);
  await opened();
  await key('End',35);
  await until(menu,m=>m.controls.at(-1)?.focused,'End');
  await key('Escape',27);
  await closed();
  if (host === 'reference') await delay(200);
  await key('ArrowDown',40);
  await opened();
  await until(menu,m=>m.controls[1]?.focused,'first entry after keyboard open');
  await key('End',35);
  await until(menu,m=>m.controls[3]?.focused,'last entry');
  await key('Home',36);
  await until(menu,m=>m.controls[1]?.focused,'Home');
  await key('ArrowDown',40);
  await until(menu,m=>m.controls[2]?.focused,'ArrowDown');
  await key('Enter',13);
  await closed();
  if (host === 'reference') await delay(200);
  await point((await menu()).controls[0]);
  await opened();
  await delay(180);
  await point((await menu()).controls[1]);
  await until(menu,m=>m.controls.length===1,'pointer selection');
}
try {
  const targets=process.argv.slice(2);
  for (const [host,path] of Object.entries(hosts)) {
    if (targets.length && !targets.includes(host)) continue;
    for (const [lang,theme] of [['ar','light'],['he','dark'],['en','light']]) {
      await withPage(`http://127.0.0.1:${port}/${path}?component=item&lang=${lang}&theme=${theme}`,
        cdp=>verify(cdp,host,lang));
    }
    console.log('Verified Item '+host);
  }
} finally { closeServer(); }
