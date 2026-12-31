// The parts of `scripts/check-examples.mjs` that need no cargo.
import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import {
  examplesIn, finishedExamples, growthSince, library, LIST, listFaults, listText, manifest, mask,
  otherVersions, runFaults, sourceFaults, unfinishedKeys,
} from '../../scripts/check-examples.mjs';

const root = fileURLToPath(new URL('../../', import.meta.url));

const example = code => ({ path: 'examples/shadcn-parity/src/viewer_bubble/demo.rs', name: 'demo', code });
const good = `use mikui::{
    Bubble, View,
};
use std::{cell::Cell, rc::Rc};

pub fn demo() -> View {
    View::new().child(Bubble::new("Hi"))
}`;
const body = line => good.replace('    View::new()', `    ${line}\n    View::new()`);
const imports = line => `${line}\n${good}`;
const faults = code => sourceFaults(example(code));

test('an example that follows the rules has no fault', () => {
  for (const code of [good, imports('use mikui::parse_svg;'), imports('use std::fmt::Write;')]) {
    assert.deepEqual(faults(code), []);
  }
});

// For each rule: a text that breaks it, and one close to it that does not.
const rules = [
  ['the file starts with `use`', `// Bubbles.\n${good}`, `${good}\n// Bubbles.`],
  ['no glob in a `use`', imports('use mikui::*;'), body('let _ = 2 * 3;')],
  ['no glob in a `use`', imports('use std::fmt::*;'), imports('use std::fmt;')],
  ['no `as` in a `use`', imports('use mikui::Button as B;'), body('let _ = 1 as u8;')],
  ['no path deeper than one name below `mikui`', imports('use mikui::BubbleVariant::Muted;'), imports('use mikui::BubbleVariant;')],
  ['no path deeper than one name below `mikui`', imports('use mikui::{BubbleVariant::Muted, View};'), body('let _ = BubbleVariant::Muted;')],
  ['a `use` is of `mikui` or of `std`', imports('use mikui_core::Bubble;'), imports('use mikui::Bubble;')],
  ['no `use` after the first item', body('use mikui::Text;'), body('let used = 1;')],
  ['no `use` after the first item', `${good}\nuse mikui::Text;`, good.replace('View {', 'impl Iterator<Item = u8> + use<> {')],
  ['no `macro_rules!`', `${good}\nmacro_rules! row { () => {} }`, body('let _ = vec![1];')],
  ['no `super::`', body('super::notify("a");'), body('let superb = 1;')],
  ['no `crate::`', body('crate::notify("a");'), body('let subcrate = 1;')],
  ['no `self::`', body('self::row();'), body('let _ = Self::default();')],
  ['no `include!`', body('include!("row.rs");'), body('let include = 1;')],
  ['no `include_str!`', body('include_str!("row.txt");'), body('let include_str = 1;')],
  ['no `#[allow`', body('#[allow(unused)]\n    let a = 1;'), body('#[cfg(unix)]\n    let a = 1;')],
  ['no `#[allow`', `${good}\n#![allow(unused)]`, `${good}\n#[derive(Clone)]\nstruct Row;`],
  ['it defines `pub fn demo(`', good.replace('pub fn demo', 'fn demo'), good.replace('demo()', 'demo ()')],
];

for (const [i, [rule, bad, fine]] of rules.entries()) {
  test(`rule ${i + 1}: ${rule}`, () => {
    const found = faults(bad);
    assert.ok(found.some(fault => fault.includes(rule)), found.join('\n'));
    for (const fault of found) {
      assert.ok(fault.startsWith('examples/shadcn-parity/src/viewer_bubble/demo.rs: rule: '), fault);
      assert.match(fault, /examples\/shadcn-parity\/WRITING-EXAMPLES\.md/);
    }
    assert.deepEqual(faults(fine), []);
  });
}

test('comments and literals are not code', () => {
  const sample = body([
    '// crate::a use mikui::*;',
    '/* super::b /* self::c */ include!("d") */',
    'const A: &str = "crate::e \\" #[allow(x)]";',
    'const B: &str = r#"macro_rules! f { "use super::g;" }"#;',
    'const C: &[u8] = br"include_str!";',
    "const D: char = '\"';",
    "fn keep<'a>(x: &'a str) -> &'a str { x }",
  ].join('\n    '));
  assert.deepEqual(faults(sample), []);
  // What follows a literal is still read.
  assert.equal(faults(body(`let q = '"'; crate::a("b");`)).length, 1);
  assert.equal(mask('a /* b\n/* c */ */ d "e\nf" g').replace(/ +/g, ' '), 'a \n d \n g');
});

const collected = paths => ({
  sources: Object.fromEntries(Object.values(paths).map(path => [path, { path, code: `// ${path}` }])),
  examples: Object.fromEntries(Object.entries(paths).map(([key, path]) => [key, { rust: { Example: path } }])),
});

test('an example is finished when its code is a whole file', () => {
  const own = 'examples/shadcn-parity/src/viewer_code_block/in_card.rs';
  const found = collected({
    'tabs': 'examples/shadcn-parity/src/viewer.rs',
    'code-block/in-card': own,
    // Another page that shows the same file.
    'direction/card': own,
    'bubble/demo': 'examples/shadcn-parity/src/viewer_bubble.rs',
  });
  assert.deepEqual(unfinishedKeys(found), ['bubble/demo', 'tabs']);
  assert.deepEqual(finishedExamples(found), [{
    key: 'code-block/in-card', path: own, component: 'code_block', name: 'in_card', module: 'code_block_in_card', code: `// ${own}`,
  }]);
});

test('the list: too long, too short, unsorted or not a list', () => {
  const keys = ['a/b', 'c'];
  assert.deepEqual(listFaults(listText(keys), keys), []);
  assert.deepEqual(listFaults(listText(['a/b', 'c', 'd']), keys), [`too much in ${LIST}: d`]);
  assert.deepEqual(listFaults(listText(['c']), keys), [`missing from ${LIST}: a/b`]);
  for (const text of [listText(['c', 'a/b']), listText(['a/b', 'c', 'c']), '["a/b","c"]\n']) {
    assert.match(listFaults(text, keys).join(), /not sorted with one key a line/);
  }
  for (const text of ['', '{}', '[1]']) assert.match(listFaults(text, keys).join(), /cannot be read/);
});

test('a finished file is the one that the viewer runs', () => {
  const found = { key: 'bubble/demo', component: 'bubble', name: 'demo', path: 'viewer_bubble/demo.rs' };
  const viewer = `mod demo;
mod group;
use demo::demo;
use group::group;
fn demo_two() {}
fn examples() -> View {
    Rows::new("").sample("demo", demo()).sample("group", group()).finish()
}`;
  const run = (from, to) => {
    assert.ok(viewer.includes(from));
    return runFaults(found, viewer.replace(from, to)).join();
  };
  assert.deepEqual(runFaults(found, viewer), []);
  assert.equal(run('use demo::demo;', 'pub(super) use demo::demo;'), '');
  assert.match(run('mod demo;', '// mod demo;'), /has no `mod demo;`/);
  assert.match(run('fn demo_two() {}', 'fn demo() -> View {}'), /defines its own `fn demo`/);
  assert.match(run('use demo::demo;', 'use group::demo;'), /has no `use demo::demo;`/);
  // Two rows with their calls swapped: each shows a file that it does not run.
  const swapped = viewer.replace('"demo", demo()', '"demo", group()').replace('"group", group()', '"group", demo()');
  assert.match(runFaults(found, swapped).join(), /the row `demo` calls group, not `demo\(\)`/);
  assert.match(run('.sample("demo", demo())', '// .sample("demo", demo())\n'), /the row `demo` calls nothing/);
});

test('the list only shrinks', t => {
  const dir = mkdtempSync(join(tmpdir(), 'check-examples-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const git = (...args) => execFileSync('git', args, { cwd: dir, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] });
  const commit = () => {
    git('add', '-A');
    git('-c', 'user.name=test', '-c', 'user.email=test@example.invalid', '-c', 'commit.gpgsign=false', 'commit', '--allow-empty', '-qm', 'step');
    return git('rev-parse', 'HEAD').trim();
  };
  const write = text => {
    mkdirSync(dirname(join(dir, LIST)), { recursive: true });
    writeFileSync(join(dir, LIST), text);
  };
  git('init', '-q');
  const before = commit();
  write(listText(['a', 'b']));
  assert.deepEqual(growthSince(before, dir), { first: true, added: [] });
  const base = commit();
  assert.deepEqual(growthSince(base, dir), { first: false, added: [] });
  write(listText(['a']));
  assert.deepEqual(growthSince(base, dir), { first: false, added: [] });
  write(listText(['a', 'c']));
  assert.deepEqual(growthSince(base, dir), { first: false, added: ['c'] });

  for (const ref of ['nowhere', '', '0'.repeat(40), '--all']) assert.throws(() => growthSince(ref, dir), /cannot resolve/, ref);
  write('not a list');
  const broken = commit();
  write(listText(['a']));
  assert.throws(() => growthSince(broken, dir), /cannot read .* of /);
});

test('the generated crate', () => {
  assert.equal(manifest('/a "b"/crates/mikui'), `[package]
name = "example-check"
version = "0.0.0"
edition = "2021"
publish = false

[dependencies]
mikui = { path = "/a \\"b\\"/crates/mikui" }

[workspace]
`);
  assert.equal(library(['bubble_group', 'bubble_demo']), '#![deny(unused_imports)]\n\npub mod bubble_demo;\npub mod bubble_group;\n');
});

test('the generated crate takes only versions of the root', () => {
  const lock = (...packages) => `version = 4\n${packages.map(([name, version]) => `\n[[package]]\nname = "${name}"\nversion = "${version}"\n`).join('')}`;
  const ours = lock(['serde', '1.0.0'], ['mikui', '0.10.0']);
  assert.deepEqual(otherVersions(ours, lock(['example-check', '0.0.0'], ['mikui', '0.10.0'])), []);
  assert.deepEqual(otherVersions(ours, lock(['serde', '1.0.1'])), ['serde 1.0.1']);
});

test('a message of cargo names its example', () => {
  const examples = [{ module: 'bubble_demo' }, { module: 'bubble_group' }];
  assert.deepEqual(examplesIn(' --> src/bubble_group.rs:3:5', examples), [examples[1]]);
  assert.deepEqual(examplesIn('error: could not compile', examples), []);
});

test('the list of the repository is right', () => {
  const run = spawnSync(process.execPath, [join(root, 'scripts/check-examples.mjs'), 'list'], { encoding: 'utf8' });
  assert.equal(run.status, 0, run.stderr);
});
