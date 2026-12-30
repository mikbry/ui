// Dedicated actual Chrome fixture for #583. Node 22+, no npm dependencies.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { setTimeout as delay } from 'node:timers/promises';
const root = fileURLToPath(new URL('../..', import.meta.url));
const target = resolve(root, 'target/carousel-dom-browser');
await mkdir(target, { recursive: true });
await readFile(resolve(root, 'target/carousel-dom-pkg/carousel_dom_bg.wasm'));
const chrome = process.env.CHROME_BIN || (process.platform === 'darwin'
  ? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome' : 'google-chrome');
const server = createServer(async (request, response) => {
  try {
    const path = new URL(request.url, 'http://localhost').pathname;
    const files = {
      '/': ['examples/carousel-dom/index.html', 'text/html'],
      '/pkg/carousel_dom.js': ['target/carousel-dom-pkg/carousel_dom.js', 'text/javascript'],
      '/pkg/carousel_dom_bg.wasm': ['target/carousel-dom-pkg/carousel_dom_bg.wasm', 'application/wasm'],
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
    await send('Page.navigate', { url: origin });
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
    assert.deepEqual(await evaluate(`Array.from(document.querySelectorAll('section')).map(e => ({
      role:e.getAttribute('role'), description:e.getAttribute('aria-roledescription'), label:e.getAttribute('aria-label')
    }))`), ['horizontal','vertical','empty','single','disabled'].map(id => ({role:'region',description:'carousel',label:id+' landscapes'})));
    assert.equal(await evaluate(`document.querySelectorAll('#horizontal [aria-roledescription=slide]').length`), 1);
    assert.equal(await evaluate(`document.querySelector('#horizontal [aria-roledescription=slide]').getAttribute('aria-label')`), '1 of 3');
    assert.equal(await evaluate(`document.querySelector('#horizontal button').getAttribute('aria-disabled')`), 'true');
    await focus('#before'); await key('Tab');
    assert(await active('#horizontal .mikui-carousel-navigation'));
    await key('ArrowRight'); assert.equal(await selected(0), 1);
    await key('ArrowDown'); assert.equal(await selected(0), 1);
    await key('End'); assert.equal(await selected(0), 2);
    await key('ArrowRight'); assert.equal(await selected(0), 2);
    await key('Home'); assert.equal(await selected(0), 0);
    await key('End', 'End', 2); assert.equal(await selected(0), 0, 'Ctrl+End belongs to host');
    await key('Tab'); assert(await active('#horizontal button:first-child'));
    await key('Tab'); assert(await active('#horizontal button:last-child'));
    await key('Enter'); assert.equal(await selected(0), 1);
    assert(await active('#horizontal button:last-child'), 'next retains focus');
    await key(' ', 'Space'); assert.equal(await selected(0), 2);
    await key('Enter'); assert.equal(await selected(0), 2);
    assert(await active('#horizontal button:last-child'), 'boundary retains focus');
    await key('Tab'); assert(await active('#horizontal input'));
    await key('Home'); await key('ArrowLeft'); assert.equal(await selected(0), 2, 'editing keys bypass carousel');
    await key('Tab'); assert(await active('#horizontal .mikui-carousel-viewport button'));
    await key('Tab'); assert(await active('#vertical .mikui-carousel-navigation'), 'Tab leaves slide');
    await key('Tab', 'Tab', 8); assert(await active('#horizontal .mikui-carousel-viewport button'), 'Shift+Tab returns');
    await focus('#horizontal input'); await evaluate('recipe.select(0, 0)');
    assert(await active('#horizontal .mikui-carousel-navigation'), 'host selection recovers focus');
    await click('#horizontal .mikui-carousel-navigation button:last-child');
    assert.equal(await selected(0), 1, 'trusted pointer reaches Rust');
    await focus('#vertical .mikui-carousel-navigation');
    await key('ArrowUp'); assert.equal(await selected(1), 2, 'vertical loop previous');
    await key('ArrowDown'); assert.equal(await selected(1), 0, 'vertical loop next');
    await key('ArrowRight'); assert.equal(await selected(1), 0);
    await key('End'); assert.equal(await selected(1), 2);
    await key('Home'); assert.equal(await selected(1), 0);
    for (const [id,index,expected] of [['empty',2,undefined],['single',3,0],['disabled',4,0]]) {
      await focus('#'+id+' .mikui-carousel-navigation'); await key('End'); await key('ArrowRight');
      await click('#'+id+' .mikui-carousel-navigation button:last-child');
      assert.equal(await selected(index), expected, id+' selection');
      assert.equal(await evaluate(`Array.from(document.querySelectorAll('#${id} .mikui-carousel-navigation button')).every(e => e.getAttribute('aria-disabled') === 'true')`), true);
    }
    await evaluate('recipe.set_disabled(0,true)');
    await focus('#horizontal .mikui-carousel-navigation'); await key('End');
    await evaluate('recipe.select(0,2)'); assert.equal(await selected(0), 1);
    await evaluate('recipe.set_disabled(0,false)'); await key('End'); assert.equal(await selected(0), 2);
    const ax = await send('Accessibility.getFullAXTree');
    const nodes = ax.nodes.filter(n => !n.ignored);
    assert(nodes.some(n => n.role?.value === 'region' && n.name?.value === 'horizontal landscapes'), 'AX region name');
    assert(nodes.some(n => n.role?.value === 'button' && n.name?.value === 'Next slide' && n.properties?.some(p => p.name === 'disabled' && p.value.value)), 'AX disabled control');
    assert(!nodes.some(n => n.name?.value?.includes('horizontal slide 1 notes')), 'inactive slide excluded from AX');
    assert(nodes.some(n => n.name?.value?.includes('horizontal slide 3 notes')), 'selected slide in AX');
    const shot = await send('Page.captureScreenshot', {format:'png', captureBeyondViewport:true});
    await writeFile(resolve(target,'carousel.png'), Buffer.from(shot.data,'base64'));
    const inputs = await evaluate('window.inputEvents');
    assert(inputs.some(e => e.click && e.trusted), 'trusted click');
    assert(inputs.some(e => e.key === 'ArrowRight' && e.trusted && e.prevented), 'trusted consumed arrow');
    assert(inputs.some(e => e.key === 'ArrowDown' && e.trusted && !e.prevented), 'other axis preserved');
    await evaluate(`window.oldRegion=document.querySelector('#horizontal'); recipe.unmount(); document.body.append(oldRegion);`);
    await focus('#horizontal .mikui-carousel-navigation'); await key('ArrowLeft');
    assert.equal(await evaluate(`oldRegion.querySelector('[aria-roledescription=slide]').getAttribute('aria-label')`), '3 of 3', 'retained DOM has no stale listeners');
    assert.equal(await evaluate(`document.querySelectorAll('section').length`), 1, 'all owners detached');
    assert.deepEqual(browserErrors, [], 'no browser exceptions or Rust errors');
    await writeFile(resolve(target,'report.json'), JSON.stringify({browser:browser.product, checks:'PASS', inputEvents:inputs},null,2));
    console.log('PASS: DOM/AX labels, trusted pointer and keyboard, Tab/Shift+Tab, orientation, boundaries, looping, disabled/empty/single, focus recovery, teardown');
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
