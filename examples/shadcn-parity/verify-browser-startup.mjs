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
import vm from 'node:vm';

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
// Stands before the browser: records every launch, and what is left of the one
// before it. It is then the stand-in, or real Chrome if REAL_CHROME is set; with
// FIRST_HANGS the first launch is a stand-in that hangs.
const recording = join(root, 'recording-chrome.sh');
await writeFile(recording, `#!/bin/sh
set -e
for arg; do case "$arg" in --user-data-dir=*) profile="\${arg#*=}" ;; esac; done
count=0 before=
for file in "$TMPDIR"/launch-*; do
  [ -e "$file" ] || continue
  count=$((count + 1))
  read -r pid folder < "$file"
  if kill -0 "$pid" 2>/dev/null; then before="$before process"; fi
  if [ -e "$folder" ]; then before="$before folder"; fi
done
printf '%s %s\\n%s\\n' "$$" "$profile" "$before" > "$TMPDIR/launch-$count"
if [ -n "$FIRST_HANGS" ] && [ "$count" = 0 ]; then LAUNCH_MODE=first-hang exec "$STAND_IN" "$@"; fi
if [ -z "$REAL_CHROME" ]; then exec "$STAND_IN" "$@"; fi
exec "$REAL_CHROME" ${process.platform === 'linux' ? '--no-sandbox ' : ''}"$@"
`, { mode: 0o755 });

async function launchesIn(dir) {
  const files = (await readdir(dir)).filter(file => /^launch-\d+$/.test(file)).sort();
  const read = await Promise.all(files.map(async file => {
    const [first, before] = (await readFile(join(dir, file), 'utf8')).split('\n');
    const [pid, ...profile] = first.split(' ');
    // Half written: not a launch yet.
    return before === undefined ? null : { pid: Number(pid), profile: profile.join(' '), before: before.trim() };
  }));
  return read.filter(Boolean);
}

async function assertGone(launches) {
  const left = () => launches.flatMap(({ pid, profile }) =>
    [alive(pid) && 'process', existsSync(profile) && 'profile folder'].filter(Boolean));
  await until(() => left().length === 0, 10000);
  assert.deepEqual(left(), [], 'left behind');
}

await writeFile(fake, `#!${process.execPath}
import { writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { spawn } from 'node:child_process';
const mode = process.env.LAUNCH_MODE;
// Before the marker: whoever reads it may send the signal at once.
if (mode === 'timeout' || mode === 'first-hang') process.on('SIGTERM', () => {});
const profile = process.argv.find(arg => arg.startsWith('--user-data-dir=')).split('=')[1];
writeFileSync(process.env.LAUNCH_MARKER, JSON.stringify({pid:process.pid, profile, args:process.argv.slice(2)}));
// Even a host that denies the harness's cleanup signals must eventually
// release these test-only processes.
// Longer than two starts that hang.
setTimeout(() => process.exit(99), 60000).unref();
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

// `launches` is how often the browser is started: twice only when the first
// start ran out of time.
async function run(mode, expected, maxMs, { launches = 1, deadline = 0 } = {}) {
  const dir = join(root, mode), marker = markerOf(mode);
  await mkdir(dir);
  const start = performance.now();
  const child = spawn(process.execPath, ['--input-type=module', '-e', `
    import { withPage, closeServer } from ${JSON.stringify(measure)};
    setTimeout(() => process.exit(98), 60000).unref();
    try {
      await withPage('http://127.0.0.1:1/unreachable', () => { throw Error('callback must not run'); },
        { coldStart: process.env.LAUNCH_MODE === 'late-port' });
    }
    catch (error) { console.error(error.message); process.exitCode = 1; }
    finally { closeServer(); }
  `], { env: { ...process.env, CHROME_BIN: mode === 'spawn' ? join(root, 'missing-chrome') : recording,
    STAND_IN: fake, FIRST_HANGS: '', REAL_CHROME: '', CHROME_EXTRA_ARGS: '', PARITY_PORT: '', TMPDIR: dir,
    LAUNCH_MODE: mode, LAUNCH_MARKER: marker, LAUNCH_DESCENDANT: descendantScript },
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
  assert(elapsed >= deadline, 'do not fail before the real startup deadline');
  for (const pattern of expected) assert.match(output, pattern);
  assert.match(output, /elapsed=\d+ms pid=.*exitCode=.*signal=/);
  assert(output.length < 19000, `diagnostics must be bounded: ${output.length}`);
  assert.match(output, /"data:text\/html,"\]\n/, 'the page is not part of the start');
  assert(!output.includes('callback must not run'), 'failed launch must not enter the fixture callback');
  if (launches === 1) assert.doesNotMatch(output, /starting once more|failed to start twice/);
  else {
    assert.match(output, /^browser start: no .* within 10s; stopped, starting once more$/m);
    assert.match(output, /Chrome failed to start twice\nFirst start: [\s\S]*\nSecond start: /);
    assert.equal(output.match(/startup tail sentinel/g).length, 2, 'the stderr of both starts');
  }
  assert.deepEqual((await readdir(dir)).filter(name => name.startsWith('mikui-measure-')), [], 'profile cleaned up');
  const started = await launchesIn(dir);
  assert.equal(started.length, mode === 'spawn' ? 0 : launches, output);
  // At once: later the watcher would have ended what the script left.
  assert.deepEqual(started.filter(({ pid }) => alive(pid)), [], 'browser process reaped');
  assert.deepEqual(started.map(launch => launch.before), started.map(() => ''),
    'the first start is over before the second');
  await assertGone(started);
  if (mode === 'retained-stderr') {
    const { descendantPid } = JSON.parse(await readFile(marker, 'utf8'));
    assert.doesNotThrow(() => process.kill(descendantPid, 0), 'release stderr without killing descendants');
    await assert.rejects(readFile(marker + '.expired'), { code: 'ENOENT' }, 'return before descendant self-expires');
  }
  console.log(`PASS browser startup ${mode} (${Math.round(performance.now() - start)}ms)`);
}

// One script against real Chrome, whose first launch never opens its port when
// `firstHangs` is set.
async function runScript(name, source, { firstHangs = true, env = {} } = {}) {
  // Chrome puts a socket in here, and Linux takes 107 bytes for its whole path:
  // a folder named after the script can be too long.
  const dir = await mkdtemp(join(root, 's'));
  const child = spawn(process.execPath, ['--input-type=module', '-e', source], {
    env: { ...process.env, CHROME_BIN: recording, STAND_IN: fake, REAL_CHROME: realChrome,
      FIRST_HANGS: firstHangs ? '1' : '', CHROME_EXTRA_ARGS: '', PARITY_PORT: '', TMPDIR: dir,
      LAUNCH_MARKER: join(dir, 'launch.json'), ...env },
    stdio: ['ignore', 'pipe', 'pipe'] });
  let output = '';
  child.stdout.on('data', chunk => { output += chunk; });
  child.stderr.on('data', chunk => { output += chunk; });
  const timer = setTimeout(() => child.kill('SIGKILL'), 90000);
  let ended;
  try { ended = await new Promise(done => child.once('close', (...args) => done(args))); }
  finally { clearTimeout(timer); }
  const launches = await launchesIn(dir);
  await assertGone(launches);
  return { ended, output, launches };
}

async function checkSecondStart() {
  const start = performance.now();
  const { ended, output, launches } = await runScript('second-start', `
    import { withPage, evaluate, closeServer } from ${JSON.stringify(measure)};
    try {
      await withPage('data:text/html,<html data-smoke=pass>', async cdp => {
        console.log('callback ' + await evaluate(cdp, '6 * 7'));
      });
    } finally { closeServer(); }
  `);
  assert.deepEqual(ended, [0, null], output);
  assert.deepEqual(output.match(/^callback .*$/gm), ['callback 42'], output);
  assert.match(output, /^browser start: no DevTools port within 10s; stopped, starting once more$/m);
  assert.match(output, /^browser start: the second start took \d+ms$/m);
  assert.equal(launches.length, 2, output);
  assert.equal(launches[1].before, '', 'the first start is over before the second');
  console.log(`PASS browser startup second start (${Math.round(performance.now() - start)}ms)`);
}

// The page's deadline begins with the start that succeeded: the first one
// alone takes longer than the whole of it.
async function checkPageDeadline() {
  const start = performance.now();
  const { ended, output, launches } = await runScript('page-deadline', `
    import { withPage, closeServer } from ${JSON.stringify(measure)};
    const late = 'data:text/html,<html><script>setTimeout(() => ' +
      'document.documentElement.dataset.smoke = "pass", 1000)</script>';
    try { await withPage(late, () => console.log('callback')); }
    finally { closeServer(); }
  `, { env: { WEBGPU_SMOKE_REAL_WAIT_MS: '8000' } });
  assert.deepEqual(ended, [0, null], output);
  assert.match(output, /^callback$/m);
  assert.equal(launches.length, 2, output);
  console.log(`PASS browser startup page deadline (${Math.round(performance.now() - start)}ms)`);
}

// A browser that refuses to stop gets no second one beside it.
async function checkRefusedStop() {
  const { ended, output, launches } = await runScript('refused-stop', `
    import { ChildProcess } from 'node:child_process';
    import { withPage, closeServer } from ${JSON.stringify(measure)};
    ChildProcess.prototype.kill = function () { this.emit('error', new Error('kill EPERM')); return false; };
    try { await withPage('data:text/html,<html data-smoke=pass>', () => {}); }
    catch (error) { console.error(error.message); process.exitCode = 1; }
    finally { closeServer(); }
  `);
  assert.deepEqual(ended, [1, null], output);
  assert.match(output, /DevToolsActivePort within 10s/);
  assert.match(output, /The browser could not be stopped: Chrome is still running/);
  assert.doesNotMatch(output, /starting once more/);
  assert.equal(launches.length, 1, output);
  console.log('PASS browser startup refused-stop');
}

// What comes after the start is never a reason for another one.
async function checkPageFaults() {
  const faults = [
    { name: 'smoke-fail', smoke: 'fail', body: '', expected: /data-smoke never reached "pass" \(got fail\)/ },
    { name: 'callback-error', smoke: 'pass', body: `throw Error('from the page callback');`,
      expected: /from the page callback/ },
  ];
  for (const { name, smoke, body, expected } of faults) {
    const { ended, output, launches } = await runScript(name, `
      import { withPage, closeServer } from ${JSON.stringify(measure)};
      try { await withPage('data:text/html,<html data-smoke=${smoke}>', () => { ${body} }); }
      finally { closeServer(); }
    `, { firstHangs: false });
    assert.deepEqual(ended, [1, null], output);
    assert.match(output, expected);
    assert.doesNotMatch(output, /starting once more/);
    assert.equal(launches.length, 1, output);
    console.log(`PASS browser startup ${name}`);
  }
}

// What is added to a page to note its first adapter request, against a stand-in
// for WebGPU, which can answer late.
async function checkAdapterNote() {
  const { NOTE_FIRST_ADAPTER, closeServer } = await import(measure);
  // Importing it starts its server, which would keep this script running.
  closeServer();
  const noted = world => vm.runInContext("globalThis[Symbol.for('mikui.firstAdapter')]", world);
  const page = () => {
    const calls = [];
    class GPU {
      requestAdapter(...args) {
        const call = { self: this, args };
        call.answer = new Promise((give, fail) => Object.assign(call, { give, fail }));
        calls.push(call);
        return call.answer;
      }
    }
    const original = GPU.prototype.requestAdapter;
    const world = vm.createContext({ GPU });
    vm.runInContext(NOTE_FIRST_ADAPTER, world);
    return { world, calls, original, gpu: new GPU(), GPU };
  };
  const adapter = {}, options = {};
  for (const [settle, value, expected] of [
    ['give', adapter, 'given'],
    ['give', null, 'none'],
    ['fail', adapter, 'none'],
  ]) {
    const { world, calls, original, gpu, GPU } = page();
    assert.equal(noted(world), undefined, 'nothing is noted before a request');
    const answer = gpu.requestAdapter(options, 2);
    assert.equal(answer, calls[0].answer, 'the same promise');
    assert.equal(calls[0].self, gpu);
    assert.deepEqual(calls[0].args, [options, 2]);
    assert.equal(calls[0].args[0], options);
    assert.equal(GPU.prototype.requestAdapter, original, 'gone after the first request');
    assert.equal(noted(world), 'pending');
    let heard;
    const saw = value => { heard = { value, note: noted(world) }; };
    const done = answer.then(saw, saw);
    calls[0][settle](value);
    await done;
    assert.equal(heard.note, expected, 'noted before the page hears');
    assert.equal(heard.value, value, 'the same answer or error');
  }
  // One who keeps hold of what was there passes through it, and only the first counts.
  const { world, calls, gpu, GPU } = page();
  const held = GPU.prototype.requestAdapter;
  assert.equal(held.name, 'requestAdapter');
  const over = function (...args) { return held.apply(this, args); };
  GPU.prototype.requestAdapter = over;
  gpu.requestAdapter();
  assert.equal(GPU.prototype.requestAdapter, over, 'what is put over it stays');
  calls[0].give(adapter);
  await calls[0].answer;
  gpu.requestAdapter();
  calls[1].give(null);
  await calls[1].answer;
  assert.equal(noted(world), 'given', 'only the first request is noted');
  // A page without WebGPU is left alone.
  vm.runInContext(NOTE_FIRST_ADAPTER, vm.createContext({}));
  console.log('PASS browser startup adapter note');
}

// A browser whose page gets no adapter at its first request is replaced, once
// (#1378). The page is the server's, as only such a page has `navigator.gpu`.
// A request for a feature level that does not exist gives null, one for a power
// preference that does not exist is refused: neither needs an adapter.
const ASK = options => `navigator.gpu.requestAdapter(${options})
  .then(adapter => say(adapter ? 'adapter' : 'pass'), () => say('pass'));`;
const NONE = ASK(`{ featureLevel: 'no-such-level' }`);
const REFUSED = ASK(`{ powerPreference: 'no-such-preference' }`);
const NEVER_ASKS = `say('pass');`;

async function checkAdapterReplacement() {
  // `pages` is the script of each load in turn; the last one stays.
  const replaced = async (name, pages, { browsers, result = 'pass', body = '', env, before = true } = {}) => {
    const { ended, output, launches } = await runScript(`adapter-${name}`, `
      import { createServer } from 'node:http';
      import { withPage, evaluate, closeServer } from ${JSON.stringify(measure)};
      const pages = ${JSON.stringify(pages)};
      let loads = 0;
      const server = createServer((request, response) => {
        if (request.url !== '/') return response.writeHead(404).end();
        const script = pages[Math.min(loads++, pages.length - 1)];
        response.setHeader('content-type', 'text/html').end('<!doctype html><script>' +
          'const say = result => document.documentElement.dataset.smoke = navigator.gpu ? result : "no gpu";' +
          script + '</script>');
      });
      await new Promise(done => server.listen(0, '127.0.0.1', done));
      try {
        await withPage('http://127.0.0.1:' + server.address().port + '/', async cdp => {
          console.log('callback on load ' + loads);
          ${body}
        }, { args: ['--enable-unsafe-webgpu'], before: ${before ? `async cdp => {
          console.log('before');
          await cdp.send('Page.enable');
          await cdp.send('Page.addScriptToEvaluateOnNewDocument', { source: 'window.fromBefore = true' });
        }` : 'undefined'} });
      } catch (error) { console.error(error.message); process.exitCode = 1; }
      finally { server.closeAllConnections(); server.close(); closeServer(); }
    `, { firstHangs: false, env });
    assert.deepEqual(ended, [result === 'pass' ? 0 : 1, null], `${name}: ${output}`);
    assert.equal(launches.length, browsers, `${name}: ${output}`);
    assert.deepEqual(launches.map(launch => launch.before), launches.map(() => ''), `${name}: one at a time`);
    assert.equal(output.match(/^before$/gm)?.length ?? 0, before ? browsers : 0, `${name}: ${output}`);
    assert.equal(output.match(/^no WebGPU adapter at the first request: one new browser$/gm)?.length ?? 0,
      browsers - 1, `${name}: ${output}`);
    assert.deepEqual(output.match(/^callback on load \d+$/gm) ?? [],
      result === 'pass' ? [`callback on load ${browsers}`] : [], `${name}: ${output}`);
    if (result !== 'pass') assert(output.includes(`(got ${result})`), `${name}: ${output}`);
    console.log(`PASS browser startup adapter ${name}`);
  };
  await replaced('none-once', [NONE, NEVER_ASKS], { browsers: 2 });
  // Also for a caller that has no `before` to enable `Page`.
  await replaced('none-once-without-before', [NONE, NEVER_ASKS], { browsers: 2, before: false });
  await replaced('refused-once', [REFUSED, NEVER_ASKS], { browsers: 2 });
  await replaced('none-twice', [NONE], { browsers: 2 });
  await replaced('none-twice-fail', [NONE.replaceAll(`'pass'`, `'fail'`)], { browsers: 2, result: 'fail' });
  // A page that says its result first, and asks or hears afterwards.
  await replaced('asks-late', [`say('pass'); setTimeout(() => navigator.gpu.requestAdapter({ featureLevel: 'x' }), 200);`,
    NEVER_ASKS], { browsers: 2 });
  // The note is written by the page itself: no real answer can be made to wait.
  await replaced('answers-late', [`const note = Symbol.for('mikui.firstAdapter'); window[note] = 'pending'; say('pass');
    setTimeout(() => { window[note] = 'none'; }, 1500);`, NEVER_ASKS], { browsers: 2 });
  await replaced('fails-without-asking', [`say('fail');`], { browsers: 1, result: 'fail' });
  // Too busy to answer after its result: that is no reason to fail it.
  await replaced('busy-after-result', [`say('pass');
    setTimeout(() => { const end = Date.now() + 6000; while (Date.now() < end); }, 200);`], { browsers: 1 });
  await replaced('never-states', [''], { browsers: 1, result: '(none)', env: { WEBGPU_SMOKE_REAL_WAIT_MS: '3000' } });
  // The loads that a check starts itself find `GPU` as it is. A wrapper of the
  // function has no name in its source. `Page` is as the caller had it: enabled
  // with the scripts of its `before`, or not enabled, and then Chrome runs none.
  const reload = (added, expected) => `
    const named = () => evaluate(cdp, "String(GPU.prototype.requestAdapter).includes('requestAdapter')");
    await cdp.send('Page.addScriptToEvaluateOnNewDocument', { source: 'window.${added} = true' });
    const previous = await evaluate(cdp, 'performance.timeOrigin');
    await cdp.send('Page.reload');
    const until = Date.now() + 10000;
    while (await evaluate(cdp, 'performance.timeOrigin').catch(() => previous) === previous) {
      if (Date.now() > until) throw new Error('no reload');
      await new Promise(done => setTimeout(done, 50));
    }
    if (!await named()) throw new Error('the note is added to a later load');
    const found = await evaluate(cdp, '[window.fromBefore === true, window.added === true]');
    if (String(found) !== '${expected}') throw new Error('scripts of the later load: ' + found);
  `;
  await replaced('gone-after-the-load', [NEVER_ASKS], { browsers: 1, body: reload('added', [true, true]) });
  await replaced('without-before', [NEVER_ASKS], { browsers: 1, before: false, body: reload('added', [false, false]) });
}

// No second browser beside one that did not stop. Here it ignores both the
// request to close and the signal.
async function checkAdapterRefusedStop() {
  const { ended, output, launches } = await runScript('adapter-refused-stop', `
    import { ChildProcess } from 'node:child_process';
    import { createServer } from 'node:http';
    import { withPage, closeServer } from ${JSON.stringify(measure)};
    const send = WebSocket.prototype.send;
    WebSocket.prototype.send = function (data) { if (!data.includes('"Browser.close"')) send.call(this, data); };
    ChildProcess.prototype.kill = function () { this.emit('error', new Error('kill EPERM')); return false; };
    const server = createServer((request, response) => response.setHeader('content-type', 'text/html')
      .end(${JSON.stringify(`<!doctype html><script>const say = result => document.documentElement.dataset.smoke = result;${NONE}</script>`)}));
    await new Promise(done => server.listen(0, '127.0.0.1', done));
    try {
      await withPage('http://127.0.0.1:' + server.address().port + '/', () => console.log('callback'),
        { args: ['--enable-unsafe-webgpu'] });
    } catch (error) { console.error(error.message); process.exitCode = 1; }
    finally { server.closeAllConnections(); server.close(); closeServer(); }
  `, { firstHangs: false });
  assert.deepEqual(ended, [1, null], output);
  assert.match(output, /the browser without a WebGPU adapter could not be stopped/);
  assert.doesNotMatch(output, /one new browser|^callback$/m);
  assert.equal(launches.length, 1, output);
  console.log('PASS browser startup adapter refused-stop');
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
  assert.doesNotMatch(output, /never wrote DevToolsActivePort|starting once more/);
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
  // Both launches hang, so the signal arrives while the second one does.
  { name: 'SIGKILL during the second start', signal: 'SIGKILL', fake: true, starts: 2 },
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

async function runEnd({ name, body = 'await forever;', browsers = 1, code = null, signal = null, group, tree, orphans, fake: standIn, starts }) {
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
    env: { ...process.env, CHROME_BIN: starts ? recording : standIn ? fake : chrome,
      REAL_CHROME: starts ? '' : realChrome, STAND_IN: fake, FIRST_HANGS: '', TMPDIR: dir,
      PARITY_PORT: '', LAUNCH_MODE: 'timeout',
      LAUNCH_MARKER: join(dir, starts ? 'marker' : 'launch-stand-in') } });
  let output = '', ended = null, helpers = [];
  child.stdout.on('data', chunk => { output += chunk; });
  child.stderr.on('data', chunk => { output += chunk; });
  child.once('exit', (...args) => { ended = args; });
  const launches = async () => {
    if (starts) return launchesIn(dir);
    const files = (await readdir(dir)).filter(file => file.startsWith('launch-'));
    const read = await Promise.all(files.map(async file => {
      try { return JSON.parse(await readFile(join(dir, file), 'utf8')); } catch { return null; }
    }));
    return read.filter(Boolean);
  };
  try {
    if (signal) {
      await until(async () => ended || (standIn ? (await launches()).length >= (starts ?? 1) : output.includes('open')), 45000);
      assert.equal(ended, null, `ended by itself: ${output}`);
      const launch = (await launches()).find(({ pid }) => alive(pid));
      assert(launch && existsSync(launch.profile), 'the browser runs before the script ends');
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
        helpers = [...new Set([...helpers, ...frozen.map(row => row.pid)])];
        for (const { pid } of frozen) process.kill(pid, 'SIGSTOP');
        process.kill(launch.pid, 'SIGKILL');
        await until(() => !alive(launch.pid), 5000);
        await new Promise(done => setTimeout(done, 500));
        // The system may end some of them with their parent.
        assert(frozen.some(({ pid }) => alive(pid)), 'helpers outlive their browser');
      }
      for (const pid of targets) try { process.kill(pid, signal); } catch { /* Already gone. */ }
    }
    await until(() => ended, 45000);
    assert.deepEqual(ended, [code, signal], output);
    const started = await launches();
    assert.equal(started.length, starts ?? browsers, output);
    // Below the 60 s after which the stand-in ends itself.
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
  await checkAdapterNote();
  await checkEnds();
  await run('retained-stderr', [/Chrome exited before CDP was ready/, /exitCode=25/, /retained stderr sentinel/], 5000);
  await run('spawn', [/Chrome spawn failed:.*ENOENT/, /pid=\(none\)/, /stderr:\n\(empty\)/], 5000);
  await run('exit', [/Chrome exited before CDP was ready/, /exitCode=23/, /early exit sentinel/], 5000);
  await run('signal', [/Chrome exited before CDP was ready/, /signal=SIGTERM/, /signal sentinel/], 5000);
  await run('cdp-exit', [/Chrome exited before CDP was ready/, /exitCode=24/, /startup tail sentinel/], 5000);
  await checkPageFaults();
  await checkAdapterReplacement();
  await checkAdapterRefusedStop();
  // These mostly wait for a deadline, so they wait together.
  const twice = { launches: 2, deadline: 20000 };
  const slow = await Promise.allSettled([
    run('timeout', [/DevToolsActivePort within 10s/, /exitCode=null signal=null/,
      /stderr \(last 7168 of \d+ bytes\)/, /startup tail sentinel/], 45000, twice),
    // Reach CDP on the original cold launch, then reject the empty target list.
    run('late-port', [/no page target: \[\]/, /stderr \(last 16384 of \d+ bytes\)/, /startup tail sentinel/], 25000, { deadline: 10000 }),
    run('cdp-hang', [/could not open a CDP WebSocket within 10s/, /startup tail sentinel/], 40000, twice),
    run('ws-hang', [/could not open a CDP WebSocket within 10s/, /startup tail sentinel/], 40000, twice),
    checkSecondStart(),
    checkRefusedStop(),
    checkPageDeadline(),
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
