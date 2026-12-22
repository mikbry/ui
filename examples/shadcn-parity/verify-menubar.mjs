// Exercise all six Menubar examples through trusted Chrome pointer and key events.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {setTimeout as delay} from 'node:timers/promises';
import {closeServer, evaluate, port, withPage} from './measure-input-text.mjs';

const hosts = {dom: 'mikui.html', reference: 'viewer-reference/index.html', gpu: 'webgpu.html'};
const rows = new Map();
let totalHeight = 0;
for (const row of JSON.parse(readFileSync(new URL('./viewer-menubar-rows.json', import.meta.url)))) {
  rows.set(row.id, {top: totalHeight, end: totalHeight + row.height});
  totalHeight += row.height;
}
const height = totalHeight + 260;
const triggers = {
  demo: ['File', 'Edit', 'View', 'Profiles'],
  checkbox: ['View', 'Format'],
  radio: ['Profiles', 'Theme'],
  submenu: ['File', 'Edit'],
  icons: ['File', 'More'],
};
const copy = {
  ar: {
    bar: ['ملف', 'تعديل', 'عرض', 'الملفات الشخصية'],
    tab: 'علامة تبويب جديدة', share: 'مشاركة', shared: ['رابط البريد الإلكتروني', 'الرسائل', 'الملاحظات'],
  },
  he: {
    bar: ['קובץ', 'ערוך', 'תצוגה', 'פרופילים'],
    tab: 'כרטיסייה חדשה', share: 'שתף', shared: ['קישור אימייל', 'הודעות', 'הערות'],
  },
  en: {
    bar: triggers.demo, tab: 'New Tab', share: 'Share', shared: ['Email link', 'Messages', 'Notes'],
  },
};

const keyCode = {
  Tab: 9, Enter: 13, Escape: 27, ' ': 32, End: 35, Home: 36,
  ArrowLeft: 37, ArrowUp: 38, ArrowRight: 39, ArrowDown: 40,
};
const normalize = name => (name ?? '').replaceAll('…', '...').replace(/\s+/g, ' ').trim();

async function verify(cdp, host, language) {
  const gpu = host === 'gpu';
  const context = `${host} ${language}`;
  const read = expression => evaluate(cdp, expression, {awaitPromise: true});
  const api = name => read(`import('./pkg-canvas/shadcn_parity.js').then(m=>JSON.parse(m.${name}()))`);
  assert.equal(await read('document.documentElement.dataset.component'), 'menubar', context);
  if (host === 'fixed') {
    // Limit this compatibility check to the isolated page created for the run.
    await read(`for (const panel of document.querySelectorAll('dialog')) {
      Object.defineProperty(panel, 'showPopover', {value: undefined});
    }`);
  }

  function state() {
    if (gpu) return api('debug_anchored_overlays');
    return read(`(() => {
      const rect = element => element.getBoundingClientRect().toJSON();
      const shown = element => {
        const {width,height} = rect(element);
        return width > 0 && height > 0 && !element.closest('[hidden],[data-ending-style]')
          && getComputedStyle(element).visibility !== 'hidden';
      };
      const panels = [...document.querySelectorAll('[role=menu]')].filter(shown);
      const describe = (element, layer) => {
        const {x,y,width,height} = rect(element);
        const content = element.cloneNode(true);
        content.querySelectorAll('svg,[data-slot$=shortcut],[role=menu]').forEach(node=>node.remove());
        return {
          name: element.getAttribute('aria-label') || content.textContent.trim(),
          x:x+width/2,y:y+height/2,width,height,layer,
          slot:element.getAttribute('data-slot'),
          role:element.getAttribute('role'),
          variant:element.getAttribute('data-variant'),
          tabindex:element.getAttribute('tabindex'),
          expanded:element.getAttribute('aria-expanded') === 'true',
          checked:element.getAttribute('aria-checked') === 'true',
          disabled:element.getAttribute('aria-disabled') === 'true' || element.hasAttribute('data-disabled'),
          focused:document.activeElement === element || element.hasAttribute('data-highlighted'),
          icon:Boolean(element.querySelector('svg')),
          shortcut:element.querySelector('[data-slot$=shortcut]')?.textContent.trim()
        };
      };
      const triggers = [...document.querySelectorAll('[data-slot=menubar-trigger]')]
        .filter(shown).map(element=>describe(element,null));
      const items = panels.flatMap((panel,index)=>[...panel.querySelectorAll('[role^=menuitem]')]
        .filter(element=>element.closest('[role=menu]')===panel && shown(element))
        .map(element=>describe(element,index)));
      const moving = panels.some(panel=>panel.closest('[data-starting-style]') ||
        panel.getAnimations().some(animation=>animation.playState==='running'));
      return {moving,layers:panels.map(rect),controls:[...triggers,...items]};
    })()`);
  }

  async function until(predicate, message) {
    let result;
    for (let attempt = 0; attempt < 42; attempt++) {
      result = await state();
      if (predicate(result)) return result;
      await delay(50);
    }
    assert.fail(`${context} ${message}: ${JSON.stringify(result)}`);
  }
  const depth = count => until(snapshot => snapshot.layers.length === count
    && !snapshot.moving && (!gpu || snapshot.openLayers === count), `${count} open panels`);
  const triggerList = (snapshot, row) => {
    const {top, end} = rows.get(row);
    return snapshot.controls.filter(entry => entry.slot === 'menubar-trigger' && entry.layer === null
      && top <= entry.y && entry.y < end);
  };
  const findTrigger = (snapshot, row, name) => triggerList(snapshot, row).find(entry => normalize(entry.name) === name);
  const level = (snapshot, index = 0) => snapshot.controls
    .filter(entry => entry.layer === index && entry.role?.startsWith('menuitem'))
    .sort((a, b) => a.y - b.y);
  const names = (snapshot, index = 0) => level(snapshot, index).map(entry => normalize(entry.name));
  const findItem = (snapshot, name, index = 0) => level(snapshot, index).find(entry => normalize(entry.name) === name);
  const item = async (name, index = 0) =>
    findItem(await until(snapshot => findItem(snapshot, name, index), `item ${name}`), name, index);
  const focusedItem = (name, index = 0) =>
    until(snapshot => findItem(snapshot, name, index)?.focused, `focus on ${name}`);
  const focusedTrigger = (row, name) =>
    until(snapshot => findTrigger(snapshot, row, name)?.focused, `focus on ${row}/${name}`);
  const checked = (name, expected) =>
    until(snapshot => findItem(snapshot, name)?.checked === expected, `${name} checked = ${expected}`);

  async function assertMenuNames(expected) {
    if (host !== 'dom' && host !== 'fixed') return;
    const {nodes} = await cdp.send('Accessibility.getFullAXTree');
    const names = nodes.filter(node => !node.ignored && node.role?.value === 'menu')
      .map(node => node.name?.value ?? '');
    assert.deepEqual(names.sort(), [...expected].sort(), context + ' accessible popup names');
  }

  async function key(value) {
    for (const type of ['keyDown', 'keyUp']) {
      await cdp.send('Input.dispatchKeyEvent', {
        type,
        key: value,
        code: value === ' ' ? 'Space' : value,
        windowsVirtualKeyCode: keyCode[value],
        text: type === 'keyDown' ? ({Enter: '\r', ' ': ' '})[value] : undefined,
      });
    }
  }
  async function point(control, press = true) {
    assert.ok(control, context + ' pointer target');
    const offset = gpu ? await read("document.querySelector('canvas').getBoundingClientRect().toJSON()") : {x: 0, y: 0};
    const x = control.x + offset.x, y = control.y + offset.y;
    if (!press && host === 'reference') {
      await cdp.send('Input.dispatchMouseEvent', {type: 'mouseMoved', x: x - 3, y});
      await read('new Promise(done=>requestAnimationFrame(done))');
    }
    await cdp.send('Input.dispatchMouseEvent', {type: 'mouseMoved', x, y});
    if (press) {
      for (const type of ['mousePressed', 'mouseReleased']) {
        await cdp.send('Input.dispatchMouseEvent', {type, x, y, button: 'left', clickCount: 1});
      }
    }
  }
  async function open(row, label) {
    const closed = await depth(0);
    await point(findTrigger(closed, row, label));
    const opened = await depth(1);
    assert.ok(findTrigger(opened, row, label)?.expanded, context + ' expanded trigger ' + label);
    return opened;
  }
  async function switchTo(row, label, previousDepth = 1) {
    const opened = await depth(previousDepth);
    await point(findTrigger(opened, row, label), false);
    await until(snapshot => findTrigger(snapshot, row, label)?.expanded, 'hover switches to ' + label);
    return depth(1);
  }
  async function escape(count = 0) {
    await key('Escape');
    return depth(count);
  }
  async function size(width) {
    await cdp.send('Emulation.setDeviceMetricsOverride', {width,height,deviceScaleFactor:1,mobile:false});
    await read('new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(done)))');
    assert.equal(await read('document.documentElement.scrollWidth'), width, context + ' document fits viewport');
  }

  const locale = copy[language];
  const backwards = language !== 'en';
  for (const width of [840, 320]) {
    await size(width);
    const snapshot = await depth(0);
    for (const [row, expected] of Object.entries({...triggers, rtl: locale.bar})) {
      const entries = triggerList(snapshot, row).sort((a, b) => {
        return row === 'rtl' && backwards ? b.x - a.x : a.x - b.x;
      });
      assert.deepEqual(entries.map(entry => normalize(entry.name)), expected, `${context} ${width}px ${row} order`);
      assert.equal(entries.filter(entry => entry.tabindex === '0').length, 1, context + ' one tab stop');
      assert.ok(entries.every(entry => entry.x - entry.width / 2 >= -1
        && entry.x + entry.width / 2 <= width + 1), context + ' trigger bounds');
    }
  }

  if (language === 'ar') {
    let snapshot;
    for (let i = 0; i < 4; i++) {
      await key('Tab');
      snapshot = await depth(0);
      if (findTrigger(snapshot, 'demo', 'File')?.focused) break;
    }
    assert.ok(findTrigger(snapshot, 'demo', 'File')?.focused, context + ' Tab enters bar on first trigger');
    await key('ArrowRight');
    await focusedTrigger('demo', 'Edit');
    await depth(0);
    await key('ArrowDown');
    await depth(1);
    await focusedItem('Undo');
    await key('ArrowRight');
    await until(state => findTrigger(state, 'demo', 'View')?.expanded, 'Right switches open menu');
    const switched = await depth(1);
    assert.ok(level(switched).every(row => !row.focused), context + ' keyboard switches to panel');
    await key('ArrowDown');
    await focusedItem('Bookmarks Bar');
    await escape();
    await focusedTrigger('demo', 'View');
    await key('Tab');
    await focusedTrigger('checkbox', 'View');

    snapshot = await open('demo', 'File');
    await assertMenuNames(['File']);
    assert.deepEqual(names(snapshot), ['New Tab', 'New Window', 'New Incognito Window', 'Share', 'Print...']);
    assert.equal((await item('New Incognito Window')).disabled, true, context + ' disabled action');
    assert.ok(Math.abs(snapshot.layers[0].width - 144) <= 1, context + ' File menu fits its trigger minimum');
    assert.ok((await item('New Incognito Window')).height > (await item('New Tab')).height,
      context + ' disabled label wraps onto an extra line');
    assert.ok(level(snapshot).every(row => row.height >= 28), context + ' menu items keep their padding');
    assert.ok(level(snapshot).every(row => !row.focused), context + ' pointer opens without an active action');
    const actions = level(snapshot);
    assert.ok(actions.every((row, i) => !i ||
      row.y - row.height / 2 >= actions[i-1].y + actions[i-1].height / 2 - 1),
    context + ' menu actions do not overlap');
    await point(await item('New Incognito Window'));
    await depth(1);
    await key('ArrowDown');
    await focusedItem('New Tab');
    await key('Tab');
    await depth(0);
    await focusedTrigger('checkbox', 'View');
    await open('demo', 'File');
    snapshot = await switchTo('demo', 'Edit');
    assert.deepEqual(names(snapshot), ['Undo', 'Redo', 'Find', 'Cut', 'Copy', 'Paste']);
    await point(await item('Find'), false);
    assert.deepEqual(names(await depth(2), 1), ['Search the web', 'Find...', 'Find Next', 'Find Previous']);
    snapshot = await switchTo('demo', 'View', 2);
    assert.deepEqual(names(snapshot), ['Bookmarks Bar', 'Full URLs', 'Reload', 'Force Reload', 'Toggle Fullscreen', 'Hide Sidebar']);
    await point({x: 3, y: 3});
    await depth(0);

    await open('demo', 'Profiles');
    await checked('Benoit', true);
    await point(await item('Andy'));
    await checked('Benoit', true);
    await checked('Andy', false);
    await escape();

    snapshot = await open('checkbox', 'View');
    assert.deepEqual(names(snapshot), ['Always Show Bookmarks Bar', 'Always Show Full URLs', 'Reload', 'Force Reload']);
    assert.ok(Math.abs(snapshot.layers[0].width - 256) <= 2, context + ' wide Checkbox menu');
    assert.equal((await item('Force Reload')).disabled, true);
    for (const name of ['Always Show Bookmarks Bar', 'Always Show Full URLs']) {
      assert.equal((await item(name)).role, 'menuitemcheckbox');
      await point(await item(name));
      await checked(name, true);
    }
    await escape();
    await open('checkbox', 'View');
    await checked('Always Show Bookmarks Bar', true);
    snapshot = await switchTo('checkbox', 'Format');
    assert.deepEqual(names(snapshot), ['Strikethrough', 'Code', 'Superscript']);
    await point(await item('Strikethrough'));
    await checked('Strikethrough', true);
    await key('ArrowDown');
    await focusedItem('Code');
    await key(' ');
    await checked('Code', true);
    await escape();

    snapshot = await open('radio', 'Profiles');
    assert.deepEqual(names(snapshot), ['Andy', 'Benoit', 'Luis', 'Edit...', 'Add Profile...']);
    assert.equal((await item('Benoit')).role, 'menuitemradio');
    await checked('Benoit', true);
    await point(await item('Luis'));
    await checked('Benoit', false);
    await checked('Luis', true);
    snapshot = await switchTo('radio', 'Theme');
    assert.deepEqual(names(snapshot), ['Light', 'Dark', 'System']);
    await checked('System', true);
    await point(await item('Dark'));
    await checked('Dark', true);
    await checked('System', false);
    await escape();
    await open('radio', 'Profiles');
    await checked('Luis', true);
    await escape();

    snapshot = await open('submenu', 'File');
    assert.deepEqual(names(snapshot), ['Share', 'Print...']);
    await key('Home');
    await focusedItem('Share');
    await key('ArrowRight');
    snapshot = await depth(2);
    assert.deepEqual(names(snapshot, 1), ['Email link', 'Messages', 'Notes']);
    await assertMenuNames(['File', 'Share']);
    await focusedItem('Email link', 1);
    await key('ArrowLeft');
    await depth(1);
    await focusedItem('Share');
    await key('ArrowRight');
    await depth(2);
    await point(await item('Notes', 1));
    await depth(0);
    await open('submenu', 'Edit');
    await point(await item('Find'), false);
    assert.deepEqual(names(await depth(2), 1), ['Find...', 'Find Next', 'Find Previous']);
    await point({x: 3, y: 3});
    await depth(0);

    snapshot = await open('icons', 'File');
    assert.deepEqual(names(snapshot), ['New File', 'Open Folder', 'Save']);
    if (gpu) {
      const text = (await api('debug_example_elements')).map(entry => entry.text);
      assert.ok(text.includes('⌘N') && text.includes('⌘S'), context + ' drawn shortcuts');
      const icons = (await api('debug_example_controls')).filter(entry => entry.kind === 'icon');
      assert.ok(level(snapshot).every(row => icons.some(icon =>
        Math.abs(icon.x + icon.width / 2 - row.x) < row.width / 2 &&
        Math.abs(icon.y + icon.height / 2 - row.y) < row.height / 2)), context + ' drawn file icons');
    } else {
      assert.equal((await item('New File')).shortcut, '⌘N');
      assert.equal((await item('Save')).shortcut, '⌘S');
      assert.ok(level(snapshot).every(entry => entry.icon), context + ' file icons');
    }
    snapshot = await switchTo('icons', 'More');
    assert.deepEqual(names(snapshot), ['Settings', 'Help', 'Delete']);
    assert.equal((await item('Delete')).variant, 'destructive');
    await key('End');
    await focusedItem('Delete');
    await key('Enter');
    await depth(0);
  }

  const [file, , , profiles] = locale.bar;
  const localized = await open('rtl', file);
  assert.equal(names(localized)[0], locale.tab, context + ' localized File menu');
  await point(await item(locale.share), false);
  let nested = await depth(2);
  assert.deepEqual(names(nested, 1), locale.shared, context + ' localized submenu');
  assert.ok(nested.layers.every(panel => panel.x >= -1 && panel.x + panel.width <= 321),
    context + ' nested panels fit 320px');
  if (host === 'fixed') {
    // An outside press also closes the popup. Record the actual click target
    // and verify the focus restoration that follows a command selection.
    await read(`document.addEventListener('click', event => {
      window.clickedAction = event.target.closest('[role=menuitem]')?.getAttribute('aria-label');
    }, {capture: true, once: true})`);
  }
  await point(await item(locale.shared[0], 1));
  await depth(0);
  if (host === 'fixed') {
    assert.equal(await read('window.clickedAction'), locale.shared[0]);
    await focusedTrigger('rtl', file);
  }
  await open('rtl', profiles);
  await checked('Benoit', true);
  await point(await item('Andy'));
  await checked('Andy', true);
  await checked('Benoit', false);
  await escape();

  // Open the submenu using the logical inline-end key while there is room on
  // either side. Narrow viewports can flip either panel to avoid clipping.
  await size(840);
  await open('rtl', file);
  await key('Home');
  await focusedItem(locale.tab);
  await key('End');
  await key('ArrowUp');
  await focusedItem(locale.share);
  await key(backwards ? 'ArrowLeft' : 'ArrowRight');
  nested = await depth(2);
  assert.deepEqual(names(nested, 1), locale.shared);
  assert.equal(nested.layers[1].x < nested.layers[0].x, backwards, context + ' logical submenu side');
  await focusedItem(locale.shared[0], 1);
  await key('Enter');
  await depth(0);
}

try {
  const selected = process.argv.slice(2);
  for (const [host, path] of Object.entries({...hosts, fixed: hosts.dom})) {
    if (selected.length && !selected.includes(host)) continue;
    for (const language of host === 'fixed' ? ['ar'] : Object.keys(copy)) {
      const params = new URLSearchParams({component: 'menubar', lang: language, theme: language === 'he' ? 'dark' : 'light'});
      await withPage(`http://127.0.0.1:${port}/${path}?${params}`, cdp => verify(cdp, host, language));
    }
    console.log('Verified Menubar', host);
  }
} finally {
  closeServer();
}
