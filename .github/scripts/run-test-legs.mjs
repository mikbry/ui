// Runs the test legs of one group of `test-legs.mjs`. A failing leg does not
// stop the others: one run names all of them. A leg that hangs is stopped after
// its limit, so that the others still run.
//
//   node .github/scripts/run-test-legs.mjs --group <name>
import { spawnSync } from 'node:child_process';
import { appendFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';
import { argumentsOf, GROUPS, LEGS } from './test-legs.mjs';

// The slowest leg takes about 6 minutes, and about 8 without a cache.
const LIMIT_SECONDS = 20 * 60;

function summaryOf(group, results) {
  const failed = results.filter(result => result.outcome);
  return [
    `### Test legs, ${group}: ${failed.length ? `${failed.length} of ${results.length} failed` : `${results.length} passed`}`,
    '',
    '| Leg | Result | Seconds |',
    '| --- | --- | --- |',
    ...[...failed, ...results.filter(result => !result.outcome)].map(({ name, outcome, seconds }) =>
      `| ${name} | ${outcome ? `**${outcome}**` : 'passed'} | ${seconds} |`),
    '',
  ].join('\n');
}

/** The command. Returns the exit code. */
export function main(argv, { legs = LEGS, command = 'cargo', system = process.platform, env = process.env, log = console.log, limit = LIMIT_SECONDS } = {}) {
  const group = argv.length === 2 && argv[0] === '--group' ? argv[1] : undefined;
  const chosen = legs.filter(leg => leg.group === group);
  if (!chosen.length) {
    log(`usage: run-test-legs.mjs --group <${GROUPS.join('|')}>`);
    return 2;
  }
  const actions = env.GITHUB_ACTIONS === 'true';
  const results = chosen.map(leg => {
    const args = argumentsOf(leg, system);
    log(actions ? `::group::${leg.name}` : `\n== ${leg.name}`);
    log(`cargo ${args.join(' ')}`);
    const started = Date.now();
    // In CI a leg has a process group of its own, so that its test programs end
    // with it. On your machine it stays in the group that Ctrl-C reaches.
    const { pid, status, signal, error } = spawnSync(command, args, { env, stdio: 'inherit', timeout: limit * 1000, killSignal: 'SIGKILL', detached: actions });
    const late = error?.code === 'ETIMEDOUT';
    if (late && actions) try { process.kill(-pid, 'SIGKILL'); } catch { /* Already gone. */ }
    const seconds = Math.round((Date.now() - started) / 1000);
    const outcome = late ? `stopped after ${limit} s` : error ? `did not start: ${error.message}` : status === 0 ? null : signal ?? `exit ${status}`;
    if (actions) log('::endgroup::');
    log(`${outcome ? 'FAIL' : 'PASS'} ${leg.name} in ${seconds} s${outcome ? `: ${outcome}` : ''}`);
    return { name: leg.name, outcome, seconds };
  });
  const failed = results.filter(result => result.outcome);
  log(`\n${results.length - failed.length} of ${results.length} legs passed.`);
  for (const { name, outcome, seconds } of failed) log(`${actions ? '::error::' : ''}FAILED ${name} after ${seconds} s: ${outcome}`);
  if (env.GITHUB_STEP_SUMMARY) appendFileSync(env.GITHUB_STEP_SUMMARY, summaryOf(group, results));
  return failed.length ? 1 : 0;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  process.exitCode = main(process.argv.slice(2));
}
