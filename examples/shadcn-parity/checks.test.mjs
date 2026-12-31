// The list of checks against the scripts on disk and `ci.yml`, and the runner
// with small fake scripts. No browser and no build.
import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { once } from 'node:events';
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { after, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { sameColour, sameLines, trackMessagePaint, untilStill } from './canvas-paint.mjs';
import { BUTTON_MIX, BUTTON_MIX_SLICES, CHECKS, COMPARISON_GROUPS, comparisonGroup, DEFAULT_SECONDS, ENVIRONMENTS, MOTION_PARTS, NOT_IN_CI, partition, PARTS, RUN_ELSEWHERE } from './checks.mjs';
import { messageScrollerPlan } from './message-scroller-plan.mjs';
import { environmentOf, limitOf, select } from './run-checks.mjs';

const here = fileURLToPath(new URL('.', import.meta.url));
const workflow = readFileSync(join(here, '../../.github/workflows/ci.yml'), 'utf8');

/** The lines of one job of the workflow. */
function jobText(name) {
  const match = new RegExp(`^  ${name}:\\n((?:(?:    .*| *)\\n)+)`, 'm').exec(workflow);
  assert.ok(match, `ci.yml has no job ${name}`);
  return match[1];
}

test('every entry has a name of its own, a script and an environment', () => {
  assert.equal(new Set(CHECKS.map(entry => entry.name)).size, CHECKS.length);
  for (const entry of CHECKS) {
    assert.ok(existsSync(join(here, entry.script)), `${entry.name}: no ${entry.script}`);
    assert.ok(Object.hasOwn(ENVIRONMENTS, entry.env), `${entry.name}: ${entry.env}`);
    // Without a time an entry gets the default.
    assert.ok(entry.seconds === undefined || entry.seconds > 0, entry.name);
  }
});

test('every entry runs in exactly one part, for 1 to 12 parts', () => {
  for (let count = 1; count <= 12; count++) {
    const parts = partition(CHECKS, count);
    assert.equal(parts.length, count);
    const names = parts.flatMap(part => part.entries.map(entry => entry.name));
    assert.deepEqual(names.sort(), CHECKS.map(entry => entry.name).sort(), `${count} parts`);
    assert.deepEqual(parts, partition(CHECKS, count));
    for (let index = 1; index <= count; index++) {
      assert.deepEqual(select(['--part', `${index}/${count}`]), parts[index - 1].entries);
    }
  }
});

test('the longest go first into the emptiest part, and an unmeasured entry gets a default', () => {
  const entries = [{ name: 'a', seconds: 10 }, { name: 'b' }, { name: 'c', seconds: 200 }, { name: 'd', seconds: 100 }];
  const parts = partition(entries, 2);
  assert.deepEqual(parts.map(part => part.entries.map(entry => entry.name)), [['a', 'c'], ['b', 'd']]);
  assert.deepEqual(parts.map(part => part.seconds), [210, 100 + DEFAULT_SECONDS]);
  assert.deepEqual(partition([...entries].reverse(), 2).map(part => part.entries.map(entry => entry.name).sort()), [['a', 'c'], ['b', 'd']]);
});

test('`capture`, which writes over tracked screenshots, runs last in its part', () => {
  assert.equal(CHECKS.at(-1).name, 'capture');
});

test('every verify script is listed, run elsewhere, or named as not run in CI', () => {
  const listed = CHECKS.map(entry => entry.script);
  const elsewhere = RUN_ELSEWHERE.map(entry => entry.script);
  const not = NOT_IN_CI.map(entry => entry.script);
  for (const script of readdirSync(here).filter(name => /^verify-.*\.mjs$/.test(name))) {
    const places = [listed, elsewhere, not].filter(list => list.includes(script));
    assert.equal(places.length, 1, `${script} must be in exactly one of CHECKS, RUN_ELSEWHERE and NOT_IN_CI`);
  }
  for (const { script, job } of RUN_ELSEWHERE) assert.ok(jobText(job).includes(script), `${job} does not run ${script}`);
  for (const { script, reason } of NOT_IN_CI) {
    assert.ok(existsSync(join(here, script)) && reason, script);
    assert.ok(!workflow.includes(script), `${script} is named in ci.yml`);
  }
});

test('the workflow has as many parts as the list', () => {
  const job = jobText('shadcn-parity-browser');
  assert.match(job, new RegExp(`^        part: \\[${Array.from({ length: PARTS }, (_, i) => i + 1).join(', ')}\\]$`, 'm'));
  assert.match(job, /^      fail-fast: false$/m);
  const command = new RegExp(`run: node examples/shadcn-parity/run-checks\\.mjs --part \\$\\{\\{ matrix\\.part \\}\\}/${PARTS} --budget-minutes (\\d+)\\n`).exec(job);
  assert.ok(command);
  // Room for the setup before the checks and the summary after them.
  assert.ok(Number(command[1]) + 5 <= Number(/timeout-minutes: (\d+)/.exec(job)[1]));
});

test('the message scroller entries cover every pane, direction and mode once', () => {
  const runs = CHECKS.filter(entry => entry.script === 'verify-message-scroller.mjs')
    .flatMap(entry => messageScrollerPlan(entry.args))
    .map(({ host, dir, motion }) => `${host} ${dir}${motion ? ' motion' : ''}`);
  const expected = ['dom', 'reference', 'gpu'].flatMap(host => [`${host} ltr`, `${host} rtl`, `${host} ltr motion`]);
  assert.deepEqual(runs.sort(), expected.sort());
  // As before the split: the script without arguments, then with `--motion`.
  assert.deepEqual([...messageScrollerPlan([]), ...messageScrollerPlan(['--motion'])].length, expected.length);
});

test('every viewer comparison check is in one group, each group is an entry, and no group is every check', () => {
  const source = readFileSync(join(here, 'verify-viewer-comparison.mjs'), 'utf8');
  const calls = [...source.matchAll(/^\s*check\((?:'(\w+)', )?'((?:[^'\\]|\\.)*)'/gm)];
  assert.equal(calls.length, [...source.matchAll(/^\s*check\(/gm)].length);
  for (const [, group, name] of calls) assert.ok(COMPARISON_GROUPS.includes(group), name);
  assert.equal(new Set(calls.map(call => call[2])).size, calls.length);
  assert.deepEqual([...new Set(calls.map(call => call[1]))].sort(), [...COMPARISON_GROUPS].sort());
  const entries = CHECKS.filter(entry => entry.script === 'verify-viewer-comparison.mjs');
  assert.deepEqual(entries.map(entry => entry.args), COMPARISON_GROUPS.map(group => [group]));
  assert.equal(comparisonGroup([]), null);
  for (const group of COMPARISON_GROUPS) assert.equal(comparisonGroup([group]), group);
  for (const args of [['all'], COMPARISON_GROUPS]) assert.throws(() => comparisonGroup(args), JSON.stringify(args));
});

test('every part of the motion check is in one entry', () => {
  const source = readFileSync(join(here, 'verify-motion.mjs'), 'utf8');
  const parts = /^const PARTS = \{\n([\s\S]*?)^\};/m.exec(source)[1];
  const names = [...parts.matchAll(/^  '?([\w-]+)'?(?::|,$)/gm)].map(match => match[1]);
  // A part is in one entry whole, or in all its slices, each in one.
  const slices = {};
  for (const listed of Object.values(MOTION_PARTS).flat()) {
    const [name, slice] = listed.split(':');
    (slices[name] ??= []).push(slice ?? 'whole');
  }
  assert.deepEqual(Object.keys(slices).sort(), names.sort());
  for (const [name, found] of Object.entries(slices)) {
    const whole = found[0] === 'whole';
    assert.deepEqual(found.sort(), whole ? ['whole'] : found.map((_, i) => `${i + 1}/${found.length}`), name);
    if (!whole) assert.match(source, new RegExp(`^  '?${name}'?: slice =>`, 'm'), `${name} takes no slice`);
  }
  const entries = CHECKS.filter(entry => entry.script === 'verify-motion.mjs');
  assert.deepEqual(entries.map(entry => [entry.name, entry.args]), Object.entries(MOTION_PARTS));
});

test('the Buttons in a Field and in groups are compared in every theme and direction', () => {
  const entries = CHECKS.filter(entry => entry.script === 'verify-button-mix.mjs');
  assert.deepEqual(entries.map(entry => entry.args), BUTTON_MIX.flatMap(mix =>
    Array.from({ length: BUTTON_MIX_SLICES }, (_, i) => [...mix, `${i + 1}/${BUTTON_MIX_SLICES}`])));
  assert.deepEqual(BUTTON_MIX.map(args => args.join(' ')).sort(), ['dark ltr', 'dark rtl', 'light ltr', 'light rtl']);
  for (const { env } of entries) assert.ok(ENVIRONMENTS[env].browser.CHROME_EXTRA_ARGS.includes('primaryHoverType=2'), env);
});

test('the message scroller refuses what would check nothing', () => {
  for (const args of [['webgpu'], ['--dir'], ['--dir', 'up'], ['--motion', '--dir', 'rtl']]) {
    assert.throws(() => messageScrollerPlan(args), JSON.stringify(args));
  }
  assert.deepEqual(messageScrollerPlan(['gpu'], { VIEWER_HOST: 'dom' }), []);
});

test('CI replaces the browser variables; a local run keeps them', () => {
  const caller = { CHROME_EXTRA_ARGS: 'own', CHECKBOX_GATE: 'own', VIEWER_OUT: 'out', NODE_TEST_CONTEXT: 'child' };
  assert.deepEqual(environmentOf({ env: 'none' }, { ...caller, CI: 'true' }), { VIEWER_OUT: 'out', CI: 'true' });
  assert.deepEqual(environmentOf({ env: 'headless' }, { ...caller, CI: 'true' }),
    { VIEWER_OUT: 'out', CI: 'true', CHROME_EXTRA_ARGS: '--no-sandbox' });
  const local = environmentOf({ env: 'checkbox' }, caller);
  assert.equal(local.CHROME_EXTRA_ARGS, 'own');
  assert.equal(local.CHECKBOX_GATE, '1');
  assert.ok(!('NODE_TEST_CONTEXT' in local));
});

test('the time limit is well above the listed time', () => {
  for (const entry of CHECKS) assert.ok(limitOf(entry) >= 2 * (entry.seconds ?? DEFAULT_SECONDS), entry.name);
});

test('the Calendar check, which hovers a day, runs with a pointer', () => {
  const { env } = CHECKS.find(entry => entry.name === 'calendar');
  assert.ok(ENVIRONMENTS[env].browser.CHROME_EXTRA_ARGS.includes('primaryHoverType=2'), env);
});

// ---- the canvas reader ------------------------------------------------------

test('the Calendar and Date Picker checks read the canvas, not a screenshot of it', () => {
  for (const name of ['calendar', 'calendar-layout', 'date-picker']) {
    const text = readFileSync(join(here, `verify-${name}.mjs`), 'utf8');
    assert.match(text, /=== 'gpu' \? CANVAS_PAINT|\(gpu \? CANVAS_PAINT/, `${name}: the reader is not installed`);
    assert.match(text, /&canvasRenderMode=readable/, `${name}: the canvas is not readable`);
    assert.match(text, /\$\{canvasPicture\}/, `${name}: the canvas is not read`);
  }
});

test('the Scroll Area check reads the colours of the canvas, not a screenshot of it', () => {
  const text = readFileSync(join(here, 'verify-scroll-area-bars.mjs'), 'utf8');
  assert.match(text, /of CANVAS_PAINT\) await cdp\.send\('Page\.addScriptToEvaluateOnNewDocument'/, 'the reader is not installed');
  assert.match(text, /&canvasRenderMode=readable/, 'the canvas is not readable');
  assert.match(text, /pane === 'canvas' \? `\(\$\{paintedAt\}\)/, 'the canvas is not read');
  assert.match(text, /window\.readMessagePaint\(/, 'the canvas is not read');
});

test('painted colours agree up to the rounding of a blend', () => {
  // The dark thumb as CI painted it: the reference's page, then our canvas.
  assert.ok(sameColour([33, 34, 34], [35, 35, 35], 'canvas'));
  assert.ok(!sameColour([33, 34, 34], [35, 35, 35], 'dom'), 'one rasterizer draws both pages');
  assert.ok(sameColour([34, 34, 34], [35, 35, 35], 'dom'));

  assert.ok(!sameColour([33, 34, 34], [36, 35, 35], 'canvas'), 'three steps');
  assert.ok(!sameColour([33, 34, 34], [10, 10, 10], 'canvas'), 'no thumb');
  assert.ok(!sameColour([33, 34, 34], [47, 47, 47], 'canvas'), 'white at 15%');
  assert.ok(!sameColour([33, 34, 34], undefined, 'canvas'), 'not read');
  const text = readFileSync(join(here, 'verify-scroll-area-bars.mjs'), 'utf8');
  assert.match(text, /if \(!sameColour\(a, b, pane\)\) differ\(/, 'the Scroll Area check compares otherwise');
});

test('painted lines agree when each edge is within a pixel', () => {
  const same = (expected, actual) => sameLines({ lines: expected }, { lines: actual });
  // As CI painted them: a row more above and below.
  assert.ok(same([[12, 10.75, 66, 10]], [[12, 9.75, 66, 12]]));
  assert.ok(same([[11, 10.75, 68, 10]], [[11, 9.75, 68, 12]]));
  assert.ok(same([[4, 44.75, 274, 12], [4, 64.75, 35, 10]], [[4, 43.75, 273, 14], [4, 63.75, 35, 11]]));

  const line = [12, 10, 66, 10];
  assert.ok(!same([line], [[12, 12, 66, 10]]), 'moved down by 2');
  assert.ok(!same([line], [[10, 10, 66, 10]]), 'moved left by 2');
  assert.ok(!same([line], [[12, 11, 66, 11]]), 'the bottom is 2 lower');
  assert.ok(!same([line], [[12, 10, 66, 12]]), 'the bottom alone is 2 lower');
  assert.ok(!same([line], [line, line]), 'a line more');
  assert.ok(!same([line], []), 'no line');
  assert.ok(!sameLines({ size: [24, 24], lines: [line] }, { size: [16, 24], lines: [line] }), 'another size');
});

/** `readMessagePaint` as a page gets it, over a device that maps with `mapAsync`. */
function paintReader(mapAsync) {
  // From its source alone, as the checks send it to the page.
  const install = `${trackMessagePaint}`.replace(/import\('[^']+'\)/, '{debug_uses_readable_srgb: () => true}');
  const buffer = {
    mapAsync, destroyed: false,
    destroy() { this.destroyed = true; },
    getMappedRange: () => new Uint8Array([1, 2, 3, 255]).buffer,
  };
  class GPUDevice {
    queue = { submit() {} };
    createTexture({ format }) { return { format, width: 1, height: 1 }; }
    createBuffer() { return buffer; }
    createCommandEncoder() { return { copyTextureToBuffer() {}, finish() {} }; }
  }
  const canvas = { width: 1, height: 1, getBoundingClientRect: () => ({ x: 0, y: 0, width: 1, height: 1 }) };
  const page = {
    GPUDevice, GPUCanvasContext: class {}, GPUQueue: class {},
    GPUTextureUsage: {}, GPUBufferUsage: {}, GPUMapMode: {},
    ImageData: class { constructor(width, height) { this.data = new Uint8ClampedArray(width * height * 4); } },
    document: { querySelector: () => canvas },
    window: { compositeCanvasBackdrop() {} },
  };
  new Function(...Object.keys(page), `(${install})()`)(...Object.values(page));
  new GPUDevice().createTexture({ label: 'mikui-web readable sRGB attachment', format: 'rgba8unorm-srgb' });
  return { buffer, read: () => page.window.readMessagePaint(0, 0, 1, 1) };
}

/** Lets a read run up to its wait for the adapter. */
const settle = () => new Promise(done => setImmediate(done));

test('reading the canvas waits for a slow adapter as long as CI allows, and no longer', async t => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const wait = Number(ENVIRONMENTS.webgpu.browser.WEBGPU_SMOKE_REAL_WAIT_MS);

  const slow = paintReader(() => new Promise(done => setTimeout(done, wait - 1)));
  const image = slow.read();
  image.catch(() => {}); // Awaited below.
  await settle();
  t.mock.timers.tick(wait - 1);
  assert.deepEqual([...(await image).data], [1, 2, 3, 255]);
  assert.ok(slow.buffer.destroyed);

  const stuck = paintReader(() => new Promise(() => {}));
  const failed = assert.rejects(stuck.read(), /Timed out reading the canvas texture/);
  await settle();
  t.mock.timers.tick(wait);
  await failed;
  assert.ok(stuck.buffer.destroyed);
});

// ---- the runner -------------------------------------------------------------

const folder = mkdtempSync(join(tmpdir(), 'run-checks-'));
after(() => rmSync(folder, { recursive: true, force: true }));
const script = (name, text) => writeFileSync(join(folder, name), text);
const alive = pid => { try { process.kill(pid, 0); return true; } catch { return false; } };
/**
 * Whether the process ends within 10 s. A killed process still answers a signal
 * until its parent has collected it, which can be after the runner's own exit.
 */
async function ends(pid) {
  assert.ok(Number.isInteger(pid) && pid > 0, `no process ${pid}`);
  for (const end = Date.now() + 10000; alive(pid);) {
    if (Date.now() >= end) return false;
    await new Promise(done => setTimeout(done, 20));
  }
  return true;
}
const fake = (name, extra) => ({ name, script: `${name}.mjs`, args: [], env: 'none', seconds: 1, ...extra });

function run(checks, args = [], env = {}) {
  script('driver.mjs', `import { main } from ${JSON.stringify(new URL('run-checks.mjs', import.meta.url).href)};
    process.exitCode = await main(${JSON.stringify(args)}, { checks: ${JSON.stringify(checks)}, directory: ${JSON.stringify(folder)}, grace: 200 });`);
  const base = { ...process.env, ...env };
  for (const name of ['NODE_TEST_CONTEXT', 'GITHUB_ACTIONS', 'GITHUB_STEP_SUMMARY']) if (!(name in env)) delete base[name];
  return spawnSync(process.execPath, [join(folder, 'driver.mjs')], { env: base, encoding: 'utf8', timeout: 60000 });
}

test('a process that ended and is not collected yet counts as ended', async () => {
  // The shell becomes a `sleep`, which does not collect the child of the shell.
  const parent = spawn('/bin/sh', ['-c', 'sleep 0 & echo $!; exec sleep 60'], { stdio: ['ignore', 'pipe', 'inherit'] });
  const [line] = await once(parent.stdout, 'data');
  const pid = Number(line);
  await new Promise(done => setTimeout(done, 200));
  assert.ok(alive(pid), 'the ended child still answers a signal');
  // Without this parent the system collects the child.
  setTimeout(() => parent.kill('SIGKILL'), 100);
  assert.ok(await ends(pid));
});

test('every failure is reported with its output, a hanging check included', async () => {
  script('bad.mjs', "console.log('output of bad'); process.exit(3);");
  script('throws.mjs', "throw new Error('output of throws');");
  // Ignores the first signal and has a child that does too.
  script('hangs.mjs', `import { spawn } from 'node:child_process';
    const child = spawn(process.execPath, ['-e', "process.on('SIGTERM', () => {}); setInterval(() => {}, 1000)"], { stdio: 'inherit' });
    console.log('child ' + child.pid);
    process.on('SIGTERM', () => {});
    setInterval(() => {}, 1000);`);
  script('good.mjs', "console.log('output of good');");
  const summary = join(folder, 'summary.md');
  const done = run([fake('bad'), fake('hangs', { limit: 2 }), fake('throws'), fake('good')], [],
    { GITHUB_ACTIONS: 'true', GITHUB_STEP_SUMMARY: summary });
  assert.equal(done.status, 1, done.stdout + done.stderr);
  const out = done.stdout;
  assert.match(out, /::group::bad\noutput of bad\n::endgroup::\nFAIL bad in \d+ s: exit 3/);
  assert.match(out + done.stderr, /output of throws/);
  assert.match(out, /FAIL hangs in \d+ s: stopped after 2 s/);
  assert.match(out, /::group::good\noutput of good\n::endgroup::\nPASS good/);
  assert.match(out, /1 of 4 checks passed\./);
  for (const name of ['bad', 'hangs', 'throws']) assert.match(out, new RegExp(`::error::FAILED ${name} after \\d+ s`));
  assert.ok(await ends(Number(/child (\d+)/.exec(out)[1])), 'the child of the hanging check still runs');
  assert.match(readFileSync(summary, 'utf8'), /3 of 4 failed[\s\S]*\| bad \| \*\*exit 3\*\* \|[\s\S]*\| good \| passed \|/);
});

test('a run that passes exits 0, leaves nothing running, and takes names', async () => {
  script('leaves.mjs', `import { spawn } from 'node:child_process';
    const child = spawn(process.execPath, ['-e', 'setInterval(() => {}, 1000)'], { stdio: 'inherit' });
    console.log('left ' + child.pid);
    child.unref();`);
  script('other.mjs', "console.log('other ran');");
  const done = run([fake('leaves'), fake('other')], ['leaves']);
  assert.equal(done.status, 0, done.stdout + done.stderr);
  assert.doesNotMatch(done.stdout, /other ran/);
  assert.ok(await ends(Number(/left (\d+)/.exec(done.stdout)[1])), 'the process left behind still runs');
  assert.equal(run([fake('other')], ['nothing']).status, 2);
});

test('a time budget ends the run with its summary, whatever hangs', () => {
  script('stuck.mjs', 'setInterval(() => {}, 1000);');
  script('late.mjs', "console.log('late ran');");
  const done = run([fake('stuck'), fake('late')], ['--budget-minutes', '0.03']);
  assert.equal(done.status, 1, done.stdout + done.stderr);
  assert.match(done.stdout, /FAILED stuck after \d+ s: stopped after 2 s/);
  assert.match(done.stdout, /FAILED late after 0 s: not run: time budget used up/);
  assert.doesNotMatch(done.stdout, /late ran/);
  assert.match(done.stdout, /0 of 2 checks passed\./);
  assert.equal(run([fake('late')], ['--budget-minutes', 'x']).status, 2);
});

test('the wait for a still canvas tells a busy machine from a canvas that never stops', async () => {
  // Each frame takes the next of `times`, the last one for ever.
  const page = times => {
    let time = 0, count = 0;
    return {
      now: () => time,
      frame: async () => { time += times[Math.min(count++, times.length - 1)]; },
      frames: () => count,
    };
  };
  // One frame of 12 s, then the move ends.
  const busy = page([16, 12000, 16]);
  await untilStill(() => busy.frames() < 4, busy.frame, { now: busy.now });
  assert.equal(busy.frames(), 4);
  // Frames keep coming and it still moves.
  const stuck = page([16]);
  await assert.rejects(untilStill(() => true, stuck.frame, { now: stuck.now }),
    /never stops moving: 626 frames in 10016 ms, the longest 16 ms/);
  // The same on a slow machine, which needs the frames as well as the time.
  const slow = page([1000]);
  await assert.rejects(untilStill(() => true, slow.frame, { now: slow.now }), /60 frames in 60000 ms/);
});
