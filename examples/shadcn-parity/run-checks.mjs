// Runs the browser checks of `checks.mjs`, each in a process of its own: CDP
// and the fixture server both own process-global resources. A failing check
// does not stop the others. Run ./build.sh first.
//
//   node run-checks.mjs                 every check
//   node run-checks.mjs <name>...       the named checks
//   node run-checks.mjs --part 2/8      one CI part
//   node run-checks.mjs --list [...]    print the selection and stop
//
// `--budget-minutes N` limits the whole run: a check still running then is
// stopped, the rest is reported as not run, and both count as failures.
import { execFileSync, spawn } from 'node:child_process';
import { appendFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { CHECKS, DEFAULT_SECONDS, ENVIRONMENTS, partition } from './checks.mjs';

const here = fileURLToPath(new URL('.', import.meta.url));
const SEPARATE = ['CHROME_EXTRA_ARGS', 'WEBGPU_SMOKE_REAL_WAIT_MS', 'CHECKBOX_GATE', 'CHECKBOX_OUT'];

/** How long a check may run before it is stopped. */
export const limitOf = entry => entry.limit ?? Math.max(600, 2 * (entry.seconds ?? DEFAULT_SECONDS));

export function environmentOf(entry, base) {
  const env = { ...base };
  // Inherited from a `node --test` parent, it changes what a child test prints.
  delete env.NODE_TEST_CONTEXT;
  const own = ENVIRONMENTS[entry.env];
  if (!own) throw new Error(`${entry.name}: unknown environment ${entry.env}`);
  if (base.CI === 'true') {
    for (const name of SEPARATE) delete env[name];
    Object.assign(env, own.browser);
  }
  return Object.assign(env, own.always);
}

/** The process and everything it started. */
function treeOf(pid) {
  let table = '';
  try { table = execFileSync('ps', ['-A', '-o', 'pid=,ppid='], { encoding: 'utf8' }); } catch { /* The group is still stopped. */ }
  const rows = table.trim().split('\n').map(line => line.trim().split(/\s+/).map(Number));
  const found = [pid];
  for (let i = 0; i < found.length; i++) found.push(...rows.filter(row => row[1] === found[i]).map(row => row[0]));
  return found;
}

const signal = (pids, name) => {
  for (const pid of pids) {
    try { process.kill(pid, name); } catch { /* Already gone. */ }
  }
};

function runEntry(entry, { directory, cwd, env, grace, limit }) {
  const test = entry.script.endsWith('.test.mjs') ? ['--test'] : [];
  const args = [...test, join(directory, entry.script), ...(entry.args ?? [])];
  return new Promise(done => {
    const started = Date.now();
    let timedOut = false, stopped = [], hard;
    // Its own process group, so that stopping it reaches its children only.
    const child = spawn(process.execPath, args, { cwd, env: environmentOf(entry, env), stdio: 'inherit', detached: true });
    const stop = name => {
      stopped = [...new Set([...stopped, ...treeOf(child.pid), -child.pid])];
      signal(stopped, name);
    };
    const interrupted = name => {
      stop('SIGKILL');
      process.exit(name === 'SIGINT' ? 130 : 143);
    };
    process.on('SIGINT', interrupted);
    process.on('SIGTERM', interrupted);
    const timer = setTimeout(() => {
      timedOut = true;
      stop('SIGTERM');
      hard = setTimeout(() => stop('SIGKILL'), grace);
    }, limit * 1000);
    const finish = outcome => {
      clearTimeout(timer);
      clearTimeout(hard);
      process.off('SIGINT', interrupted);
      process.off('SIGTERM', interrupted);
      // What the check left running: a server or a browser.
      if (child.pid) signal([...stopped, -child.pid], 'SIGKILL');
      done({ name: entry.name, listed: entry.seconds, seconds: Math.round((Date.now() - started) / 1000), outcome });
    };
    child.on('error', error => finish(`did not start: ${error.message}`));
    // `exit`, not `close`: a process left behind can hold the output open.
    child.on('exit', (code, name) => finish(timedOut ? `stopped after ${Math.round(limit)} s` : code === 0 ? null : name ?? `exit ${code}`));
  });
}

function summaryOf(results) {
  const failed = results.filter(result => result.outcome);
  return [
    `### Parity checks: ${failed.length ? `${failed.length} of ${results.length} failed` : `${results.length} passed`}`,
    '',
    '| Check | Result | Seconds | Listed |',
    '| --- | --- | --- | --- |',
    ...[...failed, ...results.filter(result => !result.outcome)].map(({ name, outcome, seconds, listed }) =>
      `| ${name} | ${outcome ? `**${outcome}**` : 'passed'} | ${seconds} | ${listed ?? '–'} |`),
    '',
  ].join('\n');
}

export async function runEntries(entries, { directory = here, cwd = resolve(here, '../..'), env = process.env, grace = 5000, budgetMinutes = Infinity } = {}) {
  const groups = env.GITHUB_ACTIONS === 'true';
  const results = [];
  const end = Date.now() + budgetMinutes * 60000;
  for (const entry of entries) {
    const left = (end - Date.now()) / 1000;
    if (left <= 0) {
      results.push({ name: entry.name, listed: entry.seconds, seconds: 0, outcome: 'not run: time budget used up' });
      continue;
    }
    console.log(groups ? `::group::${entry.name}` : `\n== ${entry.name}`);
    const result = await runEntry(entry, { directory, cwd, env, grace, limit: Math.min(limitOf(entry), left) });
    if (groups) console.log('::endgroup::');
    console.log(`${result.outcome ? 'FAIL' : 'PASS'} ${entry.name} in ${result.seconds} s${result.outcome ? `: ${result.outcome}` : ''}`);
    results.push(result);
  }
  const failed = results.filter(result => result.outcome);
  console.log(`\n${results.length - failed.length} of ${results.length} checks passed.`);
  for (const { name, outcome, seconds } of failed) console.log(`${groups ? '::error::' : ''}FAILED ${name} after ${seconds} s: ${outcome}`);
  if (env.GITHUB_STEP_SUMMARY) appendFileSync(env.GITHUB_STEP_SUMMARY, summaryOf(results));
  return results;
}

export function select(argv, checks = CHECKS) {
  const names = argv.filter(arg => arg !== '--list');
  let entries = checks;
  const at = names.indexOf('--part');
  if (at !== -1) {
    const match = /^([1-9]\d*)\/([1-9]\d*)$/.exec(names[at + 1] ?? '');
    const [index, count] = (match ?? []).slice(1).map(Number);
    if (!match || index > count) throw new Error('--part needs i/N with 1 <= i <= N');
    if (names.length !== 2) throw new Error('--part cannot be combined with names');
    entries = partition(checks, count)[index - 1].entries;
  } else if (names.length) {
    const unknown = names.filter(name => !checks.some(entry => entry.name === name));
    if (unknown.length) throw new Error(`no check named ${unknown.join(', ')}; see --list`);
    entries = checks.filter(entry => names.includes(entry.name));
  }
  if (!entries.length) throw new Error('nothing to run');
  return entries;
}

/** The command. Returns the exit code. */
export async function main(argv, { checks = CHECKS, ...options } = {}) {
  let entries;
  try {
    const at = argv.indexOf('--budget-minutes');
    if (at !== -1) {
      const budgetMinutes = Number(argv[at + 1]);
      if (!(budgetMinutes > 0)) throw new Error('--budget-minutes needs a positive number');
      options = { ...options, budgetMinutes };
      argv = argv.toSpliced(at, 2);
    }
    entries = select(argv, checks);
  } catch (error) {
    console.error(error.message);
    return 2;
  }
  if (argv.includes('--list')) {
    for (const entry of entries) console.log(`${entry.name}\t${entry.seconds ?? DEFAULT_SECONDS} s`);
    return 0;
  }
  return (await runEntries(entries, options)).some(result => result.outcome) ? 1 : 0;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  process.exitCode = await main(process.argv.slice(2));
}
