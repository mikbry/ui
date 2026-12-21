import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';
import { closeServer, evaluate, port, withPage } from './measure-input-text.mjs';

const hosts = { dom: 'mikui.html', reference: 'viewer-reference/index.html', gpu: 'webgpu.html' };
const normalize = text => (text ?? '').replace(/\s+/g, ' ').trim();
const physical = [
  ['Left', 'left'], ['Top', 'top'], ['Bottom', 'bottom'], ['Right', 'right'],
];
const rtl = [
  ['يسار', 'left'], ['أعلى', 'top'], ['أسفل', 'bottom'], ['يمين', 'right'],
  ['بداية السطر', 'right'], ['نهاية السطر', 'left'],
];
const profile = ['@nextjs', 'The React Framework – created and maintained by @vercel.', 'Joined December 2021'];

function assertSide(panel, trigger, side, label) {
  const places = {
    left: panel.x + panel.width <= trigger.x + 1,
    top: panel.y + panel.height <= trigger.y + 1,
    bottom: panel.y >= trigger.y + trigger.height - 1,
    right: panel.x >= trigger.x + trigger.width - 1,
  };
  assert.ok(places[side], `${label} opens ${side}: ${JSON.stringify({ trigger, panel })}`);
}

async function verify(cdp, host) {
  const read = expression => evaluate(cdp, expression, { awaitPromise: true });
  const state = host === 'gpu'
    ? () => read(`import('./pkg-canvas/shadcn_parity.js').then(m => {
      const {x,y} = document.querySelector('canvas').getBoundingClientRect();
      const convert = r => ({...r,x:r.x+x,y:r.y+y});
      const elements = JSON.parse(m.debug_example_elements()).map(convert);
      const triggers = elements.filter(el => el.kind === 'button');
      const {layers,openLayers} = JSON.parse(m.debug_anchored_overlays());
      const panels = layers.map(convert);
      const previews = panels.map(panel => ({
        ...panel,
        text: elements.filter(el => el.kind === 'text'
          && el.x+el.width/2>=panel.x && el.x+el.width/2<=panel.x+panel.width
          && el.y+el.height/2>=panel.y && el.y+el.height/2<=panel.y+panel.height)
          .map(el => el.text).join(' '),
      }));
      return {triggers, previews, openLayers};
    })`)
    : () => read(`(() => {
      const elements = selector => [...document.querySelectorAll(selector)].filter(el => {
        const r = el.getBoundingClientRect();
        return r.width > 0 && r.height > 0
          && !el.closest('[hidden],[data-ending-style]')
          && getComputedStyle(el).visibility !== 'hidden';
      });
      const describe = el => ({...el.getBoundingClientRect().toJSON(),text:el.textContent});
      const triggers = elements('[data-slot=hover-card-trigger]').map(describe);
      const previews = elements('[data-slot=hover-card-content]').map(el => ({
        ...${host === 'reference' ? 'el.parentElement' : 'el'}.getBoundingClientRect().toJSON(),
        text:el.textContent,
      }));
      return {triggers, previews, openLayers:previews.length};
    })()`);

  async function waitFor(match, label) {
    let current;
    for (let i=0; i<36; i++) {
      current = await state();
      if (match(current)) return current;
      await delay(50);
    }
    assert.fail(`${host} ${label}: ${JSON.stringify(current)}`);
  }
  async function resize(width, height=1520) {
    await cdp.send('Emulation.setDeviceMetricsOverride', {width,height,deviceScaleFactor:1,mobile:false});
    await delay(140);
  }
  const noPreview = () => waitFor(s => s.openLayers===0 && s.previews.length===0, 'closes the preview');
  const preview = async contents => (await waitFor(
    s => s.previews.length===1 && contents.every(text => normalize(s.previews[0].text).includes(text)),
    `shows ${contents.join(', ')}`,
  )).previews[0];
  const trigger = async (label, index=0) => {
    const matches = s => s.triggers
      .filter(el => normalize(el.text).toLowerCase()===normalize(label).toLowerCase())
      .sort((a,b) => a.y-b.y);
    return matches(await waitFor(s => matches(s).length>index, `has the ${label} trigger`))[index];
  };
  const move = (x,y) => cdp.send('Input.dispatchMouseEvent',{type:'mouseMoved',x,y});
  const hover = rect => move(rect.x+rect.width/2,rect.y+rect.height/2);
  const leave = async () => {
    await move(2,2);
    await noPreview();
  };
  async function key(key, windowsVirtualKeyCode) {
    for (const type of ['keyDown','keyUp']) {
      await cdp.send('Input.dispatchKeyEvent',{type,key,code:key,windowsVirtualKeyCode});
    }
  }

  await resize(1120);
  const demo = await trigger('Hover Here');
  const basic = await trigger('Hover Here',1);
  assert.ok(demo.y<basic.y, `${host} renders both profile examples`);
  await noPreview();

  await hover(demo);
  await preview(profile);
  if (host !== 'gpu') {
    assert.equal(await read("document.activeElement?.matches('[data-slot=hover-card-content]')"),
      false, `${host} a pointer preview does not take focus`);
  }
  await leave();
  await hover(basic);
  const panel = await preview(profile);
  assertSide(panel,basic,'bottom',`${host} Basic`);
  await move(basic.x+basic.width/2,(basic.y+basic.height+panel.y)/2);
  await delay(35);
  assert.equal((await state()).previews.length,1,`${host} keeps the preview open across its anchor gap`);
  await hover(panel);
  await delay(160);
  await preview(profile);
  await leave();

  await key('Tab',9);
  assertSide(await preview(profile),demo,'bottom',`${host} keyboard focus`);
  if (host !== 'gpu') {
    assert.equal(await read("document.activeElement?.textContent"), 'Hover Here',
      `${host} focus stays on the Hover Card trigger`);
  }
  await key('Escape',27);
  await noPreview();
  await read('document.activeElement.blur()');
  // Allow the reference exit transition to unmount before re-entering.
  if (host === 'reference') {
    for (let attempt=0; attempt<40; attempt++) {
      if (!await read("document.querySelector('[data-slot=hover-card-content]') !== null")) break;
      await delay(25);
    }
    assert.equal(await read("document.querySelector('[data-slot=hover-card-content]') === null"),true);
  }
  // A new hover after keyboard dismissal and blur must re-arm the same trigger.
  await hover(demo);
  await preview(profile);
  await leave();

  for (const [label, side] of physical) {
    const anchor = await trigger(label);
    const start = performance.now();
    await hover(anchor);
    const immediate = await state();
    if (performance.now()-start < 80) {
      assert.equal(immediate.previews.length,0,`${host} honors the Sides hover delay`);
    }
    const placed = await preview(['Hover Card', `the ${side} side of the trigger.`]);
    assertSide(placed,anchor,side,`${host} ${label}`);
    await leave();
  }

  for (const [label, side] of rtl) {
    const anchor = await trigger(label);
    await hover(anchor);
    const placed = await preview(['سماعات لاسلكية','٩٩.٩٩ $']);
    assertSide(placed,anchor,side,`${host} Arabic ${label}`);
    await key('Escape',27);
    await noPreview();
    await leave();
  }

  await resize(360);
  for (const [label, contents] of [
    ['Left',['Hover Card','the left side of the trigger.']],
    ['بداية السطر',['سماعات لاسلكية']],
  ]) {
    await hover(await trigger(label));
    const narrow = await preview(contents);
    assert.ok(narrow.x>=-1 && narrow.x+narrow.width<=361,
      `${host} ${label} fits the narrow viewport: ${JSON.stringify(narrow)}`);
    await leave();
  }
  console.log('Verified Hover Card', host);
}

try {
  const requested = process.argv.slice(2);
  for (const [host,path] of Object.entries(hosts)) {
    if (requested.length && !requested.includes(host)) continue;
    if (process.env.VIEWER_HOST && host!==process.env.VIEWER_HOST) continue;
    await withPage(`http://127.0.0.1:${port}/${path}?component=hover-card&lang=ar`, cdp => verify(cdp,host));
  }
} finally {
  closeServer();
}
