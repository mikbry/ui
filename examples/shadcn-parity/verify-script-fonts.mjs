// The three panes set Arabic and Hebrew in the same fonts: every text of each
// component's RTL example has the reference's lines, the characters of each
// line and each line's width, on the canvas and in the DOM pane, in both
// languages, at 640 px and at a width where lines wrap. In the browser panes
// every font that draws is one of the repository's files.
//
// Every expected value is read from viewer-reference/index.html in this run.
// A recipe that sets a text at another size, weight, wrapping or letter spacing
// than the reference does is not the subject here: the reference page then sets
// the same text in the pane's style, so that its font is still compared. Those
// styles, and the texts that the panes do not share, are listed in
// script-fonts-differences.json.
// Run `./build.sh` first. Component names as arguments limit the run; the
// minimum counts and the stale entries are then not checked.
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { documented } from './viewer.mjs';
import { noCanvasHost } from './viewer-pane.mjs';

// Headless Linux can report no pointing device, and the reference then words
// some texts for touch. Set before measure-input-text.mjs, which reads the
// variable, loads.
process.env.CHROME_EXTRA_ARGS ??= '';
if (!process.env.CHROME_EXTRA_ARGS.includes('--blink-settings')) {
  process.env.CHROME_EXTRA_ARGS += ' --blink-settings=primaryPointerType=4,availablePointerTypes=4,primaryHoverType=2,availableHoverTypes=2';
}
const { closeServer, evaluate, port, waitForPaneReload, withPage } = await import('./measure-input-text.mjs');

const pages = { reference: 'viewer-reference/index.html', dom: 'mikui.html', gpu: 'webgpu.html' };
const languages = ['ar', 'he'];
const widths = [640, 320];
const chosen = process.argv.slice(2);

const rowsOf = id => {
  const file = new URL(`./viewer-${id}-rows.json`, import.meta.url);
  try { return JSON.parse(readFileSync(file)); } catch (error) { if (error.code === 'ENOENT') return []; throw error; }
};
const withExample = [...documented].filter(id => rowsOf(id).some(row => row.id === 'rtl')).sort();
const components = withExample.filter(id => !chosen.length || chosen.includes(id));
for (const id of chosen) assert.ok(withExample.includes(id), `${id} has no RTL example`);

// What differs for another reason than the font. Each entry must still be needed.
const known = JSON.parse(readFileSync(new URL('./script-fonts-differences.json', import.meta.url)));

const FAMILIES = ['Lato', 'Noto Sans Arabic', 'Noto Sans Hebrew'];
// The weights with a face. Lato and the Noto families have no 600: a browser
// takes 700, and so does the canvas.
const WEIGHTS = [400, 500, 600, 700];
const SCRIPTS = [
  { family: 'Noto Sans Arabic', letters: /[\u0621-\u064a\u0660-\u066c]/ },
  { family: 'Noto Sans Hebrew', letters: /[\u05d0-\u05ea]/ },
];
const hasScript = text => SCRIPTS.some(script => script.letters.test(text));
// Bidi controls direct a line and draw nothing.
const normal = text => text.replace(/[\u061c\u200e\u200f]/g, '').replace(/\s+/g, ' ').trim();

// The calendars show the current month, and script-fonts-differences.json names
// texts of December 2026: every pane opens on this day, whatever day it is.
const TODAY = [2026, 12, 15];

// In the page, before its own scripts: the clock starts at noon of that day and
// runs on. WebAssembly reads the same `Date`.
function startClockOn(year, month, day) {
  const RealDate = Date;
  const realNow = Date.now.bind(Date);
  const shift = new RealDate(year, month - 1, day, 12).getTime() - realNow();
  RealDate.now = () => realNow() + shift;
  globalThis.Date = new Proxy(RealDate, {
    construct: (target, args, newTarget) => Reflect.construct(target, args.length ? args : [target.now()], newTarget),
    apply: target => new target(target.now()).toString(),
  });
}

// In the page: the texts under `root` with their lines, and a mark on each
// element so that its fonts can be asked for.
function domTexts(rootSelector, styles = {}) {
  const root = document.querySelector(rootSelector);
  if (!root) return null;
  const linesOf = nodes => {
    const found = [];
    let top = null;
    for (const node of nodes) for (let i = 0; i < node.data.length; i++) {
      const range = document.createRange();
      range.setStart(node, i); range.setEnd(node, i + 1);
      const r = range.getClientRects()[0];
      if (!r) continue;
      const middle = r.y + r.height / 2;
      if (top === null || Math.abs(middle - top) > 6) { found.push({ text: '', left: Infinity, right: -Infinity }); top = middle; }
      const line = found.at(-1);
      line.text += node.data[i];
      if (node.data[i].trim()) { line.left = Math.min(line.left, r.x); line.right = Math.max(line.right, r.right); }
    }
    return found.filter(line => line.text.trim()).map(line => [line.text.trim(), line.left, line.right]);
  };
  // A copy of a text in its element's font, `width` wide or on one line.
  const copy = (element, text, width, other = {}) => {
    const style = getComputedStyle(element);
    const box = document.createElement('div');
    for (const name of ['fontFamily', 'fontSize', 'fontWeight', 'fontStyle', 'letterSpacing', 'lineHeight', 'direction', 'textTransform', 'textWrap']) box.style[name] = style[name];
    Object.assign(box.style, other);
    Object.assign(box.style, { position: 'absolute', left: '0', top: '0', visibility: 'hidden',
      width: width ? width + 'px' : 'max-content', whiteSpace: width ? 'pre-wrap' : 'pre' });
    box.textContent = text;
    document.body.append(box);
    const lines = linesOf([box.firstChild]);
    box.remove();
    return lines;
  };
  const contentWidth = element => {
    while (element.parentElement && getComputedStyle(element).display.startsWith('inline')
      && !element.matches('input, textarea, select')) element = element.parentElement;
    const style = getComputedStyle(element);
    return element.getBoundingClientRect().width - ['paddingLeft', 'paddingRight', 'borderLeftWidth', 'borderRightWidth']
      .reduce((sum, name) => sum + parseFloat(style[name]), 0);
  };
  // Scrolled or clipped out of sight, as a slide beside its carousel is.
  const clipped = element => {
    const own = element.getBoundingClientRect();
    for (let outer = element.parentElement; outer; outer = outer.parentElement) {
      const style = getComputedStyle(outer);
      if (style.overflowX === 'visible' && style.overflowY === 'visible') continue;
      const box = outer.getBoundingClientRect();
      if (own.right <= box.left || own.left >= box.right || own.bottom <= box.top || own.top >= box.bottom) return true;
    }
    return false;
  };
  const out = [];
  for (const element of [root, ...root.querySelectorAll('*')]) {
    const control = element.matches('input, textarea, select');
    if (control && ['hidden', 'checkbox', 'radio', 'range', 'file'].includes(element.type)) continue;
    // Only <text> and <tspan> draw inside an SVG.
    if (element.matches('option, style, script') || element instanceof SVGElement && !element.matches('text, tspan')) continue;
    if (!element.checkVisibility({ visibilityProperty: true, opacityProperty: true }) || clipped(element)) continue;
    // The one-time code's real input sets its digits in no colour.
    if (getComputedStyle(element).color === 'rgba(0, 0, 0, 0)') continue;
    const bounds = element.getBoundingClientRect();
    // Screen-reader text and hidden form inputs are a pixel big.
    if (bounds.width <= 1 || bounds.height <= 1) continue;
    // Blank nodes too: the space between two words can be a node of its own.
    const own = [...element.childNodes].filter(node => node.nodeType === 3);
    const nodes = own.some(node => node.data.trim()) ? own : [];
    const value = !control ? '' : element.matches('select') ? element.selectedOptions[0]?.label ?? ''
      : element.value || element.placeholder;
    if (control ? !value.trim() : !nodes.length) continue;
    const transform = getComputedStyle(element).textTransform;
    const cased = value => transform === 'lowercase' ? value.toLowerCase() : transform === 'uppercase' ? value.toUpperCase() : value;
    const written = control ? value : nodes.map(node => node.data).join('');
    const text = cased(written);
    const box = contentWidth(element);
    element.dataset.scriptText = String(out.length);
    const style = getComputedStyle(element);
    out.push({ text, box, control, size: parseFloat(style.fontSize),
      wrap: style.textWrap === 'balance' || style.textWrap === 'pretty' ? style.textWrap : 'wrap', spacing: style.letterSpacing, code: style.fontFamily.startsWith('ui-monospace'),
      keys: element.textContent.match(/[⌘⇧⌥⌃]/g)?.length ?? 0, weight: Number(style.fontWeight),
      lines: (control ? copy(element, value, element.matches('textarea') ? box : 0) : linesOf(nodes))
        .map(([words, left, right]) => [cased(words), left, right]),
      unlimited: copy(element, text.replace(/\s+/g, ' ').trim(), 0) });
    // The same text at each size and weight a pane draws it with. A text on one
    // line stays on one.
    const item = out.at(-1);
    const flat = text.replace(/\s+/g, ' ').trim();
    item.styled = {};
    for (const [key, [size, weight, textWrap, letterSpacing]] of Object.entries(styles[flat.replace(/[\u061c\u200e\u200f]/g, '')] ?? {})) {
      const other = { fontSize: size + 'px', fontWeight: weight, textWrap, letterSpacing };
      item.styled[key] = { lines: copy(element, flat, item.lines.length > 1 ? box : 0, other), unlimited: copy(element, flat, 0, other) };
    }
  }
  return out;
}

// Every element of the page that holds Arabic or Hebrew, shown or not, portals
// and closed popups included, resolves to the same font list.
function fontLists() {
  return [...document.querySelectorAll('body *')]
    .filter(element => !element.matches('style, script')
      && ([...element.childNodes].some(node => node.nodeType === 3 && /[\u05d0-\u05ea\u0621-\u064a]/.test(node.data))
        || /[\u05d0-\u05ea\u0621-\u064a]/.test(element.getAttribute('placeholder') ?? '')))
    .map(element => [element.tagName, getComputedStyle(element).fontFamily]);
}

// The canvas wraps greedily and spaces no letters, so it reports neither.
const styleParts = item => [item.size, item.weight, item.wrap ?? 'wrap', item.spacing ?? 'normal'];
const sizeOf = item => `${Math.round(item.size * 10) / 10}px/${item.weight}`;
const styleOf = item => {
  const [, , wrap, spacing] = styleParts(item);
  return [sizeOf(item), wrap !== 'wrap' && wrap, spacing !== 'normal' && `spacing ${spacing}`].filter(Boolean).join(' ');
};
// The modifier keys' symbols are in no file of ours: each pane takes what it has.
const KEYS = /[⌘⇧⌥⌃]/;
const failures = [];
const leftOut = [];
const usedDifferences = new Set();
const weights = new Map();
const compared = { dom: 0, gpu: 0 };
const restyled = { dom: 0, gpu: 0 };
let checkedFonts = 0;

// A form control draws its text in elements of its own shadow tree.
async function shadowElements(cdp, nodeId) {
  const { node } = await cdp.send('DOM.describeNode', { nodeId, depth: -1, pierce: true });
  const found = [];
  const walk = inner => {
    if (inner.nodeType === 1) found.push(inner.backendNodeId);
    for (const child of [...inner.children ?? [], ...inner.shadowRoots ?? []]) walk(child);
  };
  (node.shadowRoots ?? []).forEach(walk);
  return (await cdp.send('DOM.pushNodesByBackendIdsToFrontend', { backendNodeIds: found })).nodeIds;
}

// The fonts that drew each marked element, from the browser itself.
async function platformFonts(cdp, texts, where) {
  const { root } = await cdp.send('DOM.getDocument', { depth: -1, pierce: false });
  for (const [index, item] of texts.entries()) {
    const { nodeId } = await cdp.send('DOM.querySelector', { nodeId: root.nodeId, selector: `[data-script-text="${index}"]` });
    if (item.code) continue;
    const fonts = [];
    for (const id of item.control ? await shadowElements(cdp, nodeId) : [nodeId]) {
      fonts.push(...(await cdp.send('CSS.getPlatformFontsForNode', { nodeId: id })).fonts);
    }
    checkedFonts += 1;
    // A face file can carry its variable font's default name, as "… Thin".
    for (const font of fonts) font.familyName = font.familyName.replace(/ (Thin|Medium|Bold)$/, '');
    const names = fonts.map(font => `${font.familyName}${font.isCustomFont ? '' : ' (system)'}`);
    const wanted = new Set(SCRIPTS.filter(script => script.letters.test(item.text)).map(script => script.family));
    if (/[A-Za-z]/.test(item.text)) wanted.add('Lato');
    // No file of ours has the modifier key symbols: another font may draw
    // those glyphs, and no more.
    const others = fonts.filter(font => !font.isCustomFont || !FAMILIES.includes(font.familyName));
    const problem = others.reduce((sum, font) => sum + font.glyphCount, 0) > item.keys
      || [...wanted].some(family => !fonts.some(font => font.familyName === family))
      || SCRIPTS.some(script => !wanted.has(script.family) && fonts.some(font => font.familyName === script.family));
    if (problem) failures.push(`${where} "${normal(item.text).slice(0, 40)}": drawn by ${names.join(', ')}; expected ${[...wanted].join(', ') || 'Lato'}`);
  }
}

function checkWeights(texts, where) {
  for (const item of texts) {
    for (const script of SCRIPTS.filter(script => script.letters.test(item.text))) {
      if (!WEIGHTS.includes(item.weight)) failures.push(`${where} "${normal(item.text).slice(0, 40)}": no ${script.family} face for weight ${item.weight}`);
      weights.set(item.weight, (weights.get(item.weight) ?? 0) + 1);
    }
  }
}

// The listed difference that `matches`, if any.
const difference = (pane, component, matches) =>
  known.find(entry => entry.component === component && entry.panes.includes(pane) && matches(entry));

function compare(pane, where, component, reference, actual) {
  // Code is set in the system's monospace font, and the panes cut it into
  // texts in different ways.
  if (component === 'code-block') {
    const code = reference.filter(item => !hasScript(item.text)).length;
    if (code) leftOut.push({ where, text: `${code} texts of code`, reason: 'code, in a monospace font' });
    [reference, actual] = [reference, actual].map(list => list.filter(item => hasScript(item.text)));
  }
  const group = list => {
    const found = new Map();
    for (const item of list) {
      const text = normal(item.text);
      if (text) found.set(text, [...found.get(text) ?? [], item]);
    }
    return found;
  };
  const [expected, shown] = [group(reference), group(actual)];
  let matched = 0;
  for (const text of new Set([...expected.keys(), ...shown.keys()])) {
    const [theirs, ours] = [expected.get(text) ?? [], shown.get(text) ?? []];
    if (KEYS.test(text)) {
      leftOut.push({ where, text, reason: 'a modifier key symbol, which is in no file of ours' });
      continue;
    }
    if (theirs.length !== ours.length) {
      const found = difference(pane, component, entry => entry.texts?.includes(text));
      if (found) {
        usedDifferences.add(`${component} ${pane} ${text}`);
        leftOut.push({ where, text, reason: found.cause });
      } else failures.push(`${where} "${text.slice(0, 60)}": ${theirs.length} in the reference, ${ours.length} here`);
      continue;
    }
    theirs.forEach((asked, index) => {
      const got = ours[index];
      const differs = want => {
        if (want.lines.length !== got.lines.length) return [`${got.lines.length} line(s), ${want.lines.length} in the reference`];
        return want.lines.flatMap(([words, left, right], line) => {
          const [mine, from, to] = got.lines[line];
          if (normal(mine) !== normal(words)) return [`line ${line + 1} is "${mine}", "${words}" in the reference`];
          if (Math.abs((to - from) - (right - left)) > 1) return [`line ${line + 1} is ${(to - from).toFixed(1)}px wide, ${(right - left).toFixed(1)}px in the reference`];
          return [];
        });
      };
      let want = asked, wrong = differs(asked);
      // Another size or weight always counts, another wrapping or spacing when
      // it shows.
      if (sizeOf(got) !== sizeOf(asked) || wrong.length && styleOf(got) !== styleOf(asked)) {
        const style = `${styleOf(got)} for ${styleOf(asked)}`;
        usedDifferences.add(`${component} ${pane} ${style}`);
        if (!difference(pane, component, entry => entry.styles?.includes(style))) failures.push(`${where} "${text.slice(0, 40)}": drawn at ${style}`);
        want = { ...asked, ...asked.styled[styleOf(got)] };
        wrong = differs(want);
        restyled[pane] += 1;
      }
      if (!wrong.length) {
        matched += 1;
        return;
      }
      // Lines cannot be compared where the two boxes differ. That is only the
      // reason if the text takes the same width on both sides without a limit,
      // and the text is listed with why its box differs.
      const natural = item => Math.max(0, ...item.unlimited.map(([, left, right]) => right - left));
      const narrowed = Math.abs(want.box - got.box) > 1 && Math.abs(natural(want) - natural(got)) <= 1;
      const listed = narrowed && difference(pane, component, entry => entry.boxes?.includes(text));
      if (listed) {
        usedDifferences.add(`${component} ${pane} box ${text}`);
        leftOut.push({ where, text, reason: `the text box is ${got.box.toFixed(1)}px wide, ${want.box.toFixed(1)}px in the reference: ${listed.cause}` });
      } else {
        failures.push(`${where} "${text.slice(0, 40)}": ${wrong.join('; ')} (${styleOf(got)}; box ${got.box.toFixed(1)}px/${want.box.toFixed(1)}px, `
          + `unlimited ${natural(got).toFixed(1)}px/${natural(want).toFixed(1)}px)`);
      }
    });
  }
  compared[pane] += matched;
  return matched;
}

// The two panes of ours against each other: each text has the same lines on the
// canvas as in the DOM pane, each as wide within a pixel. A difference that is
// listed for the pane "dom-gpu" must still be there.
const direct = { compared: 0, listed: 0 };
function comparePanes(key, dom, gpu) {
  const [component] = key.split(' ');
  // As against the reference, code and the modifier keys are left out.
  const group = list => {
    const found = new Map();
    for (const item of list) {
      const text = normal(item.text);
      if (text && !KEYS.test(text) && (component !== 'code-block' || hasScript(text))) {
        found.set(text, [...found.get(text) ?? [], item]);
      }
    }
    return found;
  };
  const [inDom, onCanvas] = [group(dom), group(gpu)];
  for (const text of new Set([...inDom.keys(), ...onCanvas.keys()])) {
    const [a, b] = [inDom.get(text) ?? [], onCanvas.get(text) ?? []];
    const wrong = a.length !== b.length ? [`${a.length} in the DOM pane, ${b.length} on the canvas`] : a.flatMap((item, index) => {
      const got = b[index];
      if (item.lines.length !== got.lines.length) return [`${item.lines.length} line(s) in the DOM pane, ${got.lines.length} on the canvas`];
      return item.lines.flatMap(([words, left, right], line) => {
        const [mine, from, to] = got.lines[line];
        if (normal(mine) !== normal(words)) return [`line ${line + 1} is "${words}" in the DOM pane, "${mine}" on the canvas`];
        if (Math.abs((to - from) - (right - left)) <= 1) return [];
        return [`line ${line + 1} is ${(right - left).toFixed(1)}px wide in the DOM pane (${styleOf(item)}), ${(to - from).toFixed(1)}px on the canvas (${styleOf(got)})`];
      });
    });
    if (!wrong.length) {
      direct.compared += a.length;
    } else if (difference('dom-gpu', component, entry => entry.texts?.includes(text))) {
      usedDifferences.add(`${component} dom-gpu ${text}`);
      direct.listed += 1;
    } else failures.push(`dom against canvas ${key} "${text.slice(0, 60)}": ${wrong.join('; ')}`);
  }
}

const settle = cdp => evaluate(cdp,
  'document.fonts.ready.then(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(done, 100)))))',
  { awaitPromise: true });

// Their pages in Mik/ui need a control of another example to mount.
const wholePage = new Set(['avatar', 'breadcrumb', 'data-table']);

async function load(cdp, pane, component, language, width) {
  const rows = pane !== 'reference' && wholePage.has(component) ? '' : '&rows=rtl';
  await cdp.send('Emulation.setDeviceMetricsOverride', { width, height: 900, deviceScaleFactor: 1, mobile: false });
  const previous = await evaluate(cdp, 'performance.timeOrigin');
  await cdp.send('Page.navigate', { url: `http://127.0.0.1:${port}/${pages[pane]}?component=${component}&lang=${language}${rows}&canvasRenderMode=readable` });
  await waitForPaneReload(cdp, previous, language);
  assert.deepEqual(await evaluate(cdp, '(day => [day.getFullYear(), day.getMonth() + 1, day.getDate()])(new Date())'), TODAY,
    'the page does not open on the day of the listed differences');
  await settle(cdp);
}

// The canvas's painted texts, as JSON.
const canvasTexts = cdp => evaluate(cdp, "import('./pkg-canvas/shadcn_parity.js').then(m => m.debug_texts())", { awaitPromise: true });

async function readPane(cdp, pane, root, where, styles) {
  if (pane === 'gpu') {
    let texts = JSON.parse(await canvasTexts(cdp)).filter(item => item.text.trim() && item.lines.length);
    if (root) {
      // Some pages mount every row whatever `rows` asks for.
      const rows = JSON.parse(await evaluate(cdp, "import('./pkg-canvas/shadcn_parity.js').then(m => m.debug_example_rows())", { awaitPromise: true }));
      const row = rows.find(row => row.id === 'rtl');
      assert.ok(row, 'the canvas has no rtl row');
      texts = texts.filter(item => item.y + item.height / 2 >= row.y && item.y + item.height / 2 < row.y + row.height);
    }
    return texts.map(item => ({ ...item, box: item.width }));
  }
  const texts = await evaluate(cdp, `(${domTexts})(${JSON.stringify(root)}, ${JSON.stringify(styles ?? {})})`);
  assert.ok(texts, `no ${root}`);
  await platformFonts(cdp, texts, where);
  for (const [tag, family] of await evaluate(cdp, `(${fontLists})()`)) {
    if (!family.replaceAll('"', '').startsWith(FAMILIES.join(', '))) failures.push(`${where}: a ${tag} with script text has font-family ${family}`);
  }
  return texts;
}

// Opens the language picker and reads its options. A native select's list is
// drawn by the system, so the DOM pane has none to read.
async function picker(cdp, pane, where, styles) {
  const point = pane === 'gpu'
    ? await evaluate(cdp, `import('./pkg-canvas/shadcn_parity.js').then(m => {
        const select = JSON.parse(m.debug_example_controls()).find(el => el.kind === 'select');
        const canvas = document.querySelector('canvas').getBoundingClientRect();
        return { x: canvas.x + select.x + select.width / 2, y: canvas.y + select.y + select.height / 2 };
      })`, { awaitPromise: true })
    : await evaluate(cdp, `(() => { const r = document.querySelector('[data-name="language-selector"]').getBoundingClientRect();
        return { x: r.x + r.width / 2, y: r.y + r.height / 2 }; })()`);
  for (const type of ['mousePressed', 'mouseReleased']) await cdp.send('Input.dispatchMouseEvent', { type, ...point, button: 'left', clickCount: 1 });
  await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: 1, y: 1 });
  await new Promise(done => setTimeout(done, 500));
  await settle(cdp);
  let texts = await readPane(cdp, pane, pane === 'gpu' ? null : '[role="listbox"]', where, styles);
  if (pane === 'gpu') {
    // The open list's rows, not the trigger or the page around it.
    const rows = await evaluate(cdp, `import('./pkg-canvas/shadcn_parity.js').then(m =>
      JSON.parse(m.debug_example_controls()).find(el => el.kind === 'select').rows)`, { awaitPromise: true });
    assert.ok(rows.length, 'the canvas list did not open');
    texts = texts.filter(item => rows.some(row => item.x + 1 >= row.x && item.x < row.x + row.width
      && item.y + item.height / 2 >= row.y && item.y + item.height / 2 < row.y + row.height));
  }
  return texts.filter(item => ['English', 'Arabic (العربية)', 'Hebrew (עברית)'].includes(normal(item.text)));
}

// The sizes and weights at which the other panes draw each text of a case.
function stylesOf(key, others) {
  const styles = {};
  for (const found of others) {
    for (const item of found.get(key) ?? []) (styles[normal(item.text)] ??= {})[styleOf(item)] = styleParts(item);
  }
  return styles;
}

async function collect(pane, others = []) {
  const found = new Map();
  const first = `http://127.0.0.1:${port}/${pages[pane]}?component=accordion&rows=rtl&canvasRenderMode=readable`;
  await withPage(first, async cdp => {
    await cdp.send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: 'reduce' }] });
    await cdp.send('Page.enable');
    await cdp.send('Page.addScriptToEvaluateOnNewDocument', { source: `(${startClockOn})(${TODAY})` });
    await cdp.send('DOM.enable');
    await cdp.send('CSS.enable');
    const read = async (key, work) => {
      try {
        found.set(key, await work());
      } catch (error) {
        failures.push(`${pane} ${key}: ${error.message.split('\n')[0]}`);
      }
    };
    for (const component of components) {
      if (pane === 'gpu' && noCanvasHost.has(component)) continue;
      for (const language of languages) {
        for (const width of widths) {
          const key = `${component} ${language} ${width}`;
          await read(key, async () => {
            await load(cdp, pane, component, language, width);
            return readPane(cdp, pane, '[data-example="rtl"]', `${pane} ${key}`, stylesOf(key, others));
          });
        }
      }
    }
    if (pane !== 'dom' && components.includes('accordion')) {
      for (const language of languages) {
        await read(`picker ${language}`, async () => {
          await load(cdp, pane, 'accordion', language, 640);
          return picker(cdp, pane, `${pane} picker ${language}`, stylesOf(`picker ${language}`, others));
        });
      }
    }
  });
  return found;
}

const started = Date.now();
try {
  const [dom, gpu] = await Promise.all(['dom', 'gpu'].map(pane => collect(pane)));
  // Last, so that it knows at which styles to set its own texts.
  const reference = await collect('reference', [dom, gpu]);
  for (const [key, expected] of reference) {
    const [component] = key.split(' ');
    checkWeights(expected, `reference ${key}`);
    assert.ok(expected.some(item => hasScript(item.text)), `${key}: the reference shows no script text`);
    for (const [pane, found] of [['dom', dom], ['gpu', gpu]]) {
      const actual = found.get(key);
      if (!actual) continue;
      const where = `${pane} ${key}`;
      const matched = compare(pane, where, component, expected, actual);
      if (!matched) failures.push(`${where}: no text was compared`);
    }
  }
  for (const [key, shown] of dom) {
    if (!key.startsWith('picker') && gpu.has(key)) comparePanes(key, shown, gpu.get(key));
  }
  console.log(`dom against canvas: ${direct.compared} texts alike, ${direct.listed} listed differences`);
  const missingCanvas = components.filter(id => noCanvasHost.has(id));
  const reasons = new Map();
  for (const { where, text, reason } of leftOut) {
    console.log(`left out: ${where} "${text.slice(0, 40)}": ${reason}`);
    const kind = reason.startsWith('the text box') ? 'another box width' : reason.startsWith('code,') ? 'code' : reason.startsWith('a modifier') ? 'key symbols' : 'other content';
    reasons.set(kind, (reasons.get(kind) ?? 0) + 1);
  }
  console.log(`left out: ${leftOut.length} (${[...reasons].map(([kind, count]) => `${count} ${kind}`).join(', ') || 'none'})`);
  console.log(`no canvas host, so DOM pane only: ${missingCanvas.join(', ') || 'none'}`);
  console.log(`weights of Arabic and Hebrew text: ${[...weights].sort().map(([weight, count]) => `${weight} (${count})`).join(', ')}`);
  console.log(`compared: ${compared.dom} texts in the DOM pane, ${compared.gpu} on the canvas; fonts read for ${checkedFonts} elements`);
  console.log(`of those, set again at the pane's size and weight: ${restyled.dom} in the DOM pane, ${restyled.gpu} on the canvas`);
  if (!chosen.length) {
    for (const entry of known) {
      for (const pane of entry.panes) {
        for (const what of entry.styles ?? entry.texts ?? entry.boxes.map(text => `box ${text}`)) {
          if (!usedDifferences.has(`${entry.component} ${pane} ${what}`)) failures.push(`stale entry in script-fonts-differences.json: ${entry.component} ${pane} ${what}`);
        }
      }
    }
    // Far under what runs today, so that a pane that shows nothing cannot pass.
    if (direct.compared < 800) failures.push(`only ${direct.compared} texts alike in the two panes, expected at least 800`);
    for (const [pane, least] of [['dom', 1100], ['gpu', 1080]]) {
      if (compared[pane] < least) failures.push(`${pane}: only ${compared[pane]} texts compared, expected at least ${least}`);
    }
  }
  assert.equal(failures.length, 0, `${failures.length} failure(s):\n${failures.join('\n')}`);
  console.log(`PASS script fonts: ${components.length} components in ${((Date.now() - started) / 1000).toFixed(0)}s`);
} finally {
  closeServer();
}
