// #204 selectable DOM plain-font proof. Node 22+, Chrome, no npm dependencies.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { setTimeout as delay } from 'node:timers/promises';

const root = fileURLToPath(new URL('../..', import.meta.url));
const target = resolve(root, 'target/plain-font-probe');
await mkdir(target, { recursive: true });
const chrome = process.env.CHROME_BIN || (process.platform === 'darwin'
  ? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome' : 'google-chrome');
const packageDir = resolve(root, process.env.PLAIN_FONT_PKG_DIR || 'target/plain-font-pkg');
await readFile(resolve(packageDir, 'web_recipe_smoke_bg.wasm'));
const html = await readFile(new URL('./plain-font.html', import.meta.url), 'utf8');
const css = await readFile(resolve(root, 'crates/web/styles.css'), 'utf8');
const palette = await readFile(resolve(root, 'crates/web/plain-font.css'), 'utf8');
const server = createServer(async (request, response) => {
  try {
    const url = new URL(request.url, 'http://localhost');
    if (url.pathname === '/plain-font.html') {
      response.setHeader('Content-Type', 'text/html');
      response.end(url.searchParams.has('regressed') ? html.replace('/plain-font.css', '/plain-font.css?regressed') : html);
    } else if (url.pathname === '/styles.css') {
      response.setHeader('Content-Type', 'text/css');
      response.end(css);
    } else if (url.pathname === '/plain-font.css') {
      response.setHeader('Content-Type', 'text/css');
      response.end(url.searchParams.has('regressed') ? '' : palette);
    } else if (url.pathname === '/decorative.otf') {
      response.setHeader('Content-Type', 'font/otf');
      response.end(await readFile(resolve(root, 'crates/text/tests/fixtures/cff/MikuiSerifFixture-BoldItalic.otf')));
    } else if (['/pkg/web_recipe_smoke.js', '/pkg/web_recipe_smoke_bg.wasm'].includes(url.pathname)) {
      response.setHeader('Content-Type', url.pathname.endsWith('.wasm') ? 'application/wasm' : 'text/javascript');
      response.end(await readFile(resolve(packageDir, url.pathname.split('/').pop())));
    } else response.writeHead(404).end();
  } catch (error) { response.writeHead(500).end(String(error)); }
});
await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
const origin = `http://127.0.0.1:${server.address().port}`;
if (process.argv.includes('--serve')) {
  console.log(`Plain font fixture: ${origin}/plain-font.html`);
  await new Promise(() => {});
}

async function run(regressed = false) {
  const dir = await mkdtemp(resolve(target, 'chrome-'));
  let stderr = '', ws, child;
  const pending = new Map();
  let nextId = 0;
  const send = (method, params = {}) => new Promise((resolve, reject) => {
    const id = ++nextId;
    const timer = setTimeout(() => { pending.delete(id); reject(Error(`${method} timed out`)); }, 10000);
    pending.set(id, { resolve, reject, timer });
    ws.send(JSON.stringify({ id, method, params }));
  });
  const evaluate = async expression => {
    const { result, exceptionDetails } = await send('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true });
    assert(!exceptionDetails, JSON.stringify(exceptionDetails));
    return result.value;
  };
  try {
    child = spawn(chrome, ['--headless=new', '--disable-component-update', '--disable-background-networking', '--no-first-run', '--no-default-browser-check',
      '--window-size=1280,1050', '--disable-gpu', ...(process.env.CHROME_EXTRA_ARGS || '').split(/\s+/).filter(Boolean), '--remote-debugging-port=0', `--user-data-dir=${dir}`, 'about:blank']);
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
      if (!call) return;
      pending.delete(message.id); clearTimeout(call.timer);
      if (message.error) call.reject(Error(JSON.stringify(message.error))); else call.resolve(message.result);
    });
    const browser = (await send('Browser.getVersion')).product;
    await send('Page.enable');
    await send('Page.navigate', { url: `${origin}/plain-font.html${regressed ? '?regressed' : ''}` });
    let ready;
    const mountDeadline = Date.now() + 30000;
    while (Date.now() < mountDeadline) {
      ready = await evaluate('document.documentElement.dataset.smoke');
      if (ready) break;
      await delay(100);
    }
    assert.equal(ready, 'ready', await evaluate('document.body.innerText'));
    const reload = async () => {
      await evaluate("document.documentElement.dataset.smoke='reloading'");
      await send('Page.reload');
      const deadline = Date.now() + 30000;
      while (Date.now() < deadline) {
        const state = await evaluate('document.documentElement?.dataset.smoke');
        if (state === 'ready') return;
        if (state === 'fail') assert.fail(await evaluate('document.body.innerText'));
        await delay(100);
      }
      assert.fail('Fixture did not remount after reload');
    };
    await send('DOM.enable');
    await send('CSS.enable');
    const fonts = async selector => {
      const { root } = await send('DOM.getDocument');
      const { nodeId } = await send('DOM.querySelector', { nodeId: root.nodeId, selector });
      return (await send('CSS.getPlatformFontsForNode', { nodeId })).fonts;
    };
    const key = async (key, code, windowsVirtualKeyCode) => {
      await send('Input.dispatchKeyEvent', { type:'keyDown', key, code, windowsVirtualKeyCode });
      await send('Input.dispatchKeyEvent', { type:'keyUp', key, code, windowsVirtualKeyCode });
    };
    const click = async selector => {
      const p = await evaluate(`(() => {
        const el=document.querySelector(${JSON.stringify(selector)});
        el.scrollIntoView({block:'center',behavior:'instant'});
        const r=el.getBoundingClientRect(), x=r.x+r.width/2, y=r.y+r.height/2;
        if(!el.contains(document.elementFromPoint(x,y))) throw Error('hit target mismatch');
        return {x,y};
      })()`);
      await send('Input.dispatchMouseEvent', { type:'mousePressed', ...p, button:'left', clickCount:1 });
      await send('Input.dispatchMouseEvent', { type:'mouseReleased', ...p, button:'left', clickCount:1 });
    };
    const settle = () => evaluate('document.fonts.ready.then(() => new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r))))');
    const sample = async label => {
      await settle();
      const state=await evaluate(`(() => {
        const selectors=['.story','.font-action','#font-field','.body-copy','.outside','.hud-font','.font-switch'];
        const styles=Object.fromEntries(selectors.map(s=>{
          const el=document.querySelector(s), c=getComputedStyle(el), r=el.getBoundingClientRect();
          return [s,{font:c.fontFamily,weight:c.fontWeight,style:c.fontStyle,
            outline:c.outline,focusVisible:el.matches(':focus-visible'),
            x:r.x,y:r.y,width:r.width,height:r.height,scrollWidth:el.scrollWidth,clientWidth:el.clientWidth}];
        }));
        const range=document.createRange();range.selectNodeContents(document.querySelector('.story'));
        return {plain:document.documentElement.classList.contains('mikui-plain-font'),
          pressed:document.querySelector('.font-switch').getAttribute('aria-pressed'),
          storage:(()=>{try{return localStorage.getItem('mikui-font-mode')}catch{return 'denied'}})(),
          styles,lines:[...range.getClientRects()].map(r=>({x:r.x,y:r.y,width:r.width,height:r.height})),
          field:document.querySelector('#font-field').value,events:document.querySelector('#events').textContent,
          focused:document.activeElement?.className,viewport:{width:innerWidth,height:innerHeight},
          scrollY,zoom:document.body.style.zoom||'1',overflow:document.documentElement.scrollWidth>innerWidth};
      })()`);
      state.label=label;
      state.paintedFonts={story:await fonts('.story'),action:await fonts('.font-action'),field:await fonts('#font-field')};
      return state;
    };
    const decorative = state => {
      assert(state.paintedFonts.story.some(f=>f.isCustomFont && f.glyphCount>0 && f.postScriptName==='MikuiSerifFixture-BoldItalic'), `registered decorative face actually paints glyphs: ${JSON.stringify(state.paintedFonts.story)}`);
    };
    const plain = state => {
      assert(state.plain && state.pressed==='true');
      for(const s of ['.story','.font-action','#font-field']) {
        assert.match(state.styles[s].font,/system-ui/);
        // Single-line inputs keep their native horizontal text scrolling.
        if(s!=='#font-field') assert(state.styles[s].scrollWidth<=state.styles[s].clientWidth+1, `${s} no horizontal clipping`);
      }
      for(const face of Object.values(state.paintedFonts)) {
        assert(face.some(f=>f.glyphCount>0 && !f.isCustomFont),'system face actually paints glyphs');
        assert(!face.some(f=>f.isCustomFont && f.glyphCount>0),'decorative face replaced');
      }
      assert(!state.overflow,'document reflows within viewport');
    };
    const evidence=[];
    const screenshot=async label=>{
      const {cssContentSize}=await send('Page.getLayoutMetrics');
      const shot=await send('Page.captureScreenshot',{format:'png',captureBeyondViewport:true,
        clip:{...cssContentSize,scale:1}});
      await writeFile(resolve(target,`${label}.png`),Buffer.from(shot.data,'base64'));
    };
    if(regressed) {
      await click('.font-switch');
      const state=await sample('missing recipe');
      assert(state.plain && state.storage==='plain');
      assert.throws(()=>plain(state),'preference/class alone must fail actual face check');
      decorative(state);
      return {browser,negativeControl:'pass',state};
    }
    for(const stored of [null,'broken','authored','plain']) {
      await evaluate(stored===null ? "localStorage.removeItem('mikui-font-mode')" : `localStorage.setItem('mikui-font-mode',${JSON.stringify(stored)})`);
      await reload();
      const state=await sample(`fresh ${stored}`);
      assert.equal(state.plain,stored==='plain');
      if(stored==='plain') plain(state); else decorative(state);
      evidence.push(state);
    }
    // Existing peer, later peer and stale storage cannot reset live selection.
    assert.equal(await evaluate("window.fontPeer('new')"),true);
    await click('.font-switch');
    assert.equal(await evaluate("window.fontPeer('mount')"),false);
    await click('.font-switch');
    assert.equal(await evaluate("window.fontPeer('theme')"),true);
    await evaluate("localStorage.setItem('mikui-font-mode','authored')");
    assert.equal(await evaluate("window.fontPeer('new')"),true);
    assert.equal(await evaluate("window.fontPeer('mount')"),true);
    const peers=await sample('peer stale storage');plain(peers);evidence.push(peers);
    await evaluate("window.fontPeer('authored')");
    // Denied writes with readable old storage; remounts retain live mode.
    await evaluate(`window.restoreSetItem=Storage.prototype.setItem;
      Storage.prototype.setItem=function(){throw new DOMException('Denied','SecurityError')}`);
    await click('.font-switch');
    assert.equal(await evaluate("window.fontPeer('new')"),true);
    assert.equal(await evaluate("window.fontPeer('theme')"),true);
    const deniedWrite=await sample('denied write');plain(deniedWrite);evidence.push(deniedWrite);
    await evaluate('Storage.prototype.setItem=window.restoreSetItem');
    // Deny the getter as well, then drop/recreate the peer.
    await evaluate(`window.storageDescriptor=Object.getOwnPropertyDescriptor(window,'localStorage');
      Object.defineProperty(window,'localStorage',{configurable:true,get(){throw new DOMException('Denied','SecurityError')}});void 0`);
    await evaluate("window.fontPeer('drop');window.fontPeer('new')");
    assert.equal(await evaluate("window.fontPeer('mount')"),true);
    const deniedRead=await sample('denied read');plain(deniedRead);evidence.push(deniedRead);
    await click('.font-switch');
    decorative(await sample('denied restoration'));
    await evaluate("Object.defineProperty(window,'localStorage',window.storageDescriptor);void 0");
    await click('.font-switch'); // recovery writes Plain
    await reload();
    const recovered=await sample('recovered reload');plain(recovered);evidence.push(recovered);
    await click('.font-switch');

    for(const width of [1280,360]) for(const zoom of [1,2]) {
      await send('Emulation.setDeviceMetricsOverride',{width,height:1050,deviceScaleFactor:1,mobile:false});
      await evaluate(`document.body.style.zoom='${zoom}';window.scrollTo(0,0)`);
      const before=await sample(`${width}-${zoom}-authored`);decorative(before);evidence.push(before);
      await screenshot(`${width}-${zoom}-authored`);
      await evaluate(`window.originalNodes=[...document.querySelectorAll('.story,.font-action,#font-field,.font-switch')];
        document.querySelector('#font-field').value='AVO é QOg';
        document.querySelector('#font-field').setSelectionRange(1,4)`);
      await click('.font-switch');
      assert.equal(await evaluate("document.activeElement===document.querySelector('.font-switch')"),true,'toggle retains keyboard target');
      const after=await sample(`${width}-${zoom}-plain`);plain(after);evidence.push(after);
      for(const s of ['.body-copy','.outside','.hud-font','.font-switch']) {
        assert.equal(after.styles[s].font,before.styles[s].font,`${s} font is outside override`);
      }
      assert(before.lines.length>1 && after.lines.length>1,'wrapping measured in both faces');
      if(width!==360 || zoom!==2) {
        assert.notEqual(before.lines.length,after.lines.length,'face change triggers different wrapping');
        assert.notEqual(before.styles['.font-action'].y+before.scrollY,after.styles['.font-action'].y+after.scrollY,'downstream action reflows');
      }
      assert.notDeepEqual(before.lines.map(r=>r.width),after.lines.map(r=>r.width),'font change changes actual line geometry');
      assert.equal(after.field,'AVO é QOg','editing state retained');
      assert.equal(await evaluate(`window.originalNodes.every((n,i)=>n===[...document.querySelectorAll('.story,.font-action,#font-field,.font-switch')][i])`),true,'node/action identity stable');
      assert.deepEqual(await evaluate('(()=>{const e=document.querySelector("#font-field");return [e.selectionStart,e.selectionEnd]})()'),[1,4]);
      await screenshot(`${width}-${zoom}-plain`);
      // Tab follows the same nodes after reflow; disabled control is skipped.
      await key('Tab','Tab',9);
      assert.equal(await evaluate('document.activeElement.id'),'font-field');
      await key('Tab','Tab',9);
      assert.equal(await evaluate("document.activeElement.matches('.font-action')"),true);
      const focused=await sample(`${width}-${zoom}-plain-focus`);
      assert(focused.styles['.font-action'].focusVisible);
      assert.match(focused.styles['.font-action'].outline,/3px/);
      evidence.push(focused);await screenshot(`${width}-${zoom}-plain-focus`);
      const count=await evaluate("document.querySelector('#events').textContent");
      await key(' ','Space',32);
      await click('.font-action'); // real hit-test coordinates after font reflow
      assert.equal(await evaluate("document.querySelector('#events').textContent"),count+'action;action;');
      await key('Tab','Tab',9);
      assert.equal(await evaluate("document.activeElement.matches('.unavailable')"),false);
      // Focus and field selection survive font changes driven by another mount.
      await click('#font-field');
      await evaluate("document.querySelector('#font-field').setSelectionRange(2,5);window.fontPeer('new');window.fontPeer('authored')");
      assert.equal(await evaluate('document.activeElement.id'),'font-field');
      assert.deepEqual(await evaluate('(()=>{const e=document.activeElement;return [e.value,e.selectionStart,e.selectionEnd]})()'),['AVO é QOg',2,5]);
      const restored=await sample(`${width}-${zoom}-restored`);decorative(restored);evidence.push(restored);
      assert.deepEqual(restored.lines.map(r=>r.width),before.lines.map(r=>r.width),'authored wrapping restored');
      await click('.font-action'); // hit bounds work in the other toggle direction
      await click('.font-switch');
      await key(' ','Space',32); // trusted keyboard reverses selection again
      assert.equal((await sample('keyboard restoration')).plain,false);
      await evaluate("document.querySelector('#font-field').value='AVO QOg é'");
    }
    // An unavailable application body face falls back to system sans.
    await evaluate("document.querySelector('.mikui-font-scope').style.setProperty('--mikui-plain-font-family','MissingBodyFace, system-ui, sans-serif')");
    await click('.font-switch');const fallback=await sample('unavailable body face fallback');plain(fallback);evidence.push(fallback);
    await reload();const selectedReload=await sample('selected reload');plain(selectedReload);evidence.push(selectedReload);
    await click('.font-switch');await reload();const authoredReload=await sample('authored reload');decorative(authoredReload);evidence.push(authoredReload);
    return {browser,evidence,checks:['fresh defaults/malformed storage','multi-mount live selection','denied reads/writes and recovery','actual platform fonts','wrapping and no horizontal clipping','pointer/keyboard actions','stable focus/selection/nodes','360 and 1280 widths at 1x/2x host CSS zoom','reload both directions','missing body face fallback']};
  } finally {
    if(ws?.readyState===WebSocket.OPEN) await send('Browser.close').catch(()=>{});
    ws?.close();
    for(const call of pending.values()) {clearTimeout(call.timer);call.reject(Error('browser closed'));}
    if(child && child.exitCode===null && child.signalCode===null) {
      const exited=new Promise(resolve=>child.once('exit',resolve));child.kill();
      await Promise.race([exited,delay(1500)]);
      if(child.exitCode===null && child.signalCode===null) {child.kill('SIGKILL');await exited;}
    }
    await rm(dir,{recursive:true,force:true});
  }
}
try {
  const results=[await run(),await run(true)];
  await writeFile(resolve(target,'measurements.json'),JSON.stringify(results,null,2)+'\n');
  console.log(`PASS: actual painted font, wrapping, stable focus/actions/state, narrow/large scale, mounts/reload/storage failures and missing-recipe negative control (${results[0].browser})`);
} finally {server.close();}
