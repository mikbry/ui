// Exercise the real labels in the three hosts with trusted pointer and key events.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {setTimeout as delay} from 'node:timers/promises';
import {closeServer, evaluate, port, withPage} from './measure-input-text.mjs';

const hosts = {dom: 'mikui.html', reference: 'viewer-reference/index.html', gpu: 'webgpu.html'};
const rows = new Map();
let height = 0;
for (const row of JSON.parse(readFileSync(new URL('./viewer-label-rows.json', import.meta.url)))) {
  rows.set(row.id, {top: height, end: height + row.height});
  height += row.height;
}
const translations = {
  en: 'Accept terms and conditions',
  ar: 'قبول الشروط والأحكام',
  he: 'קבל תנאים והגבלות',
};
const cardName = 'checkout-7j9-card-name-43j';
const shipping = 'checkout-7j9-same-as-shipping-wgm';

async function verify(cdp, host, language) {
  const gpu = host === 'gpu';
  const read = expression => evaluate(cdp, expression, {awaitPromise: true});
  const canvas = name => read(`import('./pkg-canvas/shadcn_parity.js').then(m=>JSON.parse(m.${name}()))`);
  const context = `${host} ${language}`;

  async function until(probe, condition, message) {
    let result;
    for (let attempt = 0; attempt < 40; attempt++) {
      result = await probe();
      if (condition(result)) return result;
      await delay(50);
    }
    assert.fail(`${context} ${message}: ${JSON.stringify(result)}`);
  }

  // Base UI assigns htmlFor to a hidden native input. Its visible preceding
  // checkbox owns geometry, the accessible name and keyboard focus.
  const selector = id => host === 'reference'
    ? '[role="checkbox"]:has(+ input#' + id + '), input#' + id + ':not([aria-hidden])'
    : '#' + id;

  async function pair(row, id, text) {
    if (gpu) {
      const {top, end} = rows.get(row);
      const box = (await canvas('debug_example_controls')).find(entry => entry.id === id);
      const caption = (await canvas('debug_example_elements'))
        .find(entry => entry.kind === 'text' && entry.text === text && top <= entry.y && entry.y < end);
      return {box, caption};
    }
    return read(`(() => {
      const label = document.querySelector(${JSON.stringify('label[for="' + id + '"]')});
      const target = document.querySelector(${JSON.stringify(selector(id))});
      if (!label || !target) return {};
      return {
        caption: {...label.getBoundingClientRect().toJSON(), text: label.textContent.trim(), forId: label.htmlFor},
        box: {...target.getBoundingClientRect().toJSON(), value: target.value,
          checked: target.getAttribute('aria-checked') === 'true' || target.checked === true,
          focused: target === document.activeElement}
      };
    })()`);
  }

  async function click(rect) {
    assert.ok(rect?.width > 0 && rect.height > 0, context + ' clickable label');
    const x = rect.x + rect.width / 2;
    const y = rect.y + rect.height / 2;
    for (const type of ['mousePressed', 'mouseReleased']) {
      await cdp.send('Input.dispatchMouseEvent', {type, x, y, button: 'left', clickCount: 1});
    }
  }

  async function space() {
    for (const type of ['keyDown', 'keyUp']) {
      await cdp.send('Input.dispatchKeyEvent', {
        type, key: ' ', code: 'Space', windowsVirtualKeyCode: 32,
        text: type === 'keyDown' ? ' ' : undefined,
      });
    }
  }

  async function checkboxName(id, expected) {
    const {root} = await cdp.send('DOM.getDocument');
    const {nodeId} = await cdp.send('DOM.querySelector', {nodeId: root.nodeId, selector: selector(id)});
    const {nodes} = await cdp.send('Accessibility.getPartialAXTree', {nodeId, fetchRelatives: false});
    assert.equal(nodes.find(node => node.role?.value === 'checkbox')?.name?.value, expected, context);
  }

  const termsRows = [
    {row: 'demo', id: 'terms', text: translations.en, rtl: false},
    {row: 'rtl', id: 'terms-rtl', text: translations[language], rtl: language !== 'en'},
  ];
  for (const width of [840, 320]) {
    await cdp.send('Emulation.setDeviceMetricsOverride', {
      width, height: height + 24, deviceScaleFactor: 1, mobile: false,
    });
    await read('new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(done)))');
    for (const {row, id, text, rtl} of termsRows) {
      const {caption, box} = await until(
        () => pair(row, id, text), state => state.caption?.width > 0 && state.box?.width > 0, row + ' layout',
      );
      assert.equal(caption.text, text, context + ' caption');
      assert.equal(caption.x < box.x, rtl, context + ' inline order');
      assert.ok(caption.x >= -1 && caption.x + caption.width <= width + 1, context + ' caption fits');
      if (!gpu) assert.equal(caption.forId, id, context + ' native label association');
    }
  }

  for (const {row, id, text} of termsRows) {
    const initial = await pair(row, id, text);
    assert.equal(initial.box.checked, false, context + ' initial checkbox');
    await click(initial.caption);
    await until(() => pair(row, id, text), state => state.box.checked, row + ' click checks');
    if (!gpu) {
      await checkboxName(id, text);
      await read(`document.querySelector(${JSON.stringify(selector(id))}).focus()`);
    }
    await space();
    await until(() => pair(row, id, text), state => !state.box.checked, row + ' Space clears');
  }

  const shippingCaption = 'Same as shipping address';
  const shippingPair = () => pair('field', shipping, shippingCaption);
  const shippingInitial = await shippingPair();
  assert.equal(shippingInitial.box.checked, true);
  await click(shippingInitial.caption);
  await until(shippingPair, state => !state.box.checked, 'shared Field checkbox label');

  const namePair = () => pair('field', cardName, 'Name on Card');
  await click((await namePair()).caption);
  await until(namePair, state => state.box.focused, 'shared Field label focuses editor');
  for (const type of ['keyDown', 'keyUp']) {
    await cdp.send('Input.dispatchKeyEvent', {
      type, key: 'L', code: 'KeyL', windowsVirtualKeyCode: 76,
      text: type === 'keyDown' ? 'L' : undefined,
    });
  }
  const nameValue = async () => {
    if (!gpu) return (await namePair()).box.value;
    const field = (await namePair()).box;
    return (await canvas('debug_example_elements')).find(entry =>
      entry.kind === 'input' && entry.x === field.x && entry.y === field.y)?.text;
  };
  await until(nameValue, value => value === 'L', 'editing via the associated Field');
  // Select the letter, click its label and replace it. A caption press must
  // not start a drag in the editor or move its caret to the click coordinate.
  for (const type of ['keyDown', 'keyUp']) {
    await cdp.send('Input.dispatchKeyEvent', {
      type, key: 'ArrowLeft', code: 'ArrowLeft', modifiers: 8, windowsVirtualKeyCode: 37,
    });
  }
  await click((await namePair()).caption);
  for (const type of ['keyDown', 'keyUp']) {
    await cdp.send('Input.dispatchKeyEvent', {
      type, key: 'M', code: 'KeyM', windowsVirtualKeyCode: 77,
      text: type === 'keyDown' ? 'M' : undefined,
    });
  }
  await until(nameValue, value => value === 'M', 'label preserves editor selection');
}

try {
  const selected = process.argv.slice(2);
  for (const [host, path] of Object.entries(hosts)) {
    if (selected.length && !selected.includes(host)) continue;
    for (const language of Object.keys(translations)) {
      const params = new URLSearchParams({component: 'label', lang: language, theme: language === 'he' ? 'dark' : 'light'});
      await withPage(`http://127.0.0.1:${port}/${path}?${params}`, cdp => verify(cdp, host, language));
    }
    console.log('Verified Label', host);
  }
} finally {
  closeServer();
}
