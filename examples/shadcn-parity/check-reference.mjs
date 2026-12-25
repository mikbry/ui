// Checks the stored copy of the upstream reference.
//
//   node check-reference.mjs             the stored files against each other and
//                                        their digests; needs no network
//   node check-reference.mjs --record    writes the digests of viewer-reference/
//                                        after an intended change there
//   node check-reference.mjs --upstream  the stored texts, examples and catalogue
//                                        against the pinned upstream pages
//
// Exit codes: 0 the same, 1 different, 3 the pages could not be read. CI runs
// the first form on every change. Only parity-reference.yml runs the last one.
import { createHash } from 'node:crypto';
import { readdirSync, readFileSync, realpathSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { catalogueFile } from './generate-viewer-catalogue.mjs';
import { extractPage, fetchPinned, inBatches, textFiles } from './generate-viewer-examples.mjs';

const here = fileURLToPath(new URL('.', import.meta.url));
const digestsFile = 'viewer-reference/digests.json';
// What came from upstream, with the changes that viewer-reference/README.md
// lists. The files that only assemble the page are not part of it.
const vendored = ['assets', 'examples', 'ui', 'upstream', 'vendor',
  'language-selector.tsx', 'reference.css', 'rhea-blue.css', 'shadcn-tailwind.css'];
// Pages of the pinned index that the catalogue leaves out.
const leftOut = {
  'button-group': 'shown inside Button',
  form: 'in the index, but without a page',
};

const json = value => JSON.stringify(value, null, 2) + '\n';

export function referenceDigests(directory = here) {
  const files = vendored.flatMap(name => name.includes('.') ? [name]
    : readdirSync(join(directory, 'viewer-reference', name), { recursive: true, withFileTypes: true })
      .filter(entry => entry.isFile() && entry.name !== '.DS_Store')
      .map(entry => join(entry.parentPath, entry.name).slice(join(directory, 'viewer-reference').length + 1).replaceAll('\\', '/')));
  return Object.fromEntries(files.sort().map(file =>
    [file, createHash('sha256').update(readFileSync(join(directory, 'viewer-reference', file))).digest('hex')]));
}

// The entries that differ between two objects.
const differing = (before = {}, after = {}) => Object.keys({ ...before, ...after })
  .filter(key => JSON.stringify(before[key]) !== JSON.stringify(after[key]));

// Every stored file follows from the texts, so a change in one of them alone
// shows. The digest inside viewer-texts.json covers the texts themselves.
export function storedProblems(directory = here) {
  const read = name => readFileSync(join(directory, name), 'utf8');
  const problems = [];
  const { components } = JSON.parse(read('viewer-texts.json'));
  const expected = { ...textFiles(components), 'viewer-catalogue.json': json(catalogueFile(Object.keys(components))) };
  for (const [name, content] of Object.entries(expected)) {
    if (read(name) !== content) problems.push(`${name} was changed by hand, or does not belong to the pin and the stored texts. Run generate-viewer-examples.mjs`);
  }
  for (const file of differing(JSON.parse(read(digestsFile)), referenceDigests(directory))) {
    problems.push(`viewer-reference/${file} does not match its digest. If the change is intended, run check-reference.mjs --record`);
  }
  return problems;
}

// Reads every page before it decides: one page that cannot be read must not
// hide another that differs.
export async function upstreamProblems(directory = here, options = {}) {
  const read = name => JSON.parse(readFileSync(join(directory, name), 'utf8'));
  const { components } = read('viewer-texts.json');
  const catalogue = read('viewer-catalogue.json').map(({ id }) => id);
  const different = [], unreachable = [];
  const attempt = async (name, compare) => {
    try {
      // Once a file has failed all its attempts the host is down: ask for the
      // others once, so that the report comes before the job runs out of time.
      const problem = compare(await fetchPinned(name, unreachable.length ? { ...options, attempts: 1 } : options));
      if (problem) different.push(problem);
    } catch (error) {
      (error.unreachable ? unreachable : different).push(error.message);
    }
  };
  await attempt('meta.json', text => {
    const pages = JSON.parse(text).pages.filter(id => !(id in leftOut));
    const changed = [...pages.filter(id => !catalogue.includes(id)), ...catalogue.filter(id => !pages.includes(id))];
    return changed.length ? `viewer-catalogue.json differs from the pinned index: ${changed.join(', ')}` : undefined;
  });
  await inBatches([...new Set([...catalogue, ...Object.keys(components)])], id => attempt(`${id}.mdx`, text => {
    const { description, examples } = extractPage(id, text);
    if (JSON.stringify(components[id]) !== JSON.stringify({ description, examples })) return `viewer-texts.json differs from the pinned page ${id}`;
  }));
  return { different, unreachable };
}

export async function main(args, { directory = here, log = console.log, ...options } = {}) {
  if (args.length > 1 || (args[0] && !['--record', '--upstream'].includes(args[0]))) throw Error(`Unknown arguments: ${args.join(' ')}`);
  if (args[0] === '--record') {
    writeFileSync(join(directory, digestsFile), json(referenceDigests(directory)));
    return 0;
  }
  // The stored files must agree first, so that comparing the texts and the
  // catalogue with the pin also covers the files that follow from them.
  const stored = storedProblems(directory);
  for (const problem of stored) log(`different: ${problem}`);
  if (args[0] !== '--upstream') {
    if (!stored.length) log('The stored reference is complete and unchanged.');
    return stored.length ? 1 : 0;
  }
  const { different, unreachable } = await upstreamProblems(directory, options);
  for (const problem of different) log(`different: ${problem}`);
  for (const problem of unreachable) log(`not reachable: ${problem}`);
  if (stored.length || different.length) return 1;
  if (unreachable.length) return 3;
  log('The stored reference matches the pinned pages.');
  return 0;
}

// Real paths: through a linked directory, the check must not pass without running.
if (process.argv[1] && realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url))) {
  process.exitCode = await main(process.argv.slice(2));
}
