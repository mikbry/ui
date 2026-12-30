// Dedicated actual Chrome fixture for #583. Node 22+, no npm dependencies.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { createServer } from 'node:http';
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { basename, isAbsolute, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { setTimeout as delay } from 'node:timers/promises';
const root = fileURLToPath(new URL('../..', import.meta.url));
const responsive = process.argv.includes('--responsive');
const target = resolve(root, responsive ? 'target/sheet-dom-responsive' : 'target/sheet-dom-browser');
const parity = process.argv.includes('--parity');
const inlineResources = process.argv.includes('--inline-resources');
await mkdir(target, { recursive: true });
await readFile(resolve(root, 'target/sheet-dom-pkg/sheet_dom_bg.wasm'));
const chrome = process.env.CHROME_BIN || (process.platform === 'darwin'
  ? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome' : 'google-chrome');
const server = createServer(async (request, response) => {
  try {
    const path = new URL(request.url, 'http://localhost').pathname;
    const files = {
      '/': ['examples/sheet-dom/index.html', 'text/html'],
      '/pkg/sheet_dom.js': ['target/sheet-dom-pkg/sheet_dom.js', 'text/javascript'],
      '/pkg/sheet_dom_bg.wasm': ['target/sheet-dom-pkg/sheet_dom_bg.wasm', 'application/wasm'],
      '/reference': ['examples/sheet-dom/reference/index.html', 'text/html'],
      '/reference.js': ['target/sheet-reference/reference.js', 'text/javascript'],
      '/reference.css': ['target/sheet-reference/reference.css', 'text/css'],
      '/tokens.css': ['target/sheet-reference/tokens.css', 'text/css'],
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
  const send = async (method, params = {}) => {
    if (inlineResources && method === 'Page.navigate') {
      const { inlineNavigation } = await import('./inline-resources.mjs');
      params={...params,url:await inlineNavigation(root,params.url)};
    }
    return new Promise((resolve, reject) => {
      const id = ++nextId;
      const timer = setTimeout(() => { pending.delete(id); reject(Error(`${method} timed out`)); }, 10000);
      pending.set(id, { resolve, reject, timer });
      ws.send(JSON.stringify({ id, method, params }));
    });
  };
  const evaluate = async expression => {
    const { result, exceptionDetails } = await send('Runtime.evaluate', { expression, returnByValue: true, awaitPromise:true });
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
    if (isAbsolute(chrome)) browser.binary={name:basename(chrome),sha256:createHash('sha256').update(await readFile(chrome)).digest('hex')};
    browser.delivery=inlineResources?'inlined fixture resources (data URL)':'loopback HTTP';
    browser.launchFlags=['--headless=new', '--disable-component-update', '--disable-background-networking', '--disable-gpu',...(process.env.CHROME_EXTRA_ARGS || '').split(/\s+/).filter(Boolean)];
    await send('Page.enable');
    await send('Runtime.enable');
    if (parity) {
      const { measureSheet } = await import('./measure-parity.mjs');
      await measureSheet({ send, evaluate, browser, browserErrors, origin, root });
      return;
    }
    await send('Page.navigate', { url: origin + (responsive ? '/?presentation=responsive' : '') });
    const deadlineReady = Date.now() + 30000;
    while (!await evaluate('!!window.recipe') && Date.now() < deadlineReady) await delay(50);
    assert(await evaluate('!!window.recipe'), 'WASM recipe mounted');
    await evaluate(`window.inputEvents = []; document.addEventListener('keydown', e => {
      window.inputEvents.push({key:e.key, shift:e.shiftKey, target:e.target.id || e.target.tagName, trusted:e.isTrusted, prevented:e.defaultPrevented});
    }, true); document.addEventListener('click', e => window.inputEvents.push({click:true, trusted:e.isTrusted}));`);
    const key = async (key, code = key, modifiers = 0) => {
      const windowsVirtualKeyCode = key === 'Escape' ? 27 : key === 'Tab' ? 9 : key === 'Enter' ? 13 : key === ' ' ? 32 : 0;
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
    await send('Emulation.setDeviceMetricsOverride', {width:800,height:600,deviceScaleFactor:1,mobile:false});
    const dialog = side => `dialog[data-side="${side}"]`;
    const closeButton = side => `${dialog(side)} [data-sheet-close]`;
    const bounds = selector => evaluate(`(() => {const r=document.querySelector(${JSON.stringify(selector)}).getBoundingClientRect();return {x:r.x,y:r.y,w:r.width,h:r.height};})()`);
    const edges = [];
    for (const [index,side] of ['right','left','top','bottom'].entries()) {
      await click('#open-'+side);
      assert(await evaluate(`recipe.is_open(${index})`), side+' trigger opens Rust model');
      assert(await active(closeButton(side)), 'initial focus belongs to Close');
      const r=await bounds(dialog(side));
      const expected={right:{x:responsive?416:480,y:0,w:responsive?384:320,h:600},left:{x:0,y:0,w:responsive?384:320,h:600},top:{x:0,y:0,w:800,h:280},bottom:{x:0,y:320,w:800,h:280}}[side];
      for (const key of ['x','y','w','h']) assert(Math.abs(r[key]-expected[key])<1, side+' '+key);
      edges.push({side,...r});
      await key('Tab'); assert(await active('#'+side+'-input'));
      await send('Input.insertText',{text:'!'});
      assert((await evaluate(`document.querySelector('#${side}-input').value`)).includes('!'),'native input editing remains owned by content');
      await key('Tab'); assert(await active('#'+side+'-action'));
      await key('Tab'); assert(await active(closeButton(side)), 'Tab wraps past disabled content');
      await key('Tab','Tab',8); assert(await active('#'+side+'-action'), 'Shift+Tab wraps');
      await evaluate(`document.querySelector('#before').focus()`);
      assert(await evaluate(`document.querySelector(${JSON.stringify(dialog(side))}).contains(document.activeElement)`), 'background focus is inert');
      await key('Escape');
      assert(!await evaluate(`recipe.is_open(${index})`));
      assert(await active('#open-'+side), 'Escape restores trigger');
    }
    // Compare the owned cycle with Chrome's native traversal of the same
    // light-DOM content. All traversal below uses trusted CDP key events.
    const nativeContent = `
      <button id="order-two" tabindex="2">Two</button>
      <button id="order-one" tabindex="1">One</button>
      <button id="order-two-peer" tabindex="2">Two peer</button>
      <button id="order-last-positive" tabindex="32767">Last positive</button>
      <button id="cycle-start">Start</button>
      <details><summary id="native-summary">Details</summary><button id="closed-child">Hidden child</button></details>
      <details open><summary id="open-summary">Open</summary><summary id="extra-summary">Extra summary</summary></details>
      <summary id="orphan-summary">Not a disclosure</summary>
      <div id="editable" contenteditable>Editable
        <span id="inherited-editable">Inherited</span>
        <span id="invalid-editable" contenteditable="invalid">Inherited invalid value</span>
        <div id="nested-editable" contenteditable="true">Nested</div>
        <div id="explicit-nested" contenteditable="true" tabindex="0">Explicit nested</div>
        <div contenteditable="false"><span id="inherited-noneditable">Non-editable</span>
          <div id="editing-island" contenteditable="true">Island</div>
        </div>
      </div>
      <div id="plain-editable" contenteditable="plaintext-only">Plain text</div>
      <div id="negative-editable" contenteditable="true" tabindex="-1">Negative</div>
      <div contenteditable="false"><div id="invalid-inherited" contenteditable="invalid">Not editable</div></div>
      <a id="native-link" href="#">Link</a>
      <button disabled tabindex="1">Disabled</button>
      <fieldset disabled><legend><button id="legend-button">Legend exception</button></legend><button tabindex="1">Disabled by fieldset</button></fieldset>
      <div hidden><button tabindex="1">Hidden</button></div>
      <div style="display:none"><div contenteditable="true">Hidden editor</div></div>
      <div style="visibility:hidden"><button tabindex="1">Invisible</button></div>
      <div inert><button tabindex="1">Inert</button><div contenteditable="true">Inert editor</div></div>
      <button tabindex="-1">Negative</button>
      <button id="cycle-end">End</button>`;
    const nativeOrder = ['order-one', 'order-two', 'order-two-peer', 'order-last-positive', 'cycle-start',
      'native-summary', 'open-summary', 'editable', 'explicit-nested',
      'editing-island', 'plain-editable', 'native-link', 'legend-button', 'cycle-end'];
    await evaluate(`window.probe=document.createElement('dialog');
      probe.innerHTML=${JSON.stringify(nativeContent)}; document.body.append(probe); probe.showModal();`);
    const traverse = async (order, backwards = false) => {
      for (const id of order) {
        await key('Tab', 'Tab', backwards ? 8 : 0);
        assert(await active('#'+id), `${backwards ? 'backward' : 'forward'} Tab expected ${id}; got ${await evaluate('document.activeElement?.outerHTML')}`);
      }
    };
    await focus('#order-one');
    await traverse(nativeOrder.slice(1));
    await traverse(nativeOrder.slice(0, -1).reverse(), true);
    await evaluate('probe.close();probe.remove()');
    await evaluate(`window.extra=document.createElement('section'); extra.innerHTML=${JSON.stringify(nativeContent)};
      document.querySelector(${JSON.stringify(dialog('right'))}).append(extra);recipe.open(0);`);
    const sheetOrder = [...nativeOrder.slice(0, 4), 'owned-close', 'right-input', 'right-action', ...nativeOrder.slice(4)];
    await evaluate(`document.querySelector(${JSON.stringify(closeButton('right'))}).id='owned-close'`);
    await focus('#order-one');
    await traverse([...sheetOrder.slice(1), sheetOrder[0]]);
    await traverse([...sheetOrder.slice(1).reverse(), sheetOrder[0]], true);
    await focus('#plain-editable'); await send('Input.insertText', {text:'typed'});
    assert((await evaluate(`document.querySelector('#plain-editable').textContent`)).includes('typed'), 'native contenteditable editing');
    // Host edits are reflected on the very next key press.
    await evaluate(`document.querySelector('#editable').contentEditable='false';
      document.querySelector('#native-summary').closest('details').open=true;`);
    await focus('#native-summary'); await key('Tab'); assert(await active('#closed-child'));
    await focus('#open-summary'); await key('Tab'); assert(await active('#nested-editable'), 'nested editor becomes a new editing host');
    await key('Tab', 'Tab', 8); assert(await active('#open-summary'), 'non-editable ancestor and inherited descendants are skipped');
    await key('Escape'); await evaluate('extra.remove()');
    // A scrollable background has a smaller CSS layout viewport when native
    // scrollbars consume space. The panel must fit that viewport too.
    await evaluate(`document.body.style.minHeight='1200px';recipe.open(0)`);
    const scrolled=await bounds(dialog('right'));
    assert.equal(scrolled.x+scrolled.w,await evaluate('document.documentElement.clientWidth'));
    await key('Escape'); await evaluate(`document.body.style.minHeight=''`);
    await focus('#open-right'); await key('Enter'); assert(await evaluate('recipe.is_open(0)'));
    await key('Escape'); await key(' ','Space'); assert(await evaluate('recipe.is_open(0)'), 'native Space trigger');
    await click(closeButton('right')); assert(!await evaluate('recipe.is_open(0)'));
    assert(await active('#open-right'), 'Close restores trigger');
    assert((await evaluate(`document.querySelector('#right-input').value`)).includes('!'),'reopen retains content');
    const closedAX=(await send('Accessibility.getFullAXTree')).nodes.filter(n=>!n.ignored);
    assert(!closedAX.some(n=>n.role?.value==='dialog'),'closed sheets are excluded from AX');
    await click('#open-right');
    const ax=(await send('Accessibility.getFullAXTree')).nodes.filter(n=>!n.ignored);
    assert(ax.some(n=>n.role?.value==='dialog' && n.name?.value==='right settings'), 'AX named dialog');
    assert(ax.some(n=>n.role?.value==='button' && n.name?.value==='Close'), 'AX named close');
    assert(!ax.some(n=>n.name?.value==='Before'), 'AX background is inert');
    // Outside primary press must dismiss without activating the host beneath it.
    await click('#before'); assert(!await evaluate('recipe.is_open(0)'));
    assert.equal(await evaluate('window.hostActions'),0,'outside press does not click through');
    assert(await active('#open-right'));
    await click('#open-disabled'); assert(!await evaluate('recipe.is_open(4)'));
    await evaluate('recipe.disable(0,true)'); await click('#open-right'); assert(!await evaluate('recipe.is_open(0)'));
    await evaluate('recipe.open(0)'); assert(await evaluate('recipe.is_open(0)'), 'host opening bypasses disabled trigger');
    await evaluate('recipe.close(0)'); assert(!await active('#open-right'), 'disabled ARIA trigger is not restored');
    await evaluate('recipe.disable(0,false)');
    // An absent trigger returns to the previously active host control.
    await focus('#after'); await evaluate('recipe.open(5)');
    await key('Escape'); assert(await active('#after'), 'absent trigger restores previous focus');
    // Queued native close events from the previous life cannot close a reopen.
    await evaluate('recipe.open(0);recipe.close(0);recipe.open(0)'); await delay(50);
    assert(await evaluate('recipe.is_open(0)'));
    await send('Emulation.setDeviceMetricsOverride',{width:240,height:180,deviceScaleFactor:1,mobile:false});
    await delay(50); const small=await bounds(dialog('right'));
    const smallViewport=await evaluate('({w:document.documentElement.clientWidth,h:document.documentElement.clientHeight})');
    const smallWidth=responsive?smallViewport.w*.75:smallViewport.w;
    assert(Math.abs(small.x-(smallViewport.w-smallWidth))<.02 && small.y===0 && Math.abs(small.w-smallWidth)<.02 && small.h===smallViewport.h, 'small viewport fits layout area excluding root scrollbars');
    assert(await evaluate(`document.querySelector('dialog[data-side=right]').scrollHeight > 180`), 'overflow stays scrollable');
    await key('Escape');
    await send('Emulation.setDeviceMetricsOverride',{width:800,height:600,deviceScaleFactor:1,mobile:false});
    await evaluate('recipe.open(0)');
    const shot=await send('Page.captureScreenshot',{format:'png'});
    await writeFile(resolve(target,'sheet.png'),Buffer.from(shot.data,'base64'));
    // Disabling/removing the trigger while open cannot restore invalid focus.
    await evaluate(`document.querySelector('#open-right').disabled=true`); await key('Escape');
    assert(!await active('#open-right'));
    await evaluate(`document.querySelector('#open-right').disabled=false;recipe.open(0);document.querySelector('#open-right').remove()`);
    await key('Escape'); assert(!await evaluate('recipe.is_open(0)'));
    await focus('#after'); await evaluate('recipe.open(5)');
    await evaluate(`window.retained=Array.from(document.querySelectorAll('dialog')); recipe.unmount(); retained.forEach(e=>document.body.append(e));`);
    assert(await active('#after'), 'drop of open owner restores focus');
    assert(!await evaluate(`retained.some(e=>e.open)`), 'drop closes all dialogs');
    await click('#open-left');
    assert(!await evaluate(`retained.some(e=>e.open)`), 'retained trigger has no stale listener');
    assert.equal(await evaluate(`document.querySelector('#open-left').getAttribute('aria-controls')`),null,'drop removes owned ARIA reference');
    assert.equal(await evaluate(`document.querySelectorAll('style').length`),1,'owner styles cleaned');
    await send('Emulation.setDeviceMetricsOverride',{width:360,height:480,deviceScaleFactor:1,mobile:false});
    await delay(50);
    assert(!await evaluate(`retained.some(e=>e.open)`), 'resize after drop has no stale owner');
    const inputs=await evaluate('window.inputEvents');
    assert(inputs.some(e=>e.click && e.trusted),'trusted pointer');
    assert(inputs.some(e=>e.key==='Escape' && e.trusted),'trusted Escape');
    assert.deepEqual(browserErrors,[],'no browser exceptions or Rust errors');
    assert(inputs.filter(e=>e.key==='Tab').every(e=>e.trusted), 'every Tab is trusted');
    await writeFile(resolve(target,'report.json'),JSON.stringify({browser,presentation:responsive?'responsive':'fixed',checks:'PASS',edges,nativeOrder,sheetOrder,inputEvents:inputs},null,2));
    console.log('PASS: Sheet four edges, named modal AX, trusted keyboard/pointer, focus ownership/wrap/restore, outside press, disabled/absent/removed trigger, resize/scroll, reopen and teardown');
  } catch (error) {
    await writeFile(resolve(target,'chrome-error.log'), stderr.replaceAll(root,'<workspace>').replaceAll(process.env.HOME || '\0','<user>'));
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
