// Says whether an example is built with the Slug text lane, by the feature
// `slug` of `mikui-graphics`. It compiles nothing.
// Exit 0: as expected. 1: not as expected. 2: cannot tell.
//
//   node .github/scripts/check-slug-lane.mjs --package <example> [--features <list>]
//     [--no-default-features] --expect on|off
import { spawnSync } from 'node:child_process';
import { realpathSync } from 'node:fs';
import { fileURLToPath, pathToFileURL } from 'node:url';

export const CRATE = 'mikui-graphics';
export const FEATURE = 'slug';

const VALUED = ['--package', '--features', '--expect'];

/** The options of the command line, or `{ fault }`. */
export function parseArguments(args) {
  const found = new Map();
  for (let at = 0; at < args.length; at += 1) {
    const name = args[at];
    const valued = VALUED.includes(name);
    if (!valued && name !== '--no-default-features') return { fault: `unknown argument ${name}` };
    if (found.has(name)) return { fault: `${name} is given twice` };
    if (!valued) {
      found.set(name, true);
      continue;
    }
    const value = args[at += 1];
    if (!value || value.startsWith('-')) return { fault: `${name} needs a value` };
    found.set(name, value);
  }
  for (const name of ['--package', '--expect']) {
    if (!found.has(name)) return { fault: `${name} is missing` };
  }
  const expect = found.get('--expect');
  if (expect !== 'on' && expect !== 'off') return { fault: `--expect is on or off, not ${expect}` };
  return {
    name: found.get('--package'),
    features: found.get('--features'),
    noDefaultFeatures: found.has('--no-default-features'),
    expect,
  };
}

// `cargo metadata` unites the features of the whole workspace, so it says what
// is resolved too widely, and `-e features` can miss a weak dependency feature.
/** The arguments of the `cargo tree` that answers for these options. */
export function treeArguments({ name, features, noDefaultFeatures }) {
  return [
    'tree', '-p', name,
    ...(features ? ['--features', features] : []),
    ...(noDefaultFeatures ? ['--no-default-features'] : []),
    '--locked', '--color', 'never', '--prefix', 'none', '-f', '{p}|{f}',
  ];
}

/** The feature list of each line of the tree that is the crate itself. */
export function readTree(stdout) {
  const lists = [];
  for (const line of stdout.split('\n')) {
    const text = line.trimEnd().replace(/ \(\*\)$/, '');
    const bar = text.lastIndexOf('|');
    if (bar < 0 || text.slice(0, bar).split(' ')[0] !== CRATE) continue;
    lists.push(text.slice(bar + 1).split(',').map(feature => feature.trim()).filter(Boolean));
  }
  return lists;
}

/** The features that `cargo metadata --no-deps` says the crate declares. */
export function declaredFeatures(stdout) {
  const crate = JSON.parse(stdout).packages.find(({ name }) => name === CRATE);
  if (!crate) throw new Error(`cargo metadata has no member ${CRATE}`);
  return Object.keys(crate.features);
}

const cannot = text => ({ code: 2, message: `::error::cannot tell: ${text}` });

/** Why a run of `cargo` (a result of `spawnSync`) failed, or nothing. */
export function cargoFault(command, { status, signal, error, stderr }) {
  if (status === 0 && !error) return undefined;
  const last = String(stderr ?? '').split('\n').map(line => line.trim()).filter(Boolean).slice(-5);
  const why = [error?.message, signal && `stopped by ${signal}`, ...last].filter(Boolean).join(' / ');
  return `cargo ${command} failed${why ? `: ${why}` : ` with status ${status}`}`;
}

/** `{ code, message }` from the declared features and the tree. */
export function verdict(options, declared, stdout) {
  const { expect } = options;
  if (!declared.includes(FEATURE)) return cannot(`${CRATE} declares no feature \`${FEATURE}\``);
  const lists = readTree(stdout);
  if (lists.length === 0) return cannot(`the tree of ${options.name} has no line of ${CRATE}`);
  const answers = new Set(lists.map(list => list.includes(FEATURE)));
  if (answers.size > 1) return cannot(`the lines of ${CRATE} disagree about \`${FEATURE}\``);
  const found = answers.has(true) ? 'on' : 'off';
  const asked = [
    options.name,
    options.features && `--features ${options.features}`,
    options.noDefaultFeatures && '--no-default-features',
  ].filter(Boolean).join(' ');
  const text = `the feature \`${FEATURE}\` of ${CRATE} is ${found} for ${asked}`;
  return found === expect
    ? { code: 0, message: text }
    : { code: 1, message: `::error::${text}, and must be ${expect}` };
}

/** `{ code, message }` for a command line. `cargo` runs cargo with arguments. */
export function check(args, cargo) {
  const options = parseArguments(args);
  if (options.fault) return cannot(options.fault);
  const tree = cargo(treeArguments(options));
  const treeFault = cargoFault('tree', tree);
  if (treeFault) return cannot(treeFault);
  const metadata = cargo(['metadata', '--no-deps', '--format-version', '1', '--locked']);
  const metadataFault = cargoFault('metadata', metadata);
  if (metadataFault) return cannot(metadataFault);
  return verdict(options, declaredFeatures(metadata.stdout), tree.stdout);
}

const root = fileURLToPath(new URL('../../', import.meta.url));

const runCargo = args => spawnSync('cargo', args, { cwd: root, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 });

function main(args) {
  let result;
  // Node exits 1 on an error that is not caught, which would mean something else.
  try {
    result = check(args, runCargo);
  } catch (error) {
    result = cannot(error.message);
  }
  console.log(result.message.replace(/\s*[\r\n]+\s*/g, ' / '));
  process.exitCode = result.code;
}

// By the real path: through a link, the script would do nothing and exit 0.
if (process.argv[1] && import.meta.url === pathToFileURL(realpathSync(process.argv[1])).href) main(process.argv.slice(2));
