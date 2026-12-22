import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { setTimeout as delay } from 'node:timers/promises';
import { closeServer, evaluate, port, withPage } from './measure-input-text.mjs';

const rows = JSON.parse(await readFile(new URL('./viewer-code-block-rows.json', import.meta.url), 'utf8'));
const origin = `http://127.0.0.1:${port}`;

const sample = id => `document.querySelector('[data-example="${id}"]')`;
const click = (id, name) => `[...${sample(id)}.querySelectorAll('button')].find(button =>
  (button.getAttribute('aria-label') ?? button.textContent.trim()) === ${JSON.stringify(name)}
).click()`;

async function until(cdp, expression) {
  for (let attempt = 0; attempt < 50; attempt++) {
    if (await evaluate(cdp, expression, { awaitPromise: true })) return;
    await delay(50);
  }
  assert.ok(await evaluate(cdp, expression, { awaitPromise: true }), expression);
}

try {
  await withPage(`${origin}/viewer-reference/index.html?component=code-block&theme=dark`, async cdp => {
    await cdp.send('Browser.grantPermissions', {
      origin, permissions: ['clipboardReadWrite', 'clipboardSanitizedWrite'],
    });
    for (const width of [320, 700]) {
      await cdp.send('Emulation.setDeviceMetricsOverride', {
        width, height: 820, deviceScaleFactor: 1, mobile: false,
      });
      await until(cdp, `${sample('demo')}.querySelector('[style*="--shiki-dark"]') !== null`);
      const measured = await evaluate(cdp, `[...document.querySelectorAll('[data-example]')].map(section => ({
        id: section.dataset.example,
        height: section.clientHeight,
        content: section.firstElementChild.getBoundingClientRect().bottom - section.getBoundingClientRect().top,
        hasCode: !!section.querySelector('[data-slot=code-block-content]'),
      }))`);
      assert.deepEqual(measured.map(row => ({ id: row.id, height: row.height })), rows.map(({ id, height }) => ({ id, height })));
      for (const row of measured) {
        assert.ok(row.hasCode && row.content <= row.height + 1, `${width}px ${row.id}`);
      }
      assert.equal(await evaluate(cdp, 'document.documentElement.scrollWidth'), width);
    }

    await evaluate(cdp, click('demo', 'Copy'));
    await until(cdp, `${sample('demo')}.querySelector('button[aria-label="Copied"]') !== null`);
    const clipboard = await evaluate(cdp, 'navigator.clipboard.readText()', { awaitPromise: true });
    assert.match(clipboard, /^import \{ streamText \} from "ai"/);

    await evaluate(cdp, click('demo', 'Wrap lines'));
    assert.equal(await evaluate(cdp, `${sample('demo')}.querySelector('button[aria-label="Wrap lines"]').getAttribute('aria-pressed')`), 'true');
    const content = id => `${sample(id)}.querySelector('[data-slot=code-block-content]')`;
    const initialHeight = await evaluate(cdp, `${content('show-more')}.clientHeight`);
    await evaluate(cdp, click('show-more', 'Show more'));
    await until(cdp, `${content('show-more')}.clientHeight > ${initialHeight} + 300`);
    await evaluate(cdp, click('show-more', 'Show less'));
    await until(cdp, `${content('show-more')}.clientHeight === ${initialHeight}`);
    await evaluate(cdp, click('show-more-scroll', 'Show more'));
    await until(cdp, `getComputedStyle(${content('show-more-scroll')}).overflowY === 'auto'`);

    await evaluate(cdp, `${sample('tabs')}.querySelectorAll('[role=tab]')[1].click()`);
    await until(cdp, `${sample('tabs')}.querySelectorAll('[role=tab]')[1].getAttribute('aria-selected') === 'true'`);
    await evaluate(cdp, click('markdown', 'Replay'));
    await until(cdp, `${sample('markdown')}.querySelector('button')?.textContent.trim() !== 'Replay'`);
    await until(cdp, `[...${sample('markdown')}.querySelectorAll('button')].some(button => button.textContent.trim() === 'Replay')`);
    assert.deepEqual(await evaluate(cdp, `performance.getEntriesByType('resource').filter(entry => new URL(entry.name).origin !== location.origin).map(entry => entry.name)`), []);
    console.log('Verified all 25 pinned Code Block examples and interactions');
  });
} finally {
  closeServer();
}
