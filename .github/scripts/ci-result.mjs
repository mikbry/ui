// The one result of a CI run: reads the `needs` context of the `ci-result` job
// and exits 1 unless every job succeeded or was skipped on purpose.
import { appendFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';

const code = ['code'];
const scripts = ['scripts'];
const packages = ['code', 'packages'];

// For each job, the outputs of `changes` that may switch it off. `ci.test.mjs`
// keeps this table equal to the `if:` lines of the workflow.
export const GATES = {
  changes: [],
  'ci-scripts': [],
  fmt: code,
  clippy: code,
  test: code,
  'windows-uia': ['code', 'full-matrix'],
  'gpu-offscreen': code,
  'feature-slug': code,
  'mikui-backend-matrix': code,
  'publish-rehearsal': packages,
  'outside-project': packages,
  'mikui-examples': code,
  wasm32: code,
  'wasm32-browser-tests': code,
  'shadcn-parity-tools': code,
  'shadcn-parity-build': code,
  'shadcn-parity-browser': code,
  'shadcn-parity-measured': code,
  'shadcn-parity-reference': code,
  'shadcn-parity-compare': code,
  'shadcn-parity-compare-table': code,
  'shadcn-parity-lock': code,
  'test-doc': code,
  'cargo-doc': code,
  'build-release': code,
  msrv: code,
  'mikui-py-bindings': code,
  'cbindgen-header-clean': code,
  'cargo-deny': [],
  'cargo-audit': code,
  'browser-scripts': scripts,
  'terminal-scripts': scripts,
};

const OUTPUTS = ['code', 'full-matrix', 'scripts', 'packages'];
const isObject = value => typeof value === 'object' && value !== null && !Array.isArray(value);

export function evaluate(text, gates = GATES) {
  const red = (job, result, reason) => ({ job, result, ok: false, reason });
  let needs;
  try {
    needs = JSON.parse(text);
  } catch {
    needs = undefined;
  }
  if (!isObject(needs) || Object.keys(needs).length === 0) {
    return { ok: false, rows: [red('(input)', 'none', 'NEEDS is empty or not a JSON object')] };
  }

  const changes = Object.hasOwn(needs, 'changes') && isObject(needs.changes) ? needs.changes : {};
  const outputs = isObject(changes.outputs) ? changes.outputs : {};
  const badOutputs = OUTPUTS.filter(name => outputs[name] !== 'true' && outputs[name] !== 'false');

  const rows = [...new Set([...Object.keys(gates), ...Object.keys(needs)])].map(job => {
    if (!Object.hasOwn(needs, job)) return red(job, 'missing', 'named in the table but not in `needs`');
    const result = isObject(needs[job]) ? String(needs[job].result) : 'malformed';
    if (job === 'changes') {
      if (result !== 'success') return red(job, result, 'the job that decides what runs did not succeed');
      if (badOutputs.length) return red(job, result, `no valid value for: ${badOutputs.join(', ')}`);
    }
    if (result === 'success') return { job, result, ok: true, reason: 'succeeded' };
    if (result !== 'skipped') return red(job, result, 'did not succeed');
    const off = (Object.hasOwn(gates, job) ? gates[job] : []).filter(name => outputs[name] === 'false');
    if (off.length === 0) return red(job, result, 'skipped, and nothing switched it off');
    return { job, result, ok: true, reason: `skipped: ${off.map(name => `${name}=false`).join(', ')}` };
  });
  return { ok: rows.every(row => row.ok), rows };
}

export function summary({ ok, rows }) {
  const cell = value => String(value).replace(/[|\r\n]/g, ' ');
  return [
    `### CI result: ${ok ? 'green' : 'red'}`,
    '',
    '| Job | Result | | Reason |',
    '| --- | --- | --- | --- |',
    ...rows.map(row => `| ${cell(row.job)} | ${cell(row.result)} | ${row.ok ? 'ok' : '**red**'} | ${cell(row.reason)} |`),
    '',
  ].join('\n');
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const verdict = evaluate(process.env.NEEDS ?? '');
  for (const row of verdict.rows) console.log(`${row.ok ? 'ok ' : 'RED'} ${row.job}: ${row.result}, ${row.reason}`);
  if (process.env.GITHUB_STEP_SUMMARY) appendFileSync(process.env.GITHUB_STEP_SUMMARY, summary(verdict));
  process.exitCode = verdict.ok ? 0 : 1;
}
