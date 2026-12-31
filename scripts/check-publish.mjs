// The rehearsal of the publication: one `cargo publish --dry-run` with every
// crate of `published-crates.mjs`. Cargo packs them all and then compiles each
// from its package. Nothing is uploaded and no token is needed.
//
// It fails when cargo fails, or when a crate is not packed or not checked, or
// comes before one that it needs. It prints the seconds of each crate.
//
//   node scripts/check-publish.mjs [--allow-dirty]
//
// `--allow-dirty` takes a tree with changes.
import { execFileSync, spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { PUBLISHED } from '../.github/scripts/published-crates.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const OPTIONS = ['--dry-run', '--allow-dirty'];

/** The arguments of cargo. Every call of `cargo publish` comes from here. */
export function publishArguments(options) {
  const unknown = options.filter(option => !OPTIONS.includes(option));
  if (unknown.length) throw new Error(`unknown argument: ${unknown.join(' ')}`);
  if (!options.includes('--dry-run')) throw new Error('refusing to run cargo publish without --dry-run');
  return ['publish', ...options, '--locked', ...PUBLISHED.flatMap(name => ['-p', name])];
}

/** The environment of cargo: no token, plain output and a small build. */
export function publishEnvironment(env) {
  const kept = Object.keys(env).filter(key => !/^CARGO_(REGISTRY|REGISTRIES_\w+)_TOKEN$/i.test(key));
  return {
    ...Object.fromEntries(kept.map(key => [key, env[key]])),
    CARGO_TERM_COLOR: 'never',
    CARGO_PROFILE_DEV_DEBUG: '0',
    CARGO_INCREMENTAL: '0',
  };
}

/** The step that a line of cargo starts, if it starts one. */
export function stepOf(line) {
  const found = /^\s*(Packaging|Verifying|Uploading) (\S+) v\d\S* \(/.exec(line);
  return found ? { phase: found[1], name: found[2] } : undefined;
}

/** For each published crate, those of them that it needs, from `cargo metadata`. */
export function neededBy(metadata) {
  return new Map(PUBLISHED.map(name => {
    const found = metadata.packages.find(entry => entry.name === name);
    if (!found) throw new Error(`${name} is not in the workspace`);
    // A development dependency has no version, so the package does not name it.
    const needed = found.dependencies.filter(dependency => dependency.kind !== 'dev' && PUBLISHED.includes(dependency.name));
    return [name, [...new Set(needed.map(dependency => dependency.name))]];
  }));
}

/** The faults of the order in which cargo packed and checked the crates. */
export function orderFaults(steps, needed) {
  return [['Packaging', 'packed'], ['Verifying', 'checked']].flatMap(([phase, done]) => {
    const order = steps.filter(step => step.phase === phase).map(step => step.name);
    return [...needed].flatMap(([name, others]) => {
      const at = order.indexOf(name);
      if (at < 0) return [`${name} was not ${done}`];
      // A missing one has its own line.
      return others.filter(other => order.indexOf(other) > at).map(other => `${name} was ${done} before ${other}, which it needs`);
    });
  });
}

/**
 * The seconds of each crate. A step lasts until the next one; `steps` carry the
 * time `at` in ms at which they started, and `end` is when cargo ended.
 */
export function secondsOf(steps, end) {
  const times = new Map(PUBLISHED.map(name => [name, { Packaging: 0, Verifying: 0 }]));
  steps.forEach(({ phase, name, at }, i) => {
    const time = times.get(name);
    if (time && phase in time) time[phase] += ((steps[i + 1]?.at ?? end) - at) / 1000;
  });
  return times;
}

// Runs cargo, shows what it says and notes when each step starts.
function publish(options) {
  const args = publishArguments(options);
  return new Promise((resolve, reject) => {
    const cargo = spawn('cargo', args, { cwd: root, env: publishEnvironment(process.env), stdio: ['ignore', 'inherit', 'pipe'] });
    const steps = [];
    createInterface({ input: cargo.stderr }).on('line', line => {
      const step = stepOf(line);
      if (step) steps.push({ ...step, at: Date.now() });
      process.stderr.write(`${line}\n`);
    });
    cargo.on('error', reject);
    cargo.on('close', (code, signal) => resolve({ steps, end: Date.now(), failed: code === 0 ? undefined : signal ?? `exit code ${code}` }));
  });
}

async function main(args) {
  const started = Date.now();
  const { steps, end, failed } = await publish(['--dry-run', ...args]);
  const metadata = JSON.parse(execFileSync('cargo', ['metadata', '--locked', '--no-deps', '--format-version', '1'],
    { cwd: root, encoding: 'utf8', maxBuffer: 256 * 1024 * 1024 }));
  console.log('\nseconds: packed, checked, crate');
  for (const [name, { Packaging, Verifying }] of secondsOf(steps, end)) {
    console.log(`${Packaging.toFixed(1).padStart(7)} ${Verifying.toFixed(1).padStart(7)}  ${name}`);
  }
  const faults = [...(failed ? [`cargo publish --dry-run: ${failed}`] : []), ...orderFaults(steps, neededBy(metadata))];
  for (const fault of faults) console.log(`FAIL ${fault}`);
  console.log(`${faults.length ? 'failed' : 'passed'}, ${Math.round((Date.now() - started) / 1000)} s in all`);
  if (faults.length) process.exitCode = 1;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) await main(process.argv.slice(2));
