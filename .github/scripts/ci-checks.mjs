// Writes `.github/ci-checks.txt`: every line that a `run:` step of CI executes,
// with its job, every test leg with its command on each system, and every entry
// of the parity checks. A check that is removed
// then shows in the diff. `ci-checks.test.mjs` fails when the file is out of
// date. Update it with:
//
//   node .github/scripts/ci-checks.mjs --write
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { CHECKS, ENVIRONMENTS, NOT_IN_CI } from '../../examples/shadcn-parity/checks.mjs';
import { argumentsOf, LEGS, SYSTEMS } from './test-legs.mjs';

const root = fileURLToPath(new URL('../../', import.meta.url));
export const LIST = '.github/ci-checks.txt';

/**
 * The command lines of each `run:` step, as `[job, line]`. A job is a key at two
 * spaces below `jobs:`; a composite action is one job, its own name.
 */
export function runLines(text, action) {
  const found = [];
  let job = action, inJobs = false;
  const lines = text.split('\n');
  for (let i = 0; i < lines.length; i++) {
    if (lines[i] === 'jobs:') inJobs = true;
    const header = inJobs && /^  ([\w-]+):\s*$/.exec(lines[i]);
    if (header) job = header[1];
    const run = /^(\s*(?:- )?)run:\s*(.*?)\s*$/.exec(lines[i]);
    if (!run) continue;
    let body = [run[2]];
    if (/^[|>][+-]?$/.test(run[2])) {
      body = [];
      while (i + 1 < lines.length && (!lines[i + 1].trim() || lines[i + 1].search(/\S/) > run[1].length)) body.push(lines[++i].trim());
    }
    const commands = body.join('\n').replace(/\\\n\s*/g, '').split('\n').filter(line => line && !line.startsWith('#'));
    found.push(...commands.map(line => [job, line]));
  }
  return found;
}

export function list() {
  const actions = `${root}.github/actions`;
  const steps = [
    ...runLines(readFileSync(`${root}.github/workflows/ci.yml`, 'utf8')),
    ...(existsSync(actions) ? readdirSync(actions).sort() : [])
      .flatMap(name => runLines(readFileSync(`${actions}/${name}/action.yml`, 'utf8'), name)),
  ];
  return [
    '# Every check that CI runs. Do not edit: node .github/scripts/ci-checks.mjs --write',
    ...steps.map(([job, line]) => `run ${job}: ${line}`),
    ...LEGS.flatMap(leg => SYSTEMS.map(system =>
      `leg ${leg.name} [${system === 'darwin' ? 'macOS' : 'Linux'}]: cargo ${argumentsOf(leg, system).join(' ')}`)),
    ...CHECKS.map(({ name, script, args, env }) =>
      `check ${name}: node ${script.endsWith('.test.mjs') ? '--test ' : ''}${[script, ...args].join(' ')} [${env}]`),
    ...Object.entries(ENVIRONMENTS).flatMap(([name, { browser, always }]) =>
      Object.entries({ ...browser, ...always }).map(([variable, value]) => `environment ${name}: ${variable}=${value}`)),
    ...NOT_IN_CI.map(({ script }) => `not run in CI: ${script}`),
    '',
  ].join('\n');
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  if (process.argv[2] === '--write') writeFileSync(root + LIST, list());
  else process.stdout.write(list());
}
