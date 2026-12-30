import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { setTimeout as delay } from 'node:timers/promises';
import { closeServer, evaluate, port, withPage } from './measure-input-text.mjs';

const rows = JSON.parse(readFileSync(new URL('./viewer-input-otp-rows.json', import.meta.url)));
let height = 0;
const bounds = new Map(rows.map(({id, height: size}) => {
  const y = height;
  height += size;
  return [id, [y, height]];
}));
const hosts = {dom: 'mikui.html', gpu: 'webgpu.html', reference: 'viewer-reference/index.html'};

async function verify(cdp, host, language) {
  const gpu = host === 'gpu';
  const reference = host === 'reference';
  const read = expression => evaluate(cdp, expression, {awaitPromise: true});
  const wasm = name => read(`import('./pkg-canvas/shadcn_parity.js').then(m => JSON.parse(m.${name}()))`);
  const scope = id => JSON.stringify(`:is(.sample-id-${id},[data-example="${id}"])`);
  const inRow = (id, nodes) => {
    const [top, bottom] = bounds.get(id);
    return nodes.filter(node => node.y >= top && node.y < bottom);
  };
  async function controls(id) {
    if (gpu) {
      const row = inRow(id, await wasm('debug_example_controls'));
      const slots = row.filter(n => n.kind === 'input-otp-slot');
      const fields = row.filter(n => n.kind === 'input');
      const content = inRow(id, await wasm('debug_example_elements'));
      return { slots, count: fields.length, ...fields[0], value: content.find(n => n.kind === 'input')?.text,
        text: content.filter(n => n.kind === 'text').map(n => n.text).join(' ') };
    }
    return read(`(() => {
      const root = document.querySelector(${scope(id)});
      const inputs = root.querySelectorAll('input[autocomplete=one-time-code]');
      const field = inputs[0];
      const slots = [...root.querySelectorAll('[data-slot=input-otp-slot]')].map(e => ({
        ...e.getBoundingClientRect().toJSON(), active:e.dataset.active, invalid:e.getAttribute('aria-invalid')
      }));
      return {slots, count:inputs.length, value:field.value, disabled:field.disabled, required:field.required,
        invalid:slots.every(s => s.invalid === 'true'), focused:document.activeElement===field,
        selection:[field.selectionStart,field.selectionEnd].join(),
        text:root.textContent, autocomplete:field.autocomplete};
    })()`);
  }
  async function until(id, matches, what) {
    let state;
    for (let i=0; i<35; i++) {
      state = await controls(id);
      if (matches(state)) return;
      await delay(50);
    }
    assert.fail(`${host} ${id} ${what} ${JSON.stringify(state)}`);
  }
  async function click(id, index=0) {
    const {slots} = await controls(id);
    const {x,y,width,height} = index === 'label'
      ? gpu ? inRow(id, await wasm('debug_example_elements')).find(n => n.kind === 'text' && n.text === 'Digits Only')
        : await read(`document.querySelector(${scope(id)}).querySelector('label').getBoundingClientRect().toJSON()`)
      : index === 'divider'
        ? {...slots[1], x:slots[1].x + slots[1].width, width:slots[2].x - slots[1].x - slots[1].width}
        : slots[index];
    for (const type of ['mousePressed','mouseReleased']) {
      await cdp.send('Input.dispatchMouseEvent', {type, x:x+width/2, y:y+height/2, button:'left', clickCount:1});
    }
  }
  async function key(key, code, modifiers=0) {
    const printable = key.length === 1;
    for (const type of ['keyDown','keyUp']) {
      await cdp.send('Input.dispatchKeyEvent', {
        type, key, code: printable ? (/\d/.test(key) ? 'Digit'+key : 'Key'+key.toUpperCase()) : key,
        windowsVirtualKeyCode:code ?? key.toUpperCase().charCodeAt(0), modifiers,
        text: printable && type === 'keyDown' && !modifiers ? key : undefined,
      });
    }
  }
  const type = async value => { for(const ch of value) await key(ch); };
  const value = (id, expected) => until(id, state => state.value === expected, 'expected '+expected);
  for (const width of language === 'ar' ? [840, 320, 400] : [400]) {
    await cdp.send('Emulation.setDeviceMetricsOverride', {width,height:height+20,deviceScaleFactor:1,mobile:false});
    await read('new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))');
    await until('demo', state => Math.abs(state.slots[0]?.x + 96 - width / 2) < 4, 'centered after resize');
    for (const {id} of rows) {
      const state = await controls(id);
      assert.equal(state.count, 1, host+' '+id+' single editor');
      assert.equal(state.slots.length, id === 'four-digits' ? 4 : 6, host+' '+id+' slot count');
      assert.equal(state.disabled, id === 'disabled', host+' '+id+' disabled');
      assert.equal(state.required, id === 'form', host+' '+id+' required');
      assert.equal(state.invalid, id === 'invalid', host+' '+id+' invalid');
      if (!gpu) assert.equal(state.autocomplete, 'one-time-code', host+' '+id);
      const [first, last] = [state.slots[0],state.slots.at(-1)];
      assert.equal(first.x > last.x, id === 'rtl' && language !== 'en', host+' '+id+' logical order');
      if (id === 'rtl') assert.ok(state.text.includes({ar:'رمز التحقق',he:'קוד אימות',en:'Verification code'}[language]));
      for (const slot of state.slots) {
        assert.ok(slot.width >= 18 && slot.height >= 28, host+' '+id+' usable slot '+JSON.stringify(slot));
        // The pinned Form card is intrinsically 352px wide at this breakpoint.
        if (reference && width === 320 && id === 'form') continue;
        assert.ok(slot.x >= -1 && slot.x + slot.width <= width + 1, host+' '+id+' '+width+'px '+JSON.stringify(slot));
      }
    }
  }
  await value('rtl','123456');
  if (language !== 'ar') return;
  await value('demo','123456');
  await value('invalid','000000');
  await click('disabled');
  assert.equal((await controls('disabled')).focused, false);
  await value('disabled','123456');
  await click('pattern','label');
  await until('pattern',s => s.focused && s.slots[0].active === 'true','focus first slot');
  await type('A7');
  await value('pattern','7');
  await key('Tab',9);
  await until('separator',s => s.focused,'Tab');
  await click('separator','divider');
  await key('8');
  await value('separator','8');
  await key('Backspace',8);
  await value('separator','');
  await key('Tab',9);
  await until('controlled',s => s.focused,'Tab skips disabled');
  await type('123');
  await until('controlled',s => s.text.includes('You entered: 123'),'controlled text');
  await key('Backspace',8);
  await value('controlled','12');
  await click('four-digits');
  await type('1234');
  await value('four-digits','1234');
  // The reference selects the last digit of a full field, but only once the
  // browser reports the caret. A digit typed before that is refused, a later
  // one replaces the last.
  if (reference) await until('four-digits',s => s.selection === '3,4','last digit selected');
  await key('5');
  await value('four-digits',reference ? '1235' : '1234');
  await click('alphanumeric');
  await type('A2!b');
  await value('alphanumeric','A2b');
  await click('form');
  await type('123456');
  await value('form','123456');
  await click('rtl',2);
  await until('rtl',s => s.focused,'RTL focus');
  if (!reference) {
    await key('ArrowLeft',37);
    await key('ArrowLeft',37);
    await until('rtl',s => s.slots[4].active === 'true','visual left');
    await key('ArrowRight',39);
    await key('ArrowRight',39);
    await until('rtl',s => s.slots[2].active === 'true','visual right');
    await key('9');
    await value('rtl','129456');
  }
  await click('demo',1);
  if (!reference) {
    await key('Home',36);
    await key('9');
    await value('demo','123456');
    await click('demo',1);
    if (gpu) {
      await read(`Object.defineProperty(navigator.clipboard,'readText',{configurable:true,value:async ()=>'89'})`);
      await key('v',86,process.platform === 'darwin' ? 4 : 2);
    } else {
      await cdp.send('Input.insertText',{text:'89'});
    }
    await value('demo','183456');
  }
  await click('separator');
  if (gpu) {
    // Exercise the real asynchronous platform paste route without reading the system clipboard.
    await read(`Object.defineProperty(navigator.clipboard,'readText',{value:async ()=>'71\\r\\n5203'})`);
    await key('v',86,process.platform === 'darwin' ? 4 : 2);
  } else {
    await cdp.send('Input.insertText',{text:'715203'});
  }
  await value('separator','715203');
}
try {
  const requested = process.argv.slice(2);
  for (const [host,path] of Object.entries(hosts)) {
    if (requested.length && !requested.includes(host)) continue;
    for (const [lang,theme] of [['ar','light'],['he','dark'],['en','light']]) {
      await withPage(`http://127.0.0.1:${port}/${path}?component=input-otp&lang=${lang}&theme=${theme}`,
        cdp => verify(cdp,host,lang));
    }
    console.log('Verified Input OTP '+host);
  }
} finally { closeServer(); }
