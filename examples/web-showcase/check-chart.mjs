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
    window.link = document.querySelector('#navigation-menu-example a[href="#chart-preview"]');
    link.closest('.mikui-navigation-item').querySelector('button').focus();
  `);
  await key('Enter');
  for (let i = 0; i < 10 && !await evaluate('document.activeElement === link'); i++) await key('Tab');
  assert(await evaluate('document.activeElement === link'));
  await key('Enter');
  await key('Tab');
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
  const months = ['January', 'February', 'March', 'April', 'May', 'June'];
  const desktop = [186, 305, 237, 73, 209, 214];
  const mobile = [80, 200, 120, 190, 130, 140];
  const visitors = [186, 205, -207, 173, -209, 214];
  const rows = (...columns) => months.map((month, i) => [month, ...columns.map(c => String(c[i]))]);
  assert.deepEqual(await evaluate(`[...document.querySelectorAll('#chart-preview tbody')].map(body =>
    [...body.rows].map(row => [...row.cells].map(cell => cell.textContent.trim())))`),
    [rows(desktop, mobile), rows(visitors), rows(desktop, mobile), rows(desktop)]);
  assert.deepEqual(await evaluate(`(() => {
    const palette = [...charts[0].querySelectorAll('g[data-series]')].map(g => getComputedStyle(g).fill);
    return [...charts[1].querySelectorAll('g rect')].map(bar => palette.indexOf(getComputedStyle(bar).fill));
  })()`), [0, 0, 1, 0, 1, 0]);
  await size(320);
  assert(await evaluate('document.activeElement === charts[0] && charts.every(c => c.getBoundingClientRect().right <= 320)'),'resize preserves focus and fits');
  await key('End');
  assert.equal(await evaluate('readout(0)'), 'June  Desktop 214  Mobile 140');
  await key('Tab');
  assert(await evaluate('document.activeElement === charts[1]'));
  // Let Chrome commit the scroll before dispatching pointer input. Layout
  // can already report the new box while hit testing uses the old frame.
  const centerPlot = i => evaluate(`new Promise(resolve => {
    charts[${i}].querySelector('svg').scrollIntoView({ block: 'center', behavior: 'instant' });
    requestAnimationFrame(() => requestAnimationFrame(() => resolve(true)));
  })`);
  await centerPlot(1);
  const position = await evaluate(`(() => {
    const svg = charts[1].querySelector('svg');
    const rect = svg.getBoundingClientRect();
    const bars = svg.querySelectorAll('g rect');
    const baseline = bars[0].y.baseVal.value + bars[0].height.baseVal.value;
    return { x:rect.left+rect.width*2.5/6,y:rect.top+rect.height*0.6,
      delta:bars[2].y.baseVal.value-baseline, ratio:bars[2].height.baseVal.value/bars[0].height.baseVal.value };
  })()`);
  assert(Math.abs(position.delta) < 0.001 && Math.abs(position.ratio-207/186) < 0.001);
  await send('Input.dispatchMouseEvent', {type:'mouseMoved',x:position.x,y:position.y});
  assert.equal(await evaluate('readout(1)'), 'March  Visitors -207');
  assert(await evaluate(`getComputedStyle(charts[1].querySelector('[data-slot=chart-legend] span')).borderLeftColor ===
    getComputedStyle(charts[1].querySelectorAll('g rect')[2]).fill`));
  assert.equal(await evaluate('readout(0)'), 'June  Desktop 214  Mobile 140');
  if (process.env.CHART_SCREENSHOT) {
    const { data } = await send('Page.captureScreenshot', { format:'png' });
    await writeFile(process.env.CHART_SCREENSHOT, Buffer.from(data, 'base64'));
  }
  // Move onto the first plot without stealing focus. A click then moves
  // focus and selection together, even after the viewport change.
  await centerPlot(0);
  const point = await evaluate(`(() => {
    const svg = charts[0].querySelector('svg');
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
  for (const i of [2, 3]) {
    await key('Tab');
    await key('ArrowRight');
    assert.equal(await evaluate(`readout(${i})`), i === 2 ? 'February  Desktop 305  Mobile 200' : 'February  Desktop 305');
    assert(await evaluate(`[...charts[${i}].querySelectorAll('g[data-series]')].every(g => {
      const points = g.querySelector('polyline').points;
      const dot = g.querySelector('circle');
      const feb = points.getItem((points.length - 1) / 5);
      return points.length > 6 && Math.abs(feb.x - 160) < 0.001 &&
        dot.cx.baseVal.value === feb.x && dot.cy.baseVal.value === feb.y;
    })`), 'active marker follows the authored sample on the interpolated curve');
  }

  // Exercise inherited direction inside the actual DirectionProvider, leaving
  // the document and the rest of the catalogue in their original direction.
  await size(900);
  assert.deepEqual(await evaluate(`(() => {
    const rtl = [...document.querySelectorAll('#app [dir=rtl]')].find(el => el.textContent.includes('طلب 2048'));
    rtl.append(document.querySelector('#chart-example'));
    const chart = charts[1];
    window.clicks = [];
    chart.addEventListener('click', e => clicks.push([e.isTrusted, readout(1)]), true);
    return [getComputedStyle(document.documentElement).direction, getComputedStyle(chart).direction,
      getComputedStyle(chart.querySelector('output')).direction];
  })()`), ['ltr', 'rtl', 'rtl']);
  await centerPlot(1);
  for (const i of [2, 5, 0]) {
    const label = months[i].slice(0, 3);
    const target = await evaluate(`(() => {
      const svg = charts[1].querySelector('svg');
      const tick = [...svg.nextElementSibling.children].find(el => el.textContent === '${label}');
      const bounds = tick.getBoundingClientRect();
      const bar = svg.querySelectorAll('g rect')[${i}].getBoundingClientRect();
      return { x: bounds.left + bounds.width / 2, barX: bar.left + bar.width / 2,
        y: bar.top + bar.height / 2 };
    })()`);
    assert(Math.abs(target.x - target.barX) < 1, label + ' centered on its bar');
    const before = await evaluate('readout(1)');
    const expected = months[i] + '  Visitors ' + visitors[i];
    assert.notEqual(before, expected);
    // No mouseMoved. The trusted click itself must change selection.
    for (const type of ['mousePressed', 'mouseReleased']) {
      await send('Input.dispatchMouseEvent', { type, x: target.x, y: target.y, button: 'left', clickCount: 1 });
    }
    assert.deepEqual(await evaluate('clicks.pop()'), [true, before]);
    assert.equal(await evaluate('readout(1)'), expected);
    assert.equal(await evaluate('charts[1].dataset.selected'), String(i));
    assert(await evaluate('document.activeElement === charts[1]'));
    console.log('Scoped RTL trusted click', label, target, before, '->', expected);
  }
  await key('ArrowRight');
  assert.equal(await evaluate('readout(1)'), 'February  Visitors 205');
}
