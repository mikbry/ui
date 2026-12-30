// #1320: tests the gate in a real browser. The reference stands in as the DOM
// pane; one fault at a time is injected into it, and each must fail the gate's
// verdict. Run ./build.sh first: node verify-viewer-lock.mjs
import assert from 'node:assert/strict';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { runComparison } from './compare-viewer.mjs';
import { closeServer } from './measure-input-text.mjs';
import { loadRows, runKey } from './viewer-diff.mjs';
import { judge } from './viewer-lock.mjs';
import { paneUrls } from './viewer.mjs';

const here = resolve(fileURLToPath(import.meta.url), '..');
const outDir = mkdtempSync(join(tmpdir(), 'viewer-lock-'));
const reference = (component, theme) => paneUrls({ component, theme })[1];
const style = css => `addEventListener('DOMContentLoaded', () => document.head.append(Object.assign(document.createElement('style'), { textContent: ${JSON.stringify(css)} })));`;
const run = options => runComparison({ outDir, log: () => {}, ...options });
const keyOf = r => `${r.renderer}/${r.component}/${r.example}/${r.theme}/${r.state ? `${r.state}-${r.n}` : 'rest'}`;
const resultsOf = got => new Map([...got.rows, ...got.states].map(r => [keyOf(r), r.result]));

let failed = 0;
async function check(name, body) {
  try {
    await body();
    console.log(`PASS ${name}`);
  } catch (error) {
    failed++;
    console.log(`FAIL ${name}\n${error.message}`);
  }
}

try {
  const components = ['alert', 'button'];
  const registered = Object.fromEntries(components.map(c => [c, loadRows(here, [c]).map(r => r.id)]));
  const stand = (dom = {}, extra = {}) => run({
    components, themes: ['light'], renderers: ['dom'], structure: false, panes: { dom: { url: reference, ...dom } }, ...extra,
  });
  let lock, only;
  const gate = async (dom, extra) => judge(lock, await stand(dom, { only, ...extra }), { registered, renderers: ['dom'] });

  await check('the unchanged pane passes', async () => {
    const clean = await stand();
    const matching = [...resultsOf(clean)].filter(([, result]) => result.differs === false).map(([key]) => key);
    for (const component of components) {
      for (const id of registered[component]) assert.ok(matching.includes(`dom/${component}/${id}/light/rest`), `${component}/${id} does not match itself`);
    }
    assert.ok(matching.some(key => key.endsWith('/hover-0')), 'no hover entry');
    // Whatever adapter this machine has stands for the list's.
    assert.ok(runKey(clean), 'no adapter reported');
    lock = { adapter: runKey(clean), protected: matching, removed: {}, notProtected: {} };
    only = new Set(matching);
    const got = await gate();
    assert.deepEqual([got.problems, got.failures], [[], []]);
  });

  const fails = (name, reason, dom, extra) => check(`${name} fails the gate`, async () => {
    assert.ok(lock, 'no list');
    const got = await gate(dom, extra);
    assert.equal(got.ok, false);
    assert.deepEqual(got.problems, []);
    assert.ok(got.failures.some(f => f.reason === reason), got.failures.map(f => `${f.key} ${f.reason}`).join('\n') || 'nothing failed');
  });
  await fails('a 21px line height on the 14px/20px text', 'differs', { script: style('.text-sm, .text-sm * { line-height: 21px !important }') });
  await fails('a wrong colour', 'differs', { script: style('* { color: rgb(255 0 255) !important }') });
  await fails('a wrong size', 'differs', { script: style('[data-slot="button"] { height: 44px !important; padding-inline: 28px !important }') });
  await fails('a missing row', 'not measured: row missing in DOM', {
    script: `new MutationObserver(() => document.querySelector('[data-example="demo"]')?.remove()).observe(document, { childList: true, subtree: true });`,
  });
  await fails('a pane that does not load', 'not measured: pane did not load in time', { url: () => './no-such-pane.html' }, { loadTimeout: 8000 });
  // The compared pixels stay within the limit in these two: it is the capture that cannot be relied on.
  await fails('an image that does not load', 'images in the pane did not load', {
    script: `addEventListener('DOMContentLoaded', () => document.body.append(Object.assign(new Image(), { style: 'display:none!important', src: 'data:image/png;base64,AA' })));`,
  });
  await fails('a pane that never holds still', 'the pane never held still', {
    script: `addEventListener('DOMContentLoaded', () => {
      const dot = document.createElement('i');
      dot.style.cssText = 'position:fixed;left:0;top:0;width:1px;height:1px';
      document.body.append(dot);
      let n = 0;
      const step = () => { dot.style.background = 'rgb(' + (n++ % 251) + ' 0 0)'; requestAnimationFrame(step); };
      step();
    });`,
  });

  await check('a run of selected keys without structure gives the verdicts of a full run', async () => {
    const full = resultsOf(await run({ components: ['accordion'] }));
    // Single late focus targets: the canvas reaches them only through the others.
    const wanted = ['dom', 'webgpu'].flatMap(renderer => [
      'borders/light/focus-0', 'rtl/dark/focus-0', 'rtl/light/hover-1', 'card/light/open-0', 'basic/dark/rest',
    ].map(key => `${renderer}/accordion/${key}`)).filter(key => full.has(key));
    // hover-1 may be a state to which neither side reacts.
    assert.ok(wanted.includes('webgpu/accordion/rtl/light/hover-1'), 'no hover-1');
    for (const slot of ['focus-0', 'open-0', 'rest']) {
      assert.ok(wanted.some(key => key.startsWith('webgpu/') && key.endsWith(slot) && full.get(key).status === 'measured'), `no measured ${slot}`);
    }
    wanted.push('dom/accordion/demo/dark/hover-0');
    const selected = await run({ components: ['accordion'], only: new Set(wanted), structure: false });
    const got = resultsOf(selected);
    const verdict = result => result && [result.status, result.differs, result.findings, result.reason];
    for (const key of wanted) assert.deepEqual(verdict(got.get(key)), verdict(full.get(key)), key);
    assert.deepEqual(selected.states.map(keyOf).sort(), wanted.filter(key => !key.endsWith('/rest')).sort());
    assert.deepEqual(selected.partial, ['components', 'selection', 'structure']);
    assert.deepEqual(selected.structure, []);
  });
} finally {
  closeServer();
  rmSync(outDir, { recursive: true, force: true });
}
process.exit(failed ? 1 : 0);
