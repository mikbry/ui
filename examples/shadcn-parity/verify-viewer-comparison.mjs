// #1303: tests the comparison command in a real browser. The reference stands in
// as the DOM pane, then one fault at a time is injected into it, and each must
// be reported. Run ./build.sh first: node verify-viewer-comparison.mjs
import assert from 'node:assert/strict';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { runComparison } from './compare-viewer.mjs';
import { closeServer } from './measure-input-text.mjs';
import { paneUrls } from './viewer.mjs';
import { describeFinding } from './viewer-structure.mjs';

const outDir = mkdtempSync(join(tmpdir(), 'viewer-comparison-'));
const reference = (component, theme) => paneUrls({ component, theme })[1];
const style = css => `addEventListener('DOMContentLoaded', () => document.head.append(Object.assign(document.createElement('style'), { textContent: ${JSON.stringify(css)} })));`;
const run = ({ dom = {}, webgpu, expected, ...options }) => runComparison({
  outDir, themes: ['light'], states: [], log: () => {}, jobs: 3,
  ...options, panes: { ...(expected && { reference: expected }), dom: { url: reference, ...dom }, ...(webgpu && { webgpu }) },
});
const of = (list, renderer, component) => list.filter(r => r.renderer === renderer && (!component || r.component === component));
const differing = list => list.filter(r => r.result.differs)
  .map(r => `${r.component}/${r.example}/${r.theme} ${r.state ?? 'rest'} ${r.result.findings ?? r.result.share}`);
const unmeasured = list => list.filter(r => r.result.status === 'not-measured')
  .map(r => `${r.component}/${r.example}/${r.theme} ${r.state ?? 'rest'} ${r.result.reason}`);
const findings = list => new Set(list.flatMap(r => r.result.findings ?? []));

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
  await check('the reference against itself has no difference, and the canvas pane is measured', async () => {
    const got = await run({ components: ['accordion', 'alert', 'alert-dialog'], themes: ['light', 'dark'], states: ['hover', 'focus', 'open'] });
    for (const list of [of(got.rows, 'dom'), of(got.states, 'dom')]) {
      assert.deepEqual(differing(list), []);
      assert.deepEqual(unmeasured(list), []);
    }
    for (const state of ['hover', 'focus', 'open']) {
      assert.ok(of(got.states, 'dom').some(r => r.state === state && r.result.status === 'measured'), `no ${state} state measured`);
    }
    const canvas = of(got.rows, 'webgpu', 'alert');
    assert.ok(canvas.length && canvas.every(r => r.result.status === 'measured'), unmeasured(canvas).join('\n'));
  });

  await check('the reference against itself has no finding in structure or text, after choosing too', async () => {
    const got = await run({ components: ['alert', 'select'], states: ['open'] });
    const list = of(got.structure, 'dom');
    assert.deepEqual(list.filter(r => !r.findings).map(r => `${r.component}/${r.example} ${r.state} ${r.reason}`), []);
    assert.deepEqual(list.flatMap(r => r.findings.map(f => `${r.component}/${r.example} ${r.state} ${describeFinding(f)}`)), []);
    for (const state of ['rest', 'open', 'chosen']) assert.ok(list.some(r => r.state === state), `nothing read ${state}`);
  });

  await check('a wrong font size and text colour, a moved control and a removed text are reported', async () => {
    const got = await run({
      components: ['alert'],
      dom: {
        script: style('[data-slot="alert-title"] { font-size: 15px !important } [data-slot="alert-description"] { color: rgb(200, 0, 0) !important }'
          + ' [data-slot="alert-action"] { transform: translateX(12px) }')
          + `new MutationObserver(() => document.querySelector('[data-example="basic"] [data-slot="alert-title"]')?.remove()).observe(document, { childList: true, subtree: true });`,
      },
    });
    const list = of(got.structure, 'dom');
    const found = (example, test) => {
      const findings = list.find(r => r.example === example)?.findings ?? [];
      assert.ok(findings.some(test), `${example}:\n${findings.map(describeFinding).join('\n') || 'no finding'}`);
    };
    found('demo', f => f.property === 'font size' && f.expected !== 15 && f.actual === 15);
    found('demo', f => f.property === 'colour' && f.actual === 'rgb(200 0 0)');
    found('action', f => (f.property === 'x' && f.actual - f.expected === 12) || (f.property === 'place' && f.actual === 'moved 12 right, 0 down'));
    found('basic', f => f.property === 'presence' && f.actual === 'missing' && f.part.startsWith('text '));
  });

  await check('a component taller than the largest texture is measured in batches', async () => {
    // Every adapter gets the limit of the software one.
    const limit = "Object.defineProperty(window, '__maxTexture', { get: () => 8192, set() {} });";
    const got = await run({ components: ['code-block'], states: ['hover'], webgpu: { script: limit } });
    const ids = got.registered['code-block'];
    const canvas = of(got.rows, 'webgpu');
    assert.deepEqual(canvas.map(r => r.example).sort(), [...ids].sort());
    assert.deepEqual(unmeasured(canvas), []);
    assert.ok(of(got.states, 'webgpu').some(r => r.example === ids.at(-1) && r.result.status === 'measured'), 'no hover measured in the last row');
    for (const list of [of(got.rows, 'dom'), of(got.states, 'dom')]) {
      assert.deepEqual(differing(list), []);
      assert.deepEqual(unmeasured(list), []);
    }
  });

  await check('a popup that opens late is not a difference', async () => {
    const late = `addEventListener('click', event => {
      if (!event.isTrusted) return;
      event.stopImmediatePropagation();
      setTimeout(() => event.target.click(), 1000);
    }, true);`;
    const got = await run({ components: ['alert-dialog'], themes: ['dark'], states: ['open'], dom: { script: late } });
    const list = of(got.states, 'dom');
    assert.ok(list.some(r => r.result.status === 'measured'), 'no open state measured');
    assert.deepEqual(differing(list), []);
    assert.deepEqual(unmeasured(list), []);
  });

  await check('a 21px line height on the 14px/20px text is reported', async () => {
    const got = await run({ components: ['alert'], dom: { script: style('.text-sm, .text-sm * { line-height: 21px !important }') } });
    assert.ok(differing(of(got.rows, 'dom', 'alert')).length, 'no alert row differs');
  });

  await check('a missing hover underline is reported', async () => {
    const got = await run({
      components: ['accordion'], states: ['hover'],
      dom: { script: style('[data-slot="accordion-trigger"], [data-slot="accordion-trigger"] * { text-decoration: none !important }') },
    });
    assert.ok(findings(of(got.states, 'dom', 'accordion')).has('hover underline missing'), differing(of(got.states, 'dom')).join('\n') || 'no state differs');
  });

  await check('a missing backdrop blur is reported', async () => {
    const got = await run({
      components: ['alert-dialog'], states: ['open'],
      dom: { script: style('* { backdrop-filter: none !important; -webkit-backdrop-filter: none !important }') },
    });
    assert.ok(findings(of(got.states, 'dom', 'alert-dialog')).has('backdrop blur missing'), differing(of(got.states, 'dom')).join('\n') || 'no state differs');
  });

  const allUnmeasured = (got, renderer, reason) => {
    const rows = of(got.rows, renderer);
    assert.ok(rows.length);
    for (const row of rows) {
      assert.equal(row.result.status, 'not-measured', `${row.example}: ${JSON.stringify(row.result)}`);
      assert.equal(row.result.reason, reason);
    }
    assert.ok(of(got.states, renderer).every(r => r.result.status === 'not-measured'));
  };

  await check('an unavailable WebGPU adapter is not measured', async () => {
    const got = await run({
      components: ['alert'], states: ['hover'],
      webgpu: { url: (component, theme) => `${paneUrls({ component, theme })[2]}&simulateUnsupportedWebgpu=1` },
    });
    allUnmeasured(got, 'webgpu', 'WebGPU unavailable');
  });

  await check('a pane that does not load is not measured', async () => {
    const got = await run({ components: ['alert'], states: ['hover'], loadTimeout: 8000, dom: { url: () => './no-such-pane.html' } });
    allUnmeasured(got, 'dom', 'pane did not load in time');
  });

  await check('a reference that cannot be opened is listed with its reason in structure and text', async () => {
    const openOf = (got, list, renderer) => of(list, renderer).filter(r => r.state === 'open');
    const listed = async (expected, reason) => {
      const got = await run({ components: ['alert-dialog'], states: ['open'], loadTimeout: 8000, expected });
      for (const renderer of ['dom', 'webgpu']) {
        const open = openOf(got, got.structure, renderer);
        const unopened = openOf(got, got.states, renderer).filter(r => r.result.status === 'not-measured');
        assert.ok(unopened.length, `${renderer}: the reference opened`);
        assert.deepEqual(open.map(r => r.example).sort(), unopened.map(r => r.example).sort());
        assert.deepEqual(open.map(r => r.reason), open.map(() => reason));
      }
      return got;
    };
    const lost = await listed({ url: () => './no-such-pane.html' }, 'reference: pane did not load in time');
    const rest = of(lost.structure, 'dom').filter(r => r.state === 'rest');
    assert.deepEqual(rest.map(r => r.example).sort(), [...lost.registered['alert-dialog']].sort());
    assert.deepEqual(rest.map(r => r.reason), rest.map(() => 'reference: pane did not load in time'));
    // Loads, and only opening fails.
    await listed({ script: "Object.defineProperty(window, '__before', { set() { throw new Error('closed'); } });" }, 'reference: capture failed');
  });

  await check('a row removed from the DOM is not measured', async () => {
    const got = await run({
      components: ['alert'],
      dom: { script: `new MutationObserver(() => document.querySelector('[data-example="demo"]')?.remove()).observe(document, { childList: true, subtree: true });` },
    });
    const [demo] = of(got.rows, 'dom').filter(r => r.example === 'demo');
    assert.deepEqual(demo.result, { status: 'not-measured', reason: 'row missing in DOM' });
  });
} finally {
  closeServer();
  rmSync(outDir, { recursive: true, force: true });
}
process.exit(failed ? 1 : 0);
