// A real pointer over disabled Buttons, and pressed on them, in the DOM: their
// look stays that of rest, which `measured/verify.mjs button` compares with the
// reference. A disabled Button keeps `pointer-events: auto`, so it matches
// `:hover`.
import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';
import { closeServer, evaluate, port, withPage } from './measure-input-text.mjs';

const VARIANTS = ['default', 'outline', 'secondary', 'ghost', 'destructive', 'link'];
const PROPERTIES = ['background-color', 'background-image', 'border-top-color', 'border-right-color',
  'border-bottom-color', 'border-left-color', 'color', 'box-shadow', 'text-decoration-line', 'transform', 'translate', 'opacity'];

const faults = [];
let compared = 0;

async function open(query, ready, then) {
  await withPage(`http://127.0.0.1:${port}/mikui.html?${query}`, async cdp => {
    await cdp.send('Emulation.setDeviceMetricsOverride', { width: 1280, height: 900, deviceScaleFactor: 1, mobile: false });
    for (const end = Date.now() + 90000; !(await evaluate(cdp, `!!document.querySelector('${ready}')`).catch(() => false)); await delay(100)) {
      if (Date.now() > end) throw new Error(`${query}: not ready`);
    }
    await evaluate(cdp, `(async () => {
      const still = document.createElement('style');
      still.textContent = '*, *::before, *::after { transition: none !important; animation: none !important; }';
      document.head.append(still);
      await document.fonts.ready;
      await new Promise(done => setTimeout(done, 500));
    })()`, { awaitPromise: true });
    assert.ok(await evaluate(cdp, `matchMedia('(hover: hover)').matches`), 'the browser has no hover');
    await then(cdp);
  }, { coldStart: true });
}

const mouse = (cdp, type, point, extra) => cdp.send('Input.dispatchMouseEvent', { type, ...point, ...extra });
const away = { x: 1, y: 1 };

// The look of the Button that `find` gives, at rest, under the pointer and pressed.
async function looks(cdp, find) {
  await mouse(cdp, 'mouseMoved', away);
  const point = await evaluate(cdp, `(() => {
    const button = ${find};
    button.scrollIntoView({ block: 'center', inline: 'center' });
    const { x, y, width, height } = button.getBoundingClientRect();
    return { x: x + width / 2, y: y + height / 2 };
  })()`);
  const read = () => evaluate(cdp, `(() => {
    const button = ${find};
    const style = getComputedStyle(button);
    return {
      look: ${JSON.stringify(PROPERTIES)}.map(property => style.getPropertyValue(property)),
      hover: button.matches(':hover'),
      hit: button.contains(document.elementFromPoint(${point.x}, ${point.y})),
    };
  })()`);
  const rest = await read();
  await mouse(cdp, 'mouseMoved', point);
  const hover = await read();
  await mouse(cdp, 'mousePressed', point, { button: 'left', buttons: 1, clickCount: 1 });
  const pressed = await read();
  // Released elsewhere: no click.
  await mouse(cdp, 'mouseMoved', away, { button: 'left', buttons: 1 });
  await mouse(cdp, 'mouseReleased', away, { button: 'left', clickCount: 1 });
  return { rest, hover, pressed };
}

function changed(from, to) {
  return PROPERTIES.flatMap((property, i) => from.look[i] === to.look[i] ? [] : [`${property} ${from.look[i]} -> ${to.look[i]}`]);
}

async function still(cdp, at, find) {
  const found = await looks(cdp, find);
  assert.ok(!found.rest.hover && found.hover.hover && found.hover.hit, `${at}: the pointer is not on it`);
  for (const state of ['hover', 'pressed']) {
    compared++;
    const differs = changed(found.rest, found[state]);
    if (differs.length) faults.push(`${at} ${state}: ${differs.join('; ')}`);
  }
}

// An enabled Button answers, or the pointer of this check drives nothing.
async function answers(cdp, at, find) {
  const found = await looks(cdp, find);
  for (const state of ['hover', 'pressed']) assert.ok(changed(found.rest, found[state]).length, `${at}: no ${state} look`);
}

const specimen = (variant, flags) => `document.querySelector('[data-specimen-variant="${variant}"]${Object.entries(flags)
  .map(([name, value]) => `[data-specimen-${name}="${value}"]`).join('')} button')`;

try {
  for (const theme of ['light', 'dark']) {
    await open(`component=button-specimens&specimens=data-specimen-variant&theme=${theme}`, '[data-specimen-variant] button', async cdp => {
      for (const variant of VARIANTS) {
        const off = { invalid: false, popup: false, expanded: false };
        await answers(cdp, `${theme} ${variant} enabled`, specimen(variant, { disabled: false, ...off }));
        for (const invalid of [false, true]) {
          for (const popup of [false, true]) {
            for (const expanded of [false, true]) {
              const flags = { disabled: true, invalid, popup, expanded };
              await still(cdp, `${theme} ${variant} disabled invalid=${invalid} popup=${popup} expanded=${expanded}`, specimen(variant, flags));
            }
          }
        }
      }
    });
    await open(`component=input-group&theme=${theme}`, '.input-group > div > button.btn-ghost', async cdp => {
      const find = `document.querySelector('.input-group > div > button.btn-ghost')`;
      // As the renderer marks a disabled action.
      await evaluate(cdp, `for (const [name, value] of [['disabled', ''], ['aria-disabled', 'true']]) ${find}.setAttribute(name, value)`);
      await still(cdp, `${theme} Input Group action`, find);
    });
  }
} finally {
  closeServer();
}
console.log(faults.join('\n'));
console.log(`Disabled Buttons under a pointer: ${compared} looks compared, ${faults.length} faults.`);
process.exitCode = faults.length ? 1 : 0;
