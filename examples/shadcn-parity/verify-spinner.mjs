// Check every Spinner's name, size, motion and the disabled controls around it.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {setTimeout as delay} from 'node:timers/promises';
import {closeServer, evaluate, port, withPage} from './measure-input-text.mjs';

const origin = 'http://127.0.0.1:' + port;
const rows = JSON.parse(readFileSync(new URL('./viewer-spinner-rows.json', import.meta.url)));
const height = rows.reduce((total, row) => total + row.height, 0) + 32;
const spinners = {demo: 1, custom: 1, size: 4, button: 3, badge: 3, 'input-group': 2, empty: 1, rtl: 1};

async function verifyDom(path, width, theme, language) {
  let sizes;
  const context = `${path} ${width}px ${theme} ${language ?? ''}`;
  await withPage(`${origin}/${path}?component=spinner&theme=${theme}${language ? '&lang=' + language : ''}`, async cdp => {
    await cdp.send('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 1, mobile: false});
    await delay(500);
    const read = expression => evaluate(cdp, expression, {awaitPromise: true});
    const found = await read(`(() => {
      const row = id => document.querySelector('.sample-id-' + id + ', [data-example=' + id + ']');
      const all = id => [...row(id).querySelectorAll('[role=status], [data-slot=spinner], svg.mikui-spinner, .mikui-spinner')]
        .filter((e, i, list) => !list.some(other => other !== e && other.contains(e)));
      return {
        dark: !!document.querySelector('html.dark, body.dark'),
        overflow: document.documentElement.scrollWidth - document.documentElement.clientWidth,
        counts: Object.fromEntries(${JSON.stringify(Object.keys(spinners))}.map(id => [id, all(id).length])),
        moving: ${JSON.stringify(Object.keys(spinners))}.every(id => all(id).every(e =>
          e.getAnimations({subtree: true}).some(a => a.playState === 'running'))),
        sizes: all('size').map(e => Math.round(parseFloat(getComputedStyle(e).width))),
        disabledButtons: [...row('button').querySelectorAll('button')].map(b => b.disabled || b.hasAttribute('data-disabled')),
        disabledFields: [...row('input-group').querySelectorAll('input, textarea')].map(e => e.disabled),
        side: (() => {
          const spinner = all('rtl')[0].getBoundingClientRect(), row0 = row('rtl').getBoundingClientRect();
          return spinner.x + spinner.width / 2 > row0.x + row0.width / 2 ? 'right' : 'left';
        })(),
      };
    })()`);
    assert.equal(found.dark, theme === 'dark', context);
    assert.equal(found.overflow, 0, context);
    // The reference Custom glyph carries no data-slot but keeps role=status.
    assert.deepEqual(found.counts, spinners, context);
    assert.equal(found.moving, true, context + ' motion');
    assert.deepEqual(found.disabledButtons, [true, true, true], context);
    assert.deepEqual(found.disabledFields, [true, true], context);
    assert.equal(found.side, language === 'en' ? 'left' : 'right', context + ' rtl');
    // The footer controls stay reachable by keyboard.
    for (const id of ['input-group', 'empty']) {
      assert.equal(await read(`(() => {const b = [...document.querySelector('.sample-id-${id}, [data-example=${id}]')
        .querySelectorAll('button')].at(-1); b.focus(); return document.activeElement === b})()`), id === 'input-group'
        ? await read(`![...document.querySelector('.sample-id-${id}, [data-example=${id}]').querySelectorAll('button')].at(-1).disabled`)
        : true, `${context} ${id} focus`);
    }
    sizes = found.sizes;
  });
  return sizes;
}

try {
  for (const width of [320, 840]) {
    for (const theme of ['light', 'dark']) {
      assert.deepEqual(await verifyDom('mikui.html', width, theme), await verifyDom('viewer-reference/index.html', width, theme));
    }
  }
  for (const path of ['mikui.html', 'viewer-reference/index.html']) {
    for (const language of ['en', 'he']) await verifyDom(path, 840, 'light', language);
  }
  for (const width of [320, 840]) {
    for (const theme of ['light', 'dark']) {
      await withPage(`${origin}/webgpu.html?component=spinner&theme=${theme}`, async cdp => {
        await cdp.send('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 1, mobile: false});
        await delay(500);
        const shot = async () => (await cdp.send('Page.captureScreenshot', {format: 'png'})).data;
        const first = await shot();
        await delay(270);
        assert.notEqual(await shot(), first, `webgpu ${width}px ${theme} motion`);
      });
    }
  }
  console.log('Verified Spinner');
} finally {
  closeServer();
}
