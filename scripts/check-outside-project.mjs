// Packs the crates for crates.io and makes a project outside the repository from
// the packages alone. Each example that the package of `mikui` lists is copied,
// unchanged, into a package of its own, whose only dependency is `mikui`; the
// first Rust block of README.md is one more, `readme`. It builds them all, then
// starts each in a real window. It needs a display and a GPU adapter; without
// them it fails.
//
//   node scripts/check-outside-project.mjs [--minimum] [--allow-dirty] [--keep]
//
// `--minimum` instead compiles the project with the `rust-version` of `mikui`,
// the versions of its dependencies chosen anew, as for a new user. It opens no
// window, and takes the crates, the list and the examples from their folders:
// the cargo of that version cannot pack crates that need each other.
// `--allow-dirty` packs a tree with changes. `--keep` leaves the temporary
// folder, which is made in RUNNER_TEMP when that is set.
import { execFileSync, spawnSync } from 'node:child_process';
import { copyFileSync, lstatSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, isAbsolute, join, relative, sep } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { fileOf, formFaults, LIST, readList } from '../.github/scripts/examples-list.mjs';
import { PUBLISHED } from '../.github/scripts/published-crates.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const SOURCES = join(root, 'crates/mikui/tests/fixtures/outside-project');
// The program of README.md, beside those of the list.
const README = 'readme';
// How long one program may run.
const LIMIT = 60_000;
const START = '\npub fn start() -> Result<(), mikui::MikuiError> { main() }\n';

const lines = text => text.replace(/\r\n/g, '\n');

/** The code of the first ```rust block of a Markdown text, with LF line ends. */
export function firstRustBlock(markdown) {
  const found = /^```rust[ \t]*\n([^]*?)^```[ \t]*$/m.exec(lines(markdown));
  if (!found) throw new Error('no ```rust block');
  return found[1];
}

// The package of one listed example. A name can start with a digit, which Cargo
// refuses, or be that of another package.
const packageOf = name => `example-${name}`;

/**
 * The manifests of the project: the workspace, `plain`, `starts` and one package
 * for each of the `examples` names. `crates` are the packed crates,
 * `{ name, path }`, the path from the workspace with `/`.
 */
export function manifests(version, crates, examples = []) {
  const own = name => `[package]\nname = "${name}"\nversion = "0.0.0"\nedition = "2021"\npublish = false\n`;
  const alone = name => `${name} = { version = "${version}", default-features = false }\n`;
  const members = ['plain', 'starts', ...examples.map(packageOf)];
  return {
    examples: Object.fromEntries(examples.map(name => [name, `${own(packageOf(name))}\n[dependencies]\nmikui = "${version}"\n`])),
    workspace: [
      `[workspace]\nresolver = "2"\nmembers = ${JSON.stringify(members).replaceAll(',', ', ')}\n`,
      `[patch.crates-io]\n${crates.map(({ name, path }) => `${name} = { path = ${JSON.stringify(path)} }\n`).join('')}`,
      '[profile.dev]\ndebug = 0\nincremental = false\n',
    ].join('\n'),
    plain: `${own('plain')}\n[dependencies]\nmikui = "${version}"\n`,
    starts: [
      own('starts'),
      `[dependencies]\nmikui = "${version}"\n${['mikui-graphics', 'mikui-core', 'mikui-runtime'].map(alone).join('')}`,
      `[target.'cfg(target_os = "macos")'.dependencies]\n${alone('mikui-native')}`,
    ].join('\n'),
  };
}

/** The features of `name` in the output of `cargo tree -e features -i <name>`. */
export function featuresOf(tree, name) {
  if (!new RegExp(`(^|\\s)${name} v\\d`, 'm').test(tree)) throw new Error(`${name} is not in the build`);
  const found = tree.matchAll(new RegExp(`(?<![\\w-])${name} feature "([^"]+)"`, 'g'));
  return [...new Set([...found].map(match => match[1]))].sort();
}

/** The fault when `starts` builds `name` with other features than `plain`. */
export function compareFeatures(name, plain, starts) {
  const [a, b] = [plain, starts].map(tree => featuresOf(tree, name).join(', '));
  return a === b ? undefined : `${name} has the features [${a}] in plain and [${b}] in starts`;
}

// The environment of the builds outside the repository, without the settings of
// this one, and with their own target folder.
function outsideEnvironment(folder) {
  const env = Object.fromEntries(Object.entries(process.env)
    .filter(([key]) => !/^CARGO_(PROFILE_|INCREMENTAL$|TARGET_DIR$|BUILD_TARGET(_DIR)?$)/i.test(key)));
  return { ...env, CARGO_TARGET_DIR: join(folder, 'target') };
}

/** The version that a `rust-toolchain.toml` names. */
export function channelOf(text) {
  const found = /^channel = "(.+)"$/m.exec(lines(text));
  if (!found) throw new Error('rust-toolchain.toml names no channel');
  return found[1];
}

/**
 * The environment of a build with the Rust version `minimum`. Cargo must not
 * choose older dependencies by itself: not every project asks for that, and a
 * configuration of the machine could.
 */
export function minimumEnvironment(env, minimum) {
  const kept = Object.entries(env).filter(([key]) => !/^CARGO_RESOLVER_/i.test(key));
  return { ...Object.fromEntries(kept), CARGO_RESOLVER_INCOMPATIBLE_RUST_VERSIONS: 'allow', RUSTUP_TOOLCHAIN: minimum };
}

/** Whether `rustc --version` printed the version `minimum`, as `1.2` or `1.2.3`. */
export function isVersion(printed, minimum) {
  return printed.startsWith(`rustc ${minimum}.`) || printed.startsWith(`rustc ${minimum} `);
}

function run(command, args, options) {
  const done = spawnSync(command, args, { stdio: 'inherit', ...options });
  if (done.error?.code === 'ETIMEDOUT') throw new Error(`${command} ${args.join(' ')}: not done after ${options.timeout / 1000} s, killed`);
  if (done.error) throw done.error;
  if (done.status !== 0) throw new Error(`${command} ${args.join(' ')}: ${done.signal ?? `exit code ${done.status}`}`);
}

function output(command, args, options) {
  return execFileSync(command, args, { encoding: 'utf8', maxBuffer: 256 * 1024 * 1024, ...options });
}

function step(name, work) {
  const started = Date.now();
  let passed = false;
  try {
    const result = work();
    passed = true;
    return result;
  } finally {
    console.log(`step ${name}: ${((Date.now() - started) / 1000).toFixed(1)} s${passed ? '' : ', FAILED'}`);
  }
}

// Every crate of the list that the build uses must come from its package: once
// they are published, one that the patch list lacks would come from crates.io
// without a word. Cargo leaves out those that no feature asks for.
function checkSources(folder, env) {
  const project = join(folder, 'project');
  const { packages } = JSON.parse(output('cargo', ['metadata', '--format-version', '1'], { cwd: project, env }));
  const crates = realpathSync(join(folder, 'crates'));
  for (const name of PUBLISHED) {
    const found = packages.filter(entry => entry.name === name);
    if (name === 'mikui' && found.length === 0) throw new Error('mikui is not in the resolution of the project');
    for (const entry of found) {
      if (!isInside(crates, realpathSync(entry.manifest_path))) throw new Error(`${name} does not come from its package: ${entry.id}`);
    }
  }
}

/**
 * Builds the project in `folder` with the Rust version `channel` and starts the
 * `programs`. The file that names the version does not count outside the repository.
 */
export function checkProject(folder, channel, programs) {
  const project = join(folder, 'project');
  const env = { ...outsideEnvironment(folder), RUSTUP_TOOLCHAIN: channel };
  checkVersion(project, env, channel);
  const cargo = args => run('cargo', args, { cwd: project, env });
  // With the version: a crate of crates.io in the build can have the same name.
  const own = name => `${name}@0.0.0`;
  const packages = ['plain', ...programs.filter(name => name !== README).map(packageOf)].flatMap(name => ['-p', own(name)]);
  step('build plain and the examples', () => cargo(['build', ...packages]));
  step('crates come from the packages', () => checkSources(folder, env));
  step('features of mikui-graphics', () => {
    const [plain, starts] = ['plain', 'starts'].map(name =>
      output('cargo', ['tree', '-p', own(name), '-e', 'features', '-i', 'mikui-graphics'], { cwd: project, env }));
    const fault = compareFeatures('mikui-graphics', plain, starts);
    if (fault) throw new Error(fault);
    console.log(`mikui-graphics: ${featuresOf(plain, 'mikui-graphics').join(', ')}`);
  });
  step('build starts', () => cargo(['build', '-p', own('starts')]));
  const binary = join(folder, 'target', 'debug', process.platform === 'win32' ? 'starts.exe' : 'starts');
  const windowed = { ...env };
  delete windowed.HEADLESS;
  delete windowed.MIKUI_APPKIT;
  const failed = programs.filter(name => {
    try {
      step(`start ${name}`, () => run(binary, [name], { cwd: project, env: windowed, timeout: LIMIT, killSignal: 'SIGKILL' }));
      return false;
    } catch (error) {
      console.log(`FAIL ${error.message}`);
      return true;
    }
  });
  if (failed.length) throw new Error(`did not start as expected: ${failed.join(', ')}`);
}

// A Rust that rustup does not manage ignores RUSTUP_TOOLCHAIN.
function checkVersion(cwd, env, wanted) {
  const printed = output('rustc', ['--version'], { cwd, env }).trim();
  console.log(printed);
  if (!isVersion(printed, wanted)) throw new Error(`Rust ${wanted} is needed, and this is ${printed}`);
}

// Compiles every package with the minimum Rust version and no lockfile.
function checkMinimum(folder, minimum) {
  const options = { cwd: join(folder, 'project'), env: minimumEnvironment(outsideEnvironment(folder), minimum) };
  checkVersion(options.cwd, options.env, minimum);
  step(`check the project with Rust ${minimum}`, () => run('cargo', ['check', '--workspace'], options));
}

function isInside(folder, path) {
  const from = relative(folder, path);
  return from === '' || (from !== '..' && !from.startsWith(`..${sep}`) && !isAbsolute(from));
}

function makeFolder() {
  const base = realpathSync(process.env.RUNNER_TEMP || tmpdir());
  if (isInside(realpathSync(root), base)) throw new Error(`the temporary folder ${base} is inside the repository`);
  return mkdtempSync(join(base, 'outside-project-'));
}

// Packs the crates in one command, so that each finds the others, and extracts
// them side by side.
function pack(folder, version, allowDirty) {
  const target = join(folder, 'pack');
  run('cargo', ['package', '--no-verify', '--locked', '--target-dir', target, ...(allowDirty ? ['--allow-dirty'] : []),
    ...PUBLISHED.flatMap(name => ['-p', name])], { cwd: root });
  mkdirSync(join(folder, 'crates'));
  // Relative names: some `tar` reads `D:` as the name of a host.
  for (const name of PUBLISHED) {
    run('tar', ['-xzf', `${name}-${version}.crate`, '-C', '../../crates'], { cwd: join(target, 'package') });
  }
}

// The examples of the list in the folder of `mikui`: `{ name, path }`, the path
// of the source.
function listedExamples(mikui) {
  const list = readList(mikui);
  const faults = formFaults(list);
  if (list.examples.some(({ name }) => [README, 'main', 'visible'].includes(name))) faults.push(`an example has a name of this check`);
  if (faults.length) throw new Error(`${LIST}: ${faults.join('; ')}`);
  return list.examples.map(example => ({ name: example.name, path: join(mikui, fileOf(example)) }));
}

// `pathOf` gives the path of a crate from the workspace, with `/`, and `mikui`
// is the folder of that crate. Returns the names of the programs to start.
function writeProject(folder, version, pathOf, mikui) {
  const project = join(folder, 'project');
  const write = (path, text) => {
    mkdirSync(join(project, path, '..'), { recursive: true });
    writeFileSync(join(project, path), text);
  };
  const examples = listedExamples(mikui);
  const texts = manifests(version, PUBLISHED.map(name => ({ name, path: pathOf(name) })), examples.map(({ name }) => name));
  write('Cargo.toml', texts.workspace);
  write('plain/Cargo.toml', texts.plain);
  write('starts/Cargo.toml', texts.starts);
  // A module of `starts` has no `-` in its name.
  const module = (name, source) => write(`starts/src/${name.replaceAll('-', '_')}.rs`, source + START);
  const readme = firstRustBlock(readFileSync(join(root, 'README.md'), 'utf8'));
  write(`plain/src/bin/${README}.rs`, readme);
  module(README, readme);
  for (const { name, path } of examples) {
    const source = readFileSync(path);
    write(`${packageOf(name)}/Cargo.toml`, texts.examples[name]);
    write(`${packageOf(name)}/src/main.rs`, source);
    module(name, source.toString('utf8'));
  }
  copyFileSync(join(SOURCES, 'main.rs'), join(project, 'starts/src/main.rs'));
  if (process.platform === 'darwin') {
    copyFileSync(join(root, 'crates/graphics/tests/common/visible.rs'), join(project, 'starts/src/visible.rs'));
  }
  return [README, ...examples.map(({ name }) => name)];
}

function sizeOf(path) {
  const found = lstatSync(path);
  if (!found.isDirectory()) return found.size;
  return readdirSync(path).reduce((sum, name) => sum + sizeOf(join(path, name)), 0);
}

function main(args) {
  const unknown = args.filter(arg => !['--minimum', '--allow-dirty', '--keep'].includes(arg));
  if (unknown.length) throw new Error(`unknown argument: ${unknown.join(' ')}`);
  const started = Date.now();
  const { packages } = JSON.parse(output('cargo', ['metadata', '--locked', '--no-deps', '--format-version', '1'], { cwd: root }));
  const crate = name => packages.find(entry => entry.name === name);
  const { version, rust_version: minimum } = crate('mikui');
  const folder = makeFolder();
  console.log(`folder ${folder}`);
  try {
    if (args.includes('--minimum')) {
      const pathOf = name => dirname(crate(name).manifest_path).split(sep).join('/');
      step('write the project', () => writeProject(folder, version, pathOf, pathOf('mikui')));
      checkMinimum(folder, minimum);
    } else {
      step('pack and extract', () => pack(folder, version, args.includes('--allow-dirty')));
      const mikui = join(folder, 'crates', `mikui-${version}`);
      const programs = step('write the project', () => writeProject(folder, version, name => `../crates/${name}-${version}`, mikui));
      checkProject(folder, channelOf(readFileSync(join(root, 'rust-toolchain.toml'), 'utf8')), programs);
    }
  } catch (error) {
    console.log(`FAIL ${error.message}`);
    process.exitCode = 1;
  } finally {
    console.log(`size of the folder: ${(sizeOf(folder) / 1024 ** 3).toFixed(2)} GiB`);
    if (args.includes('--keep')) console.log(`kept ${folder}`);
    else step('remove the folder', () => rmSync(folder, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 }));
    console.log(`${process.exitCode ? 'failed' : 'passed'}, ${Math.round((Date.now() - started) / 1000)} s in all`);
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) main(process.argv.slice(2));
