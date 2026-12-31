// `public-names.mjs` on small made-up crates, in the form of rustdoc's JSON.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { check, FORMAT_VERSION, NEVER_KEPT, readDocument } from './public-names.mjs';

// One crate: `add` defines an item, `use` re-exports one of this or another crate.
function crate(name) {
  const json = { format_version: FORMAT_VERSION, root: 0, index: {}, paths: {} };
  let next = 0;
  const made = {
    json,
    add(kind, itemName, inner = {}, { path = [name, itemName], visibility = 'public' } = {}) {
      const id = next++;
      json.index[id] = { id, name: itemName, visibility, inner: { [kind]: inner } };
      if (itemName !== null && kind !== 'function_item') json.paths[id] = { crate_id: 0, kind, path };
      return id;
    },
    // An item of another crate, as this one names it.
    from(other, id) {
      const local = next++;
      json.paths[local] = { ...other.json.paths[id], crate_id: 1 };
      return local;
    },
    use(id, itemName, glob = false) {
      const use = next++;
      json.index[use] = { id: use, name: null, visibility: 'public', inner: { use: { source: itemName, name: itemName, id, is_glob: glob } } };
      return use;
    },
    module(itemName, items, path) {
      return made.add('module', itemName, { items }, path && { path });
    },
    // A struct with methods, each `[name, ids it takes, visibility]`.
    struct(itemName, { methods = [], traits = [], associated, path } = {}) {
      const signature = ids => ({ sig: { inputs: ids.map(id => ['value', { resolved_path: { path: 'T', id, args: null } }]), output: null }, generics: {} });
      const impl = (trait, children) => {
        const id = next++;
        json.index[id] = { id, name: null, visibility: 'default', inner: { impl: { trait, items: children, generics: {}, is_synthetic: false, blanket_impl: null } } };
        return id;
      };
      const item = (itemName, visibility, inner, attrs = []) => {
        const id = next++;
        json.index[id] = { id, name: itemName, visibility, attrs, inner };
        return id;
      };
      const own = methods.map(([method, ids, visibility = 'public', hidden]) => item(method, visibility,
        { function: signature(ids) }, hidden ? [{ other: '#[doc(hidden)]' }] : []));
      const impls = [impl(null, own), ...traits.map(id => impl({ path: 'Component', id, args: null }, []))];
      if (associated !== undefined) {
        // `type Out = associated;` and `fn out(&self) -> Self::Out`.
        const type = { resolved_path: { path: 'T', id: associated, args: null } };
        const out = { qualified_path: { name: 'Out', args: null, self_type: { generic: 'Self' }, trait: null } };
        impls.push(impl(null, [
          item('Out', 'default', { assoc_type: { type } }),
          item('out', 'default', { function: { sig: { inputs: [], output: out }, generics: {} } }),
        ]));
        json.index[impls.at(-1)].inner.impl.trait = { path: 'Logic', id: traits[0], args: null };
      }
      return made.add('struct', itemName, { impls }, path && { path });
    },
  };
  made.module(name, []);
  return made;
}

/**
 * `mikui_core` with `Button` and its `Size`, and `mikui` with both. Each option
 * adds one thing that the check can object to.
 */
function world({
  hiddenComponent, takes, rootOnly, shadow, featureOnly, featureMethod, featureType, renamed, alias, associated, visibility = 'public', hiddenMethod,
  formatVersion,
} = {}) {
  const core = crate('mikui_core');
  const trait = core.add('trait', 'Component', { items: [] }, { path: ['mikui_core', 'components', 'Component'] });
  const size = core.struct('Size');
  const other = core.struct('Other');
  const methods = [['size', [size]]];
  if (takes) methods.push(['other', [other], visibility, hiddenMethod]);
  const button = core.struct('Button', {
    methods, traits: [trait], associated: associated ? other : undefined,
    path: ['mikui_core', 'components', 'button', 'Button'],
  });
  const inComponents = [core.use(button, 'Button'), core.use(trait, 'Component')];
  if (hiddenComponent) {
    const scroller = core.struct('Scroller', { traits: [trait], path: ['mikui_core', 'components', 'deep', 'Scroller'] });
    // Only in a module of `components`.
    inComponents.push(core.module('deep', [core.use(scroller, 'Scroller')], ['mikui_core', 'components', 'deep']));
  }
  const components = core.module('components', inComponents);
  const prelude = core.module('prelude', [
    ...(renamed ? [] : [core.use(shadow ? other : button, 'Button')]), core.use(trait, 'Component'), core.use(size, 'Size'),
    ...(alias ? [core.use(other, 'SizeOfOther')] : []),
    ...(shadow || renamed ? [core.use(button, 'Press')] : []),
  ]);
  core.json.index[core.json.root].inner.module.items = [prelude, components];

  const load = (name, features) => {
    if (name === 'mikui_core') return core.json;
    const mikui = crate('mikui');
    if (formatVersion) mikui.json.format_version = formatVersion;
    const glob = () => mikui.use(mikui.from(core, prelude), 'prelude', true);
    const items = [glob(), mikui.module('prelude', [glob()])];
    if (rootOnly) items.push(mikui.add('function', 'run', { sig: { inputs: [] }, generics: {} }));
    if (featureOnly && features.startsWith('wgpu')) {
      items.push(mikui.module('graphics', [mikui.struct('Font', { path: ['mikui', 'graphics', 'Font'] })]));
    }
    if (featureType && features.startsWith('wgpu')) items.push(mikui.use(mikui.from(core, other), 'Other'));
    if (featureMethod) {
      // One struct, whose methods depend on the features.
      const methods = features.startsWith('wgpu') ? [['only_here', [mikui.from(core, other)]]] : [];
      items.push(mikui.struct('App', { methods }));
    }
    mikui.json.index[mikui.json.root].inner.module.items = items;
    return mikui.json;
  };
  return load;
}

const document = ({ kept = ['Button', 'Component', 'Size'], changeable = [], missing = [] } = {}) => [
  '# Names', 'Prose with a `name` is not a list.',
  '## Kept in 0.11.x', '### Components', ...kept.map(name => `- \`${name}\``),
  '## Exported, may change in 0.11.x', ...changeable.map(name => `- \`${name}\``),
  '## Not exported', ...missing.map(path => `- \`${path}\`: a reason.`),
].join('\n');

const failures = (options, lists) => check(world(options), document(lists)).failures;

const unexported = (users, sets = ['console', 'no features', 'web', 'wgpu,slug']) => sets
  .map(features => `\`mikui_core::Other [${features}]\` is not exported and not listed as not exported; used by ${users}`);

test('exports and document that agree pass', () => {
  assert.deepEqual(check(world(), document()), { failures: [], names: 3 });
});

test('a component of a module of `components` that is not exported fails, unless listed with a reason', () => {
  assert.deepEqual(failures({ hiddenComponent: true }),
    ['the component `mikui_core::components::deep::Scroller` is not exported by mikui and not listed as not exported']);
  assert.deepEqual(failures({ hiddenComponent: true }, { missing: ['mikui_core::components::deep::Scroller'] }), []);
});

test('a type that a public method takes is exported or listed', () => {
  assert.deepEqual(failures({ takes: true }), unexported('Button::other'));
  assert.deepEqual(failures({ takes: true }, { missing: ['mikui_core::Other'] }), []);
  assert.deepEqual(failures({ takes: true, visibility: 'crate' }), []);
  assert.deepEqual(failures({ takes: true, hiddenMethod: true }), []);
});

test('`Self::Name` of a trait implementation is the type that it names', () => {
  assert.deepEqual(failures({ associated: true }), unexported('Button::out'));
});

test('a type is matched by what it is, not by the name it is exported under', () => {
  assert.deepEqual(failures({ takes: true, alias: true }, { kept: ['Button', 'Component', 'Size', 'SizeOfOther'] }), []);
});

test('a name that is exported and not in the document fails', () => {
  assert.deepEqual(failures({}, { kept: ['Button', 'Component'] }),
    ['`Size` is exported and not in docs/public-names.md']);
});

test('a name that is in the document and not exported fails', () => {
  assert.match(failures({}, { kept: ['Button', 'Component', 'Size', 'Gone'] }).join('\n'),
    /^`Gone` is in the document and not exported/);
});

test('a name in two sections fails', () => {
  assert.match(failures({}, { changeable: ['Size'] }).join('\n'), /^`Size` is listed twice: /);
});

test('a test helper or the one-column table that is listed as kept fails', () => {
  const kept = failures({}, { kept: ['Button', 'Component', 'Size', ...NEVER_KEPT] });
  for (const name of NEVER_KEPT) {
    assert.ok(kept.some(line => line.startsWith(`\`${name}\` is a test helper or the one-column table, and is listed as kept`)), name);
  }
  assert.ok(!failures({}, { kept: ['Button', 'Component', 'Size'], changeable: NEVER_KEPT }).some(line => line.includes('is listed as kept')));
});

test('a name that a feature adds must be in the document', () => {
  assert.deepEqual(failures({ featureOnly: true }), ['`graphics::Font` is exported and not in docs/public-names.md']);
  assert.deepEqual(failures({ featureOnly: true }, { changeable: ['graphics::Font'] }), []);
});

test('a method that only one set of features has is read too', () => {
  const lists = { kept: ['Button', 'Component', 'Size', 'App'] };
  const text = document(lists).replace('- `App`', '- `App` (root only)');
  assert.deepEqual(check(world({ featureMethod: true }), text).failures, unexported('App::only_here', ['wgpu,slug']));
});

test('a type that only one renderer exports does not count for the other sets of features', () => {
  const text = document({ kept: ['Button', 'Component', 'Size', 'Other'] }).replace('- `Other`', '- `Other` (root only)');
  assert.deepEqual(check(world({ takes: true, featureType: true }), text).failures,
    unexported('Button::other', ['console', 'no features', 'web']));
});

test('the root and the prelude differ only where the document says so', () => {
  const kept = ['Button', 'Component', 'Size', 'run'];
  assert.deepEqual(failures({ rootOnly: true }, { kept }), ['`run` is at `mikui::` and not in `mikui::prelude`']);
  const marked = document({ kept }).replace('- `run`', '- `run` (root only)');
  assert.deepEqual(check(world({ rootOnly: true }), marked).failures, []);
});

test('the plain name of a component that is exported as something else fails', () => {
  assert.deepEqual(failures({ shadow: true }, { kept: ['Button', 'Component', 'Press', 'Size'] }),
    ['`Button` is a component (`mikui_core::components::button::Button`) and is exported as `mikui_core::Other`']);
});

test('a listed component keeps its plain name free', () => {
  assert.deepEqual(failures({ shadow: true }, {
    kept: ['Button', 'Component', 'Size'], missing: ['mikui_core::components::button::Button'],
  }).filter(line => line.includes('is a component')),
  ['`Button` is a component (`mikui_core::components::button::Button`) and is exported as `mikui_core::Other`']);
});

test('a component that is exported only under another name fails', () => {
  assert.deepEqual(failures({ renamed: true }, { kept: ['Component', 'Press', 'Size'] }),
    ['the component `mikui_core::components::button::Button` is exported, but not as `Button`']);
});

test('a path that is listed as not exported must exist and not be exported', () => {
  assert.match(failures({}, { missing: ['mikui_core::Gone'] }).join(), /there is no such public item/);
  assert.match(failures({}, { missing: ['mikui_core::Size'] }).join(), /is listed as not exported and is exported/);
});

test('a bullet that the script cannot read fails', () => {
  const { problems } = readDocument('## Kept in 0.11.x\n- `A` and `B`\n## Not exported\n- `mikui_core::C`\n## Other\n- free text');
  assert.equal(problems.length, 2);
});

test('a document with CRLF line ends is read as with LF', () => {
  const text = document({ kept: ['Size'], missing: ['mikui_core::Other'] }) + '\n- `mikui_core::C`: why.';
  const read = readDocument(text.replace('- `Size`', '- `Size` (root only)'));
  assert.deepEqual(readDocument(text.replace('- `Size`', '- `Size` (root only)').replaceAll('\n', '\r\n')), read);
  assert.equal(read.exported.length, 1);
  assert.equal(read.missing.length, 2);
  assert.deepEqual(read.problems, []);
});

test('another format of rustdoc stops the check', () => {
  assert.throws(() => check(world({ formatVersion: FORMAT_VERSION + 1 }), document()), /format_version/);
});
