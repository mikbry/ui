// #276: candidate provenance for the parity runner. Records which source a
// result or capture was produced from (committed vs dirty, production crates
// vs fixture) and the identity of the browser bundle actually served
// (wasm/js/css/html digests), plus the build stamp `build.sh` writes next to
// the bundle, so a result or PNG made from an old build can never be shown as
// evidence for a new one. Node-only; the pure comparison lives in
// compare-lib.mjs (`evidenceStatus`, `verifyCaptureManifest`).
import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = resolve(fileURLToPath(import.meta.url), '..');

/** Files whose bytes decide what the browser actually renders. */
export const BUNDLE_FILES = [
  'pkg/shadcn_parity.js',
  'pkg/shadcn_parity_bg.wasm',
  'dist/shadcn.css',
  'mikui.css',
  'tokens.css',
  'mikui.html',
  'shadcn.html',
  'parity-targets.mjs',
];

export const BUILD_STAMP = 'pkg/build-stamp.json';

export const sha256 = (bytes) => createHash('sha256').update(bytes).digest('hex');

function git(root, ...args) {
  try {
    return execFileSync('git', ['-C', root, ...args], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }).trimEnd();
  } catch {
    return null;
  }
}

/**
 * Source identity of the working tree, split into the production crates and
 * the fixture (`examples/shadcn-parity`). `tree` is the committed git tree
 * id of each; `dirty` lists tracked-modified and untracked (non-ignored)
 * paths with a digest of their current bytes, so an uncommitted overlay is
 * distinguishable from the committed head and two different overlays differ.
 * `digest` ignores the commit id on purpose (a rebase of identical content
 * keeps the same identity). Returns `{ available: false }` outside git.
 */
export function sourceIdentity(root = resolve(here, '..', '..')) {
  const head = git(root, 'rev-parse', 'HEAD');
  if (!head) return { available: false };
  const parts = { production: 'crates', fixture: 'examples/shadcn-parity' };
  const out = { available: true, head, branch: git(root, 'branch', '--show-current') || null };
  for (const [name, dir] of Object.entries(parts)) {
    const tree = git(root, 'rev-parse', `HEAD:${dir}`);
    const status = git(root, 'status', '--porcelain=v1', '-uall', '--', dir) ?? '';
    const paths = status
      .split('\n')
      .filter(Boolean)
      .map((line) => line.slice(3).replace(/^.* -> /, ''))
      .sort();
    const h = createHash('sha256');
    for (const path of paths) {
      h.update(path);
      const file = join(root, path);
      h.update(existsSync(file) && statSync(file).isFile() ? readFileSync(file) : 'deleted');
    }
    out[name] = { tree, dirty: paths.length > 0, dirtyPaths: paths, dirtyDigest: paths.length ? h.digest('hex') : null };
  }
  out.digest = sha256(JSON.stringify([out.production.tree, out.production.dirtyDigest, out.fixture.tree, out.fixture.dirtyDigest]));
  return out;
}

/** Digest of the served bundle: per-file sha256 plus one combined digest. */
export function bundleIdentity(dir = here) {
  const files = {};
  const missing = [];
  for (const name of BUNDLE_FILES) {
    const file = join(dir, name);
    if (existsSync(file)) files[name] = sha256(readFileSync(file));
    else missing.push(name);
  }
  const digest = sha256(JSON.stringify(Object.entries(files)));
  const wasm = join(dir, 'pkg/shadcn_parity_bg.wasm');
  return {
    digest,
    files,
    missing,
    builtAt: existsSync(wasm) ? statSync(wasm).mtime.toISOString() : null,
  };
}

export function readBuildStamp(dir = here) {
  const file = join(dir, BUILD_STAMP);
  if (!existsSync(file)) return null;
  try {
    return JSON.parse(readFileSync(file, 'utf8'));
  } catch {
    return null;
  }
}

/** What `build.sh` writes right after building the bundle. */
export function writeBuildStamp(dir = here, root = resolve(here, '..', '..')) {
  const stamp = {
    schema: 'mikui-parity-build-stamp/1',
    source: sourceIdentity(root),
    bundle: bundleIdentity(dir),
  };
  writeFileSync(join(dir, BUILD_STAMP), JSON.stringify(stamp, null, 2));
  return stamp;
}

if (process.argv[2] === '--stamp') {
  const stamp = writeBuildStamp();
  console.log(`build stamp: source ${stamp.source.available ? stamp.source.digest.slice(0, 12) : 'unavailable'}, bundle ${stamp.bundle.digest.slice(0, 12)}`);
}
