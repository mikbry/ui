// Launcher lifecycle controls; run after build.sh, with Node 22+ (no Chrome
// needed). Real fixture readiness is still checked separately in Chrome.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { mkdtemp, readFile, readdir, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const root = await mkdtemp(join(tmpdir(), 'mikui-launch-controls-'));
const fake = join(root, 'chrome.mjs');
const marker = join(root, 'launch.json');
const measure = new URL('./measure-input-text.mjs', import.meta.url).href;
const descendantScript = join(root, 'stderr-holder.cjs');
await writeFile(descendantScript, `
  const { writeFileSync } = require('node:fs');
  setTimeout(() => {
    writeFileSync(process.env.LAUNCH_MARKER + '.expired', 'self-expired');
    process.exit(0);
  }, 12000);
  process.stderr.write('retained stderr sentinel\\n', () => {
    process.send('ready'); process.disconnect();
  });
`);
await writeFile(fake, `#!${process.execPath}
import { writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { spawn } from 'node:child_process';
const profile = process.argv.find(arg => arg.startsWith('--user-data-dir=')).split('=')[1];
writeFileSync(process.env.LAUNCH_MARKER, JSON.stringify({pid:process.pid, profile, args:process.argv.slice(2)}));
const mode = process.env.LAUNCH_MODE;
// Even a host that denies the harness's cleanup signals must eventually
// release these test-only processes.
setTimeout(() => process.exit(99), 20000).unref();
if (mode === 'retained-stderr') {
  const descendant = spawn(process.execPath, [process.env.LAUNCH_DESCENDANT],
    { stdio: ['ignore', 'ignore', 'inherit', 'ipc'] });
  descendant.once('message', () => {
    writeFileSync(process.env.LAUNCH_MARKER, JSON.stringify({pid:process.pid, profile,
      descendantPid:descendant.pid, args:process.argv.slice(2)}));
    process.exit(25);
  });
}
else if (mode === 'exit') process.stderr.write('early exit sentinel\\n', () => process.exit(23));
else if (mode === 'signal') process.stderr.write('signal sentinel\\n', () => process.kill(process.pid, 'SIGTERM'));
else {
  // Flood unused stdout as well as stderr; neither may block startup.
  process.stdout.write('o'.repeat(256 * 1024));
  process.stderr.write('x'.repeat(64 * 1024) + '\\nstartup tail sentinel\\n');
  if (mode === 'late-port' || mode === 'cdp-hang' || mode === 'cdp-exit' || mode === 'ws-hang') {
    const server = createServer((req, res) => {
      if (mode === 'late-port') res.end('[]');
      if (mode === 'ws-hang') res.end(JSON.stringify([{ type:'page',
        webSocketDebuggerUrl:'ws://127.0.0.1:' + server.address().port + '/devtools/page/fake' }]));
    });
    server.on('upgrade', () => {});
    server.listen(0, '127.0.0.1', async () => {
      if (mode === 'late-port') await new Promise(done => setTimeout(done, 11000));
      writeFileSync(profile + '/DevToolsActivePort', String(server.address().port) + '\\n');
      if (mode === 'cdp-exit') setTimeout(() => process.exit(24), 500);
    });
  }
  if (mode === 'timeout') process.on('SIGTERM', () => {});
  setInterval(() => {}, 1000);
}
`, { mode: 0o755 });

async function run(mode, expected, maxMs) {
  const start = performance.now();
  const child = spawn(process.execPath, ['--input-type=module', '-e', `
    import { withPage, closeServer } from ${JSON.stringify(measure)};
    setTimeout(() => process.exit(98), 20000).unref();
    try {
      await withPage('http://127.0.0.1:1/unreachable', () => { throw Error('callback must not run'); },
        { coldStart: process.env.LAUNCH_MODE === 'late-port' });
    }
    catch (error) { console.error(error.message); process.exitCode = 1; }
    finally { closeServer(); }
  `], { env: { ...process.env, CHROME_BIN: mode === 'spawn' ? join(root, 'missing-chrome') : fake,
    CHROME_EXTRA_ARGS: '', TMPDIR: root, LAUNCH_MODE: mode, LAUNCH_MARKER: marker,
    LAUNCH_DESCENDANT: descendantScript },
    stdio: ['ignore', 'pipe', 'pipe'] });
  let output = '';
  child.on('error', error => { output += error.message; });
  child.stdout.on('data', chunk => { output += chunk; });
  child.stderr.on('data', chunk => { output += chunk; });
  const timer = setTimeout(() => child.kill('SIGKILL'), maxMs);
  let code, signal;
  try { [code, signal] = await new Promise(done => child.once('close', (...args) => done(args))); }
  finally { clearTimeout(timer); }
  const elapsed = performance.now() - start;
  assert(elapsed < maxMs, `${mode} took ${Math.round(elapsed)}ms (limit ${maxMs}ms): ${output}`);
  assert.equal(signal, null, `${mode} hung: ${output}`);
  assert.equal(code, 1, output);
  if (['timeout', 'late-port', 'cdp-hang', 'ws-hang'].includes(mode)) {
    assert(performance.now() - start >= 10000, 'do not fail before the real startup deadline');
  }
  for (const pattern of expected) assert.match(output, pattern);
  assert.match(output, /elapsed=\d+ms pid=.*exitCode=.*signal=/);
  assert(output.length < 19000, 'diagnostics must be bounded');
  assert(!output.includes('callback must not run'), 'failed launch must not enter the fixture callback');
  assert.deepEqual((await readdir(root)).filter(name => name.startsWith('mikui-measure-')), [], 'profile cleaned up');
  if (mode !== 'spawn') {
    const launch = JSON.parse(await readFile(marker, 'utf8'));
    assert.throws(() => process.kill(launch.pid, 0), { code: 'ESRCH' }, 'browser process reaped');
    await assert.rejects(readFile(join(launch.profile, 'DevToolsActivePort')), { code: 'ENOENT' });
    if (mode === 'retained-stderr') {
      assert.doesNotThrow(() => process.kill(launch.descendantPid, 0), 'release stderr without killing descendants');
      await assert.rejects(readFile(marker + '.expired'), { code: 'ENOENT' }, 'return before descendant self-expires');
    }
  }
  console.log(`PASS browser startup ${mode} (${Math.round(performance.now() - start)}ms)`);
}

// The old document can still report success when the picker starts navigation.
async function checkReload() {
  const { waitForPaneReload, closeServer } = await import(measure);
  const old = { origin: 1, language: 'ar', smoke: 'pass' };
  const next = { origin: 2, language: 'he' };
  const responses = [old, new Error('Execution context was destroyed'), next, { ...next, smoke: 'pass' }];
  const cdp = { async send(method) {
    assert.equal(method, 'Runtime.evaluate');
    assert.ok(responses.length, 'unexpected extra readiness probe');
    const value = responses.shift();
    if (value instanceof Error) throw value;
    return { result: { value } };
  } };
  try {
    await waitForPaneReload(cdp, old.origin, 'he');
    assert.equal(responses.length, 0, 'wait for the replacement document to mount');
    responses.push({ ...next, smoke: 'fail' });
    await assert.rejects(waitForPaneReload(cdp, old.origin, 'he'), /Unexpected pane.*fail/);
    responses.push({ ...next, language: 'en', smoke: 'pass' });
    await assert.rejects(waitForPaneReload(cdp, old.origin, 'he'), /Unexpected pane.*en/);
  } finally {
    closeServer();
  }
}

try {
  await checkReload();
  await run('retained-stderr', [/Chrome exited before CDP was ready/, /exitCode=25/, /retained stderr sentinel/], 5000);
  await run('spawn', [/Chrome spawn failed:.*ENOENT/, /pid=\(none\)/, /stderr:\n\(empty\)/], 5000);
  await run('exit', [/Chrome exited before CDP was ready/, /exitCode=23/, /early exit sentinel/], 5000);
  await run('signal', [/Chrome exited before CDP was ready/, /signal=SIGTERM/, /signal sentinel/], 5000);
  await run('timeout', [/DevToolsActivePort within 10s/, /exitCode=null signal=null/,
    /stderr \(last 16384 of \d+ bytes\)/, /startup tail sentinel/], 18000);
  // Reach CDP on the original cold launch, then reject the empty target list.
  await run('late-port', [/no page target: \[\]/, /startup tail sentinel/], 18000);
  await run('cdp-exit', [/Chrome exited before CDP was ready/, /exitCode=24/, /startup tail sentinel/], 5000);
  await run('cdp-hang', [/could not open a CDP WebSocket within 10s/, /startup tail sentinel/], 15000);
  await run('ws-hang', [/could not open a CDP WebSocket within 10s/, /startup tail sentinel/], 15000);
} finally {
  // Never signal the orphan or a process group. Its own bounded lifetime
  // releases the inherited descriptor even when a regression hangs the runner.
  try {
    const expiryDeadline = performance.now() + 15000;
    while (performance.now() < expiryDeadline) {
      if (await readFile(marker + '.expired', 'utf8').catch(() => null)) break;
      await new Promise(done => setTimeout(done, 50));
    }
    assert.equal(await readFile(marker + '.expired', 'utf8'), 'self-expired', 'descendant ends itself');
  } finally { await rm(root, { recursive: true, force: true }); }
}
