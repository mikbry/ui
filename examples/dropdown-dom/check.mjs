// Dedicated actual Chrome fixture for #597. Node 22+, no npm dependencies.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { setTimeout as delay } from 'node:timers/promises';
const root = fileURLToPath(new URL('../..', import.meta.url));
const target = resolve(root, 'target/dropdown-dom-browser');
const testCase = process.argv.find(arg => arg.startsWith('--case='))?.slice(7) ?? 'all';
assert(['all', 'nested', 'cross-mount', 'outside-press', 'focus-departure',
  'stale-key-target', 'focus-peer', 'focus-redirect', 'callback-focus', 'callback-drop'].includes(testCase));
await mkdir(target, { recursive: true });
await readFile(resolve(root, 'target/dropdown-dom-pkg/dropdown_dom_bg.wasm'));
const chrome = process.env.CHROME_BIN || (process.platform === 'darwin'
  ? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome' : 'google-chrome');
const server = createServer(async (request, response) => {
  try {
    const path = new URL(request.url, 'http://localhost').pathname;
    const files = {
      '/': ['examples/dropdown-dom/index.html', 'text/html'],
      '/pkg/dropdown_dom.js': ['target/dropdown-dom-pkg/dropdown_dom.js', 'text/javascript'],
      '/pkg/dropdown_dom_bg.wasm': ['target/dropdown-dom-pkg/dropdown_dom_bg.wasm', 'application/wasm'],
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
    await send('Page.addScriptToEvaluateOnNewDocument', {source:`
      window.layerListeners=[];
      const add=EventTarget.prototype.addEventListener, remove=EventTarget.prototype.removeEventListener;
      const tracked=(target,type)=>(target===document||target===window)&&['pointerdown','focusin','blur','resize','scroll'].includes(type);
      const capture=options=>typeof options==='boolean'?options:!!options?.capture;
      EventTarget.prototype.addEventListener=function(type,listener,options){
        if(tracked(this,type)) layerListeners.push({target:this,type,listener,capture:capture(options)});
        return add.call(this,type,listener,options);
      };
      EventTarget.prototype.removeEventListener=function(type,listener,options){
        if(tracked(this,type)) window.layerListeners=layerListeners.filter(x=>x.target!==this||x.type!==type||x.listener!==listener||x.capture!==capture(options));
        return remove.call(this,type,listener,options);
      };
    `});
    await send('Page.navigate', { url: origin });
    const deadlineReady = Date.now() + 30000;
    while (!await evaluate('!!window.recipe') && Date.now() < deadlineReady) await delay(50);
    assert(await evaluate('!!window.recipe'), 'WASM recipe mounted');
    await evaluate(`window.inputEvents = []; document.addEventListener('keydown', e => {
      setTimeout(() => window.inputEvents.push({key:e.key, trusted:e.isTrusted, prevented:e.defaultPrevented}), 0);
    }, true); document.addEventListener('click', e => window.inputEvents.push({click:true, trusted:e.isTrusted, role:e.target.getAttribute('role')}), true);`);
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
    const center = selector => evaluate(`(() => { const e=document.querySelector(${JSON.stringify(selector)}); e.scrollIntoView({block:'center'}); const r=e.getBoundingClientRect(); return {x:r.x+r.width/2,y:r.y+r.height/2}; })()`);
    const click = async selector => {
      const r = await center(selector);
      await send('Input.dispatchMouseEvent', {type:'mousePressed', ...r, button:'left', clickCount:1});
      await send('Input.dispatchMouseEvent', {type:'mouseReleased', ...r, button:'left', clickCount:1});
    };
    assert.equal(await evaluate('layerListeners.length'),5,'one global listener set shared by all mounts');
    assert.equal(await evaluate(`new Set(Array.from(document.querySelectorAll('[id]')).map(e=>e.id)).size === document.querySelectorAll('[id]').length`),true,'independent unique IDs');
    const open = index => evaluate(`recipe.is_open(${index})`);
    const actions = () => evaluate(`document.querySelector('#actions').textContent`);
    const row = (id, index) => `#${id} > [role=menu] > :nth-child(${index+1} of [role=menuitem])`;
    const submenu = owner => `${owner} + [role=menu]`;
    const childRow = (owner, index) => `${submenu(owner)} > [role=menuitem]:nth-child(${index+1})`;
    const runs = name => testCase === 'all' || testCase === name;
    if (runs('stale-key-target')) {
      const branch = row('nested', 0);
      const first = childRow(branch, 1);
      const second = childRow(branch, 2);
      await focus('#nested button'); await key('ArrowDown'); await key('ArrowRight');
      for (const [confirm, code] of [['Enter', 'Enter'], [' ', 'Space']]) {
        await focus(first);
        await evaluate(`window.staleKey = null;
          document.addEventListener('keydown', e => {
            staleKey = { trusted: e.isTrusted, original: e.target.matches(${JSON.stringify(first)}) };
            document.querySelector(${JSON.stringify(second)}).focus();
          }, {capture:true, once:true});`);
        await key(confirm, code);
        assert.deepEqual(await evaluate('staleKey'), {trusted:true, original:true});
        assert(await open(11) && await active(second), 'capture changed focus before the original key reached the menu');
        assert.equal(await actions(), '', 'a stale key cannot act on either child row');
      }
      await key('Escape'); await key('Escape');
      await focus('#nested button'); await key('ArrowDown'); await focus(row('nested', 2));
      await evaluate(`document.addEventListener('keydown', e => {
        staleKey = { trusted: e.isTrusted, original: e.target.matches(${JSON.stringify(row('nested', 2))}) };
        document.querySelector(${JSON.stringify(branch)}).focus();
      }, {capture:true, once:true});`);
      await key('ArrowRight');
      assert.deepEqual(await evaluate('staleKey'), {trusted:true, original:true});
      assert(await active(branch));
      assert(await evaluate(`document.querySelector(${JSON.stringify(submenu(branch))}).hidden`),
        'Right on a stale root row cannot open the newly focused branch');
      await key('ArrowRight');
      await evaluate(`document.addEventListener('keydown', e => {
        staleKey = { trusted: e.isTrusted, original: e.target.matches(${JSON.stringify(first)}) };
        document.querySelector(${JSON.stringify(row('nested', 2))}).focus();
      }, {capture:true, once:true});`);
      await key('Enter');
      assert.deepEqual(await evaluate('staleKey'), {trusted:true, original:true});
      assert(await open(11) && await active(row('nested', 2)), 'capture can move focus from the child to its root');
      assert.equal(await actions(), '', 'a stale child key cannot confirm a newly focused root leaf');
      await key('Escape');
      console.log('PASS trusted confirm and branch keys reject a stale capture target');
    }
    if (runs('focus-peer')) {
      const branch = row('nested', 0);
      for (const [destination, arrow] of [[branch, 'ArrowDown'], [childRow(branch, 1), 'ArrowRight']]) {
        await focus('#nested button');
        if (arrow === 'ArrowRight') await key('ArrowDown');
        await evaluate(`window.focusPeer = null;
          document.addEventListener('keydown', e => { window.peerKeyTrusted = e.isTrusted; }, {capture:true, once:true});
          document.querySelector(${JSON.stringify(destination)}).addEventListener('focus', e => {
            focusPeer = { trustedKey: peerKeyTrusted, destination: e.target === document.activeElement };
            document.querySelector('#nested-peer button').click();
          }, {once:true});`);
        await key(arrow);
        assert.deepEqual(await evaluate('focusPeer'), {trustedKey:true, destination:true});
        assert(!await open(11) && await open(12), 'the peer displaces the prior mount while it is updating');
        assert(await evaluate(`document.querySelector('#nested button').getAttribute('aria-expanded') === 'false'
          && [...document.querySelectorAll('#nested [role=menu]')].every(menu => menu.hidden)
          && document.querySelector(${JSON.stringify(branch)}).getAttribute('aria-expanded') === 'false'`),
          'displaced root and child reconcile their DOM state');
        assert(await active(row('nested-peer', 0)), 'the peer owns focus');
        await key('Escape');
        assert(!await open(11) && !await open(12) && await active('#nested-peer button'),
          'Escape restores the live peer trigger without resurfacing the displaced owner');
      }
      await focus('#nested button'); await key('ArrowDown');
      await evaluate(`(() => {
        const first = document.querySelector(${JSON.stringify(childRow(branch, 1))});
        window.peerCapture = null;
        const openPeer = event => {
          if (event.target !== first) return;
          window.removeEventListener('focusin', openPeer, true);
          peerCapture = {trusted: event.isTrusted, active: document.activeElement === first};
          document.querySelector('#nested-peer button').click();
        };
        window.addEventListener('focusin', openPeer, true);
      })()`);
      await key('ArrowRight');
      assert.deepEqual(await evaluate('peerCapture'), {trusted:true, active:true});
      assert(!await open(11) && await open(12) && await active(row('nested-peer', 0)),
        'the displaced focus event cannot close the peer that took focus during capture');
      await key('Escape');
      assert(!await open(12) && await active('#nested-peer button'));
      assert.equal(await actions(), '');
      console.log('PASS peer takes ownership during root, child and capture-phase focus transfers');
    }
    if (runs('focus-redirect')) {
      const peerBranch = row('nested-peer', 0);
      const first = childRow(peerBranch, 1);
      const second = childRow(peerBranch, 2);
      await focus('#nested-peer button'); await key('ArrowDown');
      await evaluate(`document.querySelector(${JSON.stringify(first)}).addEventListener('focus',
        () => document.querySelector(${JSON.stringify(second)}).focus(), {once:true})`);
      await key('ArrowRight');
      assert(await active(second), 'a synchronous callback redirects focus to the second child');
      await key('Enter');
      assert.equal(await actions(), 'nested-peer-export:2;');
      assert(!await open(12) && await active('#nested-peer button'));
      await evaluate(`document.querySelector('#actions').textContent = ''`);

      const branch = row('nested', 0);
      await focus('#nested button'); await key('ArrowDown');
      await evaluate(`document.querySelector(${JSON.stringify(childRow(branch, 1))}).addEventListener('focus',
        () => document.querySelector('#after').focus(), {once:true})`);
      await key('ArrowRight');
      assert(!await open(11) && await active('#after'),
        'a synchronous outside focus dismisses the entire path');
      assert.equal(await actions(), '');
      console.log('PASS synchronous focus redirection reconciles both child selection and outside dismissal');
    }
    if (runs('callback-focus') || runs('callback-drop')) {
      const branch = row('review-actions', 0);
      const trigger = '#review-actions button';
      for (const [name, index, activation] of [['callback-focus', 0, 'Enter'], ['callback-drop', 1, ' ']]) {
        if (!runs(name)) continue;
        const before = await actions();
        await focus(trigger); await key('ArrowDown'); await key('ArrowRight');
        if (index === 1) await key('ArrowDown');
        assert(await active(childRow(branch, index)));
        await evaluate(`window.actionCapture = null; window.triggerRefocuses = 0;
          document.addEventListener('keydown', e => {
            actionCapture = {trusted: e.isTrusted, original: e.target.matches(${JSON.stringify(childRow(branch, index))})};
          }, {capture:true, once:true});
          document.querySelector(${JSON.stringify(trigger)}).onfocus = () => { triggerRefocuses++; };`);
        await key(activation, index === 1 ? 'Space' : 'Enter');
        assert.deepEqual(await evaluate('actionCapture'), {trusted:true, original:true});
        assert.equal(await actions(), before+`review-actions:${index};`, 'trusted confirmation invokes the child callback once');
        assert(!await open(13));
        assert.equal(await evaluate('triggerRefocuses'), 0, 'confirmation never focuses the old trigger in either callback');
        if (index === 0) {
          assert(await active('#after'), 'closing the menu preserves callback-directed external focus');
        } else {
          assert.equal(await evaluate(`document.querySelector('#review-actions')`), null, 'the callback detached its owner');
          await focus('#tools button'); await key('ArrowDown'); await key('Escape');
          assert(!await open(1) && await active('#tools button'), 'the surviving owner still dismisses and restores focus');
        }
        console.log('PASS '+name+' from a trusted child action');
      }
      await evaluate(`document.querySelector('#actions').textContent = ''`);
    }
    if (testCase === 'all' || testCase === 'nested') {
      const branch = row('nested', 0);
      const expanded = owner => evaluate(`document.querySelector(${JSON.stringify(owner)}).getAttribute('aria-expanded') === 'true'`);
      const expectChildClosed = async owner => {
        assert(!await expanded(owner));
        assert(await evaluate(`document.querySelector(${JSON.stringify(submenu(owner))}).hidden`));
      };
      await focus('#nested button');
      await key('Enter');
      assert(await active(branch));
      await expectChildClosed(branch);
      await key('ArrowRight');
      assert(await expanded(branch));
      assert(await active(childRow(branch, 1)), 'Right opens the child at its first enabled action');
      assert.equal(await actions(), '', 'opening a branch fires neither list callback');
      assert(await evaluate(`(() => {
        const owner = document.querySelector(${JSON.stringify(branch)});
        const menu = owner.nextElementSibling;
        return owner.getAttribute('aria-haspopup') === 'menu' &&
          owner.getAttribute('aria-controls') === menu.id &&
          menu.getAttribute('aria-labelledby') === owner.id &&
          [menu, ...menu.children].every(element => element.tabIndex === -1);
      })()`), 'submenu is named, owned and outside the Tab order');
      const ax = (await send('Accessibility.getFullAXTree')).nodes.filter(n => !n.ignored);
      const menuAx = ax.find(n => n.role?.value === 'menu' && n.name?.value === 'Export');
      assert(menuAx && menuAx.parentId === ax.find(n => n.role?.value === 'menu' && n.name?.value === 'nested').nodeId,
        'AX exposes the submenu inside its root menu');
      assert(ax.some(n => n.role?.value === 'menuitem' && n.name?.value === 'Unsupported format'
        && n.properties?.some(p => p.name === 'disabled' && p.value.value)), 'AX exposes disabled child');
      assert.equal(ax.filter(n => n.role?.value === 'menu').length, 2, 'only the active path is visible to AX');

      await key('ArrowUp');
      assert(await active(childRow(branch, 2)), 'child Up wraps past the disabled row');
      assert.equal(await selected(11), 0, 'child navigation leaves the parent selection on its owner');
      await key('ArrowDown');
      assert(await active(childRow(branch, 1)), 'child Down wraps independently');
      await key('ArrowRight');
      assert(await active(childRow(branch, 1)), 'Right on a leaf leaves focus in place');
      await key('ArrowLeft');
      await expectChildClosed(branch);
      assert(await active(branch), 'Left restores focus to the parent item');
      await key(' ', 'Space');
      assert(await expanded(branch), 'Space opens the branch');
      await key('Escape');
      await expectChildClosed(branch);
      assert(await open(11) && await active(branch), 'first Escape closes only the child');
      await key('Escape');
      assert(!await open(11) && await active('#nested button'), 'second Escape restores the root trigger');

      await key('Enter');
      await key('Enter');
      await key('Enter');
      assert.equal(await actions(), 'nested-export:1;', 'keyboard activation invokes only the child action, once');
      assert(!await open(11) && await active('#nested button'));
      await click('#nested button');
      await click(row('nested', 1));
      await expectChildClosed(row('nested', 1));
      assert(await active(branch), 'disabled branch cannot open or take pointer focus');
      await focus(row('nested', 1)); await key('ArrowRight'); await key('Enter');
      await expectChildClosed(row('nested', 1));
      await expectChildClosed(branch);
      assert(await active(row('nested', 1)), 'a directly focused disabled branch cannot open any child');
      await click(branch);
      assert(await active(childRow(branch, 1)), 'trusted pointer opens the branch');
      await click(childRow(branch, 0));
      assert(await expanded(branch) && await active(childRow(branch, 1)), 'disabled child keeps the menu and focus intact');
      await focus(childRow(branch, 0)); await key('Enter');
      assert(await expanded(branch) && await active(childRow(branch, 0)), 'a directly focused disabled child cannot confirm');
      assert.equal(await actions(), 'nested-export:1;');
      await focus(childRow(branch, 1));
      await send('Input.dispatchMouseEvent', {type:'mouseMoved', ...await center(row('nested', 2))});
      assert(await expanded(branch) && await active(childRow(branch, 1)), 'moving over a parent leaf does not steal child ownership');
      await send('Input.dispatchMouseEvent', {type:'mouseMoved', ...await center(childRow(branch, 2))});
      assert(await active(childRow(branch, 2)), 'pointer movement highlights within the child');
      await click(branch);
      assert.equal(await actions(), 'nested-export:1;', 'clicking the open branch never confirms its highlighted child');
      assert(await active(childRow(branch, 2)), 'clicking the open branch preserves its child selection');
      await click(childRow(branch, 1));
      assert.equal(await actions(), 'nested-export:1;nested-export:1;', 'trusted pointer invokes the child action once');
      await expectChildClosed(branch);
      assert(!await open(11) && await active('#nested button'));

      await click('#nested button'); await click(branch);
      const more = row('nested', 4);
      await click(more);
      await expectChildClosed(branch);
      assert(await active(childRow(more, 0)), 'clicking a different branch replaces the child');
      await click(row('nested', 2));
      assert.equal(await actions(), 'nested-export:1;nested-export:1;nested:2;', 'root leaf stays routed to the root callback');
      assert(!await open(11) && await active('#nested button'));

      await click('#nested button');
      const empty = row('nested', 3);
      await click(empty);
      assert(await active(submenu(empty)), 'an empty child focuses its menu container');
      await key('Enter');
      assert(await expanded(empty), 'an empty child cannot confirm');
      await key('ArrowLeft');
      assert(await active(empty));
      const allDisabled = row('nested', 5);
      await key('ArrowDown'); await key('ArrowDown'); await key('ArrowRight');
      assert(await active(submenu(allDisabled)), 'a preselected but all-disabled child focuses its menu container');
      await key('ArrowDown'); await key('Enter');
      assert(await expanded(allDisabled) && await active(submenu(allDisabled)));
      assert(await evaluate(`!document.querySelector(${JSON.stringify(childRow(allDisabled, 0))}).matches('[data-highlighted=true]')`));
      await key('ArrowLeft');
      await key('Escape');

      await click('#nested button'); await click(branch);
      await key('Tab');
      assert(!await open(11) && await active('#nested-peer button'), 'Tab leaves both levels through native traversal');
      await click('#nested button'); await click(branch);
      await click('#before');
      assert(!await open(11) && await active('#before'), 'outside pointer dismisses the entire path');
      await click('#nested button'); await click(branch);
      await focus('#after');
      assert(!await open(11) && await active('#after'), 'outside focus dismisses the entire path');

      await click('#nested button'); await click(branch);
      const peerStyle = await evaluate(`(() => {
        const peer = document.querySelector('#nested-peer');
        const style = peer.style.cssText;
        // Keep this trigger outside the raised menu when exercising a
        // real pointer-driven handoff between owners.
        peer.style.cssText = 'position:fixed;left:24px;top:24px';
        return style;
      })()`);
      const peerPoint = await center('#nested-peer button');
      assert(await evaluate(`document.elementFromPoint(${peerPoint.x}, ${peerPoint.y})
        .closest('button') === document.querySelector('#nested-peer button')`));
      await click('#nested-peer button');
      assert(!await open(11) && await open(12), 'another mount owns its own subtree');
      const peerBranch = row('nested-peer', 0);
      await click(peerBranch);
      assert(await active(childRow(peerBranch, 1)));
      await expectChildClosed(branch);
      await key('Escape'); await key('Escape');
      await evaluate(`document.querySelector('#nested-peer').style.cssText = ${JSON.stringify(peerStyle)}`);
      await click('#nested button'); await click(branch);
      await click(childRow(branch, 2));
      assert(!await open(11) && await open(12), 'a child callback can synchronously open another mount');
      assert(await active(peerBranch), 'closing the old tree preserves the new mount focus');
      assert.equal(await actions(), 'nested-export:1;nested-export:1;nested:2;nested-export:2;');
      await key('Escape');

      await send('Emulation.setDeviceMetricsOverride', {width:500,height:420,deviceScaleFactor:1,mobile:false});
      await evaluate(`document.querySelector('#nested').style.cssText='position:fixed;right:4px;top:24px'`);
      await click('#nested button');
      await key('ArrowRight');
      assert(await evaluate(`(() => {
        const owner=document.querySelector(${JSON.stringify(branch)}); const m=owner.nextElementSibling.getBoundingClientRect();
        return m.left>=0 && m.right<=owner.getBoundingClientRect().left && m.top>=0 && m.bottom<=420;
      })()`), 'submenu flips and clamps at the viewport edge');
      await evaluate('recipe.unmount(11)');
      assert(!await open(11));
      assert.equal(await evaluate(`document.querySelector('#nested')`), null, 'unmount removes both levels');
      await send('Emulation.clearDeviceMetricsOverride');
      await click('#nested-peer button'); await click(peerBranch);
      assert(await active(childRow(peerBranch, 1)), 'remaining mount still owns and focuses its child');
      await evaluate(`recipe.unmount(12); document.querySelector('#actions').textContent = ''`);
      await delay(20);
      const input = await evaluate('window.inputEvents');
      assert(input.some(e => e.trusted && e.key === 'ArrowRight' && e.prevented), 'trusted Right opened a child');
      assert(input.some(e => e.trusted && e.click && e.role === 'menuitem'), 'trusted pointer click on a menu row');
      console.log('PASS nested Dropdown DOM/AX, trusted activation, focus return, placement and mount ownership');
    }
    if (testCase === 'all' || testCase === 'outside-press') {
      await evaluate(`window.outsidePresses = 0;
        const outside = document.createElement('div'); outside.id = 'outside';
        outside.textContent = 'Nonfocusable outside press';
        document.querySelector('#after').after(outside);
        outside.addEventListener('pointerdown', e => {
          window.outsidePresses++; e.stopPropagation(); e.preventDefault();
        });`);
      await click('#files button'); assert(await open(0));
      await click('#outside');
      assert.equal(await evaluate('outsidePresses'), 1, 'target stopped the outside pointerdown');
      assert(!await open(0), 'captured nonfocusable outside press dismisses without a focus departure');
      assert(await active('#files button'), 'outside press returns focus');
      await evaluate(`document.querySelector('#outside').remove()`);
      console.log('PASS captured outside nonfocusable press with stopped propagation');
    }
    if (testCase === 'all' || testCase === 'focus-departure') {
      await evaluate(`window.outsideFocuses = 0; window.stoppedFocus = e => {
        window.outsideFocuses++; e.stopPropagation();
      }; document.querySelector('#after').addEventListener('focusin', window.stoppedFocus);`);
      await click('#files button'); assert(await open(0));
      // No pointer input or menu Tab dismissal can satisfy this check.
      await focus('#after');
      assert.equal(await evaluate('outsideFocuses'), 1, 'target stopped the outside focusin');
      assert(!await open(0), 'captured focus departure dismisses without an outside press');
      assert(await active('#after'), 'focus departure preserves the destination');
      await evaluate(`document.querySelector('#after').removeEventListener('focusin', window.stoppedFocus)`);
      console.log('PASS captured focus departure with stopped propagation');
    }
    if (testCase === 'all' || testCase === 'cross-mount') {
      for (const [id, index, victim, victimIndex, activation] of [
        ['cross-enter', 5, 'enter-victim', 6, 'Enter'],
        ['cross-space', 7, 'space-victim', 8, ' '],
        ['cross-pointer', 9, 'pointer-victim', 10, 'pointer'],
      ]) {
        const before = await actions();
        await click('#'+victim+' button'); assert(await open(victimIndex));
        await click('#'+id+' button'); assert(await open(index)); assert(!await open(victimIndex));
        if (activation === 'pointer') await click(row(id, 0));
        else await key(activation, activation === ' ' ? 'Space' : activation);
        assert.equal(await actions(), before+id+':0;', 'cross-mount destruction confirms once');
        assert.equal(await evaluate(`document.getElementById('${victim}')`), null, 'callback dropped another mounted owner');
        assert(!await open(index)); assert(await active('#'+id+' button'));
        // A second action opens another mounted projection synchronously.
        await click('#'+id+' button'); await key('ArrowDown');
        if (activation === 'pointer') await click(row(id, 1));
        else await key(activation, activation === ' ' ? 'Space' : activation);
        assert.equal(await actions(), before+id+':0;'+id+':1;', 'cross-mount activation confirms once');
        assert(!await open(index)); assert(await open(1), 'newly activated overlay survives confirmation cleanup');
        assert(await active(row('tools',0)), 'newly activated overlay retains focus');
        await key('Escape'); assert(!await open(1)); assert(await active('#tools button'));
        await evaluate(`recipe.unmount(${index})`);
      }
      await evaluate(`document.querySelector('#actions').textContent = ''`);
      console.log('PASS cross-mount destruction and synchronous activation via Enter, Space and pointer');
    }
    if (testCase !== 'all') {
      assert.deepEqual(browserErrors, [], 'no browser exceptions or Rust errors');
      console.log('PASS isolated regression: '+testCase);
      return;
    }
    await focus('#before'); await key('Tab'); assert(await active('#files button'));
    await key('Enter'); assert(await open(0)); assert.equal(await selected(0),0);
    assert(await active(row('files',0)), 'Enter opens and focuses first enabled row');
    assert.equal(await evaluate(`document.querySelector('#files button').getAttribute('aria-expanded')`),'true');
    await key('ArrowDown'); assert.equal(await selected(0),2); assert(await active(row('files',2)));
    await key('ArrowDown'); assert.equal(await selected(0),0,'wrap forward');
    await key('ArrowUp'); assert.equal(await selected(0),2,'wrap backward');
    await key('Enter'); assert.equal(await actions(),'files:2;'); assert(!await open(0)); assert(await active('#files button'));
    await key(' ', 'Space'); assert(await open(0)); assert.equal(await selected(0),0);
    await key(' ', 'Space'); assert.equal(await actions(),'files:2;files:0;'); assert(!await open(0));
    await key('ArrowUp'); assert.equal(await selected(0),2,'Up opens last enabled action');
    await key('Escape'); assert(!await open(0)); assert(await active('#files button'));
    await key('ArrowDown'); await focus('#files button'); await key('Escape');
    assert(!await open(0),'Escape also dismisses after focus returns to the trigger');
    await key('ArrowDown'); await key('Tab');
    assert(!await open(0)); assert(await active('#tools button'),'Tab dismisses then traverses from trigger');
    await key('ArrowDown'); await key('Tab','Tab',8);
    assert(!await open(1)); assert(await active('#files button'),'Shift+Tab leaves to previous trigger');
    await click('#files button'); assert(await open(0));
    await click(row('files',1)); assert(await open(0)); assert.equal(await selected(0),0,'disabled pointer action does not select');
    assert(await active(row('files',0)),'disabled row cannot steal pointer focus');
    assert.equal(await actions(),'files:2;files:0;');
    const hover = await evaluate(`(() => {const r=document.querySelector('${row('files',2)}').getBoundingClientRect();return {x:r.x+r.width/2,y:r.y+r.height/2};})()`);
    await send('Input.dispatchMouseEvent',{type:'mouseMoved',...hover}); assert.equal(await selected(0),2,'pointer highlight uses shared model');
    await click(row('files',2)); assert(!await open(0)); assert(await active('#files button'));
    assert.equal(await actions(),'files:2;files:0;files:2;','pointer confirms exactly once');
    await click('#files button'); await click('#tools button'); assert(!await open(0)); assert(await open(1));
    await key('Escape'); assert(await active('#tools button')); assert.equal(await selected(0),0,'independent state');
    await click('#files button'); await focus('#after'); assert(!await open(0)); assert(await active('#after'),'focus loss preserves destination');
    await click('#files button'); await click('#after'); assert(!await open(0)); assert(await active('#after'),'outside press preserves pointer destination');
    await click('#files button'); await click('#files button'); assert(!await open(0),'trigger toggles without reopen');
    for (const [id,index] of [['disabled',2],['empty',3]]) {
      await click('#'+id+' button'); assert(await open(index)); assert(await active('#'+id+' [role=menu]'));
      await key('ArrowDown'); await key('Enter'); await key(' ', 'Space'); assert(await open(index),'no enabled action cannot confirm');
      assert.equal(await selected(index),undefined); await key('Escape'); assert(await active('#'+id+' button'));
    }
    await click('#files button');
    const ax = await send('Accessibility.getFullAXTree');
    const nodes = ax.nodes.filter(n => !n.ignored);
    assert(nodes.some(n => n.role?.value === 'menu' && n.name?.value === 'files'),'AX menu named by trigger');
    assert(nodes.some(n => n.role?.value === 'menuitem' && n.name?.value === 'Delete' && n.properties?.some(p=>p.name==='disabled'&&p.value.value)),'AX disabled action');
    assert.equal(nodes.filter(n=>n.role?.value==='menu').length,1,'closed menus excluded from AX');
    const shot = await send('Page.captureScreenshot',{format:'png'});
    await writeFile(resolve(target,'dropdown.png'),Buffer.from(shot.data,'base64'));
    await key('Escape');
    await send('Emulation.setDeviceMetricsOverride',{width:400,height:320,deviceScaleFactor:1,mobile:false});
    await evaluate(`document.querySelector('#files').style.cssText='position:fixed;right:4px;bottom:4px'`);
    await click('#files button');
    assert(await evaluate(`(() => {const m=document.querySelector('#files [role=menu]').getBoundingClientRect(); const t=document.querySelector('#files button').getBoundingClientRect();return m.x>=0&&m.right<=400&&m.y>=0&&m.bottom<t.top;})()`),'shared placement flips and clamps at viewport edge');
    await send('Emulation.setDeviceMetricsOverride',{width:300,height:260,deviceScaleFactor:1,mobile:false});
    await delay(50);
    assert(await evaluate(`(() => {const r=document.querySelector('#files [role=menu]').getBoundingClientRect();return r.x>=0&&r.right<=300&&r.y>=0&&r.bottom<=260;})()`),'resize updates placement');
    await key('Escape');
    await evaluate(`document.querySelector('#files').style.cssText=''`);
    await send('Emulation.clearDeviceMetricsOverride');
    await click('#files button');
    await evaluate('window.scrollTo(0,100)'); await delay(100);
    assert(await evaluate(`(() => { const m=document.querySelector('#files [role=menu]').getBoundingClientRect(),t=document.querySelector('#files button').getBoundingClientRect(); return Math.abs(m.top-(t.bottom+4))<2; })()`),'scroll updates anchor');
    await key('Escape'); await evaluate('window.scrollTo(0,0)');
    await send('Emulation.clearDeviceMetricsOverride');
    await click('#self-removing button'); await key('Enter');
    assert(!await open(4),'action may drop its own owner');
    assert.equal(await evaluate(`document.querySelector('#self-removing')`),null,'self-removing action detaches its DOM');
    await click('#files button');
    await evaluate(`window.oldRegion=document.querySelector('#files'); recipe.unmount(0); document.body.append(oldRegion);`);
    await focus('#files button'); await key('Enter');
    assert(!await open(0),'dropped model absent');
    // Retained DOM has no live callback and remains closed after teardown.
    const frozen = await evaluate(`oldRegion.querySelector('button').getAttribute('aria-expanded')`);
    assert.equal(frozen,'false');
    await key('Enter'); assert.equal(await evaluate(`oldRegion.querySelector('button').getAttribute('aria-expanded')`),frozen);
    await click('#tools button'); assert(await open(1),'remaining mount survives removal');
    await evaluate('recipe.unmount(2)'); assert(await open(1),'removing another mount keeps the active overlay');
    assert(await active(row('tools',0)),'removing another mount preserves focus');
    assert.equal(await evaluate('layerListeners.length'),5,'layer retained while any owner remains');
    await key('ArrowDown'); await key('Enter'); assert.equal(await actions(),'files:2;files:0;files:2;tools:2;');
    await click('#tools button'); await key('Escape'); assert(await active('#tools button'),'remaining dismissal still works');
    await evaluate(`recipe.unmount(1); recipe.unmount(3); oldRegion.remove();`);
    assert.equal(await evaluate('layerListeners.length'),0,'final owner removes global listeners');
    await focus('#after'); await key('Tab','Tab',8); assert(await active('#before'),'all owner DOM detached');
    await delay(20);
    const inputs = await evaluate('window.inputEvents');
    assert(inputs.some(e=>e.click&&e.trusted&&e.role==='menuitem'),'trusted action-row pointer');
    assert(inputs.some(e=>e.key==='ArrowDown'&&e.trusted&&e.prevented),'trusted consumed arrow');
    assert(inputs.some(e=>e.key==='Tab'&&e.trusted&&!e.prevented),'native Tab traversal');
    assert.deepEqual(browserErrors,[],'no browser exceptions or Rust errors');
    await writeFile(resolve(target,'report.json'),JSON.stringify({browser:browser.product,checks:'PASS',inputEvents:inputs},null,2));
    console.log('PASS: shared Dropdown DOM/AX, trusted keyboard/pointer, disabled/empty, wrap, Escape, Tab/Shift+Tab, outside/focus loss, placement, independent mounts and teardown');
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
