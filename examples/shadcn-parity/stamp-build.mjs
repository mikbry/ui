// Give each build its own address, so a browser cannot reuse panes, scripts,
// styles or wasm from an earlier one. `dist/b/<stamp>` is a relative link to
// the fixture directory and `dist/build.json` names the newest stamp.
import { randomBytes } from 'node:crypto';
import { mkdirSync, readdirSync, renameSync, symlinkSync, unlinkSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = resolve(fileURLToPath(import.meta.url), '..');
// Sorts by build time, so the oldest links are pruned first.
const STAMP = /^[0-9a-z]{9}-[0-9a-f]{8}$/;

export function stampBuild(dir = here, { now = Date.now(), keep = 10 } = {}) {
  const links = join(dir, 'dist', 'b');
  mkdirSync(links, { recursive: true });
  const stamp = `${now.toString(36).padStart(9, '0')}-${randomBytes(4).toString('hex')}`;
  symlinkSync('../..', join(links, stamp), 'dir');
  const file = join(dir, 'dist', 'build.json');
  writeFileSync(file + '.tmp', JSON.stringify({ stamp }) + '\n');
  renameSync(file + '.tmp', file);
  // A page opened before this build keeps working from its own link.
  const earlier = readdirSync(links, { withFileTypes: true })
    .filter(entry => entry.isSymbolicLink() && STAMP.test(entry.name) && entry.name !== stamp)
    .map(entry => entry.name).sort().reverse();
  // Removes the link itself, never what it points to.
  for (const name of earlier.slice(keep - 1)) unlinkSync(join(links, name));
  return stamp;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  console.log('viewer stamp: ' + stampBuild());
}
