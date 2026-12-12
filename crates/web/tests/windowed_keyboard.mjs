// Build with cargo test -p mikui-web --target wasm32-unknown-unknown
// --features webgpu --test windowed_collection --no-run. Run wasm-bindgen
// --target web --out-name fixture --out-dir <dir> on the resulting .wasm, then
// run node crates/web/tests/windowed_keyboard.mjs <dir>. Requires ChromeDriver.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { readFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { join } from 'node:path';
import { setTimeout } from 'node:timers/promises';

const fixtureDir = process.argv[2];
assert.ok(fixtureDir, 'Pass the directory containing fixture.js and fixture_bg.wasm');
const files = {
  '/': ['text/html', '<!doctype html><meta charset="utf-8"><body></body>'],
  '/fixture.js': ['text/javascript', await readFile(join(fixtureDir, 'fixture.js'))],
  '/fixture_bg.wasm': ['application/wasm', await readFile(join(fixtureDir, 'fixture_bg.wasm'))],
};
const server = createServer((request, response) => {
  if (!Object.hasOwn(files, request.url)) {
    response.writeHead(404).end();
    return;
  }
  const [type, body] = files[request.url];
  response.writeHead(200, { 'content-type': type }).end(body);
});
await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
const driver = spawn(process.env.CHROMEDRIVER || 'chromedriver', ['--port=0']);
let session;
try {
  const port = await Promise.race([
    new Promise((resolve, reject) => {
      let output = '';
      driver.stdout.on('data', chunk => {
        output += chunk;
        const match = output.match(/was started successfully on port (\d+)/);
        if (match) resolve(match[1]);
      });
      driver.on('error', reject);
      driver.on('exit', code => reject(new Error(`ChromeDriver exited ${code}: ${output}`)));
    }),
    setTimeout(10_000, undefined, { ref: false }),
  ]);
  assert.ok(port, 'ChromeDriver did not start');
  const request = async (path, method, body) => {
    const response = await fetch(`http://127.0.0.1:${port}${path}`, {
      method,
      headers: { 'content-type': 'application/json' },
      body: body === undefined ? undefined : JSON.stringify(body),
      signal: AbortSignal.timeout(60_000),
    });
    const { value } = await response.json();
    assert.ok(response.ok, `${path}: ${JSON.stringify(value)}`);
    return value;
  };
  const sessionInfo = await request('/session', 'POST', {
    capabilities: { alwaysMatch: {
      browserName: 'chrome',
      'goog:loggingPrefs': { browser: 'ALL' },
      'goog:chromeOptions': {
        binary: process.env.CHROME_BIN || undefined,
        args: ['--headless', '--no-sandbox', '--disable-dev-shm-usage', '--enable-unsafe-webgpu',
          ...(process.env.CHROME_EXTRA_ARGS || '').split(/\s+/).filter(Boolean)],
      },
    } },
  });
  session = (path, method, body) => request(`/session/${sessionInfo.sessionId}${path}`, method, body);
  const page = `http://127.0.0.1:${server.address().port}/`;
  const run = script => session('/execute/sync', 'POST', { script, args: [] });
  const setup = async script => {
    await session('/url', 'POST', { url: page });
    const source = `
      (async () => {
        const fixture = await import('/fixture.js');
        await fixture.default();
        document.addEventListener('keydown', event => {
          if (event.key !== 'Shift') window.trusted = event.isTrusted;
        }, true);
        ${script}
      })().then(() => {
        document.body.dataset.ready = 'ok';
      }, error => {
        document.body.dataset.ready = String(error);
      });
    `;
    await session('/execute/sync', 'POST', { script: `
      const fixture = document.createElement('script');
      fixture.type = 'module';
      fixture.textContent = arguments[0];
      document.head.append(fixture);
    `, args: [source] });
    const deadline = Date.now() + 30_000;
    let ready;
    while (!ready && Date.now() < deadline) {
      ready = await run('return document.body.dataset.ready');
      if (!ready) await setTimeout(50);
    }
    assert.equal(ready, 'ok', 'Fixture startup');
  };
  const press = async (value, reverse = false) => {
    const shift = '\uE008';
    const keyDown = value => ({ type: 'keyDown', value });
    const keyUp = value => ({ type: 'keyUp', value });
    await run('window.trusted = false');
    await session('/actions', 'POST', { actions: [{ type: 'key', id: 'keyboard', actions: [
      ...(reverse ? [keyDown(shift)] : []), keyDown(value), keyUp(value),
      ...(reverse ? [keyUp(shift)] : []),
    ] }] });
    assert.equal(await run('return window.trusted'), true);
  };
  const tab = reverse => press('\uE004', reverse);
  const focus = () => run('return document.activeElement.id');

  await setup(`
    const wrapper = fixture.issue_275_mount_dialogs();
    window.area = wrapper.firstElementChild;
    const triggers = area.querySelectorAll('.alert-dialog-trigger');
    window.dialogTrigger = triggers[triggers.length - 1];
    dialogTrigger.click();
    window.dialog = document.activeElement.closest('[role=alertdialog]');
    window.dialogButtons = [...dialog.querySelectorAll('button')];
    window.initialTriggers = triggers.length;
    dialogButtons[1].focus();
  `);
  for (const [reverse, index] of [[false, 0], [true, 1], [false, 0], [true, 1]]) {
    await tab(reverse);
    assert.equal(await run(`return document.activeElement === dialogButtons[${index}]
      && dialogTrigger.isConnected
      && area.querySelectorAll('.alert-dialog-trigger').length === initialTriggers`), true);
  }
  await run(`area.scrollTop = 3000; area.dispatchEvent(new Event('scroll'));`);
  assert.equal(await run('return dialogTrigger.isConnected && dialog.contains(document.activeElement)'), true);
  await press('\uE00C'); // Escape restores focus before collection navigation resumes.
  assert.equal(await run(`return document.activeElement === dialogTrigger
    && dialogTrigger.getAttribute('aria-expanded') === 'false'`), true);
  await run(`area.scrollTop = 3000; area.dispatchEvent(new Event('scroll'));`);
  assert.equal(await run('return dialogTrigger.isConnected'), false);
  console.log('PASS DOM trusted modal Tab, Shift+Tab and Escape precede collection navigation; focused modal survives scroll');

  await setup(`
    const wrapper = fixture.issue_275_mount_radios();
    wrapper.insertAdjacentHTML('afterend', '<button id="after">After</button>');
    wrapper.querySelector('input:checked').focus();
  `);
  for (const [reverse, label] of [[false, 'Row 79'], [true, 'Row 0'], [false, 'Row 79']]) {
    await tab(reverse);
    assert.equal(await run(`
      const active = document.activeElement;
      return active.matches('input:checked') && active.parentElement.textContent;
    `), label);
  }
  await tab();
  assert.equal(await focus(), 'after');
  console.log('PASS DOM trusted Tab and Shift+Tab use the checked middle radio as one stop');

  await setup(`
    document.body.innerHTML = '<button id="before">Before</button><canvas id="canvas" style="width:320px;height:120px"></canvas><button id="after">After</button>';
    await fixture.issue_275_mount_canvas(document.querySelector('canvas'));
    document.querySelector('#before').focus();
  `);
  await tab(); // Enter the canvas on the scroll area.
  assert.equal(await focus(), 'canvas');
  const activateRow = async index => {
    await run("delete document.querySelector('canvas').dataset.activatedRow");
    await press(' ');
    assert.equal(await run("return document.querySelector('canvas').dataset.activatedRow"), index);
  };
  for (const [reverse, index] of [[false, '0'], [false, '76'], [true, '0'], [false, '76']]) {
    await tab(reverse);
    assert.equal(await focus(), 'canvas', `Canvas lost focus before row ${index}`);
    await activateRow(index);
  }
  await tab();
  assert.equal(await focus(), 'after');
  await tab(true);
  assert.equal(await focus(), 'canvas');
  await activateRow('76');
  console.log(`PASS rendered WebGPU trusted Tab skips ChildrenHandled rows in both directions and exits only at the boundary (Chromium ${sessionInfo.capabilities.browserVersion})`);
} catch (error) {
  if (session) {
    const logs = await session('/log', 'POST', { type: 'browser' });
    for (const log of logs) console.error(log.message);
  }
  throw error;
} finally {
  try {
    if (session) await session('', 'DELETE');
  } finally {
    driver.kill();
    server.close();
  }
}
