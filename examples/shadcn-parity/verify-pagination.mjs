// Exercise the documented Pagination examples with trusted Chrome input.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {setTimeout as delay} from 'node:timers/promises';
import {closeServer, evaluate, port, waitForPaneReload, withPage} from './measure-input-text.mjs';

const hosts = {dom: 'mikui.html', reference: 'viewer-reference/index.html', gpu: 'webgpu.html'};
const rows = JSON.parse(readFileSync(new URL('./viewer-pagination-rows.json', import.meta.url)));
const height = rows.reduce((total, row) => total + row.height, 0) + 32;
const copies = {
  en: {previous: 'Previous', next: 'Next', numbers: ['1', '2', '3']},
  ar: {previous: 'السابق', next: 'التالي', numbers: ['١', '٢', '٣']},
  he: {previous: 'הקודם', next: 'הבא', numbers: ['1', '2', '3']},
};
const names = {previous: 'Go to previous page', next: 'Go to next page'};
const languages = {en: 'English', he: 'Hebrew (עברית)'};
const sizes = ['10', '25', '50', '100'];
const keys = {Tab: 9, Enter: 13, Escape: 27, End: 35, ArrowDown: 40};
const directionOf = name => Object.keys(names).find(direction => names[direction] === name);

async function verify(cdp, host, width, theme) {
  const gpu = host === 'gpu';
  const reference = host === 'reference';
  const context = `${host} ${width}px`;
  const read = expression => evaluate(cdp, expression, {awaitPromise: true});
  const canvas = expression => read(`import('./pkg-canvas/shadcn_parity.js').then(m=>${expression})`);

  async function until(probe, condition, message) {
    const expires = Date.now() + 2600;
    let result;
    let error;
    do {
      try {
        result = await probe();
        error = undefined;
      } catch (reason) {
        result = undefined;
        error = reason;
      }
      if (condition(result)) return result;
      await delay(35);
    } while (Date.now() < expires);
    assert.fail(`${context} ${message}: ${error ?? JSON.stringify(result)}`);
  }

  async function key(key) {
    const character = key.length === 1;
    for (const type of ['keyDown', 'keyUp']) {
      await cdp.send('Input.dispatchKeyEvent', {
        type, key, windowsVirtualKeyCode: keys[key] ?? key.toUpperCase().charCodeAt(0),
        text: type === 'keyDown' ? (character ? key : key === 'Enter' ? '\r' : undefined) : undefined,
      });
    }
  }

  async function click(rect) {
    assert.ok(rect?.width > 0 && rect.height > 0, `${context} clickable control`);
    const x = rect.x + rect.width / 2;
    const y = rect.y + rect.height / 2;
    await cdp.send('Input.dispatchMouseEvent', {type: 'mouseMoved', x, y});
    // Both at once: a late release is a long press, which chooses in a list.
    await Promise.all(['mousePressed', 'mouseReleased'].map(type =>
      cdp.send('Input.dispatchMouseEvent', {type, x, y, button: 'left', clickCount: 1})));
  }

  async function resize(available) {
    await cdp.send('Emulation.setDeviceMetricsOverride', {width: available, height, deviceScaleFactor: 1, mobile: false});
    await read('new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(done)))');
  }

  async function pagination(row) {
    if (gpu) {
      const {parts, elements, origin, focus} = await canvas(`({
        parts: JSON.parse(m.debug_example_controls()),
        elements: JSON.parse(m.debug_example_elements()),
        origin: document.querySelector('canvas').getBoundingClientRect().toJSON(),
        focus: Array.from(m.debug_focused_control_center()),
      })`);
      const scoped = parts.filter(item => item.example === row);
      const inside = (parent, child) => child.x >= parent.x - 1 && child.y >= parent.y - 1 &&
        child.x + child.width <= parent.x + parent.width + 1 && child.y + child.height <= parent.y + parent.height + 1;
      const links = scoped.filter(item => item.slot === 'pagination-link').map(item => {
        const text = elements.find(part => part.kind === 'text' && part.width > 0 && part.height > 0 && inside(item, part));
        const icon = scoped.find(part => part.slot === 'pagination-chevron' && inside(item, part));
        return {...item, x: item.x + origin.x, y: item.y + origin.y,
          name: item.label ?? text?.text, text: text?.text ?? '',
          current: item.current === 'page' || item.current === true,
          focused: item.focused ?? (Math.abs(focus[0] - item.x - item.width / 2) <= 1 &&
            Math.abs(focus[1] - item.y - item.height / 2) <= 1),
          textX: text && text.x + origin.x, iconX: icon && icon.x + origin.x, iconWidth: icon?.width};
      });
      const ellipsis = scoped.find(item => item.slot === 'pagination-ellipsis');
      return {links, ellipsis: ellipsis && {...ellipsis, x: ellipsis.x + origin.x}};
    }
    const selector = `[data-example="${row}"] [data-slot="pagination"], .sample-id-${row} [data-slot="pagination"]`;
    return read(`(() => {
      const nav = document.querySelector(${JSON.stringify(selector)});
      if (!nav) return null;
      const links = Array.from(nav.querySelectorAll('[data-slot="pagination-link"]'), el => {
        const caption = el.querySelector('[data-slot="pagination-label"]') ?? el.querySelector('span');
        const icon = el.querySelector('[data-slot="pagination-chevron"]') ?? el.querySelector('svg');
        return {
          ...el.getBoundingClientRect().toJSON(),
          name: el.getAttribute('aria-label') || el.textContent.trim(),
          text: caption ? (caption.getClientRects().length ? caption.textContent.trim() : '') : el.textContent.trim(),
          direction: getComputedStyle(el).direction,
          href: el.getAttribute('href'), current: el.getAttribute('aria-current') === 'page',
          focused: document.activeElement === el, tag: el.localName,
          textX: caption?.getBoundingClientRect().x, iconX: icon?.getBoundingClientRect().x, iconWidth: icon?.getBoundingClientRect().width,
        };
      });
      const mark = nav.querySelector('[data-slot="pagination-ellipsis"]');
      const ellipsis = mark && {
        ...mark.getBoundingClientRect().toJSON(), hidden: mark.getAttribute('aria-hidden') === 'true',
        href: mark.getAttribute('href'), tabIndex: mark.tabIndex,
      };
      return {links, ellipsis, landmark: nav.localName === 'nav' || nav.getAttribute('role') === 'navigation'};
    })()`);
  }

  function expectedLinks(row, language) {
    if (row === 'simple') return ['1', '2', '3', '4', '5'];
    if (row === 'icons-only') return [names.previous, names.next];
    return [names.previous, ...copies[language].numbers, names.next];
  }

  async function assertRow(row, language, available = width) {
    const labels = expectedLinks(row, language);
    const rtl = language !== 'en';
    const response = await until(() => pagination(row), result => result?.links?.length === labels.length &&
      result.links.every(item => item.width > 0 && item.height > 0), `${row} pagination`);
    const {ellipsis, links} = response;
    if (!gpu) assert.ok(response.landmark, `${context} ${row} has a navigation landmark`);

    const physical = [...links].sort((a, b) => a.x - b.x);
    assert.deepEqual(physical.map(item => item.name), rtl ? [...labels].reverse() : labels, `${context} ${row} inline order`);
    assert.deepEqual(links.filter(item => item.current).map(item => item.name),
      row === 'icons-only' ? [] : [copies[language].numbers[1]], `${context} ${row} has the correct current page`);
    if (gpu && row !== 'icons-only') {
      const numerals = links.filter(item => !directionOf(item.name));
      const points = numerals.map(item => [item.x + item.width / 2, item.y + item.height / 2]);
      const anchors = await read(`${JSON.stringify(points)}.map(([x,y])=>{
        const anchor=document.elementFromPoint(x,y)?.closest('a');
        return [anchor?.getAttribute('aria-label'), anchor?.getAttribute('href'), anchor?.getAttribute('aria-current')==='page'];
      })`);
      assert.deepEqual(anchors, numerals.map(item => [item.name, '#', item.name === copies[language].numbers[1]]),
        `${context} ${row} exposes the current page on the real browser anchors`);
    }
    for (const item of links) {
      if (!gpu) assert.equal(item.tag, 'a', `${context} ${item.name} is a real anchor`);
      assert.equal(item.href, '#', `${context} ${item.name} follows the pinned fragment`);
      assert.equal(item.direction, rtl ? 'rtl' : 'ltr', `${context} ${item.name} direction`);
      assert.ok(item.x >= -1 && item.x + item.width <= available + 1, `${context} ${item.name} fits at ${available}px`);
      const direction = directionOf(item.name);
      if (!direction) {
        assert.equal(item.text, item.name, `${context} ${item.name} is visibly numbered`);
        continue;
      }
      assert.equal(item.text, available >= 640 ? copies[language][direction] : '',
        `${context} ${row} ${direction} caption at ${available}px`);
      const left = (direction === 'previous') !== rtl;
      const inset = left ? item.iconX - item.x : item.x + item.width - item.iconX - item.iconWidth;
      assert.ok(Math.abs(inset - 7) < 0.6, `${context} ${row} ${direction} chevron inset is ${inset}px`);
      if (available < 640) assert.equal(item.width, 34, `${context} collapsed link width`);
      if (available >= 640) {
        assert.equal(item.iconX < item.textX, left, `${context} ${direction} chevron placement`);
      }
    }
    if (row === 'demo' || row === 'rtl') {
      assert.ok(ellipsis?.width > 0 && ellipsis.height > 0 && !ellipsis.href, `${context} ${row} inert ellipsis`);
      if (!gpu) assert.ok(ellipsis.hidden && ellipsis.tabIndex < 0, `${context} ellipsis is decorative`);
      const last = links.find(item => item.name === copies[language].numbers[2]);
      const next = links.find(item => item.name === names.next);
      assert.ok(ellipsis.x > Math.min(last.x, next.x) && ellipsis.x < Math.max(last.x, next.x),
        `${context} ellipsis is between page three and Next`);
    } else {
      assert.ok(!ellipsis, `${context} ${row} has no ellipsis`);
    }
  }

  async function select(picker = false) {
    const id = picker ? 'language-selector' : 'select-rows-per-page';
    if (gpu) {
      const {part, list, origin, focus, elements} = await canvas(`({
        // One real Select on this page: the page sizes. The picker is native.
        list: JSON.parse(m.debug_select_lists())[0],
        part: JSON.parse(m.debug_example_controls()).find(item=>item.id===${JSON.stringify(id)} && item.kind==='select'),
        origin: document.querySelector('canvas').getBoundingClientRect().toJSON(),
        focus: Array.from(m.debug_focused_control_center()),
        elements: JSON.parse(m.debug_example_elements()),
      })`);
      if (!part) return null;
      const rect = r => ({...r, x: r.x + origin.x, y: r.y + origin.y});
      const items = list?.items.map(({label, rect: [x, y, width, height]}) => ({label, x, y, width, height}));
      return {...rect(part), rows: (picker ? part.rows : items)?.map(rect), options: part.options?.map(opt => opt.value),
        focus: Math.abs(focus[0] - part.x - part.width / 2) <= 1 && Math.abs(focus[1] - part.y - part.height / 2) <= 1,
        label: elements.find(item => item.kind === 'text' && item.text === 'Rows per page')?.text};
    }
    const selector = !picker ? '#' + id
      : reference ? '[data-name="language-selector"]' : '#language-selector select';
    return read(`(() => {
      const el = document.querySelector(${JSON.stringify(selector)});
      if (!el) return null;
      const caption = document.querySelector(${JSON.stringify('label[for="' + id + '"]')});
      return {
        ...el.getBoundingClientRect().toJSON(), focus: el === document.activeElement,
        value: el instanceof HTMLSelectElement ? el.value : el.querySelector('[data-slot="select-value"]')?.textContent.trim(),
        open: el.getAttribute('aria-expanded') === 'true',
        native: el instanceof HTMLSelectElement, associated: caption?.control === el,
        label: caption?.textContent.trim(), options: Array.from(el.options ?? [], option => option.value),
      };
    })()`);
  }

  const selectedSize = value => until(() => select(), part => part?.value === value, `rows per page selects ${value}`);
  const focusedLink = (row, name) => until(() => pagination(row), data => data?.links.some(item => item.name === name && item.focused),
    `${row} keyboard focus on ${name}`);
  const link = async (row, name) => (await pagination(row)).links.find(item => item.name === name);
  async function activated() {
    await until(() => read('location.href'), url => url?.endsWith('#'), 'native link activation follows #');
    await read('history.replaceState(null, "", location.pathname + location.search)');
  }
  async function clickLink(row, name) {
    const target = await link(row, name);
    assert.ok(target, `${context} ${row} has ${name}`);
    const x = target.x + target.width / 2;
    const y = target.y + target.height / 2;
    assert.equal(await read(`document.elementFromPoint(${x}, ${y})?.closest('a')?.getAttribute('href')`),
      '#', `${context} ${row} ${name} has a native link hit target`);
    await click(target);
    await activated();
  }

  async function openOptions() {
    return read(`Array.from(document.querySelectorAll('[data-slot="select-content"][data-open] [role="option"]'), option => ({
      ...option.getBoundingClientRect().toJSON(), label: option.innerText.trim(),
      selected: option.getAttribute('aria-selected') === 'true',
      focused: option === document.activeElement,
    }))`);
  }

  const listClosed = () => until(() => read(`!document.querySelector(
    '[data-slot="select-content"][data-open], [data-slot="select-content"][data-ending-style]')`),
    closed => closed, 'the Select list closes');

  async function chooseLanguage(language) {
    const previousOrigin = reference ? null : await read('performance.timeOrigin');
    const name = languages[language];
    const control = await until(() => select(true), part => part?.width > 0, 'locale selector');
    if (gpu) {
      await click(control);
      const opened = await until(() => select(true), part => part?.open && part.rows?.some(row => row.label === name), `locale ${name}`);
      const option = opened.rows.find(row => row.label === name);
      const x = option.x + option.width / 2;
      const y = option.y + option.height / 2;
      const coveringLink = await read(`document.elementFromPoint(${x}, ${y})?.closest('a')?.getAttribute('aria-label')`);
      assert.ok(!coveringLink, `${context} ${name} option hit target is covered by pagination link ${coveringLink}`);
      if (language === 'en' && width >= 640) {
        const {links} = await pagination('rtl');
        assert.ok(links.some(link => x > link.x && x < link.x + link.width && y > link.y && y < link.y + link.height),
          `${context} selected option geometrically overlaps a pagination link`);
        const clear = links.find(link => !opened.rows.some(row => {
          const centerX = link.x + link.width / 2;
          const centerY = link.y + link.height / 2;
          return centerX >= row.x && centerX <= row.x + row.width && centerY >= row.y && centerY <= row.y + row.height;
        }));
        assert.ok(clear, `${context} another pagination link is outside the open selector`);
        const clearX = clear.x + clear.width / 2;
        const clearY = clear.y + clear.height / 2;
        assert.equal(await read(`document.elementFromPoint(${clearX}, ${clearY})?.closest('a')?.getAttribute('aria-label')`),
          clear.name, `${context} ${clear.name} remains hittable outside the selector`);
      }
      await click(option);
    } else if (reference) {
      await click(control);
      const options = await until(openOptions, items => items?.some(item => item.label === name && item.width > 0), name);
      await click(options.find(item => item.label === name));
      await listClosed();
    } else {
      await read('document.querySelector("select#language-selector, #language-selector select").focus()');
      await key(name[0].toLowerCase());
    }
    if (!reference) await waitForPaneReload(cdp, previousOrigin, language);
    await until(() => pagination('rtl'), part => part?.links.some(item => item.name === names.previous &&
      item.direction === (language === 'en' ? 'ltr' : 'rtl')) && part.links.some(item => item.name === copies[language].numbers[1]), `${name} live switch`);
    // Base Button transitions physical padding when direction changes.
    if (reference) await read(`Promise.allSettled([...document.querySelectorAll('[data-slot="pagination-link"]')]
      .flatMap(el => el.getAnimations().map(anim => anim.finished))).then(() => true)`);
    await assertRow('rtl', language);
  }

  await resize(width);
  assert.equal(await read('document.documentElement.classList.contains("dark") || document.body.classList.contains("dark")'),
    theme === 'dark', `${context} ${theme} theme is active`);
  for (const {id} of rows) await assertRow(id, id === 'rtl' ? 'ar' : 'en');
  if (width >= 640) {
    for (const boundary of [639, 640]) {
      await resize(boundary);
      await assertRow('demo', 'en', boundary);
      await assertRow('icons-only', 'en', boundary);
      await assertRow('rtl', 'ar', boundary);
    }
    await resize(width);
  }

  if (host === 'dom') {
    // Change the inherited direction in place. Switching language also
    // rebuilds the viewer, which would mask a stale vector from lowering.
    const reflected = await read(`(() => {
      const row = document.querySelector('[data-slot="pagination"]');
      const icons = Array.from(row.querySelectorAll('[data-slot="pagination-chevron"] svg'));
      const original = row.getAttribute('dir');
      const signs = () => icons.map(icon => Math.sign(icon.getScreenCTM().a));
      const before = signs();
      row.setAttribute('dir', 'rtl');
      const during = signs();
      if (original === null) row.removeAttribute('dir');
      else row.setAttribute('dir', original);
      return [before, during, signs()];
    })()`);
    assert.deepEqual(reflected, [[1, 1], [-1, -1], [1, 1]], `${context} live inherited RTL mirrors both chevrons`);
  }

  for (const name of expectedLinks('demo', 'en')) {
    await key('Tab');
    await focusedLink('demo', name);
    if (name === '1') {
      await key('Enter');
      await activated();
    }
  }
  for (const name of expectedLinks('simple', 'en')) {
    await key('Tab');
    await focusedLink('simple', name);
  }
  await key('Tab');
  const field = await until(() => select(), part => part?.focus, 'Tab reaches the Rows per page selector');
  assert.equal(field.label, 'Rows per page', `${context} associated page-size label`);
  assert.equal(field.value, '25', `${context} default size`);
  if (!gpu) assert.ok(field.associated, `${context} page-size label targets the real control`);

  if (gpu) {
    assert.deepEqual(field.options, sizes, `${context} all page size choices`);
    await key('ArrowDown');
    await until(() => select(), part => part?.open, 'ArrowDown opens page sizes');
    await key('ArrowDown');
    await key('Enter');
    await selectedSize('50');
    for (const size of ['100', '10', '25', '50']) {
      await click(await select());
      const opened = await until(() => select(), part => part?.open && part.rows?.some(row => row.label === size), 'page sizes opened');
      const option = opened.rows.find(row => row.label === size);
      assert.ok(!await read(`document.elementFromPoint(${option.x + option.width / 2}, ${option.y + option.height / 2})?.closest('a')`
        + `?.getAttribute('aria-label') ?? ''`), `${context} page size ${size} is covered by a link`);
      await click(option);
      await selectedSize(size);
    }
  } else {
    assert.ok(!field.native, `${context} page sizes are the real Select`);
    await key('ArrowDown');
    const options = await until(openOptions, items => items?.length === sizes.length &&
      items.some(item => item.label === '25' && item.focused), 'page sizes opened on the selected option');
    assert.deepEqual(options.map(item => item.label), sizes, `${context} all page size choices`);
    assert.equal(options.find(item => item.selected)?.label, '25', `${context} selected option`);
    await key('End');
    await until(openOptions, items => items?.some(item => item.label === '100' && item.focused), 'End focuses 100');
    await key('Enter');
    await selectedSize('100');
    await listClosed();
    for (const size of ['10', '25', '50']) {
      await click(await select());
      const opened = await until(openOptions, items => items?.some(item => item.label === size && item.width > 0), 'page sizes opened');
      await click(opened.find(item => item.label === size));
      await selectedSize(size);
      await listClosed();
    }
  }

  await clickLink('icons-only', names.next);
  await clickLink('simple', '4');
  await assertRow('simple', 'en');
  await clickLink('rtl', '٣');
  await assertRow('rtl', 'ar');
  await chooseLanguage('he');
  await selectedSize('50');
  await clickLink('rtl', names.previous);
  await chooseLanguage('en');
  await selectedSize('50');
  await clickLink('rtl', names.next);
}

try {
  const selected = process.argv.slice(2);
  for (const [host, path] of Object.entries(hosts)) {
    if (selected.length && !selected.includes(host)) continue;
    for (const [width, theme] of [[840, 'light'], [320, 'dark']]) {
      const params = new URLSearchParams({component: 'pagination', theme});
      await withPage(`http://127.0.0.1:${port}/${path}?${params}`, cdp => verify(cdp, host, width, theme));
    }
    console.log('Verified Pagination', host);
  }
} finally {
  closeServer();
}
