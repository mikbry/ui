// Decides what a CI run has to do. Writes `code`, `full-matrix` and `scripts`
// (each `true` or `false`) to $GITHUB_OUTPUT and logs why.
//
// Every doubt answers `true`: more CI than needed is safe, less is not.
import { execFileSync } from 'node:child_process';
import { appendFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';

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

// Three dots: compare with the merge base, so that what `main` gained since the
// branch started does not count. No renames: both paths of a move count.
export function changedFiles(base, head, { cwd } = {}) {
  for (const sha of [base, head]) {
    if (!/^[0-9a-f]{40,64}$/.test(sha ?? '')) throw new Error(`not a commit id: "${sha ?? ''}"`);
  }
  const out = execFileSync('git', ['diff', '--name-only', '--no-renames', '-z', `${base}...${head}`, '--'],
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

export async function decide(env, { cwd, fetch, log = console.log } = {}) {
  if (env.GITHUB_EVENT_NAME !== 'pull_request') {
    log(`Event "${env.GITHUB_EVENT_NAME}" is not a pull request: everything runs.`);
    return { code: true, 'full-matrix': true, scripts: true };
  }

  let code = true;
  try {
    const paths = changedFiles(env.PR_BASE_SHA, env.PR_HEAD_SHA, { cwd });
    log(`Changed files:\n${paths.map(path => `  ${quoted(path)}`).join('\n')}`);
    const decision = decideCode(paths);
    code = decision.code;
    log(`code=${code}: ${decision.why}`);
  } catch (error) {
    log(`::warning::cannot list the changed files, so code=true: ${error.message.replaceAll('\n', ' ')}`);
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
    log(`full-matrix=${fullMatrix}: label ci:full-matrix ${fullMatrix ? 'present' : 'absent'}`);
    log(`scripts=${scripts}: label ci:scripts ${scripts ? 'present' : 'absent'}`);
  } catch (error) {
    log(`::warning::cannot read the labels, so full-matrix=true and scripts=true: ${error.message}`);
  }

  return { code, 'full-matrix': fullMatrix, scripts };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const outputs = await decide(process.env);
  appendFileSync(process.env.GITHUB_OUTPUT, Object.entries(outputs).map(([name, value]) => `${name}=${value}\n`).join(''));
}
