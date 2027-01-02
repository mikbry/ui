// The workflow and the repository against the two scripts.
import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, posix } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { covers, EXCEPTIONS, isDocument } from './changes.mjs';
import { GATES } from './ci-result.mjs';
import { TESTED_JOBS } from './tested.mjs';

const root = fileURLToPath(new URL('../../', import.meta.url));
const read = path => readFileSync(root + path, 'utf8');
const tracked = execFileSync('git', ['ls-files', '-z'], { cwd: root, encoding: 'utf8', maxBuffer: 256 * 1024 * 1024 })
  .split('\0').filter(Boolean);
const trackedSet = new Set(tracked);

// ---- the workflow ----------------------------------------------------------

const workflow = read('.github/workflows/ci.yml');

// The job-level keys of each job (four spaces), with the lines below each key.
function parseJobs(text) {
  const jobs = new Map();
  let job, key, inJobs = false;
  for (const line of text.split('\n')) {
    if (line === 'jobs:') { inJobs = true; continue; }
    if (!inJobs || /^\s*(#|$)/.test(line)) continue;
    let match;
    if ((match = /^  ([\w-]+):\s*$/.exec(line))) jobs.set(match[1], job = new Map());
    else if ((match = /^    ([\w-]+):\s*(.*?)\s*$/.exec(line))) job.set(match[1], key = { value: match[2], below: [] });
    else key.below.push(line);
  }
  return jobs;
}

function needsOf(job) {
  const needs = job.get('needs');
  if (!needs) return [];
  if (needs.value.startsWith('[')) return needs.value.slice(1, -1).split(',').map(name => name.trim());
  if (needs.value) return [needs.value];
  return needs.below.map(line => /^      - ([\w-]+)\s*$/.exec(line)[1]);
}

const jobs = parseJobs(workflow);
const others = [...jobs.keys()].filter(name => name !== 'ci-result');

test('the parser finds the jobs', () => {
  assert.ok(jobs.size >= 20, `found ${jobs.size} jobs`);
});

test('`ci-result` needs every other job, comes last and always runs', () => {
  const result = jobs.get('ci-result');
  assert.equal([...jobs.keys()].at(-1), 'ci-result');
  assert.deepEqual(needsOf(result).sort(), [...others].sort());
  assert.equal(result.get('name').value, 'ci-result');
  assert.equal(result.get('if').value, '${{ always() }}');
});

test('the table names the jobs of the workflow', () => {
  assert.deepEqual(Object.keys(GATES).sort(), [...others].sort());
});

test('a job in parts runs each of its parts', () => {
  let found = 0;
  for (const [name, job] of jobs) {
    const text = [...job.values()].flatMap(key => key.below).join('\n');
    for (const [, count] of text.matchAll(/\$\{\{ matrix\.part \}\}\/(\d+)/g)) {
      const parts = /^ +part: \[(.*)\]$/m.exec(text)?.[1].split(',').map(Number);
      assert.deepEqual(parts, Array.from({ length: Number(count) }, (_, i) => i + 1), name);
      found++;
    }
  }
  assert.ok(found >= 2, `found ${found} jobs in parts`);
});

// Jobs that need more than `changes`: what they wait for, and which of those
// must have succeeded.
const PARITY_BUILD = 'shadcn-parity-build';
const usesBuild = { needs: ['changes', PARITY_BUILD], success: [PARITY_BUILD] };
const NEEDS_MORE = {
  'shadcn-parity-browser': usesBuild,
  'shadcn-parity-measured': usesBuild,
  'shadcn-parity-reference': usesBuild,
  'shadcn-parity-compare': usesBuild,
  'shadcn-parity-lock': usesBuild,
  // Not `success` of the comparison: the join has to say which part is missing.
  'shadcn-parity-compare-table': { needs: ['changes', PARITY_BUILD, 'shadcn-parity-compare'], success: [PARITY_BUILD] },
};

// What each gate of the table is in the `if:` of a job.
const condition = (gate, job) => {
  if (gate === 'tested') return `!contains(needs.changes.outputs.tested, '|${job}|')`;
  if (gate === 'reference') return "needs.changes.outputs.reference != 'none'";
  return `needs.changes.outputs.${gate} != 'false'`;
};

test('each `if:` has the gates of the table, and runs when `changes` failed', () => {
  for (const name of others) {
    const job = jobs.get(name);
    const gates = GATES[name];
    if (gates.length === 0) {
      assert.equal(job.get('if'), undefined, `${name} has no gate in the table`);
      continue;
    }
    const { needs, success } = NEEDS_MORE[name] ?? { needs: ['changes'], success: [] };
    const conditions = [
      ...gates.map(gate => condition(gate, name)),
      ...success.map(other => `needs.${other}.result == 'success'`),
    ];
    assert.equal(job.get('if')?.value, `\${{ !cancelled() && ${conditions.join(' && ')} }}`, name);
    assert.deepEqual(needsOf(job), needs, name);
  }
});

test('only a pull request run is cancelled, and only by one of the same pull request', () => {
  const block = /^concurrency:\n((?:  .*\n)+)/m.exec(workflow)[1];
  assert.equal(block,
    "  group: ${{ github.workflow }}-${{ github.event_name == 'pull_request' && format('pr-{0}', github.event.pull_request.number) || github.run_id }}\n"
    + "  cancel-in-progress: ${{ github.event_name == 'pull_request' }}\n");
  assert.match(workflow, /^    types: \[opened, synchronize, reopened, labeled\]$/m);
});

test('every test file of the scripts is run', () => {
  const steps = jobs.get('ci-scripts').get('steps').below.join('\n');
  assert.match(steps, /run: node --test \.github\/scripts\/\*\.test\.mjs$/m);
  // The pattern does not reach into folders.
  for (const path of tracked.filter(path => path.startsWith('.github/scripts/') && path.endsWith('.test.mjs'))) {
    assert.equal(posix.dirname(path), '.github/scripts', path);
  }
});

test('exactly the jobs of `TESTED_JOBS` have the `tested` gate, each with its own name', () => {
  const gated = [...jobs].flatMap(([name, job]) => [...(job.get('if')?.value ?? '').matchAll(/outputs\.tested, '\|([^']*)\|'/g)]
    .map(([, named]) => [name, named]));
  assert.deepEqual(gated, others.filter(name => TESTED_JOBS.includes(name)).map(name => [name, name]));
  assert.equal(gated.length, TESTED_JOBS.length);
});

const below = (job, key) => jobs.get(job).get(key).below.map(line => line.trim());

test('the night run and the run by hand, which takes no input', () => {
  const on = /^on:\n((?:(?:  .*)?\n)+)/m.exec(workflow)[1].split('\n').filter(line => line && !/^\s*#/.test(line));
  assert.deepEqual(on.filter(line => /^  \S/.test(line)), ['  push:', '  pull_request:', '  schedule:', '  workflow_dispatch:']);
  assert.deepEqual(on.slice(on.indexOf('  schedule:')), ['  schedule:', "    - cron: '17 1 * * *'", '  workflow_dispatch:']);
});

test('`changes` may read the runs of a pull request, and publishes its outputs', () => {
  assert.deepEqual(below('changes', 'permissions'), ['contents: read', 'pull-requests: read', 'actions: read']);
  assert.deepEqual(below('changes', 'outputs'), ['code', 'full-matrix', 'scripts', 'packages', 'tested', 'reference']
    .map(name => `${name}: \${{ steps.decide.outputs.${name} }}`));
});

test('the record is made in a pull request run only, and may fail', () => {
  const steps = below('changes', 'steps').join('\n').split(/\n(?=- )/);
  const [record, upload] = steps.slice(-2);
  assert.match(record, /^- id: record\nif: github\.event_name == 'pull_request'\ncontinue-on-error: true\nrun: \|\n/);
  assert.match(record, /\nnode \.github\/scripts\/tested\.mjs record\necho "\$GITHUB_SHA" > "\$RUNNER_TEMP\/tested\.txt"$/);
  assert.equal(upload, [
    "- if: github.event_name == 'pull_request' && steps.record.outcome == 'success'",
    'continue-on-error: true',
    'uses: actions/upload-artifact@v4',
    'with:',
    'name: ${{ steps.record.outputs.name }}',
    'path: ${{ runner.temp }}/tested.txt',
    'overwrite: true',
    'retention-days: 90',
  ].join('\n'));
});

test('the growth checks compare with the commit before a push, and else with the first parent', () => {
  const bases = below('shadcn-parity-lock', 'steps').filter(line => line.startsWith('BASE:'));
  const base = "BASE: ${{ github.event_name == 'push' && github.event.before || 'HEAD^1' }}";
  assert.deepEqual(bases, [base, base]);
});

// The step itself, with a measuring that only notes what it was asked.
test('the reference step leaves a spec out only on a clear `no`', () => {
  const steps = below('shadcn-parity-reference', 'steps').join('\n').split(/\n(?=- )/);
  const step = steps.find(text => text.startsWith('- name: Measuring the reference twice'));
  assert.match(step, /\nREFERENCE: \$\{\{ needs\.changes\.outputs\.reference \}\}\n/);
  const script = step.slice(step.indexOf('run: |\n') + 'run: |\n'.length);
  const directory = mkdtempSync(join(tmpdir(), 'ci-step-'));
  try {
    const measured = join(directory, 'examples/shadcn-parity/measured');
    mkdirSync(join(measured, 'shadcn-nova'), { recursive: true });
    for (const name of ['badge', 'card', 'Odd']) writeFileSync(join(measured, `shadcn-nova/${name}.spec.json`), '{}');
    writeFileSync(join(measured, 'measure.mjs'),
      "import { appendFileSync } from 'node:fs';\nappendFileSync(process.env.ASKED, `${process.argv[3]}\\n`);\n");
    // Measured twice each, in part 3.
    const run = (reference, workspace = root) => {
      const asked = join(directory, 'asked');
      writeFileSync(asked, '');
      const result = spawnSync('bash', ['-c', script.replaceAll('${{ matrix.part }}', '3')], {
        cwd: directory,
        encoding: 'utf8',
        env: { ...process.env, ASKED: asked, RUNNER_TEMP: directory, GITHUB_WORKSPACE: workspace, REFERENCE: reference },
      });
      assert.equal(result.status, 0, result.stderr);
      return { asked: [...new Set(readFileSync(asked, 'utf8').split('\n').filter(Boolean))].sort(), log: result.stdout };
    };
    // A name that the command does not take is measured.
    const some = run('|tool|shadcn-nova/card|');
    assert.deepEqual(some.asked, ['Odd', 'card']);
    assert.equal(some.log, 'Left out, as no change reaches it: shadcn-nova/badge\n');
    assert.deepEqual(run('|tool|').asked, ['Odd']);
    for (const value of ['all', '', 'unknown']) assert.deepEqual(run(value).asked, ['Odd', 'badge', 'card'], value);
    // A script that does not load.
    assert.deepEqual(run('|tool|', directory).asked, ['Odd', 'badge', 'card']);
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
});

// ---- documents that are inputs ---------------------------------------------

// Strings and names of Rust source, without its comments.
function rustTokens(text) {
  const pattern = /\/\/[^\n]*|\/\*|b?r(#*)"([\s\S]*?)"\1|b?"((?:\\[\s\S]|[^"\\])*)"|'(?:\\[^\n]+?|[^'\\\n])'|([A-Za-z_]\w*)|(\S)/g;
  const tokens = [];
  let match;
  while ((match = pattern.exec(text))) {
    const [all, , raw, string, name, mark] = match;
    if (all === '/*') {
      // Block comments nest.
      const ends = /\/\*|\*\//g;
      ends.lastIndex = pattern.lastIndex;
      let depth = 1, end;
      while (depth && (end = ends.exec(text))) depth += end[0] === '/*' ? 1 : -1;
      pattern.lastIndex = depth ? text.length : ends.lastIndex;
    } else if (raw !== undefined || string !== undefined) tokens.push({ string: raw ?? string });
    else if (name) tokens.push({ name });
    else if (mark) tokens.push({ mark });
  }
  return tokens;
}

// The argument of every `include_str!` and `include_bytes!`, as parts: text,
// `{ manifest }` for CARGO_MANIFEST_DIR and `{ any }` for a macro argument.
// A form that is not understood throws.
function embeds(text) {
  const tokens = rustTokens(text);
  const found = [];
  for (let i = 0; i < tokens.length; i++) {
    if (!['include_str', 'include_bytes'].includes(tokens[i].name) || tokens[i + 1]?.mark !== '!') continue;
    let at = i + 2;
    const fail = () => { throw new Error(`cannot resolve ${tokens[i].name}! near token ${at}`); };
    const take = mark => (tokens[at]?.mark === mark ? ++at : 0);
    const expect = mark => take(mark) || fail();
    const open = () => take('(') || take('[') || take('{') || fail();
    const close = () => { take(','); take(')') || take(']') || take('}') || fail(); };
    const part = () => {
      const token = tokens[at++];
      if (token?.string !== undefined) return token.string;
      if (token?.mark === '$' && tokens[at]?.name) { at++; return { any: true }; }
      if (token?.name === 'env') {
        expect('!'); open();
        if (tokens[at++]?.string !== 'CARGO_MANIFEST_DIR') fail();
        close();
        return { manifest: true };
      }
      return fail();
    };
    open();
    const parts = [];
    if (tokens[at]?.name === 'concat') {
      at++; expect('!'); open();
      do parts.push(part());
      while (take(',') && tokens[at]?.mark !== ')');
      close();
    } else {
      parts.push(part());
    }
    close();
    found.push(parts);
  }
  return found;
}

const manifestDirectory = file => {
  let directory = posix.dirname(file);
  while (directory !== '.' && !trackedSet.has(`${directory}/Cargo.toml`)) directory = posix.dirname(directory);
  return directory;
};

// The tracked files that one embed of `file` names.
function embedded(file, parts) {
  const fromManifest = parts[0]?.manifest;
  const base = fromManifest ? manifestDirectory(file) : posix.dirname(file);
  const escape = value => value.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const rest = fromManifest ? parts.slice(1) : parts;
  assert.ok(rest.every(part => typeof part === 'string' || part.any), `${file}: CARGO_MANIFEST_DIR is not first`);
  // A marker that no path contains stands for a macro argument.
  const joined = rest.map(part => (typeof part === 'string' ? part : '\0')).join('');
  const path = posix.normalize(fromManifest ? `${base}/${joined}` : posix.join(base, joined));
  const pattern = new RegExp(`^${path.split('\0').map(escape).join('[^/]*')}$`);
  return tracked.filter(candidate => pattern.test(candidate));
}

test('the scan reads every form it claims to', () => {
  const source = `
    // include_str!("comment.md")
    /* /* include_str!("nested.md") */ include_str!("block.md") */
    const A: &str = include_str!(
        "a.md",
    );
    let b = include_bytes![concat!(env!("CARGO_MANIFEST_DIR"), "/b.png")];
    let c = include_bytes!(concat!("c-", $name, ".ttf"));
    let text = r#"include_str!("in a string.md")"#;
    fn f<'a>(x: &'a str) { let quote = '"'; }
    let d = include_str!("d.md");
  `;
  assert.deepEqual(embeds(source), [
    ['a.md'], [{ manifest: true }, '/b.png'], ['c-', { any: true }, '.ttf'], ['d.md'],
  ]);
  assert.throws(() => embeds('include_str!(PATH)'), /cannot resolve/);
  assert.throws(() => embeds('include_str!(concat!(env!("OUT_DIR"), "/x"))'), /cannot resolve/);
});

test('no embedded file is a document', () => {
  let count = 0;
  for (const file of tracked.filter(path => path.endsWith('.rs'))) {
    for (const parts of embeds(read(file))) {
      const targets = embedded(file, parts);
      assert.ok(targets.length > 0, `${file}: an embed names no tracked file: ${JSON.stringify(parts)}`);
      for (const target of targets) assert.equal(isDocument(target), false, `${file} embeds ${target}`);
      count++;
    }
  }
  assert.ok(count >= 150, `resolved only ${count} embeds`);
});

// Literals that name a document which is not read: [file, literal, document, why].
const NOT_INPUTS = [
  ['examples/shadcn-parity/build-viewer-sources.mjs', 'README.md', 'examples/shadcn-parity/README.md',
    'appended to the viewer-reference folder, which is an exception'],
];

// Test data of these scripts: names of paths, not files that are read.
const OWN_TESTS = new Set(['.github/scripts/changes.test.mjs', '.github/scripts/ci.test.mjs']);

function markdownLiterals(file) {
  const text = read(file);
  if (file.endsWith('.rs')) return rustTokens(text).map(token => token.string).filter(value => value?.endsWith('.md'));
  const code = text.split('\n').filter(line => !/^\s*(\/\/|\/?\*|#)/.test(line)).join('\n');
  return [...code.matchAll(/(["'`])([^"'`\n]*\.md)\1/g)].map(match => match[2]);
}

test('no file that a script or test names is a document', () => {
  const scanned = tracked.filter(path => /^(crates|examples|bindings|scripts|\.github)\/.*\.(mjs|js|sh|py|rs)$/.test(path)
    && !OWN_TESTS.has(path));
  const unused = new Set(NOT_INPUTS);
  let count = 0;
  for (const file of scanned) {
    for (const literal of markdownLiterals(file)) {
      // Of a template, what follows its last value.
      const value = literal.slice(literal.lastIndexOf('}') + 1);
      const relative = value.replace(/^\//, '');
      const candidates = new Set([posix.join(posix.dirname(file), relative), posix.normalize(relative)]);
      if (value.startsWith('/')) candidates.add(posix.join(manifestDirectory(file), relative));
      for (const target of candidates) {
        if (!trackedSet.has(target)) continue;
        count++;
        if (!isDocument(target)) continue;
        const known = NOT_INPUTS.find(entry => entry[0] === file && entry[1] === literal && entry[2] === target);
        assert.ok(known, `${file} names "${literal}": add ${target} to EXCEPTIONS, or to NOT_INPUTS with a reason`);
        unused.delete(known);
      }
    }
  }
  assert.ok(count >= 10, `resolved only ${count} literals`);
  assert.deepEqual([...unused], [], 'entries of NOT_INPUTS that match nothing');
});

test('every file with a stored digest is code', () => {
  const digests = Object.keys(JSON.parse(read('examples/shadcn-parity/reference-digests.json')));
  assert.ok(digests.length >= 100);
  for (const name of digests) assert.equal(isDocument(`examples/shadcn-parity/${name}`), false, name);
});

test('every exception still names a tracked file', () => {
  for (const entry of EXCEPTIONS) {
    assert.ok(tracked.some(path => covers(entry, path)), entry);
  }
});
