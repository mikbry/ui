// Trusted Chrome input against the normal web showcase. Node 22+, no npm dependencies.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { mkdir, mkdtemp, readFile, rm } from 'node:fs/promises';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { setTimeout as delay } from 'node:timers/promises';
const root = fileURLToPath(new URL('../..', import.meta.url));
const showcase = resolve(root, 'examples/web-showcase');
const target = resolve(root, 'target/resizable-browser');
await mkdir(target, { recursive: true });
await readFile(resolve(showcase, 'pkg/web_showcase_bg.wasm'));
const chrome = process.env.CHROME_BIN || (process.platform === 'darwin'
  ? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome' : 'google-chrome');
const server = createServer(async (request, response) => {
  try {
    const path = new URL(request.url, 'http://localhost').pathname;
    const files = {
      '/': ['index.html', 'text/html'],
      '/pkg/web_showcase.js': ['pkg/web_showcase.js', 'text/javascript'],
      '/pkg/web_showcase_bg.wasm': ['pkg/web_showcase_bg.wasm', 'application/wasm'],
      '/themes.css': ['themes.css', 'text/css'],
      '/dist/styles.css': ['dist/styles.css', 'text/css'],
      '/favicon.ico': [null, 'image/x-icon'],
    };
    if (!files[path]) return response.writeHead(404).end();
    const [file, type] = files[path];
    response.setHeader('Content-Type', type);
    if (!file) return response.writeHead(204).end();
    response.end(await readFile(resolve(showcase, file)));
  } catch (error) { response.writeHead(500).end(String(error)); }
});
await new Promise((resolve, reject) => {
  server.once('error', reject);
  server.listen(0, '127.0.0.1', resolve);
});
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
    const { result, exceptionDetails } = await send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
    assert(!exceptionDetails, JSON.stringify(exceptionDetails));
    return result.value;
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
    await send('Page.enable');
    await send('Runtime.enable');
    await send('Emulation.setDeviceMetricsOverride', {
      width: 1200, height: 900, deviceScaleFactor: 1, mobile: false,
    });
    if (process.argv.includes('--conversation')) {
      const { checkConversation } = await import('./check-conversation.mjs');
      await checkConversation({ send, evaluate, origin, target });
      assert.deepEqual(browserErrors, [], 'no browser exceptions or Rust errors');
      return;
    }
    if (process.argv.includes('--progress')) {
      const { checkProgress } = await import('./check-progress.mjs');
      await checkProgress({ send, evaluate, origin, target });
      assert.deepEqual(browserErrors, [], 'no browser exceptions or Rust errors');
      return;
    }
    if (process.argv.includes('--button-group')) {
      const { checkButtonGroup } = await import('./check-button-group.mjs');
      await checkButtonGroup({ send, evaluate, origin });
      assert.deepEqual(browserErrors, [], 'no browser exceptions or Rust errors');
      return;
    }
    if (process.argv.includes('--toast')) {
      const { checkToast } = await import('./check-toast.mjs');
      await checkToast({ send, evaluate, origin });
      assert.deepEqual(browserErrors, [], 'no browser exceptions or Rust errors');
      return;
    }
    if (process.argv.includes('--spinner')) {
      const { checkSpinner } = await import('./check-spinner.mjs');
      await checkSpinner({ send, evaluate, origin });
      assert.deepEqual(browserErrors, [], 'no browser exceptions or Rust errors');
      return;
    }
    // Register before the showcase constructs its own window capture listeners.
    await send('Page.addScriptToEvaluateOnNewDocument', { source: `
      window.addEventListener('gotpointercapture', event => {
        const race = window.closedHandoff;
        if (!event.isTrusted || !race || race.returned || event.pointerId !== race.id) return;
        race.firstCapture = event;
        race.hidden = event.target === race.host && event.composedPath()[0] === race.host;
        race.competitorWasPending = race.competitor.hasPointerCapture(event.pointerId);
        race.separator.setPointerCapture(event.pointerId);
        race.returned = race.separator.hasPointerCapture(event.pointerId);
      }, true);
      for (const type of ['pointermove', 'lostpointercapture']) {
        window.addEventListener(type, event => {
          const race = window.closedHandoff;
          if (race?.skipIntervening && race.returned && !race.separatorActivated
            && event.isTrusted && event.pointerId === race.id) {
            race.interveningStopped = true;
            event.stopImmediatePropagation();
          }
        }, true);
      }
    ` });
    await send('Page.navigate', { url: origin });
    const deadlineReady = Date.now() + 30000;
    while (!await evaluate('document.querySelectorAll(".mikui-resizable").length === 2')
      && Date.now() < deadlineReady) await delay(50);
    assert.equal(await evaluate('document.querySelectorAll(".mikui-resizable").length'), 2,
      'both splits mounted through the normal showcase');
    await evaluate(`(() => {
      window.horizontal = document.querySelector('.mikui-resizable[data-orientation=horizontal]');
      window.vertical = document.querySelector('.mikui-resizable[data-orientation=vertical]');
      window.handle = root => root.querySelector('[role=separator]');
      window.field = horizontal.querySelector('input');
      window.inputEvents = [];
      for (const type of ['keydown', 'pointerdown', 'pointermove', 'pointerup',
        'gotpointercapture', 'lostpointercapture', 'pointercancel']) {
        document.addEventListener(type, event => {
          if (event.target instanceof Element && event.target.matches('.mikui-resizable-separator')) {
            inputEvents.push({ type, trusted: event.isTrusted, prevented: event.defaultPrevented,
              key: event.key, pointer: event.pointerType, id: event.pointerId });
          }
        });
      }
      document.querySelector('#resizable-preview summary').focus();
    })()`);

    const key = async (key, modifiers = 0) => {
      const windowsVirtualKeyCode = {
        Tab: 9, Home: 36, End: 35, ArrowLeft: 37, ArrowUp: 38, ArrowRight: 39, ArrowDown: 40,
      }[key];
      const input = { key, code: key, modifiers, windowsVirtualKeyCode };
      await send('Input.dispatchKeyEvent', { ...input, type: 'rawKeyDown' });
      await send('Input.dispatchKeyEvent', { ...input, type: 'keyUp' });
    };
    const value = (split = 'horizontal') => evaluate(`+handle(${split}).getAttribute('aria-valuenow')`);
    const center = async split => {
      const point = await evaluate(`(async () => {
        const separator = handle(${split});
        separator.scrollIntoView({block:'center', behavior:'instant'});
        await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
        const {x, y, width, height} = separator.getBoundingClientRect();
        const point = {x:Math.round(x + width / 2), y:Math.round(y + height / 2)};
        return {...point, visible: separator.getRootNode().elementFromPoint(point.x, point.y) === separator};
      })()`);
      assert(point.visible, `${split} separator is hittable at ${point.x},${point.y}`);
      return {x:point.x, y:point.y};
    };
    const geometry = (split, dimension) => evaluate(`(() => {
      const [a, b] = Array.from(${split}.querySelectorAll('.mikui-resizable-panel'),
        panel => panel.getBoundingClientRect().${dimension});
      return 100 * a / (a + b);
    })()`);
    const near = (actual, expected) => assert(Math.abs(actual - expected) < 0.1, `${actual} ≈ ${expected}`);
    const rootCaptureListeners = async () => {
      const { result: { objectId } } = await send('Runtime.evaluate', { expression: 'splitTree' });
      try {
        const { listeners } = await send('DOMDebugger.getEventListeners', { objectId });
        return listeners.filter(event => event.type === 'gotpointercapture' && event.useCapture).length;
      } finally {
        await send('Runtime.releaseObject', { objectId });
      }
    };

    assert.deepEqual(await evaluate(`[horizontal, vertical].map(root => {
      const separator = handle(root);
      return ['aria-orientation','aria-label','aria-valuemin','aria-valuemax','aria-valuenow']
        .map(name => separator.getAttribute(name))
        .concat(document.getElementById(separator.getAttribute('aria-controls')) === root.firstElementChild);
    })`), [['vertical', 'Notes', '30', '75', '50', true], ['horizontal', 'Draft', '30', '75', '50', true]]);
    const { nodes } = await send('Accessibility.getFullAXTree');
    assert(nodes.some(node => !node.ignored && node.role?.value === 'separator'
      && node.name?.value === 'Notes' && Number(node.value?.value) === 50));

    await key('Tab');
    assert(await evaluate('document.activeElement === field'));
    await send('Input.insertText', { text: 'Keep my draft' });
    await evaluate('field.setSelectionRange(1, 4)');
    await key('Tab');
    assert(await evaluate('document.activeElement === handle(horizontal)'));
    await key('ArrowRight');
    assert.equal(await value(), 55);
    near(await geometry('horizontal', 'width'), 55);
    await key('ArrowDown');
    await key('ArrowLeft', 8);
    assert.equal(await value(), 55);
    await key('Home');
    assert.equal(await value(), 30);
    await key('End');
    assert.equal(await value(), 75);
    await evaluate('horizontal.dir = "rtl"');
    await key('ArrowRight');
    assert.equal(await value(), 70);
    await evaluate('horizontal.removeAttribute("dir"); handle(vertical).focus()');
    await key('ArrowUp');
    assert.equal(await value('vertical'), 45);
    near(await geometry('vertical', 'height'), 45);
    await key('ArrowLeft');
    assert.equal(await value('vertical'), 45);

    const mouse = (type, point) => send('Input.dispatchMouseEvent', {
      type, ...point, button: 'left',
      buttons: type === 'mouseReleased' ? 0 : 1, clickCount: 1,
    });
    const pressPending = async () => {
      await evaluate(`handle(horizontal).addEventListener('pointerdown', event => {
        window.pendingId = event.pointerId;
      }, { once: true })`);
      const point = await center('horizontal');
      await mouse('mousePressed', point);
      assert(await evaluate('handle(horizontal).hasPointerCapture(pendingId)'));
      return point;
    };
    const h = await center('horizontal');
    const left = { x: 1, y: h.y };
    await mouse('mousePressed', h);
    await mouse('mouseMoved', left);
    assert.equal(await value(), 30);
    assert(await evaluate(`inputEvents.some(event => event.type === 'gotpointercapture'
      && event.trusted && event.pointer === 'mouse')`));
    const right = { x: 1199, y: h.y };
    await mouse('mouseMoved', right);
    assert.equal(await value(), 75);
    await mouse('mouseReleased', right);
    near(await geometry('horizontal', 'width'), 75);
    assert(await evaluate('field === horizontal.querySelector("input") && field.isConnected'
      + ' && field.value === "Keep my draft" && field.selectionStart === 1 && field.selectionEnd === 4'));

    const touch = (type, point) => send('Input.dispatchTouchEvent', {
      type, touchPoints: point ? [{...point, id: 1}] : [],
    });
    const v = await center('vertical');
    const below = { x: v.x, y: v.y + 110 };
    await touch('touchStart', v);
    await touch('touchMove', below);
    assert.equal(await value('vertical'), 75);
    await touch('touchCancel');
    assert.equal(await value('vertical'), 45);
    assert(await evaluate(`inputEvents.some(event => event.type === 'pointercancel'
      && event.trusted && event.pointer === 'touch')`));
    await touch('touchStart', v);
    await touch('touchMove', below);
    await touch('touchEnd');
    assert.equal(await value('vertical'), 75);

    const interrupted = await center('horizontal');
    const moved = { x: interrupted.x - 18, y: interrupted.y };
    await mouse('mousePressed', interrupted);
    await mouse('mouseMoved', moved);
    assert(await value() < 75);
    await evaluate(`handle(horizontal).releasePointerCapture(
      inputEvents.findLast(event => event.type === 'pointerdown').id)`);
    await mouse('mouseMoved', { x: moved.x - 1, y: moved.y });
    assert.equal(await value(), 75, 'losing capture rolls back the drag');
    await mouse('mouseReleased', moved);

    await evaluate(`(() => {
      const separator = handle(horizontal);
      const ancestor = horizontal.parentElement;
      window.handoff = { separatorEvents: inputEvents.length };
      ancestor.addEventListener('pointerdown', event => {
        handoff.trusted = event.isTrusted;
        handoff.bubbled = event.target === separator && event.eventPhase === Event.BUBBLING_PHASE;
        handoff.separatorRequested = separator.hasPointerCapture(event.pointerId);
        ancestor.setPointerCapture(event.pointerId);
        handoff.ancestorRequested = ancestor.hasPointerCapture(event.pointerId);
        handoff.separatorStillRequested = separator.hasPointerCapture(event.pointerId);
      }, { once: true });
      ancestor.addEventListener('gotpointercapture', event => {
        handoff.ancestorActivated = event.isTrusted && event.target === ancestor;
      }, { once: true });
    })()`);
    const contested = await center('horizontal');
    await mouse('mousePressed', contested);
    await mouse('mouseMoved', { x: contested.x - 18, y: contested.y });
    assert.deepEqual(await evaluate(`[
      handoff.trusted, handoff.bubbled, handoff.separatorRequested,
      handoff.ancestorRequested, handoff.separatorStillRequested, handoff.ancestorActivated,
      inputEvents.slice(handoff.separatorEvents).filter(event =>
        event.type === 'gotpointercapture' || event.type === 'lostpointercapture').length,
    ]`), [true, true, true, true, false, true, 0]);
    assert.equal(await value(), 75, 'the competing capture never starts a separator drag');
    await evaluate('handle(horizontal).focus()');
    await key('ArrowLeft');
    assert.equal(await value(), 70, 'keyboard resize works during the competing capture');
    await mouse('mouseReleased', contested);

    await evaluate(`(() => {
      // Spinner repaints can make Chrome deliver gotpointercapture before
      // the delayed handoff. Keep capture pending until the next input.
      for (const spinner of document.querySelectorAll('.mikui-spinner')) {
        for (const animation of spinner.getAnimations({ subtree: true })) animation.pause();
      }
      const separator = handle(horizontal);
      const ancestor = horizontal.parentElement;
      window.delayedHandoff = { separatorEvents: inputEvents.length };
      window.takeover = new Promise(resolve => {
        ancestor.addEventListener('pointerdown', event => {
          delayedHandoff.originalId = event.pointerId;
          delayedHandoff.originalPress = event.isTrusted && event.target === separator;
          // Run after the old zero-delay capture check while the mouse is still down.
          setTimeout(() => {
            delayedHandoff.separatorWasPending = separator.hasPointerCapture(event.pointerId);
            ancestor.setPointerCapture(event.pointerId);
            resolve(ancestor.hasPointerCapture(event.pointerId));
          }, 50);
        }, { once: true });
      });
      ancestor.addEventListener('pointerup', event => {
        delayedHandoff.endedOnAncestor = event.isTrusted && event.target === ancestor
          && event.pointerId === delayedHandoff.originalId;
        event.stopPropagation();
      }, { once: true });
    })()`);
    const delayed = await center('horizontal');
    const outside = { x: delayed.x - 50, y: delayed.y };
    await mouse('mousePressed', delayed);
    assert(await evaluate('takeover'), 'the ancestor took pending capture in a later task');
    await mouse('mouseMoved', outside);
    await mouse('mouseReleased', outside);
    assert(await evaluate(`delayedHandoff.originalPress && delayedHandoff.separatorWasPending
      && delayedHandoff.endedOnAncestor && !inputEvents.slice(delayedHandoff.separatorEvents)
        .some(event => event.type === 'gotpointercapture' || event.type === 'lostpointercapture')`));

    await evaluate(`document.addEventListener('pointerdown', event => {
      const separator = handle(horizontal);
      delayedHandoff.freshPress = event.isTrusted && event.target !== separator
        && event.pointerId === delayedHandoff.originalId;
      separator.setPointerCapture(event.pointerId);
    }, { capture: true, once: true })`);
    await mouse('mousePressed', outside);
    await mouse('mouseMoved', { x: outside.x - 18, y: outside.y });
    assert(await evaluate(`delayedHandoff.freshPress && inputEvents.slice(delayedHandoff.separatorEvents)
      .some(event => event.type === 'gotpointercapture' && event.trusted
        && event.id === delayedHandoff.originalId)`));
    assert.equal(await value(), 70, 'recapturing a reused mouse ID cannot revive the old drag');
    await mouse('mouseReleased', outside);
    assert.equal(await value(), 70, 'the unrelated release leaves the split unchanged');

    await evaluate(`(() => {
      const separator = handle(horizontal);
      const ancestor = horizontal.parentElement;
      window.retake = {};
      window.stealPending = new Promise(resolve => {
        ancestor.addEventListener('pointerdown', event => setTimeout(() => {
          retake.id = event.pointerId;
          retake.requested = separator.hasPointerCapture(event.pointerId);
          ancestor.setPointerCapture(event.pointerId);
          resolve(ancestor.hasPointerCapture(event.pointerId));
        }, 50), { once: true });
      });
      ancestor.addEventListener('gotpointercapture', event => {
        retake.ancestorActivated = event.isTrusted && event.target === ancestor
          && event.pointerId === retake.id;
        separator.setPointerCapture(event.pointerId);
      }, { once: true });
      separator.addEventListener('gotpointercapture', event => {
        retake.separatorActivated = event.isTrusted && event.target === separator
          && event.pointerId === retake.id;
      }, { once: true });
    })()`);
    const retake = await center('horizontal');
    await mouse('mousePressed', retake);
    assert(await evaluate('stealPending'));
    await mouse('mouseMoved', { x: retake.x - 10, y: retake.y });
    await mouse('mouseMoved', { x: retake.x - 24, y: retake.y });
    await mouse('mouseMoved', { x: retake.x - 40, y: retake.y });
    assert(await evaluate('retake.requested && retake.ancestorActivated && retake.separatorActivated'));
    assert.equal(await value(), 70, 'capture returning during the same press cannot revive the offer');
    await evaluate('handle(horizontal).focus()');
    await key('ArrowLeft');
    assert.equal(await value(), 65, 'keyboard works after the return of unowned capture');
    await mouse('mouseReleased', retake);
    assert.equal(await value(), 65);

    const fresh = await center('horizontal');
    await mouse('mousePressed', fresh);
    await mouse('mouseMoved', right);
    assert.equal(await value(), 75, 'a new press on the separator starts a fresh drag');
    await mouse('mouseReleased', right);
    await key('ArrowLeft');
    assert.equal(await value(), 70);

    const tap = await center('horizontal');
    await mouse('mousePressed', tap);
    await mouse('mouseReleased', tap);
    assert.equal(await value(), 70, 'a tap leaves the split unchanged');

    const cleanup = await center('horizontal');
    const cleanupMove = { x: cleanup.x - 18, y: cleanup.y };
    await mouse('mousePressed', cleanup);
    await mouse('mouseMoved', cleanupMove);
    assert(await value() < 70);
    await evaluate("window.dispatchEvent(new Event('blur'))");
    assert.equal(await value(), 70, 'window blur rolls back the drag');
    assert(await evaluate(`!handle(horizontal).hasPointerCapture(
      inputEvents.findLast(event => event.type === 'pointerdown').id)`));
    await mouse('mouseReleased', cleanupMove);

    await mouse('mousePressed', cleanup);
    await mouse('mouseMoved', cleanupMove);
    assert(await value() < 70);
    await evaluate(`(() => {
      const { parentElement, nextSibling } = horizontal;
      horizontal.remove();
      parentElement.insertBefore(horizontal, nextSibling);
    })()`);
    assert.equal(await value(), 70, 'detaching a live split rolls back the drag even after reinsertion');
    await mouse('mouseReleased', cleanupMove);

    for (const mode of ['open', 'closed']) {
      await evaluate(`(() => {
        window.shadowHost = document.createElement('div');
        horizontal.before(shadowHost);
        window.splitTree = shadowHost.attachShadow({ mode: '${mode}' });
        splitTree.append(horizontal);
        window.shadowCapture = [];
        window.shadowListeners = new AbortController();
        for (const name of ['gotpointercapture', 'lostpointercapture']) {
          window.addEventListener(name, event => {
            if (event.isTrusted) shadowCapture.push([name, event.target === shadowHost,
              event.target === document, event.pointerId]);
          }, { capture: true, signal: shadowListeners.signal });
        }
      })()`);
      const point = await center('horizontal');
      const offset = { x: point.x - 35, y: point.y };
      await mouse('mousePressed', point);
      await mouse('mouseMoved', offset);
      assert(await value() < 70, `the ${mode} shadow split resizes with trusted capture`);
      assert(await evaluate(`shadowCapture.some(([name, host]) => name === 'gotpointercapture' && host)`));

      if (mode === 'open') {
        await evaluate('horizontal.remove()');
        await mouse('mouseReleased', offset);
        assert(await evaluate(`shadowCapture.some(([name, , doc, id]) => name === 'lostpointercapture'
          && doc && id === shadowCapture.find(([name, host]) => name === 'gotpointercapture' && host)[3])`));
        await evaluate('splitTree.append(horizontal)');
      } else {
        await evaluate('horizontal.remove(); splitTree.append(horizontal)');
        assert.equal(await value(), 70, 'same-task reinsertion inside a closed shadow root rolls back');
        await mouse('mouseReleased', offset);
      }
      assert.equal(await value(), 70, `detach rolls back the drag inside the ${mode} shadow root`);
      await evaluate('handle(horizontal).focus()');
      assert(await evaluate('splitTree.activeElement === handle(horizontal)'));
      await key('ArrowLeft');
      assert.equal(await value(), 65, 'keyboard works after shadow detach');
      const next = await center('horizontal');
      await mouse('mousePressed', next);
      await mouse('mouseMoved', right);
      await mouse('mouseReleased', right);
      assert.equal(await value(), 75, 'the next drag works after shadow detach');
      await key('ArrowLeft');
      assert.equal(await value(), 70);
      if (mode === 'closed') {
        for (const [location, skipIntervening] of [
          ['same root', false], ['host', false], ['outer root', false], ['host', true],
        ]) {
          const scenario = skipIntervening ? `${location} with intervening events stopped` : location;
          await evaluate(`(() => {
            const location = ${JSON.stringify(location)};
            const separator = handle(horizontal);
            const competitor = location === 'host' ? shadowHost : document.createElement('div');
            if (location === 'same root') splitTree.append(competitor);
            let outerHost;
            if (location === 'outer root') {
              outerHost = document.createElement('div');
              shadowHost.before(outerHost);
              outerHost.attachShadow({ mode: 'closed' }).append(shadowHost, competitor);
            }
            const race = window.closedHandoff = {
              host: outerHost ?? shadowHost, separator, competitor, outerHost,
              skipIntervening: ${skipIntervening},
            };
            const listeners = race.listeners = new AbortController();
            const options = { signal: listeners.signal };
            window.closedTakeover = new Promise(resolve => {
              separator.addEventListener('pointerdown', event => setTimeout(() => {
                race.id = event.pointerId;
                race.originalPress = event.isTrusted;
                race.separatorWasPending = separator.hasPointerCapture(race.id);
                competitor.setPointerCapture(race.id);
                resolve(competitor.hasPointerCapture(race.id));
              }, 50), { ...options, once: true });
            });
            splitTree.addEventListener('gotpointercapture', event => {
              if (event === race.firstCapture) race.firstReachedSplitTree = true;
            }, { ...options, capture: true });
            competitor.addEventListener('gotpointercapture', event => {
              race.competitorActivated = event === race.firstCapture && event.isTrusted
                && event.target === competitor && event.pointerId === race.id && race.returned;
            }, { ...options, once: true });
            separator.addEventListener('gotpointercapture', event => {
              race.separatorActivated = event !== race.firstCapture && event.isTrusted
                && event.target === separator && event.pointerId === race.id;
            }, { ...options, once: true });
          })()`);
          const contested = await center('horizontal');
          await mouse('mousePressed', contested);
          assert(await evaluate('closedTakeover'), `${scenario} competitor took capture in a later task`);
          await mouse('mouseMoved', { x: contested.x - 10, y: contested.y });
          await mouse('mouseMoved', { x: contested.x - 24, y: contested.y });
          await mouse('mouseMoved', { x: contested.x - 40, y: contested.y });
          assert.deepEqual(await evaluate(`[
            closedHandoff.originalPress, closedHandoff.separatorWasPending, closedHandoff.hidden,
            closedHandoff.competitorWasPending, closedHandoff.competitorActivated,
            closedHandoff.separatorActivated, !!closedHandoff.firstReachedSplitTree,
            !!closedHandoff.interveningStopped,
          ]`), [true, true, true, true, true, true, location === 'same root', skipIntervening], scenario);
          assert.equal(await value(), 70, `${scenario} handback cannot revive the offer`);
          await evaluate('handle(horizontal).focus()');
          await key('ArrowLeft');
          assert.equal(await value(), 65, 'keyboard works during the returned capture');
          await mouse('mouseReleased', contested);
          assert.equal(await value(), 65, 'release after the handback leaves keyboard sizing intact');
          await key('ArrowRight');
          await evaluate(`(() => {
            const { competitor, outerHost, listeners } = closedHandoff;
            listeners.abort();
            if (competitor !== shadowHost) competitor.remove();
            if (outerHost) {
              outerHost.before(shadowHost);
              outerHost.remove();
            }
            closedHandoff = null;
          })()`);
          assert.equal(await rootCaptureListeners(), 0, 'no capture observer remains on the root');
        }

        const pendingPoint = await pressPending();
        assert.equal(await rootCaptureListeners(), 0, 'pending capture needs no shadow-root listener');
        await evaluate('horizontal.remove(); splitTree.append(horizontal)');
        assert(await evaluate('!handle(horizontal).hasPointerCapture(pendingId)'));
        await mouse('mouseReleased', pendingPoint);

        await evaluate(`(() => {
          window.captureCheckpoint = {};
          window.addEventListener('gotpointercapture', event => {
            if (event.isTrusted) queueMicrotask(() => { captureCheckpoint.event = event; });
          }, { capture: true, once: true });
          handle(horizontal).addEventListener('gotpointercapture', event => {
            captureCheckpoint.beforeTarget = event === captureCheckpoint.event;
          }, { once: true });
        })()`);
        const point = await center('horizontal');
        await mouse('mousePressed', point);
        await mouse('mouseMoved', { x: point.x - 20, y: point.y });
        assert(await evaluate('captureCheckpoint.beforeTarget'), 'a microtask ran before target confirmation');
        assert(await value() < 70, 'a fresh press can start a drag in the closed root');
        await evaluate(`(() => {
          const [, , , id] = shadowCapture.findLast(([name]) => name === 'gotpointercapture');
          shadowCapture.length = 0;
          handle(horizontal).releasePointerCapture(id);
        })()`);
        await mouse('mouseMoved', { x: point.x - 25, y: point.y });
        assert(await evaluate(`shadowCapture.some(([name, host]) => name === 'lostpointercapture' && host)`));
        assert.equal(await value(), 70, 'retargeted capture loss rolls back the drag');
        await mouse('mouseReleased', point);
      }
      await evaluate('shadowListeners.abort(); shadowHost.before(horizontal); shadowHost.remove()');
    }

    const drag = await center('horizontal');
    const span = await evaluate(`Array.from(horizontal.querySelectorAll('.mikui-resizable-panel'))
      .reduce((width, panel) => width + panel.getBoundingClientRect().width, 0)`);
    await mouse('mousePressed', drag);
    await mouse('mouseMoved', { x: drag.x - 18, y: drag.y });
    const lastValue = await value();
    near(lastValue, 70 - 18 * 100 / span);
    assert(await evaluate(`handle(horizontal).hasPointerCapture(
      inputEvents.findLast(event => event.type === 'pointerdown').id)`));
    await evaluate(`document.getElementById('resizable-preview').open = false`);
    const deadlineClosed = Date.now() + 5000;
    while (await evaluate('horizontal.isConnected') && Date.now() < deadlineClosed) await delay(25);
    assert(await evaluate(`!horizontal.isConnected && !vertical.isConnected &&
      !handle(horizontal).hasPointerCapture(inputEvents.findLast(event => event.type === 'pointerdown').id)`));
    await mouse('mouseReleased', left);
    await evaluate('document.body.append(horizontal); handle(horizontal).focus()');
    // Home on a disposed handle scrolls the catalogue during the next click.
    // Use the same key that moved the live separator above.
    await key('ArrowRight');
    assert.equal(await value(), lastValue, 'disposed separator has no keyboard listener');
    await evaluate(`horizontal.remove(); document.querySelector('#resizable-preview summary').focus()`);
    const {x, y} = await evaluate(`(() => {
      const rect = document.activeElement.getBoundingClientRect();
      return {x:Math.round(rect.x + 10), y:Math.round(rect.y + rect.height / 2)};
    })()`);
    await mouse('mousePressed', {x, y});
    await mouse('mouseReleased', {x, y});
    const deadlineReopened = Date.now() + 5000;
    while (!await evaluate('!!document.querySelector("#resizable-examples [role=separator]")')
      && Date.now() < deadlineReopened) await delay(25);
    assert.deepEqual(await evaluate(`Array.from(document.querySelectorAll('#resizable-examples [role=separator]'),
      node => node.getAttribute('aria-valuenow'))`), ['50', '50']);
    await evaluate(`(() => {
      window.horizontal = document.querySelector('.mikui-resizable[data-orientation=horizontal]');
      const host = document.createElement('div');
      // The showcase's dimensions do not cross the new shadow boundary.
      host.style.cssText = 'position:fixed;left:48px;top:80px;width:460px;height:190px;z-index:1000';
      horizontal.style.width = '100%';
      horizontal.style.height = '100%';
      horizontal.before(host);
      window.splitTree = host.attachShadow({ mode: 'closed' });
      splitTree.append(horizontal);
    })()`);
    const pendingPoint = await pressPending();
    assert.equal(await rootCaptureListeners(), 0);
    await evaluate(`document.getElementById('resizable-preview').open = false`);
    const deadlineDropped = Date.now() + 5000;
    while (await evaluate('horizontal.isConnected') && Date.now() < deadlineDropped) await delay(25);
    assert(await evaluate('!horizontal.isConnected && !handle(horizontal).hasPointerCapture(pendingId)'));
    assert.equal(await rootCaptureListeners(), 0, 'dropping a pending owner removes its root listener');
    await mouse('mouseReleased', pendingPoint);

    const events = await evaluate('inputEvents');
    assert(events.some(e => e.trusted && e.key === 'ArrowRight' && e.prevented));
    assert(events.some(e => e.trusted && e.key === 'ArrowDown' && !e.prevented));
    assert(events.some(e => e.trusted && e.type === 'lostpointercapture'));
    assert.deepEqual(browserErrors, [], 'no browser exceptions or Rust errors');
    console.log('PASS: layout, ARIA, trusted keyboard, mouse capture and handoff, touch cancellation, blur, detach, content identity, teardown');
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

try {
  await run();
} finally {
  server.closeAllConnections();
  server.close();
}
