// #1334: `compare-viewer.mjs --example` in a real browser, and a viewer that
// shows its result after a reload. Run ./build.sh first.
import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { closeServer, evaluate, withPage } from './measure-input-text.mjs';
import { serve } from './viewer-results-server.mjs';

const EXAMPLE = 'button/default';
const out = mkdtempSync(join(tmpdir(), 'viewer-example-'));
const command = async () => (await promisify(execFile)(process.execPath,
  [fileURLToPath(new URL('compare-viewer.mjs', import.meta.url)), '--example', EXAMPLE, '--jobs', '1', '--out', out], { timeout: 300000 })).stdout;
const index = () => JSON.parse(readFileSync(join(out, 'index.json'), 'utf8')).runs;
const folder = join(out, 'examples', ...EXAMPLE.split('/'));

async function until(probe, message, timeout = 20000) {
  const deadline = Date.now() + timeout;
  do {
    try { if (await probe()) return; } catch (error) { if (!/context|navigated/i.test(error.message)) throw error; }
    await delay(40);
  } while (Date.now() < deadline);
  assert.fail(message);
}

/** The sources of the panel's pictures, once all of them are decoded. */
async function shown(cdp, run) {
  await until(() => evaluate(cdp, "document.documentElement.dataset.smoke === 'pass'"), 'the viewer did not start');
  await evaluate(cdp, `document.querySelector('[data-result="${EXAMPLE}"]').click()`);
  await until(() => evaluate(cdp, "(images => images.length > 0 && images.every(i => i.complete && i.naturalWidth))([...document.querySelectorAll('#result-dialog img')])"), 'no picture in the panel');
  const got = await evaluate(cdp, `(d => ({ from: d.querySelector('.result-body dl').textContent, older: !!d.querySelector('.result-older'),
    sources: [...d.querySelectorAll('img')].map(i => i.src), verdict: d.querySelector('header p').textContent }))(document.querySelector('#result-dialog'))`);
  assert.match(got.from, /local run/);
  assert.equal(got.older, false, 'the result of this build is marked as older');
  assert.ok(got.sources.every(source => source.includes(`/images/${run.id}/`)), got.sources[0]);
  assert.doesNotMatch(got.verdict, /not measured/);
}

let site;
try {
  // A full run and another example that must be left alone.
  const full = { id: 'full-run', at: '2000-01-01T00:00:00.000Z', registered: { button: ['demo'] } };
  const other = { id: 'other-run', at: '2000-01-01T00:00:00.000Z', example: 'button/size' };
  const kept = join(out, 'images', 'full-run', 'button', 'demo-light.png');
  mkdirSync(join(out, 'images', 'full-run', 'button'), { recursive: true });
  writeFileSync(kept, 'full');
  writeFileSync(join(out, 'result.json'), 'full');
  writeFileSync(join(out, 'index.json'), JSON.stringify({ runs: { full, 'button/size': other } }));

  const printed = await command();
  console.log(printed.trim());
  assert.match(printed, new RegExp(`^${EXAMPLE}: DOM: (matches|small difference|differs|wrong); WebGPU: (matches|small difference|differs|wrong)$`, 'm'));
  // Another directory than the one the viewer reads.
  assert.match(printed, /reads only dist\/viewer-comparison/);
  const result = JSON.parse(readFileSync(join(folder, 'result.json'), 'utf8'));
  assert.deepEqual(result.registered, { button: ['default'] });
  assert.ok([...result.rows, ...result.states].every(r => r.example === 'default'));
  assert.deepEqual([...new Set(result.rows.map(r => `${r.renderer} ${r.theme}`))].sort(), ['dom dark', 'dom light', 'webgpu dark', 'webgpu light']);

  const run = index()[EXAMPLE];
  assert.equal(run.example, EXAMPLE);
  assert.ok(run.id && run.at && run.source);
  assert.equal(run.revision.build.head, JSON.parse(readFileSync(new URL('pkg/build-stamp.json', import.meta.url), 'utf8')).source.head);
  assert.deepEqual(Object.keys(run.entries.webgpu), ['button/default/dark', 'button/default/light']);
  // Every measured theme and state has its picture, whether it differs or not.
  const measured = [...result.rows, ...result.states].filter(r => r.result.status === 'measured');
  for (const r of measured) {
    const name = `button/default-${r.theme}${r.state ? `-${r.state}-${r.n}` : ''}`;
    assert.equal(run.pictures[name]?.length, 2, `no picture listed for ${name}`);
    assert.ok(run.differences[name].includes(r.renderer), `no difference listed for ${r.renderer} ${name}`);
    for (const file of [name, `${name}-${r.renderer}-diff`]) assert.ok(existsSync(join(folder, 'images', run.id, `${file}.png`)), file);
  }

  const files = name => (name.startsWith('dist/viewer-comparison/') ? readFileSync(join(out, name.slice('dist/viewer-comparison/'.length))) : undefined);
  site = await serve(files, { stamp: true });
  await withPage(`${site.base}/index.html?component=button`, async cdp => {
    await shown(cdp, run);
    await command();
    const again = index();
    assert.notEqual(again[EXAMPLE].id, run.id);
    assert.ok(!existsSync(join(folder, 'images', run.id)), 'the pictures of the replaced run are left');
    assert.deepEqual([again.full, again['button/size']], [full, other]);
    assert.deepEqual(Object.keys(again).sort(), ['button/default', 'button/size', 'full']);
    assert.equal(readFileSync(kept, 'utf8'), 'full');
    assert.equal(readFileSync(join(out, 'result.json'), 'utf8'), 'full');
    const origin = await evaluate(cdp, 'performance.timeOrigin');
    await cdp.send('Page.reload');
    await until(() => evaluate(cdp, `performance.timeOrigin !== ${origin}`), 'no reload');
    await shown(cdp, again[EXAMPLE]);
  });
  console.log('PASS --example runs one example, keeps the rest, and a reload shows it');
} catch (error) {
  console.log(`FAIL ${error.message}`);
  process.exitCode = 1;
} finally {
  site?.close();
  closeServer();
  rmSync(out, { recursive: true, force: true });
}
