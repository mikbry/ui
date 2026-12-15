// #276: durable source provenance for `mikui-parity-native/1` manifests
// (written by `shadcn-parity-screenshot`). The screenshot binary records
// what it rendered; this stamps *which source* it rendered, so a capture
// folder that is renamed or copied cannot be mistaken for another commit or
// for default typography. Usage:
//   node native-provenance.mjs [--rev <sha> --candidate <sha>] <manifest.json>...
// `--rev` is the commit the binary was built from (candidate production
// crates plus the native fixture); `--candidate` is the production candidate
// that tree must equal. Reads git objects only (no checkout, no build).
import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { sha256 } from './provenance.mjs';

const root = resolve(fileURLToPath(import.meta.url), '..', '..', '..');
const git = (...args) => execFileSync('git', ['-C', root, ...args], { encoding: 'utf8' }).trim();

/**
 * Pure: the `candidate` block for a native manifest. The authority is the
 * binary-generated `build` block (baked source identity plus the executable's
 * own SHA-256); the operator-supplied `--rev`/`--candidate` only cross-check
 * it. A manifest without a `build` block (captured by an older binary) can
 * never be better than `unverified`.
 */
export function buildNativeCandidate({ rev, candidate, trees, build, stampedAt }) {
  let evidence;
  let reason;
  if (!build) {
    evidence = 'unverified';
    reason = 'the manifest has no binary-generated build block (older binary): source and executable identity are unknown';
  } else if (!build.verified) {
    evidence = 'unverified';
    const why = [];
    if (build.dirtyPaths !== '0') why.push(`dirty source (${build.dirtyPaths})`);
    if (!build.productionMatchesCandidate) why.push('production tree does not equal the stated candidate');
    if (!build.binarySha256) why.push('executable could not be hashed');
    reason = why.join('; ') || 'the binary did not report itself verified';
  } else if (trees && (trees.revProduction !== build.productionTree || trees.candidateProduction !== build.candidateProductionTree)) {
    evidence = 'mismatch';
    reason = 'the operator-supplied revision or candidate disagrees with what the binary reports it was built from';
  } else {
    evidence = 'baseline';
    reason = 'built from a clean tree whose production crates equal the stated candidate; a baseline for that candidate only, not a visual or typography verdict';
  }
  return {
    schema: 'mikui-parity-native-candidate/1',
    evidence,
    reason,
    candidateSha: build?.candidate || candidate || null,
    overlayRev: build?.head || rev || null,
    productionTree: build?.productionTree ?? trees?.revProduction ?? null,
    candidateProductionTree: build?.candidateProductionTree ?? trees?.candidateProduction ?? null,
    fixtureTrees: build
      ? { 'examples/shadcn-parity': build.parityFixtureTree, 'examples/wgpu-screenshot': build.screenshotTree }
      : trees?.fixture ?? null,
    binary: build ? { sha256: build.binarySha256 ?? null, profile: build.profile, lane: build.lane, source: 'binary-generated' } : { sha256: null, source: 'unknown' },
    crossChecked: Boolean(build && trees),
    stampedAt,
  };
}

/** Pure: stamp a parsed manifest in place of reading files. */
export function stampNativeManifest(manifest, { candidate, fileDigest }) {
  const lane = manifest.captures?.[0]?.textLane ?? null;
  return {
    ...manifest,
    candidate,
    font: {
      family: manifest.captures?.[0]?.font ?? null,
      normalized: true,
      source: lane === 'slug' ? 'Lato registered by the screenshot binary' : 'bitmap fallback font',
    },
    captures: manifest.captures.map((c) => ({ ...c, sha256: fileDigest(c.file) })),
  };
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const argv = process.argv.slice(2);
  const opt = (name) => {
    const i = argv.indexOf(name);
    return i === -1 ? null : argv[i + 1];
  };
  // `--rev`/`--candidate` are optional cross-checks of the binary's own claim.
  const rev = opt('--rev') ? git('rev-parse', opt('--rev')) : null;
  const candidate = opt('--candidate') ? git('rev-parse', opt('--candidate')) : null;
  const trees = rev && candidate
    ? {
        revProduction: git('rev-parse', `${rev}:crates`),
        candidateProduction: git('rev-parse', `${candidate}:crates`),
        fixture: {
          'examples/shadcn-parity': git('rev-parse', `${rev}:examples/shadcn-parity`),
          'examples/wgpu-screenshot': git('rev-parse', `${rev}:examples/wgpu-screenshot`),
        },
      }
    : null;
  const flagged = new Set(['--rev', '--candidate']);
  const manifests = argv.filter((a, i) => !a.startsWith('--') && !flagged.has(argv[i - 1]));
  for (const path of manifests) {
    const dir = dirname(resolve(path));
    const raw = JSON.parse(readFileSync(path, 'utf8'));
    const stamped = stampNativeManifest(raw, {
      candidate: buildNativeCandidate({ rev, candidate, trees, build: raw.build ?? null, stampedAt: new Date().toISOString() }),
      fileDigest: (file) => sha256(readFileSync(join(dir, file))),
    });
    writeFileSync(path, JSON.stringify(stamped, null, 2));
    console.log(`stamped ${path}: ${stamped.candidate.evidence}${stamped.candidate.evidence === 'baseline' ? '' : ` (${stamped.candidate.reason})`}, ${stamped.captures.length} captures`);
  }
}
