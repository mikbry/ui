// The Chrome version is written down once, in `.github/chrome-version`, and every
// job that starts a browser takes that Chrome from there.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { chmodSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { delimiter, join } from 'node:path';
import { after, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { decideCode } from './changes.mjs';
import { runLines } from './ci-checks.mjs';
import { ATTEMPTS, warmUp } from '../../examples/shadcn-parity/webgpu-warm-up.mjs';

const root = fileURLToPath(new URL('../../', import.meta.url));
const read = path => readFileSync(root + path, 'utf8');

const FILE = '.github/chrome-version';
const ACTION = '.github/actions/chrome/action.yml';
const CHROME_ACTION = './.github/actions/chrome';
const PARITY_ACTION = './.github/actions/parity-setup';

const WORKFLOWS = readdirSync(`${root}.github/workflows`).filter(name => /\.ya?ml$/.test(name))
  .map(name => `.github/workflows/${name}`);
const ACTIONS = readdirSync(`${root}.github/actions`).map(name => `.github/actions/${name}/action.yml`);

const withoutComments = text => text.split('\n').filter(line => !/^\s*#/.test(line)).join('\n');
const valuesOf = text => Object.fromEntries(withoutComments(text).split('\n').filter(Boolean).map(line => line.split(' ')));

// The steps of each job, each as its own text, as in `toolchain.test.mjs`.
function stepsOfJobs(text) {
  const jobs = new Map();
  let job, indent, inJobs = false, inSteps = false;
  for (const line of withoutComments(text).split('\n')) {
    if (line === 'jobs:') { inJobs = true; continue; }
    if (!inJobs || !line.trim()) continue;
    const header = /^  ([\w-]+):\s*$/.exec(line);
    if (header) {
      jobs.set(header[1], job = []);
      inSteps = false;
    } else if (/^    steps:\s*$/.test(line)) {
      inSteps = true;
      indent = undefined;
    } else if (inSteps) {
      const start = /^( +)- /.exec(line);
      indent ??= start?.[1].length;
      if (line.search(/\S/) < indent) inSteps = false;
      else if (start?.[1].length === indent) job.push(line);
      else job[job.length - 1] += `\n${line}`;
    }
  }
  return jobs;
}

const usesOf = step => /^\s*(?:- )?uses:\s*(\S+)/m.exec(step)?.[1];
const commandsOf = step => runLines(step).map(([, line]) => line);

// What shows that a step starts a browser: `wasm-pack`, the scripts that read
// CHROME_BIN, or Chrome flags for one of them.
const BROWSER_COMMAND = /wasm-pack test\b.*--chrome|run_view_focus\.sh|run-browser-checks\.sh|run-checks\.mjs|compare-viewer\.mjs(?!.*--join)|viewer-lock\.mjs check|measured\/verify\.mjs/;
const startsBrowser = step => /^\s*CHROME_EXTRA_ARGS:/m.test(step) || commandsOf(step).some(line => BROWSER_COMMAND.test(line));

const jobs = WORKFLOWS.flatMap(path => [...stepsOfJobs(read(path))].map(([name, steps]) => ({ path, name, steps })));
const browserJobs = jobs.filter(job => job.steps.some(startsBrowser));

test('the version and the checksums are in the file', () => {
  const values = valuesOf(read(FILE));
  assert.deepEqual(Object.keys(values), ['version', 'chrome-linux64', 'chromedriver-linux64']);
  assert.match(values.version, /^\d+\.\d+\.\d+\.\d+$/);
  for (const name of ['chrome-linux64', 'chromedriver-linux64']) assert.match(values[name], /^[0-9a-f]{64}$/, name);
});

test('no workflow or action names a Chrome version', () => {
  for (const path of [...WORKFLOWS, ...ACTIONS]) assert.doesNotMatch(read(path), /\b\d{2,3}\.0\.\d{4}\.\d+\b/, path);
});

test('no workflow or action looks for the Chrome of the image', () => {
  for (const path of [...WORKFLOWS, ...ACTIONS]) {
    const found = withoutComments(read(path)).split('\n').filter(line => line.includes('google-chrome')).map(line => line.trim());
    assert.deepEqual(found, path === ACTION ? ['for name in chrome google-chrome google-chrome-stable; do'] : [], path);
  }
});

test('the scan finds the jobs that start a browser', () => {
  assert.deepEqual(browserJobs.map(job => job.name).sort(), [
    'browser-scripts', 'measure', 'shadcn-parity-browser', 'shadcn-parity-compare', 'shadcn-parity-lock',
    'shadcn-parity-measured', 'shadcn-parity-reference', 'wasm32-browser-tests',
  ]);
});

test('every job that starts a browser installs the pinned Chrome first', () => {
  assert.ok(stepsOfAction(PARITY_ACTION).some(line => line === `uses: ${CHROME_ACTION}`), PARITY_ACTION);
  for (const { path, name, steps } of browserJobs) {
    const install = steps.findIndex(step => [CHROME_ACTION, PARITY_ACTION].includes(usesOf(step)));
    assert.ok(install >= 0 && install < steps.findIndex(startsBrowser), `${path}: ${name}`);
  }
});

// The warm-up needs Chrome, the Vulkan driver and the build.
const WARM_UP = 'node examples/shadcn-parity/webgpu-warm-up.mjs';

test('a WebGPU adapter is there before the first check that needs one', () => {
  const setup = stepsOfAction(PARITY_ACTION);
  const warmUpAt = setup.indexOf(`run: ${WARM_UP}`);
  for (const earlier of [`uses: ${CHROME_ACTION}`, 'name: Install Mesa/Lavapipe Vulkan ICD (WebGPU adapter)', 'name: Unpack the build']) {
    const at = setup.indexOf(earlier);
    assert.ok(at >= 0 && at < warmUpAt, earlier);
  }
  const webgpuJobs = browserJobs.filter(job => job.steps.some(step => step.includes('--enable-unsafe-webgpu') || step.includes('run-checks.mjs')));
  assert.deepEqual(webgpuJobs.map(job => job.name).sort(),
    ['measure', 'shadcn-parity-browser', 'shadcn-parity-compare', 'shadcn-parity-lock', 'shadcn-parity-measured']);
  for (const { path, name, steps } of webgpuJobs) {
    const ready = steps.findIndex(step => usesOf(step) === PARITY_ACTION || commandsOf(step).includes(WARM_UP));
    assert.ok(ready >= 0 && ready < steps.findIndex(startsBrowser), `${path}: ${name}`);
  }
});

test('the warm-up starts a new browser until one gets an adapter at once', async () => {
  const run = async answers => {
    const lines = [];
    let starts = 0;
    const ok = await warmUp(async () => {
      const answer = answers[starts++] ?? null;
      if (answer instanceof Error) throw answer;
      return answer;
    }, line => lines.push(line));
    return { ok, starts, lines };
  };
  assert.deepEqual(await run(['a b']), { ok: true, starts: 1, lines: ['Start 1 of Chrome: WebGPU adapter a b'] });
  const late = await run([null, new Error('no port'), 'a b']);
  assert.equal(late.ok, true);
  assert.deepEqual(late.lines, ['Start 1 of Chrome: no WebGPU adapter', 'Start 2 of Chrome: no WebGPU adapter: no port', 'Start 3 of Chrome: WebGPU adapter a b']);
  const never = await run([]);
  assert.equal(never.ok, false);
  assert.equal(never.starts, ATTEMPTS);
  assert.match(never.lines.at(-1), /^::error::/);
});

// The lines of an action that use another.
function stepsOfAction(uses) {
  return withoutComments(read(`${uses.slice(2)}/action.yml`)).split('\n').map(line => line.trim().replace(/^- /, ''));
}

test('a change of the version runs CI', () => {
  assert.equal(decideCode([FILE]).code, true);
});

// ---- the script of the action, with stand-ins for what it calls ---------------

const temporary = [];
after(() => temporary.forEach(directory => rmSync(directory, { recursive: true, force: true })));

const VERSION = '1.2.3.4';
const ARCHIVES = ['chrome-linux64', 'chromedriver-linux64'];

// `downloads` fail before one succeeds, of the archive `failing`.
function install({ failing, downloads = 0, wrong, session = VERSION } = {}) {
  const directory = mkdtempSync(join(tmpdir(), 'ci-chrome-'));
  temporary.push(directory);
  const bin = join(directory, 'stand-ins');
  mkdirSync(bin);
  mkdirSync(join(directory, '.github'));
  const sum = name => createHash('sha256').update(name === wrong ? 'another' : `${name}\n`).digest('hex');
  writeFileSync(join(directory, FILE), `# a comment\nversion ${VERSION}\n${ARCHIVES.map(name => `${name} ${sum(name)}\n`).join('')}`);
  const fake = (name, body) => {
    writeFileSync(join(bin, name), `#!/bin/sh\n${body}\n`);
    chmodSync(join(bin, name), 0o755);
  };
  const answer = session === null ? '{"value":{"error":"session not created"}}'
    : JSON.stringify({ value: { sessionId: 's1', capabilities: { browserVersion: session } } });
  // A download writes the name of its archive; the other calls are those of the session.
  fake('curl', `out=
while [ $# -gt 1 ]; do
  [ "$1" = -o ] && out="$2"
  [ "$1" = DELETE ] && echo "DELETE $*" >> calls
  shift
done
echo "$1" >> calls
case "$1" in
  *.zip)
    name="$(basename "$1" .zip)"
    [ "$name" = "${failing}" ] && [ "$(grep -c "/$name.zip$" calls)" -le ${downloads} ] && exit 22
    echo "$name" > "$out" ;;
  */status) while [ ! -s driver.pid ]; do /bin/sleep 0.1; done ;;
  */session) echo '${answer}' ;;
esac`);
  fake('unzip', `name="$(basename "$3" .zip)"
mkdir -p "$5/$name"
program="$5/$name/\${name%-linux64}"
if [ "$name" = chrome-linux64 ]; then
  printf '#!/bin/sh\\necho Chrome ${VERSION}\\n' > "$program"
else
  printf '#!/bin/sh\\n[ "$1" = --version ] && exec echo ChromeDriver\\necho $$ > driver.pid\\nexec /bin/sleep 60\\n' > "$program"
fi
chmod +x "$program"`);
  fake('sudo', 'echo "$*" >> sudo-calls');
  fake('sleep', ':');
  const env = { ...process.env, PATH: `${bin}${delimiter}${process.env.PATH}`, RUNNER_TEMP: join(directory, 'temp'),
    GITHUB_ENV: join(directory, 'env'), GITHUB_PATH: join(directory, 'path') };
  const script = commandsOf(read(ACTION)).join('\n');
  const run = spawnSync('bash', ['-c', script], { cwd: directory, env, encoding: 'utf8', timeout: 60000 });
  const file = name => { try { return readFileSync(join(directory, name), 'utf8'); } catch { return ''; } };
  return { status: run.status, output: run.stdout + run.stderr, directory, file, calls: file('calls').split('\n') };
}

const ended = pid => { try { process.kill(pid, 0); return false; } catch { return true; } };
const downloadsOf = (run, name) => run.calls.filter(call => call.endsWith(`/${VERSION}/linux64/${name}.zip`)).length;

test('the action installs the version of the file and writes the variables', () => {
  const run = install();
  assert.equal(run.status, 0, run.output);
  for (const name of ARCHIVES) assert.equal(downloadsOf(run, name), 1, name);
  const dir = join(run.directory, 'temp', `chrome-${VERSION}`);
  assert.equal(run.file('env'), `CHROME_BIN=${dir}/chrome-linux64/chrome\nCHROMEWEBDRIVER=${dir}/chromedriver-linux64\n`);
  assert.equal(run.file('path'), `${dir}/bin\n`);
  for (const name of ['chrome', 'google-chrome', 'google-chrome-stable', 'chromedriver']) {
    assert.match(run.file('sudo-calls'), new RegExp(`^ln -sfn .* /usr/local/bin/${name}$`, 'm'), name);
  }
  assert.match(run.output, /^Chrome 1\.2\.3\.4$/m);
  assert.match(run.output, /^Processor: .+, \d+ processors$/m);
  assert.ok(run.calls.some(call => call.startsWith('DELETE ') && call.endsWith('/session/s1')), 'the session stays open');
  assert.ok(ended(Number(run.file('driver.pid'))), 'the driver still runs');
});

test('the action tries a failed download again, a few times', () => {
  const recovered = install({ failing: 'chrome-linux64', downloads: 3 });
  assert.equal(recovered.status, 0, recovered.output);
  assert.equal(downloadsOf(recovered, 'chrome-linux64'), 4);
  for (const failing of ARCHIVES) {
    const lost = install({ failing, downloads: 4 });
    assert.equal(lost.status, 1, lost.output);
    assert.equal(downloadsOf(lost, failing), 4);
    assert.match(lost.output, /^::error::.* could not be downloaded/m);
    assert.equal(lost.file('env') + lost.file('path'), '');
  }
});

test('the action fails on a wrong checksum', () => {
  for (const wrong of ARCHIVES) {
    const run = install({ wrong });
    assert.equal(run.status, 1, run.output);
    assert.match(run.output, new RegExp(`^::error::${wrong}\\.zip does not have the SHA-256`, 'm'));
    assert.equal(run.file('env') + run.file('path'), '');
  }
});

test('the action fails when a session gets another version, or none starts', () => {
  for (const session of ['1.2.3.40', '1.2.3', null]) {
    const run = install({ session });
    assert.equal(run.status, 1, run.output);
    assert.match(run.output, /^::error::Expected a session with Chrome 1\.2\.3\.4/m);
    assert.equal(run.file('env') + run.file('path'), '');
    assert.ok(ended(Number(run.file('driver.pid'))), 'the driver still runs');
  }
});
