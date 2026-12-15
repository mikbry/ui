import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';

export async function checkTypography({ evaluate, send, origin }) {
  const size = width => send('Emulation.setDeviceMetricsOverride', {
    width, height: 800, deviceScaleFactor: 1, mobile: false,
  });
  const key = async key => {
    const args = { key, code: key, windowsVirtualKeyCode: key === 'Tab' ? 9 : 13 };
    await send('Input.dispatchKeyEvent', { type: 'keyDown', ...args, text: key === 'Enter' ? '\r' : '' });
    await send('Input.dispatchKeyEvent', { type: 'keyUp', ...args });
  };
  await size(1024);
  const navigation = await send('Page.navigate', { url: origin });
  assert(!navigation.errorText);
  const entry = `document.querySelector('#navigation-menu-example a[href="#typography-preview"]')`;
  const deadline = Date.now() + 10000;
  while (!await evaluate(`!!${entry}`)) {
    assert(Date.now() < deadline, 'Typography listed under Components');
    await delay(50);
  }
  await evaluate(`window.entry = ${entry};
    window.article = document.querySelector(entry.hash);
    window.trusted = false;
    entry.addEventListener('click', event => { window.trusted = event.isTrusted; });
    entry.closest('.mikui-navigation-item').querySelector('button').focus()`);
  assert.equal(await evaluate('document.activeElement.textContent.trim()'), 'Components');
  await key('Enter');
  for (let i = 0; i < 10 && !await evaluate('document.activeElement === entry'); i++) await key('Tab');
  assert(await evaluate('document.activeElement === entry'));
  await key('Enter');
  assert(await evaluate('trusted && location.hash === entry.hash && document.activeElement === article'));

  const titles = ['Taxing Laughter: The Joke Tax Chronicles', 'The People of the Kingdom',
    'The Joke Tax', 'People stopped telling jokes'];
  assert.deepEqual(await evaluate(`[...article.querySelectorAll('h1,h2,h3,h4')].map(h => h.textContent)`), titles);
  assert.deepEqual(await evaluate(`[...article.querySelectorAll('h1,h2,h3,h4,strong,blockquote,table,li,code,small')]
    .map(e => e.localName)`), ['h1','h2','h3','h4','strong','blockquote','table','li','li','li','code','small']);
  assert(await evaluate(`article.querySelector('blockquote em').textContent.includes('After all') &&
    article.querySelectorAll('ul > li').length === 3 &&
    article.querySelectorAll('thead th[scope=col]').length === 2 &&
    article.querySelectorAll('tbody td').length === 6 &&
    article.querySelector('code').textContent === '@radix-ui/react-alert-dialog' &&
    article.querySelector('small').textContent === 'Email address' &&
    !article.querySelector('label,button,input,[tabindex="0"]')`));
  const { nodes } = await send('Accessibility.getFullAXTree');
  for (const [index, title] of titles.entries()) {
    const heading = nodes.find(n => n.role.value === 'heading' && n.name.value === title);
    assert.equal(heading?.properties.find(p => p.name === 'level')?.value.value, index + 1);
  }
  for (const width of [1024, 360]) {
    await size(width);
    await evaluate('document.fonts.ready.then(() => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r))))');
    const measurements = await evaluate(`(() => {
      const blocks = [...article.children];
      return {
        sizes: [...article.querySelectorAll('h1,h2,h3,h4')].map(e => parseFloat(getComputedStyle(e).fontSize)),
        samples: ['code', 'p.text-xl', 'p.text-lg', 'small', 'p.text-sm'].map(selector =>
          parseFloat(getComputedStyle(article.querySelector(selector)).fontSize)),
        muted: getComputedStyle(article.querySelector('p.text-sm')).color !== getComputedStyle(article).color,
        overflow: [...article.querySelectorAll('*'), article].filter(e => e.clientWidth &&
          (e.scrollWidth > e.clientWidth + 1 || e.getBoundingClientRect().right > innerWidth + 1)).map(e => e.outerHTML.slice(0, 100)),
        ordered: blocks.every((e, i) => e.offsetHeight > 0 && (!i ||
          blocks[i-1].getBoundingClientRect().bottom <= e.getBoundingClientRect().top)),
      };
    })()`);
    assert.deepEqual(measurements.overflow, [], `overflow at ${width}: ${measurements.overflow}`);
    assert.deepEqual(measurements.sizes, [36, 30, 24, 20]);
    assert.deepEqual(measurements.samples, [14, 20, 18, 14, 14]);
    assert(measurements.muted);
    assert(measurements.ordered);
  }
  await key('Tab');
  assert(await evaluate('!article.contains(document.activeElement)'));
}
