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
 * The workspace build inputs outside `crates` that `wgpu-screenshot`'s build.rs
 * binds to the stated candidate (kept identical to its BUILD_INPUTS; a test
 * pins the two lists together). The parity and screenshot example trees are
 * the allowed fixture overlay and are deliberately not inputs.
 */
export const BUILD_INPUT_PATHS = ['Cargo.toml', 'Cargo.lock', '.cargo', 'rust-toolchain.toml', 'rust-toolchain', 'examples/atoms-on-wgpu'];

/**
 * `path=object-id` (`-` when absent) for every build input at `rev`, in the
 * exact format build.rs bakes, or null when git cannot resolve the revision.
 * Independent of any binary claim: it reads the supplied git revision.
 */
export function buildInputsAt(rev, gitFn = git) {
  const probe = (...args) => {
    try {
      return gitFn(...args) || null;
    } catch {
      return null;
    }
  };
  if (!probe('rev-parse', '--verify', '-q', `${rev}^{commit}`)) return null;
  return BUILD_INPUT_PATHS.map((path) => `${path}=${probe('rev-parse', '--verify', '-q', `${rev}:${path}`) ?? '-'}`).join(';');
}

/**
 * The git-derived side of the cross-check for two supplied revisions: crates
 * trees, the fixture overlay trees at `rev`, and the scoped build-input ids at
 * both revisions. Pure over `gitFn`, so tests can run it on a temp repository.
 */
export function crossCheckTrees(rev, candidate, gitFn = git) {
  return {
    revProduction: gitFn('rev-parse', `${rev}:crates`),
    candidateProduction: gitFn('rev-parse', `${candidate}:crates`),
    revInputs: buildInputsAt(rev, gitFn),
    candidateInputs: buildInputsAt(candidate, gitFn),
    fixture: {
      'examples/shadcn-parity': gitFn('rev-parse', `${rev}:examples/shadcn-parity`),
      'examples/wgpu-screenshot': gitFn('rev-parse', `${rev}:examples/wgpu-screenshot`),
    },
  };
}

/**
 * Pure: the `candidate` block for a native manifest. The authority is the
 * binary-generated `build` block (baked source identity plus the executable's
 * own SHA-256); the operator-supplied `--rev`/`--candidate` only cross-check
 * it. A manifest without a `build` block (captured by an older binary) can
 * never be better than `unverified`.
 */
const HEX64 = /^[0-9a-f]{64}$/;
const HEX40 = /^[0-9a-f]{40}$/;

/**
 * Why a `build` block does not qualify as a baseline, as strings. The binary's
 * own `verified` boolean is never trusted by itself: a baseline needs the
 * executable digest, the head, equal non-empty production and candidate tree
 * ids, and a clean tree, all present and well formed.
 */
export function buildBlockProblems(build) {
  if (!build || typeof build !== 'object') return ['no binary-generated build block'];
  const why = [];
  if (build.schema !== 'mikui-parity-native-build/1') why.push(`build schema is ${JSON.stringify(build.schema)}`);
  if (!HEX64.test(build.binarySha256 ?? '')) why.push('no executable SHA-256');
  if (!HEX40.test(build.head ?? '')) why.push('no git head');
  if (!HEX40.test(build.productionTree ?? '')) why.push('no production tree id');
  if (!HEX40.test(build.candidateProductionTree ?? '')) why.push('no candidate production tree id');
  else if (build.productionTree !== build.candidateProductionTree) why.push('production tree does not equal the stated candidate');
  if (!HEX40.test(build.candidate ?? '')) why.push('no stated candidate');
  if (build.dirtyPaths !== '0') why.push(`dirty source (${build.dirtyPaths})`);
  // Workspace build inputs outside `crates` (manifest, lockfile, cargo config,
  // toolchain, atoms-on-wgpu) must equal the candidate's. A manifest from a
  // binary that does not report them cannot qualify (fail closed).
  if (build.inputsMatchCandidate !== true) why.push('workspace build inputs are not shown to equal the stated candidate');
  else if (!build.buildInputs || build.buildInputs !== build.candidateBuildInputs) why.push('workspace build inputs differ from the stated candidate');
  if (!['slug', 'bitmap'].includes(build.lane)) why.push('unknown lane');
  return why;
}

/**
 * Pure: the `candidate` block for a native manifest. The authority is the
 * binary-generated `build` block; operator-supplied `--rev`/`--candidate`
 * only cross-check it. A manifest without a valid build block can never be
 * better than `unverified`.
 */
export function buildNativeCandidate({ rev, candidate, trees, build, stampedAt }) {
  const problems = buildBlockProblems(build);
  let evidence;
  let reason;
  if (problems.length > 0) {
    evidence = 'unverified';
    reason = problems.join('; ');
  } else if (trees && (trees.revProduction !== build.productionTree || trees.candidateProduction !== build.candidateProductionTree)) {
    evidence = 'mismatch';
    reason = 'the operator-supplied revision or candidate disagrees with what the binary reports it was built from';
  } else if (trees && (!trees.revInputs || !trees.candidateInputs || trees.revInputs !== build.buildInputs || trees.candidateInputs !== build.candidateBuildInputs)) {
    // Equal crates are not enough: the scoped workspace build inputs (lockfile,
    // manifest, cargo config, toolchain, atoms-on-wgpu) at the two SUPPLIED
    // revisions must equal what the binary reports for its own head/candidate.
    evidence = 'mismatch';
    reason = 'the workspace build inputs at the operator-supplied revision or candidate disagree with what the binary reports it was built from';
  } else if (trees && (!trees.fixture || trees.fixture['examples/shadcn-parity'] !== build.parityFixtureTree || trees.fixture['examples/wgpu-screenshot'] !== build.screenshotTree)) {
    // --rev asserts the precise build source: the fixture trees (the parity and screenshot
    // sources, the intended overlay) at the supplied build revision must equal what the
    // executable recorded for itself. The overlay between that revision and the candidate
    // stays allowed; a different screenshot or parity source named as the build is not.
    evidence = 'mismatch';
    reason = 'the fixture trees at the operator-supplied build revision disagree with the trees the binary recorded for its own source';
  } else {
    evidence = 'baseline';
    reason = 'built from a clean tree whose production crates equal the stated candidate, with a hashed executable; a baseline for that candidate only, not a visual or typography verdict';
  }
  const valid = problems.length === 0;
  return {
    schema: 'mikui-parity-native-candidate/1',
    evidence,
    reason,
    candidateSha: valid ? build.candidate : candidate || null,
    overlayRev: valid ? build.head : rev || null,
    productionTree: build?.productionTree || trees?.revProduction || null,
    candidateProductionTree: build?.candidateProductionTree || trees?.candidateProduction || null,
    fixtureTrees: valid ? { 'examples/shadcn-parity': build.parityFixtureTree, 'examples/wgpu-screenshot': build.screenshotTree } : trees?.fixture ?? null,
    binary: valid ? { sha256: build.binarySha256, profile: build.profile, lane: build.lane, source: 'binary-generated' } : { sha256: null, source: 'unknown' },
    crossChecked: Boolean(valid && trees && evidence === 'baseline'),
    stampedAt,
  };
}

/** Pure: stamp a parsed manifest in place of reading files. */
export function stampNativeManifest(manifest, { candidate, fileDigest }) {
  if (manifest?.schema !== 'mikui-parity-native/1' || !Array.isArray(manifest.captures)) {
    throw new Error('not a mikui-parity-native/1 component manifest (an aggregate canvas manifest has `shots`, not `captures`)');
  }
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
  const trees = rev && candidate ? crossCheckTrees(rev, candidate) : null;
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
