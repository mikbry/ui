// Independent of examples/shadcn-parity and its changing Checkbox harness.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import { resolve } from 'node:path';
import { execFileSync } from 'node:child_process';
import { build } from 'esbuild';

const here = fileURLToPath(new URL('.', import.meta.url));
const out = resolve(here, '../../../target/sheet-reference');
await mkdir(out, { recursive:true });
const manifest = JSON.parse(await readFile(resolve(here, 'sources.json'), 'utf8'));
for (const source of manifest.sources) {
  assert.equal(createHash('sha256').update(await readFile(resolve(here, source.file))).digest('hex'), source.sha256, source.file + ' source hash');
}
const globals = await readFile(resolve(here, 'globals.css'), 'utf8');
const block = selector => {
  const start = globals.indexOf(selector + ' {');
  assert(start >= 0, selector);
  return globals.slice(start, globals.indexOf('\n}', start) + 2);
};
// Archive stays byte-identical. Use its neutral tokens and color/radius mapping,
// leaving docs-site layout and unrelated imports out of the reference build.
await writeFile(resolve(out, 'tokens.css'), block(':root') + '\n' + block('.dark'));
const input = resolve(here, 'dist/source.css');
await mkdir(resolve(here, 'dist'), { recursive:true });
await writeFile(input, `@import "tailwindcss";\n@import "tw-animate-css";\n@source "../sheet.tsx";\n@source "../entry.tsx";\n@custom-variant dark (&:is(.dark *));\n${block('@theme inline')}\n@layer base { * { @apply border-border outline-ring/50; } }\n`);
execFileSync(process.execPath, [resolve(here, 'node_modules/@tailwindcss/cli/dist/index.mjs'), '-i', input, '-o', resolve(out, 'reference.css'), '--minify'], {stdio:'inherit'});
await build({entryPoints:[resolve(here, 'entry.tsx')], bundle:true, format:'esm', alias:{cn:resolve(here,'cn.ts')}, outfile:resolve(out,'reference.js'), define:{'process.env.NODE_ENV':'"production"'}});
console.log('Verified pinned Sheet sources and built isolated reference.');
