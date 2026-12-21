import assert from 'node:assert/strict';
import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { closeServer, evaluate, port, withPage } from './measure-input-text.mjs';

const hosts = { dom: 'mikui.html', reference: 'viewer-reference/index.html', gpu: 'webgpu.html' };
const rows = JSON.parse(await readFile(new URL('./viewer-input-rows.json', import.meta.url)));
const height = rows.reduce((sum, row) => sum + row.height, 16);
const expected = [
  ['input-demo-api-key', 'password'], ['input-basic', 'text', 'Enter text'],
  ['input-field-username', 'text'], ['fieldgroup-name', 'text'],
  ['input-demo-disabled', 'email'], ['input-invalid', 'text'], ['picture', 'file'],
  ['input-inline', 'search', 'Search...'], ['first-name', 'text'],
  ['input-required', 'text'], ['input-badge', 'url'], ['input-group-url', 'text'],
  ['input-button-group', 'text'], ['form-name', 'text'], ['input-rtl-api-key', 'password'],
];

async function verify(cdp, host, picture) {
  const gpu = host === 'gpu';
  const read = expression => evaluate(cdp, expression, { awaitPromise: true });
  const inspect = name => read(`import('./pkg-canvas/shadcn_parity.js').then(m=>JSON.parse(m.${name}()))`);
  const elements = () => gpu ? inspect('debug_example_elements') : read(`
    [...document.querySelectorAll('label,button,.badge,[data-slot=badge],[data-slot=input-group-addon],input')]
      .map(e=>({...e.getBoundingClientRect().toJSON(),kind:e.localName,text:e.value||e.textContent.trim()}))`);
  const controls = () => gpu ? inspect('debug_example_controls') : read(`
    [...document.querySelectorAll('input,select,[role=combobox]')]
      .map(e=>({...e.getBoundingClientRect().toJSON(),
        id:e.id,kind:e.localName,type:e.type,placeholder:e.placeholder,
        disabled:e.disabled,invalid:e.getAttribute('aria-invalid')==='true',
        required:e.required,direction:getComputedStyle(e).direction,focused:document.activeElement===e
      })).filter(e=>e.width>0&&e.height>0)`);
  const find = (all, id, placeholder) => all.find(e=>e.id===id)
    ?? (placeholder ? all.find(e=>e.placeholder===placeholder) : undefined);
  const control = async id => find(await controls(), id, expected.find(row=>row[0]===id)?.[2]);

  async function waitFor(get, matches, label) {
    let value;
    for (let attempt=0;attempt<36;attempt++) {
      value=await get();
      if (matches(value)) return value;
      await delay(50);
    }
    assert.fail(`${host} ${label}: ${JSON.stringify(value)}`);
  }
  async function click(rect) {
    assert.ok(rect, `${host} missing click target`);
    const origin = gpu ? await read("document.querySelector('canvas').getBoundingClientRect().toJSON()") : {x:0,y:0};
    const x=origin.x+rect.x+rect.width/2, y=origin.y+rect.y+rect.height/2;
    for (const type of ['mousePressed','mouseReleased']) {
      await cdp.send('Input.dispatchMouseEvent',{type,x,y,clickCount:1,button:'left'});
    }
  }
  async function key(key, windowsVirtualKeyCode) {
    for (const type of ['keyDown','keyUp']) {
      await cdp.send('Input.dispatchKeyEvent',{type,key,
        code:key.length===1 ? 'Key'+key.toUpperCase() : key,windowsVirtualKeyCode,
        text:type==='keyDown'&&key.length===1 ? key : undefined,
      });
    }
  }
  function inBounds(rect,width,label) {
    assert.ok(rect && rect.x>=-1 && rect.x+rect.width<=width+1 && rect.width>24 && rect.height>0,
      `${host} ${label} fits ${width}px: ${JSON.stringify(rect)}`);
  }
  async function buttonBeside(field) {
    return (await elements()).find(e=>e.kind==='button' && e.text==='Search'
      && e.y+e.height>field.y && e.y<field.y+field.height && e.x>field.x);
  }

  for (const width of [840,320]) {
    await cdp.send('Emulation.setDeviceMetricsOverride',{width,height,deviceScaleFactor:1,mobile:false});
    await delay(160);
    const all=await controls();
    let top=0;
    for (const [i,row] of rows.entries()) {
      const [id,type,placeholder]=expected[i];
      const rect=find(all,id,placeholder);
      inBounds(rect,width,row.id);
      assert.equal(rect.type,type,`${host} ${row.id} native input type`);
      assert.ok(rect.y>=top && rect.y+rect.height<=top+row.height+2,
        `${host} ${row.id} stays in its row: ${JSON.stringify(rect)}`);
      top+=row.height;
    }
    const first=find(all,'first-name'), last=find(all,'last-name');
    const formName = find(all,'form-name');
    const address = find(all,'form-address');
    assert.ok(Math.abs(formName.width - (last.x + last.width - first.x)) <= 2,
      `${host} form fills the same column as the grid at ${width}px`);
    assert.equal(formName.width,address.width,`${host} address spans the form`);
    const input=find(all,'input-inline','Search...');
    const inline=await buttonBeside(input);
    inBounds(inline,width,'inline Search action');
    assert.ok(inline.x>input.x+input.width+1,`${host} inline editor and action have a gap`);
    const grouped=find(all,'input-button-group');
    const action=await buttonBeside(grouped);
    inBounds(action,width,'grouped Search action');
    assert.ok(Math.abs(grouped.x+grouped.width-action.x)<=2,`${host} grouped editor and action share an edge`);
    assert.ok(Math.abs(first.y-last.y)<2 && first.x+first.width<last.x,`${host} grid is side by side`);
    const texts=(await elements()).map(e=>e.text);
    const hasBadge=gpu ? all.some(e=>e.kind==='badge') : texts.some(t=>t.includes('Beta'));
    assert.ok(hasBadge && texts.some(t=>t.includes('https://')),
      `${host} shows the real badge and URL prefix`);
  }
  assert.equal((await control('input-demo-disabled')).disabled,true,`${host} disabled Email`);
  assert.equal((await control('input-invalid')).invalid,true,`${host} Invalid Input`);
  assert.equal((await control('input-required')).required,true,`${host} required Input`);
  assert.equal((await control('form-name')).required,true,`${host} required form Name`);
  assert.equal((await control('form-phone')).type,'tel',`${host} form Phone`);
  assert.equal((await control('input-rtl-api-key')).direction,'rtl',`${host} Arabic editing direction`);

  if (!gpu) {
    for (const [id,label,description] of [
      ['input-demo-api-key','API Key','Your API key is encrypted'],
      ['input-group-url','Website URL'],
      ['input-button-group','Search'],
      ['input-required','Required Field','This field must be filled out.'],
    ]) {
      const metadata=await read(`(() => {
        const input=document.getElementById(${JSON.stringify(id)});
        const description=(input?.getAttribute('aria-describedby')||'').split(' ')
          .map(id=>document.getElementById(id)?.textContent.trim()).join(' ');
        return { label:input?.labels?.[0]?.textContent.trim(), description };
      })()`);
      assert.ok(metadata.label?.startsWith(label),`${host} ${label} labels the native editor`);
      if (description && host!=='reference') {
        assert.ok(metadata.description.includes(description),`${host} associates the ${label} help text`);
      }
    }
  }

  await click(await control('input-field-username'));
  await key('m',77);
  await waitFor(elements,all=>all.some(e=>e.kind==='input'&&e.text==='m'),'edits the Username input');
  await click(await control('input-group-url'));
  await key('g',71);
  await waitFor(elements,all=>all.some(e=>e.kind==='input'&&e.text==='g'),'edits within Input Group');
  await click(await control('input-demo-disabled'));
  assert.equal((await control('input-demo-disabled')).focused,false,`${host} disabled input cannot take focus`);

  if (host==='dom') {
    await read("document.getElementById('form-country').focus({preventScroll:true})");
    await key('c',67);
    assert.equal(await read("document.getElementById('form-country').value"),'ca');
  } else {
    const country=gpu ? await control('form-country') : await read(`
      document.getElementById('form-country')?.getBoundingClientRect().toJSON()
      ?? document.querySelector('[data-example=form] [role=combobox]')?.getBoundingClientRect().toJSON()`);
    await click(country);
    if (gpu) {
      await key('ArrowDown',40);
      await key('ArrowDown',40);
      await key('Enter',13);
      await waitFor(()=>control('form-country'),e=>e?.selected===2,'selects Canada');
    } else {
      const option=await waitFor(
        ()=>read("[...document.querySelectorAll('[role=option]')].find(e=>e.textContent.trim()==='Canada')?.getBoundingClientRect().toJSON()"),
        e=>!!e?.width,'opens the country choices',
      );
      await click(option);
      await waitFor(
        ()=>read("document.querySelector('[data-example=form] [data-slot=select-value]')?.textContent.trim()"),
        text=>text==='Canada','selects Canada',
      );
    }
  }

  await cdp.send('Page.enable');
  await cdp.send('Page.setInterceptFileChooserDialog',{enabled:true});
  let chooser;
  const unsubscribe = cdp.on('Page.fileChooserOpened', event => { chooser = event; });
  try {
    await click(await control('picture'));
    await waitFor(() => chooser, event => !!event, 'click opens the native file chooser');
  } finally { unsubscribe(); }
  assert.equal(chooser.mode, 'selectSingle', host + ' allows a single file');
  const {root}=await cdp.send('DOM.getDocument');
  const {nodeId}=await cdp.send('DOM.querySelector',{nodeId:root.nodeId,selector:'#picture[type=file]'});
  assert.ok(nodeId,`${host} exposes the native file chooser`);
  const {node} = await cdp.send('DOM.describeNode', {nodeId});
  assert.equal(chooser.backendNodeId, node.backendNodeId, host + ' opens the Picture chooser');
  await cdp.send('DOM.setFileInputFiles',{nodeId,files:[picture]});
  assert.equal(await read("document.getElementById('picture').files[0]?.name"),'picture.svg',
    `${host} accepts a browser-owned file selection`);
  console.log('Verified Input',host);
}

const directory = await mkdtemp(join(tmpdir(),'mikui-input-'));
const picture = join(directory,'picture.svg');
try {
  await writeFile(picture,'<svg xmlns="http://www.w3.org/2000/svg"/>');
  const requested=process.argv.slice(2);
  for (const [host,path] of Object.entries(hosts)) {
    if (requested.length && !requested.includes(host)) continue;
    if (process.env.VIEWER_HOST && host!==process.env.VIEWER_HOST) continue;
    const url=`http://127.0.0.1:${port}/${path}?component=input`;
    await withPage(url+'&lang=ar',cdp=>verify(cdp,host,picture));
    await withPage(url+'&lang=he&theme=dark',async cdp=>{
      await cdp.send('Emulation.setDeviceMetricsOverride',{width:360,height,deviceScaleFactor:1,mobile:false});
      await delay(160);
      const read=expression=>evaluate(cdp,expression,{awaitPromise:true});
      const hebrew=host==='gpu'
        ? await read("import('./pkg-canvas/shadcn_parity.js').then(m=>JSON.parse(m.debug_example_elements()).some(e=>e.text==='מפתח API'))")
        : await read("document.querySelector('[data-example=rtl]').textContent.includes('מפתח API')");
      assert.ok(hebrew,`${host} Hebrew Input in dark mode`);
    });
  }
} finally {
  closeServer();
  await rm(directory,{recursive:true});
}
