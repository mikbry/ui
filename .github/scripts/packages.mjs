// Checks what each crate for crates.io says and holds. It compiles nothing.
// It fails when:
//   - the members that can be published are not the list of `published-crates.mjs`,
//     or a crate of the list needs one that is not listed before it;
//   - a crate below `crates/` needs another member without the version of the
//     workspace, or a published crate gives a version to a development dependency;
//   - a manifest lacks what crates.io shows, or a licence file differs;
//   - a package holds a file that it should not, or lacks one that it should;
//   - the list of examples of `mikui` or one of its programs has a fault, or the
//     package does not hold exactly that list below `examples/` (see
//     `examples-list.mjs`).
// It packs into the target folder. A tree with changes needs `--allow-dirty`.
//
//   node .github/scripts/packages.mjs [--allow-dirty]
import { execFileSync, spawnSync } from 'node:child_process';
import { appendFileSync, existsSync, lstatSync, readFileSync, rmSync } from 'node:fs';
import { dirname, join, relative, resolve, sep } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { gunzipSync } from 'node:zlib';
import { checkList, packedFaults } from './examples-list.mjs';
import { PUBLISHED } from './published-crates.mjs';

export const REPOSITORY = 'https://github.com/mikbry/ui';
export const LICENCE = 'MIT OR Apache-2.0';
export const LICENCE_FILES = ['LICENSE-MIT', 'LICENSE-APACHE'];
// The limit of crates.io on the compressed package.
export const MAX_PACKED = 10 * 1024 * 1024;
// Needs another member and is not held to its version: [crate, dependency].
// The example is never published, so it has none to give.
export const NO_VERSION = [['mikui-py', 'showcase-common']];

// Files of a package besides the code in `src/`, README.md, LICENSE-MIT, LICENSE-APACHE and
// what cargo writes: [path or pattern, reason], for each crate that has some.
export const EXTRA_FILES = {
  'mikui': [
    ['build.rs', 'picks the renderer from the features'],
    ['renderer.rs', 'shared by build.rs and the library'],
  ],
  'mikui-console': [['tests/data/UNICODE-LICENSE.txt', 'licence of the Unicode data']],
  'mikui-core': [
    ['LICENSE-date-fns-jalali.md', 'licence of date-fns-jalali'],
    ['LICENSE-shadcn-ui.txt', 'licence of shadcn/ui'],
  ],
  'mikui-graphics': [
    ['build.rs', 'build script'],
    [/^assets\/fonts\/[^/]+\/[^/]+\.ttf$/, 'fonts built into the renderer'],
    [/^assets\/fonts\/[^/]+\/(OFL\.txt|PROVENANCE\.md)$/, 'licence and origin of the fonts'],
    ['LICENSE-lucide.txt', 'licence of the Lucide icons'],
    ['LICENSE-shadcn-ui.txt', 'licence of shadcn/ui'],
    [/^src\/app\/overlay_accessibility_(atspi|uia)_expected\.txt$/, 'compiled into the tests beside them'],
  ],
  'mikui-style': [['LICENSE-shadcn-ui.txt', 'licence of shadcn/ui']],
  'mikui-text': [
    ['LICENSE-UNICODE', 'licence of the Unicode data'],
    ['src/shaping/README.md', 'describes the shaping code'],
  ],
  'mikui-web': [
    ['styles.css', 'style sheet of the components'],
    ['high-contrast.css', 'style sheet for high contrast'],
    ['plain-font.css', 'style sheet without the web font'],
    ['LICENSE-lucide.txt', 'licence of the Lucide icons'],
    ['LICENSE-shadcn-ui.txt', 'licence of shadcn/ui'],
  ],
};
// The licence of other work in a package, and the file of the repository that it
// is a copy of.
export const NOTICES = { 'LICENSE-shadcn-ui.txt': 'examples/shadcn-parity/viewer-reference/LICENSE.md' };
const CARGO_FILES = ['Cargo.toml', 'Cargo.toml.orig', 'Cargo.lock', '.cargo_vcs_info.json'];
const PICTURE = /\.(png|jpe?g|gif|webp|avif|bmp|ico|pdf)$/i;
const REPORT = /(^|\/)reports?\//i;
// In `src/`, a text can be a report too: each one is in the table with its reason.
const TEXT = /\.(md|txt)$/i;
const FOLDERS = /^(tests|examples|tools|docs)\//;
const KEYWORD = /^[A-Za-z][A-Za-z0-9_+-]{0,19}$/;

/**
 * The faults of the members and their dependencies. `members` are those of
 * `cargo metadata`, each with `folder`, its path from the root with `/`.
 */
export function checkMembers(members, version, published = PUBLISHED) {
  const faults = [];
  const names = new Set(members.map(member => member.name));
  // `null` is every registry, and an empty list is `publish = false`.
  const namesOf = test => new Set(members.filter(({ publish }) => publish === null || test(publish)).map(member => member.name));
  const publishable = namesOf(registries => registries.includes('crates-io'));
  const anywhere = namesOf(registries => registries.length > 0);
  for (const name of published) {
    if (!publishable.has(name)) faults.push(`${name}: in the list to publish, and not a member that can be published`);
  }
  for (const name of anywhere) {
    if (!published.includes(name)) faults.push(`${name}: can be published and is not in the list (set \`publish = false\`, or list it)`);
  }
  for (const member of members) {
    const listed = published.includes(member.name);
    if (listed && member.version !== version) faults.push(`${member.name}: has version ${member.version}, not ${version}`);
    for (const dependency of member.dependencies) {
      const { name, req, kind, target } = dependency;
      if (!names.has(name)) continue;
      const where = `${member.name}: ${kind === 'dev' ? 'development ' : ''}dependency on ${name}${target ? ` for ${target}` : ''}`;
      if (kind === 'dev') {
        if (listed && req !== '*') faults.push(`${where} has the version "${req}", and must have none`);
        continue;
      }
      const excused = NO_VERSION.some(([from, to]) => from === member.name && to === name);
      if ((listed || member.folder.startsWith('crates/')) && !excused && req !== `^${version}`) {
        faults.push(`${where} has the requirement "${req}", not "^${version}"`);
      }
      if (!listed) continue;
      if (!published.includes(name)) faults.push(`${where}: ${name} is not in the list to publish`);
      else if (published.indexOf(name) > published.indexOf(member.name)) faults.push(`${where}: ${name} comes after it in the list`);
    }
  }
  return [...new Set(faults)];
}

/**
 * The faults of one manifest. `readme` is whether the named file exists,
 * `rustVersion` is that of the workspace, `links` are the links of a README that
 * is packed from another folder, and
 * `licences` says of each licence file whether it is a regular file and whether
 * it equals the root's, and `notices` the same of each file of NOTICES that the
 * table names for the crate.
 */
export function checkManifest({ name, description, repository, readme, links = [], keywords, categories, license, licences, notices = {}, rust_version, rustVersion }) {
  const faults = [];
  const fault = text => faults.push(`${name}: ${text}`);
  if (!description?.trim()) fault('has no description');
  if (repository !== REPOSITORY) fault(`the repository is ${repository ?? 'not set'}, not ${REPOSITORY}`);
  if (!readme) fault('has no README that exists');
  // crates.io reads a relative link from the folder of the crate, and one that
  // starts with `/` from the root of the repository, as GitHub does.
  for (const link of links) {
    if (!/^(\/|#|[a-z][a-z0-9+.-]*:)/i.test(link)) fault(`the README has the relative link ${link}: start it with \`/\``);
  }
  if (rust_version !== rustVersion) fault(`the minimum Rust version is ${rust_version ?? 'not set'}, not ${rustVersion}`);
  if (keywords.length < 1 || keywords.length > 5) fault(`has ${keywords.length} keywords, not 1 to 5`);
  for (const keyword of keywords) {
    if (!KEYWORD.test(keyword)) fault(`the keyword "${keyword}" is not valid`);
  }
  if (categories.length === 0) fault('has no category');
  if (license !== LICENCE) fault(`the licence is ${license ?? 'not set'}, not ${LICENCE}`);
  for (const file of LICENCE_FILES) {
    if (!licences[file].regular) fault(`${file} is missing or not a regular file`);
    else if (!licences[file].equal) fault(`${file} differs from that of the root`);
  }
  for (const [file, { regular, equal }] of Object.entries(notices)) {
    if (!regular) fault(`${file} is missing or not a regular file`);
    else if (!equal) fault(`${file} differs from ${NOTICES[file]}`);
  }
  return faults;
}

/**
 * The faults of one package: its paths, without the leading folder. `listed` are
 * the files of its list of examples.
 */
export function checkContents(name, paths, packed, extra = EXTRA_FILES, listed = []) {
  const faults = [];
  const fault = text => faults.push(`${name}: ${text}`);
  const named = path => (extra[name] ?? []).some(([entry]) => (typeof entry === 'string' ? entry === path : entry.test(path)));
  for (const path of paths) {
    if (PICTURE.test(path)) fault(`packs the picture ${path}`);
    else if (REPORT.test(path)) fault(`packs the report ${path}`);
    else if (named(path) || listed.includes(path)) continue;
    else if (path.startsWith('src/') && TEXT.test(path)) fault(`packs the text ${path}, which is not expected (see EXTRA_FILES)`);
    else if (FOLDERS.test(path)) fault(`packs ${path}, from ${path.split('/')[0]}/`);
    else if (!path.startsWith('src/') && !CARGO_FILES.includes(path) && path !== 'README.md' && !LICENCE_FILES.includes(path)) {
      fault(`packs ${path}, which is not expected (see EXTRA_FILES)`);
    }
  }
  for (const file of ['README.md', ...LICENCE_FILES]) {
    if (!paths.includes(file)) fault(`the package has no ${file}`);
  }
  // The licence of other work stays with it.
  for (const [entry, reason] of extra[name] ?? []) {
    if (typeof entry === 'string' && /^licen[cs]e of /.test(reason) && !paths.includes(entry)) fault(`the package has no ${entry}`);
  }
  if (packed >= MAX_PACKED) fault(`the package is ${size(packed)}, and must be under ${size(MAX_PACKED)}`);
  return faults;
}

/** The files of a `.crate`, a gzipped tar: `{ path, size }`, without the leading folder. */
export function filesOf(crate) {
  const tar = gunzipSync(crate);
  const text = (from, length) => tar.toString('utf8', from, from + length).split('\0')[0];
  const files = [];
  let long;
  for (let at = 0; at + 512 <= tar.length && tar[at] !== 0;) {
    const length = parseInt(text(at + 124, 12).trim() || '0', 8);
    const type = text(at + 156, 1);
    const data = at + 512;
    // `L` holds the long name of the next entry, and `x` can hold its path.
    if (type === 'L') long = text(data, length);
    else if (type === 'x') long = /(?:^|\n)\d+ path=([^\n]*)\n/.exec(tar.toString('utf8', data, data + length))?.[1] ?? long;
    else {
      const prefix = text(at + 257, 6) === 'ustar' ? text(at + 345, 155) : '';
      const path = long ?? (prefix ? `${prefix}/${text(at, 100)}` : text(at, 100));
      if (type !== '5') files.push({ path: path.slice(path.indexOf('/') + 1), size: length });
      long = undefined;
    }
    at = data + Math.ceil(length / 512) * 512;
  }
  return files;
}

const size = bytes => (bytes < 1024 * 1024 ? `${(bytes / 1024).toFixed(1)} KiB` : `${(bytes / 1024 / 1024).toFixed(2)} MiB`);

/** The table of `rows`, `{ name, files, unpacked, packed }`, in Markdown. */
export function table(rows) {
  return [
    '| Crate | Files | Unpacked | Packed |',
    '| --- | ---: | ---: | ---: |',
    ...rows.map(row => `| ${row.name} | ${row.files} | ${size(row.unpacked)} | ${size(row.packed)} |`),
  ].join('\n');
}

/** The targets of the links and pictures of a Markdown text, without its code. */
export function linksOf(markdown) {
  const text = markdown.replace(/^```[^]*?^```/gm, '').replace(/`[^`\n]*`(?!\])/g, '');
  return [...text.matchAll(/\]\(\s*([^)\s]+)|^\[[^\]]+\]:\s*(\S+)|\b(?:src|href)="([^"]+)"/gm)].map(found => found[1] ?? found[2] ?? found[3]);
}

const root = fileURLToPath(new URL('../../', import.meta.url));

const bytes = path => (existsSync(path) ? readFileSync(path) : undefined);

function factsOf(member, rustVersion) {
  const folder = dirname(member.manifest_path);
  const compare = (file, source) => {
    const path = join(folder, file);
    const regular = lstatSync(path, { throwIfNoEntry: false })?.isFile() ?? false;
    const own = regular ? readFileSync(path) : undefined;
    const first = bytes(join(root, source));
    return [file, { regular, equal: Boolean(own && first && own.equals(first)) }];
  };
  const licences = Object.fromEntries(LICENCE_FILES.map(file => compare(file, file)));
  const named = (EXTRA_FILES[member.name] ?? []).map(([entry]) => entry);
  const notices = Object.fromEntries(Object.entries(NOTICES)
    .filter(([file]) => named.includes(file)).map(([file, source]) => compare(file, source)));
  const file = member.readme && resolve(folder, member.readme);
  const readme = Boolean(file) && existsSync(file);
  const links = readme && dirname(file) !== resolve(folder) ? linksOf(readFileSync(file, 'utf8')) : [];
  return { ...member, readme, links, licences, notices, rustVersion };
}

// Packs the crates in one command, so that each finds the others, and reads them.
function pack(members, directory, allowDirty, listed) {
  const faults = [], rows = [];
  const file = member => join(directory, 'package', `${member.name}-${member.version}.crate`);
  // An old package must not be read.
  for (const member of members) rmSync(file(member), { force: true });
  const args = ['package', '--no-verify', '--locked', ...(allowDirty ? ['--allow-dirty'] : []),
    ...members.flatMap(member => ['-p', member.name])];
  console.log(`cargo ${args.join(' ')}`);
  const run = spawnSync('cargo', args, { cwd: root, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 });
  if (run.status !== 0) {
    console.log(run.error?.message ?? run.stderr);
    const lines = (run.error?.message ?? run.stderr).split('\n');
    const from = lines.findIndex(line => line.startsWith('error'));
    const why = lines.slice(Math.max(from, 0)).map(line => line.trim()).filter(Boolean).join(' ');
    return { faults: [`cargo package failed, so no package was read: ${why}`], rows };
  }
  for (const member of members) {
    const crate = readFileSync(file(member));
    const files = filesOf(crate);
    const paths = files.map(entry => entry.path);
    faults.push(...checkContents(member.name, paths, crate.length, EXTRA_FILES, listed[member.name]));
    if (listed[member.name]) faults.push(...packedFaults(paths, listed[member.name]).map(fault => `${member.name}: ${fault}`));
    rows.push({ name: member.name, files: files.length, unpacked: files.reduce((sum, entry) => sum + entry.size, 0), packed: crate.length });
  }
  return { faults, rows };
}

function main(args) {
  const unknown = args.filter(arg => arg !== '--allow-dirty');
  if (unknown.length) throw new Error(`unknown argument: ${unknown.join(' ')}`);
  const started = Date.now();
  const metadata = JSON.parse(execFileSync('cargo', ['metadata', '--locked', '--no-deps', '--format-version', '1'],
    { cwd: root, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 }));
  const members = metadata.packages.map(member => ({
    ...member,
    folder: relative(metadata.workspace_root, dirname(member.manifest_path)).split(sep).join('/'),
  }));
  const shared = /^\[workspace\.package\][^[]*/m.exec(readFileSync(join(root, 'Cargo.toml'), 'utf8'))?.[0] ?? '';
  const [version, rustVersion] = ['version', 'rust-version'].map(key => {
    const value = new RegExp(`^${key}\\s*=\\s*"([^"]+)"`, 'm').exec(shared)?.[1];
    if (!value) throw new Error(`no ${key} in [workspace.package] of Cargo.toml`);
    return value;
  });
  const published = PUBLISHED.map(name => members.find(member => member.name === name)).filter(Boolean);

  const faults = [...checkMembers(members, version), ...published.flatMap(member => checkManifest(factsOf(member, rustVersion)))];
  const listed = {};
  const mikui = published.find(member => member.name === 'mikui');
  if (mikui) {
    const list = checkList(mikui);
    listed.mikui = list.listed;
    faults.push(...list.faults.map(fault => `mikui: ${fault}`));
  }
  const packed = pack(published, metadata.target_directory, args.includes('--allow-dirty'), listed);
  faults.push(...packed.faults);

  if (packed.rows.length) {
    const text = table(packed.rows);
    console.log(text);
    if (process.env.GITHUB_STEP_SUMMARY) appendFileSync(process.env.GITHUB_STEP_SUMMARY, `### Packages for crates.io\n\n${text}\n`);
  }
  for (const fault of faults) console.log(`FAIL ${fault}`);
  console.log(`${published.length} crates, ${faults.length} failures, ${Math.round((Date.now() - started) / 1000)} s`);
  process.exitCode = faults.length ? 1 : 0;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) main(process.argv.slice(2));
