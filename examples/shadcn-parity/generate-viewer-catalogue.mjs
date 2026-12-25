// Manual refresh from the live index. Builds and CI use the checked-in snapshot
// offline: check-reference.mjs compares it with the other stored files.
import { readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const docs = 'https://ui.shadcn.com/docs/components';
const output = new URL('./viewer-catalogue.json', import.meta.url);

// The file for these pages, in sidebar order.
export function catalogueFile(ids) {
  const label = id => id.split('-').map(word =>
    word === 'otp' ? 'OTP' : word[0].toUpperCase() + word.slice(1)).join(' ');
  return Array.from(ids, id => ({ id, label: label(id) }))
    .sort((a, b) => a.label.localeCompare(b.label, 'en'));
}

export function readCatalogue(html) {
  // The sidebar and the page body link to the same Base UI entries.
  const paths = html.matchAll(/href="\/docs\/components\/base\/([a-z0-9-]+)"/g);
  const ids = new Set(Array.from(paths, match => match[1]));
  if (!ids.has('accordion') || !ids.has('button') || !ids.has('typography')) {
    throw new Error('Cannot read the Base UI index. Check the upstream page structure.');
  }
  ids.delete('button-group'); // A section within Button in the comparison.
  return catalogueFile(ids);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const response = await fetch(docs);
  if (!response.ok) throw new Error(`Cannot fetch ${docs} (${response.status})`);
  const generated = JSON.stringify(readCatalogue(await response.text()), null, 2) + '\n';
  if (!process.argv.includes('--check')) writeFileSync(output, generated);
  else if (generated !== readFileSync(output, 'utf8')) {
    throw new Error('Refresh viewer-catalogue.json with node examples/shadcn-parity/generate-viewer-catalogue.mjs');
  }
}
