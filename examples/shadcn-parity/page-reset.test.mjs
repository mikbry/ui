// The pages' reset of `p` and `pre` stays below every class of the reference:
// outside a layer it would beat them. No browser and no build.
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { test } from 'node:test';

const read = file => readFileSync(new URL(file, import.meta.url), 'utf8');
const tokens = read('tokens.css').replace(/\/\*[\s\S]*?\*\/|"[^"]*"|'[^']*'/g, '');

/** Each style rule of a stylesheet, with the at-rules it stands in. */
function rules(css) {
  const found = [], open = [];
  let text = '';
  for (const char of css) {
    if (char === '{') {
      open.push(text.trim());
      text = '';
    } else if (char === '}') {
      const prelude = open.pop();
      if (!prelude.startsWith('@')) {
        found.push({ selectors: prelude.split(',').map(s => s.trim()), body: text, within: [...open] });
      }
      text = '';
    } else if (char === ';' && !open.some(prelude => !prelude.startsWith('@'))) {
      text = '';
    } else {
      text += char;
    }
  }
  return found;
}

const resets = rules(tokens).filter(rule => rule.selectors.some(s => s === 'p' || s === 'pre'));

test('tokens.css resets `p` and `pre` only inside a layer', () => {
  for (const { selectors, within } of resets) {
    assert.ok(within.some(at => at.startsWith('@layer')), `outside a layer: ${selectors.join(', ')}`);
  }
});

test('the layer `parity-reset` holds that reset and is the first of tokens.css', () => {
  for (const element of ['p', 'pre']) {
    assert.ok(resets.some(({ selectors, within, body }) => selectors.includes(element)
      && within.includes('@layer parity-reset') && /(^|;)\s*margin:\s*0\s*(;|$)/.test(body)), element);
  }
  assert.match(/@layer\s+[^;{]+/.exec(tokens)[0].trim(), /^@layer\s+parity-reset$/);
});

// The layer is the lowest only if no stylesheet before it names another one.
const PAGES = ['mikui.html', 'webgpu.html', 'shadcn.html', 'canvas-focus.html',
  'viewer-reference/index.html', 'viewer-reference/scroll-area-both.html'];
// This page adds its stylesheets by script, from a list.
const SCRIPTED = 'index.html';

const page = file => read(file).replace(/<!--[\s\S]*?-->/g, '');

test('every page that loads tokens.css is looked at here', () => {
  const loading = ['', 'viewer-reference/'].flatMap(folder => readdirSync(new URL(`./${folder}`, import.meta.url))
    .filter(name => name.endsWith('.html')).map(name => folder + name))
    .filter(file => page(file).includes('tokens.css'));
  assert.deepEqual(loading.sort(), [...PAGES, SCRIPTED].sort());
});

for (const file of PAGES) {
  test(`${file}: tokens.css is the first stylesheet`, () => {
    const first = /<style\b[^>]*>|<link\b[^>]*\brel=["']stylesheet["'][^>]*>/.exec(page(file));
    assert.match(first?.[0] ?? '', /href=["'](\.\.?\/)tokens\.css["']/);
  });
}

test(`${SCRIPTED}: tokens.css is the first stylesheet it adds, and none before names a layer`, () => {
  const html = page(SCRIPTED);
  const list = /\[\s*'tokens\.css'[^\]]*\]\.map\(/.exec(html);
  assert.ok(list, 'tokens.css does not lead the list');
  const before = html.slice(0, list.index);
  assert.doesNotMatch(before, /@layer|@import|<link\b[^>]*stylesheet|rel\s*=\s*'stylesheet'/);
});
