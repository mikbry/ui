// #1435: the examples of the parity viewer that a reader can copy. An example is
// finished when its code is a whole file, `viewer_<component>/<name>.rs`.
//
//   node scripts/check-examples.mjs list [--write]
//   node scripts/check-examples.mjs growth --base <git ref>
//   node scripts/check-examples.mjs compile
//
// `list`: unfinished-examples.json names every example that is not finished.
// `growth`: that list has no key that the list of the base commit does not have.
// `compile`: each finished example, as the Copy button gives it, follows the
// source rules and compiles with `mikui` as its only dependency.
import { execFileSync, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { parseArgs } from 'node:util';
import { collectSources } from '../examples/shadcn-parity/build-viewer-sources.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const SOURCES = 'examples/shadcn-parity/src/';
export const LIST = 'examples/shadcn-parity/unfinished-examples.json';
// The end of each rule message. The page is named and not read, so its path is
// not a literal of its own.
const SEE_RULES = '(see examples/shadcn-parity/WRITING-EXAMPLES.md).';
const PACKAGE = 'example-check';

// ---- which examples are finished ----

const OWN_FILE = new RegExp(`^${SOURCES}viewer_(\\w+)/(\\w+)\\.rs$`);

/** The file of an example, if its code is a whole file. */
function ownFile({ examples, sources }, key) {
  const path = sources[examples[key].rust?.Example]?.path;
  return path && OWN_FILE.test(path) ? path : undefined;
}

export function unfinishedKeys(collected) {
  return Object.keys(collected.examples).filter(key => !ownFile(collected, key)).sort();
}

/** One entry for each file, though two pages can show the same one. */
export function finishedExamples(collected) {
  const found = new Map();
  for (const key of Object.keys(collected.examples)) {
    const path = ownFile(collected, key);
    if (!path || found.has(path)) continue;
    const [, component, name] = OWN_FILE.exec(path);
    const { code } = collected.sources[collected.examples[key].rust.Example];
    found.set(path, { key, path, component, name, module: `${component}_${name}`, code });
  }
  return [...found.values()];
}

// ---- reading Rust ----

const HIDDEN = /\/\/[^\n]*|\/\*|(?<!\w)[bc]?r(#*)"[\s\S]*?"\1|(?<!\w)[bc]?"(?:\\[\s\S]|[^"\\])*"|(?<!\w)b?'(?:\\[^\n]+?|[^'\\\n])'/gu;

/** `text` with its comments and literals blanked. The lines stay. */
export function mask(text) {
  const pattern = new RegExp(HIDDEN);
  let out = '', from = 0, match;
  while ((match = pattern.exec(text))) {
    let end = pattern.lastIndex;
    if (match[0] === '/*') {
      // Block comments nest.
      const ends = /\/\*|\*\//g;
      ends.lastIndex = end;
      let depth = 1, found;
      while (depth && (found = ends.exec(text))) depth += found[0] === '/*' ? 1 : -1;
      end = depth ? text.length : ends.lastIndex;
    }
    out += text.slice(from, match.index) + text.slice(match.index, end).replace(/[^\n]/g, ' ');
    from = pattern.lastIndex = end;
  }
  return out + text.slice(from);
}

// ---- the source rules ----

function useFault(tree) {
  if (tree.includes('*')) return 'no glob in a `use`';
  if (/\bas\b/.test(tree)) return 'no `as` in a `use`';
  if (/^std::[\w:{},\s]+$/.test(tree)) return undefined;
  if (/^mikui::(\w+|\{\s*\w+(\s*,\s*\w+)*\s*,?\s*\})$/.test(tree) && !/\bself\b/.test(tree)) return undefined;
  if (tree.startsWith('mikui::')) return 'no path deeper than one name below `mikui`';
  return 'a `use` is of `mikui` or of `std`';
}

const FORBIDDEN = [
  [/\bmacro_rules\s*!/, 'no `macro_rules!`'],
  [/\bsuper\s*::/, 'no `super::`'],
  [/\bcrate\s*::/, 'no `crate::`'],
  [/\bself\s*::/, 'no `self::`'],
  [/\binclude\s*!/, 'no `include!`'],
  [/\binclude_str\s*!/, 'no `include_str!`'],
  [/#\s*!?\s*\[\s*allow\b/, 'no `#[allow`'],
];

/** The faults of one finished example, each with its file and its rule. */
export function sourceFaults({ path, name, code }) {
  const rules = [];
  const text = mask(code);
  if (!/^use\s/.test(code)) rules.push('the file starts with `use`');
  const leading = /\s*use\s+([^;]*);/y;
  let after = 0, found;
  while ((found = leading.exec(text))) {
    after = leading.lastIndex;
    const fault = useFault(found[1].trim());
    if (fault) rules.push(fault);
  }
  // `use<..>` in a return type is not an import.
  if (/\buse\b(?!\s*<)/.test(text.slice(after))) rules.push('no `use` after the first item or inside a function');
  rules.push(...FORBIDDEN.filter(([pattern]) => pattern.test(text)).map(([, rule]) => rule));
  if (!new RegExp(`\\bpub\\s+fn\\s+${name}\\s*\\(`).test(text)) rules.push(`it defines \`pub fn ${name}(\``);
  return [...new Set(rules)].map(rule => `${path}: rule: ${rule} ${SEE_RULES}`);
}

// ---- the list ----

export const listText = keys => JSON.stringify(keys, null, 2) + '\n';

function parseList(text) {
  const keys = JSON.parse(text);
  if (!Array.isArray(keys) || !keys.every(key => typeof key === 'string')) throw new Error('not a list of keys');
  return keys;
}

/** What is wrong with the text of the list, when `expected` are the unfinished keys. */
export function listFaults(text, expected) {
  let keys;
  try { keys = parseList(text); }
  catch (error) { return [`${LIST} cannot be read: ${error.message}`]; }
  const has = new Set(keys), wanted = new Set(expected);
  const faults = [
    ...expected.filter(key => !has.has(key)).map(key => `missing from ${LIST}: ${key}`),
    ...[...has].filter(key => !wanted.has(key)).map(key => `too much in ${LIST}: ${key}`),
  ];
  if (!faults.length && text !== listText(expected)) faults.push(`${LIST} is not sorted with one key a line, each once`);
  return faults;
}

/** A finished file must be the code that the viewer runs. */
export function runFaults({ key, component, name, path }, viewer) {
  const text = mask(viewer);
  const id = key.slice(key.indexOf('/') + 1);
  const file = `${SOURCES}viewer_${component}.rs`;
  const faults = [];
  if (!new RegExp(`\\bmod\\s+${name}\\s*;`).test(text)) faults.push(`${file} has no \`mod ${name};\`, so ${path} is not what runs`);
  if (new RegExp(`\\bfn\\s+${name}\\s*[(<]`).test(text)) faults.push(`${file} defines its own \`fn ${name}\`, so ${path} is not what runs`);
  if (!new RegExp(`\\buse\\s+${name}\\s*::\\s*${name}\\s*;`).test(text)) faults.push(`${file} has no \`use ${name}::${name};\`, so ${path} is not what runs`);
  // The id is a literal, which `text` has blanked: take the calls that `text` has too.
  const calls = [...viewer.matchAll(/\.sample\(\s*"([\w-]+)",\s*(\w+)\(/g)].filter(call => text.startsWith('.sample(', call.index));
  const called = calls.filter(call => call[1] === id).map(call => call[2]);
  if (called.join() !== name) faults.push(`${file}: the row \`${id}\` calls ${called.join(', ') || 'nothing'}, not \`${name}()\`, so ${path} is not what runs`);
  return faults;
}

function list(write) {
  const collected = collectSources();
  const expected = unfinishedKeys(collected);
  if (write) writeFileSync(join(root, LIST), listText(expected));
  const file = join(root, LIST);
  const faults = [
    ...(existsSync(file) ? listFaults(readFileSync(file, 'utf8'), expected) : [`${LIST} is not there; run \`list --write\``]),
    ...finishedExamples(collected).flatMap(example =>
      runFaults(example, readFileSync(join(root, SOURCES, `viewer_${example.component}.rs`), 'utf8'))),
  ];
  for (const fault of faults) console.error(fault);
  if (!faults.length) {
    console.log(`${expected.length} of ${Object.keys(collected.examples).length} examples are unfinished, as ${LIST} says`);
  }
  return !faults.length;
}

// ---- the list only shrinks ----

/** The list of `ref` against the one in `dir`; only a commit without the file is a first list. */
export function growthSince(ref, dir = root) {
  const git = (...args) => execFileSync('git', args, { cwd: dir, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'], maxBuffer: 64 * 1024 * 1024 });
  let commit;
  try { commit = git('rev-parse', '--verify', '--quiet', '--end-of-options', `${ref}^{commit}`).trim(); }
  catch { throw new Error(`cannot resolve ${ref || '(empty)'} to a commit`); }
  const current = parseList(readFileSync(join(dir, LIST), 'utf8'));
  if (!git('ls-tree', commit, '--', LIST).trim()) return { first: true, added: [] };
  let base;
  try { base = new Set(parseList(git('show', `${commit}:./${LIST}`))); }
  catch (error) { throw new Error(`cannot read ${LIST} of ${ref}: ${error.message}`); }
  return { first: false, added: current.filter(key => !base.has(key)) };
}

function growth(ref) {
  if (ref === undefined) throw new Error('growth needs --base <git ref>');
  const { first, added } = growthSince(ref);
  if (first) console.log(`there is no ${LIST} at ${ref}: this is the first list`);
  for (const key of added) console.error(`new in ${LIST}: ${key}. An example that is added has a file of its own.`);
  if (!first && !added.length) console.log(`no key is new since ${ref}`);
  return !added.length;
}

// ---- compile ----

export function manifest(mikui) {
  return `[package]
name = "${PACKAGE}"
version = "0.0.0"
edition = "2021"
publish = false

[dependencies]
mikui = { path = ${JSON.stringify(mikui)} }

[workspace]
`;
}

export function library(modules) {
  return `#![deny(unused_imports)]\n\n${[...modules].sort().map(name => `pub mod ${name};\n`).join('')}`;
}

/** The packages of a lockfile, one string each with name, version and source. */
function locked(text) {
  const field = (block, name) => new RegExp(`^${name} = "(.*)"$`, 'm').exec(block)?.[1] ?? '';
  return text.split(/^\[\[package\]\]$/m).slice(1)
    .map(block => `${field(block, 'name')} ${field(block, 'version')} ${field(block, 'source')}`.trim());
}

/** The packages of `lock` that the lock of the root does not have. */
export function otherVersions(rootLock, lock) {
  const known = new Set(locked(rootLock));
  return locked(lock).filter(entry => !known.has(entry) && entry.split(' ')[0] !== PACKAGE);
}

/** The examples whose module a message of cargo names. */
export function examplesIn(output, examples) {
  return examples.filter(example => new RegExp(`\\bsrc[/\\\\]${example.module}\\.rs\\b`).test(output));
}

function compile() {
  const examples = finishedExamples(collectSources());
  if (!examples.length) throw new Error('there is no finished example to compile');
  const faults = examples.flatMap(sourceFaults);
  for (const fault of faults) console.error(fault);
  if (faults.length) return false;

  const target = resolve(root, process.env.CARGO_TARGET_DIR || 'target');
  const crate = join(target, PACKAGE);
  const source = join(crate, 'src');
  rmSync(source, { recursive: true, force: true });
  mkdirSync(source, { recursive: true });
  writeFileSync(join(crate, 'Cargo.toml'), manifest(join(root, 'crates', 'mikui')));
  writeFileSync(join(source, 'lib.rs'), library(examples.map(example => example.module)));
  for (const { module, code } of examples) writeFileSync(join(source, `${module}.rs`), code);
  const rootLock = readFileSync(join(root, 'Cargo.lock'), 'utf8');
  writeFileSync(join(crate, 'Cargo.lock'), rootLock);

  // Not `--locked`: the new package changes the lock. It is compared below.
  // From the root, for its toolchain; with its target directory and profile.
  const cargo = spawnSync('cargo', ['check', '--offline', '--color', 'never', '--manifest-path', join(crate, 'Cargo.toml'), '--target-dir', target],
    { cwd: root, encoding: 'utf8', maxBuffer: 256 * 1024 * 1024 });
  if (cargo.error) throw cargo.error;
  const output = cargo.stdout + cargo.stderr;
  process.stdout.write(output);
  if (cargo.status !== 0) {
    const named = examplesIn(output, examples);
    for (const { key, path } of named.length ? named : examples) console.error(`cargo check failed: ${key}, ${path}`);
    return false;
  }
  const other = otherVersions(rootLock, readFileSync(join(crate, 'Cargo.lock'), 'utf8'));
  for (const entry of other) console.error(`not in the Cargo.lock of the root: ${entry}`);
  if (other.length) return false;
  const crates = output.match(/^\s*(Compiling|Checking) /gm)?.length ?? 0;
  console.log(`${examples.length} finished examples compile as they are copied; cargo compiled or checked ${crates} crates`);
  return true;
}

// ---- the command line ----

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    const [command, ...args] = process.argv.slice(2);
    const commands = {
      list: [{ write: { type: 'boolean' } }, values => list(values.write)],
      growth: [{ base: { type: 'string' } }, values => growth(values.base)],
      compile: [{}, () => compile()],
    };
    if (!Object.hasOwn(commands, command)) throw new Error('usage: check-examples.mjs list [--write] | growth --base <git ref> | compile');
    const [options, run] = commands[command];
    if (!run(parseArgs({ args, options }).values)) process.exitCode = 1;
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
