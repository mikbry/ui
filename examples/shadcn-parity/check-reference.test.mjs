import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { cpSync, mkdtempSync, readFileSync, rmSync, unlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { main } from './check-reference.mjs';
import { digest } from './generate-viewer-examples.mjs';

const here = fileURLToPath(new URL('.', import.meta.url));
const workflows = join(here, '../../.github/workflows');
const stored = JSON.parse(readFileSync(join(here, 'viewer-texts.json'), 'utf8'));

// A copy of the stored files that a test may change.
function copy(t) {
  const directory = mkdtempSync(join(tmpdir(), 'mikui-reference-'));
  t.after(() => rmSync(directory, { recursive: true, force: true }));
  for (const file of ['viewer-texts.json', 'viewer-examples.json', 'viewer-catalogue.json', 'VIEWER-TEXTS.md']) cpSync(join(here, file), join(directory, file));
  for (const file of ['viewer-reference', 'reference', 'fonts', 'images', 'shadcn-source.css', 'tokens.css', 'reference-digests.json']) {
    cpSync(join(here, file), join(directory, file), { recursive: true, filter: source => !/reference\/(node_modules|dist)$/.test(source) });
  }
  return directory;
}

function replace(directory, file, from, to) {
  const content = readFileSync(join(directory, file), 'utf8');
  assert.ok(content.includes(from), `${file} has ${from}`);
  writeFileSync(join(directory, file), content.replace(from, to));
}

async function run(directory, args = [], options = {}) {
  const lines = [];
  const code = await main(args, { directory, log: line => lines.push(line), ...options });
  return { code, output: lines.join('\n') };
}

// A page that gives the stored texts back.
const page = ({ description, examples }) => `---\ndescription: ${JSON.stringify(description).replace(/\\"/g, '"')}\n---\n\n`
  + examples.map(({ name, text }) => `## Example\n\n${text ?? ''}\n\n<ComponentPreview name="${name}" />\n`).join('\n');

// The upstream host: `change` may replace the answer to one request.
function upstream(change = () => undefined) {
  const requests = [];
  const answer = (status, body = '') => ({ ok: status === 200, status, text: async () => body });
  return {
    requests,
    wait: async () => {},
    fetch: async url => {
      const name = url.split('/').at(-1);
      requests.push(name);
      const changed = change(name, requests.filter(request => request === name).length);
      if (changed instanceof Error) throw changed;
      if (typeof changed === 'number') return answer(changed);
      if (changed !== undefined) return answer(200, changed);
      if (name === 'meta.json') return answer(200, JSON.stringify({ pages: [...Object.keys(stored.components), 'button-group', 'form'] }));
      return answer(200, page(stored.components[name.replace('.mdx', '')]));
    },
  };
}

test('the stored reference passes with the network cut off', () => {
  const cut = `data:text/javascript,${encodeURIComponent(`
    import dns from 'node:dns'; import net from 'node:net'; import { syncBuiltinESMExports } from 'node:module';
    const fail = () => { console.error('network used'); process.exit(9); };
    globalThis.fetch = fail; dns.lookup = fail; net.Socket.prototype.connect = fail; syncBuiltinESMExports();`)}`;
  const { status, stdout, stderr } = spawnSync(process.execPath, ['--import', cut, join(here, 'check-reference.mjs')], { encoding: 'utf8' });
  assert.equal(status, 0, stdout + stderr);
  assert.match(stdout, /complete and unchanged/);
  // The same cut stops a command that does use the network.
  assert.equal(spawnSync(process.execPath, ['--import', cut, join(here, 'check-reference.mjs'), '--upstream']).status, 9);
});

test('a change by hand in any stored file fails and names the file', async t => {
  const text = stored.components.accordion.description;
  for (const [file, from, to] of [
    ['viewer-texts.json', text, 'Changed by hand.'],
    ['viewer-texts.json', stored.revision, '0'.repeat(40)],
    ['viewer-texts.json', '"MIT"', '"None"'],
    ['viewer-examples.json', '"accordion-basic"', '"accordion-other"'],
    ['viewer-catalogue.json', '"Alert Dialog"', '"Alert dialog"'],
    ['VIEWER-TEXTS.md', '| Examples |', '| Rows |'],
    ['viewer-reference/examples/accordion-basic.tsx', 'export', ' export'],
    ['viewer-reference/shadcn-tailwind.css', 'height: 0;', 'height: 1px;'],
    ['tokens.css', ':root {', ':root  {'],
    ['images/attachment/workspace.webp', 'RIFF', 'RIFX'],
  ]) {
    const directory = copy(t);
    assert.equal((await run(directory)).code, 0);
    replace(directory, file, from, to);
    const { code, output } = await run(directory);
    assert.equal(code, 1, file);
    assert.ok(output.includes(file), output);
  }
});

test('an added or removed reference file fails until its digest is recorded', async t => {
  const directory = copy(t);
  writeFileSync(join(directory, 'viewer-reference/ui/extra.tsx'), 'export {}');
  unlinkSync(join(directory, 'viewer-reference/examples/accordion-basic.tsx'));
  const { code, output } = await run(directory);
  assert.equal(code, 1);
  assert.match(output, /ui\/extra\.tsx/);
  assert.match(output, /examples\/accordion-basic\.tsx/);
  assert.equal((await run(directory, ['--record'])).code, 0);
  assert.equal((await run(directory)).code, 0);
});

test('the comparison with the pin reads the index and every page', async () => {
  const host = upstream();
  const { code, output } = await run(here, ['--upstream'], host);
  assert.equal(code, 0, output);
  assert.deepEqual([...host.requests].sort(), ['meta.json', ...Object.keys(stored.components).map(id => `${id}.mdx`)].sort());
});

test('a failed download is repeated, and then counts as not reachable, not as different', async () => {
  for (const failure of [503, 429, Error('socket closed')]) {
    const once = upstream((name, request) => name === 'alert.mdx' && request < 3 ? failure : undefined);
    assert.equal((await run(here, ['--upstream'], once)).code, 0);
    assert.equal(once.requests.filter(name => name === 'alert.mdx').length, 3);
    const always = upstream(name => name === 'alert.mdx' ? failure : undefined);
    const { code, output } = await run(here, ['--upstream'], always);
    assert.equal(code, 3);
    assert.match(output, /^not reachable: alert\.mdx/m);
    assert.doesNotMatch(output, /^different/m);
    assert.equal(always.requests.filter(name => name === 'alert.mdx').length, 4);
  }
});

test('an unreachable page does not stop another page from being repeated and compared', async () => {
  const changed = page({ ...stored.components.alert, description: 'Another description.' });
  const { code, output } = await run(here, ['--upstream'], upstream((name, request) =>
    name === 'meta.json' ? 503 : name === 'alert.mdx' ? (request === 1 ? 503 : changed) : undefined));
  assert.equal(code, 1);
  assert.match(output, /^different: .*alert$/m);
  assert.match(output, /^not reachable: meta\.json/m);
});

test('a host that stays down is asked once for each page after the deadline', async () => {
  const host = upstream(() => 503);
  const { code, output } = await run(here, ['--upstream'], { ...host, deadline: 0 });
  assert.equal(code, 3);
  const files = Object.keys(stored.components).length + 1;
  assert.equal(output.match(/^not reachable: /gm).length, files);
  assert.equal(host.requests.length, files);
});

test('a page or an index that differs fails, also when another page is not reachable', async () => {
  const changed = page({ ...stored.components.alert, description: 'Another description.' });
  const pages = [...Object.keys(stored.components), 'new-page'];
  for (const [name, answer, message] of [
    ['alert.mdx', changed, /^different: .*alert$/m],
    ['alert.mdx', 404, /^different: alert\.mdx returned 404$/m],
    ['meta.json', JSON.stringify({ pages }), /^different: .*new-page$/m],
  ]) {
    const { code, output } = await run(here, ['--upstream'], upstream(request => request === name ? answer : request === 'badge.mdx' ? 503 : undefined));
    assert.equal(code, 1);
    assert.match(output, message);
    assert.match(output, /^not reachable: badge\.mdx/m);
  }
});

test('a stored text whose digest was made to match still differs from the pin', async t => {
  const directory = copy(t);
  const changed = structuredClone(stored);
  changed.components.alert.description = 'Changed with its digest.';
  changed.digest = digest(changed);
  writeFileSync(join(directory, 'viewer-texts.json'), JSON.stringify(changed, null, 2) + '\n');
  assert.equal((await run(directory)).code, 0);
  assert.equal((await run(directory, ['--upstream'], upstream())).code, 1);
});

test('CI checks the reference offline, and only its own workflow reads the pinned pages', () => {
  const ci = readFileSync(join(workflows, 'ci.yml'), 'utf8');
  const steps = ci.split('\n').filter(line => !line.trim().startsWith('#')).join('\n');
  assert.match(steps, /run: node examples\/shadcn-parity\/check-reference\.mjs$/m);
  assert.doesNotMatch(steps, /--upstream|generate-viewer-examples\.mjs/);
  // Each job that runs something of the fixture does so with its hosts blocked:
  // by a step of its own, or by the shared setup action.
  const running = steps.split(/^(?=  [\w-]+:$)/m).filter(job => /examples\/shadcn-parity\/|actions\/parity-setup/.test(job));
  assert.equal(running.length, 8, running.map(job => job.split('\n')[0]).join(' '));
  const block = 'examples/shadcn-parity/block-reference-hosts.sh';
  for (const job of running) {
    // The first line that runs something of the fixture, or the shared setup.
    const first = job.split('\n').find(line => /actions\/parity-setup|examples\/shadcn-parity\//.test(line)
      && !/package-lock\.json|^ +path:/.test(line));
    assert.ok(first.includes(block) || first.includes('uses: ./.github/actions/parity-setup'), `${job.split('\n')[0]} ${first}`);
  }
  // The shared action blocks them before anything else that it runs.
  const action = readFileSync(join(workflows, '../actions/parity-setup/action.yml'), 'utf8');
  assert.equal(action.indexOf('examples/shadcn-parity/'), action.indexOf(block));
  assert.ok(action.indexOf(block) < action.indexOf('actions/download-artifact'));
  // The other workflow starts on a schedule, by hand, or on a pull request
  // that changes the pin or what was generated from it. Nothing else.
  const upstreamWorkflow = readFileSync(join(workflows, 'parity-reference.yml'), 'utf8');
  const triggers = upstreamWorkflow.match(/^on:\n([\s\S]*?)^\S/m)[1];
  assert.deepEqual([...triggers.matchAll(/^  (\w+):/gm)].map(match => match[1]), ['schedule', 'workflow_dispatch', 'pull_request']);
  assert.deepEqual([...triggers.matchAll(/^      - (.+)$/gm)].map(match => match[1]), [
    '.github/workflows/parity-reference.yml',
    ...['check-reference.mjs', 'generate-viewer-examples.mjs', 'viewer-catalogue.json', 'viewer-examples.json', 'viewer-texts.json', 'VIEWER-TEXTS.md']
      .map(file => `examples/shadcn-parity/${file}`),
  ]);
});

test('the right-to-left Button Group is the pinned one with logical sides', () => {
  const read = file => readFileSync(join(here, 'viewer-reference', file), 'utf8');
  const converted = read('ui/button-group.tsx')
    .replace(/\b(rounded|border)-([lr])(?=-)/g, (_, kind, side) => `${kind}-${side === 'l' ? 's' : 'e'}`)
    .replace('"./separator"', '"./ui/separator"');
  assert.equal(read('button-group-rtl.tsx').replace(/^(\/\/.*\n)+/, ''), converted);
});
