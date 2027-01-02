// Offline: node --test generate.test.mjs
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { cpSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { generate } from './generate.mjs';

const here = fileURLToPath(new URL('.', import.meta.url));
const root = resolve(here, '../../..');
const data = 'examples/shadcn-parity/measured';
const read = path => readFileSync(path, 'utf8');
const systems = readdirSync(here, { withFileTypes: true })
  .filter(entry => entry.isDirectory() && entry.name !== 'fixture').map(entry => entry.name);
const generated = [...generate().keys()];
const rust = generated.find(path => path.endsWith('/switch.rs'));
const stylesheet = generated.find(path => path.endsWith('.css'));

function check(directory) {
  const run = spawnSync(process.execPath, [join(here, 'generate.mjs'), '--check',
    '--root', directory, '--dir', join(directory, data)], { encoding: 'utf8' });
  return { status: run.status, errors: run.stderr };
}

// A copy of what the generator reads and writes, with one file edited.
function edited(path, edit) {
  const copy = mkdtempSync(join(tmpdir(), 'mikui-measured-'));
  try {
    for (const name of [data, ...generated]) cpSync(join(root, name), join(copy, name), { recursive: true });
    if (path) {
      const before = read(join(copy, path));
      const after = edit(before);
      assert.notEqual(after, before, `${path} was not edited`);
      writeFileSync(join(copy, path), after);
    }
    return check(copy);
  } finally {
    rmSync(copy, { recursive: true, force: true });
  }
}

const raise = pattern => text => text.replace(pattern, (all, before, number) => `${before}${Number(number) + 1}`);

test('the committed files match the data', () => {
  assert.deepEqual(check(root), { status: 0, errors: '' });
  assert.deepEqual(edited(), { status: 0, errors: '' });
});

test('a value changed by hand fails and names the file', () => {
  const [skeleton, control] = ['skeleton', 'switch'].map(name => `${data}/${systems[0]}/${name}.json`);
  const skeletonRust = generated.find(path => path.endsWith('/skeleton.rs'));
  // Inside a region: one without a radius is not followed into the text after it.
  const region = raise(/(\/\* generated: [\w-]+, start \*\/(?:(?!, end \*\/)[^])*?border-radius: [^\n]*?)(\d+)/);
  for (const [path, edit, named] of [
    [skeletonRust, raise(/(radius: )(\d+)/), skeletonRust],
    [rust, raise(/(Size::Default => )(\d+)/), rust],
    [stylesheet, region, stylesheet],
    // A value the generator uses, and one it only stores.
    // Each theme has its own copy.
    [skeleton, raise(/("duration": )(\d+)/g), skeletonRust],
    [control, raise(/("browser": )(\d+)/), stylesheet],
  ]) {
    const { status, errors } = edited(path, edit);
    assert.equal(status, 1, path);
    assert.match(errors, new RegExp(named), path);
  }
});

test('text outside the region is left alone', () => {
  assert.deepEqual(edited(stylesheet, text => `/* by hand */\n${text}`), { status: 0, errors: '' });
});

test('the tool, the generator and the check name nothing of a measured reference', () => {
  const names = new Set();
  for (const system of systems) {
    const json = name => JSON.parse(read(join(here, system, name)));
    const { module, colors, radius } = json('system.json');
    for (const name of [system, ...system.split('-'), module, radius, ...colors]) names.add(name);
    for (const file of readdirSync(join(here, system)).filter(name => name.endsWith('.spec.json'))) {
      const component = file.slice(0, -'.spec.json'.length);
      names.add(component);
      names.add(component.split('-')[0]);
      for (const [, id] of read(join(here, system, file)).matchAll(/data-example=([\w-]+)/g)) names.add(id);
    }
  }
  // As whole words: a name can lie inside another word, as in "selector".
  const word = name => new RegExp(`(?<![a-z0-9])${name.toLowerCase()}(?![a-z0-9])`);
  for (const source of readdirSync(here).filter(name => name.endsWith('.mjs') && !name.endsWith('.test.mjs'))) {
    // The mouse button of an input event is no component, and the panel of a
    // hover card is one of the places that hold parts outside the root.
    const text = read(join(here, source)).toLowerCase().replaceAll("button: 'left'", '')
      .replaceAll('.mikui-hover-card-content', '');
    assert.deepEqual([...names].filter(name => word(name).test(text)), [], source);
  }
});

test('a line height is a ratio wherever the text size is known', () => {
  const [, rules] = /\/\* generated: card, start \*\/(.*?)\/\* generated: card, end/s.exec(generate().get(stylesheet));
  assert.deepEqual([...new Set(rules.match(/line-height: [^;]+/g))].sort(),
    ['line-height: calc(19.25 / 14)', 'line-height: calc(20 / 14)', 'line-height: calc(22 / 16)']);
});

test('the rules of a spec with "panels" reach what holds parts outside the root', () => {
  const [, rules] = /\/\* generated: card, start \*\/(.*?)\/\* generated: card, end/s.exec(generate().get(stylesheet));
  const selectors = rules.split('\n').filter(line => line.trimStart().startsWith(':where('));
  assert.notEqual(selectors.length, 0);
  for (const selector of selectors) assert.match(selector, /^\s*:where\(:is\(\[data-mikui-root\], \.mikui-dialog, /);
});
