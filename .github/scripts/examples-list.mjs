// The list of complete examples in the `mikui` package, `examples/examples.toml`,
// and what holds it right. `packages.mjs` and `check-outside-project.mjs` use it.
import { existsSync, readFileSync, statSync } from 'node:fs';
import { dirname, join, posix, resolve } from 'node:path';

export const LIST = 'examples/examples.toml';
const NAME = /^[A-Za-z0-9_-]+$/;
// TOML allows no control character but the tab. The last one stands for bytes
// that are not UTF-8.
const CONTROL = /[\u0000-\u0008\u000a-\u001f\u007f\ufffd]/;
const BLANK = /^[ \t]*(?:#[^]*)?$/;
const HEADER = /^[ \t]*\[\[example\]\][ \t]*(?:#[^]*)?$/;
// A string has no escape, so that it means here what it means in TOML.
const PAIR = /^[ \t]*([A-Za-z0-9_-]+)[ \t]*=[ \t]*(?:"([^"\\]*)"|(0|[1-9][0-9]*))[ \t]*(?:#[^]*)?$/;

/**
 * Reads the format of the list, and nothing else of TOML:
 * `{ format, examples, faults }`. What it does not understand is a fault.
 */
export function parseList(text) {
  const faults = [], examples = [], top = new Map();
  let table = top;
  const lines = text.split('\n');
  lines.forEach((raw, index) => {
    // A CR belongs to a line end only before a LF.
    const line = index < lines.length - 1 ? raw.replace(/\r$/, '') : raw;
    const fault = what => faults.push(`line ${index + 1}: ${what}`);
    if (CONTROL.test(line)) return fault('has a control character or is not UTF-8');
    if (BLANK.test(line)) return;
    if (HEADER.test(line)) return void examples.push(table = new Map());
    const pair = PAIR.exec(line);
    if (!pair) return fault(`is not understood: ${JSON.stringify(line)}`);
    const [, key, string, number] = pair;
    const known = table === top ? ['format'] : ['name', 'path', 'description'];
    if (!known.includes(key)) return fault(`unknown key ${key}`);
    if (table.has(key)) return fault(`the key ${key} is given twice`);
    table.set(key, string ?? Number(number));
  });
  return { format: top.get('format'), examples: examples.map(entry => Object.fromEntries(entry)), faults };
}

/** The file of an example, from the folder of Cargo.toml, if it says one. */
export function fileOf({ name, path }) {
  if (typeof path === 'string') return posix.normalize(path);
  return typeof name === 'string' ? `examples/${name}.rs` : undefined;
}

const leaves = path => /^([\\/]|[A-Za-z]:)/.test(path) || path.split(/[\\/]/).includes('..');

/** The faults of a parsed list that need no other file. */
export function formFaults({ format, examples, faults: read }) {
  const faults = [...read];
  if (format === undefined) faults.push('has no `format = 1`');
  else if (format !== 1) faults.push(`has the format ${JSON.stringify(format)}, not 1`);
  if (examples.length === 0) faults.push('lists no example');
  const names = new Set();
  examples.forEach(({ name, path, description }, index) => {
    const fault = what => faults.push(`${typeof name === 'string' ? name : `example ${index + 1}`}: ${what}`);
    if (name === undefined) fault('has no name');
    else if (typeof name !== 'string' || !NAME.test(name)) fault(`the name ${JSON.stringify(name)} has other than letters, digits, - and _`);
    else if (names.has(name)) fault('the name is used twice');
    names.add(name);
    if (description === undefined) fault('has no description');
    else if (typeof description !== 'string' || !description.trim()) fault('the description is empty or no string');
    if (path === undefined) return;
    if (typeof path !== 'string' || path.includes('\\')) fault('the path is no string with `/`');
    else if (leaves(path)) fault(`the path ${path} is absolute or leaves the crate`);
  });
  return faults;
}

// The features that the default ones bring.
function defaultFeatures(features) {
  const found = new Set();
  const add = name => {
    if (found.has(name)) return;
    found.add(name);
    (features[name] ?? []).forEach(add);
    // `a/b` also turns `a` on; `a?/b` does not.
    const [, dependency] = /^([^/?]+)\//.exec(name) ?? [];
    if (dependency) add(dependency);
  };
  add('default');
  return found;
}

/**
 * The faults of a list against the crate in `folder`: its files, and the
 * `targets` and `features` that `cargo metadata` gives for it.
 */
export function listFaults(list, { folder, targets, features }) {
  const faults = formFaults(list);
  const enabled = defaultFeatures(features);
  for (const example of list.examples) {
    const { name, path } = example;
    if (typeof name !== 'string' || !NAME.test(name)) continue;
    if (path !== undefined && (typeof path !== 'string' || path.includes('\\') || leaves(path))) continue;
    const file = fileOf(example);
    const fault = what => faults.push(`${name}: ${what}`);
    const exists = statSync(join(folder, file), { throwIfNoEntry: false })?.isFile();
    if (!exists) fault(`the file ${file} is missing`);
    const target = targets.find(entry => entry.kind.includes('example') && entry.name === name);
    if (!target) {
      fault('is no example of Cargo');
      continue;
    }
    if (exists && resolve(target.src_path) !== resolve(folder, file)) fault(`${file} is not the file of this example for Cargo`);
    const missing = (target['required-features'] ?? []).filter(feature => !enabled.has(feature));
    if (missing.length) fault(`needs the features ${missing.join(', ')}, which the default ones do not bring`);
  }
  return faults;
}

const CHARACTER = String.raw`'(?:\\(?:u\{[0-9a-fA-F_]*\}|x[0-9a-fA-F]{2}|[^])|[^\\'\n])'`;
// A line comment, the start of a block comment or of a raw string, a string and
// a character.
const HIDDEN = new RegExp(String.raw`\/\/[^\n]*|\/\*|(?<!\p{XID_Continue})[bc]?r(#*)"|"(?:\\[^]|[^"\\])*"?|${CHARACTER}`, 'gu');

// The Rust source with a space for each comment and literal.
function codeOf(source) {
  let code = '', from = 0;
  HIDDEN.lastIndex = 0;
  for (let found; (found = HIDDEN.exec(source));) {
    let end = HIDDEN.lastIndex;
    if (found[0] === '/*') {
      const marks = /\/\*|\*\//g;
      marks.lastIndex = end;
      let depth = 1;
      for (let mark; depth && (mark = marks.exec(source));) depth += mark[0] === '/*' ? 1 : -1;
      end = depth ? source.length : marks.lastIndex;
    } else if (found[1] !== undefined) {
      const close = `"${found[1]}`;
      const at = source.indexOf(close, end);
      end = at < 0 ? source.length : at + close.length;
    }
    code += `${source.slice(from, found.index)} `;
    from = HIDDEN.lastIndex = end;
  }
  return code + source.slice(from);
}

/** The faults of the source of one program, which must be complete by itself. */
export function sourceFaults(source) {
  const code = codeOf(source);
  const faults = [];
  let depth = 0, main = false;
  for (const [found] of code.matchAll(/[{}]|(?<![\p{XID_Continue}#])fn\s+main(?!\p{XID_Continue})/gu)) {
    if (found === '{') depth++;
    else if (found === '}') depth--;
    else main ||= depth === 0;
  }
  if (!main) faults.push('has no `fn main` of its own');
  for (const macro of ['include', 'include_str', 'include_bytes']) {
    if (new RegExp(String.raw`(?<!\p{XID_Continue})${macro}\s*!(?!=)`, 'u').test(code)) faults.push(`uses \`${macro}!\``);
  }
  if (/(?<!\p{XID_Continue}|r#)mod(?!\p{XID_Continue})/u.test(code)) faults.push('has a `mod` item');
  if (/#\s*!?\s*\[\s*path(?!\p{XID_Continue})/u.test(code)) faults.push('uses `#[path`');
  return faults;
}

/** What the package must hold for the list: the list and its files. */
export function listedFiles({ examples }) {
  return [LIST, ...examples.map(fileOf).filter(Boolean)];
}

/**
 * The faults of the packed files, `paths`: below `examples/` there is the list
 * and what it names, and each of these is there.
 */
export function packedFaults(paths, listed) {
  return [
    ...listed.filter(file => !paths.includes(file)).map(file => `the package has no ${file} (see \`include\` in Cargo.toml)`),
    ...paths.filter(path => path.startsWith('examples/') && !listed.includes(path))
      .map(path => `packs ${path}, which ${LIST} does not list`),
  ];
}

/** The list of the crate in `folder`, as `parseList` reads it. */
export function readList(folder) {
  return parseList(readFileSync(join(folder, LIST), 'utf8'));
}

/**
 * The list of a member of `cargo metadata`: `{ listed, faults }`, with the faults
 * of the list and of each program.
 */
export function checkList({ manifest_path, targets, features }) {
  const folder = dirname(manifest_path);
  if (!existsSync(join(folder, LIST))) return { listed: [LIST], faults: [`${LIST} is missing`] };
  const list = readList(folder);
  const faults = listFaults(list, { folder, targets, features }).map(fault => `${LIST}: ${fault}`);
  const listed = listedFiles(list);
  for (const file of new Set(listed.slice(1))) {
    const path = join(folder, file);
    if (leaves(file) || !statSync(path, { throwIfNoEntry: false })?.isFile()) continue;
    faults.push(...sourceFaults(readFileSync(path, 'utf8')).map(fault => `${file}: ${fault}`));
  }
  return { listed, faults };
}
