// Manual refresh. Read published example embeds, not snippets in installation
// instructions or the component definitions in <ComponentSource>. The same
// pages give the viewer its texts: what each component is for and what each
// example shows. `--check` compares all three files with the pin and writes
// nothing. Tests import the extraction without fetching anything.
import { createHash } from 'node:crypto';
import { realpathSync } from 'node:fs';
import { readFile, writeFile } from 'node:fs/promises';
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

// Bounded retries for a slow or busy host; anything else is final.
async function fetchPage(id, attempts = 4) {
  for (let attempt = 1; ; attempt++) {
    let failure;
    try {
      const response = await fetch(`${docs}/${id}.mdx`, { signal: AbortSignal.timeout(30000) });
      if (response.ok) return await response.text();
      failure = Error(`${id} returned ${response.status}`);
      failure.final = response.status !== 429 && response.status < 500;
    } catch (error) {
      failure = Error(`${id}: ${error.message}`, { cause: error });
    }
    if (failure.final || attempt === attempts) throw failure;
    await delay(1000 * 2 ** (attempt - 1));
  }
}

// The first page whose stored entry differs, for the message of `--check`.
function differingPage(stored, generated) {
  try {
    const before = JSON.parse(stored), after = JSON.parse(generated);
    const key = before.components ? 'components' : 'pages';
    return Object.keys({ ...before[key], ...after[key] }).find(id => JSON.stringify(before[key]?.[id]) !== JSON.stringify(after[key]?.[id]));
  } catch { /* Not JSON: name the file only. */ }
}

async function main(check) {
  const file = name => new URL(name, import.meta.url);
  const catalogue = JSON.parse(await readFile(file('viewer-catalogue.json')));
  const pages = {};
  const components = {};
  for (let index = 0; index < catalogue.length; index += 5) {
    const batch = await Promise.all(catalogue.slice(index, index + 5).map(async ({ id }) => [id, extractPage(id, await fetchPage(id))]));
    for (const [id, { description, examples, dropped }] of batch) {
      pages[id] = examples.map(example => example.name);
      components[id] = { description, examples };
      for (const paragraph of dropped) console.log(`${id}: left out, it only introduces code: ${paragraph}`);
    }
  }
  const texts = textsFile(components);
  const outputs = {
    'viewer-examples.json': JSON.stringify({ revision, pages }, null, 2) + '\n',
    'viewer-texts.json': JSON.stringify(texts, null, 2) + '\n',
    'VIEWER-TEXTS.md': textsReport(texts),
  };
  for (const [name, generated] of Object.entries(outputs)) {
    if (!check) {
      await writeFile(file(name), generated);
      continue;
    }
    const stored = await readFile(file(name), 'utf8').catch(() => '');
    if (stored === generated) continue;
    const page = differingPage(stored, generated);
    throw Error(`${name} does not match the pin${page ? `, first at ${page}` : ''}. Run generate-viewer-examples.mjs`);
  }
}

// Real paths: through a linked directory, `--check` must not pass without running.
if (process.argv[1] && realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url))) {
  await main(process.argv.includes('--check'));
}
