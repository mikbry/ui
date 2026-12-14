// Run with node examples/dialog-dom/check.mjs --chart.
import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';
import { writeFile } from 'node:fs/promises';

export async function checkChart({ evaluate, send, origin }) {
  const size = width => send('Emulation.setDeviceMetricsOverride', {
    width, height: 680, deviceScaleFactor: 1, mobile: false,
  });
  const key = async key => {
    const windowsVirtualKeyCode = { Tab: 9, Enter: 13, ArrowRight: 39, End: 35, Home: 36 }[key];
    for (const type of ['keyDown', 'keyUp']) {
      await send('Input.dispatchKeyEvent', { type, key, code: key, windowsVirtualKeyCode, text: key === 'Enter' ? '\r' : '' });
    }
  };
  await size(900);
  await send('Page.navigate', { url: origin });
  const deadline = Date.now() + 15000;
  while (!await evaluate('document.querySelectorAll("[data-slot=chart]").length === 4')) {
    assert(Date.now() < deadline, 'charts mounted');
    await delay(50);
  }
  await evaluate(`
    window.charts = [...document.querySelectorAll('[data-slot=chart]')];
    window.readout = i => charts[i].querySelector('output').textContent;
    const link = document.querySelector('#navigation-menu-example a[href="#chart-preview"]');
    link.closest('.mikui-navigation-item').querySelector('button').focus();
  `);
  for (const action of ['Enter', 'Tab', 'Tab', 'Tab', 'Enter', 'Tab']) await key(action);
  assert(await evaluate('location.hash === "#chart-preview" && document.activeElement === charts[0]'), 'grouped navigation and Tab');
  assert.equal(await evaluate('readout(0)'), 'January  Desktop 186  Mobile 80');
  await key('ArrowRight');
  assert.equal(await evaluate('readout(0)'), 'February  Desktop 305  Mobile 200');
  assert.deepEqual(await evaluate(`charts.map(el => el.querySelectorAll('g[data-series]').length)`), [2, 1, 2, 1]);
  assert.equal(await evaluate('charts[2].querySelectorAll("polyline").length'), 2);
  assert.equal(await evaluate('charts[3].querySelectorAll("polygon").length'), 1);
  assert.deepEqual(await evaluate(`[...document.querySelectorAll('#chart-preview table')].map(t =>
    [t.querySelectorAll('th[scope=row]').length,t.querySelectorAll('th[scope=col]').length])`), [[6, 3], [6, 2], [6, 3], [6, 2]]);
  const { nodes } = await send('Accessibility.getFullAXTree');
  assert(nodes.some(n => n.name?.value === 'Bar Chart - Multiple' && n.role.value === 'group'));
  assert.deepEqual(await evaluate(`[...charts[0].querySelectorAll('g[data-series]')].map((group, i) => {
    const label = charts[0].querySelector('[data-slot=chart-legend]').children[i];
    return [group.dataset.series, label.textContent, getComputedStyle(label).borderLeftColor === getComputedStyle(group).fill];
  })`), [['desktop', 'Desktop', true], ['mobile', 'Mobile', true]]);
  assert(await evaluate(`[...document.querySelectorAll('#chart-preview tbody')][1].rows[2].innerText.includes('-207')`));
  await size(320);
  assert(await evaluate('document.activeElement === charts[0] && charts.every(c => c.getBoundingClientRect().right <= 320)'),'resize preserves focus and fits');
  await key('End');
  assert.equal(await evaluate('readout(0)'), 'June  Desktop 214  Mobile 140');
  await key('Tab');
  assert(await evaluate('document.activeElement === charts[1]'));
  const position = await evaluate(`(() => {
    const svg = charts[1].querySelector('svg');
    svg.scrollIntoView({block:'center',behavior:'instant'});
    const rect = svg.getBoundingClientRect();
    const bars = svg.querySelectorAll('g rect');
    const baseline = bars[0].y.baseVal.value + bars[0].height.baseVal.value;
    return { x:rect.left+rect.width*2.5/6,y:rect.top+rect.height*0.6,
      delta:bars[2].y.baseVal.value-baseline, ratio:bars[2].height.baseVal.value/bars[0].height.baseVal.value };
  })()`);
  assert(Math.abs(position.delta) < 0.001 && Math.abs(position.ratio-207/186) < 0.001);
  await send('Input.dispatchMouseEvent', {type:'mouseMoved',x:position.x,y:position.y});
  assert.equal(await evaluate('readout(1)'), 'March  Visitors -207');
  assert.equal(await evaluate('readout(0)'), 'June  Desktop 214  Mobile 140');
  if (process.env.CHART_SCREENSHOT) {
    const { data } = await send('Page.captureScreenshot', { format:'png' });
    await writeFile(process.env.CHART_SCREENSHOT, Buffer.from(data, 'base64'));
  }
  // Move onto the first plot without stealing focus. A click then moves
  // focus and selection together, even after the viewport change.
  const point = await evaluate(`(() => {
    const svg = charts[0].querySelector('svg');
    svg.scrollIntoView({ block: 'center', behavior: 'instant' });
    const rect = svg.getBoundingClientRect();
    return { x: rect.left + rect.width * 4.5 / 6, y: rect.top + rect.height / 2 };
  })()`);
  await send('Input.dispatchMouseEvent', { type: 'mouseMoved', ...point });
  assert(await evaluate('document.activeElement === charts[1]'));
  assert.equal(await evaluate('readout(0)'), 'May  Desktop 209  Mobile 130');
  for (const type of ['mousePressed', 'mouseReleased']) {
    await send('Input.dispatchMouseEvent', { type, ...point, button: 'left', clickCount: 1 });
  }
  assert(await evaluate('document.activeElement === charts[0]'));
  await key('Tab');
  await key('Home');
  assert.equal(await evaluate('readout(1)'), 'January  Visitors 186');
}
