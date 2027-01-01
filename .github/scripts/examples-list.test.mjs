// The rules of `examples-list.mjs` on made-up lists, sources and packages, and
// on the committed list.
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { after, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { checkList, fileOf, formFaults, LIST, listedFiles, listFaults, packedFaults, parseList, readList, sourceFaults } from './examples-list.mjs';

const one = (faults, pattern) => {
  assert.equal(faults.length, 1, faults.join('\n'));
  assert.match(faults[0], pattern);
};

const folder = mkdtempSync(join(tmpdir(), 'examples-list-'));
after(() => rmSync(folder, { recursive: true, force: true }));
for (const file of ['examples/a.rs', 'examples/b.rs', 'other/c.rs']) {
  mkdirSync(join(folder, file, '..'), { recursive: true });
  writeFileSync(join(folder, file), 'fn main() {}\n');
}
const example = (name, file = `examples/${name}.rs`, more = {}) =>
  ({ name, kind: ['example'], src_path: join(folder, file), ...more });
const targets = [example('a'), example('b'), example('c', 'other/c.rs'), example('gone'),
  example('needs', 'examples/a.rs', { 'required-features': ['extra'] }), { name: 'bin', kind: ['bin'], src_path: join(folder, 'examples/b.rs') }];
const crate = { folder, targets, features: { default: ['on'], on: [], extra: [] } };

const entry = (name, more = '') => `[[example]]\nname = "${name}"\ndescription = "A program."\n${more}`;
const listOf = (...entries) => `format = 1\n\n${entries.join('\n')}`;
const faults = (text, facts = crate) => listFaults(parseList(text), facts);

test('a list that is right, with comments, blank lines and CRLF', () => {
  const text = `# The list.\n\n${listOf(entry('a'), `  [[example]]  # c\nname="c" # c\npath = "other/c.rs"\n\tdescription = "One # is no comment."\n`)}`;
  for (const written of [text, text.replaceAll('\n', '\r\n')]) {
    const list = parseList(written);
    assert.deepEqual(listFaults(list, crate), []);
    assert.deepEqual(list.examples[1], { name: 'c', path: 'other/c.rs', description: 'One # is no comment.' });
    assert.deepEqual(listedFiles(list), [LIST, 'examples/a.rs', 'other/c.rs']);
  }
});

test('what the reader does not understand is a fault', () => {
  for (const line of [
    'description = "a \\"b\\""', "description = 'a'", 'description = """a"""', 'description = "a" b', 'description =', '[example]',
    '[[other]]', '"name" = "a"', 'name.x = "a"', 'format = 01', 'tags = ["a"]', '\u00a0', 'x\u2028',
  ]) {
    assert.ok(parseList(`format = 1\n${line}\n`).faults.length, JSON.stringify(line));
  }
  for (const text of ['# a\rformat = 2\n', 'format = 1 # \u0000\n', 'format = 1\r', 'format = 1\r\r\n']) {
    one(parseList(text).faults, /line 1: has a control character/);
  }
});

test('the format is there and is 1', () => {
  one(faults(entry('a')), /has no `format = 1`/);
  for (const format of ['2', '"1"']) one(faults(`format = ${format}\n${entry('a')}`), /has the format .*, not 1/);
});

test('each key is known and given once', () => {
  one(faults(listOf(entry('a', 'title = "x"\n'))), /unknown key title/);
  one(faults(`other = "x"\n${listOf(entry('a'))}`), /unknown key other/);
  // After a header, `format` is a key of the example.
  one(faults(listOf(entry('a', 'format = 1\n'))), /unknown key format/);
  one(faults(listOf(entry('a', 'constructor = "x"\n'))), /unknown key constructor/);
  one(faults(`format = 1\n${listOf(entry('a'))}`), /the key format is given twice/);
  one(faults(listOf(entry('a', 'name = "b"\n'))), /the key name is given twice/);
});

test('each example has a name and a description', () => {
  one(faults(listOf('[[example]]\ndescription = "x"\n')), /^example 1: has no name/);
  one(faults(listOf('[[example]]\nname = "a"\n')), /^a: has no description/);
  for (const description of ['""', '" \t "', '1']) {
    one(faults(listOf(`[[example]]\nname = "a"\ndescription = ${description}\n`)), /^a: the description is empty or no string/);
  }
});

test('a name is good and used once', () => {
  for (const name of ['a b', 'a.rs', '../a', 'é', '']) one(faults(listOf(entry(name))), /has other than letters, digits/);
  one(faults(listOf(entry('a'), entry('a'))), /^a: the name is used twice/);
});

test('the list is not empty', () => {
  one(faults('format = 1\n'), /lists no example/);
});

test('the file is there', () => {
  one(faults(listOf(entry('gone'))), /^gone: the file examples\/gone\.rs is missing/);
});

test('a path stays inside the crate', () => {
  for (const path of ['/a.rs', 'C:/a.rs', '../a.rs', 'examples/../../a.rs']) {
    one(faults(listOf(entry('a', `path = "${path}"\n`))), /is absolute or leaves the crate/);
  }
  one(faults(listOf(entry('a', 'path = 1\n'))), /the path is no string/);
});

test('a name and its path are those of an example of Cargo', () => {
  for (const name of ['bin', 'unknown']) {
    one(faults(listOf(entry(name, 'path = "examples/b.rs"\n'))), /is no example of Cargo/);
  }
  one(faults(listOf(entry('a', 'path = "examples/b.rs"\n'))), /^a: examples\/b\.rs is not the file of this example/);
  assert.deepEqual(faults(listOf(entry('a', 'path = "./examples/a.rs"\n'))), []);
});

test('the default features bring what an example needs', () => {
  const list = listOf(entry('needs', 'path = "examples/a.rs"\n'));
  one(faults(list), /^needs: needs the features extra/);
  for (const features of [{ default: ['on'], on: ['extra'] }, { default: ['extra/x'] }]) {
    assert.deepEqual(faults(list, { ...crate, features }), []);
  }
  one(faults(list, { ...crate, features: { default: ['extra?/x'] } }), /needs the features extra/);
});

test('a program that is complete by itself', () => {
  assert.deepEqual(sourceFaults(`//! mod a; include!("x")
    /* /* mod a; */ #[path = "x"] */
    use mikui::prelude::*;
    fn f<'a>(x: &'a str) -> char { let r#mod = 1; if x != "" {} '"' }
    const A: &str = r#"include_str!("x") " mod a;"#;
    const B: &[u8] = b"\\" include_bytes!";
    const C: [char; 3] = ['{', '\\'', '\\u{7d}'];
    pub fn main() {}
  `), []);
});

test('each fault of a program', () => {
  const program = text => sourceFaults(`${text}\nfn main() {}\n`);
  for (const text of ['', 'fn mainly() {}', 'mod_a! { fn main() {} }', 'impl A { fn main() {} }', '// fn main() {}', 'const A: &str = "fn main";']) {
    one(sourceFaults(text), /has no `fn main` of its own/);
  }
  for (const macro of ['include', 'include_str', 'include_bytes']) {
    one(program(`const A: &str = ${macro} ! ("x");`), new RegExp(`uses \`${macro}!\``));
  }
  for (const text of ['mod a;', 'pub mod a {}', '#[cfg(test)]mod tests {}', "const A: char = '\"'; mod a; // \""]) {
    one(program(text), /has a `mod` item/);
  }
  one(program('# [ path = "x.rs" ]\nuse a;'), /uses `#\[path`/);
});

test('the package holds the list and its files below `examples/`', () => {
  const listed = listedFiles(parseList(listOf(entry('a'), entry('c', 'path = "other/c.rs"\n'))));
  assert.deepEqual(packedFaults(['src/lib.rs', ...listed], listed), []);
  for (const file of listed) {
    one(packedFaults(listed.filter(path => path !== file), listed), new RegExp(`has no ${file.replaceAll('.', '\\.')}`));
  }
  one(packedFaults([...listed, 'examples/b.rs'], listed), /^packs examples\/b\.rs, which examples\/examples\.toml does not list/);
});

test('the list of a crate is checked with its programs', () => {
  const member = { manifest_path: join(folder, 'Cargo.toml'), targets, features: {} };
  one(checkList(member).faults, /examples\/examples\.toml is missing/);
  writeFileSync(join(folder, LIST), listOf(entry('b'), entry('gone')));
  writeFileSync(join(folder, 'examples/b.rs'), 'mod a;\nfn main() {}\n');
  const { listed, faults } = checkList(member);
  assert.deepEqual(listed, [LIST, 'examples/b.rs', 'examples/gone.rs']);
  assert.deepEqual(faults, [`${LIST}: gone: the file examples/gone.rs is missing`, 'examples/b.rs: has a `mod` item']);
});

const mikui = fileURLToPath(new URL('../../crates/mikui', import.meta.url));

test('the committed list passes', () => {
  const list = readList(mikui);
  assert.deepEqual(formFaults(list), []);
  assert.deepEqual(list.examples.map(({ name }) => name), ['hello', 'counter', 'live_table', 'text_input', 'user']);
  // Without cargo: every listed example has the file that Cargo finds by itself.
  const own = {
    folder: mikui,
    targets: list.examples.map(listed => ({ name: listed.name, kind: ['example'], src_path: join(mikui, fileOf(listed)) })),
    features: {},
  };
  assert.deepEqual(listFaults(list, own), []);
});
