// #1303: tests the comparison command in a real browser. The reference stands in
// as the DOM pane, then one fault at a time is injected into it, and each must
// be reported. Run ./build.sh first: node verify-viewer-comparison.mjs
import assert from 'node:assert/strict';
import { mkdtempSync, readdirSync, readFileSync, rmSync } from 'node:fs';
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

  await check('the DOM reader states every edge, only what is not clipped, the surface behind, and the rows after opening', async () => {
    // A box of its own in the DOM pane, added to the first row.
    const box = `<div data-slot="probe" style="width:200px;height:40px;background:rgb(0,0,100);border-bottom:3px solid rgb(255,0,0)">
      <div style="width:100px;overflow:hidden;white-space:nowrap;font:14px monospace;color:rgba(255,255,255,0.5)">shown words and hidden ones</div>
      <div data-slot="rule" role="none" style="width:200px;height:1px;background:rgb(9,9,9)"></div>
      <div style="width:120px;height:2px;background:rgb(9,9,9)"></div>
      <svg role="status" width="13" height="13"><g><rect width="9" height="9"/></g></svg>
      <div style="width:110px;height:5px"></div></div>`;
    const added = `addEventListener('DOMContentLoaded', () => new MutationObserver((_, observer) => {
      const row = document.querySelector('[data-example="demo"]');
      if (!row) return;
      observer.disconnect();
      row.insertAdjacentHTML('beforeend', ${JSON.stringify(box)});
      row.addEventListener('click', () => { row.style.height = '300px'; }, true);
    }).observe(document, { childList: true, subtree: true }));`;
    const got = await run({ components: ['alert-dialog'], states: ['open'], reads: true, dom: { script: added } });
    const read = state => JSON.parse(readFileSync(join(outDir, 'reads', 'alert-dialog', `demo-light-${state}-dom.json`), 'utf8'));
    const rest = read('rest');
    const probe = rest.controls.find(c => c.slot === 'probe');
    assert.deepEqual(probe.border.edges.map(e => e.width), [0, 0, 3, 0]);
    const clipped = rest.texts.find(t => t.clipped);
    assert.deepEqual([clipped?.text, clipped?.clipped], ['shown words', 'shown words and hidden ones']);
    assert.ok(clipped.width <= 100, `clipped width ${clipped.width}`);
    assert.ok(clipped.full[1] > 100, 'the whole of a clipped line has no extent');
    assert.ok(rest.controls.some(c => c.kind === 'rule'), 'a part with a slot and no role of its own is left out');
    assert.deepEqual(clipped.ground, [0, 0, 100]);
    // What is painted and has no name, of an svg the outer element, in a list of its own.
    const drawn = (width, height) => rest.unnamed.filter(c => c.width === width && c.height === height).length;
    assert.deepEqual([drawn(120, 2), drawn(13, 13), drawn(9, 9), drawn(110, 5), drawn(200, 1)], [1, 1, 0, 0, 0]);
    assert.ok(of(got.structure, 'dom').some(r => r.example === 'demo' && r.state === 'open' && r.findings?.some(f => f.part === 'example' && f.property === 'height')),
      'the grown row is not reported');
    // The line that the reference draws between two rows hides nothing of the page behind them.
    const below = readdirSync(join(outDir, 'reads', 'alert-dialog')).filter(f => f.endsWith('rest-reference.json') && !f.startsWith('demo-'));
    const texts = below.flatMap(f => JSON.parse(readFileSync(join(outDir, 'reads', 'alert-dialog', f), 'utf8')).texts);
    assert.ok(texts.length && texts.every(t => t.ground), 'a reference text has no surface');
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

  // The reference as the pane, its panel moved.
  const panelOf = async css => {
    const got = await run({ components: ['popover'], states: ['open'], dom: css ? { script: style(`[data-slot="popover-content"] { ${css} }`) } : {} });
    const open = of(got.structure, 'dom').find(r => r.example === 'demo' && r.state === 'open');
    assert.ok(open?.findings, open?.reason ?? 'the popover was not opened');
    assert.ok(open.window && !open.paneWindow, 'the two panes had other windows');
    return open.findings.filter(f => f.part === 'panel');
  };

  await check('a panel moved to the other side of its control is named', async () => {
    assert.deepEqual(await panelOf(''), []);
    // Above the first row it leaves the window too.
    const side = (await panelOf('translate: 0 calc(-100% - 44px)')).find(f => f.property === 'side');
    assert.deepEqual([side?.property, side?.expected, side?.actual, side?.level], ['side', 'below', 'above', 'wrong']);
  });

  await check('a panel moved 12 px along its control is named, and its parts are compared within it', async () => {
    const found = await panelOf('translate: 12px 0');
    assert.ok(found.length === 1 && found[0].property === 'offset' && Math.round(found[0].actual - found[0].expected) === 12 && found[0].level === 'wrong',
      found.map(describeFinding).join('\n') || 'no finding');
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
