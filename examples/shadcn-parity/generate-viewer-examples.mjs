// Manual refresh. Read published example embeds, not snippets in installation
// instructions or the component definitions in <ComponentSource>.
import { readFile, writeFile } from 'node:fs/promises';

const revision = 'b37b8de86abf8da35698ac8a0249118959330ed6';
const docs = `https://raw.githubusercontent.com/shadcn-ui/ui/${revision}/apps/v4/content/docs/components/base`;
const catalogue = JSON.parse(await readFile(new URL('viewer-catalogue.json', import.meta.url)));
const output = new URL('viewer-examples.json', import.meta.url);
const pages = {};
for (let index = 0; index < catalogue.length; index += 5) {
  const batch = await Promise.all(catalogue.slice(index, index + 5).map(async ({ id }) => {
    const response = await fetch(`${docs}/${id}.mdx`);
    if (!response.ok) throw Error(`${id} returned ${response.status}`);
    const page = await response.text();
    const names = [...page.matchAll(/<ComponentPreview\b[^>]*?\bname="([^"]+)"/g)].map(m => m[1]);
    if (!names.length || names.length !== page.match(/<ComponentPreview\b/g)?.length) {
      throw Error(`Review preview markup for ${id}`);
    }
    return [id, names];
  }));
  Object.assign(pages, Object.fromEntries(batch));
}
const generated = JSON.stringify({ revision, pages }, null, 2) + '\n';
if (!process.argv.includes('--check')) await writeFile(output, generated);
else if (generated !== await readFile(output, 'utf8')) throw Error('Refresh viewer-examples.json');
