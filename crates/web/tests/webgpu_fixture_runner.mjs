// Shared WebDriver server and trusted-key runner for the isolated Wasm fixtures.
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { join } from 'node:path';

export async function withWebGpuFixture(directory, test, { mount = 'issue_601_mount', snapshot = 'issue_601_state' } = {}) {
  assert.ok(directory, 'Pass the directory containing fixture.js and fixture_bg.wasm');
  const files = {
    '/': ['text/html', '<!doctype html><meta charset="utf-8"><body></body>'],
    '/fixture.js': ['text/javascript', await readFile(join(directory, 'fixture.js'))],
    '/fixture_bg.wasm': ['application/wasm', await readFile(join(directory, 'fixture_bg.wasm'))],
  };
  const server = createServer((request, response) => {
    const file = files[request.url];
    if (!file) return response.writeHead(404).end();
    response.writeHead(200, { 'content-type': file[0] }).end(file[1]);
  });
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
  const driver = process.env.CHROMEDRIVER_REMOTE || 'http://127.0.0.1:9515';
  const request = async (path, method, body) => {
    const response = await fetch(`${driver}${path}`, {
      method,
      headers: { 'content-type': 'application/json' },
      body: body === undefined ? undefined : JSON.stringify(body),
      signal: AbortSignal.timeout(60_000),
    });
    const { value } = await response.json();
    assert.ok(response.ok, `${path}: ${JSON.stringify(value)}`);
    return value;
  };
  let session;
  try {
    // A fixed window: the default viewport is 413 px high in Google Chrome and 356 px in
    // Chrome for Testing, and the scripts move the pointer below that.
    const options = process.env.CHROME_DEBUGGER_ADDRESS
      ? { debuggerAddress: process.env.CHROME_DEBUGGER_ADDRESS }
      : { binary: process.env.CHROME_BIN || undefined,
        args: ['--headless', '--window-size=1280,1000', '--disable-component-update', '--disable-background-networking', '--no-sandbox', '--enable-unsafe-webgpu',
          ...(process.env.CHROME_EXTRA_ARGS || '').split(/\s+/).filter(Boolean)] };
    const info = await request('/session', 'POST', {
      capabilities: { alwaysMatch: { browserName: 'chrome', 'goog:chromeOptions': options } },
    });
    session = (path, method, body) => request(`/session/${info.sessionId}${path}`, method, body);
    const run = script => session('/execute/sync', 'POST', { script, args: [] });
    const state = () => run(`return JSON.parse(fixture.${snapshot}())`);
    const keyResult = async () => {
      assert.equal(await run('return window.trusted'), true, 'Keyboard event must be trusted');
      return run('return { code:lastKey.code, repeat:lastKey.repeat, prevented:lastKey.defaultPrevented }');
    };
    const key = async (type, value) => {
      await run('window.trusted = false');
      await session('/actions', 'POST', { actions: [{ type: 'key', id: 'keyboard', actions: [{ type, value }] }] });
      return keyResult();
    };
    // WebDriver can emit another down without setting repeat. CDP supplies
    // the browser's real repeat flag while the WebDriver key remains held.
    const repeatKey = async (key, code, virtualKey) => {
      await run('window.trusted = false');
      await session('/goog/cdp/execute', 'POST', { cmd: 'Input.dispatchKeyEvent', params: {
        type: 'rawKeyDown', key, code, windowsVirtualKeyCode: virtualKey,
        autoRepeat: true, isKeypad: code === 'NumpadEnter',
      } });
      const event = await keyResult();
      assert.equal(event.repeat, true, 'Repeat event must have the browser repeat flag');
      return event;
    };
    const press = async value => { await key('keyDown', value); await key('keyUp', value); };
    const tab = () => press('\uE004');
    const reverseTab = async () => {
      await key('keyDown', '\uE008');
      await tab();
      await key('keyUp', '\uE008');
    };
    const setup = async windowed => {
      await session('/url', 'POST', { url: `http://127.0.0.1:${server.address().port}/` });
      const error = await session('/execute/async', 'POST', { script: `
        const done = arguments[arguments.length - 1];
        (async () => {
          window.fixture = await import('/fixture.js');
          await fixture.default();
          document.body.innerHTML = '<button id="before">Before</button><canvas style="width:800px;height:300px"></canvas><button id="after">After</button>';
          window.canvas = document.querySelector('canvas');
          document.addEventListener('keydown', event => { window.trusted = event.isTrusted; window.lastKey = event; }, true);
          document.addEventListener('keyup', event => { window.trusted = event.isTrusted; window.lastKey = event; }, true);
          await fixture.${mount}(canvas, ${windowed});
          document.querySelector('#before').focus();
        })().then(() => done(null), error => done(String(error)));
      `, args: [] });
      assert.equal(error, null, 'Fixture startup');
    };

    await test({ run, state, key, repeatKey, press, tab, reverseTab, setup, session, info });
  } finally {
    try { if (session) await session('', 'DELETE'); }
    finally { server.close(); }
  }

}
