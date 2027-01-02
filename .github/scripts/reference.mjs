// Decides from the changed files what `shadcn-parity-reference` has to do:
//   all            everything
//   none           nothing
//   |tool|         the steps of the measuring tool, and no spec measured twice
//   |tool|a/b|c/d| the same, and these specs
// Every value but `none` runs the steps of the tool.
//
//   REFERENCE=<value> node reference.mjs wants <system>/<name>
// prints `yes` and exits 0, or prints `no` and exits 1. A wrong call exits 2. A
// script that does not load exits 1 too, and prints nothing: leave a spec out
// only when the answer is `no`.
//
// The value is read from the environment: it is made of file names of a pull
// request, and text put into the command of a step is run by the shell.
//
// Every doubt answers with more CI: that is safe, less is not.
import { existsSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { covers } from './changes.mjs';

const root = fileURLToPath(new URL('../../', import.meta.url));

const parity = 'examples/shadcn-parity/';
const measured = `${parity}measured/`;

// What the measuring reads, or what has to work for it to start. The entries
// read as those of `EXCEPTIONS` in `changes.mjs`.
// Not here: what builds our own components and styles (the wasm packages and
// `dist/shadcn.css`). The page server only needs these files to exist, and their
// sources change in most pull requests.
export const ALL = [
  // The tool, what it imports, and the watcher that the browser start runs.
  `${measured}measure.mjs`,
  `${measured}lengths.mjs`,
  `${parity}checks.mjs`,
  `${parity}measure-input-text.mjs`,
  `${parity}start-browser.mjs`,
  `${parity}browser-watcher.mjs`,
  `${measured}*/system.json`,
  // The reference page and what it loads. The rows of the viewer are below, in
  // `ROWS`.
  `${parity}viewer-reference/`,
  `${parity}viewer-pane.mjs`,
  `${parity}tokens.css`,
  `${parity}fonts/`,
  `${parity}images/`,
  `${parity}assets/`,
  `${parity}reference-digests.json`,
  // The build, and the packages it installs.
  `${parity}build.sh`,
  `${parity}reference/package.json`,
  `${parity}reference/package-lock.json`,
  'examples/web-showcase/package.json',
  'examples/web-showcase/package-lock.json',
  // The job, its setup, and this decision.
  `${parity}block-reference-hosts.sh`,
  `${parity}webgpu-warm-up.mjs`,
  '.github/chrome-version',
  '.github/workflows/ci.yml',
  '.github/actions/parity-setup/',
  '.github/actions/chrome/',
  '.github/scripts/changes.mjs',
  '.github/scripts/reference.mjs',
];

// Bundled into the reference page.
const ROWS = new RegExp(`^${parity}viewer-[a-z0-9-]+-rows\\.json$`);

// What only the tests of the tool read. `generate.test.mjs` reads every script
// of the measured folder, so the comparisons of our renderers are here too.
export const TOOL = [
  ...['generate', 'shapes', 'positions', 'content', 'style', 'verify', 'verify-canvas', 'verify-panel',
    'verify-panel-canvas', 'verify-positions', 'generate.test', 'measure.test', 'stylesheet.test']
    .map(name => `${measured}${name}.mjs`),
  `${parity}tabs-cells.mjs`,
  `${parity}canvas-paint.mjs`,
  `${parity}viewer-results.mjs`,
  `${parity}viewer-controls.mjs`,
  `${parity}viewer-source.mjs`,
  // The invented system of `measure.test.mjs`. Its page is pinned and served,
  // and is not here: it stays `all`.
  `${measured}fixture/acme/`,
  'crates/web/styles.css',
  'crates/style/src/measured/',
];

// Read by no step of the job.
export const NONE = [`${measured}card-cells.test.mjs`];

const NAME = /^[a-z0-9-]+$/;
// A spec, its stored data, or the inputs of its positions.
const DATA = new RegExp(`^${measured}([^/]+)/([^/]+?)(\\.spec\\.json|\\.cases\\.json|\\.json)$`);
// Stored data that has no spec of its own.
const WITHOUT_SPEC = /(-positions|-motion)$|^(input-text|verify-seconds)$/;

// `tool`, a spec as `system/name`, `all`, or nothing.
function effect(path, changed, exists) {
  if (ROWS.test(path) || ALL.some(entry => covers(entry, path))) return 'all';
  if (TOOL.some(entry => covers(entry, path))) return 'tool';
  if (NONE.includes(path)) return undefined;
  if (!path.startsWith(measured)) return undefined;

  const [, system, name, ending] = DATA.exec(path) ?? [];
  // A system that is not there: the folder is no system, or this is not the
  // checkout of the changed files.
  if (!NAME.test(system ?? '') || !NAME.test(name) || !exists(`${measured}${system}/system.json`)) return 'all';
  const spec = `${measured}${system}/${name}.spec.json`;
  if (exists(spec)) return `${system}/${name}`;
  // A spec that was deleted, with or without its data.
  if (changed.includes(spec)) return 'tool';
  return ending === '.cases.json' || WITHOUT_SPEC.test(name) ? 'tool' : 'all';
}

// For the log: a file name with a line break must not look like a command of
// the runner.
const listed = paths => `${paths.slice(0, 10).map(path => JSON.stringify(path)).join(', ')}${paths.length > 10 ? ', ...' : ''}`;

export function decideReference(paths, { cwd = root, exists = path => existsSync(join(cwd, path)) } = {}) {
  if (!paths?.length) return { reference: 'all', why: 'the list of changed files is empty or unknown' };
  const effects = paths.map(path => [path, effect(path, paths, exists)]);
  const all = effects.filter(([, found]) => found === 'all').map(([path]) => path);
  if (all.length) return { reference: 'all', why: `the measuring can read: ${listed(all)}` };

  const read = effects.filter(([, found]) => found);
  if (!read.length) return { reference: 'none', why: 'no changed file is read by the measuring or its tests' };
  const specs = [...new Set(read.map(([, found]) => found).filter(found => found !== 'tool'))].sort();
  return {
    reference: `|${['tool', ...specs].join('|')}|`,
    why: `read by the tests of the tool or by these specs only: ${listed(read.map(([path]) => path))}`,
  };
}

// A value that cannot be read is a doubt, and the spec is measured.
export function wants(reference, spec) {
  if (reference === 'none') return false;
  if (!/^\|tool\|([a-z0-9-]+\/[a-z0-9-]+\|)*$/.test(reference ?? '')) return true;
  return reference.includes(`|${spec}|`);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [command, spec, ...rest] = process.argv.slice(2);
  if (command !== 'wants' || !/^[a-z0-9-]+\/[a-z0-9-]+$/.test(spec ?? '') || rest.length) {
    console.error('usage: REFERENCE=<value> node reference.mjs wants <system>/<name>');
    process.exitCode = 2;
  } else {
    const answer = wants(process.env.REFERENCE, spec);
    console.log(answer ? 'yes' : 'no');
    process.exitCode = answer ? 0 : 1;
  }
}
