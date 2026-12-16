// Dedicated actual Chrome fixture for #597. Node 22+, no npm dependencies.
import assert from 'node:assert/strict';
import { checkAvatar } from '../web-showcase/check-avatar.mjs';
import { checkEmpty } from '../web-showcase/check-empty.mjs';
import { checkDrawer } from './check-drawer.mjs';
import { checkNativeSelect } from '../web-showcase/check-native-select.mjs';
import { checkCombobox } from '../web-showcase/check-combobox.mjs';
import { checkChart } from '../web-showcase/check-chart.mjs';
import { checkHoverCard } from '../web-showcase/check-hover-card.mjs';
import { checkItem } from '../web-showcase/check-item.mjs';
import { checkField } from '../web-showcase/check-field.mjs';
import { checkToggles } from '../web-showcase/check-toggles.mjs';
import { checkKbd } from '../web-showcase/check-kbd.mjs';
import { checkTypography } from '../web-showcase/check-typography.mjs';
import { checkSlider } from '../web-showcase/check-slider.mjs';
import { checkDirection } from '../web-showcase/check-direction.mjs';
import { checkDataTable } from '../web-showcase/check-data-table.mjs';
import { checkNavigationMenu } from '../web-showcase/check-navigation-menu.mjs';
import { checkInputGroup } from '../web-showcase/check-input-group.mjs';
import { checkSidebar } from '../web-showcase/check-sidebar.mjs';
import { checkContextMenu } from '../web-showcase/check-context-menu.mjs';
import { checkPopover, checkPopupOwners } from '../web-showcase/check-popover.mjs';
import { checkMenubar } from '../web-showcase/check-menubar.mjs';
import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { setTimeout as delay } from 'node:timers/promises';
const root = fileURLToPath(new URL('../..', import.meta.url));
const showcase = [
  { name: 'avatar', label: 'Avatar', check: checkAvatar },
  { name: 'native-select', label: 'Native Select', check: checkNativeSelect },
  { name: 'combobox', label: 'closed shadow Combobox', check: checkCombobox },
  { name: 'chart', label: 'Chart', check: checkChart, sample: '[data-slot=chart] strong' },
  { name: 'hover-card', label: 'Hover Card', check: checkHoverCard },
  { name: 'kbd', label: 'Kbd', check: checkKbd, samples: [['#kbd-preview', 'kbd']] },
  { name: 'item', label: 'Item', check: checkItem },
  { name: 'field', label: 'Field', check: checkField },
  { name: 'typography', label: 'Typography', check: checkTypography, samples: [['#typography-preview', 'h1']] },
  { name: 'slider', label: 'Slider', check: checkSlider, samples: [['#slider-preview', 'input[type=range]']] },
  {
    name: 'toggles', label: 'Toggle and Toggle Group', check: checkToggles,
    samples: [['#toggle-preview', 'button.mikui-toggle'], ['#toggle-group-preview', 'button.mikui-toggle']],
  },
  { name: 'data-table', label: 'Data Table', check: checkDataTable },
  { name: 'popover', label: 'Popover', check: checkPopover },
  { name: 'context-menu', label: 'Context Menu', check: checkContextMenu },
  { name: 'input-group', label: 'Input Group', check: checkInputGroup },
  { name: 'empty', label: 'Empty', check: checkEmpty },
  { name: 'direction', label: 'Direction', check: checkDirection },
  { name: 'menubar', label: 'Menubar', check: checkMenubar },
  { name: 'navigation-menu', label: 'Navigation Menu', check: checkNavigationMenu },
  { name: 'sidebar', label: 'responsive Sidebar', check: checkSidebar },
].find(({ name }) => process.argv.includes(`--${name}`));
const build = resolve(root, process.env.MIKUI_BROWSER_TARGET || 'target');
const target = resolve(build, `${showcase?.name ?? 'dialog'}-dom-browser`);
await mkdir(target, { recursive: true });
const files = showcase ? {
  '/': ['examples/web-showcase/index.html', 'text/html'],
  '/dist/styles.css': ['examples/web-showcase/dist/styles.css', 'text/css'],
  '/themes.css': ['examples/web-showcase/themes.css', 'text/css'],
  '/pkg/web_showcase.js': ['examples/web-showcase/pkg/web_showcase.js', 'text/javascript'],
  '/pkg/web_showcase_bg.wasm': ['examples/web-showcase/pkg/web_showcase_bg.wasm', 'application/wasm'],
} : {
  '/': ['examples/dialog-dom/index.html', 'text/html'],
  '/pkg/dialog_dom.js': [resolve(build, 'dialog-dom-pkg/dialog_dom.js'), 'text/javascript'],
  '/pkg/dialog_dom_bg.wasm': [resolve(build, 'dialog-dom-pkg/dialog_dom_bg.wasm'), 'application/wasm'],
};
for (const [file] of Object.values(files)) await readFile(resolve(root, file));
const chrome = process.env.CHROME_BIN || (process.platform === 'darwin'
  ? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome' : 'google-chrome');
const server = createServer(async (request, response) => {
  try {
    const path = new URL(request.url, 'http://localhost').pathname;
    if (!files[path]) return response.writeHead(404).end();
    const [file, type] = files[path];
    response.setHeader('Content-Type', type);
    response.end(await readFile(resolve(root, file)));
  } catch (error) { response.writeHead(500).end(String(error)); }
});
await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
const origin = `http://127.0.0.1:${server.address().port}`;
async function run() {
  const dir = await mkdtemp(resolve(target, 'chrome-'));
  let stderr = '', ws, child;
  const browserErrors = [];
  const pending = new Map();
  let nextId = 0;
  const send = (method, params = {}) => new Promise((resolve, reject) => {
    const id = ++nextId;
    const timer = setTimeout(() => { pending.delete(id); reject(Error(`${method} timed out`)); }, 10000);
    pending.set(id, { resolve, reject, timer });
    ws.send(JSON.stringify({ id, method, params }));
  });
  const evaluate = async expression => {
    const { result, exceptionDetails } = await send('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: Boolean(showcase) });
    assert(!exceptionDetails, JSON.stringify(exceptionDetails));
    return result.type === 'bigint' ? BigInt(result.unserializableValue.slice(0,-1)) : result.value;
  };
  try {
    child = spawn(chrome, ['--headless=new', '--no-first-run', '--no-default-browser-check',
      '--disable-gpu', '--remote-debugging-port=0', `--user-data-dir=${dir}`,
      ...(process.env.CHROME_EXTRA_ARGS || '').split(/\s+/).filter(Boolean), 'about:blank']);
    child.stderr.on('data', data => { stderr += data; });
    let launchError;
    child.on('error', error => { launchError = error; });
    let port;
    const deadline = Date.now() + 15000;
    while (!port && Date.now() < deadline) {
      if (launchError) throw launchError;
      assert(child.exitCode === null && child.signalCode === null, `Chrome exited: ${stderr}`);
      try { port = Number((await readFile(resolve(dir, 'DevToolsActivePort'), 'utf8')).split('\n')[0]); }
      catch (error) { if (error.code !== 'ENOENT') throw error; }
      if (!port) await delay(50);
    }
    assert(port, `Chrome startup timed out: ${stderr}`);
    const pages = await (await fetch(`http://127.0.0.1:${port}/json/list`, { signal: AbortSignal.timeout(10000) })).json();
    ws = new WebSocket(pages.find(page => page.type === 'page').webSocketDebuggerUrl);
    await new Promise((resolve, reject) => {
      const timer = setTimeout(() => reject(Error('CDP connection timed out')), 10000);
      ws.addEventListener('open', () => { clearTimeout(timer); resolve(); }, { once: true });
      ws.addEventListener('error', () => { clearTimeout(timer); reject(Error('CDP connection failed')); }, { once: true });
    });
    ws.addEventListener('message', event => {
      const message = JSON.parse(event.data), call = pending.get(message.id);
      if (message.method === 'Runtime.exceptionThrown' || (message.method === 'Runtime.consoleAPICalled' && message.params.type === 'error')) browserErrors.push(message.params);
      if (!call) return;
      pending.delete(message.id); clearTimeout(call.timer);
      if (message.error) call.reject(Error(JSON.stringify(message.error))); else call.resolve(message.result);
    });
    const browser = await send('Browser.getVersion');
    await send('Page.enable');
    await send('Runtime.enable');
    if (showcase) {
      await showcase.check({ evaluate, send, origin });
      for (const [hash, sample] of showcase.samples ?? []) {
        // Change the query to force a fresh document before each fragment scroll.
        for (const [width, height, search] of [[1024, 400, '?direct'], [360, 469, '']]) {
          await send('Emulation.setDeviceMetricsOverride', {
            width, height, deviceScaleFactor: 1, mobile: false,
          });
          const navigation = await send('Page.navigate', { url: `${origin}/${search}${hash}` });
          assert(!navigation.errorText);
          const deadline = Date.now() + 10000;
          while (!await evaluate(`location.search === '${search}' &&
            !!document.querySelector('${hash}:target ${sample}')`)) {
            assert(Date.now() < deadline, `direct ${hash} mounted`);
            await delay(50);
          }
          await evaluate('document.fonts.ready.then(() => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r))))');
          assert(await evaluate(`(() => {
            const rect = document.querySelector('${hash} ${sample}').getBoundingClientRect();
            return rect.top >= 0 && rect.height > 0 && rect.bottom <= innerHeight;
          })()`), `direct ${hash} shows its first sample at ${width}×${height}`);
        }
      }
      assert.deepEqual(browserErrors, [], 'no browser exceptions or Rust errors');
      console.log(`PASS: ${showcase.label} on ${browser.product}`);
      return;
    }
    const navigation = await send('Page.navigate', { url: origin });
    assert(!navigation.errorText, navigation.errorText);
    const deadlineReady = Date.now() + 30000;
    while (!await evaluate('!!window.recipe') && Date.now() < deadlineReady) await delay(50);
    assert(await evaluate('!!window.recipe'), 'WASM recipe mounted');
    await evaluate(`window.inputEvents = [];
      window.addEventListener('keydown', e => setTimeout(() => {
        window.inputEvents.push({key:e.key, trusted:e.isTrusted, prevented:e.defaultPrevented});
      }), true);
      window.addEventListener('click', e => setTimeout(() => {
        window.inputEvents.push({click:true, trusted:e.isTrusted, prevented:e.defaultPrevented});
      }), true);`);
    const key = async (key, code = key, modifiers = 0) => {
      const windowsVirtualKeyCode = key === 'Tab' ? 9 : key === 'Enter' ? 13 : key === ' ' ? 32 : key === 'Escape' ? 27 : 0;
      const text = key === 'Enter' ? '\r' : key === ' ' ? ' ' : '';
      await send('Input.dispatchKeyEvent', {type:'keyDown', key, code, modifiers,
        windowsVirtualKeyCode, text, unmodifiedText:text});
      await send('Input.dispatchKeyEvent', {type:'keyUp', key, code, modifiers, windowsVirtualKeyCode});
    };
    const focus = selector => evaluate(`document.querySelector(${JSON.stringify(selector)}).focus()`);
    const active = selector => evaluate(`document.activeElement === document.querySelector(${JSON.stringify(selector)})`);
    const selected = index => evaluate(`recipe.selected(${index})`);
    const click = async selector => {
      const r = await evaluate(`(() => { const e=document.querySelector(${JSON.stringify(selector)}); e.scrollIntoView({block:'center'}); const r=e.getBoundingClientRect(); return {x:r.x+r.width/2,y:r.y+r.height/2}; })()`);
      await send('Input.dispatchMouseEvent', {type:'mousePressed', ...r, button:'left', clickCount:1});
      await send('Input.dispatchMouseEvent', {type:'mouseReleased', ...r, button:'left', clickCount:1});
    };
    const panel = i => `[data-fixture="${i}"]`;
    const closeButton = i => `${panel(i)} [data-dialog-close]`;
    const opened = i => evaluate(`recipe.is_open(${i})`);
    const reasons = () => evaluate('recipe.reasons()');
    const checks = [];
    assert(await evaluate(`(()=>{const a=document.querySelector('[data-fixture="0"]'),b=document.querySelector('[data-fixture="1"]');return a.getAttribute('aria-labelledby')!==b.getAttribute('aria-labelledby')&&a.getAttribute('aria-describedby')!==b.getAttribute('aria-describedby')})()`),'distinct heading and description identities');
    const until = async (test, label) => {
      const end=Date.now()+5000;
      while(!await test() && Date.now()<end) await delay(25);
      assert(await test(),label);
    };
    const escape = () => key('Escape');
    const press = async (type, x=5,y=5,button='left') => send('Input.dispatchMouseEvent',{type,x,y,button,clickCount:1});
    await focus('#before'); await key('Tab'); assert(await active('#trigger-0'));
    await key('Enter'); assert(await opened(0)); assert(await active(closeButton(0)));
    assert.equal(await evaluate('recipe.stack_len()'),1);
    assert.equal(await evaluate(`document.querySelector('#trigger-0').getAttribute('aria-expanded')`),'true');
    await key('Tab'); assert(await active('#name-0'));
    await key('Tab','Tab',8); assert(await active(closeButton(0)));
    await key('Tab','Tab',8); assert(await active('#confirm-0'));
    await key('Tab'); assert(await active(closeButton(0)));
    await focus('#ordinary'); await key('Enter'); assert(await opened(0),'ordinary Enter does not confirm');
    await escape(); assert(!await opened(0)); assert(await active('#trigger-0')); assert.equal(await reasons(),'escape');
    await key(' ','Space'); assert(await opened(0),'native Space opens');
    await click(closeButton(0)); assert(!await opened(0)); assert(await active('#trigger-0'));
    checks.push('trusted Enter/Space, initial focus, both Tab boundaries, ordinary action, Escape and Close reasons/restoration');

    await evaluate('recipe.open_from(0,"alternate")');
    assert(await opened(0)); await escape(); assert(await active('#alternate'),'actual opener rather than default');
    await focus('#before'); await evaluate('recipe.open(0)'); await escape(); assert(await active('#before'),'programmatic captured focus');
    await evaluate('recipe.open(0)'); await click('#cancel-0'); assert(!await opened(0));
    await evaluate('recipe.open(0)'); await click('#confirm-0'); assert(!await opened(0));
    assert((await reasons()).endsWith('cancel,confirm'));
    checks.push('actual alternate and programmatic opener, explicit Cancel/Confirm');

    await evaluate('recipe.open(0)');
    await focus('#name-0');
    await evaluate(`window.consumeEscape=e=>{if(e.key==='Escape')e.preventDefault()};document.querySelector('#name-0').addEventListener('keydown',consumeEscape)`);
    await escape(); assert(await opened(0),'editor consumed Escape');
    await evaluate(`document.querySelector('#name-0').removeEventListener('keydown',consumeEscape)`);
    await key('Escape','Escape',2); assert(await opened(0),'modified Escape');
    await evaluate(`document.querySelector('#name-0').dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',isComposing:true,bubbles:true,cancelable:true}))`);
    assert(await opened(0),'composing Escape');
    await escape(); assert(!await opened(0));
    checks.push('descendant consumed, modified and composing Escape preserve editor behavior');

    await evaluate('recipe.open(0);recipe.reenter()');
    const oldLife = await evaluate('recipe.generation(0)');
    await send('Input.dispatchKeyEvent',{type:'keyDown',key:'Escape',code:'Escape',windowsVirtualKeyCode:27});
    assert(await opened(0),'synchronous callback reopens');
    const newLife=await evaluate('recipe.generation(0)'); assert(newLife>oldLife);
    await send('Input.dispatchKeyEvent',{type:'keyDown',key:'Escape',code:'Escape',windowsVirtualKeyCode:27,autoRepeat:true});
    assert(await opened(0),'held Escape does not close new life');
    await send('Input.dispatchKeyEvent',{type:'keyUp',key:'Escape',code:'Escape',windowsVirtualKeyCode:27});
    await delay(30); assert(await opened(0),'queued native close event cannot close reopened life');
    assert.equal(await evaluate(`recipe.request(0,${oldLife}n,'confirm','confirm-0')`),false,'stale async completion');
    assert.equal(await evaluate(`recipe.request(0,${newLife}n,'confirm','trigger-0')`),false,'nonowned control');
    await escape(); assert(!await opened(0));
    await evaluate(`recipe.open(0);window.replaceLife=e=>{if(e.target.matches('[data-dialog-close]')){recipe.close(0);recipe.open(0)}};document.addEventListener('click',replaceLife,true)`);
    await click(closeButton(0)); assert(await opened(0),'same click cannot close replaced life');
    await evaluate(`document.removeEventListener('click',replaceLife,true)`);await escape();
    checks.push('controlled reentry, held Escape/release, queued close, stale generation/nonowned rejection and click life snapshot');

    await click('#trigger-0'); await click('#nested');
    assert(await opened(0)); assert(await opened(1)); assert(await active(closeButton(1)));
    assert.equal(await evaluate('recipe.open_from(1,"trigger-0")'),false,'already-open no-op');
    await escape(); assert(await opened(0)); assert(!await opened(1)); assert(await active('#nested'));
    await escape(); assert(await active('#trigger-0'));
    await evaluate('recipe.open(0);recipe.open_from(1,"nested");recipe.close(0)');
    assert(await opened(1)); assert(await active(closeButton(1)),'covered removal retains top focus');
    await escape(); assert(!await opened(1)); assert(!await active('#nested'),'removed parent control not restored');
    checks.push('nested top-only dismissal, parent control restoration and covered parent removal');

    await evaluate('recipe.open(0);recipe.foreign(true)');
    const beforeForeignEscape = await reasons();
    await escape(); assert(await opened(0),'foreign top suspends Dialog');
    await evaluate('window.releaseForeign=true'); await escape(); assert(await opened(0),'same event cannot dismiss newly uncovered Dialog');
    assert.equal(await evaluate('recipe.stack_len()'), 1, 'foreign overlay released during Escape');
    assert.equal(await reasons(), beforeForeignEscape);
    await escape(); assert(!await opened(0));
    await evaluate('recipe.open(0);recipe.foreign(true);window.releaseForeign=true;gestures.length=0');
    const beforeForeignPress = await reasons();
    await press('mousePressed');
    assert.equal(await evaluate('recipe.stack_len()'), 1, 'foreign overlay released during pointerdown');
    assert(await opened(0), 'foreign press cannot dismiss newly uncovered Dialog');
    await press('mouseReleased');
    await until(() => evaluate(`['pointerup','click'].every(type=>
      gestures.some(e=>e.type===type&&e.trusted&&e.prevented))`),
      'trusted release and click stay with the original backdrop gesture');
    assert(await opened(0), 'foreign press release cannot fall through');
    assert.equal(await reasons(), beforeForeignPress);
    await press('mousePressed'); await press('mouseReleased');
    assert(!await opened(0), 'a fresh backdrop gesture dismisses the uncovered Dialog');
    assert.equal(await reasons(), beforeForeignPress + ',outside');
    await evaluate(`recipe.open(0);window.foreignPanel=document.createElement('dialog');foreignPanel.innerHTML='<button id="foreign-focus">Foreign control</button>';document.body.append(foreignPanel);foreignPanel.showModal();recipe.foreign(true);recipe.close(0)`);
    assert(await active('#foreign-focus'),'covered close preserves current foreign native modal focus');
    await evaluate('foreignPanel.close();foreignPanel.remove();recipe.foreign(false)');
    checks.push('foreign overlay suspension, original-top capture snapshot, covered close preserves current native top focus');

    await evaluate('recipe.open(0)');
    await press('mousePressed',5,5,'right'); await press('mouseReleased',5,5,'right'); assert(await opened(0),'secondary press ignored');
    const r=await evaluate(`(()=>{const r=document.querySelector('${panel(0)}').getBoundingClientRect();return {x:r.x+8,y:r.y+8}})()`);
    await press('mousePressed',r.x,r.y); await press('mouseReleased',r.x,r.y); assert(await opened(0),'interior chrome stays open');
    await evaluate('recipe.reenter();gestures.length=0');
    const beforeOutside=await reasons(); await press('mousePressed');
    assert(await opened(0),'outside close callback reopens');
    await press('mouseReleased'); assert(await opened(0),'release/click cannot dismiss reentry');
    assert.equal(await reasons(),beforeOutside+',outside');
    assert.equal(await evaluate('window.backgroundClicks||0'),0,'no backdrop click-through');
    await until(() => evaluate(`gestures.some(e=>e.type==='pointerup'&&e.trusted&&e.prevented)`),'dismissal release consumed at capture');
    await escape();
    checks.push('trusted secondary/interior/outside pointer geometry, gesture swallowing through reentry, no click-through');

    await evaluate(`window.popoverRoot = recipe.mount_popover(document.querySelector('#content-0'));
      window.settings = popoverRoot.querySelector('[data-slot=popover-content]');
      window.showSettings = popoverRoot.querySelector('[data-slot=popover-trigger]');
      recipe.open(0)`);
    const showSettings = '#content-0 [data-slot=popover-trigger]';
    await click(showSettings);
    assert(await evaluate('!settings.hidden && settings.contains(document.activeElement)'));
    const nestedField = '#content-0 [data-slot=popover-content] [role=combobox]';
    await click(nestedField);
    assert(await evaluate('!settings.querySelector(".combobox-popup").hidden'));
    await escape();
    assert(await active(nestedField));
    assert(await evaluate('!settings.hidden && settings.querySelector(".combobox-popup").hidden'));
    await escape();
    assert(await opened(0));
    assert(await evaluate('settings.hidden && document.activeElement === showSettings'));
    await click(showSettings);
    await click(nestedField);
    assert(await evaluate('!settings.querySelector(".combobox-popup").hidden'));
    await press('mousePressed');
    await press('mouseReleased');
    assert(await opened(0) && await active(nestedField));
    assert(await evaluate('!settings.hidden && settings.querySelector(".combobox-popup").hidden'),
      'the innermost editor alone owns the first backdrop gesture');
    await press('mousePressed');
    await press('mouseReleased');
    assert(await opened(0), 'the Popover owns the second backdrop gesture');
    assert(await evaluate('settings.hidden && document.activeElement === showSettings'));
    await press('mousePressed');
    await press('mouseReleased');
    assert(!await opened(0), 'the third gesture closes the Dialog');
    await evaluate('recipe.unmount_popup(popoverRoot)');
    checks.push('Trusted backdrop gestures close Combobox, Popover and Dialog in order');

    await checkPopupOwners({ evaluate, click, press });
    checks.push('Popup open order, dynamic nesting and disposal during trusted presses');

    await evaluate(`window.modalBar=recipe.mount_menubar(document.querySelector('#content-0'));
      window.modalMenu=modalBar.querySelector('[role=menu]');
      recipe.open(0)`);
    const modalTrigger = '#content-0 .mikui-menubar-trigger';
    await click(modalTrigger);
    assert(await evaluate('!modalMenu.hidden'));
    await click('#ordinary');
    assert(await evaluate('modalMenu.hidden'));
    assert(await active('#ordinary'), 'ordinary controls retain outside-press focus');
    await click(modalTrigger);
    assert(await evaluate('!modalMenu.hidden'));
    await evaluate('gestures.length=0');
    const beforeMenubarBackdrop = await reasons();
    await press('mousePressed');
    assert(await opened(0), 'first backdrop press leaves the containing Dialog open');
    assert(await evaluate('modalMenu.hidden'), 'first backdrop press dismisses the Menubar popup');
    assert(await active(modalTrigger), 'backdrop dismissal restores the Menubar trigger');
    await press('mouseReleased');
    assert(await opened(0), 'the rest of the same gesture leaves the Dialog open');
    assert.equal(await reasons(), beforeMenubarBackdrop);
    await until(() => evaluate(`['pointerup','click'].every(type=>
      gestures.some(e=>e.type===type&&e.trusted&&e.prevented))`),
      'trusted Menubar backdrop release and click stay owned');
    await press('mousePressed');
    await press('mouseReleased');
    assert(!await opened(0), 'a fresh backdrop press closes the Dialog');
    assert.equal(await reasons(), beforeMenubarBackdrop + ',outside');
    await evaluate('recipe.unmount_popup(modalBar)');
    checks.push('Menubar in Dialog dismisses only the popup on the first trusted backdrop gesture');

    await evaluate(`window.combo=recipe.mount_combobox(document.querySelector('#content-0'));
      window.field=combo.querySelector('[role=combobox]');
      window.popup=combo.querySelector('.combobox-popup');
      // Keep dismissal from recentering the Dialog under the pressed button.
      popup.style.position='absolute';
      window.ordinaryEvents=[];
      for (const type of ['pointerdown','click']) {
        document.querySelector('#ordinary').addEventListener(type, e=>{
          ordinaryEvents.push([type,e.isTrusted,e.defaultPrevented,popup.hidden]);
        }, {once:true});
      }
      recipe.open(0)`);
    const comboInput = '#content-0 [role=combobox]';
    await click(comboInput);
    assert(await evaluate('!popup.hidden'));
    await click('#ordinary');
    assert.deepEqual(await evaluate('ordinaryEvents'), [
      ['pointerdown', true, false, true], ['click', true, false, true],
    ], 'ordinary target receives the trusted gesture after listbox dismissal');
    assert(await active('#ordinary'));

    const assertEditing = async () => {
      assert.deepEqual(await evaluate(`[document.activeElement===field, field.value,
        combo.querySelector('[data-committed]').textContent, combo.parentElement.dataset.selection ?? null]`),
        [true, 'Pe', 'Apple', null], 'first gesture keeps focus and the query without committing Pear');
    };
    const checkComboBackdrop = async (x = 5, y = 5) => {
      assert(await evaluate(`!popup.hidden && field.value==='Pe' &&
        document.getElementById(field.getAttribute('aria-activedescendant')).textContent==='Pear'`));
      const beforeComboBackdrop = await reasons();
      await evaluate('gestures.length=0');
      await press('mousePressed', x, y);
      assert(await evaluate(`popup.hidden && field.getAttribute('aria-expanded')==='false' &&
        !field.hasAttribute('aria-activedescendant')`), 'first press dismisses the listbox');
      assert(await opened(0), 'Combobox backdrop press leaves its containing Dialog open');
      await assertEditing();
      await press('mouseReleased', x, y);
      await until(() => evaluate(`['pointerdown','pointerup','click'].every(type=>
        gestures.some(e=>e.type===type&&e.trusted&&e.prevented))`),
        'Dialog retains the trusted Combobox backdrop gesture through click');
      assert(await opened(0));
      assert.equal(await reasons(), beforeComboBackdrop);
      await assertEditing();
      await press('mousePressed', x, y);
      await press('mouseReleased', x, y);
      assert(!await opened(0), 'second backdrop press closes the Dialog');
      assert.equal(await reasons(), beforeComboBackdrop + ',outside');
      assert(await evaluate(`field.value==='Apple' && !combo.parentElement.hasAttribute('data-selection')`),
        'blur restores the committed choice without selecting Pear');
    };
    await click(comboInput);
    await send('Input.insertText', {text:'Pe'});
    await checkComboBackdrop();

    await send('Emulation.setDeviceMetricsOverride', {width:320,height:480,deviceScaleFactor:1,mobile:false});
    await evaluate('recipe.open(0)');
    await focus(comboInput);
    await key('ArrowDown');
    await checkComboBackdrop();
    await send('Emulation.clearDeviceMetricsOverride');
    checks.push('Narrow Dialog keeps Combobox focus and draft after keyboard reopen and backdrop dismissal');

    // Put each measured edge between a trusted press and its truncated point.
    for (const edge of ['right', 'bottom']) {
      await evaluate('recipe.open(0)');
      await click(comboInput);
      const bounds = await evaluate(`(() => {
        const dialog = field.closest('dialog');
        const {right, bottom} = dialog.getBoundingClientRect();
        dialog.style.translate = (0.125 - right % 1) + 'px ' + (0.125 - bottom % 1) + 'px';
        window.edgePresses = [];
        dialog.onpointerdown = e => edgePresses.push([e.isTrusted, e.target === dialog, e.clientX, e.clientY]);
        return dialog.getBoundingClientRect().toJSON();
      })()`);
      const x = edge === 'right' ? bounds.right + 0.25 : bounds.left + 8;
      const y = edge === 'bottom' ? bounds.bottom + 0.25 : bounds.top + 8;
      const inside = (x, y) => bounds.left <= x && x <= bounds.right && bounds.top <= y && y <= bounds.bottom;
      assert(!inside(x, y) && inside(Math.trunc(x), Math.trunc(y)), `truncation crosses the ${edge} edge`);
      await checkComboBackdrop(x, y);
      assert.deepEqual(await evaluate('edgePresses'), [[true, true, x, y], [true, true, x, y]],
        'Chrome delivered both trusted fractional presses to the Dialog');
      await evaluate(`field.closest('dialog').onpointerdown = null; field.closest('dialog').style.translate = ''`);
      checks.push(`Combobox backdrop at (${x}, ${y}) beyond Dialog ${edge} edge ${bounds[edge]}`);
    }

    // Keep a popup open programmatically below a different topmost Dialog.
    await evaluate(`recipe.open(0); recipe.open_from(1,'nested'); field.click()`);
    assert(await opened(1) && await evaluate('!popup.hidden'));
    await press('mousePressed');
    await press('mouseReleased');
    assert(!await opened(1) && await opened(0), 'covered Combobox cannot claim another Dialog backdrop');
    // The popup's nearest modal is still the owner across a closed shadow root.
    await evaluate(`window.comboHost=combo.parentElement.appendChild(document.createElement('div'));
      comboHost.tabIndex=-1;
      window.comboShadow=comboHost.attachShadow({mode:'closed'});
      comboShadow.append(combo);
      field.focus()`);
    await key('ArrowDown');
    assert(await evaluate("!popup.hidden && field.value==='Pe'"));
    await press('mousePressed');
    await press('mouseReleased');
    assert(await opened(0) && await evaluate(`popup.hidden && comboShadow.activeElement===field &&
      field.value==='Pe'`), 'the containing backdrop also preserves a closed-shadow editor');
    await key('ArrowDown');
    await escape();
    assert(await opened(0) && await evaluate("popup.hidden && field.value==='Apple'"),
      'reopening restores ordinary Escape dismissal');
    await evaluate('recipe.close(0); recipe.unmount_popup(combo); comboHost.remove()');
    checks.push('Combobox in Dialog preserves editing on first backdrop dismissal and respects other targets');

    const shadowPress = async (target, release = true) => {
      const {x, y, hit} = await evaluate(`(() => {
        const element=${target}, r=element.getBoundingClientRect();
        const x=r.x+r.width/2,y=r.y+r.height/2;
        return {x,y,hit:element.getRootNode().elementFromPoint(x,y)===element};
      })()`);
      assert(hit, `${target} is reachable in its tree`);
      await press('mousePressed',x,y);
      if (release) await press('mouseReleased',x,y);
      return {x,y};
    };
    const nextTask = () => send('Runtime.evaluate', {
      expression: 'new Promise(resolve => setTimeout(resolve, 0))', awaitPromise: true,
    });
    for (const mode of ['open', 'closed']) {
      await evaluate(`window.shadowHost=document.createElement('div');
        document.querySelector('#after').after(shadowHost);
        window.shadow=shadowHost.attachShadow({mode:'${mode}'});
        window.shadowOutside=shadow.appendChild(document.createElement('button'));
        shadowOutside.textContent='Other control';
        window.shadowMount=shadow.appendChild(document.createElement('div'));
        window.firstRegistration=registrations.length;
        window.shadowBar=recipe.mount_menubar(shadowMount);
        window.shadowTrigger=shadowBar.querySelector('.mikui-menubar-trigger');
        window.shadowMenu=shadowBar.querySelector('[role=menu]');
        window.shadowRow=shadowMenu.querySelector('[role=menuitem]');
        window.shadowEvents=[];
        window.recordShadow=e=>{
          if(e.target===shadowHost) shadowEvents.push({type:e.type,trusted:e.isTrusted,row:e.composedPath()[0]===shadowRow});
        };
        for (const type of ['pointerdown','click']) document.addEventListener(type,recordShadow,true)`);
      await shadowPress('shadowTrigger');
      assert(await evaluate('!shadowMenu.hidden && shadow.activeElement===shadowRow'));
      await evaluate('shadowEvents.length=0');
      const shadowPoint = await shadowPress('shadowRow', false);
      assert(await evaluate('!shadowMenu.hidden'), `${mode} root preserves the popup until click`);
      await press('mouseReleased',shadowPoint.x,shadowPoint.y);
      assert.equal(await evaluate('shadowMount.dataset.commandCount'), '1');
      assert(await evaluate('shadowMenu.hidden && shadow.activeElement===shadowTrigger'));
      assert.deepEqual(await evaluate('shadowEvents'), [
        {type:'pointerdown',trusted:true,row:mode==='open'},
        {type:'click',trusted:true,row:mode==='open'},
      ]);

      // Check at the target, before native focusout could mask missed capture.
      for (const outside of ['shadowOutside', 'document.querySelector("#before")']) {
        await shadowPress('shadowTrigger');
        assert(await evaluate('!shadowMenu.hidden'));
        await evaluate(`window.dismissedOnPress=false;
          ${outside}.onpointerdown=e=>{
            dismissedOnPress=e.isTrusted && shadowMenu.hidden;
            e.stopPropagation();
          }`);
        await shadowPress(outside);
        assert(await evaluate('dismissedOnPress'), `${outside} dismisses the ${mode} shadow popup during capture`);
        assert(await evaluate(`${outside}.getRootNode().activeElement===${outside}`), 'outside press keeps focus');
        await evaluate(`${outside}.onpointerdown=null`);
      }
      if (mode === 'closed') {
        // Move the mounted bar across another closed boundary. A direct host
        // press looks identical to a command press at document capture.
        await evaluate(`const innerHost=shadow.appendChild(document.createElement('div'));
          innerHost.attachShadow({mode:'closed'}).append(shadowMount);
          shadowHost.style.paddingTop='20px'`);
        await shadowPress('shadowTrigger');
        await shadowPress('shadowRow');
        assert.equal(await evaluate('shadowMount.dataset.commandCount'), '2');
        await shadowPress('shadowTrigger');
        assert(await evaluate('!shadowMenu.hidden'));
        const {x,y} = await evaluate(`(() => {
          shadowHost.onpointerdown=e=>e.preventDefault();
          const r=shadowHost.getBoundingClientRect();
          return {x:r.x+10,y:r.y+10};
        })()`);
        await press('mousePressed',x,y);
        await until(() => evaluate('shadowMenu.hidden'), 'host padding dismisses without a focus change');
        await press('mouseReleased',x,y);
        await evaluate('shadowHost.onpointerdown=null');

        await shadowPress('shadowTrigger');
        assert(await evaluate('!shadowMenu.hidden'));
        await evaluate(`window.stoppedHostPress=false;
          window.stopHost=e=>{
            e.preventDefault();
            e.stopPropagation();
            stoppedHostPress=e.isTrusted && e.defaultPrevented && e.cancelBubble &&
              e.target===shadowHost && shadow.elementFromPoint(e.clientX,e.clientY)===shadowHost;
          };
          shadowHost.addEventListener('pointerdown',stopHost,true)`);
        const row = await shadowPress('shadowRow', false);
        await nextTask();
        assert(await evaluate('!shadowMenu.hidden'), 'stopped internal press still waits for click');
        await press('mouseReleased',row.x,row.y);
        assert.equal(await evaluate('shadowMount.dataset.commandCount'), '3');
        await shadowPress('shadowTrigger');
        assert(await evaluate('!shadowMenu.hidden'));
        await press('mousePressed',x,y);
        assert(await evaluate('stoppedHostPress'), 'trusted press directly on exposed padding is stopped in capture');
        await until(() => evaluate('shadowMenu.hidden'), 'stopped host press dismisses before release');
        await press('mouseReleased',x,y);
        assert.equal(await evaluate('shadowMount.dataset.commandCount'), '3');

        // A reentrant press on the row resolves inside the nested roots. It
        // must not cancel the original host press, even with the same pointer ID.
        await shadowPress('shadowTrigger');
        await evaluate(`shadowHost.removeEventListener('pointerdown',stopHost,true);
          window.stopOuter=true;
          window.reenterHost=e=>{
            if (!e.isTrusted) return;
            e.preventDefault();
            if (stopOuter) e.stopPropagation();
            const nested=new PointerEvent('pointerdown',{
              bubbles:true,composed:true,cancelable:true,pointerId:e.pointerId,
              clientX:e.clientX,clientY:e.clientY
            });
            window.readSyntheticPoint=false;
            for (const axis of ['clientX','clientY']) Object.defineProperty(nested,axis,{
              get(){ readSyntheticPoint=true;return e[axis]; }
            });
            shadowRow.dispatchEvent(nested);
            window.nestedHandled=nested.defaultPrevented && !shadowMenu.hidden;
          };
          shadowHost.addEventListener('pointerdown',reenterHost,true)`);
        await press('mousePressed',x,y);
        assert(await evaluate('nestedHandled'), 'synthetic press follows its row despite host coordinates');
        assert(!await evaluate('readSyntheticPoint'), 'synthetic coordinates are never used for hit testing');
        await nextTask();
        assert(await evaluate('shadowMenu.hidden'), 'nested pointerdown preserves trusted host dismissal');
        await press('mouseReleased',x,y);
        // When capture continues, the original listener must still see the
        // outside target synchronously, before the fallback task can run.
        await evaluate(`window.stopOuter=false;
          shadowOutside.onpointerdown=e=>{dismissedOnPress=e.isTrusted && shadowMenu.hidden};
          dismissedOnPress=false`);
        await shadowPress('shadowTrigger');
        await shadowPress('shadowOutside');
        assert(await evaluate('nestedHandled && dismissedOnPress'), 'nested press preserves outside capture');
        await evaluate(`shadowHost.removeEventListener('pointerdown',reenterHost,true);
          shadowOutside.onpointerdown=null`);
        checks.push('reentrant synthetic pointerdown cannot consume a trusted closed-host dismissal');

        // Overlay the command on exposed host padding. Truncating either
        // coordinate moves the hit from the host back onto the command.
        await evaluate(`shadowHost.style.cssText='position:fixed;left:120px;top:160px;padding-top:100px;width:240px';
          shadowRow.style.cssText='position:fixed;left:160px;top:180px;width:60.5px;height:40.5px';
          window.recordEdge=e=>{
            e.preventDefault();
            if (window.stopEdge) e.stopPropagation();
            window.edge=[e.isTrusted,e.clientX,e.clientY,e.cancelBubble];
          };
          shadowHost.addEventListener('pointerdown',recordEdge,true)`);
        for (const stop of [false,true]) {
          await evaluate(`window.stopEdge=${stop};shadowRow.style.left='160px'`);
          for (const [px,py] of [[220.625,200],[190,220.625]]) {
            await shadowPress('shadowTrigger');
            assert(await evaluate(`!shadowMenu.hidden &&
              shadowRow.getRootNode().elementFromPoint(Math.trunc(${px}),Math.trunc(${py}))===shadowRow &&
              shadowRow.getRootNode().elementFromPoint(${px},${py})===shadowHost`), 'fractional edge separates host from row');
            await press('mousePressed',px,py);
            assert.deepEqual(await evaluate('edge'),[true,px,py,stop]);
            await nextTask();
            assert(await evaluate('shadowMenu.hidden'), 'fractional host press dismisses before release');
            await press('mouseReleased',px,py);
          }
          // Reverse the boundary: the same fractional point now reaches
          // the command, while the integer point falls on host padding.
          await evaluate("shadowRow.style.left='221px'");
          await shadowPress('shadowTrigger');
          assert(await evaluate(`shadowRow.getRootNode().elementFromPoint(220,200)===shadowHost &&
            shadowRow.getRootNode().elementFromPoint(220.625,200)===shadowRow`));
          await press('mousePressed',220.625,200);
          assert.deepEqual(await evaluate('edge'),[true,220.625,200,stop]);
          await nextTask();
          assert(await evaluate('!shadowMenu.hidden'), 'adjacent command survives until release');
          await press('mouseReleased',220.625,200);
          assert.equal(await evaluate('shadowMount.dataset.commandCount'),stop?'5':'4');
        }
        await evaluate(`shadowHost.removeEventListener('pointerdown',recordEdge,true);
          shadowHost.style.cssText='padding-top:20px';
          shadowRow.style.cssText='';
          shadowHost.addEventListener('pointerdown',stopHost,true)`);
        checks.push('fractional closed-host edges and adjacent commands with and without stopped capture');

        // A host handler can replace the popup before the pending task runs.
        await shadowPress('shadowTrigger');
        assert(await evaluate('!shadowMenu.hidden'));
        await evaluate(`window.reopenOnPress=()=>{shadowTrigger.click();shadowTrigger.click()};
          shadowHost.addEventListener('pointerdown',reopenOnPress,true)`);
        await press('mousePressed',x,y);
        await nextTask();
        assert(await evaluate('!shadowMenu.hidden'), 'old press cannot dismiss a reopened popup');
        await press('mouseReleased',x,y);
        await evaluate("shadowHost.removeEventListener('pointerdown',reopenOnPress,true)");

        // Dispose inside host capture, before the pending dismissal can run.
        await evaluate(`window.disposeOnPress=()=>recipe.unmount_popup(shadowBar);
          shadowHost.addEventListener('pointerdown',disposeOnPress,true)`);
        await press('mousePressed',x,y);
        await nextTask();
        assert(await evaluate('!shadowBar.isConnected && !shadowMenu.hidden'), 'no late dismissal on retained DOM');
        await press('mouseReleased',x,y);
        await evaluate(`shadowHost.removeEventListener('pointerdown',disposeOnPress,true);
          shadowHost.removeEventListener('pointerdown',stopHost,true);
          shadowBar=recipe.mount_menubar(shadowMount);
          shadowTrigger=shadowBar.querySelector('.mikui-menubar-trigger');
          shadowMenu=shadowBar.querySelector('[role=menu]')`);
        checks.push('stopped closed-host capture preserves commands, dismisses on padding and cancels on disposal');
      }
      // Dispose directly after an internal press, with root listeners still installed.
      await shadowPress('shadowTrigger');
      assert(await evaluate('!shadowMenu.hidden'));
      await evaluate(`for (const type of ['pointerdown','click']) document.removeEventListener(type,recordShadow,true);
        recipe.unmount_popup(shadowBar);
        shadowHost.remove()`);
      assert.equal(await evaluate('registrations.slice(firstRegistration).filter(r=>r.active).length'), 0,
        `${mode} shadow Menubar removes all listeners`);
      checks.push(`trusted ${mode} shadow-root command, focus restoration, outside dismissal and teardown`);
    }

    for (const attr of ['disabled','aria-disabled','hidden','inert']) {
      await evaluate(`recipe.open_from(0,'alternate');document.querySelector('#alternate').setAttribute('${attr}','${attr==='aria-disabled'?'true':''}')`);
      await escape(); assert(!await opened(0)); assert(!await active('#alternate'),attr+' opener cannot retain focus');
      await evaluate(`document.querySelector('#alternate').removeAttribute('${attr}')`);
    }
    await evaluate(`recipe.open_from(0,'alternate');window.oldAlternate=document.querySelector('#alternate');oldAlternate.remove();let b=document.createElement('button');b.id='alternate';b.textContent='Replacement opener';document.body.append(b)`);
    await escape(); assert(!await active('#alternate'),'replacement with same HTML id is not original identity');
    await evaluate(`recipe.open(0);document.querySelector('#name-0').focus();document.querySelector('#name-0').disabled=true`);
    await until(()=>active(closeButton(0)),'disabled focused control repaired');
    await evaluate(`document.querySelector('#name-0').disabled=false;window.savedContent=document.querySelector('#content-0');savedContent.remove();document.querySelector('${closeButton(0)}').disabled=true`);
    await until(()=>active(panel(0)),'empty eligible content focuses panel');
    await key('Tab'); assert(await active(panel(0))); await key('Tab','Tab',8); assert(await active(panel(0)));
    await evaluate(`document.querySelector('${panel(0)}').append(savedContent);document.querySelector('${closeButton(0)}').disabled=false`);
    await escape();
    checks.push('removed/disabled/hidden/inert and same-id replaced openers, disabled current focus repair, empty panel Tab fallback');

    await evaluate('recipe.open(0)');
    const ax=await send('Accessibility.getFullAXTree');
    assert(ax.nodes.some(n=>!n.ignored&&n.role?.value==='dialog'&&n.name?.value==='Edit profile 1'&&n.description?.value==='Changes stay local until you confirm.'),'named dialog and description in AX tree');
    assert(ax.nodes.some(n=>!n.ignored&&n.role?.value==='heading'&&n.name?.value==='Edit profile 1'),'real heading');
    assert(ax.nodes.some(n=>!n.ignored&&n.role?.value==='button'&&n.name?.value==='Close'),'named Close');
    await evaluate(`document.querySelector('#after').focus()`); assert(!await active('#after'),'native background inert');
    await send('Emulation.setDeviceMetricsOverride',{width:320,height:480,deviceScaleFactor:1,mobile:false});
    assert(await evaluate(`(()=>{const r=document.querySelector('${panel(0)}').getBoundingClientRect();return r.left>=0&&r.top>=0&&r.right<=innerWidth&&r.bottom<=innerHeight})()`),'bounded narrow viewport');
    const shot=await send('Page.captureScreenshot',{format:'png'});
    await writeFile(resolve(target,'dialog.png'),Buffer.from(shot.data,'base64'));
    await send('Emulation.setDeviceMetricsOverride',{width:800,height:600,deviceScaleFactor:1,mobile:false});
    checks.push('Chrome AX name/description/heading/Close, native inert background, narrow viewport bounds');

    await evaluate(`recipe.open_from(1,'nested');window.oldPanel=document.querySelector('${panel(1)}');window.oldTrigger=document.querySelector('#trigger-1');recipe.dispose_last();document.body.append(oldPanel)`);
    assert.equal(await evaluate('recipe.stack_len()'),1,'drop removes owned entry only');
    const countBeforeDrop=await reasons();
    await evaluate('oldTrigger.click()'); assert(!await evaluate('oldPanel.open'),'trigger listener removed');
    await evaluate('oldPanel.showModal();oldPanel.querySelector("[data-dialog-close]").click()');
    assert(await evaluate('oldPanel.open'),'retained Close has no handler');
    await evaluate('oldPanel.close();oldPanel.remove()');
    assert.equal(await reasons(),countBeforeDrop);
    await evaluate(`document.querySelector('${panel(0)}').remove()`);
    await until(async()=>await evaluate('recipe.stack_len()')===0,'detached panel unmount cleanup');
    assert((await reasons()).endsWith('unmount'));
    await evaluate('recipe.unmount()');
    assert.equal(await evaluate('rustListeners.filter(r=>r.active).length'),0,'all owned listeners removed');
    assert.equal(await evaluate('observers.size'),0,'last layer disconnects observer');
    await focus('#before'); await escape(); await click('#after');
    assert.equal(await evaluate('window.backgroundClicks'),1,'last layer releases background handlers');
    checks.push('drop/unmount ownership cleanup, retained DOM handlers removed and last-layer teardown');
    const inputs=await evaluate('window.inputEvents');
    assert(inputs.some(e=>e.click&&e.trusted));assert(inputs.some(e=>e.key==='Tab'&&e.trusted&&e.prevented));
    await checkDrawer({ evaluate, send, key, focus, active });
    checks.push('owned Drawer with shared Dialog stack, focus, edge geometry, captured drag and teardown');
    assert.deepEqual(browserErrors,[],'no browser exceptions or Rust errors');
    await writeFile(resolve(target,'report.json'),JSON.stringify({browser:browser.product,executable:chrome,extraArgs:process.env.CHROME_EXTRA_ARGS||'',checks,inputEvents:inputs},null,2));
    console.log(`PASS: Generic Dialog and Drawer ${checks.length} trusted Chrome check groups`);
  } catch(error) {
    await writeFile(resolve(target,'failure.json'),JSON.stringify({error:String(error),stack:error.stack,browserErrors},null,2));
    throw error;
  } finally {
    for (const call of pending.values()) { clearTimeout(call.timer); call.reject(Error('CDP closed')); }
    if (child?.pid && child.exitCode === null && child.signalCode === null) {
      const exited = new Promise(resolve => child.once('exit', resolve));
      if (ws?.readyState === WebSocket.OPEN) ws.send(JSON.stringify({id:++nextId,method:'Browser.close'}));
      await Promise.race([exited, delay(2000)]);
      if (child.exitCode === null && child.signalCode === null) {
        child.kill('SIGKILL');
        await Promise.race([exited, delay(2000)]);
      }
    }
    ws?.close();
    if (!child?.pid || child.exitCode !== null || child.signalCode !== null) {
      await rm(dir, { recursive: true, force: true, maxRetries: 3 });
    } else {
      child.stdout?.destroy(); child.stderr?.destroy(); child.unref();
      console.error('Chrome did not exit; its temporary profile was retained.');
    }
  }
}

if (process.argv.includes('--serve')) {
  console.log(`Manual recipe: ${origin}`);
} else {
  try { await run(); } finally { server.closeAllConnections(); server.close(); }
}
