// #276: durable source provenance for `mikui-parity-native/1` manifests
// (written by `shadcn-parity-screenshot`). The screenshot binary records
// what it rendered; this stamps *which source* it rendered, so a capture
// folder that is renamed or copied cannot be mistaken for another commit or
// for default typography. Usage:
//   node native-provenance.mjs --rev <capture-branch-or-sha> --candidate <sha>
//     [--binary <path>] <manifest.json>...
// `--rev` is the commit the binary was built from (candidate production
// crates plus the native fixture); `--candidate` is the production candidate
// that tree must equal. Reads git objects only (no checkout, no build).
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve, basename } from 'node:path';
import { fileURLToPath } from 'node:url';
import { sha256 } from './provenance.mjs';

const root = resolve(fileURLToPath(import.meta.url), '..', '..', '..');
const git = (...args) => execFileSync('git', ['-C', root, ...args], { encoding: 'utf8' }).trim();

/** Pure: the `candidate` block for a native manifest. */
export function buildNativeCandidate({ rev, candidate, trees, binary, stampedAt }) {
  const productionVerified = trees.revProduction === trees.candidateProduction;
  return {
    schema: 'mikui-parity-native-candidate/1',
    evidence: productionVerified ? 'baseline' : 'mismatch',
    reason: productionVerified
      ? 'captured from the stated candidate production tree; a baseline for this candidate only'
      : 'the built production tree differs from the stated candidate',
    candidateSha: candidate,
    overlayRev: rev,
    productionTree: trees.revProduction,
    candidateProductionTree: trees.candidateProduction,
    productionVerified,
    fixtureTrees: trees.fixture,
    binary,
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
  const rev = git('rev-parse', opt('--rev'));
  const candidate = git('rev-parse', opt('--candidate'));
  const binaryPath = opt('--binary');
  const trees = {
    revProduction: git('rev-parse', `${rev}:crates`),
    candidateProduction: git('rev-parse', `${candidate}:crates`),
    fixture: {
      'examples/shadcn-parity': git('rev-parse', `${rev}:examples/shadcn-parity`),
      'examples/wgpu-screenshot': git('rev-parse', `${rev}:examples/wgpu-screenshot`),
    },
  };
  const binary = binaryPath && existsSync(binaryPath)
    ? { name: basename(binaryPath), sha256: sha256(readFileSync(binaryPath)), profile: 'dev' }
    : { name: null, sha256: null, note: 'binary not recorded for this lane (overwritten by a later build)' };
  const flagged = new Set(['--rev', '--candidate', '--binary']);
  const manifests = argv.filter((a, i) => !a.startsWith('--') && !flagged.has(argv[i - 1]));
  for (const path of manifests) {
    const dir = dirname(resolve(path));
    const stamped = stampNativeManifest(JSON.parse(readFileSync(path, 'utf8')), {
      candidate: buildNativeCandidate({ rev, candidate, trees, binary, stampedAt: new Date().toISOString() }),
      fileDigest: (file) => sha256(readFileSync(join(dir, file))),
    });
    writeFileSync(path, JSON.stringify(stamped, null, 2));
    console.log(`stamped ${path}: ${stamped.candidate.evidence}, ${stamped.captures.length} captures`);
  }
}
