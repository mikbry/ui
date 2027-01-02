// The one result of a CI run: reads the `needs` context of the `ci-result` job
// and exits 1 unless every job succeeded or was skipped on purpose. The event
// comes from GITHUB_EVENT_NAME.
import { appendFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';
import { TESTED_JOBS } from './tested.mjs';

const code = ['code'];
const packages = ['code', 'packages'];
// `tested` switches off only the job that it names.
const browser = ['code', 'tested'];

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
  'wasm32-browser-tests': browser,
  'shadcn-parity-tools': browser,
  'shadcn-parity-build': browser,
  'shadcn-parity-browser': browser,
  'shadcn-parity-measured': browser,
  'shadcn-parity-reference': ['code', 'tested', 'reference'],
  'shadcn-parity-compare': browser,
  'shadcn-parity-compare-table': browser,
  'shadcn-parity-lock': browser,
  'test-doc': code,
  'cargo-doc': code,
  'build-release': code,
  msrv: code,
  'mikui-py-bindings': code,
  'cbindgen-header-clean': code,
  'cargo-deny': [],
  'cargo-audit': code,
  'browser-scripts': ['scripts', 'tested'],
  'terminal-scripts': ['scripts'],
};

const OUTPUTS = ['code', 'full-matrix', 'scripts', 'packages'];
const TESTED = /^\|([a-z0-9-]+\|)+$/;
const REFERENCE = /^(all|none|\|tool\|([a-z0-9-]+\/[a-z0-9-]+\|)*)$/;
const isObject = value => typeof value === 'object' && value !== null && !Array.isArray(value);

// What the outputs of `changes` may switch off. A value that is not right for
// this event switches off nothing, and is one of the `problems`.
function readOutputs(outputs, event) {
  // Only these two events may leave anything out. The night run and a run by
  // hand are the full state of `main`, and so is what is not known.
  const full = event !== 'push' && event !== 'pull_request';
  const problems = [];
  const badValues = OUTPUTS.filter(name => outputs[name] !== 'true' && outputs[name] !== 'false');
  if (badValues.length) problems.push(`no valid value for: ${badValues.join(', ')}`);
  const off = full ? OUTPUTS.filter(name => outputs[name] === 'false') : [];
  if (off.length) problems.push(`this event runs everything, but is false: ${off.join(', ')}`);

  // GitHub may leave an empty output out.
  const tested = outputs.tested ?? '';
  let named = [];
  if (tested !== '') {
    const names = typeof tested === 'string' && TESTED.test(tested) ? tested.slice(1, -1).split('|') : undefined;
    if (event !== 'push') problems.push('tested is not empty, and only a push may leave out tested jobs');
    else if (!names) problems.push('tested is not a list of jobs');
    else if (!names.every(name => TESTED_JOBS.includes(name))) {
      problems.push(`tested names a job that it may not leave out: ${names.filter(name => !TESTED_JOBS.includes(name)).join(', ')}`);
    } else named = names;
  }

  const { reference } = outputs;
  const valid = typeof reference === 'string' && REFERENCE.test(reference);
  if (!valid) problems.push('no valid value for: reference');
  else if (full && reference !== 'all') problems.push('this event runs everything, but reference is not all');

  // Why the gate switches the job off, or `undefined`.
  const why = (gate, job) => {
    if (full) return undefined;
    if (gate === 'tested') return named.includes(job) ? 'tested (passed on this tree in the pull request)' : undefined;
    if (gate === 'reference') return reference === 'none' ? 'reference=none (nothing that it reads changed)' : undefined;
    return outputs[gate] === 'false' ? `${gate}=false` : undefined;
  };
  return { problems, why };
}

export function evaluate(text, event, gates = GATES) {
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
  const { problems, why } = readOutputs(isObject(changes.outputs) ? changes.outputs : {}, event);

  const rows = [...new Set([...Object.keys(gates), ...Object.keys(needs)])].map(job => {
    if (!Object.hasOwn(needs, job)) return red(job, 'missing', 'named in the table but not in `needs`');
    const result = isObject(needs[job]) ? String(needs[job].result) : 'malformed';
    if (job === 'changes') {
      if (result !== 'success') return red(job, result, 'the job that decides what runs did not succeed');
      if (problems.length) return red(job, result, problems.join('; '));
    }
    if (result === 'success') return { job, result, ok: true, reason: 'succeeded' };
    if (result !== 'skipped') return red(job, result, 'did not succeed');
    const reasons = (Object.hasOwn(gates, job) ? gates[job] : []).map(gate => why(gate, job)).filter(Boolean);
    if (reasons.length === 0) return red(job, result, 'skipped, and nothing switched it off');
    return { job, result, ok: true, reason: `skipped: ${reasons.join(', ')}` };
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
  const verdict = evaluate(process.env.NEEDS ?? '', process.env.GITHUB_EVENT_NAME);
  for (const row of verdict.rows) console.log(`${row.ok ? 'ok ' : 'RED'} ${row.job}: ${row.result}, ${row.reason}`);
  if (process.env.GITHUB_STEP_SUMMARY) appendFileSync(process.env.GITHUB_STEP_SUMMARY, summary(verdict));
  process.exitCode = verdict.ok ? 0 : 1;
}
