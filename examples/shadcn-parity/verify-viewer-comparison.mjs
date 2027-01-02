// #1303: tests the comparison command in a real browser. The reference stands in
// as the DOM pane, then one fault at a time is injected into it, and each must
// be reported. Run ./build.sh first: node verify-viewer-comparison.mjs [group]
// Without a group, one of `COMPARISON_GROUPS`, every check runs.
import assert from 'node:assert/strict';
import { mkdtempSync, readdirSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { comparisonGroup } from './checks.mjs';
import { runComparison } from './compare-viewer.mjs';
import { decodePixels } from './matrix-metrics.mjs';
import { closeServer } from './measure-input-text.mjs';
import { paneUrls } from './viewer.mjs';
import { describeFinding } from './viewer-structure.mjs';

const root = mkdtempSync(join(tmpdir(), 'viewer-comparison-'));
const reference = (component, theme) => paneUrls({ component, theme })[1];
const style = css => `addEventListener('DOMContentLoaded', () => document.head.append(Object.assign(document.createElement('style'), { textContent: ${JSON.stringify(css)} })));`;
// The checks run side by side, with at most this many browsers between them.
const BROWSERS = 3;
let free = BROWSERS;
const waiting = [];
async function browsers(count, body) {
  while (free < count) await new Promise(done => waiting.push(done));
  free -= count;
  try { return await body(); } finally {
    free += count;
    for (const done of waiting.splice(0)) done();
  }
}
/** A run of its own folder, `outDir` of the result, that takes `jobs` of the browsers. */
const run = ({ dom = {}, webgpu, expected, jobs = 1, ...options }) => browsers(jobs, async () => {
  const outDir = mkdtempSync(join(root, 'run-'));
  const got = await runComparison({
    outDir, themes: ['light'], states: [], log: () => {}, jobs,
    ...options, panes: { ...(expected && { reference: expected }), dom: { url: reference, ...dom }, ...(webgpu && { webgpu }) },
  });
  return { ...got, outDir };
});
const of = (list, renderer, component) => list.filter(r => r.renderer === renderer && (!component || r.component === component));
const differing = list => list.filter(r => r.result.differs)
  .map(r => `${r.component}/${r.example}/${r.theme} ${r.state ?? 'rest'} ${r.result.findings ?? r.result.share}`);
const unmeasured = list => list.filter(r => r.result.status === 'not-measured')
  .map(r => `${r.component}/${r.example}/${r.theme} ${r.state ?? 'rest'} ${r.result.reason}`);
const findings = list => new Set(list.flatMap(r => r.result.findings ?? []));

const only = comparisonGroup(process.argv.slice(2));
let failed = 0;
const checks = [];
function check(group, name, body) {
  if (only && group !== only) return;
  checks.push(async () => {
    try {
      await body();
      console.log(`PASS ${name}`);
    } catch (error) {
      failed++;
      console.log(`FAIL ${name}\n${error.message}`);
    }
  });
}

try {
  check('panes', 'the reference against itself has no difference, and the canvas pane is measured', async () => {
    const got = await run({ components: ['accordion', 'alert', 'alert-dialog'], themes: ['light', 'dark'], states: ['hover', 'focus', 'open'], jobs: 2 });
    for (const list of [of(got.rows, 'dom'), of(got.states, 'dom')]) {
      assert.deepEqual(differing(list), []);
      assert.deepEqual(unmeasured(list), []);
    }
    for (const state of ['hover', 'focus', 'open']) {
      assert.ok(of(got.states, 'dom').some(r => r.state === state && r.result.status === 'measured'), `no ${state} state measured`);
    }
    const canvas = of(got.rows, 'webgpu', 'alert');
    assert.ok(canvas.length && canvas.every(r => r.result.status === 'measured'), unmeasured(canvas).join('\n'));
    // The canvas names a button that opens something by what it opens; it is a button all the same.
    const named = of(got.structure, 'webgpu').filter(r => r.component !== 'alert' && r.findings);
    assert.ok(named.length, 'no canvas structure read');
    assert.deepEqual(named.flatMap(r => r.findings.filter(f => f.property === 'presence' && f.part.startsWith('button '))
      .map(f => `${r.component}/${r.example} ${r.state} ${describeFinding(f)}`)), []);
  });

  check('findings', 'the reference against itself has no finding in structure or text, after choosing too', async () => {
    const got = await run({ components: ['alert', 'select'], states: ['open'] });
    const list = of(got.structure, 'dom');
    assert.deepEqual(list.filter(r => !r.findings).map(r => `${r.component}/${r.example} ${r.state} ${r.reason}`), []);
    assert.deepEqual(list.flatMap(r => r.findings.map(f => `${r.component}/${r.example} ${r.state} ${describeFinding(f)}`)), []);
    for (const state of ['rest', 'rest-2x', 'open', 'chosen']) assert.ok(list.some(r => r.state === state), `nothing read ${state}`);
    // Nothing scrolls at rest there, so nothing is read again.
    assert.ok(!list.some(r => r.state === 'scrollbars'), 'read again with scrollbars');
  });

  check('findings', 'a wrong font size and text colour, a moved control and a removed text are reported', async () => {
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
      const findings = list.find(r => r.example === example && r.state === 'rest')?.findings ?? [];
      assert.ok(findings.some(test), `${example}:\n${findings.map(describeFinding).join('\n') || 'no finding'}`);
    };
    found('demo', f => f.property === 'font size' && f.expected !== 15 && f.actual === 15);
    found('demo', f => f.property === 'colour' && f.actual === 'rgb(200 0 0)');
    found('action', f => (f.property === 'x' && f.actual - f.expected === 12) || (f.property === 'place' && f.actual === 'moved 12 right, 0 down'));
    found('basic', f => f.property === 'presence' && f.actual === 'missing' && f.part.startsWith('text '));
  });

  // Stated as the reference's, and drawn lighter only where a CSS pixel is two of the device.
  check('findings', 'a text drawn lighter with the same stated style is named at 2x', async () => {
    const got = await run({
      components: ['alert'],
      dom: { script: style('@media (min-resolution: 2dppx) { [data-slot="alert-title"] { filter: opacity(0.6) } }') },
    });
    const demo = state => of(got.structure, 'dom').find(r => r.example === 'demo' && r.state === state);
    assert.deepEqual(demo('rest').findings.map(describeFinding), []);
    const [found, ...others] = demo('rest-2x').findings;
    assert.ok(found && !others.length, demo('rest-2x').findings.map(describeFinding).join('\n') || 'no finding');
    assert.match(describeFinding(found), /^2 texts \(.+\) at 2x are lighter: [56]\d % of the reference's ink$/);
  });

  // The box and the stated border stay: only half of the line is left in the pixels.
  check('findings', 'a border drawn half as wide as stated is named', async () => {
    const got = await run({
      components: ['select'],
      dom: { script: style('[data-slot="select-trigger"][aria-invalid="true"] { clip-path: inset(0.5px round 9.5px) }') },
    });
    for (const [state, scale] of [['rest', 1], ['rest-2x', 2]]) {
      const { findings } = of(got.structure, 'dom').find(r => r.example === 'invalid' && r.state === state);
      const thickness = findings.find(f => f.property === 'edge thickness');
      assert.ok(thickness && thickness.part.endsWith(` at ${scale}x`) && parseFloat(thickness.actual) < 0.75 * parseFloat(thickness.expected),
        findings.map(describeFinding).join('\n') || 'no finding');
      assert.ok(!findings.some(f => f.property.startsWith('border ')), findings.map(describeFinding).join('\n'));
    }
  });

  check('findings', 'a disabled control with another surface, and an invalid one without its ring, are named', async () => {
    const got = await run({
      components: ['input'],
      dom: { script: style('input:disabled { background: rgb(255, 0, 0) !important } input[aria-invalid="true"] { box-shadow: none !important }') },
    });
    const all = of(got.structure, 'dom').filter(r => r.state === 'rest').flatMap(r => r.findings);
    const words = all.map(describeFinding).join('\n') || 'no finding';
    assert.ok(all.some(f => f.property === 'surface' && f.part.endsWith(', disabled') && f.level === 'wrong'), words);
    assert.ok(all.some(f => f.property === 'ring' && f.part.endsWith(', invalid') && f.actual === 'missing'), words);
  });

  // What the structure says of a control while it is hovered or focused, in the DOM pane.
  const held = async (component, css, state) => {
    const got = await run({ components: [component], renderers: ['dom'], states: [state], dom: css ? { script: style(css) } : {} });
    const list = of(got.structure, 'dom').filter(r => r.state.startsWith(`${state}-`));
    assert.ok(list.length, `nothing read with ${state}`);
    return { got, list, words: id => list.filter(r => r.example === id).flatMap(r => r.findings?.map(describeFinding) ?? r.reason) };
  };

  check('findings', 'the reference against itself has no finding under the pointer or with the focus, also in a field and with a tooltip', async () => {
    const got = await run({ components: ['input-group', 'kbd'], renderers: ['dom'], states: ['hover', 'focus'], jobs: 2 });
    const list = got.structure.filter(r => /^(hover|focus)-/.test(r.state));
    for (const state of ['hover-0', 'hover-1', 'focus-0']) assert.ok(list.some(r => r.state === state), `nothing read ${state}`);
    assert.deepEqual(list.filter(r => !r.findings).map(r => `${r.component}/${r.example} ${r.state} ${r.reason}`), []);
    assert.deepEqual(list.flatMap(r => r.findings.map(f => `${r.component}/${r.example} ${r.state} ${describeFinding(f)}`)), []);
  });

  // Less than the pixels see.
  check('findings', 'another hover surface is named where no pixel result differs', async () => {
    const { got, words } = await held('button', '[data-example="ghost"] button:hover { background: rgb(228, 228, 228) !important }', 'hover');
    assert.deepEqual(differing(of(got.states, 'dom').filter(r => r.example === 'ghost')), []);
    assert.ok(words('ghost').some(line => /surface is rgb\(228 228 228\)/.test(line)), words('ghost').join('\n') || 'no finding');
  });

  check('findings', 'another focus ring colour is named', async () => {
    const { words } = await held('button', '[data-example="outline"] button:focus-visible { box-shadow: 0 0 0 3px rgb(231, 0, 11) !important }', 'focus');
    assert.ok(words('outline').some(line => /ring colour is rgb\(2\d\d \d+ \d+\)/.test(line)), words('outline').join('\n') || 'no finding');
  });

  // The group draws the ring of the input in it, and reaches past the capture of that input.
  check('findings', 'a focus ring that the group around a control lacks is named', async () => {
    const { words } = await held('input-group', '[data-example="block-start"] [data-slot="input-group"] { box-shadow: none !important }', 'focus');
    assert.ok(words('block-start').some(line => /does not react; the reference changes its .*ring|ring is missing/.test(line)), words('block-start').join('\n') || 'no finding');
  });

  check('findings', 'a control with no hover at all is named once', async () => {
    const { words } = await held('button', '[data-example="ghost"] button { pointer-events: none !important }', 'hover');
    assert.equal(words('ghost').length, 1, words('ghost').join('\n') || 'no finding');
    assert.match(words('ghost')[0], /does not react; the reference changes its surface/);
  });

  check('findings', 'the DOM reader states every edge, only what is not clipped, the surface behind, and the rows after opening', async () => {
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
    const read = state => JSON.parse(readFileSync(join(got.outDir, 'reads', 'alert-dialog', `demo-light-${state}-dom.json`), 'utf8'));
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
    const below = readdirSync(join(got.outDir, 'reads', 'alert-dialog')).filter(f => f.endsWith('rest-reference.json') && !f.startsWith('demo-'));
    const texts = below.flatMap(f => JSON.parse(readFileSync(join(got.outDir, 'reads', 'alert-dialog', f), 'utf8')).texts);
    assert.ok(texts.length && texts.every(t => t.ground), 'a reference text has no surface');
  });

  check('findings', 'what CSS content writes is read as text, and the reference against itself has no finding in it', async () => {
    // The DOM pane draws a tick with CSS besides, as an icon: that is no text.
    const tick = style('[data-slot="code-block"]::after { content: "✓"; position: absolute; top: 4px; right: 4px }');
    const got = await run({ components: ['code-block'], reads: true, dom: { script: tick } });
    const words = example => JSON.parse(readFileSync(join(got.outDir, 'reads', 'code-block', `${example}-light-rest-reference.json`), 'utf8'))
      .texts.filter(t => t.block.startsWith('generated ')).map(t => t.text);
    // A counter from its reset on, and the signs of added and removed lines.
    assert.deepEqual(words('demo'), Array.from({ length: 13 }, (_, i) => String(i + 1)));
    assert.deepEqual(words('start-line'), Array.from({ length: 11 }, (_, i) => String(i + 995)));
    assert.deepEqual([...new Set(words('diff'))].sort(), ['+', '−']);
    assert.deepEqual(of(got.structure, 'dom').flatMap(r => (r.findings ?? []).map(f => `${r.example} ${r.state} ${describeFinding(f)}`)), []);
  });

  // The rows of a table, which the canvas does not name: at rest and under the pointer.
  const rowRun = async (options, css) => {
    const got = await run({ states: ['hover'], renderers: ['dom'], ...options, dom: css ? { script: style(css) } : {} });
    const list = got.structure.filter(r => r.state === 'rest' || r.state.startsWith('hover-row-'));
    return Object.assign(list, {
      words: (renderer, id, state) => list.filter(r => r.renderer === renderer && r.example === id && r.state === state)
        .flatMap(r => r.findings?.map(describeFinding) ?? r.reason),
    });
  };
  const rowFindings = list => list.flatMap(r => r.findings?.map(f => `${r.component}/${r.example}/${r.theme} ${r.renderer} ${r.state} ${describeFinding(f)}`)
    ?? [`${r.component}/${r.example} ${r.state} ${r.reason}`]);

  check('findings', 'the reference against itself has no finding in the rows of tables, hovered too', async () => {
    const list = await rowRun({ components: ['table', 'data-table'], themes: ['light', 'dark'], jobs: 2 });
    for (const state of ['rest', 'hover-row-0', 'hover-row-1']) assert.ok(list.some(r => r.state === state), `nothing read ${state}`);
    assert.deepEqual(rowFindings(list), []);
  });

  check('findings', 'a footer without ground, an added and a missing line, no or another hover ground and a moved table are named', async () => {
    const of = id => `[data-example="${id}"]`;
    const list = await rowRun({ components: ['table'] }, [
      `${of('footer')} tfoot { background: transparent !important }`,
      `${of('footer')} tbody tr:hover { background: rgb(228, 228, 228) !important }`,
      `${of('actions')} tbody tr:last-child { border-bottom: 1px solid rgb(229, 229, 229) !important }`,
      `${of('demo')} tbody tr:nth-child(2) { border-bottom-color: transparent !important }`,
      `${of('demo')} tbody tr:hover { background: transparent !important }`,
      `${of('rtl')} [data-slot="table-container"] { top: 24px !important }`,
    ].join(' '));
    const named = (id, state, line) => {
      const words = list.words('dom', id, state);
      assert.ok(words.some(word => line.test(word)), `${id} ${state} ${line}:\n${words.join('\n') || 'no finding'}`);
      console.log(`  ${id} ${state}: ${words.find(word => line.test(word))}`);
    };
    named('footer', 'rest', /^row "Total\$2,500\.00": ground is rgb\(255 255 255\), in the reference rgb\(/);
    named('actions', 'rest', /^row ".+": line below is a line, in the reference none$/);
    named('demo', 'rest', /^row "INV002.+": line below is none, in the reference a line$/);
    named('demo', 'hover-row-0', /^row "INV001.+" does not react; the reference changes its ground$/);
    named('footer', 'hover-row-0', /^row "INV001.+": hover ground is rgb\(228 228 228\), in the reference rgb\(/);
    named('rtl', 'rest', /moved 0 right, 24 down|: y is /);
    // The move makes up no other ground or line.
    assert.deepEqual(list.words('dom', 'rtl', 'rest').filter(word => /: (ground|line below) is /.test(word)), []);
  });

  // The reference is the one with other colours, so that the canvas differs however it draws its tables.
  check('findings', 'another footer ground, last line and hover are reported on the canvas pane', async () => {
    const vivid = 'tfoot { background: rgb(0, 200, 0) !important } tbody tr:last-child { border-bottom: 1px solid rgb(0, 0, 255) !important }'
      + ' tbody tr:hover { background: rgb(255, 0, 255) !important }';
    const list = await rowRun({ components: ['table'], renderers: ['webgpu'], expected: { url: reference, script: style(vivid) } });
    const named = (id, state, line) => {
      const words = list.words('webgpu', id, state);
      assert.ok(words.some(word => line.test(word)), `${id} ${state} ${line}:\n${words.join('\n') || 'no finding'}`);
    };
    named('footer', 'rest', /^row "Total\$2,500\.00": ground is .+, in the reference rgb\(0 200 0\)$/);
    named('actions', 'rest', /^row ".+": line below is .+, in the reference (a line|rgb\(0 0 255\))$/);
    named('actions', 'hover-row-0', /^row ".+"( does not react; the reference changes its ground|: hover ground is .+ rgb\(255 0 255\))$/);
  });

  check('panes', 'a component taller than the largest texture is measured in batches', async () => {
    // Every adapter gets the limit of the software one.
    const limit = "Object.defineProperty(window, '__maxTexture', { get: () => 8192, set() {} });";
    const got = await run({ components: ['code-block'], states: ['hover'], webgpu: { script: limit } });
    const ids = got.registered['code-block'];
    const canvas = of(got.rows, 'webgpu');
    assert.deepEqual(canvas.map(r => r.example).sort(), [...ids].sort());
    assert.deepEqual(unmeasured(canvas), []);
    // The 2x panes are half as high, and every example is read there or says why not.
    const twice = of(got.structure, 'webgpu').filter(r => r.state === 'rest-2x');
    assert.deepEqual(twice.map(r => r.example).sort(), [...ids].sort());
    assert.deepEqual(twice.filter(r => !r.findings).map(r => `${r.example} ${r.reason}`), []);
    assert.ok(of(got.states, 'webgpu').some(r => r.example === ids.at(-1) && r.result.status === 'measured'), 'no hover measured in the last row');
    for (const list of [of(got.rows, 'dom'), of(got.states, 'dom')]) {
      assert.deepEqual(differing(list), []);
      assert.deepEqual(unmeasured(list), []);
    }
  });

  check('behaviour', 'a popup that opens late is not a difference', async () => {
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

  // Kbd's tooltips open late in the reference too: the pane waits for what the reference shows.
  const tooltipOf = async script => {
    const got = await run({ components: ['kbd'], renderers: ['dom'], states: ['hover'], dom: script ? { script } : {} });
    const list = of(got.states, 'dom');
    assert.ok(list.some(r => r.example === 'tooltip' && r.result.status === 'measured'), unmeasured(list).join('\n') || 'no tooltip hover measured');
    return differing(list);
  };

  check('behaviour', 'a tooltip that opens 400 ms late is not a difference', async () => {
    const late = `new MutationObserver(records => {
      for (const node of records.flatMap(record => [...record.addedNodes])) {
        for (const tip of node.querySelectorAll?.('[data-slot="tooltip-content"]') ?? []) {
          tip.style.visibility = 'hidden';
          setTimeout(() => { tip.style.visibility = ''; }, 400);
        }
      }
    }).observe(document, { childList: true, subtree: true });`;
    assert.deepEqual(await tooltipOf(late), []);
  });

  check('behaviour', 'a tooltip that never opens is reported', async () => {
    const found = await tooltipOf(style('[data-slot="tooltip-content"] { display: none !important }'));
    assert.ok(found.some(line => line.startsWith('kbd/tooltip/light hover')), found.join('\n') || 'no state differs');
  });

  check('panes', 'a DOM panel laid over a canvas pane is in its picture', async () => {
    const panel = `addEventListener('DOMContentLoaded', () => document.body.append(Object.assign(document.createElement('div'),
      { style: 'position:absolute;left:8px;top:8px;width:60px;height:30px;border-radius:8px;background:rgb(255,0,255)' })));`;
    const got = await run({ components: ['alert'], renderers: ['webgpu'], webgpu: { script: panel } });
    const folder = join(got.outDir, 'images', got.id, 'alert');
    const painted = readdirSync(folder).filter(name => !name.endsWith('-diff.png')).map(name => {
      const { data, channels } = decodePixels(readFileSync(join(folder, name)));
      let count = 0;
      for (let i = 0; i < data.length; i += channels) if (data[i] === 255 && !data[i + 1] && data[i + 2] === 255) count++;
      return count;
    });
    // All but its rounded corners.
    assert.ok(painted.length && Math.max(...painted) > 1600 && Math.max(...painted) < 1800, `painted ${painted}`);
  });

  check('panes', 'a 21px line height on the 14px/20px text is reported', async () => {
    const got = await run({ components: ['alert'], dom: { script: style('.text-sm, .text-sm * { line-height: 21px !important }') } });
    assert.ok(differing(of(got.rows, 'dom', 'alert')).length, 'no alert row differs');
  });

  check('findings', 'a missing hover underline is reported', async () => {
    const got = await run({
      components: ['accordion'], states: ['hover'],
      dom: { script: style('[data-slot="accordion-trigger"], [data-slot="accordion-trigger"] * { text-decoration: none !important }') },
    });
    assert.ok(findings(of(got.states, 'dom', 'accordion')).has('hover underline missing'), differing(of(got.states, 'dom')).join('\n') || 'no state differs');
  });

  check('behaviour', 'a missing backdrop blur is reported', async () => {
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

  check('panes', 'an unavailable WebGPU adapter is not measured', async () => {
    const got = await run({
      components: ['alert'], states: ['hover'],
      webgpu: { url: (component, theme) => `${paneUrls({ component, theme })[2]}&simulateUnsupportedWebgpu=1` },
    });
    allUnmeasured(got, 'webgpu', 'WebGPU unavailable');
    const twice = of(got.structure, 'webgpu').filter(r => r.state === 'rest-2x');
    assert.ok(twice.length && twice.every(r => r.reason === 'WebGPU unavailable' && !r.findings), JSON.stringify(twice));
  });

  check('panes', 'a pane that does not load is not measured', async () => {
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

  check('behaviour', 'a panel moved to the other side of its control is named', async () => {
    assert.deepEqual(await panelOf(''), []);
    // Above the first row it leaves the window too.
    const side = (await panelOf('translate: 0 calc(-100% - 44px)')).find(f => f.property === 'side');
    assert.deepEqual([side?.property, side?.expected, side?.actual, side?.level], ['side', 'below', 'above', 'wrong']);
  });

  check('behaviour', 'a panel moved 12 px along its control is named, and its parts are compared within it', async () => {
    const found = await panelOf('translate: 12px 0');
    assert.ok(found.length === 1 && found[0].property === 'offset' && Math.round(found[0].actual - found[0].expected) === 12 && found[0].level === 'wrong',
      found.map(describeFinding).join('\n') || 'no finding');
  });

  check('behaviour', 'a reference that cannot be opened is listed with its reason in structure and text', async () => {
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

  // The reference as the pane, its bars changed: what is read again with scrollbars.
  const barsOf = async (css, script = css && style(css)) => {
    const got = await run({ components: ['scroll-area'], dom: script ? { script } : {} });
    const list = of(got.structure, 'dom').filter(r => r.state === 'scrollbars');
    assert.deepEqual(list.map(r => r.example).sort(), [...got.registered['scroll-area']].sort());
    assert.deepEqual(list.filter(r => !r.findings).map(r => r.reason), []);
    return Object.assign(list, { canvas: of(got.structure, 'webgpu').filter(r => r.state === 'scrollbars') });
  };
  const vertical = '[data-slot="scroll-area-scrollbar"][data-orientation="vertical"]';
  const named = (list, property, test = () => true) => {
    const { findings } = list.find(r => r.example === 'demo');
    const found = findings.find(f => f.part === 'vertical scrollbar' && f.property === property);
    assert.ok(found && found.level === 'wrong' && test(found), findings.map(describeFinding).join('\n') || 'no finding');
  };

  check('behaviour', 'the reference against itself has no finding with scrollbars', async () => {
    const list = await barsOf();
    assert.deepEqual(list.flatMap(r => r.findings.map(f => `${r.example} ${describeFinding(f)}`)), []);
    // The canvas states the bar that it paints, or every one of them would be missing.
    const demo = list.canvas.find(r => r.example === 'demo');
    assert.ok(demo?.findings, demo?.reason ?? 'the canvas pane was not read with scrollbars');
    assert.ok(!demo.findings.some(f => f.part === 'vertical scrollbar' && f.property === 'presence'), demo.findings.map(describeFinding).join('\n'));
    assert.ok(!demo.notCompared.some(({ reason }) => reason === 'the pane states no scrollbars'), 'the canvas states no scrollbars');
  });

  // Base UI measures its bars again when the viewport is resized, not when an image widens what it holds.
  check('behaviour', 'an image that loads last changes no scrollbar of the reference', async () => {
    const late = `new MutationObserver((_, seen) => {
      const image = [...document.querySelectorAll('[data-example="horizontal-demo"] img')].at(-1);
      if (!image) return;
      seen.disconnect();
      const src = image.getAttribute('src');
      image.removeAttribute('src');
      setTimeout(() => { image.src = src; }, 800);
    }).observe(document, { childList: true, subtree: true });`;
    const list = await barsOf(null, late);
    assert.deepEqual(list.flatMap(r => r.findings.map(f => `${r.example} ${describeFinding(f)}`)), []);
  });

  check('behaviour', 'a removed scrollbar is named', async () => {
    named(await barsOf(`${vertical} { display: none !important }`), 'presence', f => f.actual === 'missing');
  });

  check('behaviour', 'a scrollbar on the other side is named', async () => {
    named(await barsOf(`${vertical} { left: 0 !important; right: auto !important; inset-inline-start: 0 !important; inset-inline-end: auto !important }`),
      'side', f => f.expected !== f.actual);
  });

  check('behaviour', 'a scrollbar twice as thick is named', async () => {
    named(await barsOf(`${vertical} { width: 20px !important }`), 'thickness', f => f.actual === 2 * f.expected);
  });

  // The reference as the pane, its switches changed: what is read after a click, on a clock that stands still.
  const motionOf = async css => {
    const got = await run({ components: ['switch'], renderers: ['dom'], reads: true, dom: css ? { script: style(css) } : {} });
    const list = got.structure.filter(r => r.state === 'motion');
    assert.deepEqual(list.filter(r => !r.findings).map(r => `${r.example} ${r.reason}`), []);
    const folder = join(got.outDir, 'reads', 'switch');
    return {
      findings: list.find(r => r.example === 'demo').findings.map(describeFinding),
      all: list.flatMap(r => r.findings.map(f => `${r.example} ${describeFinding(f)}`)),
      reads: readdirSync(folder).filter(name => name.includes('-motion-')).sort().map(name => [name, readFileSync(join(folder, name), 'utf8')]),
    };
  };
  const PARTS = '[data-slot="switch"], [data-slot="switch-thumb"]';

  check('behaviour', 'a switch without its transition is named', async () => {
    assert.deepEqual((await motionOf(`${PARTS} { transition: none !important }`)).findings, [
      'switch 1, colour jumps to the end at once; the reference takes 150 ms',
      'switch-thumb 1, place jumps to the end at once; the reference takes 150 ms',
    ]);
  });

  check('behaviour', 'a change that a script timer makes is not compared', async () => {
    const late = `addEventListener('click', event => {
      if (!event.isTrusted) return;
      event.stopImmediatePropagation();
      // Later than the first read after the click, also on a slow machine.
      setTimeout(() => event.target.click(), 800);
    }, true);`;
    const got = await run({ components: ['switch'], renderers: ['dom'], dom: { script: late } });
    const demo = got.structure.find(r => r.state === 'motion' && r.example === 'demo');
    assert.deepEqual([demo?.findings, demo?.reason], [undefined, 'the change is driven by script timers that the test clock does not reach']);
  });

  check('behaviour', 'a switch that takes twice as long is named, and two runs give the same numbers', async () => {
    const slow = () => motionOf(`${PARTS} { transition-duration: 300ms !important }`);
    const [first, second] = [await slow(), await slow()];
    assert.deepEqual(first.findings, [
      'switch 1, colour takes 300 ms; the reference takes 150 ms',
      'switch-thumb 1, place takes 300 ms; the reference takes 150 ms',
    ]);
    assert.ok(first.reads.length > 2);
    assert.deepEqual(second.reads, first.reads);
    assert.deepEqual(second.all, first.all);
  });

  // The reference as the pane, its dialog and backdrop changed.
  check('behaviour', 'a dialog without its animation, and one that takes twice as long, are named', async () => {
    const parts = '[data-slot="dialog-content"], [data-slot="dialog-overlay"]';
    for (const [css, words] of [['animation: none !important; transition: none !important', 'jumps to the end at once'], ['animation-duration: 200ms !important', 'takes 200 ms']]) {
      const got = await run({ components: ['dialog'], renderers: ['dom'], dom: { script: style(`${parts} { ${css} }`) } });
      const demo = got.structure.find(r => r.state === 'motion' && r.example === 'demo');
      assert.deepEqual(demo?.findings?.map(describeFinding), ['panel', 'backdrop'].map(part => `${part}, opacity ${words}; the reference takes 100 ms`), demo?.reason);
    }
  });

  // The reference as the pane, the page put back after each scroll to the focus.
  const keyboardOf = async script => {
    const got = await run({ components: ['button'], renderers: ['dom'], dom: script ? { script } : {} });
    const list = got.structure.filter(r => r.state === 'keyboard');
    assert.deepEqual(list.filter(r => !r.findings).map(r => `${r.example} ${r.reason}`), []);
    return list.flatMap(r => r.findings.map(f => `${r.example} ${describeFinding(f)}`));
  };

  check('behaviour', 'a page that does not scroll to the focused control is named', async () => {
    assert.deepEqual(await keyboardOf(), []);
    const found = await keyboardOf("addEventListener('focusin', () => setTimeout(() => scrollTo(0, 0)), true);");
    assert.ok(found.some(line => /^outline focused control "Outline" is \d+ px below the window; the reference scrolls it into view$/.test(line)), found.join('\n') || 'no finding');
  });

  // The reference as the pane, the scroller of the viewer put back to its end after each focus.
  const viewerKeyboardOf = async script => {
    const got = await run({ components: ['button'], renderers: ['dom'], dom: script ? { script } : {} });
    const list = got.structure.filter(r => r.state === 'keyboard-viewer');
    assert.deepEqual(list.filter(r => !r.findings).map(r => `${r.example} ${r.reason}`), []);
    return list.flatMap(r => r.findings.map(f => `${r.example} ${describeFinding(f)}`));
  };

  check('behaviour', 'a viewer that does not scroll to the focused control of the next pane is named', async () => {
    assert.deepEqual(await viewerKeyboardOf(), []);
    const found = await viewerKeyboardOf(`addEventListener('focusin', () => setTimeout(() => {
      const scroller = parent.document.querySelector('.comparison-scroll');
      if (scroller) scroller.scrollTop = scroller.scrollHeight;
    }), true);`);
    assert.ok(found.some(line => /^demo focused control "Button", the first after the pane before it, is \d+ px above the window/.test(line)), found.join('\n') || 'no finding');
  });

  // No component is without a control, so the panes are made to take no focus.
  check('behaviour', 'panes with nothing to focus are read in the viewer, with no finding', async () => {
    const inert = { script: "addEventListener('DOMContentLoaded', () => { document.documentElement.inert = true; });" };
    const got = await run({ components: ['skeleton'], expected: { url: reference, ...inert }, dom: inert, webgpu: inert });
    const list = got.structure.filter(r => r.state === 'keyboard-viewer');
    assert.ok(list.some(r => r.renderer === 'webgpu') && list.some(r => r.renderer === 'dom'), 'no result');
    assert.deepEqual(list.map(r => `${r.renderer} ${r.example} ${r.reason ?? r.notCompared[0]?.reason} ${r.findings?.length}`)
      .filter(line => !line.endsWith(' the reference focuses nothing in it 0')), []);
  });

  check('panes', 'a row removed from the DOM is not measured', async () => {
    const got = await run({
      components: ['alert'],
      dom: { script: `new MutationObserver(() => document.querySelector('[data-example="demo"]')?.remove()).observe(document, { childList: true, subtree: true });` },
    });
    const [demo] = of(got.rows, 'dom').filter(r => r.example === 'demo');
    assert.deepEqual(demo.result, { status: 'not-measured', reason: 'row missing in DOM' });
  });
  await Promise.all(checks.map(one => one()));
} finally {
  closeServer();
  rmSync(root, { recursive: true, force: true });
}
process.exit(failed ? 1 : 0);
