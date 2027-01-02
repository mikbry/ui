// Decides what a CI run has to do, logs why, and writes to $GITHUB_OUTPUT:
//   code, full-matrix, scripts, packages  `true` or `false`
//   tested     `|job|job|`: browser jobs that a push to `main` leaves out, as the
//              run of its pull request passed them on the same tree; or empty
//   reference  what `shadcn-parity-reference` has to do (`reference.mjs`)
// A push to `main` gets `true` for the first three; `packages` and `reference`
// follow its diff. A pull request leaves `tested` empty. Every other event (the
// night run, a run by hand) is the full state of `main`: all `true`, `tested`
// empty, `reference` `all`.
//
// Every doubt answers with more CI: that is safe, less is not.
import { execFileSync } from 'node:child_process';
import { appendFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';
// `reference.mjs` imports `covers` from here. The cycle is safe as long as these
// are not loaded with `await import`: the command line below would wait for
// itself.
import { decideReference } from './reference.mjs';
import { decideTested } from './tested.mjs';

// Files that look like documents and are inputs of a build, test or script.
// An entry that ends in `/` covers everything below that folder, and `*` stands
// for one folder or file name.
// `ci.test.mjs` fails when an embedded file, or a Markdown file named in a
// script or test, is missing here. It does not see a folder read through a
// computed path: add such a folder by hand.
export const EXCEPTIONS = [
  // Compiled into tests.
  'README.md',
  'docs/architecture/0026-state-views-and-async.md',
  'docs/reports/native-overlays-1357/README.md',
  'docs/reports/overlay-accessibility-1339/README.md',
  'examples/shadcn-parity/oracle/COVERAGE.md',
  // Read by tests and scripts at run time.
  'crates/*/README.md',
  'docs/public-names.md',
  'docs/reference-harness/',
  'docs/reports/checkbox-276/',
  'examples/shadcn-parity/reference/',
  'examples/shadcn-parity/VIEWER-TEXTS.md',
  'examples/shadcn-parity/VIEWER-COMPARISON.md',
  // Checked against digests by `check-reference.mjs`.
  'examples/shadcn-parity/fonts/',
  'examples/shadcn-parity/images/',
  'examples/shadcn-parity/viewer-reference/',
];

export function covers(entry, path) {
  if (entry.endsWith('/')) return path.startsWith(entry);
  const parts = entry.split('/'), names = path.split('/');
  return parts.length === names.length && parts.every((part, i) => part === '*' || part === names[i]);
}

export function isDocument(path) {
  if (EXCEPTIONS.some(entry => covers(entry, path))) return false;
  return path.endsWith('.md')
    || (path.startsWith('docs/') && path.endsWith('.png'))
    || path.startsWith('.vscode/');
}

// For the log: a file name with a line break must not look like a command of
// the runner, which starts with `::` on a line of its own.
const quoted = path => JSON.stringify(path);

export function decideCode(paths) {
  if (paths.length === 0) return { code: true, why: 'the list of changed files is empty' };
  const other = paths.filter(path => !isDocument(path));
  return other.length === 0
    ? { code: false, why: `documents only (${paths.length} files)` }
    : { code: true, why: `not a document: ${other.slice(0, 10).map(quoted).join(', ')}${other.length > 10 ? ', ...' : ''}` };
}

// What can change a package for crates.io or how one is used: these names in any
// folder, these files, and what is below these folders. A change of them runs the
// rehearsal of the publication and the project outside the repository.
const PACKAGE_NAMES = ['Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml', 'build.rs'];
export const PACKAGE_PATHS = [
  '.github/scripts/examples-list.mjs',
  '.github/scripts/published-crates.mjs',
  '.github/workflows/ci.yml',
  'README.md',
  'crates/graphics/tests/common/visible.rs',
  'crates/mikui/examples/',
  'crates/mikui/renderer.rs',
  'crates/mikui/tests/fixtures/outside-project/',
  'scripts/check-outside-project.mjs',
  'scripts/check-publish.mjs',
];

export function decidePackages(paths) {
  if (paths.length === 0) return { packages: true, why: 'the list of changed files is empty' };
  const found = paths.filter(path => PACKAGE_NAMES.includes(path.slice(path.lastIndexOf('/') + 1))
    || PACKAGE_PATHS.some(entry => covers(entry, path)));
  return found.length === 0
    ? { packages: false, why: 'no changed file can change a package' }
    : { packages: true, why: `can change a package: ${found.slice(0, 10).map(quoted).join(', ')}${found.length > 10 ? ', ...' : ''}` };
}

// Three dots: compare with the merge base, so that what `main` gained since the
// branch started does not count. A push takes two dots: from the commit before
// it to its last one. No renames: both paths of a move count.
export function changedFiles(base, head, { cwd, dots = '...' } = {}) {
  for (const sha of [base, head]) {
    if (!/^[0-9a-f]{40,64}$/.test(sha ?? '')) throw new Error(`not a commit id: "${sha ?? ''}"`);
  }
  const out = execFileSync('git', ['diff', '--name-only', '--no-renames', '-z', `${base}${dots}${head}`, '--'],
    { cwd, encoding: 'utf8', maxBuffer: 256 * 1024 * 1024 });
  return out.split('\0').filter(Boolean);
}

// The labels as they are now. The event keeps the labels of its own moment, and
// two events of the same second can carry different ones.
export async function readLabels({ api, repository, number, token, fetch = globalThis.fetch }) {
  if (!/^\d+$/.test(number ?? '')) throw new Error(`not a pull request number: "${number ?? ''}"`);
  const response = await fetch(`${api}/repos/${repository}/pulls/${number}`, {
    headers: {
      accept: 'application/vnd.github+json',
      authorization: `Bearer ${token}`,
      'user-agent': 'ci-changes',
    },
    signal: AbortSignal.timeout(30_000),
  });
  if (!response.ok) throw new Error(`the API answered ${response.status}`);
  const { labels } = await response.json();
  if (!Array.isArray(labels)) throw new Error('the API answer has no list of labels');
  return labels.map(label => label.name);
}

// The changed files, logged, or `undefined` with a warning.
function listFiles(base, head, options, log) {
  try {
    const paths = changedFiles(base, head, options);
    log(`Changed files:\n${paths.map(path => `  ${quoted(path)}`).join('\n')}`);
    return paths;
  } catch (error) {
    log(`::warning::cannot list the changed files, so every output of the diff asks for everything: ${error.message.replaceAll('\n', ' ')}`);
    return undefined;
  }
}

const everything = () => (
  { code: true, 'full-matrix': true, scripts: true, packages: true, tested: '', reference: 'all' });

function referenceFor(paths, { cwd, log }) {
  const { reference, why } = decideReference(paths, { cwd });
  log(`reference=${reference}: ${why}`);
  return reference;
}

// `before` is the commit of the branch before the push. A first push has only
// zeros there.
async function decidePush(env, { cwd, fetch, wait, log }) {
  log('A push: code, full-matrix and scripts are true.');
  const before = /^0+$/.test(env.PUSH_BEFORE ?? '') ? '' : env.PUSH_BEFORE;
  const paths = listFiles(before, env.PUSH_SHA, { cwd, dots: '..' }, log);
  if (!paths) {
    log('packages=true: the diff of the push is unknown');
    log('tested is empty and reference=all: the diff of the push is unknown');
    return everything();
  }
  const { packages, why } = decidePackages(paths);
  log(`packages=${packages}: ${why}`);
  const reference = referenceFor(paths, { cwd, log });
  const jobs = await decideTested({
    api: env.GITHUB_API_URL,
    repository: env.GITHUB_REPOSITORY,
    token: env.GH_TOKEN,
    before: env.PUSH_BEFORE,
    sha: env.PUSH_SHA,
    paths,
    cwd,
    off: reference === 'none' ? ['shadcn-parity-reference'] : [],
    fetch,
    wait,
    log,
  });
  const tested = jobs.length ? `|${jobs.join('|')}|` : '';
  log(`tested=${tested}: ${jobs.length ? 'the reasons are above' : 'no job is left out, see above'}`);
  return { ...everything(), packages, tested, reference };
}

export async function decide(env, { cwd, fetch, wait, log = console.log } = {}) {
  if (env.GITHUB_EVENT_NAME === 'push') return decidePush(env, { cwd, fetch, wait, log });
  if (env.GITHUB_EVENT_NAME !== 'pull_request') {
    log(`Event ${quoted(env.GITHUB_EVENT_NAME ?? null)}: everything runs, tested is empty and reference=all.`);
    return everything();
  }

  let code = true;
  let packages = true;
  let reference = 'all';
  log('tested is empty: a pull request run leaves no job out.');
  const paths = listFiles(env.PR_BASE_SHA, env.PR_HEAD_SHA, { cwd }, log);
  if (!paths) log('reference=all: the diff of the pull request is unknown');
  else {
    reference = referenceFor(paths, { cwd, log });
    const decision = decideCode(paths);
    code = decision.code;
    log(`code=${code}: ${decision.why}`);
    const forPackages = decidePackages(paths);
    packages = forPackages.packages;
    log(`packages=${packages}: ${forPackages.why}`);
  }

  let fullMatrix = true;
  let scripts = true;
  try {
    const labels = await readLabels({
      api: env.GITHUB_API_URL,
      repository: env.GITHUB_REPOSITORY,
      number: env.PR_NUMBER,
      token: env.GH_TOKEN,
      fetch,
    });
    fullMatrix = labels.includes('ci:full-matrix');
    scripts = labels.includes('ci:scripts');
    const byHand = labels.includes('ci:packages');
    packages ||= byHand;
    log(`full-matrix=${fullMatrix}: label ci:full-matrix ${fullMatrix ? 'present' : 'absent'}`);
    log(`scripts=${scripts}: label ci:scripts ${scripts ? 'present' : 'absent'}`);
    log(`packages=${packages}: label ci:packages ${byHand ? 'present' : 'absent'}`);
  } catch (error) {
    packages = true;
    log(`::warning::cannot read the labels, so full-matrix=true, scripts=true and packages=true: ${error.message}`);
  }

  return { code, 'full-matrix': fullMatrix, scripts, packages, tested: '', reference };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const outputs = await decide(process.env);
  appendFileSync(process.env.GITHUB_OUTPUT, Object.entries(outputs).map(([name, value]) => `${name}=${value}\n`).join(''));
}
