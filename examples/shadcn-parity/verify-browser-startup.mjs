// Launcher lifecycle controls; run after build.sh, with Node 22+ and Chrome
// (CHROME_BIN). The startup failures use a stand-in for the browser, the ends
// of a script (#1367) real Chrome.
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { existsSync } from 'node:fs';
import { mkdir, mkdtemp, readFile, readdir, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = await mkdtemp(join(tmpdir(), 'mikui-launch-controls-'));
const fake = join(root, 'chrome.mjs');
const markerOf = mode => join(root, mode, 'launch.json');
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
const mode = process.env.LAUNCH_MODE;
// Before the marker: whoever reads it may send the signal at once.
if (mode === 'timeout') process.on('SIGTERM', () => {});
const profile = process.argv.find(arg => arg.startsWith('--user-data-dir=')).split('=')[1];
writeFileSync(process.env.LAUNCH_MARKER, JSON.stringify({pid:process.pid, profile, args:process.argv.slice(2)}));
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
  setInterval(() => {}, 1000);
}
`, { mode: 0o755 });

async function run(mode, expected, maxMs) {
  const dir = join(root, mode), marker = markerOf(mode);
  await mkdir(dir);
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
    CHROME_EXTRA_ARGS: '', PARITY_PORT: '', TMPDIR: dir, LAUNCH_MODE: mode, LAUNCH_MARKER: marker,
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
  assert.deepEqual((await readdir(dir)).filter(name => name.startsWith('mikui-measure-')), [], 'profile cleaned up');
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

// The measured comparison starts several browsers at once, so a port that comes
// after 11 s is still awaited: it gets as far as the empty list of pages.
async function checkMeasuredColdStart() {
  const start = performance.now();
  const dir = join(root, 'measured');
  await mkdir(dir);
  const child = spawn(process.execPath, [fileURLToPath(new URL('./measured/verify.mjs', import.meta.url)), 'switch'], {
    env: { ...process.env, CHROME_BIN: fake, CHROME_EXTRA_ARGS: '', PARITY_PORT: '', TMPDIR: dir,
      LAUNCH_MODE: 'late-port', LAUNCH_MARKER: markerOf('measured') },
    stdio: ['ignore', 'pipe', 'pipe'] });
  let output = '';
  child.stdout.on('data', chunk => { output += chunk; });
  child.stderr.on('data', chunk => { output += chunk; });
  const timer = setTimeout(() => child.kill('SIGKILL'), 30000);
  let ended;
  try { ended = await new Promise(done => child.once('close', (...args) => done(args))); }
  finally { clearTimeout(timer); }
  // Its other browsers are ended by their watchers.
  const profiles = async () => (await readdir(dir)).filter(name => name.startsWith('mikui-measure-'));
  await until(async () => (await profiles()).length === 0, 10000);
  assert.deepEqual(ended, [1, null], output);
  assert.doesNotMatch(output, /never wrote DevToolsActivePort/);
  assert.match(output, /no page target: \[\]/);
  assert.deepEqual(await profiles(), [], 'profiles cleaned up');
  console.log(`PASS measured comparison awaits a cold start (${Math.round(performance.now() - start)}ms)`);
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

// However a script ends, neither its browsers nor their profile folders stay
// (#1367). Every process here is known by the pid its own launch recorded.
const chrome = join(root, 'real-chrome.sh');
await writeFile(chrome, `#!/bin/sh
for arg; do case "$arg" in --user-data-dir=*)
  printf '{"pid":%s,"profile":"%s"}' "$$" "\${arg#*=}" > "$TMPDIR/launch-$$" ;;
esac; done
exec "$REAL_CHROME" ${process.platform === 'linux' ? '--no-sandbox ' : ''}"$@"
`, { mode: 0o755 });
const realChrome = process.env.CHROME_BIN ?? (process.platform === 'darwin'
  ? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome' : 'google-chrome');
const alive = pid => { try { process.kill(pid, 0); return true; } catch { return false; } };
async function until(condition, ms) {
  const deadline = performance.now() + ms;
  for (;;) {
    const value = await condition();
    if (value || performance.now() > deadline) return value;
    await new Promise(done => setTimeout(done, 50));
  }
}

const ENDS = [
  { name: 'normal', body: '', code: 0 },
  { name: 'error', body: `throw Error('from the page callback');`, code: 1 },
  { name: 'exit', body: 'process.exit(3);', code: 3 },
  { name: 'uncaught error, two browsers', browsers: 2, code: 1,
    body: `if (++open === 2) setTimeout(() => { throw Error('uncaught'); }); await forever;` },
  ...['SIGTERM', 'SIGINT', 'SIGHUP', 'SIGKILL'].map(signal => ({ name: signal, signal })),
  { name: 'SIGKILL to the process group', signal: 'SIGKILL', group: true },
  // As run-checks.mjs stops a check: every process that descends from it.
  { name: 'SIGKILL to the process tree', signal: 'SIGKILL', tree: true },
  // Frozen helpers cannot notice that their browser is gone.
  { name: 'SIGKILL, helpers outlive the browser', signal: 'SIGKILL', orphans: true },
  // The stand-in never opens its port and ignores SIGTERM.
  { name: 'SIGKILL during startup', signal: 'SIGKILL', fake: true },
];

// `pid` and everything that descends from it.
function processTree(pid) {
  const rows = execFileSync('ps', ['-A', '-ww', '-o', 'pid=,ppid=,command='], { encoding: 'utf8', maxBuffer: 1 << 26 })
    .split('\n').map(line => /^\s*(\d+)\s+(\d+)\s+(.*)$/.exec(line)).filter(Boolean)
    .map(row => ({ pid: Number(row[1]), parent: Number(row[2]), command: row[3] }));
  const found = rows.filter(row => row.pid === pid);
  for (let i = 0; i < found.length; i++) found.push(...rows.filter(row => row.parent === found[i].pid));
  return found;
}

async function runEnd({ name, body = 'await forever;', browsers = 1, code = null, signal = null, group, tree, orphans, fake: standIn }) {
  const start = performance.now();
  const dir = join(root, `end-${ENDS.findIndex(end => end.name === name)}`);
  await mkdir(dir);
  const child = spawn(process.execPath, ['--input-type=module', '-e', `
    import { withPage, closeServer } from ${JSON.stringify(measure)};
    setTimeout(() => process.exit(98), 60000).unref();
    const forever = new Promise(() => {});
    let open = 0;
    const page = 'data:text/html,<html data-smoke=pass>';
    try {
      await Promise.all(Array.from({ length: ${browsers} }, () =>
        withPage(page, async () => { console.log('open'); ${body} }, { coldStart: true })));
    } finally { closeServer(); }
  `], { detached: Boolean(group), stdio: ['ignore', 'pipe', 'pipe'],
    env: { ...process.env, CHROME_BIN: standIn ? fake : chrome, REAL_CHROME: realChrome, TMPDIR: dir,
      PARITY_PORT: '', LAUNCH_MODE: 'timeout', LAUNCH_MARKER: join(dir, 'launch-stand-in') } });
  let output = '', ended = null, helpers = [];
  child.stdout.on('data', chunk => { output += chunk; });
  child.stderr.on('data', chunk => { output += chunk; });
  child.once('exit', (...args) => { ended = args; });
  const launches = async () => {
    const files = (await readdir(dir)).filter(file => file.startsWith('launch-'));
    const read = await Promise.all(files.map(async file => {
      try { return JSON.parse(await readFile(join(dir, file), 'utf8')); } catch { return null; }
    }));
    return read.filter(Boolean);
  };
  try {
    if (signal) {
      await until(async () => ended || (standIn ? (await launches()).length : output.includes('open')), 45000);
      assert.equal(ended, null, `ended by itself: ${output}`);
      const [launch] = await launches();
      assert(alive(launch.pid) && existsSync(launch.profile), 'the browser runs before the script ends');
      const targets = [group ? -child.pid : child.pid];
      if (tree) {
        targets.push(...processTree(child.pid).slice(1).map(row => row.pid));
        assert(targets.includes(launch.pid), 'the browser descends from the script');
      }
      if (!standIn) {
        helpers = processTree(launch.pid).slice(1).map(row => row.pid);
        assert(helpers.length > 0, 'the browser has helper processes');
      }
      if (orphans) {
        // Not those that only end with a pipe, such as a launcher's `cat`.
        const frozen = processTree(launch.pid).slice(1).filter(row => row.command.includes(launch.profile));
        assert(frozen.length > 0, 'the browser has helper processes of this profile');
        for (const { pid } of frozen) process.kill(pid, 'SIGSTOP');
        process.kill(launch.pid, 'SIGKILL');
        await until(() => !alive(launch.pid), 5000);
        await new Promise(done => setTimeout(done, 500));
        // The system may end some of them with their parent.
        assert(frozen.some(({ pid }) => alive(pid)), 'helpers outlive their browser');
        helpers = [...new Set([...helpers, ...frozen.map(row => row.pid)])];
      }
      for (const pid of targets) try { process.kill(pid, signal); } catch { /* Already gone. */ }
    }
    await until(() => ended, 45000);
    assert.deepEqual(ended, [code, signal], output);
    const started = await launches();
    assert.equal(started.length, browsers, output);
    // Below the 20 s after which the stand-in ends itself.
    const left = () => [...started.flatMap(({ pid, profile }) =>
      [alive(pid) && 'process', existsSync(profile) && 'profile folder'].filter(Boolean)),
    ...helpers.filter(alive).map(() => 'helper process')];
    await until(() => left().length === 0, 10000);
    assert.deepEqual(left(), [], 'left behind');
  } finally {
    if (!ended) child.kill('SIGKILL');
    for (const pid of helpers) if (alive(pid)) process.kill(pid, 'SIGKILL');
    for (const { pid, profile } of await launches()) {
      if (alive(pid)) process.kill(pid, 'SIGKILL');
      await rm(profile, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
    }
  }
  console.log(`PASS script end: ${name} (${Math.round(performance.now() - start)}ms)`);
}

async function checkEnds() {
  const waiting = [...ENDS], failed = [];
  await Promise.all(Array.from({ length: 4 }, async () => {
    for (let end; (end = waiting.shift());) {
      try { await runEnd(end); }
      catch (error) { failed.push(end.name); console.error(`FAIL script end: ${end.name}: ${error.message}`); }
    }
  }));
  assert.deepEqual(failed, [], 'a script end left its browser or profile folder');
}

let failure;
try {
  await checkReload();
  await checkEnds();
  await run('retained-stderr', [/Chrome exited before CDP was ready/, /exitCode=25/, /retained stderr sentinel/], 5000);
  await run('spawn', [/Chrome spawn failed:.*ENOENT/, /pid=\(none\)/, /stderr:\n\(empty\)/], 5000);
  await run('exit', [/Chrome exited before CDP was ready/, /exitCode=23/, /early exit sentinel/], 5000);
  await run('signal', [/Chrome exited before CDP was ready/, /signal=SIGTERM/, /signal sentinel/], 5000);
  await run('cdp-exit', [/Chrome exited before CDP was ready/, /exitCode=24/, /startup tail sentinel/], 5000);
  // These five mostly wait for a deadline, so they wait together.
  const slow = await Promise.allSettled([
    run('timeout', [/DevToolsActivePort within 10s/, /exitCode=null signal=null/,
      /stderr \(last 16384 of \d+ bytes\)/, /startup tail sentinel/], 18000),
    // Reach CDP on the original cold launch, then reject the empty target list.
    run('late-port', [/no page target: \[\]/, /startup tail sentinel/], 18000),
    run('cdp-hang', [/could not open a CDP WebSocket within 10s/, /startup tail sentinel/], 15000),
    run('ws-hang', [/could not open a CDP WebSocket within 10s/, /startup tail sentinel/], 15000),
    checkMeasuredColdStart(),
  ]);
  for (const { reason } of slow) if (reason) throw reason;
} catch (error) {
  failure = error;
} finally {
  // Never signal the orphan or a process group. Its own bounded lifetime
  // releases the inherited descriptor even when a regression hangs the runner.
  try {
    const expiryDeadline = performance.now() + 15000;
    while (existsSync(markerOf('retained-stderr')) && performance.now() < expiryDeadline) {
      if (await readFile(markerOf('retained-stderr') + '.expired', 'utf8').catch(() => null)) break;
      await new Promise(done => setTimeout(done, 50));
    }
    if (failure) throw failure;
    assert.equal(await readFile(markerOf('retained-stderr') + '.expired', 'utf8'), 'self-expired', 'descendant ends itself');
  } finally { await rm(root, { recursive: true, force: true }); }
}
