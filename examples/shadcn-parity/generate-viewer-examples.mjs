// Manual refresh. Read published example embeds, not snippets in installation
// instructions or the component definitions in <ComponentSource>. The same
// pinned index and pages give the viewer its sidebar and texts: what each component is for and what each
// example shows. check-reference.mjs compares the files this writes, offline or
// with the pin. Tests import the extraction without fetching anything.
import { createHash } from 'node:crypto';
import { realpathSync } from 'node:fs';
import { writeFile } from 'node:fs/promises';
import { setTimeout as delay } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { linkUrl, parseText } from './viewer-texts.mjs';

export const revision = 'b37b8de86abf8da35698ac8a0249118959330ed6';
const repository = 'https://github.com/shadcn-ui/ui';
const directory = 'apps/v4/content/docs/components/base';
const docs = `https://raw.githubusercontent.com/shadcn-ui/ui/${revision}/${directory}`;
const license = { name: 'MIT', file: 'viewer-reference/LICENSE.md', copyright: 'Copyright (c) 2023 shadcn' };

// Replaces each fenced code block with as many spaces, keeping line breaks, so
// that nothing in code reads as a heading or a tag and offsets still match.
function maskFences(body) {
  let fence;
  return body.split('\n').map(line => {
    const mark = line.match(/^\s*(`{3,}|~{3,})(.*)$/);
    if (fence) {
      if (mark && mark[1][0] === fence[0] && mark[1].length >= fence.length && !mark[2].trim()) fence = undefined;
      return ' '.repeat(line.length);
    }
    if (!mark) return line;
    fence = mark[1];
    return ' '.repeat(line.length);
  }).join('\n');
}

// Code spans may hold `<Tag />`, `[` or `*`: set them aside before looking for
// markup. A span never crosses a blank line.
function maskSpans(text) {
  const spans = [];
  const masked = text.replace(/(`+)(?!`)((?:(?!\n[ \t]*\n)[\s\S])*?[^`])\1(?!`)/g, span => `\u0001${spans.push(span) - 1}\u0001`);
  return { masked, restore: value => value.replace(/\u0001(\d+)\u0001/g, (_, i) => spans[i].replace(/\s*\n\s*/g, ' ')) };
}

// The stored subset: paragraphs and one-level lists, with `code`, **bold** and
// links. Anything else fails, so that a new pin is reviewed and not garbled.
function assertPlain(text, where) {
  const { masked } = maskSpans(text);
  const rest = masked.replace(/(?<!!)\[[^\[\]\n]+\]\([^()\s]+\)/g, 'link').replace(/\*\*(?=\S)[^*\n]*?\S\*\*/g, 'bold');
  const found = [
    /<\/?[A-Za-z!>][^\n]*/, /[{}][^\n]*/, /^\s*(#{1,6}\s|\||>|=+\s*$|-{3,}\s*$|\+\s|(import|export)\s)[^\n]*/m,
    /^[ \t]+([-*]|\d+\.)\s[^\n]*/m, /[`*\\~\[\]][^\n]*/, /(?<![\w])_[^_\n]+_(?![\w])/, /&#?\w+;/,
  ].map(pattern => rest.match(pattern)?.[0]).find(value => value !== undefined);
  if (found !== undefined) throw Error(`Review text markup for ${where}: ${JSON.stringify(found.slice(0, 80))}`);
  const links = blocks => blocks.forEach(node => {
    if (node.type === 'link' && !linkUrl(node.href, 'https://ui.shadcn.com/docs/')) throw Error(`Review link ${node.href} for ${where}`);
    links(node.children ?? node.items?.flatMap(item => item) ?? []);
  });
  links(parseText(text));
}

const isItem = line => /^([-*]|\d+\.)\s+\S/.test(line);

// Joins soft-wrapped lines. A list keeps one line per item.
function joinLines(paragraph) {
  const lines = [];
  for (const line of paragraph.split('\n')) {
    if (!line.trim()) continue;
    if (isItem(line)) lines.push(line.trim().replace(/^\*\s+/, '- ').replace(/^(-|\d+\.)\s+/, '$1 '));
    // An indented marker is a nested list, which the checks then reject.
    else if (/^\s+([-*]|\d+\.)\s/.test(line)) lines.push(line.trimEnd());
    // A heading underline or a rule stays on its own line, for the same reason.
    else if (/^\s*(=+|-{3,})\s*$/.test(line)) lines.push(line.trim());
    else if (lines.length) lines[lines.length - 1] += ' ' + line.trim();
    else lines.push(line.trim());
  }
  return lines.join('\n');
}

// The prose of one segment: everything in it that is not code, an import, a
// side note, an install step or a plain wrapper.
function prose(segment, dropped) {
  const fenceMask = maskFences(segment).split('\n');
  const FENCE = '\u0002';
  let inFence = false;
  const lines = segment.split('\n').map((line, i) => {
    const code = fenceMask[i] !== line;
    const starts = code && !inFence;
    // Blank lines inside a fence are unchanged by the mask but still code.
    inFence = code || (inFence && !line.trim());
    return starts ? `\n${FENCE}\n` : code ? '' : line;
  });
  const { masked, restore } = maskSpans(lines.join('\n'));
  const text = masked
    .replace(/<Steps\b[\s\S]*$/, '')
    .replace(/<Callout\b(?:(?!<Callout\b)[\s\S])*?<\/Callout>/g, '\n\n')
    .replace(/^import\s+(?:[\w*{}\s,]+?\sfrom\s+)?["'][^"'\n]+["'];?[ \t]*$/gm, '')
    .replace(/<\/?(?:figure|div)\b[^<>]*>/g, '\n\n');
  const paragraphs = [];
  for (const block of text.split(/\n[ \t]*\n/)) {
    const paragraph = block.trim() === FENCE ? FENCE : joinLines(block);
    if (paragraph === FENCE) {
      // It only introduced the code that is left out.
      const previous = paragraphs.at(-1);
      if (previous?.endsWith(':')) dropped.push(restore(paragraphs.pop()));
    }
    if (paragraph) paragraphs.push(paragraph);
  }
  return restore(paragraphs.filter(paragraph => paragraph !== FENCE).join('\n\n'));
}

// One page: its description and, per <ComponentPreview> in page order, the
// text that introduces it.
export function extractPage(id, page) {
  const front = page.match(/^---\r?\n([\s\S]*?)\r?\n---\r?\n/);
  const description = front?.[1].match(/^description:[ \t]*(.*)$/m)?.[1].trim().replace(/^(["'])([\s\S]*)\1$/, '$2');
  if (!description || /^[>|]/.test(description)) throw Error(`Review the description of ${id}`);
  assertPlain(description, `${id} description`);
  const body = page.slice(front[0].length).replace(/\r\n/g, '\n');
  const masked = maskFences(body);
  const previews = [...masked.matchAll(/<ComponentPreview\b(?:[^>"]|"[^"]*")*?\/>/g)];
  if (!previews.length || previews.length !== body.match(/<ComponentPreview\b/g)?.length) throw Error(`Review preview markup for ${id}`);
  const headings = [...masked.matchAll(/^#{1,6}[ \t].*$/gm)];
  const dropped = [];
  let end = 0;
  const examples = previews.map(preview => {
    const name = preview[0].match(/\bname="([^"]+)"/)?.[1];
    if (!name) throw Error(`Review preview markup for ${id}`);
    const where = `${id} ${name}`;
    const heading = headings.filter(h => h.index >= end && h.index < preview.index).at(-1);
    const start = heading ? heading.index + heading[0].length : end;
    end = preview.index + preview[0].length;
    let text;
    const figure = masked.lastIndexOf('<figure', preview.index);
    if (figure >= 0 && !masked.slice(figure, preview.index).includes('</figure>')) {
      const close = masked.indexOf('</figure>', end);
      if (close < 0) throw Error(`Review figure markup for ${where}`);
      const caption = body.slice(figure, close).match(/<figcaption\b[^>]*>([\s\S]*?)<\/figcaption>/);
      if (caption) text = prose(caption[1], dropped);
      end = close + '</figure>'.length;
    }
    text ??= prose(body.slice(start, preview.index), dropped);
    if (text) assertPlain(text, where);
    return { name, text: text || null };
  });
  return { description, examples, dropped };
}

export function digest({ revision, source, components }) {
  return createHash('sha256').update(JSON.stringify({ revision, source, components })).digest('hex');
}

export function textsFile(components) {
  const source = { repository, directory, url: `${repository}/tree/${revision}/${directory}` };
  return { revision, source, license, components, digest: digest({ revision, source, components }) };
}

export function textsReport({ revision, source, license, components }) {
  const pages = Object.entries(components);
  const examples = pages.flatMap(([, page]) => page.examples);
  const without = pages.map(([id, page]) => [id, page.examples.filter(example => !example.text)]).filter(([, list]) => list.length);
  const missing = without.reduce((total, [, list]) => total + list.length, 0);
  return `# Viewer texts

Generated by \`generate-viewer-examples.mjs\`. Do not edit.

- Source: [${source.directory}](${source.url}) in ${source.repository}
- Revision: \`${revision}\`
- License: ${license.name}, ${license.copyright} ([license](${license.file}))

| | With a text | Without | Total |
| --- | ---: | ---: | ---: |
| Component descriptions | ${pages.filter(([, page]) => page.description).length} | ${pages.filter(([, page]) => !page.description).length} | ${pages.length} |
| Examples | ${examples.length - missing} | ${missing} | ${examples.length} |

## Examples without a text

The upstream page has no text for these, so their rows show none.

${without.map(([id, list]) => `- ${id} (${list.length}): ${list.map(example => '`' + example.name + '`').join(', ')}`).join('\n')}
`;
}

// One file of the pinned docs directory. A slow or busy host is tried again a
// few times, until the deadline. The error says whether the host was `unreachable`: a page that it
// answers is missing is not.
export async function fetchPinned(name, { fetch = globalThis.fetch, wait = delay, attempts = 4, deadline = Infinity } = {}) {
  for (let attempt = 1; ; attempt++) {
    let failure;
    try {
      const response = await fetch(`${docs}/${name}`, { signal: AbortSignal.timeout(30000) });
      if (response.ok) return await response.text();
      failure = Error(`${name} returned ${response.status}`);
      failure.unreachable = response.status !== 404 && response.status !== 410;
    } catch (error) {
      failure = Error(`${name}: ${error.cause?.code ?? error.message}`, { cause: error });
      failure.unreachable = true;
    }
    if (!failure.unreachable || attempt >= attempts || Date.now() >= deadline) throw failure;
    await wait(1000 * 2 ** (attempt - 1));
  }
}

// Pages of the pinned index that the viewer leaves out.
const leftOut = {
  'button-group': 'shown inside Button',
  form: 'in the index, but without a page',
};

// The sidebar file for the pinned index, in alphabetical order.
export function catalogueFile(index) {
  const label = id => id.split('-').map(word =>
    word === 'otp' ? 'OTP' : word[0].toUpperCase() + word.slice(1)).join(' ');
  const entries = JSON.parse(index).pages.filter(id => !Object.hasOwn(leftOut, id)).map(id => ({ id, label: label(id) }))
    .sort((a, b) => a.label.localeCompare(b.label, 'en'));
  return JSON.stringify(entries, null, 2) + '\n';
}

// Calls `read` for each id, five at a time.
export async function inBatches(ids, read) {
  const results = [];
  for (let index = 0; index < ids.length; index += 5) results.push(...await Promise.all(ids.slice(index, index + 5).map(read)));
  return results;
}

// The files that hold what the pages say.
export function textFiles(components) {
  const texts = textsFile(components);
  const pages = Object.fromEntries(Object.entries(components).map(([id, page]) => [id, page.examples.map(example => example.name)]));
  return {
    'viewer-examples.json': JSON.stringify({ revision, pages }, null, 2) + '\n',
    'viewer-texts.json': JSON.stringify(texts, null, 2) + '\n',
    'VIEWER-TEXTS.md': textsReport(texts),
    'viewer-catalogue.json': catalogueFile(JSON.stringify({ pages: Object.keys(components) })),
  };
}

async function main() {
  const file = name => new URL(name, import.meta.url);
  const catalogue = JSON.parse(catalogueFile(await fetchPinned('meta.json')));
  const components = {};
  const pages = await inBatches(catalogue.map(({ id }) => id), async id => [id, extractPage(id, await fetchPinned(`${id}.mdx`))]);
  for (const [id, { description, examples, dropped }] of pages) {
    components[id] = { description, examples };
    for (const paragraph of dropped) console.log(`${id}: left out, it only introduces code: ${paragraph}`);
  }
  for (const [name, content] of Object.entries(textFiles(components))) await writeFile(file(name), content);
}

if (process.argv[1] && realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url))) {
  // This command writes, so an argument it does not know must not start it.
  if (process.argv.length > 2) throw Error('This command only refreshes the files. To compare them, run check-reference.mjs');
  await main();
}
