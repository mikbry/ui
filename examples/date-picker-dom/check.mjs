// Dedicated actual Chrome fixture for #583. Node 22+, no npm dependencies.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { setTimeout as delay } from 'node:timers/promises';
const root = fileURLToPath(new URL('../..', import.meta.url));
const target = resolve(root, 'target/date-picker-dom-browser');
await mkdir(target, { recursive: true });
await readFile(resolve(root, 'target/date-picker-dom-pkg/date_picker_dom_bg.wasm'));
const chrome = process.env.CHROME_BIN || (process.platform === 'darwin'
  ? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome' : 'google-chrome');
const server = createServer(async (request, response) => {
  try {
    const path = new URL(request.url, 'http://localhost').pathname;
    const files = {
      '/': ['examples/date-picker-dom/index.html', 'text/html'],
      '/pkg/date_picker_dom.js': ['target/date-picker-dom-pkg/date_picker_dom.js', 'text/javascript'],
      '/pkg/date_picker_dom_bg.wasm': ['target/date-picker-dom-pkg/date_picker_dom_bg.wasm', 'application/wasm'],
    };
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
    const { result, exceptionDetails } = await send('Runtime.evaluate', { expression, returnByValue: true });
    assert(!exceptionDetails, JSON.stringify(exceptionDetails));
    return result.value;
  };
  try {
    child = spawn(chrome, ['--headless=new', '--disable-component-update', '--disable-background-networking', '--no-first-run', '--no-default-browser-check',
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
    const navigation = await send('Page.navigate', { url: origin });
    assert(!navigation.errorText, navigation.errorText);
    const deadlineReady = Date.now() + 30000;
    while (!await evaluate('!!window.recipe') && Date.now() < deadlineReady) await delay(50);
    assert(await evaluate('!!window.recipe'), 'WASM recipe mounted');
    await evaluate(`window.inputEvents = []; document.addEventListener('keydown', e => {
      window.inputEvents.push({key:e.key, trusted:e.isTrusted, prevented:e.defaultPrevented});
    }); document.addEventListener('click', e => window.inputEvents.push({click:true, trusted:e.isTrusted}));`);
    const key = async (key, code = key, modifiers = 0) => {
      const windowsVirtualKeyCode = key === 'Tab' ? 9 : key === 'Enter' ? 13 : key === ' ' ? 32 : 0;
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
    const trigger = index => `#picker-${index} .date-picker-trigger`;
    const popup = index => `#picker-${index} .date-picker-popup`;
    const dateButton = (date, index = 0) => `#picker-${index} [data-date="${date}"]`;
    const activeDate = () => evaluate('document.activeElement?.dataset.date');
    const selectedDate = (index = 0) => evaluate(`recipe.selected(${index})`);
    const opened = (index = 0) => evaluate(`recipe.is_open(${index})`);
    const count = () => evaluate('recipe.change_count()');
    const checks = [];
    await focus('#before'); await key('Tab'); assert(await active(trigger(0)));
    assert.equal(await selectedDate(), undefined);
    await key('Enter'); assert(await opened()); assert.equal(await activeDate(), '2024-01-31');
    assert.equal(await evaluate(`document.querySelector('${trigger(0)}').getAttribute('aria-expanded')`), 'true');
    assert.equal(await evaluate(`document.querySelector('${trigger(0)}').getAttribute('aria-controls')`), await evaluate(`document.querySelector('${popup(0)}').id`));
    await key('ArrowRight'); assert.equal(await activeDate(), '2024-02-01');
    assert.equal(await selectedDate(), undefined, 'navigation does not select');
    await key('Enter'); assert.equal(await selectedDate(), '2024-02-01');
    assert(!await opened()); assert(await active(trigger(0))); assert.equal(await count(), 1);
    await key('ArrowDown'); assert(await opened()); assert.equal(await activeDate(), '2024-02-01');
    await key('ArrowRight'); await key(' ', 'Space');
    assert.equal(await selectedDate(), '2024-02-02'); assert(!await opened()); assert(await active(trigger(0)));
    await key(' ', 'Space'); assert(await opened(), 'native Space opens');
    await key('Enter'); assert(!await opened()); assert.equal(await count(), 2, 'same value dismisses without callback');
    checks.push('native Enter/Space and ArrowDown opening, date selection, callback idempotence, focus return');

    await key('ArrowDown');
    await key('ArrowRight', 'ArrowRight', 2); assert.equal(await activeDate(), '2024-02-02', 'modified arrow bypasses Calendar');
    await key('PageDown'); assert.equal(await activeDate(), '2024-03-02');
    await key('ArrowRight'); assert.equal(await activeDate(), '2024-03-03');
    await key('ArrowRight'); assert.equal(await activeDate(), '2024-03-03', 'upper bound');
    await click(dateButton('2024-03-04'));
    assert(await opened()); assert.equal(await selectedDate(), '2024-02-02', 'out of range press cannot commit/dismiss');
    await click(dateButton('2024-03-03'));
    assert(!await opened()); assert.equal(await selectedDate(), '2024-03-03'); assert(await active(trigger(0)));
    await evaluate('recipe.open(0)'); await key('PageUp'); await key('PageUp');
    await click(dateButton('2024-01-14')); assert(await opened()); assert.equal(await selectedDate(), '2024-03-03');
    await click(dateButton('2024-01-15')); assert.equal(await selectedDate(), '2024-01-15');
    checks.push('Gregorian month crossing, inclusive bounds and rejected disabled pointer selection');

    await key('ArrowDown');
    await evaluate(`window.consumeEscape = e => { if (e.key === 'Escape') e.preventDefault(); }; document.querySelector('${popup(0)}').addEventListener('keydown', window.consumeEscape);`);
    await key('Escape'); assert(await opened(), 'descendant preventDefault wins before document dismissal');
    await evaluate(`document.querySelector('${popup(0)}').removeEventListener('keydown', window.consumeEscape);`);
    await key('Escape'); assert(!await opened()); assert.equal(await selectedDate(), '2024-01-15'); assert(await active(trigger(0)));
    await evaluate('recipe.open(0); recipe.open(1); recipe.close(0)');
    assert(await opened(1)); assert.equal(await activeDate(), '2024-01-31', 'closing a covered picker leaves top focus intact');
    assert(await active('#picker-1 .calendar-day[tabindex="0"]'));
    await evaluate('recipe.open(0)');
    assert(await evaluate(`Number(getComputedStyle(document.querySelector('${popup(0)}')).zIndex) > Number(getComputedStyle(document.querySelector('${popup(1)}')).zIndex)`), 'reopened top paints above older popup after covered removal');
    await key('Escape'); assert(!await opened(0)); assert(await opened(1));
    await evaluate('recipe.close(1); recipe.open(0); recipe.open(1)');
    assert(await opened(0)); assert(await opened(1)); assert.equal(await evaluate('recipe.stack_len()'), 2);
    await key('Escape'); assert(!await opened(1)); assert(await opened(0), 'one Escape closes only the top picker');
    assert(await active(trigger(1))); assert.equal(await evaluate('recipe.stack_len()'), 1);
    await key('Escape'); assert(!await opened(0)); assert(await active(trigger(0)));
    await evaluate('recipe.open(0); recipe.foreign(true)'); await key('Escape');
    assert(await opened(), 'foreign top overlay suspends picker');
    await evaluate('recipe.foreign(false)'); await key('Escape'); assert(!await opened());
    await evaluate('recipe.open(0); recipe.foreign(true); window.releaseForeign=true');
    await key('Escape'); assert(await opened(), 'foreign capture dismissal cannot fall through to newly uncovered picker');
    assert.equal(await evaluate('recipe.stack_len()'), 1);
    await key('Escape'); assert(!await opened());
    await evaluate('recipe.open(0); recipe.foreign(true); window.releaseForeign=true');
    await click(dateButton('2024-01-14')); assert(await opened(), 'foreign outside-press dismissal cannot fall through');
    await key('Escape');
    checks.push('descendant Escape ordering, one topmost dismissal, foreign overlay suspension and same-event removal');

    await evaluate('recipe.open(0)'); await click('#after');
    assert(!await opened()); assert(await active('#after'), 'outside press preserves outside focus');
    assert.equal(await selectedDate(), '2024-01-15');
    await evaluate('recipe.open(0)'); await focus('#picker-0 .date-picker-clear'); await key('Tab');
    assert(!await opened()); assert(await active(trigger(1)), 'Tab exits nonmodal subtree');
    await evaluate('recipe.open(0)'); await focus('#picker-0 .calendar-previous'); await key('Tab', 'Tab', 8);
    assert(await active(trigger(0))); assert(await opened(), 'trigger belongs to owned subtree');
    await key('Tab', 'Tab', 8); assert(!await opened()); assert(await active('#before'));
    await evaluate('recipe.open(0)'); await focus('#picker-0 .date-picker-clear'); await key('Enter');
    assert(!await opened()); assert.equal(await selectedDate(), undefined); assert(await active(trigger(0)));
    const clearedCount = await count();
    await evaluate('recipe.open(0)'); await click('#picker-0 .date-picker-clear');
    assert(!await opened()); assert.equal(await count(), clearedCount, 'clearing empty value dismisses once without callback');
    checks.push('outside pointer focus, forward/reverse Tab, native Clear and empty Clear');

    await evaluate('recipe.select(0,2,21); recipe.open(0); recipe.set_disabled(0,true)');
    assert(!await opened()); assert.equal(await evaluate('recipe.open(0)'), false);
    await click(trigger(0)); assert(!await opened());
    assert.equal(await evaluate('recipe.select(0,2,20)'), false); assert.equal(await evaluate('recipe.clear(0)'), false);
    await evaluate('recipe.narrow_range(0)'); assert.equal(await selectedDate(), '2024-02-21');
    await evaluate('recipe.set_disabled(0,false); recipe.open(0)'); assert.equal(await activeDate(), '2024-02-21');
    await evaluate('recipe.close(0); recipe.select(1,1,20); recipe.set_disabled(1,true); recipe.narrow_range(1)');
    assert.equal(await selectedDate(1), undefined, 'structural repair works disabled');
    await evaluate('recipe.set_disabled(1,false); recipe.open(1)'); assert.equal(await activeDate(), '2024-02-20');
    await evaluate('recipe.close(1); recipe.open(0)'); await key('ArrowRight'); await key('Enter');
    assert.equal(await selectedDate(), '2024-02-22');
    checks.push('disabled host/trigger/clear guards, range repair, re-enabled deterministic focus');

    // External trigger invalidation is asynchronous MutationObserver work. Poll
    // a bounded wall-clock deadline, never assume a fixed delay is sufficient.
    const until = async (test, label) => {
      const deadline = Date.now() + 5000;
      while (!await test() && Date.now() < deadline) await delay(20);
      assert(await test(), label);
    };
    await evaluate('recipe.open(1)');
    await evaluate(`window.savedTrigger=document.querySelector('${trigger(1)}'); savedTrigger.remove();`);
    await until(async () => !await opened(1), 'detached trigger closes orphan');
    assert.equal(await evaluate('recipe.open(1)'), false, 'detached trigger cannot open programmatically');
    await evaluate(`document.querySelector('#picker-1 .mikui-date-picker').prepend(savedTrigger); recipe.open(1); savedTrigger.setAttribute('aria-disabled','true');`);
    await until(async () => !await opened(1), 'aria-disabled trigger closes orphan');
    assert.equal(await evaluate('recipe.open(1)'), false);
    await evaluate(`savedTrigger.removeAttribute('aria-disabled'); recipe.open(1); savedTrigger.hidden=true;`);
    await until(async () => !await opened(1), 'hidden trigger closes orphan');
    await evaluate('savedTrigger.hidden=false; recipe.open(1); recipe.close(1)');
    assert(await active(trigger(1)), 'restored live trigger receives focus');
    await evaluate(`recipe.open(1); document.querySelector('${popup(1)}').addEventListener('click', () => { savedTrigger.disabled=true; }, {once:true,capture:true});`);
    await click(dateButton('2024-02-20',1));
    assert(!await opened(1)); assert(!await active(trigger(1)), 'selection never restores a trigger invalidated during the same click');
    await evaluate('savedTrigger.disabled=false; recipe.open(1); savedTrigger.remove(); document.body.append(savedTrigger);');
    await until(async () => !await opened(1), 'trigger moved outside its owned subtree is stale');
    assert.equal(await evaluate('recipe.open(1)'), false);
    await evaluate(`document.querySelector('#picker-1 .mikui-date-picker').prepend(savedTrigger);`);
    checks.push('removed, moved, aria-disabled and hidden trigger invalidation, same-click stale focus return and recovery');
    await evaluate('recipe.open(0)');
    const ax = await send('Accessibility.getFullAXTree');
    assert(ax.nodes.some(n => !n.ignored && n.role?.value === 'button' && n.name?.value === '2024-02-22'), 'ISO button name in AX tree');
    assert(ax.nodes.some(n => !n.ignored && n.role?.value === 'button' && n.name?.value === 'Date 1: 2024-02-22'), 'trigger AX name includes selected value');
    assert.equal(await evaluate(`document.querySelectorAll('#picker-0 .calendar-day[tabindex="0"]').length`),1);
    await evaluate(`window.stableDay=document.querySelector('#picker-0 .calendar-day[tabindex="0"]')`);
    await send('Emulation.setDeviceMetricsOverride', {width:360,height:640,deviceScaleFactor:1,mobile:false});
    await until(async () => evaluate(`(() => { const r=document.querySelector('${popup(0)}').getBoundingClientRect(); return r.left >= 0 && r.top >= 0 && r.right <= innerWidth && r.bottom <= innerHeight; })()`), 'popup fits narrow viewport after resize');
    assert(await evaluate(`stableDay===document.querySelector('#picker-0 .calendar-day[tabindex="0"]')`), 'Calendar nodes stay stable');
    assert.equal(await activeDate(), '2024-02-22');
    await send('Emulation.setDeviceMetricsOverride', {width:800,height:600,deviceScaleFactor:1,mobile:false});
    checks.push('viewport resize placement and stable focused Calendar nodes');
    const shot = await send('Page.captureScreenshot', {format:'png', captureBeyondViewport:true});
    await writeFile(resolve(target,'date-picker.png'), Buffer.from(shot.data,'base64'));
    const inputs = await evaluate('window.inputEvents');
    assert(inputs.some(e => e.click && e.trusted), 'trusted click');
    assert(inputs.some(e => e.key === 'ArrowRight' && e.trusted && e.prevented), 'trusted consumed arrow');
    await evaluate(`window.oldRegion=document.querySelector('#picker-1 .mikui-date-picker'); window.oldDay=oldRegion.querySelector('.calendar-day[tabindex="0"]'); recipe.open(1); recipe.dispose_last(); document.querySelector('#picker-1').append(oldRegion);`);
    assert.equal(await evaluate('recipe.stack_len()'), 1, 'drop removes only its own stack entry');
    await focus(trigger(1)); await key('Enter');
    assert.equal(await evaluate(`oldRegion.querySelector('.date-picker-trigger').getAttribute('aria-expanded')`), 'false', 'retained trigger has no listener');
    await evaluate(`oldRegion.querySelector('.date-picker-popup').hidden=false; oldDay.focus();`);
    const staleDate = await activeDate(); await key('ArrowRight');
    assert.equal(await activeDate(), staleDate, 'retained Calendar has no stale listeners');
    await evaluate('recipe.unmount()');
    await focus('#before'); await key('Escape'); await click('#after');
    checks.push('drop removes only owned entry, retained trigger/Calendar inert, last-owner listener teardown');
    assert.deepEqual(browserErrors, [], 'no browser exceptions or Rust errors');
    await writeFile(resolve(target,'report.json'), JSON.stringify({browser:browser.product, executable:chrome, extraArgs:(process.env.CHROME_EXTRA_ARGS || ''), checks, inputEvents:inputs},null,2));
    console.log(`PASS: Date Picker ${checks.length} trusted Chrome check groups`);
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
      await rm(dir, { recursive: true, force: true });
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
