// Generate fixture.js with wasm-bindgen --target web --out-name fixture from
// the toggle_keyboard Wasm test binary, then pass its directory to this script.
// Requires ChromeDriver; CHROMEDRIVER_REMOTE and CHROME_DEBUGGER_ADDRESS can
// attach to a browser recovered by the host preflight.
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { join } from 'node:path';

const directory = process.argv[2];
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
  const options = process.env.CHROME_DEBUGGER_ADDRESS
    ? { debuggerAddress: process.env.CHROME_DEBUGGER_ADDRESS }
    : { binary: process.env.CHROME_BIN || undefined,
      args: ['--headless', '--no-sandbox', '--enable-unsafe-webgpu',
        ...(process.env.CHROME_EXTRA_ARGS || '').split(/\s+/).filter(Boolean)] };
  const info = await request('/session', 'POST', {
    capabilities: { alwaysMatch: { browserName: 'chrome', 'goog:chromeOptions': options } },
  });
  session = (path, method, body) => request(`/session/${info.sessionId}${path}`, method, body);
  const run = script => session('/execute/sync', 'POST', { script, args: [] });
  const state = () => run('return JSON.parse(fixture.issue_601_state())');
  const key = async (type, value) => {
    await run('window.trusted = false');
    await session('/actions', 'POST', { actions: [{ type: 'key', id: 'keyboard', actions: [{ type, value }] }] });
    assert.equal(await run('return window.trusted'), true, 'Keyboard event must be trusted');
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
        document.addEventListener('keydown', event => { window.trusted = event.isTrusted; }, true);
        document.addEventListener('keyup', event => { window.trusted = event.isTrusted; }, true);
        await fixture.issue_601_mount(canvas, ${windowed});
        document.querySelector('#before').focus();
      })().then(() => done(null), error => done(String(error)));
    `, args: [] });
    assert.equal(error, null, 'Fixture startup');
  };

  await setup(false);
  await tab(); // Enter canvas on Before.
  assert.equal((await state()).focus, 'Button: Before');
  await tab(); // Disabled and hidden Toggles are skipped.
  assert.equal((await state()).focus, 'Toggle: unchecked');
  await key('keyDown', ' ');
  await key('keyDown', ' '); // A held physical key produces repeat.
  assert.equal((await state()).armed, true);
  assert.equal((await state()).focus, 'Toggle: unchecked');
  await press('\uE007'); // Enter cannot steal Space's release.
  assert.equal((await state()).armed, true);
  await key('keyUp', ' ');
  assert.equal((await state()).focus, 'Toggle: checked');
  await press('\uE007');
  assert.equal((await state()).focus, 'Toggle: unchecked');

  await tab();
  await key('keyDown', ' ');
  assert.deepEqual((await state()).changes, []);
  await key('keyUp', ' ');
  assert.deepEqual((await state()).changes, ['true']);
  await key('keyDown', ' ');
  await press('\uE00C'); // Escape cancels the gesture.
  await key('keyUp', ' ');
  assert.deepEqual((await state()).changes, ['true']);

  // Responsive projection observes a hidden target, then showing it again
  // cannot recover the old held gesture.
  await run('document.querySelector("#before").focus()');
  await tab();
  await tab();
  await key('keyDown', ' ');
  await run('canvas.style.width = "400px"');
  await run('return new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve(null))))');
  assert.equal((await state()).armed, false);
  await run('canvas.style.width = "800px"');
  await key('keyUp', ' ');
  assert.deepEqual((await state()).changes, ['true']);
  await run('document.querySelector("#before").focus()');
  await tab();
  await tab();
  assert.equal((await state()).focus, 'Toggle: unchecked');
  console.log('PASS trusted Toggle release, repeat, key ownership, handlerless mutation, Escape and responsive projection');

  await setup(true);
  await tab(); // ScrollArea
  for (let index = 0; index < 80; index++) {
    await tab();
    assert.equal((await state()).focus, 'Toggle: unchecked');
    await press(' ');
    assert.equal((await state()).changes.at(-1), `${index}:true`);
  }
  await tab();
  assert.equal(await run('return document.activeElement.id'), 'after');
  await reverseTab(); // Back into the last materialized Toggle.
  assert.equal((await state()).focus, 'Toggle: checked');
  await reverseTab();
  await press(' ');
  assert.equal((await state()).changes.at(-1).split(':')[0], '78');
  console.log(`PASS trusted WebGPU windowed Toggle Tab/Shift+Tab and canvas boundary traversal (Chrome ${info.capabilities.browserVersion})`);
} finally {
  try { if (session) await session('', 'DELETE'); }
  finally { server.close(); }
}
