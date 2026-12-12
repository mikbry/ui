// Bind captures to the complete local Rust build inputs, including a file-only
// main reconciliation before its Git merge can be staged.
import { execFileSync } from 'node:child_process';
import { readFile } from 'node:fs/promises';
import { createHash } from 'node:crypto';

export async function buildSources() {
  const root = new URL('../../', import.meta.url);
  const paths = execFileSync('git', ['ls-files', '-z', '--cached', '--others', '--exclude-standard', '--',
    'Cargo.toml', 'Cargo.lock', '.cargo', 'rust-toolchain.toml', 'crates',
    'examples/shadcn-parity/src', 'examples/shadcn-parity/oracle', 'examples/shadcn-parity/Cargo.toml'],
  { cwd: root, encoding: 'utf8' }).split('\0').filter(Boolean);
  return Object.fromEntries(await Promise.all([...new Set(paths)].sort().map(async path =>
    [path, createHash('sha256').update(await readFile(new URL(path, root))).digest('hex')])));
}
