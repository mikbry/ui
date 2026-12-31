// Checks the public names of `mikui` against `docs/public-names.md`, from the
// JSON that rustdoc writes. It fails when:
//   - a component of `mikui_core::components` is neither exported by `mikui`
//     nor listed as not exported;
//   - a public function or method of an exported item takes or returns a type
//     that is not exported with the same features and not listed as not
//     exported;
//   - a component is exported, but only under another name;
//   - the document and the exports differ, or a name is listed twice;
//   - a test helper or the one-column `DataTable` is listed as kept;
//   - `mikui::` and `mikui::prelude` differ in a name that is not marked;
//   - the plain name of a component is exported as something else.
//
//   node .github/scripts/public-names.mjs
import { execFileSync, spawnSync } from 'node:child_process';
import { readFileSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

export const DOCUMENT = 'docs/public-names.md';
// The rustdoc JSON of the toolchain in `rust-toolchain.toml`.
export const FORMAT_VERSION = 61;
// The features `mikui` is read with, besides none of the default ones.
export const VARIANTS = ['', 'wgpu,slug', 'console', 'web'];

const KEPT = 'Kept in 0.11.x';
const CHANGEABLE = 'Exported, may change in 0.11.x';
const NOT_EXPORTED = 'Not exported';
// Names that no release promises to keep: test helpers and the one-column table.
export const NEVER_KEPT = ['DataTable', 'DataTableRow', 'MenuFocus', 'MenuHarness', 'MenuObservation', 'PageSelection',
  'run_menu_conformance', 'TableSort'];
const ROOT_ONLY = 'root only';
const PRELUDE_ONLY = 'prelude only';

/**
 * The lists of the document: `exported` names each name with its note, and
 * `missing` names each path that is not exported. A bullet is
 * "- `name`", "- `name` (root only)" or, when not exported, "- `path`: reason".
 */
export function readDocument(text) {
  const exported = [], missing = [], problems = [];
  let section;
  for (const [index, line] of text.split(/\r?\n/).entries()) {
    const heading = /^## (.+?)\s*$/.exec(line);
    if (heading) section = [KEPT, CHANGEABLE, NOT_EXPORTED].includes(heading[1]) ? heading[1] : undefined;
    if (!section || !/^\s*[-*+] /.test(line)) continue;
    const where = `${DOCUMENT}:${index + 1}`;
    if (section === NOT_EXPORTED) {
      const entry = /^- `([\w:]+)`: (\S.*)$/.exec(line);
      if (entry) missing.push({ path: entry[1], reason: entry[2], where });
      else problems.push(`${where}: not "- \`path\`: reason": ${line}`);
    } else {
      const entry = /^- `([\w:]+!?)`(?: \((root only|prelude only)\))?$/.exec(line);
      if (entry) exported.push({ name: entry[1], note: entry[2], where, kept: section === KEPT });
      else problems.push(`${where}: not "- \`name\`": ${line}`);
    }
  }
  return { exported, missing, problems };
}

const kindOf = item => Object.keys(item.inner)[0];
const NAMESPACE = { function: 'value', constant: 'value', static: 'value', macro: 'macro', proc_macro: 'macro', module: 'module' };

/**
 * The crates, read on demand. `load(crate, features)` returns the JSON.
 */
export function reader(load) {
  const crates = new Map();
  const open = (name, features = '') => {
    const at = `${name} ${features}`;
    if (!crates.has(at)) {
      const json = load(name, features);
      if (json.format_version !== FORMAT_VERSION) {
        throw new Error(`rustdoc JSON of ${name} has format_version ${json.format_version}, and this script knows ${FORMAT_VERSION}. `
          + 'Use the toolchain of rust-toolchain.toml, or port the script and change FORMAT_VERSION.');
      }
      const local = new Map();
      for (const [id, { crate_id, path, kind }] of Object.entries(json.paths)) {
        if (crate_id === 0) local.set(`${kind} ${path.join('::')}`, id);
      }
      crates.set(at, { name, json, local });
    }
    return crates.get(at);
  };

  // What an id of one crate stands for: in that crate, or in the one that
  // defines it. `key` is the same for an item from whichever crate it is seen.
  function resolve(crate, id) {
    const summary = crate.json.paths[id];
    const item = crate.json.index[id];
    if (item) {
      const path = summary?.path.join('::') ?? `${crate.name}::#${id}`;
      return { crate, id, item, path, key: `${kindOf(item)} ${path}` };
    }
    if (!summary) throw new Error(`${crate.name}: id ${id} has no path`);
    const path = summary.path.join('::');
    const key = `${summary.kind} ${path}`;
    const name = summary.path[0];
    if (!name.startsWith('mikui')) return { path, key };
    const home = open(name);
    const found = home.local.get(key);
    if (found === undefined || !home.json.index[found]) throw new Error(`${name} has no ${key}, which ${crate.name} names`);
    return { crate: home, id: found, item: home.json.index[found], path, key };
  }

  // The public names of a module: "namespace name" → target. A name that is
  // written out wins over one that a glob brings.
  function namesOf(crate, moduleId, seen = new Set()) {
    const at = `${crate.name} ${moduleId}`;
    const names = new Map(), globbed = new Map();
    if (seen.has(at)) return names;
    seen = new Set(seen).add(at);
    const module = crate.json.index[moduleId];
    const children = module.inner.module?.items ?? module.inner.enum?.variants;
    if (!children) throw new Error(`${crate.name}: glob of something that is no module`);
    const add = (map, name, target) => {
      const space = target.item ? kindOf(target.item) : target.key.split(' ')[0];
      map.set(`${NAMESPACE[space] ?? 'type'} ${name}`, { name, ...target });
    };
    for (const child of children) {
      const item = crate.json.index[child];
      if (!item || (item.visibility !== 'public' && item.visibility !== 'default')) continue;
      const use = item.inner.use;
      if (!use) {
        if (item.name) add(names, item.name, resolve(crate, child));
        continue;
      }
      if (use.id === null) throw new Error(`${crate.name}: cannot follow \`use ${use.source}\``);
      const target = resolve(crate, use.id);
      if (!use.is_glob) add(names, use.name, target);
      else if (!target.item) throw new Error(`${crate.name}: cannot follow \`use ${use.source}::*\``);
      else for (const [name, value] of namesOf(target.crate, target.id, seen)) globbed.set(name, value);
    }
    return new Map([...globbed, ...names]);
  }

  return { open, resolve, namesOf };
}

// Every name a module tree shows: its own, and those of the modules in it,
// as `module::name`.
function treeOf(namesOf, crate, moduleId, { skip = [], prefix = '', seen = new Set() } = {}) {
  const found = [];
  if (seen.has(`${crate.name} ${moduleId}`)) return found;
  seen.add(`${crate.name} ${moduleId}`);
  for (const target of namesOf(crate, moduleId).values()) {
    const name = prefix + target.name;
    if (!target.item || kindOf(target.item) !== 'module') found.push({ ...target, name });
    else if (!skip.includes(name)) found.push(...treeOf(namesOf, target.crate, target.id, { prefix: `${name}::`, seen }));
  }
  return found;
}

// Every type and trait that a part of a signature names, as `[path, id]`.
function mentions(value, found = []) {
  if (Array.isArray(value)) value.forEach(inner => mentions(inner, found));
  else if (value && typeof value === 'object') {
    if (typeof value.path === 'string' && typeof value.id === 'number') found.push(value.id);
    Object.values(value).forEach(inner => mentions(inner, found));
  }
  return found;
}

// Rustdoc is asked for hidden items, because a public name can come from a
// hidden module. Their functions and methods are not part of the check.
const isHidden = item => item.attrs?.some(attr => attr.other === '#[doc(hidden)]');

// In a method of a trait implementation, `Self::Name` is the type that the
// implementation gives to `Name`.
function withAssociated(value, types, seen = new Set()) {
  if (Array.isArray(value)) return value.map(inner => withAssociated(inner, types, seen));
  if (!value || typeof value !== 'object') return value;
  const path = value.qualified_path;
  if (path?.self_type.generic === 'Self' && types.has(path.name) && !seen.has(path.name)) {
    return [value, withAssociated(types.get(path.name), types, new Set(seen).add(path.name))];
  }
  return Object.fromEntries(Object.entries(value).map(([name, inner]) => [name, withAssociated(inner, types, seen)]));
}

// The public functions and methods of one item: `[name, what it names]`.
function signatures(resolve, { crate, id, item }, seen = new Set()) {
  const index = crate.json.index;
  const of = (label, ...parts) => [label, crate, mentions(parts)];
  const kind = kindOf(item);
  if (kind === 'function') return isHidden(item) ? [] : [of('', item.inner.function.sig, item.inner.function.generics)];
  if (kind === 'trait') {
    return item.inner.trait.items.map(child => index[child]).filter(child => child?.inner.function && !isHidden(child))
      .map(child => of(child.name, child.inner.function.sig, child.inner.function.generics));
  }
  if (kind === 'type_alias') {
    // The methods of the aliased type are methods of the alias.
    return mentions(item.inner.type_alias.type).flatMap(other => {
      const target = resolve(crate, other);
      if (!target.item || seen.has(target.key)) return [];
      return signatures(resolve, target, seen.add(target.key));
    });
  }
  const impls = item.inner[kind]?.impls ?? [];
  return impls.flatMap(implId => {
    const impl = index[implId]?.inner.impl;
    if (!impl || impl.is_synthetic || impl.blanket_impl || isHidden(index[implId])) return [];
    const children = impl.items.map(child => index[child]).filter(Boolean);
    const associated = new Map(children.filter(child => child.inner.assoc_type?.type)
      .map(child => [child.name, child.inner.assoc_type.type]));
    return children
      .filter(child => child.inner.function && !isHidden(child) && (impl.trait || child.visibility === 'public'))
      .map(child => of(child.name, withAssociated(child.inner.function.sig, associated),
        child.inner.function.generics, impl.generics));
  });
}

// The components of a module and of the public modules in it.
function componentsOf({ namesOf }, crate, moduleId) {
  return treeOf(namesOf, crate, moduleId).filter(target => {
    const kind = target.item && kindOf(target.item);
    if (kind !== 'struct' && kind !== 'enum') return false;
    return target.item.inner[kind].impls.some(id => {
      const trait = target.crate.json.index[id]?.inner.impl?.trait;
      const path = trait && target.crate.json.paths[trait.id]?.path;
      return path?.[0] === 'mikui_core' && path[1] === 'components' && path.at(-1) === 'Component';
    });
  });
}

// The type or trait that a written path names: through the public modules, such
// as `mikui_core::components::Text`, or where it is defined, which is the only
// path of a public item in a private module.
function find(read, path) {
  const found = follow(read, path);
  if (found) return found;
  const name = path.split('::')[0];
  if (!name.startsWith('mikui')) return undefined;
  const crate = read.open(name);
  for (const kind of ['struct', 'enum', 'union', 'trait', 'type_alias']) {
    const id = crate.local.get(`${kind} ${path}`);
    if (id !== undefined && crate.json.index[id]) return read.resolve(crate, id);
  }
  return undefined;
}

function follow({ open, namesOf }, path) {
  const [first, ...rest] = path.split('::');
  if (!first.startsWith('mikui') || rest.length === 0) return undefined;
  let crate = open(first), id = crate.json.root, target;
  for (const [index, part] of rest.entries()) {
    target = [...namesOf(crate, id).values()].find(value => value.name === part);
    if (!target) return undefined;
    if (index < rest.length - 1) {
      if (!target.item || kindOf(target.item) !== 'module') return undefined;
      ({ crate, id } = target);
    }
  }
  return target;
}

/** The failures, one line each, for the crates of `load` and the document. */
export function check(load, text) {
  const read = reader(load);
  const { resolve, namesOf } = read;
  const { exported, missing, problems } = readDocument(text);
  const failures = [...problems];

  // What each variant of `mikui` shows, at the root and in the prelude.
  const names = new Map();
  // What each variant exports: a type of one renderer does not serve another.
  // Each variant has its own `Mikui`, with other methods: one key, several items.
  const byVariant = new Map();
  const notes = new Map(exported.map(entry => [entry.name, entry.note]));
  const differences = new Set();
  for (const features of VARIANTS) {
    const crate = read.open('mikui', features);
    const top = namesOf(crate, crate.json.root);
    const prelude = top.get('module prelude');
    if (!prelude) throw new Error('mikui has no prelude');
    const root = treeOf(namesOf, crate, crate.json.root, { skip: ['prelude'] });
    const inPrelude = treeOf(namesOf, prelude.crate, prelude.id);
    const own = { keys: new Set(), items: new Map() };
    byVariant.set(features, own);
    for (const target of [...root, ...inPrelude]) {
      own.keys.add(target.key);
      if (target.item) own.items.set(target.item, target);
      const name = target.item && kindOf(target.item) === 'macro' ? `${target.name}!` : target.name;
      if (!names.has(name)) names.set(name, new Map());
      names.get(name).set(target.key, target);
    }
    // Modules and macros may differ.
    const flat = list => new Map(list.filter(target => !target.name.includes('::')
      && !(target.item && kindOf(target.item) === 'macro')).map(target => [target.name, target.key]));
    const atRoot = flat(root), atPrelude = flat(inPrelude);
    for (const name of new Set([...atRoot.keys(), ...atPrelude.keys()])) {
      if (atRoot.get(name) === atPrelude.get(name)) continue;
      if (!atPrelude.has(name) && notes.get(name) === ROOT_ONLY) continue;
      if (!atRoot.has(name) && notes.get(name) === PRELUDE_ONLY) continue;
      differences.add(!atPrelude.has(name) ? `\`${name}\` is at \`mikui::\` and not in \`mikui::prelude\``
        : !atRoot.has(name) ? `\`${name}\` is in \`mikui::prelude\` and not at \`mikui::\``
          : `\`${name}\` is one thing at \`mikui::\` and another in \`mikui::prelude\``);
    }
  }
  failures.push(...differences);

  const targets = new Map([...names.values()].flatMap(map => [...map]));

  // The document against the exports.
  const listed = new Map();
  for (const { name, where, kept } of exported) {
    if (kept && NEVER_KEPT.includes(name)) failures.push(`\`${name}\` is a test helper or the one-column table, and is listed as kept (${where})`);
    if (listed.has(name)) failures.push(`\`${name}\` is listed twice: ${listed.get(name)} and ${where}`);
    else listed.set(name, where);
    if (!names.has(name)) failures.push(`\`${name}\` is in the document and not exported (${where})`);
  }
  for (const name of [...names.keys()].sort()) {
    if (!listed.has(name)) failures.push(`\`${name}\` is exported and not in ${DOCUMENT}`);
  }

  // The list of what is not exported.
  const excused = new Map();
  for (const { path, where } of missing) {
    const target = find(read, path);
    if (!target) failures.push(`\`${path}\` is listed as not exported and there is no such public item (${where})`);
    else if (targets.has(target.key)) failures.push(`\`${path}\` is listed as not exported and is exported (${where})`);
    else if (excused.has(target.key)) failures.push(`\`${path}\` is listed twice: ${excused.get(target.key)} and ${where}`);
    else excused.set(target.key, where);
  }

  // Components.
  const core = read.open('mikui_core');
  const module = namesOf(core, core.json.root).get('module components');
  if (!module) throw new Error('mikui_core has no module `components`');
  const components = componentsOf(read, module.crate, module.id);
  const reported = new Set();
  for (const component of components) {
    const plain = component.name.split('::').at(-1);
    const other = [...(names.get(plain)?.values() ?? [])]
      .find(target => target.key !== component.key && !/^(function|macro) /.test(target.key));
    if (other) {
      const line = `\`${plain}\` is a component (\`${component.path}\`) and is exported as \`${other.path}\``;
      if (!reported.has(line)) failures.push(line);
      reported.add(line);
    }
    if (!other && targets.has(component.key) && !names.get(plain)?.has(component.key) && !reported.has(component.key)) {
      failures.push(`the component \`${component.path}\` is exported, but not as \`${plain}\``);
      reported.add(component.key);
    }
    if (!targets.has(component.key) && !excused.has(component.key) && !reported.has(component.key)) {
      failures.push(`the component \`${component.path}\` is not exported by mikui and not listed as not exported`);
      reported.add(component.key);
    }
  }

  // The types of functions and methods.
  const needed = new Map();
  for (const [features, { keys, items }] of byVariant) {
    for (const target of items.values()) {
      for (const [method, crate, ids] of signatures(resolve, target)) {
        for (const id of ids) {
          const used = resolve(crate, id);
          if (!used.path.startsWith('mikui') || keys.has(used.key) || excused.has(used.key)) continue;
          const at = `${used.path} [${features || 'no features'}]`;
          if (!needed.has(at)) needed.set(at, new Set());
          needed.get(at).add(method ? `${target.name}::${method}` : target.name);
        }
      }
    }
  }
  for (const path of [...needed.keys()].sort()) {
    const users = [...needed.get(path)].sort();
    const more = users.length > 3 ? ` and ${users.length - 3} more` : '';
    failures.push(`\`${path}\` is not exported and not listed as not exported; used by ${users.slice(0, 3).join(', ')}${more}`);
  }

  return { failures, names: names.size };
}

const root = fileURLToPath(new URL('../../', import.meta.url));

// Builds the JSON of one crate. `RUSTC_BOOTSTRAP` lets the pinned stable
// toolchain write it; it is set for this command only.
function cargoLoader() {
  const metadata = execFileSync('cargo', ['metadata', '--no-deps', '--format-version', '1', '--locked'],
    { cwd: root, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 });
  const directory = join(JSON.parse(metadata).target_directory, 'doc');
  return (name, features) => {
    const selected = name === 'mikui' ? ['--no-default-features', ...(features ? ['--features', features] : [])] : [];
    const args = ['rustdoc', '-p', name.replaceAll('_', '-'), '--lib', '--locked', ...selected,
      '-Z', 'unstable-options', '--output-format', 'json', '--', '--document-hidden-items', '--cap-lints', 'allow'];
    const file = join(directory, `${name}.json`);
    // Every variant writes the same file: an old one must not be read.
    rmSync(file, { force: true });
    console.log(`cargo ${args.join(' ')}`);
    const run = spawnSync('cargo', args, {
      cwd: root, env: { ...process.env, RUSTC_BOOTSTRAP: '1' }, encoding: 'utf8', maxBuffer: 256 * 1024 * 1024,
    });
    if (run.status !== 0) throw new Error(`cargo rustdoc of ${name} failed:\n${run.error?.message ?? run.stderr}`);
    return JSON.parse(readFileSync(file, 'utf8'));
  };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const started = Date.now();
  const { failures, names } = check(cargoLoader(), readFileSync(root + DOCUMENT, 'utf8'));
  for (const failure of failures) console.log(`FAIL ${failure}`);
  console.log(`${names} exported names, ${failures.length} failures, ${Math.round((Date.now() - started) / 1000)} s`);
  process.exitCode = failures.length ? 1 : 0;
}
