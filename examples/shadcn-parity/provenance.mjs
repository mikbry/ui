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
  // Served at readiness: the shadcn pane imports the checkbox reference, and
  // the component pages load these faces (tokens.css @font-face).
  'dist/checkbox-reference.js',
  'fonts/lato/Lato-Regular.ttf',
  'fonts/lato/Lato-Medium.ttf',
  'fonts/lato/Lato-Bold.ttf',
  'fonts/arabic/NotoSansArabic-Regular.ttf',
  'fonts/arabic/NotoSansArabic-Medium.ttf',
  'fonts/arabic/NotoSansArabic-Bold.ttf',
  'fonts/hebrew/NotoSansHebrew-Regular.ttf',
  'fonts/hebrew/NotoSansHebrew-Medium.ttf',
  'fonts/hebrew/NotoSansHebrew-Bold.ttf',
];

/**
 * #276: opt-in reference font modes for the shadcn pane. `lato` is the labelled
 * same-font normalization (the default diagnostic); `geist` is the pin-faithful
 * Latin face, whose bytes are pinned here and checked before a run.
 */
export const REFERENCE_FONTS = {
  lato: { family: 'Lato', label: 'normalized-lato', files: {} },
  geist: {
    family: 'Geist',
    label: 'pin-faithful-latin',
    release: 'vercel/geist-font v1.10.0',
    css: 'fonts/geist/geist.css',
    files: {
      'fonts/geist/Geist-Regular.woff2': '67134cb0365180315035d6495c16472aba5131a1199d45f3a269145212bf046e',
      'fonts/geist/Geist-Medium.woff2': 'da21ed62b9e20289afbd1431aed040f7235a77bb06e1b17a52664dc696280439',
      'fonts/geist/Geist-SemiBold.woff2': '8f6d7e7ed5edd4ef2d58ca0cfa78f028da3a1ae2f401e5a6654bcb5cd3e50adb',
      'fonts/geist/Geist-Bold.woff2': '057975b0aee7fd4a336bd7369d628d4a01d09fb2fc29e6c272f3fa06734229b6',
    },
  },
};

/** Hash the staged reference font files; `ok` only when every pinned byte matches (no silent substitution). */
export function referenceFontIdentity(dir = here, mode = 'lato') {
  const spec = REFERENCE_FONTS[mode];
  if (!spec) return { mode, ok: false, problems: [`unknown reference font mode ${JSON.stringify(mode)}`], files: {} };
  const files = {};
  const problems = [];
  const cssPath = spec.css ? join(dir, spec.css) : null;
  if (cssPath) {
    if (existsSync(cssPath)) files[spec.css] = sha256(readFileSync(cssPath));
    else problems.push(`${spec.css} is missing`);
  }
  for (const [name, expected] of Object.entries(spec.files)) {
    const file = join(dir, name);
    if (!existsSync(file)) problems.push(`${name} is missing`);
    else {
      files[name] = sha256(readFileSync(file));
      if (files[name] !== expected) problems.push(`${name} differs from the pinned bytes`);
    }
  }
  return { mode, family: spec.family, label: spec.label, release: spec.release ?? null, ok: problems.length === 0, problems, files };
}

/** Workspace inputs that change what a build produces without touching `crates/`. */
export const WORKSPACE_FILES = [
  'Cargo.toml',
  'Cargo.lock',
  'rust-toolchain.toml',
  'examples/web-showcase/package.json',
  'examples/web-showcase/package-lock.json',
  'examples/shadcn-parity/reference/package.json',
  'examples/shadcn-parity/reference/package-lock.json',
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
  // Workspace build inputs (lockfiles, toolchain, npm manifests): committed
  // blob ids of the files that exist, plus the same dirty tracking.
  const present = WORKSPACE_FILES.filter((file) => git(root, 'cat-file', '-e', `HEAD:${file}`) !== null || existsSync(join(root, file)));
  const blobs = present.map((file) => `${file}=${git(root, 'rev-parse', `HEAD:${file}`) ?? 'untracked'}`);
  const wsStatus = present.length ? git(root, 'status', '--porcelain=v1', '-uall', '--', ...present) ?? '' : '';
  const wsPaths = wsStatus.split('\n').filter(Boolean).map((line) => line.slice(3).replace(/^.* -> /, '')).sort();
  const wsHash = createHash('sha256');
  for (const path of wsPaths) {
    wsHash.update(path);
    const file = join(root, path);
    wsHash.update(existsSync(file) && statSync(file).isFile() ? readFileSync(file) : 'deleted');
  }
  out.workspace = {
    tree: sha256(JSON.stringify(blobs)),
    files: present,
    dirty: wsPaths.length > 0,
    dirtyPaths: wsPaths,
    dirtyDigest: wsPaths.length ? wsHash.digest('hex') : null,
  };
  out.digest = sha256(JSON.stringify([out.production.tree, out.production.dirtyDigest, out.fixture.tree, out.fixture.dirtyDigest, out.workspace.tree, out.workspace.dirtyDigest]));
  return out;
}

/**
 * The Tailwind install `build.sh` actually used (`TAILWIND_NODE_MODULES`, else
 * web-showcase's node_modules): package version and the digest of the CLI
 * entry file, so a different install changes the identity even when the
 * lockfiles do not.
 */
export function toolingIdentity(root = resolve(here, '..', '..'), env = process.env) {
  const modules = env.TAILWIND_NODE_MODULES ? resolve(env.TAILWIND_NODE_MODULES) : join(root, 'examples/web-showcase/node_modules');
  const pkg = join(modules, '@tailwindcss/cli/package.json');
  const entry = join(modules, '@tailwindcss/cli/dist/index.mjs');
  const version = existsSync(pkg) ? JSON.parse(readFileSync(pkg, 'utf8')).version ?? null : null;
  const cliSha256 = existsSync(entry) ? sha256(readFileSync(entry)) : null;
  const css = join(here, 'shadcn-source.css');
  const out = {
    tailwind: { modules: env.TAILWIND_NODE_MODULES ? 'TAILWIND_NODE_MODULES' : 'examples/web-showcase/node_modules', version, cliSha256 },
    shadcnSourceCssSha256: existsSync(css) ? sha256(readFileSync(css)) : null,
    node: process.version,
  };
  out.digest = sha256(JSON.stringify([out.tailwind.version, out.tailwind.cliSha256, out.shadcnSourceCssSha256]));
  out.complete = Boolean(version && cliSha256 && out.shadcnSourceCssSha256);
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
    tooling: toolingIdentity(root),
  };
  writeFileSync(join(dir, BUILD_STAMP), JSON.stringify(stamp, null, 2));
  return stamp;
}

if (process.argv[2] === '--stamp') {
  const stamp = writeBuildStamp();
  console.log(`build stamp: source ${stamp.source.available ? stamp.source.digest.slice(0, 12) : 'unavailable'}, bundle ${stamp.bundle.digest.slice(0, 12)}`);
}

/** `toolingIdentity` that never throws: malformed Tailwind metadata is an incomplete identity, not a crash. */
export function safeToolingIdentity(...args) {
  try {
    return toolingIdentity(...args);
  } catch (error) {
    return { complete: false, digest: null, tailwind: null, shadcnSourceCssSha256: null, node: process.version, error: String(error.message).slice(0, 200) };
  }
}
